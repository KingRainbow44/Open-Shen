use open_shen_types::UnixMillis;
use serde::{Deserialize, Deserializer};

use crate::excel::tower::LocalTime;
use crate::table::Row;

/// `{"id": 1, "scheduleId": 112, "start": "2026-11-16T04:00:00Z", "end": "..."}`: hand-authored.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TowerScheduleOverride {
    pub id: u32,
    pub schedule_id: u32,
    #[serde(deserialize_with = "utc")]
    pub start: UnixMillis,
    #[serde(deserialize_with = "utc")]
    pub end: UnixMillis,
}

/// Instants, unlike the excel's zone-less times, so the trailing `Z` is required.
pub(crate) fn utc<'de, D: Deserializer<'de>>(deserializer: D) -> Result<UnixMillis, D::Error> {
    let text = String::deserialize(deserializer)?;
    text.strip_suffix('Z')
        .filter(|time| time.contains('T'))
        .and_then(LocalTime::parse)
        .and_then(|time| u64::try_from(time.0).ok())
        .map(UnixMillis)
        .ok_or_else(|| serde::de::Error::custom(format!("not a UTC time {text:?}")))
}

impl Row for TowerScheduleOverride {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_override_reads_its_window_as_utc_instants() {
        let json = r#"{"id": 1, "scheduleId": 112, "start": "2026-11-16T04:00:00Z",
            "end": "2026-12-16T04:00:00Z"}"#;

        let row: TowerScheduleOverride = serde_json::from_str(json).unwrap();

        assert_eq!(row.schedule_id, 112);
        assert_eq!(row.start, UnixMillis(1_794_801_600_000));
        assert_eq!(row.end, UnixMillis(1_797_393_600_000));
    }

    #[test]
    fn an_override_time_without_its_zone_is_refused() {
        let json = r#"{"id": 1, "scheduleId": 112, "start": "2026-11-16 04:00:00",
            "end": "2026-12-16T04:00:00Z"}"#;

        let error = serde_json::from_str::<TowerScheduleOverride>(json).unwrap_err();

        assert!(error.to_string().contains("not a UTC time"));
    }
}
