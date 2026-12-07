use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    EnterMapLayerReq, EnterMapLayerRsp, Retcode, UnlockMapLayerGroupReq, UnlockMapLayerGroupRsp,
};
use open_shen_types::SceneId;

use crate::event::{PlayerEventKind, emit_player};

/// The layers quests unlocked and the groups the client asked to open, where absent equals empty.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct MapLayers {
    pub(crate) layers: BTreeSet<u32>,
    pub(crate) groups: BTreeSet<u32>,
}

/// Recovered `SET_MAP_LAYER_UNLOCK_STATE`.
///
/// A layer placed in no scene refuses the whole list.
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

    let mut held = held_layers(world, player);
    let mut changed = false;
    for &layer in layers {
        changed |= if unlocked {
            held.layers.insert(layer)
        } else {
            held.layers.remove(&layer)
        };
    }

    if !changed {
        return Ok(false);
    }

    world.entity_mut(player).insert(held);
    emit_player(world, player, PlayerEventKind::MapLayersChanged);

    Ok(true)
}

/// 7.2's `UnlockMapLayerGroupReq`, sent on walking into a layer of a locked group.
pub fn unlock_map_layer_group(
    world: &mut World,
    player: Entity,
    group: u32,
) -> Result<bool, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    if data.scene().map_layer_group_scene(group).is_none() {
        return Err(Retcode::FAIL);
    }

    let mut held = held_layers(world, player);
    if !held.groups.insert(group) {
        return Ok(false);
    }

    world.entity_mut(player).insert(held);
    emit_player(world, player, PlayerEventKind::MapLayersChanged);

    Ok(true)
}

pub(super) fn on_unlock_map_layer_group(
    world: &mut World,
    ctx: &HandlerCtx,
    req: UnlockMapLayerGroupReq,
) -> UnlockMapLayerGroupRsp {
    let retcode = match unlock_map_layer_group(world, ctx.player, req.map_layer_group_id) {
        Ok(_) => Retcode::SUCC,
        Err(retcode) => retcode,
    };
    UnlockMapLayerGroupRsp {
        retcode: retcode.0,
        ..UnlockMapLayerGroupRsp::default()
    }
}

/// 7.2's report of the layer walked into.
///
/// Nothing keeps it, and the client drops the reply.
pub(super) fn on_enter_map_layer(
    _: &mut World,
    _: &HandlerCtx,
    _: EnterMapLayerReq,
) -> EnterMapLayerRsp {
    EnterMapLayerRsp {
        retcode: Retcode::SUCC.0,
        ..EnterMapLayerRsp::default()
    }
}

/// Every map layer scene with its unlocked layers.
///
/// The 7.2 client adds its own defaults.
pub fn map_layer_scenes(world: &World, player: Entity) -> BTreeMap<SceneId, BTreeSet<u32>> {
    let tables = world.resource::<GameData>().0.scene();
    let mut scenes = empty_layer_scenes(world);
    for &layer in held_layers(world, player).layers.iter() {
        if let Some(scene) = tables.map_layer_scene(layer) {
            scenes.entry(scene).or_default().insert(layer);
        }
    }

    scenes
}

/// Every map layer scene with the groups it shows: those asked for and the unlocked layers'.
pub fn map_layer_group_scenes(world: &World, player: Entity) -> BTreeMap<SceneId, BTreeSet<u32>> {
    let tables = world.resource::<GameData>().0.scene();
    let held = held_layers(world, player);
    let layer_groups = held
        .layers
        .iter()
        .filter_map(|&layer| tables.map_layer_group(layer));

    let mut scenes = empty_layer_scenes(world);
    for group in held.groups.iter().copied().chain(layer_groups) {
        if let Some(scene) = tables.map_layer_group_scene(group) {
            scenes.entry(scene).or_default().insert(group);
        }
    }

    scenes
}

fn held_layers(world: &World, player: Entity) -> MapLayers {
    world.get::<MapLayers>(player).cloned().unwrap_or_default()
}

/// The scene of every map layer group, so a scene with nothing unlocked still gets its info.
fn empty_layer_scenes(world: &World) -> BTreeMap<SceneId, BTreeSet<u32>> {
    let tables = world.resource::<GameData>().0.scene();
    tables
        .map_layer_groups
        .iter()
        .filter_map(|row| tables.map_layer_group_scene(row.id))
        .map(|scene| (scene, BTreeSet::new()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::testing::Harness;
    use crate::scene_progress::tests::{
        CHASM_GROUP, CHASM_LAYER, OTHER_WORLD, SUB_LAYER, TEYVAT, TEYVAT_GROUP, TEYVAT_LAYER,
        UNPLACED_GROUP, UNPLACED_LAYER,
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
        assert_eq!(held.layers, BTreeSet::from([TEYVAT_LAYER]));
        assert_eq!(changes(&mut harness), 2);
    }

    #[test]
    fn a_set_that_moves_nothing_writes_no_layers_and_tells_no_one() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let world = &mut harness.world;

        let relocked = set_map_layers(world, player, &[CHASM_LAYER], false);

        assert_eq!(relocked, Ok(false));
        assert_eq!(world.get::<MapLayers>(player), None);
        assert_eq!(changes(&mut harness), 0);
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
    fn a_group_unlocks_once_and_an_unplaced_one_is_refused() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let world = &mut harness.world;

        let first = unlock_map_layer_group(world, player, CHASM_GROUP);
        let again = unlock_map_layer_group(world, player, CHASM_GROUP);
        let unplaced = unlock_map_layer_group(world, player, UNPLACED_GROUP);

        assert_eq!((first, again), (Ok(true), Ok(false)));
        assert_eq!(unplaced, Err(Retcode::FAIL));
        let held = world.get::<MapLayers>(player).unwrap();
        assert_eq!(held.groups, BTreeSet::from([CHASM_GROUP]));
        assert_eq!(changes(&mut harness), 1);
    }

    #[test]
    fn the_group_request_answers_with_the_unlock_retcode() {
        let mut harness = Harness::spawned();
        let ctx = harness.ctx();
        let req = |group| UnlockMapLayerGroupReq {
            map_layer_group_id: group,
            ..UnlockMapLayerGroupReq::default()
        };

        let unlocked = on_unlock_map_layer_group(&mut harness.world, &ctx, req(TEYVAT_GROUP));
        let refused = on_unlock_map_layer_group(&mut harness.world, &ctx, req(UNPLACED_GROUP));

        assert_eq!(unlocked.retcode, Retcode::SUCC.0);
        assert_eq!(refused.retcode, Retcode::FAIL.0);
    }

    #[test]
    fn every_layer_scene_is_listed_with_its_unlocked_layers_and_shown_groups() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let empty = BTreeMap::from([(TEYVAT, BTreeSet::new()), (OTHER_WORLD, BTreeSet::new())]);
        assert_eq!(map_layer_scenes(&harness.world, player), empty);
        assert_eq!(map_layer_group_scenes(&harness.world, player), empty);

        set_map_layers(&mut harness.world, player, &[TEYVAT_LAYER], true).unwrap();
        unlock_map_layer_group(&mut harness.world, player, CHASM_GROUP).unwrap();

        let layers = BTreeMap::from([
            (TEYVAT, BTreeSet::from([TEYVAT_LAYER])),
            (OTHER_WORLD, BTreeSet::new()),
        ]);
        let groups = BTreeMap::from([
            (TEYVAT, BTreeSet::from([TEYVAT_GROUP])),
            (OTHER_WORLD, BTreeSet::from([CHASM_GROUP])),
        ]);
        assert_eq!(map_layer_scenes(&harness.world, player), layers);
        assert_eq!(map_layer_group_scenes(&harness.world, player), groups);
    }
}
