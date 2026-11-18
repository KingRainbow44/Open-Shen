//! `config.toml` beside the game executable and the `--ps-addr` / `--ps-port` overrides.

use std::net::IpAddr;

use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PatchConfig {
    pub address: String,
    pub port: u16,
    pub https: bool,
    pub console: Console,
    /// Off: a failed key fetch falls back to the embedded keys, whose private halves are public.
    pub require_fetched_keys: bool,
    pub redirected_domains: Vec<Domain>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Http,
    Https,
}

/// `scheme://host[:port]`; the port is written only when it is not the scheme's default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub scheme: Scheme,
    pub host: String,
    pub port: u16,
}

/// Lowercase ASCII DNS name with at least one dot and no empty label.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Domain(String);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Console {
    Shown,
    #[default]
    Hidden,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("config.toml: {0}")]
    Toml(String),
    #[error("`{0}` is not a host name or address")]
    Address(String),
    #[error("{0} needs a value")]
    MissingValue(&'static str),
    #[error("--ps-port `{0}` is not a port")]
    Port(String),
    #[error("redirected domain `{0}` is not a lowercase DNS name")]
    Domain(String),
}

const DEFAULT_REDIRECTED_DOMAINS: [&str; 4] =
    ["hoyoverse.com", "mihoyo.com", "yuanshen.com", "hoyolab.com"];

impl Default for PatchConfig {
    fn default() -> Self {
        Self {
            address: "localhost".into(),
            port: 8080,
            https: false,
            console: Console::Hidden,
            require_fetched_keys: false,
            redirected_domains: DEFAULT_REDIRECTED_DOMAINS
                .into_iter()
                .map(|name| Domain(name.into()))
                .collect(),
        }
    }
}

impl PatchConfig {
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(text).map_err(|e| ConfigError::Toml(e.to_string()))?;
        check_address(&config.address)?;
        if config.port == 0 {
            return Err(ConfigError::Toml("port 0 is not a port".into()));
        }
        Ok(config)
    }

    /// No file is the defaults; a broken file is the defaults too, with the error to log.
    pub fn load(text: Option<&str>) -> (Self, Option<ConfigError>) {
        match text.map(Self::parse) {
            None => (Self::default(), None),
            Some(Ok(config)) => (config, None),
            Some(Err(error)) => (Self::default(), Some(error)),
        }
    }

    /// `--ps-addr <host>` and `--ps-port <port>` from the game's command line win over the file.
    pub fn apply_args(&mut self, args: &[String]) -> Result<(), ConfigError> {
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--ps-addr" => {
                    let address = args.next().ok_or(ConfigError::MissingValue("--ps-addr"))?;
                    check_address(address)?;
                    self.address = address.clone();
                }
                "--ps-port" => {
                    let port = args.next().ok_or(ConfigError::MissingValue("--ps-port"))?;
                    self.port = port
                        .parse()
                        .ok()
                        .filter(|&port| port != 0)
                        .ok_or_else(|| ConfigError::Port(port.clone()))?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub fn origin(&self) -> Origin {
        Origin {
            scheme: if self.https {
                Scheme::Https
            } else {
                Scheme::Http
            },
            host: self.address.clone(),
            port: self.port,
        }
    }
}

impl Origin {
    pub fn url(&self) -> String {
        let (scheme, default_port) = match self.scheme {
            Scheme::Http => ("http", 80),
            Scheme::Https => ("https", 443),
        };
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == default_port {
            format!("{scheme}://{host}")
        } else {
            format!("{scheme}://{host}:{}", self.port)
        }
    }
}

impl Domain {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Domain {
    type Error = ConfigError;

    fn try_from(name: String) -> Result<Self, ConfigError> {
        let label_ok = |label: &str| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        };
        if name.contains('.') && name.split('.').all(label_ok) {
            Ok(Self(name))
        } else {
            Err(ConfigError::Domain(name))
        }
    }
}

/// An IP literal or dot-separated labels of letters, digits and inner `-`.
fn check_address(address: &str) -> Result<(), ConfigError> {
    let label_ok = |label: &str| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    if address.split('.').all(label_ok) || address.parse::<IpAddr>().is_ok() {
        Ok(())
    } else {
        Err(ConfigError::Address(address.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn no_file_means_localhost_8080_over_http() {
        let (config, error) = PatchConfig::load(None);
        assert_eq!(error, None);
        assert_eq!(config.origin().url(), "http://localhost:8080");
        assert_eq!(config.console, Console::Hidden);
    }

    #[test]
    fn an_unparsable_file_gives_the_defaults() {
        let (config, error) = PatchConfig::load(Some("port = \"eighty\""));
        assert_eq!(config, PatchConfig::default());
        assert!(matches!(error, Some(ConfigError::Toml(_))));
    }

    #[test]
    fn the_example_config_equals_the_default() {
        let example = PatchConfig::parse(include_str!("../config.example.toml"));
        assert_eq!(example, Ok(PatchConfig::default()));
    }

    #[test]
    fn require_fetched_keys_is_off_unless_the_file_turns_it_on() {
        assert!(!PatchConfig::default().require_fetched_keys);
        let config = PatchConfig::parse("require_fetched_keys = true").unwrap();
        assert!(config.require_fetched_keys);
    }

    #[test]
    fn unknown_config_keys_are_rejected() {
        assert!(matches!(
            PatchConfig::parse("adress = \"x\""),
            Err(ConfigError::Toml(_))
        ));
    }

    #[test]
    fn ps_addr_and_ps_port_override_the_file() {
        let mut config = PatchConfig::parse("address = \"10.0.0.1\"\nport = 9000").unwrap();
        config
            .apply_args(&args(&[
                "game.exe",
                "--ps-addr",
                "127.0.0.2",
                "--ps-port",
                "8081",
            ]))
            .unwrap();
        assert_eq!(config.origin().url(), "http://127.0.0.2:8081");
        assert_eq!(
            config.apply_args(&args(&["game.exe", "--ps-addr"])),
            Err(ConfigError::MissingValue("--ps-addr"))
        );
        assert_eq!(
            config.apply_args(&args(&["--ps-addr", "a b"])),
            Err(ConfigError::Address("a b".into()))
        );
    }

    #[test]
    fn an_address_must_be_a_host_name_or_an_ip_literal() {
        for good in ["localhost", "a-b.example.org", "10.0.0.1", "::1"] {
            assert_eq!(check_address(good), Ok(()), "{good}");
        }
        for bad in [
            "",
            "-",
            "...",
            "a..b",
            ".example.org",
            "-a.org",
            "a-.org",
            "--ps-port",
        ] {
            assert_eq!(check_address(bad), Err(ConfigError::Address(bad.into())));
        }
        let mut config = PatchConfig::default();
        assert_eq!(
            config.apply_args(&args(&["--ps-addr", "--ps-port", "9000"])),
            Err(ConfigError::Address("--ps-port".into()))
        );
    }

    #[test]
    fn a_ps_port_that_is_not_a_port_is_an_error() {
        let mut config = PatchConfig::default();
        for bad in ["65536", "0", "http", "-1"] {
            assert_eq!(
                config.apply_args(&args(&["--ps-port", bad])),
                Err(ConfigError::Port(bad.into()))
            );
        }
        assert_eq!(
            config.apply_args(&args(&["--ps-port"])),
            Err(ConfigError::MissingValue("--ps-port"))
        );
    }

    #[test]
    fn port_0_in_the_file_is_an_error() {
        assert_eq!(
            PatchConfig::parse("port = 0"),
            Err(ConfigError::Toml("port 0 is not a port".into()))
        );
    }

    #[test]
    fn https_true_gives_an_https_origin_on_the_same_port() {
        let config = PatchConfig::parse("https = true").unwrap();
        let origin = config.origin();
        assert_eq!((origin.scheme, origin.port), (Scheme::Https, 8080));
        assert_eq!(origin.url(), "https://localhost:8080");
    }

    #[test]
    fn origin_url_omits_a_default_port() {
        let origin = |scheme, host: &str, port| Origin {
            scheme,
            host: host.into(),
            port,
        };
        assert_eq!(
            origin(Scheme::Http, "example.org", 80).url(),
            "http://example.org"
        );
        assert_eq!(
            origin(Scheme::Https, "example.org", 443).url(),
            "https://example.org"
        );
        assert_eq!(
            origin(Scheme::Https, "example.org", 80).url(),
            "https://example.org:80"
        );
        assert_eq!(origin(Scheme::Http, "::1", 8080).url(), "http://[::1]:8080");
    }

    #[test]
    fn domains_must_be_lowercase_dns_names_with_a_dot() {
        for good in ["hoyoverse.com", "a-b.example.org", "x1.io"] {
            assert_eq!(
                Domain::try_from(good.to_string()).map(|d| d.0),
                Ok(good.to_string())
            );
        }
        for bad in [
            "localhost",
            "HoYoverse.com",
            ".hoyoverse.com",
            "hoyoverse.com.",
            "a..b",
            "a b.c",
        ] {
            assert_eq!(
                Domain::try_from(bad.to_string()),
                Err(ConfigError::Domain(bad.into()))
            );
        }
        assert!(matches!(
            PatchConfig::parse("redirected_domains = [\"Mihoyo.com\"]"),
            Err(ConfigError::Toml(_))
        ));
    }
}
