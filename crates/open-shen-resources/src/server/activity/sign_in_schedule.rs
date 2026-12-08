use open_shen_types::UnixMillis;
use serde::Deserialize;

use crate::server::challenge::tower::utc;
use crate::table::Row;

/// `{"scheduleId": 1001001, "configId": 1001, "beginTime": "2026-01-01T00:00:00Z", ...}`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SignInScheduleRow {
    pub schedule_id: u32,
    /// The `SignInPeriodExcelConfigData` row, which keys the cond and day rows too.
    pub config_id: u32,
    #[serde(deserialize_with = "utc")]
    pub begin_time: UnixMillis,
    #[serde(deserialize_with = "utc")]
    pub end_time: UnixMillis,
}

impl Row for SignInScheduleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.schedule_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_in_schedule_row_reads_its_window_as_utc_instants() {
        let json = r#"{"scheduleId": 1001001, "configId": 1001,
            "beginTime": "2026-11-16T04:00:00Z", "endTime": "2026-12-16T04:00:00Z"}"#;

        let row: SignInScheduleRow = serde_json::from_str(json).unwrap();

        let expected = SignInScheduleRow {
            schedule_id: 1_001_001,
            config_id: 1001,
            begin_time: UnixMillis(1_794_801_600_000),
            end_time: UnixMillis(1_797_393_600_000),
        };
        assert_eq!(row, expected);
    }

    #[test]
    fn a_sign_in_schedule_row_refuses_a_zone_less_time_or_an_unknown_field() {
        let zone_less = r#"{"scheduleId": 1, "configId": 1001,
            "beginTime": "2026-11-16 04:00:00", "endTime": "2026-12-16T04:00:00Z"}"#;
        let unknown = r#"{"scheduleId": 1, "activityId": 1001,
            "beginTime": "2026-11-16T04:00:00Z", "endTime": "2026-12-16T04:00:00Z"}"#;

        let zone_less = serde_json::from_str::<SignInScheduleRow>(zone_less).unwrap_err();
        let unknown = serde_json::from_str::<SignInScheduleRow>(unknown).unwrap_err();

        assert!(zone_less.to_string().contains("not a UTC time"));
        assert!(unknown.to_string().contains("unknown field"));
    }
}
