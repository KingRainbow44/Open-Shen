//! The photo activity's positions.

use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const POS_EXCEL: &str = "ExcelBinOutput/ActivityPhotographPosExcelConfigData.json";

/// `ActivityPhotographPosExcelConfigData`: one photo position.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PhotoPosRow {
    pub id: u32,
    pub group_link_id: u32,
    /// From 1, the schedule's first day.
    pub open_day: u32,
    #[serde(rename = "sceneID")]
    pub scene_id: u32,
    pub watcher_id: u32,
}

impl Row for PhotoPosRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct PhotoTables {
    pub positions: Table<PhotoPosRow>,
}

impl PhotoTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            positions: super::activity::table(pack, POS_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 1] {
        [self.positions.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_position_reads_its_7_2_shape() {
        let json = r#"{"CELNMPCCIFD": 1726281561, "galleryId": 18005, "groupLinkId": 50680105,
            "id": 5, "openDay": 3, "photoCheckRootID": 100310005, "redPointID": 9575,
            "sceneID": 3, "watcherId": 15068005}"#;

        let row: PhotoPosRow = serde_json::from_str(json).unwrap();

        let expected = PhotoPosRow {
            id: 5,
            group_link_id: 50_680_105,
            open_day: 3,
            scene_id: 3,
            watcher_id: 15_068_005,
        };
        assert_eq!(row, expected);
    }
}
