//! Config, logging and shutdown plumbing every server process shares.

mod doc;
mod env;

pub use doc::{ConfigDoc, ConfigError, ConfigSource};
pub use env::{ENV_PREFIX, EnvError};
