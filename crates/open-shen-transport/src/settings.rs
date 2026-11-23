use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::identity::Region;

/// The `G.sdk.setting.list` prefix that holds every region's runtime maintenance window.
pub const MAINTENANCE_PREFIX: &str = "maintenance/";

/// A region's maintenance window; admin writes it as sdk's `maintenance/<region>` JSON value.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StopServerWindow {
    /// Half-open: `begin <= now < end`.
    #[serde(rename = "begin")]
    pub begin_unix_secs: i64,
    #[serde(rename = "end")]
    pub end_unix_secs: i64,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub allow_ips: Vec<IpAddr>,
}

pub fn maintenance_key(region: &Region) -> String {
    format!("{MAINTENANCE_PREFIX}{}", region.as_str())
}

const CLOCK_PREFIX: &str = "clock/";

/// A region's admin clock; the router writes it as sdk's `clock/<region>` JSON value.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClockSetting {
    /// Added to real time wherever the region's games read the clock for a game rule.
    pub offset_ms: i64,
}

impl ClockSetting {
    /// Empty is sdk's deleted setting, so real time.
    pub fn offset_of(value_json: &str) -> Result<i64, serde_json::Error> {
        if value_json.is_empty() {
            return Ok(0);
        }
        serde_json::from_str::<Self>(value_json).map(|setting| setting.offset_ms)
    }

    /// An offset of 0 is the empty value, which deletes the setting.
    pub fn value_of(offset_ms: i64) -> String {
        if offset_ms == 0 {
            return String::new();
        }
        serde_json::to_string(&Self { offset_ms }).expect("one integer field always serialises")
    }
}

pub fn clock_key(region: &Region) -> String {
    format!("{CLOCK_PREFIX}{}", region.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clock_offset_round_trips_and_zero_is_no_setting() {
        for offset_ms in [1, -86_400_000, i64::MAX] {
            let value = ClockSetting::value_of(offset_ms);
            assert_eq!(ClockSetting::offset_of(&value).unwrap(), offset_ms);
        }

        assert_eq!(
            ClockSetting::value_of(604_800_000),
            r#"{"offset_ms":604800000}"#
        );
        assert_eq!(ClockSetting::value_of(0), "");
        assert_eq!(ClockSetting::offset_of("").unwrap(), 0);
    }

    #[test]
    fn an_unreadable_clock_value_is_an_error() {
        for value in [
            "{}",
            "7",
            r#"{"offset_ms":"7"}"#,
            r#"{"offset_ms":1,"x":2}"#,
        ] {
            assert!(ClockSetting::offset_of(value).is_err(), "{value}");
        }
    }
}
