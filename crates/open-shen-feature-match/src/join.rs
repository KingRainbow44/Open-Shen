//! Host and guest roles after a match, membership reports and the unit sync timer.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::player_match_agreed_result_notify::Reason;
use open_shen_proto::game::{MatchType, PlayerMatchAgreedResultNotify};
use open_shen_types::{Uid, UnixMillis};

use crate::facts::MatchFacts;
use crate::match_state::{MatchState, MatchTarget};
use crate::request::{ReportMatchMember, SyncMatchUnit, match_players};

/// The slot multi holds for an agreed guest (037, official `removeExpiredSlotUid`).
pub const SLOT: Duration = Duration::from_secs(360);

/// Inside multi's 20 s sync timeout; official sets its period where hk4e-sources does not show.
pub const SYNC_PERIOD: Duration = Duration::from_secs(10);

/// Official `getMatchMinPlayers` of a dungeon: a lone host's world stays single.
const DUNGEON_MIN_PLAYERS: usize = 2;

/// 033 switches the host's single world to multiplayer, as official `onHostUnitMatchSucc`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetWorldMpMode {
    pub host: Uid,
}

/// 033's `coop::pre_approve` on the host's world, for a formed team's other members.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreApproveGuests {
    pub host: Uid,
    pub guests: Vec<Uid>,
    pub until: UnixMillis,
}

/// 033 checks the guest, asks the host's world, answers with `agreed_result`, then moves it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JoinHostWorld {
    pub uid: Uid,
    pub host: Uid,
    pub match_type: MatchType,
}

/// The seam starts the matched play in 051, or answers the members with a failure stop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartMatchedPlay {
    pub host: Uid,
    pub target: MatchTarget,
    pub members: Vec<Uid>,
}

impl Intent for SetWorldMpMode {}
impl Intent for PreApproveGuests {}
impl Intent for JoinHostWorld {}
impl Intent for StartMatchedPlay {}

/// Official `notifyPlayerMatchAgreedResult`: `SELF_MP_UNAVAILABLE` when the guest may not leave.
pub fn agreed_result(world: &mut World, join: JoinHostWorld, reason: Reason) {
    let result = PlayerMatchAgreedResultNotify {
        target_uid: join.host.0,
        match_type: join.match_type,
        reason,
        ..PlayerMatchAgreedResultNotify::default()
    };
    send(world, Recipient::Player(join.uid), result);
}

/// The player's running sync timer.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct SyncTimer(TimerId);

/// Official `onMatchIdentityNotify`: a dungeon world turns multiplayer once it has company.
pub(crate) fn on_host(world: &mut World, host: Uid, target: MatchTarget) {
    match target {
        MatchTarget::Dungeon(_) => {
            if world_members(world, host).len() >= DUNGEON_MIN_PLAYERS {
                request(world, SetWorldMpMode { host });
            }
        }
        MatchTarget::MpPlay(_) => {
            let members = world_members(world, host);
            let play = StartMatchedPlay {
                host,
                target,
                members,
            };
            request(world, play);
        }
        MatchTarget::General { .. } | MatchTarget::Gcg { .. } => {}
    }
}

fn world_members(world: &World, uid: Uid) -> Vec<Uid> {
    let player = world.resource::<PlayerIndex>().get(uid);
    player
        .and_then(|player| world.get::<MatchFacts>(player))
        .map_or_else(|| vec![uid], |facts| facts.world_members.clone())
}

/// A formed team's other members may enter the host's world for the slot time.
pub(crate) fn pre_approve(world: &mut World, host: Uid, guests: Vec<Uid>) {
    let until = world.resource::<WallClock>().now().saturating_add(SLOT);
    let approval = PreApproveGuests {
        host,
        guests,
        until,
    };
    request(world, approval);
}

/// Official `sendMatchPlayerJoinNotify` and `sendMatchPlayerQuitNotify`, while the host matches.
pub(crate) fn report_member(world: &mut World, host: Uid, uid: Uid, joined: bool) {
    let Some(player) = world.resource::<PlayerIndex>().get(host) else {
        return;
    };
    let Some(mut state) = world.get_mut::<MatchState>(player) else {
        return;
    };
    if matches!(*state, MatchState::Idle | MatchState::Starting { .. }) {
        return;
    }
    if let MatchState::Hosting { guests, .. } = &mut *state
        && joined
    {
        guests.remove(&uid);
    }

    request(world, ReportMatchMember { host, uid, joined });
}

/// Official `onMatchSyncTimer`, every `SYNC_PERIOD` while queued, hosting or confirming.
pub(crate) fn start_sync(world: &mut World, player: Entity) {
    stop_sync(world, player);

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: SYNC_PERIOD,
        repeat: Repeat::Every(SYNC_PERIOD),
        owner: player,
        callback: on_sync,
        payload: 0,
    };
    let timer = schedule(world, spec).expect("a wall timer with a non-zero period");
    world.entity_mut(player).insert(SyncTimer(timer));
}

pub(crate) fn stop_sync(world: &mut World, player: Entity) {
    let Some(SyncTimer(timer)) = world.entity_mut(player).take::<SyncTimer>() else {
        return;
    };
    cancel(world, timer);
}

fn on_sync(world: &mut World, fired: Fired) {
    let Some(uid) = world.get::<PlayerUid>(fired.owner).map(|uid| uid.0) else {
        return;
    };
    let target = world
        .get::<MatchState>(fired.owner)
        .and_then(MatchState::target);
    let uids = match target {
        None => {
            stop_sync(world, fired.owner);
            return;
        }
        Some(MatchTarget::Gcg { .. }) => vec![uid],
        Some(_) => world_members(world, uid),
    };

    let players = match_players(world, &uids);
    request(world, SyncMatchUnit { uid, players });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::match_state::RemoveReason;
    use crate::match_state::{on_member_joined, on_member_left, on_team_started};
    use crate::request::CancelMatch;
    use crate::testing::*;

    #[test]
    fn a_member_joining_the_host_world_is_reported_to_multi() {
        let mut harness = Harness::host_with_guest();
        harness.set_state(hosting(DUNGEON));

        on_member_joined(&mut harness.world, HOST, OTHER);
        on_member_left(&mut harness.world, HOST, GUEST);
        harness.settle();

        let reports = harness.captured().reports;
        let report = |uid, joined| ReportMatchMember {
            host: HOST,
            uid,
            joined,
        };
        assert_eq!(reports, [report(OTHER, true), report(GUEST, false)]);
    }

    #[test]
    fn a_member_joining_an_idle_host_is_not_reported() {
        let mut harness = Harness::host_with_guest();

        on_member_joined(&mut harness.world, HOST, OTHER);
        harness.settle();

        assert!(harness.captured().reports.is_empty());
    }

    #[test]
    fn opening_the_candidate_team_while_hosting_interrupts_the_match() {
        let mut harness = Harness::host_with_guest();
        harness.set_state(hosting(DUNGEON));

        on_team_started(&mut harness.world, HOST);
        on_team_started(&mut harness.world, GUEST);
        harness.settle();

        let cancel = CancelMatch {
            uid: HOST,
            reason: RemoveReason::Interrupted,
        };
        assert_eq!(harness.captured().cancels, [cancel]);
    }

    #[test]
    fn a_queued_unit_syncs_every_period_until_it_stops() {
        let mut harness = Harness::host_with_guest();
        harness.set_state(queued(DUNGEON));
        start_sync(&mut harness.world, harness.host);

        harness.advance(SYNC_PERIOD);
        harness.advance(SYNC_PERIOD);
        let syncs = harness.captured().syncs;
        crate::match_state::stop(
            &mut harness.world,
            harness.host,
            open_shen_proto::game::MatchReason::FINISH,
        );
        harness.advance(SYNC_PERIOD);

        assert_eq!(syncs.len(), 2);
        let uids: Vec<_> = syncs[0].players.iter().map(|player| player.uid).collect();
        assert_eq!((syncs[0].uid, uids), (HOST, vec![HOST, GUEST]));
        assert!(harness.captured().syncs.is_empty());
    }
}
