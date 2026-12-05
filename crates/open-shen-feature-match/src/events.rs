//! Multi's match pushes, one `on_match_event` call per `MatchResultNotify`.

use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::player_match_agreed_result_notify::Reason;
use open_shen_proto::game::{
    GCGMatchInfo, GeneralMatchInfo, MatchPlayerInfo, MatchReason, OnlinePlayerInfo,
    PlayerGCGMatchConfirmNotify, PlayerGCGMatchDismissNotify, PlayerGeneralMatchConfirmNotify,
    PlayerGeneralMatchDismissNotify, PlayerMatchAgreedResultNotify, PlayerMatchSuccNotify,
    ProfilePicture,
};
use open_shen_types::{Uid, UnixMillis};
use tracing::debug;

use crate::join::{self, JoinHostWorld, StartMatchedPlay};
use crate::match_state::{self, Confirming, MatchState, MatchTarget, RemoveReason, secs};
use crate::request::MatchPlayer;

/// The AI seat's picture when its match row lists none: Lumine, in official match 1's list.
const FALLBACK_AI_PICTURE: u32 = 10_000_007;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchEvent {
    Host,
    GuestOffered {
        host: Uid,
        deadline: UnixMillis,
    },
    GuestAgreed {
        host: Uid,
        guest: Uid,
    },
    /// `param`: multi's draw from the params the team's units share; `ai_seat`: a card game's AI.
    TeamConfirm {
        deadline: UnixMillis,
        members: Vec<MatchPlayer>,
        param: u32,
        ai_seat: bool,
    },
    /// Every member agreed so far; 0 is a card game's AI seat.
    Agreed {
        agreed: Vec<Uid>,
    },
    /// `uids` did not agree; `requeued` says whether this player is back in the pool.
    Dismissed {
        reason: RemoveReason,
        uids: Vec<Uid>,
        requeued: bool,
    },
    TeamFormed {
        members: Vec<Uid>,
    },
    Removed {
        reason: RemoveReason,
    },
    Requeued,
}

/// An event for a uid not in this world, or one that does not fit its state, is dropped.
pub fn on_match_event(world: &mut World, uid: Uid, event: MatchEvent) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        debug!("match event {event:?} for {uid}, who is not in this world");
        return;
    };
    let mut state = world.get::<MatchState>(player).cloned().unwrap_or_default();
    if let MatchState::Starting { target, params } = &state
        && matches!(event, MatchEvent::Host | MatchEvent::GuestOffered { .. })
    {
        state = queue_early(world, player, *target, params.clone());
    }

    match (state, event) {
        (
            MatchState::Queued {
                target,
                begin,
                estimate,
                ..
            },
            MatchEvent::Host,
        ) => {
            let hosting = MatchState::Hosting {
                target,
                begin,
                estimate,
                guests: Default::default(),
            };
            world.entity_mut(player).insert(hosting);
            match_state::broadcast_info(world, player);
            join::on_host(world, uid, target);
        }
        (
            MatchState::Queued {
                target,
                params,
                estimate,
                ..
            },
            MatchEvent::GuestOffered { host, deadline },
        ) => {
            let confirming = Confirming {
                target,
                params,
                host: Some(host),
                deadline,
                reply: None,
                agreed: Default::default(),
                estimate,
                members: Vec::new(),
            };
            offer(world, player, uid, confirming);
        }
        (MatchState::Confirming(confirming), MatchEvent::GuestAgreed { host, guest })
            if guest == uid && confirming.host == Some(host) =>
        {
            leave_for_host(world, player, uid, confirming.target, host);
        }
        (MatchState::Hosting { .. }, MatchEvent::GuestAgreed { host, guest }) if host == uid => {
            if let Some(MatchState::Hosting { guests, .. }) =
                world.get_mut::<MatchState>(player).as_deref_mut()
            {
                guests.insert(guest);
            }
        }
        (
            MatchState::Queued {
                target,
                params,
                estimate,
                ..
            },
            MatchEvent::TeamConfirm {
                deadline,
                members,
                param,
                ai_seat,
            },
        ) if is_team(target) => {
            let confirming = Confirming {
                target: drawn(target, param),
                params,
                host: None,
                deadline,
                reply: None,
                agreed: Default::default(),
                estimate,
                members,
            };
            let ai = ai_seat.then(|| ai_seat_info(world, target));
            team_confirm(world, player, confirming, ai);
        }
        (MatchState::Confirming(confirming), MatchEvent::Agreed { agreed })
            if is_team(confirming.target) =>
        {
            relay_agrees(world, player, uid, confirming, &agreed);
        }
        (
            MatchState::Confirming(confirming),
            MatchEvent::Dismissed {
                reason,
                uids,
                requeued,
            },
        ) if is_team(confirming.target) => {
            dismiss(world, player, uid, confirming, reason, &uids, requeued);
        }
        (MatchState::Confirming(confirming), MatchEvent::TeamFormed { members })
            if is_team(confirming.target) =>
        {
            formed(world, player, uid, confirming, members);
        }
        (MatchState::Confirming(confirming), MatchEvent::Requeued) => {
            requeue(world, player, confirming);
        }
        (state, MatchEvent::Removed { reason }) if !state.is_idle() => {
            removed(world, player, reason);
        }
        (state, event) => debug!("match event {event:?} for {uid} in {state:?}, dropped"),
    }
}

/// A push that beat multi's add reply; the reply only fills in the estimate.
fn queue_early(
    world: &mut World,
    player: Entity,
    target: MatchTarget,
    params: Vec<u32>,
) -> MatchState {
    let begin = world.resource::<WallClock>().now();
    let queued = MatchState::Queued {
        target,
        params,
        begin,
        estimate: Duration::ZERO,
    };
    world.entity_mut(player).insert(queued.clone());
    join::start_sync(world, player);

    queued
}

fn is_team(target: MatchTarget) -> bool {
    matches!(
        target,
        MatchTarget::General { .. } | MatchTarget::Gcg { .. }
    )
}

/// Official `onGuestUnitMatchSuccNotify`: a single player's confirm prompt for `host`.
fn offer(world: &mut World, player: Entity, uid: Uid, confirming: Confirming) {
    let mut succ = succ_notify(confirming.target, confirming.deadline);
    succ.host_uid = confirming.host.map_or(0, |host| host.0);
    world
        .entity_mut(player)
        .insert(MatchState::Confirming(confirming));

    send(world, Recipient::Player(uid), succ);
}

fn succ_notify(target: MatchTarget, deadline: UnixMillis) -> PlayerMatchSuccNotify {
    let info = target.info(&[]);
    PlayerMatchSuccNotify {
        match_type: info.match_type,
        dungeon_id: info.dungeon_id,
        mp_play_id: info.mp_play_id,
        confirm_end_time: secs(deadline),
        ..PlayerMatchSuccNotify::default()
    }
}

/// The guest agreed and its host took it: 033 checks the guest, then answers and moves it.
fn leave_for_host(world: &mut World, player: Entity, uid: Uid, target: MatchTarget, host: Uid) {
    match_state::finish_matched(world, player);
    let join = JoinHostWorld {
        uid,
        host,
        match_type: target.match_type(),
    };
    request(world, join);
}

/// Official `GeneralMatchTeam::onMatchSucc`: the team's draw replaces a general start's param.
fn drawn(target: MatchTarget, param: u32) -> MatchTarget {
    match target {
        MatchTarget::General { match_id, .. } => MatchTarget::General { match_id, param },
        other => other,
    }
}

/// Official `GCGMatchTeam::notifyMatchSuccToAll` and its general twin.
fn team_confirm(
    world: &mut World,
    player: Entity,
    confirming: Confirming,
    ai: Option<MatchPlayerInfo>,
) {
    let Confirming {
        target,
        deadline,
        ref members,
        ..
    } = confirming;
    let mut player_list: Vec<_> = members
        .iter()
        .map(|member| MatchPlayerInfo {
            player_info: Some(member.to_online()),
            is_agreed: false,
            ..MatchPlayerInfo::default()
        })
        .collect();
    // The 7.2 client opens the prompt only on two seats, so a lone player needs the AI listed.
    player_list.extend(ai);

    let mut succ = succ_notify(target, deadline);
    succ.host_uid = members.first().map_or(0, |member| member.uid.0);
    match target {
        MatchTarget::General { match_id, param } => {
            succ.general_match_info = Some(GeneralMatchInfo {
                player_list,
                match_param: param,
                match_id,
                ..GeneralMatchInfo::default()
            });
        }
        _ => {
            succ.gcg_match_info = Some(GCGMatchInfo {
                player_list,
                ..GCGMatchInfo::default()
            });
        }
    }
    let uid = world.get::<PlayerUid>(player).map_or(Uid(0), |uid| uid.0);
    send(world, Recipient::Player(uid), succ);

    world
        .entity_mut(player)
        .insert(MatchState::Confirming(confirming));
}

/// Official `ai_info_`: a public-server `getMatchAIRandomName` and a match row AI picture, uid 0.
fn ai_seat_info(world: &mut World, target: MatchTarget) -> MatchPlayerInfo {
    let data = Arc::clone(&world.resource::<GameData>().0);
    let tables = data.try_gcg();
    let names: Vec<&str> = tables
        .iter()
        .flat_map(|tables| &tables.match_names)
        .filter(|row| !row.is_internal_server)
        .map(|row| row.name.as_str())
        .collect();
    let row = match target {
        MatchTarget::Gcg { match_id } => tables.and_then(|tables| tables.matches.get(match_id)),
        _ => None,
    };
    let pictures = row.map_or(&[][..], |row| row.ai_profile_pictrue_list.as_slice());

    let mut rng = world.resource_mut::<WorldRng>();
    let nickname = pick(&mut rng, &names).map_or_else(String::new, |name| (*name).to_owned());
    let avatar_id = pick(&mut rng, pictures).map_or(FALLBACK_AI_PICTURE, |id| *id);

    let picture = ProfilePicture {
        avatar_id,
        ..ProfilePicture::default()
    };
    let info = OnlinePlayerInfo {
        nickname,
        profile_picture: Some(picture),
        ..OnlinePlayerInfo::default()
    };

    MatchPlayerInfo {
        player_info: Some(info),
        is_agreed: false,
        ..MatchPlayerInfo::default()
    }
}

fn pick<'a, T>(rng: &mut WorldRng, items: &'a [T]) -> Option<&'a T> {
    let index = rng.below(u32::try_from(items.len()).ok()?);
    items.get(usize::try_from(index).ok()?)
}

/// One confirm notify per agree this player has not seen yet.
fn relay_agrees(
    world: &mut World,
    player: Entity,
    uid: Uid,
    mut confirming: Confirming,
    agreed: &[Uid],
) {
    for &member in agreed {
        if confirming.agreed.insert(member) {
            send_confirm(world, uid, confirming.target, member, true);
        }
    }
    world
        .entity_mut(player)
        .insert(MatchState::Confirming(confirming));
}

/// Official `confirmGuestUnit`: every member hears each answer, a refusal too.
fn send_confirm(world: &mut World, uid: Uid, target: MatchTarget, member: Uid, is_agree: bool) {
    let match_id = target.match_id();
    if let MatchTarget::General { .. } = target {
        let notify = PlayerGeneralMatchConfirmNotify {
            is_agree,
            uid: member.0,
            match_id,
            ..PlayerGeneralMatchConfirmNotify::default()
        };
        send(world, Recipient::Player(uid), notify);
    } else {
        let notify = PlayerGCGMatchConfirmNotify {
            is_agree,
            uid: member.0,
            match_id,
            ..PlayerGCGMatchConfirmNotify::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
}

/// Who said no: a timeout, a sync loss or a cancel dismisses without an answer.
fn refusers(reason: RemoveReason, uids: &[Uid]) -> &[Uid] {
    match reason {
        RemoveReason::Refused => uids,
        _ => &[],
    }
}

/// Official `onTeamDismiss` reasons: refusals and every `removeMatchUnit` read `PLAYER_CANCEL`.
fn dismiss_reason(reason: RemoveReason) -> MatchReason {
    match reason {
        RemoveReason::ConfirmTimeout => MatchReason::CONFIRM_TIMEOUT,
        _ => MatchReason::PLAYER_CANCEL,
    }
}

/// Official `removeMatchUnit` erases the member before `onTeamDismiss`, so it hears none.
fn hears_dismiss(reason: RemoveReason, requeued: bool) -> bool {
    requeued || matches!(reason, RemoveReason::Refused | RemoveReason::ConfirmTimeout)
}

/// Official `onTeamDismiss`, after the refusers' confirm notifies.
fn dismiss(
    world: &mut World,
    player: Entity,
    uid: Uid,
    confirming: Confirming,
    reason: RemoveReason,
    uids: &[Uid],
    requeued: bool,
) {
    for &member in refusers(reason, uids) {
        send_confirm(world, uid, confirming.target, member, false);
    }
    if hears_dismiss(reason, requeued) {
        send_dismiss(world, uid, confirming.target, reason, uids);
    }

    if requeued {
        requeue(world, player, confirming);
    } else {
        removed(world, player, reason);
    }
}

fn send_dismiss(
    world: &mut World,
    uid: Uid,
    target: MatchTarget,
    reason: RemoveReason,
    uids: &[Uid],
) {
    let match_id = target.match_id();
    let uid_list = uids.iter().map(|uid| uid.0).collect();
    let match_reason = dismiss_reason(reason);
    if let MatchTarget::General { .. } = target {
        let notify = PlayerGeneralMatchDismissNotify {
            uid_list,
            match_id,
            reason: match_reason,
            ..PlayerGeneralMatchDismissNotify::default()
        };
        send(world, Recipient::Player(uid), notify);
    } else {
        let notify = PlayerGCGMatchDismissNotify {
            uid_list,
            match_id,
            reason: match_reason,
            ..PlayerGCGMatchDismissNotify::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
}

fn requeue(world: &mut World, player: Entity, confirming: Confirming) {
    let begin = world.resource::<WallClock>().now();
    let queued = MatchState::Queued {
        target: confirming.target,
        params: confirming.params,
        begin,
        estimate: confirming.estimate,
    };
    world.entity_mut(player).insert(queued);
    match_state::broadcast_info(world, player);
}

/// Official `onMatchUnitRemovedNotify`; a refusal brings no ban, as official only punishes plays.
fn removed(world: &mut World, player: Entity, reason: RemoveReason) {
    match_state::stop(world, player, reason.match_reason());
}

/// A team that all agreed: a card game team stops; a general team's first member starts play.
fn formed(world: &mut World, player: Entity, uid: Uid, confirming: Confirming, members: Vec<Uid>) {
    let target = confirming.target;
    // Official card game teams get no agreed result, which the 7.2 client answers with a join.
    if let MatchTarget::Gcg { .. } = target {
        match_state::stop(world, player, MatchReason::PLAYER_CONFIRM);
        return;
    }

    match_state::finish_matched(world, player);

    let result = PlayerMatchAgreedResultNotify {
        match_type: target.match_type(),
        target_uid: members.first().map_or(0, |host| host.0),
        reason: Reason::SUCC,
        ..PlayerMatchAgreedResultNotify::default()
    };
    send(world, Recipient::Player(uid), result);

    if members.first() != Some(&uid) {
        return;
    }
    join::pre_approve(world, uid, members[1..].to_vec());
    let play = StartMatchedPlay {
        host: uid,
        target,
        members,
        players: confirming.members,
    };
    request(world, play);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{MatchType, MpSettingType, PlayerMatchStopNotify};
    use open_shen_resources::{GcgMatchNameRow, GcgMatchRow, GcgTables, Table};

    use super::*;
    use crate::join::{PreApproveGuests, SYNC_PERIOD, SetWorldMpMode};
    use crate::request::{MultiReply, on_match_reply};
    use crate::testing::*;

    const DEADLINE: UnixMillis = UnixMillis(NOW.0 + 30_000);

    fn general() -> MatchTarget {
        MatchTarget::General {
            match_id: GENERAL,
            param: 0,
        }
    }

    fn gcg() -> MatchTarget {
        MatchTarget::Gcg { match_id: GENERAL }
    }

    fn members() -> Vec<MatchPlayer> {
        [HOST, OTHER]
            .map(|uid| MatchPlayer {
                uid,
                nickname: format!("{}", uid.0),
                ..MatchPlayer::default()
            })
            .into()
    }

    fn team_confirm() -> MatchEvent {
        MatchEvent::TeamConfirm {
            deadline: DEADLINE,
            members: members(),
            param: 0,
            ai_seat: false,
        }
    }

    #[test]
    fn a_guest_offer_outside_queued_is_ignored() {
        let mut harness = Harness::alone();
        let offer = MatchEvent::GuestOffered {
            host: OTHER,
            deadline: DEADLINE,
        };

        on_match_event(&mut harness.world, HOST, offer);
        harness.settle();

        assert_eq!(harness.state(), MatchState::Idle);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_guest_offer_opens_the_confirm_prompt() {
        let mut harness = Harness::alone();
        harness.set_state(queued(DUNGEON));
        let offer = MatchEvent::GuestOffered {
            host: OTHER,
            deadline: DEADLINE,
        };

        on_match_event(&mut harness.world, HOST, offer);
        harness.settle();

        let MatchState::Confirming(confirming) = harness.state() else {
            panic!("confirming");
        };
        assert_eq!(
            (confirming.host, confirming.deadline),
            (Some(OTHER), DEADLINE)
        );
        let succ = harness.sent_of::<PlayerMatchSuccNotify>();
        assert_eq!((succ[0].host_uid, succ[0].dungeon_id), (OTHER.0, DUNGEON.0));
        assert_eq!(succ[0].confirm_end_time, (DEADLINE.0 / 1000) as u32);
    }

    #[test]
    fn requeued_returns_a_confirming_guest_to_queued() {
        let mut harness = Harness::alone();
        harness.set_state(offered(DUNGEON, OTHER));

        on_match_event(&mut harness.world, HOST, MatchEvent::Requeued);
        harness.settle();

        assert!(matches!(harness.state(), MatchState::Queued { begin, .. } if begin == NOW));
        assert_eq!(
            harness
                .sent_of::<open_shen_proto::game::PlayerMatchInfoNotify>()
                .len(),
            1
        );
    }

    #[test]
    fn a_requeued_general_member_lists_its_units_params_not_the_dismissed_draw() {
        let mut harness = Harness::alone();
        let queued = MatchState::Queued {
            target: general(),
            params: vec![1_001_039, 1_001_040],
            begin: NOW,
            estimate: Duration::from_secs(60),
        };
        harness.set_state(queued);
        let confirm = MatchEvent::TeamConfirm {
            deadline: DEADLINE,
            members: members(),
            param: 1_001_040,
            ai_seat: false,
        };

        on_match_event(&mut harness.world, HOST, confirm);
        on_match_event(&mut harness.world, HOST, MatchEvent::Requeued);
        harness.settle();

        let info = harness.sent_of::<open_shen_proto::game::PlayerMatchInfoNotify>();
        assert_eq!(info[0].match_param_list, [1_001_039, 1_001_040]);
    }

    #[test]
    fn a_host_event_moves_queued_to_hosting() {
        let mut harness = Harness::alone();
        harness.set_state(queued(DUNGEON));

        on_match_event(&mut harness.world, HOST, MatchEvent::Host);
        harness.settle();

        assert!(matches!(harness.state(), MatchState::Hosting { .. }));
        let info = harness.sent_of::<open_shen_proto::game::PlayerMatchInfoNotify>();
        assert_eq!(info[0].host_uid, HOST.0);
    }

    #[test]
    fn a_host_push_before_the_add_reply_hosts_and_takes_the_late_estimate() {
        let mut harness = Harness::alone();
        let target = MatchTarget::Dungeon(DUNGEON);
        harness.set_state(MatchState::Starting {
            target,
            params: Vec::new(),
        });

        on_match_event(&mut harness.world, HOST, MatchEvent::Host);
        harness.settle();
        assert!(matches!(harness.state(), MatchState::Hosting { begin, .. } if begin == NOW));
        assert!(harness.captured().mp_modes.is_empty());
        harness.sent();
        let estimate = Duration::from_secs(90);
        on_match_reply(&mut harness.world, HOST, MultiReply::Started { estimate });
        harness.settle();
        harness.advance(SYNC_PERIOD);

        let MatchState::Hosting { estimate: held, .. } = harness.state() else {
            panic!("hosting");
        };
        assert_eq!(held, estimate);
        let info = harness.sent_of::<open_shen_proto::game::PlayerMatchInfoNotify>();
        assert_eq!(
            (info[0].host_uid, info[0].estimate_match_cost_time),
            (HOST.0, 90)
        );
        assert_eq!(harness.captured().syncs.len(), 1);
    }

    #[test]
    fn a_guest_offer_before_the_add_reply_opens_the_prompt_and_takes_the_late_estimate() {
        let mut harness = Harness::alone();
        let target = MatchTarget::Dungeon(DUNGEON);
        harness.set_state(MatchState::Starting {
            target,
            params: Vec::new(),
        });
        let offer = MatchEvent::GuestOffered {
            host: OTHER,
            deadline: DEADLINE,
        };

        on_match_event(&mut harness.world, HOST, offer);
        let estimate = Duration::from_secs(90);
        on_match_reply(&mut harness.world, HOST, MultiReply::Started { estimate });
        harness.settle();

        let MatchState::Confirming(confirming) = harness.state() else {
            panic!("confirming");
        };
        assert_eq!(
            (confirming.host, confirming.estimate),
            (Some(OTHER), estimate)
        );
        let succ = harness.sent_of::<PlayerMatchSuccNotify>();
        assert_eq!(succ[0].host_uid, OTHER.0);
    }

    #[test]
    fn a_dungeon_host_with_company_turns_its_world_multiplayer() {
        let mut harness = Harness::host_with_guest();
        harness.set_state(queued(DUNGEON));

        on_match_event(&mut harness.world, HOST, MatchEvent::Host);
        harness.settle();

        assert_eq!(harness.captured().mp_modes, [SetWorldMpMode { host: HOST }]);
    }

    #[test]
    fn a_lone_dungeon_host_keeps_its_world_single() {
        let mut harness = Harness::alone();
        harness.set_state(queued(DUNGEON));

        on_match_event(&mut harness.world, HOST, MatchEvent::Host);
        harness.settle();

        assert!(harness.captured().mp_modes.is_empty());
    }

    #[test]
    fn each_agreed_guest_is_noted_on_its_way_without_a_pre_approval() {
        let mut harness = Harness::alone();
        harness.set_state(hosting(DUNGEON));
        let agreed = |guest| MatchEvent::GuestAgreed { host: HOST, guest };

        on_match_event(&mut harness.world, HOST, agreed(GUEST));
        on_match_event(&mut harness.world, HOST, agreed(OTHER));
        harness.settle();

        assert!(harness.captured().approvals.is_empty());
        let MatchState::Hosting { guests, .. } = harness.state() else {
            panic!("hosting");
        };
        assert_eq!(guests.into_iter().collect::<Vec<_>>(), [GUEST, OTHER]);
    }

    #[test]
    fn a_guest_pushes_a_join_for_its_host() {
        let mut harness = Harness::alone();
        harness.set_state(offered(DUNGEON, OTHER));
        let agreed = MatchEvent::GuestAgreed {
            host: OTHER,
            guest: HOST,
        };

        on_match_event(&mut harness.world, HOST, agreed);
        harness.settle();

        assert_eq!(harness.state(), MatchState::Idle);
        let joins = harness.captured().joins;
        let join = JoinHostWorld {
            uid: HOST,
            host: OTHER,
            match_type: MatchType::DUNGEON,
        };
        assert_eq!(joins, [join]);
        let result = harness.sent_of::<open_shen_proto::game::PlayerMatchAgreedResultNotify>();
        assert!(result.is_empty());
    }

    #[test]
    fn an_agreed_guest_and_a_formed_general_team_close_the_world_again() {
        let mut guest = Harness::alone();
        guest.set_state(offered(DUNGEON, OTHER));
        let mut team = Harness::alone();
        team.set_state(queued_for(general()));
        on_match_event(&mut team.world, HOST, team_confirm());
        for harness in [&mut guest, &mut team] {
            let host = harness.host;
            match_state::set_enter_setting(&mut harness.world, host, MpSettingType::ENTER_FREELY);
        }

        let agreed = MatchEvent::GuestAgreed {
            host: OTHER,
            guest: HOST,
        };
        on_match_event(&mut guest.world, HOST, agreed);
        let formed = MatchEvent::TeamFormed {
            members: vec![HOST, OTHER],
        };
        on_match_event(&mut team.world, HOST, formed);

        assert_eq!(guest.enter_setting(), MpSettingType::ENTER_AFTER_APPLY);
        assert_eq!(team.enter_setting(), MpSettingType::ENTER_AFTER_APPLY);
    }

    #[test]
    fn removed_stops_the_match_with_its_reason() {
        let mut harness = Harness::alone();
        harness.set_state(hosting(DUNGEON));

        let removed = MatchEvent::Removed {
            reason: RemoveReason::Finished,
        };
        on_match_event(&mut harness.world, HOST, removed);
        harness.settle();

        assert_eq!(harness.state(), MatchState::Idle);
        let stops = harness.sent_of::<PlayerMatchStopNotify>();
        assert_eq!(stops[0].reason, MatchReason::FINISH);
    }

    #[test]
    fn a_card_game_team_confirm_lists_every_member_in_gcg_match_info() {
        let mut harness = Harness::alone();
        harness.set_state(queued_for(gcg()));

        on_match_event(&mut harness.world, HOST, team_confirm());
        harness.settle();

        let succ = harness.sent_of::<PlayerMatchSuccNotify>();
        assert_eq!(succ[0].match_type, MatchType::GCG);
        let info = succ[0].gcg_match_info.clone().unwrap();
        let uids: Vec<_> = info
            .player_list
            .iter()
            .map(|player| (player.player_info.as_ref().unwrap().uid, player.is_agreed))
            .collect();
        assert_eq!(uids, [(HOST.0, false), (OTHER.0, false)]);
        assert!(matches!(harness.state(), MatchState::Confirming(_)));
    }

    #[test]
    fn a_card_game_ai_team_confirm_lists_the_ai_seat_unagreed_after_the_player() {
        let mut harness = Harness::alone();
        harness.set_state(queued_for(gcg()));
        let confirm = MatchEvent::TeamConfirm {
            deadline: DEADLINE,
            members: members()[..1].to_vec(),
            param: 0,
            ai_seat: true,
        };

        on_match_event(&mut harness.world, HOST, confirm);
        harness.settle();

        let succ = harness.sent_of::<PlayerMatchSuccNotify>();
        assert_eq!(succ[0].host_uid, HOST.0);
        let info = succ[0].gcg_match_info.clone().unwrap();
        let uids: Vec<_> = info
            .player_list
            .iter()
            .map(|player| (player.player_info.as_ref().unwrap().uid, player.is_agreed))
            .collect();
        assert_eq!(uids, [(HOST.0, false), (0, false)]);
    }

    fn ai_seat_of(harness: &mut Harness) -> (String, u32) {
        let confirm = MatchEvent::TeamConfirm {
            deadline: DEADLINE,
            members: members()[..1].to_vec(),
            param: 0,
            ai_seat: true,
        };
        on_match_event(&mut harness.world, HOST, confirm);
        harness.settle();

        let succ = harness.sent_of::<PlayerMatchSuccNotify>();
        let info = succ[0].gcg_match_info.clone().unwrap();
        let ai = info.player_list[1].player_info.clone().unwrap();
        (ai.nickname, ai.profile_picture.unwrap().avatar_id)
    }

    #[test]
    fn the_ai_seat_takes_a_public_server_name_and_a_picture_of_its_match_row() {
        let mut harness = Harness::alone();
        let names =
            [(true, "internal"), (false, "public")].map(|(internal, name)| GcgMatchNameRow {
                is_internal_server: internal,
                name: name.to_owned(),
            });
        let row = GcgMatchRow {
            id: GENERAL,
            ai_profile_pictrue_list: vec![10_000_031],
            ..GcgMatchRow::default()
        };
        harness.set_gcg(GcgTables {
            matches: Table::from_rows("matches", vec![row]).unwrap(),
            match_names: names.to_vec(),
            ..GcgTables::default()
        });
        harness.set_state(queued_for(gcg()));

        let (nickname, avatar_id) = ai_seat_of(&mut harness);

        assert_eq!(nickname, "public");
        assert_eq!(avatar_id, 10_000_031);
    }

    #[test]
    fn the_ai_seat_without_names_or_pictures_is_nameless_with_the_fallback_picture() {
        let mut harness = Harness::alone();
        harness.set_state(queued_for(gcg()));

        let (nickname, avatar_id) = ai_seat_of(&mut harness);

        assert_eq!(nickname, "");
        assert_eq!(avatar_id, FALLBACK_AI_PICTURE);
    }

    #[test]
    fn a_card_game_agree_sends_the_gcg_confirm_notify_once_per_member() {
        let mut harness = Harness::alone();
        harness.set_state(queued_for(gcg()));
        on_match_event(&mut harness.world, HOST, team_confirm());
        harness.settle();
        harness.sent();

        let agreed = |uids: &[Uid]| MatchEvent::Agreed {
            agreed: uids.to_vec(),
        };
        on_match_event(&mut harness.world, HOST, agreed(&[OTHER]));
        on_match_event(&mut harness.world, HOST, agreed(&[OTHER, HOST]));
        harness.settle();

        let confirms = harness.sent_of::<PlayerGCGMatchConfirmNotify>();
        let uids: Vec<_> = confirms.iter().map(|notify| notify.uid).collect();
        assert_eq!(uids, [OTHER.0, HOST.0]);
        assert!(confirms.iter().all(|notify| notify.is_agree));
        assert_eq!(confirms[0].match_id, GENERAL);
    }

    #[test]
    fn a_card_game_dismiss_sends_the_gcg_dismiss_notify() {
        let mut harness = Harness::alone();
        harness.set_state(queued_for(gcg()));
        on_match_event(&mut harness.world, HOST, team_confirm());
        harness.settle();
        harness.sent();

        let dismissed = MatchEvent::Dismissed {
            reason: RemoveReason::Refused,
            uids: vec![OTHER],
            requeued: true,
        };
        on_match_event(&mut harness.world, HOST, dismissed);
        harness.settle();

        let sent = harness.sent();
        let refusal = PlayerGCGMatchConfirmNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!((refusal.uid, refusal.is_agree), (OTHER.0, false));
        let dismiss = PlayerGCGMatchDismissNotify::try_from(sent[1].clone()).unwrap();
        assert_eq!(dismiss.uid_list, [OTHER.0]);
        assert_eq!(dismiss.reason, MatchReason::PLAYER_CANCEL);
        assert!(matches!(harness.state(), MatchState::Queued { .. }));
    }

    #[test]
    fn a_general_refusal_tells_the_team_who_said_no_before_the_dismiss() {
        let mut harness = Harness::alone();
        harness.set_state(queued_for(general()));
        on_match_event(&mut harness.world, HOST, team_confirm());
        harness.settle();
        harness.sent();

        let dismissed = MatchEvent::Dismissed {
            reason: RemoveReason::Refused,
            uids: vec![OTHER],
            requeued: true,
        };
        on_match_event(&mut harness.world, HOST, dismissed);
        harness.settle();

        let sent = harness.sent();
        let refusal = PlayerGeneralMatchConfirmNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(refusal.uid, OTHER.0);
        assert!(!refusal.is_agree);
        assert_eq!(refusal.match_id, GENERAL);
        let dismiss = PlayerGeneralMatchDismissNotify::try_from(sent[1].clone()).unwrap();
        assert_eq!(dismiss.reason, MatchReason::PLAYER_CANCEL);
    }

    #[test]
    fn only_a_refusal_names_who_said_no() {
        assert_eq!(refusers(RemoveReason::Refused, &[OTHER]), [OTHER]);
        for reason in [
            RemoveReason::ConfirmTimeout,
            RemoveReason::Cancelled,
            RemoveReason::Failed,
        ] {
            assert!(refusers(reason, &[OTHER]).is_empty(), "{reason:?}");
        }
    }

    #[test]
    fn a_team_refusal_is_dismissed_as_a_player_cancel() {
        assert_eq!(
            dismiss_reason(RemoveReason::Refused),
            MatchReason::PLAYER_CANCEL
        );
        assert_eq!(
            dismiss_reason(RemoveReason::ConfirmTimeout),
            MatchReason::CONFIRM_TIMEOUT
        );
    }

    #[test]
    fn a_member_removed_mid_confirm_dismisses_the_team_as_a_player_cancel() {
        for reason in [
            RemoveReason::Cancelled,
            RemoveReason::Logout,
            RemoveReason::Interrupted,
            RemoveReason::Transferred,
        ] {
            assert_eq!(
                dismiss_reason(reason),
                MatchReason::PLAYER_CANCEL,
                "{reason:?}"
            );
        }
    }

    #[test]
    fn a_teammate_logging_out_mid_confirm_dismisses_the_team_as_a_player_cancel() {
        let mut harness = Harness::alone();
        harness.set_state(queued_for(gcg()));
        on_match_event(&mut harness.world, HOST, team_confirm());
        harness.settle();
        harness.sent();

        let dismissed = MatchEvent::Dismissed {
            reason: RemoveReason::Logout,
            uids: vec![OTHER],
            requeued: true,
        };
        on_match_event(&mut harness.world, HOST, dismissed);
        harness.settle();

        let sent = harness.sent();
        assert_eq!(sent.len(), 2);
        let dismiss = PlayerGCGMatchDismissNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(dismiss.uid_list, [OTHER.0]);
        assert_eq!(dismiss.reason, MatchReason::PLAYER_CANCEL);
        assert!(matches!(harness.state(), MatchState::Queued { .. }));
    }

    #[test]
    fn a_member_cancelling_mid_confirm_hears_no_dismiss_only_its_stop() {
        let mut harness = Harness::alone();
        harness.set_state(queued_for(general()));
        on_match_event(&mut harness.world, HOST, team_confirm());
        harness.settle();
        harness.sent();

        let dismissed = MatchEvent::Dismissed {
            reason: RemoveReason::Cancelled,
            uids: vec![HOST],
            requeued: false,
        };
        on_match_event(&mut harness.world, HOST, dismissed);
        harness.settle();

        let sent = harness.sent();
        assert_eq!(sent.len(), 1);
        let stop = PlayerMatchStopNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(stop.reason, MatchReason::PLAYER_CANCEL);
        assert_eq!(harness.state(), MatchState::Idle);
    }

    #[test]
    fn a_general_refuser_is_stopped_without_a_ban() {
        let mut harness = Harness::alone();
        harness.set_state(queued_for(general()));
        on_match_event(&mut harness.world, HOST, team_confirm());
        harness.settle();
        harness.sent();

        let dismissed = MatchEvent::Dismissed {
            reason: RemoveReason::ConfirmTimeout,
            uids: vec![HOST],
            requeued: false,
        };
        on_match_event(&mut harness.world, HOST, dismissed);
        harness.settle();

        assert_eq!(harness.state(), MatchState::Idle);
        let sent = harness.sent();
        assert!(PlayerGeneralMatchDismissNotify::try_from(sent[0].clone()).is_ok());
        assert!(PlayerMatchStopNotify::try_from(sent[1].clone()).is_ok());
        assert_eq!(harness.ban_end(GENERAL), None);
    }

    #[test]
    fn a_formed_general_team_starts_its_play() {
        let mut harness = Harness::alone();
        harness.set_state(queued_for(general()));
        on_match_event(&mut harness.world, HOST, team_confirm());
        harness.settle();
        harness.sent();

        let formed = MatchEvent::TeamFormed {
            members: vec![HOST, OTHER],
        };
        on_match_event(&mut harness.world, HOST, formed);
        harness.settle();

        assert_eq!(harness.state(), MatchState::Idle);
        let captured = harness.captured();
        let expected = StartMatchedPlay {
            host: HOST,
            target: general(),
            members: vec![HOST, OTHER],
            players: members(),
        };
        assert_eq!(captured.plays, [expected]);
        let approval = PreApproveGuests {
            host: HOST,
            guests: vec![OTHER],
            until: UnixMillis(NOW.0 + 360_000),
        };
        assert_eq!(captured.approvals, [approval]);
        let result = harness.sent_of::<open_shen_proto::game::PlayerMatchAgreedResultNotify>();
        assert_eq!(result[0].match_type, MatchType::GENERAL);
        assert_eq!(result[0].target_uid, HOST.0);
    }

    #[test]
    fn a_team_confirm_takes_multis_param_into_the_prompt_and_the_formed_play() {
        let mut harness = Harness::alone();
        harness.set_state(queued_for(general()));
        let confirm = MatchEvent::TeamConfirm {
            deadline: DEADLINE,
            members: members(),
            param: 1_001_039,
            ai_seat: false,
        };

        on_match_event(&mut harness.world, HOST, confirm);
        let formed = MatchEvent::TeamFormed {
            members: vec![HOST, OTHER],
        };
        on_match_event(&mut harness.world, HOST, formed);
        harness.settle();

        let succ = harness.sent_of::<PlayerMatchSuccNotify>();
        let info = succ[0].general_match_info.clone().unwrap();
        assert_eq!(info.match_param, 1_001_039);
        let drawn = MatchTarget::General {
            match_id: GENERAL,
            param: 1_001_039,
        };
        let plays = harness.captured().plays;
        assert_eq!(
            (plays[0].target, plays[0].players.clone()),
            (drawn, members())
        );
    }

    #[test]
    fn a_formed_general_team_member_after_the_first_only_gets_the_result() {
        let mut harness = Harness::alone();
        harness.set_state(queued_for(general()));
        on_match_event(&mut harness.world, HOST, team_confirm());
        harness.settle();
        harness.sent();

        let formed = MatchEvent::TeamFormed {
            members: vec![OTHER, HOST],
        };
        on_match_event(&mut harness.world, HOST, formed);
        harness.settle();

        let captured = harness.captured();
        assert!(captured.plays.is_empty() && captured.approvals.is_empty());
        let result = harness.sent_of::<open_shen_proto::game::PlayerMatchAgreedResultNotify>();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].target_uid, OTHER.0);
        assert_eq!(harness.state(), MatchState::Idle);
    }

    #[test]
    fn a_formed_card_game_team_stops_the_match_without_an_agreed_result() {
        let mut harness = Harness::alone();
        harness.set_state(queued_for(gcg()));
        on_match_event(&mut harness.world, HOST, team_confirm());
        let host = harness.host;
        match_state::set_enter_setting(&mut harness.world, host, MpSettingType::ENTER_FREELY);
        harness.settle();
        harness.sent();

        let formed = MatchEvent::TeamFormed {
            members: vec![HOST, OTHER],
        };
        on_match_event(&mut harness.world, HOST, formed);
        harness.settle();

        let sent = harness.sent();
        let stops: Vec<MatchReason> = sent
            .iter()
            .filter_map(|packet| PlayerMatchStopNotify::try_from(packet.clone()).ok())
            .map(|stop| stop.reason)
            .collect();
        assert_eq!(stops, [MatchReason::PLAYER_CONFIRM]);
        let agreed = sent
            .into_iter()
            .filter_map(|packet| PlayerMatchAgreedResultNotify::try_from(packet).ok());
        assert_eq!(agreed.count(), 0);
        assert_eq!(harness.state(), MatchState::Idle);
        assert_eq!(harness.enter_setting(), MpSettingType::ENTER_AFTER_APPLY);
        assert!(harness.captured().plays.is_empty());
    }

    #[test]
    fn a_sync_answered_no_such_unit_stops_the_match() {
        let mut harness = Harness::alone();
        harness.set_state(queued(DUNGEON));

        let lost = Err(open_shen_types::Retcode::MATCH_NOT_IN_MATCH);
        crate::request::on_match_reply(
            &mut harness.world,
            HOST,
            crate::request::MultiReply::Synced(lost),
        );
        harness.settle();

        assert_eq!(harness.state(), MatchState::Idle);
        let stops = harness.sent_of::<PlayerMatchStopNotify>();
        assert_eq!(stops[0].reason, MatchReason::SYSTEM_ERROR);
    }
}
