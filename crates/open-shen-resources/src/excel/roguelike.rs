//! The roguelike dungeon tables: its stages, its runes and the activity's content stay.

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const STAGE_EXCEL: &str = "ExcelBinOutput/RogueStageExcelConfigData.json";
const RUNE_EXCEL: &str = "ExcelBinOutput/RoguelikeRuneExcelConfigData.json";
const ENTRY_EXCEL: &str = "ExcelBinOutput/NewActivityEntryConfigData.json";

/// `RogueStageExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueStageRow {
    pub stage_id: u32,
}

impl Row for RogueStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.stage_id
    }
}

/// `RoguelikeRuneExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoguelikeRuneRow {
    pub id: u32,
    pub is_default_unlock: bool,
}

impl Row for RoguelikeRuneRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `NewActivityEntryConfigData`: an activity's content stay in days.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivityEntryRow {
    pub id: u32,
    pub duration: u32,
}

impl Row for ActivityEntryRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct RoguelikeTables {
    pub stages: Table<RogueStageRow>,
    pub runes: Table<RoguelikeRuneRow>,
    pub entries: Table<ActivityEntryRow>,
}

impl RoguelikeTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            stages: super::activity::table(pack, STAGE_EXCEL, errors),
            runes: super::activity::table(pack, RUNE_EXCEL, errors),
            entries: super::activity::table(pack, ENTRY_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 3] {
        [self.stages.len(), self.runes.len(), self.entries.len()]
    }

    /// Official `getDefaultUnlockRuneVec`.
    pub fn default_runes(&self) -> Vec<u32> {
        let defaults = self.runes.iter().filter(|rune| rune.is_default_unlock);
        defaults.map(|rune| rune.id).collect()
    }

    /// Official `getActivityContentStayDayCount`, 0 for an activity without an entry row.
    pub fn content_days(&self, activity_id: u32) -> u32 {
        self.entries
            .get(activity_id)
            .map_or(0, |entry| entry.duration)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<R: Row + for<'de> Deserialize<'de>>(json: &str) -> Table<R> {
        Table::from_rows("test", serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn the_default_runes_and_the_content_stay_read_their_7_2_shapes() {
        let tables = RoguelikeTables {
            stages: rows(
                r#"[{"stageId": 1, "maxLevel": 2, "openTime": 1, "reviseLevelId": 2003}]"#,
            ),
            runes: rows(
                r#"[{"abilityName": "Activity_RogueDungeon_Skill_Rune_Fire", "defaultUseCount": 3,
                    "elementType": 1, "id": 101, "isDefaultUnlock": true},
                    {"id": 105, "elementType": 2},
                    {"id": 102, "isDefaultUnlock": true}]"#,
            ),
            entries: rows(
                r#"[{"activityType": "NEW_ACTIVITY_ROGUELIKE_DUNGEON", "duration": 18, "id": 2008,
                    "sortPriority": 50}]"#,
            ),
        };

        assert!(tables.stages.contains(1));
        assert_eq!(tables.default_runes(), [101, 102]);
        assert_eq!(tables.content_days(2008), 18);
        assert_eq!(tables.content_days(2013), 0);
    }
}
