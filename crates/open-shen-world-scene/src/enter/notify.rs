use open_shen_ecs::prelude::*;
use open_shen_proto::game::PlayerEnterSceneNotify;

use crate::enter::transfer::{Entering, LastEnterToken, Origin};
use crate::scene::{SceneStamp, scene_entity};
use crate::world::WorldState;

/// Grasscutter's `world_type` values, unverified against the 7.2 client.
const BIG_WORLD_TYPE: u32 = 1;
const HOME_WORLD_TYPE: u32 = 64;

/// Scene tags stay empty until 039 resolves the active tags of a scene.
pub(crate) fn player_enter_scene_notify(
    world: &mut World,
    player: Entity,
    entering: &Entering,
) -> PlayerEnterSceneNotify {
    let owner = world.resource::<WorldState>().owner;
    let stamp = scene_entity(world, entering.dest.scene_id)
        .and_then(|scene| world.get::<SceneStamp>(scene))
        .cloned()
        .unwrap_or_default();
    let world_level = world
        .resource::<PlayerIndex>()
        .get(owner)
        .and_then(|owner| world.get::<WorldLevel>(owner))
        .map_or(0, |level| level.0);
    let world_type = match world.resource::<WorldOwner>().kind {
        WorldKind::Big => BIG_WORLD_TYPE,
        WorldKind::Home => HOME_WORLD_TYPE,
    };
    let dest = entering.dest;
    let mut notify = PlayerEnterSceneNotify {
        scene_id: dest.scene_id.0,
        pos: Some(to_vector(dest.pos)),
        r#type: entering.enter_type,
        enter_reason: entering.reason.code(),
        target_uid: owner.0,
        world_level,
        enter_scene_token: entering.token.0,
        scene_begin_time: stamp.begin.0,
        scene_transaction: stamp.transaction,
        // Official `!old_token`: no entry yet since the player was loaded.
        is_first_login_enter_scene: world.get::<LastEnterToken>(player).is_none(),
        dungeon_id: dest.dungeon.map_or(0, |dungeon| dungeon.0),
        world_type,
        ..PlayerEnterSceneNotify::default()
    };
    if let Origin::InWorld { scene_id, pos, .. } = entering.origin {
        notify.prev_scene_id = scene_id.0;
        notify.prev_pos = Some(to_vector(pos));
    }
    notify
}
