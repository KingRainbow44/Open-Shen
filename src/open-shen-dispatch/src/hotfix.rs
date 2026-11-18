use crate::config::HotfixConfig;

/// The exact version's entry or none; revisions without URLs stop the 7.2 client on `-9000`.
pub fn hotfix_for(version: &str, config: &[HotfixConfig]) -> Option<HotfixConfig> {
    config
        .iter()
        .find(|entry| entry.version == version)
        .cloned()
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
