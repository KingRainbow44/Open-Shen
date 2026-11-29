//! Official `ChannellerSlabActivity`'s loop dungeon scores: each dungeon's best and their total.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::ChannelerSlabLoopDungeonResultInfo;
use open_shen_resources::{NewActivityType, SlabConditionType, SlabTables, WatcherTriggerType};

use crate::dungeon_context::{ChallengeEnd, DungeonEnd, opening_of_type};
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::info::send_info;
use crate::proto::ChannellerSlabDetailBin;
use crate::record::{read_detail, write_detail};

/// The picks a loop dungeon was entered with, as its context holds them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LoopRun<'a> {
    pub(crate) dungeon_index: u32,
    pub(crate) difficulty: u32,
    pub(crate) conditions: &'a [u32],
}

/// Official `getLoopDungeonChallengeScore`; 0 without the difficulty row.
pub(crate) fn loop_score(
    tables: &SlabTables,
    dungeon_index: u32,
    difficulty: u32,
    conditions: &[u32],
) -> u32 {
    let Some(row) = tables.loop_difficulty(dungeon_index, difficulty) else {
        return 0;
    };

    let picks = conditions
        .iter()
        .filter_map(|id| tables.loop_conditions.get(*id));
    // Official sums in f32, which a large enough pick total rounds differently from f64.
    let picked = picks.fold(0.0_f32, |total, pick| total + pick.score as f32);
    let total = row.base_score as f32 + picked;

    (total * row.score_ratio).ceil() as u32
}

/// Official `onSettleLoopDungeonChallenge`: an empty result off the finish challenge.
pub(crate) fn settle_challenge(
    world: &mut World,
    player: Entity,
    run: LoopRun,
    end: ChallengeEnd,
) -> Option<ChannelerSlabLoopDungeonResultInfo> {
    let (activity, schedule) = opening_of_type(world, player, NewActivityType::ChannelerSlab)?;
    let data = world.resource::<GameData>().0.clone();
    let slab = &data.activity().slab;
    let row = slab.loop_difficulty(run.dungeon_index, run.difficulty);
    if row.map(|row| row.finish_challenge_id) != Some(end.index) {
        return Some(ChannelerSlabLoopDungeonResultInfo::default());
    }

    let mut result = ChannelerSlabLoopDungeonResultInfo {
        dungeon_index: run.dungeon_index,
        is_success: end.success,
        ..ChannelerSlabLoopDungeonResultInfo::default()
    };
    if end.success {
        let won = settle_win(world, player, (activity, schedule), run, end);
        result.challenge_score = won.score;
        result.challenge_max_score = won.best;
        result.is_in_time_limit = won.in_time;
    }
    send_info(world, player, activity);

    Some(result)
}

struct LoopWin {
    score: u32,
    best: u32,
    in_time: bool,
}

/// Official's success branch: scores the picks still standing and keeps the dungeon's best.
fn settle_win(
    world: &mut World,
    player: Entity,
    (activity, schedule): (ActivityId, ActivityScheduleId),
    run: LoopRun,
    end: ChallengeEnd,
) -> LoopWin {
    let data = world.resource::<GameData>().0.clone();
    let slab = &data.activity().slab;
    let is_limit = |id: &u32| {
        let row = slab.loop_conditions.get(*id);
        row.is_some_and(|row| row.condition_type == SlabConditionType::Limit)
    };
    let in_time = !run.conditions.iter().any(is_limit) || end.in_limit_time > 0;
    let mut kept = run.conditions.to_vec();
    if !in_time {
        kept.retain(|id| slab.loop_conditions.get(*id).is_some() && !is_limit(id));
    }

    let score = loop_score(slab, run.dungeon_index, run.difficulty, &kept);
    let mut saved =
        read_detail::<ChannellerSlabDetailBin>(world, player, activity).unwrap_or_default();
    let best = saved.loop_scores.entry(run.dungeon_index).or_default();
    let raised = score > *best;
    if raised {
        *best = score;
    }
    let won = LoopWin {
        score,
        best: *best,
        in_time,
    };
    write_detail(world, player, activity, &saved);

    if raised {
        let total = LoopTotal {
            activity: activity.0,
            schedule: schedule.0,
            total: saved.loop_scores.values().sum(),
        };
        let kind = WatcherTriggerType::ActivityChannellerSlabLoopDungeonTotalScore;
        watcher::report_with(world, player, kind, &total, loop_total_step);
    }
    won
}

/// What official's `ChannellerSlabLoopDungeonScoreEvent` carries, with the total it refreshes to.
struct LoopTotal {
    activity: u32,
    schedule: u32,
    total: u32,
}

/// Official `tryCorrectProgress` to the total, once p0 is the activity and p1 its schedule.
fn loop_total_step(config: &WatcherConfig, done: &LoopTotal) -> Option<Step> {
    let params = [config.param(0), config.param(1)];
    let wanted = [Some(done.activity), Some(done.schedule)];

    (params == wanted).then_some(Step::Set(done.total))
}

/// Official `onSettleLoopDungeon`: only a cancelled run's result is filled.
pub(crate) fn settle_dungeon(
    world: &World,
    player: Entity,
    run: LoopRun,
    end: DungeonEnd,
) -> Option<ChannelerSlabLoopDungeonResultInfo> {
    opening_of_type(world, player, NewActivityType::ChannelerSlab)?;
    let mut result = ChannelerSlabLoopDungeonResultInfo::default();
    if end == DungeonEnd::Cancelled {
        result.dungeon_index = run.dungeon_index;
    }

    Some(result)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_proto::game::activity_info::Detail;

    use super::*;
    use crate::testing::*;

    const PICKS: [u32; 2] = [SLAB_LIMIT, SLAB_CONFIG_A];

    fn run(difficulty: u32) -> LoopRun<'static> {
        LoopRun {
            dungeon_index: LOOP_INDEX,
            difficulty,
            conditions: &PICKS,
        }
    }

    fn end(index: u32, success: bool, in_limit_time: i64) -> ChallengeEnd {
        ChallengeEnd {
            index,
            success,
            in_limit_time,
        }
    }

    fn settle(
        harness: &mut Harness,
        difficulty: u32,
        end: ChallengeEnd,
    ) -> Option<ChannelerSlabLoopDungeonResultInfo> {
        let player = harness.player;
        let result = settle_challenge(&mut harness.world, player, run(difficulty), end);
        harness.settle();
        result
    }

    fn scores(result: &ChannelerSlabLoopDungeonResultInfo) -> (u32, bool, u32, u32, bool) {
        (
            result.dungeon_index,
            result.is_success,
            result.challenge_score,
            result.challenge_max_score,
            result.is_in_time_limit,
        )
    }

    fn loop_bests(harness: &mut Harness) -> Vec<Vec<(u32, u32)>> {
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let details = infos
            .into_iter()
            .filter_map(|notify| match notify.activity_info?.detail? {
                Detail::ChannelerSlabInfo(detail) => detail.loop_dungeon_stage_info,
                _ => None,
            });
        let best = |stage: open_shen_proto::game::ChannelerSlabLoopDungeonStageInfo| {
            let dungeons = stage.dungeon_info_list.iter();
            dungeons
                .map(|dungeon| (dungeon.dungeon_index, dungeon.score))
                .collect()
        };
        details.map(best).collect()
    }

    #[test]
    fn the_loop_score_is_base_and_picks_times_the_ratio_rounded_up() {
        let pack = test_pack();
        let slab = &pack.activity().slab;
        let score =
            |difficulty, conditions: &[u32]| loop_score(slab, LOOP_INDEX, difficulty, conditions);

        assert_eq!(score(NORMAL, &PICKS), 1238);
        assert_eq!(score(PRIMER, &[404, SLAB_CONFIG_B]), 360);
        assert_eq!(score(PRIMER, &[SLAB_EASED, SLAB_CONFIG_B]), 260);
        assert_eq!(score(HARD, &PICKS), 0);
    }

    #[test]
    fn a_won_loop_challenge_keeps_the_best_and_moves_its_schedules_total_watcher() {
        let mut harness = Harness::open(SLAB);

        let won = settle(&mut harness, NORMAL, end(FINISH_INDEX, true, 1)).unwrap();
        harness.relog();
        let lower = settle(&mut harness, PRIMER, end(FINISH_INDEX, true, 1)).unwrap();

        assert_eq!(scores(&won), (LOOP_INDEX, true, 1238, 1238, true));
        assert_eq!(scores(&lower), (LOOP_INDEX, true, 495, 1238, true));
        assert_eq!(harness.watcher_cur(SLAB_LOOP_SCORE_WATCHER), 1238);
        assert_eq!(harness.watcher_cur(SLAB_OTHER_LOOP_SCORE_WATCHER), 0);
    }

    #[test]
    fn a_win_out_of_time_drops_the_limit_picks() {
        let mut harness = Harness::open(SLAB);

        let won = settle(&mut harness, NORMAL, end(FINISH_INDEX, true, 0)).unwrap();

        assert_eq!(scores(&won), (LOOP_INDEX, true, 863, 863, false));
        assert_eq!(harness.watcher_cur(SLAB_LOOP_SCORE_WATCHER), 863);
    }

    #[test]
    fn a_loss_resends_the_info_and_scores_nothing() {
        let mut harness = Harness::open(SLAB);

        let lost = settle(&mut harness, NORMAL, end(FINISH_INDEX, false, 1)).unwrap();
        let child = settle(&mut harness, NORMAL, end(202, true, 1)).unwrap();

        assert_eq!(scores(&lost), (LOOP_INDEX, false, 0, 0, false));
        assert_eq!(child, ChannelerSlabLoopDungeonResultInfo::default());
        assert_eq!(loop_bests(&mut harness).len(), 1);
        assert_eq!(harness.watcher_cur(SLAB_LOOP_SCORE_WATCHER), 0);
        let mut closed = Harness::open(BANNER);
        assert_eq!(
            settle(&mut closed, NORMAL, end(FINISH_INDEX, true, 1)),
            None
        );
    }

    #[test]
    fn the_detail_shows_each_loop_dungeons_best() {
        let mut harness = Harness::open(SLAB);

        settle(&mut harness, PRIMER, end(FINISH_INDEX, true, 1));

        let bests = loop_bests(&mut harness);
        assert_eq!(
            bests.last().unwrap(),
            &[(LOOP_INDEX, 495), (LATE_LOOP_INDEX, 0)]
        );
    }

    #[test]
    fn a_cancelled_loop_run_names_its_dungeon() {
        let harness = Harness::open(SLAB);
        let player = harness.player;

        let cancelled = settle_dungeon(&harness.world, player, run(NORMAL), DungeonEnd::Cancelled);
        let settled = settle_dungeon(&harness.world, player, run(NORMAL), DungeonEnd::Settled);

        assert_eq!(
            scores(&cancelled.unwrap()),
            (LOOP_INDEX, false, 0, 0, false)
        );
        assert_eq!(settled, Some(ChannelerSlabLoopDungeonResultInfo::default()));
    }
}
