//! Player vehicles: the vehicle component, creation and the seats.

pub mod operate;
pub(crate) mod phlogiston_ball;
pub(crate) mod riders;
pub mod save;
pub(crate) mod transfer;

use std::collections::{BTreeMap, HashSet};

use open_shen_ecs::prelude::*;
use std::time::Duration;

use open_shen_proto::game::combat_invoke_entry::CombatData;
use open_shen_proto::game::{
    CombatInvokeEntry, CurVehicleInfo, GadgetBornType, MotionState, Retcode, SceneEntityInfo,
    ScenePlayerLocationNotify, VehicleInfo, VehicleInteractReason, VehicleInteractReq,
    VehicleInteractRsp, VehicleInteractType, VehicleLocationInfo, VehicleMember,
    VehiclePhlogistonNotify, VehicleStaminaNotify, scene_entity_info,
};
use open_shen_resources::{
    ActionParams, ConfigAction, ConfigMixin, ConstValues, MixinParams, PhlogistonTarget,
    ResourcePack, Site, VehicleConfig, VehicleStamina, VehicleType,
};
use open_shen_types::{
    EntityCategory, EntityId, GadgetId, LifeState, SceneId, Uid, UnixMillis, Vec3,
};
use open_shen_world_ability::{
    PhlogistonChange, PhlogistonChanged, PhlogistonOverflow, VehiclePhlogistonChanged,
    init_gadget_abilities,
};
use open_shen_world_combat::{
    Blocked, BuffId, CreatureDied, FightProps, HpOutcome, HpReason, Life, add_team_buff,
    adjust_monster_level, del_team_buff_id, init_gadget_props, kill,
};
use open_shen_world_scene::aoi::Visibility;
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::enter::{Entering, SameScene, ScenePresence};
use open_shen_world_scene::entity::{
    BornPos, EntityKind, SpawnId, SpawnSpec, Transform, spawn_entities,
};
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::invoke::{InvokeCtx, InvokeVerdict};
use open_shen_world_scene::movement::landing_pos;
use open_shen_world_scene::movement::location::PlayerLocation;
use open_shen_world_scene::movement::parked::Parkable;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::team::current_avatar;
use tracing::debug;

use crate::ability::MEET;
use crate::error::{SpawnError, VehicleError};
use crate::gadget::consts::GadgetType;
use crate::gadget::{
    Gadget, GadgetStateComp, Interactable, StateBeginTime, insert_init_tags, leave_dead, now_s,
    vision_level,
};
use crate::monster::level::owner_world_level;
use crate::vehicle::operate::{Operator, settle_authority};
use crate::vehicle::save::forget_saved;

/// Every other slot is refused.
pub const DRIVER_SEAT: u32 = 0;

/// One recovery step is capped at this many points.
const MAX_RECOVER_STEP: f32 = 100_000.0;

/// The client's own getting-on modifier lasts up to 3 s, and its last moves arrive late.
const CLIMB_IN: Duration = Duration::from_secs(4);

/// The top owner search gives up past this many owners.
const MAX_OWNER_HOPS: usize = 10;

/// On every gadget of excel type `Vehicle`.
#[derive(Component, Clone, Debug, Default, PartialEq)]
#[require(Parkable)]
pub struct Vehicle {
    /// The creating player.
    ///
    /// A group's vehicle has none, and so no stamina either.
    pub owner: Option<Uid>,
    /// The seat slot to its rider.
    pub seats: BTreeMap<u32, Rider>,
    pub cur_stamina: f32,
    /// `None` without an `Auto` or `Vehicle` target site.
    ///
    /// An `Auto` one spends it before the rider's bar.
    pub cur_phlogiston: Option<f32>,
    /// Scene ms of the last cost.
    ///
    /// Recovery waits on it.
    pub last_cost_ms: u64,
    /// Kept from the driver's moves of the vehicle.
    pub motion: MotionState,
    /// Client scene ms `motion` was kept from.
    pub motion_changed_ms: u32,
}

/// Summoned by a quest exec, so never saved: most 7.2 mains never clear what they summon.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuestVehicle;

/// Gone once nobody rides it, unless it `Hovers`, so never saved.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeavesUnridden;

/// Its rider got off and left it working: gone once its owner loses sight of it or calls another.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct Hovers;

/// A `LeavesUnridden` vehicle has no rider and nothing left to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LeftUnridden(Entity);

impl Event for LeftUnridden {}

/// A rider and its seat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rider {
    pub uid: Uid,
    /// On the wall clock, not in scene time.
    pub entered_at: UnixMillis,
    /// Where the client takes the rider back to, on a vehicle that can.
    pub returns_to: Option<Transform>,
}

/// The rider's last valid place on boarding.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
struct BoardedFrom {
    pos: Vec3,
    rot: Vec3,
    scene: Entity,
}

/// Raised for the rider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehicleEntered {
    pub uid: Uid,
    pub gadget_id: GadgetId,
    pub vehicle_type: VehicleType,
}

impl Event for VehicleEntered {}

/// Raised through `VehicleExitHooks` when a rider exits.
///
/// 0 seconds if the clock went back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehicleExited {
    pub uid: Uid,
    pub gadget_id: GadgetId,
    pub vehicle_type: VehicleType,
    pub seated_s: u32,
}

/// To the owner.
///
/// `attacker` is the killer's top owner or the killer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehicleKilled {
    pub owner: Uid,
    pub vehicle_type: VehicleType,
    pub attacker: Option<EntityCategory>,
}

impl Event for VehicleKilled {}

/// From the vehicle's move: the 7.2 rider's avatar never sends a dash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehicleDashEnded {
    pub uid: Uid,
    pub vehicle_type: VehicleType,
    pub dash_s: u32,
}

impl Event for VehicleDashEnded {}

/// Run inside `exit`, not queued: a player leaving the world is saved before the queue settles.
#[derive(Resource, Default)]
pub struct VehicleExitHooks(pub Vec<fn(&mut World, &VehicleExited)>);

impl Vehicle {
    /// The seat checks, in order.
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

    /// Frees the rider's seat and returns it.
    ///
    /// `None` is `NOT_IN_VEHICLE`.
    pub fn leave(&mut self, uid: Uid) -> Option<(u32, Rider)> {
        let slot = self.slot_of(uid)?;
        let rider = self.seats.remove(&slot)?;

        Some((slot, rider))
    }

    /// A cost stamps `now_ms` when in a scene.
    ///
    /// True if it moved.
    pub fn change_stamina(&mut self, delta: f32, limit: f32, now_ms: Option<u64>) -> bool {
        if delta.abs() <= f32::EPSILON {
            return false;
        }

        let old = self.cur_stamina;
        if delta >= 0.0 {
            self.cur_stamina = limit.min(old + delta);
        } else {
            self.cur_stamina = (old + delta).max(0.0);
            if let Some(now_ms) = now_ms {
                self.last_cost_ms = now_ms;
            }
        }

        (self.cur_stamina - old).abs() > f32::EPSILON
    }

    /// Clamped to 0..`limit`.
    ///
    /// A non-holder or a change that is not finite moves nothing.
    pub fn change_phlogiston(&mut self, change: PhlogistonChange, limit: f32) -> bool {
        let Some(old) = self.cur_phlogiston else {
            return false;
        };

        let next = match change {
            PhlogistonChange::By(delta) => old + delta,
            PhlogistonChange::To(value) => value,
        };

        if !next.is_finite() {
            return false;
        }

        let next = next.clamp(0.0, limit);
        self.cur_phlogiston = Some(next);

        next != old
    }

    /// The part of `change` past 0..`limit`, or all of it for a vehicle that holds none.
    fn phlogiston_rest(&self, change: PhlogistonChange, limit: f32) -> f32 {
        let PhlogistonChange::By(delta) = change else {
            return 0.0;
        };

        let Some(held) = self.cur_phlogiston else {
            return delta;
        };

        let wanted = held + delta;

        wanted - wanted.clamp(0.0, limit)
    }

    /// Processes stamina over `interval`: a dash costs, else recovery after the wait.
    pub fn proc_stamina(
        &mut self,
        stamina: &VehicleStamina,
        interval: Duration,
        force_recover: bool,
        now_ms: Option<u64>,
    ) -> bool {
        let interval_ms = interval.as_millis() as f32;
        if self.motion == MotionState::SKIFF_DASH && !force_recover {
            let cost = interval_ms * stamina.dash_cost_per_s / 1000.0;
            return self.change_stamina(-cost, stamina.upper_limit, now_ms);
        }

        let Some(now) = now_ms else {
            return false;
        };

        let recovers_at = stamina.recover_wait_s * 1000.0 + self.last_cost_ms as f32;
        if recovers_at >= now as f32 {
            return false;
        }

        let gain = (interval_ms * stamina.recover_per_s / 1000.0).min(MAX_RECOVER_STEP);

        self.change_stamina(gain, stamina.upper_limit, now_ms)
    }

    /// The driver and whole seconds of the skiff dash a kept `state` ends.
    pub(crate) fn dash_ended(&self, state: MotionState, scene_time_ms: u32) -> Option<(Uid, u32)> {
        if !self.keeps(state) || self.motion != MotionState::SKIFF_DASH {
            return None;
        }

        let held_ms = scene_time_ms.checked_sub(self.motion_changed_ms)?;
        let driver = self.seats.get(&DRIVER_SEAT)?;

        Some((driver.uid, held_ms / 1000))
    }

    /// True when the move starts a dash.
    pub fn set_motion(&mut self, state: MotionState, scene_time_ms: u32) -> bool {
        if !self.keeps(state) {
            return false;
        }

        self.motion = state;
        self.motion_changed_ms = scene_time_ms;

        state == MotionState::SKIFF_DASH
    }

    fn keeps(&self, state: MotionState) -> bool {
        let unkept = matches!(
            state,
            MotionState::NONE
                | MotionState::NOTIFY
                | MotionState::LAND_SPEED
                | MotionState::FORCE_SET_POS
        );
        !unkept && state != self.motion
    }
}

/// What a player vehicle is created with.
pub struct VehicleSpawn {
    pub scene: Entity,
    pub owner: Uid,
    pub gadget_id: GadgetId,
    pub pos: Vec3,
    pub rot: Vec3,
}

/// An older vehicle of the same gadget and owner dies.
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
        cur_stamina: config.stamina.upper_limit,
        cur_phlogiston: start_phlogiston(world, spawn.gadget_id),
        ..Vehicle::default()
    };

    let begin = StateBeginTime(now_s(world));
    let entity = world
        .spawn((
            gadget,
            GadgetStateComp(0),
            begin,
            Interactable::Enabled,
            vehicle,
            BornPos(spawn.pos),
        ))
        .id();

    // The config's default level at the owner's world level.
    let level = adjust_monster_level(&data, owner_world_level(world), config.default_level);
    init_gadget_props(world, entity, row, level, None);
    init_gadget_abilities(world, entity, spawn.gadget_id);
    insert_init_tags(world, entity, spawn.gadget_id);

    let spec = SpawnSpec {
        scene: spawn.scene,
        category: EntityCategory::Gadget,
        transform: Transform { pos: spawn.pos, rot: spawn.rot },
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

/// Replaces the older vehicle, keeping one per owner and gadget in a scene.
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

/// Assumed quest `CLEAR_VEHICLE`: `owner`'s `gadget_id` vehicles in `scene_id` die, saved ones too.
pub fn clear_owned_vehicles(world: &mut World, owner: Uid, scene_id: SceneId, gadget_id: GadgetId) {
    forget_saved(world, owner, scene_id, gadget_id);

    let Some(scene) = scene_entity(world, scene_id) else {
        return;
    };

    for (vehicle, vehicle_gadget) in owned_vehicles(world, scene, owner) {
        if vehicle_gadget == gadget_id {
            destroy(world, vehicle, HpReason::AttackByRecycle);
        }
    }
}

/// `owner`'s vehicles in `scene`, with their gadget ids.
fn owned_vehicles(world: &World, scene: Entity, owner: Uid) -> Vec<(Entity, GadgetId)> {
    let Some(mut vehicles) = world.try_query::<(Entity, &Vehicle, &Gadget, &InScene)>() else {
        return Vec::new();
    };
    let mut owned: Vec<(u32, Entity, GadgetId)> = vehicles
        .iter(world)
        .filter(|(_, vehicle, _, in_scene)| vehicle.owner == Some(owner) && in_scene.scene == scene)
        .map(|(entity, _, gadget, in_scene)| (in_scene.id.raw(), entity, gadget.gadget_id))
        .collect();
    owned.sort_unstable_by_key(|(id, ..)| *id);

    owned
        .into_iter()
        .map(|(_, entity, gadget_id)| (entity, gadget_id))
        .collect()
}

/// A vehicle its HP rules keep alive still leaves dead.
fn destroy(world: &mut World, vehicle: Entity, reason: HpReason) {
    exit_all(world, vehicle);
    match kill(world, vehicle, reason, None) {
        HpOutcome::Killed { .. } | HpOutcome::Unchanged(Blocked::Dead) => {}
        _ => leave_dead(world, vehicle),
    }
}

/// The vehicle dies, its riders off first.
pub fn take_away(world: &mut World, vehicle: Entity) {
    destroy(world, vehicle, HpReason::AttackByRecycle);
}

/// Someone may have boarded it again, or it may be gone already.
pub(crate) fn on_left_unridden(world: &mut World, left: &LeftUnridden) {
    let LeftUnridden(vehicle) = *left;
    let stands_empty = world
        .get::<Vehicle>(vehicle)
        .is_some_and(|held| held.seats.is_empty());
    if stands_empty {
        take_away(world, vehicle);
    }
}

const VEHICLE_CONFIG: &str = "CONST_VALUE_VEHICLE_CONFIG";
const PHLOGISTON_LIMIT: &str = "CONST_VALUE_VEHICLE_PHLOGISTON_LIMIT";

/// Inferred: the enter distance is slot 0 (30 m in 7.2).
const ENTER_SLOT: usize = 0;

/// Inferred: the create distance is slot 3 (50 m in 7.2).
const CREATE_SLOT: usize = 3;

/// Guessed, as is the cooldown: the most lenient slots the inferred checks leave.
const RIDE_SLOT: usize = 4;
const CREATE_CD_SLOT: usize = 2;

/// Guessed, the slot left over.
///
/// Stricter if the real one is slot 4.
const TRANSFER_SLOT: usize = 1;

/// The `CONST_VALUE_VEHICLE_CONFIG` getters and the phlogiston limit.
///
/// A missing one is off.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct VehicleLimits {
    pub enter_m: Option<f32>,
    /// From the request position to the point.
    pub create_m: Option<f32>,
    pub create_cd_s: Option<u32>,
    /// From a rider's avatar move to its vehicle.
    pub ride_m: Option<f32>,
    /// From a same-scene teleport's end to the vehicle.
    pub transfer_m: Option<f32>,
    /// Without the row a vehicle holds no phlogiston and none moves.
    pub phlogiston_limit: Option<f32>,
}

impl VehicleLimits {
    pub fn from_const_values(values: &ConstValues) -> Self {
        let metres = |slot| values.u32_at(VEHICLE_CONFIG, slot).map(|m| m as f32);

        Self {
            enter_m: metres(ENTER_SLOT),
            create_m: metres(CREATE_SLOT),
            create_cd_s: values.u32_at(VEHICLE_CONFIG, CREATE_CD_SLOT),
            ride_m: metres(RIDE_SLOT),
            transfer_m: metres(TRANSFER_SLOT),
            phlogiston_limit: values.u32(PHLOGISTON_LIMIT).map(|limit| limit as f32),
        }
    }
}

/// When the player last created a vehicle, in unix seconds, kept in memory only.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LastVehicleCreate(pub u32);

/// The plane distance from its point, then the player's cooldown.
pub fn check_create(world: &World, player: Entity, point: Vec3, pos: Vec3) -> Result<(), Retcode> {
    let limits = world
        .get_resource::<VehicleLimits>()
        .copied()
        .unwrap_or_default();
    if limits
        .create_m
        .is_some_and(|max| pos.xz().distance(point.xz()) > max)
    {
        return Err(Retcode::CREATE_VEHICLE_POS_INVALID);
    }

    let last = world.get::<LastVehicleCreate>(player).map(|last| last.0);
    let cooling = limits
        .create_cd_s
        .zip(last)
        .is_some_and(|(cd_s, last)| now_s(world) < last.saturating_add(cd_s));
    if cooling {
        return Err(Retcode::CREATE_VEHICLE_IN_CD);
    }

    Ok(())
}

/// Starts the player's create cooldown after a summon that succeeded.
pub fn start_create_cooldown(world: &mut World, player: Entity) {
    let now = now_s(world);
    world.entity_mut(player).insert(LastVehicleCreate(now));
}

/// Seats the player, with the enter distance from the avatar in 3D.
pub fn enter(world: &mut World, vehicle: Entity, player: Entity, slot: u32) -> Result<(), Retcode> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let in_scene = world
        .get::<InScene>(vehicle)
        .copied()
        .ok_or(Retcode::FAIL)?;
    let avatar = current_avatar(world, player)
        .filter(|avatar| is_alive(world, *avatar))
        .ok_or(Retcode::AVATAR_NOT_ALIVE)?;
    let vehicle_pos = world.get::<Transform>(vehicle).map(|at| at.pos);
    if !vehicle_pos.is_some_and(|pos| within_enter_distance(world, avatar, pos)) {
        return Err(Retcode::FAIL);
    }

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

    let entered_at = world.resource::<WallClock>().now();
    let returns_to = (config.vehicle_type == VehicleType::Sorush)
        .then(|| world.get::<Transform>(avatar).copied())
        .flatten();
    let rider = Rider { uid, entered_at, returns_to };
    world.entity_mut(vehicle).remove::<Hovers>();
    if let Some(mut held) = world.get_mut::<Vehicle>(vehicle) {
        held.seats.insert(slot, rider);
    }

    // A saurian walks on ground its rider can come back to.
    if matches!(config.vehicle_type, VehicleType::Ship | VehicleType::Skiff) {
        keep_boarded_from(world, player);
    }
    if let Some(buff) = config.server_buff_id
        && let Err(error) = add_team_buff(world, player, BuffId(buff), 0)
    {
        debug!("{uid} boards {vehicle} without its team buff {buff}: {error}");
    }

    transfer::on_boarded(world, vehicle, uid, gadget_id);
    drive(world, vehicle, uid, in_scene.id);

    // The client gives up halfway through seating when a position or rotation is missing.
    let at = returns_to
        .or_else(|| world.get::<Transform>(vehicle).copied())
        .unwrap_or_default();
    let rsp = VehicleInteractRsp {
        gadget_id: gadget_id.0,
        vehicle_type: config.vehicle_type.code().unwrap_or_default(),
        enter_pos: Some(to_vector(at.pos)),
        enter_rot: Some(to_vector(at.rot)),
        ..interact_rsp(world, in_scene.id, VehicleInteractType::IN, uid, slot)
    };
    let to = Recipient::Scene { scene: in_scene.scene, except: None };
    send(world, to, rsp);

    let entered = VehicleEntered { uid, gadget_id, vehicle_type: config.vehicle_type };
    emit(world, entered);

    Ok(())
}

/// Can the player board something at `pos` from where its avatar stands?
pub fn in_enter_reach(world: &World, player: Entity, pos: Vec3) -> bool {
    current_avatar(world, player).is_some_and(|avatar| within_enter_distance(world, avatar, pos))
}

fn within_enter_distance(world: &World, avatar: Entity, pos: Vec3) -> bool {
    let Some(max) = world
        .get_resource::<VehicleLimits>()
        .and_then(|limits| limits.enter_m)
    else {
        return true;
    };

    world
        .get::<Transform>(avatar)
        .is_some_and(|avatar| avatar.pos.distance(pos) <= max)
}

/// Seats the driver in slot 0.
///
/// The driver takes the authority, locked while seated, and hears the stamina.
fn drive(world: &mut World, vehicle: Entity, uid: Uid, id: EntityId) {
    settle_authority(world, vehicle);

    let now = scene_now_ms(world, vehicle).unwrap_or(0);
    let last_cost = world
        .get::<Vehicle>(vehicle)
        .map_or(now, |held| held.last_cost_ms);
    if now > last_cost {
        let since = Duration::from_millis(now - last_cost);
        proc_stamina(world, vehicle, since, true, false);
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
    tell_phlogiston(world, vehicle, uid);
}

/// Scene ms on the vehicle's scene clock.
///
/// `None` out of any scene.
fn scene_now_ms(world: &World, vehicle: Entity) -> Option<u64> {
    let scene = world.get::<InScene>(vehicle)?.scene;
    world.get::<PausableClock>(scene).map(PausableClock::now_ms)
}

/// Tells the driver when `notify` and moved.
fn change_stamina(world: &mut World, vehicle: Entity, delta: f32, notify: bool) {
    let Some((_, config)) = vehicle_config(world, vehicle) else {
        return;
    };

    let now = scene_now_ms(world, vehicle);
    let Some(mut held) = world.get_mut::<Vehicle>(vehicle) else {
        return;
    };

    let moved = held.change_stamina(delta, config.stamina.upper_limit, now);

    if notify && moved {
        notify_stamina(world, vehicle);
    }
}

/// Runs the stamina step on the vehicle entity.
fn proc_stamina(
    world: &mut World,
    vehicle: Entity,
    interval: Duration,
    force_recover: bool,
    notify: bool,
) {
    let Some((_, config)) = vehicle_config(world, vehicle) else {
        return;
    };

    let now = scene_now_ms(world, vehicle);
    let Some(mut held) = world.get_mut::<Vehicle>(vehicle) else {
        return;
    };

    let moved = held.proc_stamina(&config.stamina, interval, force_recover, now);

    if notify && moved {
        notify_stamina(world, vehicle);
    }
}

/// Notifies the stamina to the driver only, nothing while the seat is free.
fn notify_stamina(world: &mut World, vehicle: Entity) {
    let (Some(held), Some(in_scene)) =
        (world.get::<Vehicle>(vehicle), world.get::<InScene>(vehicle))
    else {
        return;
    };

    let Some(driver) = held.seats.get(&DRIVER_SEAT).map(|rider| rider.uid) else {
        return;
    };

    let notify = VehicleStaminaNotify {
        entity_id: in_scene.id.raw(),
        cur_stamina: held.cur_stamina,
        ..VehicleStaminaNotify::default()
    };

    send(world, Recipient::Player(driver), notify);
}

/// Vehicle gadgets whose config abilities hold an `Auto` or `Vehicle` target phlogiston site.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct PhlogistonVehicles(HashSet<GadgetId>);

impl PhlogistonVehicles {
    pub fn from_pack(data: &ResourcePack) -> Self {
        let ability = data.ability();
        let mut gadgets = HashSet::new();
        for row in data.gadget().gadgets.iter() {
            if GadgetType::from_name(&row.gadget_type) != GadgetType::Vehicle {
                continue;
            }

            let Some(config) = ability.gadgets.get(&row.json_name) else {
                continue;
            };

            let mut sites = config
                .abilities
                .iter()
                .filter_map(|entry| ability.configs.get(&entry.ability_name))
                .flat_map(|config| config.sites.iter());
            if sites.any(|(_, site)| spends_vehicle_phlogiston(site)) {
                gadgets.insert(row.id);
            }
        }

        Self(gadgets)
    }

    pub fn holds(&self, gadget_id: GadgetId) -> bool {
        self.0.contains(&gadget_id)
    }
}

fn spends_vehicle_phlogiston(site: &Site) -> bool {
    let target = match site {
        Site::Action(ConfigAction { params: ActionParams::ChangePhlogiston(params), .. }) => {
            params.target_type
        }
        Site::Mixin(ConfigMixin { params: MixinParams::ChangePhlogiston(params), .. }) => {
            params.target_type
        }
        _ => return false,
    };

    matches!(target, PhlogistonTarget::Auto | PhlogistonTarget::Vehicle)
}

/// A guess for a holder, the start value being server data.
///
/// `None` for other vehicles.
pub(crate) fn start_phlogiston(world: &World, gadget_id: GadgetId) -> Option<f32> {
    let holds = world
        .get_resource::<PhlogistonVehicles>()
        .is_some_and(|holders| holders.holds(gadget_id));
    if !holds {
        return None;
    }

    world
        .get_resource::<VehicleLimits>()
        .and_then(|limits| limits.phlogiston_limit)
}

/// A spend or refill of the vehicle's own phlogiston, told to the driver and operator.
///
/// What the vehicle can't pay or hold goes to its driver, if the event says so.
pub(crate) fn on_phlogiston_changed(world: &mut World, event: &VehiclePhlogistonChanged) {
    let Some(limit) = world
        .get_resource::<VehicleLimits>()
        .and_then(|limits| limits.phlogiston_limit)
    else {
        return;
    };

    let Some(mut held) = world.get_mut::<Vehicle>(event.vehicle) else {
        debug!(
            "{}: vehicle phlogiston on no vehicle, dropped",
            event.vehicle
        );
        return;
    };

    let rest = held.phlogiston_rest(event.change, limit);
    if held.change_phlogiston(event.change, limit) {
        notify_phlogiston(world, event.vehicle);
    }

    if event.overflow == PhlogistonOverflow::ToDriver && rest != 0.0 {
        change_drivers_phlogiston(world, event.vehicle, rest);
    }
}

fn change_drivers_phlogiston(world: &mut World, vehicle: Entity, points: f32) {
    let driver = world
        .get::<Vehicle>(vehicle)
        .and_then(|held| held.seats.get(&DRIVER_SEAT))
        .and_then(|rider| world.resource::<PlayerIndex>().get(rider.uid));
    let Some(player) = driver else {
        return;
    };

    let change = PhlogistonChange::By(points);
    emit(world, PhlogistonChanged { player, change });
}

/// Notifies the phlogiston to the driver, and to its operator too.
fn notify_phlogiston(world: &mut World, vehicle: Entity) {
    let driver = world
        .get::<Vehicle>(vehicle)
        .and_then(|held| held.seats.get(&DRIVER_SEAT))
        .map(|rider| rider.uid);
    let operator = world.get::<Operator>(vehicle).map(|operator| operator.uid);

    if let Some(driver) = driver {
        tell_phlogiston(world, vehicle, driver);
    }

    if let Some(operator) = operator.filter(|&operator| Some(operator) != driver) {
        tell_phlogiston(world, vehicle, operator);
    }
}

/// Nothing for a vehicle holding no phlogiston of its own.
pub(crate) fn tell_phlogiston(world: &mut World, vehicle: Entity, uid: Uid) {
    let (Some(held), Some(in_scene)) =
        (world.get::<Vehicle>(vehicle), world.get::<InScene>(vehicle))
    else {
        return;
    };

    let Some(cur_phlogiston) = held.cur_phlogiston else {
        return;
    };

    let notify = VehiclePhlogistonNotify {
        entity_id: in_scene.id.raw(),
        cur_phlogiston,
        ..VehiclePhlogistonNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// The timer step of the vehicle the player drives.
pub(crate) fn tick_driven(world: &mut World, player: Entity, interval: Duration) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    if let Some((vehicle, DRIVER_SEAT)) = riding(world, uid) {
        proc_stamina(world, vehicle, interval, false, true);
    }
}

/// The vehicle's max stamina.
pub(crate) fn max_stamina(world: &World, entity: Entity) -> Option<f32> {
    world.get::<Vehicle>(entity)?;
    vehicle_config(world, entity).map(|(_, config)| config.stamina.upper_limit)
}

/// For the stamina mixin and revive action.
pub(crate) fn change_vehicle_stamina(world: &mut World, entity: Entity, points: f32) {
    change_stamina(world, entity, points, true);
}

/// Handles `ENTITY_MOVE` after world-scene's: a dash's sprint cost.
pub(crate) fn on_vehicle_move(
    world: &mut World,
    ctx: &InvokeCtx,
    entry: &mut CombatInvokeEntry,
) -> InvokeVerdict {
    let keep = InvokeVerdict::Forward { about: None };
    let CombatData::EntityMove(info) = &entry.combat_data else {
        return keep;
    };

    let Some(state) = info.motion_info.as_ref().map(|motion| motion.state) else {
        return keep;
    };

    let Some(vehicle) = entity_by_id(world, ctx.scene, EntityId::from_raw(info.entity_id)) else {
        return keep;
    };

    let Some(mut held) = world.get_mut::<Vehicle>(vehicle) else {
        return keep;
    };

    let dashed = held.dash_ended(state, info.scene_time);
    if held.set_motion(state, info.scene_time)
        && let Some((_, config)) = vehicle_config(world, vehicle)
    {
        change_stamina(world, vehicle, -config.stamina.sprint_cost, true);
    }

    if let Some((uid, dash_s)) = dashed
        && let Some((_, config)) = vehicle_config(world, vehicle)
    {
        let ended = VehicleDashEnded { uid, vehicle_type: config.vehicle_type, dash_s };
        emit(world, ended);
    }

    keep
}

/// Where the player's own avatar lands in a move that gets the ride check.
fn ride_checked_landing(world: &World, ctx: &InvokeCtx, entry: &CombatInvokeEntry) -> Option<Vec3> {
    let CombatData::EntityMove(info) = &entry.combat_data else {
        return None;
    };

    let motion = info.motion_info.as_ref()?;
    let pos = motion.pos.as_ref().map(from_vector)?;
    if !checks_ride(motion.state) {
        return None;
    }

    let avatar = current_avatar(world, ctx.player)?;
    if entity_by_id(world, ctx.scene, EntityId::from_raw(info.entity_id)) != Some(avatar) {
        return None;
    }

    Some(landing_pos(world, avatar, motion.state, pos))
}

/// Handles `ENTITY_MOVE` after world-scene's: the distance check on a rider's avatar move.
pub(crate) fn check_ride_distance(
    world: &mut World,
    ctx: &InvokeCtx,
    entry: &mut CombatInvokeEntry,
) -> InvokeVerdict {
    let keep = InvokeVerdict::Forward { about: None };
    let Some(pos) = ride_checked_landing(world, ctx, entry) else {
        return keep;
    };

    let Some(max) = world
        .get_resource::<VehicleLimits>()
        .and_then(|limits| limits.ride_m)
    else {
        return keep;
    };

    let Some((vehicle, _)) = riding(world, ctx.uid) else {
        return keep;
    };

    if is_climbing_in(world, vehicle, ctx.uid) {
        return keep;
    }

    // 3.4 had no seatless vehicles; a 7.2 remote-control one may leave its avatar far behind.
    if vehicle_config(world, vehicle).is_none_or(|(_, config)| !config.has_seats) {
        return keep;
    }

    let Some(at) = world
        .get::<Transform>(vehicle)
        .map(|transform| transform.pos)
    else {
        return keep;
    };

    let distance = pos.xz().distance(at.xz());
    if distance > max {
        debug!(
            "{} rode {distance:.1} m from {vehicle}, so gets off",
            ctx.uid
        );
        if let Err(retcode) = exit_for(world, vehicle, ctx.uid, VehicleInteractReason::SPEED_CHECK)
        {
            debug!("{} stays seated in {vehicle}: {retcode:?}", ctx.uid);
        }
    }

    keep
}

/// Until then the client still sends the avatar from where the player pressed the key.
fn is_climbing_in(world: &World, vehicle: Entity, uid: Uid) -> bool {
    let now = world.resource::<WallClock>().now();

    world.get::<Vehicle>(vehicle).is_some_and(|held| {
        held.seats
            .values()
            .any(|rider| rider.uid == uid && now.saturating_since(rider.entered_at) < CLIMB_IN)
    })
}

/// Whether a move state gets the ride check.
///
/// The other moves skip the speed check, and so the ride check.
fn checks_ride(state: MotionState) -> bool {
    !matches!(
        state,
        MotionState::NONE | MotionState::FIGHT | MotionState::LAND_SPEED
    )
}

/// A same-scene teleport takes the rider off.
pub(crate) fn exit_on_far_transfer(world: &mut World, avatar: Entity) {
    let Some((player, uid)) = owner_of(world, avatar) else {
        return;
    };

    let Some(entering) = world.get::<Entering>(player).copied() else {
        return;
    };

    if entering.origin.same_scene() == SameScene::No {
        return;
    }

    let Some(max) = world
        .get_resource::<VehicleLimits>()
        .and_then(|limits| limits.transfer_m)
    else {
        return;
    };

    let Some((vehicle, _)) = riding(world, uid) else {
        return;
    };

    let Some(at) = world
        .get::<Transform>(vehicle)
        .map(|transform| transform.pos)
    else {
        return;
    };

    if entering.dest.pos.distance(at) > max
        && let Err(retcode) = exit_for(world, vehicle, uid, VehicleInteractReason::ENTER_SCENE)
    {
        debug!("{uid} teleports away still seated in {vehicle}: {retcode:?}");
    }
}

/// The owner hears it, if still in the world.
pub(crate) fn on_creature_died(world: &mut World, died: &CreatureDied) {
    let Some(owner) = world
        .get::<Vehicle>(died.entity)
        .and_then(|held| held.owner)
    else {
        return;
    };

    if world.resource::<PlayerIndex>().get(owner).is_none() {
        return;
    }

    let Some((_, config)) = vehicle_config(world, died.entity) else {
        return;
    };

    let attacker = died
        .killer_entity
        .map(|killer| top_owner(world, killer).unwrap_or(killer))
        .and_then(|top| world.get::<EntityKind>(top))
        .map(|kind| kind.0);

    let killed = VehicleKilled { owner, vehicle_type: config.vehicle_type, attacker };
    emit(world, killed);
}

/// Walks up the gadget owners to the top one.
///
/// None for an unowned entity or a long chain.
pub(crate) fn top_owner(world: &World, entity: Entity) -> Option<Entity> {
    let mut top = crate::gadget::owner(world, entity)?;
    for _ in 0..MAX_OWNER_HOPS {
        match crate::gadget::owner(world, top) {
            Some(owner) => top = owner,
            None => return Some(top),
        }
    }

    None
}

/// The vehicles in a player location notify.
pub(crate) fn vehicle_locations(
    world: &World,
    scene: Entity,
    notify: &mut ScenePlayerLocationNotify,
) {
    let Some(mut vehicles) =
        world.try_query::<(&Vehicle, &Gadget, &InScene, &Transform, Option<&FightProps>)>()
    else {
        return;
    };

    let index = world.resource::<PlayerIndex>();
    let mut listed: Vec<(Uid, GadgetId, VehicleLocationInfo)> = Vec::new();
    for (held, gadget, in_scene, at, props) in vehicles.iter(world) {
        let Some(owner) = held.owner.filter(|_| in_scene.scene == scene) else {
            continue;
        };

        let uid_list = held
            .seats
            .values()
            .filter(|rider| index.get(rider.uid).is_some())
            .map(|rider| rider.uid.0)
            .collect();
        let location = VehicleLocationInfo {
            uid_list,
            pos: Some(to_vector(at.pos)),
            rot: Some(to_vector(at.rot)),
            cur_hp: props.map_or(0.0, FightProps::cur_hp),
            entity_id: in_scene.id.raw(),
            max_hp: props.map_or(0.0, FightProps::max_hp),
            owner_uid: owner.0,
            gadget_id: gadget.gadget_id.0,
            ..VehicleLocationInfo::default()
        };

        listed.push((owner, gadget.gadget_id, location));
    }

    listed.sort_by_key(|(owner, gadget_id, _)| (*owner, *gadget_id));
    notify
        .vehicle_loc_list
        .extend(listed.into_iter().map(|(_, _, location)| location));
}

/// Frees the rider's seat and tells the vehicle's scene.
pub fn exit(world: &mut World, vehicle: Entity, uid: Uid) -> Result<(), Retcode> {
    exit_for(world, vehicle, uid, VehicleInteractReason::NONE)
}

/// Exits, naming why in the reply as 7.2 tags a forced exit.
pub fn exit_for(
    world: &mut World,
    vehicle: Entity,
    uid: Uid,
    reason: VehicleInteractReason,
) -> Result<(), Retcode> {
    let (slot, rider) = world
        .get_mut::<Vehicle>(vehicle)
        .ok_or(Retcode::GADGET_NOT_VEHICLE)?
        .leave(uid)
        .ok_or(Retcode::NOT_IN_VEHICLE)?;
    if slot == DRIVER_SEAT {
        settle_authority(world, vehicle);
    }

    restore_boarded_from(world, uid);
    take_team_buff(world, vehicle, uid);
    let in_scene = world
        .get::<InScene>(vehicle)
        .copied()
        .ok_or(Retcode::FAIL)?;

    let rsp = VehicleInteractRsp {
        interact_reason: reason,
        ..interact_rsp(world, in_scene.id, VehicleInteractType::OUT, uid, slot)
    };

    let to = Recipient::Scene { scene: in_scene.scene, except: None };
    send(world, to, rsp);

    if let Some((gadget_id, config)) = vehicle_config(world, vehicle) {
        let now = world.resource::<WallClock>().now();
        let seated = now.saturating_since(rider.entered_at);
        let exited = VehicleExited {
            uid,
            gadget_id,
            vehicle_type: config.vehicle_type,
            seated_s: u32::try_from(seated.as_secs()).unwrap_or(u32::MAX),
        };
        let hooks = world.resource::<VehicleExitHooks>().0.clone();
        for hook in hooks {
            hook(world, &exited);
        }
    }

    if world.get::<LeavesUnridden>(vehicle).is_some() && world.get::<Hovers>(vehicle).is_none() {
        emit(world, LeftUnridden(vehicle));
    }

    Ok(())
}

/// Exits a `LeavesUnridden` vehicle that stays to finish its work.
pub fn exit_and_leave_it(
    world: &mut World,
    vehicle: Entity,
    uid: Uid,
    reason: VehicleInteractReason,
) -> Result<(), Retcode> {
    let rides = world
        .get::<Vehicle>(vehicle)
        .is_some_and(|held| held.slot_of(uid).is_some());
    if rides && world.get::<LeavesUnridden>(vehicle).is_some() {
        world.entity_mut(vehicle).insert(Hovers);
    }

    exit_for(world, vehicle, uid, reason)
}

/// A view hook: whoever left it hovering is too far off to need it.
pub(crate) fn on_exited_view(world: &mut World, uid: Uid, entities: &[Entity]) {
    for &vehicle in entities {
        let owner = world.get::<Vehicle>(vehicle).and_then(|held| held.owner);
        if owner == Some(uid) && world.get::<Hovers>(vehicle).is_some() {
            emit(world, LeftUnridden(vehicle));
        }
    }
}

/// Keeps the player's location for the exit.
fn keep_boarded_from(world: &mut World, player: Entity) {
    let Some(location) = world.get::<PlayerLocation>(player).copied() else {
        return;
    };

    let Some(scene) = location.last_valid_scene else {
        return;
    };

    let boarded = BoardedFrom {
        pos: location.last_valid_pos,
        rot: location.last_valid_rot,
        scene,
    };

    world.entity_mut(player).insert(boarded);
}

/// Restores the last valid location, in the scene it was kept in.
fn restore_boarded_from(world: &mut World, uid: Uid) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    let Some(boarded) = world.entity_mut(player).take::<BoardedFrom>() else {
        return;
    };

    let Some(mut location) = world.get_mut::<PlayerLocation>(player) else {
        return;
    };

    if location.last_valid_scene == Some(boarded.scene) {
        location.last_valid_pos = boarded.pos;
        location.last_valid_rot = boarded.rot;
    }
}

/// The block's team buff leaves the rider, if still in the world.
fn take_team_buff(world: &mut World, vehicle: Entity, uid: Uid) {
    let buff = vehicle_config(world, vehicle).and_then(|(_, config)| config.server_buff_id);
    let player = world.resource::<PlayerIndex>().get(uid);
    if let (Some(buff), Some(player)) = (buff, player) {
        del_team_buff_id(world, player, BuffId(buff));
    }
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

/// The guid of `uid`'s current avatar.
///
/// 0 for a player gone from the world.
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

/// The vehicle `uid` rides and its seat.
pub fn riding(world: &World, uid: Uid) -> Option<(Entity, u32)> {
    let mut vehicles = world.try_query::<(Entity, &Vehicle)>()?;
    vehicles
        .iter(world)
        .find_map(|(entity, vehicle)| Some((entity, vehicle.slot_of(uid)?)))
}

/// The config type of the vehicle `uid` rides.
pub fn rider_vehicle_type(world: &World, uid: Uid) -> Option<VehicleType> {
    let (vehicle, _) = riding(world, uid)?;
    vehicle_config(world, vehicle).map(|(_, config)| config.vehicle_type)
}

/// Gets every rider off, from the leaving hook, so on any despawn.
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

/// Success answers through the scene, a refusal to the sender.
pub(crate) fn on_interact(world: &mut World, ctx: &HandlerCtx, req: VehicleInteractReq) {
    let Some(vehicle) = find_vehicle(world, ctx.player, req.entity_id) else {
        debug!("{}: no vehicle {} in its scene", ctx.uid, req.entity_id);
        return;
    };

    let result = if req.interact_type == VehicleInteractType::IN {
        enter(world, vehicle, ctx.player, req.pos)
    } else if req.is_need_destroy {
        exit(world, vehicle, ctx.uid)
    } else {
        exit_and_leave_it(world, vehicle, ctx.uid, VehicleInteractReason::NONE)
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

/// Refusals before the vehicle comp only log, so nothing answers them.
fn find_vehicle(world: &World, player: Entity, entity_id: u32) -> Option<Entity> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    entity_by_id(world, scene, EntityId::from_raw(entity_id))
        .filter(|entity| world.get::<Vehicle>(*entity).is_some())
}

/// A scene's members go without `despawn_entities`, so no `leaving` hook.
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

/// Off while the field still names the rider's avatar guid.
pub(crate) fn on_leaving(world: &mut World, player: Entity) {
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        get_off(world, uid);
    }
}

/// The rider gets off on leaving the scene.
fn get_off(world: &mut World, uid: Uid) {
    if let Some((vehicle, _)) = riding(world, uid)
        && let Err(retcode) = exit(world, vehicle, uid)
    {
        debug!("{uid} left its scene still seated in {vehicle}: {retcode:?}");
    }
}

/// A guest's vehicles die with `SUB_PLAYER_LEAVE`, the world owner's only if they leave unridden.
pub(crate) fn on_left_scene(world: &mut World, left: &LeftScene) {
    let is_owner = left.uid == world.resource::<WorldOwner>().uid;
    let Some(scene) = scene_entity(world, left.scene_id) else {
        return;
    };

    for (vehicle, _) in owned_vehicles(world, scene, left.uid) {
        if !is_owner || world.get::<LeavesUnridden>(vehicle).is_some() {
            destroy(world, vehicle, HpReason::SubPlayerLeave);
        }
    }
}

/// Builds the info: each seat's slot and avatar, without the rider's uid.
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
        cur_phlogiston: vehicle.cur_phlogiston.unwrap_or_default(),
        ..VehicleInfo::default()
    }
}

/// A rider's avatar names its vehicle.
pub(crate) fn avatar_vehicle_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(scene_entity_info::Entity::Avatar(avatar)) = info.entity.as_mut() else {
        return;
    };

    // Off-field and mid-goto avatars name no vehicle.
    let on_scene = world
        .get::<Visibility>(entity)
        .is_some_and(|visibility| *visibility != Visibility::Hidden);
    if !on_scene {
        return;
    }

    let Some((_, uid)) = owner_of(world, entity) else {
        return;
    };

    let Some((vehicle, slot)) = riding(world, uid) else {
        return;
    };

    let returns_to = world
        .get::<Vehicle>(vehicle)
        .and_then(|held| held.seats.get(&slot)?.returns_to);
    let (Some(in_scene), Some(at)) = (
        world.get::<InScene>(vehicle),
        returns_to.or_else(|| world.get::<Transform>(vehicle).copied()),
    ) else {
        return;
    };

    let config = vehicle_config(world, vehicle);

    // The 7.2 client dereferences both enter vectors unchecked; 3.4 sent neither.
    avatar.cur_vehicle_info = Some(CurVehicleInfo {
        entity_id: in_scene.id.raw(),
        pos: slot,
        gadget_id: config.map_or(0, |(gadget_id, _)| gadget_id.0),
        enter_pos: Some(to_vector(at.pos)),
        vehicle_type: config
            .and_then(|(_, config)| config.vehicle_type.code())
            .unwrap_or(0),
        enter_rot: Some(to_vector(at.rot)),
        ..CurVehicleInfo::default()
    });
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::time::Duration;

    use open_shen_proto::game::{
        EntityMoveInfo, MotionInfo, SceneAvatarInfo, SceneEntityAiInfo, SceneEntityAppearNotify,
        VisionType, scene_gadget_info,
    };
    use open_shen_protobuf::{Message, Reader};
    use open_shen_resources::{ChangePhlogistonParams, ConfigTypeName, ConstValueRow, MixinKind};
    use open_shen_types::{AvatarId, PeerId};
    use open_shen_world_ability::exec::EntityTags;
    use open_shen_world_combat::TeamBuffs;
    use open_shen_world_scene::authority::{Authority, AuthorityLocked};
    use open_shen_world_scene::enter::{TransferDest, TransferReason, begin_transfer};
    use open_shen_world_scene::entity::{VisionContext, despawn_entities};
    use open_shen_world_scene::movement::place_player;
    use open_shen_world_scene::peer::peer_of;

    use super::*;
    use crate::testing::{
        BIG_WORLD, DRILLHEAD, DRILLHEAD_JSON, GUEST, Harness, OWNER, PLAIN, ROBOT_VACUUM, SAURIAN,
        SKIFF, SKIFF_BUFF, operated_by, phlogiston_pack, tagged_pack,
    };
    use crate::vehicle::operate::set_operator;

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const SKIFF_STAMINA: f32 = 240.0;
    const VEHICLE_PHLOGISTON: f32 = 50.0;

    fn spawn(
        harness: &mut Harness,
        scene: Entity,
        owner: Uid,
        gadget_id: GadgetId,
    ) -> Result<Entity, VehicleError> {
        let spawn = VehicleSpawn { scene, owner, gadget_id, pos: AT, rot: Vec3::ZERO };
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
        Rider { uid, entered_at: UnixMillis(0), returns_to: None }
    }

    const TICK: Duration = Duration::from_millis(200);
    const SKIFF_HP: f32 = 1_000.0;

    /// The 7.2 `Skiff_Normal_01` stamina block.
    fn skiff_stamina() -> VehicleStamina {
        VehicleStamina {
            upper_limit: SKIFF_STAMINA,
            dash_cost_per_s: 10.2,
            sprint_cost: 1.0,
            recover_per_s: 25.0,
            recover_wait_s: 1.5,
        }
    }

    fn board(harness: &mut Harness, uid: Uid, vehicle: Entity) {
        let req = request(harness, vehicle, VehicleInteractType::IN, 0);
        harness.notify(uid, req);
    }

    fn team_buffs(harness: &Harness, uid: Uid) -> Vec<BuffId> {
        harness
            .world
            .get::<TeamBuffs>(harness.player(uid))
            .map(|team| team.iter().map(|buff| buff.id).collect())
            .unwrap_or_default()
    }

    fn stamina_told(harness: &mut Harness) -> Vec<(Recipient, f32)> {
        harness
            .sent::<VehicleStaminaNotify>()
            .into_iter()
            .map(|(to, notify)| (to, notify.cur_stamina))
            .collect()
    }

    fn phlogiston_told(harness: &mut Harness) -> Vec<(Recipient, u32, f32)> {
        harness
            .sent::<VehiclePhlogistonNotify>()
            .into_iter()
            .map(|(to, notify)| (to, notify.entity_id, notify.cur_phlogiston))
            .collect()
    }

    fn vehicle_move(harness: &Harness, vehicle: Entity, state: MotionState) -> CombatInvokeEntry {
        let info = EntityMoveInfo {
            entity_id: harness.entity_id(vehicle).raw(),
            motion_info: Some(MotionInfo { state, ..MotionInfo::default() }),
            ..EntityMoveInfo::default()
        };
        CombatInvokeEntry {
            combat_data: CombatData::EntityMove(info),
            ..CombatInvokeEntry::default()
        }
    }

    fn close_to(actual: f32, expected: f32) -> bool {
        (actual - expected).abs() < 1e-3
    }

    fn skiff_exit() -> VehicleExited {
        VehicleExited {
            uid: OWNER,
            gadget_id: SKIFF,
            vehicle_type: VehicleType::Skiff,
            seated_s: 0,
        }
    }

    /// The harness avatar is no `Avatar`, which `leave_world` would despawn as a gadget.
    fn log_out(harness: &mut Harness, uid: Uid, avatar: Entity) {
        let real = Avatar { avatar_id: AvatarId(10_000_007) };
        harness.world.entity_mut(avatar).insert(real);
        harness.run_leaving_hooks(uid);
    }

    fn left(harness: &mut Harness, uid: Uid) {
        let left = LeftScene { uid, scene_id: BIG_WORLD };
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
    fn vehicle_phlogiston_stays_between_zero_and_its_limit_and_a_set_takes_the_value() {
        let mut vehicle = Vehicle { cur_phlogiston: Some(10.0), ..Vehicle::default() };

        vehicle.change_phlogiston(PhlogistonChange::By(-2.5), VEHICLE_PHLOGISTON);
        assert_eq!(vehicle.cur_phlogiston, Some(7.5));
        vehicle.change_phlogiston(PhlogistonChange::By(-20.0), VEHICLE_PHLOGISTON);
        assert_eq!(vehicle.cur_phlogiston, Some(0.0));
        vehicle.change_phlogiston(PhlogistonChange::By(80.0), VEHICLE_PHLOGISTON);
        assert_eq!(vehicle.cur_phlogiston, Some(VEHICLE_PHLOGISTON));
        vehicle.change_phlogiston(PhlogistonChange::To(12.0), VEHICLE_PHLOGISTON);
        assert_eq!(vehicle.cur_phlogiston, Some(12.0));
    }

    #[test]
    fn a_phlogiston_change_that_is_not_finite_leaves_the_vehicles_value() {
        let mut vehicle = Vehicle { cur_phlogiston: Some(10.0), ..Vehicle::default() };
        vehicle.change_phlogiston(PhlogistonChange::By(f32::NAN), VEHICLE_PHLOGISTON);
        vehicle.change_phlogiston(PhlogistonChange::To(f32::INFINITY), VEHICLE_PHLOGISTON);

        assert_eq!(vehicle.cur_phlogiston, Some(10.0));
    }

    #[test]
    fn a_vehicle_holding_no_phlogiston_takes_no_change() {
        let mut vehicle = Vehicle::default();
        let moved = vehicle.change_phlogiston(PhlogistonChange::To(12.0), VEHICLE_PHLOGISTON);
        assert!(!moved);
        assert_eq!(vehicle.cur_phlogiston, None);
    }

    #[test]
    fn only_a_vehicle_or_auto_target_phlogiston_site_marks_its_vehicle() {
        let mixin = |target_type| {
            let params =
                ChangePhlogistonParams { target_type, ..ChangePhlogistonParams::default() };
            Site::Mixin(ConfigMixin {
                kind: MixinKind::ChangePhlogiston,
                type_name: ConfigTypeName("ChangePhlogistonMixin".into()),
                predicates: Vec::new(),
                params: MixinParams::ChangePhlogiston(params),
            })
        };

        assert!(spends_vehicle_phlogiston(&mixin(PhlogistonTarget::Vehicle)));
        assert!(!spends_vehicle_phlogiston(&mixin(PhlogistonTarget::Team)));
        assert!(spends_vehicle_phlogiston(&mixin(PhlogistonTarget::Auto)));
    }

    #[test]
    fn a_spend_past_the_vehicles_own_phlogiston_takes_the_rest_from_its_driver() {
        let data = phlogiston_pack(&["Skiff_Normal_01"]);
        let mut harness = Harness::with_data(&[], data);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        board(&mut harness, OWNER, skiff);
        let changes = [
            (-45.0, PhlogistonOverflow::ToDriver),
            (-12.5, PhlogistonOverflow::ToDriver),
            (-10.0, PhlogistonOverflow::Dropped),
            (60.0, PhlogistonOverflow::ToDriver),
        ];
        for (points, overflow) in changes {
            let change = PhlogistonChange::By(points);
            let changed = VehiclePhlogistonChanged { vehicle: skiff, change, overflow };
            emit(&mut harness.world, changed);
        }
        harness.settle();

        let driver = harness.player(OWNER);
        let moved = |delta| PhlogistonChanged {
            player: driver,
            change: PhlogistonChange::By(delta),
        };
        assert_eq!(
            harness.events::<PhlogistonChanged>(),
            [moved(-7.5), moved(10.0)]
        );
        let held = harness.world.get::<Vehicle>(skiff).unwrap();
        assert_eq!(held.cur_phlogiston, Some(VEHICLE_PHLOGISTON));
    }

    #[test]
    fn a_vehicle_without_its_own_phlogiston_leaves_the_whole_spend_to_its_driver() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        board(&mut harness, OWNER, skiff);

        let change = PhlogistonChange::By(-12.5);
        for overflow in [PhlogistonOverflow::ToDriver, PhlogistonOverflow::Dropped] {
            let changed = VehiclePhlogistonChanged { vehicle: skiff, change, overflow };
            emit(&mut harness.world, changed);
        }
        harness.settle();

        let player = harness.player(OWNER);
        let paid = PhlogistonChanged { player, change };
        assert_eq!(harness.events::<PhlogistonChanged>(), [paid]);
    }

    #[test]
    fn a_player_vehicle_with_a_vehicle_phlogiston_site_starts_at_the_limit_and_others_hold_none() {
        let data = phlogiston_pack(&["Skiff_Normal_01"]);
        let mut harness = Harness::with_data(&[], data);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);

        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let vacuum = spawn(&mut harness, scene, OWNER, ROBOT_VACUUM).unwrap();

        let held = |vehicle| {
            harness
                .world
                .get::<Vehicle>(vehicle)
                .unwrap()
                .cur_phlogiston
        };

        assert_eq!(held(skiff), Some(VEHICLE_PHLOGISTON));
        assert_eq!(held(vacuum), None);
    }

    #[test]
    fn a_group_drillhead_appears_with_its_phlogiston_at_the_limit() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {DRILLHEAD}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let data = phlogiston_pack(&[DRILLHEAD_JSON]);
        let mut harness = Harness::with_data(&[(7, AT, source.as_str())], data);
        let scene = harness.big_world();

        let group = harness.load(scene, 7);
        let drillhead = harness.gadget(group, 1).expect("spawned by the builder");

        let held = harness.world.get::<Vehicle>(drillhead).unwrap();
        assert_eq!(held.cur_phlogiston, Some(VEHICLE_PHLOGISTON));
        assert_eq!(
            info(&harness.world, held).cur_phlogiston,
            VEHICLE_PHLOGISTON
        );
    }

    #[test]
    fn a_vehicle_phlogiston_change_moves_only_a_holding_vehicles_value() {
        let data = phlogiston_pack(&["Skiff_Normal_01"]);
        let mut harness = Harness::with_data(&[], data);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let vacuum = spawn(&mut harness, scene, OWNER, ROBOT_VACUUM).unwrap();

        let spent = |vehicle| VehiclePhlogistonChanged {
            vehicle,
            change: PhlogistonChange::By(-12.5),
            overflow: PhlogistonOverflow::Dropped,
        };
        emit(&mut harness.world, spent(skiff));
        emit(&mut harness.world, spent(vacuum));
        emit(&mut harness.world, spent(avatar));
        harness.settle();

        let held = |vehicle| {
            harness
                .world
                .get::<Vehicle>(vehicle)
                .unwrap()
                .cur_phlogiston
        };

        assert_eq!(held(skiff), Some(37.5));
        assert_eq!(held(vacuum), None);
        assert!(harness.world.get::<Vehicle>(avatar).is_none());
    }

    #[test]
    fn a_phlogiston_change_tells_only_the_driver_and_only_when_it_moves() {
        let data = phlogiston_pack(&["Skiff_Normal_01"]);
        let mut harness = Harness::with_data(&[], data);
        let scene = harness.big_world();
        harness.add_guest();
        harness.enter(OWNER, scene, AT);
        harness.enter(GUEST, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let change = |change| VehiclePhlogistonChanged {
            vehicle: skiff,
            change,
            overflow: PhlogistonOverflow::Dropped,
        };

        emit(&mut harness.world, change(PhlogistonChange::By(-10.0)));
        harness.settle();
        assert!(phlogiston_told(&mut harness).is_empty());

        board(&mut harness, OWNER, skiff);
        harness.sent_kinds();
        emit(&mut harness.world, change(PhlogistonChange::By(-2.5)));
        emit(&mut harness.world, change(PhlogistonChange::By(0.0)));
        harness.settle();

        let id = harness.entity_id(skiff).raw();
        assert_eq!(
            phlogiston_told(&mut harness),
            [(Recipient::Player(OWNER), id, 37.5)]
        );
    }

    #[test]
    fn a_phlogiston_change_tells_the_driver_and_the_operator_once_each() {
        let data = phlogiston_pack(&["Skiff_Normal_01"]);
        let mut harness = Harness::with_data(&[], data);
        let scene = harness.big_world();
        harness.add_guest();
        harness.enter(OWNER, scene, AT);
        harness.enter(GUEST, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let change = VehiclePhlogistonChanged {
            vehicle: skiff,
            change: PhlogistonChange::By(-2.5),
            overflow: PhlogistonOverflow::Dropped,
        };

        set_operator(&mut harness.world, skiff, operated_by(GUEST));
        harness.sent_kinds();
        emit(&mut harness.world, change);
        harness.settle();
        let operated = phlogiston_told(&mut harness);
        board(&mut harness, OWNER, skiff);
        harness.sent_kinds();
        emit(&mut harness.world, change);
        harness.settle();
        let both = phlogiston_told(&mut harness);
        set_operator(&mut harness.world, skiff, operated_by(OWNER));
        harness.sent_kinds();
        emit(&mut harness.world, change);
        harness.settle();
        let driving_and_operating = phlogiston_told(&mut harness);

        let id = harness.entity_id(skiff).raw();
        assert_eq!(operated, [(Recipient::Player(GUEST), id, 47.5)]);
        assert_eq!(
            both,
            [
                (Recipient::Player(OWNER), id, 45.0),
                (Recipient::Player(GUEST), id, 45.0)
            ]
        );
        assert_eq!(
            driving_and_operating,
            [(Recipient::Player(OWNER), id, 42.5)]
        );
    }

    #[test]
    fn boarding_tells_the_new_driver_its_vehicles_phlogiston_only_if_it_holds_some() {
        let data = phlogiston_pack(&["Skiff_Normal_01"]);
        let mut holding = Harness::with_data(&[], data);
        let mut plain = Harness::new(&[]);
        let boarded = |harness: &mut Harness| {
            let scene = harness.big_world();
            harness.enter(OWNER, scene, AT);
            let skiff = spawn(harness, scene, OWNER, SKIFF).unwrap();
            harness.sent_kinds();
            board(harness, OWNER, skiff);

            (harness.entity_id(skiff).raw(), phlogiston_told(harness))
        };

        let (id, told) = boarded(&mut holding);
        assert_eq!(told, [(Recipient::Player(OWNER), id, VEHICLE_PHLOGISTON)]);
        assert!(boarded(&mut plain).1.is_empty());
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
        let owner_peer = peer_of(&harness.world, OWNER).unwrap();
        assert_eq!(gadget.authority_peer_id, owner_peer.0);
        assert_eq!(gadget.born_type, GadgetBornType::NONE);
        assert_eq!(gadget.owner_entity_id, 0);
    }

    #[test]
    fn an_occupied_vehicle_lists_its_seats_by_avatar_guid_without_the_uid() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        board(&mut harness, OWNER, skiff);

        let held = harness.world.get::<Vehicle>(skiff).unwrap();
        let member = VehicleMember {
            avatar_guid: guid(&harness, avatar),
            pos: DRIVER_SEAT,
            ..VehicleMember::default()
        };

        let expected = VehicleInfo {
            member_list: vec![member],
            owner_uid: OWNER.0,
            cur_stamina: SKIFF_STAMINA,
            ..VehicleInfo::default()
        };

        assert_eq!(info(&harness.world, held), expected);
    }

    #[test]
    fn a_player_vehicle_appears_born_where_it_was_summoned_with_its_ai_open() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        harness.sent_kinds();

        spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        harness.settle();

        let appeared = harness.sent::<SceneEntityAppearNotify>();
        let entity = &appeared[0].1.entity_list[0];
        let authority = entity.entity_authority_info.as_ref().unwrap();
        assert_eq!(authority.born_pos, Some(to_vector(AT)));
        let expected = SceneEntityAiInfo {
            is_ai_open: true,
            born_pos: Some(to_vector(AT)),
            ..SceneEntityAiInfo::default()
        };

        assert_eq!(authority.ai_info, Some(expected));
    }

    #[test]
    fn a_player_vehicle_spawns_with_its_config_initial_tags() {
        let data = tagged_pack("Skiff_Normal_01", &["_Mark_Sorush_Interact"]);
        let mut harness = Harness::with_data(&[], data);
        let scene = harness.big_world();

        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();

        let tags = harness.world.get::<EntityTags>(skiff).unwrap();
        assert_eq!(tags.0, BTreeSet::from(["_Mark_Sorush_Interact".to_owned()]));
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
    fn clearing_recycles_only_the_owners_vehicles_of_that_gadget() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.add_guest();
        harness.enter(OWNER, scene, AT);
        harness.enter(GUEST, scene, AT);
        let owned = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let guests = spawn(&mut harness, scene, GUEST, SKIFF).unwrap();
        harness.give_hp(owned, SKIFF_HP);

        clear_owned_vehicles(&mut harness.world, OWNER, BIG_WORLD, PLAIN);
        harness.settle();
        let kept = harness.world.get::<InScene>(owned).is_some();
        clear_owned_vehicles(&mut harness.world, OWNER, BIG_WORLD, SKIFF);
        harness.settle();

        assert!(kept);
        assert!(harness.world.get::<InScene>(owned).is_none());
        assert!(harness.world.get::<InScene>(guests).is_some());
        let died: Vec<(Entity, HpReason)> = harness
            .events::<CreatureDied>()
            .into_iter()
            .map(|died| (died.entity, died.reason))
            .collect();
        assert_eq!(died, [(owned, HpReason::AttackByRecycle)]);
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

        let at = *harness.world.get::<Transform>(skiff).unwrap();
        let entered = VehicleInteractRsp {
            entity_id: id,
            gadget_id: SKIFF.0,
            vehicle_type: 2,
            enter_pos: Some(to_vector(at.pos)),
            enter_rot: Some(to_vector(at.rot)),
            interact_type: VehicleInteractType::IN,
            member: Some(member),
            ..VehicleInteractRsp::default()
        };

        let to = Recipient::Scene { scene, except: None };
        assert_eq!(harness.sent::<VehicleInteractRsp>(), [(to, entered)]);
    }

    #[test]
    fn the_filled_driver_seat_locks_the_vehicles_authority_on_the_driver() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let player = harness.player(OWNER);

        enter(&mut harness.world, skiff, player, DRIVER_SEAT).unwrap();
        assert_eq!(
            harness.world.get::<Authority>(skiff),
            Some(&Authority(PeerId(1)))
        );
        assert!(harness.world.get::<AuthorityLocked>(skiff).is_some());

        exit(&mut harness.world, skiff, OWNER).unwrap();
        assert!(harness.world.get::<AuthorityLocked>(skiff).is_none());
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
            gadget_id: SKIFF,
            vehicle_type: VehicleType::Skiff,
            seated_s: 181,
        };

        assert_eq!(harness.events::<VehicleExited>(), [exited]);
    }

    fn last_valid(harness: &Harness, uid: Uid) -> (Vec3, Vec3, Option<Entity>) {
        let location = harness
            .world
            .get::<PlayerLocation>(harness.player(uid))
            .unwrap();
        (
            location.last_valid_pos,
            location.last_valid_rot,
            location.last_valid_scene,
        )
    }

    fn move_last_valid(harness: &mut Harness, uid: Uid, pos: Vec3, scene: Entity) {
        let player = harness.player(uid);
        let mut location = harness.world.get_mut::<PlayerLocation>(player).unwrap();
        location.last_valid_pos = pos;
        location.last_valid_rot = Vec3::new(0.0, 90.0, 0.0);
        location.last_valid_scene = Some(scene);
    }

    #[test]
    fn getting_off_restores_the_last_valid_place_the_rider_boarded_with() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let player = harness.player(OWNER);
        place_player(&mut harness.world, player, scene, AT, Vec3::ZERO);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let boarded = last_valid(&harness, OWNER);

        board(&mut harness, OWNER, skiff);
        move_last_valid(&mut harness, OWNER, Vec3::new(400.0, 0.0, 400.0), scene);
        let off = request(&harness, skiff, VehicleInteractType::OUT, 0);
        harness.notify(OWNER, off);

        assert_eq!(last_valid(&harness, OWNER), boarded);
    }

    #[test]
    fn getting_off_a_saurian_keeps_the_place_it_ran_to() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let player = harness.player(OWNER);
        place_player(&mut harness.world, player, scene, AT, Vec3::ZERO);
        let saurian = spawn(&mut harness, scene, OWNER, SAURIAN).unwrap();

        board(&mut harness, OWNER, saurian);
        move_last_valid(&mut harness, OWNER, Vec3::new(400.0, 0.0, 400.0), scene);
        let moved = last_valid(&harness, OWNER);
        let off = request(&harness, saurian, VehicleInteractType::OUT, 0);
        harness.notify(OWNER, off);

        assert_eq!(last_valid(&harness, OWNER), moved);
    }

    #[test]
    fn getting_off_leaves_a_last_valid_place_another_scene_holds() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let player = harness.player(OWNER);
        place_player(&mut harness.world, player, scene, AT, Vec3::ZERO);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let room = harness.room();

        board(&mut harness, OWNER, skiff);
        move_last_valid(&mut harness, OWNER, Vec3::new(4.0, 0.0, 4.0), room);
        let moved = last_valid(&harness, OWNER);
        let off = request(&harness, skiff, VehicleInteractType::OUT, 0);
        harness.notify(OWNER, off);

        assert_eq!(last_valid(&harness, OWNER), moved);
    }

    #[test]
    fn a_rider_s_vehicle_type_is_its_vehicle_s_and_none_on_foot() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        assert_eq!(rider_vehicle_type(&harness.world, OWNER), None);

        board(&mut harness, OWNER, skiff);

        let riding = rider_vehicle_type(&harness.world, OWNER);
        assert_eq!(riding, Some(VehicleType::Skiff));
    }

    #[test]
    fn a_vehicle_past_the_enter_distance_refuses_the_boarder() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let at = |across: f32, up: f32| VehicleSpawn {
            scene,
            owner: OWNER,
            gadget_id: SKIFF,
            pos: Vec3::new(AT.x + across, AT.y + up, AT.z),
            rot: Vec3::ZERO,
        };

        let far = create_player_vehicle(&mut harness.world, at(31.0, 0.0)).unwrap();
        harness.sent_kinds();

        board(&mut harness, OWNER, far);
        let refused = harness.sent::<VehicleInteractRsp>();
        let still_empty = seats(&harness, far).is_empty();
        // 20 m away on the ground, 32 m in 3D.
        let above = create_player_vehicle(&mut harness.world, at(20.0, 25.0)).unwrap();
        board(&mut harness, OWNER, above);
        let refused_above = harness.sent::<VehicleInteractRsp>();
        let above_empty = seats(&harness, above).is_empty();
        let near = create_player_vehicle(&mut harness.world, at(29.0, 0.0)).unwrap();
        board(&mut harness, OWNER, near);

        assert_eq!(refused.len(), 1);
        assert_eq!(refused[0].1.retcode, Retcode::FAIL.0);
        assert!(still_empty);
        assert_eq!(refused_above.len(), 1);
        assert_eq!(refused_above[0].1.retcode, Retcode::FAIL.0);
        assert!(above_empty);
        assert_eq!(seats(&harness, near), [(0, OWNER)]);
    }

    #[test]
    fn vehicle_limits_read_each_getter_from_its_slot() {
        let values = ConstValues::from_rows(
            "ConstValueExcelConfigData.json",
            vec![
                ConstValueRow {
                    name: "CONST_VALUE_VEHICLE_CONFIG".into(),
                    value: ["30", "5", "1", "50", "10", ""].map(String::from).to_vec(),
                },
                ConstValueRow {
                    name: "CONST_VALUE_VEHICLE_PHLOGISTON_LIMIT".into(),
                    value: ["50", ""].map(String::from).to_vec(),
                },
            ],
        )
        .unwrap();
        let limits = VehicleLimits::from_const_values(&values);
        let expected = VehicleLimits {
            enter_m: Some(30.0),
            create_m: Some(50.0),
            create_cd_s: Some(1),
            ride_m: Some(10.0),
            transfer_m: Some(5.0),
            phlogiston_limit: Some(VEHICLE_PHLOGISTON),
        };
        assert_eq!(limits, expected);
    }

    #[test]
    fn a_summon_past_the_create_distance_on_the_ground_is_a_bad_position() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let player = harness.player(OWNER);
        let point = Vec3::new(AT.x + 10.0, 0.0, AT.z);

        let far = check_create(
            &harness.world,
            player,
            point,
            Vec3::new(AT.x + 61.0, 0.0, AT.z),
        );
        // 40 m away on the ground, 100 m up.
        let high = Vec3::new(AT.x + 50.0, 100.0, AT.z);
        let above = check_create(&harness.world, player, point, high);

        assert_eq!(far, Err(Retcode::CREATE_VEHICLE_POS_INVALID));
        assert_eq!(above, Ok(()));
    }

    #[test]
    fn a_summon_inside_the_cooldown_is_refused_and_one_after_it_passes() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let player = harness.player(OWNER);
        let first = check_create(&harness.world, player, AT, AT);

        start_create_cooldown(&mut harness.world, player);
        let again = check_create(&harness.world, player, AT, AT);
        let later = harness
            .world
            .resource::<WallClock>()
            .now()
            .saturating_add(Duration::from_secs(1));
        harness.world.resource_mut::<WallClock>().set(later);
        let after = check_create(&harness.world, player, AT, AT);

        assert_eq!(first, Ok(()));
        assert_eq!(again, Err(Retcode::CREATE_VEHICLE_IN_CD));
        assert_eq!(after, Ok(()));
    }

    fn rider_move(harness: &Harness, avatar: Entity, pos: Vec3) -> CombatInvokeEntry {
        let info = EntityMoveInfo {
            entity_id: harness.entity_id(avatar).raw(),
            motion_info: Some(MotionInfo {
                pos: Some(to_vector(pos)),
                state: MotionState::SKIFF_NORMAL,
                ..MotionInfo::default()
            }),
            ..EntityMoveInfo::default()
        };
        CombatInvokeEntry {
            combat_data: CombatData::EntityMove(info),
            ..CombatInvokeEntry::default()
        }
    }

    fn finish_climbing_in(harness: &mut Harness) {
        let climbed_in = harness
            .world
            .resource::<WallClock>()
            .now()
            .saturating_add(CLIMB_IN);
        harness.world.resource_mut::<WallClock>().set(climbed_in);
    }

    #[test]
    fn a_rider_climbing_in_from_afar_stays_seated_for_four_whole_seconds() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let now_s = harness.world.resource::<WallClock>().now().as_secs();
        let late_in_a_second = UnixMillis(now_s * 1000 + 900);
        harness
            .world
            .resource_mut::<WallClock>()
            .set(late_in_a_second);
        board(&mut harness, OWNER, skiff);
        let ctx = InvokeCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            scene,
            peer: PeerId(1),
        };

        let mut seats_after = |waited_ms| {
            let now = late_in_a_second.saturating_add(Duration::from_millis(waited_ms));
            harness.world.resource_mut::<WallClock>().set(now);
            let mut from_afar = rider_move(&harness, avatar, Vec3::new(AT.x + 14.0, 0.0, AT.z));
            check_ride_distance(&mut harness.world, &ctx, &mut from_afar);

            seats(&harness, skiff)
        };

        assert_eq!(seats_after(3_999), [(0, OWNER)]);
        assert_eq!(seats_after(4_000), []);
    }

    #[test]
    fn a_rider_whose_avatar_moves_past_the_ride_distance_gets_off() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        board(&mut harness, OWNER, skiff);
        finish_climbing_in(&mut harness);
        let ctx = InvokeCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            scene,
            peer: PeerId(1),
        };

        // 9 m away on the ground, 30 m up.
        let mut near = rider_move(&harness, avatar, Vec3::new(AT.x + 9.0, 30.0, AT.z));
        check_ride_distance(&mut harness.world, &ctx, &mut near);
        let still_seated = seats(&harness, skiff);
        harness.sent_kinds();
        let mut far = rider_move(&harness, avatar, Vec3::new(AT.x + 11.0, 0.0, AT.z));
        check_ride_distance(&mut harness.world, &ctx, &mut far);

        assert_eq!(still_seated, [(0, OWNER)]);
        assert!(seats(&harness, skiff).is_empty());
        let off = harness.sent::<VehicleInteractRsp>();
        assert_eq!(off.len(), 1);
        assert_eq!(off[0].1.interact_type, VehicleInteractType::OUT);
        assert_eq!(off[0].1.interact_reason, VehicleInteractReason::SPEED_CHECK);
    }

    fn in_state(mut entry: CombatInvokeEntry, state: MotionState) -> CombatInvokeEntry {
        if let CombatData::EntityMove(info) = &mut entry.combat_data
            && let Some(motion) = info.motion_info.as_mut()
        {
            motion.state = state;
        }

        entry
    }

    #[test]
    fn a_fight_or_none_move_never_trips_the_ride_distance() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        board(&mut harness, OWNER, skiff);
        finish_climbing_in(&mut harness);
        let ctx = InvokeCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            scene,
            peer: PeerId(1),
        };

        let away = Vec3::new(AT.x + 20.0, 0.0, AT.z);

        let moves = [
            in_state(rider_move(&harness, avatar, away), MotionState::FIGHT),
            in_state(rider_move(&harness, avatar, away), MotionState::NONE),
        ];
        for mut entry in moves {
            check_ride_distance(&mut harness.world, &ctx, &mut entry);
        }

        assert_eq!(seats(&harness, skiff), [(0, OWNER)]);
    }

    fn landing_at_zero_checks_the_ride_distance_at_the_kept_x_and_z(state: MotionState) {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        board(&mut harness, OWNER, skiff);
        finish_climbing_in(&mut harness);
        let ctx = InvokeCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            scene,
            peer: PeerId(1),
        };

        let real_avatar = Avatar { avatar_id: AvatarId(10000007) };
        harness.world.entity_mut(avatar).insert(real_avatar);
        let landing = |harness: &Harness, pos| in_state(rider_move(harness, avatar, pos), state);

        let mut near = landing(&harness, Vec3::new(-3.0, 0.0, -4.0));
        check_ride_distance(&mut harness.world, &ctx, &mut near);
        let still_seated = seats(&harness, skiff);
        let away = Vec3::new(AT.x + 20.0, 0.0, AT.z);
        harness.world.get_mut::<Transform>(avatar).unwrap().pos = away;
        let mut far = landing(&harness, Vec3::ZERO);
        check_ride_distance(&mut harness.world, &ctx, &mut far);

        assert_eq!(still_seated, [(0, OWNER)]);
        assert!(seats(&harness, skiff).is_empty());
    }

    #[test]
    fn a_landing_at_zero_checks_the_ride_distance_at_the_avatar_s_kept_x_and_z() {
        landing_at_zero_checks_the_ride_distance_at_the_kept_x_and_z(MotionState::FALL_ON_GROUND);
    }

    #[test]
    fn a_7_2_vehicle_landing_at_zero_checks_the_ride_distance_at_the_kept_x_and_z() {
        landing_at_zero_checks_the_ride_distance_at_the_kept_x_and_z(
            MotionState::VEHICLE_FALL_ON_GROUND,
        );
    }

    #[test]
    fn a_seatless_vehicle_s_rider_never_trips_the_ride_distance() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let robot = spawn(&mut harness, scene, OWNER, ROBOT_VACUUM).unwrap();
        board(&mut harness, OWNER, robot);
        finish_climbing_in(&mut harness);
        let ctx = InvokeCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            scene,
            peer: PeerId(1),
        };

        let mut far = rider_move(&harness, avatar, Vec3::new(AT.x + 20.0, 0.0, AT.z));
        check_ride_distance(&mut harness.world, &ctx, &mut far);

        assert_eq!(seats(&harness, robot), [(0, OWNER)]);
    }

    #[test]
    fn the_vehicle_s_own_move_never_trips_the_ride_distance() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        board(&mut harness, OWNER, skiff);
        finish_climbing_in(&mut harness);
        let ctx = InvokeCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            scene,
            peer: PeerId(1),
        };

        let mut sail = rider_move(&harness, skiff, Vec3::new(AT.x + 40.0, 0.0, AT.z));
        check_ride_distance(&mut harness.world, &ctx, &mut sail);

        assert_eq!(seats(&harness, skiff), [(0, OWNER)]);
    }

    fn teleporting(harness: &mut Harness, player: Entity, pos: Vec3) {
        harness.world.entity_mut(player).remove::<Entering>();
        let dest = TransferDest::Pos { scene_id: BIG_WORLD, pos, rot: None };
        begin_transfer(&mut harness.world, player, dest, TransferReason::TransPoint).unwrap();
    }

    #[test]
    fn a_same_scene_teleport_ending_past_the_transfer_distance_gets_the_rider_off() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        board(&mut harness, OWNER, skiff);
        let player = harness.player(OWNER);

        teleporting(&mut harness, player, Vec3::new(AT.x + 4.0, 0.0, AT.z));
        exit_on_far_transfer(&mut harness.world, avatar);
        let near_kept = seats(&harness, skiff);
        harness.sent_kinds();
        teleporting(&mut harness, player, Vec3::new(AT.x, 6.0, AT.z));
        exit_on_far_transfer(&mut harness.world, avatar);

        assert_eq!(near_kept, [(0, OWNER)]);
        assert!(seats(&harness, skiff).is_empty());
        let off = harness.sent::<VehicleInteractRsp>();
        assert_eq!(off[0].1.interact_reason, VehicleInteractReason::ENTER_SCENE);
    }

    #[test]
    fn hiding_the_avatar_outside_a_same_scene_teleport_keeps_the_rider_seated() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        board(&mut harness, OWNER, skiff);

        exit_on_far_transfer(&mut harness.world, avatar);

        assert_eq!(seats(&harness, skiff), [(0, OWNER)]);
    }

    #[test]
    fn a_vehicle_that_leaves_unridden_goes_with_its_rider_and_no_other_does() {
        for leaves in [true, false] {
            let mut harness = Harness::new(&[]);
            let scene = harness.big_world();
            harness.enter(OWNER, scene, AT);
            let mount = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
            if leaves {
                harness.world.entity_mut(mount).insert(LeavesUnridden);
            }
            board(&mut harness, OWNER, mount);

            exit(&mut harness.world, mount, OWNER).unwrap();
            harness.settle();

            assert_eq!(stands(&harness, mount), !leaves);
        }
    }

    /// `OWNER` got off a mount that leaves unridden, and left it working.
    fn left_hovering() -> (Harness, Entity, Entity) {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let mount = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        harness.world.entity_mut(mount).insert(LeavesUnridden);
        board(&mut harness, OWNER, mount);

        let off = request(&harness, mount, VehicleInteractType::OUT, 0);
        assert!(!off.is_need_destroy);
        harness.notify(OWNER, off);
        harness.settle();

        (harness, scene, mount)
    }

    fn stands(harness: &Harness, vehicle: Entity) -> bool {
        harness.world.get::<InScene>(vehicle).is_some()
    }

    #[test]
    fn a_mount_left_working_stays_until_its_owner_loses_sight_of_it() {
        let (mut harness, _, mount) = left_hovering();
        assert!(stands(&harness, mount));
        assert!(seats(&harness, mount).is_empty());

        on_exited_view(&mut harness.world, GUEST, &[mount]);
        harness.settle();
        assert!(stands(&harness, mount), "a guest's sight decides nothing");

        on_exited_view(&mut harness.world, OWNER, &[mount]);
        harness.settle();
        assert!(!stands(&harness, mount));
    }

    #[test]
    fn a_mount_left_working_goes_with_the_next_one_and_with_its_owners_scene() {
        let (mut harness, scene, mount) = left_hovering();
        spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        harness.settle();
        assert!(!stands(&harness, mount));

        let (mut harness, _, mount) = left_hovering();
        left(&mut harness, OWNER);
        assert!(!stands(&harness, mount));
    }

    #[test]
    fn a_mount_boarded_again_goes_with_that_rider() {
        let (mut harness, _, mount) = left_hovering();

        board(&mut harness, OWNER, mount);
        exit(&mut harness.world, mount, OWNER).unwrap();
        harness.settle();

        assert!(!stands(&harness, mount));
    }

    #[test]
    fn a_rider_shown_again_keeps_the_place_it_is_taken_back_to() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        board(&mut harness, OWNER, skiff);
        let stood = Transform { pos: AT, rot: Vec3::new(0.0, 90.0, 0.0) };
        let mut held = harness.world.get_mut::<Vehicle>(skiff).unwrap();
        held.seats.get_mut(&DRIVER_SEAT).unwrap().returns_to = Some(stood);
        let mut at = harness.world.get_mut::<Transform>(skiff).unwrap();
        at.pos = Vec3::new(AT.x + 300.0, 80.0, AT.z);

        let mut info = SceneEntityInfo {
            entity: Some(scene_entity_info::Entity::Avatar(SceneAvatarInfo::default())),
            ..SceneEntityInfo::default()
        };
        avatar_vehicle_info(&harness.world, avatar, &mut info);
        let Some(scene_entity_info::Entity::Avatar(shown)) = info.entity else {
            panic!("the avatar is no avatar any more");
        };
        let shown = shown.cur_vehicle_info.unwrap();

        assert_eq!(shown.enter_pos, Some(to_vector(stood.pos)));
        assert_eq!(shown.enter_rot, Some(to_vector(stood.rot)));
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
        let avatar = harness.enter(GUEST, scene, AT);
        let owned = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        let guests = spawn(&mut harness, scene, GUEST, SKIFF).unwrap();
        let req = request(&harness, owned, VehicleInteractType::IN, 0);
        harness.notify(GUEST, req);
        assert_eq!(seats(&harness, owned), [(0, GUEST)]);

        log_out(&mut harness, GUEST, avatar);
        harness.settle();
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
        let to = Recipient::Scene { scene, except: None };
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

        let remove = VisionContext { kind: VisionType::REMOVE, param: 0 };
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
            gadget_id: SKIFF.0,
            enter_pos: Some(to_vector(AT)),
            vehicle_type: 2,
            enter_rot: Some(to_vector(Vec3::ZERO)),
            ..CurVehicleInfo::default()
        };

        assert_eq!(avatar.cur_vehicle_info, Some(expected));
    }

    #[test]
    fn a_riders_vehicle_info_carries_the_enter_pose_on_the_wire_even_at_zero() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        board(&mut harness, OWNER, skiff);
        let mut riding = SceneEntityInfo {
            entity: Some(scene_entity_info::Entity::Avatar(SceneAvatarInfo::default())),
            ..SceneEntityInfo::default()
        };

        avatar_vehicle_info(&harness.world, avatar, &mut riding);

        let Some(scene_entity_info::Entity::Avatar(avatar)) = riding.entity else {
            panic!("the hook dropped the avatar member");
        };

        let bytes = avatar.cur_vehicle_info.unwrap_or_default().encode_to_vec();
        let mut reader = Reader::new(&bytes);
        let mut fields = BTreeSet::new();
        while !reader.is_empty() {
            let tag = reader.read_tag().unwrap();
            reader.skip(tag).unwrap();
            fields.insert(tag >> 3);
        }

        assert_eq!(fields, BTreeSet::from([1, 3, 4, 5, 6]));
    }

    #[test]
    fn a_riders_avatar_off_the_scene_names_no_vehicle() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        board(&mut harness, OWNER, skiff);
        harness.world.entity_mut(avatar).insert(Visibility::Hidden);
        let bare = SceneEntityInfo {
            entity: Some(scene_entity_info::Entity::Avatar(SceneAvatarInfo::default())),
            ..SceneEntityInfo::default()
        };

        let mut seated = bare.clone();
        avatar_vehicle_info(&harness.world, avatar, &mut seated);

        assert_eq!(seated, bare);
    }

    #[test]
    fn a_rider_holds_the_vehicles_team_buff_only_while_seated() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        // player-core gives a player its clock, which team buffs time by.
        let now = harness.world.resource::<WallClock>().now();
        let player = harness.player(OWNER);
        harness
            .world
            .entity_mut(player)
            .insert(PausableClock::new(0, now));

        board(&mut harness, OWNER, skiff);
        assert_eq!(team_buffs(&harness, OWNER), [SKIFF_BUFF]);

        let off = request(&harness, skiff, VehicleInteractType::OUT, 0);
        harness.notify(OWNER, off);
        assert!(team_buffs(&harness, OWNER).is_empty());
    }

    #[test]
    fn a_cost_stamps_its_scene_time_and_a_gain_stops_at_the_limit() {
        let mut vehicle = Vehicle { cur_stamina: 100.0, ..Vehicle::default() };

        assert!(vehicle.change_stamina(-30.0, SKIFF_STAMINA, Some(5_000)));
        assert_eq!((vehicle.cur_stamina, vehicle.last_cost_ms), (70.0, 5_000));
        assert!(vehicle.change_stamina(-500.0, SKIFF_STAMINA, None));
        assert_eq!((vehicle.cur_stamina, vehicle.last_cost_ms), (0.0, 5_000));
        assert!(vehicle.change_stamina(500.0, SKIFF_STAMINA, Some(9_000)));
        assert_eq!((vehicle.cur_stamina, vehicle.last_cost_ms), (240.0, 5_000));
        assert!(!vehicle.change_stamina(10.0, SKIFF_STAMINA, Some(9_000)));
        assert!(!vehicle.change_stamina(0.0, SKIFF_STAMINA, Some(9_000)));
    }

    #[test]
    fn a_dashing_vehicle_pays_per_second_and_recovery_waits_after_the_last_cost() {
        let stamina = skiff_stamina();
        let mut vehicle = Vehicle {
            cur_stamina: 200.0,
            motion: MotionState::SKIFF_DASH,
            ..Vehicle::default()
        };

        assert!(vehicle.proc_stamina(&stamina, TICK, false, Some(10_000)));
        assert!(close_to(vehicle.cur_stamina, 200.0 - 2.04));
        assert_eq!(vehicle.last_cost_ms, 10_000);

        assert!(!vehicle.proc_stamina(&stamina, TICK, true, Some(11_500)));
        assert!(vehicle.proc_stamina(&stamina, TICK, true, Some(11_501)));
        assert!(close_to(vehicle.cur_stamina, 200.0 - 2.04 + 5.0));
        assert!(!vehicle.proc_stamina(&stamina, TICK, true, None));
    }

    #[test]
    fn only_turning_into_a_dash_starts_one() {
        let mut vehicle = Vehicle::default();

        assert!(!vehicle.set_motion(MotionState::SKIFF_NORMAL, 0));
        assert!(vehicle.set_motion(MotionState::SKIFF_DASH, 0));
        assert!(!vehicle.set_motion(MotionState::SKIFF_DASH, 0));
        assert!(!vehicle.set_motion(MotionState::NOTIFY, 0));
        assert!(!vehicle.set_motion(MotionState::FORCE_SET_POS, 0));
        assert_eq!(vehicle.motion, MotionState::SKIFF_DASH);
        assert!(!vehicle.set_motion(MotionState::SKIFF_NORMAL, 0));
        assert!(vehicle.set_motion(MotionState::SKIFF_DASH, 0));
    }

    #[test]
    fn a_kept_move_off_a_skiff_dash_credits_its_driver_with_its_whole_seconds() {
        let dash = MotionState::SKIFF_DASH;
        let normal = MotionState::SKIFF_NORMAL;
        let mut vehicle = Vehicle::default();
        vehicle.set_motion(dash, 1_000);
        vehicle.seats.insert(DRIVER_SEAT, rider(OWNER));

        assert_eq!(vehicle.dash_ended(normal, 16_999), Some((OWNER, 15)));
        assert_eq!(vehicle.dash_ended(normal, 1_000), Some((OWNER, 0)));
        assert_eq!(vehicle.dash_ended(normal, 999), None);
        assert_eq!(vehicle.dash_ended(MotionState::NOTIFY, 30_000), None);
        assert_eq!(vehicle.dash_ended(dash, 30_000), None);

        vehicle.seats.clear();
        assert_eq!(vehicle.dash_ended(normal, 30_000), None);

        vehicle.seats.insert(DRIVER_SEAT, rider(OWNER));
        vehicle.set_motion(normal, 20_000);
        let powered = MotionState::SKIFF_POWERED_DASH;
        assert_eq!(vehicle.dash_ended(powered, 30_000), None);
    }

    #[test]
    fn the_drivers_timer_drains_a_dashing_vehicle_and_tells_only_the_driver() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.add_guest();
        harness.enter(OWNER, scene, AT);
        harness.enter(GUEST, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        board(&mut harness, OWNER, skiff);
        harness.world.get_mut::<Vehicle>(skiff).unwrap().motion = MotionState::SKIFF_DASH;
        harness.sent_kinds();

        let guest = harness.player(GUEST);
        tick_driven(&mut harness.world, guest, TICK);
        assert!(stamina_told(&mut harness).is_empty());
        let owner = harness.player(OWNER);
        tick_driven(&mut harness.world, owner, TICK);

        let told = stamina_told(&mut harness);
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].0, Recipient::Player(OWNER));
        assert!(close_to(told[0].1, SKIFF_STAMINA - 2.04));
    }

    #[test]
    fn the_driver_moving_its_vehicle_into_a_dash_pays_the_sprint_cost_once() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        board(&mut harness, OWNER, skiff);
        harness.sent_kinds();
        let ctx = InvokeCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            scene,
            peer: PeerId(1),
        };

        for _ in 0..2 {
            let mut entry = vehicle_move(&harness, skiff, MotionState::SKIFF_DASH);
            on_vehicle_move(&mut harness.world, &ctx, &mut entry);
        }

        let to = Recipient::Player(OWNER);
        assert_eq!(stamina_told(&mut harness), [(to, SKIFF_STAMINA - 1.0)]);
    }

    #[test]
    fn a_driver_s_move_off_a_dash_raises_the_dash_for_the_driver() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        board(&mut harness, OWNER, skiff);
        let ctx = InvokeCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            scene,
            peer: PeerId(1),
        };

        let moves = [
            (MotionState::SKIFF_DASH, 2_000),
            (MotionState::SKIFF_DASH, 10_000),
            (MotionState::SKIFF_NORMAL, 25_500),
            (MotionState::SKIFF_NORMAL, 40_000),
        ];
        for (state, scene_time) in moves {
            let mut entry = vehicle_move(&harness, skiff, state);
            if let CombatData::EntityMove(info) = &mut entry.combat_data {
                info.scene_time = scene_time;
            }
            on_vehicle_move(&mut harness.world, &ctx, &mut entry);
        }

        harness.settle();

        let dashed = VehicleDashEnded {
            uid: OWNER,
            vehicle_type: VehicleType::Skiff,
            dash_s: 23,
        };

        assert_eq!(harness.events::<VehicleDashEnded>(), [dashed]);
    }

    #[test]
    fn a_player_vehicle_killed_by_a_monster_names_the_attacker_to_its_owner() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let skiff = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        harness.give_hp(skiff, SKIFF_HP);
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Monster,
            transform: Transform { pos: AT, rot: Vec3::ZERO },
            visibility: Visibility::Always,
            authority: AuthorityRule::Viewer,
            id: SpawnId::Allocate,
        };

        let monster = spawn_entities(&mut harness.world, vec![(None, spec)], MEET).unwrap()[0];

        kill(
            &mut harness.world,
            skiff,
            HpReason::SubMonster,
            Some(monster),
        );
        harness.settle();

        let killed = VehicleKilled {
            owner: OWNER,
            vehicle_type: VehicleType::Skiff,
            attacker: Some(EntityCategory::Monster),
        };

        assert_eq!(harness.events::<VehicleKilled>(), [killed]);
    }

    #[test]
    fn scene_locations_list_each_player_vehicle_with_its_riders() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.add_guest();
        harness.enter(OWNER, scene, AT);
        harness.enter(GUEST, scene, AT);
        let guests = spawn(&mut harness, scene, GUEST, SKIFF).unwrap();
        let owners = spawn(&mut harness, scene, OWNER, SKIFF).unwrap();
        harness.give_hp(owners, SKIFF_HP);
        board(&mut harness, OWNER, guests);

        let mut notify = ScenePlayerLocationNotify::default();
        vehicle_locations(&harness.world, scene, &mut notify);

        let listed: Vec<(u32, u32, Vec<u32>)> = notify
            .vehicle_loc_list
            .iter()
            .map(|loc| (loc.owner_uid, loc.entity_id, loc.uid_list.clone()))
            .collect();
        let id = |vehicle| harness.entity_id(vehicle).raw();
        let expected = [
            (OWNER.0, id(owners), vec![]),
            (GUEST.0, id(guests), vec![OWNER.0]),
        ];
        assert_eq!(listed, expected);
        let first = &notify.vehicle_loc_list[0];
        assert_eq!(first.gadget_id, SKIFF.0);
        assert_eq!(first.pos, Some(to_vector(AT)));
        assert_eq!((first.cur_hp, first.max_hp), (SKIFF_HP, SKIFF_HP));
    }
}
