use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AvatarFollowRouteNotify, MathQuaternion, Route, RoutePoint, route_point,
};
use open_shen_resources::PlatformPoint;
use open_shen_types::{Retcode, Uid, Vec3};
use tracing::debug;

use crate::aoi::viewers_of;
use crate::enter::ScenePresence;
use crate::entity::Transform;
use crate::ids::InScene;
use crate::scene::SceneRoot;
use crate::team::current_avatar;

/// The most points one route holds.
const MAX_ROUTE_POINTS: usize = 1000;

/// The route starts the player's rtt late, up to this.
const MAX_START_DELAY_MS: u32 = 999;

/// The lead point before each array point moves at this and arrives within 2 m.
const LEAD_VELOCITY: f32 = 1.0;
const LEAD_ARRIVE_RANGE: f32 = 2.0;

#[derive(Clone, Debug, PartialEq)]
pub struct PointArrayMove {
    pub uid: Uid,
    pub point_array_id: u32,
    /// Point ids of the array, in travel order.
    pub points: Vec<u32>,
    /// The script's `speed`. 0 keeps each point's own velocity.
    pub speed: f32,
    /// 0 for `MoveAvatarByPointArray`.
    pub template_id: u32,
    /// Empty for the template variant.
    pub client_params: String,
}

/// One stop of a route no point array holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteStop {
    pub position: Vec3,
    pub velocity: f32,
    pub arrive_range: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FollowRoute {
    pub uid: Uid,
    pub stops: Vec<RouteStop>,
    pub template_id: u32,
    pub client_params: String,
}

pub fn move_avatar_by_point_array(
    world: &mut World,
    scene: Entity,
    mv: PointArrayMove,
) -> Result<(), Retcode> {
    let points = array_points(world, scene, &mv).map_err(|why| {
        debug!(
            "{} cannot follow point array {}: {why}",
            mv.uid, mv.point_array_id
        );
        Retcode::FAIL
    })?;

    walk(
        world,
        scene,
        mv.uid,
        &points,
        mv.speed,
        (mv.template_id, mv.client_params),
    )
}

/// `move_avatar_by_point_array` over stops of the caller's own.
pub fn follow_route(world: &mut World, scene: Entity, route: FollowRoute) -> Result<(), Retcode> {
    let points: Vec<PlatformPoint> = route
        .stops
        .iter()
        .map(|stop| PlatformPoint {
            position: stop.position,
            velocity: stop.velocity,
            arrive_range: stop.arrive_range,
            ..PlatformPoint::default()
        })
        .collect();

    walk(
        world,
        scene,
        route.uid,
        &points,
        0.0,
        (route.template_id, route.client_params),
    )
}

/// The client walks the route, the server only tells it.
fn walk(
    world: &mut World,
    scene: Entity,
    uid: Uid,
    points: &[PlatformPoint],
    speed: f32,
    (template_id, client_params): (u32, String),
) -> Result<(), Retcode> {
    let refuse = |why: &str| {
        debug!("{uid} cannot follow a route: {why}");
        Retcode::FAIL
    };

    let player = world
        .resource::<PlayerIndex>()
        .get(uid)
        .filter(|player| {
            world
                .get::<ScenePresence>(*player)
                .is_some_and(|presence| presence.scene == scene)
        })
        .ok_or_else(|| refuse("not in the scene"))?;

    let avatar = current_avatar(world, player).ok_or_else(|| refuse("no current avatar"))?;
    let (Some(in_scene), Some(transform)) = (
        world.get::<InScene>(avatar).copied(),
        world.get::<Transform>(avatar).copied(),
    ) else {
        return Err(refuse("the avatar is not placed"));
    };

    if points.is_empty() || points.len() > MAX_ROUTE_POINTS {
        return Err(refuse("no points, or too many"));
    }

    let route = Route {
        route_points: route_points(transform.pos, points, speed),
        ..Route::default()
    };
    let rtt_ms = world.get::<PlayerRtt>(player).map_or(0, |rtt| rtt.0);
    let start = world
        .get::<PausableClock>(scene)
        .map_or(0, PausableClock::now_ms)
        + u64::from(rtt_ms.min(MAX_START_DELAY_MS));
    let notify = AvatarFollowRouteNotify {
        route: Some(route),
        client_params,
        start_scene_time_ms: u32::try_from(start).unwrap_or(u32::MAX),
        entity_id: in_scene.id.raw(),
        template_id,
        ..AvatarFollowRouteNotify::default()
    };

    let viewers = viewers_of(world, avatar);
    send(world, Recipient::Players(viewers), notify);

    Ok(())
}

/// The array's points, refused with the reason they cannot be read.
fn array_points(
    world: &World,
    scene: Entity,
    mv: &PointArrayMove,
) -> Result<Vec<PlatformPoint>, &'static str> {
    let scene_id = world.get::<SceneRoot>(scene).ok_or("not a scene")?.id;

    let data = world.resource::<GameData>().0.clone();
    let array = data
        .scene()
        .point_arrays
        .get(scene_id, mv.point_array_id)
        .ok_or("no such point array")?;

    mv.points
        .iter()
        .map(|point_id| array.point(*point_id).cloned())
        .collect::<Option<_>>()
        .ok_or("a point the array lacks")
}

/// The array points, each led by a turn to face it.
fn route_points(from: Vec3, points: &[PlatformPoint], speed: f32) -> Vec<RoutePoint> {
    let mut route = Vec::with_capacity(points.len() * 2);
    let mut previous = from;
    for point in points {
        let rotation = facing(point.position - previous);
        let lead = PlatformPoint {
            position: previous,
            arrive_range: LEAD_ARRIVE_RANGE,
            ..PlatformPoint::default()
        };

        let velocity = if speed == 0.0 { point.velocity } else { speed };
        route.push(to_route_point(&lead, rotation, LEAD_VELOCITY));
        route.push(to_route_point(point, rotation, velocity));
        previous = point.position;
    }

    route
}

/// A route point with the rotation and velocity the move replaced.
fn to_route_point(point: &PlatformPoint, rotation: Vec3, velocity: f32) -> RoutePoint {
    let move_params = if velocity > 0.0 {
        Some(route_point::MoveParams::Velocity(velocity))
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
        route_point::RotateParams::RotationSpeed(axis_angle(rotation))
    } else {
        route_point::RotateParams::Rotation(to_vector(rotation))
    };

    RoutePoint {
        position: Some(to_vector(point.position)),
        arrive_range: point.arrive_range,
        move_params,
        rotate_params: Some(rotate_params),
        ..RoutePoint::default()
    }
}

/// A direction as a rotation in radians. Not a look rotation.
///
/// Don't make it one.
fn facing(dir: Vec3) -> Vec3 {
    let length = dir.length();
    let unit = if length <= f32::EPSILON {
        Vec3::ZERO
    } else {
        dir * (1.0 / length)
    };

    Vec3::new(
        -(unit.y * unit.z).atan2(unit.x * unit.x + unit.y * unit.y),
        -(unit.z * -unit.x).asin(),
        -unit.y.atan2(unit.x),
    )
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, PI};

    use open_shen_proto::game::Vector;

    use super::*;
    use crate::kind::SceneKind;
    use crate::testing::{self, DUNGEON, Harness, ROUTE_ARRAY};

    fn close(left: Vec3, right: Vec3) -> bool {
        left.distance(right) < 1e-5
    }

    #[test]
    fn facing_is_the_direction_to_rotation_in_radians() {
        let cases = [
            (Vec3::new(3.0, 0.0, 4.0), Vec3::new(0.0, 0.500_654_7, 0.0)),
            (
                Vec3::new(2.0, 4.0, 4.0),
                Vec3::new(-0.674_740_9, 0.224_093_1, -1.107_148_7),
            ),
            (Vec3::new(2.0, 0.0, 0.0), Vec3::ZERO),
            (Vec3::new(-2.0, 0.0, 0.0), Vec3::new(0.0, 0.0, -PI)),
            (Vec3::new(0.0, 3.0, 0.0), Vec3::new(0.0, 0.0, -FRAC_PI_2)),
            (Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO),
            (Vec3::ZERO, Vec3::ZERO),
        ];
        for (dir, expected) in cases {
            assert!(close(facing(dir), expected), "{dir:?}: {:?}", facing(dir));
        }
    }

    fn point(position: Vec3, velocity: f32, time: f32) -> PlatformPoint {
        PlatformPoint {
            point_id: 1,
            position,
            velocity,
            time,
            arrive_range: 0.5,
            ..PlatformPoint::default()
        }
    }

    fn vector(v: Vec3) -> Option<Vector> {
        Some(to_vector(v))
    }

    #[test]
    fn the_route_starts_at_the_avatar_and_follows_the_listed_points() {
        let first = point(Vec3::new(3.0, 0.0, 4.0), 3.0, 0.0);
        let second = point(Vec3::new(5.0, 4.0, 8.0), 0.0, 2.0);

        let route = route_points(Vec3::ZERO, &[first.clone(), second.clone()], 0.0);

        let expected = [
            (
                vector(Vec3::ZERO),
                LEAD_ARRIVE_RANGE,
                Some(route_point::MoveParams::Velocity(1.0)),
            ),
            (
                vector(first.position),
                0.5,
                Some(route_point::MoveParams::Velocity(3.0)),
            ),
            (
                vector(first.position),
                LEAD_ARRIVE_RANGE,
                Some(route_point::MoveParams::Velocity(1.0)),
            ),
            (
                vector(second.position),
                0.5,
                Some(route_point::MoveParams::Time(2.0)),
            ),
        ];
        let got: Vec<_> = route
            .iter()
            .map(|point| {
                (
                    point.position.clone(),
                    point.arrive_range,
                    point.move_params.clone(),
                )
            })
            .collect();
        assert_eq!(got, expected);

        let towards_first = Vec3::new(0.0, 0.500_654_7, 0.0);
        let towards_second = Vec3::new(-0.674_740_9, 0.224_093_1, -1.107_148_7);
        let facings = [towards_first, towards_first, towards_second, towards_second];
        for (point, expected) in route.iter().zip(facings) {
            let Some(route_point::RotateParams::Rotation(rotation)) = &point.rotate_params else {
                panic!("{:?} is not a fixed rotation", point.rotate_params);
            };
            let rotation = from_vector(rotation);
            assert!(close(rotation, expected), "{rotation:?}");
        }
    }

    #[test]
    fn a_script_speed_overrides_each_array_points_velocity() {
        let first = point(Vec3::new(0.0, 0.0, 10.0), 3.0, 0.0);
        let second = point(Vec3::new(10.0, 0.0, 10.0), 0.0, 2.0);

        let route = route_points(Vec3::ZERO, &[first, second], 5.0);

        let moves: Vec<_> = route.into_iter().map(|point| point.move_params).collect();
        let velocity = |v| Some(route_point::MoveParams::Velocity(v));
        assert_eq!(
            moves,
            [velocity(1.0), velocity(5.0), velocity(1.0), velocity(5.0)]
        );
    }

    fn mover(points: Vec<u32>) -> PointArrayMove {
        PointArrayMove {
            uid: testing::OWNER,
            point_array_id: ROUTE_ARRAY,
            points,
            speed: 0.0,
            template_id: 4,
            client_params: "params".to_owned(),
        }
    }

    fn walking() -> (Harness, Entity, Entity) {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::new(0.0, 0.0, 0.0));
        harness.clear_sent();

        (harness, scene, avatar)
    }

    #[test]
    fn a_point_array_move_sends_one_follow_route_notify_to_viewers() {
        let (mut harness, scene, avatar) = walking();

        move_avatar_by_point_array(&mut harness.world, scene, mover(vec![1, 2])).unwrap();

        let sent = harness.sent::<AvatarFollowRouteNotify>();
        assert_eq!(sent.len(), 1);
        let (recipient, notify) = &sent[0];
        assert_eq!(*recipient, Recipient::Players(vec![testing::OWNER]));
        let id = harness.world.get::<InScene>(avatar).unwrap().id.raw();
        assert_eq!(notify.entity_id, id);
        assert_eq!(
            (notify.template_id, notify.client_params.as_str()),
            (4, "params")
        );
        assert_eq!(notify.route.as_ref().unwrap().route_points.len(), 4);
        let now = harness.world.get::<PausableClock>(scene).unwrap().now_ms();
        assert_eq!(u64::from(notify.start_scene_time_ms), now);
    }

    #[test]
    fn the_route_starts_the_players_rtt_late_capped_at_999_ms() {
        for (rtt, delay) in [(87, 87), (1_500, 999)] {
            let (mut harness, scene, _) = walking();
            let player = harness.player(testing::OWNER);
            harness.world.entity_mut(player).insert(PlayerRtt(rtt));

            move_avatar_by_point_array(&mut harness.world, scene, mover(vec![1])).unwrap();

            let sent = harness.sent::<AvatarFollowRouteNotify>();
            let now = harness.world.get::<PausableClock>(scene).unwrap().now_ms();
            assert_eq!(u64::from(sent[0].1.start_scene_time_ms), now + delay);
        }
    }

    #[test]
    fn an_unknown_point_array_or_point_is_refused() {
        let (mut harness, scene, _) = walking();
        let mut unknown_array = mover(vec![1]);
        unknown_array.point_array_id = ROUTE_ARRAY + 1;

        for mv in [unknown_array, mover(vec![1, 9])] {
            let refused = move_avatar_by_point_array(&mut harness.world, scene, mv);
            assert_eq!(refused, Err(Retcode::FAIL));
        }

        assert!(harness.sent::<AvatarFollowRouteNotify>().is_empty());
    }

    #[test]
    fn an_empty_or_overlong_point_list_is_refused() {
        let (mut harness, scene, _) = walking();

        for points in [Vec::new(), vec![1; MAX_ROUTE_POINTS + 1]] {
            let refused = move_avatar_by_point_array(&mut harness.world, scene, mover(points));
            assert_eq!(refused, Err(Retcode::FAIL));
        }
    }

    #[test]
    fn a_player_outside_the_scene_is_refused() {
        let (mut harness, _, _) = walking();
        let dungeon = harness.scene(DUNGEON, SceneKind::Dungeon);

        let refused = move_avatar_by_point_array(&mut harness.world, dungeon, mover(vec![1]));

        assert_eq!(refused, Err(Retcode::FAIL));
    }
}
