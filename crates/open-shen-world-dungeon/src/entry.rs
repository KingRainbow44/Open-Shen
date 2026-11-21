//! What a dungeon entrance lists, official `getDungeonEntryPointInfo`'s point part.

use open_shen_resources::{ResourcePack, ScenePointKind};
use open_shen_types::{DungeonId, PointId, SceneId};

/// The entrance's `dungeonIds` that have a row, in order; None off an entrance.
pub fn dungeons_at(
    data: &ResourcePack,
    scene_id: SceneId,
    point_id: PointId,
) -> Option<Vec<DungeonId>> {
    let point = data.scene().points.get(&scene_id)?.get(point_id)?;
    if point.kind != ScenePointKind::DungeonEntry {
        return None;
    }

    let rows = &data.dungeon().dungeons;
    let dungeons = point
        .dungeon_ids
        .iter()
        .copied()
        .filter(|&dungeon| rows.get(dungeon).is_some())
        .collect();

    Some(dungeons)
}

/// Official `getLevelDungeonRecommendDungeonId`: the last unlocked by `limitLevel`, else the first.
pub fn recommend(
    data: &ResourcePack,
    dungeons: &[DungeonId],
    player_level: u32,
) -> Option<DungeonId> {
    let rows = &data.dungeon().dungeons;
    let mut by_level: Vec<(u32, DungeonId)> = dungeons
        .iter()
        .filter_map(|&dungeon| Some((rows.get(dungeon)?.limit_level, dungeon)))
        .collect();
    // Stable, so equal levels keep the list order as official's multimap does.
    by_level.sort_by_key(|&(level, _)| level);
    by_level
        .iter()
        .rev()
        .find(|&&(level, _)| level <= player_level)
        .or(by_level.first())
        .map(|&(_, dungeon)| dungeon)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use open_shen_resources::{
        DungeonRow, DungeonTables, ScenePoint, ScenePoints, SceneTables, Table,
    };

    use super::*;

    const SCENE: SceneId = SceneId(3);
    const ENTRANCE: PointId = PointId(42);
    const WAYPOINT: PointId = PointId(7);
    /// No `DungeonExcelConfigData` row.
    const MISSING: DungeonId = DungeonId(9999);

    fn pack(levels: &[(u32, u32)], listed: &[u32]) -> ResourcePack {
        let rows = levels
            .iter()
            .map(|&(id, limit_level)| DungeonRow {
                id: DungeonId(id),
                limit_level,
                ..DungeonRow::default()
            })
            .collect();
        let entrance = ScenePoint {
            kind: ScenePointKind::DungeonEntry,
            dungeon_ids: listed.iter().copied().map(DungeonId).collect(),
            ..ScenePoint::default()
        };
        let waypoint = ScenePoint {
            kind: ScenePointKind::SceneTransPoint,
            dungeon_ids: vec![DungeonId(5008)],
            ..ScenePoint::default()
        };
        let points = ScenePoints {
            points: [(ENTRANCE, entrance), (WAYPOINT, waypoint)].into(),
        };

        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("DungeonExcelConfigData.json", rows).unwrap(),
            ..DungeonTables::default()
        });
        pack.set_scene(SceneTables {
            points: HashMap::from([(SCENE, points)]),
            ..SceneTables::default()
        });
        pack
    }

    /// The Valley of Remembrance levels: 5008 to 5012 unlock at 25, 30, 35, 40 and 45.
    fn valley() -> ResourcePack {
        let levels = [(5008, 25), (5009, 30), (5010, 35), (5011, 40), (5012, 45)];
        pack(&levels, &[5008, 5009, 5010, 5011, 5012])
    }

    fn ids(ids: &[u32]) -> Vec<DungeonId> {
        ids.iter().copied().map(DungeonId).collect()
    }

    #[test]
    fn an_entrance_lists_its_dungeons_in_order_without_those_lacking_a_row() {
        let data = pack(&[(5010, 35), (5008, 25)], &[5010, MISSING.0, 5008]);

        let listed = dungeons_at(&data, SCENE, ENTRANCE);

        assert_eq!(listed, Some(ids(&[5010, 5008])));
    }

    #[test]
    fn only_an_entrance_point_lists_dungeons() {
        let data = valley();

        assert_eq!(dungeons_at(&data, SCENE, WAYPOINT), None);
        assert_eq!(dungeons_at(&data, SCENE, PointId(404)), None);
        assert_eq!(dungeons_at(&data, SceneId(5), ENTRANCE), None);
    }

    #[test]
    fn the_recommendation_is_the_highest_dungeon_the_level_unlocks() {
        let data = valley();
        let listed = ids(&[5008, 5009, 5010, 5011, 5012]);

        assert_eq!(recommend(&data, &listed, 40), Some(DungeonId(5011)));
        assert_eq!(recommend(&data, &listed, 42), Some(DungeonId(5011)));
        assert_eq!(recommend(&data, &listed, 60), Some(DungeonId(5012)));
    }

    #[test]
    fn below_every_unlock_level_the_lowest_dungeon_is_recommended() {
        let data = valley();
        let listed = ids(&[5010, 5009, 5008]);

        assert_eq!(recommend(&data, &listed, 1), Some(DungeonId(5008)));
    }

    #[test]
    fn among_equal_levels_the_last_listed_is_recommended_and_the_first_when_locked() {
        let data = pack(&[(1, 20), (2, 20), (3, 30), (4, 30)], &[]);
        let listed = ids(&[2, 1, 4, 3]);

        assert_eq!(recommend(&data, &listed, 25), Some(DungeonId(1)));
        assert_eq!(recommend(&data, &listed, 30), Some(DungeonId(3)));
        assert_eq!(recommend(&data, &listed, 10), Some(DungeonId(2)));
    }

    #[test]
    fn an_empty_list_recommends_nothing() {
        assert_eq!(recommend(&valley(), &[], 60), None);
    }
}
