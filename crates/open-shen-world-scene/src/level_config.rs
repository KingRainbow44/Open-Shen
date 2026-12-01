//! Official `SceneEntity::level_config_name_vec_`: the level entity configs a scene holds.

use open_shen_ecs::prelude::*;
use tracing::warn;

use crate::info::InfoHooks;
use crate::scene::SceneRoot;

/// The scene row's config first, then each one added; only names the pack holds.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct LevelConfigs(pub Vec<String>);

/// Official `addInitLevelConfig`: a config the pack lacks is refused, nothing added.
pub fn add_level_config(world: &mut World, scene: Entity, name: &str) -> bool {
    let added = push_level_config(world, scene, name);
    if added {
        run_changed_hooks(world, scene);
    }
    added
}

/// Back to the scene row's config alone, as official's fresh `createSceneEntity`.
pub fn reset_level_configs(world: &mut World, scene: Entity) {
    init_level_configs(world, scene);
    run_changed_hooks(world, scene);
}

/// At spawn, before the spawned hooks build the scene's abilities from it.
pub(crate) fn init_level_configs(world: &mut World, scene: Entity) {
    world.entity_mut(scene).insert(LevelConfigs::default());
    let Some(name) = row_config(world, scene) else {
        return;
    };
    if !name.is_empty() {
        push_level_config(world, scene, &name);
    }
}

fn push_level_config(world: &mut World, scene: Entity, name: &str) -> bool {
    if !in_pack(world, name) {
        warn!("level entity config {name} is not in the pack, {scene} goes without it");
        return false;
    }

    let mut entity = world.entity_mut(scene);
    let mut configs = entity.entry::<LevelConfigs>().or_default().into_mut();
    configs.0.push(name.to_owned());
    true
}

fn run_changed_hooks(world: &mut World, scene: Entity) {
    let hooks = world.resource::<InfoHooks>().level_configs_changed.clone();
    for hook in hooks {
        hook(world, scene);
    }
}

/// Official `fillSceneDataNotify`: every held config but the scene row's own.
pub(crate) fn notified_level_configs(world: &World, scene: Entity) -> Vec<String> {
    let Some(configs) = world.get::<LevelConfigs>(scene) else {
        return Vec::new();
    };
    let own = row_config(world, scene).unwrap_or_default();

    configs
        .0
        .iter()
        .filter(|name| **name != own)
        .cloned()
        .collect()
}

fn row_config(world: &World, scene: Entity) -> Option<String> {
    let id = world.get::<SceneRoot>(scene)?.id;
    let data = &world.resource::<GameData>().0;
    let row = data.scene().scenes.get(id)?;
    Some(row.level_entity_config.clone())
}

fn in_pack(world: &World, name: &str) -> bool {
    let data = &world.resource::<GameData>().0;
    data.try_ability()
        .is_some_and(|ability| ability.level_entities.contains_key(name))
}

#[cfg(test)]
mod tests {
    use open_shen_types::SceneId;

    use super::*;
    use crate::kind::SceneKind;
    use crate::scene::get_or_spawn_scene_of_kind;
    use crate::testing::{self, DUNGEON, DUNGEON_LEVEL, EXTRA_LEVEL};

    fn held(world: &World, scene: Entity) -> Vec<&str> {
        let configs = world.get::<LevelConfigs>(scene).unwrap();
        configs.0.iter().map(String::as_str).collect()
    }

    #[test]
    fn a_scene_spawns_holding_its_rows_config_when_the_pack_has_it() {
        let mut harness = testing::harness();
        let world = &mut harness.world;

        let dungeon = get_or_spawn_scene_of_kind(world, DUNGEON, SceneKind::Dungeon).unwrap();
        let big_world = get_or_spawn_scene_of_kind(world, SceneId(3), SceneKind::BigWorld).unwrap();

        assert_eq!(held(world, dungeon), [DUNGEON_LEVEL]);
        assert!(held(world, big_world).is_empty());
    }

    #[test]
    fn an_added_config_follows_the_rows_and_a_missing_one_is_refused() {
        let mut harness = testing::harness();
        let world = &mut harness.world;
        let dungeon = get_or_spawn_scene_of_kind(world, DUNGEON, SceneKind::Dungeon).unwrap();

        assert!(add_level_config(world, dungeon, EXTRA_LEVEL));
        assert!(!add_level_config(world, dungeon, "Level_NotInThePack"));

        assert_eq!(held(world, dungeon), [DUNGEON_LEVEL, EXTRA_LEVEL]);
        assert_eq!(notified_level_configs(world, dungeon), [EXTRA_LEVEL]);
    }

    #[test]
    fn a_reset_keeps_only_the_rows_config() {
        let mut harness = testing::harness();
        let world = &mut harness.world;
        let dungeon = get_or_spawn_scene_of_kind(world, DUNGEON, SceneKind::Dungeon).unwrap();
        add_level_config(world, dungeon, EXTRA_LEVEL);

        reset_level_configs(world, dungeon);

        assert_eq!(held(world, dungeon), [DUNGEON_LEVEL]);
        assert!(notified_level_configs(world, dungeon).is_empty());
    }
}
