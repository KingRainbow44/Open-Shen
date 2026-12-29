use serde::Deserialize;

use crate::table::Row;

/// `TrainingGuideGlobalExcelConfigData`, whose one row has id 1.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct TrainingGuideGlobalRow {
    pub id: u32,
    /// The characters a level-up plan has room for, under 7.3's scrambled key, then 7.2's.
    #[serde(rename = "CBMPPPNEOPF", alias = "ONPEHLJONLC")]
    pub max_plans: u32,
}

impl Row for TrainingGuideGlobalRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}
