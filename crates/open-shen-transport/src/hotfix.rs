use std::collections::HashSet;

use serde::Deserialize;

/// The resource and version fields of `RegionInfo` and `PlayerLoginRsp` for one client version.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HotfixConfig {
    pub version: String,
    #[serde(default)]
    pub area_type: String,
    #[serde(default)]
    pub game_biz: String,
    #[serde(default)]
    pub resource_url: String,
    #[serde(default)]
    pub resource_url_bak: String,
    #[serde(default)]
    pub next_resource_url: String,
    #[serde(default)]
    pub data_url: String,
    #[serde(default)]
    pub data_url_bak: String,
    #[serde(default)]
    pub client_data_version: u32,
    #[serde(default)]
    pub client_silence_data_version: u32,
    #[serde(default)]
    pub client_data_md5: String,
    #[serde(default)]
    pub client_silence_data_md5: String,
    #[serde(default)]
    pub client_version_suffix: String,
    #[serde(default)]
    pub client_silence_version_suffix: String,
    pub res_version_config: Option<ResVersionConfigToml>,
    pub next_res_version_config: Option<ResVersionConfigToml>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ResVersionConfigToml {
    pub version: u32,
    pub md5: String,
    pub release_total_size: String,
    pub version_suffix: String,
    pub branch: String,
    pub relogin: bool,
}

/// The exact version's entry or none.
///
/// Revisions without URLs stop the 7.2 client on `-9000`.
pub fn hotfix_for(version: &str, config: &[HotfixConfig]) -> Option<HotfixConfig> {
    config
        .iter()
        .find(|entry| entry.version == version)
        .cloned()
}

/// Dispatch's rule, without its parse: a game deployed alone loads entries dispatch never checked.
pub fn check_hotfix(config: &[HotfixConfig]) -> Result<(), String> {
    let mut versions = HashSet::new();
    for entry in config {
        if entry.version.is_empty() {
            return Err("an entry has an empty `version`".into());
        }
        if !versions.insert(&entry.version) {
            return Err(format!("`{}` is listed twice", entry.version));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_without_an_entry_has_no_hotfix() {
        assert!(hotfix_for("OSRELWin7.2.0", &[]).is_none());
        assert!(hotfix_for("OSRELWin7.1.0", &[]).is_none());
    }

    #[test]
    fn a_config_entry_is_taken_whole_for_its_exact_version() {
        let entry = HotfixConfig {
            version: "OSRELWin7.2.0".into(),
            data_url: "https://cdn.example.org/data".into(),
            ..HotfixConfig::default()
        };

        let other = HotfixConfig {
            version: "OSRELWin7.1.0".into(),
            client_data_version: 7,
            ..HotfixConfig::default()
        };

        let hotfix = hotfix_for("OSRELWin7.2.0", &[other.clone(), entry]).unwrap();
        assert_eq!(hotfix.data_url, "https://cdn.example.org/data");
        assert_eq!(hotfix.client_data_version, 0);
        assert!(hotfix.res_version_config.is_none());
        let configured = hotfix_for("OSRELWin7.1.0", &[other]).unwrap();
        assert_eq!(configured.client_data_version, 7);
    }
}
