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

/// Logs to stdout only; `RUST_LOG`, when set, replaces `level` entirely.
pub fn init_logging(config: &LoggingConfig) -> Result<(), LoggingError> {
    let directives = std::env::var(EnvFilter::DEFAULT_ENV).unwrap_or_else(|_| config.level.clone());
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
