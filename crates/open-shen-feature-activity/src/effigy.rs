//! Official `EffigyActivity`'s daily records: each challenge day's best score.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    EffigyActivityDetailInfo, EffigyChallengeDungeonResultInfo, EffigyDailyInfo,
};
use open_shen_resources::{EffigyConditionType, EffigyTables, NewActivityType, WatcherTriggerType};

use crate::dungeon_context::{ChallengeEnd, DungeonEnd, opening_of_type};
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::EffigyDetailBin;
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    detail,
    ..ActivityKind::base(NewActivityType::Effigy)
};

/// Whether `getChallengeScore` counts a picked time limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TimeLimit {
    Counted,
    Dropped,
}

/// The picks an effigy dungeon was entered with, as its context holds them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EffigyRun<'a> {
    pub(crate) challenge_id: u32,
    pub(crate) difficulty: u32,
    pub(crate) conditions: &'a [u32],
}

/// Official `getChallengeScore`; 0 without the challenge or its difficulty row.
pub(crate) fn challenge_score(
    tables: &EffigyTables,
    challenge_id: u32,
    difficulty: u32,
    conditions: &[u32],
    time_limit: TimeLimit,
) -> u32 {
    if tables.challenges.get(challenge_id).is_none() {
        return 0;
    }
    let Some(row) = tables.difficulty(challenge_id, difficulty) else {
        return 0;
    };

    let picks = conditions
        .iter()
        .filter_map(|id| tables.conditions.get(*id));
    let counted = picks.filter(|pick| {
        pick.condition_type != EffigyConditionType::TimeLimit || time_limit == TimeLimit::Counted
    });
    let total = counted.fold(f64::from(row.base_score), |total, pick| {
        total + f64::from(pick.score)
    });

    // Saturating cast: a negative total clamps to 0 as official's `>= 0` check does.
    (total * f64::from(row.score_ratio)).ceil() as u32
}

/// Official `onSettleLoopDungeonChallenge`: an empty result off the finish challenge index.
pub(crate) fn settle_challenge(
    world: &mut World,
    player: Entity,
    run: EffigyRun,
    end: ChallengeEnd,
) -> Option<EffigyChallengeDungeonResultInfo> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::Effigy)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().effigy;
    let finish = tables.difficulty(run.challenge_id, run.difficulty);
    let challenge = tables.challenges.get(run.challenge_id);
    let (Some(finish), Some(challenge)) = (finish, challenge) else {
        return Some(EffigyChallengeDungeonResultInfo::default());
    };
    if finish.finish_challenge_index != end.index {
        return Some(EffigyChallengeDungeonResultInfo::default());
    }

    let score = |time_limit| {
        challenge_score(
            tables,
            run.challenge_id,
            run.difficulty,
            run.conditions,
            time_limit,
        )
    };
    let mut cur = score(TimeLimit::Counted);
    let mut saved = read_detail::<EffigyDetailBin>(world, player, activity).unwrap_or_default();
    let best = saved.max_scores.entry(challenge.day_index).or_default();
    let mut raised = false;
    if end.success {
        if end.in_limit_time == 0 {
            cur = score(TimeLimit::Dropped);
        }
        if cur > *best {
            *best = cur;
            raised = true;
        }
    }

    let result = EffigyChallengeDungeonResultInfo {
        challenge_id: run.challenge_id,
        is_success: end.success,
        challenge_score: cur,
        challenge_max_score: *best,
        ..EffigyChallengeDungeonResultInfo::default()
    };
    write_detail(world, player, activity, &saved);
    if raised {
        let total = saved.max_scores.values().sum::<u32>();
        let kind = WatcherTriggerType::EffigyChallengeScore;
        watcher::report_with(world, player, kind, &total, refresh_to_total);
    }
    send_info(world, player, activity);

    Some(result)
}

/// Official `EffigyChallengeScoreWatcher` reads no params, only the summed bests.
fn refresh_to_total(_: &WatcherConfig, total: &u32) -> Option<Step> {
    Some(Step::Set(*total))
}

/// Official `onSettleLoopDungeon`: only a cancelled run's result is filled.
pub(crate) fn settle_dungeon(
    world: &World,
    player: Entity,
    run: EffigyRun,
    end: DungeonEnd,
) -> Option<EffigyChallengeDungeonResultInfo> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::Effigy)?;
    if end != DungeonEnd::Cancelled {
        return Some(EffigyChallengeDungeonResultInfo::default());
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().effigy;
    let Some(challenge) = tables.challenges.get(run.challenge_id) else {
        return Some(EffigyChallengeDungeonResultInfo::default());
    };

    let saved = read_detail::<EffigyDetailBin>(world, player, activity).unwrap_or_default();
    let best = saved.max_scores.get(&challenge.day_index).copied();
    let score = challenge_score(
        tables,
        run.challenge_id,
        run.difficulty,
        run.conditions,
        TimeLimit::Counted,
    );

    Some(EffigyChallengeDungeonResultInfo {
        challenge_id: run.challenge_id,
        challenge_score: score,
        challenge_max_score: best.unwrap_or(0),
        ..EffigyChallengeDungeonResultInfo::default()
    })
}

/// Official `toClient`: each challenge day with its best, then the summed bests.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let saved = read_detail::<EffigyDetailBin>(world, player, activity)?;
    let rules = *world.resource::<DailyRules>();
    let data = world.resource::<GameData>().0.clone();

    let mut days = BTreeMap::new();
    for challenge in data.activity().effigy.challenges.iter() {
        days.insert(challenge.day_index, challenge.id);
    }
    let daily_info_list = days.into_iter().map(|(day_index, challenge_id)| {
        let best = saved.max_scores.get(&day_index).copied();
        EffigyDailyInfo {
            day_index,
            challenge_id,
            challenge_max_score: best.unwrap_or(0),
            begin_time: begin_secs_by_open_day(day_index, record.begin, rules),
            ..EffigyDailyInfo::default()
        }
    });

    Some(Detail::EffigyInfo(EffigyActivityDetailInfo {
        daily_info_list: daily_info_list.collect(),
        cur_score: saved.max_scores.values().sum(),
        ..EffigyActivityDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;

    use super::*;
    use crate::testing::*;

    const PICKS: [u32; 2] = [TIME_300, MONSTER_B];

    fn run(difficulty: u32) -> EffigyRun<'static> {
        EffigyRun {
            challenge_id: CHALLENGE,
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
    ) -> Option<EffigyChallengeDungeonResultInfo> {
        let player = harness.player;
        let result = settle_challenge(&mut harness.world, player, run(difficulty), end);
        harness.settle();
        result
    }

    fn scores(result: &EffigyChallengeDungeonResultInfo) -> (u32, bool, u32, u32) {
        (
            result.challenge_id,
            result.is_success,
            result.challenge_score,
            result.challenge_max_score,
        )
    }

    fn effigy_details(harness: &mut Harness) -> Vec<EffigyActivityDetailInfo> {
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let details = infos
            .into_iter()
            .filter_map(|notify| match notify.activity_info?.detail? {
                Detail::EffigyInfo(detail) => Some(detail),
                _ => None,
            });
        details.collect()
    }

    #[test]
    fn the_challenge_score_is_base_and_picks_times_the_ratio_rounded_up() {
        let pack = test_pack();
        let tables = &pack.activity().effigy;
        let score = |difficulty, conditions: &[u32], time_limit| {
            challenge_score(tables, CHALLENGE, difficulty, conditions, time_limit)
        };

        assert_eq!(score(HARD, &PICKS, TimeLimit::Counted), 353);
        assert_eq!(score(HARD, &PICKS, TimeLimit::Dropped), 278);
        assert_eq!(score(PRIMER, &[404, MONSTER_A], TimeLimit::Counted), 220);
        assert_eq!(score(PRIMER, &[LEVEL_EASED], TimeLimit::Counted), 50);
        assert_eq!(score(PRIMER, &[LEVEL_EASED; 2], TimeLimit::Counted), 0);
        assert_eq!(score(NORMAL, &PICKS, TimeLimit::Counted), 0);
        let late = challenge_score(tables, LATE_CHALLENGE, PRIMER, &[], TimeLimit::Counted);
        assert_eq!(late, 0);
    }

    #[test]
    fn a_won_challenge_keeps_the_days_best_and_moves_the_score_watcher() {
        let mut harness = Harness::open(EFFIGY);

        let won = settle(&mut harness, HARD, end(FINISH_INDEX, true, 1)).unwrap();
        harness.relog();

        assert_eq!(scores(&won), (CHALLENGE, true, 353, 353));
        assert_eq!(harness.watcher_cur(EFFIGY_SCORE_WATCHER), 353);
        let again = settle(&mut harness, PRIMER, end(FINISH_INDEX, true, 1)).unwrap();
        assert_eq!(scores(&again), (CHALLENGE, true, 235, 353));
    }

    #[test]
    fn a_win_out_of_time_scores_without_its_time_limit() {
        let mut harness = Harness::open(EFFIGY);

        let won = settle(&mut harness, HARD, end(FINISH_INDEX, true, 0)).unwrap();

        assert_eq!(scores(&won), (CHALLENGE, true, 278, 278));
        assert_eq!(harness.watcher_cur(EFFIGY_SCORE_WATCHER), 278);
    }

    #[test]
    fn a_loss_or_a_lower_score_keeps_the_best_and_moves_nothing() {
        let mut harness = Harness::open(EFFIGY);

        let lost = settle(&mut harness, HARD, end(FINISH_INDEX, false, 0)).unwrap();
        assert_eq!(scores(&lost), (CHALLENGE, false, 353, 0));
        assert_eq!(harness.watcher_cur(EFFIGY_SCORE_WATCHER), 0);
        settle(&mut harness, HARD, end(FINISH_INDEX, true, 1));
        let lower = settle(&mut harness, PRIMER, end(FINISH_INDEX, true, 1)).unwrap();

        assert_eq!(scores(&lower), (CHALLENGE, true, 235, 353));
        assert_eq!(harness.watcher_cur(EFFIGY_SCORE_WATCHER), 353);
    }

    #[test]
    fn a_challenge_other_than_the_finish_index_fills_an_empty_result() {
        let mut harness = Harness::open(EFFIGY);

        let child = settle(&mut harness, HARD, end(201, true, 1));

        assert_eq!(child, Some(EffigyChallengeDungeonResultInfo::default()));
        assert!(effigy_details(&mut harness).is_empty());
        let mut closed = Harness::open(BANNER);
        assert_eq!(settle(&mut closed, HARD, end(FINISH_INDEX, true, 1)), None);
    }

    #[test]
    fn the_detail_lists_each_challenge_day_with_its_best_and_the_total() {
        let mut harness = Harness::open(EFFIGY);

        settle(&mut harness, PRIMER, end(FINISH_INDEX, true, 1));

        let details = effigy_details(&mut harness);
        let detail = details.last().unwrap();
        let days: Vec<(u32, u32, u32)> = detail
            .daily_info_list
            .iter()
            .map(|day| (day.day_index, day.challenge_id, day.challenge_max_score))
            .collect();
        assert_eq!(days, [(1, CHALLENGE, 235), (3, LATE_CHALLENGE, 0)]);
        assert_eq!(detail.cur_score, 235);
        let first_begin = u32::try_from(BEGIN.0 / 1000).unwrap();
        assert_eq!(detail.daily_info_list[0].begin_time, first_begin);
        assert!(detail.daily_info_list[1].begin_time > first_begin);
    }

    #[test]
    fn a_cancelled_run_reports_the_score_with_its_time_limit_and_the_best() {
        let mut harness = Harness::open(EFFIGY);
        settle(&mut harness, PRIMER, end(FINISH_INDEX, true, 1));
        let player = harness.player;

        let cancelled = settle_dungeon(&harness.world, player, run(HARD), DungeonEnd::Cancelled);
        let settled = settle_dungeon(&harness.world, player, run(HARD), DungeonEnd::Settled);

        assert_eq!(scores(&cancelled.unwrap()), (CHALLENGE, false, 353, 235));
        assert_eq!(settled, Some(EffigyChallengeDungeonResultInfo::default()));
    }
}
