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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ConfigDoc;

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
