//! What a dungeon entrance lists, official `getDungeonEntryPointInfo`'s point part.

use std::collections::BTreeSet;

use open_shen_resources::{ResourcePack, ScenePointKind};
use open_shen_types::{DungeonId, PointId, SceneId};

/// One Adventurer's Handbook entrance of official `onGetDailyDungeonEntryInfoReq`.
#[derive(Debug, PartialEq, Eq)]
pub struct DailyEntrance {
    /// The `DungeonEntryExcelConfigData` id.
    pub config_id: u32,
    pub point_id: PointId,
    pub recommend: Option<DungeonId>,
}

/// `dungeonIds`, then the daily domains of `week_day`, each with a row; None off an entrance.
pub fn dungeons_at(
    data: &ResourcePack,
    scene_id: SceneId,
    point_id: PointId,
    week_day: u32,
) -> Option<Vec<DungeonId>> {
    let point = data.scene().points.get(&scene_id)?.get(point_id)?;
    if point.kind != ScenePointKind::DungeonEntry {
        return None;
    }

    let tables = data.dungeon();
    let mut dungeons = point.dungeon_ids.clone();
    for &random_id in &point.dungeon_random_list {
        let day: BTreeSet<DungeonId> = tables
            .dailies
            .get(random_id)
            .map(|daily| daily.on(week_day).iter().copied().collect())
            .unwrap_or_default();
        // Official `checkRandomDungeonRefresh` fails here and ends the random part.
        if day.is_empty() {
            break;
        }
        dungeons.extend(day);
    }
    dungeons.retain(|&dungeon| tables.dungeons.get(dungeon).is_some());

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

/// Unlocked `isShowInAdvHandbook` entrances in config id order; Err: a point off the scene.
pub fn daily_entrances(
    data: &ResourcePack,
    scene_id: SceneId,
    week_day: u32,
    player_level: u32,
    unlocked: impl Fn(PointId) -> bool,
) -> Result<Vec<DailyEntrance>, PointId> {
    let rows = data.dungeon().entries.iter();
    let mut listed = Vec::new();
    for row in rows.filter(|row| row.is_show_in_adv_handbook && unlocked(row.dungeon_entry_id)) {
        let point_id = row.dungeon_entry_id;
        let dungeons = dungeons_at(data, scene_id, point_id, week_day).ok_or(point_id)?;
        listed.push(DailyEntrance {
            config_id: row.id,
            point_id,
            recommend: recommend(data, &dungeons, player_level),
        });
    }

    Ok(listed)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use open_shen_resources::{
        DailyDungeonRow, DungeonEntryRow, DungeonRow, DungeonTables, ScenePoint, ScenePoints,
        SceneTables, Table,
    };

    use super::*;

    const SCENE: SceneId = SceneId(3);
    const ENTRANCE: PointId = PointId(42);
    const WAYPOINT: PointId = PointId(7);
    const DAILY_DOMAIN: PointId = PointId(131);
    const MONDAY: u32 = 1;
    /// No `DungeonExcelConfigData` row.
    const MISSING: DungeonId = DungeonId(9999);

    fn pack(levels: &[(u32, u32)], listed: &[u32]) -> ResourcePack {
        daily_pack(levels, listed, &[], Vec::new(), Vec::new())
    }

    fn daily_pack(
        levels: &[(u32, u32)],
        listed: &[u32],
        random: &[u32],
        dailies: Vec<DailyDungeonRow>,
        entries: Vec<DungeonEntryRow>,
    ) -> ResourcePack {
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
            dungeon_ids: ids(listed),
            ..ScenePoint::default()
        };
        let daily_domain = ScenePoint {
            kind: ScenePointKind::DungeonEntry,
            dungeon_ids: ids(listed),
            dungeon_random_list: random.to_vec(),
            ..ScenePoint::default()
        };
        let waypoint = ScenePoint {
            kind: ScenePointKind::SceneTransPoint,
            dungeon_ids: vec![DungeonId(5008)],
            ..ScenePoint::default()
        };
        let points = ScenePoints {
            points: [
                (ENTRANCE, entrance),
                (WAYPOINT, waypoint),
                (DAILY_DOMAIN, daily_domain),
            ]
            .into(),
        };

        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("DungeonExcelConfigData.json", rows).unwrap(),
            dailies: Table::from_rows("DailyDungeonConfigData.json", dailies).unwrap(),
            entries: Table::from_rows("DungeonEntryExcelConfigData.json", entries).unwrap(),
            ..DungeonTables::default()
        });
        pack.set_scene(SceneTables {
            points: HashMap::from([(SCENE, points)]),
            ..SceneTables::default()
        });
        pack
    }

    fn monday(id: u32, dungeons: &[u32]) -> DailyDungeonRow {
        DailyDungeonRow {
            id,
            monday: ids(dungeons),
            ..DailyDungeonRow::default()
        }
    }

    /// The Valley of Remembrance levels: 5008 to 5012 unlock at 25, 30, 35, 40 and 45.
    fn valley() -> ResourcePack {
        let levels = [(5008, 25), (5009, 30), (5010, 35), (5011, 40), (5012, 45)];
        pack(&levels, &[5008, 5009, 5010, 5011, 5012])
    }

    /// The daily domain lists 1, 2 and 3 on Monday, unlocking at 1, 30 and 40; the entrance none.
    fn handbook(entries: Vec<DungeonEntryRow>) -> ResourcePack {
        let levels = [(1, 1), (2, 30), (3, 40)];
        daily_pack(&levels, &[], &[17], vec![monday(17, &[3, 1, 2])], entries)
    }

    fn entrance(id: u32, point_id: PointId, is_show_in_adv_handbook: bool) -> DungeonEntryRow {
        DungeonEntryRow {
            id,
            dungeon_entry_id: point_id,
            scene_id: SCENE,
            is_show_in_adv_handbook,
            ..DungeonEntryRow::default()
        }
    }

    fn everywhere(_: PointId) -> bool {
        true
    }

    fn ids(ids: &[u32]) -> Vec<DungeonId> {
        ids.iter().copied().map(DungeonId).collect()
    }

    #[test]
    fn an_entrance_lists_its_dungeons_in_order_without_those_lacking_a_row() {
        let data = pack(&[(5010, 35), (5008, 25)], &[5010, MISSING.0, 5008]);

        let listed = dungeons_at(&data, SCENE, ENTRANCE, MONDAY);

        assert_eq!(listed, Some(ids(&[5010, 5008])));
    }

    #[test]
    fn a_daily_domain_lists_the_days_dungeons_after_its_own_in_id_order() {
        let levels = [(5010, 35), (1, 1), (2, 1), (3, 1)];
        let dailies = vec![monday(17, &[3, 1, 3]), monday(18, &[2, MISSING.0])];
        let data = daily_pack(&levels, &[5010], &[17, 18], dailies, Vec::new());

        let listed = dungeons_at(&data, SCENE, DAILY_DOMAIN, MONDAY);

        assert_eq!(listed, Some(ids(&[5010, 1, 3, 2])));
        assert_eq!(
            dungeons_at(&data, SCENE, DAILY_DOMAIN, 2),
            Some(ids(&[5010]))
        );
    }

    #[test]
    fn the_daily_part_ends_at_a_random_id_without_a_row_or_a_dungeon_that_day() {
        let levels = [(1, 1), (2, 1), (3, 1)];
        let dailies = || vec![monday(17, &[1]), monday(18, &[]), monday(19, &[3])];
        let missing_row = daily_pack(&levels, &[], &[17, 404, 19], dailies(), Vec::new());
        let empty_day = daily_pack(&levels, &[], &[17, 18, 19], dailies(), Vec::new());

        assert_eq!(
            dungeons_at(&missing_row, SCENE, DAILY_DOMAIN, MONDAY),
            Some(ids(&[1]))
        );
        assert_eq!(
            dungeons_at(&empty_day, SCENE, DAILY_DOMAIN, MONDAY),
            Some(ids(&[1]))
        );
    }

    #[test]
    fn only_an_entrance_point_lists_dungeons() {
        let data = valley();

        assert_eq!(dungeons_at(&data, SCENE, WAYPOINT, MONDAY), None);
        assert_eq!(dungeons_at(&data, SCENE, PointId(404), MONDAY), None);
        assert_eq!(dungeons_at(&data, SceneId(5), ENTRANCE, MONDAY), None);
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

    #[test]
    fn only_the_handbook_entrances_are_listed_in_config_id_order() {
        let data = handbook(vec![
            entrance(11, DAILY_DOMAIN, true),
            entrance(6, ENTRANCE, false),
            entrance(2, ENTRANCE, true),
        ]);

        let listed = daily_entrances(&data, SCENE, MONDAY, 35, everywhere).unwrap();

        let points: Vec<(u32, PointId)> = listed
            .iter()
            .map(|daily| (daily.config_id, daily.point_id))
            .collect();
        assert_eq!(points, [(2, ENTRANCE), (11, DAILY_DOMAIN)]);
    }

    #[test]
    fn an_entrance_the_player_has_not_unlocked_is_left_out() {
        let data = handbook(vec![
            entrance(2, ENTRANCE, true),
            entrance(11, DAILY_DOMAIN, true),
        ]);

        let listed = daily_entrances(&data, SCENE, MONDAY, 35, |point| point == DAILY_DOMAIN);

        let configs: Vec<u32> = listed
            .unwrap()
            .iter()
            .map(|daily| daily.config_id)
            .collect();
        assert_eq!(configs, [11]);
    }

    #[test]
    fn each_entrance_recommends_from_the_days_dungeons_by_the_players_level() {
        let data = handbook(vec![
            entrance(2, ENTRANCE, true),
            entrance(11, DAILY_DOMAIN, true),
        ]);
        let recommended = |week_day, level| {
            daily_entrances(&data, SCENE, week_day, level, everywhere)
                .unwrap()
                .iter()
                .map(|daily| daily.recommend)
                .collect::<Vec<_>>()
        };

        assert_eq!(recommended(MONDAY, 35), [None, Some(DungeonId(2))]);
        assert_eq!(recommended(MONDAY, 50), [None, Some(DungeonId(3))]);
        assert_eq!(recommended(2, 50), [None, None]);
    }

    #[test]
    fn an_unlocked_entrance_that_is_no_entrance_point_of_the_scene_is_an_error() {
        let data = handbook(vec![
            entrance(11, DAILY_DOMAIN, true),
            entrance(12, WAYPOINT, true),
            entrance(13, PointId(404), true),
        ]);
        let not_404 = |point| point != PointId(404);

        assert_eq!(
            daily_entrances(&data, SCENE, MONDAY, 35, everywhere),
            Err(WAYPOINT)
        );
        assert_eq!(
            daily_entrances(&data, SceneId(5), MONDAY, 35, not_404),
            Err(DAILY_DOMAIN)
        );
    }

    #[test]
    fn a_locked_entrance_is_skipped_before_its_point_is_looked_up() {
        let data = handbook(vec![
            entrance(11, DAILY_DOMAIN, true),
            entrance(13, PointId(404), true),
        ]);

        let listed = daily_entrances(&data, SCENE, MONDAY, 35, |point| point != PointId(404));

        assert_eq!(
            listed,
            Ok(vec![DailyEntrance {
                config_id: 11,
                point_id: DAILY_DOMAIN,
                recommend: Some(DungeonId(2)),
            }])
        );
    }
}
