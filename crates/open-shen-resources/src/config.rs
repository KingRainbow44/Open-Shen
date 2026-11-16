use std::path::PathBuf;

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
pub struct ResourcesConfig {
    /// A version folder of the pack repository holding `pack.toml`, or a `.zip` of one.
    pub path: PathBuf,
}
