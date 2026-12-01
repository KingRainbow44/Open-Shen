//! The chess activity tables behind its map unlocks, levels and content close day.

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const MAP_EXCEL: &str = "ExcelBinOutput/ActivityChessMapExcelConfigData.json";
const LEVEL_EXCEL: &str = "ExcelBinOutput/ActivityChessLevelExcelConfigData.json";
const SCHEDULE_EXCEL: &str = "ExcelBinOutput/ActivityChessScheduleExcelConfigData.json";
const PREVIEW_EXCEL: &str = "ExcelBinOutput/ActivityChessPreviewExcelConfigData.json";

/// `ActivityChessMapExcelConfigData`; the id columns keep their upper case `ID`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChessMapRow {
    #[serde(rename = "chessMapID")]
    pub chess_map_id: u32,
    #[serde(rename = "dungeonID")]
    pub dungeon_id: u32,
    /// From 1, the schedule day the map opens on.
    pub unlock_day: u32,
    pub is_teach_map: bool,
    #[serde(rename = "prevMapID")]
    pub prev_map_id: u32,
    /// The return point, in the scene left, that `EnterChessDungeonReq` hands the dungeon entry.
    pub entry_point_id: u32,
}

impl Row for ChessMapRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.chess_map_id
    }
}

/// `ActivityChessLevelExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChessLevelRow {
    pub level: u32,
    pub exp_to_next: u32,
    /// The building points each player of a chess play starts with.
    pub initial_build: u32,
    /// The monsters a chess play lets escape, official `max_escapable_monsters_`.
    #[serde(rename = "homeHP")]
    pub home_hp: u32,
}

impl Row for ChessLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level
    }
}

/// `ActivityChessScheduleExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChessScheduleRow {
    pub day: u32,
    pub exp_up_limit: u32,
}

impl Row for ChessScheduleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.day
    }
}

/// `ActivityChessPreviewExcelConfigData`, keyed by activity.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChessPreviewRow {
    #[serde(rename = "activityID")]
    pub activity_id: u32,
    /// Seconds a player who leaves a running chess play waits before matching one again.
    pub punish_time: u32,
}

impl Row for ChessPreviewRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

#[derive(Debug, Default)]
pub struct ChessTables {
    pub maps: Table<ChessMapRow>,
    pub levels: Table<ChessLevelRow>,
    pub schedules: Table<ChessScheduleRow>,
    pub previews: Table<ChessPreviewRow>,
}

impl ChessTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            maps: super::activity::table(pack, MAP_EXCEL, errors),
            levels: super::activity::table(pack, LEVEL_EXCEL, errors),
            schedules: super::activity::table(pack, SCHEDULE_EXCEL, errors),
            previews: super::activity::table(pack, PREVIEW_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 4] {
        [
            self.maps.len(),
            self.levels.len(),
            self.schedules.len(),
            self.previews.len(),
        ]
    }

    /// Official `getMapConfigByDungeonId`.
    pub fn map_of_dungeon(&self, dungeon_id: u32) -> Option<&ChessMapRow> {
        self.maps.iter().find(|row| row.dungeon_id == dungeon_id)
    }

    /// Official `getMaxChessLevel`, 0 without rows.
    pub fn max_level(&self) -> u32 {
        self.levels.iter().map(|row| row.level).max().unwrap_or(0)
    }

    /// Official `getMaxDayIndex`, 0 without rows.
    pub fn max_day(&self) -> u32 {
        self.schedules.iter().map(|row| row.day).max().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables() -> ChessTables {
        let map = |chess_map_id, dungeon_id| ChessMapRow {
            chess_map_id,
            dungeon_id,
            ..ChessMapRow::default()
        };
        let maps = vec![map(9999, 7400), map(1, 7401), map(2, 7402)];
        let levels = [3, 10, 1].map(|level| ChessLevelRow {
            level,
            ..ChessLevelRow::default()
        });
        let schedules = [14, 1, 7].map(|day| ChessScheduleRow {
            day,
            ..ChessScheduleRow::default()
        });
        ChessTables {
            maps: Table::from_rows(MAP_EXCEL, maps).unwrap(),
            levels: Table::from_rows(LEVEL_EXCEL, levels.to_vec()).unwrap(),
            schedules: Table::from_rows(SCHEDULE_EXCEL, schedules.to_vec()).unwrap(),
            previews: Table::default(),
        }
    }

    #[test]
    fn the_chess_rows_read_their_7_2_shapes() {
        let teach = r#"{"buildGearLimit": 14, "chessMapID": 9999, "dungeonID": 7400,
            "entrancePointIDList": [5], "entryPointId": 376, "exitPointIDList": [6],
            "isTeachMap": true, "show": true, "unlockDay": 1}"#;
        let later = r#"{"chessMapID": 2, "dungeonID": 7402, "prevMapID": 1, "unlockDay": 3}"#;
        let level = r#"{"KCBONHGLMJD": true, "cardCost": 50, "expToNext": 500, "homeHP": 20,
            "initialBuild": 3500, "level": 2}"#;
        let schedule = r#"{"day": 2, "expUpLimit": 2000, "openMapList": [1, 2, 3, 4, 5, 6]}"#;
        let preview = r#"{"activityID": 5037, "coinID": 129, "punishTime": 600,
            "seriesID": 10301, "teachDungeonID": 7400, "teachMapID": 9999}"#;

        let teach: ChessMapRow = serde_json::from_str(teach).unwrap();
        let later: ChessMapRow = serde_json::from_str(later).unwrap();
        let level: ChessLevelRow = serde_json::from_str(level).unwrap();
        let schedule: ChessScheduleRow = serde_json::from_str(schedule).unwrap();
        let preview: ChessPreviewRow = serde_json::from_str(preview).unwrap();

        let read = |map: &ChessMapRow| {
            (
                map.chess_map_id,
                map.dungeon_id,
                map.unlock_day,
                map.is_teach_map,
                map.prev_map_id,
                map.entry_point_id,
            )
        };
        assert_eq!(read(&teach), (9999, 7400, 1, true, 0, 376));
        assert_eq!(read(&later), (2, 7402, 3, false, 1, 0));
        let level = (
            level.level,
            level.exp_to_next,
            level.initial_build,
            level.home_hp,
        );
        assert_eq!(level, (2, 500, 3500, 20));
        assert_eq!((schedule.day, schedule.exp_up_limit), (2, 2000));
        assert_eq!((preview.activity_id, preview.punish_time), (5037, 600));
    }

    #[test]
    fn a_chess_dungeon_finds_its_map_and_the_maxima_read() {
        let tables = tables();

        let map = |dungeon| tables.map_of_dungeon(dungeon).map(|row| row.chess_map_id);
        assert_eq!(map(7400), Some(9999));
        assert_eq!(map(7402), Some(2));
        assert_eq!(map(7403), None);
        assert_eq!((tables.max_level(), tables.max_day()), (10, 14));
        let empty = ChessTables::default();
        assert_eq!((empty.max_level(), empty.max_day()), (0, 0));
    }
}
