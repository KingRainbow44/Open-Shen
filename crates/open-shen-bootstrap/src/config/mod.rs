pub(crate) mod doc;
pub(crate) mod env;
pub(crate) mod plugins;

use std::num::NonZeroU32;
use std::path::PathBuf;

use open_shen_transport::{BrokerConfig, Identity, Region, Scope, ServerId, ServiceKind};
use serde::{Deserialize, Deserializer};

use crate::{ConfigDoc, ConfigError, MetricsConfig, PluginsConfig};

/// `[server]`: this process.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerSection {
    /// Required for regional kinds, ignored by sdk and dispatch. `global` is refused.
    #[serde(default, deserialize_with = "region")]
    pub region: Option<Region>,
    /// Unique per scope and kind.
    #[serde(default = "defaults::server_id")]
    pub id: NonZeroU32,
    /// Read only by the all-in-one, as each shutdown stage's budget. A lone server ignores it.
    #[serde(default = "defaults::shutdown_timeout_ms")]
    pub shutdown_timeout_ms: u64,
}

/// The sections every server reads: `[server]`, `[logging]`, `[metrics]`, `[broker]` and
/// `[plugins]`.
#[derive(Clone, Debug)]
pub struct CommonConfig {
    pub server: ServerSection,
    pub logging: LoggingConfig,
    pub metrics: MetricsConfig,
    pub broker: BrokerConfig,
    pub plugins: PluginsConfig,
}

impl CommonConfig {
    /// Every section but `[broker]` may be absent.
    pub fn from_doc(doc: &ConfigDoc) -> Result<Self, ConfigError> {
        Ok(Self {
            server: doc.section_or_default("server")?,
            logging: doc.section_or_default("logging")?,
            metrics: doc.section_or_default("metrics")?,
            broker: doc.section("broker")?,
            plugins: doc.section_or_default("plugins")?,
        })
    }

    /// Global kinds get `Scope::Global`.
    ///
    /// Regional kinds need `server.region`.
    pub fn identity(&self, kind: ServiceKind) -> Result<Identity, ConfigError> {
        let scope = match (&self.server.region, kind.is_global()) {
            (_, true) => Scope::Global,
            (Some(region), false) => Scope::Region(region.clone()),
            (None, false) => {
                return Err(ConfigError::Invalid {
                    path: "server".into(),
                    key: "region",
                    detail: format!("required for {}", kind.label()),
                });
            }
        };
        let id = ServerId::new(self.server.id.get()).expect("`NonZeroU32` is never 0");

        Ok(Identity::new(scope, kind, id).expect("the scope was picked for the kind"))
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoggingConfig {
    /// `tracing` `EnvFilter` directives. A non-empty `RUST_LOG` wins.
    #[serde(default = "defaults::level")]
    pub level: String,
    #[serde(default)]
    pub format: LogFormat,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LogFormat {
    /// One line per event.
    #[default]
    Text,
    /// Several lines per event, fields and source location on their own lines.
    Pretty,
    Json,
}

/// `[crypto]`, not part of the common sections: only sdk, dispatch and gate read it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CryptoConfig {
    /// Relative to the working directory. The default is the committed community key set.
    #[serde(default = "defaults::keys_dir")]
    pub keys_dir: PathBuf,
}

fn region<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Region>, D::Error> {
    let Some(name) = Option::<String>::deserialize(deserializer)? else {
        return Ok(None);
    };
    Region::new(&name)
        .map(Some)
        .map_err(|error| serde::de::Error::custom(format!("region `{name}`: {error}")))
}

mod defaults {
    use std::num::NonZeroU32;
    use std::path::PathBuf;

    pub(super) fn server_id() -> NonZeroU32 {
        NonZeroU32::MIN
    }

    pub(super) fn shutdown_timeout_ms() -> u64 {
        90_000
    }

    pub(super) fn level() -> String {
        "info".into()
    }

    pub(super) fn keys_dir() -> PathBuf {
        "resources/keys".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ConfigDoc;

    const BROKER: &str = "[broker]\nkind = \"in_process\"\n";

    fn common(text: &str) -> Result<CommonConfig, ConfigError> {
        let doc = ConfigDoc::from_parts(&format!("{BROKER}{text}"), Vec::new()).unwrap();
        CommonConfig::from_doc(&doc)
    }

    #[test]
    fn absent_common_sections_take_their_defaults() {
        let config = common("").unwrap();
        assert_eq!(config.server.region, None);
        assert_eq!(config.server.id.get(), 1);
        assert_eq!(config.server.shutdown_timeout_ms, 90_000);
        assert_eq!(config.logging.level, "info");
        assert!(config.metrics.enabled);
    }

    #[test]
    fn a_missing_broker_section_is_a_config_error() {
        let doc = ConfigDoc::from_parts("[server]\nregion = \"dev\"\n", Vec::new()).unwrap();
        let error = CommonConfig::from_doc(&doc).unwrap_err();
        assert!(
            matches!(&error, ConfigError::MissingSection(path) if path == "broker"),
            "{error}"
        );
    }

    #[test]
    fn a_regional_kind_without_a_region_is_a_config_error() {
        let config = common("").unwrap();
        let error = config.identity(ServiceKind::Game).unwrap_err();
        assert!(
            matches!(&error, ConfigError::Invalid { path, key: "region", .. } if path == "server"),
            "{error}"
        );

        let config = common("[server]\nregion = \"dev\"\nid = 3\n").unwrap();
        let game = config.identity(ServiceKind::Game).unwrap();
        let dev = Scope::Region(Region::new("dev").unwrap());
        assert_eq!(
            (game.scope, game.kind, game.id.get()),
            (dev, ServiceKind::Game, 3)
        );
    }

    #[test]
    fn a_global_kind_gets_the_global_scope_whatever_the_region() {
        for text in ["", "[server]\nregion = \"dev\"\n"] {
            let config = common(text).unwrap();
            for kind in [ServiceKind::Sdk, ServiceKind::Dispatch] {
                assert_eq!(
                    config.identity(kind).unwrap().scope,
                    Scope::Global,
                    "{text}"
                );
            }
        }
    }

    #[test]
    fn server_id_zero_is_rejected() {
        let error = common("[server]\nid = 0\n").unwrap_err();
        assert!(
            matches!(&error, ConfigError::Section { path, .. } if path == "server"),
            "{error}"
        );
    }

    #[test]
    fn a_server_region_named_global_is_rejected() {
        let error = common("[server]\nregion = \"global\"\n").unwrap_err();
        assert!(
            matches!(&error, ConfigError::Section { path, .. } if path == "server"),
            "{error}"
        );
        assert!(error.to_string().contains("region `global`"), "{error}");
    }

    fn logging(text: &str) -> LoggingConfig {
        let doc = ConfigDoc::from_parts(text, Vec::new()).unwrap();
        doc.section_or_default("logging").unwrap()
    }

    #[test]
    fn logging_defaults_to_one_line_text_and_pretty_is_its_own_format() {
        assert_eq!(logging("").format, LogFormat::Text);
        assert_eq!(
            logging("[logging]\nformat = \"pretty\"\n").format,
            LogFormat::Pretty
        );
        assert_eq!(
            logging("[logging]\nformat = \"text\"\n").format,
            LogFormat::Text
        );
    }
}
