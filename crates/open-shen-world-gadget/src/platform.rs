//! Platforms on routes: start, stop and route changes; the client simulates the movement.

use open_shen_ecs::prelude::*;
use open_shen_lua::GadgetScript;
use open_shen_proto::game::{
    MathQuaternion, MovingPlatformType, PlatformChangeRouteNotify, PlatformInfo,
    PlatformStartRouteNotify, PlatformStopRouteNotify, Route, RoutePoint, route_point,
};
use open_shen_resources::PlatformPoint;
use open_shen_types::{SceneId, Uid, Vec3};
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::SceneRoot;
use tracing::debug;

use crate::consts::GadgetType;
use crate::error::GadgetError;

/// Official `PlatformRoute::MAX_ROUTE_POINT_NUM`.
const MAX_ROUTE_POINTS: usize = 1000;

/// Official `MovingPlatformType` `USE_CONFIG` and `ROUTE`; `ABILITY` platforms are 044's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformKind {
    Config,
    PointArray,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformRun {
    Stopped,
    Running,
}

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
}

#[derive(Component, Clone, Debug, PartialEq)]
pub struct Platform {
    pub kind: PlatformKind,
    /// The scene route a `Config` platform follows; 0 is none.
    pub route_id: u32,
    pub start_route: bool,
    pub run: PlatformRun,
    pub start_index: i32,
    pub start_scene_ms: u32,
    pub stop_scene_ms: u32,
    pub point_array: Option<PointArrayRoute>,
    pub entered_sight: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PointArrayRoute {
    pub point_array_id: u32,
    pub route: Route,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PointArraySetup {
    pub point_array_id: u32,
    pub point_ids: Vec<u32>,
    pub route_type: RouteType,
    pub turn_mode: bool,
}

/// A saved route id platform, official `GadgetPlatformBin`; on the entity only until its spawn.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlatformPart {
    pub route_id: u32,
    pub start_index: i32,
    pub run: PlatformRun,
}

impl Platform {
    /// Official `genGroupEntityParam`: `is_use_point_array` first, then the excel type.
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
            run: PlatformRun::Stopped,
            start_index: script.route_index,
            start_scene_ms: 0,
            stop_scene_ms: 0,
            point_array: None,
            entered_sight: false,
        })
    }

    /// Without route simulation, a nonzero route id counts as a route the client knows.
    pub fn has_route(&self) -> bool {
        match self.kind {
            PlatformKind::Config => self.route_id != 0,
            PlatformKind::PointArray => self.point_array.is_some(),
        }
    }

    pub(crate) fn part(&self) -> Option<PlatformPart> {
        (self.kind == PlatformKind::Config).then_some(PlatformPart {
            route_id: self.route_id,
            start_index: self.start_index,
            run: self.run,
        })
    }

    /// Official `fromBin`: a zero saved route id keeps the script's.
    pub(crate) fn restore(&mut self, part: PlatformPart) {
        if part.route_id != 0 {
            self.route_id = part.route_id;
        }
        self.start_index = part.start_index;
        self.run = part.run;
    }
}

pub fn start(world: &mut World, gadget: Entity) -> Result<(), GadgetError> {
    let now = scene_time(world, gadget);
    let mut platform = world
        .get_mut::<Platform>(gadget)
        .ok_or(GadgetError::NotAPlatform(gadget))?;
    if !platform.has_route() {
        return Err(GadgetError::UnknownRoute(platform.route_id));
    }
    if platform.run == PlatformRun::Running {
        return Ok(());
    }

    platform.run = PlatformRun::Running;
    platform.start_scene_ms = now;
    platform.stop_scene_ms = 0;

    notify(world, gadget, Notify::Start, now);
    Ok(())
}

/// Official also moves the gadget to its simulated stop point; the client keeps its own.
pub fn stop(world: &mut World, gadget: Entity) -> Result<(), GadgetError> {
    let now = scene_time(world, gadget);
    let mut platform = world
        .get_mut::<Platform>(gadget)
        .ok_or(GadgetError::NotAPlatform(gadget))?;
    if !platform.has_route() {
        return Err(GadgetError::UnknownRoute(platform.route_id));
    }
    if platform.run == PlatformRun::Stopped {
        return Ok(());
    }

    platform.run = PlatformRun::Stopped;
    platform.start_scene_ms = now;
    platform.stop_scene_ms = now;

    notify(world, gadget, Notify::Stop, now);
    Ok(())
}

/// Official `changeRouteId`; a running platform restarts on the new route without a start notify.
pub fn set_route(world: &mut World, gadget: Entity, route_id: u32) -> Result<(), GadgetError> {
    let now = scene_time(world, gadget);
    let mut platform = world
        .get_mut::<Platform>(gadget)
        .ok_or(GadgetError::NotAPlatform(gadget))?;
    if platform.route_id == route_id {
        return Ok(());
    }
    if platform.kind == PlatformKind::PointArray {
        return Err(GadgetError::FixedRoute(gadget));
    }
    if route_id == 0 {
        return Err(GadgetError::UnknownRoute(route_id));
    }

    platform.route_id = route_id;
    platform.start_index = 0;
    platform.stop_scene_ms = 0;
    if platform.run == PlatformRun::Running {
        platform.start_scene_ms = now;
    }

    notify(world, gadget, Notify::Change, now);
    Ok(())
}

/// Official `SetPlatformPointArray`: builds the route and starts it, even when already running.
pub fn set_point_array(
    world: &mut World,
    gadget: Entity,
    setup: PointArraySetup,
) -> Result<(), GadgetError> {
    let is_point_array = world
        .get::<Platform>(gadget)
        .is_some_and(|platform| platform.kind == PlatformKind::PointArray);
    let (Some(scene), Some(transform), true) = (
        scene_id(world, gadget),
        world.get::<Transform>(gadget),
        is_point_array,
    ) else {
        return Err(GadgetError::NotAPlatform(gadget));
    };
    let at = transform.pos;

    let unknown = || GadgetError::UnknownRoute(setup.point_array_id);
    if setup.point_ids.is_empty() || setup.point_ids.len() > MAX_ROUTE_POINTS {
        return Err(unknown());
    }
    let data = world.resource::<GameData>().0.clone();
    let array = data
        .scene()
        .point_arrays
        .get(scene, setup.point_array_id)
        .ok_or_else(unknown)?;
    let points: Option<Vec<&PlatformPoint>> = setup
        .point_ids
        .iter()
        .map(|point_id| array.point(*point_id))
        .collect();
    let route = points
        .and_then(|points| build_route(&points, setup.route_type, setup.turn_mode, at))
        .ok_or_else(unknown)?;

    let now = scene_time(world, gadget);
    let Some(mut platform) = world.get_mut::<Platform>(gadget) else {
        return Err(GadgetError::NotAPlatform(gadget));
    };
    platform.point_array = Some(PointArrayRoute {
        point_array_id: setup.point_array_id,
        route,
    });
    platform.start_index = 0;
    platform.run = PlatformRun::Running;
    platform.start_scene_ms = now;
    platform.stop_scene_ms = 0;

    notify(world, gadget, Notify::Start, now);
    Ok(())
}

/// Official `findScenePointArrayPoint`, in the scene `scene` roots.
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

/// Official `initByPointArray`, `toClient` (no `has_reach_event`); `None`: loop under two points.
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

/// Official `getPlatformInfo`; `start_rot` is the gadget's, not a simulated start transform.
pub(crate) fn platform_info(world: &World, gadget: Entity) -> Option<PlatformInfo> {
    let platform = world.get::<Platform>(gadget)?;
    let rot = world
        .get::<Transform>(gadget)
        .map_or(Vec3::ZERO, |transform| transform.rot);
    let (moving_platform_type, route_id) = match platform.kind {
        PlatformKind::Config => (MovingPlatformType::USE_CONFIG, platform.route_id),
        PlatformKind::PointArray => (MovingPlatformType::ROUTE, 0),
    };

    Some(PlatformInfo {
        route_id,
        start_index: platform.start_index,
        start_scene_time: platform.start_scene_ms,
        is_started: platform.run == PlatformRun::Running,
        start_rot: Some(quaternion(rot)),
        stop_scene_time: platform.stop_scene_ms,
        pos_offset: Some(to_vector(Vec3::ZERO)),
        // Official's `PlatformParam` default, `w` 0 included, not the identity.
        rot_offset: Some(MathQuaternion::default()),
        moving_platform_type,
        is_active: true,
        route: platform
            .point_array
            .as_ref()
            .map(|array| array.route.clone()),
        ..PlatformInfo::default()
    })
}

/// Official `Quaternion::fromEuler`: degrees, applied as `y * x * z`, like Unity.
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

/// 040's `ViewHooks::entered`: official `onEnterPlayerView` starts a `start_route` platform once.
pub(crate) fn on_entered_view(world: &mut World, _: Uid, entities: &[Entity]) {
    for entity in entities {
        let Some(mut platform) = world.get_mut::<Platform>(*entity) else {
            continue;
        };
        if platform.entered_sight {
            continue;
        }
        platform.entered_sight = true;
        if !platform.start_route || !platform.has_route() {
            continue;
        }

        if let Err(error) = start(world, *entity) {
            debug!("first sight start of {entity}: {error}");
        }
    }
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
    use open_shen_proto::game::{SceneEntityAppearNotify, scene_entity_info};

    use super::*;
    use crate::state::revert_to_script;
    use crate::testing::{Harness, OWNER, PLAIN, PLATFORM, POINT_ARRAY, gadget_script};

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
        format!("gadget_id = {PLATFORM}, route_id = 7, start_route = {start_route}")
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
        assert_eq!((info.route_id, info.start_index), (7, 0));
        assert_eq!((info.start_scene_time, info.stop_scene_time), (at, 0));
        assert!(info.is_started && info.is_active);
        assert_eq!(info.moving_platform_type, MovingPlatformType::USE_CONFIG);
        assert!(info.route.is_none());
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
        set_route(&mut harness.world, gadget, 8).unwrap();
        set_route(&mut harness.world, gadget, 8).unwrap();
        let sent = harness.sent::<PlatformChangeRouteNotify>();
        assert_eq!(sent.len(), 1, "the same route id sends nothing");
        let info = sent[0].1.platform.as_ref().unwrap();
        assert_eq!((info.route_id, info.start_index), (8, 0));
        assert!(!info.is_started);
        let zero = set_route(&mut harness.world, gadget, 0);
        assert!(matches!(zero, Err(GadgetError::UnknownRoute(0))));
        assert_eq!(platform(&harness, gadget).route_id, 8);
    }

    #[test]
    fn a_running_platform_restarts_on_a_route_change_without_a_start_notify() {
        let (mut harness, gadget) = watched(&config_platform(false));
        start(&mut harness.world, gadget).unwrap();
        harness.sent::<PlatformStartRouteNotify>();
        harness.advance(Duration::from_secs(4));
        let at = now(&harness, gadget);
        set_route(&mut harness.world, gadget, 8).unwrap();
        assert!(harness.sent::<PlatformStartRouteNotify>().is_empty());
        let sent = harness.sent::<PlatformChangeRouteNotify>();
        let info = sent[0].1.platform.as_ref().unwrap();
        assert!(info.is_started);
        assert_eq!(info.start_scene_time, at);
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
        let flagged = PlatformPoint {
            is_reach_event: true,
            ..point(Vec3::ZERO)
        };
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
        let id = harness.entity_id(gadget).raw();
        let platform = harness
            .sent::<SceneEntityAppearNotify>()
            .into_iter()
            .flat_map(|(_, notify)| notify.entity_list)
            .filter(|entity| entity.entity_id == id)
            .find_map(|entity| match entity.entity {
                Some(scene_entity_info::Entity::Gadget(info)) => info.platform,
                _ => None,
            })
            .expect("the appear carries the platform");
        assert_eq!(platform.route_id, 7);
        assert!(!platform.is_started);
        assert_eq!(platform.pos_offset, Some(to_vector(Vec3::ZERO)));
        assert_eq!(platform.rot_offset, Some(MathQuaternion::default()));
    }

    #[test]
    fn a_suite_refresh_revert_leaves_a_running_platform_running() {
        let (mut harness, gadget) = watched(&config_platform(false));
        start(&mut harness.world, gadget).unwrap();
        let script = open_shen_lua::GadgetScript {
            gadget_id: PLATFORM,
            route_id: Some(7),
            ..gadget_script()
        };
        revert_to_script(&mut harness.world, gadget, &script);
        assert_eq!(platform(&harness, gadget).run, PlatformRun::Running);
        assert!(harness.sent::<PlatformStopRouteNotify>().is_empty());
    }
}
