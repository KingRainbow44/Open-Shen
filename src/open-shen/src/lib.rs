//! The published facade: the logic crates behind Cargo features, and the all-in-one binary.
// Plugin instances hold their plugin, so `Send` checks on server futures pass 128 deep.
#![recursion_limit = "256"]

pub use open_shen_bootstrap as bootstrap;
pub use open_shen_crypto as crypto;
pub use open_shen_data as data;
pub use open_shen_ecs as ecs;
pub use open_shen_proto as proto;
pub use open_shen_protobuf as protobuf;
pub use open_shen_resources as resources;
pub use open_shen_transport as transport;
pub use open_shen_types as types;

#[cfg(feature = "game")]
pub mod game {
    pub use open_shen_game::{
        BuildError, GameBuilder, GameConfig, GameError, GameSections, GameServer, load_config,
        stock_plugins,
    };
}

pub mod feature {
    #[cfg(feature = "feature-achievement")]
    pub use open_shen_feature_achievement as achievement;
    #[cfg(feature = "feature-activity")]
    pub use open_shen_feature_activity as activity;
    #[cfg(feature = "feature-craft")]
    pub use open_shen_feature_craft as craft;
    #[cfg(feature = "feature-exploration")]
    pub use open_shen_feature_exploration as exploration;
    #[cfg(feature = "feature-gacha")]
    pub use open_shen_feature_gacha as gacha;
    #[cfg(feature = "feature-gcg")]
    pub use open_shen_feature_gcg as gcg;
    #[cfg(feature = "feature-mail")]
    pub use open_shen_feature_mail as mail;
    #[cfg(feature = "feature-reunion")]
    pub use open_shen_feature_reunion as reunion;
    #[cfg(feature = "feature-role-combat")]
    pub use open_shen_feature_role_combat as role_combat;
    #[cfg(feature = "feature-shop")]
    pub use open_shen_feature_shop as shop;
    #[cfg(feature = "feature-social")]
    pub use open_shen_feature_social as social;
    #[cfg(feature = "feature-tower")]
    pub use open_shen_feature_tower as tower;
    #[cfg(feature = "feature-ugc")]
    pub use open_shen_feature_ugc as ugc;
    #[cfg(feature = "feature-widget")]
    pub use open_shen_feature_widget as widget;
}

pub mod world {
    #[cfg(feature = "world-play")]
    pub use open_shen_world_play as play;
}

pub mod servers {
    #[cfg(feature = "admin")]
    pub use open_shen_admin as admin;
    #[cfg(feature = "dbgate")]
    pub use open_shen_dbgate as dbgate;
    #[cfg(feature = "dispatch")]
    pub use open_shen_dispatch as dispatch;
    #[cfg(feature = "gate")]
    pub use open_shen_gate as gate;
    #[cfg(feature = "multi")]
    pub use open_shen_multi as multi;
    #[cfg(feature = "node")]
    pub use open_shen_node as node;
    #[cfg(feature = "sdk")]
    pub use open_shen_sdk as sdk;
}

#[cfg(feature = "all-servers")]
pub mod all_in_one;

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use open_shen_ecs::prelude::PLUGIN_API;
    use open_shen_transport::ServiceKind;
    use toml::Table;

    const FACADE_MANIFEST: &str = include_str!("../Cargo.toml");
    const GAME_MANIFEST: &str = include_str!("../../open-shen-game/Cargo.toml");
    const LOGIC_PREFIXES: [&str; 3] = ["world-", "player-", "feature-"];
    const SCRIPT_CRATE_PREFIX: &str = "open-shen-script-";

    fn features(manifest: &str) -> Table {
        let manifest: Table = toml::from_str(manifest).unwrap();
        match manifest.get("features") {
            Some(toml::Value::Table(features)) => features.clone(),
            _ => Table::new(),
        }
    }

    fn logic_features(manifest: &str) -> BTreeSet<String> {
        let names = features(manifest).into_iter().map(|(name, _)| name);
        names
            .filter(|name| LOGIC_PREFIXES.iter().any(|p| name.starts_with(p)))
            .collect()
    }

    fn listed(features: &Table, feature: &str) -> Vec<String> {
        let Some(toml::Value::Array(items)) = features.get(feature) else {
            return Vec::new();
        };
        items
            .iter()
            .filter_map(|item| item.as_str())
            .map(String::from)
            .collect()
    }

    #[test]
    fn every_server_library_is_a_feature_in_all_servers() {
        let servers = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let features = features(FACADE_MANIFEST);
        let all_servers = listed(&features, "all-servers");
        let mut found = 0;
        for kind in ServiceKind::ALL {
            let name = format!("open-shen-{}", kind.label());
            if !servers.join(&name).join("src/lib.rs").exists() {
                continue;
            }

            found += 1;
            let feature = kind.label();
            assert!(
                listed(&features, feature).contains(&format!("dep:{name}")),
                "{feature}"
            );
            assert!(
                all_servers.iter().any(|listed| listed == feature),
                "all-servers: {feature}"
            );
        }

        assert!(found > 0, "no server library found beside the facade");
    }

    #[test]
    fn facade_features_match_the_game_crate_features() {
        assert_eq!(
            logic_features(FACADE_MANIFEST),
            logic_features(GAME_MANIFEST)
        );
    }

    #[test]
    fn every_script_binding_crate_has_a_feature_needing_world_group_and_its_provider() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates");
        let features = features(FACADE_MANIFEST);
        let all_scripts = listed(&features, "all-scripts");
        for entry in std::fs::read_dir(crates).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            let Some(provider) = name.strip_prefix(SCRIPT_CRATE_PREFIX) else {
                continue;
            };

            let feature = format!("script-{provider}");
            let needs = listed(&features, &feature);
            for wanted in ["world-group", provider, &format!("dep:{name}")] {
                assert!(
                    needs.iter().any(|need| need == wanted),
                    "{feature}: {wanted}"
                );
            }

            assert!(all_scripts.contains(&feature), "all-scripts: {feature}");
        }
    }

    #[test]
    fn changelog_names_the_current_plugin_api() {
        let changelog = include_str!("../CHANGELOG.md");
        let current = format!("(plugin API {})", PLUGIN_API);
        assert!(
            changelog.contains(&current),
            "CHANGELOG.md has no {current} line"
        );
    }
}
