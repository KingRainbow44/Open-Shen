//! Resources every new world starts with, built once from the config and the pack.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::prelude::World;
use open_shen_lua::{LuaError, SandboxSpec, SceneScript, ScriptCache, Vm, VmLimits};
use open_shen_player_core::basic::audit::AuditRules;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::basic::notify::RegionId;
use open_shen_player_core::item::LegendaryKeyLimit;
use open_shen_resources::{SceneMetaScript, VisionRows};
use open_shen_types::SceneId;
use open_shen_world_scene::aoi::{AoiError, VisionLevel, VisionSpec, VisionTable};
use open_shen_world_scene::config::{SpeedCheckConfig, WorldSceneConfig};
use open_shen_world_scene::scene::{SceneLayout, SceneLayouts};

use crate::config::{AuditSection, DailySection, GameSections, WorldSection};
use crate::seam::audit::AuditCallout;

/// `Default` is what the plugins' own `init_world` would fill in; tests build worlds with it.
#[derive(Clone, Default)]
pub struct WorldPreset {
    scene: WorldSceneConfig,
    layouts: SceneLayouts,
    /// `None` only in tests; a server refuses to start without one.
    vision: Option<VisionTable>,
    audit: AuditRules,
    daily: DailyRules,
    callout: AuditCallout,
    region: RegionId,
    legendary_keys: LegendaryKeyLimit,
}

impl WorldPreset {
    pub fn new(game: &GameSections, layouts: SceneLayouts, vision: VisionTable) -> Self {
        Self {
            vision: Some(vision),
            ..Self::without_vision(game, layouts)
        }
    }

    /// Tests use it directly: no test pack carries a full vision overlay.
    pub(crate) fn without_vision(game: &GameSections, layouts: SceneLayouts) -> Self {
        Self {
            scene: world_scene_config(&game.world),
            layouts,
            vision: None,
            audit: audit_rules(&game.audit),
            daily: daily_rules(game.daily),
            callout: AuditCallout::from_section(&game.audit),
            region: RegionId(game.region_id),
            legendary_keys: LegendaryKeyLimit(game.player.bag.legendary_key_limit),
        }
    }

    /// Passed to `Registry::new_world`, so it runs before any plugin's `init_world`.
    pub fn insert(&self, world: &mut World) {
        world.insert_resource(self.scene);
        world.insert_resource(self.layouts.clone());
        if let Some(vision) = self.vision {
            world.insert_resource(vision);
        }
        world.insert_resource(self.audit.clone());
        world.insert_resource(self.daily);
        world.insert_resource(self.callout.clone());
        world.insert_resource(self.region);
        world.insert_resource(self.legendary_keys);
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

#[derive(Debug, thiserror::Error)]
pub enum VisionError {
    #[error("vision overlay row names unknown level {0:?}")]
    UnknownLevel(String),
    #[error("vision overlay: {0}")]
    Table(#[from] AoiError),
}

/// Every overlay row by its level name; a misspelt name is refused, not left to go missing.
pub fn vision_table(rows: &VisionRows) -> Result<VisionTable, VisionError> {
    let mut specs = Vec::with_capacity(rows.len());
    for row in rows.iter() {
        let level = VisionLevel::from_name(&row.level)
            .ok_or_else(|| VisionError::UnknownLevel(row.level.clone()))?;
        let spec = VisionSpec {
            grid_width_m: row.grid_width_m,
            range_m: row.range_m,
        };
        specs.push((level, spec));
    }
    Ok(VisionTable::from_rows(&specs)?)
}

/// Keep in sync with world-scene's big-world main scene, where every new account is born.
const MAIN_SCENE: SceneId = SceneId(3);

#[derive(Debug, thiserror::Error)]
#[error("scene {0} has no layout, so no new account could enter the world")]
pub struct NoMainSceneLayout(SceneId);

/// Official refuses when an excel scene has no meta script; we only check scene 3 has one.
pub fn require_main_scene(layouts: &SceneLayouts) -> Result<(), NoMainSceneLayout> {
    if layouts.0.contains_key(&MAIN_SCENE) {
        Ok(())
    } else {
        Err(NoMainSceneLayout(MAIN_SCENE))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SceneScriptError {
    #[error("the scene script VM failed: {0}")]
    Vm(LuaError),
    #[error("scene meta scripts failed for scenes {0:?}")]
    Broken(Vec<SceneId>),
}

/// Any broken meta script refuses the start, as official `loadAllSceneScript` does.
pub fn scene_layouts(
    scripts: Vec<SceneMetaScript>,
    limits: VmLimits,
) -> Result<SceneLayouts, SceneScriptError> {
    let ids: Vec<_> = scripts.iter().map(|script| script.scene).collect();
    let cache = ScriptCache::preload(
        scripts
            .into_iter()
            .map(|script| (script.path, script.source)),
    );
    let mut vm = Vm::new(cache, &SandboxSpec::default(), limits).map_err(SceneScriptError::Vm)?;
    let mut layouts = HashMap::new();
    let mut broken = Vec::new();
    for id in ids {
        // A failed script is already logged once by `load_scene`.
        match vm.load_scene(id) {
            Ok(script) => {
                layouts.insert(id, layout(&script));
            }
            Err(_) => broken.push(id),
        }
    }
    if broken.is_empty() {
        Ok(SceneLayouts(Arc::new(layouts)))
    } else {
        broken.sort_unstable();
        Err(SceneScriptError::Broken(broken))
    }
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

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::Resource;
    use open_shen_resources::VisionRow;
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

    /// The six seed rows 040 lists, as the pack tool writes them.
    fn seed_rows() -> Vec<VisionRow> {
        let seed = [
            ("VISION_LEVEL_NORMAL", 20, 80),
            ("VISION_LEVEL_LITTLE_REMOTE", 40, 16),
            ("VISION_LEVEL_REMOTE", 250, 1000),
            ("VISION_LEVEL_SUPER", 1000, 4000),
            ("VISION_LEVEL_NEARBY", 20, 40),
            ("VISION_LEVEL_SUPER_NEARBY", 20, 20),
        ];
        seed.into_iter()
            .map(|(level, grid_width_m, range_m)| VisionRow {
                level: level.to_owned(),
                grid_width_m,
                range_m,
            })
            .collect()
    }

    fn overlay(rows: Vec<VisionRow>) -> VisionRows {
        VisionRows::from_rows("Server/VisionLevel.json", rows).unwrap()
    }

    fn seed_table() -> VisionTable {
        vision_table(&overlay(seed_rows())).unwrap()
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
        let preset = WorldPreset::new(&game, SceneLayouts::default(), seed_table());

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
        assert_eq!(resource::<VisionTable>(&preset), seed_table());
    }

    #[test]
    fn a_preset_world_carries_the_region_id_and_the_legendary_key_limit() {
        let game = sections("region_id = 4\n[player.bag]\nlegendary_key_limit = 6\n");
        let preset = WorldPreset::without_vision(&game, SceneLayouts::default());
        assert_eq!(resource::<RegionId>(&preset), RegionId(4));
        assert_eq!(resource::<LegendaryKeyLimit>(&preset), LegendaryKeyLimit(6));
        let unset = WorldPreset::without_vision(&sections(""), SceneLayouts::default());
        assert_eq!(resource::<RegionId>(&unset), RegionId(0));
        assert_eq!(resource::<LegendaryKeyLimit>(&unset), LegendaryKeyLimit(3));
    }

    #[test]
    fn the_vision_table_takes_each_overlay_row_by_its_level_name() {
        let table = seed_table();
        let remote = VisionSpec {
            grid_width_m: 250,
            range_m: 1000,
        };
        assert_eq!(table.get(VisionLevel::Remote), remote);
        assert_eq!(table.get(VisionLevel::SuperNearby).range_m, 20);
    }

    #[test]
    fn an_unknown_vision_level_name_refuses_the_table() {
        let mut rows = seed_rows();
        rows.push(VisionRow {
            level: "VISION_LEVEL_NORMALL".to_owned(),
            grid_width_m: 20,
            range_m: 80,
        });
        let error = vision_table(&overlay(rows)).unwrap_err();
        assert!(matches!(error, VisionError::UnknownLevel(name) if name == "VISION_LEVEL_NORMALL"));
    }

    #[test]
    fn an_empty_vision_overlay_refuses_the_table() {
        let error = vision_table(&VisionRows::default()).unwrap_err();
        assert!(matches!(
            error,
            VisionError::Table(AoiError::MissingVision(_))
        ));
    }

    #[test]
    fn the_audit_is_off_without_a_url() {
        let preset = WorldPreset::new(&sections(""), SceneLayouts::default(), seed_table());
        assert!(!resource::<AuditRules>(&preset).enabled);
        assert!(resource::<AuditCallout>(&preset).url.is_none());
    }

    #[test]
    fn layouts_without_the_main_scene_refuse_the_start() {
        let scene_3 = SceneMetaScript {
            scene: SceneId(3),
            path: "Scene/3/scene3.lua".to_owned(),
            source: SCENE_3.as_bytes().to_vec(),
        };
        let layouts = scene_layouts(vec![scene_3], VmLimits::default()).unwrap();
        assert!(require_main_scene(&layouts).is_ok());
        let error = require_main_scene(&SceneLayouts::default()).unwrap_err();
        assert_eq!(error.0, SceneId(3));
    }

    fn meta(id: u32, source: &[u8]) -> SceneMetaScript {
        SceneMetaScript {
            scene: SceneId(id),
            path: format!("Scene/{id}/scene{id}.lua"),
            source: source.to_vec(),
        }
    }

    #[test]
    fn scene_layouts_copy_the_scene_config() {
        let layouts =
            scene_layouts(vec![meta(3, SCENE_3.as_bytes())], VmLimits::default()).unwrap();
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

    #[test]
    fn any_broken_scene_meta_script_refuses_the_start_naming_each() {
        let broken: [(u32, &[u8]); 4] = [
            (8, b"blocks = {}\nblock_rects = {}\n"),
            (5, b"scene_config = "),
            (7, b"while true do end"),
            (6, b"error(\"boom\")"),
        ];
        let mut scripts = vec![meta(3, SCENE_3.as_bytes())];
        for (id, source) in broken {
            scripts.push(meta(id, source));
        }
        let limits = VmLimits {
            instructions_per_call: 100_000,
            ..VmLimits::default()
        };
        let Err(SceneScriptError::Broken(scenes)) = scene_layouts(scripts, limits) else {
            panic!("broken meta scripts were accepted");
        };
        assert_eq!(scenes, [5, 6, 7, 8].map(SceneId));
    }
}
