//! Player vehicles: official `GadgetVehicleComp`, `Scene::createPlayerVehicle` and the seats.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    CurVehicleInfo, GadgetBornType, Retcode, SceneEntityInfo, VehicleInfo, VehicleInteractReq,
    VehicleInteractRsp, VehicleInteractType, VehicleMember, VehicleStaminaNotify,
    scene_entity_info,
};
use open_shen_resources::{VehicleConfig, VehicleType};
use open_shen_types::{EntityCategory, EntityId, GadgetId, LifeState, Uid, Vec3};
use open_shen_world_ability::init_gadget_abilities;
use open_shen_world_combat::{
    Blocked, HpOutcome, HpReason, Life, adjust_monster_level, init_gadget_props, kill,
};
use open_shen_world_scene::aoi::Visibility;
use open_shen_world_scene::authority::{AuthorityRule, force_authority};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{SpawnId, SpawnSpec, Transform, spawn_entities};
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::peer::peer_of;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::team::current_avatar;
use tracing::debug;

use crate::ability::MEET;
use crate::consts::GadgetType;
use crate::error::{SpawnError, VehicleError};
use crate::gadget::{
    Gadget, GadgetStateComp, Interactable, StateBeginTime, leave_dead, now_s, vision_level,
};
use crate::monster::level::owner_world_level;

/// Official `enterVehicle` refuses every other slot.
const DRIVER_SEAT: u32 = 0;

/// Official `GadgetVehicleComp`, on every gadget of excel type `Vehicle`.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Vehicle {
    /// The creating player; a group's vehicle has none, and so no stamina either.
    pub owner: Option<Uid>,
    /// Official `slot_player_map`.
    pub seats: BTreeMap<u32, Rider>,
    pub cur_stamina: f32,
}

/// Official `VehicleMember`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rider {
    pub uid: Uid,
    pub entered_s: u32, // wall clock, as official `getNow`
}

/// Official `EnterVehicleEvent`, raised for the rider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehicleEntered {
    pub uid: Uid,
    pub gadget_id: GadgetId,
    pub vehicle_type: VehicleType,
}

impl Event for VehicleEntered {}

/// Official `ExitVehicleEvent`, through `VehicleExitHooks`; 0 seconds if the clock went back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehicleExited {
    pub uid: Uid,
    pub vehicle_type: VehicleType,
    pub seated_s: u32,
}

/// Run inside `exit`, not queued: a player leaving the world is saved before the queue settles.
#[derive(Resource, Default)]
pub struct VehicleExitHooks(pub Vec<fn(&mut World, &VehicleExited)>);

impl Vehicle {
    /// Official `enterVehicle`'s seat checks, in its order.
    pub fn check_seat(&self, slot: u32) -> Result<(), Retcode> {
        if slot != DRIVER_SEAT {
            return Err(Retcode::FAIL);
        }
        if self.seats.contains_key(&slot) {
            return Err(Retcode::VEHICLE_SLOT_OCCUPIED);
        }
        Ok(())
    }

    pub fn slot_of(&self, uid: Uid) -> Option<u32> {
        self.seats
            .iter()
            .find(|(_, rider)| rider.uid == uid)
            .map(|(slot, _)| *slot)
    }

    /// Frees the rider's seat and returns it; `None` is official `exitVehicle`'s `NOT_IN_VEHICLE`.
    pub fn leave(&mut self, uid: Uid) -> Option<(u32, Rider)> {
        let slot = self.slot_of(uid)?;
        let rider = self.seats.remove(&slot)?;
        Some((slot, rider))
    }
}

/// Official `createPlayerVehicle`'s arguments.
pub struct VehicleSpawn {
    pub scene: Entity,
    pub owner: Uid,
    pub gadget_id: GadgetId,
    pub pos: Vec3,
    pub rot: Vec3,
}

/// Official `Scene::createPlayerVehicle`; an older vehicle of the same gadget and owner dies.
pub fn create_player_vehicle(
    world: &mut World,
    spawn: VehicleSpawn,
) -> Result<Entity, VehicleError> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .gadget()
        .gadgets
        .get(spawn.gadget_id)
        .ok_or(SpawnError::UnknownGadget(spawn.gadget_id))?;
    let kind = GadgetType::from_name(&row.gadget_type);
    let config = data.gadget().configs.vehicle(&row.json_name).copied();
    let Some(config) = config.filter(|_| kind == GadgetType::Vehicle) else {
        return Err(VehicleError::NotAVehicle(spawn.gadget_id));
    };

    let gadget = Gadget {
        gadget_id: spawn.gadget_id,
        kind,
        born: GadgetBornType::NONE,
        owner: None,
        mark_flag: 0,
        interact_id: None,
    };
    let vehicle = Vehicle {
        owner: Some(spawn.owner),
        seats: BTreeMap::new(),
        cur_stamina: config.stamina_upper_limit,
    };
    let begin = StateBeginTime(now_s(world));
    let entity = world
        .spawn((
            gadget,
            GadgetStateComp(0),
            begin,
            Interactable::Enabled,
            vehicle,
        ))
        .id();

    // Official `refreshProp`: the config's default level at the owner's world level.
    let level = adjust_monster_level(&data, owner_world_level(world), config.default_level);
    init_gadget_props(world, entity, row, level, None);
    init_gadget_abilities(world, entity, spawn.gadget_id);

    let spec = SpawnSpec {
        scene: spawn.scene,
        category: EntityCategory::Gadget,
        transform: Transform {
            pos: spawn.pos,
            rot: spawn.rot,
        },
        visibility: Visibility::Range(vision_level(world, &row.vision_level)),
        authority: AuthorityRule::Viewer,
        id: SpawnId::Allocate,
    };
    if let Err(error) = spawn_entities(world, vec![(Some(entity), spec)], MEET) {
        world.despawn(entity);
        return Err(SpawnError::from(error).into());
    }

    replace_older(world, entity, spawn.owner, spawn.gadget_id);
    Ok(entity)
}

/// Official `onVehicleEnterScene`: one vehicle per owner and gadget in a scene.
fn replace_older(world: &mut World, vehicle: Entity, owner: Uid, gadget_id: GadgetId) {
    let Some(scene) = world.get::<InScene>(vehicle).map(|in_scene| in_scene.scene) else {
        return;
    };
    for (older, older_id) in owned_vehicles(world, scene, owner) {
        if older != vehicle && older_id == gadget_id {
            destroy(world, older, HpReason::SubReplace);
        }
    }
}

/// `owner`'s vehicles in `scene`, with their gadget ids.
fn owned_vehicles(world: &World, scene: Entity, owner: Uid) -> Vec<(Entity, GadgetId)> {
    let Some(mut vehicles) = world.try_query::<(Entity, &Vehicle, &Gadget, &InScene)>() else {
        return Vec::new();
    };
    vehicles
        .iter(world)
        .filter(|(_, vehicle, _, in_scene)| vehicle.owner == Some(owner) && in_scene.scene == scene)
        .map(|(entity, _, gadget, _)| (entity, gadget.gadget_id))
        .collect()
}

/// Official `subCurHpToZero`; a vehicle its HP rules keep alive still leaves dead.
fn destroy(world: &mut World, vehicle: Entity, reason: HpReason) {
    exit_all(world, vehicle);
    match kill(world, vehicle, reason, None) {
        HpOutcome::Killed { .. } | HpOutcome::Unchanged(Blocked::Dead) => {}
        _ => leave_dead(world, vehicle),
    }
}

/// Official `enterVehicle`, less the distance check: no slot of the vehicle const is recovered.
pub fn enter(world: &mut World, vehicle: Entity, player: Entity, slot: u32) -> Result<(), Retcode> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let in_scene = world
        .get::<InScene>(vehicle)
        .copied()
        .ok_or(Retcode::FAIL)?;
    current_avatar(world, player)
        .filter(|avatar| is_alive(world, *avatar))
        .ok_or(Retcode::AVATAR_NOT_ALIVE)?;
    let (gadget_id, config) = vehicle_config(world, vehicle).ok_or(Retcode::FAIL)?;
    world
        .get::<Vehicle>(vehicle)
        .ok_or(Retcode::GADGET_NOT_VEHICLE)?
        .check_seat(slot)?;

    if let Some((previous, _)) = riding(world, uid)
        && let Err(retcode) = exit(world, previous, uid)
    {
        debug!("{uid} stays seated in {previous} while boarding {vehicle}: {retcode:?}");
    }
    let rider = Rider {
        uid,
        entered_s: now_s(world),
    };
    if let Some(mut held) = world.get_mut::<Vehicle>(vehicle) {
        held.seats.insert(slot, rider);
    }
    drive(world, vehicle, uid, in_scene.id);

    let rsp = interact_rsp(world, in_scene.id, VehicleInteractType::IN, uid, slot);
    let to = Recipient::Scene {
        scene: in_scene.scene,
        except: None,
    };
    send(world, to, rsp);

    let entered = VehicleEntered {
        uid,
        gadget_id,
        vehicle_type: config.vehicle_type,
    };
    emit(world, entered);
    Ok(())
}

/// Official slot 0: the driver takes the vehicle's authority and hears its stamina.
fn drive(world: &mut World, vehicle: Entity, uid: Uid, id: EntityId) {
    if let Some(peer) = peer_of(world, uid) {
        force_authority(world, vehicle, peer);
    }

    let cur_stamina = world
        .get::<Vehicle>(vehicle)
        .map_or(0.0, |held| held.cur_stamina);
    let notify = VehicleStaminaNotify {
        entity_id: id.raw(),
        cur_stamina,
        ..VehicleStaminaNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// Official `exitVehicle`: frees the rider's seat and tells the vehicle's scene.
pub fn exit(world: &mut World, vehicle: Entity, uid: Uid) -> Result<(), Retcode> {
    let (slot, rider) = world
        .get_mut::<Vehicle>(vehicle)
        .ok_or(Retcode::GADGET_NOT_VEHICLE)?
        .leave(uid)
        .ok_or(Retcode::NOT_IN_VEHICLE)?;
    let in_scene = world
        .get::<InScene>(vehicle)
        .copied()
        .ok_or(Retcode::FAIL)?;

    let rsp = interact_rsp(world, in_scene.id, VehicleInteractType::OUT, uid, slot);
    let to = Recipient::Scene {
        scene: in_scene.scene,
        except: None,
    };
    send(world, to, rsp);

    if let Some((_, config)) = vehicle_config(world, vehicle) {
        let exited = VehicleExited {
            uid,
            vehicle_type: config.vehicle_type,
            seated_s: now_s(world).saturating_sub(rider.entered_s),
        };
        let hooks = world.resource::<VehicleExitHooks>().0.clone();
        for hook in hooks {
            hook(world, &exited);
        }
    }
    Ok(())
}

fn interact_rsp(
    world: &World,
    id: EntityId,
    interact_type: VehicleInteractType,
    uid: Uid,
    slot: u32,
) -> VehicleInteractRsp {
    let member = VehicleMember {
        uid: uid.0,
        avatar_guid: avatar_guid(world, uid),
        pos: slot,
        ..VehicleMember::default()
    };
    VehicleInteractRsp {
        entity_id: id.raw(),
        interact_type,
        member: Some(member),
        ..VehicleInteractRsp::default()
    }
}

/// The guid of `uid`'s current avatar; 0 for a player gone from the world.
fn avatar_guid(world: &World, uid: Uid) -> u64 {
    world
        .resource::<PlayerIndex>()
        .get(uid)
        .and_then(|player| current_avatar(world, player))
        .and_then(|avatar| world.get::<ObjectGuid>(avatar))
        .map_or(0, |guid| guid.0.0)
}

/// No `Life` counts as alive, as the seam's teleport check reads it.
fn is_alive(world: &World, avatar: Entity) -> bool {
    world
        .get::<Life>(avatar)
        .is_none_or(|life| life.state == LifeState::Alive)
}

/// The vehicle's gadget id and its config's `vehicle` block.
fn vehicle_config(world: &World, vehicle: Entity) -> Option<(GadgetId, VehicleConfig)> {
    let gadget_id = world.get::<Gadget>(vehicle)?.gadget_id;
    let data = &world.resource::<GameData>().0;
    let row = data.gadget().gadgets.get(gadget_id)?;
    let config = data.gadget().configs.vehicle(&row.json_name).copied()?;
    Some((gadget_id, config))
}

/// The vehicle `uid` rides and its seat, official `PlayerVehicleComp::getCurVehicle`.
pub fn riding(world: &World, uid: Uid) -> Option<(Entity, u32)> {
    let mut vehicles = world.try_query::<(Entity, &Vehicle)>()?;
    vehicles
        .iter(world)
        .find_map(|(entity, vehicle)| Some((entity, vehicle.slot_of(uid)?)))
}

/// Official `onBeforeLeaveScene`: every rider gets off; 039's `leaving` hook, so any despawn.
pub(crate) fn exit_all(world: &mut World, vehicle: Entity) {
    let riders: Vec<Uid> = world
        .get::<Vehicle>(vehicle)
        .map(|held| held.seats.values().map(|rider| rider.uid).collect())
        .unwrap_or_default();
    for uid in riders {
        if let Err(retcode) = exit(world, vehicle, uid) {
            debug!("{uid} gets off {vehicle} with no notify: {retcode:?}");
        }
    }
}

/// Official `onVehicleInteractReq`: success answers through the scene, a refusal to the sender.
pub(crate) fn on_interact(world: &mut World, ctx: &HandlerCtx, req: VehicleInteractReq) {
    let Some(vehicle) = find_vehicle(world, ctx.player, req.entity_id) else {
        debug!("{}: no vehicle {} in its scene", ctx.uid, req.entity_id);
        return;
    };
    let result = if req.interact_type == VehicleInteractType::IN {
        enter(world, vehicle, ctx.player, req.pos)
    } else {
        exit(world, vehicle, ctx.uid)
    };
    let Err(retcode) = result else {
        return;
    };

    let member = VehicleMember {
        avatar_guid: avatar_guid(world, ctx.uid),
        pos: req.pos,
        ..VehicleMember::default()
    };
    let rsp = VehicleInteractRsp {
        retcode: retcode.0,
        entity_id: req.entity_id,
        interact_type: req.interact_type,
        member: Some(member),
        ..VehicleInteractRsp::default()
    };
    world.resource_mut::<Outbox>().respond(ctx, rsp);
}

/// Official refusals before the vehicle comp only log, so nothing answers them.
fn find_vehicle(world: &World, player: Entity, entity_id: u32) -> Option<Entity> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    entity_by_id(world, scene, EntityId::from_raw(entity_id))
        .filter(|entity| world.get::<Vehicle>(*entity).is_some())
}

/// 039's despawning hook: a scene's members go without `despawn_entities`, so no `leaving` hook.
pub(crate) fn on_scene_despawning(world: &mut World, scene: Entity) {
    let mut vehicles = world.query_filtered::<(Entity, &InScene), With<Vehicle>>();
    let leaving: Vec<Entity> = vehicles
        .iter(world)
        .filter(|(_, in_scene)| in_scene.scene == scene)
        .map(|(vehicle, _)| vehicle)
        .collect();
    for vehicle in leaving {
        exit_all(world, vehicle);
    }
}

/// 039's `player_leaving` hook: off while the field still names the rider's avatar guid.
pub(crate) fn on_leaving(world: &mut World, player: Entity) {
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        get_off(world, uid);
    }
}

/// Official `PlayerVehicleComp::onLeaveScene`.
fn get_off(world: &mut World, uid: Uid) {
    if let Some((vehicle, _)) = riding(world, uid)
        && let Err(retcode) = exit(world, vehicle, uid)
    {
        debug!("{uid} left its scene still seated in {vehicle}: {retcode:?}");
    }
}

/// Official `playerLeave`: the rider gets off, and a guest's vehicles die with `SUB_PLAYER_LEAVE`.
pub(crate) fn on_left_scene(world: &mut World, left: &LeftScene) {
    get_off(world, left.uid);
    if left.uid == world.resource::<WorldOwner>().uid {
        return;
    }

    let Some(scene) = scene_entity(world, left.scene_id) else {
        return;
    };
    for (vehicle, _) in owned_vehicles(world, scene, left.uid) {
        destroy(world, vehicle, HpReason::SubPlayerLeave);
    }
}

/// Official `toClient`: each seat's slot and avatar, without the rider's uid.
pub(crate) fn info(world: &World, vehicle: &Vehicle) -> VehicleInfo {
    let index = world.resource::<PlayerIndex>();
    let member_list = vehicle
        .seats
        .iter()
        .filter(|(_, rider)| index.get(rider.uid).is_some())
        .map(|(slot, rider)| VehicleMember {
            avatar_guid: avatar_guid(world, rider.uid),
            pos: *slot,
            ..VehicleMember::default()
        })
        .collect();
    VehicleInfo {
        member_list,
        owner_uid: vehicle.owner.map_or(0, |uid| uid.0),
        cur_stamina: vehicle.cur_stamina,
        ..VehicleInfo::default()
    }
}

/// 039's `InfoHooks::entity`: a rider's avatar names its vehicle, official `fillVehicleInfo`.
pub(crate) fn avatar_vehicle_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(scene_entity_info::Entity::Avatar(avatar)) = info.entity.as_mut() else {
        return;
    };
    let Some((_, uid)) = owner_of(world, entity) else {
        return;
    };
    let Some((vehicle, slot)) = riding(world, uid) else {
        return;
    };
    let Some(in_scene) = world.get::<InScene>(vehicle) else {
        return;
    };

    avatar.cur_vehicle_info = Some(CurVehicleInfo {
        entity_id: in_scene.id.raw(),
        pos: slot,
        ..CurVehicleInfo::default()
    });
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_proto::game::{
        SceneAvatarInfo, SceneEntityAppearNotify, VisionType, scene_gadget_info,
    };
    use open_shen_types::AvatarId;
    use open_shen_world_scene::entity::{VisionContext, despawn_entities};

    use super::*;
    use crate::testing::{BIG_WORLD, GUEST, Harness, OWNER, PLAIN, SKIFF};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const SKIFF_STAMINA: f32 = 240.0;

    fn spawn(
        harness: &mut Harness,
        scene: Entity,
        owner: Uid,
        gadget_id: GadgetId,
    ) -> Result<Entity, VehicleError> {
        let spawn = VehicleSpawn {
            scene,
            owner,
            gadget_id,
            pos: AT,
            rot: Vec3::ZERO,
        };
        create_player_vehicle(&mut harness.world, spawn)
    }

    fn request(
        harness: &Harness,
        vehicle: Entity,
        interact_type: VehicleInteractType,
        pos: u32,
    ) -> VehicleInteractReq {
        VehicleInteractReq {
            entity_id: harness.entity_id(vehicle).raw(),
            interact_type,
            pos,
            ..VehicleInteractReq::default()
        }
    }

    fn guid(harness: &Harness, avatar: Entity) -> u64 {
        harness.world.get::<ObjectGuid>(avatar).unwrap().0.0
    }

    fn seats(harness: &Harness, vehicle: Entity) -> Vec<(u32, Uid)> {
        let held = harness.world.get::<Vehicle>(vehicle).unwrap();
        held.seats
            .iter()
            .map(|(slot, rider)| (*slot, rider.uid))
            .collect()
    }

    fn rider(uid: Uid) -> Rider {
        Rider { uid, entered_s: 0 }
    }

    fn skiff_exit() -> VehicleExited {
        VehicleExited {
            uid: OWNER,
            vehicle_type: VehicleType::Skiff,
            seated_s: 0,
        }
    }

    /// The harness avatar is no `Avatar`, which `leave_world` would despawn as a gadget.
    fn log_out(harness: &mut Harness, uid: Uid, avatar: Entity) {
        let real = Avatar {
            avatar_id: AvatarId(10_000_007),
        };
        harness.world.entity_mut(avatar).insert(real);
        harness.run_leaving_hooks(uid);
    }

    fn left(harness: &mut Harness, uid: Uid) {
        let left = LeftScene {
            uid,
            scene_id: BIG_WORLD,
        };
        emit(&mut harness.world, left);
        harness.settle();
    }

    #[test]
    fn only_the_free_driver_seat_takes_a_rider() {
        let mut vehicle = Vehicle::default();
        assert_eq!(vehicle.check_seat(0), Ok(()));
        assert_eq!(vehicle.check_seat(1), Err(Retcode::FAIL));

        vehicle.seats.insert(0, rider(OWNER));
        assert_eq!(vehicle.check_seat(0), Err(Retcode::VEHICLE_SLOT_OCCUPIED));
        assert_eq!(vehicle.slot_of(OWNER), Some(0));
    }

    #[test]
    fn leaving_frees_only_the_riders_seat() {
        let mut vehicle = Vehicle::default();
        vehicle.seats.insert(0, rider(OWNER));
        assert_eq!(vehicle.leave(GUEST), None);
        assert_eq!(vehicle.seats.len(), 1);

        assert_eq!(vehicle.leave(OWNER), Some((0, rider(OWNER))));
        assert!(vehicle.seats.is_empty());
        assert_eq!(vehicle.slot_of(OWNER), None);
    }

    #[test]
    fn a_player_vehicle_appears_owned_with_its_config_stamina() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        harness.sent_kinds();

        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        harness.settle();

        let held = harness.world.get::<Vehicle>(skiff).unwrap();
        assert_eq!(held.owner, Some(OWNER));
        let appeared = harness.sent::<SceneEntityAppearNotify>();
        assert_eq!(appeared.len(), 1);
        assert_eq!(appeared[0].1.appear_type, VisionType::MEET);
        let entity = &appeared[0].1.entity_list[0];
        let Some(scene_entity_info::Entity::Gadget(gadget)) = &entity.entity else {
            panic!("the vehicle appears as no gadget: {entity:?}");
        };
        let expected = VehicleInfo {
            owner_uid: OWNER.0,
            cur_stamina: SKIFF_STAMINA,
            ..VehicleInfo::default()
        };
        assert_eq!(
            gadget.content,
            Some(scene_gadget_info::Content::VehicleInfo(expected))
        );
    }

    #[test]
    fn a_second_vehicle_of_one_gadget_replaces_the_first_and_a_plain_gadget_is_refused() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);

        let first = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let second = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        harness.settle();

        assert!(harness.world.get::<InScene>(first).is_none());
        assert!(harness.world.get::<InScene>(second).is_some());
        let plain = spawn(&mut harness, scene, OWNER, PLAIN);
        assert!(matches!(plain, Err(VehicleError::NotAVehicle(id)) if id == PLAIN));
    }

    #[test]
    fn entering_seats_the_driver_and_tells_the_whole_scene() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        harness.sent_kinds();

        let req = request(&harness, skiff, VehicleInteractType::IN, 0);
        harness.notify(OWNER, req);

        assert_eq!(seats(&harness, skiff), [(0, OWNER)]);
        let id = harness.entity_id(skiff).raw();
        let stamina = VehicleStaminaNotify {
            entity_id: id,
            cur_stamina: SKIFF_STAMINA,
            ..VehicleStaminaNotify::default()
        };
        assert_eq!(
            harness.sent::<VehicleStaminaNotify>(),
            [(Recipient::Player(OWNER), stamina)]
        );
        let member = VehicleMember {
            uid: OWNER.0,
            avatar_guid: guid(&harness, avatar),
            pos: 0,
            ..VehicleMember::default()
        };
        let entered = VehicleInteractRsp {
            entity_id: id,
            interact_type: VehicleInteractType::IN,
            member: Some(member),
            ..VehicleInteractRsp::default()
        };
        let to = Recipient::Scene {
            scene,
            except: None,
        };
        assert_eq!(harness.sent::<VehicleInteractRsp>(), [(to, entered)]);
    }

    #[test]
    fn the_rider_hears_its_entry_and_its_exit_with_the_seconds_seated() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let back_seat = request(&harness, skiff, VehicleInteractType::IN, 1);
        harness.notify(OWNER, back_seat);
        assert!(harness.events::<VehicleEntered>().is_empty());

        let board = request(&harness, skiff, VehicleInteractType::IN, 0);
        harness.notify(OWNER, board);
        let later = harness
            .world
            .resource::<WallClock>()
            .now()
            .saturating_add(Duration::from_secs(181));
        harness.world.resource_mut::<WallClock>().set(later);
        let off = request(&harness, skiff, VehicleInteractType::OUT, 0);
        harness.notify(OWNER, off);

        let entered = VehicleEntered {
            uid: OWNER,
            gadget_id: SKIFF,
            vehicle_type: VehicleType::Skiff,
        };
        assert_eq!(harness.events::<VehicleEntered>(), [entered]);
        let exited = VehicleExited {
            uid: OWNER,
            vehicle_type: VehicleType::Skiff,
            seated_s: 181,
        };
        assert_eq!(harness.events::<VehicleExited>(), [exited]);
    }

    #[test]
    fn a_refused_interact_answers_only_its_sender() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        harness.sent_kinds();

        let back_seat = request(&harness, skiff, VehicleInteractType::IN, 1);
        harness.notify(OWNER, back_seat);
        let off = request(&harness, skiff, VehicleInteractType::OUT, 0);
        harness.notify(OWNER, off);

        let refused: Vec<(Recipient, i32)> = harness
            .sent::<VehicleInteractRsp>()
            .into_iter()
            .map(|(to, rsp)| (to, rsp.retcode))
            .collect();
        let to = Recipient::Player(OWNER);
        assert_eq!(
            refused,
            [
                (to.clone(), Retcode::FAIL.0),
                (to, Retcode::NOT_IN_VEHICLE.0)
            ]
        );
        assert!(seats(&harness, skiff).is_empty());
    }

    #[test]
    fn a_taken_seat_is_refused_and_a_rider_switching_vehicles_leaves_the_first() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.add_guest();
        harness.enter(OWNER, scene, AT);
        harness.enter(GUEST, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let guests = spawn(&mut harness, scene, GUEST, SKIFF).unwrap();
        let board = |harness: &mut Harness, uid, vehicle| {
            let req = request(harness, vehicle, VehicleInteractType::IN, 0);
            harness.notify(uid, req);
        };

        board(&mut harness, OWNER, skiff);
        harness.sent_kinds();
        board(&mut harness, GUEST, skiff);
        let refused = harness.sent::<VehicleInteractRsp>();
        assert_eq!(refused.len(), 1);
        assert_eq!(refused[0].0, Recipient::Player(GUEST));
        assert_eq!(refused[0].1.retcode, Retcode::VEHICLE_SLOT_OCCUPIED.0);

        board(&mut harness, OWNER, guests);
        assert!(seats(&harness, skiff).is_empty());
        assert_eq!(seats(&harness, guests), [(0, OWNER)]);
        let told: Vec<VehicleInteractType> = harness
            .sent::<VehicleInteractRsp>()
            .into_iter()
            .map(|(_, rsp)| rsp.interact_type)
            .collect();
        assert_eq!(told, [VehicleInteractType::OUT, VehicleInteractType::IN]);
    }

    #[test]
    fn a_guest_leaving_loses_its_seat_and_vehicles_but_the_owner_keeps_theirs() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.add_guest();
        harness.enter(OWNER, scene, AT);
        harness.enter(GUEST, scene, AT);
        let owned = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let guests = spawn(&mut harness, scene, GUEST, SKIFF).unwrap();
        let req = request(&harness, owned, VehicleInteractType::IN, 0);
        harness.notify(GUEST, req);
        assert_eq!(seats(&harness, owned), [(0, GUEST)]);

        left(&mut harness, GUEST);
        assert!(seats(&harness, owned).is_empty());
        assert!(harness.world.get::<InScene>(guests).is_none());

        left(&mut harness, OWNER);
        assert!(harness.world.get::<InScene>(owned).is_some());
    }

    #[test]
    fn a_rider_leaving_the_world_gets_off_before_its_save() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let req = request(&harness, skiff, VehicleInteractType::IN, 0);
        harness.notify(OWNER, req);

        log_out(&mut harness, OWNER, avatar);

        assert!(seats(&harness, skiff).is_empty());
        assert_eq!(harness.events::<VehicleExited>(), [skiff_exit()]);
    }

    #[test]
    fn a_rider_last_out_of_a_room_gets_off_once_before_the_room_despawns() {
        let mut harness = Harness::new(&[]);
        let room = harness.room();
        let avatar = harness.enter(OWNER, room, AT);
        let skiff = spawn(&mut harness, room, OWNER, SKIFF).unwrap();
        let req = request(&harness, skiff, VehicleInteractType::IN, 0);
        harness.notify(OWNER, req);

        log_out(&mut harness, OWNER, avatar);

        assert!(harness.world.get_entity(skiff).is_err());
        assert_eq!(harness.events::<VehicleExited>(), [skiff_exit()]);
    }

    #[test]
    fn a_guest_logging_out_seated_tells_the_scene_its_avatar_guid() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.add_guest();
        harness.enter(OWNER, scene, AT);
        let avatar = harness.enter(GUEST, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let req = request(&harness, skiff, VehicleInteractType::IN, 0);
        harness.notify(GUEST, req);
        harness.sent_kinds();

        let member = VehicleMember {
            uid: GUEST.0,
            avatar_guid: guid(&harness, avatar),
            pos: 0,
            ..VehicleMember::default()
        };
        let off = VehicleInteractRsp {
            entity_id: harness.entity_id(skiff).raw(),
            interact_type: VehicleInteractType::OUT,
            member: Some(member),
            ..VehicleInteractRsp::default()
        };

        log_out(&mut harness, GUEST, avatar);

        assert!(seats(&harness, skiff).is_empty());
        let to = Recipient::Scene {
            scene,
            except: None,
        };
        assert_eq!(harness.sent::<VehicleInteractRsp>(), [(to, off)]);
    }

    #[test]
    fn a_vehicle_removed_from_its_scene_drops_its_riders() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let req = request(&harness, skiff, VehicleInteractType::IN, 0);
        harness.notify(OWNER, req);
        harness.sent_kinds();

        let remove = VisionContext {
            kind: VisionType::REMOVE,
            param: 0,
        };
        despawn_entities(&mut harness.world, &[skiff], remove);

        let told: Vec<VehicleInteractType> = harness
            .sent::<VehicleInteractRsp>()
            .into_iter()
            .map(|(_, rsp)| rsp.interact_type)
            .collect();
        assert_eq!(told, [VehicleInteractType::OUT]);
        assert_eq!(harness.events::<VehicleExited>(), [skiff_exit()]);
    }

    #[test]
    fn a_riders_avatar_names_its_vehicle_and_seat() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let avatar_info = || SceneEntityInfo {
            entity: Some(scene_entity_info::Entity::Avatar(SceneAvatarInfo::default())),
            ..SceneEntityInfo::default()
        };
        let mut walking = avatar_info();
        avatar_vehicle_info(&harness.world, avatar, &mut walking);
        assert_eq!(walking, avatar_info());

        let req = request(&harness, skiff, VehicleInteractType::IN, 0);
        harness.notify(OWNER, req);
        let mut riding = avatar_info();
        avatar_vehicle_info(&harness.world, avatar, &mut riding);

        let Some(scene_entity_info::Entity::Avatar(avatar)) = riding.entity else {
            panic!("the hook dropped the avatar member");
        };
        let expected = CurVehicleInfo {
            entity_id: harness.entity_id(skiff).raw(),
            pos: 0,
            ..CurVehicleInfo::default()
        };
        assert_eq!(avatar.cur_vehicle_info, Some(expected));
    }
}
