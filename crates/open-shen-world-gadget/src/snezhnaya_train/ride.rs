//! A quest's train: its place on the rails, its send-off and where it shows while it runs.

use std::iter;

use open_shen_ecs::prelude::*;
use open_shen_lua::GadgetScript;
use open_shen_proto::game::{SnezhnayaTrainRouteLine, SnezhnayaTrainState};
use open_shen_resources::SnezhnayaTrainTables;
use open_shen_types::{SceneId, Vec3};
use open_shen_world_ability::{GlobalValueUpdate, GlobalValueUpdated, key_hash};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::InScene;

use super::{SnezhnayaTrain, notify_state, scene_id_of, scene_time_ms};

/// The train's ability leaves the station once an update puts this over 0.
const RUNNING_STATE: &str = "SnezhnayaTrain_Running_State";
/// Scripts put a train within a metre of its curve, anything further isn't on the rails.
const MAX_OFF_RAIL_M: f32 = 5.0;

/// Where a position falls on a curve: `progress` of the way from a point to the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RailPlace {
    pub(super) route_id: u32,
    pub(super) point_index: u32,
    pub(super) progress: f32,
    pub(super) distance: f32,
}

pub(super) fn has_ride(world: &World, entity: Entity) -> bool {
    let trains = &world.resource::<GameData>().0.gadget().snezhnaya_trains;

    world
        .get::<FromGroup>(entity)
        .is_some_and(|from| trains.rides.get((from.group_id, from.config_id)).is_some())
}

/// The state of a group's train, stopped on one line over its whole ride.
///
/// Without a ride row it goes to the end of the leg under it.
pub(super) fn ride_state(
    world: &World,
    entity: Entity,
    scene: Entity,
    script: &GadgetScript,
) -> Option<SnezhnayaTrainState> {
    let from = world.get::<FromGroup>(entity)?;
    let scene_id = scene_id_of(world, scene)?;
    let trains = &world.resource::<GameData>().0.gadget().snezhnaya_trains;
    let speed = trains
        .tracks
        .iter()
        .find(|track| track.scene_id == scene_id)?
        .speed;

    let line = match trains.rides.get((from.group_id, from.config_id)) {
        Some(ride) => trains.legs(&ride.legs)?.concat(),
        None => leg_under(trains, scene_id, script.pos)?.to_vec(),
    };
    let place = nearest_place(trains, scene_id, &line, script.pos)?;
    if place.distance > MAX_OFF_RAIL_M {
        return None;
    }

    let state = SnezhnayaTrainState {
        speed,
        route_line_list: vec![SnezhnayaTrainRouteLine {
            route_id_list: line_from(trains, &line, place.route_id),
            ..SnezhnayaTrainRouteLine::default()
        }],
        ..SnezhnayaTrainState::default()
    };

    Some(state_at(state, place, scene_time_ms(world, scene)))
}

/// The line from the route under the train on, at full speed past the stations on its way.
fn line_from(trains: &SnezhnayaTrainTables, line: &[u32], start: u32) -> Vec<u32> {
    let ahead = line.iter().skip_while(|route_id| **route_id != start);
    let mut line: Vec<u32> = ahead.copied().collect();
    let on_the_way = line.len().saturating_sub(1).max(1);
    for route_id in &mut line[1..on_the_way] {
        *route_id = trains.through(*route_id);
    }

    line
}

pub(super) fn state_at(
    state: SnezhnayaTrainState,
    place: RailPlace,
    now_ms: u64,
) -> SnezhnayaTrainState {
    SnezhnayaTrainState {
        start_time: now_ms,
        route_id: place.route_id,
        point_index: place.point_index,
        route_progress: place.progress,
        ..state
    }
}

fn leg_under(trains: &SnezhnayaTrainTables, scene_id: SceneId, pos: Vec3) -> Option<&[u32]> {
    trains
        .curves
        .iter()
        .filter_map(|leg| {
            let place = nearest_place(trains, scene_id, &leg.route_ids, pos)?;

            Some((place.distance, leg.route_ids.as_slice()))
        })
        .min_by(|(near, _), (far, _)| near.total_cmp(far))
        .map(|(_, route_ids)| route_ids)
}

pub(super) fn nearest_place(
    trains: &SnezhnayaTrainTables,
    scene_id: SceneId,
    route_ids: &[u32],
    pos: Vec3,
) -> Option<RailPlace> {
    route_ids
        .iter()
        .filter_map(|&route_id| nearest_on(route_id, trains.path_in(scene_id, route_id)?, pos))
        .min_by(|near, far| near.distance.total_cmp(&far.distance))
}

pub(super) fn nearest_on(route_id: u32, points: &[Vec3], pos: Vec3) -> Option<RailPlace> {
    points
        .windows(2)
        .zip(0..)
        .map(|(ends, point_index)| {
            let along = ends[1] - ends[0];
            let length_sq = dot(along, along);
            let progress = if length_sq > 0.0 {
                (dot(pos - ends[0], along) / length_sq).clamp(0.0, 1.0)
            } else {
                0.0
            };

            RailPlace {
                route_id,
                point_index,
                progress,
                distance: pos.distance(ends[0] + along * progress),
            }
        })
        .min_by(|near, far| near.distance.total_cmp(&far.distance))
}

fn dot(a: Vec3, b: Vec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

/// Sends a standing train off, its own client drives it from here.
pub(crate) fn on_value_updated(world: &mut World, updated: &GlobalValueUpdated) {
    let (GlobalValueUpdate::Add(value) | GlobalValueUpdate::Set(value)) = updated.update;
    if updated.key != key_hash(RUNNING_STATE) || value <= 0.0 {
        return;
    }

    let Some(scene) = world.get::<InScene>(updated.entity).map(|at| at.scene) else {
        return;
    };

    let now_ms = scene_time_ms(world, scene);
    let Some(mut train) = world.get_mut::<SnezhnayaTrain>(updated.entity) else {
        return;
    };

    if train.state.is_started {
        return;
    }

    train.state.is_started = true;
    train.state.start_time = now_ms;
    notify_state(world, updated.entity);
}

/// The state a newcomer gets, a running train's at the place its client last moved it to.
pub(crate) fn shown_state(world: &World, train: Entity) -> Option<SnezhnayaTrainState> {
    let state = world.get::<SnezhnayaTrain>(train)?.state.clone();
    if !state.is_started {
        return Some(state);
    }

    let place = running_place(world, train, &state);
    let scene = world.get::<InScene>(train).map(|at| at.scene);

    Some(match (place, scene) {
        (Some(place), Some(scene)) => state_at(state, place, scene_time_ms(world, scene)),
        _ => state,
    })
}

/// Where a train is on its lines, or another gadget on its curve. `None` where the pack has none.
pub(super) fn running_place(
    world: &World,
    train: Entity,
    state: &SnezhnayaTrainState,
) -> Option<RailPlace> {
    let scene_id = scene_id_of(world, world.get::<InScene>(train)?.scene)?;
    let pos = world.get::<Transform>(train)?.pos;
    let gadgets = world.resource::<GameData>().0.gadget();
    let curves = state.route_line_list.iter();
    let curves = curves.flat_map(|line| line.route_id_list.iter().copied());
    // Two curves share the point they meet in, and the train is on the one its state names.
    let route_ids: Vec<u32> = iter::once(state.route_id).chain(curves).collect();

    let on_rails = nearest_place(&gadgets.snezhnaya_trains, scene_id, &route_ids, pos);

    on_rails.or_else(|| {
        let curve = gadgets.curve_paths.get((scene_id, state.route_id))?;

        nearest_on(state.route_id, &curve.points, pos)
    })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{SceneEntityInfo, SnezhnayaTrainStateNotify, scene_entity_info};
    use open_shen_types::GadgetId;
    use open_shen_world_ability::send_global_value_update;

    use super::*;
    use crate::gadget::scene_gadget_info;
    use crate::testing::{
        Harness, OWNER, QUEST_TRAIN, RIDE_GROUP, STATION_TRAIN, TRAIN_PATH, TRAIN_PATH_ON,
        TRAIN_PATH_ON_THROUGH,
    };

    /// A quarter up the first half of `TRAIN_PATH`, a metre beside it.
    const PLATFORM: Vec3 = Vec3::new(151.0, 0.0, 155.0);
    const NO_RIDE_GROUP: u32 = 7;

    fn spawned(group: u32, gadget: GadgetId, at: Vec3) -> (Harness, Entity) {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {gadget}, \
               pos = {{ x = {}, y = {}, z = {} }}, level = 1, state = 902 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n",
            at.x, at.y, at.z
        );
        let mut harness = Harness::new(&[(group, at, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, at);
        let group = harness
            .group(scene, group)
            .expect("loaded around the anchor");
        let train = harness.gadget(group, 1).expect("spawned by the builder");

        (harness, train)
    }

    fn held(harness: &Harness, train: Entity) -> SnezhnayaTrainState {
        let train = harness.world.get::<SnezhnayaTrain>(train);

        train.expect("a train state").state.clone()
    }

    fn place(state: &SnezhnayaTrainState) -> (u32, u32, f32) {
        (state.route_id, state.point_index, state.route_progress)
    }

    fn lines(state: &SnezhnayaTrainState) -> Vec<Vec<u32>> {
        let lines = state.route_line_list.iter();

        lines.map(|line| line.route_id_list.clone()).collect()
    }

    fn update(harness: &mut Harness, train: Entity, key: &str, update: GlobalValueUpdate) {
        let to = Recipient::Player(OWNER);
        send_global_value_update(&mut harness.world, train, to, key_hash(key), update);
        harness.settle();
    }

    fn appeared(harness: &Harness, train: Entity) -> SnezhnayaTrainState {
        let mut info = SceneEntityInfo::default();
        scene_gadget_info(&harness.world, train, &mut info);
        let Some(scene_entity_info::Entity::Gadget(gadget)) = info.entity else {
            panic!("a gadget's info");
        };

        gadget.snezhnaya_train_state.expect("a train state")
    }

    #[test]
    fn the_nearest_place_lies_on_the_closest_stretch_and_never_past_the_ends() {
        let points = [150.0, 170.0, 200.0].map(|x| Vec3::new(x, 0.0, 150.0));
        let nearest = |x, z| {
            let place = nearest_on(9, &points, Vec3::new(x, 0.0, z)).unwrap();

            (place.point_index, place.progress, place.distance)
        };

        assert_eq!(nearest(155.0, 153.0), (0, 0.25, 3.0));
        assert_eq!(nearest(185.0, 150.0), (1, 0.5, 0.0));
        assert_eq!(nearest(140.0, 150.0), (0, 0.0, 10.0));
        assert_eq!(nearest(210.0, 150.0), (1, 1.0, 10.0));
        assert_eq!(nearest_on(9, &points[..1], Vec3::ZERO), None);
    }

    #[test]
    fn two_points_in_one_spot_are_a_place_too() {
        let spot = Vec3::new(150.0, 0.0, 150.0);

        let place = nearest_on(9, &[spot, spot], Vec3::new(153.0, 0.0, 154.0)).unwrap();

        assert_eq!((place.progress, place.distance), (0.0, 5.0));
    }

    #[test]
    fn a_train_with_a_ride_stands_where_its_script_puts_it_on_one_line_of_all_its_legs() {
        let (harness, train) = spawned(RIDE_GROUP, QUEST_TRAIN, PLATFORM);

        let state = held(&harness, train);

        assert_eq!(place(&state), (TRAIN_PATH, 0, 0.25));
        assert_eq!(lines(&state), [[TRAIN_PATH, TRAIN_PATH_ON]]);
        assert_eq!((state.speed, state.is_started), (16.0, false));
        assert_eq!(appeared(&harness, train), state);
    }

    #[test]
    fn a_line_starts_at_the_trains_route_and_passes_the_stations_between_at_full_speed() {
        let (harness, _) = spawned(RIDE_GROUP, QUEST_TRAIN, PLATFORM);
        let trains = &harness
            .world
            .resource::<GameData>()
            .0
            .gadget()
            .snezhnaya_trains;
        let line = [TRAIN_PATH, TRAIN_PATH_ON, TRAIN_PATH, TRAIN_PATH_ON];

        let through = [TRAIN_PATH, TRAIN_PATH_ON_THROUGH, TRAIN_PATH, TRAIN_PATH_ON];
        assert_eq!(line_from(trains, &line, TRAIN_PATH), through);
        let from_second = [TRAIN_PATH_ON, TRAIN_PATH, TRAIN_PATH_ON];
        assert_eq!(line_from(trains, &line, TRAIN_PATH_ON), from_second);
        assert_eq!(line_from(trains, &line[..1], TRAIN_PATH), [TRAIN_PATH]);
    }

    #[test]
    fn a_train_without_a_ride_goes_to_the_end_of_the_leg_under_it() {
        let (harness, train) = spawned(NO_RIDE_GROUP, QUEST_TRAIN, PLATFORM);

        assert_eq!(lines(&held(&harness, train)), [[TRAIN_PATH]]);
    }

    #[test]
    fn a_train_off_the_rails_gets_no_state() {
        let away = PLATFORM + Vec3::new(-20.0, 0.0, 0.0);

        for group in [RIDE_GROUP, NO_RIDE_GROUP] {
            let (harness, train) = spawned(group, QUEST_TRAIN, away);
            assert!(harness.world.get::<SnezhnayaTrain>(train).is_none());
        }
    }

    #[test]
    fn a_station_train_gets_a_state_only_with_a_ride() {
        let (harness, train) = spawned(NO_RIDE_GROUP, STATION_TRAIN, PLATFORM);
        assert!(harness.world.get::<SnezhnayaTrain>(train).is_none());

        let (harness, train) = spawned(RIDE_GROUP, STATION_TRAIN, PLATFORM);
        assert_eq!(place(&held(&harness, train)), (TRAIN_PATH, 0, 0.25));
    }

    #[test]
    fn raising_the_running_state_starts_the_train_once_and_tells_its_viewers() {
        let (mut harness, train) = spawned(RIDE_GROUP, QUEST_TRAIN, PLATFORM);
        let scene = harness.big_world();
        let now = harness.world.resource::<WallClock>().now();
        let clock = PausableClock::new(42_000, now);
        harness.world.entity_mut(scene).insert(clock);
        harness.sent::<SnezhnayaTrainStateNotify>();

        update(
            &mut harness,
            train,
            RUNNING_STATE,
            GlobalValueUpdate::Add(1.0),
        );
        update(
            &mut harness,
            train,
            RUNNING_STATE,
            GlobalValueUpdate::Add(1.0),
        );

        let state = held(&harness, train);
        assert_eq!((state.is_started, state.start_time), (true, 42_000));
        assert_eq!(place(&state), (TRAIN_PATH, 0, 0.25));
        let sent = harness.sent::<SnezhnayaTrainStateNotify>();
        let [(Recipient::Players(viewers), notify)] = &sent[..] else {
            panic!("one notify to the train's viewers: {sent:?}");
        };
        assert_eq!(viewers, &[OWNER]);
        assert_eq!(notify.entity_id, harness.entity_id(train).raw());
        assert_eq!(notify.train_state.as_ref(), Some(&state));
    }

    #[test]
    fn another_value_or_none_over_zero_starts_no_train() {
        let (mut harness, train) = spawned(RIDE_GROUP, QUEST_TRAIN, PLATFORM);

        let graph = "SnezhnayaTrain_ChangeGraph";
        update(&mut harness, train, graph, GlobalValueUpdate::Add(1.0));
        update(
            &mut harness,
            train,
            RUNNING_STATE,
            GlobalValueUpdate::Set(0.0),
        );

        assert!(!held(&harness, train).is_started);
    }

    #[test]
    fn a_running_train_appears_where_it_was_last_moved_to() {
        let (mut harness, train) = spawned(RIDE_GROUP, QUEST_TRAIN, PLATFORM);
        update(
            &mut harness,
            train,
            RUNNING_STATE,
            GlobalValueUpdate::Add(1.0),
        );

        let mut transform = harness.world.get_mut::<Transform>(train).unwrap();
        transform.pos = Vec3::new(180.0, 0.0, 171.0);

        let shown = appeared(&harness, train);
        assert_eq!(place(&shown), (TRAIN_PATH_ON, 0, 0.5));
        assert!(shown.is_started);
    }
}
