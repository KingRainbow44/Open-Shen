//! Config, logging and shutdown plumbing every server process shares.

mod args;
mod config;
mod entry;
mod health;
#[cfg(feature = "http")]
mod http;
mod logging;
mod metrics;
mod shutdown;

pub use args::{ArgsError, RunMode, ServerArgs, parse_args};
pub use config::doc::{ConfigDoc, ConfigError, ConfigSource};
pub use config::env::{ENV_PREFIX, EnvError};
pub use config::plugins::{MountConfig, PluginConfig, PluginsConfig, SandboxConfig};
pub use config::{CommonConfig, CryptoConfig, LogFormat, LoggingConfig, ServerSection};
pub use entry::{Exit, Prepare, block_on_and_stop, log_config, main, main_with};
pub use health::ping;
#[cfg(feature = "http")]
pub use http::client_ip::{HttpConfig, ProxyRange, ProxyRangeError};
#[cfg(feature = "http")]
pub use http::limiter::{AddressLimiter, per_host};
#[cfg(feature = "http")]
pub use http::{HttpServeError, HttpService, serve_http};
pub use logging::{
    LinePrinter, LogGuard, LoggingError, PrinterGuard, ansi_output, init_logging, print_logs_with,
};
pub use metrics::{MetricsConfig, MetricsError, install_metrics};
pub use shutdown::{ShutdownSignal, request_shutdown, shutdown_when_exits};
