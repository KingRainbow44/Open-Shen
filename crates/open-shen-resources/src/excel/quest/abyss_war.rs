use serde::Deserialize;

use crate::table::Row;

/// `QuestAbyssWarLevelExcelConfigData`: a level the 7.2 Abyss war map may ask to start.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AbyssWarLevelRow {
    pub level_id: u32,
    #[serde(alias = "BCHJNHHBKMN")]
    pub limit_region_id: u32,
}

impl Row for AbyssWarLevelRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.level_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_abyss_war_level_reads_its_level_id() {
        let row = r#"{"BCHJNHHBKMN": 20238002, "levelId": 1, "markID": 1}"#;

        let row: AbyssWarLevelRow = serde_json::from_str(row).unwrap();

        assert_eq!(row.key(), 1);
    }

    #[test]
    fn an_abyss_war_level_reads_its_limit_region() {
        let row = r#"{"BCHJNHHBKMN": 20238002, "levelId": 1, "markID": 1}"#;

        let row: AbyssWarLevelRow = serde_json::from_str(row).unwrap();

        assert_eq!(row.limit_region_id, 20238002);
    }
}
