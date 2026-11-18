use open_shen_ecs::prelude::*;
use open_shen_types::{SceneId, Vec3};

use crate::scene::SceneRoot;

/// Where a player needs blocks and groups loaded; follows every move of the player's eye.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct LoadAnchor {
    pub scene: Entity,
    pub scene_id: SceneId,
    pub pos: Vec3,
}

/// Writes through `set_if_neq`, so `Changed<LoadAnchor>` fires only when the anchor moved.
pub fn set_anchor(world: &mut World, player: Entity, scene: Entity, pos: Vec3) {
    let Some(scene_id) = world.get::<SceneRoot>(scene).map(|root| root.id) else {
        return;
    };
    let anchor = LoadAnchor {
        scene,
        scene_id,
        pos,
    };
    match world.get_mut::<LoadAnchor>(player) {
        Some(mut held) => {
            held.set_if_neq(anchor);
        }
        None => {
            world.entity_mut(player).insert(anchor);
        }
    }
}
