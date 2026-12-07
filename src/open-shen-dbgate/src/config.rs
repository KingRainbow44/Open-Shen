use std::time::Duration;

use open_shen_bootstrap::{ConfigDoc, ConfigError};
use open_shen_data::{Backend, DatabaseConfig};
use open_shen_transport::BrokerConfig;
use serde::Deserialize;
use serde::de::IgnoredAny;
use tokio::sync::Semaphore;
use tracing::warn;

pub(crate) const MAX_BLOCK_PAGE: u32 = 30;
const DEFAULT_MAX_NODE_HOLD_MS: u64 = 1000;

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
    pub max_blocks_per_save: usize,
    /// The hold waits on the player's lane, so a slow node must not stall its saves for long.
    pub max_node_hold_ms: u64,
    /// Removed with `block.delete`; still read so an old config loads, with a warning.
    #[serde(rename = "max_blocks_per_delete")]
    pub removed_max_blocks_per_delete: Option<IgnoredAny>,
    /// `[broker] heartbeat_interval_ms`, the node presence period, set by `load_config`.
    #[serde(skip)]
    pub heartbeat_interval: Duration,
    /// `[broker] request_timeout_ms` up to `max_node_hold_ms`, set by `load_config`.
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
            max_blocks_per_save: 1000,
            max_node_hold_ms: DEFAULT_MAX_NODE_HOLD_MS,
            removed_max_blocks_per_delete: None,
            heartbeat_interval: Duration::from_secs(5),
            node_hold_timeout: Duration::from_millis(DEFAULT_MAX_NODE_HOLD_MS),
        }
    }
}

/// Reads `[dbgate]` and `[broker]`.
pub fn load_config(doc: &ConfigDoc) -> Result<DbgateConfig, ConfigError> {
    let mut config: DbgateConfig = doc.section("dbgate")?;
    if config.removed_max_blocks_per_delete.is_some() {
        warn!("[dbgate] max_blocks_per_delete is no longer read; remove it");
    }

    if config.database.max_connections == Some(0) {
        return Err(ConfigError::Invalid {
            path: "dbgate.database".into(),
            key: "max_connections",
            detail: "must be above 0".into(),
        });
    }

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
    config.node_hold_timeout = Duration::from_millis(broker.request_timeout_ms)
        .min(Duration::from_millis(config.max_node_hold_ms));

    Ok(config)
}

fn validate(config: &DbgateConfig) -> Result<(), (&'static str, String)> {
    let zero = [
        ("lanes", config.lanes == 0),
        ("lane_queue", config.lane_queue == 0),
        ("first_uid", config.first_uid == 0),
        ("delete_grace_secs", config.delete_grace_secs == 0),
        ("max_blocks_per_save", config.max_blocks_per_save == 0),
        ("max_node_hold_ms", config.max_node_hold_ms == 0),
    ];
    if let Some((key, _)) = zero.into_iter().find(|&(_, is_zero)| is_zero) {
        return Err((key, "must be above 0".into()));
    }

    if let Some(max) = config.database.max_connections
        && config.lanes > max as usize
    {
        let detail = format!(
            "{} is above [dbgate.database] max_connections {max}",
            config.lanes
        );
        return Err(("lanes", detail));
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
        assert_eq!(config.max_blocks_per_save, 1000);
        assert_eq!(config.max_node_hold_ms, 1000);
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
    fn a_configured_node_hold_caps_the_broker_request_timeout() {
        let config =
            load_with_broker("max_node_hold_ms = 300", "request_timeout_ms = 500").unwrap();
        assert_eq!(config.node_hold_timeout, Duration::from_millis(300));
        let config =
            load_with_broker("max_node_hold_ms = 3000", "request_timeout_ms = 2000").unwrap();
        assert_eq!(config.node_hold_timeout, Duration::from_millis(2000));
    }

    #[test]
    fn zero_block_limits_or_node_hold_fail_to_load() {
        for key in ["max_blocks_per_save", "max_node_hold_ms"] {
            assert_eq!(rejected_key(load(&format!("{key} = 0"))), key);
        }
    }

    #[test]
    fn zero_lanes_queue_uid_and_grace_fail_to_load() {
        for key in ["lanes", "lane_queue", "first_uid", "delete_grace_secs"] {
            assert_eq!(rejected_key(load(&format!("{key} = 0"))), key);
        }
    }

    fn load_with_pool(lanes: usize, max_connections: u32) -> Result<DbgateConfig, ConfigError> {
        let text = format!(
            "[dbgate]\nlanes = {lanes}\n[dbgate.database]\nurl = \"sqlite://never-opened.db\"\n\
             max_connections = {max_connections}\n[broker]\nkind = \"in_process\"\n"
        );
        load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap())
    }

    #[test]
    fn lanes_above_the_pool_max_connections_fail_to_load_naming_both() {
        assert_eq!(load_with_pool(4, 4).unwrap().lanes, 4);
        match load_with_pool(5, 4) {
            Err(ConfigError::Invalid { key, detail, .. }) => {
                assert_eq!(key, "lanes");
                assert!(
                    detail.contains('5') && detail.contains("max_connections 4"),
                    "{detail}"
                );
            }
            other => panic!("expected lanes refused, got {other:?}"),
        }
    }

    #[test]
    fn a_zero_max_connections_fails_to_load_under_its_own_key() {
        match load_with_pool(1, 0) {
            Err(ConfigError::Invalid { path, key, detail }) => {
                assert_eq!((path.as_str(), key), ("dbgate.database", "max_connections"));
                assert_eq!(detail, "must be above 0");
            }
            other => panic!("expected max_connections refused, got {other:?}"),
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
    fn a_removed_max_blocks_per_delete_still_loads() {
        let config = load("max_blocks_per_delete = 1000").unwrap();
        assert_eq!(config.max_blocks_per_save, 1000);
    }

    #[test]
    fn a_misspelt_key_fails_to_load() {
        assert!(matches!(load("lane = 4"), Err(ConfigError::Section { .. })));
    }
}
