//! PvP guest invites inside the host's world, official `GCGBasic::invite`.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::is_open;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_proto::game::{
    GCGInviteBattleNotify, GCGInviteGuestBattleReq, GCGInviteGuestBattleRsp,
};
use open_shen_types::{Retcode, Uid, UnixMillis};
use tracing::debug;

use crate::deck::secs;
use crate::duel::enter_deck;

/// Official `OPEN_STATE_GCG_PVP`, on the host and the guest alike.
pub const PVP_OPEN_STATE: OpenStateId = OpenStateId(3303);
const INVITE_TIME_EXPIRE: &str = "CONST_VALUE_GCG_INVITE_TIME_EXPIRE";

/// Official `invite_uid_` and `invite_time_` on the host; runtime only, the next invite replaces it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GcgGuestInvite {
    pub guest: Uid,
    pub invited_at: UnixMillis,
}

pub(crate) fn on_invite_guest(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGInviteGuestBattleReq,
) -> GCGInviteGuestBattleRsp {
    let guest = Uid(req.uid);
    let invited = invite(world, ctx.player, ctx.uid, guest);
    if let Err(retcode) = invited {
        debug!("{} cannot invite {guest} to a duel: {retcode:?}", ctx.uid);
    }

    GCGInviteGuestBattleRsp {
        retcode: invited.err().unwrap_or(Retcode::SUCC).0,
        confirm_end_time: invited.map_or(0, secs),
        uid: req.uid,
        ..GCGInviteGuestBattleRsp::default()
    }
}

/// Official order; answers the confirm end, which the guest's notify carries too.
fn invite(world: &mut World, player: Entity, uid: Uid, guest: Uid) -> Result<UnixMillis, Retcode> {
    if !is_open(world, player, PVP_OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }
    if guest == uid {
        return Err(Retcode::GCG_INVITE_TARGET_IS_SELF);
    }
    enter_deck(world, player, None).map_err(|error| error.retcode())?;

    let owner = world.resource::<WorldOwner>();
    let hosting = owner.uid == uid && owner.kind == WorldKind::Big;
    let guest_player = world.resource::<PlayerIndex>().get(guest);
    let guest_player = guest_player
        .filter(|_| hosting)
        .ok_or(Retcode::GCG_INVITE_TARGET_NOT_IN_WORLD)?;
    if !is_open(world, guest_player, PVP_OPEN_STATE) {
        return Err(Retcode::GCG_INVITE_TARGET_STATE_NOT_OPEN);
    }
    enter_deck(world, guest_player, None).map_err(|error| target_retcode(error.retcode()))?;

    let invited_at = world.resource::<WallClock>().now();
    let expire_secs = world
        .resource::<GameData>()
        .0
        .item()
        .const_values
        .u32(INVITE_TIME_EXPIRE)
        .unwrap_or_default();
    let confirm_end = UnixMillis(invited_at.0 + u64::from(expire_secs) * 1000);
    world
        .entity_mut(player)
        .insert(GcgGuestInvite { guest, invited_at });

    let notify = GCGInviteBattleNotify {
        confirm_end_time: secs(confirm_end),
        ..GCGInviteBattleNotify::default()
    };
    send(world, Recipient::Player(guest), notify);

    Ok(confirm_end)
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
    use open_shen_resources::{
        AvatarTables, ConstValueRow, ConstValues, ItemTables, OpenStateRow, Table,
    };

    use super::*;
    use crate::model::{Deck, DeckSlot, GcgCardId, GcgDeckSystem};
    use crate::testing::{Harness, NOW, UID, test_pack};

    const GUEST: Uid = Uid(10002);
    const STRANGER: Uid = Uid(10003);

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
            const_values: ConstValues::from_rows("const", vec![expire]).unwrap(),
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

    fn kept(harness: &Harness) -> Option<GcgGuestInvite> {
        harness.world.get::<GcgGuestInvite>(harness.player).copied()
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
}
