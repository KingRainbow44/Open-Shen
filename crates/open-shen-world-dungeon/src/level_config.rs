//! A dungeon's level entity configs: official `tryAddLevelConfigBeforeNotify` and its callers.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::DungeonDataType;
use open_shen_types::DungeonId;
use open_shen_world_scene::level_config::{add_level_config, reset_level_configs};
use tracing::warn;

use crate::data::data_key;
use crate::instance::DungeonScene;

/// A refused entry's instance, its configs still on the scene `drop_unused` kept.
#[derive(Component, Clone, Debug)]
pub(crate) struct DroppedLevelConfigs {
    dungeon: DungeonId,
    ids: BTreeMap<u32, u32>,
}

pub(crate) fn keep_dropped_level_configs(world: &mut World, scene: Entity) {
    let Some(instance) = world.get::<DungeonScene>(scene) else {
        return;
    };
    let dropped = DroppedLevelConfigs {
        dungeon: instance.def.id,
        ids: instance.level_config_ids.clone(),
    };

    world.entity_mut(scene).insert(dropped);
}

/// At creation; the same dungeon on its dropped scene keeps the configs, so ability ids hold.
pub(crate) fn init_level_configs(
    world: &mut World,
    scene: Entity,
    dungeon: DungeonId,
    weights: &[(u32, u32)],
) {
    let dropped = world.entity_mut(scene).take::<DroppedLevelConfigs>();
    if let Some(dropped) = dropped.filter(|dropped| dropped.dungeon == dungeon) {
        if let Some(mut instance) = world.get_mut::<DungeonScene>(scene) {
            instance.level_config_ids = dropped.ids;
        }
        return;
    }

    // drop_unused can leave the scene entity, so the last instance's configs go first.
    reset_level_configs(world, scene);
    add_rolled_level_config(world, scene, weights);
}

/// Official `randDungeonLevelConfigId` at creation, kept as `DUNGEON_DATA_LEVEL_CONFIG_ID`.
fn add_rolled_level_config(world: &mut World, scene: Entity, weights: &[(u32, u32)]) {
    let id = world
        .resource_mut::<WorldRng>()
        .pick_weighted(weights)
        .copied()
        .unwrap_or(0);
    add_level_config_set(
        world,
        scene,
        DungeonDataType::DUNGEON_DATA_LEVEL_CONFIG_ID,
        id,
    );
}

/// Official `tryAddLevelConfigBeforeNotify`: an id of 0 or without rows adds and keeps nothing.
pub(crate) fn add_level_config_set(
    world: &mut World,
    scene: Entity,
    kind: DungeonDataType,
    id: u32,
) {
    if id == 0 || !add_level_configs(world, scene, id) {
        return;
    }
    if let Some(mut instance) = world.get_mut::<DungeonScene>(scene) {
        instance.level_config_ids.insert(data_key(kind), id);
    }
}

/// Official `findDungeonLevelConfigVec`, then `addInitLevelConfig` on each; false without rows.
pub fn add_level_configs(world: &mut World, scene: Entity, id: u32) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let rows = data.dungeon().level_entities.get(id);
    if rows.is_empty() {
        warn!("level config {id} has no level entity configs, {scene} goes without it");
        return false;
    }

    for row in rows {
        add_level_config(world, scene, &row.level_config_name);
    }
    true
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_world_scene::level_config::LevelConfigs;

    use super::*;
    use crate::testing::{
        FIGHT, FIRE_LEVEL, Harness, LEVEL_SET, LEVELLED, MONTHLY_LEVEL, MONTHLY_SET, OWNER,
        WATER_LEVEL,
    };

    fn held(harness: &Harness) -> Vec<String> {
        let scene = harness.dungeon_scene().unwrap();
        harness.world.get::<LevelConfigs>(scene).unwrap().0.clone()
    }

    #[test]
    fn a_created_dungeon_holds_every_config_of_its_rolled_level_config_in_order() {
        let mut harness = Harness::new();

        harness.enter(OWNER, LEVELLED);

        assert_eq!(held(&harness), [FIRE_LEVEL, WATER_LEVEL]);
        let kept = &harness.instance().level_config_ids;
        assert_eq!(kept, &BTreeMap::from([(3, LEVEL_SET)]));
    }

    #[test]
    fn a_dungeon_without_weights_rolls_no_level_config() {
        let mut harness = Harness::new();

        harness.enter(OWNER, FIGHT);

        assert!(held(&harness).is_empty());
        assert!(harness.instance().level_config_ids.is_empty());
    }

    #[test]
    fn a_level_config_id_without_rows_adds_and_keeps_nothing() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let scene = harness.dungeon_scene().unwrap();
        let world = &mut harness.world;

        add_level_config_set(
            world,
            scene,
            DungeonDataType::DUNGEON_DATA_TOWER_FLOOR_LEVEL_CONFIG_ID,
            404,
        );
        assert!(!add_level_configs(world, scene, 404));
        add_level_config_set(
            world,
            scene,
            DungeonDataType::DUNGEON_DATA_TOWER_MONTHLY_LEVEL_CONFIG_ID,
            MONTHLY_SET,
        );

        assert_eq!(held(&harness), [MONTHLY_LEVEL]);
        let kept = &harness.instance().level_config_ids;
        assert_eq!(kept, &BTreeMap::from([(4, MONTHLY_SET)]));
    }

    #[test]
    fn added_level_configs_are_not_kept_as_dungeon_data() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let scene = harness.dungeon_scene().unwrap();

        assert!(add_level_configs(&mut harness.world, scene, LEVEL_SET));

        assert_eq!(held(&harness), [FIRE_LEVEL, WATER_LEVEL]);
        assert!(harness.instance().level_config_ids.is_empty());
    }
}
