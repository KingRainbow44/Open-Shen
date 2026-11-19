use std::env::VarError;
use std::io::{self, IsTerminal};

use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, fmt};

use crate::{LogFormat, LoggingConfig};

#[derive(Debug, thiserror::Error)]
pub enum LoggingError {
    #[error("filter `{0}`: {1}")]
    Filter(String, String),
    #[error("a global subscriber is already set")]
    AlreadySet,
}

/// Logs to stdout only; a non-empty `RUST_LOG` replaces `level` entirely.
pub fn init_logging(config: &LoggingConfig) -> Result<(), LoggingError> {
    let chosen = directives(std::env::var(EnvFilter::DEFAULT_ENV), &config.level)?;
    // async-nats logs every event at info, one line per dropped message; later directives win.
    let directives = format!("async_nats=warn,{chosen}");
    let filter = EnvFilter::try_new(&directives)
        .map_err(|error| LoggingError::Filter(directives, error.to_string()))?;
    let registry = tracing_subscriber::registry().with(filter);
    let installed = match config.format {
        LogFormat::Text => registry
            .with(fmt::layer().with_ansi(io::stdout().is_terminal()))
            .try_init(),
        LogFormat::Pretty => registry
            .with(fmt::layer().pretty().with_ansi(io::stdout().is_terminal()))
            .try_init(),
        LogFormat::Json => registry
            .with(fmt::layer().json().with_span_list(true))
            .try_init(),
    };
    installed.map_err(|_| LoggingError::AlreadySet)
}

/// Empty counts as unset, or Compose's `${RUST_LOG:-}` would switch every line off.
fn directives(rust_log: Result<String, VarError>, level: &str) -> Result<String, LoggingError> {
    match rust_log {
        Ok(directives) if !directives.is_empty() => Ok(directives),
        Ok(_) | Err(VarError::NotPresent) => Ok(level.to_owned()),
        Err(VarError::NotUnicode(raw)) => Err(LoggingError::Filter(
            raw.to_string_lossy().into_owned(),
            "not valid Unicode".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_rust_log_falls_back_to_the_configured_level() {
        assert_eq!(directives(Ok(String::new()), "info").unwrap(), "info");
        assert_eq!(
            directives(Err(VarError::NotPresent), "info").unwrap(),
            "info"
        );
        assert_eq!(directives(Ok("debug".into()), "info").unwrap(), "debug");
    }

    #[cfg(unix)]
    #[test]
    fn a_rust_log_that_is_not_unicode_is_a_filter_error() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let raw = OsString::from_vec(vec![b'i', b'n', 0xff]);
        let error = directives(Err(VarError::NotUnicode(raw)), "info").unwrap_err();
        assert!(matches!(error, LoggingError::Filter(..)), "{error}");
    }
}
