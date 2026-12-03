//! The card game PvE kinds' details, their bests kept by feature-gcg, and their reward watchers.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    GCGPVEDetailInfo, GCGPVELevelDataInfo, GCGPveInfiniteDetailInfo, GCGPvePuzzleDetailInfo,
};
use open_shen_resources::{NewActivityType, ResourcePack};

use crate::dungeon_context::opening_of_type;
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::record::Activities;

pub(crate) const KIND: ActivityKind = ActivityKind {
    detail,
    ..ActivityKind::base(NewActivityType::GcgPve)
};

pub(crate) const INFINITE_KIND: ActivityKind = ActivityKind {
    detail: infinite_detail,
    ..ActivityKind::base(NewActivityType::GcgPveInfinite)
};

pub(crate) const PUZZLE_KIND: ActivityKind = ActivityKind {
    detail: puzzle_detail,
    ..ActivityKind::base(NewActivityType::GcgPvePuzzle)
};

/// The seam's answer; until it installs one no challenge or stage has a best.
#[derive(Resource, Clone, Copy)]
pub struct GcgPveReads {
    /// The best win of each challenge of the schedule.
    pub level_data: fn(&World, Entity, ActivityScheduleId) -> Vec<GCGPVELevelDataInfo>,
    /// Each Endless Swarm stage of the schedule with its best score.
    pub infinite_bests: fn(&World, Entity, ActivityScheduleId) -> BTreeMap<u32, u32>,
    /// The won puzzle stages of the schedule.
    pub puzzles_won: fn(&World, Entity, ActivityScheduleId) -> Vec<u32>,
}

impl Default for GcgPveReads {
    fn default() -> Self {
        Self {
            level_data: |_, _, _| Vec::new(),
            infinite_bests: |_, _, _| BTreeMap::new(),
            puzzles_won: |_, _, _| Vec::new(),
        }
    }
}

/// Resends the opening record of that card game PvE kind, after a new best or won stage.
pub fn best_kept(world: &mut World, player: Entity, activity_type: NewActivityType) {
    if let Some((activity, _)) = opening_of_type(world, player, activity_type) {
        send_info(world, player, activity);
    }
}

/// Each reward watcher of a card game PvE kind, with its challenge's or stage's schedule.
pub(crate) fn reward_watchers(
    data: &ResourcePack,
    activity_type: NewActivityType,
) -> Vec<(ActivityScheduleId, u32)> {
    let Some(gcg) = data.try_gcg() else {
        return Vec::new();
    };
    let (rewards, stages) = match activity_type {
        NewActivityType::GcgPve => (&gcg.pve_rewards, None),
        NewActivityType::GcgPveInfinite => {
            (&gcg.pve_infinite_rewards, Some(&gcg.pve_infinite_stages))
        }
        NewActivityType::GcgPvePuzzle => (&gcg.pve_puzzle_rewards, Some(&gcg.pve_puzzle_stages)),
        _ => return Vec::new(),
    };
    let schedule_of = |challenge: u32| match stages {
        Some(stages) => stages.get(challenge).map(|stage| stage.schedule_id),
        None => gcg.pve_challenges.get(challenge).map(|row| row.schedule_id),
    };

    let mut watchers = Vec::new();
    for reward in rewards.iter() {
        if let Some(schedule) = schedule_of(reward.challenge_id) {
            watchers.push((ActivityScheduleId(schedule), reward.watcher_id));
        }
    }

    watchers
}

fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let schedule = world.get::<Activities>(player)?.get(activity)?.schedule_id;
    let reads = world
        .get_resource::<GcgPveReads>()
        .copied()
        .unwrap_or_default();
    let level_data_list = (reads.level_data)(world, player, schedule);
    Some(Detail::GcgPveInfo(GCGPVEDetailInfo {
        level_data_list,
        // 7.2 derives "closed" from false; 3.4's PvE switch is open by default.
        is_gcg_pve_mode_open: true,
        ..GCGPVEDetailInfo::default()
    }))
}

fn infinite_detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let schedule = world.get::<Activities>(player)?.get(activity)?.schedule_id;
    let reads = world
        .get_resource::<GcgPveReads>()
        .copied()
        .unwrap_or_default();
    let level_best_score_map = (reads.infinite_bests)(world, player, schedule);

    Some(Detail::GcgPveInfiniteInfo(GCGPveInfiniteDetailInfo {
        level_best_score_map,
        is_gcg_pve_mode_open: true,
        ..GCGPveInfiniteDetailInfo::default()
    }))
}

fn puzzle_detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let schedule = world.get::<Activities>(player)?.get(activity)?.schedule_id;
    let reads = world
        .get_resource::<GcgPveReads>()
        .copied()
        .unwrap_or_default();
    let passed_level_list = (reads.puzzles_won)(world, player, schedule);

    Some(Detail::GcgPvePuzzleInfo(GCGPvePuzzleDetailInfo {
        passed_level_list,
        is_gcg_pve_mode_open: true,
        ..GCGPvePuzzleDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_player_watcher::{self as watcher, WatcherId, WatcherKind};
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::{
        GcgPveChallengeRow, GcgPveRewardRow, GcgPveStageRow, GcgTables, Table,
    };
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::index::ActivityIndex;
    use crate::info::activity_info;
    use crate::testing::*;

    /// Each kind's activity, its schedule 1 stage's watcher, then the later one its row lists.
    const KINDS: [(u32, u32, u32); 3] = [
        (GCG_PVE, PVE_STAGE_WATCHER, PVE_LAST_WATCHER),
        (
            GCG_PVE_INFINITE,
            INFINITE_STAGE_WATCHER,
            INFINITE_LAST_WATCHER,
        ),
        (GCG_PVE_PUZZLE, PUZZLE_STAGE_WATCHER, PUZZLE_LAST_WATCHER),
    ];
    const LAST_SCHEDULE: u32 = 11;

    /// Challenge or stage 1001 on schedule 1 and 1101 on `LAST_SCHEDULE`, one reward watcher each.
    fn reward_pack() -> ResourcePack {
        let challenge = |id, schedule_id| GcgPveChallengeRow {
            id,
            schedule_id,
            ..GcgPveChallengeRow::default()
        };
        let stage = |id, schedule_id| GcgPveStageRow {
            id,
            schedule_id,
            game_id: 1,
            rounds: 0,
        };
        let stages = |rows| Table::from_rows("stages", rows).unwrap();
        let rewards = |first, last| {
            let reward = |id, challenge_id, watcher_id| GcgPveRewardRow {
                id,
                challenge_id,
                watcher_id,
            };
            let rows = vec![reward(1, 1001, first), reward(2, 1101, last)];
            Table::from_rows("rewards", rows).unwrap()
        };
        let challenges = vec![challenge(1001, 1), challenge(1101, LAST_SCHEDULE)];
        let gcg = GcgTables {
            pve_challenges: Table::from_rows("challenges", challenges).unwrap(),
            pve_infinite_stages: stages(vec![stage(1001, 1), stage(1101, LAST_SCHEDULE)]),
            pve_puzzle_stages: stages(vec![stage(1001, 1), stage(1101, LAST_SCHEDULE)]),
            pve_rewards: rewards(PVE_STAGE_WATCHER, PVE_LAST_WATCHER),
            pve_infinite_rewards: rewards(INFINITE_STAGE_WATCHER, INFINITE_LAST_WATCHER),
            pve_puzzle_rewards: rewards(PUZZLE_STAGE_WATCHER, PUZZLE_LAST_WATCHER),
            ..GcgTables::default()
        };

        let mut pack = test_pack();
        pack.set_gcg(gcg);
        pack
    }

    fn registered(harness: &Harness, id: u32) -> bool {
        let id = WatcherId::new(WatcherKind::Activity, id);
        watcher::progress(&harness.world, harness.player, id).is_some()
    }

    fn listed(harness: &Harness, activity: u32) -> Vec<u32> {
        let info = activity_info(&harness.world, harness.player, ActivityId(activity));
        let watchers = info.map(|info| info.watcher_info_list).unwrap_or_default();
        watchers.iter().map(|watcher| watcher.watcher_id).collect()
    }

    #[test]
    fn a_pve_record_registers_and_lists_its_own_schedule_s_reward_watchers_not_the_row_s() {
        for (activity, stage_watcher, last_watcher) in KINDS {
            let harness = Harness::open_in(activity, reward_pack());

            let index = harness.world.resource::<ActivityIndex>();
            assert_eq!(index.watcher(stage_watcher), Some(ActivityId(activity)));
            assert!(registered(&harness, stage_watcher), "{activity}");
            assert!(!registered(&harness, last_watcher), "{activity}");
            assert_eq!(listed(&harness, activity), [stage_watcher]);
        }
    }

    #[test]
    fn a_pve_schedule_with_no_reward_rows_keeps_the_row_s_watchers() {
        for (activity, stage_watcher, last_watcher) in KINDS {
            let harness = Harness::open(activity);

            assert!(registered(&harness, last_watcher), "{activity}");
            assert!(!registered(&harness, stage_watcher), "{activity}");
            assert_eq!(listed(&harness, activity), [last_watcher]);
        }
    }

    #[test]
    fn a_settled_pve_record_removes_its_schedule_s_reward_watchers() {
        for (activity, stage_watcher, _) in KINDS {
            let mut harness = Harness::open_in(activity, reward_pack());

            harness.advance_to(UnixMillis(BEGIN.0 + 31 * DAY_MS));

            assert!(!registered(&harness, stage_watcher), "{activity}");
        }
    }

    /// One best per schedule, so a filter on the wrong schedule shows.
    fn by_schedule(_: &World, _: Entity, schedule: ActivityScheduleId) -> Vec<GCGPVELevelDataInfo> {
        let level = GCGPVELevelDataInfo {
            level_id: 1000 + schedule.0,
            max_score: 2300,
            game_id: 60112,
            affix_list: vec![0, 100_121],
            ..GCGPVELevelDataInfo::default()
        };
        vec![level]
    }

    fn pve_detail(harness: &Harness) -> Option<Detail> {
        let info = activity_info(&harness.world, harness.player, ActivityId(GCG_PVE));
        info.and_then(|info| info.detail)
    }

    #[test]
    fn the_detail_lists_the_bests_the_seam_reads_for_the_record_s_schedule() {
        let mut harness = Harness::open(GCG_PVE);
        let reads = GcgPveReads {
            level_data: by_schedule,
            ..GcgPveReads::default()
        };
        harness.world.insert_resource(reads);

        let level_data_list = by_schedule(&harness.world, harness.player, ActivityScheduleId(1));
        let detail = GCGPVEDetailInfo {
            level_data_list,
            is_gcg_pve_mode_open: true,
            ..GCGPVEDetailInfo::default()
        };
        assert_eq!(pve_detail(&harness), Some(Detail::GcgPveInfo(detail)));
    }

    #[test]
    fn without_the_seam_the_detail_is_sent_open_with_no_level() {
        let harness = Harness::open(GCG_PVE);
        let empty = GCGPVEDetailInfo {
            is_gcg_pve_mode_open: true,
            ..GCGPVEDetailInfo::default()
        };
        assert_eq!(pve_detail(&harness), Some(Detail::GcgPveInfo(empty)));
    }

    #[test]
    fn a_kept_best_resends_the_opening_record_and_nothing_without_one() {
        let mut harness = Harness::open(GCG_PVE);
        let mut closed = Harness::new();

        best_kept(&mut harness.world, harness.player, NewActivityType::GcgPve);
        best_kept(&mut closed.world, closed.player, NewActivityType::GcgPve);

        let ids: Vec<_> = harness
            .sent_of::<ActivityInfoNotify>()
            .iter()
            .filter_map(|notify| notify.activity_info.as_ref())
            .map(|info| info.activity_id)
            .collect();
        assert_eq!(ids, [GCG_PVE]);
        assert!(closed.sent_of::<ActivityInfoNotify>().is_empty());
    }

    /// One stage per schedule, so a filter on the wrong schedule shows.
    fn stage_bests(_: &World, _: Entity, schedule: ActivityScheduleId) -> BTreeMap<u32, u32> {
        BTreeMap::from([(1000 + schedule.0, 1900)])
    }

    fn stages_won(_: &World, _: Entity, schedule: ActivityScheduleId) -> Vec<u32> {
        vec![1000 + schedule.0]
    }

    fn detail_of(harness: &Harness, activity: u32) -> Option<Detail> {
        let info = activity_info(&harness.world, harness.player, ActivityId(activity));
        info.and_then(|info| info.detail)
    }

    #[test]
    fn the_stage_details_list_what_the_seam_reads_for_the_record_s_schedule() {
        let reads = GcgPveReads {
            infinite_bests: stage_bests,
            puzzles_won: stages_won,
            ..GcgPveReads::default()
        };
        let mut infinite = Harness::open(GCG_PVE_INFINITE);
        let mut puzzle = Harness::open(GCG_PVE_PUZZLE);
        infinite.world.insert_resource(reads);
        puzzle.world.insert_resource(reads);

        let schedule = ActivityScheduleId(1);
        let infinite_info = GCGPveInfiniteDetailInfo {
            level_best_score_map: stage_bests(&infinite.world, infinite.player, schedule),
            is_gcg_pve_mode_open: true,
            ..GCGPveInfiniteDetailInfo::default()
        };
        let puzzle_info = GCGPvePuzzleDetailInfo {
            passed_level_list: stages_won(&puzzle.world, puzzle.player, schedule),
            is_gcg_pve_mode_open: true,
            ..GCGPvePuzzleDetailInfo::default()
        };
        let infinite_detail = detail_of(&infinite, GCG_PVE_INFINITE);
        let puzzle_detail = detail_of(&puzzle, GCG_PVE_PUZZLE);
        assert_eq!(
            infinite_detail,
            Some(Detail::GcgPveInfiniteInfo(infinite_info))
        );
        assert_eq!(puzzle_detail, Some(Detail::GcgPvePuzzleInfo(puzzle_info)));
    }

    #[test]
    fn without_the_seam_the_stage_details_are_sent_open_with_no_stage() {
        let infinite = Harness::open(GCG_PVE_INFINITE);
        let puzzle = Harness::open(GCG_PVE_PUZZLE);

        let infinite_info = GCGPveInfiniteDetailInfo {
            is_gcg_pve_mode_open: true,
            ..GCGPveInfiniteDetailInfo::default()
        };
        let puzzle_info = GCGPvePuzzleDetailInfo {
            is_gcg_pve_mode_open: true,
            ..GCGPvePuzzleDetailInfo::default()
        };
        let infinite_detail = detail_of(&infinite, GCG_PVE_INFINITE);
        let puzzle_detail = detail_of(&puzzle, GCG_PVE_PUZZLE);
        assert_eq!(
            infinite_detail,
            Some(Detail::GcgPveInfiniteInfo(infinite_info))
        );
        assert_eq!(puzzle_detail, Some(Detail::GcgPvePuzzleInfo(puzzle_info)));
    }

    #[test]
    fn a_kept_stage_best_resends_only_that_kind_s_opening_record() {
        let mut harness = Harness::open(GCG_PVE_INFINITE);

        best_kept(
            &mut harness.world,
            harness.player,
            NewActivityType::GcgPvePuzzle,
        );
        let puzzle = harness.sent_of::<ActivityInfoNotify>().len();
        best_kept(
            &mut harness.world,
            harness.player,
            NewActivityType::GcgPveInfinite,
        );
        let infinite = harness.sent_of::<ActivityInfoNotify>();

        assert_eq!(puzzle, 0);
        let ids: Vec<_> = infinite
            .iter()
            .filter_map(|notify| notify.activity_info.as_ref())
            .map(|info| info.activity_id)
            .collect();
        assert_eq!(ids, [GCG_PVE_INFINITE]);
    }
}
