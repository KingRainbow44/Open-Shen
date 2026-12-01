//! The spice activity tables behind its stages and the spice they make.

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const SPICE_EXCEL: &str = "ExcelBinOutput/ActivitySpiceExcelConfigData.json";
const STAGE_EXCEL: &str = "ExcelBinOutput/ActivitySpiceStageDataExcelConfigData.json";

/// `ActivitySpiceExcelConfigData`, one per spice activity.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SpiceRow {
    pub id: u32,
    pub activity_id: u32,
    /// The material a successful make adds.
    pub spice_id: u32,
}

impl Row for SpiceRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivitySpiceStageDataExcelConfigData`; `material_id_list` pairs with `material_num_list`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SpiceStageRow {
    pub id: u32,
    pub material_id_list: Vec<u32>,
    pub material_num_list: Vec<u32>,
    pub fetter_inc_cnt_limit: u32,
    /// The day the 7.2 client shows the stage open, from 1.
    pub open_day_index: u32,
}

impl Row for SpiceStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct SpiceTables {
    pub spices: Table<SpiceRow>,
    pub stages: Table<SpiceStageRow>,
}

impl SpiceTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            spices: super::activity::table(pack, SPICE_EXCEL, errors),
            stages: super::activity::table(pack, STAGE_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 2] {
        [self.spices.len(), self.stages.len()]
    }

    /// Official `findActivitySpiceExcelConfigByActivityId`.
    pub fn spice_of(&self, activity_id: u32) -> Option<&SpiceRow> {
        self.spices
            .iter()
            .find(|row| row.activity_id == activity_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_read_their_7_2_shapes() {
        let spice = r#"{"ANFFHHOKEKA": 5, "activityId": 5125, "fetterValue": 100, "id": 2,
            "preQuestID": 71655, "scheduleId": 5125001, "spiceId": 141115,
            "watcherIdList": [15125001]}"#;
        let stage = r#"{"clickNum": 2, "fetterIncCntLimit": 6, "id": 2,
            "materialIdList": [100077, 100076, 100078], "materialNumList": [1, 2, 1],
            "openDayIndex": 2, "speed": 400.0, "times": 7, "watcherId": 15125012}"#;

        let spice: SpiceRow = serde_json::from_str(spice).unwrap();
        let stage: SpiceStageRow = serde_json::from_str(stage).unwrap();

        assert_eq!(
            (spice.id, spice.activity_id, spice.spice_id),
            (2, 5125, 141115)
        );
        assert_eq!(stage.material_id_list, [100077, 100076, 100078]);
        assert_eq!(stage.material_num_list, [1, 2, 1]);
        assert_eq!((stage.fetter_inc_cnt_limit, stage.open_day_index), (6, 2));
    }

    #[test]
    fn an_activity_finds_its_spice_row() {
        let spice = |id, activity_id| SpiceRow {
            id,
            activity_id,
            spice_id: 141_115,
        };
        let tables = SpiceTables {
            spices: Table::from_rows(SPICE_EXCEL, vec![spice(1, 5066), spice(2, 5125)]).unwrap(),
            ..SpiceTables::default()
        };

        assert_eq!(tables.spice_of(5125).map(|row| row.id), Some(2));
        assert!(tables.spice_of(5003).is_none());
    }
}
