//! Platforms on routes: start, stop, route changes, and the server's simulation of their routes.

pub(crate) mod rotation;
pub(crate) mod route;

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::{GadgetScript, ScriptEvent};
use open_shen_proto::game::{
    MathQuaternion, MovingPlatformType, PlatformChangeRouteNotify, PlatformInfo,
    PlatformStartRouteNotify, PlatformStopRouteNotify, Route, RoutePoint,
    UpdateAbilityCreatedMovingPlatformNotify, route_point,
    update_ability_created_moving_platform_notify::OpType,
};
use open_shen_resources::{PlatformPoint, ResourcePack, SceneRouteType};
use open_shen_types::{EntityId, GadgetId, SceneId, Uid, Vec3};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::aoi::{SceneSight, viewers_of};
use open_shen_world_scene::authority::Authority;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::peer::peer_of;
use open_shen_world_scene::scene::SceneRoot;
use tracing::{debug, warn};

use crate::error::GadgetError;
use crate::gadget::Gadget;
use crate::gadget::consts::GadgetType;
use crate::platform::route::{Pose, SimRoute, Simulated, next_check_ms, simulate, temp_delay_ms};
use crate::snezhnaya_train::curve;

/// The most points a route holds.
const MAX_ROUTE_POINTS: usize = 1000;

/// The lone route point of a rotation.
const ROTATION_POINT_ID: u32 = 1;
const ROTATION_ARRIVE_RANGE: f32 = 2.0;

/// The moving platform types `USE_CONFIG`, `ROUTE` and `ABILITY`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformKind {
    Config,
    PointArray,
    /// `CreateMovingPlatform`'s.
    ///
    /// Routed by its config's `move.route`, not read here.
    Ability,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformRun {
    Stopped,
    Running,
}

/// A `StartPlatform` call that set a stopped platform moving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlatformStarted {
    pub gadget: Entity,
    pub gadget_id: GadgetId,
}

impl Event for PlatformStarted {}

/// The `RouteType` Lua table and `Route.route_type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteType {
    OneWay,
    Reciprocate,
    Loop,
}

impl RouteType {
    pub const fn from_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(Self::OneWay),
            1 => Some(Self::Reciprocate),
            2 => Some(Self::Loop),
            _ => None,
        }
    }

    pub const fn code(self) -> u32 {
        match self {
            Self::OneWay => 0,
            Self::Reciprocate => 1,
            Self::Loop => 2,
        }
    }

    const fn scene_kind(self) -> SceneRouteType {
        match self {
            Self::OneWay => SceneRouteType::OneWay,
            Self::Reciprocate => SceneRouteType::Reciprocate,
            Self::Loop => SceneRouteType::Loop,
        }
    }
}

#[derive(Component, Clone, Debug, PartialEq)]
pub struct Platform {
    pub kind: PlatformKind,
    /// The scene route a `Config` platform follows.
    ///
    /// 0 is none.
    pub route_id: u32,
    pub start_route: bool,
    pub run: PlatformRun,
    /// The last point reached.
    pub start_index: i32,
    /// Since leaving `start_index`.
    pub route_time_ms: u32,
    pub start_scene_ms: u32,
    pub last_update_ms: u32,
    pub temp_start_ms: u32,
    /// The position where the current leg began.
    pub from: Vec3,
    pub from_rot: Vec3,
    /// The point array point last reached, 0 before any.
    pub point_id: u32,
    pub first_trigger_remains: bool,
    pub stop_scene_ms: u32,
    pub point_array: Option<PointArrayRoute>,
    pub entered_sight: bool,
    pub reach_timer: Option<TimerId>,
    /// An ability platform waits for its authority to stand on it.
    pub active: bool,
}

/// The `RouteRecordMode` Lua table: which point is saved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecordMode {
    /// The point last reached.
    #[default]
    None,
    /// The array's last point.
    Prereach,
    /// The array's first point.
    Reach,
}

impl RecordMode {
    /// The point last reached is saved for any code but these two.
    pub const fn from_code(code: i64) -> Self {
        match code {
            1 => Self::Prereach,
            2 => Self::Reach,
            _ => Self::None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PointArrayRoute {
    pub point_array_id: u32,
    pub route: Route,
    pub record_mode: RecordMode,
    pub(crate) sim: SimRoute,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PointArraySetup {
    pub point_array_id: u32,
    pub point_ids: Vec<u32>,
    pub route_type: RouteType,
    pub turn_mode: bool,
    /// Sent with a monster route only.
    ///
    /// A platform's route has no field for it.
    pub speed_level: u32,
    pub arrive_range: f32,
    pub record_mode: RecordMode,
}

/// Offsets of an `Ability` platform.
///
/// `rot` is None for the identity.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct PlatformOffset {
    pub pos: Vec3,
    pub rot: Option<Vec3>,
}

/// A saved platform.
///
/// On the entity only until its spawn.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlatformPart {
    /// 0 keeps the script's route, index and run state.
    pub route_id: u32,
    pub start_index: i32,
    pub run: PlatformRun,
    pub point_id: u32,
}

impl Platform {
    /// Picks the platform for a script: `is_use_point_array` first, then the excel type.
    pub(crate) fn for_script(kind: GadgetType, script: &GadgetScript) -> Option<Self> {
        let kind = if script.is_use_point_array {
            PlatformKind::PointArray
        } else if kind == GadgetType::Platform {
            PlatformKind::Config
        } else {
            return None;
        };

        Some(Self {
            kind,
            route_id: script.route_id.unwrap_or(0),
            start_route: script.start_route,
            run: match script.flow_platform {
                Some(flow) if flow.is_started => PlatformRun::Running,
                _ => PlatformRun::Stopped,
            },
            start_index: script.flow_platform.map_or(0, |flow| flow.route_index),
            route_time_ms: 0,
            start_scene_ms: 0,
            last_update_ms: 0,
            temp_start_ms: 0,
            from: script.pos,
            from_rot: script.rot,
            point_id: 0,
            first_trigger_remains: true,
            stop_scene_ms: 0,
            point_array: None,
            entered_sight: false,
            reach_timer: None,
            active: true,
        })
    }

    /// A platform that is stopped, with no route.
    pub(crate) fn ability(at: Vec3, rot: Vec3) -> Self {
        Self {
            kind: PlatformKind::Ability,
            route_id: 0,
            start_route: false,
            run: PlatformRun::Stopped,
            start_index: 0,
            route_time_ms: 0,
            start_scene_ms: 0,
            last_update_ms: 0,
            temp_start_ms: 0,
            from: at,
            from_rot: rot,
            point_id: 0,
            first_trigger_remains: true,
            stop_scene_ms: 0,
            point_array: None,
            entered_sight: false,
            reach_timer: None,
            active: false,
        }
    }
}

/// The client moves an ability platform along its own config route; the server only flags it.
pub(crate) fn on_ability_platform(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: UpdateAbilityCreatedMovingPlatformNotify,
) {
    let Some(gadget) = ability_platform(world, ctx, notify.entity_id) else {
        debug!(
            "{}: no ability platform {} under its authority",
            ctx.uid, notify.entity_id
        );
        return;
    };

    match notify.op_type {
        OpType::ACTIVATE => activate(world, gadget),
        OpType::DEACTIVATE => deactivate(world, gadget),
        _ => {}
    }
}

fn ability_platform(world: &World, ctx: &HandlerCtx, entity_id: u32) -> Option<Entity> {
    let scene = world.get::<ScenePresence>(ctx.player)?.scene;
    let gadget = entity_by_id(world, scene, EntityId::from_raw(entity_id))?;
    let is_ability = world.get::<Platform>(gadget)?.kind == PlatformKind::Ability;
    let peer = peer_of(world, ctx.uid)?;
    let is_authority = world
        .get::<Authority>(gadget)
        .is_some_and(|held| held.0 == peer);

    (is_ability && is_authority).then_some(gadget)
}

fn activate(world: &mut World, gadget: Entity) {
    let now = scene_time(world, gadget);
    let Some(mut platform) = world.get_mut::<Platform>(gadget) else {
        return;
    };

    if platform.active {
        return;
    }

    platform.active = true;
    platform.run = PlatformRun::Running;
    platform.start_scene_ms = now;
    platform.last_update_ms = now;
    platform.stop_scene_ms = 0;
    notify(world, gadget, Notify::Start, now);
}

/// Back to its route start, stopped.
fn deactivate(world: &mut World, gadget: Entity) {
    let now = scene_time(world, gadget);
    let Some(mut platform) = world.get_mut::<Platform>(gadget) else {
        return;
    };

    if !platform.active {
        return;
    }

    platform.active = false;
    platform.run = PlatformRun::Stopped;
    platform.start_index = 0;
    platform.route_time_ms = 0;
    platform.start_scene_ms = now;
    platform.last_update_ms = now;
    platform.stop_scene_ms = now;
    notify(world, gadget, Notify::Stop, now);
}

/// A scene route only past point 0 and off its temp route, simulated to now.
pub(crate) fn part(world: &World, gadget: Entity) -> Option<PlatformPart> {
    let platform = world.get::<Platform>(gadget)?;
    if platform.kind == PlatformKind::PointArray {
        return platform.point_array.as_ref().map(|array| PlatformPart {
            route_id: 0,
            start_index: 0,
            run: PlatformRun::Stopped,
            point_id: point_id_to_save(array, platform.point_id),
        });
    }

    let route = route(world, gadget).ok()?;
    let now = scene_time(world, gadget);
    let simulated = simulate(&route, platform, pose(world, gadget), now);
    let saved = simulated.left_temp_ms == 0 && simulated.index != 0;

    saved.then_some(PlatformPart {
        route_id: platform.route_id,
        start_index: simulated.index,
        run: platform.run,
        point_id: 0,
    })
}

/// The point id a platform saves.
fn point_id_to_save(array: &PointArrayRoute, current: u32) -> u32 {
    let saved = match array.record_mode {
        RecordMode::None => None,
        RecordMode::Prereach => array.sim.last_point_id(),
        RecordMode::Reach => array.sim.point_id(0),
    };
    saved.unwrap_or(current)
}

/// The point id always, a saved route id its index and run.
///
/// True for those.
pub(crate) fn restore(platform: &mut Platform, part: PlatformPart) -> bool {
    platform.point_id = part.point_id;
    if part.route_id == 0 {
        return false;
    }

    platform.route_id = part.route_id;
    platform.start_index = part.start_index;
    platform.run = part.run;

    true
}

/// A config platform moves to `start_index`.
pub(crate) fn last_point(world: &World, scene: Entity, platform: &mut Platform) -> Option<Pose> {
    if platform.kind != PlatformKind::Config {
        return None;
    }

    let scene = world.get::<SceneRoot>(scene)?.id;
    let data = &world.resource::<GameData>().0;
    let route = scene_route(data, scene, platform.route_id, platform.from_rot)?;
    if route.half_built {
        return None;
    }

    let at = route.pose(platform.start_index, platform.from_rot)?;
    platform.from = at.pos;
    platform.from_rot = at.rot;

    Some(at)
}

/// Starts the platform from a script: it first travels to its current point.
pub fn start(world: &mut World, gadget: Entity) -> Result<(), GadgetError> {
    let route = route(world, gadget)?;
    let Some(platform) = world.get::<Platform>(gadget) else {
        return Err(GadgetError::NotAPlatform(gadget));
    };

    if platform.run == PlatformRun::Running {
        return Ok(());
    }

    begin(world, gadget, &route, true);
    if let Some(gadget_id) = world.get::<Gadget>(gadget).map(|held| held.gadget_id) {
        emit(world, PlatformStarted { gadget, gadget_id });
    }

    Ok(())
}

/// Begins the route, also restarting a running platform on a new route.
fn begin(world: &mut World, gadget: Entity, route: &SimRoute, notify_start: bool) {
    let now = scene_time(world, gadget);
    let at = pose(world, gadget);
    if let Some(mut platform) = world.get_mut::<Platform>(gadget) {
        start_temp_route(&mut platform, route, at, now);
    }

    if notify_start {
        notify(world, gadget, Notify::Start, now);
    }

    let simulated = update(world, gadget, route);
    check_reach_and_stop(world, gadget, route, &simulated, false);
}

/// The platform stops where the simulation puts it, a gadget on a curve where it is.
pub fn stop(world: &mut World, gadget: Entity) -> Result<(), GadgetError> {
    if curve::stop_ride(world, gadget) {
        return Ok(());
    }

    let route = route(world, gadget)?;
    let now = scene_time(world, gadget);
    let at = pose(world, gadget);
    let Some(platform) = world.get::<Platform>(gadget) else {
        return Err(GadgetError::NotAPlatform(gadget));
    };

    if platform.run == PlatformRun::Stopped {
        return Ok(());
    }

    let simulated = simulate(&route, platform, at, now);
    let mut platform = world.get_mut::<Platform>(gadget).unwrap();
    platform.run = PlatformRun::Stopped;
    if !simulated.failed {
        platform.start_scene_ms = now;
        platform.last_update_ms = now;
        platform.stop_scene_ms = now;
        platform.start_index = simulated.index;
        platform.route_time_ms = simulated.route_time_ms;
        platform.point_id = simulated.point_id;
    }

    let timer = platform.reach_timer.take();
    if !simulated.failed {
        move_to(world, gadget, &simulated);
    }

    if let Some(timer) = timer {
        cancel(world, timer);
    }

    check_reach(world, gadget, &route, &simulated, true);

    notify(world, gadget, Notify::Stop, now);

    Ok(())
}

/// A running platform restarts on the new route without a start notify.
pub fn set_route(world: &mut World, gadget: Entity, route_id: u32) -> Result<(), GadgetError> {
    let platform = world
        .get::<Platform>(gadget)
        .ok_or(GadgetError::NotAPlatform(gadget))?;
    if platform.route_id == route_id {
        return Ok(());
    }

    if platform.kind != PlatformKind::Config {
        return Err(GadgetError::FixedRoute(gadget));
    }

    if route_id == 0 {
        return Err(GadgetError::UnknownRoute(route_id));
    }

    if let Ok(old) = route(world, gadget) {
        update_and_check(world, gadget, &old);
    }

    let mut platform = world.get_mut::<Platform>(gadget).unwrap();
    platform.route_id = route_id;
    // The new id is kept, even a half built route, when the route init fails.
    let new = route(world, gadget)?;
    if new.half_built {
        return Err(GadgetError::UnknownRoute(route_id));
    }

    let now = scene_time(world, gadget);
    let at = pose(world, gadget);
    let mut platform = world.get_mut::<Platform>(gadget).unwrap();
    platform.start_index = 0;
    platform.route_time_ms = 0;
    platform.stop_scene_ms = 0;
    platform.from = at.pos;
    platform.from_rot = at.rot;
    platform.first_trigger_remains = true;
    if platform.run == PlatformRun::Running {
        begin(world, gadget, &new, false);
    }

    notify(world, gadget, Notify::Change, now);

    Ok(())
}

/// A stopped platform's next start heads for the following point.
pub fn set_route_index_to_next(world: &mut World, gadget: Entity) -> Result<(), GadgetError> {
    let route = route(world, gadget)?;
    let mut platform = world
        .get_mut::<Platform>(gadget)
        .ok_or(GadgetError::NotAPlatform(gadget))?;
    if platform.run == PlatformRun::Running {
        return Err(GadgetError::Started(gadget));
    }

    platform.start_index = route
        .next_route_index(platform.start_index)
        .ok_or(GadgetError::UnknownRoute(platform.route_id))?;

    Ok(())
}

/// A `PointArray` platform's array and point after an update.
pub fn platform_point_array(
    world: &mut World,
    gadget: Entity,
) -> Result<Option<(u32, u32)>, GadgetError> {
    let platform = world
        .get::<Platform>(gadget)
        .ok_or(GadgetError::NotAPlatform(gadget))?;
    if platform.kind != PlatformKind::PointArray {
        return Ok(None);
    }

    if let Ok(route) = route(world, gadget) {
        update_and_check(world, gadget, &route);
    }

    let platform = world.get::<Platform>(gadget).unwrap();
    let array_id = platform
        .point_array
        .as_ref()
        .map_or(0, |array| array.point_array_id);

    Ok(Some((array_id, platform.point_id)))
}

/// The route a platform simulates: its scene route, or its point array once set.
fn route(world: &World, gadget: Entity) -> Result<SimRoute, GadgetError> {
    let platform = world
        .get::<Platform>(gadget)
        .ok_or(GadgetError::NotAPlatform(gadget))?;
    let unknown = GadgetError::UnknownRoute(platform.route_id);
    if platform.kind == PlatformKind::PointArray {
        return platform
            .point_array
            .as_ref()
            .map(|array| array.sim.clone())
            .ok_or(unknown);
    }

    let scene = scene_id(world, gadget).ok_or(GadgetError::NotAPlatform(gadget))?;
    let data = &world.resource::<GameData>().0;

    scene_route(data, scene, platform.route_id, pose(world, gadget).rot).ok_or(unknown)
}

/// Builds the scene route, fresh on each use.
///
/// So `rot` is the gadget's current rotation, not its init rotation.
fn scene_route(data: &ResourcePack, scene: SceneId, route_id: u32, rot: Vec3) -> Option<SimRoute> {
    let route = data.scene().routes.get(scene, route_id)?;
    Some(SimRoute::new(route, rot))
}

fn start_temp_route(platform: &mut Platform, route: &SimRoute, at: Pose, now: u32) {
    let delay = temp_delay_ms(route, platform.start_index, at);
    platform.run = PlatformRun::Running;
    platform.stop_scene_ms = 0;
    platform.temp_start_ms = now;
    platform.from = at.pos;
    platform.from_rot = at.rot;
    platform.last_update_ms = now;
    platform.start_scene_ms = now.saturating_add(delay);
}

/// Simulates to now, moves there, and arms the next reach check.
fn update(world: &mut World, gadget: Entity, route: &SimRoute) -> Simulated {
    let now = scene_time(world, gadget);
    let at = pose(world, gadget);
    let mut platform = world.get_mut::<Platform>(gadget).unwrap();
    let simulated = simulate(route, &platform, at, now);
    if simulated.failed {
        return simulated;
    }

    platform.last_update_ms = now;
    platform.start_index = simulated.index;
    platform.route_time_ms = simulated.route_time_ms;
    (platform.from, platform.from_rot) = if simulated.left_temp_ms != 0 {
        (simulated.pos, simulated.rot)
    } else {
        (simulated.from, simulated.from_rot)
    };

    platform.point_id = simulated.point_id;
    let arm = platform.run == PlatformRun::Running && platform.reach_timer.is_none();
    move_to(world, gadget, &simulated);

    if arm && let Some(delay) = next_check_ms(route, &simulated) {
        arm_reach_timer(world, gadget, delay);
    }

    simulated
}

/// Updates the route and checks arrivals.
///
/// Only arrivals are raised, as on a view change or route change.
fn update_and_check(world: &mut World, gadget: Entity, route: &SimRoute) {
    let running = world
        .get::<Platform>(gadget)
        .is_some_and(|platform| platform.run == PlatformRun::Running);
    if running {
        let simulated = update(world, gadget, route);
        check_reach_and_stop(world, gadget, route, &simulated, true);
    }
}

fn arm_reach_timer(world: &mut World, gadget: Entity, delay_ms: u32) {
    let Some(scene) = world.get::<InScene>(gadget).map(|in_scene| in_scene.scene) else {
        return;
    };

    let spec = TimerSpec {
        clock: Clock::Game(scene),
        delay: Duration::from_millis(delay_ms.into()),
        repeat: Repeat::Once,
        owner: gadget,
        callback: on_reach_timer,
        payload: 0,
    };

    match schedule(world, spec) {
        Ok(timer) => {
            if let Some(mut platform) = world.get_mut::<Platform>(gadget) {
                platform.reach_timer = Some(timer);
            }
        }
        Err(error) => warn!("reach timer of {gadget}: {error}"),
    }
}

/// The reach trigger timer fired.
fn on_reach_timer(world: &mut World, fired: Fired) {
    let gadget = fired.owner;
    let Some(mut platform) = world.get_mut::<Platform>(gadget) else {
        return;
    };

    if platform.reach_timer != Some(fired.id) {
        return;
    }

    platform.reach_timer = None;

    if let Ok(route) = route(world, gadget) {
        let simulated = update(world, gadget, &route);
        check_reach_and_stop(world, gadget, &route, &simulated, false);
    }
}

/// Checks the reach trigger, then whether the platform stops.
fn check_reach_and_stop(
    world: &mut World,
    gadget: Entity,
    route: &SimRoute,
    simulated: &Simulated,
    only_arrival: bool,
) {
    check_reach(world, gadget, route, simulated, only_arrival);
    if simulated.stop
        && let Err(error) = stop(world, gadget)
    {
        debug!("reach stop of {gadget}: {error}");
    }
}

/// Runs before any stop notify.
///
/// A point array names array and point.
fn check_reach(
    world: &mut World,
    gadget: Entity,
    route: &SimRoute,
    simulated: &Simulated,
    only_arrival: bool,
) {
    let Some(mut platform) = world.get_mut::<Platform>(gadget) else {
        return;
    };

    platform.first_trigger_remains &= simulated.reached.is_empty() && !simulated.stop;
    let route_id = platform.route_id;
    let (Some(from), Some(in_scene)) = (
        world.get::<FromGroup>(gadget).copied(),
        world.get::<InScene>(gadget).copied(),
    ) else {
        return;
    };

    for index in &simulated.reached {
        let (param2, param3) = match route.array_id {
            Some(array_id) => (array_id, route.point_id(*index).unwrap_or(0).into()),
            None => (route_id, i64::from(*index)),
        };

        let evt = ScriptEvent {
            param1: from.config_id.0.into(),
            param2: param2.into(),
            param3,
            source_eid: Some(in_scene.id),
            source_name: from.config_id.0.to_string(),
            ..ScriptEvent::default()
        };

        let target = GroupTarget::Group(from.group);
        if !only_arrival {
            let reach = GroupEvent::new(EventType::PlatformReachPoint, target, evt.clone());
            raise_now(world, reach);
        }

        raise_now(
            world,
            GroupEvent::new(EventType::PlatformArrival, target, evt),
        );
    }
}

fn pose(world: &World, gadget: Entity) -> Pose {
    world
        .get::<Transform>(gadget)
        .map_or(Pose::default(), |transform| Pose {
            pos: transform.pos,
            rot: transform.rot,
        })
}

/// Moves and rotates the entity.
fn move_to(world: &mut World, gadget: Entity, simulated: &Simulated) {
    let Some(mut transform) = world.get_mut::<Transform>(gadget) else {
        return;
    };

    if transform.pos != simulated.pos {
        transform.pos = simulated.pos;
    }

    if transform.rot != simulated.rot {
        transform.rot = simulated.rot;
    }
}

/// A point array platform's listed points of its scene's array.
pub fn set_point_array(
    world: &mut World,
    gadget: Entity,
    setup: PointArraySetup,
) -> Result<(), GadgetError> {
    let is_point_array = world
        .get::<Platform>(gadget)
        .is_some_and(|platform| platform.kind == PlatformKind::PointArray);
    let (Some(scene), true) = (scene_id(world, gadget), is_point_array) else {
        return Err(GadgetError::NotAPlatform(gadget));
    };

    let data = world.resource::<GameData>().0.clone();
    let points = array_points(&data, scene, &setup)?;
    let by_time = data
        .scene()
        .point_arrays
        .get(scene, setup.point_array_id)
        .is_some_and(|array| array.is_simulate_temp_route_by_time);

    setup_route_and_start(world, gadget, setup, &points, by_time)
}

/// Starts even when already running.
fn setup_route_and_start(
    world: &mut World,
    gadget: Entity,
    setup: PointArraySetup,
    points: &[&PlatformPoint],
    by_time: bool,
) -> Result<(), GadgetError> {
    if let Ok(old) = route(world, gadget) {
        update_and_check(world, gadget, &old);
    }

    let at = pose(world, gadget);
    let unknown = || GadgetError::UnknownRoute(setup.point_array_id);
    let kind = setup.route_type.scene_kind();
    let sim = SimRoute::from_point_array(
        setup.point_array_id,
        points,
        kind,
        by_time,
        setup.turn_mode,
        at,
    )
    .ok_or_else(unknown)?;
    let route =
        build_route(points, setup.route_type, setup.turn_mode, at.pos).ok_or_else(unknown)?;
    let Some(mut platform) = world.get_mut::<Platform>(gadget) else {
        return Err(GadgetError::NotAPlatform(gadget));
    };

    platform.point_array = Some(PointArrayRoute {
        point_array_id: setup.point_array_id,
        route,
        record_mode: setup.record_mode,
        sim: sim.clone(),
    });

    platform.start_index = 0;
    platform.route_time_ms = 0;
    platform.first_trigger_remains = true;

    begin(world, gadget, &sim, true);

    Ok(())
}

/// Turns in place to `angle` more yaw on a one point array.
pub fn rotate_by_speed_and_angle(
    world: &mut World,
    gadget: Entity,
    degrees_per_s: f32,
    angle: f32,
) -> Result<(), GadgetError> {
    let is_point_array = world
        .get::<Platform>(gadget)
        .is_some_and(|platform| platform.kind == PlatformKind::PointArray);
    if !is_point_array {
        return Err(GadgetError::NotAPlatform(gadget));
    }

    let rot = pose(world, gadget).rot;
    let point = PlatformPoint {
        point_id: ROTATION_POINT_ID,
        rotation: Vec3::new(rot.x, (rot.y + angle) % 360.0, rot.z),
        rot_speed: degrees_per_s,
        arrive_range: ROTATION_ARRIVE_RANGE,
        ..PlatformPoint::default()
    };

    let setup = PointArraySetup {
        point_array_id: 0,
        point_ids: vec![ROTATION_POINT_ID],
        route_type: RouteType::OneWay,
        turn_mode: true,
        speed_level: 0,
        arrive_range: 0.0,
        record_mode: RecordMode::None,
    };

    setup_route_and_start(world, gadget, setup, &[&point], false)
}

/// The listed points in order, at most `MAX_ROUTE_POINTS`.
pub(crate) fn array_points<'a>(
    data: &'a ResourcePack,
    scene: SceneId,
    setup: &PointArraySetup,
) -> Result<Vec<&'a PlatformPoint>, GadgetError> {
    let unknown = || GadgetError::UnknownRoute(setup.point_array_id);
    if setup.point_ids.is_empty() || setup.point_ids.len() > MAX_ROUTE_POINTS {
        return Err(unknown());
    }

    let array = data
        .scene()
        .point_arrays
        .get(scene, setup.point_array_id)
        .ok_or_else(unknown)?;

    setup
        .point_ids
        .iter()
        .map(|point_id| array.point(*point_id).ok_or_else(unknown))
        .collect()
}

/// Finds one point of an array, in the scene `scene` roots.
pub fn point_array_point(
    world: &World,
    scene: Entity,
    point_array_id: u32,
    point_id: u32,
) -> Option<&PlatformPoint> {
    let scene_id = world.get::<SceneRoot>(scene)?.id;
    world
        .resource::<GameData>()
        .0
        .scene()
        .point_arrays
        .get(scene_id, point_array_id)?
        .point(point_id)
}

/// Builds the route for the client info.
///
/// `None`: loop under two points.
pub(crate) fn build_route(
    points: &[&PlatformPoint],
    route_type: RouteType,
    turn_mode: bool,
    at: Vec3,
) -> Option<Route> {
    let cyclic = matches!(route_type, RouteType::Loop | RouteType::Reciprocate);
    if cyclic && points.len() < 2 {
        return None;
    }

    let last = points.len().saturating_sub(1);
    let mut route_points: Vec<RoutePoint> = points.iter().map(|point| route_point(point)).collect();
    if route_type == RouteType::Reciprocate {
        let inner = route_points[1..last]
            .iter()
            .rev()
            .cloned()
            .collect::<Vec<_>>();
        route_points.extend(inner);
    }

    if turn_mode {
        for point in &mut route_points {
            point.position = Some(to_vector(at));
        }
    }

    Some(Route {
        route_points,
        route_type: route_type.code(),
        ..Route::default()
    })
}

fn route_point(point: &PlatformPoint) -> RoutePoint {
    let move_params = if point.velocity > 0.0 {
        Some(route_point::MoveParams::Velocity(point.velocity))
    } else if point.time > 0.0 {
        Some(route_point::MoveParams::Time(point.time))
    } else {
        None
    };
    let axis_angle = |axis: Vec3| MathQuaternion {
        x: axis.x,
        y: axis.y,
        z: axis.z,
        w: point.rot_speed.to_radians(),
        ..MathQuaternion::default()
    };
    let rotate_params = if point.rot_axis != Vec3::ZERO {
        route_point::RotateParams::AxisSpeed(axis_angle(point.rot_axis))
    } else if point.rot_speed != 0.0 {
        route_point::RotateParams::RotationSpeed(axis_angle(point.rotation))
    } else {
        route_point::RotateParams::Rotation(to_vector(point.rotation))
    };

    RoutePoint {
        position: Some(to_vector(point.position)),
        arrive_range: point.arrive_range,
        move_params,
        rotate_params: Some(rotate_params),
        ..RoutePoint::default()
    }
}

/// `start_rot` is the gadget's, not a simulated start transform.
pub(crate) fn platform_info(world: &World, gadget: Entity) -> Option<PlatformInfo> {
    let platform = world.get::<Platform>(gadget)?;
    let rot = world
        .get::<Transform>(gadget)
        .map_or(Vec3::ZERO, |transform| transform.rot);
    let (moving_platform_type, route_id) = match platform.kind {
        PlatformKind::Config if route(world, gadget).is_ok() => {
            (MovingPlatformType::USE_CONFIG, platform.route_id)
        }
        PlatformKind::Config => (MovingPlatformType::USE_CONFIG, 0),
        PlatformKind::PointArray => (MovingPlatformType::ROUTE, 0),
        PlatformKind::Ability => (MovingPlatformType::ABILITY, 0),
    };

    let offset = world.get::<PlatformOffset>(gadget);
    // The default offset, `w` 0 included, not the identity.
    let rot_offset = match offset {
        None => MathQuaternion::default(),
        Some(PlatformOffset { rot: Some(rot), .. }) => quaternion(*rot),
        Some(PlatformOffset { rot: None, .. }) => {
            MathQuaternion { w: 1.0, ..MathQuaternion::default() }
        }
    };

    Some(PlatformInfo {
        route_id,
        start_index: platform.start_index,
        start_route_time: platform.route_time_ms,
        start_scene_time: platform.start_scene_ms.max(platform.last_update_ms),
        is_started: platform.run == PlatformRun::Running,
        start_rot: Some(quaternion(rot)),
        stop_scene_time: platform.stop_scene_ms,
        pos_offset: Some(to_vector(offset.map_or(Vec3::ZERO, |offset| offset.pos))),
        rot_offset: Some(rot_offset),
        moving_platform_type,
        is_active: platform.active,
        route: platform
            .point_array
            .as_ref()
            .map(|array| array.route.clone()),
        ..PlatformInfo::default()
    })
}

/// Degrees, applied as `y * x * z`, like Unity.
pub(crate) fn quaternion(euler: Vec3) -> MathQuaternion {
    let (sx, cx) = (euler.x.to_radians() / 2.0).sin_cos();
    let (sy, cy) = (euler.y.to_radians() / 2.0).sin_cos();
    let (sz, cz) = (euler.z.to_radians() / 2.0).sin_cos();

    MathQuaternion {
        x: cy * sx * cz + sy * cx * sz,
        y: sy * cx * cz - cy * sx * sz,
        z: cy * cx * sz - sy * sx * cz,
        w: cy * cx * cz + sy * sx * sz,
        ..MathQuaternion::default()
    }
}

/// A first sight starts the platform, then an update.
pub(crate) fn on_entered_view(world: &mut World, _: Uid, entities: &[Entity]) {
    for entity in entities {
        let Some(mut platform) = world.get_mut::<Platform>(*entity) else {
            continue;
        };

        let first_sight = !platform.entered_sight;
        platform.entered_sight = true;
        if first_sight
            && platform.start_route
            && let Err(error) = start(world, *entity)
        {
            debug!("first sight start of {entity}: {error}");
        }

        // The update is what arms a restored running platform's reach timer.
        if let Ok(route) = route(world, *entity) {
            update_and_check(world, *entity, &route);
        }
    }
}

/// A platform still in the scene updates.
pub(crate) fn on_exited_view(world: &mut World, _: Uid, entities: &[Entity]) {
    for entity in entities {
        if !in_sight(world, *entity) {
            continue;
        }
        if let Ok(route) = route(world, *entity) {
            update_and_check(world, *entity, &route);
        }
    }
}

/// A despawn takes the entity out of its scene's sight before the exit hooks.
fn in_sight(world: &World, entity: Entity) -> bool {
    world
        .get::<InScene>(entity)
        .and_then(|in_scene| world.get::<SceneSight>(in_scene.scene))
        .is_some_and(|sight| sight.placement(entity).is_some())
}

#[derive(Clone, Copy)]
enum Notify {
    Start,
    Stop,
    Change,
}

fn notify(world: &mut World, gadget: Entity, kind: Notify, scene_time: u32) {
    let (Some(in_scene), Some(platform)) = (
        world.get::<InScene>(gadget).copied(),
        platform_info(world, gadget),
    ) else {
        return;
    };

    let viewers = viewers_of(world, gadget);
    if viewers.is_empty() {
        return;
    }

    let to = Recipient::Players(viewers);
    let entity_id = in_scene.id.raw();
    let platform = Some(platform);
    match kind {
        Notify::Start => send(
            world,
            to,
            PlatformStartRouteNotify {
                platform,
                scene_time,
                entity_id,
                ..PlatformStartRouteNotify::default()
            },
        ),
        Notify::Stop => send(
            world,
            to,
            PlatformStopRouteNotify {
                platform,
                scene_time,
                entity_id,
                ..PlatformStopRouteNotify::default()
            },
        ),
        Notify::Change => send(
            world,
            to,
            PlatformChangeRouteNotify {
                platform,
                scene_time,
                entity_id,
                ..PlatformChangeRouteNotify::default()
            },
        ),
    }
}

fn scene_time(world: &World, gadget: Entity) -> u32 {
    world
        .get::<InScene>(gadget)
        .and_then(|in_scene| world.get::<PausableClock>(in_scene.scene))
        .map_or(0, |clock| u32::try_from(clock.now_ms()).unwrap_or(u32::MAX))
}

fn scene_id(world: &World, gadget: Entity) -> Option<SceneId> {
    let scene = world.get::<InScene>(gadget)?.scene;
    world.get::<SceneRoot>(scene).map(|root| root.id)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_proto::MessageKind;
    use open_shen_proto::game::VisionType;
    use open_shen_proto::game::{SceneEntityAppearNotify, scene_entity_info};
    use open_shen_world_group::suite::{ChestRecords, set_suite};
    use open_shen_world_scene::entity::VisionContext;

    use super::*;
    use crate::testing::{
        ALONG_X, ALONG_Z, EMPTY_ROUTE, GUEST, HALF_BUILT_ROUTE, Harness, OWNER, PLAIN, PLATFORM,
        POINT_ARRAY, ROUND_ROUTE, SEELIE_ROUTE,
    };

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn group(gadget: &str) -> String {
        format!(
            "gadgets = {{ {{ config_id = 1, pos = {{ x = 150, y = 0, z = 150 }}, level = 1, \
               {gadget} }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        )
    }

    /// The group loaded with nobody near, so nothing has seen the gadget yet.
    fn loaded(gadget: &str) -> (Harness, Entity) {
        let source = group(gadget);
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let gadget = harness.gadget(group, 1).expect("spawned by the builder");

        (harness, gadget)
    }

    /// `OWNER` stands by the gadget and has seen it appear.
    fn watched(gadget: &str) -> (Harness, Entity) {
        let source = group(gadget);
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let gadget = harness.gadget(group, 1).unwrap();
        harness.sent_kinds();

        (harness, gadget)
    }

    fn platform(harness: &Harness, gadget: Entity) -> Platform {
        harness.world.get::<Platform>(gadget).unwrap().clone()
    }

    fn now(harness: &Harness, gadget: Entity) -> u32 {
        scene_time(&harness.world, gadget)
    }

    fn config_platform(start_route: bool) -> String {
        format!("gadget_id = {PLATFORM}, route_id = {ALONG_X}, start_route = {start_route}")
    }

    fn pos(harness: &Harness, gadget: Entity) -> Vec3 {
        harness.world.get::<Transform>(gadget).unwrap().pos
    }

    /// A seelie's group: records its platform reach and arrival events.
    fn seelie_group() -> String {
        format!(
            "gadgets = {{ {{ config_id = 1, pos = {{ x = 150, y = 0, z = 150 }}, level = 1, \
               gadget_id = {PLATFORM}, route_id = {SEELIE_ROUTE} }} }}\n\
             triggers = {{\n\
               {{ config_id = 11, name = \"reach\", event = EventType.EVENT_PLATFORM_REACH_POINT, \
                 source = \"\", action = \"action_reach\", trigger_count = 0 }},\n\
               {{ config_id = 12, name = \"arrive\", event = EventType.EVENT_PLATFORM_ARRIVAL, \
                 source = \"\", action = \"action_arrive\", trigger_count = 0 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"reach\", \"arrive\" }}, \
               rand_weight = 100 }} }}\n\
             function action_reach(context, evt) Record(context, \"reach \" .. evt.param1 .. \
               \" \" .. evt.param2 .. \" \" .. evt.param3 .. \" \" .. evt.source_name) end\n\
             function action_arrive(context, evt) Record(context, \"arrive \" .. evt.param3) end\n"
        )
    }

    fn seelie() -> (Harness, Entity) {
        let source = seelie_group();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let gadget = harness.gadget(group, 1).unwrap();
        harness.sent_kinds();

        (harness, gadget)
    }

    fn point_array_platform() -> String {
        format!("gadget_id = {PLAIN}, is_use_point_array = true")
    }

    fn setup(point_ids: &[u32], route_type: RouteType) -> PointArraySetup {
        PointArraySetup {
            point_array_id: POINT_ARRAY,
            point_ids: point_ids.to_vec(),
            route_type,
            turn_mode: false,
            speed_level: 0,
            arrive_range: 0.0,
            record_mode: RecordMode::None,
        }
    }

    fn point(position: Vec3) -> PlatformPoint {
        PlatformPoint {
            position,
            velocity: 2.0,
            ..PlatformPoint::default()
        }
    }

    #[test]
    fn a_platform_type_gadget_gets_a_config_platform_with_its_route_id() {
        let (harness, gadget) = loaded(&config_platform(false));
        let held = platform(&harness, gadget);
        assert_eq!(
            (held.kind, held.route_id, held.run),
            (PlatformKind::Config, 7, PlatformRun::Stopped)
        );
        assert!(!held.start_route);
    }

    #[test]
    fn a_point_array_gadget_gets_a_point_array_platform_whatever_its_type() {
        let (harness, gadget) = loaded(&point_array_platform());
        assert_eq!(platform(&harness, gadget).kind, PlatformKind::PointArray);
    }

    #[test]
    fn an_ability_platform_has_no_route_to_start() {
        let (mut harness, gadget) = loaded(&format!("gadget_id = {PLAIN}"));
        let ability = Platform::ability(AT, Vec3::ZERO);
        harness.world.entity_mut(gadget).insert(ability);
        let world = &mut harness.world;

        assert!(matches!(
            start(world, gadget),
            Err(GadgetError::UnknownRoute(0))
        ));
        assert!(matches!(
            stop(world, gadget),
            Err(GadgetError::UnknownRoute(0))
        ));
        assert!(matches!(
            set_route(world, gadget, ALONG_X),
            Err(GadgetError::FixedRoute(_))
        ));
        assert_eq!(platform(&harness, gadget).run, PlatformRun::Stopped);
        assert_eq!(part(&harness.world, gadget), None);
    }

    /// An ability platform `OWNER` holds the authority of and watches.
    fn watched_ability_platform() -> (Harness, Entity) {
        let (mut harness, gadget) = watched(&format!("gadget_id = {PLAIN}"));
        let ability = Platform::ability(AT, Vec3::ZERO);
        harness.world.entity_mut(gadget).insert(ability);
        let owner = peer_of(&harness.world, OWNER).unwrap();
        assert_eq!(
            harness.world.get::<Authority>(gadget),
            Some(&Authority(owner))
        );

        (harness, gadget)
    }

    fn update_ability_platform(harness: &mut Harness, uid: Uid, gadget: Entity, op_type: OpType) {
        let ctx = HandlerCtx {
            uid,
            player: harness.player(uid),
            client_seq: Default::default(),
            sent_ms: None,
        };

        let entity_id = harness.entity_id(gadget).raw();
        let notify =
            UpdateAbilityCreatedMovingPlatformNotify { entity_id, op_type, ..Default::default() };
        on_ability_platform(&mut harness.world, &ctx, notify);
    }

    #[test]
    fn an_ability_platform_appears_inactive_and_activating_starts_it_once() {
        let (mut harness, gadget) = watched_ability_platform();
        let info = platform_info(&harness.world, gadget).unwrap();
        assert!(!info.is_active && !info.is_started);

        harness.advance(Duration::from_secs(5));
        let at = now(&harness, gadget);
        update_ability_platform(&mut harness, OWNER, gadget, OpType::ACTIVATE);
        update_ability_platform(&mut harness, OWNER, gadget, OpType::ACTIVATE);

        let sent = harness.sent::<PlatformStartRouteNotify>();
        assert_eq!(
            sent.len(),
            1,
            "the client repeats the activate while standing on it"
        );
        let (to, notify) = &sent[0];
        assert_eq!(*to, Recipient::Players(vec![OWNER]));
        assert_eq!(notify.scene_time, at);
        let info = notify.platform.as_ref().unwrap();
        assert!(info.is_active && info.is_started);
        assert_eq!((info.start_scene_time, info.stop_scene_time), (at, 0));
        assert_eq!(info.moving_platform_type, MovingPlatformType::ABILITY);
    }

    #[test]
    fn deactivating_an_ability_platform_stops_it_at_its_route_start_until_activated_again() {
        let (mut harness, gadget) = watched_ability_platform();
        update_ability_platform(&mut harness, OWNER, gadget, OpType::ACTIVATE);
        harness.advance(Duration::from_secs(3));
        let at = now(&harness, gadget);
        update_ability_platform(&mut harness, OWNER, gadget, OpType::DEACTIVATE);
        update_ability_platform(&mut harness, OWNER, gadget, OpType::DEACTIVATE);

        let sent = harness.sent::<PlatformStopRouteNotify>();
        assert_eq!(sent.len(), 1);
        let info = sent[0].1.platform.as_ref().unwrap();
        assert!(!info.is_active && !info.is_started);
        assert_eq!((info.start_index, info.start_route_time), (0, 0));
        assert_eq!((info.start_scene_time, info.stop_scene_time), (at, at));

        harness.sent::<PlatformStartRouteNotify>();
        update_ability_platform(&mut harness, OWNER, gadget, OpType::ACTIVATE);
        assert_eq!(harness.sent::<PlatformStartRouteNotify>().len(), 1);
    }

    #[test]
    fn only_the_authority_activates_an_ability_platform() {
        let (mut harness, gadget) = watched_ability_platform();
        let scene = harness.world.get::<InScene>(gadget).unwrap().scene;
        harness.add_guest();
        harness.enter(GUEST, scene, AT);
        harness.sent_kinds();

        update_ability_platform(&mut harness, GUEST, gadget, OpType::ACTIVATE);

        assert!(harness.sent::<PlatformStartRouteNotify>().is_empty());
        assert!(!platform(&harness, gadget).active);
    }

    #[test]
    fn a_route_platform_ignores_the_ability_activate() {
        let (mut harness, gadget) = watched(&config_platform(false));
        update_ability_platform(&mut harness, OWNER, gadget, OpType::ACTIVATE);

        assert!(harness.sent::<PlatformStartRouteNotify>().is_empty());
        assert_eq!(platform(&harness, gadget).run, PlatformRun::Stopped);
    }

    #[test]
    fn a_route_id_on_another_gadget_type_attaches_no_platform() {
        let (harness, gadget) = loaded(&format!("gadget_id = {PLAIN}, route_id = 7"));
        assert!(harness.world.get::<Platform>(gadget).is_none());
    }

    #[test]
    fn a_start_route_platform_starts_once_when_it_first_enters_a_view() {
        let (mut harness, gadget) = {
            let source = group(&config_platform(true));
            let mut harness = Harness::new(&[(7, AT, source.as_str())]);
            let scene = harness.big_world();
            harness.enter(OWNER, scene, AT);
            let group = harness.group(scene, 7).unwrap();
            let gadget = harness.gadget(group, 1).unwrap();
            (harness, gadget)
        };

        let kinds = harness.sent_kinds();
        let starts: Vec<usize> = kinds
            .iter()
            .enumerate()
            .filter(|(_, kind)| **kind == MessageKind::PlatformStartRouteNotify)
            .map(|(index, _)| index)
            .collect();
        let appear = kinds
            .iter()
            .rposition(|kind| *kind == MessageKind::SceneEntityAppearNotify);
        assert_eq!(starts.len(), 1, "one start");
        assert!(appear.is_some_and(|appear| appear < starts[0]), "{kinds:?}");
        assert_eq!(platform(&harness, gadget).run, PlatformRun::Running);

        stop(&mut harness.world, gadget).unwrap();
        on_entered_view(&mut harness.world, OWNER, &[gadget]);
        assert!(harness.sent::<PlatformStartRouteNotify>().is_empty());
        assert_eq!(platform(&harness, gadget).run, PlatformRun::Stopped);
    }

    #[test]
    fn a_platform_without_a_reach_event_is_followed_on_its_way() {
        let (mut harness, gadget) = watched(&config_platform(false));
        start(&mut harness.world, gadget).unwrap();

        harness.advance(Duration::from_secs(5));
        let halfway = pos(&harness, gadget).x;
        harness.advance(Duration::from_secs(10));

        assert!(
            (158.0..=160.0).contains(&halfway),
            "at {halfway}, 5 s at 2 m/s from 150"
        );
        assert_eq!(pos(&harness, gadget).x, 170.0);
        assert!(platform(&harness, gadget).reach_timer.is_none());
    }

    #[test]
    fn a_platform_with_start_route_off_waits_for_a_start() {
        let (mut harness, gadget) = watched(&config_platform(false));
        harness.tick();
        assert!(harness.sent::<PlatformStartRouteNotify>().is_empty());
        assert_eq!(platform(&harness, gadget).run, PlatformRun::Stopped);
    }

    #[test]
    fn starting_a_platform_sends_its_info_to_the_viewers_at_the_scene_time() {
        let (mut harness, gadget) = watched(&config_platform(false));
        harness.advance(Duration::from_secs(5));
        let at = now(&harness, gadget);
        assert!(at > 0);
        start(&mut harness.world, gadget).unwrap();
        start(&mut harness.world, gadget).unwrap();
        let sent = harness.sent::<PlatformStartRouteNotify>();
        assert_eq!(sent.len(), 1, "a running platform starts once");
        let (to, notify) = &sent[0];
        assert_eq!(*to, Recipient::Players(vec![OWNER]));
        assert_eq!(notify.entity_id, harness.entity_id(gadget).raw());
        assert_eq!(notify.scene_time, at);
        let info = notify.platform.as_ref().unwrap();
        assert_eq!((info.route_id, info.start_index), (ALONG_X, 0));
        assert_eq!((info.start_scene_time, info.stop_scene_time), (at, 0));
        assert!(info.is_started && info.is_active);
        assert_eq!(info.moving_platform_type, MovingPlatformType::USE_CONFIG);
        assert!(info.route.is_none());
    }

    #[test]
    fn a_started_platform_tells_the_watchers_once() {
        let (mut harness, gadget) = watched(&config_platform(false));

        start(&mut harness.world, gadget).unwrap();
        start(&mut harness.world, gadget).unwrap();
        harness.settle();

        let started = PlatformStarted { gadget, gadget_id: PLATFORM };
        assert_eq!(harness.events::<PlatformStarted>(), [started]);
    }

    #[test]
    fn stopping_a_platform_records_the_stop_time_and_notifies_once() {
        let (mut harness, gadget) = watched(&config_platform(false));
        start(&mut harness.world, gadget).unwrap();
        harness.advance(Duration::from_secs(3));
        let at = now(&harness, gadget);
        stop(&mut harness.world, gadget).unwrap();
        stop(&mut harness.world, gadget).unwrap();
        let sent = harness.sent::<PlatformStopRouteNotify>();
        assert_eq!(sent.len(), 1, "a stopped platform stops once");
        assert_eq!(sent[0].1.scene_time, at);
        let info = sent[0].1.platform.as_ref().unwrap();
        assert!(!info.is_started);
        assert_eq!((info.start_scene_time, info.stop_scene_time), (at, at));
    }

    #[test]
    fn a_platform_without_a_route_refuses_to_start_or_stop() {
        let (mut harness, gadget) = watched(&format!("gadget_id = {PLATFORM}"));
        let started = start(&mut harness.world, gadget);
        assert!(matches!(started, Err(GadgetError::UnknownRoute(0))));
        let stopped = stop(&mut harness.world, gadget);
        assert!(matches!(stopped, Err(GadgetError::UnknownRoute(0))));
        let (mut harness, gadget) = watched(&point_array_platform());
        let started = start(&mut harness.world, gadget);
        assert!(matches!(started, Err(GadgetError::UnknownRoute(_))));
        assert!(harness.sent::<PlatformStartRouteNotify>().is_empty());
    }

    #[test]
    fn a_gadget_without_a_platform_is_not_a_platform() {
        let (mut harness, gadget) = watched(&format!("gadget_id = {PLAIN}"));
        let world = &mut harness.world;
        assert!(matches!(
            start(world, gadget),
            Err(GadgetError::NotAPlatform(_))
        ));
        assert!(matches!(
            stop(world, gadget),
            Err(GadgetError::NotAPlatform(_))
        ));
        assert!(matches!(
            set_route(world, gadget, 8),
            Err(GadgetError::NotAPlatform(_))
        ));
        let set = set_point_array(world, gadget, setup(&[1], RouteType::OneWay));
        assert!(matches!(set, Err(GadgetError::NotAPlatform(_))));
    }

    #[test]
    fn changing_the_route_resets_the_index_and_notifies_the_change() {
        let (mut harness, gadget) = watched(&config_platform(false));
        harness
            .world
            .get_mut::<Platform>(gadget)
            .unwrap()
            .start_index = 2;
        set_route(&mut harness.world, gadget, ALONG_Z).unwrap();
        set_route(&mut harness.world, gadget, ALONG_Z).unwrap();
        let sent = harness.sent::<PlatformChangeRouteNotify>();
        assert_eq!(sent.len(), 1, "the same route id sends nothing");
        let info = sent[0].1.platform.as_ref().unwrap();
        assert_eq!((info.route_id, info.start_index), (ALONG_Z, 0));
        assert!(!info.is_started);
        let zero = set_route(&mut harness.world, gadget, 0);
        assert!(matches!(zero, Err(GadgetError::UnknownRoute(0))));
        assert_eq!(platform(&harness, gadget).route_id, ALONG_Z);
    }

    #[test]
    fn a_running_platform_restarts_on_a_route_change_without_a_start_notify() {
        let (mut harness, gadget) = watched(&config_platform(false));
        start(&mut harness.world, gadget).unwrap();
        harness.sent::<PlatformStartRouteNotify>();
        harness.advance(Duration::from_secs(4));
        let at = now(&harness, gadget);
        set_route(&mut harness.world, gadget, ALONG_Z).unwrap();
        assert!(harness.sent::<PlatformStartRouteNotify>().is_empty());
        let sent = harness.sent::<PlatformChangeRouteNotify>();
        let info = sent[0].1.platform.as_ref().unwrap();
        assert!(info.is_started);
        // Four seconds along x, so four back to the new route's first point.
        assert_eq!(pos(&harness, gadget), Vec3::new(158.0, 0.0, 150.0));
        assert_eq!(info.start_scene_time, at + 4000);
    }

    #[test]
    fn a_platform_on_an_undefined_route_refuses_to_start() {
        let (mut harness, gadget) = watched(&format!("gadget_id = {PLATFORM}, route_id = 99"));
        let started = start(&mut harness.world, gadget);
        assert!(matches!(started, Err(GadgetError::UnknownRoute(99))));
        assert!(harness.sent::<PlatformStartRouteNotify>().is_empty());
    }

    #[test]
    fn a_change_to_an_undefined_route_keeps_the_id_and_sends_nothing() {
        let (mut harness, gadget) = watched(&config_platform(false));
        let changed = set_route(&mut harness.world, gadget, 99);
        assert!(matches!(changed, Err(GadgetError::UnknownRoute(99))));
        assert_eq!(platform(&harness, gadget).route_id, 99);
        assert!(harness.sent::<PlatformChangeRouteNotify>().is_empty());
        let info = platform_info(&harness.world, gadget).unwrap();
        assert_eq!(info.route_id, 0, "official sends no id without a route");
        let started = start(&mut harness.world, gadget);
        assert!(matches!(started, Err(GadgetError::UnknownRoute(99))));
    }

    #[test]
    fn a_half_built_route_travels_to_its_point_then_stays_there() {
        let route =
            format!("gadget_id = {PLATFORM}, route_id = {HALF_BUILT_ROUTE}, start_route = false");
        let (mut harness, gadget) = watched(&route);
        start(&mut harness.world, gadget).unwrap();
        assert_eq!(harness.sent::<PlatformStartRouteNotify>().len(), 1);

        for _ in 0..2 {
            harness.advance(Duration::from_secs(10));
            let route = route_of(&harness, gadget);
            update_and_check(&mut harness.world, gadget, &route);
            assert_eq!(pos(&harness, gadget), Vec3::new(160.0, 0.0, 150.0));
        }

        let info = platform_info(&harness.world, gadget).unwrap();
        assert_eq!(info.route_id, HALF_BUILT_ROUTE);
        stop(&mut harness.world, gadget).unwrap();
        assert_eq!(harness.sent::<PlatformStopRouteNotify>().len(), 1);
    }

    #[test]
    fn an_empty_route_starts_and_stops_without_moving() {
        let route =
            format!("gadget_id = {PLATFORM}, route_id = {EMPTY_ROUTE}, start_route = false");
        let (mut harness, gadget) = watched(&route);
        start(&mut harness.world, gadget).unwrap();
        harness.advance(Duration::from_secs(3));
        stop(&mut harness.world, gadget).unwrap();

        assert_eq!(pos(&harness, gadget), AT);
        assert_eq!(harness.sent::<PlatformStartRouteNotify>().len(), 1);
        let stops = harness.sent::<PlatformStopRouteNotify>();
        assert_eq!(stops.len(), 1);
        let info = stops[0].1.platform.as_ref().unwrap();
        assert_eq!((info.route_id, info.stop_scene_time), (EMPTY_ROUTE, 0));
        assert!(set_route_index_to_next(&mut harness.world, gadget).is_err());
    }

    #[test]
    fn a_change_to_a_half_built_route_keeps_it_and_sends_nothing() {
        let (mut harness, gadget) = watched(&config_platform(false));
        let changed = set_route(&mut harness.world, gadget, HALF_BUILT_ROUTE);
        assert!(changed.is_err());
        assert!(harness.sent::<PlatformChangeRouteNotify>().is_empty());
        let info = platform_info(&harness.world, gadget).unwrap();
        assert_eq!(info.route_id, HALF_BUILT_ROUTE);
    }

    fn route_of(harness: &Harness, gadget: Entity) -> SimRoute {
        route(&harness.world, gadget).unwrap()
    }

    #[test]
    fn an_updated_rot_round_platform_turns_its_transform() {
        let route =
            format!("gadget_id = {PLATFORM}, route_id = {ROUND_ROUTE}, start_route = false");
        let (mut harness, gadget) = watched(&route);
        start(&mut harness.world, gadget).unwrap();
        let yaw = |harness: &Harness| harness.world.get::<Transform>(gadget).unwrap().rot.y;

        harness.advance(Duration::from_secs(5));
        let route = route_of(&harness, gadget);
        update_and_check(&mut harness.world, gadget, &route);
        assert_eq!(pos(&harness, gadget), Vec3::new(160.0, 0.0, 150.0));
        assert!((yaw(&harness) - 45.0).abs() < 1e-2, "{}", yaw(&harness));

        harness.advance(Duration::from_secs(10));
        stop(&mut harness.world, gadget).unwrap();
        assert!((yaw(&harness) - 90.0).abs() < 1e-2, "{}", yaw(&harness));
        let info = platform_info(&harness.world, gadget).unwrap();
        assert_eq!(info.start_rot, Some(quaternion(Vec3::new(0.0, 90.0, 0.0))));
    }

    #[test]
    fn a_stop_leaves_the_gadget_where_the_route_put_it() {
        let (mut harness, gadget) = watched(&config_platform(false));
        start(&mut harness.world, gadget).unwrap();
        harness.advance(Duration::from_secs(3));
        stop(&mut harness.world, gadget).unwrap();
        assert_eq!(pos(&harness, gadget), Vec3::new(156.0, 0.0, 150.0));
        let sent = harness.sent::<PlatformStopRouteNotify>();
        let info = sent[0].1.platform.as_ref().unwrap();
        assert_eq!((info.start_index, info.start_route_time), (0, 3000));

        harness.advance(Duration::from_secs(3));
        start(&mut harness.world, gadget).unwrap();
        stop(&mut harness.world, gadget).unwrap();
        assert_eq!(pos(&harness, gadget), Vec3::new(156.0, 0.0, 150.0));
    }

    #[test]
    fn a_seelie_stops_at_each_stop_and_raises_its_reach_at_the_end() {
        let (mut harness, gadget) = seelie();
        start(&mut harness.world, gadget).unwrap();
        harness.advance(Duration::from_secs(5));
        assert_eq!(harness.sent::<PlatformStopRouteNotify>().len(), 1);
        let held = platform(&harness, gadget);
        assert_eq!((held.run, held.start_index), (PlatformRun::Stopped, 2));
        assert_eq!(pos(&harness, gadget), Vec3::new(170.0, 0.0, 150.0));
        assert!(harness.log().is_empty(), "a stop alone raises nothing");

        start(&mut harness.world, gadget).unwrap();
        harness.advance(Duration::from_secs(5));
        let reach = format!("7 reach 1 {SEELIE_ROUTE} 4 1");
        assert_eq!(harness.log(), [reach.as_str(), "7 arrive 4"]);
        let held = platform(&harness, gadget);
        assert_eq!((held.run, held.start_index), (PlatformRun::Stopped, 4));
        assert_eq!(pos(&harness, gadget), Vec3::new(190.0, 0.0, 150.0));
        assert_eq!(harness.sent::<PlatformStopRouteNotify>().len(), 1);
    }

    #[test]
    fn a_reach_stop_runs_its_triggers_before_the_stop_notify() {
        let source = seelie_group().replace(
            "Record(context, \"arrive \" .. evt.param3)",
            "RecordSent(context, \"arrive \" .. evt.param3)",
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let gadget = harness.gadget(group, 1).unwrap();
        start(&mut harness.world, gadget).unwrap();
        harness.advance(Duration::from_secs(5));
        harness.sent_kinds();

        start(&mut harness.world, gadget).unwrap();
        harness.advance(Duration::from_secs(5));

        let arrived = harness.log().pop().unwrap();
        let kinds: Vec<&str> = arrived
            .strip_prefix("7 arrive 4 after ")
            .unwrap()
            .split(',')
            .filter(|kind| *kind != "WorldPlayerRTTNotify")
            .collect();
        assert_eq!(kinds, ["PlatformStartRouteNotify"]);
        assert_eq!(harness.sent::<PlatformStopRouteNotify>().len(), 1);
    }

    #[test]
    fn a_seelie_started_at_its_one_way_end_stays_running_there_and_raises_nothing() {
        let (mut harness, gadget) = seelie();
        for _ in 0..2 {
            start(&mut harness.world, gadget).unwrap();
            harness.advance(Duration::from_secs(5));
        }

        harness.log();
        harness.sent_kinds();

        start(&mut harness.world, gadget).unwrap();
        harness.advance(Duration::from_secs(5));
        assert_eq!(harness.sent::<PlatformStartRouteNotify>().len(), 1);
        assert!(harness.log().is_empty());
        let held = platform(&harness, gadget);
        assert_eq!((held.run, held.start_index), (PlatformRun::Running, 4));
        assert!(held.reach_timer.is_none(), "no timer at a one way end");
    }

    #[test]
    fn a_restored_running_platform_arms_its_reach_timer_when_seen() {
        let source = seelie_group();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let gadget = harness.gadget(group, 1).unwrap();
        let part = PlatformPart {
            route_id: SEELIE_ROUTE,
            start_index: 0,
            run: PlatformRun::Running,
            point_id: 0,
        };

        let mut held = platform(&harness, gadget);
        assert!(restore(&mut held, part));
        let saved_at = last_point(&harness.world, scene, &mut held).map(|at| at.pos);
        assert_eq!(saved_at, Some(Vec3::new(150.0, 0.0, 150.0)));
        harness.world.entity_mut(gadget).insert(held);

        harness.enter(OWNER, scene, AT);
        assert!(platform(&harness, gadget).reach_timer.is_some());
        harness.advance(Duration::from_secs(5));
        let held = platform(&harness, gadget);
        assert_eq!((held.run, held.start_index), (PlatformRun::Stopped, 2));
    }

    #[test]
    fn a_point_array_platform_keeps_its_route_id() {
        let (mut harness, gadget) = watched(&point_array_platform());
        let changed = set_route(&mut harness.world, gadget, 8);
        assert!(matches!(changed, Err(GadgetError::FixedRoute(_))));
        set_route(&mut harness.world, gadget, 0).unwrap();
        assert!(harness.sent::<PlatformChangeRouteNotify>().is_empty());
    }

    #[test]
    fn setting_a_point_array_sends_its_route_and_starts_even_when_running() {
        let (mut harness, gadget) = watched(&point_array_platform());
        let set = setup(&[1, 3], RouteType::OneWay);
        set_point_array(&mut harness.world, gadget, set).unwrap();
        let set = setup(&[2], RouteType::OneWay);
        set_point_array(&mut harness.world, gadget, set).unwrap();
        let sent = harness.sent::<PlatformStartRouteNotify>();
        assert_eq!(sent.len(), 2);
        let first = sent[0].1.platform.as_ref().unwrap();
        assert_eq!(first.moving_platform_type, MovingPlatformType::ROUTE);
        assert_eq!(first.route_id, 0);
        assert!(first.is_started);
        let route = first.route.as_ref().unwrap();
        let xs: Vec<f32> = route
            .route_points
            .iter()
            .map(|point| point.position.as_ref().unwrap().x)
            .collect();
        assert_eq!(xs, [150.0, 170.0]);
        let second = sent[1].1.platform.as_ref().unwrap();
        assert_eq!(second.route.as_ref().unwrap().route_points.len(), 1);
        let held = platform(&harness, gadget);
        assert_eq!(held.point_array.unwrap().point_array_id, POINT_ARRAY);
    }

    #[test]
    fn an_unknown_point_array_or_point_is_an_unknown_route() {
        let (mut harness, gadget) = watched(&point_array_platform());
        let world = &mut harness.world;
        let unknown_array = PointArraySetup {
            point_array_id: 901,
            ..setup(&[1], RouteType::OneWay)
        };

        let error = set_point_array(world, gadget, unknown_array);
        assert!(matches!(error, Err(GadgetError::UnknownRoute(901))));
        let error = set_point_array(world, gadget, setup(&[1, 9], RouteType::OneWay));
        assert!(matches!(error, Err(GadgetError::UnknownRoute(POINT_ARRAY))));
        let error = set_point_array(world, gadget, setup(&[1], RouteType::Loop));
        assert!(matches!(error, Err(GadgetError::UnknownRoute(POINT_ARRAY))));
        let error = set_point_array(world, gadget, setup(&[1; 1001], RouteType::OneWay));
        assert!(matches!(error, Err(GadgetError::UnknownRoute(POINT_ARRAY))));
        let error = set_point_array(world, gadget, setup(&[], RouteType::OneWay));
        assert!(matches!(error, Err(GadgetError::UnknownRoute(POINT_ARRAY))));
        let unknown_empty = PointArraySetup {
            point_array_id: 901,
            ..setup(&[], RouteType::OneWay)
        };

        let error = set_point_array(world, gadget, unknown_empty);
        assert!(matches!(error, Err(GadgetError::UnknownRoute(901))));
        assert!(harness.sent::<PlatformStartRouteNotify>().is_empty());
        assert!(platform(&harness, gadget).point_array.is_none());
    }

    #[test]
    fn build_route_picks_the_official_move_and_rotate_params() {
        let by_velocity = point(Vec3::new(1.0, 2.0, 3.0));
        let by_time = PlatformPoint {
            velocity: 0.0,
            time: 1.5,
            rot_speed: 90.0,
            rotation: Vec3::new(0.0, 1.0, 0.0),
            ..point(Vec3::ZERO)
        };

        let still = PlatformPoint {
            velocity: 0.0,
            rot_axis: Vec3::new(1.0, 0.0, 0.0),
            rot_speed: 180.0,
            arrive_range: 0.5,
            ..point(Vec3::ZERO)
        };

        let route = build_route(
            &[&by_velocity, &by_time, &still],
            RouteType::Loop,
            false,
            AT,
        )
        .unwrap();
        assert_eq!(route.route_type, RouteType::Loop.code());
        let [velocity, time, axis] = route.route_points.as_slice() else {
            panic!("three points");
        };

        assert_eq!(
            velocity.move_params,
            Some(route_point::MoveParams::Velocity(2.0))
        );
        assert_eq!(
            velocity.rotate_params,
            Some(route_point::RotateParams::Rotation(to_vector(Vec3::ZERO)))
        );
        assert_eq!(time.move_params, Some(route_point::MoveParams::Time(1.5)));
        let half_turn = MathQuaternion {
            y: 1.0,
            w: std::f32::consts::FRAC_PI_2,
            ..MathQuaternion::default()
        };

        assert_eq!(
            time.rotate_params,
            Some(route_point::RotateParams::RotationSpeed(half_turn))
        );
        assert_eq!(axis.move_params, None);
        let turn = MathQuaternion {
            x: 1.0,
            w: std::f32::consts::PI,
            ..MathQuaternion::default()
        };

        assert_eq!(
            axis.rotate_params,
            Some(route_point::RotateParams::AxisSpeed(turn))
        );
        assert_eq!(axis.arrive_range, 0.5);
        assert!(
            route
                .route_points
                .iter()
                .all(|point| !point.has_reach_event)
        );
    }

    #[test]
    fn a_reciprocate_route_comes_back_through_its_inner_points() {
        let points = [1.0, 2.0, 3.0].map(|x| point(Vec3::new(x, 0.0, 0.0)));
        let refs: Vec<&PlatformPoint> = points.iter().collect();
        let route = build_route(&refs, RouteType::Reciprocate, false, AT).unwrap();
        let xs: Vec<f32> = route
            .route_points
            .iter()
            .map(|point| point.position.as_ref().unwrap().x)
            .collect();
        assert_eq!(xs, [1.0, 2.0, 3.0, 2.0]);
        let two = build_route(&refs[..2], RouteType::Reciprocate, false, AT).unwrap();
        assert_eq!(two.route_points.len(), 2);
    }

    #[test]
    fn a_platform_route_carries_no_reach_event_like_official_to_client() {
        let flagged = PlatformPoint { is_reach_event: true, ..point(Vec3::ZERO) };
        let plain = point(Vec3::ZERO);
        for route_type in [RouteType::OneWay, RouteType::Loop] {
            let route = build_route(&[&flagged, &plain, &plain], route_type, false, AT).unwrap();
            assert!(
                route
                    .route_points
                    .iter()
                    .all(|point| !point.has_reach_event)
            );
        }
    }

    #[test]
    fn turn_mode_puts_every_point_at_the_gadget() {
        let points = [
            point(Vec3::new(1.0, 0.0, 0.0)),
            point(Vec3::new(2.0, 0.0, 0.0)),
        ];
        let route = build_route(&[&points[0], &points[1]], RouteType::OneWay, true, AT).unwrap();
        assert!(
            route
                .route_points
                .iter()
                .all(|point| point.position == Some(to_vector(AT)))
        );
    }

    #[test]
    fn euler_angles_convert_like_unity_quaternion_euler() {
        let close = |rot: Vec3, expected: [f32; 4]| {
            let q = quaternion(rot);
            let got = [q.x, q.y, q.z, q.w];
            for (got, want) in got.iter().zip(expected) {
                assert!((got - want).abs() < 1e-5, "{rot:?}: {got} vs {want}");
            }
        };

        let half = std::f32::consts::FRAC_1_SQRT_2;
        close(Vec3::ZERO, [0.0, 0.0, 0.0, 1.0]);
        close(Vec3::new(0.0, 90.0, 0.0), [0.0, half, 0.0, half]);
        close(Vec3::new(90.0, 0.0, 0.0), [half, 0.0, 0.0, half]);
        close(Vec3::new(90.0, 90.0, 0.0), [0.5, 0.5, -0.5, 0.5]);
        close(Vec3::new(0.0, 90.0, 90.0), [0.5, 0.5, 0.5, 0.5]);
    }

    #[test]
    fn a_platform_appears_with_its_platform_info() {
        let source = group(&config_platform(false));
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let gadget = harness.gadget(group, 1).unwrap();
        let platform = appeared_platform(&mut harness, gadget);
        assert_eq!(platform.route_id, 7);
        assert!(!platform.is_started);
        assert_eq!(platform.pos_offset, Some(to_vector(Vec3::ZERO)));
        assert_eq!(platform.rot_offset, Some(MathQuaternion::default()));
    }

    fn appeared_platform(harness: &mut Harness, gadget: Entity) -> PlatformInfo {
        let id = harness.entity_id(gadget).raw();
        harness
            .sent::<SceneEntityAppearNotify>()
            .into_iter()
            .flat_map(|(_, notify)| notify.entity_list)
            .filter(|entity| entity.entity_id == id)
            .find_map(|entity| match entity.entity {
                Some(scene_entity_info::Entity::Gadget(info)) => info.platform,
                _ => None,
            })
            .expect("the appear carries the platform")
    }

    #[test]
    fn a_suite_refresh_rebuilds_a_running_platform_stopped_at_its_script_spot() {
        let (mut harness, gadget) = watched(&config_platform(false));
        let group = harness.world.get::<FromGroup>(gadget).unwrap().group;
        start(&mut harness.world, gadget).unwrap();
        harness.advance(Duration::from_secs(3));

        set_suite(&mut harness.world, group, 1, ChestRecords::Keep).unwrap();
        harness.settle();

        assert!(harness.world.get_entity(gadget).is_err());
        let rebuilt = harness.gadget(group, 1).unwrap();
        assert_eq!(platform(&harness, rebuilt).run, PlatformRun::Stopped);
        assert_eq!(pos(&harness, rebuilt), AT);
    }

    /// A point array platform at the array's first point, recording its reach and arrival events.
    fn point_array_seelie() -> (Harness, Entity) {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, pos = {{ x = 150, y = 0, z = 150 }}, level = 1, \
               gadget_id = {PLAIN}, is_use_point_array = true }} }}\n\
             triggers = {{\n\
               {{ config_id = 11, name = \"reach\", event = EventType.EVENT_PLATFORM_REACH_POINT, \
                 source = \"\", action = \"action_reach\", trigger_count = 0 }},\n\
               {{ config_id = 12, name = \"arrive\", event = EventType.EVENT_PLATFORM_ARRIVAL, \
                 source = \"\", action = \"action_arrive\", trigger_count = 0 }},\n\
             }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"reach\", \"arrive\" }}, \
               rand_weight = 100 }} }}\n\
             function action_reach(context, evt) Record(context, \"reach \" .. evt.param1 .. \
               \" \" .. evt.param2 .. \" \" .. evt.param3) end\n\
             function action_arrive(context, evt) Record(context, \"arrive \" .. evt.param3) end\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let gadget = harness.gadget(group, 1).unwrap();
        harness.sent_kinds();

        (harness, gadget)
    }

    #[test]
    fn a_point_array_platform_moves_along_its_points_and_raises_its_reach_point() {
        let (mut harness, gadget) = point_array_seelie();
        let set = setup(&[1, 2, 3], RouteType::OneWay);
        set_point_array(&mut harness.world, gadget, set).unwrap();
        harness.advance(Duration::from_secs(6));
        let at = platform_point_array(&mut harness.world, gadget).unwrap();
        assert_eq!(at, Some((POINT_ARRAY, 2)));
        assert_eq!(pos(&harness, gadget), Vec3::new(162.0, 0.0, 150.0));
        assert!(harness.log().is_empty());

        harness.advance(Duration::from_secs(4));
        let reach = format!("7 reach 1 {POINT_ARRAY} 3");
        assert_eq!(harness.log(), [reach.as_str(), "7 arrive 3"]);
        assert_eq!(pos(&harness, gadget), Vec3::new(170.0, 0.0, 150.0));
        let held = platform(&harness, gadget);
        assert_eq!(
            (held.run, held.start_index, held.point_id),
            (PlatformRun::Running, 2, 3)
        );
    }

    #[test]
    fn a_point_array_platform_first_travels_from_where_it_stands() {
        let (mut harness, gadget) = point_array_seelie();
        let set = setup(&[2, 3], RouteType::OneWay);
        set_point_array(&mut harness.world, gadget, set).unwrap();
        let sent = harness.sent::<PlatformStartRouteNotify>();
        let info = sent[0].1.platform.as_ref().unwrap();
        assert_eq!(info.start_scene_time, now(&harness, gadget) + 5000);

        harness.advance(Duration::from_millis(2500));
        assert_eq!(
            platform_point_array(&mut harness.world, gadget).unwrap(),
            Some((POINT_ARRAY, 0))
        );
        assert_eq!(pos(&harness, gadget), Vec3::new(155.0, 0.0, 150.0));
    }

    #[test]
    fn a_rotation_turns_a_point_array_platform_in_place_and_raises_its_one_way_end() {
        let (mut harness, gadget) = point_array_seelie();
        let rot = Vec3::new(0.0, 300.0, 0.0);
        harness
            .world
            .entity_mut(gadget)
            .insert(Transform { pos: AT, rot });

        rotate_by_speed_and_angle(&mut harness.world, gadget, 180.0, 90.0).unwrap();

        let sent = harness.sent::<PlatformStartRouteNotify>();
        assert_eq!(sent.len(), 1);
        let info = sent[0].1.platform.as_ref().unwrap();
        assert_eq!(info.moving_platform_type, MovingPlatformType::ROUTE);
        let route = info.route.as_ref().unwrap();
        assert_eq!(route.route_type, RouteType::OneWay.code());
        let [point] = route.route_points.as_slice() else {
            panic!("one point: {route:?}");
        };

        assert_eq!(point.position, Some(to_vector(AT)));
        let turned = MathQuaternion {
            y: 30.0,
            w: 180f32.to_radians(),
            ..MathQuaternion::default()
        };

        let rotate = Some(route_point::RotateParams::RotationSpeed(turned));
        assert_eq!(point.rotate_params, rotate);
        let held = platform(&harness, gadget);
        assert_eq!(held.point_array.unwrap().point_array_id, 0);
        assert!(harness.log().is_empty());

        harness.advance(Duration::from_secs(1));
        let transform = harness.world.get::<Transform>(gadget).unwrap();
        assert_eq!(transform.pos, AT);
        assert!((transform.rot.y - 30.0).abs() < 1e-3, "{:?}", transform.rot);
        assert_eq!(harness.log(), ["7 reach 1 0 1", "7 arrive 1"]);
    }

    #[test]
    fn only_a_point_array_platform_rotates() {
        let (mut harness, gadget) = watched(&config_platform(false));
        let config = rotate_by_speed_and_angle(&mut harness.world, gadget, 180.0, 90.0);
        assert!(matches!(config, Err(GadgetError::NotAPlatform(_))));
        let (mut harness, gadget) = watched(&format!("gadget_id = {PLAIN}"));
        let plain = rotate_by_speed_and_angle(&mut harness.world, gadget, 180.0, 90.0);
        assert!(matches!(plain, Err(GadgetError::NotAPlatform(_))));
        assert!(harness.sent::<PlatformStartRouteNotify>().is_empty());
    }

    #[test]
    fn only_a_point_array_platform_reports_its_point_array() {
        let (mut harness, gadget) = watched(&point_array_platform());
        assert_eq!(
            platform_point_array(&mut harness.world, gadget).unwrap(),
            Some((0, 0))
        );
        let (mut harness, gadget) = watched(&config_platform(false));
        assert_eq!(
            platform_point_array(&mut harness.world, gadget).unwrap(),
            None
        );
        let (mut harness, gadget) = watched(&format!("gadget_id = {PLAIN}"));
        let plain = platform_point_array(&mut harness.world, gadget);
        assert!(matches!(plain, Err(GadgetError::NotAPlatform(_))));
    }

    #[test]
    fn the_next_route_index_moves_a_stopped_platform_on_and_wraps() {
        let (mut harness, gadget) = watched(&config_platform(false));
        set_route_index_to_next(&mut harness.world, gadget).unwrap();
        assert_eq!(platform(&harness, gadget).start_index, 1);
        set_route_index_to_next(&mut harness.world, gadget).unwrap();
        assert_eq!(
            platform(&harness, gadget).start_index,
            0,
            "a one way end wraps too"
        );

        start(&mut harness.world, gadget).unwrap();
        let running = set_route_index_to_next(&mut harness.world, gadget);
        assert!(matches!(running, Err(GadgetError::Started(_))));

        let (mut harness, gadget) = watched(&point_array_platform());
        let unset = set_route_index_to_next(&mut harness.world, gadget);
        assert!(matches!(unset, Err(GadgetError::UnknownRoute(_))));
    }

    #[test]
    fn leaving_a_view_brings_a_running_platform_up_to_date() {
        let (mut harness, gadget) = watched(&config_platform(false));
        start(&mut harness.world, gadget).unwrap();
        harness.advance(Duration::from_millis(3_500));
        assert_eq!(pos(&harness, gadget), Vec3::new(156.0, 0.0, 150.0));

        on_exited_view(&mut harness.world, OWNER, &[gadget]);
        assert_eq!(pos(&harness, gadget), Vec3::new(157.0, 0.0, 150.0));
    }

    #[test]
    fn a_platform_leaving_the_scene_is_not_updated_on_its_way_out() {
        let (mut harness, gadget) = seelie();
        start(&mut harness.world, gadget).unwrap();
        harness.advance(Duration::from_secs(5));
        start(&mut harness.world, gadget).unwrap();
        let timer = harness
            .world
            .get_mut::<Platform>(gadget)
            .unwrap()
            .reach_timer
            .take()
            .unwrap();
        cancel(&mut harness.world, timer);
        harness.advance(Duration::from_secs(5));
        harness.log();
        harness.sent_kinds();

        let removed = VisionContext { kind: VisionType::REMOVE, param: 0 };

        open_shen_world_scene::entity::despawn_entities(&mut harness.world, &[gadget], removed);
        harness.settle();
        assert!(
            harness.log().is_empty(),
            "no arrival from a vanishing platform"
        );
        assert!(harness.sent::<PlatformStopRouteNotify>().is_empty());
    }

    #[test]
    fn a_stop_keeps_the_point_array_point_passed_since_the_last_update() {
        let (mut harness, gadget) = point_array_seelie();
        // A loop with no reach event arms no reach timer, so nothing updates on the way.
        let set = setup(&[1, 2], RouteType::Loop);
        set_point_array(&mut harness.world, gadget, set).unwrap();
        harness.advance(Duration::from_secs(6));
        stop(&mut harness.world, gadget).unwrap();
        assert_eq!(
            platform_point_array(&mut harness.world, gadget).unwrap(),
            Some((POINT_ARRAY, 2))
        );
    }

    /// A flow group whose disk starts the seelie route's platform at point 2.
    fn flow_disk_group() -> String {
        format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLATFORM}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, route_id = {SEELIE_ROUTE}, \
               start_route = false }} }}\n\
             init_config = {{ io_type = 1, suite = 1 }}\n\
             suite_disk = {{ [1] = {{ gadgets = {{ {{ config_id = 1, state = 0, platform_info = \
               {{ point_id = 0, move_type = 1, route_id = 0, route_index = 2, is_started = true }} \
               }} }} }} }}\n"
        )
    }

    #[test]
    fn a_disk_started_platform_appears_with_no_start_time_like_official() {
        let source = flow_disk_group();
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let gadget = harness.gadget(group, 1).unwrap();
        harness.advance(Duration::from_secs(5));
        let loaded_ms = now(&harness, gadget);
        assert!(loaded_ms > 0);

        harness.enter(OWNER, scene, AT);

        let appeared = appeared_platform(&mut harness, gadget);
        let timing = |info: &PlatformInfo| {
            let times = (info.start_route_time, info.start_scene_time);
            (info.is_started, info.start_index, times)
        };

        assert_eq!(timing(&appeared), (true, 2, (0, 0)));
        let seen = platform_info(&harness.world, gadget).unwrap();
        assert_eq!(seen.start_scene_time, now(&harness, gadget));
    }

    #[test]
    fn a_flow_disk_platform_spawns_at_its_route_index_in_its_run_state() {
        let source = flow_disk_group();
        let (harness, gadget) = {
            let mut harness = Harness::new(&[(7, AT, source.as_str())]);
            let scene = harness.big_world();
            let group = harness.load(scene, 7);
            let gadget = harness.gadget(group, 1).unwrap();
            (harness, gadget)
        };

        let held = platform(&harness, gadget);
        assert_eq!(
            (held.route_id, held.start_index, held.run, held.start_route),
            (SEELIE_ROUTE, 2, PlatformRun::Running, false)
        );
        let at = Vec3::new(170.0, 0.0, 150.0);
        assert_eq!((pos(&harness, gadget), held.from), (at, at));
    }
}
