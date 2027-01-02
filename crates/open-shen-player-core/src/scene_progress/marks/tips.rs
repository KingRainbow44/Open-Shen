//! The map's element trial tips.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GetMapMarkTipsReq, GetMapMarkTipsRsp, MapMarkTipsInfo, MapMarkTipsType,
};
use open_shen_resources::ResourcePack;
use open_shen_types::PointId;
use tracing::debug;

/// The entrance point of each element trial dungeon, once.
///
/// A trial without one is skipped.
pub fn element_trial_points(data: &ResourcePack) -> BTreeSet<PointId> {
    let entrances = &data.scene().dungeon_entrances;
    let mut points = BTreeSet::new();
    for trial in data.dungeon().element_trials.iter() {
        match entrances.get(&trial.dungeon_id) {
            Some(&point) => {
                points.insert(point);
            }
            None => debug!("element trial dungeon {} has no entrance", trial.dungeon_id),
        }
    }

    points
}

/// The one trial entry is sent even when it lists no point.
pub(in crate::scene_progress) fn on_get_map_mark_tips(
    world: &mut World,
    _ctx: &HandlerCtx,
    _req: GetMapMarkTipsReq,
) -> GetMapMarkTipsRsp {
    let points = element_trial_points(&world.resource::<GameData>().0);
    let trial = MapMarkTipsInfo {
        tips_type: MapMarkTipsType::DUNGEON_ELEMENT_TRIAL,
        point_id_list: points.into_iter().map(|point| point.0).collect(),
        ..MapMarkTipsInfo::default()
    };

    GetMapMarkTipsRsp {
        mark_tips_list: vec![trial],
        ..GetMapMarkTipsRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use open_shen_resources::{
        DungeonElementChallengeRow, DungeonTables, ScenePoint, ScenePointKind, ScenePoints,
        SceneTables, Table, dungeon_entrances,
    };
    use open_shen_types::{DungeonId, SceneId};

    use super::*;
    use crate::basic::testing::Harness;

    /// 7.2's Mondstadt trial door, scene 3's point 22, and the exit beside it.
    const TRIAL_DOOR: PointId = PointId(22);
    const TRIAL_EXIT: PointId = PointId(23);
    const OTHER_DOOR: PointId = PointId(30);

    fn pack() -> ResourcePack {
        let point = |kind, dungeon_ids: &[u32], entry_point_id| ScenePoint {
            kind,
            dungeon_ids: dungeon_ids.iter().copied().map(DungeonId).collect(),
            entry_point_id,
            ..ScenePoint::default()
        };

        let points = BTreeMap::from([
            (
                TRIAL_DOOR,
                point(
                    ScenePointKind::DungeonEntry,
                    &[4011, 4022, 4023],
                    PointId(0),
                ),
            ),
            (
                TRIAL_EXIT,
                point(ScenePointKind::DungeonExit, &[], TRIAL_DOOR),
            ),
            (
                OTHER_DOOR,
                point(ScenePointKind::DungeonEntry, &[4024], PointId(0)),
            ),
        ]);
        let points = HashMap::from([(SceneId(3), ScenePoints { points })]);
        let trial = |id| DungeonElementChallengeRow {
            dungeon_id: DungeonId(id),
            ..DungeonElementChallengeRow::default()
        };
        let trials = vec![trial(4022), trial(4023), trial(4024)];

        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_scene(SceneTables {
            dungeon_entrances: dungeon_entrances(&points),
            points,
            ..SceneTables::default()
        });

        pack.set_dungeon(DungeonTables {
            element_trials: Table::from_rows("element trials", trials).unwrap(),
            ..DungeonTables::default()
        });

        pack
    }

    #[test]
    fn trials_sharing_a_door_list_it_once_and_one_without_an_exit_is_skipped() {
        let points = element_trial_points(&pack());

        assert_eq!(points, BTreeSet::from([TRIAL_DOOR]));
    }

    #[test]
    fn the_answer_is_one_element_trial_entry_even_with_no_point() {
        let mut harness = Harness::spawned();
        let ctx = harness.ctx();

        let rsp = on_get_map_mark_tips(&mut harness.world, &ctx, GetMapMarkTipsReq::default());

        let trial = MapMarkTipsInfo {
            tips_type: MapMarkTipsType::DUNGEON_ELEMENT_TRIAL,
            ..MapMarkTipsInfo::default()
        };

        assert_eq!(rsp.retcode, 0);
        assert_eq!(rsp.mark_tips_list, [trial]);
    }
}
