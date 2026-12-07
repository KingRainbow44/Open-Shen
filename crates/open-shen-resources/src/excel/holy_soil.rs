use serde::Deserialize;

use crate::table::Row;

/// `HolySoilMapRegionExcelConfigData`: a region and whether it starts enabled.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HolySoilRegionRow {
    pub region_id: u32,
    /// Absent on most rows.
    ///
    /// The quest data disables 1002 before it ever enables it.
    #[serde(rename = "BIKLFCLIHDP")]
    pub enabled_by_default: bool,
}

impl Row for HolySoilRegionRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.region_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_holy_soil_region_reads_its_scrambled_default_flag() {
        let on = r#"{"BIKLFCLIHDP": true, "IABHFGMOPEL": "X_LimitRegion_01", "regionId": 1001}"#;
        let off = r#"{"IABHFGMOPEL": "X_LimitRegion_03", "regionId": 1003}"#;

        let on: HolySoilRegionRow = serde_json::from_str(on).unwrap();
        let off: HolySoilRegionRow = serde_json::from_str(off).unwrap();

        assert_eq!((on.region_id, on.enabled_by_default), (1001, true));
        assert_eq!((off.region_id, off.enabled_by_default), (1003, false));
    }
}
