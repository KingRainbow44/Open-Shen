//! Official `PlatformRoute` for a scene route, and the `PlatformComp` simulation along it.

use open_shen_resources::{SceneRoute, SceneRouteType};
use open_shen_types::Vec3;

use crate::platform::{Platform, PlatformRun};

/// Official `FLT_EPSILON`: a slower waypoint fails `PlatformRoute::init`.
const MIN_VELOCITY: f32 = f32::EPSILON;
/// Official `simulateRoute` gives up after this many points.
const MAX_STEPS: usize = 1000;
/// Official `checkNextReachTriggerPoint` never waits longer.
const MAX_CHECK_MS: u32 = 10_000;

#[derive(Clone, Debug, PartialEq)]
struct SimPoint {
    pos: Vec3,
    velocity: f32,
    wait_ms: u32,
    to_next_ms: u32,
    reach_event: bool,
    reach_stop: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SimRoute {
    points: Vec<SimPoint>,
    kind: SceneRouteType,
    total_ms: u32,
    by_time: bool,
    reach_trigger: bool,
}

/// Official `PlatformSimulateResult`; `from` is its `platform_transform` position.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Simulated {
    pub index: i32,
    pub route_time_ms: u32,
    pub left_temp_ms: u32,
    pub pos: Vec3,
    pub from: Vec3,
    pub reached: Vec<i32>,
    pub stop: bool,
    ignore_reach: bool,
}

impl SimRoute {
    /// Official `PlatformRoute::init`; `None` for no points or a waypoint too slow to move.
    pub(crate) fn new(route: &SceneRoute) -> Option<Self> {
        let slow = route
            .points
            .iter()
            .any(|point| point.target_velocity < MIN_VELOCITY);
        if route.points.is_empty() || slow {
            return None;
        }

        let mut points: Vec<SimPoint> = route
            .points
            .iter()
            .map(|point| SimPoint {
                pos: point.pos,
                velocity: point.target_velocity,
                wait_ms: (1000.0 * point.wait_s) as u32,
                to_next_ms: 0,
                reach_event: point.has_reach_event,
                reach_stop: point.reach_stop,
            })
            .collect();
        if !route.is_forward {
            points.reverse();
        }
        if route.route_type == SceneRouteType::Reciprocate && points.len() > 2 {
            let back: Vec<SimPoint> = points[1..points.len() - 1].iter().rev().cloned().collect();
            points.extend(back);
        }
        let count = points.len();
        for index in 0..count {
            let next = &points[(index + 1) % count];
            points[index].to_next_ms = travel_ms(points[index].pos, next);
        }
        let legs = match route.route_type {
            SceneRouteType::OneWay => count - 1,
            SceneRouteType::Loop | SceneRouteType::Reciprocate => count,
        };
        let total_ms = points[..legs].iter().fold(0u32, |total, point| {
            total
                .saturating_add(point.wait_ms)
                .saturating_add(point.to_next_ms)
        });

        Some(Self {
            reach_trigger: points
                .iter()
                .any(|point| point.reach_event || point.reach_stop),
            points,
            kind: route.route_type,
            total_ms,
            by_time: route.is_simulate_temp_route_by_time,
        })
    }

    fn point(&self, index: i32) -> Option<&SimPoint> {
        usize::try_from(index)
            .ok()
            .and_then(|index| self.points.get(index))
    }

    fn next(&self, index: i32) -> i32 {
        let count = self.points.len() as i32;
        (index + 1) % count
    }

    fn at_one_way_end(&self, index: i32) -> bool {
        self.kind == SceneRouteType::OneWay && index + 1 >= self.points.len() as i32
    }

    /// Official `RoutePoint::simulateTowardsThisPointByTime`.
    fn towards(&self, index: i32, prev: Vec3, time_ms: u32, temp: bool, out: &mut Simulated) {
        let Some(target) = self.point(index) else {
            return;
        };
        let travel = if temp && self.by_time {
            out.left_temp_ms.saturating_add(time_ms)
        } else {
            travel_ms(prev, target)
        };

        if time_ms < travel {
            let progress = (time_ms as f32 / travel as f32).min(1.0);
            out.pos = prev + (target.pos - prev) * progress;
            out.route_time_ms = time_ms;
            out.from = prev;
            return;
        }
        out.pos = target.pos;
        let done = target.wait_ms.saturating_add(travel);
        out.route_time_ms = time_ms.min(done);
        if out.route_time_ms < done {
            out.from = prev;
            return;
        }

        out.index = index;
        out.route_time_ms = 0;
        out.from = out.pos;
        if !out.ignore_reach {
            if target.reach_event {
                out.reached.push(index);
            }
            out.stop |= target.reach_stop;
        }
    }

    /// Official `PlatformRoute::simulateRoute`.
    fn walk(
        &self,
        mut from: Vec3,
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
            out.pos = from;
            out.route_time_ms = 0;
            out.index = index;
            out.from = from;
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
            from = out.pos;
            index = next;
        }
    }
}

/// Official `(int)(distance * 1000 / velocity)`, 0 for a point that does not move.
fn travel_ms(from: Vec3, to: &SimPoint) -> u32 {
    if to.velocity == 0.0 {
        return 0;
    }
    (from.distance(to.pos) * 1000.0 / to.velocity) as u32
}

/// Official `simulatePlatformFromStartTime` from the platform's state, the gadget at `at`.
pub(crate) fn simulate(route: &SimRoute, platform: &Platform, at: Vec3, now: u32) -> Simulated {
    let mut out = Simulated {
        index: platform.start_index,
        route_time_ms: platform.route_time_ms,
        left_temp_ms: 0,
        pos: at,
        from: platform.from,
        reached: Vec::new(),
        stop: false,
        ignore_reach: false,
    };
    if platform.run != PlatformRun::Running {
        return out;
    }

    let start = platform.start_scene_ms;
    let last = platform.last_update_ms.min(now);
    let from = if start < last {
        platform.from
    } else {
        out.left_temp_ms = start.saturating_sub(now);
        out.ignore_reach = !platform.first_trigger_remains;
        let time_ms = now.min(start) - last;
        route.towards(platform.start_index, platform.from, time_ms, true, &mut out);
        out.route_time_ms = platform.route_time_ms;
        out.pos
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

/// Official `startMove`'s delay: the travel from `at` to point `index`, plus its wait.
pub(crate) fn temp_delay_ms(route: &SimRoute, index: i32, at: Vec3) -> u32 {
    route.point(index).map_or(0, |point| {
        travel_ms(at, point).saturating_add(point.wait_ms)
    })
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
    use open_shen_resources::RouteWaypoint;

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

    fn sim(route: &SceneRoute) -> SimRoute {
        SimRoute::new(route).expect("a valid route")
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
    fn a_still_waypoint_or_no_point_is_no_route() {
        let mut points = line();
        points[2].target_velocity = 0.0;
        assert!(SimRoute::new(&scene_route(SceneRouteType::OneWay, points)).is_none());
        assert!(SimRoute::new(&scene_route(SceneRouteType::Loop, Vec::new())).is_none());
    }

    #[test]
    fn a_one_way_platform_moves_between_points_and_ends_at_the_last() {
        let route = sim(&scene_route(SceneRouteType::OneWay, line()));
        let platform = running(0, 1000, Vec3::ZERO);

        let half = simulate(&route, &platform, Vec3::ZERO, 2500);
        assert_eq!((half.index, half.route_time_ms), (1, 500));
        assert_eq!(half.pos, Vec3::new(15.0, 0.0, 0.0));
        assert_eq!(half.from, Vec3::new(10.0, 0.0, 0.0));
        assert!(half.reached.is_empty() && !half.stop);

        let end = simulate(&route, &platform, Vec3::ZERO, 60_000);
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

        let held = simulate(&route, &platform, at, 9000);
        assert_eq!((held.index, held.pos), (1, at));
    }

    #[test]
    fn a_loop_wraps_its_time_around_the_whole_route() {
        let route = sim(&scene_route(SceneRouteType::Loop, line()));
        let platform = running(0, 0, Vec3::ZERO);

        let lap = simulate(&route, &platform, Vec3::ZERO, 6000 * 3 + 1500);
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

        let waiting = simulate(&route, &platform, Vec3::ZERO, 2500);
        assert_eq!((waiting.index, waiting.route_time_ms), (0, 2500));
        assert_eq!(waiting.pos, Vec3::new(10.0, 0.0, 0.0));
        assert!(waiting.reached.is_empty());

        let reached = simulate(&route, &platform, Vec3::ZERO, 3200);
        assert_eq!((reached.index, reached.route_time_ms), (1, 200));
        assert_eq!(reached.reached, [1]);
    }

    #[test]
    fn a_reach_stop_point_ends_the_walk_there() {
        let mut points = line();
        points[2].reach_stop = true;
        let route = sim(&scene_route(SceneRouteType::Loop, points));
        let platform = running(0, 0, Vec3::ZERO);

        let stopped = simulate(&route, &platform, Vec3::ZERO, 5000);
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

        let later = simulate(&route, &platform, Vec3::new(15.0, 0.0, 0.0), 4000);
        assert_eq!(later.index, 3);
        assert_eq!(later.reached, [3]);
    }

    #[test]
    fn a_start_off_the_route_first_travels_to_its_point() {
        let route = sim(&scene_route(SceneRouteType::OneWay, line()));
        let off = Vec3::new(-10.0, 0.0, 0.0);
        assert_eq!(temp_delay_ms(&route, 0, off), 1000);
        let platform = Platform {
            start_scene_ms: 1000,
            ..running(0, 0, off)
        };

        let on_the_way = simulate(&route, &platform, off, 400);
        assert_eq!(on_the_way.pos, Vec3::new(-6.0, 0.0, 0.0));
        assert_eq!((on_the_way.index, on_the_way.left_temp_ms), (0, 600));

        let past = simulate(&route, &platform, off, 1500);
        assert_eq!((past.index, past.left_temp_ms), (0, 0));
        assert_eq!(past.pos, Vec3::new(5.0, 0.0, 0.0));
    }

    #[test]
    fn the_start_point_raises_its_reach_only_before_the_first_trigger() {
        let mut points = line();
        points[0].has_reach_event = true;
        let route = sim(&scene_route(SceneRouteType::OneWay, points));
        let fresh = running(0, 0, Vec3::ZERO);
        assert_eq!(simulate(&route, &fresh, Vec3::ZERO, 0).reached, [0]);

        let restarted = Platform {
            first_trigger_remains: false,
            ..fresh
        };
        assert!(
            simulate(&route, &restarted, Vec3::ZERO, 0)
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
            from: Vec3::ZERO,
            reached: Vec::new(),
            stop: false,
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
            from: Vec3::ZERO,
            reached: Vec::new(),
            stop: false,
            ignore_reach: false,
        };

        assert_eq!(next_check_ms(&route, &start), Some(10_000));
    }
}
