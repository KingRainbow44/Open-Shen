//! PvP guest invites inside the host's world, official `GCGBasic::invite`.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::is_open;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_proto::game::{
    GCGApplyInviteBattleNotify, GCGApplyInviteBattleReq, GCGApplyInviteBattleRsp,
    GCGInviteBattleNotify, GCGInviteGuestBattleReq, GCGInviteGuestBattleRsp,
};
use open_shen_types::{Retcode, Uid, UnixMillis};
use tracing::debug;

use crate::deck::secs;
use crate::duel::{default_pvp_game, multi_enter_deck, take_active};
use crate::festival;
use crate::intent::CreateInviteDuel;
use crate::matching::MatchSeat;
use crate::model::{GameId, GcgDuelLink, GcgProgress, LinkState};

/// Official `OPEN_STATE_GCG_PVP`, on the host and the guest alike.
pub const PVP_OPEN_STATE: OpenStateId = OpenStateId(3303);
const INVITE_TIME_EXPIRE: &str = "CONST_VALUE_GCG_INVITE_TIME_EXPIRE";
/// Official `checkInviteData` still takes an answer this long past the invite's expiry.
const ANSWER_GRACE_SECS: u64 = 2;

/// Official `invite_uid_` and `invite_time_` on the host, runtime only; a new invite overwrites it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GcgGuestInvite {
    pub guest: Uid,
    pub invited_at: UnixMillis,
    /// A Heated Battle Mode's game, 0 for the default PvP game.
    pub game_id: GameId,
}

pub(crate) fn on_invite_guest(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGInviteGuestBattleReq,
) -> GCGInviteGuestBattleRsp {
    let guest = Uid(req.uid);
    let invited = invite(world, ctx.player, ctx.uid, guest, req.festival_mode_type);
    if let Err(retcode) = invited {
        debug!("{} cannot invite {guest} to a duel: {retcode:?}", ctx.uid);
    }
    let banned = invited == Err(Retcode::GCG_BAN_INVITE);
    let punish_end = banned.then(|| ban_until(world, ctx.player));

    GCGInviteGuestBattleRsp {
        retcode: invited.err().unwrap_or(Retcode::SUCC).0,
        punish_end_time: punish_end.map_or(0, secs),
        confirm_end_time: invited.map_or(0, secs),
        uid: req.uid,
        festival_mode_type: req.festival_mode_type,
        ..GCGInviteGuestBattleRsp::default()
    }
}

/// Official order, then the festival mode (agent); answers the confirm end the notify carries.
fn invite(
    world: &mut World,
    player: Entity,
    uid: Uid,
    guest: Uid,
    mode: u32,
) -> Result<UnixMillis, Retcode> {
    if !is_open(world, player, PVP_OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }
    let invited_at = world.resource::<WallClock>().now();
    if invited_at < ban_until(world, player) {
        return Err(Retcode::GCG_BAN_INVITE);
    }
    if guest == uid {
        return Err(Retcode::GCG_INVITE_TARGET_IS_SELF);
    }
    let game_id = festival::invite_game(world, player, mode)?;
    multi_enter_deck(world, player).map_err(|error| error.retcode())?;

    let guest_player = hosted_guest(world, uid, guest)?;
    if !is_open(world, guest_player, PVP_OPEN_STATE) {
        return Err(Retcode::GCG_INVITE_TARGET_STATE_NOT_OPEN);
    }
    if invited_at < ban_until(world, guest_player) {
        return Err(Retcode::GCG_TARGET_BAN_INVITE);
    }
    multi_enter_deck(world, guest_player).map_err(|error| target_retcode(error.retcode()))?;

    let confirm_end = UnixMillis(invited_at.0 + u64::from(expire_secs(world)) * 1000);
    let invite = GcgGuestInvite {
        guest,
        invited_at,
        game_id,
    };
    world.entity_mut(player).insert(invite);

    let notify = GCGInviteBattleNotify {
        confirm_end_time: secs(confirm_end),
        festival_mode_type: mode,
        ..GCGInviteBattleNotify::default()
    };
    send(world, Recipient::Player(guest), notify);

    Ok(confirm_end)
}

/// Official `onGCGApplyInviteBattleReq`; a banned guest learns the ban's end.
pub(crate) fn on_apply_invite(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGApplyInviteBattleReq,
) -> GCGApplyInviteBattleRsp {
    let retcode = apply(world, ctx.player, ctx.uid, req.is_agree);
    if !retcode.is_success() {
        debug!("{} cannot answer a duel invite: {retcode:?}", ctx.uid);
    }
    let banned = retcode == Retcode::GCG_TARGET_BAN_INVITE;
    let punish_end = banned.then(|| ban_until(world, ctx.player));

    GCGApplyInviteBattleRsp {
        retcode: retcode.0,
        punish_end_time: punish_end.map_or(0, secs),
        ..GCGApplyInviteBattleRsp::default()
    }
}

/// Official `inviteApply`; the host hears the answer unless the guest's own enter checks fail.
fn apply(world: &mut World, player: Entity, uid: Uid, is_agree: bool) -> Retcode {
    if !is_open(world, player, PVP_OPEN_STATE) {
        return Retcode::OPEN_STATE_NOT_OPEN;
    }
    let now = world.resource::<WallClock>().now();
    if now < ban_until(world, player) {
        return Retcode::GCG_TARGET_BAN_INVITE;
    }
    let host_uid = world.resource::<WorldOwner>().uid;
    let Some(host) = world.resource::<PlayerIndex>().get(host_uid) else {
        return Retcode::FAIL;
    };
    let game_id = match check_invite(world, host, uid, now) {
        Ok(invite) => invite.game_id,
        Err(retcode) => return retcode,
    };

    world.entity_mut(host).remove::<GcgGuestInvite>();
    let mut started = Ok(());
    if is_agree {
        if let Err(error) = multi_enter_deck(world, player) {
            return error.retcode();
        }
        started = start_invite_duel(world, host, host_uid, uid, game_id);
    }
    let retcode = started.err().unwrap_or(Retcode::SUCC);

    let notify = GCGApplyInviteBattleNotify {
        is_agree,
        retcode: retcode.0,
        ..GCGApplyInviteBattleNotify::default()
    };
    send(world, Recipient::Player(host_uid), notify);

    retcode
}

/// Official `checkInviteData`: the host's invite names this guest and has not run out.
fn check_invite(
    world: &World,
    host: Entity,
    guest: Uid,
    now: UnixMillis,
) -> Result<GcgGuestInvite, Retcode> {
    let invite = world.get::<GcgGuestInvite>(host);
    let invite = invite.filter(|invite| invite.guest == guest);
    let invite = invite.ok_or(Retcode::GCG_APPLY_INVITE_NOT_ALLOW)?;
    let answer_secs = u64::from(expire_secs(world)) + ANSWER_GRACE_SECS;
    if now.0 > invite.invited_at.0 + answer_secs * 1000 {
        return Err(Retcode::GCG_APPLY_INVITE_TIMEOUT);
    }

    Ok(*invite)
}

/// Official `startInviteDuel`: both enter checks again, then `startMultiGame` seats both.
fn start_invite_duel(
    world: &mut World,
    host: Entity,
    host_uid: Uid,
    guest_uid: Uid,
    game_id: GameId,
) -> Result<(), Retcode> {
    let host_deck = multi_enter_deck(world, host).map_err(|error| error.retcode())?;
    let guest = hosted_guest(world, host_uid, guest_uid)?;
    let guest_deck = multi_enter_deck(world, guest).map_err(|error| error.retcode())?;

    let give_ups = [
        take_active(world, host, host_uid),
        take_active(world, guest, guest_uid),
    ];
    let create = CreateInviteDuel {
        host: host_uid,
        guest: guest_uid,
        game_id: match game_id {
            GameId(0) => default_pvp_game(world),
            festival => festival,
        },
        host_seat: MatchSeat::of(world, host, host_deck.deck),
        guest_seat: MatchSeat::of(world, guest, guest_deck.deck),
        give_ups: give_ups.into_iter().flatten().collect(),
    };
    for player in [host, guest] {
        let creating = GcgDuelLink::new(LinkState::Creating, None);
        world.entity_mut(player).insert(creating);
    }
    request(world, create);

    Ok(())
}

/// The guest as a player of `host`'s own big world, as official `getMyPlayerWorld` finds them.
fn hosted_guest(world: &World, host: Uid, guest: Uid) -> Result<Entity, Retcode> {
    let owner = world.resource::<WorldOwner>();
    let hosting = owner.uid == host && owner.kind == WorldKind::Big;
    let guest = world.resource::<PlayerIndex>().get(guest);
    guest
        .filter(|_| hosting)
        .ok_or(Retcode::GCG_INVITE_TARGET_NOT_IN_WORLD)
}

/// Official `ban_invite_expire_time`, set only by the `BanPlayerGCGPVPOp` offline op.
fn ban_until(world: &World, player: Entity) -> UnixMillis {
    let progress = world.get::<GcgProgress>(player);
    progress.map_or(UnixMillis(0), |progress| progress.ban_invite_until)
}

fn expire_secs(world: &World) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    let expire = data.item().const_values.u32(INVITE_TIME_EXPIRE);
    expire.unwrap_or_default()
}

/// Official `transTargetRetcode`; its other rewordings name checks `enter_deck` never runs.
fn target_retcode(retcode: Retcode) -> Retcode {
    if retcode == Retcode::GCG_CUR_DECK_INVALID {
        return Retcode::GCG_INVITE_TARGET_CUR_DECK_INVALID;
    }
    retcode
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_player_core::basic::open_state;
    use open_shen_player_core::team::facts::WorldFacts;
    use open_shen_resources::{
        AvatarTables, ConstValueRow, ConstValues, ItemTables, OpenStateRow, Table,
    };

    use super::*;
    use crate::model::{
        Deck, DeckSlot, GameId, GcgActiveDuel, GcgCardId, GcgDeckSystem, GcgDuelLink, GcgProgress,
        LinkState,
    };
    use crate::testing::{DUEL_SCENE, Harness, NOW, UID, test_pack};

    const GUEST: Uid = Uid(10002);
    const STRANGER: Uid = Uid(10003);
    const LATER: UnixMillis = UnixMillis(NOW.0 + 60_000);

    /// The host and a guest in the host's world, 3303 closed, the invite expiry at 7.2's 30.
    fn coop() -> (Harness, Entity) {
        let mut harness = Harness::new();
        let guest = harness
            .registry
            .restore_player(
                &mut harness.world,
                GUEST,
                &SaveEnvelope::default(),
                WorldRole::Guest,
            )
            .unwrap();
        let expire = ConstValueRow {
            name: INVITE_TIME_EXPIRE.into(),
            value: vec!["30".into()],
        };
        let pvp_game = ConstValueRow {
            name: "CONST_VALUE_GCG_DEFAULT_PVP_GAME_ID".into(),
            value: vec!["10".into()],
        };
        let closed = OpenStateRow {
            id: PVP_OPEN_STATE.0,
            ..OpenStateRow::default()
        };
        let mut pack = test_pack();
        pack.set_avatar(AvatarTables {
            open_states: Table::from_rows("open states", vec![closed]).unwrap(),
            ..AvatarTables::default()
        });
        pack.set_item(ItemTables {
            const_values: ConstValues::from_rows("const", vec![expire, pvp_game]).unwrap(),
            ..ItemTables::default()
        });
        harness.world.insert_resource(GameData(Arc::new(pack)));
        harness.settle();
        harness.sent();
        (harness, guest)
    }

    fn ready(harness: &mut Harness, player: Entity) {
        open_state::set(&mut harness.world, player, PVP_OPEN_STATE, 1);
        let ids = |list: &[u32]| list.iter().copied().map(GcgCardId).collect();
        let deck = Deck {
            characters: ids(&[1, 2]),
            cards: ids(&[101, 102, 103, 104]),
            ..Deck::default()
        };
        let mut sys = GcgDeckSystem::default();
        for card in [1, 2, 101, 102, 103, 104] {
            sys.cards.entry(GcgCardId(card)).or_default().count = 1;
        }
        sys.decks.insert(DeckSlot(1), deck);
        sys.current = Some(DeckSlot(1));
        harness.world.entity_mut(player).insert(sys);
        harness.settle();
        harness.sent();
    }

    fn invite(harness: &mut Harness, uid: Uid) -> GCGInviteGuestBattleRsp {
        let req = GCGInviteGuestBattleReq {
            uid: uid.0,
            ..GCGInviteGuestBattleReq::default()
        };
        let ctx = harness.ctx(7);
        let rsp = on_invite_guest(&mut harness.world, &ctx, req);
        harness.settle();
        assert_eq!(rsp.uid, uid.0);
        rsp
    }

    #[test]
    fn an_invite_naming_a_festival_mode_that_is_not_open_is_refused() {
        let (mut harness, guest) = coop();
        let host = harness.player;
        ready(&mut harness, host);
        ready(&mut harness, guest);
        let req = GCGInviteGuestBattleReq {
            uid: GUEST.0,
            festival_mode_type: 1,
            ..GCGInviteGuestBattleReq::default()
        };
        let ctx = harness.ctx(7);

        let rsp = on_invite_guest(&mut harness.world, &ctx, req);

        assert_eq!(Retcode(rsp.retcode), Retcode::GCG_FESTIVAL_MODE_NOT_OPEN);
        assert_eq!(rsp.festival_mode_type, 1);
        assert_eq!(kept(&harness), None);
    }

    fn kept(harness: &Harness) -> Option<GcgGuestInvite> {
        harness.world.get::<GcgGuestInvite>(harness.player).copied()
    }

    /// Both ready and the guest invited, nothing sent yet.
    fn invited() -> (Harness, Entity) {
        let (mut harness, guest) = coop();
        let host = harness.player;
        ready(&mut harness, host);
        ready(&mut harness, guest);
        invite(&mut harness, GUEST);
        harness.sent();
        (harness, guest)
    }

    fn answer(harness: &mut Harness, guest: Entity, is_agree: bool) -> GCGApplyInviteBattleRsp {
        let ctx = HandlerCtx {
            uid: GUEST,
            player: guest,
            client_seq: open_shen_types::ClientSeq(8),
            sent_ms: None,
        };
        let req = GCGApplyInviteBattleReq {
            is_agree,
            ..GCGApplyInviteBattleReq::default()
        };
        let rsp = on_apply_invite(&mut harness.world, &ctx, req);
        harness.settle();
        rsp
    }

    /// The host's apply notifies as `(is_agree, retcode)`.
    fn host_heard(harness: &mut Harness) -> Vec<(bool, Retcode)> {
        let sent = harness.world.resource_mut::<Outbox>().take();
        let to_host = sent
            .into_iter()
            .filter(|out| out.to == Recipient::Player(UID));
        to_host
            .filter_map(|out| GCGApplyInviteBattleNotify::try_from(out.packet).ok())
            .map(|notify| (notify.is_agree, Retcode(notify.retcode)))
            .collect()
    }

    fn link_state(harness: &Harness, player: Entity) -> Option<LinkState> {
        harness
            .world
            .get::<GcgDuelLink>(player)
            .map(|link| link.state)
    }

    fn ban_invites(harness: &mut Harness, player: Entity, until: UnixMillis) {
        let mut entity = harness.world.entity_mut(player);
        let mut progress = entity.entry::<GcgProgress>().or_default().into_mut();
        progress.ban_invite_until = until;
    }

    #[test]
    fn inviting_a_guest_notifies_the_guest_and_keeps_the_invite_on_the_host() {
        let (mut harness, guest) = coop();
        let host = harness.player;
        ready(&mut harness, host);
        ready(&mut harness, guest);

        let rsp = invite(&mut harness, GUEST);

        let confirm_end = u32::try_from(NOW.as_secs()).unwrap() + 30;
        assert_eq!(Retcode(rsp.retcode), Retcode::SUCC);
        assert_eq!(rsp.confirm_end_time, confirm_end);
        let invite = GcgGuestInvite {
            guest: GUEST,
            invited_at: NOW,
            game_id: GameId(0),
        };
        assert_eq!(kept(&harness), Some(invite));
        let sent = harness.world.resource_mut::<Outbox>().take();
        let notified: Vec<_> = sent
            .into_iter()
            .filter_map(|out| {
                let notify = GCGInviteBattleNotify::try_from(out.packet).ok()?;
                Some((out.to, notify.confirm_end_time))
            })
            .collect();
        assert_eq!(notified, [(Recipient::Player(GUEST), confirm_end)]);
    }

    #[test]
    fn an_invite_refuses_self_a_stranger_and_closed_open_states_in_official_order() {
        let (mut harness, guest) = coop();

        let host = harness.player;
        let closed = invite(&mut harness, GUEST);
        ready(&mut harness, host);
        let own = invite(&mut harness, UID);
        let stranger = invite(&mut harness, STRANGER);
        let guest_closed = invite(&mut harness, GUEST);
        ready(&mut harness, guest);
        let guest_ready = invite(&mut harness, GUEST);

        assert_eq!(Retcode(closed.retcode), Retcode::OPEN_STATE_NOT_OPEN);
        assert_eq!(Retcode(own.retcode), Retcode::GCG_INVITE_TARGET_IS_SELF);
        assert_eq!(
            Retcode(stranger.retcode),
            Retcode::GCG_INVITE_TARGET_NOT_IN_WORLD
        );
        assert_eq!(
            Retcode(guest_closed.retcode),
            Retcode::GCG_INVITE_TARGET_STATE_NOT_OPEN
        );
        assert_eq!(closed.confirm_end_time, 0);
        assert_eq!(Retcode(guest_ready.retcode), Retcode::SUCC);
    }

    #[test]
    fn a_host_visiting_another_world_reaches_no_guest() {
        let (mut harness, guest) = coop();
        let host = harness.player;
        ready(&mut harness, host);
        ready(&mut harness, guest);
        harness.world.insert_resource(WorldOwner {
            uid: STRANGER,
            kind: WorldKind::Big,
        });

        let rsp = invite(&mut harness, GUEST);

        let not_in_world = Retcode::GCG_INVITE_TARGET_NOT_IN_WORLD;
        assert_eq!(Retcode(rsp.retcode), not_in_world);
    }

    #[test]
    fn a_guest_without_a_valid_deck_is_refused_with_the_target_retcode() {
        let (mut harness, guest) = coop();
        let host = harness.player;
        ready(&mut harness, host);
        open_state::set(&mut harness.world, guest, PVP_OPEN_STATE, 1);

        let rsp = invite(&mut harness, GUEST);

        let target = Retcode::GCG_INVITE_TARGET_CUR_DECK_INVALID;
        assert_eq!(Retcode(rsp.retcode), target);
        assert_eq!(kept(&harness), None);
        assert!(harness.sent_of::<GCGInviteBattleNotify>().is_empty());
    }

    #[test]
    fn a_host_without_a_valid_deck_is_refused_before_the_guest_is_looked_up() {
        let (mut harness, _) = coop();
        open_state::set(&mut harness.world, harness.player, PVP_OPEN_STATE, 1);

        let rsp = invite(&mut harness, STRANGER);

        assert_eq!(Retcode(rsp.retcode), Retcode::GCG_CUR_DECK_INVALID);
    }

    #[test]
    fn a_banned_host_or_guest_cannot_be_part_of_an_invite() {
        let (mut harness, guest) = coop();
        let host = harness.player;
        ready(&mut harness, host);
        ready(&mut harness, guest);

        ban_invites(&mut harness, host, LATER);
        let host_banned = invite(&mut harness, GUEST);
        ban_invites(&mut harness, host, NOW);
        ban_invites(&mut harness, guest, LATER);
        let guest_banned = invite(&mut harness, GUEST);

        let later = u32::try_from(LATER.as_secs()).unwrap();
        assert_eq!(Retcode(host_banned.retcode), Retcode::GCG_BAN_INVITE);
        assert_eq!(host_banned.punish_end_time, later);
        assert_eq!(
            Retcode(guest_banned.retcode),
            Retcode::GCG_TARGET_BAN_INVITE
        );
        assert_eq!(guest_banned.punish_end_time, 0);
        assert_eq!(kept(&harness), None);
    }

    #[test]
    fn accepting_an_invite_creates_one_pvp_duel_for_both_and_tells_the_host() {
        let (mut harness, guest) = invited();
        let host = harness.player;

        let rsp = answer(&mut harness, guest, true);

        assert_eq!(Retcode(rsp.retcode), Retcode::SUCC);
        assert_eq!(rsp.punish_end_time, 0);
        assert_eq!(kept(&harness), None);
        assert_eq!(host_heard(&mut harness), [(true, Retcode::SUCC)]);
        let creates = harness.captured().invite_creates.clone();
        assert_eq!(creates.len(), 1);
        assert_eq!((creates[0].host, creates[0].guest), (UID, GUEST));
        assert_eq!(creates[0].game_id, GameId(10));
        assert_eq!(
            creates[0].host_seat.deck.characters,
            [GcgCardId(1), GcgCardId(2)]
        );
        assert_eq!(creates[0].guest_seat.deck.cards.len(), 4);
        assert_eq!(link_state(&harness, host), Some(LinkState::Creating));
        assert_eq!(link_state(&harness, guest), Some(LinkState::Creating));
    }

    #[test]
    fn declining_an_invite_tells_the_host_and_clears_it() {
        let (mut harness, guest) = invited();

        let rsp = answer(&mut harness, guest, false);

        assert_eq!(Retcode(rsp.retcode), Retcode::SUCC);
        assert_eq!(kept(&harness), None);
        assert_eq!(host_heard(&mut harness), [(false, Retcode::SUCC)]);
        assert!(harness.captured().invite_creates.is_empty());
        assert_eq!(link_state(&harness, guest), None);
    }

    #[test]
    fn an_answer_without_a_matching_invite_is_not_allowed() {
        let (mut harness, guest) = coop();
        let host = harness.player;
        ready(&mut harness, host);
        ready(&mut harness, guest);

        let rsp = answer(&mut harness, guest, true);

        assert_eq!(Retcode(rsp.retcode), Retcode::GCG_APPLY_INVITE_NOT_ALLOW);
        assert!(host_heard(&mut harness).is_empty());
        assert!(harness.captured().invite_creates.is_empty());
    }

    #[test]
    fn an_expired_invite_cannot_be_accepted() {
        let (mut harness, guest) = invited();
        let grace_end = UnixMillis(NOW.0 + 32_000);
        harness.world.resource_mut::<WallClock>().set(grace_end);
        let late = harness.world.get::<GcgGuestInvite>(harness.player).copied();

        let in_grace = answer(&mut harness, guest, false);
        let host = harness.player;
        harness.world.entity_mut(host).insert(late.unwrap());
        harness
            .world
            .resource_mut::<WallClock>()
            .set(UnixMillis(grace_end.0 + 1));
        let expired = answer(&mut harness, guest, true);

        assert_eq!(Retcode(in_grace.retcode), Retcode::SUCC);
        assert_eq!(Retcode(expired.retcode), Retcode::GCG_APPLY_INVITE_TIMEOUT);
        assert_eq!(host_heard(&mut harness), [(false, Retcode::SUCC)]);
        assert!(harness.captured().invite_creates.is_empty());
    }

    #[test]
    fn a_banned_guest_cannot_answer_and_learns_the_ban_end() {
        let (mut harness, guest) = invited();
        open_state::set(&mut harness.world, guest, PVP_OPEN_STATE, 0);
        let closed = answer(&mut harness, guest, true);
        open_state::set(&mut harness.world, guest, PVP_OPEN_STATE, 1);
        ban_invites(&mut harness, guest, LATER);

        let banned = answer(&mut harness, guest, true);

        assert_eq!(Retcode(closed.retcode), Retcode::OPEN_STATE_NOT_OPEN);
        assert_eq!(Retcode(banned.retcode), Retcode::GCG_TARGET_BAN_INVITE);
        assert_eq!(
            banned.punish_end_time,
            u32::try_from(LATER.as_secs()).unwrap()
        );
        assert!(kept(&harness).is_some());
        assert!(host_heard(&mut harness).is_empty());
    }

    #[test]
    fn a_guest_whose_duel_is_still_being_created_is_refused_and_the_host_hears_nothing() {
        let (mut harness, guest) = invited();
        let creating = GcgDuelLink::new(LinkState::Creating, None);
        harness.world.entity_mut(guest).insert(creating);

        let rsp = answer(&mut harness, guest, true);

        assert_eq!(Retcode(rsp.retcode), Retcode::GCG_ALREADY_IN_DUEL);
        assert_eq!(kept(&harness), None);
        assert!(host_heard(&mut harness).is_empty());
        assert!(harness.captured().invite_creates.is_empty());
    }

    fn active_duel(duel_id: u32) -> GcgActiveDuel {
        GcgActiveDuel {
            duel_id,
            verify_code: duel_id + 100,
            business: crate::model::BusinessType::Match,
            game_id: GameId(10),
            custom_params: Vec::new(),
        }
    }

    #[test]
    fn an_accepted_invite_gives_up_the_hosts_then_the_guests_duel_with_its_create() {
        let (mut harness, guest) = coop();
        let host = harness.player;
        ready(&mut harness, host);
        ready(&mut harness, guest);
        harness.world.entity_mut(host).insert(active_duel(5));
        harness.world.entity_mut(guest).insert(active_duel(9));

        let invited = invite(&mut harness, GUEST);
        harness.sent();
        let rsp = answer(&mut harness, guest, true);

        assert_eq!(Retcode(invited.retcode), Retcode::SUCC);
        assert_eq!(Retcode(rsp.retcode), Retcode::SUCC);
        assert!(harness.captured().give_ups.is_empty());
        let creates = harness.captured().invite_creates.clone();
        assert_eq!(creates.len(), 1);
        let given_up: Vec<_> = creates[0]
            .give_ups
            .iter()
            .map(|give_up| (give_up.uid, give_up.duel_id, give_up.verify_code))
            .collect();
        assert_eq!(given_up, [(UID, 5, 105), (GUEST, 9, 109)]);
        for player in [host, guest] {
            assert!(harness.world.get::<GcgActiveDuel>(player).is_none());
            assert_eq!(link_state(&harness, player), Some(LinkState::Creating));
        }
    }

    #[test]
    fn a_refused_acceptance_keeps_both_active_duels() {
        let (mut harness, guest) = coop();
        let host = harness.player;
        ready(&mut harness, host);
        ready(&mut harness, guest);
        harness.world.entity_mut(host).insert(active_duel(5));
        invite(&mut harness, GUEST);
        harness.sent();
        harness.world.entity_mut(host).remove::<GcgDeckSystem>();

        let rsp = answer(&mut harness, guest, true);

        assert_eq!(Retcode(rsp.retcode), Retcode::GCG_CUR_DECK_INVALID);
        assert!(harness.captured().give_ups.is_empty());
        assert_eq!(
            harness.world.get::<GcgActiveDuel>(host),
            Some(&active_duel(5))
        );
    }

    #[test]
    fn a_host_gone_to_a_duel_table_is_refused_outside_a_player_scene() {
        let (mut harness, guest) = invited();
        let host = harness.player;
        let at_table = WorldFacts {
            scene_id: DUEL_SCENE,
            ..WorldFacts::default()
        };
        harness
            .world
            .entity_mut(host)
            .insert((active_duel(5), at_table));

        let rsp = answer(&mut harness, guest, true);

        let refused = Retcode::GCG_NOT_IN_PLAYER_WORLD;
        assert_eq!(Retcode(rsp.retcode), refused);
        assert_eq!(host_heard(&mut harness), [(true, refused)]);
        assert!(harness.captured().invite_creates.is_empty());
        assert_eq!(
            harness.world.get::<GcgActiveDuel>(host),
            Some(&active_duel(5))
        );
    }

    #[test]
    fn a_host_who_cannot_enter_a_duel_is_named_to_both() {
        let (mut harness, guest) = invited();
        let host = harness.player;
        harness.world.entity_mut(host).remove::<GcgDeckSystem>();

        let rsp = answer(&mut harness, guest, true);

        assert_eq!(Retcode(rsp.retcode), Retcode::GCG_CUR_DECK_INVALID);
        assert_eq!(
            host_heard(&mut harness),
            [(true, Retcode::GCG_CUR_DECK_INVALID)]
        );
        assert!(harness.captured().invite_creates.is_empty());
        assert_eq!(link_state(&harness, guest), None);
    }
}
