//! The Irodori chess tables behind its play: maps, levels and the tower gears.

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const MAP_EXCEL: &str = "ExcelBinOutput/IrodoriChessMapExcelConfigData.json";
const LEVEL_EXCEL: &str = "ExcelBinOutput/IrodoriChessLevelExcelConfigData.json";
const GEAR_EXCEL: &str = "ExcelBinOutput/IrodoriChessGearExcelConfigData.json";

/// `IrodoriChessMapExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IrodoriChessMapRow {
    pub map_id: u32,
    pub dungeon_id: u32,
    pub init_building_points: u32,
    pub entrance_point_list: Vec<u32>,
    pub exit_point_list: Vec<u32>,
    /// The return point, in the scene left, of the dungeon entry.
    pub entry_point_id: u32,
}

impl Row for IrodoriChessMapRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.map_id
    }
}

/// `IrodoriChessLevelExcelConfigData`: each level plays a normal and a hard map.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IrodoriChessLevelRow {
    pub level_id: u32,
    pub normal_map_id: u32,
    pub hard_map_id: u32,
}

impl Row for IrodoriChessLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level_id
    }
}

/// `IrodoriChessGearExcelConfigData`; its gadgets are official's tower gadget set.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IrodoriChessGearRow {
    pub gear_id: u32,
    pub gadget_id: u32,
}

impl Row for IrodoriChessGearRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.gear_id
    }
}

#[derive(Debug, Default)]
pub struct IrodoriChessTables {
    pub maps: Table<IrodoriChessMapRow>,
    pub levels: Table<IrodoriChessLevelRow>,
    pub gears: Table<IrodoriChessGearRow>,
}

impl IrodoriChessTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            maps: super::activity::table(pack, MAP_EXCEL, errors),
            levels: super::activity::table(pack, LEVEL_EXCEL, errors),
            gears: super::activity::table(pack, GEAR_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 3] {
        [self.maps.len(), self.levels.len(), self.gears.len()]
    }

    /// Official `findIrodoriChessMapConfigByDungeonId`.
    pub fn map_of_dungeon(&self, dungeon_id: u32) -> Option<&IrodoriChessMapRow> {
        self.maps.iter().find(|row| row.dungeon_id == dungeon_id)
    }

    /// Official `isIrodoriTowerGadget`.
    pub fn is_tower_gadget(&self, gadget_id: u32) -> bool {
        self.gears.iter().any(|row| row.gadget_id == gadget_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_irodori_chess_rows_read_their_7_2_shapes() {
        let map = r#"{"cardPool": [7, 8], "dungeonId": 7500, "entrancePointList": [1, 2],
            "entryPointId": 561, "exitPointList": [3], "initBuildingPoints": 800, "mapId": 1,
            "presetGearMap": {"30": 11}, "totalCardPoints": 120}"#;
        let level = r#"{"hardMapId": 5, "levelId": 1, "normalMapId": 1, "unlockHardScore": 1500}"#;
        let gear = r#"{"attack": 10000, "gadgetId": 70350413, "gearId": 1, "initLevel": 1}"#;

        let map: IrodoriChessMapRow = serde_json::from_str(map).unwrap();
        let level: IrodoriChessLevelRow = serde_json::from_str(level).unwrap();
        let gear: IrodoriChessGearRow = serde_json::from_str(gear).unwrap();

        assert_eq!(
            (map.map_id, map.dungeon_id, map.init_building_points),
            (1, 7500, 800)
        );
        assert_eq!(
            (map.entrance_point_list, map.exit_point_list),
            (vec![1, 2], vec![3])
        );
        assert_eq!(map.entry_point_id, 561);
        assert_eq!(
            (level.level_id, level.normal_map_id, level.hard_map_id),
            (1, 1, 5)
        );
        assert_eq!((gear.gear_id, gear.gadget_id), (1, 70350413));
    }

    #[test]
    fn a_dungeon_finds_its_map_and_a_gear_gadget_is_a_tower() {
        let map = |map_id, dungeon_id| IrodoriChessMapRow {
            map_id,
            dungeon_id,
            ..IrodoriChessMapRow::default()
        };
        let gear = IrodoriChessGearRow {
            gear_id: 1,
            gadget_id: 70350413,
        };
        let tables = IrodoriChessTables {
            maps: Table::from_rows(MAP_EXCEL, vec![map(1, 7500), map(5, 7504)]).unwrap(),
            gears: Table::from_rows(GEAR_EXCEL, vec![gear]).unwrap(),
            ..IrodoriChessTables::default()
        };

        assert_eq!(tables.map_of_dungeon(7504).map(|row| row.map_id), Some(5));
        assert!(tables.map_of_dungeon(7400).is_none());
        assert!(tables.is_tower_gadget(70350413));
        assert!(!tables.is_tower_gadget(70350414));
    }
}
