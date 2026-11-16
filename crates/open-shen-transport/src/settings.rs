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
