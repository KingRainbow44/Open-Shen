//! The char amusement tables behind its activity dungeon and multistage play.

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const LEVEL_EXCEL: &str = "ExcelBinOutput/ActivityCharAmusementLevelExcelConfigData.json";
const STAGE_EXCEL: &str = "ExcelBinOutput/ActivityCharAmusementStageExcelConfigData.json";
const OVERALL_EXCEL: &str = "ExcelBinOutput/ActivityCharAmusementOverallExcelConfigData.json";

/// `ActivityCharAmusementLevelExcelConfigData`, one minigame of a stage.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharAmusementLevelRow {
    pub level_id: u32,
    pub gallery_id: u32,
    pub single_target: u32,
    pub mp_target: u32,
    /// `TrialAvatarExcelConfigData` ids.
    pub trial_avatar_list: Vec<u32>,
}

impl Row for CharAmusementLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level_id
    }
}

/// `ActivityCharAmusementStageExcelConfigData`.
///
/// A random stage has no `levelList`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharAmusementStageRow {
    pub stage_id: u32,
    pub day_index: u32,
    pub level_list: Vec<u32>,
}

impl Row for CharAmusementStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.stage_id
    }
}

/// `ActivityCharAmusementOverallExcelConfigData`.
///
/// Its dungeon and level pool are server-only.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharAmusementOverallRow {
    pub schedule_id: u32,
}

impl Row for CharAmusementOverallRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.schedule_id
    }
}

#[derive(Debug, Default)]
pub struct CharAmusementTables {
    pub levels: Table<CharAmusementLevelRow>,
    pub stages: Table<CharAmusementStageRow>,
    pub overall: Table<CharAmusementOverallRow>,
}

impl CharAmusementTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            levels: super::activity::table(pack, LEVEL_EXCEL, errors),
            stages: super::activity::table(pack, STAGE_EXCEL, errors),
            overall: super::activity::table(pack, OVERALL_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 3] {
        [self.levels.len(), self.stages.len(), self.overall.len()]
    }

    /// The level config of a gallery.
    pub fn level_of_gallery(&self, gallery_id: u32) -> Option<&CharAmusementLevelRow> {
        self.levels.iter().find(|row| row.gallery_id == gallery_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables() -> CharAmusementTables {
        let level = |level_id, gallery_id| CharAmusementLevelRow {
            level_id,
            gallery_id,
            single_target: 240,
            mp_target: 440,
            trial_avatar_list: vec![6041],
        };
        CharAmusementTables {
            levels: Table::from_rows(LEVEL_EXCEL, vec![level(1, 28001), level(2, 28002)]).unwrap(),
            ..CharAmusementTables::default()
        }
    }

    #[test]
    fn the_rows_read_their_7_2_shapes() {
        let level = r#"{"galleryId": 28009, "levelId": 9, "mpTarget": 75, "singleTarget": 35,
            "trialAvatarList": [6003, 6044], "weight": 10, "levelType": "LEVEL_TYPE_AMUSEMENT"}"#;
        let random = r#"{"dayIndex": 5, "stageId": 5, "stageType": "STAGE_TYPE_RANDOM"}"#;
        let overall = r#"{"DLNEDPNJPCH": [1, 2, 3, 4, 5], "JCHLOABKNLB": 3, "ONFAOBKJAGF": 8,
            "scheduleId": 5099001, "watcherIdList": [1509901]}"#;

        let level: CharAmusementLevelRow = serde_json::from_str(level).unwrap();
        let random: CharAmusementStageRow = serde_json::from_str(random).unwrap();
        let overall: CharAmusementOverallRow = serde_json::from_str(overall).unwrap();

        assert_eq!(
            (
                level.level_id,
                level.gallery_id,
                level.single_target,
                level.mp_target
            ),
            (9, 28009, 35, 75)
        );
        assert_eq!(level.trial_avatar_list, [6003, 6044]);
        assert_eq!((random.stage_id, random.day_index), (5, 5));
        assert!(random.level_list.is_empty());

        assert_eq!(overall.schedule_id, 5099001);
    }

    #[test]
    fn a_gallery_finds_its_level() {
        let tables = tables();

        assert_eq!(
            tables.level_of_gallery(28002).map(|row| row.level_id),
            Some(2)
        );
        assert!(tables.level_of_gallery(28003).is_none());
    }
}
