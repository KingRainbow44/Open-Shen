use open_shen_types::UnixMillis;
use serde::Deserialize;

use crate::server::challenge::tower::utc;
use crate::table::Row;

/// `{"bonusActivityId": 50001, "beginTime": "2026-01-01T00:00:00Z", "endTime": ...}`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BonusActivityScheduleRow {
    /// The `BonusActivityExcelConfigData` row's `id`.
    pub bonus_activity_id: u32,
    #[serde(deserialize_with = "utc")]
    pub begin_time: UnixMillis,
    #[serde(deserialize_with = "utc")]
    pub end_time: UnixMillis,
}

impl Row for BonusActivityScheduleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.bonus_activity_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bonus_activity_schedule_row_reads_its_window_and_refuses_an_unknown_field() {
        let json = r#"{"bonusActivityId": 50001,
            "beginTime": "2026-11-16T04:00:00Z", "endTime": "2026-12-16T04:00:00Z"}"#;
        let unknown = r#"{"bonusActivityId": 50001, "scheduleId": 1,
            "beginTime": "2026-11-16T04:00:00Z", "endTime": "2026-12-16T04:00:00Z"}"#;

        let row: BonusActivityScheduleRow = serde_json::from_str(json).unwrap();
        let unknown = serde_json::from_str::<BonusActivityScheduleRow>(unknown).unwrap_err();

        let expected = BonusActivityScheduleRow {
            bonus_activity_id: 50_001,
            begin_time: UnixMillis(1_794_801_600_000),
            end_time: UnixMillis(1_797_393_600_000),
        };

        assert_eq!(row, expected);

        assert!(unknown.to_string().contains("unknown field"), "{unknown}");
    }
}
