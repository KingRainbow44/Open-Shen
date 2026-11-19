use std::time::Duration;

use open_shen_bootstrap::{ConfigDoc, ConfigError};
use open_shen_data::{Backend, DatabaseConfig};
use open_shen_transport::BrokerConfig;
use serde::Deserialize;
use tokio::sync::Semaphore;

pub(crate) const MAX_BLOCK_PAGE: u32 = 30;
/// The hold waits on the player's lane, so a slow node must not stall its saves for long.
const MAX_NODE_HOLD_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DbgateConfig {
    /// `[dbgate.database]`; dbgate opens its own database, never sdk's.
    pub database: DatabaseConfig,
    pub first_uid: u32,
    pub lanes: usize,
    pub lane_queue: usize,
    pub block_page: u32,
    pub drain_timeout_ms: u64,
    pub delete_grace_secs: u64,
    /// `[broker] heartbeat_interval_ms`, the node presence period, set by `load_config`.
    #[serde(skip)]
    pub heartbeat_interval: Duration,
    /// `[broker] request_timeout_ms` up to `MAX_NODE_HOLD_TIMEOUT`, set by `load_config`.
    #[serde(skip)]
    pub node_hold_timeout: Duration,
}

impl Default for DbgateConfig {
    fn default() -> Self {
        Self {
            database: DatabaseConfig::default(),
            first_uid: 100_000_000,
            lanes: 16,
            lane_queue: 256,
            block_page: 16,
            drain_timeout_ms: 10_000,
            delete_grace_secs: 7 * 24 * 60 * 60,
            heartbeat_interval: Duration::from_secs(5),
            node_hold_timeout: MAX_NODE_HOLD_TIMEOUT,
        }
    }
}

/// Reads `[dbgate]` and `[broker]`.
pub fn load_config(doc: &ConfigDoc) -> Result<DbgateConfig, ConfigError> {
    let mut config: DbgateConfig = doc.section("dbgate")?;
    validate(&config).map_err(|(key, detail)| ConfigError::Invalid {
        path: "dbgate".into(),
        key,
        detail,
    })?;
    let broker: BrokerConfig = doc.section("broker")?;
    if broker.heartbeat_interval_ms == 0 {
        return Err(ConfigError::Invalid {
            path: "broker".into(),
            key: "heartbeat_interval_ms",
            detail: "must be above 0".into(),
        });
    }
    config.heartbeat_interval = Duration::from_millis(broker.heartbeat_interval_ms);
    config.node_hold_timeout =
        Duration::from_millis(broker.request_timeout_ms).min(MAX_NODE_HOLD_TIMEOUT);
    Ok(config)
}

fn validate(config: &DbgateConfig) -> Result<(), (&'static str, String)> {
    let zero = [
        ("lanes", config.lanes == 0),
        ("lane_queue", config.lane_queue == 0),
        ("first_uid", config.first_uid == 0),
        ("delete_grace_secs", config.delete_grace_secs == 0),
    ];
    if let Some((key, _)) = zero.into_iter().find(|&(_, is_zero)| is_zero) {
        return Err((key, "must be above 0".into()));
    }
    if config.lane_queue > Semaphore::MAX_PERMITS {
        let detail = format!("must be at most {}", Semaphore::MAX_PERMITS);
        return Err(("lane_queue", detail));
    }
    if !(1..=MAX_BLOCK_PAGE).contains(&config.block_page) {
        return Err(("block_page", format!("must be 1 to {MAX_BLOCK_PAGE}")));
    }
    Backend::from_url(&config.database.url).map_err(|error| ("database", error.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load_with_broker(body: &str, broker: &str) -> Result<DbgateConfig, ConfigError> {
        let text = format!(
            "[dbgate]\n{body}\n[dbgate.database]\nurl = \"sqlite::memory:\"\n\
             [broker]\nkind = \"in_process\"\n{broker}\n"
        );
        load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap())
    }

    fn load(body: &str) -> Result<DbgateConfig, ConfigError> {
        load_with_broker(body, "")
    }

    fn rejected_key(result: Result<DbgateConfig, ConfigError>) -> &'static str {
        match result {
            Err(ConfigError::Invalid { key, .. }) => key,
            other => panic!("expected an invalid key, got {other:?}"),
        }
    }

    #[test]
    fn an_empty_section_loads_the_defaults() {
        let config = load("").unwrap();
        assert_eq!(config.first_uid, 100_000_000);
        assert_eq!((config.lanes, config.lane_queue), (16, 256));
        assert_eq!(config.block_page, 16);
        assert_eq!(config.drain_timeout_ms, 10_000);
        assert_eq!(config.delete_grace_secs, 604_800);
        assert_eq!(config.heartbeat_interval, Duration::from_secs(5));
    }

    #[test]
    fn the_heartbeat_interval_is_read_from_the_broker_section() {
        let config = load_with_broker("", "heartbeat_interval_ms = 750").unwrap();
        assert_eq!(config.heartbeat_interval, Duration::from_millis(750));
        let zero = load_with_broker("", "heartbeat_interval_ms = 0");
        assert_eq!(rejected_key(zero), "heartbeat_interval_ms");
    }

    #[test]
    fn the_node_hold_timeout_is_the_broker_request_timeout_up_to_a_second() {
        let config = load("").unwrap();
        assert_eq!(config.node_hold_timeout, Duration::from_secs(1));
        let config = load_with_broker("", "request_timeout_ms = 500").unwrap();
        assert_eq!(config.node_hold_timeout, Duration::from_millis(500));
    }

    #[test]
    fn zero_lanes_queue_uid_and_grace_fail_to_load() {
        for key in ["lanes", "lane_queue", "first_uid", "delete_grace_secs"] {
            assert_eq!(rejected_key(load(&format!("{key} = 0"))), key);
        }
    }

    #[test]
    fn a_lane_queue_over_the_tokio_channel_limit_fails_to_load() {
        let over = Semaphore::MAX_PERMITS + 1;
        let result = load(&format!("lane_queue = {over}"));
        assert_eq!(rejected_key(result), "lane_queue");
    }

    #[test]
    fn a_block_page_outside_one_to_thirty_fails_to_load() {
        for page in [0, 31] {
            assert_eq!(
                rejected_key(load(&format!("block_page = {page}"))),
                "block_page"
            );
        }
        assert_eq!(load("block_page = 30").unwrap().block_page, 30);
    }

    #[test]
    fn a_database_url_without_a_backend_fails_to_load() {
        let doc = ConfigDoc::from_parts("[dbgate]\n", Vec::new()).unwrap();
        assert_eq!(rejected_key(load_config(&doc)), "database");
    }

    #[test]
    fn a_misspelt_key_fails_to_load() {
        assert!(matches!(load("lane = 4"), Err(ConfigError::Section { .. })));
    }
}
