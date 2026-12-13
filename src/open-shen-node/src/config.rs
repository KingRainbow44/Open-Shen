use std::num::NonZeroU16;
use std::time::Duration;

use open_shen_bootstrap::{ConfigDoc, ConfigError, PluginsConfig};
use open_shen_transport::BrokerConfig;
use open_shen_transport::multi::PartitionMap;
use serde::Deserialize;

use crate::store::StoreConfig;

/// `[node]`.
///
/// Every key may be left out.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct NodeConfig {
    /// At least twice `broker.heartbeat_interval_ms`.
    pub server_ttl_ms: u64,
    /// Long enough for a dbgate load.
    pub pending_login_ttl_ms: u64,
    /// At least one `broker.heartbeat_interval_ms`, so every server re-registers inside it.
    pub recovery_window_ms: u64,
    /// One liveness ping's wait, and the least time each attempt takes.
    pub probe_timeout_ms: u64,
    /// Failed pings in a row before node takes the server down and purges its players.
    pub probe_attempts: u32,
    /// Startup's wait for another node's `server.list` answer; silence counts as no node.
    pub another_node_timeout_ms: u64,
    /// Uid partitions shared by the region's nodes, the same on every node of a region.
    pub partitions: u16,
    /// JetStream buckets the partitions' state is spread over, at most one per partition.
    ///
    /// Each takes its own atomic batch per commit, worth it once a cluster spreads their leaders.
    /// Every node of a region sets the same.
    pub buckets: u16,
    /// `[plugins]`, set by `load_config`.
    #[serde(skip)]
    pub plugins: PluginsConfig,
}

impl Default for NodeConfig {
    fn default() -> Self {
        Self {
            server_ttl_ms: open_shen_transport::catalogue::node::DEFAULT_SERVER_TTL_MS,
            pending_login_ttl_ms: 60_000,
            recovery_window_ms: 10_000,
            probe_timeout_ms: 2_000,
            probe_attempts: 3,
            another_node_timeout_ms: 5_000,
            partitions: 1,
            buckets: 1,
            plugins: PluginsConfig::default(),
        }
    }
}

impl NodeConfig {
    pub fn store(&self) -> StoreConfig {
        StoreConfig {
            server_ttl: Duration::from_millis(self.server_ttl_ms),
            pending_login_ttl: Duration::from_millis(self.pending_login_ttl_ms),
            recovery_window: Duration::from_millis(self.recovery_window_ms),
        }
    }

    pub fn probe_timeout(&self) -> Duration {
        Duration::from_millis(self.probe_timeout_ms)
    }

    pub fn another_node_timeout(&self) -> Duration {
        Duration::from_millis(self.another_node_timeout_ms)
    }

    pub fn partitions(&self) -> PartitionMap {
        PartitionMap::new(NonZeroU16::new(self.partitions).expect("node config validated"))
    }

    /// `buckets`, never more than one per partition.
    pub fn buckets(&self) -> u16 {
        self.buckets.min(self.partitions).max(1)
    }
}

/// Reads `[node]` and checks it against `broker.heartbeat_interval_ms`.
pub fn load_config(doc: &ConfigDoc) -> Result<NodeConfig, ConfigError> {
    let mut config: NodeConfig = doc.section_or_default("node")?;
    config.plugins = doc.section_or_default("plugins")?;
    let broker: BrokerConfig = doc.section("broker")?;
    let heartbeat = broker.heartbeat_interval_ms;
    let invalid = |key, detail: String| ConfigError::Invalid { path: "node".into(), key, detail };

    if config.server_ttl_ms < heartbeat.saturating_mul(2) {
        let detail = format!("must be at least twice the {heartbeat} ms heartbeat interval");
        return Err(invalid("server_ttl_ms", detail));
    }

    if config.recovery_window_ms < heartbeat {
        let detail = format!("must be at least the {heartbeat} ms heartbeat interval");
        return Err(invalid("recovery_window_ms", detail));
    }

    if config.partitions == 0 {
        return Err(invalid("partitions", "must be at least 1".into()));
    }

    if config.buckets == 0 {
        return Err(invalid("buckets", "must be at least 1".into()));
    }

    if config.probe_attempts == 0 {
        return Err(invalid("probe_attempts", "must be at least 1".into()));
    }

    let probing = config
        .probe_timeout_ms
        .saturating_mul(u64::from(config.probe_attempts));
    if probing >= config.server_ttl_ms {
        let detail = format!(
            "multiplied by probe_timeout_ms must stay under the {} ms server_ttl_ms",
            config.server_ttl_ms
        );
        return Err(invalid("probe_attempts", detail));
    }

    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BROKER: &str = "[broker]\nkind = \"in_process\"\n";

    fn load(text: &str) -> Result<NodeConfig, ConfigError> {
        let doc = ConfigDoc::from_parts(&format!("{BROKER}{text}"), Vec::new()).unwrap();
        load_config(&doc)
    }

    #[test]
    fn an_empty_node_section_loads_the_defaults() {
        assert_eq!(load("").unwrap(), NodeConfig::default());
        assert_eq!(load("[node]\n").unwrap(), NodeConfig::default());
        let store = NodeConfig::default().store();
        assert_eq!(store.server_ttl, Duration::from_secs(15));
        assert_eq!(store.pending_login_ttl, Duration::from_secs(60));
        assert_eq!(store.recovery_window, Duration::from_secs(10));
        let config = NodeConfig::default();
        assert_eq!(config.probe_timeout(), Duration::from_secs(2));
        assert_eq!(config.probe_attempts, 3);
        assert_eq!(config.another_node_timeout(), Duration::from_secs(5));
    }

    #[test]
    fn a_ttl_under_two_heartbeats_is_a_config_error() {
        let short = load("[node]\nserver_ttl_ms = 9999\n");
        let slow = load("heartbeat_interval_ms = 8000\n[node]\nserver_ttl_ms = 15000\n");
        let exact = load("[node]\nserver_ttl_ms = 10000\n");

        assert!(matches!(
            short,
            Err(ConfigError::Invalid { key: "server_ttl_ms", .. })
        ));
        assert!(matches!(
            slow,
            Err(ConfigError::Invalid { key: "server_ttl_ms", .. })
        ));
        assert_eq!(exact.unwrap().server_ttl_ms, 10_000);
    }

    #[test]
    fn a_recovery_window_under_one_heartbeat_is_a_config_error() {
        let short = load("[node]\nrecovery_window_ms = 4999\n");

        assert!(matches!(
            short,
            Err(ConfigError::Invalid { key: "recovery_window_ms", .. })
        ));
    }

    #[test]
    fn zero_probe_attempts_is_a_config_error() {
        let none = load("[node]\nprobe_attempts = 0\n");
        let one = load("[node]\nprobe_attempts = 1\n");

        assert!(matches!(
            none,
            Err(ConfigError::Invalid { key: "probe_attempts", .. })
        ));
        assert_eq!(one.unwrap().probe_attempts, 1);
    }

    #[test]
    fn probes_that_can_outlast_the_server_ttl_are_a_config_error() {
        let over = load("[node]\nprobe_attempts = 5\nprobe_timeout_ms = 3000\n");
        let under = load("[node]\nprobe_attempts = 5\nprobe_timeout_ms = 2999\n");

        assert!(matches!(
            over,
            Err(ConfigError::Invalid { key: "probe_attempts", .. })
        ));
        assert_eq!(under.unwrap().probe_attempts, 5);
    }

    #[test]
    fn zero_partitions_is_a_config_error() {
        let none = load("[node]\npartitions = 0\n");
        let split = load("[node]\npartitions = 64\n");

        assert!(matches!(
            none,
            Err(ConfigError::Invalid { key: "partitions", .. })
        ));
        assert_eq!(split.unwrap().partitions().count(), 64);
        assert_eq!(NodeConfig::default().partitions().count(), 1);
    }

    #[test]
    fn an_unknown_node_key_is_a_config_error() {
        assert!(matches!(
            load("[node]\nserver_ttl = 1\n"),
            Err(ConfigError::Section { .. })
        ));
    }
}
