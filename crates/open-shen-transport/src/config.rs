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
    /// Messages buffered per subscription before new ones are dropped.
    ///
    /// At least 1.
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
    #[cfg(feature = "nats")]
    Nats {
        nats: NatsConfig,
    },
    Hub {
        hub: HubConfig,
    },
    InProcess,
}

/// Debug never prints `token`, `password` or URL credentials, so a logged config cannot leak them.
#[cfg(feature = "nats")]
#[derive(Clone, Deserialize)]
#[serde(try_from = "NatsToml")]
pub struct NatsConfig {
    pub urls: Vec<String>,
    pub credentials_file: Option<PathBuf>,
    pub token: Option<String>,
    pub user: Option<String>,
    pub password: Option<String>,
}

#[cfg(feature = "nats")]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NatsToml {
    urls: Vec<String>,
    credentials_file: Option<PathBuf>,
    token: Option<String>,
    user: Option<String>,
    password: Option<String>,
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

/// A hub address, `unix:<path>` or `tcp:<ip>:<port>`.
///
/// Parsed at config load, not on connect.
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

#[cfg(feature = "nats")]
impl TryFrom<NatsToml> for NatsConfig {
    type Error = &'static str;

    fn try_from(toml: NatsToml) -> Result<Self, Self::Error> {
        if toml.urls.is_empty() {
            return Err("broker.nats.urls names no server");
        }
        if toml.user.is_some() != toml.password.is_some() {
            return Err("broker.nats takes `user` and `password` together");
        }

        let logins = [
            toml.token.is_some(),
            toml.credentials_file.is_some(),
            toml.user.is_some(),
        ];
        if logins.into_iter().filter(|set| *set).count() > 1 {
            return Err("broker.nats takes one of `token`, `credentials_file` or `user`");
        }

        Ok(Self {
            urls: toml.urls,
            credentials_file: toml.credentials_file,
            token: toml.token,
            user: toml.user,
            password: toml.password,
        })
    }
}

#[cfg(feature = "nats")]
impl NatsConfig {
    /// `nats://user:pass@host` and `nats://token@host` print as `nats://<redacted>@host`.
    pub(crate) fn printable_urls(&self) -> Vec<String> {
        self.urls.iter().map(|url| redact_userinfo(url)).collect()
    }
}

#[cfg(feature = "nats")]
fn redact_userinfo(url: &str) -> String {
    let start = url.find("://").map_or(0, |at| at + "://".len());
    match url[start..].rfind('@') {
        Some(at) => format!("{}<redacted>{}", &url[..start], &url[start + at..]),
        None => url.to_owned(),
    }
}

#[cfg(feature = "nats")]
impl fmt::Debug for NatsConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NatsConfig")
            .field("urls", &self.printable_urls())
            .field("credentials_file", &self.credentials_file)
            .field("token", &self.token.as_ref().map(|_| "<redacted>"))
            .field("user", &self.user)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .finish()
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

        #[cfg(feature = "nats")]
        {
            let nats = parse(
                r#"
                [broker]
                kind = "nats"

                [broker.nats]
                urls = ["nats://nats:4222", "nats://backup:4222"]
                token = "s3cret"
                "#,
            );
            let BackendConfig::Nats { nats } = nats.backend else {
                panic!("expected the nats backend");
            };
            assert_eq!(nats.urls, ["nats://nats:4222", "nats://backup:4222"]);
            assert_eq!(nats.token.as_deref(), Some("s3cret"));
            assert_eq!(nats.credentials_file, None);
        }
    }

    #[cfg(feature = "nats")]
    const ONE_LOGIN: &str = "broker.nats takes one of `token`, `credentials_file` or `user`";

    #[cfg(feature = "nats")]
    #[test]
    fn nats_token_and_credentials_file_together_are_refused_at_load() {
        let text = r#"
            [broker]
            kind = "nats"

            [broker.nats]
            urls = ["nats://nats:4222"]
            token = "s3cret"
            credentials_file = "/run/secrets/nats.creds"
            "#;

        let refused = toml::from_str::<Root>(text).err().unwrap().to_string();

        assert!(refused.contains(ONE_LOGIN), "{refused}");
    }

    #[cfg(feature = "nats")]
    #[test]
    fn nats_user_and_password_parse_together() {
        let config = parse(
            r#"
            [broker]
            kind = "nats"

            [broker.nats]
            urls = ["nats://nats:4222"]
            user = "open_shen"
            password = "s3cret"
            "#,
        );
        let BackendConfig::Nats { nats } = config.backend else {
            panic!("expected the nats backend");
        };

        assert_eq!(nats.user.as_deref(), Some("open_shen"));
        assert_eq!(nats.password.as_deref(), Some("s3cret"));
        assert_eq!(nats.token, None);
    }

    #[cfg(feature = "nats")]
    #[test]
    fn nats_user_or_password_alone_is_refused_at_load() {
        for login in ["user = \"open_shen\"", "password = \"s3cret\""] {
            let text = format!(
                "[broker]\nkind = \"nats\"\n[broker.nats]\nurls = [\"nats://nats:4222\"]\n{login}\n"
            );

            let refused = toml::from_str::<Root>(&text).err().unwrap().to_string();
            let together = "broker.nats takes `user` and `password` together";
            assert!(refused.contains(together), "{login}: {refused}");
        }
    }

    #[cfg(feature = "nats")]
    #[test]
    fn nats_user_with_another_login_is_refused_at_load() {
        let others = [
            "token = \"t0ken\"",
            "credentials_file = \"/run/secrets/nats.creds\"",
        ];
        for other in others {
            let text = format!(
                "[broker]\nkind = \"nats\"\n[broker.nats]\nurls = [\"nats://nats:4222\"]\n\
                 user = \"open_shen\"\npassword = \"s3cret\"\n{other}\n"
            );

            let refused = toml::from_str::<Root>(&text).err().unwrap().to_string();
            assert!(refused.contains(ONE_LOGIN), "{other}: {refused}");
        }
    }

    #[cfg(feature = "nats")]
    #[test]
    fn nats_without_a_url_is_refused_at_load() {
        let text = "[broker]\nkind = \"nats\"\n[broker.nats]\nurls = []\n";

        let refused = toml::from_str::<Root>(text);

        assert!(refused.is_err());
    }

    #[cfg(feature = "nats")]
    #[test]
    fn a_misspelled_nats_key_is_refused_at_load() {
        let text = r#"
            [broker]
            kind = "nats"

            [broker.nats]
            urls = ["nats://nats:4222"]
            tokn = "s3cret"
            "#;

        let refused = toml::from_str::<Root>(text);

        assert!(refused.is_err());
    }

    #[cfg(feature = "nats")]
    #[test]
    fn nats_config_debug_never_prints_a_credential() {
        let config = parse(
            r#"
            [broker]
            kind = "nats"

            [broker.nats]
            urls = ["nats://nats:4222", "nats://u:s3cret@backup:4222", "t0ken@spare:4222"]
            token = "s3cret"
            "#,
        );

        let printed = format!("{config:?}");

        assert!(printed.contains("nats://nats:4222"), "{printed}");
        assert!(
            printed.contains("nats://<redacted>@backup:4222"),
            "{printed}"
        );
        assert!(printed.contains("<redacted>@spare:4222"), "{printed}");
        assert!(!printed.contains("s3cret"), "{printed}");
        assert!(!printed.contains("t0ken"), "{printed}");
    }

    #[cfg(feature = "nats")]
    #[test]
    fn nats_config_debug_never_prints_the_password() {
        let config = parse(
            r#"
            [broker]
            kind = "nats"

            [broker.nats]
            urls = ["nats://nats:4222"]
            user = "open_shen"
            password = "s3cret"
            "#,
        );

        let printed = format!("{config:?}");

        assert!(printed.contains("open_shen"), "{printed}");
        assert!(!printed.contains("s3cret"), "{printed}");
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
}
