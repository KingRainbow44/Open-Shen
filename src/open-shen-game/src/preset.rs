//! Resources every new world starts with, built once from the config and the pack.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::prelude::World;
use open_shen_feature_mail::system::MailSettings;
use open_shen_lua::{
    DummyPointScript, LuaError, SandboxSpec, SceneScript, ScriptCache, Vm, VmLimits,
};
use open_shen_player_core::avatar::CooldownRestore;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::basic::notify::RegionId;
use open_shen_player_core::basic::profile::audit::AuditRules;
use open_shen_player_core::item::{BagOverrides, LegendaryKeyLimit, Limit};
use open_shen_player_core::team::TeamLimits;
use open_shen_player_quest::{QuestConfig, QuestExecFailures, QuestScripts};
use open_shen_resources::{
    AnimalEntity, Area, GadgetRow, MonsterRow, ResourcePack, SceneMetaScript, VisionRows,
};
use open_shen_types::SceneId;
use open_shen_world_ability::AbilityConfig;
use open_shen_world_combat::{CombatConfig, CombatLimits};
use open_shen_world_dungeon::DungeonConfig;
use open_shen_world_gadget::gather::GatherConfig;
use open_shen_world_gadget::interact::InteractLogLimit;
use open_shen_world_gadget::interact::projector::ProjectorRules;
use open_shen_world_gadget::loot::trifle::DropConfig;
use open_shen_world_gadget::snezhnaya_train::SnezhnayaTrainRules;
use open_shen_world_group::ScriptInputs;
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::group::dynamic::{PatternScripts, load_pattern_scripts};
use open_shen_world_group::load::{GroupLoadConfig, OverlayGroups, RefreshZone};
use open_shen_world_group::scripts::{MemberLevels, RowLevel, SceneScripts, load_scene_scripts};
use open_shen_world_group::tide::pool::{MonsterPools, load_monster_pools};
use open_shen_world_group::world_boss::WorldBossConfig;
use open_shen_world_scene::aoi::{AoiError, VisionLevel, VisionSpec, VisionTable};
use open_shen_world_scene::config::{SpeedCheckConfig, WorldSceneConfig};
use open_shen_world_scene::scene::{
    DummyPoint, SceneBornPoints, SceneDummyPoints, SceneLayout, SceneLayouts,
};
use tracing::warn;

use crate::commands::lookup::{GroupFacts, GroupIndex};
use crate::config::{
    AuditSection, BagLimit, BagSection, DailySection, GameSections, GroupsSection, TeamsSection,
    VisionLevelName, WorldSection,
};
use crate::coop::CoopTimes;
use crate::login::born::{AUTO_BORN_AVATAR, AutoBorn};
use crate::login::ping::PingChecks;
use crate::login::segment_crc::SegmentTrees;
use crate::quest_scripts::load_quest_scripts;
use crate::seam::audit::AuditCallout;

/// `Default` is what the plugins' own `init_world` would fill in, and tests build worlds with it.
#[derive(Clone, Default)]
pub struct WorldPreset {
    scene: WorldSceneConfig,
    layouts: SceneLayouts,
    /// `None` only in tests, as a server falls back to the seed table.
    vision: Option<VisionTable>,
    audit: AuditRules,
    daily: DailyRules,
    refresh_zone: RefreshZone,
    #[cfg(feature = "world-home")]
    home_week: open_shen_world_home::HomeWeekClock,
    #[cfg(feature = "world-home")]
    home_scenes: open_shen_world_home::scenes::HomeSceneConfig,
    callout: AuditCallout,
    groups: GroupLoadConfig,
    gather: GatherConfig,
    boss: WorldBossConfig,
    drop: DropConfig,
    interact_log: InteractLogLimit,
    projector: ProjectorRules,
    snezhnaya_train: SnezhnayaTrainRules,
    /// `None` only in tests, as a server compiles the pack's scripts before its first world.
    scripts: Option<GroupScripts>,
    region: RegionId,
    bag: BagOverrides,
    legendary_keys: LegendaryKeyLimit,
    teams: TeamLimits,
    cooldown_restore: CooldownRestore,
    ping_checks: PingChecks,
    segment_trees: SegmentTrees,
    ability: AbilityConfig,
    combat: CombatConfig,
    limits: CombatLimits,
    dungeon: DungeonConfig,
    quest: QuestConfig,
    quest_exec_failures: QuestExecFailures,
    mail: MailSettings,
    coop: CoopTimes,
    auto_born: AutoBorn,
    #[cfg(feature = "world-play")]
    mp_play_heads: crate::seam::play::mp::MpPlayHeadGroups,
    #[cfg(feature = "feature-gacha")]
    gacha: open_shen_feature_gacha::GachaRules,
    #[cfg(feature = "feature-gcg")]
    gcg_match: open_shen_feature_gcg::pvp::matching::MatchRules,
    #[cfg(feature = "feature-activity")]
    activity_kinds: open_shen_feature_activity::ActivityKinds,
    #[cfg(feature = "feature-activity")]
    activity_rules: open_shen_feature_activity::ActivityRules,
    #[cfg(feature = "feature-shop")]
    shop: open_shen_feature_shop::ShopRules,
    #[cfg(feature = "feature-craft")]
    craft: open_shen_feature_craft::cook::CookRules,
    #[cfg(feature = "feature-social")]
    contact: Option<open_shen_feature_social::chat::contact::ContactProfile>,
    #[cfg(feature = "feature-social")]
    chat: crate::frontend::chat::ChatFrontend,
    /// `None` keeps the pack's overlay.
    #[cfg(feature = "feature-exploration")]
    death_zones: Option<
        open_shen_feature_exploration::open_world::regional_play::death_zone::DeathZoneConfigs,
    >,
}

/// The shared script cache, every scene's groups and dummy points, built once at pack load.
#[derive(Clone)]
pub struct GroupScripts {
    pub inputs: ScriptInputs,
    pub scenes: SceneScripts,
    pub pools: MonsterPools,
    #[cfg(feature = "feature-activity")]
    pub pool_monsters: open_shen_feature_activity::activities::rogue_diary::run::PoolMonsters,
    pub patterns: PatternScripts,
    pub dummy_points: SceneDummyPoints,
    pub born_points: SceneBornPoints,
    pub quest_scripts: QuestScripts,
    /// `WorldSpawns` groups, built only with `[game.world] world_spawns` on.
    pub overlays: Option<OverlayGroups>,
    /// What a command line may name of each listed group.
    pub groups: Arc<GroupIndex>,
}

impl WorldPreset {
    pub fn new(
        game: &GameSections,
        layouts: SceneLayouts,
        vision: VisionTable,
        scripts: GroupScripts,
    ) -> Self {
        Self {
            vision: Some(vision),
            scripts: Some(scripts),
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
            refresh_zone: RefreshZone { timezone: game.daily.timezone },
            #[cfg(feature = "world-home")]
            home_week: open_shen_world_home::HomeWeekClock { timezone: game.daily.timezone },
            #[cfg(feature = "world-home")]
            home_scenes: open_shen_world_home::scenes::HomeSceneConfig {
                leave_room_at_main_house: game.home.leave_room_at_main_house,
            },
            callout: AuditCallout::from_section(&game.audit),
            groups: group_load_config(&game.groups),
            boss: WorldBossConfig {
                respawn_after: Duration::from_millis(game.world.boss.respawn_after_ms),
                reload_after: Duration::from_millis(game.world.boss.reload_after_ms),
            },
            gather: GatherConfig {
                respawn_after: Duration::from_millis(game.world.gather.respawn_after_ms),
                check_every: Duration::from_millis(game.world.gather.check_every_ms),
            },
            drop: DropConfig { max_split_count: game.world.drop.max_split_count },
            interact_log: InteractLogLimit {
                interval: Duration::from_millis(game.world.interact_log.interval_ms),
                limit: game.world.interact_log.limit,
                min_count: game.world.interact_log.min_count,
            },
            projector: ProjectorRules { owner_only: game.world.strict_projector_owner },
            snezhnaya_train: SnezhnayaTrainRules { station_state: game.world.station_train_state },
            scripts: None,
            region: RegionId(game.region_id),
            bag: bag_overrides(&game.player.bag),
            legendary_keys: LegendaryKeyLimit(game.player.bag.legendary_key_limit),
            teams: team_limits(game.player.teams),
            cooldown_restore: CooldownRestore {
                need_store_only: game.player.official_cooldown_restore,
            },
            ping_checks: PingChecks {
                enabled: game.login_save.ping_checks,
                timescale_limit: game.login_save.ping_timescale_limit,
            },
            segment_trees: SegmentTrees::default(),
            combat: CombatConfig {
                abyss_kill_limbo_monster: game.combat.abyss_kill_limbo_monster,
                creature_buffs: game.combat.creature_buffs,
            },
            limits: CombatLimits {
                check_hit_sender: game.combat.check_hit_sender,
                max_hit_damage: game.combat.max_hit_damage,
                recompute_damage: game.combat.recompute_damage,
            },
            dungeon: DungeonConfig {
                single_only_in_co_op: game.dungeon.single_only_in_co_op,
                forbid_restart: game.dungeon.forbid_restart,
                refuse_unfinished_entry: game.dungeon.refuse_unfinished_entry,
            },
            quest: QuestConfig {
                strict_unsupported_cond: game.quest.strict_unsupported_cond,
            },
            ability: AbilityConfig {
                max_instanced_modifier_id: game.ability.max_instanced_modifier_id,
                use_server_override_map: game.ability.use_server_override_map,
            },
            quest_exec_failures: QuestExecFailures::default(),
            mail: crate::multi::mail::settings(&game.mail),
            coop: CoopTimes::from(&game.coop),
            auto_born: AutoBorn(game.debug.auto_born.then_some(AUTO_BORN_AVATAR)),
            #[cfg(feature = "world-play")]
            mp_play_heads: crate::seam::play::mp::MpPlayHeadGroups(game.groups.mp_play_head_groups),
            #[cfg(feature = "feature-gacha")]
            gacha: open_shen_feature_gacha::GachaRules {
                general_restrict: game.gacha.general_restrict,
            },
            #[cfg(feature = "feature-gcg")]
            gcg_match: open_shen_feature_gcg::pvp::matching::MatchRules {
                punish: game
                    .gcg
                    .match_punish_secs
                    .iter()
                    .map(|&secs| Duration::from_secs(secs))
                    .collect(),
            },
            #[cfg(feature = "feature-activity")]
            activity_kinds: Default::default(),
            #[cfg(feature = "feature-activity")]
            activity_rules: open_shen_feature_activity::ActivityRules {
                retired_page_stand_in: game.activity.retired_page_stand_in,
                bonus_activity_windows: game.activity.bonus_activity_windows,
            },
            #[cfg(feature = "feature-shop")]
            shop: open_shen_feature_shop::ShopRules {
                rotate_anchor: game.shop.rotate_anchor,
                free_recharge: game.shop.free_recharge,
                automatic_battle_pass: game.shop.automatic_battle_pass,
            },
            #[cfg(feature = "feature-craft")]
            craft: open_shen_feature_craft::cook::CookRules {
                escoffier_weekly_cap: game.craft.escoffier_weekly_cook_cap,
            },
            #[cfg(feature = "feature-social")]
            contact: game
                .console
                .chat
                .then(|| crate::frontend::chat::contact_profile(&game.console)),
            #[cfg(feature = "feature-social")]
            chat: crate::frontend::chat::ChatFrontend { enabled: game.console.chat },
            #[cfg(feature = "feature-exploration")]
            death_zones: None,
        }
    }

    /// The fixture pack has no Aether, so born tests auto born its hero instead.
    #[cfg(test)]
    pub(crate) fn with_auto_born(self, avatar_id: open_shen_types::AvatarId) -> Self {
        Self { auto_born: AutoBorn(Some(avatar_id)), ..self }
    }

    /// `[game.segment_crc] dir`'s trees, read once at start.
    pub(crate) fn with_segment_trees(self, segment_trees: SegmentTrees) -> Self {
        Self { segment_trees, ..self }
    }

    /// The builder's activity kinds, one map shared by every world.
    #[cfg(feature = "feature-activity")]
    pub(crate) fn with_activity_kinds(
        self,
        kinds: open_shen_feature_activity::ActivityKinds,
    ) -> Self {
        Self { activity_kinds: kinds, ..self }
    }

    /// Death zones matched from the scripts' polygons, unless the pack carries the overlay.
    #[cfg(feature = "feature-exploration")]
    pub(crate) fn with_death_zones(self, data: &open_shen_resources::ResourcePack) -> Self {
        let scripts = self.scripts.as_ref();
        let death_zones = scripts.and_then(|scripts| death_zone_configs(data, &scripts.scenes));

        Self { death_zones, ..self }
    }

    /// Shared with every world, so a live quest report reads the whole process's failures.
    pub(crate) fn quest_exec_failures(&self) -> &QuestExecFailures {
        &self.quest_exec_failures
    }

    pub(crate) fn group_index(&self) -> Option<&GroupIndex> {
        self.scripts.as_ref().map(|scripts| &*scripts.groups)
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
        world.insert_resource(self.refresh_zone);
        #[cfg(feature = "world-home")]
        world.insert_resource(self.home_week);
        #[cfg(feature = "world-home")]
        world.insert_resource(self.home_scenes);
        world.insert_resource(self.callout.clone());
        world.insert_resource(self.groups);
        world.insert_resource(self.gather);
        world.insert_resource(self.boss);
        world.insert_resource(self.drop);
        world.insert_resource(self.interact_log);
        world.insert_resource(self.projector);
        world.insert_resource(self.snezhnaya_train);

        if let Some(scripts) = &self.scripts {
            world.insert_resource(scripts.inputs.clone());
            world.insert_resource(scripts.scenes.clone());
            world.insert_resource(scripts.pools.clone());
            #[cfg(feature = "feature-activity")]
            world.insert_resource(scripts.pool_monsters.clone());
            world.insert_resource(scripts.patterns.clone());
            world.insert_resource(scripts.dummy_points.clone());
            world.insert_resource(scripts.born_points.clone());
            world.insert_resource(scripts.quest_scripts.clone());
            if let Some(overlays) = &scripts.overlays {
                world.insert_resource(overlays.clone());
            }
        }

        world.insert_resource(self.region);
        world.insert_resource(self.bag);
        world.insert_resource(self.legendary_keys);
        world.insert_resource(self.teams);
        world.insert_resource(self.cooldown_restore);
        world.insert_resource(self.ping_checks);
        world.insert_resource(self.segment_trees.clone());
        world.insert_resource(self.combat);
        world.insert_resource(self.limits);
        world.insert_resource(self.dungeon);
        world.insert_resource(self.quest);
        world.insert_resource(self.ability);
        world.insert_resource(self.quest_exec_failures.clone());
        world.insert_resource(self.mail.clone());
        world.insert_resource(self.coop);
        world.insert_resource(self.auto_born);
        #[cfg(feature = "world-play")]
        world.insert_resource(self.mp_play_heads);
        #[cfg(feature = "feature-gacha")]
        world.insert_resource(self.gacha);
        #[cfg(feature = "feature-gcg")]
        world.insert_resource(self.gcg_match.clone());
        #[cfg(feature = "feature-activity")]
        world.insert_resource(self.activity_kinds.clone());
        #[cfg(feature = "feature-activity")]
        world.insert_resource(self.activity_rules);
        #[cfg(feature = "feature-shop")]
        world.insert_resource(self.shop);
        #[cfg(feature = "feature-craft")]
        world.insert_resource(self.craft);
        #[cfg(feature = "feature-social")]
        if let Some(contact) = self.contact.clone() {
            world.insert_resource(contact);
        }
        #[cfg(feature = "feature-social")]
        world.insert_resource(self.chat);

        #[cfg(feature = "feature-exploration")]
        if let Some(death_zones) = &self.death_zones {
            world.insert_resource(death_zones.clone());
        }
    }
}

/// Each scene's polygons over its death field groups, logging the groups no single polygon holds.
#[cfg(feature = "feature-exploration")]
fn death_zone_configs(
    data: &open_shen_resources::ResourcePack,
    scenes: &SceneScripts,
) -> Option<open_shen_feature_exploration::open_world::regional_play::death_zone::DeathZoneConfigs>
{
    use open_shen_feature_exploration::open_world::regional_play::death_zone::{
        DeathZoneConfigs, match_zones,
    };

    if !data.exploration().death_zones.is_empty() {
        return None;
    }

    let mut zones = Vec::new();
    for (scene_id, polygons) in &data.scene().common_polygons {
        let groups = scenes.0.get(scene_id);
        let listeners: Vec<_> = groups
            .into_iter()
            .flat_map(|groups| {
                let ids = groups.death_zone_listeners.iter();
                ids.filter_map(move |id| groups.entries.get(id).map(|(_, entry)| (*id, entry.pos)))
            })
            .collect();

        let matched = match_zones(polygons, &listeners);
        let unmatched = &matched.unmatched;
        if !unmatched.is_empty() {
            tracing::debug!("scene {scene_id}: death field groups {unmatched:?} in no single zone");
        }

        zones.extend(matched.zones);
    }

    match open_shen_resources::Table::from_rows("matched death zones", zones) {
        Ok(table) => Some(DeathZoneConfigs(Arc::new(table))),
        Err(error) => {
            warn!("matched death zones dropped, the pack's overlay stays: {error}");
            None
        }
    }
}

pub(crate) fn group_load_config(section: &GroupsSection) -> GroupLoadConfig {
    GroupLoadConfig {
        unload_delay: Duration::from_millis(section.unload_delay_ms),
        max_unloads_per_pass: section.max_unloads_per_pass,
        pass_every: Duration::from_millis(section.pass_every_ms),
        half_remote_level: vision_level(section.half_remote_level),
        unlisted_npc_born: section.unlisted_npc_born,
    }
}

fn vision_level(name: VisionLevelName) -> VisionLevel {
    match name {
        VisionLevelName::Normal => VisionLevel::Normal,
        VisionLevelName::LittleRemote => VisionLevel::LittleRemote,
        VisionLevelName::Remote => VisionLevel::Remote,
        VisionLevelName::Super => VisionLevel::Super,
        VisionLevelName::Nearby => VisionLevel::Nearby,
        VisionLevelName::SuperNearby => VisionLevel::SuperNearby,
    }
}

/// Every monster and gadget row, with an empty `visionLevel` read as Normal.
pub fn member_levels<'a>(
    monsters: impl IntoIterator<Item = &'a MonsterRow>,
    gadgets: impl IntoIterator<Item = &'a GadgetRow>,
) -> MemberLevels {
    let mut levels = MemberLevels::default();
    for row in monsters {
        levels.monsters.insert(row.id, row_level(&row.vision_level));
    }

    for row in gadgets {
        levels.gadgets.insert(row.id, row_level(&row.vision_level));
    }

    levels
}

/// What a page or gadget asks the world for by id: compass targets, Local Legends and animals.
pub fn sought_members(data: &ResourcePack) -> BTreeSet<(MemberKind, u32)> {
    let gadgets = data.widget().sought_gadgets().into_iter();
    let legends = data.watcher().local_legends.iter();
    let legends = legends.flat_map(|legend| legend.monster_id_list.iter());
    let animals = data.monster().env_animal_gathers.iter();
    let animals = animals.filter(|animal| animal.entity_type == AnimalEntity::Monster);

    gadgets
        .map(|gadget| (MemberKind::Gadget, gadget.0))
        .chain(legends.map(|monster| (MemberKind::Monster, monster.0)))
        .chain(animals.map(|animal| (MemberKind::Monster, animal.animal_id)))
        .collect()
}

fn row_level(name: &str) -> RowLevel {
    if name.is_empty() {
        return RowLevel::Level(VisionLevel::Normal);
    }
    VisionLevel::from_name(name).map_or(RowLevel::Unknown, RowLevel::Level)
}

/// The startup `Vm` knows the gadget constants too, or group tables naming them fail to load.
pub fn group_scripts(
    scripts: Vec<(String, Vec<u8>)>,
    scenes: &[SceneId],
    levels: &MemberLevels,
    vision: &VisionTable,
    config: &GroupLoadConfig,
    limits: VmLimits,
) -> Result<GroupScripts, SceneScriptError> {
    let sandbox = SandboxSpec {
        constants: [
            open_shen_world_group::consts::SANDBOX_TABLES,
            open_shen_world_gadget::SANDBOX_TABLES,
        ]
        .concat(),
    };

    let paths: Vec<String> = scripts.iter().map(|(path, _)| path.clone()).collect();
    let cache = ScriptCache::preload(scripts);
    let mut vm = Vm::new(cache.clone(), &sandbox, limits).map_err(SceneScriptError::Vm)?;

    let dummy_points = dummy_points(&mut vm, scenes)?;
    let quest_scripts =
        load_quest_scripts(&mut vm, paths.iter().map(String::as_str), &dummy_points);
    let born_points = born_points(&mut vm, scenes);
    let scenes = load_scene_scripts(&mut vm, scenes, levels, vision, config);
    let groups = Arc::new(group_index(&mut vm, &scenes));
    let pools = load_monster_pools(&mut vm);
    let patterns = load_pattern_scripts(&mut vm, paths.iter().map(String::as_str));

    Ok(GroupScripts {
        inputs: ScriptInputs { cache, limits },
        scenes,
        #[cfg(feature = "feature-activity")]
        pool_monsters: pool_monsters(&pools),
        pools,
        patterns,
        dummy_points,
        born_points,
        quest_scripts,
        overlays: None,
        groups,
    })
}

/// Read from the scripts the scene load just cached; a group that failed was logged then.
fn group_index(vm: &mut Vm, scenes: &SceneScripts) -> GroupIndex {
    let mut index = Vec::new();
    for (scene, groups) in scenes.0.iter() {
        for group in groups.entries.keys() {
            if let Ok(script) = vm.group_script(*scene, *group) {
                index.push((group.0, GroupFacts::of(&script)));
            }
        }
    }

    index.into_iter().collect()
}

/// Pool monsters in config id order, the order the rogue diary rooms read them in.
#[cfg(feature = "feature-activity")]
fn pool_monsters(
    pools: &MonsterPools,
) -> open_shen_feature_activity::activities::rogue_diary::run::PoolMonsters {
    use open_shen_feature_activity::activities::rogue_diary::run::{PoolMonster, PoolMonsters};

    let by_id = pools.0.iter().map(|(&pool_id, pool)| {
        let mut monsters = pool.monsters.clone();
        monsters.sort_by_key(|monster| monster.config_id);
        let monsters = monsters
            .iter()
            .map(|monster| PoolMonster {
                monster_id: monster.monster_id,
                level: monster.level,
            })
            .collect();
        (pool_id, monsters)
    });

    PoolMonsters(Arc::new(by_id.collect()))
}

/// Adds `Area::WorldSpawns` only with `world_spawns` on: once asked for, its file must exist.
pub(crate) fn pack_areas(world: &WorldSection) -> Vec<Area> {
    let mut areas = Area::ALL.to_vec();
    if world.world_spawns {
        areas.push(Area::WorldSpawns);
    }

    areas
}

/// A scene may have no dummy points, but a broken script file stops the start.
fn dummy_points(vm: &mut Vm, scenes: &[SceneId]) -> Result<SceneDummyPoints, SceneScriptError> {
    let mut points = HashMap::new();
    let mut broken = Vec::new();
    for &scene in scenes {
        // A failed script is already logged once by `load_dummy_points`.
        match vm.load_dummy_points(scene) {
            Ok(found) if found.is_empty() => {}
            Ok(found) => {
                points.insert(scene, found.into_iter().map(dummy_point).collect());
            }
            Err(_) => broken.push(scene),
        }
    }

    if broken.is_empty() {
        Ok(SceneDummyPoints(Arc::new(points)))
    } else {
        broken.sort_unstable();
        Err(SceneScriptError::BrokenDummyPoints(broken))
    }
}

/// A broken meta script already refused the start in `scene_layouts`.
fn born_points(vm: &mut Vm, scenes: &[SceneId]) -> SceneBornPoints {
    let mut points = HashMap::new();
    for &scene in scenes {
        let Ok(script) = vm.load_scene(scene) else {
            continue;
        };
        if let Some(&(pos, rot)) = script.born_points.first() {
            points.insert(scene, DummyPoint { pos, rot });
        }
    }

    SceneBornPoints(Arc::new(points))
}

fn dummy_point(script: DummyPointScript) -> (Arc<str>, DummyPoint) {
    let point = DummyPoint { pos: script.pos, rot: script.rot };
    (Arc::from(script.name), point)
}

fn world_scene_config(section: &WorldSection) -> WorldSceneConfig {
    WorldSceneConfig {
        area_polygon_check: section.area_polygon_check,
        strict_point_scene: section.strict_point_scene,
        strict_force_sync: section.strict_force_sync,
        climate_meter: section.climate_meter,
        check_unexpected_pos: section.check_unexpected_pos,
        keep_last_valid_across_console_tp: section.keep_last_valid_across_console_tp,
        speed_check: SpeedCheckConfig {
            enforce: section.speed_check.enforce,
            kick: section.speed_check.kick,
        },
    }
}

fn bag_overrides(section: &BagSection) -> BagOverrides {
    let limit = |set: Option<BagLimit>| set.map(|set| Limit { soft: set.soft, hard: set.hard });
    BagOverrides {
        weapons: limit(section.weapons),
        relics: limit(section.relics),
        material_kinds: limit(section.material_kinds),
        furniture_kinds: limit(section.furniture_kinds),
    }
}

fn team_limits(section: TeamsSection) -> TeamLimits {
    TeamLimits {
        default_teams: section.default_teams,
        max_teams: section.max_teams,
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

/// The reset hour is not configurable: it stays at the default 4 am.
fn daily_rules(section: DailySection) -> DailyRules {
    DailyRules {
        timezone: section.timezone,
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

/// Fan-made seed rows, used whole when the pack has no overlay.
const SEED_VISION: [(VisionLevel, VisionSpec); 6] = [
    (VisionLevel::Normal, vision_spec(20, 80)),
    (VisionLevel::LittleRemote, vision_spec(40, 160)),
    (VisionLevel::Remote, vision_spec(250, 1000)),
    (VisionLevel::Super, vision_spec(1000, 4000)),
    (VisionLevel::Nearby, vision_spec(20, 40)),
    (VisionLevel::SuperNearby, vision_spec(20, 20)),
];

const fn vision_spec(grid_width_m: u32, range_m: u32) -> VisionSpec {
    VisionSpec { grid_width_m, range_m }
}

/// The pack's overlay, or the seed when the pack has none, refusing an empty or bad one.
pub fn vision_table(overlay: Option<&VisionRows>) -> Result<VisionTable, VisionError> {
    if let Some(rows) = overlay {
        return overlay_table(rows);
    }
    warn!("Server/VisionLevel.json is missing; starting with the seed vision table");

    Ok(VisionTable::from_rows(&SEED_VISION).expect("the seed has every level, none with width 0"))
}

/// Every overlay row by its level name.
///
/// A misspelt name is refused, not left to go missing.
fn overlay_table(rows: &VisionRows) -> Result<VisionTable, VisionError> {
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

/// Only checks that the main scene has a layout, not every excel scene.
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
    #[error("scene dummy point scripts failed for scenes {0:?}")]
    BrokenDummyPoints(Vec<SceneId>),
}

/// Any broken meta script refuses the start.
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
    use open_shen_types::{GadgetId, GroupId, MonsterId, Vec2, Vec3};

    use super::*;
    use crate::GameError;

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

    /// The six seed rows, as the pack tool writes them.
    fn seed_rows() -> Vec<VisionRow> {
        let seed = [
            ("VISION_LEVEL_NORMAL", 20, 80),
            ("VISION_LEVEL_LITTLE_REMOTE", 40, 160),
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
        overlay_table(&overlay(seed_rows())).unwrap()
    }

    fn no_scripts() -> GroupScripts {
        GroupScripts {
            inputs: ScriptInputs {
                cache: ScriptCache::preload(Vec::new()),
                limits: VmLimits::default(),
            },
            scenes: SceneScripts::default(),
            pools: MonsterPools::default(),
            #[cfg(feature = "feature-activity")]
            pool_monsters: Default::default(),
            patterns: PatternScripts::default(),
            dummy_points: SceneDummyPoints::default(),
            born_points: SceneBornPoints::default(),
            quest_scripts: QuestScripts::default(),
            overlays: None,
            groups: Arc::default(),
        }
    }

    fn resource<R: Resource + Clone>(preset: &WorldPreset) -> R {
        let mut world = World::new();
        preset.insert(&mut world);

        world.resource::<R>().clone()
    }

    #[test]
    fn every_world_of_one_preset_counts_into_one_quest_exec_failure_table() {
        let game = sections("");
        let preset = WorldPreset::new(&game, SceneLayouts::default(), seed_table(), no_scripts());
        let kind = open_shen_resources::QuestExecType::SetQuestVar;

        let first = resource::<QuestExecFailures>(&preset);
        let second = resource::<QuestExecFailures>(&preset);
        first.record(open_shen_types::MainQuestId(351), kind);
        second.record(open_shen_types::MainQuestId(351), kind);

        let counted = preset.quest_exec_failures.snapshot();
        assert_eq!(counted[&(open_shen_types::MainQuestId(351), kind)], 2);
    }

    #[test]
    fn a_preset_world_carries_the_configured_world_audit_and_daily_rules() {
        let game = sections(
            "[world]\narea_polygon_check = true\n[world.speed_check]\nkick = true\n\
             [audit]\nurl = \"http://audit\"\nnickname_monthly_limit = 2\nauto_pass_hours = 1\n\
             [daily]\ntimezone = \"Asia/Shanghai\"\n",
        );
        let preset = WorldPreset::new(&game, SceneLayouts::default(), seed_table(), no_scripts());

        let scene = resource::<WorldSceneConfig>(&preset);
        assert!(scene.area_polygon_check);
        let expected = SpeedCheckConfig { enforce: false, kick: true };
        assert_eq!(scene.speed_check, expected);
        let audit = resource::<AuditRules>(&preset);
        assert!(audit.enabled);
        assert_eq!(audit.nickname_monthly_limit, 2);
        assert_eq!(audit.signature_monthly_limit, 5);
        assert_eq!(audit.auto_pass, Duration::from_secs(3600));
        let daily = resource::<DailyRules>(&preset);
        let shanghai: open_shen_types::TimeZone = "Asia/Shanghai".parse().unwrap();
        assert_eq!((daily.reset_hour, daily.timezone), (4, shanghai));
        assert_eq!(resource::<RefreshZone>(&preset).timezone, shanghai);
        #[cfg(feature = "world-home")]
        assert_eq!(
            resource::<open_shen_world_home::HomeWeekClock>(&preset).timezone,
            shanghai
        );
        assert_eq!(resource::<VisionTable>(&preset), seed_table());
    }

    #[test]
    fn the_pack_load_asks_for_world_spawns_only_with_the_switch_on() {
        let off = pack_areas(&sections("").world);
        assert_eq!(off, Area::ALL);

        let on = pack_areas(&sections("[world]\nworld_spawns = true\n").world);
        assert_eq!(on[..Area::ALL.len()], Area::ALL);
        assert_eq!(on[Area::ALL.len()..], [Area::WorldSpawns]);
    }

    #[test]
    fn a_preset_world_carries_the_group_gather_drop_interact_log_and_projector_sections() {
        let game = sections(
            "[groups]\nunload_delay_ms = 5000\nhalf_remote_level = \"VISION_LEVEL_LITTLE_REMOTE\"\n\
             unlisted_npc_born = true\n\
             [world.gather]\nrespawn_after_ms = 1000\n\
             [world.drop]\nmax_split_count = 4\n\
             [world.interact_log]\ninterval_ms = 2000\nlimit = 3\n\
             [world]\nstrict_projector_owner = true\n",
        );
        let preset = WorldPreset::without_vision(&game, SceneLayouts::default());
        let groups = resource::<GroupLoadConfig>(&preset);
        assert_eq!(groups.unload_delay, Duration::from_secs(5));
        assert_eq!(groups.max_unloads_per_pass, 50);
        assert_eq!(groups.half_remote_level, VisionLevel::LittleRemote);
        assert!(groups.unlisted_npc_born);
        let gather = resource::<GatherConfig>(&preset);
        assert_eq!(gather.respawn_after, Duration::from_secs(1));
        assert_eq!(gather.check_every, Duration::from_secs(60));
        let drop = resource::<DropConfig>(&preset);
        assert_eq!(drop.max_split_count, 4);
        let log = resource::<InteractLogLimit>(&preset);
        assert_eq!(
            (log.interval, log.limit, log.min_count),
            (Duration::from_secs(2), 3, 1)
        );
        assert!(resource::<ProjectorRules>(&preset).owner_only);
    }

    #[test]
    fn a_preset_world_carries_the_station_train_switch() {
        let off = WorldPreset::without_vision(&sections(""), SceneLayouts::default());
        let game = sections("[world]\nstation_train_state = true\n");
        let on = WorldPreset::without_vision(&game, SceneLayouts::default());

        assert!(!resource::<SnezhnayaTrainRules>(&off).station_state);
        assert!(resource::<SnezhnayaTrainRules>(&on).station_state);
    }

    #[test]
    fn a_preset_world_carries_the_ability_section() {
        let game = sections(
            "[ability]\nmax_instanced_modifier_id = 4000\nuse_server_override_map = true\n",
        );
        let preset = WorldPreset::without_vision(&game, SceneLayouts::default());

        let ability = resource::<AbilityConfig>(&preset);
        assert_eq!(ability.max_instanced_modifier_id, 4000);
        assert!(ability.use_server_override_map);
    }

    #[test]
    fn a_preset_world_carries_the_combat_hit_limits() {
        let game = sections(
            "[combat]\ncheck_hit_sender = true\nmax_hit_damage = 5000.0\nrecompute_damage = true\n",
        );
        let preset = WorldPreset::without_vision(&game, SceneLayouts::default());

        let limits = resource::<CombatLimits>(&preset);
        assert!(limits.check_hit_sender && limits.recompute_damage);
        assert_eq!(limits.max_hit_damage, Some(5000.0));
    }

    #[test]
    fn member_levels_map_each_gadget_row_by_its_level_name() {
        let row = |id, level: &str| GadgetRow {
            id: GadgetId(id),
            vision_level: level.to_owned(),
            ..GadgetRow::default()
        };

        let rows = [
            row(1, ""),
            row(2, "VISION_LEVEL_SUPER"),
            row(3, "VISION_LEVEL_HALF_REMOTE"),
            row(4, "VISION_LEVEL_LATER"),
        ];
        let levels = member_levels([], &rows);

        assert_eq!(
            levels.gadgets.get(&GadgetId(1)),
            Some(&RowLevel::Level(VisionLevel::Normal))
        );
        assert_eq!(
            levels.gadgets.get(&GadgetId(2)),
            Some(&RowLevel::Level(VisionLevel::Super))
        );
        assert_eq!(
            levels.gadgets.get(&GadgetId(3)),
            Some(&RowLevel::Level(VisionLevel::HalfRemote))
        );
        assert_eq!(levels.gadgets.get(&GadgetId(4)), Some(&RowLevel::Unknown));
        assert!(levels.monsters.is_empty());
    }

    #[test]
    fn member_levels_map_each_monster_row_by_its_level_name() {
        let row = |id, level: &str| MonsterRow {
            id: MonsterId(id),
            vision_level: level.to_owned(),
            ..MonsterRow::default()
        };

        let rows = [row(1, ""), row(2, "VISION_LEVEL_REMOTE")];
        let levels = member_levels(&rows, []);

        assert_eq!(
            levels.monsters.get(&MonsterId(1)),
            Some(&RowLevel::Level(VisionLevel::Normal))
        );
        assert_eq!(
            levels.monsters.get(&MonsterId(2)),
            Some(&RowLevel::Level(VisionLevel::Remote))
        );
        assert!(levels.gadgets.is_empty());
    }

    #[test]
    fn group_scripts_load_a_group_whose_table_names_a_gadget_state() {
        let block = "groups = { { id = 7, pos = { x = 0, y = 0, z = 0 } } }";
        let group = "gadgets = { { config_id = 1, gadget_id = 1, pos = { x = 0, y = 0, z = 0 }, \
                     level = 1, state = GadgetState.ChestLocked } }\n\
                     init_config = { suite = 1 }\n\
                     suites = { { gadgets = { 1 }, rand_weight = 100 } }\n";
        let scene = SCENE_3.replace("blocks = {}", "blocks = { 1 }").replace(
            "block_rects = {}",
            "block_rects = { { min = { x = -10, z = -10 }, max = { x = 10, z = 10 } } }",
        );
        let sources = [
            ("Scene/3/scene3.lua", scene.as_str()),
            ("Scene/3/scene3_block1.lua", block),
            ("Scene/3/scene3_group7.lua", group),
            ("Scene/groups_replacement.lua", "replacements = {}"),
        ]
        .map(|(path, source)| (path.to_owned(), source.as_bytes().to_vec()))
        .to_vec();
        let config = GroupLoadConfig::default();
        let levels = MemberLevels::default();
        let scripts = group_scripts(
            sources,
            &[SceneId(3)],
            &levels,
            &seed_table(),
            &config,
            VmLimits::default(),
        )
        .unwrap();
        let groups = &scripts.scenes.0[&SceneId(3)];
        assert!(
            groups
                .load_mesh
                .groups_at(Vec2::new(0.0, 0.0))
                .contains(&GroupId(7))
        );

        let game = sections("");
        let preset = WorldPreset::new(&game, SceneLayouts::default(), seed_table(), scripts);
        let mut world = World::new();
        preset.insert(&mut world);

        assert!(world.contains_resource::<ScriptInputs>());
        assert_eq!(world.resource::<SceneScripts>().0.len(), 1);
    }

    #[test]
    fn group_scripts_index_each_listed_groups_suites_configs_and_variables() {
        let block = "groups = { { id = 7, pos = { x = 0, y = 0, z = 0 } }, \
                     { id = 8, pos = { x = 0, y = 0, z = 0 } } }";
        let group = "monsters = { { config_id = 3, monster_id = 1, pos = { x = 0, y = 0, z = 0 } } }\n\
                     gadgets = { { config_id = 1, gadget_id = 1, pos = { x = 0, y = 0, z = 0 } }, \
                     { config_id = 3, gadget_id = 1, pos = { x = 0, y = 0, z = 0 } } }\n\
                     variables = { { config_id = 1, name = \"stage\", value = 0 }, \
                     { config_id = 2, name = \"Flag\", value = 1 } }\n\
                     init_config = { suite = 1 }\n\
                     suites = { { monsters = { 3 }, rand_weight = 100 }, \
                     { gadgets = { 1 }, rand_weight = 100 } }\n\
                     suite_disk = { [2] = { gadgets = { }, monsters = { }, regions = { }, \
                     triggers = { }, npcs = { }, variables = { } }, \
                     [5] = { gadgets = { }, monsters = { }, regions = { }, triggers = { }, \
                     npcs = { }, variables = { } } }\n";
        let scene = SCENE_3.replace("blocks = {}", "blocks = { 1 }").replace(
            "block_rects = {}",
            "block_rects = { { min = { x = -10, z = -10 }, max = { x = 10, z = 10 } } }",
        );
        let sources = [
            ("Scene/3/scene3.lua", scene.as_str()),
            ("Scene/3/scene3_block1.lua", block),
            ("Scene/3/scene3_group7.lua", group),
            ("Scene/3/scene3_group8.lua", "suites = {"),
            ("Scene/groups_replacement.lua", "replacements = {}"),
        ]
        .map(|(path, source)| (path.to_owned(), source.as_bytes().to_vec()))
        .to_vec();
        let scripts = group_scripts(
            sources,
            &[SceneId(3)],
            &MemberLevels::default(),
            &seed_table(),
            &GroupLoadConfig::default(),
            VmLimits::default(),
        )
        .unwrap();

        let facts = GroupFacts {
            suites: vec![1, 2, 5],
            configs: vec![1, 3],
            variables: vec!["stage".into(), "Flag".into()],
        };
        assert_eq!(scripts.groups.facts(7), Some(&facts));
        assert_eq!(scripts.groups.facts(8), None);
    }

    fn scripts_with(dummy_points: &str) -> Result<GroupScripts, SceneScriptError> {
        let sources = [
            ("Scene/3/scene3.lua", SCENE_3),
            ("Scene/3/scene3_dummy_points.lua", dummy_points),
            (
                "Scene/5/scene5_dummy_points.lua",
                "dummy_points = { a = 1 }",
            ),
            ("Scene/groups_replacement.lua", "replacements = {}"),
        ]
        .map(|(path, source)| (path.to_owned(), source.as_bytes().to_vec()))
        .to_vec();
        group_scripts(
            sources,
            &[SceneId(3), SceneId(7)],
            &MemberLevels::default(),
            &seed_table(),
            &GroupLoadConfig::default(),
            VmLimits::default(),
        )
    }

    #[test]
    fn dummy_points_load_for_scenes_with_a_meta_script_and_a_broken_file_stops_the_start() {
        let points = "dummy_points = { Q10101BookRoute2 = { pos = { x = 1, y = 2, z = 3 }, \
                      rot = { x = 0, y = 90, z = 0 } } }";

        let scripts = scripts_with(points).unwrap();

        let game = sections("");
        let preset = WorldPreset::new(&game, SceneLayouts::default(), seed_table(), scripts);
        let loaded = resource::<SceneDummyPoints>(&preset);
        let point = DummyPoint {
            pos: Vec3::new(1.0, 2.0, 3.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
        };

        assert_eq!(loaded.0[&SceneId(3)].get("Q10101BookRoute2"), Some(&point));
        assert_eq!(loaded.0.len(), 1);

        let broken = scripts_with("dummy_points = { a = { pos = { x = 1, y = 2, z = 3 } } }");
        assert!(matches!(
            broken,
            Err(SceneScriptError::BrokenDummyPoints(scenes)) if scenes == [SceneId(3)]
        ));
    }

    #[test]
    fn born_points_keep_the_first_of_each_scene_that_lists_some() {
        let list = "born_point_list = {\n\
            { pos = { x = 1, y = 2, z = 3 }, rot = { x = 0, y = 90, z = 0 } },\n\
            { pos = { x = 4, y = 5, z = 6 }, rot = { x = 0, y = 0, z = 0 } },\n\
        },\n\
        die_y = -1100,";
        let listing = SCENE_3.replace("die_y = -1100,", list);
        let sources = [
            ("Scene/3/scene3.lua", listing.as_str()),
            ("Scene/5/scene5.lua", SCENE_3),
        ]
        .map(|(path, source)| (path.to_owned(), source.as_bytes().to_vec()))
        .to_vec();
        let scripts = group_scripts(
            sources,
            &[SceneId(3), SceneId(5)],
            &MemberLevels::default(),
            &seed_table(),
            &GroupLoadConfig::default(),
            VmLimits::default(),
        )
        .unwrap();

        let preset = WorldPreset::new(
            &sections(""),
            SceneLayouts::default(),
            seed_table(),
            scripts,
        );
        let loaded = resource::<SceneBornPoints>(&preset);
        let first = DummyPoint {
            pos: Vec3::new(1.0, 2.0, 3.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
        };

        assert_eq!(loaded.0.len(), 1);
        assert_eq!(loaded.0[&SceneId(3)], first);
    }

    #[test]
    fn a_normal_row_gadget_far_from_its_group_pos_loads_the_group_around_it() {
        let block = "groups = { { id = 7, pos = { x = 0, y = 0, z = 0 } } }";
        let group = "gadgets = { { config_id = 1, gadget_id = 1, pos = { x = 500, y = 0, z = 500 }, \
                     level = 1 } }\n\
                     init_config = { suite = 1 }\n\
                     suites = { { gadgets = { 1 }, rand_weight = 100 } }\n";
        let scene = SCENE_3.replace("blocks = {}", "blocks = { 1 }").replace(
            "block_rects = {}",
            "block_rects = { { min = { x = -10, z = -10 }, max = { x = 600, z = 600 } } }",
        );
        let sources = [
            ("Scene/3/scene3.lua", scene.as_str()),
            ("Scene/3/scene3_block1.lua", block),
            ("Scene/3/scene3_group7.lua", group),
            ("Scene/groups_replacement.lua", "replacements = {}"),
        ]
        .map(|(path, source)| (path.to_owned(), source.as_bytes().to_vec()))
        .to_vec();
        let row = GadgetRow { id: GadgetId(1), ..GadgetRow::default() };
        let levels = member_levels([], &[row]);
        let scripts = group_scripts(
            sources,
            &[SceneId(3)],
            &levels,
            &seed_table(),
            &GroupLoadConfig::default(),
            VmLimits::default(),
        )
        .unwrap();
        let mesh = &scripts.scenes.0[&SceneId(3)].load_mesh;
        assert!(
            mesh.groups_at(Vec2::new(500.0, 500.0))
                .contains(&GroupId(7))
        );
    }

    #[test]
    fn a_normal_row_monster_far_from_its_group_pos_loads_the_group_around_it() {
        let block = "groups = { { id = 7, pos = { x = 0, y = 0, z = 0 } } }";
        let group = "monsters = { { config_id = 1, monster_id = 1, pos = { x = 500, y = 0, z = 500 }, \
                     level = 1 } }\n\
                     init_config = { suite = 1 }\n\
                     suites = { { monsters = { 1 }, rand_weight = 100 } }\n";
        let scene = SCENE_3.replace("blocks = {}", "blocks = { 1 }").replace(
            "block_rects = {}",
            "block_rects = { { min = { x = -10, z = -10 }, max = { x = 600, z = 600 } } }",
        );
        let sources = [
            ("Scene/3/scene3.lua", scene.as_str()),
            ("Scene/3/scene3_block1.lua", block),
            ("Scene/3/scene3_group7.lua", group),
            ("Scene/groups_replacement.lua", "replacements = {}"),
        ]
        .map(|(path, source)| (path.to_owned(), source.as_bytes().to_vec()))
        .to_vec();
        let row = MonsterRow { id: MonsterId(1), ..MonsterRow::default() };
        let levels = member_levels(&[row], []);
        let scripts = group_scripts(
            sources,
            &[SceneId(3)],
            &levels,
            &seed_table(),
            &GroupLoadConfig::default(),
            VmLimits::default(),
        )
        .unwrap();
        let mesh = &scripts.scenes.0[&SceneId(3)].load_mesh;
        assert!(
            mesh.groups_at(Vec2::new(500.0, 500.0))
                .contains(&GroupId(7))
        );
    }

    #[test]
    fn a_preset_world_carries_the_region_id_and_the_legendary_key_limit() {
        let game = sections("region_id = 4\n[player.bag]\nlegendary_key_limit = 6\n");
        let preset = WorldPreset::without_vision(&game, SceneLayouts::default());
        let unset = WorldPreset::without_vision(&sections(""), SceneLayouts::default());

        assert_eq!(resource::<RegionId>(&preset), RegionId(4));
        assert_eq!(resource::<LegendaryKeyLimit>(&preset), LegendaryKeyLimit(6));
        assert_eq!(resource::<RegionId>(&unset), RegionId(0));
        assert_eq!(resource::<LegendaryKeyLimit>(&unset), LegendaryKeyLimit(3));
    }

    #[test]
    fn a_preset_world_carries_the_auto_born_avatar() {
        let on = sections("[debug]\nauto_born = true\n");
        let preset = WorldPreset::without_vision(&on, SceneLayouts::default());
        let aether = open_shen_types::AvatarId(10000005);
        assert_eq!(resource::<AutoBorn>(&preset), AutoBorn(Some(aether)));

        let unset = WorldPreset::without_vision(&sections(""), SceneLayouts::default());
        assert_eq!(resource::<AutoBorn>(&unset), AutoBorn(None));
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn every_new_world_holds_the_builder_activity_kinds() {
        use open_shen_feature_activity::{ActivityKind, ActivityKinds};
        use open_shen_resources::NewActivityType;

        let kinds = ActivityKinds::new(vec![ActivityKind::base(NewActivityType::Dig)]).unwrap();
        let preset = WorldPreset::without_vision(&sections(""), SceneLayouts::default())
            .with_activity_kinds(kinds);
        let (mut first, mut second) = (World::new(), World::new());
        preset.insert(&mut first);
        preset.insert(&mut second);

        for world in [&first, &second] {
            let held = world.resource::<ActivityKinds>();
            assert!(held.get(NewActivityType::Dig).is_some());
        }
    }

    #[test]
    fn a_preset_world_carries_the_bag_store_overrides() {
        let game = sections("[player.bag]\nrelics = { soft = 10, hard = 20 }\n");
        let preset = WorldPreset::without_vision(&game, SceneLayouts::default());
        let expected = BagOverrides {
            relics: Some(Limit { soft: 10, hard: 20 }),
            ..BagOverrides::default()
        };

        let unset = WorldPreset::without_vision(&sections(""), SceneLayouts::default());

        assert_eq!(resource::<BagOverrides>(&preset), expected);
        assert_eq!(resource::<BagOverrides>(&unset), BagOverrides::default());
    }

    #[test]
    fn a_preset_world_carries_the_team_limits() {
        let game = sections("[player.teams]\nmax_teams = 10\n");
        let preset = WorldPreset::without_vision(&game, SceneLayouts::default());
        let expected = TeamLimits { default_teams: 4, max_teams: 10 };
        let unset = WorldPreset::without_vision(&sections(""), SceneLayouts::default());

        assert_eq!(resource::<TeamLimits>(&preset), expected);
        assert_eq!(resource::<TeamLimits>(&unset), TeamLimits::default());
    }

    #[test]
    fn the_vision_table_takes_each_overlay_row_by_its_level_name() {
        let table = seed_table();
        let remote = VisionSpec { grid_width_m: 250, range_m: 1000 };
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
        let error = overlay_table(&overlay(rows)).unwrap_err();
        assert!(matches!(error, VisionError::UnknownLevel(name) if name == "VISION_LEVEL_NORMALL"));
    }

    #[test]
    fn a_pack_without_a_vision_overlay_starts_with_the_seed_table() {
        assert_eq!(vision_table(None).unwrap(), seed_table());
    }

    #[test]
    fn an_empty_vision_overlay_refuses_the_start() {
        let error = vision_table(Some(&VisionRows::default())).unwrap_err();

        assert!(matches!(
            error,
            VisionError::Table(AoiError::MissingVision(VisionLevel::Normal))
        ));
        assert!(matches!(GameError::from(error), GameError::Vision(_)));
    }

    #[test]
    fn a_bad_vision_overlay_refuses_the_start() {
        let mut misspelt = seed_rows();
        misspelt[0].level = "VISION_LEVEL_NORMALL".to_owned();
        let mut zero_width = seed_rows();
        zero_width[2].grid_width_m = 0;
        let mut short = seed_rows();
        short.pop();

        let refuse = |rows| vision_table(Some(&overlay(rows))).unwrap_err();
        assert!(matches!(refuse(misspelt), VisionError::UnknownLevel(_)));
        assert!(matches!(
            refuse(zero_width),
            VisionError::Table(AoiError::ZeroWidth(VisionLevel::Remote))
        ));
        assert!(matches!(
            refuse(short),
            VisionError::Table(AoiError::MissingVision(_))
        ));
    }

    #[test]
    fn a_good_vision_overlay_is_taken_over_the_seed() {
        let mut rows = seed_rows();
        rows[0].range_m = 120;
        let table = vision_table(Some(&overlay(rows))).unwrap();
        assert_eq!(table.get(VisionLevel::Normal).range_m, 120);
    }

    #[test]
    fn the_audit_is_off_without_a_url() {
        let preset = WorldPreset::new(
            &sections(""),
            SceneLayouts::default(),
            seed_table(),
            no_scripts(),
        );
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
        let error = require_main_scene(&SceneLayouts::default()).unwrap_err();

        assert!(require_main_scene(&layouts).is_ok());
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
