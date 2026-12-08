use open_shen_types::UnixMillis;
use serde::Deserialize;

use crate::server::challenge::tower::utc;
use crate::table::Row;

/// `{"scheduleId": 5072001, "activityId": 5072, "beginTime": "2026-01-01T00:00:00Z", ...}`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActivityScheduleRow {
    pub schedule_id: u32,
    pub activity_id: u32,
    #[serde(deserialize_with = "utc")]
    pub begin_time: UnixMillis,
    #[serde(deserialize_with = "utc")]
    pub end_time: UnixMillis,
}

impl Row for ActivityScheduleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.schedule_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Table;

    const PATH: &str = "Server/ActivitySchedule.json";

    fn schedules(json: &str) -> Table<ActivityScheduleRow> {
        Table::from_rows(PATH, serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn a_schedule_row_reads_its_window_as_utc_instants() {
        let json = r#"[{"scheduleId": 5072001, "activityId": 5072,
            "beginTime": "2026-11-16T04:00:00Z", "endTime": "2026-12-16T04:00:00Z"}]"#;

        let row = schedules(json).get(5072001).cloned().unwrap();

        let expected = ActivityScheduleRow {
            schedule_id: 5072001,
            activity_id: 5072,
            begin_time: UnixMillis(1_794_801_600_000),
            end_time: UnixMillis(1_797_393_600_000),
        };
        assert_eq!(row, expected);
    }

    #[test]
    fn an_empty_table_reads_as_no_schedules() {
        assert!(schedules("[]").is_empty());
    }

    #[test]
    fn a_zone_less_time_or_an_unknown_field_is_refused() {
        let zone_less = r#"{"scheduleId": 1, "activityId": 5072,
            "beginTime": "2026-11-16 04:00:00", "endTime": "2026-12-16T04:00:00Z"}"#;
        let unknown = r#"{"scheduleId": 1, "activityId": 5072, "isOpen": true,
            "beginTime": "2026-11-16T04:00:00Z", "endTime": "2026-12-16T04:00:00Z"}"#;

        let zone_less = serde_json::from_str::<ActivityScheduleRow>(zone_less).unwrap_err();
        let unknown = serde_json::from_str::<ActivityScheduleRow>(unknown).unwrap_err();

        assert!(zone_less.to_string().contains("not a UTC time"));
        assert!(unknown.to_string().contains("unknown field"));
    }

    #[test]
    fn a_schedule_id_given_twice_fails_the_load() {
        let json = r#"[
            {"scheduleId": 1, "activityId": 5072,
                "beginTime": "2026-11-16T04:00:00Z", "endTime": "2026-12-16T04:00:00Z"},
            {"scheduleId": 1, "activityId": 5073,
                "beginTime": "2026-11-16T04:00:00Z", "endTime": "2026-12-16T04:00:00Z"}]"#;

        let rows: Vec<ActivityScheduleRow> = serde_json::from_str(json).unwrap();

        assert!(Table::from_rows(PATH, rows).is_err());
    }
}
