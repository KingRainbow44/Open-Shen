use std::env::VarError;
use std::io::{self, IsTerminal};

use tracing_subscriber::filter::LevelFilter;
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
    let directives = cap_async_nats(chosen);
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

/// Cap async-nats (info per dropped message) at warn but never louder; later directives win.
fn cap_async_nats(chosen: String) -> String {
    let hint = EnvFilter::try_new(&chosen)
        .ok()
        .and_then(|filter| filter.max_level_hint());
    if hint.is_some_and(|hint| hint <= LevelFilter::WARN) {
        return chosen;
    }

    format!("async_nats=warn,{chosen}")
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

    #[test]
    fn async_nats_is_capped_at_warn_but_never_raised() {
        for chosen in ["info", "debug,foo=error", "warn,async_nats=debug"] {
            assert_eq!(
                cap_async_nats(chosen.into()),
                format!("async_nats=warn,{chosen}")
            );
        }
        for chosen in ["warn", "error", "off", "error,foo=warn"] {
            assert_eq!(cap_async_nats(chosen.into()), chosen);
        }
    }
}
