//! A group's own curve gadget: a script sends it along one curve of the client's level data.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{SnezhnayaTrainRouteLine, SnezhnayaTrainState};
use open_shen_resources::{GadgetCurvePathRow, ResourcePack};
use open_shen_types::Vec3;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::InScene;

use super::ride::{nearest_on, running_place, shown_state};
use super::{SnezhnayaTrain, notify_state, scene_id_of, scene_time_ms};
use crate::error::GadgetError;
use crate::gadget::Gadget;
use crate::gadget::consts::GadgetType;

/// A gadget this close to the end of its curve has arrived.
const ARRIVED_M: f32 = 2.0;
/// A curve may start or wait at speed 0, which would hold a ride there for good.
const MIN_PACE: f32 = 0.5;

/// A script's ride, until its end or a stop.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct CurveRide {
    curve_id: u32,
    speed: f32,
    /// The scene time the server last looked at it.
    run_to_ms: u64,
}

/// Starts the gadget at point `start` of the curve, off whatever curve it was on.
///
/// The client has the curve and moves the gadget itself. One the pack lacks never ends here.
pub fn send_along_curve(
    world: &mut World,
    gadget: Entity,
    curve_id: u32,
    speed: f32,
    start: u32,
) -> Result<(), GadgetError> {
    let is_on_curves = world
        .get::<Gadget>(gadget)
        .is_some_and(|held| held.kind == GadgetType::CurveMoveGadget);
    if !is_on_curves {
        return Err(GadgetError::NotACurveGadget(gadget));
    }

    let scene = world.get::<InScene>(gadget).map(|at| at.scene);
    let scene = scene.ok_or(GadgetError::NotAGadget(gadget))?;
    let state = SnezhnayaTrainState {
        start_time: scene_time_ms(world, scene),
        route_id: curve_id,
        point_index: start,
        speed,
        is_started: true,
        route_line_list: vec![SnezhnayaTrainRouteLine {
            route_id_list: vec![curve_id],
            ..SnezhnayaTrainRouteLine::default()
        }],
        ..SnezhnayaTrainState::default()
    };

    let ride = CurveRide { curve_id, speed, run_to_ms: state.start_time };
    world
        .entity_mut(gadget)
        .insert((SnezhnayaTrain { state, caller: None }, ride));
    notify_state(world, gadget);

    // Its client takes it to that point too.
    let data = world.resource::<GameData>().0.clone();
    let curve = curve_under(world, gadget, &data, curve_id);
    if let Some(at) = curve.and_then(|curve| curve.points.get(start as usize)) {
        put_at(world, gadget, *at);
    }

    Ok(())
}

/// Moves each ride on that nobody sees, and ends the ones at the end of their curve.
///
/// A curve the pack lacks is left to the clients, and one that ends where it starts goes round.
pub(crate) fn follow_curves(world: &mut World) {
    let mut rides = world.query_filtered::<Entity, With<CurveRide>>();
    let riding: Vec<Entity> = rides.iter(world).collect();
    let data = world.resource::<GameData>().0.clone();
    for gadget in riding {
        follow(world, gadget, &data);
    }
}

fn follow(world: &mut World, gadget: Entity, data: &ResourcePack) {
    let scene = world.get::<InScene>(gadget).map(|at| at.scene);
    let now_ms = scene.map_or(0, |scene| scene_time_ms(world, scene));
    let Some(mut ride) = world.get_mut::<CurveRide>(gadget) else {
        return;
    };

    let passed = Duration::from_millis(now_ms.saturating_sub(ride.run_to_ms));
    ride.run_to_ms = now_ms;
    let (curve_id, speed) = (ride.curve_id, ride.speed);

    let (Some(curve), Some(at)) = (
        curve_under(world, gadget, data, curve_id),
        world.get::<Transform>(gadget).map(|at| at.pos),
    ) else {
        return;
    };

    // The client that drives it reports its moves, so we run it only while none does.
    let mut pos = at;
    if viewers_of(world, gadget).is_empty() {
        pos = place_after(curve, speed, at, passed.as_secs_f32());
        put_at(world, gadget, pos);
    }

    let (start, end) = (curve.points[0], curve.points[curve.points.len() - 1]);
    if pos.distance(end) <= ARRIVED_M && start.distance(end) > ARRIVED_M {
        put_at(world, gadget, end);
        stand(world, gadget);
        tell_arrival(world, gadget, curve);
    }
}

/// Where a gadget at `from` is on the curve `secs` later.
fn place_after(curve: &GadgetCurvePathRow, speed: f32, from: Vec3, secs: f32) -> Vec3 {
    let Some(place) = nearest_on(curve.curve_id, &curve.points, from) else {
        return from;
    };

    let (mut progress, mut left) = (place.progress, secs);
    for index in place.point_index as usize..curve.points.len() - 1 {
        let (start, end) = (curve.points[index], curve.points[index + 1]);
        let pace = match curve.speeds.get(index..index + 2) {
            Some(&[at_start, at_end]) => at_start + (at_end - at_start) * progress,
            _ => speed,
        }
        .max(MIN_PACE);

        let to_end = start.distance(end) * (1.0 - progress) / pace;
        if left < to_end {
            return start + (end - start) * (progress + (1.0 - progress) * left / to_end);
        }

        left -= to_end;
        progress = 0.0;
    }

    curve.points[curve.points.len() - 1]
}

/// Ends a ride where it is, if `gadget` is on one.
pub(crate) fn stop_ride(world: &mut World, gadget: Entity) -> bool {
    if world.get::<CurveRide>(gadget).is_none() {
        return false;
    }

    stand(world, gadget);
    notify_state(world, gadget);

    true
}

/// Whoever sees it from here on gets it standing there.
fn stand(world: &mut World, gadget: Entity) {
    let placed =
        shown_state(world, gadget).filter(|state| running_place(world, gadget, state).is_some());
    let mut entity = world.entity_mut(gadget);
    entity.remove::<CurveRide>();
    match placed {
        Some(state) => {
            let state = SnezhnayaTrainState { is_started: false, ..state };
            entity.insert(SnezhnayaTrain { state, caller: None });
        }
        None => {
            entity.remove::<SnezhnayaTrain>();
        }
    }
}

/// The group hears a ride's end as a platform's reach of the curve's last point.
fn tell_arrival(world: &mut World, gadget: Entity, curve: &GadgetCurvePathRow) {
    let (Some(from), Some(at)) = (
        world.get::<FromGroup>(gadget).copied(),
        world.get::<InScene>(gadget).copied(),
    ) else {
        return;
    };

    let evt = ScriptEvent {
        param1: from.config_id.0.into(),
        param2: curve.curve_id.into(),
        param3: curve.points.len() as i64 - 1,
        source_eid: Some(at.id),
        source_name: from.config_id.0.to_string(),
        ..ScriptEvent::default()
    };
    let target = GroupTarget::Group(from.group);
    raise_now(
        world,
        GroupEvent::new(EventType::PlatformReachPoint, target, evt),
    );
}

fn curve_under<'data>(
    world: &World,
    gadget: Entity,
    data: &'data ResourcePack,
    curve_id: u32,
) -> Option<&'data GadgetCurvePathRow> {
    let scene_id = scene_id_of(world, world.get::<InScene>(gadget)?.scene)?;
    let curve = data.gadget().curve_paths.get((scene_id, curve_id))?;

    (curve.points.len() > 1).then_some(curve)
}

fn put_at(world: &mut World, gadget: Entity, pos: Vec3) {
    if let Some(mut transform) = world.get_mut::<Transform>(gadget)
        && transform.pos != pos
    {
        transform.pos = pos;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_proto::game::SnezhnayaTrainStateNotify;
    use open_shen_types::GadgetId;

    use super::*;
    use crate::snezhnaya_train::ride::shown_state;
    use crate::testing::{GADGET_CURVE, Harness, OWNER, QUEST_TRAIN, UI_BOARD};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    /// A curve only the client has.
    const CURVE: u32 = 360600035;

    fn spawned(gadget: GadgetId) -> (Harness, Entity) {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {gadget}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n",
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let gadget = harness.gadget(group, 1).expect("spawned by the builder");
        harness.sent::<SnezhnayaTrainStateNotify>();

        (harness, gadget)
    }

    #[test]
    fn a_curve_gadget_starts_on_the_named_curve_for_who_sees_it() {
        let (mut harness, gadget) = spawned(QUEST_TRAIN);

        send_along_curve(&mut harness.world, gadget, CURVE, 12.0, 0).expect("a curve gadget");
        harness.settle();

        let sent = harness.sent::<SnezhnayaTrainStateNotify>();
        let [(Recipient::Players(viewers), notify)] = sent.as_slice() else {
            panic!("{} notifies, or not to its viewers", sent.len());
        };
        let state = notify.train_state.as_ref().expect("a state");
        assert_eq!(viewers.as_slice(), [OWNER]);
        assert_eq!(notify.entity_id, harness.entity_id(gadget).raw());
        assert_eq!(
            (
                state.route_id,
                state.point_index,
                state.speed,
                state.is_started
            ),
            (CURVE, 0, 12.0, true)
        );
        assert_eq!(state.route_line_list[0].route_id_list, [CURVE]);
    }

    #[test]
    fn a_curve_gadget_can_start_on_its_way_along_the_curve() {
        let (mut harness, gadget) = spawned(QUEST_TRAIN);

        send_along_curve(&mut harness.world, gadget, GADGET_CURVE, 10.0, 1).unwrap();

        let held = harness.world.get::<SnezhnayaTrain>(gadget).unwrap();
        assert_eq!(held.state.point_index, 1);
        assert_eq!(pos(&harness, gadget), Vec3::new(150.0, 0.0, 170.0));
    }

    /// A curve gadget in group 7, which records what it hears of a reached point.
    fn listening() -> Harness {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {QUEST_TRAIN}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"over\", \
               event = EventType.EVENT_PLATFORM_REACH_POINT, source = \"\", \
               action = \"action_over\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"over\" }}, rand_weight = 100 }} }}\n\
             function action_over(context, evt) Record(context, \"over \" .. evt.param1 .. \
               \" \" .. evt.param2 .. \" \" .. evt.param3 .. \" \" .. evt.source_name) end\n",
        );

        Harness::new(&[(7, AT, source.as_str())])
    }

    /// Lets the clock run on, with a tick each second as the world has them.
    fn run_for(harness: &mut Harness, secs: u32) {
        for _ in 0..secs {
            harness.advance(Duration::from_secs(1));
            harness.tick();
        }
    }

    fn pos(harness: &Harness, gadget: Entity) -> Vec3 {
        harness.world.get::<Transform>(gadget).unwrap().pos
    }

    #[test]
    fn a_ride_nobody_sees_ends_by_the_servers_clock_and_tells_its_group() {
        let mut harness = listening();
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let gadget = harness.gadget(group, 1).unwrap();

        // 40 m of curve at 10 m/s.
        send_along_curve(&mut harness.world, gadget, GADGET_CURVE, 10.0, 0).unwrap();
        run_for(&mut harness, 3);
        let under_way = (pos(&harness, gadget), harness.log());
        run_for(&mut harness, 2);

        assert_eq!(under_way, (Vec3::new(160.0, 0.0, 170.0), Vec::new()));
        assert_eq!(pos(&harness, gadget), Vec3::new(170.0, 0.0, 170.0));
        assert_eq!(harness.log(), [format!("7 over 1 {GADGET_CURVE} 2 1")]);
        let shown = shown_state(&harness.world, gadget).unwrap();
        assert!(!shown.is_started);
        assert_eq!((shown.point_index, shown.route_progress), (1, 1.0));
    }

    #[test]
    fn who_sees_a_ride_anew_gets_it_where_it_is() {
        let mut harness = listening();
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let gadget = harness.gadget(group, 1).unwrap();
        send_along_curve(&mut harness.world, gadget, GADGET_CURVE, 10.0, 0).unwrap();

        run_for(&mut harness, 3);
        let shown = shown_state(&harness.world, gadget).unwrap();

        assert!(shown.is_started);
        assert_eq!((shown.point_index, shown.route_progress), (1, 0.5));
        assert_eq!(shown.start_time, scene_time_ms(&harness.world, scene));
    }

    #[test]
    fn a_ride_with_a_viewer_is_over_once_its_client_brings_it_to_the_end() {
        let mut harness = listening();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let gadget = harness.gadget(group, 1).unwrap();

        send_along_curve(&mut harness.world, gadget, GADGET_CURVE, 10.0, 0).unwrap();
        run_for(&mut harness, 9);
        let waits = (pos(&harness, gadget), harness.log());
        let brought = Vec3::new(168.5, 0.0, 170.0);
        harness.world.get_mut::<Transform>(gadget).unwrap().pos = brought;
        harness.tick();

        assert_eq!(waits, (Vec3::new(150.0, 0.0, 150.0), Vec::new()));
        assert_eq!(harness.log().len(), 1);
        assert!(!shown_state(&harness.world, gadget).unwrap().is_started);
    }

    #[test]
    fn a_stopped_ride_stands_where_it_was() {
        let mut harness = listening();
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let gadget = harness.gadget(group, 1).unwrap();
        send_along_curve(&mut harness.world, gadget, GADGET_CURVE, 10.0, 0).unwrap();
        run_for(&mut harness, 1);

        crate::platform::stop(&mut harness.world, gadget).unwrap();
        run_for(&mut harness, 9);

        assert_eq!(pos(&harness, gadget), Vec3::new(150.0, 0.0, 160.0));
        assert!(harness.log().is_empty());
        let shown = shown_state(&harness.world, gadget).unwrap();
        assert!(!shown.is_started);
        assert_eq!((shown.point_index, shown.route_progress), (0, 0.5));
    }

    #[test]
    fn a_ride_along_a_curve_the_pack_lacks_is_left_to_the_client() {
        let (mut harness, gadget) = spawned(QUEST_TRAIN);
        send_along_curve(&mut harness.world, gadget, CURVE, 12.0, 0).unwrap();

        run_for(&mut harness, 30);

        assert_eq!(pos(&harness, gadget), AT);
        assert!(shown_state(&harness.world, gadget).unwrap().is_started);
    }

    #[test]
    fn a_curves_own_speeds_count_before_the_rides() {
        let curve = |speeds| GadgetCurvePathRow {
            points: vec![Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0)],
            speeds,
            ..GadgetCurvePathRow::default()
        };
        let (curve, plain) = (curve(vec![10.0, 30.0]), curve(Vec::new()));
        let after_a_second = |curve, from| place_after(curve, 1.0, from, 1.0);

        assert_eq!(after_a_second(&curve, Vec3::ZERO).x, 10.0);
        assert_eq!(after_a_second(&curve, Vec3::new(50.0, 0.0, 0.0)).x, 70.0);
        assert_eq!(after_a_second(&curve, Vec3::new(90.0, 0.0, 0.0)).x, 100.0);
        assert_eq!(after_a_second(&plain, Vec3::ZERO).x, 1.0);
    }

    #[test]
    fn a_ride_starts_and_ends_on_a_curve_that_is_slowest_there() {
        let curve = GadgetCurvePathRow {
            points: vec![
                Vec3::ZERO,
                Vec3::new(10.0, 0.0, 0.0),
                Vec3::new(20.0, 0.0, 0.0),
            ],
            speeds: vec![0.0, 5.0, 0.0],
            ..GadgetCurvePathRow::default()
        };
        let mut at = Vec3::ZERO;
        for _ in 0..30 {
            at = place_after(&curve, 0.0, at, 1.0);
        }

        assert_eq!(at.x, 20.0);
    }

    #[test]
    fn a_gadget_of_another_type_stays_where_it_is() {
        let (mut harness, gadget) = spawned(UI_BOARD);

        let refused = send_along_curve(&mut harness.world, gadget, CURVE, 12.0, 0);
        harness.settle();

        assert!(matches!(refused, Err(GadgetError::NotACurveGadget(_))));
        assert!(harness.sent::<SnezhnayaTrainStateNotify>().is_empty());
    }
}
