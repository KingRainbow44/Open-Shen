//! The Beyond handbook's watcher rows.

use serde::Deserialize;

use crate::excel::watcher::TriggerConfig;
use crate::table::Row;

pub(crate) const HANDBOOK_WATCHER_EXCEL: &str =
    "ExcelBinOutput/BeyondHandbookWatcherExcelConfigData.json";

/// `BeyondHandbookWatcherExcelConfigData`.
///
/// No reward, the handbook entry naming it pays.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BeyondHandbookWatcherRow {
    pub id: u32,
    pub is_disuse: bool,
    pub trigger_config: TriggerConfig,
    pub progress: u32,
}

impl Row for BeyondHandbookWatcherRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excel::watcher::trigger::WatcherTriggerType;

    #[test]
    fn a_7_2_handbook_watcher_row_reads_its_trigger_progress_and_disuse() {
        let live = r#"{"PGHPIHAHLKE": 3317031689, "id": 120013, "progress": 5,
            "triggerConfig": {"paramList": ["", "", "", "", ""],
            "triggerType": "TRIGGER_CLIENT_SUBSCRIBE_BEYOND_LEVEL"}}"#;
        let disused = r#"{"PGHPIHAHLKE": 139293673, "id": 120017, "isDisuse": true,
            "progress": 1, "triggerConfig": {"paramList": ["", "", "", "", ""],
            "triggerType": "TRIGGER_ENTER_BEYOND_HALL_EDIT"}}"#;

        let live: BeyondHandbookWatcherRow = serde_json::from_str(live).unwrap();
        let disused: BeyondHandbookWatcherRow = serde_json::from_str(disused).unwrap();

        assert_eq!(
            (live.id, live.progress, live.is_disuse),
            (120_013, 5, false)
        );
        assert_eq!(
            live.trigger_config.trigger.known(),
            Some(WatcherTriggerType::ClientSubscribeBeyondLevel)
        );
        assert_eq!((disused.id, disused.is_disuse), (120_017, true));
    }
}
