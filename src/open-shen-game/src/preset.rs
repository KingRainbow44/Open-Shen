//! Resources every new world starts with, built once from the config and the pack.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::prelude::World;
use open_shen_lua::{SandboxSpec, SceneScript, ScriptCache, Vm, VmLimits};
use open_shen_player_core::basic::audit::AuditRules;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_types::SceneId;
use open_shen_world_scene::config::{SpeedCheckConfig, WorldSceneConfig};
use open_shen_world_scene::scene::{SceneLayout, SceneLayouts};
use tracing::warn;

use crate::config::{AuditSection, DailySection, GameSections, WorldSection};
use crate::seam::audit::AuditCallout;

/// `Default` is what the plugins' own `init_world` would fill in; tests build worlds with it.
#[derive(Clone, Default)]
pub struct WorldPreset {
    scene: WorldSceneConfig,
    layouts: SceneLayouts,
    audit: AuditRules,
    daily: DailyRules,
    callout: AuditCallout,
}

impl WorldPreset {
    pub fn new(game: &GameSections, layouts: SceneLayouts) -> Self {
        Self {
            scene: world_scene_config(&game.world),
            layouts,
            audit: audit_rules(&game.audit),
            daily: daily_rules(game.daily),
            callout: AuditCallout::from_section(&game.audit),
        }
    }

    /// Passed to `Registry::new_world`, so it runs before any plugin's `init_world`.
    pub fn insert(&self, world: &mut World) {
        world.insert_resource(self.scene);
        world.insert_resource(self.layouts.clone());
        world.insert_resource(self.audit.clone());
        world.insert_resource(self.daily);
        world.insert_resource(self.callout.clone());
    }
}

fn world_scene_config(section: &WorldSection) -> WorldSceneConfig {
    WorldSceneConfig {
        area_polygon_check: section.area_polygon_check,
        strict_point_scene: section.strict_point_scene,
        speed_check: SpeedCheckConfig {
            enforce: section.speed_check.enforce,
            kick: section.speed_check.kick,
        },
    }
}

fn audit_rules(section: &AuditSection) -> AuditRules {
    AuditRules {
        enabled: section.url.is_some(),
        nickname_monthly_limit: section.nickname_monthly_limit,
        signature_monthly_limit: section.signature_monthly_limit,
        auto_pass: Duration::from_secs(u64::from(section.auto_pass_hours) * 3600),
    }
}

/// The reset hour is not configurable: 4 am is the official server's.
fn daily_rules(section: DailySection) -> DailyRules {
    DailyRules {
        utc_offset_minutes: section.utc_offset_minutes,
        ..DailyRules::default()
    }
}

/// Every `Scene/<id>/scene<id>.lua` in `scripts`; a scene whose script fails has no bounds.
pub fn scene_layouts(scripts: Vec<(String, Vec<u8>)>, limits: VmLimits) -> SceneLayouts {
    let (mut ids, mut metas) = (Vec::new(), Vec::new());
    for (path, source) in scripts {
        if let Some(id) = scene_meta_id(&path) {
            ids.push(id);
            metas.push((path, source));
        }
    }
    let cache = ScriptCache::preload(metas);
    let mut vm = match Vm::new(cache, &SandboxSpec::default(), limits) {
        Ok(vm) => vm,
        Err(error) => {
            warn!("no scene has bounds, the scene script VM failed: {error}");
            return SceneLayouts::default();
        }
    };
    let mut layouts = HashMap::new();
    for id in ids {
        // A failed script is already logged once by `load_scene`.
        if let Ok(script) = vm.load_scene(id) {
            layouts.insert(id, layout(&script));
        }
    }
    SceneLayouts(Arc::new(layouts))
}

fn layout(script: &SceneScript) -> SceneLayout {
    SceneLayout {
        begin: script.begin_pos,
        size: script.size,
        born_pos: script.born_pos,
        born_rot: script.born_rot,
        die_y: script.die_y,
    }
}

/// `Scene/3/scene3.lua`, never a block or group script of the scene.
fn scene_meta_id(path: &str) -> Option<SceneId> {
    let (folder, file) = path.strip_prefix("Scene/")?.split_once('/')?;
    let id: u32 = folder.parse().ok()?;
    let named = file.strip_prefix("scene")?.strip_suffix(".lua")?;
    (named == folder).then_some(SceneId(id))
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::Resource;
    use open_shen_types::{Vec2, Vec3};

    use super::*;

    const SCENE_3: &str = "scene_config = {\n\
        begin_pos = { x = -8704.0, z = -6656.0 },\n\
        size = { x = 16384.0, z = 16384.0 },\n\
        born_pos = { x = 2747.6, y = 194.6, z = -1719.0 },\n\
        born_rot = { x = 0.0, y = 307.0, z = 0.0 },\n\
        die_y = -1100,\n\
        vision_anchor = { x = 0.0, z = 0.0 }\n\
    }\n\
    blocks = {}\n\
    block_rects = {}\n";

    fn sections(extra: &str) -> GameSections {
        toml::from_str(&format!("tunnel = {{ listen = \"mem\" }}\n{extra}")).unwrap()
    }

    fn resource<R: Resource + Clone>(preset: &WorldPreset) -> R {
        let mut world = World::new();
        preset.insert(&mut world);
        world.resource::<R>().clone()
    }

    #[test]
    fn a_preset_world_carries_the_configured_world_audit_and_daily_rules() {
        let game = sections(
            "[world]\narea_polygon_check = true\n[world.speed_check]\nkick = true\n\
             [audit]\nurl = \"http://audit\"\nnickname_monthly_limit = 2\nauto_pass_hours = 1\n\
             [daily]\nutc_offset_minutes = 480\n",
        );
        let preset = WorldPreset::new(&game, SceneLayouts::default());

        let scene = resource::<WorldSceneConfig>(&preset);
        assert!(scene.area_polygon_check);
        let expected = SpeedCheckConfig {
            enforce: false,
            kick: true,
        };
        assert_eq!(scene.speed_check, expected);
        let audit = resource::<AuditRules>(&preset);
        assert!(audit.enabled);
        assert_eq!(audit.nickname_monthly_limit, 2);
        assert_eq!(audit.signature_monthly_limit, 5);
        assert_eq!(audit.auto_pass, Duration::from_secs(3600));
        let daily = resource::<DailyRules>(&preset);
        assert_eq!((daily.reset_hour, daily.utc_offset_minutes), (4, 480));
    }

    #[test]
    fn the_audit_is_off_without_a_url() {
        let preset = WorldPreset::new(&sections(""), SceneLayouts::default());
        assert!(!resource::<AuditRules>(&preset).enabled);
        assert!(resource::<AuditCallout>(&preset).url.is_none());
    }

    #[test]
    fn scene_meta_ids_come_only_from_a_scene_folders_own_meta_script() {
        assert_eq!(scene_meta_id("Scene/3/scene3.lua"), Some(SceneId(3)));
        assert_eq!(
            scene_meta_id("Scene/20011/scene20011.lua"),
            Some(SceneId(20011))
        );
        assert_eq!(scene_meta_id("Scene/3/scene3_block3001.lua"), None);
        assert_eq!(scene_meta_id("Scene/3/scene4.lua"), None);
        assert_eq!(scene_meta_id("Scene/3/scene3_group133001004.lua"), None);
        assert_eq!(scene_meta_id("Scene/groups_replacement.lua"), None);
        assert_eq!(scene_meta_id("Gadget/scene3.lua"), None);
    }

    #[test]
    fn scene_layouts_copy_the_scene_config_and_skip_broken_scripts() {
        let broken: [(u32, &[u8]); 4] = [
            (5, b"scene_config = "),
            (6, b"error(\"boom\")"),
            (7, b"while true do end"),
            (8, b"blocks = {}\nblock_rects = {}\n"),
        ];
        let mut scripts = vec![
            ("Scene/3/scene3.lua".to_owned(), SCENE_3.as_bytes().to_vec()),
            (
                "Scene/3/scene3_block3001.lua".to_owned(),
                b"groups = ".to_vec(),
            ),
        ];
        for (id, source) in broken {
            scripts.push((format!("Scene/{id}/scene{id}.lua"), source.to_vec()));
        }
        let limits = VmLimits {
            instructions_per_call: 100_000,
            ..VmLimits::default()
        };
        let layouts = scene_layouts(scripts, limits);
        let expected = SceneLayout {
            begin: Vec2::new(-8704.0, -6656.0),
            size: Vec2::new(16384.0, 16384.0),
            born_pos: Vec3::new(2747.6, 194.6, -1719.0),
            born_rot: Vec3::new(0.0, 307.0, 0.0),
            die_y: -1100.0,
        };
        assert_eq!(layouts.0.get(&SceneId(3)), Some(&expected));
        assert_eq!(layouts.0.len(), 1);
    }
}
