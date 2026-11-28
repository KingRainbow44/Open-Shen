use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_types::SceneId;

use crate::event::{PlayerEventKind, emit_player};

/// Unlocked layer ids; absent until a quest sets one, so an untouched save sends no layers.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct MapLayers(pub(crate) BTreeSet<u32>);

/// Recovered `SET_MAP_LAYER_UNLOCK_STATE`; a layer placed in no scene refuses the whole list.
pub fn set_map_layers(
    world: &mut World,
    player: Entity,
    layers: &[u32],
    unlocked: bool,
) -> Result<bool, u32> {
    let data = world.resource::<GameData>().0.clone();
    let unplaced = layers
        .iter()
        .find(|&&layer| data.scene().map_layer_scene(layer).is_none());
    if let Some(&layer) = unplaced {
        return Err(layer);
    }

    let mut held = world
        .entity_mut(player)
        .take::<MapLayers>()
        .unwrap_or_default();
    let mut changed = false;
    for &layer in layers {
        changed |= if unlocked {
            held.0.insert(layer)
        } else {
            held.0.remove(&layer)
        };
    }
    world.entity_mut(player).insert(held);
    if changed {
        emit_player(world, player, PlayerEventKind::MapLayersChanged);
    }

    Ok(changed)
}

/// Every scene holding a map layer, with its unlocked ones; empty before any layer was set.
pub fn map_layer_scenes(world: &World, player: Entity) -> BTreeMap<SceneId, BTreeSet<u32>> {
    let mut scenes = BTreeMap::new();
    let Some(held) = world.get::<MapLayers>(player) else {
        return scenes;
    };

    let tables = world.resource::<GameData>().0.scene();
    for row in tables.map_layers.iter() {
        let Some(scene) = tables.map_layer_scene(row.id) else {
            continue;
        };
        let layers: &mut BTreeSet<u32> = scenes.entry(scene).or_default();
        if held.0.contains(&row.id) {
            layers.insert(row.id);
        }
    }

    scenes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::testing::Harness;
    use crate::scene_progress::tests::{
        CHASM_LAYER, OTHER_WORLD, SUB_LAYER, TEYVAT, TEYVAT_LAYER, UNPLACED_LAYER,
    };

    fn changes(harness: &mut Harness) -> usize {
        harness.settle();
        harness
            .events()
            .into_iter()
            .filter(|kind| *kind == PlayerEventKind::MapLayersChanged)
            .count()
    }

    #[test]
    fn map_layers_unlock_and_relock_with_one_event_per_moving_set() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let world = &mut harness.world;

        let unlocked = set_map_layers(world, player, &[TEYVAT_LAYER, SUB_LAYER], true);
        let again = set_map_layers(world, player, &[TEYVAT_LAYER], true);
        let relocked = set_map_layers(world, player, &[SUB_LAYER, CHASM_LAYER], false);

        assert_eq!((unlocked, again, relocked), (Ok(true), Ok(false), Ok(true)));
        let held = world.get::<MapLayers>(player).unwrap();
        assert_eq!(held.0, BTreeSet::from([TEYVAT_LAYER]));
        assert_eq!(changes(&mut harness), 2);
    }

    #[test]
    fn a_layer_in_no_scene_refuses_the_list_and_writes_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let world = &mut harness.world;

        let refused = set_map_layers(world, player, &[TEYVAT_LAYER, UNPLACED_LAYER], true);

        assert_eq!(refused, Err(UNPLACED_LAYER));
        assert_eq!(world.get::<MapLayers>(player), None);
        assert_eq!(changes(&mut harness), 0);
    }

    #[test]
    fn layer_scenes_list_every_layer_scene_once_a_layer_was_set() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        assert!(map_layer_scenes(&harness.world, player).is_empty());

        set_map_layers(&mut harness.world, player, &[SUB_LAYER], true).unwrap();
        set_map_layers(&mut harness.world, player, &[SUB_LAYER], false).unwrap();
        set_map_layers(&mut harness.world, player, &[TEYVAT_LAYER], true).unwrap();

        let expected = BTreeMap::from([
            (TEYVAT, BTreeSet::from([TEYVAT_LAYER])),
            (OTHER_WORLD, BTreeSet::new()),
        ]);
        assert_eq!(map_layer_scenes(&harness.world, player), expected);
    }
}
