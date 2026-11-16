use std::path::PathBuf;

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoggingConfig {
    /// `tracing` `EnvFilter` directives; a non-empty `RUST_LOG` wins.
    #[serde(default = "defaults::level")]
    pub level: String,
    #[serde(default)]
    pub format: LogFormat,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LogFormat {
    #[default]
    Pretty,
    Json,
}

/// `[crypto]`, not part of the common sections: only sdk, dispatch and gate read it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CryptoConfig {
    /// Relative to the working directory; the default is the committed community key set.
    #[serde(default = "defaults::keys_dir")]
    pub keys_dir: PathBuf,
}

mod defaults {
    use std::path::PathBuf;

    pub(super) fn level() -> String {
        "info".into()
    }

    pub(super) fn keys_dir() -> PathBuf {
        "resources/keys".into()
    }
}
