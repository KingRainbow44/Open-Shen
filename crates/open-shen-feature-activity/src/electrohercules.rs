//! Official `ElectroherculesBattleActivity`: its stages, their open state and the level start.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{
    ElectroherculesBattleDetailInfo, ElectroherculesBattleLevelInfo, ElectroherculesBattleStageInfo,
};
use open_shen_resources::{ElectroherculesStageRow, NewActivityType};
use open_shen_types::Retcode;
use tracing::debug;

use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::ElectroherculesDetailBin;
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_daily_refresh: send_info,
    detail,
    ..ActivityKind::base(NewActivityType::ElectroherculesBattle)
};

/// Official `onPreStart` seeds each level's best as this: no finish yet.
const NO_FINISH_TIME: u32 = u32::MAX;

/// Official `isGalleryStartOrSettleValid` before its world checks, which the seam runs.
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

/// Official `findLevelConfigByStageAndDifficulty`'s gallery, `FAIL` without a level.
pub fn level_gallery(world: &World, stage_id: u32, difficulty: u32) -> Result<u32, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let level = data
        .activity()
        .electrohercules
        .level_of(stage_id, difficulty);
    level.map(|level| level.gallery_id).ok_or(Retcode::FAIL)
}

/// Official `execAction`'s `ELECTROHERCULES_BATTLE_OPEN_LEVEL`: one stage, then the info.
pub(crate) fn open_stage(world: &mut World, player: Entity, activity: ActivityId, stage_id: u32) {
    let Some(mut detail) = read_detail::<ElectroherculesDetailBin>(world, player, activity) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().electrohercules;
    // Official looks the param up as a level id before it finds the stage.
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

fn is_stage_open(detail: &ElectroherculesDetailBin, stage_id: u32) -> bool {
    detail.open_stages.binary_search(&stage_id).is_ok()
}

/// Official `toClient`: every stage row with its levels; no level finishes until its settle.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let saved = read_detail::<ElectroherculesDetailBin>(world, player, activity)?;
    let data = world.resource::<GameData>().0.clone();
    let stages = data.activity().electrohercules.stages.iter();
    let stage_info = |row: &ElectroherculesStageRow| ElectroherculesBattleStageInfo {
        stage_id: row.id,
        is_stage_open: is_stage_open(&saved, row.id),
        level_info_list: row.level_id_list.iter().map(|&id| unfinished(id)).collect(),
        ..ElectroherculesBattleStageInfo::default()
    };

    Some(Detail::ElectroherculesBattleInfo(
        ElectroherculesBattleDetailInfo {
            stage_info_list: stages.map(stage_info).collect(),
            ..ElectroherculesBattleDetailInfo::default()
        },
    ))
}

/// Official's settle records a level's finish; no electrohercules gallery settles here yet.
fn unfinished(level_id: u32) -> ElectroherculesBattleLevelInfo {
    ElectroherculesBattleLevelInfo {
        level_id,
        is_finish: false,
        min_finish_time: NO_FINISH_TIME,
        ..ElectroherculesBattleLevelInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::{
        ElectroherculesLevelRow, ElectroherculesTables, NewActivityRow, ResourcePack, Table,
        TypeName,
    };

    use super::*;
    use crate::info::activity_info;
    use crate::testing::*;

    const ELECTROHERCULES: u32 = 5173;
    const GALLERY: u32 = 71_022;

    fn pack() -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(NewActivityRow {
            activity_id: ELECTROHERCULES,
            activity_type: TypeName::Known(NewActivityType::ElectroherculesBattle),
            ..NewActivityRow::default()
        });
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
    fn the_stage_check_follows_officials_order() {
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

        assert_eq!(level_gallery(world, 2, 1), Ok(GALLERY));
        assert_eq!(level_gallery(world, 2, 2), Ok(GALLERY + 1));
        assert_eq!(level_gallery(world, 2, 3), Err(Retcode::FAIL));
        assert_eq!(level_gallery(world, 1, 2), Err(Retcode::FAIL));
    }
}
