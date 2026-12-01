//! The electrohercules battle tables: its stages and each stage's levels by difficulty.

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const STAGE_EXCEL: &str = "ExcelBinOutput/ElectroherculesBattleStageExcelConfigData.json";
const LEVEL_EXCEL: &str = "ExcelBinOutput/ElectroherculesBattleLevelExcelConfigData.json";

/// `ElectroherculesBattleLevelDifficulty` in declaration order, the request's `difficulty`.
const DIFFICULTIES: [&str; 4] = [
    "ELECTROHERCULES_BATTLE_DIFFICULTY_NONE",
    "ELECTROHERCULES_BATTLE_DIFFICULTY_NORAML",
    "ELECTROHERCULES_BATTLE_DIFFICULTY_HARD",
    "ELECTROHERCULES_BATTLE_DIFFICULTY_MASTER",
];

/// `ElectroherculesBattleStageExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ElectroherculesStageRow {
    pub id: u32,
    pub level_id_list: Vec<u32>,
}

impl Row for ElectroherculesStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ElectroherculesBattleLevelExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ElectroherculesLevelRow {
    pub level_id: u32,
    pub gallery_id: u32,
    /// A `ElectroherculesBattleLevelDifficulty` name; an unknown one reads as no difficulty.
    pub level_difficulty: String,
}

impl ElectroherculesLevelRow {
    pub fn difficulty(&self) -> Option<u32> {
        let at = DIFFICULTIES
            .iter()
            .position(|name| *name == self.level_difficulty);
        at.and_then(|at| u32::try_from(at).ok())
    }
}

impl Row for ElectroherculesLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level_id
    }
}

#[derive(Debug, Default)]
pub struct ElectroherculesTables {
    pub stages: Table<ElectroherculesStageRow>,
    pub levels: Table<ElectroherculesLevelRow>,
}

impl ElectroherculesTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            stages: super::activity::table(pack, STAGE_EXCEL, errors),
            levels: super::activity::table(pack, LEVEL_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 2] {
        [self.stages.len(), self.levels.len()]
    }

    /// Official `findLevelConfigByStageAndDifficulty`: the stage's first listed level of it.
    pub fn level_of(&self, stage_id: u32, difficulty: u32) -> Option<&ElectroherculesLevelRow> {
        let stage = self.stages.get(stage_id)?;
        let levels = stage.level_id_list.iter();
        let mut levels = levels.filter_map(|&level_id| self.levels.get(level_id));
        levels.find(|level| level.difficulty() == Some(difficulty))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<R: Row + for<'de> Deserialize<'de>>(json: &str) -> Table<R> {
        Table::from_rows("test", serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn a_level_is_found_by_its_stage_and_difficulty() {
        let tables = ElectroherculesTables {
            stages: rows(
                r#"[{"id": 2, "levelIdList": [1, 2], "openTime": 1,
                    "stageType": "ELECTROHERCULES_BATTLE_LEVEL_TYPE_CHALLENGE"}]"#,
            ),
            levels: rows(
                r#"[{"AMJBENOFMMP": 28050508, "galleryId": 71022, "groupId": 133108223,
                    "levelDifficulty": "ELECTROHERCULES_BATTLE_DIFFICULTY_NORAML", "levelId": 1,
                    "levelType": "ELECTROHERCULES_BATTLE_LEVEL_TYPE_CHALLENGE",
                    "watcherIdList": [1517301]},
                    {"galleryId": 71023, "levelDifficulty": "ELECTROHERCULES_BATTLE_DIFFICULTY_HARD",
                    "levelId": 2},
                    {"galleryId": 71024, "levelDifficulty": "ELECTROHERCULES_BATTLE_DIFFICULTY_HARD",
                    "levelId": 3}]"#,
            ),
        };

        let gallery = |stage, difficulty| {
            let level = tables.level_of(stage, difficulty);
            level.map(|level| level.gallery_id)
        };
        assert_eq!(gallery(2, 1), Some(71_022));
        assert_eq!(gallery(2, 2), Some(71_023));
        assert_eq!(gallery(2, 3), None);
        assert_eq!(gallery(9, 1), None);
    }
}
