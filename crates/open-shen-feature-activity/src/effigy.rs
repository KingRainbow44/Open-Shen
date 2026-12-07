//! Effigy daily records: each challenge day's best score.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::{WorldKind, WorldOwner};
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_player_core::item::{self, ActionReason};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    ActionReasonType, EffigyActivityDetailInfo, EffigyChallengeDungeonResultInfo,
    EffigyChallengeInfoNotify, EffigyDailyInfo, SelectEffigyChallengeConditionReq,
    SelectEffigyChallengeConditionRsp, TakeEffigyFirstPassRewardReq, TakeEffigyFirstPassRewardRsp,
};
use open_shen_resources::{
    EffigyConditionType, EffigyTables, NewActivityType, WatcherTriggerType, reward,
};
use open_shen_types::{ItemLimitType, Retcode};
use tracing::{debug, warn};

use crate::calendar::schedule_day_index;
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

/// Whether the challenge score counts a picked time limit.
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

/// 0 without the challenge or its difficulty row.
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

    // Saturating cast: a negative total clamps to 0.
    (total * f64::from(row.score_ratio)).ceil() as u32
}

/// An empty result off the finish challenge index.
pub(crate) fn settle_challenge(
    world: &mut World,
    player: Entity,
    run: EffigyRun,
    end: ChallengeEnd,
) -> Option<EffigyChallengeDungeonResultInfo> {
    // Step 1: Check the challenge ended on the finishing index.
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

    // Step 2: Score the run and raise the best score.
    let scored = ScoredRun { tables, run, end };
    let mut saved = read_detail::<EffigyDetailBin>(world, player, activity).unwrap_or_default();
    let Raised { cur, best, beat_best } = scored.raise_best(&mut saved, challenge.day_index);

    let result = EffigyChallengeDungeonResultInfo {
        challenge_id: run.challenge_id,
        is_success: end.success,
        challenge_score: cur,
        challenge_max_score: best,
        ..EffigyChallengeDungeonResultInfo::default()
    };

    write_detail(world, player, activity, &saved);
    if beat_best {
        let total = saved.max_scores.values().sum::<u32>();
        let kind = WatcherTriggerType::EffigyChallengeScore;
        watcher::report_with(world, player, kind, &total, refresh_to_total);
    }

    send_info(world, player, activity);

    Some(result)
}

/// A run's tables, picks and end, which its score and best score are read against.
struct ScoredRun<'a> {
    tables: &'a EffigyTables,
    run: EffigyRun<'a>,
    end: ChallengeEnd,
}

/// The run's score, the saved best after it and whether it raised the best.
struct Raised {
    cur: u32,
    best: u32,
    beat_best: bool,
}

impl ScoredRun<'_> {
    /// The run's score under `time_limit`.
    fn score(&self, time_limit: TimeLimit) -> u32 {
        let Self { tables, run, .. } = self;
        challenge_score(
            tables,
            run.challenge_id,
            run.difficulty,
            run.conditions,
            time_limit,
        )
    }

    /// Raises the day's saved best when a won run beats it.
    fn raise_best(&self, saved: &mut EffigyDetailBin, day_index: u32) -> Raised {
        let end = self.end;
        let mut cur = self.score(TimeLimit::Counted);
        let best = saved.max_scores.entry(day_index).or_default();
        let mut beat_best = false;
        if end.success {
            if end.in_limit_time == 0 {
                cur = self.score(TimeLimit::Dropped);
            }

            if cur > *best {
                *best = cur;
                beat_best = true;
            }
        }

        Raised { cur, best: *best, beat_best }
    }
}

/// The effigy challenge score watcher reads no params, only the summed bests.
fn refresh_to_total(_: &WatcherConfig, total: &u32) -> Option<Step> {
    Some(Step::Set(*total))
}

/// Only a cancelled run's result is filled.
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

/// The world hears the picks' score, nothing is kept.
pub(crate) fn on_select_condition(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SelectEffigyChallengeConditionReq,
) -> SelectEffigyChallengeConditionRsp {
    let selected = select_condition(world, ctx, &req);
    if let Err(retcode) = selected {
        debug!("{} cannot pick effigy conditions: {retcode:?}", ctx.uid);
    }

    // Nothing of the picks is echoed.
    SelectEffigyChallengeConditionRsp {
        retcode: selected.err().unwrap_or(Retcode::SUCC).0,
        ..SelectEffigyChallengeConditionRsp::default()
    }
}

fn select_condition(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &SelectEffigyChallengeConditionReq,
) -> Result<(), Retcode> {
    let opening = opening_of_type(world, ctx.player, NewActivityType::Effigy);
    let (_, schedule) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let owner = *world.resource::<WorldOwner>();
    if owner.uid != ctx.uid || owner.kind == WorldKind::Home {
        return Err(Retcode::FAIL);
    }

    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().effigy;
    let challenge = tables.challenges.get(req.challenge_id);
    let challenge = challenge.ok_or(Retcode::FAIL)?;
    if schedule_day_index(world, schedule).unwrap_or(0) < challenge.day_index {
        return Err(Retcode::FAIL);
    }

    let score = challenge_score(
        tables,
        req.challenge_id,
        req.difficulty_id,
        &req.condition_id_list,
        TimeLimit::Counted,
    );
    let notify = EffigyChallengeInfoNotify {
        condition_id_list: req.condition_id_list.clone(),
        challenge_score: score,
        challenge_id: req.challenge_id,
        difficulty_id: req.difficulty_id,
        ..EffigyChallengeInfoNotify::default()
    };

    send(world, Recipient::World { except: None }, notify);

    Ok(())
}

/// The reply names the challenge once the effigy is open.
pub(crate) fn on_take_first_pass_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeEffigyFirstPassRewardReq,
) -> TakeEffigyFirstPassRewardRsp {
    let taken = take_first_pass_reward(world, ctx.player, req.challenge_id);
    if let Err(retcode) = taken {
        debug!(
            "{} cannot take an effigy first pass reward: {retcode:?}",
            ctx.uid
        );
    }

    let retcode = taken.err().unwrap_or(Retcode::SUCC);
    let echoed = retcode != Retcode::ACTIVITY_CLOSE;

    TakeEffigyFirstPassRewardRsp {
        challenge_id: if echoed { req.challenge_id } else { 0 },
        retcode: retcode.0,
        ..TakeEffigyFirstPassRewardRsp::default()
    }
}

fn take_first_pass_reward(
    world: &mut World,
    player: Entity,
    challenge_id: u32,
) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Effigy);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().effigy;
    let challenge = tables.challenges.get(challenge_id).ok_or(Retcode::FAIL)?;
    let day = challenge.day_index;
    if day_challenges(tables).get(&day) != Some(&challenge_id) {
        return Err(Retcode::FAIL);
    }

    let mut saved = read_detail::<EffigyDetailBin>(world, player, activity).unwrap_or_default();
    if saved.first_pass_taken.contains(&day) {
        return Err(Retcode::EFFIGY_FIRST_PASS_REWARD_HAS_TAKEN);
    }

    if saved.max_scores.get(&day).is_none_or(|best| *best == 0) {
        return Err(Retcode::FAIL);
    }

    let items = reward::items(&data, challenge.first_pass_reward_id).map_err(|error| {
        warn!("effigy challenge {challenge_id} has no first pass reward: {error}");
        Retcode::FAIL
    })?;

    let reason = ActionReason::limited(
        ActionReasonType::EFFIGY_FIRST_PASS_REWARD,
        ItemLimitType::ACTIVITY_EFFIGY_REWARD,
    );
    item::check_grant(world, player, &items, reason).map_err(|code| Retcode(code.0))?;
    item::grant(world, player, &items, reason);
    saved.first_pass_taken.push(day);
    saved.first_pass_taken.sort_unstable();
    write_detail(world, player, activity, &saved);

    send_info(world, player, activity);

    Ok(())
}

/// A daily record is keyed by day.
///
/// A later row of the same day wins.
fn day_challenges(tables: &EffigyTables) -> BTreeMap<u32, u32> {
    let mut days = BTreeMap::new();
    for challenge in tables.challenges.iter() {
        days.insert(challenge.day_index, challenge.id);
    }

    days
}

/// Each challenge day with its best, then the summed bests.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = world.get::<Activities>(player)?.get(activity)?;
    let saved = read_detail::<EffigyDetailBin>(world, player, activity)?;
    let rules = *world.resource::<DailyRules>();
    let data = world.resource::<GameData>().0.clone();

    let days = day_challenges(&data.activity().effigy);
    let daily_info_list = days.into_iter().map(|(day_index, challenge_id)| {
        let best = saved.max_scores.get(&day_index).copied();
        EffigyDailyInfo {
            day_index,
            challenge_id,
            challenge_max_score: best.unwrap_or(0),
            is_first_pass_reward_taken: saved.first_pass_taken.contains(&day_index),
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
        ChallengeEnd { index, success, in_limit_time }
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

    fn select(
        harness: &mut Harness,
        challenge_id: u32,
        condition_id_list: &[u32],
    ) -> SelectEffigyChallengeConditionRsp {
        let req = SelectEffigyChallengeConditionReq {
            challenge_id,
            difficulty_id: HARD,
            condition_id_list: condition_id_list.to_vec(),
            ..SelectEffigyChallengeConditionReq::default()
        };
        harness.request(req.into())
    }

    fn take_first_pass(harness: &mut Harness, challenge_id: u32) -> TakeEffigyFirstPassRewardRsp {
        let req = TakeEffigyFirstPassRewardReq {
            challenge_id,
            ..TakeEffigyFirstPassRewardReq::default()
        };
        harness.request(req.into())
    }

    #[test]
    fn a_condition_pick_tells_the_world_its_score_and_echoes_nothing() {
        let mut harness = Harness::open(EFFIGY);

        let rsp = select(&mut harness, CHALLENGE, &PICKS);

        assert_eq!(rsp, SelectEffigyChallengeConditionRsp::default());
        let told = harness.sent_of::<EffigyChallengeInfoNotify>();
        let expected = EffigyChallengeInfoNotify {
            condition_id_list: PICKS.to_vec(),
            challenge_score: 353,
            challenge_id: CHALLENGE,
            difficulty_id: HARD,
            ..EffigyChallengeInfoNotify::default()
        };

        assert_eq!(told, [expected]);
        assert_eq!(saved(&harness), EffigyDetailBin::default());
    }

    #[test]
    fn a_condition_pick_before_its_day_off_the_own_big_world_or_without_an_effigy_is_refused() {
        let mut harness = Harness::open(EFFIGY);
        let fail = Retcode::FAIL.0;

        let early = select(&mut harness, LATE_CHALLENGE, &[]);
        let unknown = select(&mut harness, 404, &[]);

        harness
            .world
            .insert_resource(WorldOwner { uid: UID, kind: WorldKind::Home });

        let home = select(&mut harness, CHALLENGE, &PICKS);
        let mut closed = Harness::new();
        let no_effigy = select(&mut closed, CHALLENGE, &PICKS);

        let retcodes = [early, unknown, home, no_effigy].map(|rsp| rsp.retcode);
        assert_eq!(retcodes, [fail, fail, fail, Retcode::ACTIVITY_CLOSE.0]);
        assert!(harness.sent_of::<EffigyChallengeInfoNotify>().is_empty());
    }

    #[test]
    fn the_first_pass_reward_pays_once_after_a_scored_day() {
        let mut harness = Harness::open(EFFIGY);
        settle(&mut harness, PRIMER, end(FINISH_INDEX, true, 1));
        harness.sent();

        let taken = take_first_pass(&mut harness, CHALLENGE);
        let again = take_first_pass(&mut harness, CHALLENGE);

        assert_eq!((taken.retcode, taken.challenge_id), (0, CHALLENGE));

        let has_taken = Retcode::EFFIGY_FIRST_PASS_REWARD_HAS_TAKEN.0;
        assert_eq!((again.retcode, again.challenge_id), (has_taken, CHALLENGE));
        assert_eq!(harness.count(GEM), 5);
        assert_eq!(saved(&harness).first_pass_taken, [1]);

        let details = effigy_details(&mut harness);
        let taken_days: Vec<bool> = details[0]
            .daily_info_list
            .iter()
            .map(|day| day.is_first_pass_reward_taken)
            .collect();
        assert_eq!(taken_days, [true, false]);
    }

    #[test]
    fn the_first_pass_reward_refuses_an_unscored_or_unknown_challenge_or_a_closed_effigy() {
        let mut harness = Harness::open(EFFIGY);
        let fail = Retcode::FAIL.0;

        let unscored = take_first_pass(&mut harness, CHALLENGE);
        let unknown = take_first_pass(&mut harness, 404);
        let mut closed = Harness::new();
        let no_effigy = take_first_pass(&mut closed, CHALLENGE);

        assert_eq!((unscored.retcode, unscored.challenge_id), (fail, CHALLENGE));
        assert_eq!((unknown.retcode, unknown.challenge_id), (fail, 404));
        let close = Retcode::ACTIVITY_CLOSE.0;
        assert_eq!((no_effigy.retcode, no_effigy.challenge_id), (close, 0));
        assert_eq!(harness.count(GEM), 0);
    }

    fn saved(harness: &Harness) -> EffigyDetailBin {
        let detail = read_detail(&harness.world, harness.player, ActivityId(EFFIGY));
        detail.unwrap_or_default()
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
