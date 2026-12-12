//! The `overlay/` folders of the enabled plugins granted `data.overlay`, for the resource pack.

use std::cmp::Reverse;
use std::path::PathBuf;

use open_shen_bootstrap::PluginsConfig;
use open_shen_types::PermissionNode;
use tracing::warn;

use crate::capability::Capabilities;
use crate::host::discover;

/// Beside `plugin.wasm`, laid out like the pack's `Server/` folder.
pub const OVERLAY_DIR: &str = "overlay";
const DATA_OVERLAY: &str = "data.overlay";

/// Enabled plugins' overlay folders, highest priority first; one its grants refuse ships none.
pub fn overlays(config: &PluginsConfig) -> Vec<PathBuf> {
    if config.enabled.is_empty() {
        return Vec::new();
    }

    let node = PermissionNode::parse(DATA_OVERLAY).expect("a valid node");
    let found = discover(&config.dir);
    let mut layers = Vec::new();
    for (folder, manifest) in &found {
        let id = manifest.id.as_str();
        let held = found.iter().filter(|(_, other)| other.id == manifest.id);
        // Two folders holding one id refuse to load.
        if !config.enabled.iter().any(|enabled| enabled == id) || held.count() > 1 {
            continue;
        }

        let operator = config.plugins.get(id).cloned().unwrap_or_default();
        let granted = Capabilities::resolve(manifest, &operator.grants)
            .is_ok_and(|capabilities| capabilities.allows(&node));
        let dir = folder.join(OVERLAY_DIR);
        if granted && dir.is_dir() {
            warn!("plugin {id} adds resource rows under the pack's own");
            layers.push((operator.priority, manifest.id.clone(), dir));
        }
    }

    layers.sort_by_key(|(priority, id, _)| (Reverse(*priority), id.clone()));

    layers.into_iter().map(|(_, _, dir)| dir).collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::testing::TestPlugins;

    fn shipping(plugins: &mut TestPlugins, id: &str, nodes: &str, priority: i32) {
        let requires = if nodes.is_empty() {
            String::new()
        } else {
            format!("requires = [\"{nodes}\"]")
        };
        plugins.add(id, "noop", &requires, nodes);
        plugins.operator(id).priority = priority;
        fs::create_dir_all(plugins.config.dir.join(id).join(OVERLAY_DIR)).unwrap();
    }

    fn named(dirs: &[PathBuf]) -> Vec<String> {
        let parent = |dir: &PathBuf| dir.parent().unwrap().file_name().unwrap().to_owned();

        dirs.iter()
            .map(|dir| parent(dir).to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn granted_overlays_come_highest_priority_first() {
        let mut plugins = TestPlugins::new("overlay-order");
        shipping(&mut plugins, "low", DATA_OVERLAY, 1);
        shipping(&mut plugins, "high", DATA_OVERLAY, 9);
        shipping(&mut plugins, "tied", DATA_OVERLAY, 1);

        assert_eq!(named(&overlays(&plugins.config)), ["high", "low", "tied"]);
    }

    #[test]
    fn an_overlay_without_its_grant_or_not_enabled_is_left_out() {
        let mut plugins = TestPlugins::new("overlay-grant");
        shipping(&mut plugins, "granted", DATA_OVERLAY, 0);
        shipping(&mut plugins, "ungranted", "", 0);
        shipping(&mut plugins, "disabled", DATA_OVERLAY, 0);
        plugins.config.enabled.retain(|id| id != "disabled");

        assert_eq!(named(&overlays(&plugins.config)), ["granted"]);
    }
}
