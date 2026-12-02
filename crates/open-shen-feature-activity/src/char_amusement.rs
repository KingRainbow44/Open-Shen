//! Official `CharAmusementActivity`'s stage records: each stage's best finish time.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{CharAmusementDetailInfo, CharAmusementStageData};
use open_shen_resources::{CharAmusementStageRow, NewActivityType, WatcherTriggerType};
use open_shen_types::Retcode;
use tracing::debug;

use crate::calendar::schedule_day_index;
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::CharAmusementDetailBin;
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_daily_refresh: send_info,
    detail,
    ..ActivityKind::base(NewActivityType::CharAmusement)
};

/// Official `onMultistagePlayEnd` on a win; a loss only sends the notify 7.2 cannot carry.
pub fn finish_stage(world: &mut World, player: Entity, stage_id: u32, finish_time_s: u32) {
    let opening = opening_of_type(world, player, NewActivityType::CharAmusement);
    let Some((activity, _)) = opening else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let stage = data.activity().char_amusement.stages.get(stage_id);
    if !stage.is_some_and(|stage| is_open(stage, day(world, player, activity))) {
        return debug!("char amusement stage {stage_id} is not open, its finish is not recorded");
    }

    let detail = read_detail::<CharAmusementDetailBin>(world, player, activity);
    let mut detail = detail.unwrap_or_default();
    let record = detail.finish_times.entry(stage_id).or_default();
    if *record == 0 || finish_time_s < *record {
        *record = finish_time_s;
    }
    write_detail(world, player, activity, &detail);

    let kind = WatcherTriggerType::CharAmusementFinishStageId;
    watcher::report_with(world, player, kind, &stage_id, finish_stage_step);
    send_info(world, player, activity);
}

/// Official `checkGeneralMatch`'s char amusement activity checks: the one param is an open stage.
pub fn check_match(world: &World, player: Entity, params: &[u32]) -> Result<(), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::CharAmusement);
    let (activity, _) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let [stage_id] = params else {
        return Err(Retcode::FAIL);
    };

    let data = world.resource::<GameData>().0.clone();
    let stage = data.activity().char_amusement.stages.get(*stage_id);
    if !stage.is_some_and(|stage| is_open(stage, day(world, player, activity))) {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// Official `isOpenByStageId`, from the stage's `dayIndex` as server execs open it (079).
fn is_open(stage: &CharAmusementStageRow, day: u32) -> bool {
    day >= stage.day_index
}

fn day(world: &World, player: Entity, activity: ActivityId) -> u32 {
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let schedule = record.map(|record| record.schedule_id);
    schedule
        .and_then(|schedule| schedule_day_index(world, schedule))
        .unwrap_or(0)
}

/// Official `CharAmusementFinishStageWatcher`: `param[0]` the stage.
fn finish_stage_step(config: &WatcherConfig, stage_id: &u32) -> Option<Step> {
    (config.param(0) == Some(*stage_id)).then_some(Step::Add(1))
}

/// Official `toClient`: every stage row, open from its day, with its record or 0.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let records = read_detail::<CharAmusementDetailBin>(world, player, activity)?;
    let day = day(world, player, activity);
    let data = world.resource::<GameData>().0.clone();
    let stage_data = |stage: &CharAmusementStageRow| CharAmusementStageData {
        stage_id: stage.stage_id,
        is_open: is_open(stage, day),
        finish_time: records
            .finish_times
            .get(&stage.stage_id)
            .copied()
            .unwrap_or_default(),
        ..CharAmusementStageData::default()
    };
    let stage_data_list = data
        .activity()
        .char_amusement
        .stages
        .iter()
        .map(stage_data)
        .collect();

    Some(Detail::CharAmusementInfo(CharAmusementDetailInfo {
        stage_data_list,
        ..CharAmusementDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;

    use super::*;
    use crate::testing::*;

    fn best(harness: &Harness, stage_id: u32) -> Option<u32> {
        let activity = ActivityId(AMUSEMENT);
        let detail =
            read_detail::<CharAmusementDetailBin>(&harness.world, harness.player, activity);
        detail.and_then(|detail| detail.finish_times.get(&stage_id).copied())
    }

    fn finish(harness: &mut Harness, stage_id: u32, finish_time_s: u32) {
        let player = harness.player;
        finish_stage(&mut harness.world, player, stage_id, finish_time_s);
        harness.settle();
    }

    fn stage_watcher(harness: &Harness) -> u32 {
        harness.watcher_cur(AMUSEMENT_WATCHER)
    }

    #[test]
    fn a_won_stage_keeps_its_best_time_through_a_relog() {
        let mut harness = Harness::open(AMUSEMENT);

        finish(&mut harness, AMUSEMENT_STAGE, 90);
        finish(&mut harness, AMUSEMENT_STAGE, 120);
        assert_eq!(best(&harness, AMUSEMENT_STAGE), Some(90));
        finish(&mut harness, AMUSEMENT_STAGE, 60);
        harness.relog();

        assert_eq!(best(&harness, AMUSEMENT_STAGE), Some(60));
    }

    #[test]
    fn the_detail_lists_every_stage_open_from_its_day_with_its_record() {
        let mut harness = Harness::open(AMUSEMENT);

        finish(&mut harness, AMUSEMENT_STAGE, 75);

        let infos = harness.sent_of::<ActivityInfoNotify>();
        let detail = infos.iter().find_map(|notify| {
            match notify.activity_info.as_ref()?.detail.as_ref()? {
                Detail::CharAmusementInfo(detail) => Some(detail.clone()),
                _ => None,
            }
        });
        let stages: Vec<(u32, bool, u32)> = detail
            .unwrap()
            .stage_data_list
            .iter()
            .map(|stage| (stage.stage_id, stage.is_open, stage.finish_time))
            .collect();
        let expected = [
            (AMUSEMENT_STAGE, true, 75),
            (LATE_AMUSEMENT_STAGE, false, 0),
            (RANDOM_AMUSEMENT_STAGE, true, 0),
            (STRAY_AMUSEMENT_STAGE, true, 0),
            (NO_TRIAL_AMUSEMENT_STAGE, true, 0),
        ];
        assert_eq!(stages, expected);
    }

    #[test]
    fn a_stage_not_yet_open_or_a_closed_activity_records_nothing() {
        let mut harness = Harness::open(AMUSEMENT);

        finish(&mut harness, LATE_AMUSEMENT_STAGE, 90);
        finish(&mut harness, 404, 90);

        assert_eq!(best(&harness, LATE_AMUSEMENT_STAGE), None);
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
        let mut closed = Harness::open(BANNER);
        finish(&mut closed, AMUSEMENT_STAGE, 90);
        assert!(closed.sent_of::<ActivityInfoNotify>().is_empty());
    }

    #[test]
    fn a_match_needs_the_opening_activity_and_one_open_stage() {
        let harness = Harness::open(AMUSEMENT);
        let check = |params: &[u32]| check_match(&harness.world, harness.player, params);
        let closed = Harness::open(BANNER);

        assert_eq!(check(&[AMUSEMENT_STAGE]), Ok(()));
        assert_eq!(check(&[]), Err(Retcode::FAIL));
        assert_eq!(
            check(&[AMUSEMENT_STAGE, AMUSEMENT_STAGE]),
            Err(Retcode::FAIL)
        );
        assert_eq!(check(&[LATE_AMUSEMENT_STAGE]), Err(Retcode::FAIL));
        assert_eq!(check(&[404]), Err(Retcode::FAIL));
        let refused = check_match(&closed.world, closed.player, &[AMUSEMENT_STAGE]);
        assert_eq!(refused, Err(Retcode::ACTIVITY_CLOSE));
    }

    #[test]
    fn a_won_stage_moves_its_finish_stage_watcher() {
        let mut harness = Harness::open(AMUSEMENT);

        finish(&mut harness, RANDOM_AMUSEMENT_STAGE, 90);
        assert_eq!(stage_watcher(&harness), 0);
        finish(&mut harness, AMUSEMENT_STAGE, 90);

        assert_eq!(stage_watcher(&harness), 1);
    }
}
