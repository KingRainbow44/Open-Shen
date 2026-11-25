//! The current module's live exterior and room, and moves between them.

use open_shen_ecs::prelude::*;
use open_shen_types::{Retcode, SceneId, Uid};
use open_shen_world_scene::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer};
use open_shen_world_scene::error::SceneError;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::get_or_spawn_scene;

use crate::arrangement::{Furniture, SceneArrangement};
use crate::module::{ModuleState, current_module};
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
    world.entity_mut(root).remove::<LiveScenes>();

    // Official `start` checks the merchant first; without live scenes it respawns nothing.
    let now = world.resource::<WallClock>().now();
    crate::shop::check_refresh(world, now);

    let Some(module) = current_module(world) else {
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

pub(crate) fn respawn_live(world: &mut World) {
    let Some(module) = current_module(world) else {
        return;
    };
    for scene in module.live_scenes() {
        crate::spawn::respawn(world, scene);
    }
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

/// Official `HomeWorldScene::getBornPoint`: the arrangement's born pose, else the script's.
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

/// Official `Scene::getBornPoint`: a room ignores its arrangement's born pose for the script's.
pub fn born_point(module: &ModuleState, scene_id: SceneId) -> TransferDest {
    match module.scenes.get(&scene_id) {
        Some(exterior) if scene_id == module.exterior => born_dest(exterior),
        _ => TransferDest::Born { scene_id },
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
    let dest = born_point(module, target);
    begin_transfer(world, player, dest, TransferReason::HomeSceneJump).map(|_| ())
}

/// `HomeTransferReq`: to a placed piece by guid in either live scene, or the main house.
pub fn transfer(
    world: &mut World,
    player: Entity,
    guid: u32,
    to_main_house: bool,
) -> Result<(), Retcode> {
    let module = current_module(world).ok_or(Retcode::FAIL)?;
    let target = if to_main_house {
        module
            .scenes
            .get(&module.exterior)
            .and_then(|exterior| exterior.main_house)
            .map(|house| (module.exterior, house))
    } else {
        find_piece(module, guid)
    };
    let (scene_id, piece) = target.ok_or(Retcode::HOME_CLIENT_PARAM_INVALID)?;

    let dest = TransferDest::Pos {
        scene_id,
        pos: piece.pose.pos,
        rot: Some(piece.pose.rot),
    };
    begin_transfer(world, player, dest, TransferReason::HomeSceneJump).map(|_| ())
}

/// Official safe point: the exterior's scene script born pose, from either live scene.
pub fn transfer_to_safe_point(world: &mut World, player: Entity) -> Result<(), Retcode> {
    let module = current_module(world).ok_or(Retcode::FAIL)?;
    let dest = TransferDest::Born {
        scene_id: module.exterior,
    };
    begin_transfer(world, player, dest, TransferReason::HomeSceneJump).map(|_| ())
}

/// Official `getTransferScenePoint`: the piece may stand in the scene the player is not in.
fn find_piece(module: &ModuleState, guid: u32) -> Option<(SceneId, Furniture)> {
    module.live_scenes().into_iter().find_map(|scene_id| {
        let scene = module.scenes.get(&scene_id)?;
        let piece = scene.all_furniture().find(|piece| piece.guid == guid)?;
        Some((scene_id, *piece))
    })
}

/// Moves `uid` to the current exterior's born point, as official after a module change.
pub(crate) fn send_to_exterior(world: &mut World, uid: Uid, reason: TransferReason) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let Some(dest) = current_module(world).map(|module| born_point(module, module.exterior)) else {
        return;
    };
    if let Err(code) = begin_transfer(world, player, dest, reason) {
        tracing::debug!("home transfer of {uid} to the exterior refused: {code:?}");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_types::{Vec2, Vec3};
    use open_shen_world_scene::enter::Entering;
    use open_shen_world_scene::scene::{SceneLayout, SceneLayouts};

    use super::*;
    use crate::module::choose_first_module;
    use crate::testing::{EXTERIOR, OWNER, ROOM, live_world, tables};

    type Move = fn(&mut World, Entity) -> Result<(), Retcode>;

    /// The reason the player's entry carries after `step` from the live exterior.
    fn reason_after(step: Move) -> TransferReason {
        let mut world = live_world();
        choose_first_module(&mut world, 1).unwrap();

        let layout = SceneLayout {
            begin: Vec2::new(-4096.0, -4096.0),
            size: Vec2::new(8192.0, 8192.0),
            born_pos: Vec3::ZERO,
            born_rot: Vec3::ZERO,
            die_y: -1000.0,
        };
        world.insert_resource(SceneLayouts(Arc::new(
            [(EXTERIOR, layout), (ROOM, layout)].into(),
        )));

        let live = *world.get::<LiveScenes>(home_root(&world).unwrap()).unwrap();
        let player = spawn_player(&mut world, OWNER).unwrap();
        let presence = ScenePresence {
            scene: live.exterior,
            scene_id: EXTERIOR,
            kind: SceneKind::HomeWorld,
        };
        world.entity_mut(player).insert(presence);

        step(&mut world, player).unwrap();

        world.get::<Entering>(player).unwrap().reason
    }

    #[test]
    fn every_move_inside_the_home_enters_as_a_home_scene_jump() {
        let moves: [Move; 3] = [
            |world, player| jump(world, player, true),
            |world, player| transfer(world, player, 0, true),
            transfer_to_safe_point,
        ];

        for step in moves {
            assert_eq!(reason_after(step), TransferReason::HomeSceneJump);
        }
    }

    #[test]
    fn the_room_is_entered_at_its_scene_script_born_point_despite_its_arrangement_born() {
        let module = ModuleState::new(&tables(), 1, 1).unwrap();
        assert!(module.scenes[&ROOM].born.is_some());

        assert_eq!(
            born_point(&module, ROOM),
            TransferDest::Born { scene_id: ROOM }
        );
    }

    #[test]
    fn the_exterior_is_entered_at_its_arrangement_born_pose() {
        let module = ModuleState::new(&tables(), 1, 1).unwrap();
        let expected = TransferDest::Pos {
            scene_id: EXTERIOR,
            pos: Vec3::new(798.0, 319.0, 108.0),
            rot: Some(Vec3::ZERO),
        };

        assert_eq!(born_point(&module, EXTERIOR), expected);
    }

    #[test]
    fn a_piece_is_found_in_the_other_live_scene() {
        let module = ModuleState::new(&tables(), 1, 1).unwrap();
        let door = module.scenes[&ROOM].doors[0];
        let house = module.scenes[&EXTERIOR].main_house.unwrap();

        assert_eq!(find_piece(&module, door.guid), Some((ROOM, door)));
        assert_eq!(find_piece(&module, house.guid), Some((EXTERIOR, house)));
        assert_eq!(find_piece(&module, 999), None);
    }
}
