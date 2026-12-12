use std::fmt;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use open_shen_bootstrap::{ConfigDoc, ConfigError};
use open_shen_i18n::Locale;
use open_shen_transport::BrokerConfig;
use open_shen_types::PermissionSet;
use serde::Deserialize;
use tracing::warn;

use crate::tls;

/// `[admin]`.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AdminConfig {
    pub listen: SocketAddr,
    /// Required unless `listen` is a loopback address.
    pub tls: Option<AdminTlsConfig>,
    pub tokens: Vec<TokenConfig>,
    /// Both ways. Exports run to tens of MiB.
    pub max_message_bytes: usize,
    /// The BCP 47 tag of the admin server's own refusals and command summaries: `en-US`.
    pub language: String,
    /// `[broker] heartbeat_interval_ms`, the node presence period, set by `load_config`.
    #[serde(skip)]
    pub heartbeat_interval: Duration,
}

/// `[admin.tls]`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdminTlsConfig {
    /// Holds `cert.pem` and `key.pem`, generated on first start when both are absent.
    pub dir: PathBuf,
    /// The names a generated certificate is valid for (`admin` and its `admin-2` copy by default).
    #[serde(default = "default_tls_names")]
    pub names: Vec<String>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenConfig {
    /// Shown in audit lines.
    pub name: String,
    pub token: Option<String>,
    /// Read the token from this variable instead.
    pub token_env: Option<String>,
    /// The permission set in string form, `"command.*,-command.give.others"`.
    pub permissions: PermissionSet,
}

impl Default for AdminConfig {
    fn default() -> Self {
        Self {
            listen: SocketAddr::from((Ipv4Addr::LOCALHOST, 22400)),
            tls: None,
            tokens: Vec::new(),
            max_message_bytes: 64 * 1024 * 1024,
            language: Locale::default().tag().to_owned(),
            heartbeat_interval: Duration::from_secs(5),
        }
    }
}

impl AdminConfig {
    /// en-US for a tag no client language has, which `load_config` refuses.
    pub fn locale(&self) -> Locale {
        Locale::from_tag(&self.language).unwrap_or_default()
    }
}

impl fmt::Debug for TokenConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenConfig")
            .field("name", &self.name)
            .field("token", &self.token.as_ref().map(|_| "<redacted>"))
            .field("token_env", &self.token_env)
            .field("permissions", &self.permissions)
            .finish()
    }
}

fn default_tls_names() -> Vec<String> {
    vec![
        "localhost".to_owned(),
        "admin".to_owned(),
        "admin-2".to_owned(),
    ]
}

/// Reads `[admin]` and `[broker]`.
///
/// Tokens and the TLS files are checked when `run` starts.
pub fn load_config(doc: &ConfigDoc) -> Result<AdminConfig, ConfigError> {
    let mut config: AdminConfig = doc.section_or_default("admin")?;
    if config.max_message_bytes == 0 {
        return Err(ConfigError::Invalid {
            path: "admin".into(),
            key: "max_message_bytes",
            detail: "must be above 0".into(),
        });
    }

    if Locale::from_tag(&config.language).is_none() {
        return Err(ConfigError::Invalid {
            path: "admin".into(),
            key: "language",
            detail: format!("{} is not a client language", config.language),
        });
    }

    if tls::check_listen(config.listen, config.tls.as_ref()).is_err() {
        return Err(ConfigError::Invalid {
            path: "admin".into(),
            key: "listen",
            detail: format!(
                "{} is not a loopback address, so [admin.tls] is required",
                config.listen
            ),
        });
    }

    let broker: BrokerConfig = doc.section("broker")?;
    if broker.heartbeat_interval_ms == 0 {
        return Err(ConfigError::Invalid {
            path: "broker".into(),
            key: "heartbeat_interval_ms",
            detail: "must be above 0".into(),
        });
    }
    config.heartbeat_interval = Duration::from_millis(broker.heartbeat_interval_ms);

    for token in &config.tokens {
        for warning in token.permissions.exact_command_warnings() {
            warn!("admin token {:?}: {warning}", token.name);
        }
    }

    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(body: &str) -> Result<AdminConfig, ConfigError> {
        let text = format!("[admin]\n{body}\n[broker]\nkind = \"in_process\"\n");
        load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap())
    }

    #[test]
    fn token_permissions_parse_from_the_string_form() {
        let config = load(
            "[[admin.tokens]]\nname = \"ops\"\ntoken_env = \"ADMIN_TOKEN\"\n\
             permissions = \"command.*, -command.give.others\"\n",
        )
        .unwrap();

        let token = &config.tokens[0];
        assert_eq!(token.name, "ops");
        assert_eq!(token.token_env.as_deref(), Some("ADMIN_TOKEN"));
        assert_eq!(
            token.permissions.to_db_string(),
            "-command.give.others,command.*"
        );
    }

    #[test]
    fn token_permissions_load_as_written() {
        let config = load(
            "[[admin.tokens]]\nname = \"quests\"\ntoken_env = \"ADMIN_TOKEN\"\n\
             permissions = \"command.quest.*, command.spawn.monster\"\n",
        )
        .unwrap();

        assert_eq!(
            config.tokens[0].permissions.to_db_string(),
            "command.quest.*,command.spawn.monster"
        );
    }

    #[test]
    fn a_bad_permission_node_fails_the_config() {
        let bad = "[[admin.tokens]]\nname = \"ops\"\ntoken = \"x\"\npermissions = \"Command\"\n";
        assert!(load(bad).is_err());
    }

    #[test]
    fn the_defaults_listen_on_loopback_without_tls() {
        let config = load("").unwrap();

        assert_eq!(config.listen, "127.0.0.1:22400".parse().unwrap());
        assert!(config.tls.is_none());
        assert_eq!(config.max_message_bytes, 64 * 1024 * 1024);
    }

    #[test]
    fn a_non_loopback_listen_without_tls_fails_the_config() {
        let error = load("listen = \"0.0.0.0:22400\"").unwrap_err();
        assert!(
            matches!(&error, ConfigError::Invalid { key, .. } if *key == "listen"),
            "{error}"
        );
        load("listen = \"0.0.0.0:22400\"\n[admin.tls]\ndir = \"/admin-tls\"").unwrap();
        load("listen = \"[::1]:22400\"").unwrap();
    }

    #[test]
    fn the_language_is_en_us_by_default_and_reads_any_client_language_tag() {
        let japanese = load("language = \"ja_jp\"").unwrap();

        assert_eq!(load("").unwrap().locale(), Locale::EnUs);
        assert_eq!(japanese.locale(), Locale::JaJp);
        assert!(load("language = \"pt-BR\"").is_err());
    }

    #[test]
    fn tls_names_default_to_localhost_admin_and_the_second_admin() {
        let config = load("[admin.tls]\ndir = \"/admin-tls\"\n").unwrap();

        assert_eq!(config.tls.unwrap().names, ["localhost", "admin", "admin-2"]);
    }

    #[test]
    fn the_token_never_shows_in_debug_output() {
        let token = TokenConfig {
            name: "ops".to_owned(),
            token: Some("secret-secret".to_owned()),
            token_env: None,
            permissions: PermissionSet::all(),
        };
        assert!(!format!("{token:?}").contains("secret-secret"));
    }
}
