//! The Stygian Onslaught tables behind its activity kind.

use open_shen_types::DungeonId;
use serde::Deserialize;
use tracing::warn;

use crate::error::PackError;
use crate::excel::tower::{LocalTime, local_time};
use crate::pack::PackDir;
use crate::server::challenge::ley_line::{
    LeyLineFightRow, LeyLinePopularAvatarRow, LeyLineReliquaryDropRow,
};
use crate::table::{Row, Table};

const SCHEDULE_EXCEL: &str = "ExcelBinOutput/LeyLineChallengeExcelConfigData.json";
const LEVEL_EXCEL: &str = "ExcelBinOutput/LeyLineLevelExcelConfigData.json";
const DUNGEON_EXCEL: &str = "ExcelBinOutput/LeyLineDungeonExcelConfigData.json";
const DIFFICULTY_EXCEL: &str = "ExcelBinOutput/LeyLineDifficultyExcelConfigData.json";
const RELIQUARY_EXCEL: &str = "ExcelBinOutput/LeyLineReliquaryExcelConfigData.json";
const CONST_EXCEL: &str = "ExcelBinOutput/LeyLineChallengeConstExcelConfigData.json";
const FIGHT_OVERLAY: &str = "Server/LeyLineFight.json";
const POPULAR_AVATAR_OVERLAY: &str = "Server/LeyLinePopularAvatar.json";
const RELIQUARY_DROP_OVERLAY: &str = "Server/LeyLineReliquaryDrop.json";

/// `LeyLineChallengeExcelConfigData`, one season.
///
/// 7.2 keeps its window and dungeons obfuscated.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LeyLineScheduleRow {
    pub schedule_id: u32,
    #[serde(rename = "AEJFHOCGHFK", deserialize_with = "local_time")]
    pub begin_time: LocalTime,
    #[serde(rename = "ABOANGKBLMB", deserialize_with = "local_time")]
    pub end_time: LocalTime,
    /// One `LeyLineLevelExcelConfigData` row per difficulty.
    pub level_id_list: Vec<u32>,
    /// `LeyLineDungeonExcelConfigData` ids.
    #[serde(rename = "DOOBEAIAEHK")]
    pub dungeon_list: Vec<u32>,
    /// The artifact claim's "Disturbance Outbreak": 10 days from the begin in every 7.2 season.
    #[serde(rename = "DIJKAKEPGPK")]
    pub outbreak_days: u32,
}

impl Row for LeyLineScheduleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.schedule_id
    }
}

/// `LeyLineLevelExcelConfigData`, one season's difficulty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LeyLineLevelRow {
    pub id: u32,
    #[serde(rename = "AOGHKCFKBBC")]
    pub difficulty: u32,
    pub revise_level: u32,
    /// The level's bosses, one battlefield and one team each.
    #[serde(rename = "DIBOJPCFGLL")]
    pub level_config_ids: Vec<u32>,
    /// The clear time its second medal asks for: 180 on Dire, 0 for none.
    #[serde(rename = "NICGDALFBHE")]
    pub medal_secs: Vec<u32>,
}

impl Row for LeyLineLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `LeyLineDungeonExcelConfigData`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LeyLineDungeonRow {
    pub id: u32,
    pub dungeon_id: DungeonId,
}

impl Row for LeyLineDungeonRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `LeyLineDifficultyExcelConfigData`.
///
/// Only the first three difficulties name a dungeon.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LeyLineDifficultyRow {
    pub id: u32,
    #[serde(rename = "JNNKOLOIOMP")]
    pub dungeon_id: Option<DungeonId>,
    /// The unlock value the 7.2 client needs before it opens this difficulty. Absent on 1 to 3.
    #[serde(rename = "BIHODGKAKBP")]
    pub unlock_threshold: u32,
    /// Menacing (4) up: no character fights in two battlefields (wiki). Set from 4 in the pack.
    #[serde(rename = "CFAGJHMBDPP")]
    pub exclusive_avatars: bool,
    /// Hard (3) up: a clear opens the artifact claim (wiki). Set from 3 in the pack.
    #[serde(rename = "CKGLJGJAOPM")]
    pub pays_reliquary: bool,
}

impl Row for LeyLineDifficultyRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `LeyLineReliquaryExcelConfigData`, an artifact domain the pick (7624) may name by its `id`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LeyLineReliquaryRow {
    pub id: u32,
    pub dungeon_id: DungeonId,
}

impl Row for LeyLineReliquaryRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `LeyLineChallengeConstExcelConfigData`, one row per activity.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct LeyLineConstRow {
    #[serde(rename = "activityID")]
    pub activity_id: u32,
    /// The artifact claim's player level, 45: the wiki's Adventure Rank and the only 45 here.
    #[serde(rename = "EEDEIHKHNPP")]
    pub reliquary_player_level: u32,
}

impl Row for LeyLineConstRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

#[derive(Debug, Default)]
pub struct LeyLineTables {
    pub schedules: Table<LeyLineScheduleRow>,
    pub levels: Table<LeyLineLevelRow>,
    pub dungeons: Table<LeyLineDungeonRow>,
    pub difficulties: Table<LeyLineDifficultyRow>,
    pub reliquaries: Table<LeyLineReliquaryRow>,
    pub consts: Table<LeyLineConstRow>,
    /// Empty when the pack has no `Server/LeyLineFight.json`.
    pub fights: Table<LeyLineFightRow>,
    /// Empty when the pack has no `Server/LeyLinePopularAvatar.json`.
    pub popular_avatars: Table<LeyLinePopularAvatarRow>,
    /// Empty when the pack has no `Server/LeyLineReliquaryDrop.json`.
    pub reliquary_drops: Table<LeyLineReliquaryDropRow>,
}

impl LeyLineTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        let tables = Self {
            schedules: super::table(pack, SCHEDULE_EXCEL, errors),
            levels: super::table(pack, LEVEL_EXCEL, errors),
            dungeons: super::table(pack, DUNGEON_EXCEL, errors),
            difficulties: super::table(pack, DIFFICULTY_EXCEL, errors),
            reliquaries: super::table(pack, RELIQUARY_EXCEL, errors),
            consts: super::table(pack, CONST_EXCEL, errors),
            fights: super::table(pack, FIGHT_OVERLAY, errors),
            popular_avatars: super::table(pack, POPULAR_AVATAR_OVERLAY, errors),
            reliquary_drops: super::table(pack, RELIQUARY_DROP_OVERLAY, errors),
        };
        tables.warn_missing_columns();

        tables
    }

    /// Serde reads a column the pack lost as empty, which quietly shuts what it feeds.
    fn warn_missing_columns(&self) {
        let bossless = self
            .levels
            .iter()
            .any(|row| row.level_config_ids.is_empty());
        if bossless {
            warn!("a Stygian Onslaught level has no DIBOJPCFGLL; its team confirms are refused");
        }

        let no_outbreak = self.schedules.iter().any(|row| row.outbreak_days == 0);
        if no_outbreak {
            warn!("a Stygian Onslaught season has no DIJKAKEPGPK; its artifact claim stays shut");
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 9] {
        [
            self.schedules.len(),
            self.levels.len(),
            self.dungeons.len(),
            self.difficulties.len(),
            self.reliquaries.len(),
            self.consts.len(),
            self.fights.len(),
            self.popular_avatars.len(),
            self.reliquary_drops.len(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_season_row_reads_its_obfuscated_window_and_dungeons() {
        let json = r#"{"ABOANGKBLMB": "2026-12-23 09:59:59", "AEJFHOCGHFK": "2026-11-11 10:00:00",
            "DIJKAKEPGPK": 10, "DOOBEAIAEHK": [1, 2, 3], "FFJPPJPBOHM": 1526911,
            "challengeNameTextMapHash": 2822733406,
            "levelIdList": [101301, 101302, 101303, 101304, 101305, 101306],
            "scheduleId": 5269013}"#;

        let row: LeyLineScheduleRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.schedule_id, 5_269_013);
        assert_eq!(
            row.begin_time,
            LocalTime::parse("2026-11-11 10:00:00").unwrap()
        );
        assert_eq!(
            row.end_time,
            LocalTime::parse("2026-12-23 09:59:59").unwrap()
        );
        assert_eq!(row.level_id_list.len(), 6);
        assert_eq!(row.dungeon_list, [1, 2, 3]);
        assert_eq!(row.outbreak_days, 10);
    }

    #[test]
    fn a_level_row_reads_its_obfuscated_difficulty() {
        let json = r#"{"AOGHKCFKBBC": 6, "DIBOJPCFGLL": [1013061, 1006063, 1008061],
            "NICGDALFBHE": [180], "OBAOLOCNHOG": [[1001, 1003], [1002, 1004]], "id": 101306,
            "reviseLevel": 109, "watcherList": [1526906, 1526907]}"#;

        let row: LeyLineLevelRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.id, row.difficulty, row.revise_level),
            (101_306, 6, 109)
        );
        assert_eq!(row.level_config_ids, [1_013_061, 1_006_063, 1_008_061]);
        assert_eq!(row.medal_secs, [180]);
    }

    #[test]
    fn a_dungeon_row_reads_its_dungeon() {
        let json = r#"{"IOIDKKNDNCK": 83302, "LDGKACNBAMC": 83301, "dungeonId": 20000, "id": 1}"#;

        let row: LeyLineDungeonRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.dungeon_id), (1, DungeonId(20000)));
    }

    #[test]
    fn a_difficulty_row_reads_its_obfuscated_dungeon_or_none() {
        let first = r#"{"DMHDLDLNKBI": 1001, "JNNKOLOIOMP": 20003, "OFCDLGCAOMF": true, "id": 1}"#;
        let fourth = r#"{"BIHODGKAKBP": 3, "CFAGJHMBDPP": true, "CKGLJGJAOPM": true,
            "DMHDLDLNKBI": 1004, "id": 4}"#;

        let first: LeyLineDifficultyRow = serde_json::from_str(first).unwrap();
        let fourth: LeyLineDifficultyRow = serde_json::from_str(fourth).unwrap();

        assert_eq!((first.id, first.dungeon_id), (1, Some(DungeonId(20003))));
        assert_eq!((fourth.id, fourth.dungeon_id), (4, None));
        assert_eq!((first.unlock_threshold, fourth.unlock_threshold), (0, 3));
        assert_eq!(
            (first.exclusive_avatars, fourth.exclusive_avatars),
            (false, true)
        );
        assert_eq!((first.pays_reliquary, fourth.pays_reliquary), (false, true));
    }

    #[test]
    fn the_const_row_reads_its_activity_and_claim_level() {
        let json = r#"{"CGEHGICBBFG": 120, "EEDEIHKHNPP": 45, "KOIFJDPGJOK": 1200,
            "NFOIFDMKEOK": 73051004, "activityID": 5269}"#;

        let row: LeyLineConstRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.activity_id, row.reliquary_player_level), (5269, 45));
    }

    #[test]
    fn a_reliquary_row_reads_its_id_and_domain() {
        let json = r#"{"AOCJHDDLALO": 5, "OLMJNCMJGJH": true, "dungeonId": 5123,
            "iconHash": [15075311727752402843, 17252423111337900232], "id": 3}"#;

        let row: LeyLineReliquaryRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.dungeon_id), (3, DungeonId(5123)));
    }
}
