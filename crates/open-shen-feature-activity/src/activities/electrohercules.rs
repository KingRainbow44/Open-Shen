//! Electrohercules Battle activity: stages, their open state and the level start.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    ElectroherculesBattleDetailInfo, ElectroherculesBattleLevelInfo,
    ElectroherculesBattleSettleNotify, ElectroherculesBattleStageInfo,
};
use open_shen_resources::{
    ElectroherculesLevelRow, ElectroherculesStageRow, NewActivityType, WatcherTriggerType,
};
use open_shen_types::Retcode;
use tracing::debug;

use crate::cond::exec::{CondAction, met_actions};
use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{ElectroherculesDetailBin, ElectroherculesLevelBin};
use crate::record::{Activities, read_detail, write_detail};
use crate::send_to;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_login,
    on_daily_refresh: send_info,
    detail,
    ..ActivityKind::base(NewActivityType::ElectroherculesBattle)
};

/// Seeds each level's best as this: no finish yet.
const NO_FINISH_TIME: u32 = u32::MAX;

/// Whether a gallery start or settle is valid, before the world checks the seam runs.
pub fn check_stage(world: &World, player: Entity, stage_id: u32) -> Result<(), Retcode> {
    let (activity, _) = opening_of_type(world, player, NewActivityType::ElectroherculesBattle)
        .ok_or(Retcode::ACTIVITY_CLOSE)?;
    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    if record.is_none_or(|record| record.content_closed) {
        return Err(Retcode::ACTIVITY_CLOSE);
    }

    let data = world.resource::<GameData>().0.clone();
    if !data.activity().electrohercules.stages.contains(stage_id) {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }

    let detail = read_detail::<ElectroherculesDetailBin>(world, player, activity);
    if !detail.is_some_and(|detail| is_stage_open(&detail, stage_id)) {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// The level config by stage and difficulty, `FAIL` without a level.
pub fn level_of(
    world: &World,
    stage_id: u32,
    difficulty: u32,
) -> Result<ElectroherculesLevelRow, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let level = data
        .activity()
        .electrohercules
        .level_of(stage_id, difficulty);

    level.cloned().ok_or(Retcode::FAIL)
}

/// The seam passes its world check.
pub fn gallery_settled(
    world: &mut World,
    player: Entity,
    stage_id: u32,
    level_id: u32,
    finish_time: u32,
    world_check: Result<(), Retcode>,
) {
    // Step 1: Report the finish and drop a failed stage check.
    let kind = WatcherTriggerType::ElectroherculesBattleFinishLevel;
    watcher::report_with(world, player, kind, &level_id, finish_level_step);

    let checked = world_check.and_then(|()| check_stage(world, player, stage_id));
    if let Err(retcode) = checked {
        return debug!("electrohercules stage {stage_id} settled: {retcode:?}");
    }

    // Step 2: Check the level belongs to the stage.
    let Some((activity, _)) =
        opening_of_type(world, player, NewActivityType::ElectroherculesBattle)
    else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().electrohercules;
    let Some(level) = tables.levels.get(level_id) else {
        return debug!("electrohercules level {level_id} has no row");
    };

    let listed = tables.stages.get(stage_id);
    if !listed.is_some_and(|stage| stage.level_id_list.contains(&level_id)) {
        return debug!("electrohercules level {level_id} is not of stage {stage_id}");
    }

    // Step 3: Record the best finish time.
    let mut detail =
        read_detail::<ElectroherculesDetailBin>(world, player, activity).unwrap_or_default();
    let is_new_record = record_finish_time(&mut detail, level_id, finish_time);
    write_detail(world, player, activity, &detail);

    let notify = ElectroherculesBattleSettleNotify {
        stage_id,
        gallery_id: level.gallery_id,
        difficulty: level.difficulty().unwrap_or(0),
        finish_time,
        is_new_record,
        ..ElectroherculesBattleSettleNotify::default()
    };

    send_to(world, player, notify);
    send_info(world, player, activity);
}

/// Books a finish time for a level, returning whether it beat the best.
fn record_finish_time(detail: &mut ElectroherculesDetailBin, level_id: u32, time: u32) -> bool {
    let record = detail
        .levels
        .entry(level_id)
        .or_insert_with(|| ElectroherculesLevelBin {
            min_finish_time: NO_FINISH_TIME,
            ..ElectroherculesLevelBin::default()
        });

    let is_new_record = time < record.min_finish_time;
    if is_new_record {
        record.min_finish_time = time;
    }

    record.is_finish = true;

    is_new_record
}

/// `param[0]` the level.
fn finish_level_step(config: &WatcherConfig, &level_id: &u32) -> Option<Step> {
    (config.param(0) == Some(level_id)).then_some(Step::Add(1))
}

/// `ELECTROHERCULES_BATTLE_OPEN_LEVEL`: one stage, then the info.
pub(crate) fn open_stage(world: &mut World, player: Entity, activity: ActivityId, stage_id: u32) {
    let Some(mut detail) = read_detail::<ElectroherculesDetailBin>(world, player, activity) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().electrohercules;
    // The param is looked up as a level id before the stage is found.
    if !tables.levels.contains(stage_id) || !tables.stages.contains(stage_id) {
        return debug!("electrohercules {activity:?}: no stage {stage_id} to open");
    }

    let at = detail.open_stages.partition_point(|&open| open < stage_id);
    if detail.open_stages.get(at) != Some(&stage_id) {
        detail.open_stages.insert(at, stage_id);
    }

    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// A record whose open conds were met before their execs were known opens their stages.
fn on_login(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<ElectroherculesDetailBin>(world, player, activity) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().electrohercules;

    let mut changed = false;
    for action in met_actions(world, player, activity) {
        let CondAction::OpenElectroherculesStage(stage_id) = action else {
            continue;
        };

        if !tables.levels.contains(stage_id) || !tables.stages.contains(stage_id) {
            continue;
        }

        if let Err(at) = detail.open_stages.binary_search(&stage_id) {
            detail.open_stages.insert(at, stage_id);
            changed = true;
        }
    }

    if changed {
        write_detail(world, player, activity, &detail);
    }
}

fn is_stage_open(detail: &ElectroherculesDetailBin, stage_id: u32) -> bool {
    detail.open_stages.binary_search(&stage_id).is_ok()
}

/// Every stage row with its levels and their records.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let saved = read_detail::<ElectroherculesDetailBin>(world, player, activity)?;
    let data = world.resource::<GameData>().0.clone();
    let stages = data.activity().electrohercules.stages.iter();
    let stage_info = |row: &ElectroherculesStageRow| ElectroherculesBattleStageInfo {
        stage_id: row.id,
        is_stage_open: is_stage_open(&saved, row.id),
        level_info_list: row
            .level_id_list
            .iter()
            .map(|&id| level_info(&saved, id))
            .collect(),
        ..ElectroherculesBattleStageInfo::default()
    };

    Some(Detail::ElectroherculesBattleInfo(
        ElectroherculesBattleDetailInfo {
            stage_info_list: stages.map(stage_info).collect(),
            ..ElectroherculesBattleDetailInfo::default()
        },
    ))
}

/// A level never settled reads as seeded: no finish yet.
fn level_info(saved: &ElectroherculesDetailBin, level_id: u32) -> ElectroherculesBattleLevelInfo {
    let record = saved.levels.get(&level_id);

    ElectroherculesBattleLevelInfo {
        level_id,
        is_finish: record.is_some_and(|record| record.is_finish),
        min_finish_time: record.map_or(NO_FINISH_TIME, |record| record.min_finish_time),
        ..ElectroherculesBattleLevelInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::{
        ActivityTables, ActivityWatcherRow, ElectroherculesLevelRow, ElectroherculesTables,
        NewActivityActionType, NewActivityRow, ResourcePack, Table, TriggerConfig, TypeName,
    };

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    const ELECTROHERCULES: u32 = 5173;
    const GALLERY: u32 = 71_022;
    /// Counts finishes of level 1.
    const FINISH_WATCHER: u32 = 1_517_301;

    fn pack() -> ResourcePack {
        pack_with(|_| {})
    }

    fn pack_with(edit: impl FnOnce(&mut ActivityTables)) -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: ELECTROHERCULES,
            activity_type: TypeName::Known(NewActivityType::ElectroherculesBattle),
            watchers: vec![FINISH_WATCHER],
            ..NewActivityRow::default()
        });

        let mut watchers: Vec<ActivityWatcherRow> = tables.watchers.iter().cloned().collect();
        let mut params: [Box<str>; 5] = Default::default();
        params[0] = "1".into();
        watchers.push(ActivityWatcherRow {
            id: FINISH_WATCHER,
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::ElectroherculesBattleFinishLevel),
                params,
            },
            progress: 10,
            ..ActivityWatcherRow::default()
        });

        tables.watchers = Table::from_rows("watchers", watchers).unwrap();
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let stage = |id, level_id_list| ElectroherculesStageRow { id, level_id_list };
        let level = |level_id, gallery_id, difficulty: &str| ElectroherculesLevelRow {
            level_id,
            gallery_id,
            level_difficulty: format!("ELECTROHERCULES_BATTLE_DIFFICULTY_{difficulty}"),
        };

        tables.electrohercules = ElectroherculesTables {
            stages: Table::from_rows("stages", vec![stage(1, vec![16]), stage(2, vec![1, 2])])
                .unwrap(),
            levels: Table::from_rows(
                "levels",
                vec![
                    level(1, GALLERY, "NORAML"),
                    level(2, GALLERY + 1, "HARD"),
                    level(16, GALLERY - 1, "NORAML"),
                ],
            )
            .unwrap(),
        };

        edit(&mut tables);

        let mut pack = test_pack();
        pack.set_activity(tables);

        pack
    }

    fn open(harness: &mut Harness, stage_id: u32) {
        let player = harness.player;
        open_stage(
            &mut harness.world,
            player,
            ActivityId(ELECTROHERCULES),
            stage_id,
        );
    }

    /// Each listed stage as (id, open, its levels).
    fn listed(harness: &Harness) -> Vec<(u32, bool, Vec<u32>)> {
        let info = activity_info(&harness.world, harness.player, ActivityId(ELECTROHERCULES));
        let Some(Detail::ElectroherculesBattleInfo(detail)) = info.and_then(|info| info.detail)
        else {
            panic!("no electrohercules detail");
        };

        let stages = detail.stage_info_list.iter().map(|stage| {
            let levels = stage.level_info_list.iter();
            assert!(levels.clone().all(|level| !level.is_finish));
            let levels = levels.map(|level| level.level_id).collect();

            (stage.stage_id, stage.is_stage_open, levels)
        });

        stages.collect()
    }

    #[test]
    fn the_open_exec_opens_a_stage_both_tables_know_and_sends_the_info() {
        let mut harness = Harness::open_in(ELECTROHERCULES, pack());

        open(&mut harness, 16);
        open(&mut harness, 404);
        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
        open(&mut harness, 2);
        open(&mut harness, 1);

        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 2);
        assert_eq!(
            listed(&harness),
            [(1, true, vec![16]), (2, true, vec![1, 2])]
        );
        harness.relog();
        assert!(listed(&harness)[1].1);
    }

    #[test]
    fn the_stage_checks_run_in_a_fixed_order() {
        let closed = Harness::new();
        let refused = check_stage(&closed.world, closed.player, 2);
        assert_eq!(refused, Err(Retcode::ACTIVITY_CLOSE));

        let mut harness = Harness::open_in(ELECTROHERCULES, pack());
        let check = |harness: &Harness, stage| check_stage(&harness.world, harness.player, stage);
        assert_eq!(check(&harness, 404), Err(Retcode::NOT_FOUND_CONFIG));
        assert_eq!(check(&harness, 2), Err(Retcode::FAIL));
        open(&mut harness, 2);
        assert_eq!(check(&harness, 2), Ok(()));

        let mut activities = harness.world.get_mut::<Activities>(harness.player).unwrap();
        let record = activities
            .records
            .get_mut(&ActivityId(ELECTROHERCULES))
            .unwrap();
        record.content_closed = true;
        assert_eq!(check(&harness, 2), Err(Retcode::ACTIVITY_CLOSE));
    }

    #[test]
    fn a_stages_difficulty_names_its_gallery() {
        let harness = Harness::open_in(ELECTROHERCULES, pack());
        let world = &harness.world;

        let gallery =
            |stage, difficulty| level_of(world, stage, difficulty).map(|level| level.gallery_id);
        assert_eq!(gallery(2, 1), Ok(GALLERY));
        assert_eq!(gallery(2, 2), Ok(GALLERY + 1));
        assert_eq!(gallery(2, 3), Err(Retcode::FAIL));
        assert_eq!(gallery(1, 2), Err(Retcode::FAIL));
    }

    #[test]
    fn a_record_whose_stage_open_exec_was_skipped_opens_it_on_login() {
        let action = NewActivityActionType::ElectroherculesBattleOpenLevel;
        let pack = pack_with(|tables| {
            let execs = vec![cond_exec(action, 2, None), cond_exec(action, 16, None)];
            add_day_one_cond(tables, ELECTROHERCULES, 5_173_003, execs);
        });

        let mut harness = Harness::open_in(ELECTROHERCULES, pack);
        let live = listed(&harness);
        let as_skipped_execs = |world: &mut World, player: Entity| {
            let activity = ActivityId(ELECTROHERCULES);
            write_detail(
                world,
                player,
                activity,
                &ElectroherculesDetailBin::default(),
            );
        };

        harness.relog_with(as_skipped_execs);

        assert_eq!(live, [(1, false, vec![16]), (2, true, vec![1, 2])]);
        assert_eq!(listed(&harness), live);
    }

    fn settle(harness: &mut Harness, stage_id: u32, level_id: u32, finish_time: u32) {
        let player = harness.player;
        let world = &mut harness.world;
        gallery_settled(world, player, stage_id, level_id, finish_time, Ok(()));
    }

    fn level_record(harness: &Harness, level_id: u32) -> (bool, u32) {
        let info = activity_info(&harness.world, harness.player, ActivityId(ELECTROHERCULES));
        let Some(Detail::ElectroherculesBattleInfo(detail)) = info.and_then(|info| info.detail)
        else {
            panic!("no electrohercules detail");
        };

        let levels = detail
            .stage_info_list
            .iter()
            .flat_map(|stage| &stage.level_info_list);
        let mut levels = levels.filter(|level| level.level_id == level_id);
        let level = levels.next().unwrap();

        (level.is_finish, level.min_finish_time)
    }

    #[test]
    fn a_settle_of_an_open_stage_keeps_its_fastest_finish() {
        let mut harness = Harness::open_in(ELECTROHERCULES, pack());
        open(&mut harness, 2);
        harness.sent();

        settle(&mut harness, 2, 1, 50);
        settle(&mut harness, 2, 1, 60);

        let notifies = harness.sent_of::<ElectroherculesBattleSettleNotify>();
        let shown = |notify: &ElectroherculesBattleSettleNotify| {
            (
                notify.gallery_id,
                notify.difficulty,
                notify.finish_time,
                notify.is_new_record,
            )
        };

        let shown: Vec<_> = notifies.iter().map(shown).collect();
        assert_eq!(shown, [(GALLERY, 1, 50, true), (GALLERY, 1, 60, false)]);
        assert_eq!(level_record(&harness, 1), (true, 50));
        assert_eq!(level_record(&harness, 2), (false, NO_FINISH_TIME));
        assert_eq!(harness.watcher_cur(FINISH_WATCHER), 2);
    }

    #[test]
    fn a_closed_stage_another_stages_level_or_a_failed_world_check_keeps_nothing() {
        let mut harness = Harness::open_in(ELECTROHERCULES, pack());
        let player = harness.player;

        settle(&mut harness, 2, 1, 50);
        open(&mut harness, 2);
        settle(&mut harness, 2, 16, 50);
        let refused = Err(Retcode::NOT_IN_SELF_SCENE);
        gallery_settled(&mut harness.world, player, 2, 1, 40, refused);

        assert!(
            harness
                .sent_of::<ElectroherculesBattleSettleNotify>()
                .is_empty()
        );
        assert_eq!(level_record(&harness, 1), (false, NO_FINISH_TIME));
        assert_eq!(harness.watcher_cur(FINISH_WATCHER), 2);
    }
}
