//! The sumo activity's stages.

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const STAGE_EXCEL: &str = "ExcelBinOutput/ActivitySumoStageExcelConfigData.json";

/// `ActivitySumoStageExcelConfigData`: a stage of one schedule.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SumoStageRow {
    pub id: u32,
    /// The excel's own spelling.
    #[serde(rename = "scheduldId")]
    pub schedule_id: u32,
    /// From 1, the schedule's first day.
    pub open_day: u32,
    pub watcher_list: Vec<u32>,
}

impl Row for SumoStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct SumoTables {
    pub stages: Table<SumoStageRow>,
}

impl SumoTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            stages: super::activity::table(pack, STAGE_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 1] {
        [self.stages.len()]
    }

    /// Official `findScheduleStageIdVec`.
    pub fn stages_of(&self, schedule_id: u32) -> Vec<u32> {
        let mut stages: Vec<u32> = self
            .stages
            .iter()
            .filter(|row| row.schedule_id == schedule_id)
            .map(|row| row.id)
            .collect();
        stages.sort_unstable();
        stages
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stage_reads_its_7_2_shape() {
        let json = r#"{"descTextMapHash": 3652011853, "dungeonId": 3033, "galleryId": 15007,
            "hintNewSkillVec": [44, 46, 43], "id": 2, "openDay": 2, "scheduldId": 5094001,
            "scoreRanks": [6000, 4500], "watcherList": [1509404, 1509405, 1509406]}"#;

        let row: SumoStageRow = serde_json::from_str(json).unwrap();

        let expected = SumoStageRow {
            id: 2,
            schedule_id: 5_094_001,
            open_day: 2,
            watcher_list: vec![1_509_404, 1_509_405, 1_509_406],
        };
        assert_eq!(row, expected);
    }

    #[test]
    fn a_schedule_finds_only_its_own_stages_by_id() {
        let stage = |id, schedule_id| SumoStageRow {
            id,
            schedule_id,
            ..SumoStageRow::default()
        };
        let rows = vec![
            stage(3, 5_094_001),
            stage(1, 5_094_001),
            stage(2, 5_040_001),
        ];
        let tables = SumoTables {
            stages: Table::from_rows(STAGE_EXCEL, rows).unwrap(),
        };

        assert_eq!(tables.stages_of(5_094_001), [1, 3]);
        assert!(tables.stages_of(5_076_001).is_empty());
    }
}
