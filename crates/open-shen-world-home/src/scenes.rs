//! The current module's live exterior and room, and moves between them.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::{HomeTables, TransferOffset};
use open_shen_types::{ItemId, Retcode, SceneId, Uid, Vec3};
use open_shen_world_gadget::child_pose;
use open_shen_world_scene::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer};
use open_shen_world_scene::error::SceneError;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::get_or_spawn_scene;

use crate::arrangement::{Pose, SceneArrangement};
use crate::groups::absolute;
use crate::marks::TELEPORT_POINT;
use crate::module::{ModuleState, current_module};
use crate::root::home_root;

/// Official `HomeTransferData`: a teleport point piece and where it sends a player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TransferPoint {
    pub furniture_id: ItemId,
    pub pose: Pose,
}

/// `[game.home]`'s scene switches, inserted by the game.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeSceneConfig {
    /// Beyond official's exterior born point, some 15 m from the door; on by default (human).
    pub leave_room_at_main_house: bool,
}

impl Default for HomeSceneConfig {
    fn default() -> Self {
        Self {
            leave_room_at_main_house: true,
        }
    }
}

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

    // Official `HomeLimitedShopComp::start`: the refresh and the merchant spot.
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

    let config = world
        .get_resource::<HomeSceneConfig>()
        .copied()
        .unwrap_or_default();
    let module = current_module(world).ok_or(Retcode::FAIL)?;
    let dest = if enter_room {
        born_point(module, module.room_scene)
    } else {
        room_exit(module, config.leave_room_at_main_house)
    };
    begin_transfer(world, player, dest, TransferReason::HomeSceneJump).map(|_| ())
}

/// Where leaving the room lands: the main house's pose, as its map teleport, or the born point.
fn room_exit(module: &ModuleState, at_main_house: bool) -> TransferDest {
    let exterior = module.scenes.get(&module.exterior);
    match exterior.and_then(|exterior| exterior.main_house) {
        Some(house) if at_main_house => TransferDest::Pos {
            scene_id: module.exterior,
            pos: house.pose.pos,
            rot: Some(house.pose.rot),
        },
        _ => born_point(module, module.exterior),
    }
}

/// `HomeTransferReq`: to a teleport point by guid in either live scene, or the main house.
pub fn transfer(
    world: &mut World,
    player: Entity,
    guid: u32,
    to_main_house: bool,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let module = current_module(world).ok_or(Retcode::FAIL)?;
    let (scene_id, pose) = if to_main_house {
        let exterior = module.scenes.get(&module.exterior);
        let house = exterior.and_then(|exterior| exterior.main_house);
        let house = house.ok_or(Retcode::HOME_CLIENT_PARAM_INVALID)?;
        (module.exterior, house.pose)
    } else {
        // Official `getTransferScenePoint` answers -1 for a guid outside the transfer map.
        find_transfer_point(data.home(), module, guid).ok_or(Retcode::FAIL)?
    };

    let dest = TransferDest::Pos {
        scene_id,
        pos: pose.pos,
        rot: Some(pose.rot),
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

/// Official `getTransferScenePoint`: the point may stand in the scene the player is not in.
fn find_transfer_point(
    tables: &HomeTables,
    module: &ModuleState,
    guid: u32,
) -> Option<(SceneId, Pose)> {
    module.live_scenes().into_iter().find_map(|scene_id| {
        let scene = module.scenes.get(&scene_id)?;
        let point = transfer_points(tables, scene).remove(&guid)?;
        Some((scene_id, point.pose))
    })
}

/// Official `fillTransferPoint`: the open blocks' teleport points by guid, block centre applied.
pub(crate) fn transfer_points(
    tables: &HomeTables,
    scene: &SceneArrangement,
) -> BTreeMap<u32, TransferPoint> {
    let centers = tables.block_centers.get(&scene.scene_id);
    let is_teleport = |id| {
        let row = tables.furniture.get(id);
        row.is_some_and(|row| row.special_furniture_type == TELEPORT_POINT)
    };

    let mut points = BTreeMap::new();
    for block in scene.blocks.values().filter(|block| block.unlocked) {
        let center = centers.and_then(|centers| centers.get(&block.block_id));
        for piece in &block.deployed {
            if !is_teleport(piece.furniture_id) {
                continue;
            }
            let offset = tables.transfer_offsets.get(&piece.furniture_id);
            let point = TransferPoint {
                furniture_id: piece.furniture_id,
                pose: landing(absolute(center, piece.pose), offset),
            };
            points.insert(piece.guid, point);
        }
    }

    points
}

/// Official `getFurnitureTransferPoint`; a piece without an offset row sends to its own pose.
fn landing(pose: Pose, offset: Option<&TransferOffset>) -> Pose {
    let Some(offset) = offset else {
        return pose;
    };
    let yaw = Vec3::new(0.0, offset.yaw, 0.0);
    let (pos, rot) = child_pose(pose.pos, pose.rot, offset.pos, yaw);
    Pose { pos, rot }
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
    use std::collections::HashMap;
    use std::sync::Arc;

    use open_shen_resources::{HomeBlockCenter, HomeFurnitureRow, Table};
    use open_shen_types::Vec2;
    use open_shen_world_scene::enter::Entering;
    use open_shen_world_scene::scene::{SceneLayout, SceneLayouts};

    use super::*;
    use crate::arrangement::Furniture;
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
    fn leaving_the_room_lands_at_the_main_house_by_default_and_at_the_born_point_when_off() {
        let module = ModuleState::new(&tables(), 1, 1).unwrap();
        let house = module.scenes[&EXTERIOR].main_house.unwrap().pose;

        let at_house = room_exit(&module, HomeSceneConfig::default().leave_room_at_main_house);
        let official = room_exit(&module, false);

        let expected = TransferDest::Pos {
            scene_id: EXTERIOR,
            pos: house.pos,
            rot: Some(house.rot),
        };
        assert_eq!(at_house, expected);
        assert_eq!(official, born_point(&module, EXTERIOR));
    }

    #[test]
    fn leaving_a_room_with_no_main_house_lands_at_the_born_point() {
        let mut module = ModuleState::new(&tables(), 1, 1).unwrap();
        module.scenes.get_mut(&EXTERIOR).unwrap().main_house = None;

        assert_eq!(room_exit(&module, true), born_point(&module, EXTERIOR));
    }

    const TELEPORT: ItemId = ItemId(373501);
    const QUARTER: Vec3 = Vec3::new(0.0, 90.0, 0.0);
    const EAST: Vec3 = Vec3::new(1.0, 0.0, 0.0);

    /// `tables()` with a teleport point offset two ahead and turned 45 degrees.
    fn teleport_tables() -> HomeTables {
        let mut tables = tables();
        let mut rows: Vec<HomeFurnitureRow> = tables.furniture.iter().cloned().collect();
        rows.push(HomeFurnitureRow {
            id: TELEPORT,
            special_furniture_type: TELEPORT_POINT.to_owned(),
            ..HomeFurnitureRow::default()
        });
        tables.furniture = Table::from_rows("furniture", rows).unwrap();
        let offset = TransferOffset {
            pos: Vec3::new(0.0, 0.0, 2.0),
            yaw: 45.0,
        };
        tables.transfer_offsets = HashMap::from([(TELEPORT, offset)]);
        tables
    }

    fn teleport(guid: u32) -> Furniture {
        Furniture {
            furniture_id: TELEPORT,
            pose: Pose {
                pos: EAST,
                rot: QUARTER,
            },
            guid,
            ..Furniture::default()
        }
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        a.distance(b) < 1e-4
    }

    #[test]
    fn a_teleport_point_lands_past_its_block_centre_by_its_turned_offset_and_yaw() {
        let mut tables = teleport_tables();
        let centre = HomeBlockCenter {
            pos: Vec3::new(100.0, 0.0, 0.0),
            rot: QUARTER,
        };
        tables.block_centers = HashMap::from([(ROOM, BTreeMap::from([(1, centre)]))]);
        let mut room = ModuleState::new(&tables, 1, 1).unwrap().scenes[&ROOM].clone();
        let block = room.blocks.get_mut(&1).unwrap();
        block.deployed.push(teleport(90));

        let points = transfer_points(&tables, &room);

        let point = points[&90];
        assert_eq!(point.furniture_id, TELEPORT);
        assert!(near(point.pose.pos, Vec3::new(102.0, 0.0, -1.0)));
        assert!(near(point.pose.rot, Vec3::new(0.0, 135.0, 0.0)));
    }

    #[test]
    fn only_the_open_blocks_teleport_points_are_transfer_points() {
        let tables = teleport_tables();
        let mut exterior = ModuleState::new(&tables, 1, 1).unwrap().scenes[&EXTERIOR].clone();
        let open = exterior.blocks.get_mut(&1).unwrap();
        assert!(open.unlocked);
        open.deployed.push(teleport(90));
        let locked = exterior.blocks.get_mut(&2).unwrap();
        assert!(!locked.unlocked);
        locked.deployed.push(teleport(91));

        let points = transfer_points(&tables, &exterior);

        let guids: Vec<u32> = points.keys().copied().collect();
        assert_eq!(guids, [90]);
    }

    #[test]
    fn a_teleport_point_without_an_offset_row_sends_to_its_own_pose() {
        let mut tables = teleport_tables();
        tables.transfer_offsets.clear();
        let mut exterior = ModuleState::new(&tables, 1, 1).unwrap().scenes[&EXTERIOR].clone();
        exterior
            .blocks
            .get_mut(&1)
            .unwrap()
            .deployed
            .push(teleport(90));

        let points = transfer_points(&tables, &exterior);

        assert!(near(points[&90].pose.pos, EAST));
        assert!(near(points[&90].pose.rot, QUARTER));
    }

    #[test]
    fn a_transfer_point_is_found_in_the_other_live_scene_and_no_other_piece_is_one() {
        let tables = teleport_tables();
        let mut module = ModuleState::new(&tables, 1, 1).unwrap();
        let room = module.scenes.get_mut(&ROOM).unwrap();
        room.blocks.get_mut(&1).unwrap().deployed.push(teleport(90));
        let door = module.scenes[&ROOM].doors[0].guid;
        let house = module.scenes[&EXTERIOR].main_house.unwrap().guid;

        let found = find_transfer_point(&tables, &module, 90);

        assert_eq!(found.map(|(scene, _)| scene), Some(ROOM));
        assert_eq!(find_transfer_point(&tables, &module, door), None);
        assert_eq!(find_transfer_point(&tables, &module, house), None);
    }
}
