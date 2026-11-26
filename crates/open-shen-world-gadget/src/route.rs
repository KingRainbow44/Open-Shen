//! Official `PlatformRoute` for a scene route or a point array, and the `PlatformComp` simulation.

use open_shen_resources::{PlatformPoint, RotType, RouteWaypoint, SceneRoute, SceneRouteType};
use open_shen_types::Vec3;

use crate::platform::{Platform, PlatformRun};
use crate::rotation::{
    AxisAngle, angle_axis, delta_degrees, round_turn, spin, turn_towards, turned,
};

/// Official `FLT_EPSILON`: a slower waypoint fails `PlatformRoute::init`.
const MIN_VELOCITY: f32 = f32::EPSILON;
/// Official `simulateRoute` gives up after this many points.
const MAX_STEPS: usize = 1000;
/// Official `checkNextReachTriggerPoint` never waits longer.
const MAX_CHECK_MS: u32 = 10_000;

/// Official `Transform`: a position and euler degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Pose {
    pub pos: Vec3,
    pub rot: Vec3,
}

#[derive(Clone, Debug, PartialEq)]
struct SimPoint {
    pos: Vec3,
    velocity: f32,
    wait_ms: u32,
    to_next_ms: u32,
    reach_event: bool,
    reach_stop: bool,
    point_id: u32,
    /// A point array point's pace and turn; a scene waypoint has neither.
    array: Option<ArrayMotion>,
    /// Official `rotation`: the reach dir under a rot type, else the gadget's rotation.
    rot: Vec3,
    /// Official `dir_leave_the_point`, chosen the same way.
    leave_rot: Vec3,
    /// Official `axis_angle_wait_the_point`.
    wait_turn: AxisAngle,
    /// Official `axis_angle_to_next_point`.
    move_turn: AxisAngle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ArrayMotion {
    pace: Pace,
    turn: Turn,
}

/// Official `ArrayRoutePoint::move_params`.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pace {
    Velocity(f32),
    Seconds(f32),
    Still,
}

/// Official `ArrayRoutePoint::rotate_params`, speeds in degrees a second.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Turn {
    Face(Vec3),
    Towards { to: Vec3, degrees_per_s: f32 },
    Spin { axis: Vec3, degrees_per_s: f32 },
}

impl ArrayMotion {
    /// Official `initByPointArray`: velocity, else time; a still axis faces or turns to `rotation`.
    fn of(point: &PlatformPoint) -> Self {
        let pace = if point.velocity > 0.0 {
            Pace::Velocity(point.velocity)
        } else if point.time > 0.0 {
            Pace::Seconds(point.time)
        } else {
            Pace::Still
        };
        let turn = if point.rot_axis != Vec3::ZERO {
            Turn::Spin {
                axis: point.rot_axis,
                degrees_per_s: point.rot_speed,
            }
        } else if point.rot_speed != 0.0 {
            Turn::Towards {
                to: point.rotation,
                degrees_per_s: point.rot_speed,
            }
        } else {
            Turn::Face(point.rotation)
        };

        Self { pace, turn }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SimRoute {
    points: Vec<SimPoint>,
    kind: SceneRouteType,
    total_ms: u32,
    by_time: bool,
    reach_trigger: bool,
    rot_type: RotType,
    /// Official `getAxisByRotAngleType` of the route's `rotAngleType`.
    angle_axis: Vec3,
    /// Official `init` failed: only the points before the failure, no legs, never advancing.
    pub half_built: bool,
    /// The point array a `PointArray` platform's route was built from.
    pub array_id: Option<u32>,
}

/// Official `PlatformSimulateResult`; `from` is its `platform_transform`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Simulated {
    pub index: i32,
    pub route_time_ms: u32,
    pub left_temp_ms: u32,
    pub pos: Vec3,
    pub rot: Vec3,
    pub from: Vec3,
    pub from_rot: Vec3,
    pub point_id: u32,
    pub reached: Vec<i32>,
    pub stop: bool,
    /// Official `simulatePlatformFromStartTime` failed on a missing point: the platform's state.
    pub failed: bool,
    ignore_reach: bool,
}

impl SimRoute {
    /// Official `PlatformRoute::init`, gadget at `init_rot`; a still waypoint or none half builds.
    pub(crate) fn new(route: &SceneRoute, init_rot: Vec3) -> Self {
        let kept = route
            .points
            .iter()
            .take_while(|point| point.target_velocity >= MIN_VELOCITY);
        let mut points: Vec<(SimPoint, &RouteWaypoint)> = kept
            .map(|point| (scene_point(point, route.rot_type, init_rot), point))
            .collect();
        let reach_trigger = points
            .iter()
            .any(|(point, _)| point.reach_event || point.reach_stop);
        let mut built = Self {
            points: Vec::new(),
            kind: route.route_type,
            total_ms: 0,
            by_time: route.is_simulate_temp_route_by_time,
            reach_trigger,
            rot_type: route.rot_type,
            angle_axis: angle_axis(route.rot_angle_type),
            half_built: true,
            array_id: None,
        };
        if points.is_empty() || points.len() < route.points.len() {
            built.points = points.into_iter().map(|(point, _)| point).collect();
            return built;
        }

        if !route.is_forward {
            points.reverse();
        }
        if route.route_type == SceneRouteType::Reciprocate && points.len() > 2 {
            let back: Vec<_> = points[1..points.len() - 1].iter().rev().cloned().collect();
            points.extend(back);
        }
        let count = points.len();
        for index in 0..count {
            let next = &points[(index + 1) % count].0;
            points[index].0.to_next_ms = travel_ms(points[index].0.pos, next);
        }
        built.turn_points(&mut points);
        let legs = match route.route_type {
            SceneRouteType::OneWay => count - 1,
            SceneRouteType::Loop | SceneRouteType::Reciprocate => count,
        };
        built.points = points.into_iter().map(|(point, _)| point).collect();
        built.total_ms = built.points[..legs].iter().fold(0u32, |total, point| {
            total
                .saturating_add(point.wait_ms)
                .saturating_add(point.to_next_ms)
        });
        built.half_built = false;

        built
    }

    /// Official `init`'s last pass: `calcAxisAngleWait` and `calcAxisAngleMove` for each point.
    fn turn_points(&self, points: &mut [(SimPoint, &RouteWaypoint)]) {
        let count = points.len();
        for index in 0..count {
            let next = (index + 1) % count;
            let (point, config) = &points[index];
            let wait_turn = match self.rot_type {
                RotType::None => AxisAngle::default(),
                RotType::Angle => self.angle_turn(point.wait_ms, config.rot_angle_wait_speed),
                RotType::Round => {
                    round_turn(point.rot, point.leave_rot, config.rot_round_wait_rounds)
                }
            };
            let (to, to_config) = &points[next];
            let move_turn = match self.rot_type {
                _ if next == index => AxisAngle::default(),
                RotType::None => AxisAngle::default(),
                RotType::Angle => self.angle_turn(point.to_next_ms, to_config.rot_angle_move_speed),
                RotType::Round => {
                    round_turn(point.leave_rot, to.rot, to_config.rot_round_reach_rounds)
                }
            };
            points[index].0.wait_turn = wait_turn;
            points[index].0.move_turn = move_turn;
        }
    }

    /// Official `calcAxisAngle(angle_type, speed, time)`: `(int)time * speed / 1000` degrees.
    fn angle_turn(&self, time_ms: u32, degrees_per_s: f32) -> AxisAngle {
        AxisAngle {
            axis: self.angle_axis,
            angle: time_ms as i32 as f32 * degrees_per_s / 1000.0,
        }
    }

    /// Official `initByPointArray` from `at`; `None` for a loop or reciprocate under two points.
    pub(crate) fn from_point_array(
        array_id: u32,
        points: &[&PlatformPoint],
        kind: SceneRouteType,
        by_time: bool,
        turn_mode: bool,
        at: Pose,
    ) -> Option<Self> {
        let last = points.len().saturating_sub(1);
        let mut route: Vec<SimPoint> = points
            .iter()
            .enumerate()
            .map(|(index, point)| SimPoint {
                pos: point.position,
                velocity: 0.0,
                wait_ms: 0,
                to_next_ms: 0,
                // Official `is_trigger_one_way_end`, which nothing turns off.
                reach_event: point.is_reach_event
                    || (kind == SceneRouteType::OneWay && index == last),
                reach_stop: false,
                point_id: point.point_id,
                array: Some(ArrayMotion::of(point)),
                rot: Vec3::ZERO,
                leave_rot: Vec3::ZERO,
                wait_turn: AxisAngle::default(),
                move_turn: AxisAngle::default(),
            })
            .collect();
        if kind == SceneRouteType::Reciprocate && route.len() > 2 {
            let back: Vec<SimPoint> = route[1..route.len() - 1].iter().rev().cloned().collect();
            route.extend(back);
        }
        let cyclic = kind != SceneRouteType::OneWay;
        if cyclic && route.len() < 2 {
            return None;
        }

        let motion = |point: &SimPoint| point.array.expect("built from point array points");
        let mut prev = at;
        for index in 0..route.len() {
            let mut time_ms = 0;
            prev = arrive(&route[index], motion(&route[index]), prev, &mut time_ms);
            if index > 0 {
                route[index - 1].to_next_ms = time_ms;
            }
        }
        if cyclic {
            let mut time_ms = 0;
            arrive(&route[0], motion(&route[0]), prev, &mut time_ms);
            let end = route.len() - 1;
            route[end].to_next_ms = time_ms;
        }
        if turn_mode {
            for point in &mut route {
                point.pos = at.pos;
            }
        }

        Some(Self {
            total_ms: route
                .iter()
                .fold(0u32, |total, point| total.saturating_add(point.to_next_ms)),
            reach_trigger: route.iter().any(|point| point.reach_event),
            points: route,
            kind,
            by_time,
            rot_type: RotType::None,
            angle_axis: Vec3::ZERO,
            half_built: false,
            array_id: Some(array_id),
        })
    }

    fn point(&self, index: i32) -> Option<&SimPoint> {
        usize::try_from(index)
            .ok()
            .and_then(|index| self.points.get(index))
    }

    /// Official `getNextIndex`: wraps on every route type, a one way end included; empty stays.
    pub(crate) fn next(&self, index: i32) -> i32 {
        let count = self.points.len() as i32;
        if count == 0 {
            return index;
        }
        (index + 1) % count
    }

    /// Official `getNextPoint()->route_index`, 0 on a half built route, which never set one.
    pub(crate) fn next_route_index(&self, index: i32) -> Option<i32> {
        let next = self.next(index);
        self.point(next)?;
        Some(if self.half_built { 0 } else { next })
    }

    /// Official `getPositionAndRotationByIndex`, turned only on a `ROT_ROUND` route.
    pub(crate) fn pose(&self, index: i32, rot: Vec3) -> Option<Pose> {
        let point = self.point(index)?;
        let rot = match self.rot_type {
            RotType::Round => point.rot,
            RotType::None | RotType::Angle => rot,
        };

        Some(Pose {
            pos: point.pos,
            rot,
        })
    }

    pub(crate) fn point_id(&self, index: i32) -> Option<u32> {
        self.point(index).map(|point| point.point_id)
    }

    /// A reciprocate route's last point is the first one on its way back.
    pub(crate) fn last_point_id(&self) -> Option<u32> {
        self.points.last().map(|point| point.point_id)
    }

    fn at_one_way_end(&self, index: i32) -> bool {
        self.kind == SceneRouteType::OneWay && index + 1 >= self.points.len() as i32
    }

    /// Official `simulateTowardsThisPointByTime`, `RoutePoint`'s or `ArrayRoutePoint`'s.
    fn towards(&self, index: i32, prev: Pose, time_ms: u32, temp: bool, out: &mut Simulated) {
        let Some(target) = self.point(index) else {
            return;
        };
        if let Some(motion) = target.array {
            self.towards_array(index, motion, prev, time_ms, temp, out);
            return;
        }

        let travel = if temp && self.by_time {
            out.left_temp_ms.saturating_add(time_ms)
        } else {
            travel_ms(prev.pos, target)
        };
        if time_ms < travel {
            let progress = (time_ms as f32 / travel as f32).min(1.0);
            out.pos = prev.pos + (target.pos - prev.pos) * progress;
            out.rot = self.moving_rot(target, prev.rot, progress);
            out.route_time_ms = time_ms;
            out.from = prev.pos;
            return;
        }
        out.pos = target.pos;
        out.rot = self.arrived_rot(target, prev.rot, time_ms);
        let done = target.wait_ms.saturating_add(travel);
        out.route_time_ms = time_ms.min(done);
        if out.route_time_ms < done {
            out.from = prev.pos;
            return;
        }

        self.reach(index, out);
    }

    /// Moving to `target`: official reads the target's own next leg, not the leg travelled.
    fn moving_rot(&self, target: &SimPoint, prev: Vec3, progress: f32) -> Vec3 {
        match self.rot_type {
            RotType::None => prev,
            RotType::Angle => {
                let angle = target.wait_turn.angle + progress * target.move_turn.angle;
                let turn = AxisAngle {
                    axis: self.angle_axis,
                    angle,
                };
                turned(target.rot, turn)
            }
            RotType::Round => {
                let turn = AxisAngle {
                    angle: progress * target.move_turn.angle,
                    ..target.move_turn
                };
                turned(target.leave_rot, turn)
            }
        }
    }

    /// At `target`: official's wait progress counts the whole `time_ms`, travel included.
    fn arrived_rot(&self, target: &SimPoint, prev: Vec3, time_ms: u32) -> Vec3 {
        if target.wait_ms == 0 {
            return target.rot;
        }

        let progress = time_ms.min(target.wait_ms) as f32 / target.wait_ms as f32;
        let axis = match self.rot_type {
            RotType::None => return prev,
            RotType::Angle => self.angle_axis,
            RotType::Round => target.wait_turn.axis,
        };
        let turn = AxisAngle {
            axis,
            angle: progress * target.wait_turn.angle,
        };

        turned(target.rot, turn)
    }

    /// Official `ArrayRoutePoint::simulateTowardsThisPointByTime`, from `out.route_time_ms`.
    fn towards_array(
        &self,
        index: i32,
        motion: ArrayMotion,
        prev: Pose,
        time_ms: u32,
        temp: bool,
        out: &mut Simulated,
    ) {
        let Some(target) = self.point(index) else {
            return;
        };
        let base = out.route_time_ms;
        let total = if temp && self.by_time {
            base.saturating_add(time_ms)
                .saturating_add(out.left_temp_ms)
        } else if let Turn::Towards { to, degrees_per_s } = motion.turn {
            if degrees_per_s == 0.0 {
                base
            } else {
                ms(base as f32 + delta_degrees(prev.rot, to) * 1000.0 / degrees_per_s)
            }
        } else {
            match motion.pace {
                Pace::Velocity(velocity) => {
                    ms(base as f32 + prev.pos.distance(target.pos) * 1000.0 / velocity)
                }
                // Official replaces the elapsed time here instead of adding to it.
                Pace::Seconds(seconds) => ms(1000.0 * seconds),
                Pace::Still => base,
            }
        };
        out.route_time_ms = base.saturating_add(time_ms).min(total);

        let rest = total.saturating_sub(base);
        let progress = if rest == 0 {
            1.0
        } else {
            (time_ms as f32 / rest as f32).clamp(0.0, 1.0)
        };
        out.rot = match motion.turn {
            Turn::Face(to) | Turn::Towards { to, .. } => turn_towards(prev.rot, to, progress),
            Turn::Spin {
                axis,
                degrees_per_s,
            } => {
                let spun_ms = out.route_time_ms - out.route_time_ms.min(base);
                spin(prev.rot, axis, 0.001 * (degrees_per_s * spun_ms as f32))
            }
        };
        out.pos = prev.pos + (target.pos - prev.pos) * progress;
        out.from = prev.pos;
        out.from_rot = prev.rot;
        if out.route_time_ms >= total {
            out.point_id = target.point_id;
            self.reach(index, out);
        }
    }

    /// Official `RoutePoint::onReachThisPoint`.
    fn reach(&self, index: i32, out: &mut Simulated) {
        out.index = index;
        out.route_time_ms = 0;
        out.from = out.pos;
        out.from_rot = out.rot;
        if out.ignore_reach {
            return;
        }
        if let Some(target) = self.point(index) {
            if target.reach_event {
                out.reached.push(index);
            }
            out.stop |= target.reach_stop;
        }
    }

    /// Official `PlatformRoute::simulateRoute`.
    fn walk(
        &self,
        mut from: Pose,
        route_time_ms: u32,
        mut index: i32,
        passed: u32,
        out: &mut Simulated,
    ) {
        let mut span = passed.saturating_add(route_time_ms);
        if self.kind != SceneRouteType::OneWay && self.total_ms != 0 {
            span %= self.total_ms;
        }

        for _ in 0..MAX_STEPS {
            let Some(point) = self.point(index) else {
                return;
            };
            out.pos = from.pos;
            out.rot = from.rot;
            out.route_time_ms = 0;
            out.index = index;
            out.from = from.pos;
            out.from_rot = from.rot;
            out.point_id = point.point_id;
            if self.total_ms == 0 || self.at_one_way_end(index) {
                return;
            }

            let next = self.next(index);
            let leg = point.to_next_ms;
            self.towards(next, from, span, false, out);
            if out.index != next || out.stop {
                if out.stop {
                    out.route_time_ms = 0;
                }
                return;
            }
            let wait = self.point(next).map_or(0, |point| point.wait_ms);
            span -= span.min(leg.saturating_add(wait));
            from = Pose {
                pos: out.pos,
                rot: out.rot,
            };
            index = next;
        }
    }
}

/// One of official `init`'s `RoutePoint`s, before the route reverses or mirrors it.
fn scene_point(point: &RouteWaypoint, rot_type: RotType, init_rot: Vec3) -> SimPoint {
    let (rot, leave_rot) = match rot_type {
        RotType::None => (init_rot, init_rot),
        RotType::Angle | RotType::Round => (point.rot_round_reach_dir, point.rot_round_leave_dir),
    };

    SimPoint {
        pos: point.pos,
        velocity: point.target_velocity,
        wait_ms: (1000.0 * point.wait_s) as u32,
        to_next_ms: 0,
        reach_event: point.has_reach_event,
        reach_stop: point.reach_stop,
        point_id: 0,
        array: None,
        rot,
        leave_rot,
        wait_turn: AxisAngle::default(),
        move_turn: AxisAngle::default(),
    }
}

/// Official `ArrayRoutePoint::simulateTowardsThisPointByPositionAndRotation` from `prev`.
fn arrive(point: &SimPoint, motion: ArrayMotion, prev: Pose, time_ms: &mut u32) -> Pose {
    match motion.pace {
        Pace::Velocity(velocity) => *time_ms = ms(prev.pos.distance(point.pos) * 1000.0 / velocity),
        Pace::Seconds(seconds) => *time_ms = ms(1000.0 * seconds),
        Pace::Still => *time_ms = 0,
    }
    let rot = match motion.turn {
        Turn::Face(rot) => rot,
        Turn::Towards { to, degrees_per_s } => {
            if degrees_per_s != 0.0 {
                *time_ms = ms(1000.0 * delta_degrees(prev.rot, to) / degrees_per_s);
            }
            to
        }
        Turn::Spin {
            axis,
            degrees_per_s,
        } => spin(prev.rot, axis, degrees_per_s * 0.001 * *time_ms as f32),
    };

    Pose {
        pos: point.pos,
        rot,
    }
}

/// Official `(int)` of a float time.
fn ms(value: f32) -> u32 {
    value as u32
}

/// Official `(int)(distance * 1000 / velocity)`, 0 for a point that does not move.
fn travel_ms(from: Vec3, to: &SimPoint) -> u32 {
    if to.velocity == 0.0 {
        return 0;
    }
    (from.distance(to.pos) * 1000.0 / to.velocity) as u32
}

/// Official `simulatePlatformFromStartTime` from the platform's state, the gadget at `at`.
pub(crate) fn simulate(route: &SimRoute, platform: &Platform, at: Pose, now: u32) -> Simulated {
    let mut out = Simulated {
        index: platform.start_index,
        route_time_ms: platform.route_time_ms,
        left_temp_ms: 0,
        pos: at.pos,
        rot: at.rot,
        from: platform.from,
        from_rot: platform.from_rot,
        point_id: platform.point_id,
        reached: Vec::new(),
        stop: false,
        failed: false,
        ignore_reach: false,
    };
    if platform.run != PlatformRun::Running {
        return out;
    }
    if route.point(platform.start_index).is_none() {
        out.failed = true;
        return out;
    }

    let start = platform.start_scene_ms;
    let last = platform.last_update_ms.min(now);
    let leg_start = Pose {
        pos: platform.from,
        rot: platform.from_rot,
    };
    let from = if start < last {
        leg_start
    } else {
        out.left_temp_ms = start.saturating_sub(now);
        out.ignore_reach = !platform.first_trigger_remains;
        let time_ms = now.min(start) - last;
        out.route_time_ms = last.saturating_sub(platform.temp_start_ms);
        route.towards(platform.start_index, leg_start, time_ms, true, &mut out);
        out.route_time_ms = platform.route_time_ms;
        Pose {
            pos: out.pos,
            rot: out.rot,
        }
    };
    if start <= now {
        out.ignore_reach = false;
        let passed = now - start.max(last);
        route.walk(
            from,
            platform.route_time_ms,
            platform.start_index,
            passed,
            &mut out,
        );
    }
    out
}

/// Official `startMove`'s delay: the travel from `at` to point `index`, a waypoint's wait included.
pub(crate) fn temp_delay_ms(route: &SimRoute, index: i32, at: Pose) -> u32 {
    let Some(point) = route.point(index) else {
        return 0;
    };
    match point.array {
        Some(motion) => {
            let mut time_ms = 0;
            arrive(point, motion, at, &mut time_ms);
            time_ms
        }
        None => travel_ms(at.pos, point).saturating_add(point.wait_ms),
    }
}

/// Official `checkNextReachTriggerPoint`: when to look for the next reach, if ever.
pub(crate) fn next_check_ms(route: &SimRoute, simulated: &Simulated) -> Option<u32> {
    if !route.reach_trigger {
        return None;
    }

    let left = if simulated.left_temp_ms != 0 {
        simulated.left_temp_ms
    } else {
        let index = simulated.index;
        let current = route.point(index)?;
        let next = route.point(route.next(index))?;
        let left = if current.to_next_ms.saturating_add(next.wait_ms) < simulated.route_time_ms {
            0
        } else {
            // Official subtracts unsigned and adds the current wait, not the next one's.
            current
                .wait_ms
                .wrapping_add(current.to_next_ms)
                .wrapping_sub(simulated.route_time_ms)
        };
        if route.at_one_way_end(index) {
            return None;
        }
        left
    };
    Some(left.clamp(1, MAX_CHECK_MS))
}

#[cfg(test)]
mod tests {
    use open_shen_lua::GadgetScript;
    use open_shen_resources::{PlatformPoint, RotAngleType, RouteWaypoint};

    use super::*;
    use crate::consts::GadgetType;
    use crate::testing::gadget_script;

    fn waypoint(x: f32, velocity: f32) -> RouteWaypoint {
        RouteWaypoint {
            pos: Vec3::new(x, 0.0, 0.0),
            target_velocity: velocity,
            ..RouteWaypoint::default()
        }
    }

    fn scene_route(kind: SceneRouteType, points: Vec<RouteWaypoint>) -> SceneRoute {
        SceneRoute {
            local_id: 1,
            route_type: kind,
            points,
            ..SceneRoute::default()
        }
    }

    /// x 0, 10, 20, 30 at 10 m/s, so each leg takes one second.
    fn line() -> Vec<RouteWaypoint> {
        [0.0, 10.0, 20.0, 30.0]
            .into_iter()
            .map(|x| waypoint(x, 10.0))
            .collect()
    }

    fn still(pos: Vec3) -> Pose {
        Pose {
            pos,
            rot: Vec3::ZERO,
        }
    }

    fn sim(route: &SceneRoute) -> SimRoute {
        SimRoute::new(route, Vec3::ZERO)
    }

    fn yaw(y: f32) -> Vec3 {
        Vec3::new(0.0, y, 0.0)
    }

    fn assert_yaw(simulated: &Simulated, want: f32) {
        let off = simulated.rot.distance(yaw(want));
        assert!(off < 1e-2, "{:?} vs yaw {want}", simulated.rot);
    }

    /// x 0 and 20 at 10 m/s: two-second legs.
    fn pair(kind: SceneRouteType, rot_type: RotType) -> SceneRoute {
        SceneRoute {
            rot_type,
            rot_angle_type: RotAngleType::Y,
            ..scene_route(kind, vec![waypoint(0.0, 10.0), waypoint(20.0, 10.0)])
        }
    }

    fn xs(route: &SimRoute) -> Vec<f32> {
        route.points.iter().map(|point| point.pos.x).collect()
    }

    /// Running since `start` at point `index`, last updated then.
    fn running(index: i32, start: u32, from: Vec3) -> Platform {
        let script = GadgetScript {
            route_id: Some(1),
            ..gadget_script()
        };
        Platform {
            run: PlatformRun::Running,
            start_index: index,
            start_scene_ms: start,
            last_update_ms: start,
            temp_start_ms: start,
            from,
            first_trigger_remains: true,
            ..Platform::for_script(GadgetType::Platform, &script).unwrap()
        }
    }

    fn array_point(point_id: u32, x: f32, velocity: f32) -> PlatformPoint {
        PlatformPoint {
            point_id,
            position: Vec3::new(x, 0.0, 0.0),
            velocity,
            ..PlatformPoint::default()
        }
    }

    fn array(kind: SceneRouteType, points: &[PlatformPoint], at: Vec3) -> Option<SimRoute> {
        let refs: Vec<&PlatformPoint> = points.iter().collect();
        SimRoute::from_point_array(900, &refs, kind, false, false, still(at))
    }

    fn rot_y(route: &Simulated) -> f32 {
        route.rot.y
    }

    #[test]
    fn a_point_array_route_times_each_leg_by_its_pace() {
        let points = [
            array_point(11, 0.0, 10.0),
            array_point(12, 20.0, 10.0),
            PlatformPoint {
                time: 1.5,
                ..array_point(13, 20.0, 0.0)
            },
            array_point(14, 50.0, 0.0),
        ];
        let route = array(SceneRouteType::OneWay, &points, Vec3::new(-10.0, 0.0, 0.0)).unwrap();

        let legs: Vec<u32> = route.points.iter().map(|point| point.to_next_ms).collect();
        assert_eq!(legs, [2000, 1500, 0, 0]);
        assert_eq!(route.total_ms, 3500);
        let reach: Vec<bool> = route.points.iter().map(|point| point.reach_event).collect();
        assert_eq!(reach, [false, false, false, true], "a one way end triggers");
        assert_eq!(route.array_id, Some(900));
        assert_eq!(route.point_id(1), Some(12));
    }

    #[test]
    fn a_turning_point_times_its_leg_by_the_angle_not_the_distance() {
        let points = [
            array_point(1, 0.0, 10.0),
            PlatformPoint {
                rotation: Vec3::new(0.0, 90.0, 0.0),
                rot_speed: 45.0,
                ..array_point(2, 10.0, 10.0)
            },
        ];
        let route = array(SceneRouteType::OneWay, &points, Vec3::ZERO).unwrap();
        assert_eq!(route.points[0].to_next_ms, 2000);

        let platform = running(0, 0, Vec3::ZERO);
        let half = simulate(&route, &platform, still(Vec3::ZERO), 1000);
        assert_eq!(half.pos, Vec3::new(5.0, 0.0, 0.0));
        assert!((rot_y(&half) - 45.0).abs() < 1e-3, "{:?}", half.rot);
    }

    #[test]
    fn a_spinning_point_turns_about_its_axis_during_its_leg() {
        let points = [
            array_point(1, 0.0, 10.0),
            PlatformPoint {
                rot_axis: Vec3::new(0.0, 1.0, 0.0),
                rot_speed: 90.0,
                ..array_point(2, 10.0, 10.0)
            },
        ];
        let route = array(SceneRouteType::OneWay, &points, Vec3::ZERO).unwrap();
        let platform = running(0, 0, Vec3::ZERO);

        let half = simulate(&route, &platform, still(Vec3::ZERO), 500);
        assert!((rot_y(&half) - 45.0).abs() < 1e-3, "{:?}", half.rot);
        let end = simulate(&route, &platform, still(Vec3::ZERO), 5000);
        assert_eq!((end.index, end.point_id), (1, 2));
        assert!((rot_y(&end) - 90.0).abs() < 1e-3, "{:?}", end.rot);
    }

    #[test]
    fn a_point_array_loop_closes_its_last_leg_and_wraps() {
        let points = [array_point(5, 0.0, 10.0), array_point(6, 10.0, 10.0)];
        let route = array(SceneRouteType::Loop, &points, Vec3::ZERO).unwrap();
        assert_eq!(route.total_ms, 2000);
        let platform = running(0, 0, Vec3::ZERO);

        let lap = simulate(&route, &platform, still(Vec3::ZERO), 2500);
        assert_eq!((lap.index, lap.point_id), (0, 5));
        assert_eq!(lap.pos, Vec3::new(5.0, 0.0, 0.0));
        let back = simulate(&route, &platform, still(Vec3::ZERO), 3500);
        assert_eq!((back.index, back.point_id), (1, 6));

        let one = [array_point(5, 0.0, 10.0)];
        assert!(array(SceneRouteType::Loop, &one, Vec3::ZERO).is_none());
        assert!(array(SceneRouteType::Reciprocate, &one, Vec3::ZERO).is_none());
    }

    #[test]
    fn a_point_array_start_first_travels_to_its_point_from_the_platform() {
        let points = [array_point(1, 0.0, 10.0), array_point(2, 10.0, 10.0)];
        let off = Vec3::new(-10.0, 0.0, 0.0);
        let route = array(SceneRouteType::OneWay, &points, off).unwrap();
        assert_eq!(temp_delay_ms(&route, 0, still(off)), 1000);
        let platform = Platform {
            start_scene_ms: 1000,
            ..running(0, 0, off)
        };

        let on_the_way = simulate(&route, &platform, still(off), 400);
        assert_eq!(on_the_way.pos, Vec3::new(-6.0, 0.0, 0.0));
        assert_eq!((on_the_way.index, on_the_way.left_temp_ms), (0, 600));

        let past = simulate(&route, &platform, still(off), 1500);
        assert_eq!((past.index, past.point_id), (0, 1));
        assert_eq!(past.pos, Vec3::new(5.0, 0.0, 0.0));
    }

    #[test]
    fn turn_mode_times_the_route_by_its_points_but_keeps_them_at_the_platform() {
        let points = [array_point(1, 0.0, 10.0), array_point(2, 10.0, 10.0)];
        let refs: Vec<&PlatformPoint> = points.iter().collect();
        let at = Vec3::new(3.0, 0.0, 0.0);
        let route =
            SimRoute::from_point_array(900, &refs, SceneRouteType::OneWay, false, true, still(at))
                .unwrap();

        assert_eq!(route.points[0].to_next_ms, 1000);
        assert!(route.points.iter().all(|point| point.pos == at));
    }

    #[test]
    fn a_route_times_each_leg_by_the_next_points_velocity() {
        let mut points = line();
        points[1].target_velocity = 5.0;
        points[2].wait_s = 1.5;
        let route = sim(&scene_route(SceneRouteType::OneWay, points));

        let legs: Vec<u32> = route.points.iter().map(|point| point.to_next_ms).collect();
        assert_eq!(legs, [2000, 1000, 1000, 3000]);
        assert_eq!(route.points[2].wait_ms, 1500);
        assert_eq!(route.total_ms, 2000 + 1000 + 1500 + 1000);
    }

    #[test]
    fn a_loop_counts_the_leg_back_to_its_first_point() {
        let route = sim(&scene_route(SceneRouteType::Loop, line()));
        assert_eq!(route.total_ms, 1000 + 1000 + 1000 + 3000);
    }

    #[test]
    fn a_reciprocate_route_comes_back_through_its_inner_points() {
        let route = sim(&scene_route(SceneRouteType::Reciprocate, line()));
        assert_eq!(xs(&route), [0.0, 10.0, 20.0, 30.0, 20.0, 10.0]);
        assert_eq!(route.total_ms, 6000);
    }

    #[test]
    fn a_backward_route_runs_its_points_in_reverse() {
        let route = SceneRoute {
            is_forward: false,
            ..scene_route(SceneRouteType::OneWay, line())
        };
        assert_eq!(xs(&sim(&route)), [30.0, 20.0, 10.0, 0.0]);
    }

    #[test]
    fn a_still_waypoint_leaves_the_route_half_built_with_the_points_before_it() {
        let mut points = line();
        points[2].target_velocity = 0.0;
        let route = SceneRoute {
            is_forward: false,
            ..scene_route(SceneRouteType::Reciprocate, points)
        };
        let half = SimRoute::new(&route, Vec3::ZERO);
        assert_eq!(xs(&half), [0.0, 10.0]);
        assert!(half.half_built && half.total_ms == 0);
        assert!(half.points.iter().all(|point| point.to_next_ms == 0));

        let empty = SimRoute::new(&scene_route(SceneRouteType::Loop, Vec::new()), Vec3::ZERO);
        assert!(empty.half_built && empty.points.is_empty());
        assert_eq!(empty.next(3), 3);
        assert!(!sim(&scene_route(SceneRouteType::Loop, line())).half_built);
    }

    #[test]
    fn a_rot_angle_route_spins_about_its_axis_while_moving() {
        let mut route = pair(SceneRouteType::Loop, RotType::Angle);
        route.points[0].rot_angle_move_speed = 45.0;
        route.points[1].rot_angle_move_speed = 90.0;
        route.points[1].rot_round_reach_dir = yaw(10.0);
        let route = sim(&route);
        let platform = running(0, 0, Vec3::ZERO);

        // Point 1's own next leg (45 deg/s) turns it, not the leg in travel (90 deg/s).
        let half = simulate(&route, &platform, still(Vec3::ZERO), 1000);
        assert_eq!(half.index, 0);
        assert_yaw(&half, 55.0);
    }

    #[test]
    fn a_rot_angle_point_turns_by_its_wait_speed_while_waiting() {
        let mut route = pair(SceneRouteType::OneWay, RotType::Angle);
        route.points[1].wait_s = 4.0;
        route.points[1].rot_angle_wait_speed = 20.0;
        route.points[1].rot_round_reach_dir = yaw(10.0);
        let route = sim(&route);
        let platform = running(0, 0, Vec3::ZERO);

        // Official's wait progress counts from the leg's start: 3 s of 4, not 1 s.
        let waiting = simulate(&route, &platform, still(Vec3::ZERO), 3000);
        assert_eq!((waiting.index, waiting.route_time_ms), (0, 3000));
        assert_yaw(&waiting, 10.0 + 80.0 * 0.75);
        let done = simulate(&route, &platform, still(Vec3::ZERO), 5000);
        assert_yaw(&done, 90.0);
    }

    #[test]
    fn a_rot_round_route_turns_from_the_leave_dir_by_the_next_reach_dir() {
        let mut points = vec![
            waypoint(0.0, 10.0),
            waypoint(10.0, 10.0),
            waypoint(20.0, 10.0),
        ];
        points[1].rot_round_reach_dir = yaw(90.0);
        points[1].rot_round_leave_dir = yaw(100.0);
        points[2].rot_round_reach_dir = yaw(180.0);
        points[2].rot_round_leave_dir = yaw(180.0);
        let route = sim(&SceneRoute {
            rot_type: RotType::Round,
            ..scene_route(SceneRouteType::OneWay, points)
        });
        let platform = running(0, 0, Vec3::ZERO);

        // From point 1's leave dir by its own turn to point 2, not point 0's turn to point 1.
        let half = simulate(&route, &platform, still(Vec3::ZERO), 500);
        assert_eq!(half.index, 0);
        assert_yaw(&half, 140.0);
    }

    #[test]
    fn a_reached_point_without_a_wait_faces_its_reach_dir() {
        let mut round = pair(SceneRouteType::OneWay, RotType::Round);
        round.points[1].rot_round_reach_dir = yaw(90.0);
        let platform = running(0, 0, Vec3::ZERO);

        let end = simulate(&sim(&round), &platform, still(Vec3::ZERO), 60_000);
        assert_eq!(end.index, 1);
        assert_yaw(&end, 90.0);
        assert_eq!(end.from_rot, end.rot);

        let plain = SimRoute::new(&pair(SceneRouteType::OneWay, RotType::None), yaw(30.0));
        let end = simulate(&plain, &platform, still(Vec3::ZERO), 60_000);
        assert_yaw(&end, 30.0);
    }

    #[test]
    fn a_route_without_a_rot_type_keeps_the_platform_rotation() {
        let route = SimRoute::new(&pair(SceneRouteType::Loop, RotType::None), yaw(30.0));
        let platform = Platform {
            from_rot: yaw(30.0),
            ..running(0, 0, Vec3::ZERO)
        };
        let at = Pose {
            pos: Vec3::ZERO,
            rot: yaw(30.0),
        };

        let half = simulate(&route, &platform, at, 1000);
        assert_yaw(&half, 30.0);
        let lap = simulate(&route, &platform, at, 7000);
        assert_yaw(&lap, 30.0);
    }

    #[test]
    fn a_half_built_route_has_no_turns() {
        let mut route = pair(SceneRouteType::Loop, RotType::Round);
        route.points.push(waypoint(40.0, 0.0));
        route.points[1].rot_round_reach_dir = yaw(90.0);
        let half = sim(&route);

        assert!(half.half_built);
        assert_eq!(half.points[1].rot, yaw(90.0));
        let still = AxisAngle::default();
        assert!(
            half.points
                .iter()
                .all(|point| point.wait_turn == still && point.move_turn == still)
        );
        route.points.pop();
        let built = sim(&route);
        assert_ne!(built.points[0].move_turn, still);
    }

    #[test]
    fn a_one_way_platform_moves_between_points_and_ends_at_the_last() {
        let route = sim(&scene_route(SceneRouteType::OneWay, line()));
        let platform = running(0, 1000, Vec3::ZERO);

        let half = simulate(&route, &platform, still(Vec3::ZERO), 2500);
        assert_eq!((half.index, half.route_time_ms), (1, 500));
        assert_eq!(half.pos, Vec3::new(15.0, 0.0, 0.0));
        assert_eq!(half.from, Vec3::new(10.0, 0.0, 0.0));
        assert!(half.reached.is_empty() && !half.stop);

        let end = simulate(&route, &platform, still(Vec3::ZERO), 60_000);
        assert_eq!((end.index, end.route_time_ms), (3, 0));
        assert_eq!(end.pos, Vec3::new(30.0, 0.0, 0.0));
    }

    #[test]
    fn a_stopped_platform_stays_where_it_is() {
        let route = sim(&scene_route(SceneRouteType::OneWay, line()));
        let platform = Platform {
            run: PlatformRun::Stopped,
            ..running(1, 0, Vec3::ZERO)
        };
        let at = Vec3::new(12.0, 0.0, 0.0);

        let held = simulate(&route, &platform, still(at), 9000);
        assert_eq!((held.index, held.pos), (1, at));
    }

    #[test]
    fn a_loop_wraps_its_time_around_the_whole_route() {
        let route = sim(&scene_route(SceneRouteType::Loop, line()));
        let platform = running(0, 0, Vec3::ZERO);

        let lap = simulate(&route, &platform, still(Vec3::ZERO), 6000 * 3 + 1500);
        assert_eq!((lap.index, lap.route_time_ms), (1, 500));
        assert_eq!(lap.pos, Vec3::new(15.0, 0.0, 0.0));
    }

    #[test]
    fn a_point_is_reached_after_its_travel_and_its_wait() {
        let mut points = line();
        points[1].wait_s = 2.0;
        points[1].has_reach_event = true;
        let route = sim(&scene_route(SceneRouteType::OneWay, points));
        let platform = running(0, 0, Vec3::ZERO);

        let waiting = simulate(&route, &platform, still(Vec3::ZERO), 2500);
        assert_eq!((waiting.index, waiting.route_time_ms), (0, 2500));
        assert_eq!(waiting.pos, Vec3::new(10.0, 0.0, 0.0));
        assert!(waiting.reached.is_empty());

        let reached = simulate(&route, &platform, still(Vec3::ZERO), 3200);
        assert_eq!((reached.index, reached.route_time_ms), (1, 200));
        assert_eq!(reached.reached, [1]);
    }

    #[test]
    fn a_reach_stop_point_ends_the_walk_there() {
        let mut points = line();
        points[2].reach_stop = true;
        let route = sim(&scene_route(SceneRouteType::Loop, points));
        let platform = running(0, 0, Vec3::ZERO);

        let stopped = simulate(&route, &platform, still(Vec3::ZERO), 5000);
        assert_eq!((stopped.index, stopped.route_time_ms), (2, 0));
        assert_eq!(stopped.pos, Vec3::new(20.0, 0.0, 0.0));
        assert!(stopped.stop);
        assert!(stopped.reached.is_empty(), "a stop alone raises nothing");
    }

    #[test]
    fn a_walk_records_only_the_reaches_since_the_last_update() {
        let mut points = line();
        points[1].has_reach_event = true;
        points[3].has_reach_event = true;
        let route = sim(&scene_route(SceneRouteType::OneWay, points));
        let platform = Platform {
            last_update_ms: 1500,
            start_index: 1,
            route_time_ms: 500,
            from: Vec3::new(10.0, 0.0, 0.0),
            ..running(0, 0, Vec3::ZERO)
        };

        let later = simulate(&route, &platform, still(Vec3::new(15.0, 0.0, 0.0)), 4000);
        assert_eq!(later.index, 3);
        assert_eq!(later.reached, [3]);
    }

    #[test]
    fn a_start_off_the_route_first_travels_to_its_point() {
        let route = sim(&scene_route(SceneRouteType::OneWay, line()));
        let off = Vec3::new(-10.0, 0.0, 0.0);
        assert_eq!(temp_delay_ms(&route, 0, still(off)), 1000);
        let platform = Platform {
            start_scene_ms: 1000,
            ..running(0, 0, off)
        };

        let on_the_way = simulate(&route, &platform, still(off), 400);
        assert_eq!(on_the_way.pos, Vec3::new(-6.0, 0.0, 0.0));
        assert_eq!((on_the_way.index, on_the_way.left_temp_ms), (0, 600));

        let past = simulate(&route, &platform, still(off), 1500);
        assert_eq!((past.index, past.left_temp_ms), (0, 0));
        assert_eq!(past.pos, Vec3::new(5.0, 0.0, 0.0));
    }

    #[test]
    fn the_start_point_raises_its_reach_only_before_the_first_trigger() {
        let mut points = line();
        points[0].has_reach_event = true;
        let route = sim(&scene_route(SceneRouteType::OneWay, points));
        let fresh = running(0, 0, Vec3::ZERO);
        assert_eq!(simulate(&route, &fresh, still(Vec3::ZERO), 0).reached, [0]);

        let restarted = Platform {
            first_trigger_remains: false,
            ..fresh
        };
        assert!(
            simulate(&route, &restarted, still(Vec3::ZERO), 0)
                .reached
                .is_empty()
        );
    }

    #[test]
    fn the_next_check_waits_for_the_current_leg_as_official_counts_it() {
        let mut points = line();
        points[3].reach_stop = true;
        points[1].wait_s = 3.0;
        let route = sim(&scene_route(SceneRouteType::OneWay, points));
        let at = |index, route_time_ms, left_temp_ms| Simulated {
            index,
            route_time_ms,
            left_temp_ms,
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            from: Vec3::ZERO,
            from_rot: Vec3::ZERO,
            point_id: 0,
            reached: Vec::new(),
            stop: false,
            failed: false,
            ignore_reach: false,
        };

        assert_eq!(next_check_ms(&route, &at(0, 0, 700)), Some(700));
        assert_eq!(next_check_ms(&route, &at(0, 400, 0)), Some(600));
        // Official adds the current point's wait, not the next one's.
        assert_eq!(next_check_ms(&route, &at(1, 0, 0)), Some(4000));
        assert_eq!(next_check_ms(&route, &at(0, 1000, 0)), Some(1));
        assert_eq!(next_check_ms(&route, &at(0, 1500, 0)), Some(10_000));
        // Past the leg as official checks it, so it looks again at once.
        assert_eq!(next_check_ms(&route, &at(1, 5000, 0)), Some(1));
        assert_eq!(next_check_ms(&route, &at(3, 0, 0)), None);

        let plain = sim(&scene_route(SceneRouteType::OneWay, line()));
        assert_eq!(next_check_ms(&plain, &at(0, 0, 0)), None);
    }

    #[test]
    fn the_next_check_waits_at_most_ten_seconds() {
        let mut points = line();
        points[1].target_velocity = 0.5;
        points[1].has_reach_event = true;
        let route = sim(&scene_route(SceneRouteType::OneWay, points));
        let start = Simulated {
            index: 0,
            route_time_ms: 0,
            left_temp_ms: 0,
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            from: Vec3::ZERO,
            from_rot: Vec3::ZERO,
            point_id: 0,
            reached: Vec::new(),
            stop: false,
            failed: false,
            ignore_reach: false,
        };

        assert_eq!(next_check_ms(&route, &start), Some(10_000));
    }
}
