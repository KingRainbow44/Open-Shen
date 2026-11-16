//! Config, logging and shutdown plumbing every server process shares.

mod args;
mod common;
mod doc;
mod entry;
mod env;
#[cfg(feature = "http")]
mod http;
mod logging;
mod metrics;
mod shutdown;

pub use args::{ArgsError, RunMode, ServerArgs, parse_args};
pub use common::{CommonConfig, CryptoConfig, LogFormat, LoggingConfig, ServerSection};
pub use doc::{ConfigDoc, ConfigError, ConfigSource};
pub use entry::{Exit, main};
pub use env::{ENV_PREFIX, EnvError};
#[cfg(feature = "http")]
pub use http::{HttpServeError, HttpService, serve_http};
pub use logging::{LoggingError, init_logging};
pub use metrics::{MetricsConfig, MetricsError, install_metrics};
pub use shutdown::ShutdownSignal;
