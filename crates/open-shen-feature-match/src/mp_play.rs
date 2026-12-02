//! Mp plays: the owner's check and start, and the guests' answers to its invite.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    MpPlayGuestReplyInviteReq, MpPlayGuestReplyInviteRsp, MpPlayGuestReplyNotify,
    MpPlayInviteResultNotify, MpPlayOwnerCheckReq, MpPlayOwnerCheckRsp, MpPlayOwnerStartInviteReq,
    MpPlayOwnerStartInviteRsp,
};
use open_shen_types::{Retcode, Uid, UnixMillis};
use tracing::{debug, warn};

use crate::draft::StartRefusal;
use crate::facts::MatchFacts;
use crate::match_state::{MatchReply, MatchState, MatchTarget};
use crate::play::{PlayRecord, PlayRecords};
use crate::request;

/// Official `PlayerMpPlayComp::InviteInfo` on the owner; no start opens one until 079's countdown.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct MpPlayInvite {
    pub play_id: u32,
    /// The owner first.
    pub agreed: Vec<Uid>,
    pub refused: Vec<Uid>,
    pub deadline: UnixMillis,
    pub is_skip_match: bool,
}

/// Official `jumpMpPlay`, which runs the mp play itself, never a scene play's match battle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JumpMpPlay {
    pub host: Uid,
    pub play_id: u32,
    pub members: Vec<Uid>,
}

impl Intent for JumpMpPlay {}

/// What one reply settles, counted against the world's players.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplyEffect {
    pub start: bool,
    /// `Some` once every player answered: whether none refused.
    pub all_agree: Option<bool>,
}

impl MpPlayInvite {
    /// Official `onGuestReply`'s counting; a repeated answer is not counted twice.
    pub fn reply(&mut self, guest: Uid, reply: MatchReply, players: usize) -> ReplyEffect {
        let answers = match reply {
            MatchReply::Agree => &mut self.agreed,
            MatchReply::Refuse => &mut self.refused,
        };
        if !answers.contains(&guest) {
            answers.push(guest);
        }

        let start = reply.is_agree() && self.agreed.len() >= players;
        let answered = self.agreed.len() + self.refused.len() >= players;

        ReplyEffect {
            start,
            all_agree: answered.then_some(self.refused.is_empty()),
        }
    }
}

/// Official `checkSkipMatchAvailability`, as far as the facts here reach.
pub fn check_skip_match(world: &World, player: Entity, play_id: u32) -> Result<(), Retcode> {
    let idle = world
        .get::<MatchState>(player)
        .is_none_or(MatchState::is_idle);
    if !idle {
        return Err(Retcode::MATCH_ALREADY_IN_MATCH);
    }

    let data = &world.resource::<GameData>().0;
    let row = data
        .dungeon()
        .mp_play_matches
        .get(play_id)
        .ok_or(Retcode::FAIL)?;
    if row.is_match_necessary {
        return Err(Retcode::FAIL);
    }

    let facts = world.get::<MatchFacts>(player).ok_or(Retcode::FAIL)?;
    if facts.world_host.is_none() || facts.world_members.len() != 1 {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// Official `checkInviteFlowCond`: every player holds the play open, then the match checks.
pub fn check_invite(
    world: &World,
    player: Entity,
    play_id: u32,
    is_skip_match: bool,
) -> Result<(), StartRefusal> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let facts = world.get::<MatchFacts>(player).ok_or(Retcode::FAIL)?;
    if facts.world_host.is_none() {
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

    let checked = if is_skip_match {
        check_skip_match(world, player, play_id)
    } else {
        request::check_availability(world, player)
    };

    checked.map_err(|retcode| StartRefusal {
        retcode,
        wrong_uid: Some(uid),
    })
}

/// Official `onMpPlayOwnerCheckReq`.
pub(crate) fn on_owner_check(
    world: &mut World,
    ctx: &HandlerCtx,
    req: MpPlayOwnerCheckReq,
) -> MpPlayOwnerCheckRsp {
    let refusal = check_owner(world, ctx, req.mp_play_id, req.is_skip_match)
        .err()
        .unwrap_or(Retcode::SUCC.into());
    MpPlayOwnerCheckRsp {
        is_skip_match: req.is_skip_match,
        retcode: refusal.retcode.0,
        wrong_uid: refusal.wrong_uid.map_or(0, |uid| uid.0),
        mp_play_id: req.mp_play_id,
        ..MpPlayOwnerCheckRsp::default()
    }
}

fn check_owner(
    world: &World,
    ctx: &HandlerCtx,
    play_id: u32,
    is_skip_match: bool,
) -> Result<(), StartRefusal> {
    check_invite(world, ctx.player, play_id, is_skip_match)?;

    let naming_owner = |retcode| StartRefusal {
        retcode,
        wrong_uid: Some(ctx.uid),
    };
    let record = open_record(world, ctx.player, play_id)
        .ok_or_else(|| naming_owner(Retcode::MP_PLAY_NOT_ACTIVE))?;
    if record.reward_remaining.contains(&ctx.uid) {
        return Err(naming_owner(Retcode::MP_PLAY_REMAIN_REWARDS));
    }

    Ok(())
}

/// Official `onMpPlayOwnerStartInviteReq`; its answer has no `wrong_uid`.
pub(crate) fn on_owner_start_invite(
    world: &mut World,
    ctx: &HandlerCtx,
    req: MpPlayOwnerStartInviteReq,
) -> MpPlayOwnerStartInviteRsp {
    let retcode = match check_invite(world, ctx.player, req.mp_play_id, req.is_skip_match) {
        Ok(()) => start_invite(
            world,
            ctx.player,
            ctx.uid,
            req.mp_play_id,
            req.is_skip_match,
        ),
        Err(refusal) => refusal.retcode,
    };
    MpPlayOwnerStartInviteRsp {
        mp_play_id: req.mp_play_id,
        retcode: retcode.0,
        is_skip_match: req.is_skip_match,
        ..MpPlayOwnerStartInviteRsp::default()
    }
}

/// Official `startInviteFlow`; an invite needs the countdown only the official server holds.
pub(crate) fn start_invite(
    world: &mut World,
    player: Entity,
    uid: Uid,
    play_id: u32,
    is_skip_match: bool,
) -> Retcode {
    if open_record(world, player, play_id).is_none() {
        return Retcode::FAIL;
    }

    let members = world_members(world, player);
    if members.len() > 1 {
        warn!("mp play {play_id}: inviting the world needs the server-only invite countdown");
        return Retcode::FAIL;
    }

    start_play(world, player, uid, play_id, is_skip_match, members)
}

/// Official `jumpMpPlay` for a skip, else `startMpPlayMatch` without the start answer.
fn start_play(
    world: &mut World,
    owner: Entity,
    uid: Uid,
    play_id: u32,
    is_skip_match: bool,
    members: Vec<Uid>,
) -> Retcode {
    if is_skip_match {
        let jump = JumpMpPlay {
            host: uid,
            play_id,
            members,
        };
        request(world, jump);
        return Retcode::SUCC;
    }

    if let Err(retcode) = request::check_availability(world, owner) {
        return retcode;
    }
    request::begin(world, owner, uid, MatchTarget::MpPlay(play_id), Vec::new());

    Retcode::SUCC
}

/// Official `onMpPlayGuestReplyInviteReq`; its answer carries the retcode alone.
pub(crate) fn on_guest_reply(
    world: &mut World,
    ctx: &HandlerCtx,
    req: MpPlayGuestReplyInviteReq,
) -> MpPlayGuestReplyInviteRsp {
    let reply = MatchReply::from_agree(req.is_agree);
    let retcode = match open_invite(world, ctx, req.mp_play_id) {
        Ok((owner, host)) => guest_reply(world, ctx.uid, owner, host, req.mp_play_id, reply),
        Err(retcode) => retcode,
    };
    MpPlayGuestReplyInviteRsp {
        retcode: retcode.0,
        ..MpPlayGuestReplyInviteRsp::default()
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
    let now = world.resource::<WallClock>().now();
    let open = world
        .get::<MpPlayInvite>(owner)
        .is_some_and(|invite| invite.play_id == play_id && now <= invite.deadline);
    if !open {
        return Err(Retcode::FAIL);
    }

    let data = &world.resource::<GameData>().0;
    let has_row = data.dungeon().mp_play_matches.get(play_id).is_some();
    if !has_row || open_record(world, owner, play_id).is_none() {
        return Err(Retcode::FAIL);
    }

    Ok((owner, host))
}

/// Official `onGuestReply` past its checks: the others told, then the start and the result.
fn guest_reply(
    world: &mut World,
    uid: Uid,
    owner: Entity,
    host: Uid,
    play_id: u32,
    reply: MatchReply,
) -> Retcode {
    let told = MpPlayGuestReplyNotify {
        is_agree: reply.is_agree(),
        uid: uid.0,
        mp_play_id: play_id,
        ..MpPlayGuestReplyNotify::default()
    };
    send(world, Recipient::World { except: Some(uid) }, told);

    let members = world_members(world, owner);
    let mut invite = world
        .get_mut::<MpPlayInvite>(owner)
        .expect("open_invite found the invite");
    let effect = invite.reply(uid, reply, members.len());
    let is_skip_match = invite.is_skip_match;
    if effect.start {
        let started = start_play(world, owner, host, play_id, is_skip_match, members);
        if !started.is_success() {
            debug!("mp play {play_id}: {host}'s agreed start refused ({started:?})");
        }
    }

    if let Some(all_agree) = effect.all_agree {
        let result = MpPlayInviteResultNotify {
            all_agree,
            mp_play_id: play_id,
            ..MpPlayInviteResultNotify::default()
        };
        send(world, Recipient::World { except: None }, result);
    }

    Retcode::SUCC
}

fn open_record(world: &World, player: Entity, play_id: u32) -> Option<&PlayRecord> {
    let records = world.get::<PlayRecords>(player)?;
    records
        .mp_plays
        .get(&play_id)
        .filter(|record| !record.closed)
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

    use super::*;
    use crate::play::{PlayKind, on_play_opened};
    use crate::testing::*;

    fn open_play(harness: &mut Harness, player: Entity, play_id: u32, reward_remaining: Vec<Uid>) {
        let record = PlayRecord {
            reward_remaining,
            ..PlayRecord::default()
        };
        on_play_opened(
            &mut harness.world,
            player,
            PlayKind::MpPlay,
            play_id,
            record,
        );
    }

    fn open_for_both(harness: &mut Harness) {
        let (host, guest) = (harness.host, harness.guest);
        open_play(harness, host, MP_PLAY, Vec::new());
        open_play(harness, guest, MP_PLAY, Vec::new());
    }

    fn ctx_of(harness: &Harness, uid: Uid) -> HandlerCtx {
        let player = if uid == HOST {
            harness.host
        } else {
            harness.guest
        };
        harness.ctx(player, uid)
    }

    fn check(harness: &mut Harness, uid: Uid, play_id: u32, skip: bool) -> MpPlayOwnerCheckRsp {
        let ctx = ctx_of(harness, uid);
        let req = MpPlayOwnerCheckReq {
            mp_play_id: play_id,
            is_skip_match: skip,
            ..MpPlayOwnerCheckReq::default()
        };
        on_owner_check(&mut harness.world, &ctx, req)
    }

    fn refusal(rsp: &MpPlayOwnerCheckRsp) -> (Retcode, Uid) {
        (Retcode(rsp.retcode), Uid(rsp.wrong_uid))
    }

    fn start(harness: &mut Harness, play_id: u32, skip: bool) -> MpPlayOwnerStartInviteRsp {
        let ctx = harness.ctx(harness.host, HOST);
        let req = MpPlayOwnerStartInviteReq {
            mp_play_id: play_id,
            is_skip_match: skip,
            ..MpPlayOwnerStartInviteReq::default()
        };
        let rsp = on_owner_start_invite(&mut harness.world, &ctx, req);
        harness.settle();
        rsp
    }

    fn invite(is_skip_match: bool) -> MpPlayInvite {
        MpPlayInvite {
            play_id: MP_PLAY,
            agreed: vec![HOST],
            refused: Vec::new(),
            deadline: UnixMillis(NOW.0 + 15_000),
            is_skip_match,
        }
    }

    fn reply(harness: &mut Harness, uid: Uid, play_id: u32, agree: bool) -> Retcode {
        let ctx = ctx_of(harness, uid);
        let req = MpPlayGuestReplyInviteReq {
            is_agree: agree,
            mp_play_id: play_id,
            ..MpPlayGuestReplyInviteReq::default()
        };
        let rsp = on_guest_reply(&mut harness.world, &ctx, req);
        harness.settle();
        assert_eq!(rsp.mp_play_id, 0);
        Retcode(rsp.retcode)
    }

    fn sent_to(harness: &mut Harness) -> Vec<(Recipient, Packet)> {
        let sent = harness.world.resource_mut::<Outbox>().take();
        sent.into_iter().map(|out| (out.to, out.packet)).collect()
    }

    #[test]
    fn the_owner_check_names_the_first_player_without_the_play_open() {
        let mut harness = Harness::host_with_guest();
        let host = harness.host;
        open_play(&mut harness, host, MP_PLAY, Vec::new());

        let rsp = check(&mut harness, HOST, MP_PLAY, false);

        assert_eq!(refusal(&rsp), (Retcode::MP_PLAY_NOT_ACTIVE, GUEST));
    }

    #[test]
    fn the_owner_check_names_the_owner_for_a_failed_match_check() {
        let mut harness = Harness::host_with_guest();
        open_for_both(&mut harness);
        harness.set_state(queued_for(MatchTarget::MpPlay(MP_PLAY)));

        let in_match = check(&mut harness, HOST, MP_PLAY, false);
        let from_guest = check(&mut harness, GUEST, MP_PLAY, false);

        assert_eq!(refusal(&in_match), (Retcode::MATCH_ALREADY_IN_MATCH, HOST));
        assert_eq!(
            refusal(&from_guest),
            (Retcode::MATCH_INCORRECT_SCENE, GUEST)
        );
    }

    #[test]
    fn the_owner_check_refuses_a_closed_multiplayer_open_state() {
        let mut harness = Harness::alone();
        let host = harness.host;
        open_play(&mut harness, host, MP_PLAY, Vec::new());
        harness.close_multiplayer();

        let rsp = check(&mut harness, HOST, MP_PLAY, false);

        assert_eq!(refusal(&rsp), (Retcode::MP_OPEN_STATE_FAIL, HOST));
    }

    #[test]
    fn the_owner_check_refuses_a_reward_still_owed_to_the_owner() {
        let mut harness = Harness::alone();
        let host = harness.host;
        open_play(&mut harness, host, MP_PLAY, vec![HOST]);

        let rsp = check(&mut harness, HOST, MP_PLAY, false);

        assert_eq!(refusal(&rsp), (Retcode::MP_PLAY_REMAIN_REWARDS, HOST));
    }

    #[test]
    fn the_owner_check_passes_an_open_play_and_echoes_the_request() {
        let mut harness = Harness::host_with_guest();
        open_for_both(&mut harness);

        let rsp = check(&mut harness, HOST, MP_PLAY, false);

        let passed = MpPlayOwnerCheckRsp {
            mp_play_id: MP_PLAY,
            ..MpPlayOwnerCheckRsp::default()
        };
        assert_eq!(rsp, passed);
    }

    #[test]
    fn a_skip_match_check_needs_a_lone_owner_and_a_play_that_may_skip_matching() {
        let mut harness = Harness::host_with_guest();
        let host = harness.host;
        open_for_both(&mut harness);
        open_play(&mut harness, host, NECESSARY_MP_PLAY, Vec::new());
        open_play(&mut harness, host, UNKNOWN_MP_PLAY, Vec::new());

        let with_guest = check(&mut harness, HOST, MP_PLAY, true);
        harness.facts_mut(host).world_members = vec![HOST];
        let necessary = check(&mut harness, HOST, NECESSARY_MP_PLAY, true);
        let unknown = check(&mut harness, HOST, UNKNOWN_MP_PLAY, true);
        let alone = check(&mut harness, HOST, MP_PLAY, true);

        assert_eq!(refusal(&with_guest), (Retcode::FAIL, HOST));
        assert_eq!(refusal(&necessary), (Retcode::FAIL, HOST));
        assert_eq!(refusal(&unknown), (Retcode::FAIL, HOST));
        assert_eq!(refusal(&alone), (Retcode::SUCC, Uid(0)));
        assert!(alone.is_skip_match);
    }

    #[test]
    fn a_skip_match_check_refuses_an_owner_already_matching() {
        let mut harness = Harness::alone();
        let host = harness.host;
        open_play(&mut harness, host, MP_PLAY, Vec::new());
        harness.set_state(queued_for(MatchTarget::MpPlay(MP_PLAY)));

        let rsp = check(&mut harness, HOST, MP_PLAY, true);

        assert_eq!(refusal(&rsp), (Retcode::MATCH_ALREADY_IN_MATCH, HOST));
    }

    #[test]
    fn a_lone_owner_start_starts_an_mp_play_match_without_a_start_answer() {
        let mut harness = Harness::alone();
        let host = harness.host;
        open_play(&mut harness, host, MP_PLAY, Vec::new());

        let rsp = start(&mut harness, MP_PLAY, false);

        assert_eq!(Retcode(rsp.retcode), Retcode::SUCC);
        assert_eq!(rsp.mp_play_id, MP_PLAY);
        let target = MatchTarget::MpPlay(MP_PLAY);
        let starting = MatchState::Starting {
            target,
            params: Vec::new(),
        };
        assert_eq!(harness.state(), starting);
        let captured = harness.captured();
        assert_eq!(captured.starts.len(), 1);
        assert_eq!(
            (captured.starts[0].uid, captured.starts[0].target),
            (HOST, target)
        );
        assert!(captured.plays.is_empty());
        let start_answers = harness.sent_of::<open_shen_proto::game::PlayerStartMatchRsp>();
        assert!(start_answers.is_empty());
    }

    #[test]
    fn a_lone_owner_skip_start_jumps_into_the_play() {
        let mut harness = Harness::alone();
        let host = harness.host;
        open_play(&mut harness, host, MP_PLAY, Vec::new());

        let rsp = start(&mut harness, MP_PLAY, true);

        assert_eq!(Retcode(rsp.retcode), Retcode::SUCC);
        assert!(rsp.is_skip_match);
        let captured = harness.captured();
        let jump = JumpMpPlay {
            host: HOST,
            play_id: MP_PLAY,
            members: vec![HOST],
        };
        assert_eq!(captured.jumps, [jump]);
        assert!(captured.plays.is_empty());
        assert!(captured.starts.is_empty());
        assert!(harness.state().is_idle());
    }

    #[test]
    fn a_start_the_checks_refuse_answers_their_retcode_and_starts_nothing() {
        let mut harness = Harness::host_with_guest();
        let host = harness.host;
        open_play(&mut harness, host, MP_PLAY, Vec::new());

        let rsp = start(&mut harness, MP_PLAY, false);

        assert_eq!(Retcode(rsp.retcode), Retcode::MP_PLAY_NOT_ACTIVE);
        let captured = harness.captured();
        assert!(captured.starts.is_empty() && captured.plays.is_empty());
    }

    #[test]
    fn a_start_with_guests_is_refused_until_the_invite_countdown_is_recovered() {
        let mut harness = Harness::host_with_guest();
        open_for_both(&mut harness);

        let rsp = start(&mut harness, MP_PLAY, false);

        assert_eq!(Retcode(rsp.retcode), Retcode::FAIL);
        assert!(harness.world.get::<MpPlayInvite>(harness.host).is_none());
        assert!(harness.captured().starts.is_empty());
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn replies_start_the_play_once_everyone_agreed_and_settle_once_everyone_answered() {
        let mut invite = invite(false);

        let first = invite.reply(GUEST, MatchReply::Agree, 3);
        let last = invite.reply(OTHER, MatchReply::Agree, 3);

        let pending = ReplyEffect {
            start: false,
            all_agree: None,
        };
        let agreed = ReplyEffect {
            start: true,
            all_agree: Some(true),
        };
        assert_eq!((first, last), (pending, agreed));
        assert_eq!(invite.agreed, [HOST, GUEST, OTHER]);
    }

    #[test]
    fn a_refusal_settles_the_invite_unagreed_without_starting() {
        let mut invite = invite(false);

        let refused = invite.reply(GUEST, MatchReply::Refuse, 3);
        let last = invite.reply(OTHER, MatchReply::Agree, 3);

        assert_eq!(refused.all_agree, None);
        let unagreed = ReplyEffect {
            start: false,
            all_agree: Some(false),
        };
        assert_eq!(last, unagreed);
    }

    #[test]
    fn a_repeated_answer_is_counted_once() {
        let mut invite = invite(false);

        invite.reply(GUEST, MatchReply::Agree, 3);
        let again = invite.reply(GUEST, MatchReply::Agree, 3);

        assert_eq!(again.all_agree, None);
        assert_eq!(invite.agreed, [HOST, GUEST]);
    }

    #[test]
    fn a_guest_reply_tells_the_others_then_starts_the_match_and_settles_the_invite() {
        let mut harness = Harness::host_with_guest();
        open_for_both(&mut harness);
        harness.world.entity_mut(harness.host).insert(invite(false));

        let retcode = reply(&mut harness, GUEST, MP_PLAY, true);

        assert_eq!(retcode, Retcode::SUCC);
        let starts = harness.captured().starts;
        assert_eq!(starts.len(), 1);
        assert_eq!(starts[0].target, MatchTarget::MpPlay(MP_PLAY));
        let told = MpPlayGuestReplyNotify {
            is_agree: true,
            uid: GUEST.0,
            mp_play_id: MP_PLAY,
            ..MpPlayGuestReplyNotify::default()
        };
        let result = MpPlayInviteResultNotify {
            all_agree: true,
            mp_play_id: MP_PLAY,
            ..MpPlayInviteResultNotify::default()
        };
        let sent = sent_to(&mut harness);
        let world = |except| Recipient::World { except };
        assert!(sent.contains(&(world(Some(GUEST)), told.into())));
        assert!(sent.contains(&(world(None), result.into())));
    }

    #[test]
    fn an_agreed_skip_invite_jumps_into_the_play_with_the_world() {
        let mut harness = Harness::host_with_guest();
        open_for_both(&mut harness);
        harness.world.entity_mut(harness.host).insert(invite(true));

        reply(&mut harness, GUEST, MP_PLAY, true);

        let captured = harness.captured();
        let jump = JumpMpPlay {
            host: HOST,
            play_id: MP_PLAY,
            members: vec![HOST, GUEST],
        };
        assert_eq!(captured.jumps, [jump]);
        assert!(captured.plays.is_empty());
        assert!(captured.starts.is_empty());
    }

    #[test]
    fn a_guest_refusal_settles_the_invite_unagreed() {
        let mut harness = Harness::host_with_guest();
        open_for_both(&mut harness);
        harness.world.entity_mut(harness.host).insert(invite(false));

        let retcode = reply(&mut harness, GUEST, MP_PLAY, false);

        assert_eq!(retcode, Retcode::SUCC);
        assert!(harness.captured().starts.is_empty());
        let results = harness.sent_of::<MpPlayInviteResultNotify>();
        assert_eq!(results.len(), 1);
        assert!(!results[0].all_agree);
    }

    #[test]
    fn a_reply_past_the_deadline_is_refused() {
        let mut harness = Harness::host_with_guest();
        open_for_both(&mut harness);
        harness.world.entity_mut(harness.host).insert(invite(false));
        harness.advance(Duration::from_secs(16));

        let retcode = reply(&mut harness, GUEST, MP_PLAY, true);

        assert_eq!(retcode, Retcode::FAIL);
        assert!(harness.sent().is_empty());
        assert!(harness.captured().starts.is_empty());
    }

    #[test]
    fn a_reply_to_no_invite_another_play_or_from_the_owner_is_refused() {
        let mut harness = Harness::host_with_guest();
        open_for_both(&mut harness);

        let no_invite = reply(&mut harness, GUEST, MP_PLAY, true);
        harness.world.entity_mut(harness.host).insert(invite(false));
        let other_play = reply(&mut harness, GUEST, NECESSARY_MP_PLAY, true);
        let from_owner = reply(&mut harness, HOST, MP_PLAY, true);

        assert_eq!(
            [no_invite, other_play, from_owner],
            [Retcode::FAIL, Retcode::FAIL, Retcode::FAIL]
        );
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_reply_once_the_owner_closed_the_play_is_refused() {
        let mut harness = Harness::host_with_guest();
        open_for_both(&mut harness);
        harness.world.entity_mut(harness.host).insert(invite(false));
        let host = harness.host;
        crate::play::on_play_closed(&mut harness.world, host, PlayKind::MpPlay, MP_PLAY);

        let retcode = reply(&mut harness, GUEST, MP_PLAY, true);

        assert_eq!(retcode, Retcode::FAIL);
        assert!(harness.sent().is_empty());
    }
}
