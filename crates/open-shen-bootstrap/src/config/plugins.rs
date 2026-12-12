use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::path::PathBuf;

use open_shen_types::PermissionSet;
use serde::Deserialize;

/// `[plugins]`: the server plugins this process loads, and the operator's table for each.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PluginsConfig {
    /// Holds one folder per plugin, each with `plugin.toml` and `plugin.wasm`.
    pub dir: PathBuf,
    /// Nothing loads unless listed here.
    pub enabled: Vec<String>,
    /// Not inside `dir`, which a shared volume may mount read-only.
    pub cache_dir: PathBuf,
    /// `[plugins.<id>]`, by plugin id.
    #[serde(flatten)]
    pub plugins: BTreeMap<String, PluginConfig>,
}

impl Default for PluginsConfig {
    fn default() -> Self {
        Self {
            dir: "plugins".into(),
            enabled: Vec::new(),
            cache_dir: ".cache".into(),
            plugins: BTreeMap::new(),
        }
    }
}

/// `[plugins.<id>]`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct PluginConfig {
    /// Intersected with the manifest's `requires` and `optional`.
    pub grants: PermissionSet,
    /// Higher runs first, ties going by plugin id.
    pub priority: i32,
    /// The hex digest `plugin.wasm` must match, or it refuses to load.
    pub sha256: Option<String>,
    /// Overrides the linear memory cap of every instance of the plugin.
    pub memory_mib: Option<u32>,
    /// Overrides the call deadline of every instance of the plugin.
    pub deadline_ms: Option<NonZeroU32>,
    /// The gate's workers for the plugin; unset is the available parallelism.
    pub workers: Option<NonZeroU32>,
    /// Should hot reload carry instance state over through `on-snapshot`?
    pub snapshot: bool,
    /// Handed to the plugin's `init` as text.
    pub config: String,
    pub sandbox: SandboxConfig,
}

impl Default for PluginConfig {
    fn default() -> Self {
        Self {
            grants: PermissionSet::empty(),
            priority: 0,
            sha256: None,
            memory_mib: None,
            deadline_ms: None,
            workers: None,
            snapshot: true,
            config: String::new(),
            sandbox: SandboxConfig::default(),
        }
    }
}

/// `[plugins.<id>.sandbox]`: access only the operator gives, never `grants = "*"`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct SandboxConfig {
    pub filesystem: Vec<MountConfig>,
    /// `host:port` entries, or `*` for any address.
    pub network: Vec<String>,
    /// Passed through from the server's own environment.
    pub env: Vec<String>,
}

impl SandboxConfig {
    pub fn is_empty(&self) -> bool {
        self.filesystem.is_empty() && self.network.is_empty() && self.env.is_empty()
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MountConfig {
    /// Relative to the working directory.
    pub path: PathBuf,
    /// Where the plugin sees it, e.g. `/data`.
    pub mount: String,
    #[serde(default)]
    pub write: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ConfigDoc, ConfigError};

    fn plugins(text: &str, env: &[(&str, &str)]) -> Result<PluginsConfig, ConfigError> {
        let env = env
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()));
        let doc = ConfigDoc::from_parts(text, env)?;
        doc.section_or_default("plugins")
    }

    #[test]
    fn an_absent_plugins_section_loads_nothing() {
        let config = plugins("", &[]).unwrap();
        assert_eq!(config.dir, PathBuf::from("plugins"));
        assert_eq!(config.cache_dir, PathBuf::from(".cache"));
        assert!(config.enabled.is_empty());
        assert!(config.plugins.is_empty());
    }

    #[test]
    fn a_plugin_table_reads_its_grants_sandbox_and_config() {
        let text = r#"
            [plugins]
            enabled = ["login_guard"]

            [plugins.login_guard]
            grants = "event.game.player.*,storage.kv"
            priority = 10
            memory_mib = 16
            deadline_ms = 5
            config = "max_logins_per_minute = 5"

            [plugins.login_guard.sandbox]
            filesystem = [{ path = "data/login_guard", mount = "/data", write = true }]
            network = ["api.example.com:443"]
            env = ["LOGIN_GUARD_API_KEY"]
        "#;
        let config = plugins(text, &[]).unwrap();
        assert_eq!(config.enabled, ["login_guard"]);

        let guard = &config.plugins["login_guard"];
        assert_eq!(
            guard.grants.to_db_string(),
            "event.game.player.*,storage.kv"
        );
        assert_eq!(
            (
                guard.priority,
                guard.memory_mib,
                guard.deadline_ms,
                guard.snapshot
            ),
            (10, Some(16), NonZeroU32::new(5), true)
        );
        assert_eq!(guard.config, "max_logins_per_minute = 5");
        assert_eq!(
            guard.sandbox.filesystem,
            [MountConfig {
                path: "data/login_guard".into(),
                mount: "/data".into(),
                write: true
            }]
        );
        assert_eq!(guard.sandbox.network, ["api.example.com:443"]);
        assert_eq!(guard.sandbox.env, ["LOGIN_GUARD_API_KEY"]);
    }

    #[test]
    fn the_env_overlay_reaches_a_plugin_table() {
        let env = [
            ("OPEN_SHEN__PLUGINS__ENABLED", r#"["greeter"]"#),
            ("OPEN_SHEN__PLUGINS__GREETER__GRANTS", "event.game.*"),
            ("OPEN_SHEN__PLUGINS__GREETER__PRIORITY", "3"),
        ];
        let config = plugins("", &env).unwrap();
        assert_eq!(config.enabled, ["greeter"]);
        assert_eq!(
            config.plugins["greeter"].grants.to_db_string(),
            "event.game.*"
        );
        assert_eq!(config.plugins["greeter"].priority, 3);
    }

    #[test]
    fn a_plugin_reads_its_gate_workers_and_refuses_none() {
        let config = plugins("[plugins.guard]\nworkers = 3\n", &[]).unwrap();
        assert_eq!(config.plugins["guard"].workers, NonZeroU32::new(3));
        assert_eq!(config.plugins["guard"].memory_mib, None);

        assert!(plugins("[plugins.guard]\nworkers = 0\n", &[]).is_err());
    }

    #[test]
    fn a_zero_deadline_is_refused() {
        assert!(plugins("[plugins.guard]\ndeadline_ms = 0\n", &[]).is_err());
    }

    #[test]
    fn an_unknown_key_in_a_plugin_table_is_rejected() {
        let error = plugins("[plugins.greeter]\ngrant = \"*\"\n", &[]).unwrap_err();
        assert!(
            matches!(&error, ConfigError::Section { path, .. } if path == "plugins"),
            "{error}"
        );
    }
}
