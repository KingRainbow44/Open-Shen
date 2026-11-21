//! The current module's live exterior and room, and moves between them.

use open_shen_ecs::prelude::*;
use open_shen_types::{Retcode, SceneId, Uid};
use open_shen_world_scene::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer};
use open_shen_world_scene::error::SceneError;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::get_or_spawn_scene;

use crate::arrangement::{Furniture, SceneArrangement};
use crate::module::current_module;
use crate::root::home_root;

/// On the root while the current module's scenes are spawned.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveScenes {
    pub exterior: Entity,
    pub room: Entity,
}

/// Spawns the current module's two scenes and their implied entities; groups start fresh.
pub fn spawn_live(world: &mut World) -> Result<(), SceneError> {
    let Some(root) = home_root(world) else {
        return Ok(());
    };
    let Some(module) = current_module(world) else {
        world.entity_mut(root).remove::<LiveScenes>();
        return Ok(());
    };
    let [exterior_id, room_id] = module.live_scenes();

    let exterior = get_or_spawn_scene(world, exterior_id)?;
    let room = get_or_spawn_scene(world, room_id)?;
    world.entity_mut(root).insert(LiveScenes { exterior, room });

    crate::spawn::respawn(world, exterior_id);
    crate::spawn::respawn(world, room_id);
    Ok(())
}

pub fn live_scene(world: &World, scene_id: SceneId) -> Option<Entity> {
    let live = world.get::<LiveScenes>(home_root(world)?)?;
    let module = current_module(world)?;
    if scene_id == module.exterior {
        Some(live.exterior)
    } else if scene_id == module.room_scene {
        Some(live.room)
    } else {
        None
    }
}

/// The arrangement's born pose when it has one, else the scene row's born point.
pub fn born_dest(arrangement: &SceneArrangement) -> TransferDest {
    match arrangement.born {
        Some(born) => TransferDest::Pos {
            scene_id: arrangement.scene_id,
            pos: born.pos,
            rot: Some(born.rot),
        },
        None => TransferDest::Born {
            scene_id: arrangement.scene_id,
        },
    }
}

/// Official `onHomeSceneJumpReq`: to the room's or the exterior's born position.
pub fn jump(world: &mut World, player: Entity, enter_room: bool) -> Result<(), Retcode> {
    let presence = *world.get::<ScenePresence>(player).ok_or(Retcode::FAIL)?;
    let already_there = match presence.kind {
        SceneKind::HomeRoom => enter_room,
        SceneKind::HomeWorld => !enter_room,
        _ => return Err(Retcode::FAIL),
    };
    if already_there {
        return Err(Retcode::HOME_ALREADY_IN_TARGET_SCENE);
    }

    let module = current_module(world).ok_or(Retcode::FAIL)?;
    let target = if enter_room {
        module.room_scene
    } else {
        module.exterior
    };
    let dest = born_dest(&module.scenes[&target]);
    begin_transfer(world, player, dest, TransferReason::TransPoint).map(|_| ())
}

/// `HomeTransferReq`: to a placed piece by guid in the player's scene, or the main house.
pub fn transfer(
    world: &mut World,
    player: Entity,
    guid: u32,
    to_main_house: bool,
) -> Result<(), Retcode> {
    let presence = *world.get::<ScenePresence>(player).ok_or(Retcode::FAIL)?;
    let module = current_module(world).ok_or(Retcode::FAIL)?;
    let target = if to_main_house {
        module
            .scenes
            .get(&module.exterior)
            .and_then(|exterior| exterior.main_house)
            .map(|house| (module.exterior, house))
    } else {
        module
            .scenes
            .get(&presence.scene_id)
            .and_then(|scene| scene.all_furniture().find(|piece| piece.guid == guid))
            .map(|piece: &Furniture| (presence.scene_id, *piece))
    };
    let (scene_id, piece) = target.ok_or(Retcode::HOME_CLIENT_PARAM_INVALID)?;

    let dest = TransferDest::Pos {
        scene_id,
        pos: piece.pose.pos,
        rot: Some(piece.pose.rot),
    };
    begin_transfer(world, player, dest, TransferReason::TransPoint).map(|_| ())
}

/// Moves `uid` to the current exterior's born point, as official after a module change.
pub(crate) fn send_to_exterior(world: &mut World, uid: Uid, reason: TransferReason) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let Some(dest) = current_module(world)
        .and_then(|module| module.scenes.get(&module.exterior))
        .map(born_dest)
    else {
        return;
    };
    if let Err(code) = begin_transfer(world, player, dest, reason) {
        tracing::debug!("home transfer of {uid} to the exterior refused: {code:?}");
    }
}
