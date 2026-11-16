//! Config, logging and shutdown plumbing every server process shares.

mod args;
mod common;
mod doc;
mod entry;
mod env;
mod metrics;

pub use args::{ArgsError, RunMode, ServerArgs, parse_args};
pub use common::{CryptoConfig, LogFormat, LoggingConfig};
pub use doc::{ConfigDoc, ConfigError, ConfigSource};
pub use entry::Exit;
pub use env::{ENV_PREFIX, EnvError};
pub use metrics::MetricsConfig;
