//! Drafts: the host invites everyone in its world, both rounds agree, the exec runs.

pub mod invite;

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    DraftGuestReplyInviteNotify, DraftGuestReplyInviteReq, DraftGuestReplyInviteRsp,
    DraftGuestReplyTwiceConfirmNotify, DraftGuestReplyTwiceConfirmReq,
    DraftGuestReplyTwiceConfirmRsp, DraftInviteResultNotify, DraftOwnerInviteNotify,
    DraftOwnerStartInviteReq, DraftOwnerStartInviteRsp, DraftOwnerTwiceConfirmNotify,
    DraftTwiceConfirmResultNotify,
};
use open_shen_resources::{DraftPosition, DraftRow};
use open_shen_types::{Retcode, Uid, UnixMillis};

use crate::draft::invite::{ActiveInvite, InviteFlow, InviteOutcome, Stage};
use crate::facts::MatchFacts;
use crate::match_state::{MatchReply, secs};

/// The `exec` column as far as this server acts on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftExec {
    Gallery,
    AutostartGallery,
    /// Every other 7.2 value starts an activity minigame, which are stub-only.
    Activity,
}

impl DraftExec {
    /// An island party autostart goes through the activity's checks.
    pub fn of(row: &DraftRow) -> Self {
        match (row.exec.as_str(), row.exec_sub_type.as_str()) {
            ("DRAFT_EXEC_GALLERY", _) => Self::Gallery,
            ("DRAFT_EXEC_AUTOSTART_GALLERY", "DRAFT_EXEC_SUB_ISLAND_PARTY") => Self::Activity,
            ("DRAFT_EXEC_AUTOSTART_GALLERY", _) => Self::AutostartGallery,
            _ => Self::Activity,
        }
    }
}

/// Both rounds agreed: the seam starts a `Gallery` exec's gallery.
///
/// No other exec runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunDraftExec {
    pub host: Uid,
    pub draft_id: u32,
    pub exec: DraftExec,
    pub param: u32,
    /// The host first.
    pub players: Vec<Uid>,
}

impl Intent for RunDraftExec {}

/// Each player in turn takes the next position that resolves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveToDraftPositions {
    pub host: Uid,
    pub draft_id: u32,
    /// The host first.
    pub players: Vec<Uid>,
    pub positions: Vec<DraftPosition>,
}

impl Intent for MoveToDraftPositions {}

/// A refusal and the guest it names, as `DraftOwnerStartInviteRsp.wrong_uid`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartRefusal {
    pub retcode: Retcode,
    pub wrong_uid: Option<Uid>,
}

impl From<Retcode> for StartRefusal {
    fn from(retcode: Retcode) -> Self {
        Self { retcode, wrong_uid: None }
    }
}

/// Checks the owner's start.
///
/// A lone owner's draft has no guests and no minimum.
pub fn check_owner_start(
    world: &World,
    player: Entity,
    draft_id: u32,
) -> Result<Vec<Uid>, StartRefusal> {
    if world.get::<ActiveInvite>(player).is_some() {
        return Err(Retcode::DRAFT_HAS_ACTIVE_DRAFT.into());
    }

    let row = row(world, draft_id).ok_or(Retcode::FAIL)?;
    match DraftExec::of(row) {
        DraftExec::Activity => return Err(Retcode::ACTIVITY_CLOSE.into()),
        // A transfer awaiter would place the players, not built here: no SUCC for nothing.
        DraftExec::AutostartGallery => return Err(Retcode::FAIL.into()),
        DraftExec::Gallery => {}
    }

    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let facts = world.get::<MatchFacts>(player).ok_or(Retcode::FAIL)?;
    if !facts.hosts(uid) {
        return Err(Retcode::DRAFT_NOT_IN_MY_WORLD.into());
    }

    let players = facts.world_members.len();
    if players > 1 && players < row.min_player_count as usize {
        return Err(Retcode::DRAFT_PLAYER_NOT_ENOUGH.into());
    }

    if facts.in_dungeon {
        return Err(Retcode::DRAFT_INCORRECT_SCENE.into());
    }

    let guests: Vec<Uid> = facts.guests().collect();
    let index = world.resource::<PlayerIndex>();
    for &guest in &guests {
        let in_dungeon = index
            .get(guest)
            .and_then(|guest| world.get::<MatchFacts>(guest))
            .is_none_or(|facts| facts.in_dungeon);
        if in_dungeon {
            return Err(StartRefusal {
                retcode: Retcode::DRAFT_GUEST_NOT_IN_DRAFT_SCENE,
                wrong_uid: Some(guest),
            });
        }
    }

    Ok(guests)
}

pub(crate) fn on_owner_start(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DraftOwnerStartInviteReq,
) -> DraftOwnerStartInviteRsp {
    let draft_id = req.draft_id;
    let rsp = |refusal: StartRefusal| DraftOwnerStartInviteRsp {
        draft_id,
        retcode: refusal.retcode.0,
        wrong_uid: refusal.wrong_uid.map_or(0, |uid| uid.0),
        ..DraftOwnerStartInviteRsp::default()
    };
    let guests = match check_owner_start(world, ctx.player, draft_id) {
        Ok(guests) => guests,
        Err(refusal) => return rsp(refusal),
    };

    if guests.is_empty() {
        move_to_positions(world, draft_id, ctx.uid, &[]);
        run_exec(world, draft_id, ctx.uid, Vec::new());
    } else {
        start(world, ctx.player, ctx.uid, draft_id, guests);
    }

    rsp(Retcode::SUCC.into())
}

fn start(world: &mut World, owner: Entity, uid: Uid, draft_id: u32, guests: Vec<Uid>) {
    let Some(confirm_secs) = row(world, draft_id).map(|row| row.confirm_secs) else {
        return;
    };

    let deadline = deadline_in(world, confirm_secs);
    let invite = ActiveInvite {
        id: draft_id,
        stage: Stage::Invite,
        flow: InviteFlow::new(uid, guests, deadline),
    };

    let outcome = invite.flow.outcome();
    invite::start(world, owner, invite);

    let notify = DraftOwnerInviteNotify {
        draft_id,
        invite_deadline_time: secs(deadline),
        ..DraftOwnerInviteNotify::default()
    };

    send(world, Recipient::World { except: None }, notify);
    invite::settle(world, owner, outcome);
}

fn deadline_in(world: &World, secs: u32) -> UnixMillis {
    let now = world.resource::<WallClock>().now();
    now.saturating_add(Duration::from_secs(u64::from(secs)))
}

pub(crate) fn on_guest_reply_invite(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DraftGuestReplyInviteReq,
) -> DraftGuestReplyInviteRsp {
    let reply = MatchReply::from_agree(req.is_agree);
    let retcode = guest_reply(world, ctx.player, req.draft_id, Stage::Invite, reply);

    DraftGuestReplyInviteRsp {
        is_agree: req.is_agree,
        retcode: retcode.0,
        draft_id: req.draft_id,
        ..DraftGuestReplyInviteRsp::default()
    }
}

pub(crate) fn on_guest_reply_twice_confirm(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DraftGuestReplyTwiceConfirmReq,
) -> DraftGuestReplyTwiceConfirmRsp {
    let reply = MatchReply::from_agree(req.is_agree);
    let retcode = guest_reply(world, ctx.player, req.draft_id, Stage::TwiceConfirm, reply);

    DraftGuestReplyTwiceConfirmRsp {
        retcode: retcode.0,
        is_agree: req.is_agree,
        draft_id: req.draft_id,
        ..DraftGuestReplyTwiceConfirmRsp::default()
    }
}

/// A guest's answer to either round.
pub fn guest_reply(
    world: &mut World,
    guest: Entity,
    draft_id: u32,
    stage: Stage,
    reply: MatchReply,
) -> Retcode {
    let Some(uid) = world.get::<PlayerUid>(guest).map(|uid| uid.0) else {
        return Retcode::FAIL;
    };

    let host = world
        .get::<MatchFacts>(guest)
        .and_then(|facts| facts.world_host);
    let Some(owner) = invite::owner_of(world, host) else {
        return Retcode::FAIL;
    };

    let outcome = match record_reply(world, owner, uid, draft_id, stage, reply) {
        Ok(outcome) => outcome,
        Err(retcode) => return retcode,
    };

    announce_reply(world, uid, draft_id, stage, reply.is_agree());
    invite::settle(world, owner, outcome);

    Retcode::SUCC
}

/// Records the answer on the owner's invite, refused when it is late or names another round.
fn record_reply(
    world: &mut World,
    owner: Entity,
    uid: Uid,
    draft_id: u32,
    stage: Stage,
    reply: MatchReply,
) -> Result<InviteOutcome, Retcode> {
    let now = world.resource::<WallClock>().now();
    let mut invite = world
        .get_mut::<ActiveInvite>(owner)
        .expect("owner_of found the invite");
    if invite.id != draft_id || invite.stage != stage {
        return Err(Retcode::FAIL);
    }

    if now > invite.flow.deadline {
        return Err(match stage {
            Stage::Invite => Retcode::DRAFT_INVITE_OVER_TIME,
            Stage::TwiceConfirm => Retcode::DRAFT_TWICE_CONFIRM_OVER_TIMER,
        });
    }

    invite.flow.reply(uid, reply)
}

fn announce_reply(world: &mut World, uid: Uid, draft_id: u32, stage: Stage, is_agree: bool) {
    let recipient = Recipient::World { except: None };
    match stage {
        Stage::Invite => {
            let notify = DraftGuestReplyInviteNotify {
                guest_uid: uid.0,
                is_agree,
                draft_id,
                ..DraftGuestReplyInviteNotify::default()
            };
            send(world, recipient, notify);
        }
        Stage::TwiceConfirm => {
            let notify = DraftGuestReplyTwiceConfirmNotify {
                guest_uid: uid.0,
                draft_id,
                is_agree,
                ..DraftGuestReplyTwiceConfirmNotify::default()
            };
            send(world, recipient, notify);
        }
    }
}

/// Each round reports once every guest answered or the deadline passed.
pub(crate) fn on_outcome(world: &mut World, owner: Entity, outcome: InviteOutcome) {
    let Some(invite) = invite::finish(world, owner) else {
        return;
    };

    let draft_id = invite.id;
    let owner_uid = invite.flow.owner;
    let guests: Vec<Uid> = invite.flow.guests.keys().copied().collect();
    let is_all_agree = outcome == InviteOutcome::AllAgreed;
    let recipient = Recipient::World { except: None };

    match invite.stage {
        Stage::Invite => {
            let result = DraftInviteResultNotify {
                is_all_agree,
                draft_id,
                ..DraftInviteResultNotify::default()
            };

            send(world, recipient.clone(), result);
            if is_all_agree {
                move_to_positions(world, draft_id, owner_uid, &guests);
            }

            let twice = row(world, draft_id).is_some_and(|row| row.need_twice_confirm);
            match (is_all_agree, twice) {
                (true, true) => twice_confirm(world, owner, draft_id, invite.flow),
                (true, false) => run_exec(world, draft_id, owner_uid, guests),
                (false, _) => {}
            }
        }
        Stage::TwiceConfirm => {
            let result = DraftTwiceConfirmResultNotify {
                draft_id,
                is_all_agree,
                ..DraftTwiceConfirmResultNotify::default()
            };
            send(world, recipient, result);

            if is_all_agree {
                run_exec(world, draft_id, owner_uid, guests);
            }
        }
    }
}

/// The same guests, asked again.
fn twice_confirm(world: &mut World, owner: Entity, draft_id: u32, flow: InviteFlow) {
    let Some(twice_secs) = row(world, draft_id).map(|row| row.twice_confirm_secs) else {
        return;
    };

    let deadline = deadline_in(world, twice_secs);
    let invite = ActiveInvite {
        id: draft_id,
        stage: Stage::TwiceConfirm,
        flow: InviteFlow::new(flow.owner, flow.guests.into_keys(), deadline),
    };

    let outcome = invite.flow.outcome();
    invite::start(world, owner, invite);

    let notify = DraftOwnerTwiceConfirmNotify {
        twice_confirm_deadline_time: secs(deadline),
        draft_id,
        ..DraftOwnerTwiceConfirmNotify::default()
    };

    send(world, Recipient::World { except: None }, notify);
    invite::settle(world, owner, outcome);
}

/// Skips execs that place their players themselves.
///
/// Only `Gallery` runs here.
fn move_to_positions(world: &mut World, draft_id: u32, host: Uid, guests: &[Uid]) {
    let Some(row) = row(world, draft_id) else {
        return;
    };

    if DraftExec::of(row) != DraftExec::Gallery {
        return;
    }

    let move_players = MoveToDraftPositions {
        host,
        draft_id,
        players: present(world, host, guests.iter().copied()),
        positions: row.transfer_config.clone(),
    };

    request(world, move_players);
}

fn run_exec(world: &mut World, draft_id: u32, host: Uid, guests: Vec<Uid>) {
    let Some(row) = row(world, draft_id) else {
        return;
    };
    let exec = RunDraftExec {
        host,
        draft_id,
        exec: DraftExec::of(row),
        param: row.param,
        players: present(world, host, guests),
    };
    request(world, exec);
}

/// The host, then the guests still in this world.
///
/// One who left since its answer is left out.
fn present(world: &World, host: Uid, guests: impl IntoIterator<Item = Uid>) -> Vec<Uid> {
    let index = world.resource::<PlayerIndex>();
    let guests = guests
        .into_iter()
        .filter(|&guest| index.get(guest).is_some());

    std::iter::once(host).chain(guests).collect()
}

fn row(world: &World, draft_id: u32) -> Option<&DraftRow> {
    world
        .resource::<GameData>()
        .0
        .dungeon()
        .drafts
        .get(draft_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn start_draft(harness: &mut Harness, draft_id: u32) -> DraftOwnerStartInviteRsp {
        let ctx = harness.ctx(harness.host, HOST);
        let req = DraftOwnerStartInviteReq { draft_id, ..DraftOwnerStartInviteReq::default() };
        let rsp = on_owner_start(&mut harness.world, &ctx, req);
        harness.settle();

        rsp
    }

    fn reply(harness: &mut Harness, stage: Stage, reply: MatchReply) -> Retcode {
        let guest = harness.guest;
        let retcode = guest_reply(&mut harness.world, guest, GALLERY_DRAFT, stage, reply);
        harness.settle();

        retcode
    }

    #[test]
    fn a_draft_below_min_players_is_refused() {
        let mut harness = Harness::host_with_guest();

        let rsp = start_draft(&mut harness, THREE_PLAYER_DRAFT);

        assert_eq!(rsp.retcode, Retcode::DRAFT_PLAYER_NOT_ENOUGH.0);
        assert!(harness.world.get::<ActiveInvite>(harness.host).is_none());
    }

    #[test]
    fn a_lone_owner_runs_the_draft_at_once_without_invites() {
        let mut harness = Harness::alone();

        let rsp = start_draft(&mut harness, GALLERY_DRAFT);

        assert_eq!(rsp.retcode, 0);
        assert!(harness.sent().is_empty());
        let drafts = harness.captured().drafts;
        assert_eq!(drafts.len(), 1);
        assert_eq!(
            (drafts[0].host, drafts[0].players.clone()),
            (HOST, vec![HOST])
        );
        assert!(harness.world.get::<ActiveInvite>(harness.host).is_none());
    }

    #[test]
    fn a_lone_owner_is_moved_to_the_draft_positions() {
        let mut harness = Harness::alone();
        start_draft(&mut harness, GALLERY_DRAFT);
        let expected = MoveToDraftPositions {
            host: HOST,
            draft_id: GALLERY_DRAFT,
            players: vec![HOST],
            positions: vec![DraftPosition {
                group_id: open_shen_types::GroupId(133003788),
                config_id: 788171,
            }],
        };
        assert_eq!(harness.captured().moves, [expected]);
    }

    #[test]
    fn an_autostart_gallery_is_refused_until_it_has_an_executor() {
        let mut harness = Harness::alone();

        let rsp = start_draft(&mut harness, AUTOSTART_DRAFT);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        let captured = harness.captured();
        assert!(captured.moves.is_empty());
        assert!(captured.drafts.is_empty());
    }

    #[test]
    fn a_lone_owner_in_a_dungeon_is_refused() {
        let mut harness = Harness::alone();
        harness.facts_mut(harness.host).in_dungeon = true;

        let rsp = start_draft(&mut harness, GALLERY_DRAFT);

        assert_eq!(rsp.retcode, Retcode::DRAFT_INCORRECT_SCENE.0);
        assert!(harness.captured().drafts.is_empty());
    }

    #[test]
    fn an_activity_exec_is_refused_as_closed() {
        let mut harness = Harness::host_with_guest();

        let rsp = start_draft(&mut harness, ACTIVITY_DRAFT);

        assert_eq!(rsp.retcode, Retcode::ACTIVITY_CLOSE.0);
    }

    #[test]
    fn a_guest_in_a_dungeon_is_named_in_the_refusal() {
        let mut harness = Harness::host_with_guest();
        harness.facts_mut(harness.guest).in_dungeon = true;

        let rsp = start_draft(&mut harness, GALLERY_DRAFT);

        assert_eq!(rsp.retcode, Retcode::DRAFT_GUEST_NOT_IN_DRAFT_SCENE.0);
        assert_eq!(rsp.wrong_uid, GUEST.0);
    }

    #[test]
    fn a_second_draft_while_one_runs_is_refused() {
        let mut harness = Harness::host_with_guest();
        start_draft(&mut harness, GALLERY_DRAFT);

        let rsp = start_draft(&mut harness, GALLERY_DRAFT);

        assert_eq!(rsp.retcode, Retcode::DRAFT_HAS_ACTIVE_DRAFT.0);
    }

    #[test]
    fn two_agreed_rounds_push_one_draft_exec() {
        let mut harness = Harness::host_with_guest();
        let rsp = start_draft(&mut harness, GALLERY_DRAFT);
        assert_eq!(rsp.retcode, 0);
        let invite = harness.sent_of::<DraftOwnerInviteNotify>();
        assert_eq!(invite[0].invite_deadline_time, (NOW.0 / 1000) as u32 + 20);

        assert_eq!(
            reply(&mut harness, Stage::Invite, MatchReply::Agree),
            Retcode::SUCC
        );
        let sent = harness.sent();
        assert!(DraftGuestReplyInviteNotify::try_from(sent[0].clone()).is_ok());
        let result = DraftInviteResultNotify::try_from(sent[1].clone()).unwrap();
        assert!(result.is_all_agree);
        let twice = DraftOwnerTwiceConfirmNotify::try_from(sent[2].clone()).unwrap();
        assert_eq!(
            twice.twice_confirm_deadline_time,
            (NOW.0 / 1000) as u32 + 15
        );
        assert!(harness.captured().drafts.is_empty());
        assert_eq!(
            reply(&mut harness, Stage::TwiceConfirm, MatchReply::Agree),
            Retcode::SUCC
        );

        let results = harness.sent_of::<DraftTwiceConfirmResultNotify>();
        assert!(results[0].is_all_agree);
        let exec = RunDraftExec {
            host: HOST,
            draft_id: GALLERY_DRAFT,
            exec: DraftExec::Gallery,
            param: 1001,
            players: vec![HOST, GUEST],
        };

        assert_eq!(harness.captured().drafts, [exec]);
        assert!(harness.world.get::<ActiveInvite>(harness.host).is_none());
    }

    #[test]
    fn a_refused_invite_ends_the_draft_unagreed() {
        let mut harness = Harness::host_with_guest();
        start_draft(&mut harness, GALLERY_DRAFT);
        harness.sent();

        reply(&mut harness, Stage::Invite, MatchReply::Refuse);

        let results = harness.sent_of::<DraftInviteResultNotify>();
        assert!(!results[0].is_all_agree);
        assert!(harness.world.get::<ActiveInvite>(harness.host).is_none());
        assert!(harness.captured().moves.is_empty());
    }

    #[test]
    fn an_agreed_invite_moves_everyone_before_the_second_round() {
        let mut harness = Harness::host_with_guest();
        start_draft(&mut harness, GALLERY_DRAFT);
        assert!(harness.captured().moves.is_empty());

        reply(&mut harness, Stage::Invite, MatchReply::Agree);
        let captured = harness.captured();
        assert_eq!(captured.moves.len(), 1);
        assert_eq!(captured.moves[0].players, [HOST, GUEST]);
        assert!(captured.drafts.is_empty());

        reply(&mut harness, Stage::TwiceConfirm, MatchReply::Agree);
        let captured = harness.captured();
        assert!(captured.moves.is_empty());
        assert_eq!(captured.drafts.len(), 1);
    }

    #[test]
    fn a_reply_past_the_deadline_or_in_the_wrong_round_is_refused() {
        let mut harness = Harness::host_with_guest();
        start_draft(&mut harness, GALLERY_DRAFT);

        let early = reply(&mut harness, Stage::TwiceConfirm, MatchReply::Agree);
        harness.set_now(UnixMillis(NOW.0 + 20_001));
        let late = reply(&mut harness, Stage::Invite, MatchReply::Agree);

        assert_eq!(early, Retcode::FAIL);
        assert_eq!(late, Retcode::DRAFT_INVITE_OVER_TIME);
    }

    #[test]
    fn the_invite_deadline_ends_the_draft_unagreed() {
        let mut harness = Harness::host_with_guest();
        start_draft(&mut harness, GALLERY_DRAFT);
        harness.sent();

        harness.advance(Duration::from_secs(20));

        let results = harness.sent_of::<DraftInviteResultNotify>();
        assert!(!results[0].is_all_agree);
        assert!(harness.world.get::<ActiveInvite>(harness.host).is_none());
    }

    #[test]
    fn a_guest_leaving_refuses_its_invite() {
        let mut harness = Harness::host_with_guest();
        start_draft(&mut harness, GALLERY_DRAFT);
        harness.sent();

        crate::match_state::on_member_left(&mut harness.world, HOST, GUEST);
        harness.settle();

        let results = harness.sent_of::<DraftInviteResultNotify>();
        assert!(!results[0].is_all_agree);
    }

    #[test]
    fn an_island_party_autostart_gallery_is_refused_as_closed() {
        let mut harness = Harness::host_with_guest();

        let rsp = start_draft(&mut harness, ISLAND_PARTY_DRAFT);

        assert_eq!(rsp.retcode, Retcode::ACTIVITY_CLOSE.0);
    }

    #[test]
    fn a_draft_without_a_second_round_runs_once_the_invite_is_agreed() {
        let mut harness = Harness::host_with_guest();
        start_draft(&mut harness, ONE_ROUND_DRAFT);
        harness.sent();

        let guest = harness.guest;
        let agree = MatchReply::Agree;
        guest_reply(
            &mut harness.world,
            guest,
            ONE_ROUND_DRAFT,
            Stage::Invite,
            agree,
        );
        harness.settle();

        let sent = harness.sent();
        assert!(
            DraftInviteResultNotify::try_from(sent[1].clone())
                .unwrap()
                .is_all_agree
        );
        assert_eq!(sent.len(), 2);
        let drafts = harness.captured().drafts;
        assert_eq!(drafts[0].players, [HOST, GUEST]);
        assert!(harness.world.get::<ActiveInvite>(harness.host).is_none());
    }

    #[test]
    fn a_draft_exec_leaves_out_a_player_no_longer_in_the_world() {
        let mut harness = Harness::host_with_guest();

        run_exec(&mut harness.world, GALLERY_DRAFT, HOST, vec![GUEST, OTHER]);
        harness.settle();

        assert_eq!(harness.captured().drafts[0].players, [HOST, GUEST]);
    }

    #[test]
    fn only_the_gallery_execs_are_run_here() {
        let row = |exec: &str, exec_sub_type: &str| DraftRow {
            exec: exec.to_owned(),
            exec_sub_type: exec_sub_type.to_owned(),
            ..DraftRow::default()
        };

        let gallery = DraftExec::of(&row("DRAFT_EXEC_GALLERY", ""));
        let autostart = DraftExec::of(&row("DRAFT_EXEC_AUTOSTART_GALLERY", ""));
        let island = row(
            "DRAFT_EXEC_AUTOSTART_GALLERY",
            "DRAFT_EXEC_SUB_ISLAND_PARTY",
        );
        let brick_breaker = DraftExec::of(&row("DRAFT_EXEC_BRICK_BREAKER", ""));

        assert_eq!(gallery, DraftExec::Gallery);
        assert_eq!(autostart, DraftExec::AutostartGallery);
        assert_eq!(DraftExec::of(&island), DraftExec::Activity);
        assert_eq!(brick_breaker, DraftExec::Activity);
    }
}
