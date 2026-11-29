//! Official `PlayerSceneComp::hitTree`: an open-world tree hit dropping wood at `drop_pos`.

use open_shen_ecs::prelude::*;
use open_shen_player_core::scene_progress::{
    self, HitOutcome, HitTreeRules, HitTrees, ObtainedWoodTypes,
};
use open_shen_proto::game::{ActionReasonType, GadgetBornType, HitTreeNotify};
use open_shen_resources::TREE_TYPES;
use open_shen_types::{EntityId, ItemLimitType, Vec3};
use open_shen_world_gadget::trifle::DropOrigin;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::kind::SceneKind;
use tracing::{debug, warn};

use super::monster_drop::{drop_for, player_level};

pub(super) fn register(r: &mut Registrar) {
    r.on_notify(on_hit_tree);
}

fn on_hit_tree(world: &mut World, ctx: &HandlerCtx, notify: HitTreeNotify) {
    let tree_type = notify.tree_type;
    if tree_type == 0 || tree_type as usize > TREE_TYPES.len() {
        debug!("uid {} hit invalid tree type {tree_type}", ctx.uid);
        return;
    }
    let Some(presence) = world.get::<ScenePresence>(ctx.player).copied() else {
        return;
    };
    if presence.kind != SceneKind::BigWorld {
        return;
    }
    let Some(rules) = HitTreeRules::of(world) else {
        warn!("no hit tree const values, tree hits drop nothing");
        return;
    };

    let now = world.resource::<WallClock>().now();
    let roll = world.resource_mut::<WorldRng>().range(1..=100);
    let tree_pos = notify.tree_pos.as_ref().map_or(Vec3::ZERO, from_vector);
    let mut trees = world
        .get::<HitTrees>(ctx.player)
        .cloned()
        .unwrap_or_default();
    let outcome = scene_progress::hit(&mut trees, &rules, tree_type, tree_pos, now, roll);
    world.entity_mut(ctx.player).insert(trees);
    if outcome != HitOutcome::Dropped {
        return;
    }

    let drop_pos = notify.drop_pos.as_ref().map_or(Vec3::ZERO, from_vector);
    drop_wood(world, ctx, presence.scene, tree_type, drop_pos);
}

/// The tree's drop row rolled once at `drop_pos`; wood that landed marks the tree type obtained.
fn drop_wood(world: &mut World, ctx: &HandlerCtx, scene: Entity, tree_type: u32, pos: Vec3) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.gadget().tree_drops.get(tree_type) else {
        debug!("tree type {tree_type} has no drop row");
        return;
    };

    let origin = DropOrigin {
        scene,
        pos,
        rot: Vec3::ZERO,
        source: EntityId::from_raw(0),
        born: GadgetBornType::NONE,
        owner: ctx.uid,
        reason: ActionReasonType::HIT_TREE_DROP,
        item_limit: ItemLimitType::HIT_TREE_DROP,
        room: 0,
    };
    let level = player_level(world, ctx.uid);
    let items = drop_for(world, &origin, row.drop_id, 1, level);
    if items.is_empty() {
        return;
    }

    mark_obtained(world, ctx.player, tree_type);
    #[cfg(feature = "feature-home")]
    open_shen_feature_home::watchers::wood_obtained(world, ctx.player, wood_count(&data, &items));
}

/// Official `obtained_wood_type_set_`: the tree types that ever gave wood.
pub(super) fn mark_obtained(world: &mut World, player: Entity, tree_type: u32) {
    let mut woods = world
        .get::<ObtainedWoodTypes>(player)
        .cloned()
        .unwrap_or_default();
    if woods.0.insert(tree_type) {
        world.entity_mut(player).insert(woods);
    }
}

/// Official `triggerObtainWood`: the `MATERIAL_WOOD` items' counts.
#[cfg(feature = "feature-home")]
pub(super) fn wood_count(
    data: &open_shen_resources::ResourcePack,
    items: &[open_shen_types::ItemCount],
) -> u32 {
    use open_shen_resources::MaterialType;

    let is_wood = |item: &&open_shen_types::ItemCount| {
        let row = data.item().materials.get(item.item);
        row.is_some_and(|row| row.material_type == MaterialType::Wood)
    };
    items
        .iter()
        .filter(is_wood)
        .fold(0, |sum, item| sum.saturating_add(item.count))
}
