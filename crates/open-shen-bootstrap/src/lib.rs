//! Config, logging and shutdown plumbing every server process shares.

mod args;
#[cfg(feature = "http")]
mod client_ip;
mod common;
mod doc;
mod entry;
mod env;
mod health;
#[cfg(feature = "http")]
mod http;
#[cfg(feature = "http")]
mod limiter;
mod logging;
mod metrics;
mod shutdown;

pub use args::{ArgsError, RunMode, ServerArgs, parse_args};
#[cfg(feature = "http")]
pub use client_ip::{HttpConfig, ProxyRange, ProxyRangeError};
pub use common::{CommonConfig, CryptoConfig, LogFormat, LoggingConfig, ServerSection};
pub use doc::{ConfigDoc, ConfigError, ConfigSource};
pub use entry::{Exit, block_on_and_stop, log_config, main};
pub use env::{ENV_PREFIX, EnvError};
pub use health::ping;
#[cfg(feature = "http")]
pub use http::{HttpServeError, HttpService, serve_http};
#[cfg(feature = "http")]
pub use limiter::{AddressLimiter, per_host};
pub use logging::{LogGuard, LoggingError, init_logging};
pub use metrics::{MetricsConfig, MetricsError, install_metrics};
pub use shutdown::ShutdownSignal;
