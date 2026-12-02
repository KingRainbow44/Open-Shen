//! The fleur fair excels; the dungeon rows with official's two server columns when a pack has them.

use std::collections::BTreeMap;

use open_shen_types::DungeonId;
use serde::Deserialize;

use crate::error::PackError;
use crate::table::{Row, Table};

/// One dungeon section of a fleur fair activity.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FleurFairDungeonRow {
    pub id: u32,
    pub activity_id: u32,
    pub section_id: u32,
    pub dungeon_id: DungeonId,
    pub open_day: u32,
    pub watcher_id_list: Vec<u32>,
    pub energy_grade_list: Vec<u32>,
    pub initial_energy: u32,
    pub energy_limit: u32,
    pub success_reward_id: u32,
    /// Official `getAvailableObtainCoinNum`'s cap on the tokens obtained while it is the latest.
    pub obtain_coin_limit: u32,
    /// Server column, official `gallery_config`: per room, gallery id to draw weight.
    pub gallery_weights: Vec<BTreeMap<u32, u32>>,
    /// Server column, official `ability_group_config`: per `energyGradeList` entry, a uniform pool.
    pub ability_groups: Vec<Vec<u32>>,
}

impl Row for FleurFairDungeonRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `FleurFairChapterExcelConfigData`, keyed by chapter.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FleurFairChapterRow {
    pub chapter_id: u32,
    pub open_day: u32,
}

impl Row for FleurFairChapterRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.chapter_id
    }
}

/// `FleurFairMiniGameExcelConfigData`; a balloon or fall minigame's `config_id` is its gallery.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FleurFairMiniGameRow {
    pub id: u32,
    pub mini_game_type: String,
    pub config_id: u32,
    pub open_day: u32,
}

impl Row for FleurFairMiniGameRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `FleurFairPreviewExcelConfigData`, keyed by activity.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FleurFairPreviewRow {
    pub activity_id: u32,
    /// Days, read as an open day for the content close time.
    pub activity_stay_time: u32,
}

impl Row for FleurFairPreviewRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

/// `MusicGameBasicConfigData`: one difficulty of a song, keyed by its music basic id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MusicGameBasicRow {
    pub id: u32,
    #[serde(rename = "musicID")]
    pub music_id: u32,
    pub music_level: u32,
    pub score_level_list: Vec<u32>,
}

impl Row for MusicGameBasicRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `MusicInfoConfigData`: a song and its difficulties' music basic ids, padded with 0.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MusicInfoRow {
    #[serde(rename = "musicID")]
    pub music_id: u32,
    pub level_id: Vec<u32>,
    /// One per difficulty; official's music game steps each one's predecessor.
    pub watcher_list: Vec<u32>,
}

impl Row for MusicInfoRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.music_id
    }
}

/// Official `rewriteFleurFairDungeonConfig`: one non-empty pool per energy grade, when present.
pub(crate) fn check_fleur_fair_dungeons(
    path: &str,
    rows: Vec<FleurFairDungeonRow>,
) -> Result<Table<FleurFairDungeonRow>, PackError> {
    for (row, dungeon) in rows.iter().enumerate() {
        if dungeon.ability_groups.is_empty() {
            continue;
        }
        let (grades, pools) = (
            dungeon.energy_grade_list.len(),
            dungeon.ability_groups.len(),
        );
        let message = if grades != pools {
            format!("{pools} ability group pools for {grades} energy grades")
        } else if dungeon.ability_groups.iter().any(Vec::is_empty) {
            "an empty ability group pool".to_owned()
        } else {
            continue;
        };
        let path = path.to_owned();
        return Err(PackError::Invalid { path, row, message });
    }

    Table::from_rows(path, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "ExcelBinOutput/FleurFairDungeonExcelConfigData.json";

    /// The 7.2 row of section 1, plus the server columns.
    const SECTION_1: &str = r#"{"activityId": 2003, "descTextMapHash": 1442022123,
        "dungeonId": 5310, "energyGradeList": [100, 200, 300], "energyLimit": 500,
        "failureRewardId": 3011402, "id": 20031, "initialEnergy": 100,
        "miniGameList": [6003, 6004, 6005, 6006, 6008], "monsterList": [26020201],
        "obtainCoinLimit": 1200, "openDay": 1, "sectionId": 1, "successRewardId": 3011401,
        "titleTextMapHash": 2336132966, "watcherIdList": [1200351, 1200352],
        "galleryWeights": [{"6003": 4, "6004": 1}, {"6004": 3, "6006": 2}, {"6005": 3}],
        "abilityGroups": [[13, 14], [15, 16], [17]]}"#;

    fn dungeons(json: &str) -> Result<Table<FleurFairDungeonRow>, PackError> {
        check_fleur_fair_dungeons(PATH, serde_json::from_str(json).unwrap())
    }

    #[test]
    fn a_section_reads_its_gallery_weights_per_room_and_pools_per_grade() {
        let table = dungeons(&format!("[{SECTION_1}]")).unwrap();

        let expected = FleurFairDungeonRow {
            id: 20031,
            activity_id: 2003,
            section_id: 1,
            dungeon_id: DungeonId(5310),
            open_day: 1,
            watcher_id_list: vec![1200351, 1200352],
            energy_grade_list: vec![100, 200, 300],
            initial_energy: 100,
            energy_limit: 500,
            success_reward_id: 3011401,
            obtain_coin_limit: 1200,
            gallery_weights: vec![
                BTreeMap::from([(6003, 4), (6004, 1)]),
                BTreeMap::from([(6004, 3), (6006, 2)]),
                BTreeMap::from([(6005, 3)]),
            ],
            ability_groups: vec![vec![13, 14], vec![15, 16], vec![17]],
        };
        assert_eq!(table.get(20031), Some(&expected));
    }

    #[test]
    fn the_fleur_fair_rows_read_their_7_2_shapes() {
        let chapter = r#"{"chapterId": 2, "descTextMapHash": 2509233674, "icon": "UI_RomanNumIcon_2",
            "id": 2, "mainQuest": 4141115, "miniQuest": [7080001, 7000801], "openDay": 4,
            "preQuest": 4141016, "titleTextMapHash": 1381316290}"#;
        let minigame = r#"{"avatarIdList": [10000006, 10000016, 10000029], "configId": 1003,
            "galleryId": 1001, "id": 1002, "miniGameType": "FLEUR_FAIR_MINI_GAME_BALLOON",
            "openDay": 4, "watcherIdList": [1200314, 1200315, 1200316]}"#;
        let preview = r#"{"activityId": 2003, "activityStayTime": 18, "gameplayPreQuest": 4141016,
            "id": 1, "rewardPreview": 30902, "unlockPlayerLevel": 20, "unlockQuestID": 39604}"#;

        let chapter: FleurFairChapterRow = serde_json::from_str(chapter).unwrap();
        let minigame: FleurFairMiniGameRow = serde_json::from_str(minigame).unwrap();
        let preview: FleurFairPreviewRow = serde_json::from_str(preview).unwrap();

        assert_eq!((chapter.chapter_id, chapter.open_day), (2, 4));
        let expected = FleurFairMiniGameRow {
            id: 1002,
            mini_game_type: "FLEUR_FAIR_MINI_GAME_BALLOON".to_owned(),
            config_id: 1003,
            open_day: 4,
        };
        assert_eq!(minigame, expected);
        assert_eq!(
            (preview.activity_id, preview.activity_stay_time),
            (2003, 18)
        );
    }

    #[test]
    fn the_music_game_rows_read_their_7_2_shapes() {
        let basic = r#"{"bpm": 145.0, "id": 2, "jsonPath": "XiaoGong_Normal", "musicID": 1,
            "musicLevel": 2, "noteCount": 122, "scoreLevelList": [1685, 2022, 3033, 3370]}"#;
        let info = r#"{"condID": 5072001, "instrumentID": 3, "levelId": [1, 2, 3, 0],
            "musicID": 1, "musicTime": 97, "watcherList": [15072001, 15072002, 15072003]}"#;

        let basic: MusicGameBasicRow = serde_json::from_str(basic).unwrap();
        let info: MusicInfoRow = serde_json::from_str(info).unwrap();

        let expected = MusicGameBasicRow {
            id: 2,
            music_id: 1,
            music_level: 2,
            score_level_list: vec![1685, 2022, 3033, 3370],
        };
        assert_eq!(basic, expected);
        assert_eq!((info.music_id, info.level_id), (1, vec![1, 2, 3, 0]));
        assert_eq!(info.watcher_list, [15_072_001, 15_072_002, 15_072_003]);
    }

    #[test]
    fn a_client_row_without_the_server_columns_loads_with_them_empty() {
        let json = r#"[{"activityId": 2003, "energyGradeList": [100, 200, 300], "id": 20032,
            "sectionId": 2}]"#;

        let table = dungeons(json).unwrap();

        let row = table.get(20032).unwrap();
        assert!(row.gallery_weights.is_empty() && row.ability_groups.is_empty());
    }

    #[test]
    fn pools_that_do_not_match_the_grades_fail_the_load() {
        let short = r#"[{"id": 20031, "energyGradeList": [100, 200], "abilityGroups": [[13]]}]"#;
        let empty = r#"[{"id": 20031, "energyGradeList": [100], "abilityGroups": [[]]}]"#;

        let short = dungeons(short).unwrap_err().to_string();
        let empty = dungeons(empty).unwrap_err().to_string();

        assert_eq!(
            short,
            format!("{PATH}: row 0: 1 ability group pools for 2 energy grades")
        );
        assert_eq!(empty, format!("{PATH}: row 0: an empty ability group pool"));
    }
}
