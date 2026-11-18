//! Sight; until the grid lands, every player in a scene sees everything in it.

use open_shen_ecs::prelude::*;
use open_shen_types::Uid;

use crate::ids::InScene;
use crate::scene::players_in_scene;

/// Players viewing `entity`, in peer order; other players' avatars are always among them.
pub fn viewers_of(world: &World, entity: Entity) -> Vec<Uid> {
    world
        .get::<InScene>(entity)
        .map(|in_scene| players_in_scene(world, in_scene.scene))
        .unwrap_or_default()
}
