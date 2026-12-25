//! The Shadow Realm page of the Snezhnaya Adventure Journal.

use open_shen_types::{GadgetId, PointId, QuestId};
use serde::Deserialize;

use crate::table::{Row, Table};

/// `SnezBookTheGreyExcelConfigData`: a place the page lists.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ShadowRealmRow {
    #[serde(alias = "HAAMPJAGEPM")]
    pub id: u32,
    /// The step the page names for opening it, 0 for none.
    #[serde(alias = "MCCKEFGJBGK")]
    pub quest: QuestId,
    /// 0 for none.
    #[serde(alias = "FIDLCKCJFBH")]
    pub waypoint: PointId,
    /// Where the page leads while the waypoint is locked.
    #[serde(alias = "CDLGPFCFHME")]
    pub statue: PointId,
    /// The Edge of Survival, whose state the client works out itself.
    #[serde(alias = "LILLNLPBCKL")]
    pub is_shooting_range: bool,
}

impl ShadowRealmRow {
    /// The point that stands for the place: its waypoint, else the region's statue.
    pub fn point(&self) -> PointId {
        if self.waypoint.0 == 0 {
            self.statue
        } else {
            self.waypoint
        }
    }
}

/// `SnezBookOverallExcelConfigData`, one row.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct SnezhnayaJournalRow {
    #[serde(alias = "ICOKCAKPFEI")]
    pub wingdrops: Vec<GadgetId>,
}

/// Empty in a pack older than Snezhnaya.
#[derive(Debug, Default)]
pub struct SnezhnayaJournalTables {
    pub shadow_realms: Table<ShadowRealmRow>,
    /// The Shadow Wingdrop gadgets a place counts.
    pub wingdrops: Vec<GadgetId>,
}

impl Row for ShadowRealmRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_without_a_waypoint_stands_at_its_region_s_statue() {
        let rows = r#"[{"CDLGPFCFHME": 1760, "GGFPFPGJMOC": 1, "HAAMPJAGEPM": 1001},
            {"CDLGPFCFHME": 1976, "FIDLCKCJFBH": 2354, "HAAMPJAGEPM": 2001, "MCCKEFGJBGK": 7711317},
            {"HAAMPJAGEPM": 1006, "LILLNLPBCKL": true}]"#;
        let rows: Vec<ShadowRealmRow> = serde_json::from_str(rows).unwrap();

        assert_eq!((rows[0].id, rows[0].point()), (1001, PointId(1760)));
        assert_eq!((rows[1].id, rows[1].point()), (2001, PointId(2354)));
        assert_eq!(rows[1].quest, QuestId(7711317));
        assert!(rows[2].is_shooting_range);
    }
}
