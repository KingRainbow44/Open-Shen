use open_shen_proto::game::{PlayerLoginRsp, ResVersionConfig};
use open_shen_transport::{HotfixConfig, ResVersionConfigToml};
use open_shen_types::Retcode;

/// Official `fillLoginRsp` runs only on success, so a refused login carries no version fields.
pub(super) fn with_versions(rsp: PlayerLoginRsp, hotfix: Option<&HotfixConfig>) -> PlayerLoginRsp {
    let Some(hotfix) = hotfix.filter(|_| rsp.retcode == Retcode::SUCC.0) else {
        return rsp;
    };
    let next_resource_url = match &hotfix.next_res_version_config {
        Some(next) if !next.branch.is_empty() => {
            let base = &hotfix.resource_url;
            let slash = if base.is_empty() || base.ends_with('/') {
                ""
            } else {
                "/"
            };
            format!("{base}{slash}{}", next.branch)
        }
        _ => String::new(),
    };
    PlayerLoginRsp {
        game_biz: hotfix.game_biz.clone(),
        client_data_version: hotfix.client_data_version,
        client_silence_data_version: hotfix.client_silence_data_version,
        client_md5: hotfix.client_data_md5.clone(),
        client_silence_md5: hotfix.client_silence_data_md5.clone(),
        client_version_suffix: hotfix.client_version_suffix.clone(),
        client_silence_version_suffix: hotfix.client_silence_version_suffix.clone(),
        res_version_config: hotfix.res_version_config.as_ref().map(res_version_config),
        next_res_version_config: hotfix
            .next_res_version_config
            .as_ref()
            .map(res_version_config),
        next_resource_url,
        ..rsp
    }
}

fn res_version_config(toml: &ResVersionConfigToml) -> ResVersionConfig {
    ResVersionConfig {
        version: toml.version,
        md5: toml.md5.clone(),
        release_total_size: toml.release_total_size.clone(),
        version_suffix: toml.version_suffix.clone(),
        branch: toml.branch.clone(),
        relogin: toml.relogin,
        ..ResVersionConfig::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_data::DataVersion;

    use super::*;
    use crate::login::enter::login_rsp;

    fn entry() -> HotfixConfig {
        HotfixConfig {
            version: "OSRELWin7.2.0".into(),
            ..HotfixConfig::default()
        }
    }

    fn succeeded() -> PlayerLoginRsp {
        login_rsp(Retcode::SUCC.0, true, true, DataVersion(3))
    }

    #[test]
    fn a_hotfix_entry_fills_every_version_field_of_a_successful_login() {
        let full = HotfixConfig {
            game_biz: "hk4e_global".into(),
            client_data_version: 5,
            client_silence_data_version: 6,
            client_data_md5: "data md5".into(),
            client_silence_data_md5: "silence md5".into(),
            client_version_suffix: "abc".into(),
            client_silence_version_suffix: "def".into(),
            res_version_config: Some(ResVersionConfigToml {
                version: 7,
                md5: "res md5".into(),
                release_total_size: "0".into(),
                version_suffix: "ghi".into(),
                branch: "rel".into(),
                relogin: true,
            }),
            ..entry()
        };
        let rsp = with_versions(succeeded(), Some(&full));
        assert_eq!(rsp.game_biz, "hk4e_global");
        assert_eq!(
            (rsp.client_data_version, rsp.client_silence_data_version),
            (5, 6)
        );
        assert_eq!(
            (rsp.client_md5.as_str(), rsp.client_silence_md5.as_str()),
            ("data md5", "silence md5")
        );
        assert_eq!(rsp.client_version_suffix, "abc");
        assert_eq!(rsp.client_silence_version_suffix, "def");
        let res = rsp.res_version_config.unwrap();
        assert_eq!((res.version, res.relogin), (7, true));
        assert_eq!((res.md5.as_str(), res.branch.as_str()), ("res md5", "rel"));
        assert_eq!(
            (res.release_total_size.as_str(), res.version_suffix.as_str()),
            ("0", "ghi")
        );
        assert!(rsp.next_res_version_config.is_none());
    }

    #[test]
    fn the_response_fields_win_over_the_hotfix_fields() {
        let configured = HotfixConfig {
            client_data_version: 5,
            ..entry()
        };
        let rsp = with_versions(succeeded(), Some(&configured));
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert!(rsp.is_new_player && rsp.is_relogin);
        assert_eq!(rsp.player_data_version, 3);
        assert_eq!(rsp.client_data_version, 5);
    }

    #[test]
    fn a_refused_login_or_a_version_without_an_entry_gets_no_version_fields() {
        let configured = HotfixConfig {
            client_data_version: 5,
            game_biz: "hk4e_global".into(),
            ..entry()
        };
        let refused = login_rsp(Retcode::LOGIN_INIT_FAIL.0, false, false, DataVersion(0));
        assert_eq!(with_versions(refused.clone(), Some(&configured)), refused);
        assert_eq!(with_versions(succeeded(), None), succeeded());
    }

    #[test]
    fn next_resource_url_is_built_from_the_resource_url_and_the_next_branch() {
        let next = |branch: &str| {
            Some(ResVersionConfigToml {
                version: 8,
                branch: branch.into(),
                ..ResVersionConfigToml::default()
            })
        };
        let url = |resource_url: &str, next_res_version_config| {
            let hotfix = HotfixConfig {
                resource_url: resource_url.into(),
                next_resource_url: "https://operator.example.org/next".into(),
                next_res_version_config,
                ..entry()
            };
            with_versions(succeeded(), Some(&hotfix)).next_resource_url
        };
        assert_eq!(
            url("https://cdn/x", next("rel_7.3")),
            "https://cdn/x/rel_7.3"
        );
        assert_eq!(
            url("https://cdn/x/", next("rel_7.3")),
            "https://cdn/x/rel_7.3"
        );
        assert_eq!(url("", next("rel_7.3")), "rel_7.3");
        assert_eq!(url("https://cdn/x", next("")), "");
        assert_eq!(url("https://cdn/x", None), "");
    }
}
