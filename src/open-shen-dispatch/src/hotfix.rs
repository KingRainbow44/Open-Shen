use crate::config::{HotfixConfig, ResVersionConfigToml};

/// Revisions read from the client's persistent revision files, per exact version text.
pub struct BuiltinRevisions {
    pub version: &'static str,
    pub res: u32,
    pub silence: u32,
    pub data: u32,
}

pub const BUILTIN_REVISIONS: &[BuiltinRevisions] = &[BuiltinRevisions {
    version: "OSRELWin7.2.0",
    res: 49411577,
    silence: 49291486,
    data: 49419538,
}];

/// A config entry with the same `version` replaces the built-in one whole.
pub fn hotfix_for(version: &str, config: &[HotfixConfig]) -> Option<HotfixConfig> {
    if let Some(entry) = config.iter().find(|entry| entry.version == version) {
        return Some(entry.clone());
    }
    let builtin = BUILTIN_REVISIONS
        .iter()
        .find(|builtin| builtin.version == version)?;
    Some(HotfixConfig {
        version: version.to_owned(),
        client_data_version: builtin.data,
        client_silence_data_version: builtin.silence,
        res_version_config: Some(ResVersionConfigToml {
            version: builtin.res,
            ..ResVersionConfigToml::default()
        }),
        ..HotfixConfig::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_7_2_build_has_built_in_revisions_in_their_region_info_fields() {
        let hotfix = hotfix_for("OSRELWin7.2.0", &[]).unwrap();
        assert_eq!(hotfix.version, "OSRELWin7.2.0");
        assert_eq!(hotfix.res_version_config.unwrap().version, 49411577);
        assert_eq!(hotfix.client_silence_data_version, 49291486);
        assert_eq!(hotfix.client_data_version, 49419538);
        assert!(hotfix.resource_url.is_empty() && hotfix.client_data_md5.is_empty());
        assert!(hotfix.next_res_version_config.is_none());
    }

    #[test]
    fn a_version_without_an_entry_or_built_in_revisions_has_no_hotfix() {
        assert!(hotfix_for("OSRELWin7.1.0", &[]).is_none());
        assert!(hotfix_for("OSRELWin7.2.1", &[]).is_none());
    }

    #[test]
    fn a_config_entry_replaces_the_built_in_revisions_whole() {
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
