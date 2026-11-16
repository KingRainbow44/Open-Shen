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
    let directives = directives(std::env::var(EnvFilter::DEFAULT_ENV), &config.level);
    let filter = EnvFilter::try_new(&directives)
        .map_err(|error| LoggingError::Filter(directives, error.to_string()))?;
    let registry = tracing_subscriber::registry().with(filter);
    let installed = match config.format {
        LogFormat::Pretty => registry
            .with(fmt::layer().with_ansi(io::stdout().is_terminal()))
            .try_init(),
        LogFormat::Json => registry
            .with(fmt::layer().json().with_span_list(true))
            .try_init(),
    };
    installed.map_err(|_| LoggingError::AlreadySet)
}

/// Empty counts as unset, or Compose's `${RUST_LOG:-}` would switch every line off.
fn directives(rust_log: Result<String, VarError>, level: &str) -> String {
    match rust_log {
        Ok(directives) if !directives.is_empty() => directives,
        _ => level.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_rust_log_falls_back_to_the_configured_level() {
        assert_eq!(directives(Ok(String::new()), "info"), "info");
        assert_eq!(directives(Err(VarError::NotPresent), "info"), "info");
        assert_eq!(directives(Ok("debug".into()), "info"), "debug");
    }
}
