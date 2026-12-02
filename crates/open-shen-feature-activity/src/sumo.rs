//! Official `SumoActivity` without its teams, dungeons and galleries: the schedule's stages.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::{DailyRules, begin_secs_by_open_day};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{SumoActivityDetailInfo, SumoStageData};
use open_shen_resources::NewActivityType;
use tracing::debug;

use crate::cond_exec::{CondAction, met_actions};
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{SumoDetailBin, SumoStageBin};
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_pre_start: lay_out_stages,
    on_login: lay_out_held,
    detail,
    ..ActivityKind::base(NewActivityType::Sumo)
};

/// Official `onPreStart`: every stage of the record's schedule, closed.
fn lay_out_stages(world: &mut World, player: Entity, activity: ActivityId) {
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let Some(schedule) = record.map(|record| record.schedule_id) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let stage_ids = data.activity().sumo.stages_of(schedule.0);
    if stage_ids.is_empty() {
        debug!("sumo schedule {schedule:?} has no stage row");
    }

    let stages = stage_ids
        .into_iter()
        .map(|id| (id, SumoStageBin::default()))
        .collect();
    let saved = SumoDetailBin {
        stages,
        ..SumoDetailBin::default()
    };
    write_detail(world, player, activity, &saved);
}

/// Not official: a record opened before stages were saved gets them, and the opens met since.
fn lay_out_held(world: &mut World, player: Entity, activity: ActivityId) {
    let held = read_detail::<SumoDetailBin>(world, player, activity);
    if held.is_none_or(|saved| !saved.stages.is_empty()) {
        return;
    }

    lay_out_stages(world, player, activity);
    for action in met_actions(world, player, activity) {
        if let CondAction::OpenSumoStage(stage) = action {
            open_stage(world, player, activity, stage);
        }
    }
}

/// Official `openStage` for `OPEN_SUMO_STAGE`: a stage of the schedule opens, then the info.
pub(crate) fn open_stage(world: &mut World, player: Entity, activity: ActivityId, stage: u32) {
    let Some(mut saved) = read_detail::<SumoDetailBin>(world, player, activity) else {
        return;
    };
    let Some(held) = saved.stages.get_mut(&stage) else {
        return debug!("sumo stage {stage} is not of the record's schedule, not opened");
    };

    held.is_open = true;
    write_detail(world, player, activity, &saved);
    send_info(world, player, activity);
}

/// Official `toClient`: each stage with its open time from its `openDay`.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let saved = read_detail::<SumoDetailBin>(world, player, activity)?;
    let begin = world.get::<Activities>(player)?.get(activity)?.begin;
    let rules = *world.resource::<DailyRules>();
    let rows = &world.resource::<GameData>().0.activity().sumo.stages;

    let stage_data = |(&stage_id, stage): (&u32, &SumoStageBin)| {
        let open_day = rows.get(stage_id).map(|row| row.open_day);
        if open_day.is_none() {
            debug!("sumo stage {stage_id} has no row, sent without its open time");
        }
        let data = SumoStageData {
            stage_id,
            max_score: stage.max_score,
            is_open: stage.is_open,
            open_time: open_day.map_or(0, |day| begin_secs_by_open_day(day, begin, rules)),
            ..SumoStageData::default()
        };
        (stage_id, data)
    };
    let sumo_stage_map = saved.stages.iter().map(stage_data).collect();

    Some(Detail::SumoInfo(SumoActivityDetailInfo {
        sumo_stage_map,
        difficulty_id: saved.difficulty_id,
        last_stage_id: saved.last_stage_id,
        ..SumoActivityDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::{
        ActivityCondExec, ActivityCondRow, NewActivityActionType, NewActivityCondType,
        NewActivityRow, ResourcePack, SumoStageRow, Table, TypeName,
    };

    use super::*;
    use crate::testing::*;

    const SUMO: u32 = 5094;

    fn pack() -> ResourcePack {
        pack_opening_on("7")
    }

    /// The day `day` cond opens stage 2.
    fn pack_opening_on(day: &str) -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: SUMO,
            activity_type: TypeName::Known(NewActivityType::Sumo),
            ..NewActivityRow::default()
        });
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let stage = |id, schedule_id, open_day| SumoStageRow {
            id,
            schedule_id,
            open_day,
        };
        let stages = vec![stage(1, 1, 1), stage(2, 1, 2), stage(3, 2, 1)];
        tables.sumo.stages = Table::from_rows("sumo stages", stages).unwrap();
        let open = ActivityCondRow {
            cond_id: 5_094_001,
            items: vec![cond_item(NewActivityCondType::DaysGreatEqual, &[day])],
            meet_exec: vec![ActivityCondExec {
                exec_type: TypeName::Known(NewActivityActionType::OpenSumoStage),
                param: vec!["2".to_owned()],
            }],
            ..ActivityCondRow::default()
        };
        add_cond(&mut tables, SUMO, open);
        let mut pack = test_pack();
        pack.set_activity(tables);
        pack
    }

    fn stages(harness: &Harness) -> Vec<(u32, bool, u32)> {
        let Some(Detail::SumoInfo(info)) = detail(&harness.world, harness.player, ActivityId(SUMO))
        else {
            panic!("no sumo detail");
        };
        let mut stages: Vec<(u32, bool, u32)> = info
            .sumo_stage_map
            .into_iter()
            .map(|(id, stage)| (id, stage.is_open, stage.open_time))
            .collect();
        stages.sort_unstable();
        stages
    }

    fn day_secs(harness: &Harness, open_day: u32) -> u32 {
        let rules = *harness.world.resource::<DailyRules>();
        begin_secs_by_open_day(open_day, BEGIN, rules)
    }

    #[test]
    fn a_new_record_lays_out_its_schedules_stages_closed() {
        let harness = Harness::open_in(SUMO, pack());

        let expected = vec![
            (1, false, day_secs(&harness, 1)),
            (2, false, day_secs(&harness, 2)),
        ];
        assert_eq!(stages(&harness), expected);
    }

    #[test]
    fn the_open_exec_opens_its_stage_and_resends_the_info() {
        let mut harness = Harness::open_in(SUMO, pack());
        let player = harness.player;

        open_stage(&mut harness.world, player, ActivityId(SUMO), 2);
        harness.settle();

        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 1);
        assert_eq!(stages(&harness)[1], (2, true, day_secs(&harness, 2)));
    }

    #[test]
    fn a_stage_of_another_schedule_is_not_opened() {
        let mut harness = Harness::open_in(SUMO, pack());
        let player = harness.player;

        open_stage(&mut harness.world, player, ActivityId(SUMO), 3);
        harness.settle();

        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
        assert!(stages(&harness).iter().all(|&(_, is_open, _)| !is_open));
    }

    #[test]
    fn a_record_held_from_before_its_layout_gets_its_stages_and_met_opens_at_login() {
        let mut harness = Harness::open_in(SUMO, pack_opening_on("1"));
        harness.clear_detail(SUMO);

        harness.relog();

        let expected = vec![
            (1, false, day_secs(&harness, 1)),
            (2, true, day_secs(&harness, 2)),
        ];
        assert_eq!(stages(&harness), expected);
    }
}
