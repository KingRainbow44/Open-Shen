//! In-scene stamina: the 200 ms drain and recovery, motion and step costs, the limit clamp.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::combat_invoke_entry::CombatData;
use open_shen_proto::game::{
    CombatInvokeEntry, MotionInfo, MotionState, PlayerPropNotify, PropValue, Retcode,
    SceneAvatarStaminaStepReq, SceneAvatarStaminaStepRsp, prop_value,
};
use open_shen_resources::ConstValues;
use open_shen_types::{EntityId, Uid, UnixMillis, Vec3};
use open_shen_world_scene::entity::{Motion, Transform};
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::invoke::{InvokeCtx, InvokeVerdict};
use tracing::{debug, trace};

use crate::events::AvatarMotionChanged;
use crate::hp::HpReason;
use crate::life::is_alive;
use crate::life::kill::all_avatar_die;
use crate::vitals::dive;

/// The period of the player's stamina timer.
pub const STAMINA_TICK: Duration = Duration::from_millis(200);
/// `PROP_CUR_PERSIST_STAMINA` and `PROP_CUR_TEMPORARY_STAMINA`, kept in sync with player-core.
const PROP_CUR_PERSIST_STAMINA: u32 = 10011;
const PROP_CUR_TEMPORARY_STAMINA: u32 = 10012;
/// Every 7.2 avatar row's `staminaRecoverSpeed`, for an avatar the pack does not know.
const DEFAULT_RECOVER_SPEED: f32 = 25.0;
/// The slope in degrees past which a climb cost starts to grow.
const CLIMB_COST_SLOPE_BASE: f32 = 50.0;

/// Runtime only, on the player entity beside the shared `Stamina`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StaminaRecovery {
    pub last_cost: UnixMillis,
    /// The last `StaminaLimitChanged`, 0 until one arrives, which stops recovery.
    pub limit: StaminaValue,
}

/// Runtime only, on an avatar: what is kept between motion updates.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct StaminaMotion {
    pub state: MotionState,
    pub in_dash: bool,
    /// Points the last motion change took.
    pub last_sub: f32,
    /// Client scene ms `state` was entered at.
    pub changed_ms: u32,
}

/// Stamina points from `ConstValueExcelConfigData`, per second where the name says so.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct StaminaCosts {
    /// Per second: in a monster's alert, out of it.
    pub dash_per_second: [f32; 2],
    /// Dash start: in a monster's alert, out of it.
    pub dash_start: [f32; 2],
    /// `CONST_VALUE_CLIMB_COST_STAMINA_FORMULA`: a, b, c, min, max over the slope.
    pub climb: [f32; 5],
    /// `CONST_VALUE_CLIMB_JUMP_COST_STAMINA_FORMULA`: a, b, min, max over the slope.
    pub climb_jump: [f32; 4],
    pub swim: f32,
    pub swim_dash: f32,
    pub swim_dash_per_second: f32,
    pub fly_per_second: f32,
    pub crouch_roll: f32,
    pub walk_to_swim: f32,
    pub recover_wait: Duration,
}

impl Default for StaminaCosts {
    /// The 7.2 constants, for a pack without them.
    fn default() -> Self {
        Self {
            dash_per_second: [18.0, 18.0],
            dash_start: [18.0, 18.0],
            climb: [0.8, 0.002, 0.00016, 0.8, 2.0],
            climb_jump: [20.0, 0.12, 20.0, 30.0],
            swim: 4.0,
            swim_dash: 1.0,
            swim_dash_per_second: 10.2,
            fly_per_second: 3.0,
            crouch_roll: 50.0,
            walk_to_swim: 10.0,
            recover_wait: Duration::from_millis(1500),
        }
    }
}

impl StaminaCosts {
    /// `None` unless every constant is present and parses.
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let slots = |name: &str, count: usize| -> Option<Vec<f32>> {
            let values = consts.get(name)?;
            values
                .get(..count)?
                .iter()
                .map(|slot| slot.parse().ok())
                .collect()
        };
        let one = |name: &str| slots(name, 1).map(|values| values[0]);
        let pair = |name: &str| slots(name, 2).map(|values| [values[0], values[1]]);

        let climb = slots("CONST_VALUE_CLIMB_COST_STAMINA_FORMULA", 5)?;
        let climb_jump = slots("CONST_VALUE_CLIMB_JUMP_COST_STAMINA_FORMULA", 4)?;
        let wait = one("CONST_VALUE_STAMINA_RECOVER_WAIT_TIME")?;

        Some(Self {
            dash_per_second: pair("CONST_VALUE_DASH_COST_STAMINA")?,
            dash_start: pair("CONST_VALUE_DASH_BS_COST_STAMINA")?,
            climb: climb.try_into().ok()?,
            climb_jump: climb_jump.try_into().ok()?,
            swim: one("CONST_VALUE_SWIM_COST_STAMINA")?,
            swim_dash: one("CONST_VALUE_SWIM_DASH_COST_STAMINA")?,
            swim_dash_per_second: one("CONST_VALUE_SWIM_DASH_COST_STAMINA_PER_SECOND")?,
            fly_per_second: one("CONST_VALUE_FLY_COST_STAMINA")?,
            crouch_roll: one("CONST_VALUE_CROUCH_ROLL_COST_STAMINA")?,
            walk_to_swim: one("CONST_VALUE_WALK_TO_SWIM_ADD_STAMINA")?,
            recover_wait: Duration::try_from_secs_f32(wait).ok()?,
        })
    }

    /// A quadratic in the slope past `CLIMB_COST_SLOPE_BASE`, clamped.
    pub fn climb_cost(&self, slope: f32) -> f32 {
        let [a, b, c, min, max] = self.climb;
        let angle = slope - CLIMB_COST_SLOPE_BASE;

        (a + b * angle + c * angle * angle).clamp(min, max)
    }

    /// Linear in the slope past `CLIMB_COST_SLOPE_BASE`, clamped.
    pub fn climb_jump_cost(&self, slope: f32) -> f32 {
        let [a, b, min, max] = self.climb_jump;
        (a + b * (slope - CLIMB_COST_SLOPE_BASE)).clamp(min, max)
    }
}

/// world-gadget's alert sets, which this crate can't read.
///
/// Unset, no player is in alert.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct StaminaHooks {
    /// The player's monster alert count is not 0.
    pub in_monster_alert: Option<fn(&World, Entity) -> bool>,
    pub vehicles: Option<VehicleStaminaHooks>,
    /// Changes the dive meter by hundredths of a point.
    pub change_dive: Option<fn(&mut World, Entity, i32)>,
}

/// world-gadget's vehicles, which this crate can't read.
#[derive(Clone, Copy, Debug)]
pub struct VehicleStaminaHooks {
    /// One timer step of the vehicle the player drives, before the avatar's own recovery.
    pub tick: fn(&mut World, Entity, Duration),
    /// The vehicle's stamina limit, `None` for an entity that is no vehicle.
    pub max: fn(&World, Entity) -> Option<f32>,
    /// Changes stamina in points, notifying the driver.
    pub change: fn(&mut World, Entity, f32),
}

/// Logged at `trace!`, and the client gets no reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaminaReason {
    Motion,
    Recover,
    Ability,
    ItemUse,
    Gm,
    Revive,
}

/// A cost drains persist before temporary and restarts the recovery wait.
pub fn change_stamina(
    world: &mut World,
    player: Entity,
    delta: i32,
    reason: StaminaReason,
) -> StaminaValue {
    let Some(old) = world.get::<Stamina>(player).copied() else {
        return StaminaValue(0);
    };

    let now = world.resource::<WallClock>().now();
    let mut recovery = world
        .get::<StaminaRecovery>(player)
        .copied()
        .unwrap_or_default();

    let mut new = old;
    if delta >= 0 {
        let limit = recovery.limit.0.max(old.cur_persist.0);
        new.cur_persist.0 = old
            .cur_persist
            .0
            .saturating_add(delta.unsigned_abs())
            .min(limit);
    } else {
        let cost = delta.unsigned_abs();
        let from_persist = cost.min(old.cur_persist.0);
        new.cur_persist.0 -= from_persist;
        new.cur_temporary.0 = old.cur_temporary.0.saturating_sub(cost - from_persist);
        recovery.last_cost = now;
        world.entity_mut(player).insert(recovery);
    }

    trace!("stamina {delta:+} ({reason:?}) to {:?}", new.cur_persist);

    write(world, player, old, new);

    new.cur_persist
}

/// At zero stamina, drowns the team if the avatar is swimming or `force_zero_die` is set.
pub fn change_avatar_stamina(
    world: &mut World,
    player: Entity,
    avatar: Entity,
    delta: i32,
    reason: StaminaReason,
    force_zero_die: bool,
) -> StaminaValue {
    let after = change_stamina(world, player, delta, reason);

    let swimming = world
        .get::<StaminaMotion>(avatar)
        .is_some_and(|motion| is_swimming(motion.state));
    let left = world.get::<Stamina>(player).map(|stamina| {
        stamina
            .cur_persist
            .0
            .saturating_add(stamina.cur_temporary.0)
    });

    if (force_zero_die || swimming)
        && left == Some(0)
        && let Err(retcode) = all_avatar_die(world, player, HpReason::SubDrawn)
    {
        debug!("{player} ran out of stamina with no current avatar in a scene: {retcode:?}");
    }

    after
}

fn is_swimming(state: MotionState) -> bool {
    matches!(
        state,
        MotionState::SWIM_MOVE
            | MotionState::SWIM_IDLE
            | MotionState::SWIM_DASH
            | MotionState::SWIM_JUMP
    )
}

/// A GM write.
///
/// No cost or recovery sets the temporary stamina, so nothing clamps it.
pub fn set_temporary_stamina(world: &mut World, player: Entity, value: StaminaValue) {
    let Some(old) = world.get::<Stamina>(player).copied() else {
        return;
    };
    let new = Stamina { cur_temporary: value, ..old };
    write(world, player, old, new);
}

/// `StaminaLimitChanged`: keeps the limit and clamps `cur_persist`.
///
/// Skips a player already gone.
pub fn set_limit(world: &mut World, player: Entity, limit: StaminaValue) {
    let Ok(mut entity) = world.get_entity_mut(player) else {
        return;
    };

    let mut recovery = entity.entry::<StaminaRecovery>().or_default();
    recovery.get_mut().limit = limit;
    let old = *entity
        .entry::<Stamina>()
        .or_insert(Stamina { cur_persist: limit, cur_temporary: StaminaValue(0) })
        .get();

    let mut clamped = old;
    clamped.cur_persist = old.cur_persist.min(limit);
    write(world, player, old, clamped);
}

/// Writes the shared `Stamina` and sends the props that moved.
fn write(world: &mut World, player: Entity, old: Stamina, new: Stamina) {
    if old == new {
        return;
    }
    world.entity_mut(player).insert(new);

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let mut prop_map = BTreeMap::new();
    if old.cur_persist != new.cur_persist {
        prop_map.insert(
            PROP_CUR_PERSIST_STAMINA,
            prop(PROP_CUR_PERSIST_STAMINA, new.cur_persist),
        );
    }
    if old.cur_temporary != new.cur_temporary {
        prop_map.insert(
            PROP_CUR_TEMPORARY_STAMINA,
            prop(PROP_CUR_TEMPORARY_STAMINA, new.cur_temporary),
        );
    }

    let notify = PlayerPropNotify { prop_map, ..PlayerPropNotify::default() };
    send(world, Recipient::Player(uid), notify);
}

fn prop(prop_type: u32, value: StaminaValue) -> PropValue {
    let value = i64::from(value.0);
    PropValue {
        r#type: prop_type,
        val: value,
        value: Some(prop_value::Value::Ival(value)),
        ..PropValue::default()
    }
}

/// Points as the hundredths `Stamina` stores.
pub(super) fn hundredths(points: f32) -> i32 {
    (points * 100.0).round() as i32
}

/// The 200 ms timer: ticks every player's living current avatar.
pub(crate) fn stamina_tick(world: &mut World, _: Fired) {
    tick_players(world);
}

fn tick_players(world: &mut World) {
    let mut players =
        world.query_filtered::<(Entity, &ActiveTeam), (With<Stamina>, With<PlayerUid>)>();
    let current: Vec<(Entity, Entity)> = players
        .iter(world)
        .map(|(player, team)| (player, team.current))
        .collect();

    for (player, avatar) in current {
        tick_avatar(world, player, avatar);
    }
}

fn tick_avatar(world: &mut World, player: Entity, avatar: Entity) {
    let stopped = world.get::<TimerStopped>(avatar).is_some();
    if stopped || world.get::<InScene>(avatar).is_none() || !is_alive(world, avatar) {
        return;
    }

    let Some(state) = world.get::<Motion>(avatar).map(|motion| motion.state) else {
        return;
    };

    let costs = world
        .get_resource::<StaminaCosts>()
        .copied()
        .unwrap_or_default();
    let tick = STAMINA_TICK.as_secs_f32();
    dive::tick(world, player, state);

    match tick_kind(state) {
        TickKind::Fly => {
            change_stamina(
                world,
                player,
                -hundredths(costs.fly_per_second * tick),
                StaminaReason::Motion,
            );
        }
        TickKind::SwimDash => {
            let cost = hundredths(costs.swim_dash_per_second * tick);
            change_avatar_stamina(world, player, avatar, -cost, StaminaReason::Motion, false);
        }
        TickKind::Hold => {}
        TickKind::Recover => recover(world, player, avatar, &costs, tick),
    }

    let in_dash = world
        .get::<StaminaMotion>(avatar)
        .is_some_and(|motion| motion.in_dash);
    if in_dash {
        let slot = alert_slot(in_monster_alert(world, player));
        let cost = hundredths(costs.dash_per_second[slot] * tick);
        change_stamina(world, player, -cost, StaminaReason::Motion);
    }
}

/// Steps the driven vehicle, then recovers the avatar's stamina once the wait has passed.
fn recover(world: &mut World, player: Entity, avatar: Entity, costs: &StaminaCosts, tick: f32) {
    if let Some(vehicles) = world
        .get_resource::<StaminaHooks>()
        .and_then(|hooks| hooks.vehicles)
    {
        (vehicles.tick)(world, player, STAMINA_TICK);
    }

    let now = world.resource::<WallClock>().now();
    let last_cost = world
        .get::<StaminaRecovery>(player)
        .map_or(UnixMillis(0), |recovery| recovery.last_cost);
    if now > last_cost.saturating_add(costs.recover_wait) {
        let gain = hundredths(recover_speed(world, avatar) * tick);
        change_stamina(world, player, gain, StaminaReason::Recover);
    }
}

fn in_monster_alert(world: &World, player: Entity) -> bool {
    let hook = world
        .get_resource::<StaminaHooks>()
        .and_then(|hooks| hooks.in_monster_alert);
    hook.is_some_and(|in_alert| in_alert(world, player))
}

/// The index into an in-alert, out-of-alert cost pair.
fn alert_slot(in_alert: bool) -> usize {
    if in_alert { 0 } else { 1 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TickKind {
    Fly,
    SwimDash,
    /// Neither costs nor recovers on the timer.
    Hold,
    Recover,
}

pub(crate) fn tick_kind(state: MotionState) -> TickKind {
    match state {
        _ if is_gliding(state) => TickKind::Fly,
        MotionState::SWIM_DASH => TickKind::SwimDash,
        MotionState::DASH
        | MotionState::CLIMB
        | MotionState::CLIMB_JUMP
        | MotionState::DROP
        | MotionState::SWIM_MOVE
        | MotionState::SWIM_IDLE
        | MotionState::SWIM_JUMP
        | MotionState::SLIP
        | MotionState::JUMP_UP_WALL_FOR_STANDBY
        | MotionState::DANGER_DASH
        | MotionState::CROUCH_ROLL
        | MotionState::DASH_BEFORE_SHAKE => TickKind::Hold,
        _ => TickKind::Recover,
    }
}

fn recover_speed(world: &World, avatar: Entity) -> f32 {
    let Some(avatar_id) = world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id) else {
        return DEFAULT_RECOVER_SPEED;
    };
    world
        .get_resource::<GameData>()
        .and_then(|data| {
            data.0
                .avatar()
                .avatars
                .get(avatar_id)
                .map(|row| row.stamina_recover_speed)
        })
        .unwrap_or(DEFAULT_RECOVER_SPEED)
}

/// Dashing, or a jump whose first param says it is a dash jump.
pub(crate) fn is_in_dash(was: bool, motion: &MotionInfo) -> bool {
    match motion.state {
        MotionState::DASH | MotionState::DANGER_DASH => true,
        MotionState::JUMP => motion
            .params
            .first()
            .is_some_and(|param| param.x > 2.5 && param.x < 3.5),
        // 7.2 sends a vehicle landing as 84 where 3.4 sent `FALL_ON_GROUND`.
        MotionState::FALL_ON_GROUND
        | MotionState::VEHICLE_FALL_ON_GROUND
        | MotionState::NOTIFY
        | MotionState::LAND_SPEED => was,
        _ => false,
    }
}

/// What a motion change costs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MotionCost {
    /// Points, a negative one being a cost.
    pub delta: f32,
    pub last_sub: f32,
    /// The state kept.
    ///
    /// 0, `NOTIFY` and `LAND_SPEED` are seen but never kept.
    pub kept: MotionState,
}

/// `None` when the state did not change or the client forced a position.
pub(crate) fn motion_cost(
    prev: &StaminaMotion,
    next: MotionState,
    cur_points: f32,
    slope: f32,
    costs: &StaminaCosts,
    in_alert: bool,
) -> Option<MotionCost> {
    let transient = matches!(
        next,
        MotionState::NONE | MotionState::NOTIFY | MotionState::LAND_SPEED
    );
    let repeated = next == prev.state && next != MotionState::DASH_BEFORE_SHAKE;
    if next == MotionState::FORCE_SET_POS || repeated {
        return None;
    }

    let (sub, swimming) = motion_sub(prev, next, cur_points, slope, costs, in_alert);
    let from_land = matches!(
        prev.state,
        MotionState::WALK
            | MotionState::RUN
            | MotionState::DASH
            | MotionState::DANGER_DASH
            | MotionState::DASH_BEFORE_SHAKE
    );
    let add = if swimming && from_land && sub + costs.walk_to_swim > cur_points {
        costs.walk_to_swim
    } else {
        0.0
    };

    Some(MotionCost {
        delta: add - sub,
        last_sub: sub,
        kept: if transient { prev.state } else { next },
    })
}

/// The points entering `next` takes, and whether `next` is a swimming state.
fn motion_sub(
    prev: &StaminaMotion,
    next: MotionState,
    cur_points: f32,
    slope: f32,
    costs: &StaminaCosts,
    in_alert: bool,
) -> (f32, bool) {
    let mut swimming = false;
    let sub = match next {
        MotionState::CLIMB_JUMP => costs.climb_jump_cost(slope),
        MotionState::SWIM_MOVE | MotionState::SWIM_IDLE | MotionState::SWIM_JUMP => {
            swimming = true;
            match prev.state {
                MotionState::SWIM_DASH if costs.swim_dash > prev.last_sub => {
                    costs.swim_dash - prev.last_sub
                }
                _ => 0.0,
            }
        }
        MotionState::SWIM_DASH => {
            swimming = true;
            let cost = costs.swim_dash;
            if cost + 0.1 > cur_points {
                cur_points - 0.1
            } else {
                cost
            }
        }
        MotionState::CROUCH_ROLL => costs.crouch_roll,
        MotionState::DASH_BEFORE_SHAKE => costs.dash_start[alert_slot(in_alert)],
        _ => 0.0,
    };

    (sub, swimming)
}

/// Degrees between up and the back of an avatar at Unity euler `rot`.
pub(crate) fn slope_angle(rot: Vec3) -> f32 {
    let (pitch, yaw) = (rot.x.to_radians(), rot.y.to_radians());
    let back = Vec3::new(
        -yaw.sin() * pitch.cos(),
        pitch.sin(),
        -yaw.cos() * pitch.cos(),
    );
    let length = (back.x * back.x + back.y * back.y + back.z * back.z).sqrt();
    if length <= f32::EPSILON {
        return 0.0;
    }

    (back.y / length).clamp(-1.0, 1.0).acos().to_degrees()
}

/// `ENTITY_MOVE` handler after world-scene's: the dash flag and the motion change costs.
pub(crate) fn on_entity_move(
    world: &mut World,
    ctx: &InvokeCtx,
    entry: &mut CombatInvokeEntry,
) -> InvokeVerdict {
    let keep = InvokeVerdict::Forward { about: None };
    let CombatData::EntityMove(info) = &entry.combat_data else {
        return keep;
    };
    let Some(motion) = info.motion_info.as_ref() else {
        return keep;
    };
    let Some(avatar) = entity_by_id(world, ctx.scene, EntityId::from_raw(info.entity_id)) else {
        return keep;
    };

    let owned = world.get::<Avatar>(avatar).is_some()
        && owner_of(world, avatar).is_some_and(|(player, _)| player == ctx.player);
    if !owned {
        return keep;
    }

    apply_motion(world, ctx, avatar, motion, info.scene_time);

    keep
}

/// Reads what the world says about the avatar and prices the motion step.
fn read_motion_cost(
    world: &World,
    player: Entity,
    avatar: Entity,
    prev: &StaminaMotion,
    motion: &MotionInfo,
) -> Option<MotionCost> {
    let costs = world
        .get_resource::<StaminaCosts>()
        .copied()
        .unwrap_or_default();
    let cur_points = world.get::<Stamina>(player).map_or(0.0, |stamina| {
        (stamina.cur_persist.0 + stamina.cur_temporary.0) as f32 / 100.0
    });
    let rot = world
        .get::<Transform>(avatar)
        .map_or(Vec3::default(), |transform| transform.rot);
    let in_alert = in_monster_alert(world, player);

    motion_cost(
        prev,
        motion.state,
        cur_points,
        slope_angle(rot),
        &costs,
        in_alert,
    )
}

/// Stores the avatar's new motion state, announces a change and charges its cost.
fn apply_motion(
    world: &mut World,
    ctx: &InvokeCtx,
    avatar: Entity,
    motion: &MotionInfo,
    scene_time: u32,
) {
    let prev = world
        .get::<StaminaMotion>(avatar)
        .copied()
        .unwrap_or_default();
    let mut next = StaminaMotion { in_dash: is_in_dash(prev.in_dash, motion), ..prev };

    let cost = read_motion_cost(world, ctx.player, avatar, &prev, motion);
    if let Some(cost) = cost {
        next.state = cost.kept;
        next.last_sub = cost.last_sub;
    }

    let left = next.state != prev.state;
    if left {
        next.changed_ms = scene_time;
        dive::enter_state(world, ctx.player, next.state);
    }
    world.entity_mut(avatar).insert(next);

    if cost.is_some() {
        let held = scene_time.checked_sub(prev.changed_ms).filter(|_| left);
        let changed = AvatarMotionChanged {
            player: ctx.player,
            avatar,
            sent: motion.state,
            from: prev.state,
            to: next.state,
            in_dash: next.in_dash,
            held: held.map(|ms| Duration::from_millis(u64::from(ms))),
        };
        emit(world, changed);
    }

    // Charges even a zero cost: it runs the drown check, after the new state is kept.
    if let Some(cost) = cost {
        let delta = hundredths(cost.delta);
        change_avatar_stamina(
            world,
            ctx.player,
            avatar,
            delta,
            StaminaReason::Motion,
            false,
        );
    }
}

/// Charges one climbing or swimming step of the current avatar.
pub(crate) fn on_stamina_step(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SceneAvatarStaminaStepReq,
) -> SceneAvatarStaminaStepRsp {
    let rsp = |retcode: Retcode| SceneAvatarStaminaStepRsp {
        rot: req.rot.clone(),
        use_client_rot: req.use_client_rot,
        retcode: retcode.0,
        ..SceneAvatarStaminaStepRsp::default()
    };
    let client_rot = req.rot.as_ref().map(from_vector);
    if client_rot.is_some_and(|rot| !(rot.x.is_finite() && rot.y.is_finite() && rot.z.is_finite()))
    {
        return rsp(Retcode::FAIL);
    }

    let Some(avatar) = world.get::<ActiveTeam>(ctx.player).map(|team| team.current) else {
        return rsp(Retcode::FAIL);
    };

    if !is_alive(world, avatar) {
        return rsp(Retcode::AVATAR_NOT_ALIVE);
    }

    if world.get::<InScene>(avatar).is_none() {
        return rsp(Retcode::AVATAR_NOT_ON_SCENE);
    }

    let client_rot = client_rot.filter(|_| req.use_client_rot);
    let cost = step_cost(world, avatar, client_rot);
    change_avatar_stamina(
        world,
        ctx.player,
        avatar,
        -hundredths(cost),
        StaminaReason::Motion,
        false,
    );

    rsp(Retcode::SUCC)
}

/// The points of one step in the avatar's motion state, on the client's rotation when given.
fn step_cost(world: &World, avatar: Entity, client_rot: Option<Vec3>) -> f32 {
    let costs = world
        .get_resource::<StaminaCosts>()
        .copied()
        .unwrap_or_default();
    let state = world
        .get::<Motion>(avatar)
        .map_or(MotionState::NONE, |motion| motion.state);
    let own_rot = world
        .get::<Transform>(avatar)
        .map_or(Vec3::default(), |transform| transform.rot);
    let rot = client_rot.unwrap_or(own_rot);

    match state {
        MotionState::CLIMB => costs.climb_cost(slope_angle(rot)),
        MotionState::SWIM_MOVE | MotionState::SWIM_IDLE | MotionState::SWIM_JUMP => costs.swim,
        _ => 0.0,
    }
}

/// Runtime only, on an avatar: its stamina timer stays off until it enters a scene again.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct TimerStopped;

/// `InfoHooks::avatar_left`: resets the motion state to standby.
pub(crate) fn clear_motion_state(world: &mut World, avatar: Entity) {
    if let Some(mut kept) = world.get_mut::<StaminaMotion>(avatar) {
        kept.state = MotionState::STANDBY;
        kept.in_dash = false;
    }

    if let Some(mut motion) = world.get_mut::<Motion>(avatar) {
        motion.state = MotionState::STANDBY;
    }
}

/// `InfoHooks::avatar_entered`: restarts the stamina timer on scene entry.
pub(crate) fn restart_timer(world: &mut World, avatar: Entity) {
    world.entity_mut(avatar).remove::<TimerStopped>();
}

/// Does the leave-scene work for the current avatar on disconnect.
///
/// The hold keeps it in the scene.
pub fn on_disconnect(world: &mut World, uid: Uid) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    let Some(avatar) = world.get::<ActiveTeam>(player).map(|team| team.current) else {
        return;
    };

    clear_motion_state(world, avatar);
    crate::invoke::chair::on_avatar_left(world, avatar);
    world.entity_mut(avatar).insert(TimerStopped);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        self, AvatarLifeStateChangeNotify, EntityMoveInfo, LifeStateChangeNotify, Vector,
    };
    use open_shen_resources::ConstValueRow;
    use open_shen_types::{FightProp, Guid, LifeState, PeerId, PlayerDieType};

    use super::*;
    use crate::life::Life;
    use crate::life::kill::LastDeath;
    use crate::props::FightProps;
    use crate::props::testing::with_base;
    use crate::testing::{OWNER, Scene};

    fn stamina(persist: u32, temporary: u32) -> Stamina {
        Stamina {
            cur_persist: StaminaValue(persist),
            cur_temporary: StaminaValue(temporary),
        }
    }

    /// The owner with stamina, its limit, and its current avatar `CLIMB`ing or standing.
    fn player(scene: &mut Scene, start: Stamina, limit: u32) -> Entity {
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
        let player = scene.player;
        let team = ActiveTeam { avatars: vec![avatar], current: avatar };
        let recovery = StaminaRecovery {
            last_cost: UnixMillis(0),
            limit: StaminaValue(limit),
        };
        scene
            .world
            .entity_mut(player)
            .insert((start, recovery, team));
        scene
            .world
            .entity_mut(avatar)
            .insert(motion(MotionState::STANDBY));

        avatar
    }

    fn motion(state: MotionState) -> Motion {
        Motion {
            state,
            speed: Vec3::default(),
            last_scene_time_ms: 0,
            last_reliable_seq: 0,
        }
    }

    fn now(scene: &Scene) -> UnixMillis {
        scene.world.resource::<WallClock>().now()
    }

    fn advance(scene: &mut Scene, by: Duration) {
        let later = now(scene).saturating_add(by);
        scene.world.resource_mut::<WallClock>().set(later);
    }

    fn tick(scene: &mut Scene) {
        advance(scene, STAMINA_TICK);
        tick_players(&mut scene.world);
    }

    fn current(scene: &Scene) -> Stamina {
        *scene.world.get::<Stamina>(scene.player).unwrap()
    }

    #[test]
    fn a_cost_takes_persist_first_then_temporary() {
        let mut scene = Scene::new();
        player(&mut scene, stamina(1_000, 500), 10_000);
        change_stamina(
            &mut scene.world,
            scene.player,
            -1_200,
            StaminaReason::Ability,
        );

        assert_eq!(current(&scene), stamina(0, 300));
    }

    #[test]
    fn stamina_never_exceeds_the_limit() {
        let mut scene = Scene::new();
        player(&mut scene, stamina(9_900, 0), 10_000);
        let after = change_stamina(&mut scene.world, scene.player, 500, StaminaReason::ItemUse);

        assert_eq!(after, StaminaValue(10_000));
    }

    #[test]
    fn stamina_never_goes_below_zero() {
        let mut scene = Scene::new();
        player(&mut scene, stamina(100, 0), 10_000);
        change_stamina(
            &mut scene.world,
            scene.player,
            -5_000,
            StaminaReason::Motion,
        );

        assert_eq!(current(&scene), stamina(0, 0));
    }

    #[test]
    fn a_change_sends_only_the_props_that_moved() {
        let mut scene = Scene::new();
        player(&mut scene, stamina(1_000, 0), 10_000);

        change_stamina(&mut scene.world, scene.player, -300, StaminaReason::Motion);

        let [(to, notify)] = scene.sent::<PlayerPropNotify>().try_into().unwrap();
        assert_eq!(to, Recipient::Player(OWNER));
        let props: Vec<(u32, i64)> = notify
            .prop_map
            .iter()
            .map(|(id, value)| (*id, value.val))
            .collect();
        assert_eq!(props, [(PROP_CUR_PERSIST_STAMINA, 700)]);
    }

    #[test]
    fn a_lower_limit_clamps_cur_persist() {
        let mut scene = Scene::new();
        player(&mut scene, stamina(12_000, 0), 15_000);

        set_limit(&mut scene.world, scene.player, StaminaValue(10_000));

        assert_eq!(current(&scene), stamina(10_000, 0));
        let recovery = scene.world.get::<StaminaRecovery>(scene.player).unwrap();
        assert_eq!(recovery.limit, StaminaValue(10_000));
    }

    #[test]
    fn a_limit_for_a_player_without_stamina_starts_it_full() {
        let mut scene = Scene::new();
        set_limit(&mut scene.world, scene.player, StaminaValue(10_000));

        assert_eq!(current(&scene), stamina(10_000, 0));
    }

    #[test]
    fn stamina_does_not_recover_before_the_wait() {
        let mut scene = Scene::new();
        player(&mut scene, stamina(5_000, 0), 10_000);
        change_stamina(
            &mut scene.world,
            scene.player,
            -1_000,
            StaminaReason::Motion,
        );

        for _ in 0..7 {
            tick(&mut scene);
        }
        assert_eq!(current(&scene), stamina(4_000, 0));

        tick(&mut scene);
        assert_eq!(current(&scene), stamina(4_500, 0));
    }

    #[test]
    fn a_dead_current_avatar_neither_recovers_nor_drains() {
        let mut scene = Scene::new();
        let avatar = player(&mut scene, stamina(5_000, 0), 10_000);
        scene.world.get_mut::<Life>(avatar).unwrap().state = LifeState::Dead;
        advance(&mut scene, Duration::from_secs(5));

        tick(&mut scene);
        assert_eq!(current(&scene), stamina(5_000, 0));

        let dashing = StaminaMotion {
            state: MotionState::DASH,
            in_dash: true,
            last_sub: 0.0,
            changed_ms: 0,
        };
        scene
            .world
            .entity_mut(avatar)
            .insert((motion(MotionState::DASH), dashing));
        tick(&mut scene);
        assert_eq!(current(&scene), stamina(5_000, 0));
    }

    #[test]
    fn dashing_costs_the_dash_rate_and_holds_recovery() {
        let mut scene = Scene::new();
        let avatar = player(&mut scene, stamina(5_000, 0), 10_000);
        let dashing = StaminaMotion {
            state: MotionState::DASH,
            in_dash: true,
            last_sub: 0.0,
            changed_ms: 0,
        };
        scene
            .world
            .entity_mut(avatar)
            .insert((motion(MotionState::DASH), dashing));

        tick(&mut scene);

        assert_eq!(current(&scene), stamina(5_000 - 360, 0));
    }

    fn dash(scene: &mut Scene, avatar: Entity) {
        let dashing = StaminaMotion {
            state: MotionState::DASH,
            in_dash: true,
            last_sub: 18.0,
            changed_ms: 0,
        };
        scene
            .world
            .entity_mut(avatar)
            .insert((motion(MotionState::DASH), dashing));
    }

    fn standing(scene: &Scene, avatar: Entity) -> (StaminaMotion, MotionState) {
        let kept = *scene.world.get::<StaminaMotion>(avatar).unwrap();
        let sent = scene.world.get::<Motion>(avatar).unwrap().state;

        (kept, sent)
    }

    #[test]
    fn an_avatar_leaving_the_scene_stands_and_stops_dashing() {
        let mut scene = Scene::new();
        let avatar = player(&mut scene, stamina(5_000, 0), 10_000);
        dash(&mut scene, avatar);

        clear_motion_state(&mut scene.world, avatar);

        let cleared = StaminaMotion {
            state: MotionState::STANDBY,
            in_dash: false,
            last_sub: 18.0,
            changed_ms: 0,
        };
        assert_eq!(standing(&scene, avatar), (cleared, MotionState::STANDBY));
        tick(&mut scene);
        assert_eq!(current(&scene), stamina(5_500, 0));
    }

    #[test]
    fn a_disconnect_stops_the_dash_drain_and_recovery_until_the_avatar_enters_again() {
        let mut scene = Scene::new();
        let avatar = player(&mut scene, stamina(5_000, 0), 10_000);
        dash(&mut scene, avatar);

        on_disconnect(&mut scene.world, OWNER);
        for _ in 0..20 {
            tick(&mut scene);
        }
        assert_eq!(current(&scene), stamina(5_000, 0));
        let (kept, sent) = standing(&scene, avatar);
        assert_eq!(
            (kept.state, kept.in_dash, sent),
            (MotionState::STANDBY, false, MotionState::STANDBY)
        );

        restart_timer(&mut scene.world, avatar);
        tick(&mut scene);
        assert_eq!(current(&scene), stamina(5_500, 0));
    }

    #[derive(Component)]
    struct Alerted;

    #[derive(Component, Default)]
    struct VehicleTicks(u32);

    fn count_vehicle_tick(world: &mut World, player: Entity, _: Duration) {
        world
            .entity_mut(player)
            .entry::<VehicleTicks>()
            .or_default()
            .into_mut()
            .0 += 1;
    }

    #[test]
    fn the_timer_ticks_the_driven_vehicle_only_where_the_avatar_would_recover() {
        let mut scene = Scene::new();
        let avatar = player(&mut scene, stamina(5_000, 0), 10_000);
        let hooks = VehicleStaminaHooks {
            tick: count_vehicle_tick,
            max: |_, _| None,
            change: |_, _, _| {},
        };
        scene
            .world
            .insert_resource(StaminaHooks { vehicles: Some(hooks), ..StaminaHooks::default() });

        tick(&mut scene);
        scene
            .world
            .entity_mut(avatar)
            .insert(motion(MotionState::CLIMB));
        tick(&mut scene);

        let ticks = scene
            .world
            .get::<VehicleTicks>(scene.player)
            .map_or(0, |ticks| ticks.0);
        assert_eq!(ticks, 1);
    }

    /// Unequal alert pairs, unlike 7.2's, and a hook that reads `Alerted` off the player.
    fn alert_costs(scene: &mut Scene) {
        let costs = StaminaCosts {
            dash_per_second: [30.0, 18.0],
            dash_start: [40.0, 18.0],
            ..StaminaCosts::default()
        };
        scene.world.insert_resource(costs);
        scene.world.insert_resource(StaminaHooks {
            in_monster_alert: Some(|world, player| world.get::<Alerted>(player).is_some()),
            ..StaminaHooks::default()
        });
        scene.world.entity_mut(scene.player).insert(Alerted);
    }

    #[test]
    fn dashing_in_a_monsters_alert_costs_the_alert_rate() {
        let mut scene = Scene::new();
        let avatar = player(&mut scene, stamina(5_000, 0), 10_000);
        alert_costs(&mut scene);
        let dashing = StaminaMotion {
            state: MotionState::DASH,
            in_dash: true,
            last_sub: 0.0,
            changed_ms: 0,
        };
        scene
            .world
            .entity_mut(avatar)
            .insert((motion(MotionState::DASH), dashing));

        tick(&mut scene);
        assert_eq!(current(&scene), stamina(5_000 - 600, 0));

        scene.world.entity_mut(scene.player).remove::<Alerted>();
        tick(&mut scene);
        assert_eq!(current(&scene), stamina(5_000 - 600 - 360, 0));
    }

    fn move_to(scene: &mut Scene, avatar: Entity, state: MotionState) {
        move_at(scene, avatar, state, 0);
    }

    fn move_at(scene: &mut Scene, avatar: Entity, state: MotionState, scene_time: u32) {
        let mut entry = CombatInvokeEntry {
            combat_data: CombatData::EntityMove(EntityMoveInfo {
                entity_id: scene.entity_id(avatar),
                motion_info: Some(MotionInfo { state, ..MotionInfo::default() }),
                scene_time,
                ..EntityMoveInfo::default()
            }),
            ..CombatInvokeEntry::default()
        };
        let ctx = InvokeCtx {
            uid: OWNER,
            player: scene.player,
            scene: scene.scene,
            peer: PeerId(1),
        };
        on_entity_move(&mut scene.world, &ctx, &mut entry);
    }

    #[test]
    fn a_dash_start_costs_the_slot_of_the_alert() {
        let mut scene = Scene::new();
        let avatar = player(&mut scene, stamina(10_000, 0), 10_000);
        alert_costs(&mut scene);

        move_to(&mut scene, avatar, MotionState::DASH_BEFORE_SHAKE);
        assert_eq!(current(&scene), stamina(10_000 - 4_000, 0));

        scene.world.entity_mut(scene.player).remove::<Alerted>();
        move_to(&mut scene, avatar, MotionState::DASH_BEFORE_SHAKE);
        assert_eq!(current(&scene), stamina(10_000 - 4_000 - 1_800, 0));
    }

    #[test]
    fn an_accepted_motion_change_tells_the_watchers_and_a_repeat_does_not() {
        let mut scene = Scene::new();
        let avatar = player(&mut scene, stamina(10_000, 0), 10_000);
        scene.events::<AvatarMotionChanged>();

        move_to(&mut scene, avatar, MotionState::DASH);
        move_to(&mut scene, avatar, MotionState::DASH);

        let changed = AvatarMotionChanged {
            player: scene.player,
            avatar,
            sent: MotionState::DASH,
            from: MotionState::NONE,
            to: MotionState::DASH,
            in_dash: true,
            held: Some(Duration::ZERO),
        };
        assert_eq!(scene.events::<AvatarMotionChanged>(), [changed]);
    }

    #[test]
    fn a_change_tells_how_long_the_state_it_left_was_kept_by_the_scene_clock() {
        let mut scene = Scene::new();
        let avatar = player(&mut scene, stamina(10_000, 0), 10_000);
        let held = |scene: &mut Scene| {
            let events = scene.events::<AvatarMotionChanged>();
            events
                .iter()
                .map(|changed| changed.held)
                .collect::<Vec<_>>()
        };

        move_at(&mut scene, avatar, MotionState::SKIFF_DASH, 1_000);
        scene.events::<AvatarMotionChanged>();
        move_at(&mut scene, avatar, MotionState::NONE, 9_000);
        move_at(&mut scene, avatar, MotionState::SKIFF_NORMAL, 16_500);
        assert_eq!(
            held(&mut scene),
            [None, Some(Duration::from_millis(15_500))]
        );
        move_at(&mut scene, avatar, MotionState::SKIFF_DASH, 10_000);

        assert_eq!(held(&mut scene), [None]);
    }

    #[test]
    fn flying_costs_the_fly_rate() {
        let mut scene = Scene::new();
        let avatar = player(&mut scene, stamina(5_000, 0), 10_000);
        scene
            .world
            .entity_mut(avatar)
            .insert(motion(MotionState::FLY));

        tick(&mut scene);

        assert_eq!(current(&scene), stamina(5_000 - 60, 0));
    }

    #[test]
    fn the_7_2_split_glide_states_tick_as_flying() {
        for state in [
            MotionState::FLY_IDLE,
            MotionState::FLY_SLOW,
            MotionState::FLY_FAST,
        ] {
            assert_eq!(tick_kind(state), TickKind::Fly, "{state:?}");
        }
    }

    #[test]
    fn climbing_holds_the_timer_and_a_step_pays_the_slope_cost() {
        let mut scene = Scene::new();
        let avatar = player(&mut scene, stamina(5_000, 0), 10_000);
        scene
            .world
            .entity_mut(avatar)
            .insert(motion(MotionState::CLIMB));
        tick(&mut scene);
        assert_eq!(current(&scene), stamina(5_000, 0));

        let ctx = HandlerCtx {
            uid: OWNER,
            player: scene.player,
            client_seq: Default::default(),
            sent_ms: None,
        };
        let req = SceneAvatarStaminaStepReq {
            rot: Some(Vector { x: -40.0, y: 0.0, z: 0.0, ..Vector::default() }),
            use_client_rot: true,
            ..SceneAvatarStaminaStepReq::default()
        };
        let rsp = on_stamina_step(&mut scene.world, &ctx, req);

        assert_eq!(rsp.retcode, 0);
        let costs = StaminaCosts::default();
        let cost = hundredths(costs.climb_cost(slope_angle(Vec3::new(-40.0, 0.0, 0.0))));
        assert_eq!(current(&scene), stamina(5_000 - cost as u32, 0));
    }

    /// Two field avatars, the current one in `state` for both the scene and the stamina motion.
    fn team_in(scene: &mut Scene, state: MotionState, start: Stamina) -> [Entity; 2] {
        let current = player(scene, start, 10_000);
        let guid = Guid::new(OWNER, 8);
        let other = scene.avatar_with(guid, with_base(&[(FightProp::BaseHp, 100.0)]));
        scene.field(current, 0);
        scene.field(other, 1);

        let kept = StaminaMotion { state, ..StaminaMotion::default() };
        scene
            .world
            .entity_mut(current)
            .insert((motion(state), kept));

        [current, other]
    }

    fn step(scene: &mut Scene) {
        let ctx = HandlerCtx {
            uid: OWNER,
            player: scene.player,
            client_seq: Default::default(),
            sent_ms: None,
        };
        let req = SceneAvatarStaminaStepReq::default();
        on_stamina_step(&mut scene.world, &ctx, req);
    }

    fn life(scene: &Scene, avatar: Entity) -> LifeState {
        scene.world.get::<Life>(avatar).unwrap().state
    }

    #[test]
    fn stamina_running_out_while_swimming_drowns_every_field_avatar() {
        let mut scene = Scene::new();
        let [fielded, other] = team_in(&mut scene, MotionState::SWIM_MOVE, stamina(300, 100));
        scene.show(fielded);
        scene.show(other);

        step(&mut scene);

        assert_eq!(current(&scene), stamina(0, 0));
        for avatar in [fielded, other] {
            let life = scene.world.get::<Life>(avatar).unwrap();
            assert_eq!(life.state, LifeState::Dead);
            assert_eq!(life.die_type, PlayerDieType::Drawn);
            let hp = scene.world.get::<FightProps>(avatar).unwrap().cur_hp();
            assert_eq!(hp, 100.0);
        }
        let shown = scene.sent::<LifeStateChangeNotify>();
        assert_eq!(shown.len(), 2);
        assert!(
            shown
                .iter()
                .all(|(_, notify)| notify.die_type == game::PlayerDieType::DRAWN)
        );
        let owned = scene.sent::<AvatarLifeStateChangeNotify>();
        assert_eq!(owned.len(), 2);
        assert!(
            owned
                .iter()
                .all(|(_, notify)| notify.die_type == game::PlayerDieType::DRAWN)
        );
        let last = scene.world.get::<LastDeath>(scene.player).unwrap();
        assert_eq!(last.die_type, PlayerDieType::Drawn);
        let kept = scene.world.get::<StaminaMotion>(fielded).unwrap();
        assert_eq!(kept.state, MotionState::STANDBY);
    }

    #[test]
    fn stamina_running_out_on_land_kills_nobody() {
        let mut scene = Scene::new();
        let [fielded, other] = team_in(&mut scene, MotionState::CLIMB, stamina(50, 0));

        step(&mut scene);

        assert_eq!(current(&scene), stamina(0, 0));
        assert_eq!(life(&scene, fielded), LifeState::Alive);
        assert_eq!(life(&scene, other), LifeState::Alive);
    }

    #[test]
    fn a_forced_zero_die_cost_drowns_the_team_on_land() {
        let mut scene = Scene::new();
        let [fielded, other] = team_in(&mut scene, MotionState::CLIMB, stamina(50, 0));

        let player = scene.player;
        change_avatar_stamina(
            &mut scene.world,
            player,
            fielded,
            -50,
            StaminaReason::Motion,
            true,
        );

        assert_eq!(life(&scene, fielded), LifeState::Dead);
        assert_eq!(life(&scene, other), LifeState::Dead);
    }

    #[test]
    fn swimming_in_with_no_stamina_drowns_at_once() {
        let mut scene = Scene::new();
        let [fielded, _] = team_in(&mut scene, MotionState::FLY, stamina(0, 0));
        move_to(&mut scene, fielded, MotionState::SWIM_IDLE);

        assert_eq!(life(&scene, fielded), LifeState::Dead);
    }

    #[test]
    fn the_climb_cost_follows_the_7_2_formula() {
        let costs = StaminaCosts::default();

        assert!((costs.climb_cost(50.0) - 0.8).abs() < 1e-6);
        assert!((costs.climb_cost(140.0) - 2.0).abs() < 1e-6);
        let at_100 = 0.8 + 0.002 * 50.0 + 0.00016 * 2500.0;
        assert!((costs.climb_cost(100.0) - at_100).abs() < 1e-5);
        assert_eq!(costs.climb_jump_cost(50.0), 20.0);
        assert!((costs.climb_jump_cost(100.0) - 26.0).abs() < 1e-5);
    }

    #[test]
    fn the_slope_of_an_upright_avatar_is_ninety_degrees() {
        assert!((slope_angle(Vec3::new(0.0, 45.0, 0.0)) - 90.0).abs() < 1e-3);
        assert!((slope_angle(Vec3::new(-30.0, 0.0, 0.0)) - 120.0).abs() < 1e-3);
        assert!((slope_angle(Vec3::new(30.0, 0.0, 0.0)) - 60.0).abs() < 1e-3);
    }

    #[test]
    fn the_dash_flag_follows_the_motion_state() {
        let info = |state, param: Option<f32>| MotionInfo {
            state,
            params: param
                .map(|x| Vector { x, ..Vector::default() })
                .into_iter()
                .collect(),
            ..MotionInfo::default()
        };

        assert!(is_in_dash(false, &info(MotionState::DASH, None)));
        assert!(is_in_dash(false, &info(MotionState::JUMP, Some(3.0))));
        assert!(!is_in_dash(true, &info(MotionState::JUMP, Some(1.0))));
        assert!(is_in_dash(true, &info(MotionState::LAND_SPEED, None)));
        assert!(is_in_dash(
            true,
            &info(MotionState::VEHICLE_FALL_ON_GROUND, None)
        ));
        assert!(!is_in_dash(true, &info(MotionState::RUN, None)));
    }

    #[test]
    fn motion_changes_cost_by_the_state_entered() {
        let costs = StaminaCosts::default();
        let from = |state| StaminaMotion { state, ..StaminaMotion::default() };

        let roll = motion_cost(
            &from(MotionState::RUN),
            MotionState::CROUCH_ROLL,
            100.0,
            90.0,
            &costs,
            false,
        );
        assert_eq!(roll.map(|cost| cost.delta), Some(-50.0));
        let same = motion_cost(
            &from(MotionState::RUN),
            MotionState::RUN,
            100.0,
            90.0,
            &costs,
            false,
        );
        assert_eq!(same, None);
        let shake = from(MotionState::DASH_BEFORE_SHAKE);
        let again = motion_cost(
            &shake,
            MotionState::DASH_BEFORE_SHAKE,
            100.0,
            90.0,
            &costs,
            false,
        );
        assert_eq!(again.map(|cost| cost.delta), Some(-18.0));
        let land = motion_cost(
            &from(MotionState::RUN),
            MotionState::LAND_SPEED,
            100.0,
            90.0,
            &costs,
            false,
        );
        assert_eq!(land.map(|cost| cost.kept), Some(MotionState::RUN));
    }

    #[test]
    fn diving_in_with_little_stamina_gives_the_walk_to_swim_bonus() {
        let costs = StaminaCosts::default();
        let running = StaminaMotion {
            state: MotionState::RUN,
            ..StaminaMotion::default()
        };

        let low = motion_cost(&running, MotionState::SWIM_MOVE, 5.0, 90.0, &costs, false).unwrap();
        assert_eq!(low.delta, 10.0);
        let high =
            motion_cost(&running, MotionState::SWIM_MOVE, 50.0, 90.0, &costs, false).unwrap();
        assert_eq!(high.delta, 0.0);
    }

    #[test]
    fn stamina_costs_parse_from_the_7_2_constants() {
        let rows = [
            ("CONST_VALUE_DASH_COST_STAMINA", vec!["18", "18"]),
            ("CONST_VALUE_DASH_BS_COST_STAMINA", vec!["18", "18"]),
            (
                "CONST_VALUE_CLIMB_COST_STAMINA_FORMULA",
                vec!["0.8", "0.002", "0.00016", "0.8", "2", ""],
            ),
            (
                "CONST_VALUE_CLIMB_JUMP_COST_STAMINA_FORMULA",
                vec!["20", "0.12", "20", "30", "", ""],
            ),
            ("CONST_VALUE_SWIM_COST_STAMINA", vec!["4"]),
            ("CONST_VALUE_SWIM_DASH_COST_STAMINA", vec!["1"]),
            (
                "CONST_VALUE_SWIM_DASH_COST_STAMINA_PER_SECOND",
                vec!["10.2"],
            ),
            ("CONST_VALUE_FLY_COST_STAMINA", vec!["3"]),
            ("CONST_VALUE_CROUCH_ROLL_COST_STAMINA", vec!["50"]),
            ("CONST_VALUE_WALK_TO_SWIM_ADD_STAMINA", vec!["10"]),
            ("CONST_VALUE_STAMINA_RECOVER_WAIT_TIME", vec!["1.5"]),
        ];
        let rows = rows
            .into_iter()
            .map(|(name, slots)| ConstValueRow {
                name: name.to_owned(),
                value: slots.into_iter().map(str::to_owned).collect(),
            })
            .collect();
        let consts = ConstValues::from_rows("ConstValueExcelConfigData.json", rows).unwrap();

        assert_eq!(
            StaminaCosts::from_consts(&consts),
            Some(StaminaCosts::default())
        );
        assert_eq!(StaminaCosts::from_consts(&ConstValues::default()), None);
    }
}
