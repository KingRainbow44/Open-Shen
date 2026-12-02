//! Scene plays: the owner's check and start, and the guests' answers to its invite.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ScenePlayGuestReplyInviteReq, ScenePlayGuestReplyInviteRsp, ScenePlayGuestReplyNotify,
    ScenePlayInviteResultNotify, ScenePlayOwnerCheckReq, ScenePlayOwnerCheckRsp,
    ScenePlayOwnerStartInviteReq, ScenePlayOwnerStartInviteRsp,
};
use open_shen_types::{Retcode, Uid};
use tracing::{debug, warn};

use crate::draft::StartRefusal;
use crate::facts::MatchFacts;
use crate::match_state::{MatchReply, MatchTarget};
use crate::mp_play::{MpPlayInvite, check_skip_match};
use crate::play::{PlayPhase, PlayRecord, PlayRecords};
use crate::request;

/// Official `PlayerScenePlayComp::InviteInfo`, counted as the mp play's; no start opens one yet.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct ScenePlayInvite(pub MpPlayInvite);

/// Official `enableScenePlayBattle(Direct)` of a skipped match; world-play runs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnableDirectBattle {
    pub owner: Uid,
    pub play_id: u32,
}

impl Intent for EnableDirectBattle {}

/// Official `checkInviteFlowCond`.
pub fn check_invite(
    world: &World,
    player: Entity,
    play_id: u32,
    is_skip_match: bool,
) -> Result<(), StartRefusal> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let facts = world.get::<MatchFacts>(player).ok_or(Retcode::FAIL)?;
    // Not `world_host`: a home has none, yet official `getCurWorld` finds it.
    if facts.world_members.is_empty() {
        return Err(Retcode::FAIL.into());
    }

    let index = world.resource::<PlayerIndex>();
    let mut players = std::iter::once(uid).chain(facts.world_members.iter().copied());
    let not_open = players.find(|&member| {
        index
            .get(member)
            .and_then(|member| open_record(world, member, play_id))
            .is_none()
    });
    if let Some(wrong) = not_open {
        return Err(StartRefusal {
            retcode: Retcode::MP_PLAY_NOT_ACTIVE,
            wrong_uid: Some(wrong),
        });
    }
    if facts.scene_play_battles.contains(&(uid, play_id)) {
        return Err(StartRefusal {
            retcode: Retcode::FAIL,
            wrong_uid: Some(uid),
        });
    }

    if is_skip_match {
        return check_skip_match(world, player, play_id).map_err(StartRefusal::from);
    }
    request::check_availability(world, player).map_err(|retcode| StartRefusal {
        retcode,
        wrong_uid: Some(uid),
    })
}

/// Official `onScenePlayOwnerCheckReq`; a reward still owed to the owner refuses last.
pub(crate) fn on_owner_check(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ScenePlayOwnerCheckReq,
) -> ScenePlayOwnerCheckRsp {
    let refusal = check_owner(world, ctx, req.play_id, req.is_skip_match)
        .err()
        .unwrap_or(Retcode::SUCC.into());
    ScenePlayOwnerCheckRsp {
        play_id: req.play_id,
        is_skip_match: req.is_skip_match,
        wrong_uid: refusal.wrong_uid.map_or(0, |uid| uid.0),
        retcode: refusal.retcode.0,
        ..ScenePlayOwnerCheckRsp::default()
    }
}

fn check_owner(
    world: &World,
    ctx: &HandlerCtx,
    play_id: u32,
    is_skip_match: bool,
) -> Result<(), StartRefusal> {
    check_invite(world, ctx.player, play_id, is_skip_match)?;

    let record = world
        .get::<PlayRecords>(ctx.player)
        .and_then(|records| records.scene_plays.get(&play_id));
    if record.is_some_and(|record| record.reward_remaining.contains(&ctx.uid)) {
        return Err(StartRefusal {
            retcode: Retcode::MP_PLAY_REMAIN_REWARDS,
            wrong_uid: Some(ctx.uid),
        });
    }

    Ok(())
}

/// Official `onScenePlayOwnerStartInviteReq`.
pub(crate) fn on_owner_start_invite(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ScenePlayOwnerStartInviteReq,
) -> ScenePlayOwnerStartInviteRsp {
    let retcode = match check_invite(world, ctx.player, req.play_id, req.is_skip_match) {
        Ok(()) => start_invite(world, ctx, req.play_id, req.is_skip_match),
        Err(refusal) => refusal.retcode,
    };
    ScenePlayOwnerStartInviteRsp {
        is_skip_match: req.is_skip_match,
        play_id: req.play_id,
        retcode: retcode.0,
        ..ScenePlayOwnerStartInviteRsp::default()
    }
}

/// Official `startInviteFlow`; an invite needs the countdown only the official server holds.
fn start_invite(world: &mut World, ctx: &HandlerCtx, play_id: u32, is_skip_match: bool) -> Retcode {
    let members = world_members(world, ctx.player);
    if members.is_empty() {
        return Retcode::FAIL;
    }
    if members.len() > 1 {
        warn!("scene play {play_id}: inviting the world needs the server-only invite countdown");
        return Retcode::FAIL;
    }

    end_invite_flow(world, ctx.player, ctx.uid, play_id, is_skip_match);
    Retcode::SUCC
}

/// Official `onInviteFlowEnd`: a skip's direct battle or a match, a refused match only logged.
fn end_invite_flow(world: &mut World, owner: Entity, uid: Uid, play_id: u32, is_skip_match: bool) {
    world.entity_mut(owner).remove::<ScenePlayInvite>();
    if is_skip_match {
        request(
            world,
            EnableDirectBattle {
                owner: uid,
                play_id,
            },
        );
        return;
    }

    if let Err(retcode) = request::check_availability(world, owner) {
        debug!("scene play {play_id}: {uid}'s match refused ({retcode:?})");
        return;
    }
    request::begin(world, owner, uid, MatchTarget::MpPlay(play_id), Vec::new());
}

/// Official `onScenePlayGuestReplyInviteReq` and `onGuestReplyInvite`.
pub(crate) fn on_guest_reply(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ScenePlayGuestReplyInviteReq,
) -> ScenePlayGuestReplyInviteRsp {
    let reply = MatchReply::from_agree(req.is_agree);
    let retcode = match open_invite(world, ctx, req.play_id) {
        Ok((owner, host)) => guest_reply(world, ctx.uid, owner, host, req.play_id, reply),
        Err(retcode) => retcode,
    };
    ScenePlayGuestReplyInviteRsp {
        retcode: retcode.0,
        is_agree: req.is_agree,
        play_id: req.play_id,
        ..ScenePlayGuestReplyInviteRsp::default()
    }
}

/// The host whose invite for `play_id` a guest may still answer, in official's order.
fn open_invite(world: &World, ctx: &HandlerCtx, play_id: u32) -> Result<(Entity, Uid), Retcode> {
    let host = world
        .get::<MatchFacts>(ctx.player)
        .and_then(|facts| facts.world_host)
        .filter(|&host| host != ctx.uid)
        .ok_or(Retcode::FAIL)?;
    let owner = world
        .resource::<PlayerIndex>()
        .get(host)
        .ok_or(Retcode::FAIL)?;
    if open_record(world, owner, play_id).is_none() {
        return Err(Retcode::FAIL);
    }

    let now = world.resource::<WallClock>().now();
    let open = world
        .get::<ScenePlayInvite>(owner)
        .is_some_and(|invite| invite.0.play_id == play_id && now <= invite.0.deadline);
    let data = &world.resource::<GameData>().0;
    let has_row = data.dungeon().mp_play_matches.get(play_id).is_some();
    if !open || !has_row {
        return Err(Retcode::FAIL);
    }

    Ok((owner, host))
}

/// Official `onGuestReplyInvite` past its checks: the others told, the result, then the start.
fn guest_reply(
    world: &mut World,
    uid: Uid,
    owner: Entity,
    host: Uid,
    play_id: u32,
    reply: MatchReply,
) -> Retcode {
    let told = ScenePlayGuestReplyNotify {
        is_agree: reply.is_agree(),
        guest_uid: uid.0,
        play_id,
        ..ScenePlayGuestReplyNotify::default()
    };
    send(world, Recipient::World { except: Some(uid) }, told);

    let members = world_members(world, owner).len();
    let mut invite = world
        .get_mut::<ScenePlayInvite>(owner)
        .expect("open_invite found the invite");
    let effect = invite.0.reply(uid, reply, members);
    let is_skip_match = invite.0.is_skip_match;
    if let Some(is_all_agree) = effect.all_agree {
        let result = ScenePlayInviteResultNotify {
            is_all_agree,
            play_id,
            ..ScenePlayInviteResultNotify::default()
        };
        send(world, Recipient::World { except: None }, result);
    }
    if effect.start {
        end_invite_flow(world, owner, host, play_id, is_skip_match);
    }

    Retcode::SUCC
}

/// Official `isScenePlayOpen`: the record's phase is open.
fn open_record(world: &World, player: Entity, play_id: u32) -> Option<&PlayRecord> {
    let records = world.get::<PlayRecords>(player)?;
    records
        .scene_plays
        .get(&play_id)
        .filter(|record| record.phase == PlayPhase::Open.code())
}

/// Host first.
fn world_members(world: &World, player: Entity) -> Vec<Uid> {
    world
        .get::<MatchFacts>(player)
        .map(|facts| facts.world_members.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_proto::Packet;
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::match_state::MatchState;
    use crate::play::{PlayKind, on_play_opened};
    use crate::testing::*;

    fn open_play(harness: &mut Harness, player: Entity, phase: PlayPhase, rewards: Vec<Uid>) {
        let record = PlayRecord {
            phase: phase.code(),
            reward_remaining: rewards,
            ..PlayRecord::default()
        };
        let world = &mut harness.world;
        on_play_opened(world, player, PlayKind::ScenePlay, MP_PLAY, record);
    }

    fn open_for_both(harness: &mut Harness) {
        let (host, guest) = (harness.host, harness.guest);
        open_play(harness, host, PlayPhase::Open, Vec::new());
        open_play(harness, guest, PlayPhase::Open, Vec::new());
    }

    fn ctx_of(harness: &Harness, uid: Uid) -> HandlerCtx {
        let player = if uid == HOST {
            harness.host
        } else {
            harness.guest
        };
        harness.ctx(player, uid)
    }

    fn check(harness: &mut Harness, uid: Uid, skip: bool) -> ScenePlayOwnerCheckRsp {
        let ctx = ctx_of(harness, uid);
        let req = ScenePlayOwnerCheckReq {
            play_id: MP_PLAY,
            is_skip_match: skip,
            ..ScenePlayOwnerCheckReq::default()
        };
        on_owner_check(&mut harness.world, &ctx, req)
    }

    fn refusal(rsp: &ScenePlayOwnerCheckRsp) -> (Retcode, Uid) {
        (Retcode(rsp.retcode), Uid(rsp.wrong_uid))
    }

    fn start(harness: &mut Harness, skip: bool) -> ScenePlayOwnerStartInviteRsp {
        let ctx = harness.ctx(harness.host, HOST);
        let req = ScenePlayOwnerStartInviteReq {
            play_id: MP_PLAY,
            is_skip_match: skip,
            ..ScenePlayOwnerStartInviteReq::default()
        };
        let rsp = on_owner_start_invite(&mut harness.world, &ctx, req);
        harness.settle();
        rsp
    }

    fn invite() -> ScenePlayInvite {
        ScenePlayInvite(MpPlayInvite {
            play_id: MP_PLAY,
            agreed: vec![HOST],
            refused: Vec::new(),
            deadline: UnixMillis(NOW.0 + 15_000),
            is_skip_match: false,
        })
    }

    fn reply(harness: &mut Harness, uid: Uid, play_id: u32, agree: bool) -> Retcode {
        let ctx = ctx_of(harness, uid);
        let req = ScenePlayGuestReplyInviteReq {
            play_id,
            is_agree: agree,
            ..ScenePlayGuestReplyInviteReq::default()
        };
        let rsp = on_guest_reply(&mut harness.world, &ctx, req);
        harness.settle();
        assert_eq!((rsp.play_id, rsp.is_agree), (play_id, agree));
        Retcode(rsp.retcode)
    }

    fn sent_to(harness: &mut Harness) -> Vec<(Recipient, Packet)> {
        let sent = harness.world.resource_mut::<Outbox>().take();
        sent.into_iter().map(|out| (out.to, out.packet)).collect()
    }

    #[test]
    fn the_owner_check_names_the_first_player_without_the_play_open() {
        let mut harness = Harness::host_with_guest();
        let (host, guest) = (harness.host, harness.guest);
        open_play(&mut harness, host, PlayPhase::Open, Vec::new());
        let guest_closed = check(&mut harness, HOST, false);
        open_play(&mut harness, guest, PlayPhase::Open, Vec::new());
        open_play(&mut harness, host, PlayPhase::Activated, Vec::new());

        let owner_activated = check(&mut harness, HOST, false);

        assert_eq!(refusal(&guest_closed), (Retcode::MP_PLAY_NOT_ACTIVE, GUEST));
        assert_eq!(
            refusal(&owner_activated),
            (Retcode::MP_PLAY_NOT_ACTIVE, HOST)
        );
    }

    #[test]
    fn a_match_check_refusal_names_the_owner_and_a_skip_refusal_nobody() {
        let mut harness = Harness::host_with_guest();
        open_for_both(&mut harness);

        let skip_with_guest = check(&mut harness, HOST, true);
        harness.set_state(queued_for(MatchTarget::MpPlay(MP_PLAY)));
        let in_match = check(&mut harness, HOST, false);

        assert_eq!(refusal(&skip_with_guest), (Retcode::FAIL, Uid(0)));
        assert!(skip_with_guest.is_skip_match);
        assert_eq!(refusal(&in_match), (Retcode::MATCH_ALREADY_IN_MATCH, HOST));
    }

    #[test]
    fn a_home_still_runs_the_owner_checks_and_only_no_world_fails() {
        let mut harness = Harness::alone();
        let host = harness.host;
        open_play(&mut harness, host, PlayPhase::Open, Vec::new());

        harness.facts_mut(host).world_host = None;
        let home = check(&mut harness, HOST, false);
        harness.facts_mut(host).world_members.clear();
        let no_world = check(&mut harness, HOST, false);

        assert_eq!(refusal(&home), (Retcode::MATCH_INCORRECT_SCENE, HOST));
        assert_eq!(refusal(&no_world), (Retcode::FAIL, Uid(0)));
    }

    #[test]
    fn the_owner_check_refuses_a_reward_still_owed_to_the_owner() {
        let mut harness = Harness::alone();
        let host = harness.host;
        open_play(&mut harness, host, PlayPhase::Open, vec![HOST]);

        let rsp = check(&mut harness, HOST, false);

        assert_eq!(refusal(&rsp), (Retcode::MP_PLAY_REMAIN_REWARDS, HOST));
    }

    #[test]
    fn the_owner_check_passes_an_open_play_and_echoes_the_request() {
        let mut harness = Harness::host_with_guest();
        open_for_both(&mut harness);

        let rsp = check(&mut harness, HOST, false);

        let passed = ScenePlayOwnerCheckRsp {
            play_id: MP_PLAY,
            ..ScenePlayOwnerCheckRsp::default()
        };
        assert_eq!(rsp, passed);
    }

    #[test]
    fn the_owner_check_refuses_a_play_whose_battle_the_owner_already_runs() {
        let mut harness = Harness::alone();
        let host = harness.host;
        open_play(&mut harness, host, PlayPhase::Open, Vec::new());
        harness.facts_mut(host).scene_play_battles = vec![(GUEST, MP_PLAY), (HOST, MP_PLAY + 1)];
        let others = check(&mut harness, HOST, true);
        harness
            .facts_mut(host)
            .scene_play_battles
            .push((HOST, MP_PLAY));

        let running = check(&mut harness, HOST, true);

        assert_eq!(refusal(&others), (Retcode::SUCC, Uid(0)));
        assert_eq!(refusal(&running), (Retcode::FAIL, HOST));
    }

    #[test]
    fn a_lone_owner_start_starts_an_mp_play_match_and_a_skip_a_direct_battle() {
        let mut harness = Harness::alone();
        let host = harness.host;
        open_play(&mut harness, host, PlayPhase::Open, Vec::new());

        let skip = start(&mut harness, true);
        let skipped = harness.captured();
        let direct = EnableDirectBattle {
            owner: HOST,
            play_id: MP_PLAY,
        };
        assert!(skipped.starts.is_empty());
        assert_eq!(skipped.directs, [direct]);
        let matched = start(&mut harness, false);

        assert_eq!(Retcode(skip.retcode), Retcode::SUCC);
        assert!(skip.is_skip_match);
        assert_eq!(
            (Retcode(matched.retcode), matched.play_id),
            (Retcode::SUCC, MP_PLAY)
        );
        let target = MatchTarget::MpPlay(MP_PLAY);
        let starting = MatchState::Starting {
            target,
            params: Vec::new(),
        };
        assert_eq!(harness.state(), starting);
        let starts = harness.captured().starts;
        assert_eq!(starts.len(), 1);
        assert_eq!((starts[0].uid, starts[0].target), (HOST, target));
    }

    #[test]
    fn a_start_with_guests_is_refused_until_the_invite_countdown_is_recovered() {
        let mut harness = Harness::host_with_guest();
        open_for_both(&mut harness);

        let rsp = start(&mut harness, false);

        assert_eq!(Retcode(rsp.retcode), Retcode::FAIL);
        assert!(harness.world.get::<ScenePlayInvite>(harness.host).is_none());
        assert!(harness.captured().starts.is_empty());
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_guest_reply_tells_the_others_settles_the_invite_then_starts_the_match() {
        let mut harness = Harness::host_with_guest();
        open_for_both(&mut harness);
        harness.world.entity_mut(harness.host).insert(invite());

        let retcode = reply(&mut harness, GUEST, MP_PLAY, true);

        assert_eq!(retcode, Retcode::SUCC);
        let starts = harness.captured().starts;
        assert_eq!(starts.len(), 1);
        assert_eq!(starts[0].target, MatchTarget::MpPlay(MP_PLAY));
        assert!(harness.world.get::<ScenePlayInvite>(harness.host).is_none());
        let told = ScenePlayGuestReplyNotify {
            is_agree: true,
            guest_uid: GUEST.0,
            play_id: MP_PLAY,
            ..ScenePlayGuestReplyNotify::default()
        };
        let result = ScenePlayInviteResultNotify {
            is_all_agree: true,
            play_id: MP_PLAY,
            ..ScenePlayInviteResultNotify::default()
        };
        let sent = sent_to(&mut harness);
        let world = |except| Recipient::World { except };
        assert!(sent.contains(&(world(Some(GUEST)), told.into())));
        assert!(sent.contains(&(world(None), result.into())));
    }

    #[test]
    fn a_guest_refusal_settles_the_invite_unagreed_and_starts_nothing() {
        let mut harness = Harness::host_with_guest();
        open_for_both(&mut harness);
        harness.world.entity_mut(harness.host).insert(invite());

        let retcode = reply(&mut harness, GUEST, MP_PLAY, false);

        assert_eq!(retcode, Retcode::SUCC);
        assert!(harness.captured().starts.is_empty());
        let results = harness.sent_of::<ScenePlayInviteResultNotify>();
        assert_eq!(results.len(), 1);
        assert!(!results[0].is_all_agree);
    }

    #[test]
    fn a_late_reply_or_one_to_no_open_invite_is_refused() {
        let mut harness = Harness::host_with_guest();
        open_for_both(&mut harness);

        let no_invite = reply(&mut harness, GUEST, MP_PLAY, true);
        harness.world.entity_mut(harness.host).insert(invite());
        let other_play = reply(&mut harness, GUEST, NECESSARY_MP_PLAY, true);
        let from_owner = reply(&mut harness, HOST, MP_PLAY, true);
        harness.advance(Duration::from_secs(16));
        let late = reply(&mut harness, GUEST, MP_PLAY, true);

        assert_eq!(
            [no_invite, other_play, from_owner, late],
            [Retcode::FAIL; 4]
        );
        assert!(harness.sent().is_empty());
        assert!(harness.captured().starts.is_empty());
    }

    #[test]
    fn a_reply_once_the_owners_play_is_no_longer_open_is_refused() {
        let mut harness = Harness::host_with_guest();
        open_for_both(&mut harness);
        harness.world.entity_mut(harness.host).insert(invite());
        let host = harness.host;
        open_play(&mut harness, host, PlayPhase::Closed, Vec::new());

        let retcode = reply(&mut harness, GUEST, MP_PLAY, true);

        assert_eq!(retcode, Retcode::FAIL);
        assert!(harness.sent().is_empty());
    }
}
