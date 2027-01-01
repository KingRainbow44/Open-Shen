use open_shen_ecs::prelude::*;
use open_shen_proto::game::PlayerEnterSceneNotify;

use crate::enter::transfer::{Entering, LastEnterToken, Origin};
use crate::info::InfoHooks;
use crate::scene::tags::active_scene_tags;
use crate::scene::{SceneStamp, scene_entity};
use crate::world::WorldState;

/// The world type of a player's own world and of a home world.
const BIG_WORLD_TYPE: u32 = 1;
const HOME_WORLD_TYPE: u32 = 2;

pub(crate) fn player_enter_scene_notify(
    world: &mut World,
    player: Entity,
    entering: &Entering,
) -> PlayerEnterSceneNotify {
    let owner = world.resource::<WorldState>().owner;
    let scene = scene_entity(world, entering.dest.scene_id);
    let stamp = scene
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
    // Read from the scene's own instance, so a teleport inside a domain still names it.
    let dungeon = scene
        .and_then(|scene| {
            let hooks = &world.resource::<InfoHooks>().dungeon_id;
            hooks.iter().find_map(|dungeon_id| dungeon_id(world, scene))
        })
        .or(dest.dungeon);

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
        // An arrival's entity is new here, its player is not.
        is_first_login_enter_scene: matches!(entering.origin, Origin::Login(_))
            && world.get::<LastEnterToken>(player).is_none(),
        dungeon_id: dungeon.map_or(0, |dungeon| dungeon.0),
        map_layer_info: crate::area::world_map_layers(world, dest.scene_id),
        scene_tag_id_list: active_scene_tags(world, dest.scene_id)
            .into_iter()
            .map(|tag| tag.0)
            .collect(),
        world_type,
        ..PlayerEnterSceneNotify::default()
    };

    if let Origin::InWorld { scene_id, pos, .. } = entering.origin {
        notify.prev_scene_id = scene_id.0;
        notify.prev_pos = Some(to_vector(pos));
    }

    if let Some(scene) = scene {
        for hook in &world.resource::<InfoHooks>().enter_notify {
            hook(world, scene, &mut notify);
        }
    }

    notify
}
