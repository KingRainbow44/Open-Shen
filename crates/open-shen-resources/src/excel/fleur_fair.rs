//! `FleurFairDungeonExcelConfigData` with official's two server columns, when a pack carries them.

use std::collections::BTreeMap;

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
    pub energy_grade_list: Vec<u32>,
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
            energy_grade_list: vec![100, 200, 300],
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
