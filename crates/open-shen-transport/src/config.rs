use std::fmt;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::str::FromStr;

use serde::{Deserialize, Deserializer};

/// Same on every backend, so a save that fits one fits all.
pub(crate) const DEFAULT_MAX_PAYLOAD: usize = 10 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize)]
pub struct BrokerConfig {
    #[serde(flatten)]
    pub backend: BackendConfig,
    #[serde(default = "defaults::request_timeout_ms")]
    pub request_timeout_ms: u64,
    /// Read by the presence helper, not by the broker.
    #[serde(default = "defaults::heartbeat_interval_ms")]
    pub heartbeat_interval_ms: u64,
    /// Messages buffered per subscription before new ones are dropped; at least 1.
    #[serde(
        default = "defaults::subscription_capacity",
        deserialize_with = "nonzero"
    )]
    pub subscription_capacity: usize,
    #[serde(default = "defaults::connect_timeout_ms")]
    pub connect_timeout_ms: u64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BackendConfig {
    Hub { hub: HubConfig },
    InProcess,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HubConfig {
    pub address: HubAddress,
    /// True on the one node per host that hosts the hub.
    #[serde(default)]
    pub serve: bool,
    /// Required for a TCP hub, optional for a Unix one.
    pub secret_file: Option<PathBuf>,
    #[serde(default = "defaults::max_payload_bytes")]
    pub max_payload_bytes: usize,
}

/// `unix:<path>` or `tcp:<ip>:<port>`; parsed at config load, not on connect.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub enum HubAddress {
    #[cfg(unix)]
    Unix(PathBuf),
    Tcp(SocketAddr),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum HubAddressError {
    #[error("hub address {0:?} is not `unix:<path>` or `tcp:<ip>:<port>`")]
    UnknownScheme(String),
    #[error("hub address {0:?} is not an ip and port")]
    BadSocketAddr(String),
}

impl FromStr for HubAddress {
    type Err = HubAddressError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if let Some(address) = text.strip_prefix("tcp:") {
            let address = address
                .parse()
                .map_err(|_| HubAddressError::BadSocketAddr(text.to_owned()))?;
            return Ok(Self::Tcp(address));
        }
        #[cfg(unix)]
        if let Some(path) = text.strip_prefix("unix:").filter(|path| !path.is_empty()) {
            return Ok(Self::Unix(path.into()));
        }
        Err(HubAddressError::UnknownScheme(text.to_owned()))
    }
}

impl TryFrom<String> for HubAddress {
    type Error = HubAddressError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl fmt::Display for HubAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            #[cfg(unix)]
            Self::Unix(path) => write!(f, "unix:{}", path.display()),
            Self::Tcp(address) => write!(f, "tcp:{address}"),
        }
    }
}

/// Zero would reach `mpsc::channel`, which panics on it at the first subscribe.
pub(crate) fn nonzero<'de, D: Deserializer<'de>>(deserializer: D) -> Result<usize, D::Error> {
    let value = usize::deserialize(deserializer)?;
    if value == 0 {
        return Err(serde::de::Error::custom("must be at least 1"));
    }
    Ok(value)
}

mod defaults {
    pub(super) fn request_timeout_ms() -> u64 {
        5000
    }

    pub(super) fn heartbeat_interval_ms() -> u64 {
        5000
    }

    pub(super) fn subscription_capacity() -> usize {
        4096
    }

    pub(super) fn connect_timeout_ms() -> u64 {
        60_000
    }

    pub(super) fn max_payload_bytes() -> usize {
        super::DEFAULT_MAX_PAYLOAD
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Root {
        broker: BrokerConfig,
    }

    fn parse(text: &str) -> BrokerConfig {
        toml::from_str::<Root>(text).unwrap().broker
    }

    #[test]
    fn broker_config_parses_each_backend_kind_from_toml() {
        let hub = parse(
            r#"
            [broker]
            kind = "hub"
            request_timeout_ms = 1000
            subscription_capacity = 16

            [broker.hub]
            address = "tcp:127.0.0.1:4223"
            serve = true
            secret_file = "/run/secrets/hub.secret"
            max_payload_bytes = 1024
            "#,
        );
        assert_eq!(hub.request_timeout_ms, 1000);
        assert_eq!(hub.subscription_capacity, 16);
        let BackendConfig::Hub { hub } = hub.backend else {
            panic!("expected the hub backend");
        };
        assert_eq!(
            hub.address,
            HubAddress::Tcp("127.0.0.1:4223".parse().unwrap())
        );
        assert!(hub.serve);
        assert_eq!(
            hub.secret_file,
            Some(PathBuf::from("/run/secrets/hub.secret"))
        );
        assert_eq!(hub.max_payload_bytes, 1024);

        let in_process = parse("[broker]\nkind = \"in_process\"\n");
        assert!(matches!(in_process.backend, BackendConfig::InProcess));
    }

    #[test]
    fn hub_address_parses_unix_and_tcp_forms() {
        #[cfg(unix)]
        assert_eq!(
            "unix:/run/open-shen/hub.sock".parse(),
            Ok(HubAddress::Unix("/run/open-shen/hub.sock".into()))
        );
        assert_eq!(
            "tcp:127.0.0.1:4223".parse(),
            Ok(HubAddress::Tcp("127.0.0.1:4223".parse().unwrap()))
        );
        assert_eq!(
            "tcp:[::1]:4223".parse(),
            Ok(HubAddress::Tcp("[::1]:4223".parse().unwrap()))
        );
        assert_eq!(
            "tcp:localhost:4223".parse::<HubAddress>(),
            Err(HubAddressError::BadSocketAddr("tcp:localhost:4223".into()))
        );
    }

    #[test]
    fn hub_address_rejects_an_unknown_scheme() {
        for text in [
            "nats://nats:4222",
            "udp:127.0.0.1:4223",
            "/run/hub.sock",
            "unix:",
        ] {
            assert_eq!(
                text.parse::<HubAddress>(),
                Err(HubAddressError::UnknownScheme(text.into())),
                "{text}"
            );
        }
    }

    #[test]
    fn a_subscription_capacity_of_zero_is_refused_at_load() {
        let text = "[broker]\nkind = \"in_process\"\nsubscription_capacity = 0\n";

        let refused = toml::from_str::<Root>(text);

        assert!(refused.is_err());
    }

    #[test]
    fn a_misspelled_hub_key_is_refused_at_load() {
        let text = r#"
            [broker]
            kind = "hub"

            [broker.hub]
            address = "unix:/run/open-shen/hub.sock"
            secret_fle = "/run/secrets/hub.secret"
            "#;

        let refused = toml::from_str::<Root>(text);

        assert!(refused.is_err());
    }

    #[test]
    fn missing_numeric_settings_fall_back_to_their_defaults() {
        let config = parse(
            r#"
            [broker]
            kind = "hub"

            [broker.hub]
            address = "unix:/run/open-shen/hub.sock"
            "#,
        );
        assert_eq!(config.request_timeout_ms, 5000);
        assert_eq!(config.heartbeat_interval_ms, 5000);
        assert_eq!(config.subscription_capacity, 4096);
        assert_eq!(config.connect_timeout_ms, 60000);
        let BackendConfig::Hub { hub } = config.backend else {
            panic!("expected the hub backend");
        };
        assert!(!hub.serve);
        assert_eq!(hub.secret_file, None);
        assert_eq!(hub.max_payload_bytes, 10_485_760);
    }

    #[test]
    fn the_default_payload_cap_fits_a_full_player_load_at_the_largest_block_page() {
        use open_shen_data::BlobKind;
        use open_shen_protobuf::Message;

        use crate::envelope::{LENGTH_PREFIX, MAX_HEADER_LEN};
        use crate::proto::{BlockData, LoadPlayerRsp};

        /// Dbgate's `block_page` ceiling (029).
        const LARGEST_BLOCK_PAGE: usize = 30;
        let block = BlockData {
            block_id: u32::MAX,
            data_version: u32::MAX,
            blob: vec![0xff; BlobKind::Block.max_sealed()],
            ..BlockData::default()
        };
        let reply = LoadPlayerRsp {
            retcode: -1,
            exists: true,
            data_version: u32::MAX,
            nickname: "x".repeat(64),
            level: u32::MAX,
            blob: vec![0xff; BlobKind::Player.max_sealed()],
            blocks: vec![block; LARGEST_BLOCK_PAGE],
            next_block_id: u32::MAX,
            updated_at_ms: u64::MAX,
            created_at_ms: u64::MAX,
            ..LoadPlayerRsp::default()
        };
        assert!(reply.encoded_len() + LENGTH_PREFIX + MAX_HEADER_LEN <= DEFAULT_MAX_PAYLOAD);
    }
}
