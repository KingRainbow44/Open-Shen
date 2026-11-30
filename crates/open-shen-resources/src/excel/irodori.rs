//! The Irodori poetry tables behind its scans and filled poems.

use open_shen_types::MainQuestId;
use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const POETRY_EXCEL: &str = "ExcelBinOutput/IrodoriPoetryExcelConfigData.json";
const LINE_EXCEL: &str = "ExcelBinOutput/IrodoriPoetryLineExcelConfigData.json";

/// Official 3.4's `minInspiration` on every theme, a column the 7.2 pack lacks.
const MIN_INSPIRATION_3_4: u32 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum IrodoriPoetryEntityType {
    #[default]
    #[serde(rename = "IRODORI_POETRY_ENTITY_TYPE_NONE")]
    None,
    #[serde(rename = "IRODORI_POETRY_ENTITY_TYPE_GATHER")]
    Gather,
    #[serde(rename = "IRODORI_POETRY_ENTITY_TYPE_MONSTER")]
    Monster,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IrodoriPoetryScanConfig {
    pub index_id_list: Vec<u32>,
    pub line_id: u32,
}

/// `IrodoriPoetryExcelConfigData`, official `findIrodoriPoetryExcelConfig`'s rows.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IrodoriPoetryRow {
    pub id: u32,
    pub unlock_day: u32,
    pub entity_type: IrodoriPoetryEntityType,
    pub scan_config_list: Vec<IrodoriPoetryScanConfig>,
    #[serde(rename = "mainQuestID")]
    pub main_quest_id: MainQuestId,
    pub min_inspiration: u32,
    pub inspiration_limit: u32,
}

impl Row for IrodoriPoetryRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

impl IrodoriPoetryRow {
    /// Official `isIndexIdInThemeIndexIdList`.
    pub fn lists_index(&self, index_id: u32) -> bool {
        let mut configs = self.scan_config_list.iter();
        configs.any(|config| config.index_id_list.contains(&index_id))
    }

    /// `(minInspiration, inspirationLimit)`; without the columns, official 3.4's 4 and index count.
    pub fn inspiration(&self) -> (u32, u32) {
        if self.inspiration_limit > 0 {
            return (self.min_inspiration, self.inspiration_limit);
        }

        let configs = self.scan_config_list.iter();
        let indexes = configs
            .map(|config| config.index_id_list.len())
            .sum::<usize>();
        let limit = u32::try_from(indexes).unwrap_or(u32::MAX);
        (MIN_INSPIRATION_3_4, limit)
    }
}

/// `IrodoriPoetryLineExcelConfigData`: `var` is what a filled line writes to its quest's var 1.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IrodoriPoetryLineRow {
    pub id: u32,
    pub var: i32,
}

impl Row for IrodoriPoetryLineRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct IrodoriPoetryTables {
    pub themes: Table<IrodoriPoetryRow>,
    pub lines: Table<IrodoriPoetryLineRow>,
}

impl IrodoriPoetryTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            themes: super::activity::table(pack, POETRY_EXCEL, errors),
            lines: super::activity::table(pack, LINE_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 2] {
        [self.themes.len(), self.lines.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THEME: &str = r#"{"condID": 2012101, "entityType": "IRODORI_POETRY_ENTITY_TYPE_GATHER",
        "existsLineIDList": [101, 102, 0, 104], "fillPoetryQuestID": 7269104, "id": 1,
        "mainQuestID": 72691, "minInspirationQuestID": 7269102,
        "scanConfigList": [{"indexIdList": [70520034, 70520030], "lineId": 111},
            {"indexIdList": [70520028], "lineId": 112}],
        "unlockDay": 2, "watcherID": 12012101}"#;

    #[test]
    fn a_poetry_theme_reads_its_7_2_shape() {
        let row: IrodoriPoetryRow = serde_json::from_str(THEME).unwrap();
        let monster = r#"{"entityType": "IRODORI_POETRY_ENTITY_TYPE_MONSTER"}"#;
        let monster: IrodoriPoetryRow = serde_json::from_str(monster).unwrap();
        let line = r#"{"contentTextMapHash": 3287998962, "id": 111, "var": 2}"#;
        let line: IrodoriPoetryLineRow = serde_json::from_str(line).unwrap();
        let bare = r#"{"contentTextMapHash": 471552490, "id": 101}"#;
        let bare: IrodoriPoetryLineRow = serde_json::from_str(bare).unwrap();

        assert_eq!((row.id, row.unlock_day), (1, 2));
        assert_eq!(row.entity_type, IrodoriPoetryEntityType::Gather);
        assert_eq!(row.main_quest_id, MainQuestId(72691));
        assert_eq!(row.scan_config_list[1].line_id, 112);
        assert_eq!(monster.entity_type, IrodoriPoetryEntityType::Monster);
        assert_eq!((line.id, line.var), (111, 2));
        assert_eq!(bare.var, 0);
    }

    #[test]
    fn a_theme_lists_every_index_of_its_scan_configs_only() {
        let row: IrodoriPoetryRow = serde_json::from_str(THEME).unwrap();

        assert!(row.lists_index(70_520_030));
        assert!(row.lists_index(70_520_028));
        assert!(!row.lists_index(70_520_035));
        assert!(!row.lists_index(0));
    }

    #[test]
    fn inspiration_reads_its_columns_else_official_3_4s_four_and_index_count() {
        let mut row: IrodoriPoetryRow = serde_json::from_str(THEME).unwrap();

        assert_eq!(row.inspiration(), (4, 3));
        row.min_inspiration = 2;
        row.inspiration_limit = 5;
        assert_eq!(row.inspiration(), (2, 5));
    }
}
