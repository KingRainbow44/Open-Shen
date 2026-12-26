pub mod location;
pub mod route;

use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::combat_invoke_entry::CombatData;
use open_shen_proto::game::{
    CombatInvokeEntry, EntityForceSyncReq, EntityForceSyncRsp, EntityMoveInfo,
    ForceDragAvatarNotify, ForceDragBackTransferNotify, MotionInfo, MotionState, Retcode,
    VisionType,
};
use open_shen_resources::SpeedLimits;
use open_shen_types::{EntityCategory, EntityId, Uid, Vec3};
use tracing::{debug, trace, warn};

use crate::aoi::{SightMode, Visibility, move_room, set_visibility};
use crate::authority::AuthorityLocked;
use crate::config::{SpeedCheckConfig, WorldSceneConfig};
use crate::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer, is_entering};
use crate::entity::{EntityKind, Motion, Transform, VisionContext};
use crate::events::{AvatarOutOfBounds, MonsterOutOfBounds, SpeedKick};
use crate::ids::{InScene, entity_by_id};
use crate::info::InfoHooks;
use crate::invoke::{InvokeCtx, InvokeVerdict, controls};
use crate::movement::location::{LastValidTimer, PlayerLocation, check_quest_ranges};
use crate::peer::Peer;
use crate::scene::{SceneLayout, SceneLayouts, SceneRoot};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveRejection {
    NotFound,
    NotController,
    NotFinite,
    OutOfBounds,
    TooFast,
}

pub(crate) fn check_move(layout: Option<&SceneLayout>, pos: Vec3) -> Result<(), MoveRejection> {
    if !(pos.x.is_finite() && pos.y.is_finite() && pos.z.is_finite()) {
        return Err(MoveRejection::NotFinite);
    }
    match layout {
        Some(layout) if !layout.contains(pos) => Err(MoveRejection::OutOfBounds),
        _ => Ok(()),
    }
}

/// Finite, and inside the scene's bounds when it has any.
pub fn valid_pos(world: &World, scene: Entity, pos: Vec3) -> bool {
    check_move(scene_layout(world, scene).as_ref(), pos).is_ok()
}

/// Every axis finite and within -1 to 361 degrees.
pub fn valid_rot(rot: Vec3) -> bool {
    [rot.x, rot.y, rot.z]
        .iter()
        .all(|axis| (-1.0..=361.0).contains(axis))
}

/// The move type a motion state is checked against.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum MoveType {
    #[default]
    Normal = 0,
    Dash = 1,
    Swim = 2,
    Fly = 3,
    PoweredFly = 4,
    SkiffDash = 5,
    SkiffPoweredDash = 6,
}

impl MoveType {
    /// A type past the five-entry table uses entry 0.
    pub fn limit(self, limits: &SpeedLimits) -> f32 {
        let slot = self as usize;
        limits.limits.get(slot).copied().unwrap_or(limits.limits[0])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedStep {
    Check(MoveType),
    Reset,
}

/// Forced positions reset the samples instead of being checked.
pub fn speed_step(state: MotionState) -> SpeedStep {
    let move_type = match state {
        MotionState::FORCE_SET_POS
        | MotionState::QUEST_FORCE_DRAG
        | MotionState::VEHICLE_QUEST_FORCE_DRAG => return SpeedStep::Reset,
        MotionState::DASH | MotionState::DANGER_DASH => MoveType::Dash,
        MotionState::SWIM_MOVE
        | MotionState::SWIM_IDLE
        | MotionState::SWIM_DASH
        | MotionState::SWIM_JUMP => MoveType::Swim,
        _ if is_gliding(state) => MoveType::Fly,
        MotionState::POWERED_FLY => MoveType::PoweredFly,
        MotionState::SKIFF_DASH => MoveType::SkiffDash,
        MotionState::SKIFF_POWERED_DASH => MoveType::SkiffPoweredDash,
        _ => MoveType::Normal,
    };
    SpeedStep::Check(move_type)
}

/// The speed limits from the pack's `CONST_VALUE_MOVE_SPEED_CHECK_PARAM`.
///
/// Without it no speed is checked.
#[derive(Resource, Clone, Copy, Debug)]
pub struct MoveSpeedLimits(pub SpeedLimits);

/// One clock's speed-check window.
///
/// `last_ms` 0 is unseeded.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub last_ms: u64,
    pub last_pos: Vec3,
    pub fastest: MoveType,
}

/// On the player entity, runtime only: one sample per clock.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct SpeedSamples {
    pub wall: Sample,
    pub scene: Sample,
    /// A move in another scene starts fresh samples.
    pub taken_in: Option<Entity>,
}

/// The speed check divides by at least a second, whatever the check window.
const MIN_ELAPSED_MS: u64 = 1000;

/// Pure: the planar speed in metres per second when it is over the fastest type's limit.
pub(crate) fn over_limit(
    limits: &SpeedLimits,
    sample: &Sample,
    now_ms: u64,
    pos: Vec3,
) -> Option<f32> {
    let elapsed_ms = now_ms.saturating_sub(sample.last_ms).max(MIN_ELAPSED_MS);
    let speed = pos.xz().distance(sample.last_pos.xz()) * 1000.0 / elapsed_ms as f32;

    (speed > sample.fastest.limit(limits)).then_some(speed)
}

impl Sample {
    /// Checks one clock: seeds, checks, then rolls the window over.
    fn observe(
        &mut self,
        limits: &SpeedLimits,
        move_type: MoveType,
        now_ms: u64,
        pos: Vec3,
    ) -> Option<f32> {
        if move_type.limit(limits) > self.fastest.limit(limits) {
            self.fastest = move_type;
        }

        if self.last_ms == 0 {
            self.last_ms = now_ms;
            self.last_pos = pos;
            return None;
        }

        over_limit(limits, self, now_ms, pos)
    }

    /// After a check: past the window the next one measures from `kept`.
    fn roll(&mut self, limits: &SpeedLimits, move_type: MoveType, now_ms: u64, kept: Vec3) {
        if self.last_ms + u64::from(limits.min_window_ms) < now_ms {
            self.last_ms = now_ms;
            self.last_pos = kept;
            self.fastest = move_type;
        }
    }
}

/// Every scene entry and transfer calls this: location, last valid and samples restart.
pub fn place_player(world: &mut World, player: Entity, scene: Entity, pos: Vec3, rot: Vec3) {
    let location = PlayerLocation {
        pos,
        rot,
        last_valid_pos: pos,
        last_valid_rot: rot,
        last_valid_scene: Some(scene),
    };
    let mut player = world.entity_mut(player);
    player.insert((location, LastValidTimer::default()));
    player.remove::<SpeedSamples>();
}

/// Records the last valid position.
///
/// False outside the scene layout or for a bad rotation.
pub fn set_last_valid(
    world: &mut World,
    player: Entity,
    scene: Entity,
    pos: Vec3,
    rot: Vec3,
) -> bool {
    let inside = scene_layout(world, scene).is_some_and(|layout| layout.contains(pos));
    if !inside || !valid_rot(rot) {
        return false;
    }

    let Some(mut location) = world.get_mut::<PlayerLocation>(player) else {
        return false;
    };

    location.last_valid_pos = pos;
    location.last_valid_rot = rot;
    location.last_valid_scene = Some(scene);

    true
}

/// Out of here the client drops the floor under a parked vehicle, and it falls.
const PARKED_REACH_M: f32 = 60.0;
const SAME_PLACE_M: f32 = 1.0;

/// Only a driver, an operator or a holder nearby moves the entity.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Parkable;

/// Its holder's client moved it from afar, so it may show it elsewhere.
#[derive(Component, Clone, Copy, Debug)]
struct MovedUnseen;

const MEET: VisionContext = VisionContext { kind: VisionType::MEET, param: 0 };
const MISS: VisionContext = VisionContext { kind: VisionType::MISS, param: 0 };

pub(crate) fn on_entity_move(
    world: &mut World,
    ctx: &InvokeCtx,
    entry: &mut CombatInvokeEntry,
) -> InvokeVerdict {
    let CombatData::EntityMove(info) = &entry.combat_data else {
        return InvokeVerdict::Drop;
    };

    let Some(motion) = info.motion_info.clone() else {
        return InvokeVerdict::Drop;
    };

    let rot = motion.rot.as_ref().map(from_vector).unwrap_or_default();
    if !valid_rot(rot) {
        return InvokeVerdict::Drop;
    }

    let Ok(entity) = find_controlled(world, ctx, info.entity_id) else {
        return InvokeVerdict::Drop;
    };

    let current = is_current_avatar(world, ctx.player, entity);
    if current && is_dead(world, entity) {
        return InvokeVerdict::Drop;
    }

    // The 7.2 landing carries no position, so this goes before reading one.
    if moves_nothing(motion.state) {
        hold_still(world, ctx, entity, info, motion.state);
        return InvokeVerdict::Withhold;
    }

    let Some(pos) = motion.pos.as_ref().map(from_vector) else {
        return InvokeVerdict::Drop;
    };

    let pos = landing_pos(world, entity, motion.state, pos);
    if check_move(scene_layout(world, ctx.scene).as_ref(), pos).is_err() {
        // An out-of-bounds avatar kills the team; `controls` passes only one's own avatar.
        if world.get::<Avatar>(entity).is_some() && !is_entering(world, ctx.player) {
            emit(world, AvatarOutOfBounds { uid: ctx.uid });
        }
        report_monster_out_of_bounds(world, entity);
        return InvokeVerdict::Drop;
    }

    if current && check_and_drag(world, ctx, entity, &motion, pos, info.scene_time).is_err() {
        return InvokeVerdict::Drop;
    }

    if world.get::<Parkable>(entity).is_some() && stays_parked(world, ctx.player, entity, pos) {
        return InvokeVerdict::Drop;
    }

    apply_move(world, entity, info, &motion, pos, rot);
    if current {
        follow_current_avatar(world, ctx, motion.state, pos, rot);
    }

    match motion.state {
        // Applied, not forwarded.
        MotionState::NOTIFY => InvokeVerdict::Withhold,
        _ => InvokeVerdict::Forward { about: Some(entity) },
    }
}

/// Whether the entity keeps its place against its holder's move to `to`.
fn stays_parked(world: &mut World, player: Entity, entity: Entity, to: Vec3) -> bool {
    if world.get::<AuthorityLocked>(entity).is_some() {
        return false;
    }

    let avatar = crate::team::current_avatar(world, player);
    let place = |entity| world.get::<Transform>(entity).map(|at| at.pos);
    let (Some(avatar), Some(parked)) = (avatar.and_then(place), place(entity)) else {
        return false;
    };

    if avatar.xz().distance(parked.xz()) > PARKED_REACH_M {
        world.entity_mut(entity).insert(MovedUnseen);
        return true;
    }

    let moved_unseen = world.entity_mut(entity).take::<MovedUnseen>().is_some();
    if !moved_unseen || parked.distance(to) < SAME_PLACE_M {
        return false;
    }

    show_again(world, entity);

    true
}

/// Takes the entity from its viewers and shows it where we hold it.
fn show_again(world: &mut World, entity: Entity) {
    let Some(visibility) = world.get::<Visibility>(entity).copied() else {
        return;
    };

    set_visibility(world, entity, Visibility::Hidden, MISS);
    set_visibility(world, entity, visibility, MEET);
}

fn is_dead(world: &World, avatar: Entity) -> bool {
    let hooks = &world.resource::<InfoHooks>().dead;
    hooks.iter().any(|dead| dead(world, avatar))
}

/// Where a landing is recorded.
///
/// Negative x and z count as zero too.
pub fn landing_pos(world: &World, entity: Entity, state: MotionState, pos: Vec3) -> Vec3 {
    let landing = matches!(
        state,
        MotionState::FALL_ON_GROUND | MotionState::VEHICLE_FALL_ON_GROUND
    );
    let at_zero = pos.x < f32::EPSILON && pos.z < f32::EPSILON;
    if !landing || !at_zero || world.get::<Avatar>(entity).is_none() {
        return pos;
    }

    let Some(transform) = world.get::<Transform>(entity) else {
        return pos;
    };

    Vec3::new(transform.pos.x, pos.y, transform.pos.z)
}

/// These states store no position, check no speed or bounds and forward none.
fn moves_nothing(state: MotionState) -> bool {
    matches!(
        state,
        MotionState::FIGHT | MotionState::NONE | MotionState::LAND_SPEED
    )
}

/// Keeps only a fight, and clears the avatar's timer.
fn hold_still(
    world: &mut World,
    ctx: &InvokeCtx,
    entity: Entity,
    info: &EntityMoveInfo,
    state: MotionState,
) {
    if state == MotionState::FIGHT {
        let mut motion = world.get::<Motion>(entity).copied().unwrap_or_default();
        motion.state = state;
        motion.last_scene_time_ms = info.scene_time;
        motion.last_reliable_seq = info.reliable_seq;
        world.entity_mut(entity).insert(motion);
    }

    if is_current_avatar(world, ctx.player, entity) {
        world
            .entity_mut(ctx.player)
            .insert(LastValidTimer::default());
    }
}

fn apply_move(
    world: &mut World,
    entity: Entity,
    info: &EntityMoveInfo,
    motion: &MotionInfo,
    pos: Vec3,
    rot: Vec3,
) {
    world.entity_mut(entity).insert((
        Transform { pos, rot },
        Motion {
            state: motion.state,
            speed: motion.speed.as_ref().map(from_vector).unwrap_or_default(),
            last_scene_time_ms: info.scene_time,
            last_reliable_seq: info.reliable_seq,
        },
    ));
}

/// A rider's current avatar takes its vehicle's applied move.
pub fn carry_rider(world: &mut World, scene: Entity, rider: Uid, info: &EntityMoveInfo) {
    let Some(motion) = info.motion_info.as_ref() else {
        return;
    };

    let Some(player) = world.resource::<PlayerIndex>().get(rider) else {
        return;
    };

    let Some(Peer(peer)) = world.get::<Peer>(player).copied() else {
        return;
    };

    let Some(avatar) = crate::team::current_avatar(world, player) else {
        return;
    };

    if world.get::<InScene>(avatar).map(|in_scene| in_scene.scene) != Some(scene) {
        return;
    }

    let ctx = InvokeCtx { uid: rider, player, scene, peer };
    if moves_nothing(motion.state) {
        hold_still(world, &ctx, avatar, info, motion.state);
        return;
    }

    let Some(pos) = motion.pos.as_ref().map(from_vector) else {
        return;
    };

    let pos = landing_pos(world, avatar, motion.state, pos);
    let rot = motion.rot.as_ref().map(from_vector).unwrap_or_default();
    if check_and_drag(world, &ctx, avatar, motion, pos, info.scene_time).is_err() {
        return;
    }

    apply_move(world, avatar, info, motion, pos, rot);
    follow_current_avatar(world, &ctx, motion.state, pos, rot);
}

/// Forwarded from the authority, but only a monster moves, and only inside the bounds.
pub(crate) fn on_force_set_pos(
    world: &mut World,
    ctx: &InvokeCtx,
    entry: &mut CombatInvokeEntry,
) -> InvokeVerdict {
    let CombatData::ForceSetPosInfo(info) = &entry.combat_data else {
        return InvokeVerdict::Drop;
    };

    let Ok(entity) = find_controlled(world, ctx, info.entity_id) else {
        return InvokeVerdict::Drop;
    };

    let target = info.target_pos.as_ref().map(from_vector);
    if is_monster(world, entity)
        && let Some(pos) = target
    {
        if check_move(scene_layout(world, ctx.scene).as_ref(), pos).is_ok() {
            let mut transform = world.get::<Transform>(entity).copied().unwrap_or_default();
            transform.pos = pos;
            world.entity_mut(entity).insert(transform);
        } else {
            report_monster_out_of_bounds(world, entity);
        }
    }

    InvokeVerdict::Forward { about: Some(entity) }
}

fn is_monster(world: &World, entity: Entity) -> bool {
    world
        .get::<EntityKind>(entity)
        .is_some_and(|kind| kind.0 == EntityCategory::Monster)
}

/// Reports the monster out of bounds.
///
/// World-combat decides whether it dies.
fn report_monster_out_of_bounds(world: &mut World, entity: Entity) {
    if is_monster(world, entity) {
        emit(world, MonsterOutOfBounds { monster: entity });
    }
}

/// `SYNC_TRANSFORM`: entity move's checks, minus the void-out report and the motion state.
pub(crate) fn on_sync_transform(
    world: &mut World,
    ctx: &InvokeCtx,
    entry: &mut CombatInvokeEntry,
) -> InvokeVerdict {
    let CombatData::SyncTransform(info) = &entry.combat_data else {
        return InvokeVerdict::Drop;
    };

    let rot = info.entity_rot.as_ref().map(from_vector);
    let pos = info
        .entity_pos
        .as_ref()
        .map(from_vector)
        .unwrap_or_default();
    let Ok(entity) = find_controlled(world, ctx, info.entity_id) else {
        return InvokeVerdict::Drop;
    };

    // A bad rotation is still forwarded, it just keeps the old transform.
    if rot.is_some_and(|rot| !valid_rot(rot)) {
        return InvokeVerdict::Forward { about: Some(entity) };
    }

    if check_move(scene_layout(world, ctx.scene).as_ref(), pos).is_err() {
        return InvokeVerdict::Drop;
    }

    let mut transform = world.get::<Transform>(entity).copied().unwrap_or_default();
    transform.pos = pos;
    transform.rot = rot.unwrap_or(transform.rot);
    world.entity_mut(entity).insert(transform);
    if is_current_avatar(world, ctx.player, entity)
        && let Some(mut location) = world.get_mut::<PlayerLocation>(ctx.player)
    {
        location.pos = transform.pos;
        location.rot = transform.rot;
    }

    InvokeVerdict::Forward { about: Some(entity) }
}

/// Applies the entity's motion, then its room in a room scene.
pub(crate) fn on_entity_force_sync(
    world: &mut World,
    ctx: &HandlerCtx,
    req: EntityForceSyncReq,
) -> EntityForceSyncRsp {
    match force_sync(world, ctx, &req) {
        Ok(motion) => EntityForceSyncRsp {
            fail_motion: Some(motion),
            retcode: Retcode::SUCC.0,
            entity_id: req.entity_id,
            scene_time: req.scene_time,
            ..EntityForceSyncRsp::default()
        },
        Err(why) => {
            debug!("{} force sync of {:#x}: {why}", ctx.uid, req.entity_id);
            EntityForceSyncRsp {
                retcode: Retcode::FAIL.0,
                ..EntityForceSyncRsp::default()
            }
        }
    }
}

fn force_sync(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &EntityForceSyncReq,
) -> Result<MotionInfo, &'static str> {
    let presence = world
        .get::<ScenePresence>(ctx.player)
        .copied()
        .ok_or("not in a scene")?;
    let entity = force_sync_target(world, ctx, presence.scene, req.entity_id)?;
    let room_scene = presence.kind.sight() == SightMode::Room;
    if room_scene && req.room_id == 0 {
        return Err("room 0 in a room scene");
    }

    let motion = req.motion_info.clone().unwrap_or_default();
    let pos = motion.pos.as_ref().map(from_vector).unwrap_or_default();
    let rot = motion.rot.as_ref().map(from_vector).unwrap_or_default();
    if !valid_rot(rot) {
        return Err("invalid rotation");
    }

    let avatar = world.get::<Avatar>(entity).is_some();
    if check_move(scene_layout(world, presence.scene).as_ref(), pos).is_err() {
        // A non-finite position is invalid too, so the bounds check kills.
        if avatar {
            emit(world, AvatarOutOfBounds { uid: ctx.uid });
        }
        report_monster_out_of_bounds(world, entity);
        return Err("not finite or out of the scene's bounds");
    }

    let speed = motion.speed.as_ref().map(from_vector).unwrap_or_default();
    let reliable_seq = world
        .get::<Motion>(entity)
        .map_or(0, |held| held.last_reliable_seq);

    world.entity_mut(entity).insert((
        Transform { pos, rot },
        Motion {
            state: motion.state,
            speed,
            last_scene_time_ms: req.scene_time,
            last_reliable_seq: reliable_seq,
        },
    ));

    if avatar && let Some(mut location) = world.get_mut::<PlayerLocation>(ctx.player) {
        location.pos = pos;
        location.rot = rot;
    }

    if room_scene {
        move_room(world, entity, req.room_id);
    }

    Ok(MotionInfo {
        pos: Some(to_vector(pos)),
        rot: Some(to_vector(rot)),
        speed: Some(to_vector(speed)),
        state: motion.state,
        ..MotionInfo::default()
    })
}

/// The current avatar or a movable non-avatar.
///
/// `strict_force_sync` adds the control check.
fn force_sync_target(
    world: &World,
    ctx: &HandlerCtx,
    scene: Entity,
    raw_id: u32,
) -> Result<Entity, &'static str> {
    let current = crate::team::current_avatar(world, ctx.player).ok_or("no current avatar")?;
    let entity = entity_by_id(world, scene, EntityId::from_raw(raw_id)).ok_or("no such entity")?;
    if entity == current {
        return Ok(entity);
    }

    if world.get::<Avatar>(entity).is_some() {
        return Err("an avatar other than the current one");
    }

    let hooks = &world.resource::<InfoHooks>().movable;
    if !hooks.iter().all(|movable| movable(world, entity)) {
        return Err("an entity that never moves");
    }

    if world.resource::<WorldSceneConfig>().strict_force_sync
        && !sender_controls(world, ctx, scene, entity)
    {
        return Err("an entity the sender does not control");
    }

    Ok(entity)
}

fn sender_controls(world: &World, ctx: &HandlerCtx, scene: Entity, entity: Entity) -> bool {
    let Some(Peer(peer)) = world.get::<Peer>(ctx.player).copied() else {
        return false;
    };
    let invoke = InvokeCtx { uid: ctx.uid, player: ctx.player, scene, peer };

    controls(world, &invoke, entity)
}

/// The entity is in the sender's scene and the sender drives it.
fn find_controlled(world: &World, ctx: &InvokeCtx, raw_id: u32) -> Result<Entity, MoveRejection> {
    let Some(entity) = entity_by_id(world, ctx.scene, EntityId::from_raw(raw_id)) else {
        trace!("move for unknown entity {raw_id:#x} from {}", ctx.uid);
        return Err(MoveRejection::NotFound);
    };

    if !controls(world, ctx, entity) {
        static FOREIGN: AtomicU32 = AtomicU32::new(0);
        let count = FOREIGN.fetch_add(1, Ordering::Relaxed) + 1;
        if count == 1 || count.is_power_of_two() {
            debug!(
                "{} moved {entity} it does not control ({count} so far)",
                ctx.uid
            );
        }

        return Err(MoveRejection::NotController);
    }

    Ok(entity)
}

fn scene_layout(world: &World, scene: Entity) -> Option<SceneLayout> {
    let scene_id = world.get::<SceneRoot>(scene)?.id;
    world.resource::<SceneLayouts>().0.get(&scene_id).copied()
}

fn is_current_avatar(world: &World, player: Entity, entity: Entity) -> bool {
    world
        .get::<ActiveTeam>(player)
        .is_some_and(|team| team.current == entity)
}

/// Drag-back state, on the player: wall ms of the last checked move.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct SpeedDrag {
    pub pending: bool,
    pub last_move_ms: u64,
    /// The server position of the last refused move.
    pub back_pos: Option<Vec3>,
}

/// Drags to the server position, then sends a bare first-valid notify.
fn check_and_drag(
    world: &mut World,
    ctx: &InvokeCtx,
    avatar: Entity,
    motion: &MotionInfo,
    pos: Vec3,
    scene_time: u32,
) -> Result<(), MoveRejection> {
    let checked = check_speed(world, ctx, avatar, motion.state, scene_time, pos);
    let now_ms = world.resource::<WallClock>().now().0;
    let mut drag = world
        .get::<SpeedDrag>(ctx.player)
        .copied()
        .unwrap_or_default();
    let notify = match checked {
        Err(_) => {
            drag.pending = true;
            drag.back_pos = world
                .get::<Transform>(avatar)
                .map(|transform| transform.pos);
            Some(speed_drag_notify(
                world, avatar, motion, scene_time, drag, now_ms,
            ))
        }
        Ok(()) if drag.pending => {
            drag.pending = false;
            Some(ForceDragAvatarNotify {
                is_first_valid: true,
                ..ForceDragAvatarNotify::default()
            })
        }
        Ok(()) => None,
    };

    drag.last_move_ms = now_ms;
    world.entity_mut(ctx.player).insert(drag);
    if let Some(notify) = notify {
        send(world, Recipient::Player(ctx.uid), notify);
    }

    checked
}

/// The server position with the client's rotation, speed and state.
fn speed_drag_notify(
    world: &World,
    avatar: Entity,
    motion: &MotionInfo,
    scene_time: u32,
    drag: SpeedDrag,
    now_ms: u64,
) -> ForceDragAvatarNotify {
    let server_pos = world
        .get::<Transform>(avatar)
        .copied()
        .unwrap_or_default()
        .pos;
    let delta_time_ms = if drag.last_move_ms == 0 {
        0
    } else {
        now_ms.saturating_sub(drag.last_move_ms)
    };

    ForceDragAvatarNotify {
        entity_id: world
            .get::<InScene>(avatar)
            .map_or(0, |in_scene| in_scene.id.raw()),
        motion_info: Some(MotionInfo { pos: Some(to_vector(server_pos)), ..motion.clone() }),
        scene_time,
        last_move_time_ms: drag.last_move_ms,
        delta_time_ms,
        is_first_valid: false,
        ..ForceDragAvatarNotify::default()
    }
}

/// The 7.2 client asks once its drags add up.
pub(crate) fn on_force_drag_back_transfer(
    world: &mut World,
    ctx: &HandlerCtx,
    _notify: ForceDragBackTransferNotify,
) {
    let Some(presence) = world.get::<ScenePresence>(ctx.player).copied() else {
        return;
    };

    if !world.resource::<WorldSceneConfig>().speed_check.enforce {
        debug!(
            "{} asked to be dragged back, speed check not enforced",
            ctx.uid
        );
        return;
    }

    let Some(pos) = world
        .get::<SpeedDrag>(ctx.player)
        .and_then(|drag| drag.back_pos)
    else {
        debug!("{} asked to be dragged back before any drag", ctx.uid);
        return;
    };

    let rot = world
        .get::<ActiveTeam>(ctx.player)
        .and_then(|team| world.get::<Transform>(team.current))
        .map(|transform| transform.rot);
    let dest = TransferDest::Pos { scene_id: presence.scene_id, pos, rot };
    if let Err(retcode) = begin_transfer(world, ctx.player, dest, TransferReason::ForceDragBack) {
        debug!("{} drag back refused: {retcode:?}", ctx.uid);
    }
}

/// How far a client's scene time may run ahead of the scene clock before it is ignored.
const SCENE_TIME_SLACK_MS: u64 = 5000;

/// The player's `SpeedKick` is out.
///
/// The kick lands after more moves may arrive.
#[derive(Component, Clone, Copy, Debug)]
struct SpeedKicked;

/// Checks the move speed.
///
/// Always logged, enforced by config.
fn check_speed(
    world: &mut World,
    ctx: &InvokeCtx,
    avatar: Entity,
    state: MotionState,
    scene_time: u32,
    pos: Vec3,
) -> Result<(), MoveRejection> {
    let Some(MoveSpeedLimits(limits)) = world.get_resource::<MoveSpeedLimits>().copied() else {
        return Ok(());
    };

    // Step 1: Load the limits and this scene's samples.
    let config = world.resource::<WorldSceneConfig>().speed_check;
    let now_ms = world.resource::<WallClock>().now().0;
    let kept = world
        .get::<Transform>(avatar)
        .map_or(pos, |transform| transform.pos);
    let mut samples = scene_samples(world, ctx);

    let move_type = match speed_step(state) {
        SpeedStep::Reset => {
            world.entity_mut(ctx.player).remove::<SpeedSamples>();
            return Ok(());
        }
        SpeedStep::Check(move_type) => move_type,
    };

    // Step 2: Observe the wall clock and the client's scene clock.
    let scene_ms = u64::from(scene_time);
    advance_clocks(world);
    let scene_now = world
        .get::<PausableClock>(ctx.scene)
        .map_or(0, PausableClock::now_ms);

    let mut over = samples.wall.observe(&limits, move_type, now_ms, pos);
    // Zero is unset; older is a reordered packet; far ahead of ours is forged.
    let scene_fresh = scene_ms != 0
        && scene_ms >= samples.scene.last_ms
        && scene_ms <= scene_now + SCENE_TIME_SLACK_MS;
    if scene_fresh {
        // Every move is held to the normal limit.
        over = over.or(samples
            .scene
            .observe(&limits, MoveType::Normal, scene_ms, pos));
    }

    // Step 3: Roll the windows over, from the kept position when the move is rejected.
    let limit = samples.wall.fastest.limit(&limits);
    let rejected = over.is_some() && config.enforce;
    let next = if rejected { kept } else { pos };
    samples.wall.roll(&limits, move_type, now_ms, next);
    if scene_fresh {
        samples
            .scene
            .roll(&limits, MoveType::Normal, scene_ms, next);
    }

    world.entity_mut(ctx.player).insert(samples);
    let Some(speed) = over else {
        return Ok(());
    };

    // Step 4: Log, kick and reject an overspeed.
    punish_overspeed(world, ctx, speed, (limit, move_type, state), config);

    if rejected {
        return Err(MoveRejection::TooFast);
    }

    Ok(())
}

/// The player's samples from this scene, or fresh ones.
fn scene_samples(world: &World, ctx: &InvokeCtx) -> SpeedSamples {
    world
        .get::<SpeedSamples>(ctx.player)
        .copied()
        .filter(|samples| samples.taken_in == Some(ctx.scene))
        .unwrap_or(SpeedSamples {
            taken_in: Some(ctx.scene),
            ..SpeedSamples::default()
        })
}

/// Logs an overspeed with a thinning rate and kicks the player once when configured.
fn punish_overspeed(
    world: &mut World,
    ctx: &InvokeCtx,
    speed: f32,
    (limit, move_type, state): (f32, MoveType, MotionState),
    config: SpeedCheckConfig,
) {
    static OVER: AtomicU32 = AtomicU32::new(0);
    let count = OVER.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!(
            "uid {} at {speed:.1} m/s, limit {limit:.1} ({move_type:?}, {state:?}, {count} so far)",
            ctx.uid
        );
    }

    if config.kick && world.get::<SpeedKicked>(ctx.player).is_none() {
        world.entity_mut(ctx.player).insert(SpeedKicked);
        emit(world, SpeedKick { uid: ctx.uid });
    }
}

/// Half a second in a ground state makes the last valid position.
fn follow_current_avatar(
    world: &mut World,
    ctx: &InvokeCtx,
    state: MotionState,
    pos: Vec3,
    rot: Vec3,
) {
    let now_ms = world.resource::<WallClock>().now().0;
    let mut player = world.entity_mut(ctx.player);
    let mut timer = player.get::<LastValidTimer>().copied().unwrap_or_default();
    let mut location = player.get::<PlayerLocation>().copied().unwrap_or_default();
    location.pos = pos;
    location.rot = rot;
    if !is_ground_state(state) {
        timer.0 = 0;
    } else if timer.0 == 0 {
        timer.0 = now_ms + LAST_VALID_DELAY_MS;
    } else if now_ms > timer.0 + LAST_VALID_DELAY_MS {
        location.last_valid_pos = pos;
        location.last_valid_rot = rot;
        location.last_valid_scene = Some(ctx.scene);
        timer.0 = now_ms;
    }

    player.insert((location, timer));
    let scene_id = world.get::<SceneRoot>(ctx.scene).map(|root| root.id);
    if let Some(scene_id) = scene_id {
        check_quest_ranges(world, ctx.player, scene_id, pos);
    }
}

const LAST_VALID_DELAY_MS: u64 = 500;

fn is_ground_state(state: MotionState) -> bool {
    matches!(
        state,
        MotionState::STANDBY
            | MotionState::STANDBY_MOVE
            | MotionState::WALK
            | MotionState::RUN
            | MotionState::DASH
            | MotionState::SKIFF_NORMAL
            | MotionState::SKIFF_DASH
            | MotionState::VEHICLE_STANDBY
            | MotionState::VEHICLE_RUN
            | MotionState::VEHICLE_DASH
            | MotionState::VEHICLE_DANGER_STANDBY
            | MotionState::VEHICLE_DANGER_RUN
            | MotionState::VEHICLE_DANGER_DASH
    )
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        CombatInvocationsNotify, CombatTypeArgument, EnterType, EvtCombatForceSetPosInfo,
        EvtSyncTransform, ForwardType, SceneEntityAppearNotify, SceneEntityDisappearNotify,
    };
    use open_shen_types::{QuestId, SceneId, UnixMillis, Vec2};

    use super::*;
    use crate::aoi::viewers_of;
    use crate::enter::Entering;
    use crate::events::{LeftQuestSceneRange, MonsterOutOfBounds, ReachedQuestPlace};
    use crate::invoke::CombatInvokeRoutes;
    use crate::kind::SceneKind;
    use crate::movement::location::{QuestSceneRange, RangeEdge, register_quest_scene_range};
    use crate::testing::{self, Harness};

    fn limits() -> SpeedLimits {
        SpeedLimits {
            min_window_ms: 1000,
            limits: [10.0, 20.0, 30.0, 40.0, 50.0],
        }
    }

    fn advance(harness: &mut Harness, ms: u64) {
        let now = harness.world.resource::<WallClock>().now().0;
        harness
            .world
            .resource_mut::<WallClock>()
            .set(UnixMillis(now + ms));
    }

    fn with_bounds(harness: &mut Harness) {
        let layout = SceneLayout {
            begin: Vec2::new(-1000.0, -1000.0),
            size: Vec2::new(2000.0, 2000.0),
            born_pos: Vec3::ZERO,
            born_rot: Vec3::ZERO,
            die_y: -100.0,
        };
        let layouts = std::collections::HashMap::from([(SceneId(3), layout)]);
        harness
            .world
            .insert_resource(SceneLayouts(std::sync::Arc::new(layouts)));
    }

    #[test]
    fn check_move_rejects_nan_and_out_of_bounds_positions() {
        let layout = SceneLayout {
            begin: Vec2::new(0.0, 0.0),
            size: Vec2::new(10.0, 10.0),
            born_pos: Vec3::ZERO,
            born_rot: Vec3::ZERO,
            die_y: 0.0,
        };

        let inside = Vec3::new(5.0, 3.0, 5.0);
        assert_eq!(check_move(Some(&layout), inside), Ok(()));
        assert_eq!(
            check_move(Some(&layout), Vec3::new(f32::NAN, 0.0, 5.0)),
            Err(MoveRejection::NotFinite)
        );
        assert_eq!(
            check_move(None, Vec3::new(1.0, f32::INFINITY, 1.0)),
            Err(MoveRejection::NotFinite)
        );
        assert_eq!(
            check_move(Some(&layout), Vec3::new(11.0, 0.0, 5.0)),
            Err(MoveRejection::OutOfBounds)
        );
        assert_eq!(check_move(None, Vec3::new(99999.0, 0.0, 0.0)), Ok(()));
    }

    #[test]
    fn a_move_for_an_entity_the_sender_does_not_control_is_dropped() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let owner_avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);

        harness.walk(
            Uid(20),
            owner_avatar,
            Vec3::new(5.0, 0.0, 0.0),
            MotionState::WALK,
        );
        harness.walk(
            Uid(20),
            monster,
            Vec3::new(5.0, 0.0, 0.0),
            MotionState::WALK,
        );
        assert_eq!(
            harness.world.get::<Transform>(owner_avatar).unwrap().pos,
            Vec3::ZERO
        );
        assert_eq!(
            harness.world.get::<Transform>(monster).unwrap().pos,
            Vec3::ZERO
        );
        assert!(harness.sent::<CombatInvocationsNotify>().is_empty());

        harness.walk(
            harness.owner,
            monster,
            Vec3::new(5.0, 0.0, 0.0),
            MotionState::WALK,
        );
        assert_eq!(
            harness.world.get::<Transform>(monster).unwrap().pos,
            Vec3::new(5.0, 0.0, 0.0)
        );
        assert_eq!(harness.sent::<CombatInvocationsNotify>().len(), 1);
    }

    #[test]
    fn an_own_avatar_move_out_of_bounds_or_into_the_void_reports_it_and_stays_put() {
        let mut harness = testing::harness();
        with_bounds(&mut harness);
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let player = harness.player(harness.owner);
        let at = Vec3::new(1.0, 0.0, 0.0);
        harness.walk(harness.owner, avatar, at, MotionState::RUN);
        harness.sent::<CombatInvocationsNotify>();

        for out in [Vec3::new(5000.0, 0.0, 0.0), Vec3::new(1.0, -100.0, 0.0)] {
            harness.walk(harness.owner, avatar, out, MotionState::DROP);
        }

        harness.settle();

        let reported = AvatarOutOfBounds { uid: harness.owner };
        assert_eq!(harness.events::<AvatarOutOfBounds>(), [reported, reported]);
        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, at);
        assert_eq!(harness.world.get::<PlayerLocation>(player).unwrap().pos, at);
        assert!(harness.sent::<ForceDragAvatarNotify>().is_empty());
        assert!(harness.sent::<CombatInvocationsNotify>().is_empty());
    }

    #[test]
    fn an_own_avatar_fight_or_none_move_out_of_bounds_reports_nothing() {
        let mut harness = testing::harness();
        with_bounds(&mut harness);
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let void = Vec3::new(0.0, -500.0, 0.0);
        watch_later_moves(&mut harness);

        harness.walk(harness.owner, avatar, void, MotionState::FIGHT);
        harness.walk(harness.owner, avatar, void, MotionState::NONE);
        harness.settle();

        assert_eq!(
            later_moves(&harness),
            [MotionState::FIGHT, MotionState::NONE]
        );
        assert!(harness.events::<AvatarOutOfBounds>().is_empty());
        assert_eq!(
            harness.world.get::<Transform>(avatar).unwrap().pos,
            Vec3::ZERO
        );
    }

    #[test]
    fn an_own_avatar_falling_into_the_void_during_a_transfer_reports_nothing() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        with_bounds(&mut harness);
        let avatar = crate::team::current_avatar(&harness.world, owner).unwrap();
        let born = TransferDest::Born { scene_id: SceneId(3) };
        let reason = TransferReason::Revival;
        crate::enter::begin_transfer(&mut harness.world, owner, born, reason).unwrap();

        let void = Vec3::new(1.0, -500.0, 0.0);
        harness.walk(harness.owner, avatar, void, MotionState::DROP);
        harness.settle();

        assert!(harness.events::<AvatarOutOfBounds>().is_empty());
    }

    fn send_move(harness: &mut Harness, entity: Entity, motion_info: Option<MotionInfo>) {
        let entry = CombatInvokeEntry {
            combat_data: CombatData::EntityMove(EntityMoveInfo {
                entity_id: harness.world.get::<InScene>(entity).unwrap().id.raw(),
                motion_info,
                ..EntityMoveInfo::default()
            }),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..CombatInvokeEntry::default()
        };
        let msg = CombatInvocationsNotify {
            invoke_list: vec![entry],
            ..CombatInvocationsNotify::default()
        };

        harness.invoke(testing::OWNER, msg);
    }

    #[test]
    fn a_move_without_motion_or_position_is_dropped() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let at = Vec3::new(5.0, 0.0, 5.0);
        let avatar = harness.field_avatar(harness.owner, scene, at);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        let no_pos = MotionInfo { state: MotionState::RUN, ..MotionInfo::default() };

        send_move(&mut harness, avatar, None);
        send_move(&mut harness, avatar, Some(no_pos));
        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, at);
        assert!(harness.sent::<CombatInvocationsNotify>().is_empty());
    }

    #[test]
    fn a_move_with_a_rotation_outside_the_official_range_is_dropped() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let to = Vec3::new(1.0, 0.0, 0.0);
        let turned = |rot: Vec3| MotionInfo {
            pos: Some(to_vector(to)),
            rot: Some(to_vector(rot)),
            state: MotionState::RUN,
            ..MotionInfo::default()
        };

        for rot in [
            Vec3::new(0.0, f32::NAN, 0.0),
            Vec3::new(0.0, 361.5, 0.0),
            Vec3::new(-1.5, 0.0, 0.0),
        ] {
            send_move(&mut harness, avatar, Some(turned(rot)));
            assert_eq!(
                harness.world.get::<Transform>(avatar).unwrap().pos,
                Vec3::ZERO
            );
        }

        send_move(
            &mut harness,
            avatar,
            Some(turned(Vec3::new(-1.0, 361.0, 0.0))),
        );
        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, to);
    }

    #[test]
    fn an_out_of_bounds_move_reports_a_monster_and_an_avatar_apart() {
        let mut harness = testing::harness();
        with_bounds(&mut harness);
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let void = Vec3::new(0.0, -500.0, 0.0);

        harness.walk(harness.owner, monster, void, MotionState::RUN);
        harness.walk(harness.owner, avatar, void, MotionState::RUN);
        harness.settle();

        let reported = AvatarOutOfBounds { uid: harness.owner };
        assert_eq!(harness.events::<AvatarOutOfBounds>(), [reported]);
        assert_eq!(
            harness.events::<MonsterOutOfBounds>(),
            [MonsterOutOfBounds { monster }]
        );
        for entity in [monster, avatar] {
            let pos = harness.world.get::<Transform>(entity).unwrap().pos;
            assert_eq!(pos, Vec3::ZERO);
        }
    }

    #[test]
    fn a_monster_fight_or_none_move_out_of_bounds_reports_nothing() {
        let mut harness = testing::harness();
        with_bounds(&mut harness);
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let void = Vec3::new(0.0, -500.0, 0.0);

        harness.walk(harness.owner, monster, void, MotionState::FIGHT);
        harness.walk(harness.owner, monster, void, MotionState::NONE);
        harness.settle();

        assert!(harness.events::<MonsterOutOfBounds>().is_empty());
        assert_eq!(
            harness.world.get::<Transform>(monster).unwrap().pos,
            Vec3::ZERO
        );
    }

    #[test]
    fn a_monster_moved_forced_or_force_synced_in_bounds_reports_nothing() {
        let mut harness = testing::harness();
        with_bounds(&mut harness);
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let inside = Vec3::new(5.0, 0.0, 5.0);
        let ctx = harness.ctx(harness.owner);

        harness.walk(harness.owner, monster, inside, MotionState::RUN);
        force_set_pos(&mut harness, monster, inside);
        let req = force_sync_to(raw_id(&harness, monster), 0, inside);
        let rsp = on_entity_force_sync(&mut harness.world, &ctx, req);
        harness.settle();

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert!(harness.events::<MonsterOutOfBounds>().is_empty());
        assert_eq!(harness.world.get::<Transform>(monster).unwrap().pos, inside);
    }

    #[test]
    fn a_gadget_out_of_bounds_reports_nothing() {
        let mut harness = testing::harness();
        with_bounds(&mut harness);
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let gadget = harness.spawn_in(scene, EntityCategory::Gadget, Vec3::ZERO);
        let void = Vec3::new(0.0, -500.0, 0.0);
        let ctx = harness.ctx(harness.owner);

        harness.walk(harness.owner, gadget, void, MotionState::RUN);
        force_set_pos(&mut harness, gadget, void);
        let req = force_sync_to(raw_id(&harness, gadget), 0, void);
        let rsp = on_entity_force_sync(&mut harness.world, &ctx, req);
        harness.settle();

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert!(harness.events::<MonsterOutOfBounds>().is_empty());
        assert!(harness.events::<AvatarOutOfBounds>().is_empty());
        assert_eq!(
            harness.world.get::<Transform>(gadget).unwrap().pos,
            Vec3::ZERO
        );
    }

    #[test]
    fn placing_the_player_restarts_location_last_valid_and_samples() {
        let mut harness = enforcing();
        let (avatar, far) = fast_owner(&mut harness);
        let player = harness.player(harness.owner);
        let scene = harness.world.get::<InScene>(avatar).unwrap().scene;
        let rot = Vec3::new(0.0, 30.0, 0.0);

        place_player(&mut harness.world, player, scene, far, rot);
        let location = *harness.world.get::<PlayerLocation>(player).unwrap();
        assert_eq!(
            location,
            PlayerLocation {
                pos: far,
                rot,
                last_valid_pos: far,
                last_valid_rot: rot,
                last_valid_scene: Some(scene),
            }
        );
        harness
            .world
            .entity_mut(avatar)
            .insert(Transform { pos: far, rot });
        harness.walk(harness.owner, avatar, far, MotionState::RUN);
        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, far);
        assert!(harness.sent::<ForceDragAvatarNotify>().is_empty());
    }

    #[test]
    fn a_move_in_another_scene_starts_fresh_samples() {
        let mut harness = enforcing();
        let (avatar, far) = fast_owner(&mut harness);
        let player = harness.player(harness.owner);
        let dungeon = harness.scene(testing::DUNGEON, SceneKind::Dungeon);
        let id = EntityId::new(EntityCategory::Avatar, 1).unwrap();
        harness
            .world
            .entity_mut(avatar)
            .insert(InScene { scene: dungeon, id });
        harness.join(player, dungeon);

        harness.walk(harness.owner, avatar, far, MotionState::RUN);
        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, far);
        assert!(harness.sent::<ForceDragAvatarNotify>().is_empty());
    }

    #[derive(Resource, Default)]
    struct LaterMoves(Vec<MotionState>);

    fn record_later(
        world: &mut World,
        _: &InvokeCtx,
        entry: &mut CombatInvokeEntry,
    ) -> InvokeVerdict {
        if let CombatData::EntityMove(info) = &entry.combat_data {
            let state = info
                .motion_info
                .as_ref()
                .map_or(MotionState::NONE, |motion| motion.state);
            world.get_resource_or_init::<LaterMoves>().0.push(state);
        }
        InvokeVerdict::Forward { about: None }
    }

    fn watch_later_moves(harness: &mut Harness) {
        harness
            .world
            .resource_mut::<CombatInvokeRoutes>()
            .add(CombatTypeArgument::ENTITY_MOVE, record_later);
    }

    fn later_moves(harness: &Harness) -> Vec<MotionState> {
        harness
            .world
            .get_resource::<LaterMoves>()
            .map_or_else(Vec::new, |moves| moves.0.clone())
    }

    #[test]
    fn motion_notify_moves_are_applied_but_not_forwarded() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        watch_later_moves(&mut harness);
        let to = Vec3::new(3.0, 0.0, 0.0);

        harness.walk(harness.owner, avatar, to, MotionState::NOTIFY);
        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, to);
        assert_eq!(
            harness.world.get::<Motion>(avatar).unwrap().state,
            MotionState::NOTIFY
        );
        assert!(harness.sent::<CombatInvocationsNotify>().is_empty());
        harness.walk(harness.owner, avatar, to, MotionState::WALK);
        let sent = harness.sent::<CombatInvocationsNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![Uid(20)]));
        assert_eq!(
            later_moves(&harness),
            [MotionState::NOTIFY, MotionState::WALK]
        );
    }

    #[test]
    fn fight_and_none_moves_move_nothing_and_reach_only_the_later_handlers() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let player = harness.player(harness.owner);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        watch_later_moves(&mut harness);
        let to = Vec3::new(3.0, 0.0, 0.0);
        harness.walk(harness.owner, avatar, Vec3::ZERO, MotionState::RUN);
        assert_ne!(harness.world.get::<LastValidTimer>(player).unwrap().0, 0);
        harness.clear_sent();

        harness.walk(harness.owner, avatar, to, MotionState::FIGHT);
        harness.walk(harness.owner, avatar, to, MotionState::NONE);

        assert_eq!(
            later_moves(&harness),
            [MotionState::RUN, MotionState::FIGHT, MotionState::NONE]
        );
        assert_eq!(
            harness.world.get::<Transform>(avatar).unwrap().pos,
            Vec3::ZERO
        );
        let location = harness.world.get::<PlayerLocation>(player).unwrap();
        assert_eq!(location.pos, Vec3::ZERO);
        assert_eq!(
            harness.world.get::<Motion>(avatar).unwrap().state,
            MotionState::FIGHT
        );
        assert_eq!(harness.world.get::<LastValidTimer>(player).unwrap().0, 0);
        assert!(harness.sent::<CombatInvocationsNotify>().is_empty());
    }

    /// The 7.2 client's landing: speed and params only, no position, scene time or seq.
    fn land(harness: &mut Harness, avatar: Entity, speed_y: f32) {
        let id = harness.world.get::<InScene>(avatar).unwrap().id.raw();
        let motion_info = MotionInfo {
            speed: Some(to_vector(Vec3::new(0.0, speed_y, 0.0))),
            state: MotionState::LAND_SPEED,
            ..MotionInfo::default()
        };

        let entry = CombatInvokeEntry {
            combat_data: CombatData::EntityMove(EntityMoveInfo {
                entity_id: id,
                motion_info: Some(motion_info),
                ..EntityMoveInfo::default()
            }),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..CombatInvokeEntry::default()
        };

        let msg = CombatInvocationsNotify {
            invoke_list: vec![entry],
            ..CombatInvocationsNotify::default()
        };

        harness.invoke(harness.owner, msg);
    }

    #[test]
    fn a_landing_reaches_the_later_handlers_without_moving_or_forwarding() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        watch_later_moves(&mut harness);
        let to = Vec3::new(3.0, 0.0, 0.0);
        harness.walk(harness.owner, avatar, to, MotionState::RUN);
        harness.clear_sent();

        land(&mut harness, avatar, -30.0);

        assert_eq!(
            later_moves(&harness),
            [MotionState::RUN, MotionState::LAND_SPEED]
        );
        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, to);
        let motion = harness.world.get::<Motion>(avatar).unwrap();
        assert_eq!(motion.state, MotionState::RUN);
        assert_eq!(motion.last_reliable_seq, 9);
        let player = harness.player(harness.owner);
        assert_eq!(harness.world.get::<LastValidTimer>(player).unwrap().0, 0);
        assert!(harness.sent::<CombatInvocationsNotify>().is_empty());
    }

    #[test]
    fn a_dead_current_avatars_moves_are_dropped() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        watch_later_moves(&mut harness);
        harness
            .world
            .resource_mut::<InfoHooks>()
            .dead
            .push(|_, _| true);
        let to = Vec3::new(3.0, 0.0, 0.0);

        harness.walk(harness.owner, avatar, to, MotionState::RUN);
        harness.walk(harness.owner, avatar, to, MotionState::FIGHT);

        assert!(later_moves(&harness).is_empty());
        assert_eq!(
            harness.world.get::<Transform>(avatar).unwrap().pos,
            Vec3::ZERO
        );
        assert!(harness.sent::<CombatInvocationsNotify>().is_empty());

        harness.walk(harness.owner, monster, to, MotionState::RUN);
        assert_eq!(harness.world.get::<Transform>(monster).unwrap().pos, to);
        assert_eq!(later_moves(&harness), [MotionState::RUN]);
    }

    #[test]
    fn an_avatar_landing_at_zero_x_and_z_keeps_its_current_x_and_z() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let at = Vec3::new(5.0, 2.0, 5.0);
        let avatar = harness.field_avatar(harness.owner, scene, at);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, at);
        let player = harness.player(harness.owner);
        harness.walk(harness.owner, avatar, at, MotionState::RUN);

        let landings = [
            (Vec3::new(0.0, 1.0, 0.0), Vec3::new(5.0, 1.0, 5.0)),
            (Vec3::new(-3.0, 1.5, -4.0), Vec3::new(5.0, 1.5, 5.0)),
            (Vec3::new(6.0, 1.0, 0.0), Vec3::new(6.0, 1.0, 0.0)),
        ];
        for (sent, kept) in landings {
            harness.walk(harness.owner, avatar, sent, MotionState::FALL_ON_GROUND);
            assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, kept);
            assert_eq!(
                harness.world.get::<PlayerLocation>(player).unwrap().pos,
                kept
            );
        }

        let zero = Vec3::new(0.0, 1.0, 0.0);
        harness.walk(harness.owner, monster, zero, MotionState::FALL_ON_GROUND);
        assert_eq!(harness.world.get::<Transform>(monster).unwrap().pos, zero);
    }

    fn vehicle_move(harness: &Harness, vehicle: Entity, pos: Option<Vec3>) -> EntityMoveInfo {
        EntityMoveInfo {
            entity_id: harness.world.get::<InScene>(vehicle).unwrap().id.raw(),
            motion_info: Some(MotionInfo {
                pos: pos.map(to_vector),
                state: MotionState::SKIFF_DASH,
                ..MotionInfo::default()
            }),
            scene_time: 4000,
            reliable_seq: 7,
            ..EntityMoveInfo::default()
        }
    }

    fn parked_vehicle(harness: &mut Harness, scene: Entity) -> Entity {
        let vehicle = harness.spawn_in(scene, EntityCategory::Gadget, Vec3::ZERO);
        harness.world.entity_mut(vehicle).insert(Parkable);

        vehicle
    }

    /// Where the vehicle stands after its holder's client let it fall to `y`.
    fn fall_to(harness: &mut Harness, vehicle: Entity, y: f32) -> f32 {
        let to = Vec3::new(0.0, y, 0.0);
        harness.walk(harness.owner, vehicle, to, MotionState::VEHICLE_DROP);

        harness.world.get::<Transform>(vehicle).unwrap().pos.y
    }

    #[test]
    fn a_parked_vehicle_falls_for_a_player_beside_it_but_not_for_one_far_away() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let vehicle = parked_vehicle(&mut harness, scene);

        assert_eq!(fall_to(&mut harness, vehicle, -5.0), -5.0);
        harness.world.get_mut::<Transform>(avatar).unwrap().pos.x = 100.0;
        assert_eq!(fall_to(&mut harness, vehicle, -20.0), -5.0);

        harness.world.entity_mut(vehicle).insert(AuthorityLocked);
        assert_eq!(fall_to(&mut harness, vehicle, -20.0), -20.0);
    }

    #[test]
    fn a_parked_vehicle_that_fell_unseen_is_shown_again_as_its_player_comes_back() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let vehicle = parked_vehicle(&mut harness, scene);

        harness.world.get_mut::<Transform>(avatar).unwrap().pos.x = 100.0;
        fall_to(&mut harness, vehicle, -20.0);
        harness.world.get_mut::<Transform>(avatar).unwrap().pos.x = 0.0;
        harness.clear_sent();

        assert_eq!(fall_to(&mut harness, vehicle, -21.0), 0.0);
        assert_eq!(harness.sent::<SceneEntityDisappearNotify>().len(), 1);
        assert_eq!(harness.sent::<SceneEntityAppearNotify>().len(), 1);
        assert_eq!(fall_to(&mut harness, vehicle, -2.0), -2.0);
    }

    #[test]
    fn a_carried_riders_avatar_location_and_sight_follow_its_vehicle() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let vehicle = harness.spawn_in(scene, EntityCategory::Gadget, Vec3::ZERO);
        let player = harness.player(harness.owner);
        let far = Vec3::new(300.0, 2.0, 40.0);
        harness.clear_sent();

        harness.world.get_mut::<Transform>(vehicle).unwrap().pos = far;
        let info = vehicle_move(&harness, vehicle, Some(far));
        carry_rider(&mut harness.world, scene, harness.owner, &info);
        harness.tick();

        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, far);
        let motion = harness.world.get::<Motion>(avatar).unwrap();
        assert_eq!(motion.state, MotionState::SKIFF_DASH);
        assert_eq!(motion.last_reliable_seq, 7);
        assert_eq!(
            harness.world.get::<PlayerLocation>(player).unwrap().pos,
            far
        );
        assert_eq!(viewers_of(&harness.world, vehicle), [harness.owner]);
        assert!(harness.sent::<SceneEntityDisappearNotify>().is_empty());
    }

    #[test]
    fn a_rider_on_the_ground_moves_the_last_valid_spot_along() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let vehicle = harness.spawn_in(scene, EntityCategory::Gadget, Vec3::ZERO);
        let player = harness.player(harness.owner);
        let far = Vec3::new(30.0, 0.0, 4.0);

        for _ in 0..2 {
            let mut info = vehicle_move(&harness, vehicle, Some(far));
            info.motion_info.as_mut().unwrap().state = MotionState::VEHICLE_RUN;
            carry_rider(&mut harness.world, scene, harness.owner, &info);
            let now = harness.world.resource::<WallClock>().now().0;
            let later = UnixMillis(now + 2 * LAST_VALID_DELAY_MS + 1);
            harness.world.resource_mut::<WallClock>().set(later);
        }

        let location = harness.world.get::<PlayerLocation>(player).unwrap();
        assert_eq!(location.last_valid_pos, far);
    }

    #[test]
    fn a_vehicle_landing_without_a_position_leaves_its_rider_in_place() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let at = Vec3::new(5.0, 0.0, 5.0);
        let avatar = harness.field_avatar(harness.owner, scene, at);
        let vehicle = harness.spawn_in(scene, EntityCategory::Gadget, at);

        let info = vehicle_move(&harness, vehicle, None);
        carry_rider(&mut harness.world, scene, harness.owner, &info);

        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, at);
        assert_ne!(
            harness
                .world
                .get::<Motion>(avatar)
                .map(|motion| motion.state),
            Some(MotionState::SKIFF_DASH)
        );
    }

    #[test]
    fn a_vehicle_fight_move_leaves_its_rider_in_place() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let at = Vec3::new(5.0, 0.0, 5.0);
        let avatar = harness.field_avatar(harness.owner, scene, at);
        let vehicle = harness.spawn_in(scene, EntityCategory::Gadget, at);
        let player = harness.player(harness.owner);
        let far = Vec3::new(300.0, 2.0, 40.0);

        let mut info = vehicle_move(&harness, vehicle, Some(far));
        info.motion_info.as_mut().unwrap().state = MotionState::FIGHT;
        carry_rider(&mut harness.world, scene, harness.owner, &info);

        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, at);
        assert_eq!(harness.world.get::<PlayerLocation>(player).unwrap().pos, at);
    }

    fn vehicle_landing_at_zero_keeps_the_riders_x_and_z(state: MotionState) {
        let mut harness = enforcing();
        let scene = harness.big_world();
        let at = Vec3::new(150.0, 2.0, 150.0);
        let avatar = harness.field_avatar(harness.owner, scene, at);
        let vehicle = harness.spawn_in(scene, EntityCategory::Gadget, at);
        let player = harness.player(harness.owner);
        harness.walk(harness.owner, avatar, at, MotionState::RUN);
        advance(&mut harness, 1000);

        let mut info = vehicle_move(&harness, vehicle, Some(Vec3::new(0.0, 1.0, 0.0)));
        info.motion_info.as_mut().unwrap().state = state;
        carry_rider(&mut harness.world, scene, harness.owner, &info);

        let kept = Vec3::new(150.0, 1.0, 150.0);
        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, kept);
        assert_eq!(
            harness.world.get::<PlayerLocation>(player).unwrap().pos,
            kept
        );
        assert!(harness.sent::<ForceDragAvatarNotify>().is_empty());
    }

    #[test]
    fn a_vehicle_landing_at_zero_keeps_its_riders_x_and_z() {
        vehicle_landing_at_zero_keeps_the_riders_x_and_z(MotionState::FALL_ON_GROUND);
    }

    #[test]
    fn a_7_2_vehicle_landing_at_zero_keeps_its_riders_x_and_z() {
        vehicle_landing_at_zero_keeps_the_riders_x_and_z(MotionState::VEHICLE_FALL_ON_GROUND);
    }

    #[test]
    fn a_current_avatar_move_updates_player_location() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let player = harness.player(harness.owner);
        let to = Vec3::new(4.0, 1.0, 2.0);

        harness.walk(harness.owner, avatar, to, MotionState::RUN);
        let location = *harness.world.get::<PlayerLocation>(player).unwrap();
        assert_eq!(location.pos, to);
        assert_eq!(location.rot, Vec3::new(0.0, 90.0, 0.0));
        assert_eq!(
            harness
                .world
                .get::<Motion>(avatar)
                .unwrap()
                .last_reliable_seq,
            9
        );
    }

    #[test]
    fn last_valid_follows_only_half_a_second_of_ground_motion() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let player = harness.player(harness.owner);
        let last_valid = |harness: &Harness| {
            harness
                .world
                .get::<PlayerLocation>(player)
                .unwrap()
                .last_valid_pos
        };

        harness.walk(
            harness.owner,
            avatar,
            Vec3::new(1.0, 0.0, 0.0),
            MotionState::RUN,
        );
        advance(&mut harness, 1000);
        harness.walk(
            harness.owner,
            avatar,
            Vec3::new(1.5, 0.0, 0.0),
            MotionState::RUN,
        );
        assert_eq!(last_valid(&harness), Vec3::ZERO);
        advance(&mut harness, 1);
        harness.walk(
            harness.owner,
            avatar,
            Vec3::new(2.0, 0.0, 0.0),
            MotionState::RUN,
        );
        assert_eq!(last_valid(&harness), Vec3::new(2.0, 0.0, 0.0));

        advance(&mut harness, 600);
        harness.walk(
            harness.owner,
            avatar,
            Vec3::new(3.0, -9.0, 0.0),
            MotionState::DROP,
        );
        advance(&mut harness, 600);
        harness.walk(
            harness.owner,
            avatar,
            Vec3::new(4.0, -9.0, 0.0),
            MotionState::RUN,
        );
        assert_eq!(last_valid(&harness), Vec3::new(2.0, 0.0, 0.0));
    }

    #[test]
    fn a_sync_transform_moves_an_entity_the_sender_controls() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        let platform = harness.spawn_in(scene, EntityCategory::Gadget, Vec3::ZERO);
        let id = harness.world.get::<InScene>(platform).unwrap().id.raw();
        let to = Vec3::new(0.0, 7.0, 0.0);
        let entry = CombatInvokeEntry {
            combat_data: CombatData::SyncTransform(EvtSyncTransform {
                entity_pos: Some(to_vector(to)),
                entity_rot: Some(to_vector(Vec3::new(0.0, 45.0, 0.0))),
                entity_id: id,
                ..EvtSyncTransform::default()
            }),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..CombatInvokeEntry::default()
        };

        let msg = CombatInvocationsNotify {
            invoke_list: vec![entry],
            ..CombatInvocationsNotify::default()
        };

        harness.invoke(Uid(20), msg.clone());
        assert_eq!(
            harness.world.get::<Transform>(platform).unwrap().pos,
            Vec3::ZERO
        );
        harness.invoke(harness.owner, msg);
        assert_eq!(
            *harness.world.get::<Transform>(platform).unwrap(),
            Transform { pos: to, rot: Vec3::new(0.0, 45.0, 0.0) }
        );
        let sent = harness.sent::<CombatInvocationsNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0].1.invoke_list[0].combat_data.argument(),
            CombatTypeArgument::SYNC_TRANSFORM
        );
    }

    #[test]
    fn a_sync_transform_with_an_invalid_rotation_is_forwarded_but_moves_nothing() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        let platform = harness.spawn_in(scene, EntityCategory::Gadget, Vec3::ZERO);
        let id = harness.world.get::<InScene>(platform).unwrap().id.raw();
        let entry = CombatInvokeEntry {
            combat_data: CombatData::SyncTransform(EvtSyncTransform {
                entity_pos: Some(to_vector(Vec3::new(0.0, 7.0, 0.0))),
                entity_rot: Some(to_vector(Vec3::new(0.0, f32::NAN, 0.0))),
                entity_id: id,
                ..EvtSyncTransform::default()
            }),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..CombatInvokeEntry::default()
        };

        let msg = CombatInvocationsNotify {
            invoke_list: vec![entry],
            ..CombatInvocationsNotify::default()
        };

        harness.invoke(harness.owner, msg);
        assert_eq!(
            *harness.world.get::<Transform>(platform).unwrap(),
            Transform::default()
        );
        assert_eq!(harness.sent::<CombatInvocationsNotify>().len(), 1);
    }

    #[test]
    fn a_forced_position_moves_only_monsters_but_is_always_forwarded() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let to = Vec3::new(3.0, 0.0, 3.0);
        let force = |entity_id| CombatInvokeEntry {
            combat_data: CombatData::ForceSetPosInfo(EvtCombatForceSetPosInfo {
                target_pos: Some(to_vector(to)),
                entity_id,
                ..EvtCombatForceSetPosInfo::default()
            }),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..CombatInvokeEntry::default()
        };

        let id = |entity| harness.world.get::<InScene>(entity).unwrap().id.raw();
        let msg = CombatInvocationsNotify {
            invoke_list: vec![force(id(avatar)), force(id(monster))],
            ..CombatInvocationsNotify::default()
        };

        harness.invoke(harness.owner, msg);
        let player = harness.player(harness.owner);
        assert_eq!(
            harness.world.get::<Transform>(avatar).unwrap().pos,
            Vec3::ZERO
        );
        assert_eq!(
            harness.world.get::<PlayerLocation>(player).unwrap().pos,
            Vec3::ZERO
        );
        assert_eq!(harness.world.get::<Transform>(monster).unwrap().pos, to);
        let sent = harness.sent::<CombatInvocationsNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.invoke_list.len(), 2);
    }

    fn force_set_pos(harness: &mut Harness, entity: Entity, to: Vec3) {
        let entry = CombatInvokeEntry {
            combat_data: CombatData::ForceSetPosInfo(EvtCombatForceSetPosInfo {
                target_pos: Some(to_vector(to)),
                entity_id: harness.world.get::<InScene>(entity).unwrap().id.raw(),
                ..EvtCombatForceSetPosInfo::default()
            }),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..CombatInvokeEntry::default()
        };
        let msg = CombatInvocationsNotify {
            invoke_list: vec![entry],
            ..CombatInvocationsNotify::default()
        };

        harness.invoke(harness.owner, msg);
    }

    #[test]
    fn a_forced_position_out_of_bounds_reports_a_monster_and_moves_nothing() {
        let mut harness = testing::harness();
        with_bounds(&mut harness);
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);

        force_set_pos(&mut harness, monster, Vec3::new(0.0, -500.0, 0.0));
        harness.settle();

        assert_eq!(
            harness.events::<MonsterOutOfBounds>(),
            [MonsterOutOfBounds { monster }]
        );
        assert_eq!(
            harness.world.get::<Transform>(monster).unwrap().pos,
            Vec3::ZERO
        );
    }

    #[test]
    fn reaching_a_quest_place_emits_once_and_drops_it() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let place = QuestSceneRange {
            quest: QuestId(7_411_607),
            edge: RangeEdge::Reach,
            scene_id: SceneId(3),
            center: Vec3::new(20.0, 0.0, 0.0),
            radius_m: 10.0,
        };

        register_quest_scene_range(&mut harness.world, harness.owner, place);

        let mut reached = Vec::new();
        for x in [5.0, 12.0, 13.0] {
            advance(&mut harness, 1000);
            let to = Vec3::new(x, 0.0, 0.0);
            harness.walk(harness.owner, avatar, to, MotionState::WALK);
            harness.settle();
            reached.push(harness.events::<ReachedQuestPlace>().len());
        }

        assert_eq!(reached, [0, 1, 1]);
    }

    #[test]
    fn leaving_a_quest_scene_range_emits_once_and_drops_it() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let range = QuestSceneRange {
            quest: QuestId(35_001),
            edge: RangeEdge::Leave,
            scene_id: SceneId(3),
            center: Vec3::ZERO,
            radius_m: 10.0,
        };

        register_quest_scene_range(&mut harness.world, harness.owner, range);

        harness.walk(
            harness.owner,
            avatar,
            Vec3::new(5.0, 0.0, 0.0),
            MotionState::WALK,
        );
        harness.settle();
        assert!(harness.events::<LeftQuestSceneRange>().is_empty());
        for x in [15.0, 16.0] {
            advance(&mut harness, 1000);
            harness.walk(
                harness.owner,
                avatar,
                Vec3::new(x, 0.0, 0.0),
                MotionState::WALK,
            );
        }

        harness.settle();
        assert_eq!(
            harness.events::<LeftQuestSceneRange>(),
            [LeftQuestSceneRange { uid: harness.owner, quest: QuestId(35_001) }]
        );
    }

    #[test]
    fn speed_step_maps_the_official_motion_states() {
        let cases = [
            (MotionState::RUN, SpeedStep::Check(MoveType::Normal)),
            (MotionState::DASH, SpeedStep::Check(MoveType::Dash)),
            (MotionState::DANGER_DASH, SpeedStep::Check(MoveType::Dash)),
            (MotionState::SWIM_MOVE, SpeedStep::Check(MoveType::Swim)),
            (MotionState::SWIM_IDLE, SpeedStep::Check(MoveType::Swim)),
            (MotionState::SWIM_DASH, SpeedStep::Check(MoveType::Swim)),
            (MotionState::SWIM_JUMP, SpeedStep::Check(MoveType::Swim)),
            (MotionState::FLY, SpeedStep::Check(MoveType::Fly)),
            (MotionState::FLY_IDLE, SpeedStep::Check(MoveType::Fly)),
            (MotionState::FLY_SLOW, SpeedStep::Check(MoveType::Fly)),
            (MotionState::FLY_FAST, SpeedStep::Check(MoveType::Fly)),
            (
                MotionState::POWERED_FLY,
                SpeedStep::Check(MoveType::PoweredFly),
            ),
            (
                MotionState::SKIFF_DASH,
                SpeedStep::Check(MoveType::SkiffDash),
            ),
            (
                MotionState::SKIFF_POWERED_DASH,
                SpeedStep::Check(MoveType::SkiffPoweredDash),
            ),
            (MotionState::FORCE_SET_POS, SpeedStep::Reset),
            (MotionState::QUEST_FORCE_DRAG, SpeedStep::Reset),
        ];
        for (state, step) in cases {
            assert_eq!(speed_step(state), step, "{state:?}");
        }
    }

    #[test]
    fn each_move_type_reads_its_own_limit_and_the_skiff_types_read_the_first() {
        let limits = limits();
        let all = [
            MoveType::Normal,
            MoveType::Dash,
            MoveType::Swim,
            MoveType::Fly,
            MoveType::PoweredFly,
            MoveType::SkiffDash,
            MoveType::SkiffPoweredDash,
        ];
        let read = all.map(|move_type| move_type.limit(&limits));
        assert_eq!(read, [10.0, 20.0, 30.0, 40.0, 50.0, 10.0, 10.0]);
    }

    #[test]
    fn over_limit_uses_the_fastest_move_type_since_the_last_check() {
        let limits = limits();
        let mut sample = Sample {
            last_ms: 10_000,
            last_pos: Vec3::ZERO,
            fastest: MoveType::Dash,
        };

        let pos = Vec3::new(9.0, 50.0, 12.0);
        assert_eq!(over_limit(&limits, &sample, 11_000, pos), None);
        sample.fastest = MoveType::Normal;
        assert_eq!(over_limit(&limits, &sample, 11_000, pos), Some(15.0));
        assert_eq!(over_limit(&limits, &sample, 10_100, pos), Some(15.0));
        sample.fastest = MoveType::SkiffDash;
        assert_eq!(MoveType::SkiffDash.limit(&limits), 10.0);
        assert_eq!(over_limit(&limits, &sample, 12_000, pos), None);
    }

    fn enforcing() -> Harness {
        let mut harness = testing::harness();
        harness.world.insert_resource(WorldSceneConfig {
            speed_check: SpeedCheckConfig { enforce: true, kick: false },
            ..WorldSceneConfig::default()
        });

        harness
    }

    fn fast_owner(harness: &mut Harness) -> (Entity, Vec3) {
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.walk(
            harness.owner,
            avatar,
            Vec3::new(1.0, 0.0, 0.0),
            MotionState::RUN,
        );
        advance(harness, 1000);
        let far = Vec3::new(101.0, 0.0, 0.0);

        (avatar, far)
    }

    #[test]
    fn an_over_limit_move_is_applied_and_logged_with_enforcement_off() {
        let mut harness = testing::harness();
        let (avatar, far) = fast_owner(&mut harness);
        harness.walk(harness.owner, avatar, far, MotionState::RUN);
        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, far);
        assert!(harness.sent::<ForceDragAvatarNotify>().is_empty());
    }

    #[test]
    fn an_over_limit_move_drags_back_with_enforcement_on() {
        let mut harness = testing::harness();
        harness.world.insert_resource(WorldSceneConfig {
            speed_check: SpeedCheckConfig { enforce: true, kick: true },
            ..WorldSceneConfig::default()
        });

        let (avatar, far) = fast_owner(&mut harness);
        harness.walk(harness.owner, avatar, far, MotionState::RUN);
        harness.settle();
        assert_eq!(
            harness.world.get::<Transform>(avatar).unwrap().pos,
            Vec3::new(1.0, 0.0, 0.0)
        );
        assert_eq!(
            harness.events::<SpeedKick>(),
            [SpeedKick { uid: harness.owner }]
        );
        let drags = harness.sent::<ForceDragAvatarNotify>();
        assert_eq!(drags.len(), 1);
        assert_eq!(drags[0].0, Recipient::Player(harness.owner));
        let drag = &drags[0].1;
        assert!(!drag.is_first_valid);
        assert_eq!(
            drag.entity_id,
            harness.world.get::<InScene>(avatar).unwrap().id.raw()
        );
        let motion = drag.motion_info.clone().unwrap();
        assert_eq!(from_vector(&motion.pos.unwrap()), Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(motion.state, MotionState::RUN);
        let first_move_ms = harness.world.resource::<WallClock>().now().0 - 1000;
        assert_eq!(
            (drag.last_move_time_ms, drag.delta_time_ms),
            (first_move_ms, 1000)
        );

        let back = Vec3::new(1.5, 0.0, 0.0);
        harness.walk(harness.owner, avatar, back, MotionState::RUN);
        harness.walk(harness.owner, avatar, back, MotionState::RUN);
        let first_valid = ForceDragAvatarNotify {
            is_first_valid: true,
            ..ForceDragAvatarNotify::default()
        };

        assert_eq!(
            harness.sent::<ForceDragAvatarNotify>(),
            [(Recipient::Player(harness.owner), first_valid)]
        );
    }

    #[test]
    fn an_avatar_landing_at_zero_is_speed_checked_at_its_kept_x_and_z() {
        let mut harness = enforcing();
        let scene = harness.big_world();
        let at = Vec3::new(150.0, 2.0, 150.0);
        let avatar = harness.field_avatar(harness.owner, scene, at);
        harness.walk(harness.owner, avatar, at, MotionState::RUN);
        advance(&mut harness, 1000);

        let zero = Vec3::new(0.0, 1.0, 0.0);
        harness.walk(harness.owner, avatar, zero, MotionState::FALL_ON_GROUND);

        let kept = Vec3::new(150.0, 1.0, 150.0);
        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, kept);
        assert!(harness.sent::<ForceDragAvatarNotify>().is_empty());
    }

    fn dragged_owner(harness: &mut Harness) -> Entity {
        let (avatar, far) = fast_owner(harness);
        harness.walk(harness.owner, avatar, far, MotionState::RUN);

        avatar
    }

    fn request_drag_back(harness: &mut Harness) {
        let ctx = harness.ctx(harness.owner);
        let notify = ForceDragBackTransferNotify::default();
        on_force_drag_back_transfer(&mut harness.world, &ctx, notify);
    }

    #[test]
    fn a_drag_back_request_moves_the_avatar_to_its_server_position_in_place() {
        let mut harness = enforcing();
        let avatar = dragged_owner(&mut harness);
        let rot = Vec3::new(0.0, 90.0, 0.0);
        harness.world.get_mut::<Transform>(avatar).unwrap().rot = rot;

        request_drag_back(&mut harness);

        let player = harness.player(harness.owner);
        let entering = harness.world.get::<Entering>(player).unwrap();
        assert_eq!(entering.dest.scene_id, SceneId(3));
        assert_eq!(entering.dest.pos, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(entering.dest.rot, rot);
        assert_eq!(entering.reason, TransferReason::ForceDragBack);
        assert_eq!(entering.enter_type, EnterType::ENTER_GOTO);
        assert_eq!(entering.vision.kind, VisionType::MEET);
    }

    #[test]
    fn a_drag_back_request_needs_enforcement_and_an_earlier_drag() {
        let mut harness = enforcing();
        dragged_owner(&mut harness);
        harness.world.insert_resource(WorldSceneConfig::default());
        request_drag_back(&mut harness);

        let mut undragged = enforcing();
        fast_owner(&mut undragged);
        request_drag_back(&mut undragged);

        let player = harness.player(harness.owner);
        assert!(harness.world.get::<Entering>(player).is_none());
        let player = undragged.player(undragged.owner);
        assert!(undragged.world.get::<Entering>(player).is_none());
    }

    #[test]
    fn speed_kick_is_emitted_once_per_player() {
        let mut harness = testing::harness();
        harness.world.insert_resource(WorldSceneConfig {
            speed_check: SpeedCheckConfig { enforce: false, kick: true },
            ..WorldSceneConfig::default()
        });

        let (avatar, far) = fast_owner(&mut harness);
        harness.walk(harness.owner, avatar, far, MotionState::RUN);
        advance(&mut harness, 1000);
        harness.walk(harness.owner, avatar, far * 2.0, MotionState::RUN);
        harness.settle();
        assert_eq!(
            harness.events::<SpeedKick>(),
            [SpeedKick { uid: harness.owner }]
        );
    }

    fn walk_at(harness: &mut Harness, avatar: Entity, pos: Vec3, scene_time: u32) {
        let entry = CombatInvokeEntry {
            combat_data: CombatData::EntityMove(EntityMoveInfo {
                entity_id: harness.world.get::<InScene>(avatar).unwrap().id.raw(),
                motion_info: Some(MotionInfo {
                    pos: Some(to_vector(pos)),
                    state: MotionState::RUN,
                    ..MotionInfo::default()
                }),
                scene_time,
                ..EntityMoveInfo::default()
            }),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..CombatInvokeEntry::default()
        };
        let msg = CombatInvocationsNotify {
            invoke_list: vec![entry],
            ..CombatInvocationsNotify::default()
        };

        harness.invoke(testing::OWNER, msg);
    }

    #[test]
    fn a_scene_time_ahead_of_the_scene_clock_cannot_blind_the_scene_check() {
        let mut harness = enforcing();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let start = Vec3::new(1.0, 0.0, 0.0);
        advance(&mut harness, 10_000);
        walk_at(&mut harness, avatar, start, 5_000);
        walk_at(&mut harness, avatar, start, u32::MAX);
        advance(&mut harness, 100_000);
        walk_at(&mut harness, avatar, Vec3::new(101.0, 0.0, 0.0), 6_000);

        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, start);
        assert_eq!(harness.sent::<ForceDragAvatarNotify>().len(), 1);
    }

    #[test]
    fn over_limit_divides_by_at_least_one_second_whatever_the_window() {
        let limits = SpeedLimits { min_window_ms: 500, ..limits() };
        let sample = Sample {
            last_ms: 10_000,
            last_pos: Vec3::ZERO,
            fastest: MoveType::Normal,
        };

        let pos = Vec3::new(12.0, 0.0, 0.0);
        assert_eq!(over_limit(&limits, &sample, 10_100, pos), Some(12.0));
        assert_eq!(over_limit(&limits, &sample, 12_000, pos), None);
    }

    #[test]
    fn the_scene_clock_check_always_uses_the_normal_limit() {
        let mut harness = enforcing();
        harness.world.insert_resource(MoveSpeedLimits(limits()));
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        advance(&mut harness, 10_000);
        let dash = |pos: Vec3, scene_time| CombatInvokeEntry {
            combat_data: CombatData::EntityMove(EntityMoveInfo {
                entity_id: 0,
                motion_info: Some(MotionInfo {
                    pos: Some(to_vector(pos)),
                    state: MotionState::DASH,
                    ..MotionInfo::default()
                }),
                scene_time,
                ..EntityMoveInfo::default()
            }),
            ..CombatInvokeEntry::default()
        };

        let id = harness.world.get::<InScene>(avatar).unwrap().id.raw();
        for (pos, scene_time, wall_ms) in [
            (Vec3::ZERO, 5_000, 0),
            (Vec3::new(15.0, 0.0, 0.0), 6_000, 100_000),
        ] {
            advance(&mut harness, wall_ms);
            let mut entry = dash(pos, scene_time);
            if let CombatData::EntityMove(info) = &mut entry.combat_data {
                info.entity_id = id;
            }
            let msg = CombatInvocationsNotify {
                invoke_list: vec![entry],
                ..CombatInvocationsNotify::default()
            };
            harness.invoke(testing::OWNER, msg);
        }

        assert_eq!(
            harness.world.get::<Transform>(avatar).unwrap().pos,
            Vec3::ZERO
        );
    }

    #[test]
    fn the_first_move_only_seeds_the_samples() {
        let mut harness = enforcing();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        advance(&mut harness, 10_000);
        let far = Vec3::new(500.0, 0.0, 0.0);
        walk_at(&mut harness, avatar, far, 5_000);
        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, far);
        assert!(harness.sent::<ForceDragAvatarNotify>().is_empty());
    }

    #[test]
    fn a_forced_position_resets_the_speed_samples() {
        let mut harness = testing::harness();
        harness.world.insert_resource(WorldSceneConfig {
            speed_check: SpeedCheckConfig { enforce: true, kick: false },
            ..WorldSceneConfig::default()
        });

        let (avatar, far) = fast_owner(&mut harness);
        harness.walk(harness.owner, avatar, far, MotionState::FORCE_SET_POS);
        advance(&mut harness, 100);
        harness.walk(harness.owner, avatar, far, MotionState::RUN);
        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, far);
        assert!(harness.sent::<ForceDragAvatarNotify>().is_empty());
    }

    fn force_sync_to(entity_id: u32, room_id: u32, pos: Vec3) -> EntityForceSyncReq {
        EntityForceSyncReq {
            motion_info: Some(MotionInfo {
                pos: Some(to_vector(pos)),
                rot: Some(to_vector(Vec3::new(0.0, 90.0, 0.0))),
                state: MotionState::STANDBY,
                ..MotionInfo::default()
            }),
            scene_time: 500,
            entity_id,
            room_id,
            ..EntityForceSyncReq::default()
        }
    }

    fn raw_id(harness: &Harness, entity: Entity) -> u32 {
        harness.world.get::<InScene>(entity).unwrap().id.raw()
    }

    #[test]
    fn a_force_sync_moves_the_current_avatar_into_the_clients_room() {
        let mut harness = testing::harness();
        let room = harness.scene(testing::ROOM, SceneKind::Room);
        let avatar = harness.field_avatar(harness.owner, room, Vec3::ZERO);
        let lamp = harness.spawn_in(room, EntityCategory::Gadget, Vec3::ZERO);
        crate::aoi::move_room(&mut harness.world, lamp, 2);
        harness.tick();
        assert!(viewers_of(&harness.world, lamp).is_empty());

        let to = Vec3::new(3.0, 0.0, 4.0);
        let id = raw_id(&harness, avatar);
        let ctx = harness.ctx(harness.owner);
        let rsp = on_entity_force_sync(&mut harness.world, &ctx, force_sync_to(id, 2, to));
        harness.tick();

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!((rsp.entity_id, rsp.scene_time), (id, 500));
        assert_eq!(
            rsp.fail_motion.and_then(|motion| motion.pos),
            Some(to_vector(to))
        );
        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, to);
        let location = harness
            .world
            .get::<PlayerLocation>(harness.player(harness.owner));
        assert_eq!(location.unwrap().pos, to);
        assert_eq!(viewers_of(&harness.world, lamp), [harness.owner]);
    }

    #[test]
    fn a_force_sync_without_a_room_in_a_room_scene_fails() {
        let mut harness = testing::harness();
        let room = harness.scene(testing::ROOM, SceneKind::Room);
        let avatar = harness.field_avatar(harness.owner, room, Vec3::ZERO);
        let to = Vec3::new(3.0, 0.0, 4.0);
        let ctx = harness.ctx(harness.owner);

        let no_room = force_sync_to(raw_id(&harness, avatar), 0, to);
        let rsp = on_entity_force_sync(&mut harness.world, &ctx, no_room);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(
            harness.world.get::<Transform>(avatar).unwrap().pos,
            Vec3::ZERO
        );
    }

    #[test]
    fn a_force_sync_moves_a_controlled_monster_into_the_clients_room() {
        let mut harness = testing::harness();
        let room = harness.scene(testing::ROOM, SceneKind::Room);
        harness.field_avatar(harness.owner, room, Vec3::ZERO);
        let monster = harness.spawn_in(room, EntityCategory::Monster, Vec3::ZERO);
        harness.tick();
        assert_eq!(viewers_of(&harness.world, monster), [harness.owner]);

        let to = Vec3::new(3.0, 0.0, 4.0);
        let ctx = harness.ctx(harness.owner);
        let req = force_sync_to(raw_id(&harness, monster), 2, to);
        let rsp = on_entity_force_sync(&mut harness.world, &ctx, req);
        harness.tick();

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(harness.world.get::<Transform>(monster).unwrap().pos, to);
        assert!(viewers_of(&harness.world, monster).is_empty());
    }

    #[test]
    fn a_force_sync_of_another_avatar_or_an_immovable_entity_fails() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let owner_avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let to = Vec3::new(3.0, 0.0, 4.0);

        let guest = harness.ctx(Uid(20));
        let req = force_sync_to(raw_id(&harness, owner_avatar), 0, to);
        let rsp = on_entity_force_sync(&mut harness.world, &guest, req);
        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        harness
            .world
            .resource_mut::<InfoHooks>()
            .movable
            .push(|_, _| false);
        let owner = harness.ctx(harness.owner);
        let req = force_sync_to(raw_id(&harness, monster), 0, to);
        let rsp = on_entity_force_sync(&mut harness.world, &owner, req);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        for entity in [owner_avatar, monster] {
            let pos = harness.world.get::<Transform>(entity).unwrap().pos;
            assert_eq!(pos, Vec3::ZERO);
        }
    }

    #[test]
    fn an_uncontrolled_entity_force_syncs_unless_strict_force_sync_is_on() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let guest = harness.ctx(Uid(20));
        let first = Vec3::new(3.0, 0.0, 4.0);

        let req = force_sync_to(raw_id(&harness, monster), 0, first);
        let rsp = on_entity_force_sync(&mut harness.world, &guest, req);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(harness.world.get::<Transform>(monster).unwrap().pos, first);
        harness.world.insert_resource(WorldSceneConfig {
            strict_force_sync: true,
            ..WorldSceneConfig::default()
        });

        let req = force_sync_to(raw_id(&harness, monster), 0, Vec3::new(6.0, 0.0, 8.0));
        let rsp = on_entity_force_sync(&mut harness.world, &guest, req);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(harness.world.get::<Transform>(monster).unwrap().pos, first);
    }

    #[test]
    fn an_own_avatar_force_sync_out_of_bounds_reports_it_and_stays_put() {
        let mut harness = testing::harness();
        with_bounds(&mut harness);
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let player = harness.player(harness.owner);
        let before = *harness.world.get::<Transform>(avatar).unwrap();
        let ctx = harness.ctx(harness.owner);

        let req = force_sync_to(raw_id(&harness, avatar), 0, Vec3::new(5000.0, 0.0, 0.0));
        let rsp = on_entity_force_sync(&mut harness.world, &ctx, req);
        harness.settle();

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        let reported = AvatarOutOfBounds { uid: harness.owner };
        assert_eq!(harness.events::<AvatarOutOfBounds>(), [reported]);
        assert_eq!(*harness.world.get::<Transform>(avatar).unwrap(), before);
        let location = harness.world.get::<PlayerLocation>(player).unwrap();
        assert_eq!(location.pos, before.pos);
    }

    #[test]
    fn a_monster_force_sync_out_of_bounds_reports_it_and_stays_put() {
        let mut harness = testing::harness();
        with_bounds(&mut harness);
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let ctx = harness.ctx(harness.owner);

        let req = force_sync_to(raw_id(&harness, monster), 0, Vec3::new(5000.0, 0.0, 0.0));
        let rsp = on_entity_force_sync(&mut harness.world, &ctx, req);
        harness.settle();

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(
            harness.events::<MonsterOutOfBounds>(),
            [MonsterOutOfBounds { monster }]
        );
        assert_eq!(
            harness.world.get::<Transform>(monster).unwrap().pos,
            Vec3::ZERO
        );
    }

    #[test]
    fn a_force_sync_to_a_nan_position_reports_like_one_out_of_bounds() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let ctx = harness.ctx(harness.owner);
        let nan = Vec3::new(f32::NAN, 0.0, 0.0);

        for entity in [avatar, monster] {
            let req = force_sync_to(raw_id(&harness, entity), 0, nan);
            let rsp = on_entity_force_sync(&mut harness.world, &ctx, req);
            assert_eq!(rsp.retcode, Retcode::FAIL.0);
        }

        harness.settle();

        let reported = AvatarOutOfBounds { uid: harness.owner };
        assert_eq!(harness.events::<AvatarOutOfBounds>(), [reported]);
        assert_eq!(
            harness.events::<MonsterOutOfBounds>(),
            [MonsterOutOfBounds { monster }]
        );
    }

    #[test]
    fn a_force_sync_outside_a_room_scene_needs_no_room() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let to = Vec3::new(3.0, 0.0, 4.0);
        let ctx = harness.ctx(harness.owner);

        let req = force_sync_to(raw_id(&harness, avatar), 0, to);
        let rsp = on_entity_force_sync(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, to);
    }
}
