//! What a caller's train map hears of their train: the station it stands at, or its ride.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    SnezhnayaTrainRouteLine, SnezhnayaTrainSetDestinationReq, SnezhnayaTrainState,
    SnezhnayaTrainTravelNotify, SnezhnayaTrainTravelState,
};
use open_shen_resources::{SnezhnayaTrainStationRow, SnezhnayaTrainTables};
use open_shen_types::{SceneId, Uid, Vec3};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::events::SceneInitFinished;
use open_shen_world_scene::ids::InScene;

use super::ride::running_place;
use super::{SnezhnayaTrain, callers_train, place_on, scene_id_of};

/// A train this close to the end of a station's curve has reached the station.
const AT_STATION_M: f32 = 30.0;

/// The last word the caller's client got, which it forgets with the scene.
#[derive(Component, Clone, Debug, PartialEq)]
pub(super) struct TrainTravel(SnezhnayaTrainTravelNotify);

/// The state of a train called just past a station, at rest at the station's stop.
///
/// The client asks for the next curve once that one is the nearest, and the train would run on.
pub(super) fn at_stop(
    trains: &SnezhnayaTrainTables,
    scene_id: SceneId,
    called: &SnezhnayaTrainState,
) -> Option<SnezhnayaTrainState> {
    let arrival = curve_before(called)?;
    trains.station_on(scene_id, arrival)?;

    let points = trains.path_in(scene_id, called.route_id)?;
    let place = place_on(points, called.point_index, called.route_progress)?;
    let stop = *trains.path_in(scene_id, arrival)?.last()?;
    if stop.distance(place) > AT_STATION_M {
        return None;
    }

    let resting = at_end_of(trains, scene_id, arrival, called)?;

    Some(SnezhnayaTrainState {
        speed: called.speed,
        route_line_list: vec![SnezhnayaTrainRouteLine {
            route_id_list: vec![arrival],
            ..SnezhnayaTrainRouteLine::default()
        }],
        ..resting
    })
}

/// The state of a train called to a station with a siding, at rest at its end.
///
/// Official lets it roll in, but its client reports no place on a siding.
pub(super) fn on_siding(
    trains: &SnezhnayaTrainTables,
    scene_id: SceneId,
    called: &SnezhnayaTrainState,
) -> Option<SnezhnayaTrainState> {
    let station = trains.station_on(scene_id, last_curve(called))?;

    at_end_of(trains, scene_id, station.siding, called)
}

fn at_end_of(
    trains: &SnezhnayaTrainTables,
    scene_id: SceneId,
    curve: u32,
    called: &SnezhnayaTrainState,
) -> Option<SnezhnayaTrainState> {
    let last_stretch = trains.path_in(scene_id, curve)?.len().checked_sub(2)?;

    Some(SnezhnayaTrainState {
        start_time: called.start_time,
        route_id: curve,
        point_index: u32::try_from(last_stretch).ok()?,
        route_progress: 1.0,
        is_started: true,
        ..SnezhnayaTrainState::default()
    })
}

/// Tells the caller's map which station their train was called to.
///
/// Off every station the client works it out from the curve.
pub(super) fn stand(world: &mut World, train: Entity, called: &SnezhnayaTrainState) {
    let Some(mut notify) = placed(world, train) else {
        return;
    };

    let trains = &world.resource::<GameData>().0.gadget().snezhnaya_trains;
    let scene_id = world.get::<InScene>(train);
    let scene_id = scene_id.and_then(|at| scene_id_of(world, at.scene));
    let station = scene_id.and_then(|id| trains.station_on(id, last_curve(called)));
    if let Some(station) = station {
        notify.state = SnezhnayaTrainTravelState::STOPPED;
        notify.target_station_id = station.id;
    }

    tell(world, train, notify);
}

/// Tells the caller's map about the ride they asked for.
pub(super) fn set_off(world: &mut World, train: Entity, req: &SnezhnayaTrainSetDestinationReq) {
    let Some(mut notify) = placed(world, train) else {
        return;
    };

    let mut stations = req.station_id_list.clone();
    let target = req.target_station_id;
    if !stations.contains(&target) {
        stations.push(target);
    }

    let from = world.get::<TrainTravel>(train);
    if let Some(from) = from.and_then(|travel| last_station(&travel.0)) {
        // The client finds no way on from a station its list lacks.
        if !stations.contains(&from) {
            stations.insert(0, from);
        }
        notify.passed_station_id_list = vec![from];
    }

    notify.state = SnezhnayaTrainTravelState::RUNNING;
    notify.station_id_list = stations;
    notify.target_station_id = target;
    notify.source_id = req.source_id;

    tell(world, train, notify);
}

/// Reports each station a running train reaches, the last one as its stop.
pub(crate) fn follow_rides(world: &mut World) {
    let mut trains = world.query::<(Entity, &SnezhnayaTrain, &TrainTravel, &Transform, &InScene)>();
    let running = SnezhnayaTrainTravelState::RUNNING;
    let reached: Vec<(Entity, u32, Vec3)> = trains
        .iter(world)
        .filter(|(_, _, travel, ..)| travel.0.state == running)
        .filter_map(|(entity, train, travel, at, scene)| {
            let scene_id = scene_id_of(world, scene.scene)?;
            let (station, stop) =
                reached_station(world, scene_id, &train.state, &travel.0, at.pos)?;

            Some((entity, station, stop))
        })
        .collect();

    for (train, station, stop) in reached {
        let Some(before) = world.get::<TrainTravel>(train).cloned() else {
            continue;
        };
        let Some(mut notify) = placed(world, train) else {
            continue;
        };

        let before = before.0;
        let has_arrived = station == before.target_station_id;
        notify.state = running;
        if has_arrived {
            notify.state = SnezhnayaTrainTravelState::STOPPED;
            notify.pos = Some(to_vector(stop));
        }
        notify.station_id_list = before.station_id_list;
        notify.passed_station_id_list = before.passed_station_id_list;
        notify.passed_station_id_list.push(station);
        notify.target_station_id = before.target_station_id;
        notify.source_id = before.source_id;
        tell(world, train, notify);
    }
}

pub(crate) fn on_scene_init_finished(world: &mut World, event: &SceneInitFinished) {
    let player = world.resource::<PlayerIndex>().get(event.uid);
    let presence = player.and_then(|player| world.get::<ScenePresence>(player).copied());
    let train = presence.and_then(|presence| callers_train(world, presence.scene, event.uid));
    let travel = train.and_then(|train| world.get::<TrainTravel>(train).cloned());
    if let Some(travel) = travel {
        send_travel(world, event.uid, travel.0);
    }
}

/// The first station not yet passed whose curve ends where the train is, and that end.
///
/// The station it passed last may be listed again, and we don't report it twice.
fn reached_station(
    world: &World,
    scene_id: SceneId,
    state: &SnezhnayaTrainState,
    travel: &SnezhnayaTrainTravelNotify,
    pos: Vec3,
) -> Option<(u32, Vec3)> {
    let trains = &world.resource::<GameData>().0.gadget().snezhnaya_trains;
    let last = last_station(travel);

    // Each report uses up its place in the list, or two close stations take turns forever.
    let mut ahead = travel.station_id_list.iter().copied();
    for passed in &travel.passed_station_id_list {
        ahead.find(|id| id == passed);
    }

    ahead.filter(|id| Some(*id) != last).find_map(|id| {
        let stop = stop_on(trains, scene_id, trains.stations.get(id)?, state)?;

        (stop.distance(pos) <= AT_STATION_M).then_some((id, stop))
    })
}

/// The end of the station's curve the train takes on its way.
fn stop_on(
    trains: &SnezhnayaTrainTables,
    scene_id: SceneId,
    station: &SnezhnayaTrainStationRow,
    state: &SnezhnayaTrainState,
) -> Option<Vec3> {
    let mut lines = state.route_line_list.iter();
    let curve = lines.find_map(|line| {
        let mut curves = line.route_id_list.iter();

        curves.find(|id| station.arrival_curves.contains(id))
    })?;

    trains.path_in(scene_id, *curve)?.last().copied()
}

/// Where the map finds the train the caller last heard of.
fn last_station(travel: &SnezhnayaTrainTravelNotify) -> Option<u32> {
    match travel.state {
        SnezhnayaTrainTravelState::STOPPED => Some(travel.target_station_id),
        _ => travel.passed_station_id_list.last().copied(),
    }
}

/// A notify with only the train's place.
fn placed(world: &World, train: Entity) -> Option<SnezhnayaTrainTravelNotify> {
    let state = &world.get::<SnezhnayaTrain>(train)?.state;
    let at = world.get::<Transform>(train)?;
    let place = running_place(world, train, state);
    let (curve_id, curve_point_index) = place.map_or((state.route_id, state.point_index), |at| {
        (at.route_id, at.point_index)
    });

    Some(SnezhnayaTrainTravelNotify {
        curve_id,
        curve_point_index,
        pos: Some(to_vector(at.pos)),
        ..SnezhnayaTrainTravelNotify::default()
    })
}

fn tell(world: &mut World, train: Entity, notify: SnezhnayaTrainTravelNotify) {
    let caller = world
        .get::<SnezhnayaTrain>(train)
        .and_then(|held| held.caller);
    let Some(caller) = caller else {
        return;
    };

    world.entity_mut(train).insert(TrainTravel(notify.clone()));
    send_travel(world, caller, notify);
}

fn send_travel(world: &mut World, caller: Uid, notify: SnezhnayaTrainTravelNotify) {
    send(world, Recipient::Player(caller), notify);
}

/// The curve that leads onto the one the call names.
fn curve_before(called: &SnezhnayaTrainState) -> Option<u32> {
    called.route_line_list.iter().find_map(|line| {
        let curves = &line.route_id_list;
        let at = curves.iter().position(|curve| *curve == called.route_id)?;

        curves.get(at.checked_sub(1)?).copied()
    })
}

fn last_curve(called: &SnezhnayaTrainState) -> u32 {
    let last = called.route_line_list.last();

    last.and_then(|line| line.route_id_list.last())
        .copied()
        .unwrap_or(called.route_id)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_proto::game::Retcode;
    use open_shen_resources::Area;
    use open_shen_world_ability::PlayerTrainCalled;

    use super::*;
    use crate::snezhnaya_train::ride::shown_state;
    use crate::snezhnaya_train::travel::on_set_destination;
    use crate::testing::{
        BIG_WORLD, FAR_STATION, GUEST, Harness, MID_STATION, NEAR_STATION, OWNER, SIDING,
        SIDING_ARRIVAL, SIDING_STATION, TRAIN_PATH, TRAIN_PATH_FAR, TRAIN_PATH_NEAR, TRAIN_PATH_ON,
        test_pack,
    };

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const MID_STOP: Vec3 = Vec3::new(170.0, 0.0, 170.0);
    const SIDING_END: Vec3 = Vec3::new(160.0, 0.0, 145.0);
    const FAR_STOP: Vec3 = Vec3::new(290.0, 0.0, 170.0);

    fn line(route_ids: &[u32]) -> SnezhnayaTrainRouteLine {
        SnezhnayaTrainRouteLine {
            route_id_list: route_ids.to_vec(),
            ..SnezhnayaTrainRouteLine::default()
        }
    }

    /// The owner's train, called to the station `curve` ends at.
    fn called_on(curve: u32) -> (Harness, Entity) {
        called_to(curve, 0.0, &[curve])
    }

    /// The owner's train, called `progress` along the first stretch of `curve`.
    fn called_to(curve: u32, progress: f32, curves: &[u32]) -> (Harness, Entity) {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let state = SnezhnayaTrainState {
            route_id: curve,
            route_progress: progress,
            speed: 4.0,
            route_line_list: vec![line(curves)],
            ..SnezhnayaTrainState::default()
        };
        let called = PlayerTrainCalled { uid: OWNER, state: Some(state) };
        emit(&mut harness.world, called);
        harness.settle();
        let train = callers_train(&mut harness.world, scene, OWNER).expect("the called train");

        (harness, train)
    }

    fn ride_to_the_far_station(harness: &mut Harness, stations: &[u32]) {
        let ctx = HandlerCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            client_seq: open_shen_types::ClientSeq(1),
            sent_ms: None,
        };
        let req = SnezhnayaTrainSetDestinationReq {
            route_line_list: vec![
                line(&[TRAIN_PATH, TRAIN_PATH_ON, TRAIN_PATH_FAR]),
                line(&[TRAIN_PATH_NEAR]),
            ],
            station_id_list: stations.to_vec(),
            target_station_id: FAR_STATION,
            source_id: 3,
            ..SnezhnayaTrainSetDestinationReq::default()
        };
        let rsp = on_set_destination(&mut harness.world, &ctx, req);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        harness.settle();
    }

    fn drive(harness: &mut Harness, train: Entity, pos: Vec3) {
        harness.world.get_mut::<Transform>(train).unwrap().pos = pos;
        harness.tick();
    }

    /// The one travel notify since the last look: its state, target and passed stations.
    fn told(harness: &mut Harness) -> (SnezhnayaTrainTravelState, u32, Vec<u32>) {
        let sent = harness.sent::<SnezhnayaTrainTravelNotify>();
        let [(to, notify)] = sent.as_slice() else {
            panic!("one travel notify: {sent:?}");
        };
        assert_eq!(*to, Recipient::Player(OWNER));

        (
            notify.state,
            notify.target_station_id,
            notify.passed_station_id_list.clone(),
        )
    }

    #[test]
    fn a_call_tells_the_map_the_station_its_last_curve_ends_at() {
        let (mut harness, _) = called_on(TRAIN_PATH);

        let stopped = (SnezhnayaTrainTravelState::STOPPED, MID_STATION, vec![]);
        assert_eq!(told(&mut harness), stopped);
    }

    #[test]
    fn a_call_to_a_station_with_a_siding_parks_the_train_there() {
        let (mut harness, train) = called_on(SIDING_ARRIVAL);

        let state = harness.world.get::<SnezhnayaTrain>(train).unwrap();
        let state = state.state.clone();
        assert_eq!((state.route_id, state.point_index), (SIDING, 1));
        assert_eq!(state.route_progress, 1.0);
        assert!(state.is_started && state.route_line_list.is_empty());
        let at = harness.world.get::<Transform>(train).unwrap().pos;
        assert_eq!(at, SIDING_END);
        assert_eq!(told(&mut harness).1, SIDING_STATION);
        assert_eq!(shown_state(&harness.world, train), Some(state));
    }

    #[test]
    fn a_call_just_past_a_station_brings_the_train_to_its_stop() {
        let (mut harness, train) = called_to(TRAIN_PATH_ON, 0.5, &[TRAIN_PATH, TRAIN_PATH_ON]);

        let state = harness.world.get::<SnezhnayaTrain>(train).unwrap();
        let state = state.state.clone();
        assert_eq!((state.route_id, state.point_index), (TRAIN_PATH, 1));
        assert_eq!((state.route_progress, state.is_started), (1.0, true));
        assert_eq!(state.route_line_list, [line(&[TRAIN_PATH])]);
        let at = harness.world.get::<Transform>(train).unwrap().pos;
        assert_eq!(at, MID_STOP);
        let stopped = (SnezhnayaTrainTravelState::STOPPED, MID_STATION, vec![]);
        assert_eq!(told(&mut harness), stopped);
    }

    #[test]
    fn a_call_far_past_a_station_keeps_its_place() {
        let (harness, train) = called_to(TRAIN_PATH_FAR, 0.5, &[TRAIN_PATH, TRAIN_PATH_FAR]);

        let state = &harness.world.get::<SnezhnayaTrain>(train).unwrap().state;
        assert_eq!(state.route_id, TRAIN_PATH_FAR);
        let at = harness.world.get::<Transform>(train).unwrap().pos;
        assert_eq!(at, Vec3::new(240.0, 0.0, 170.0));
    }

    #[test]
    fn the_map_hears_the_called_curve_where_two_of_them_meet() {
        let (mut harness, _) = called_to(TRAIN_PATH_FAR, 0.0, &[TRAIN_PATH_ON, TRAIN_PATH_FAR]);

        let sent = harness.sent::<SnezhnayaTrainTravelNotify>();
        assert_eq!(sent[0].1.curve_id, TRAIN_PATH_FAR);
    }

    /// Skipped unless `OPEN_SHEN_TEST_PACK` names a pack.
    #[test]
    fn a_call_on_a_leg_out_of_any_station_of_the_pack_stands_at_its_stop() {
        let Some(data) = test_pack(&[Area::Gadget]) else {
            return;
        };

        let trains = &data.gadget().snezhnaya_trains;
        let mut stopped = BTreeSet::new();
        for station in trains.stations.iter() {
            let Some(&arrival) = station.arrival_curves.first() else {
                continue;
            };

            let stop = *trains.path_in(BIG_WORLD, arrival).unwrap().last().unwrap();
            for leg in trains.curves.iter() {
                let departure = leg.route_ids[0];
                let start = trains.path_in(BIG_WORLD, departure).unwrap()[0];
                if start.distance(stop) > AT_STATION_M {
                    continue;
                }

                let called = SnezhnayaTrainState {
                    route_id: departure,
                    route_line_list: vec![line(&[arrival, departure])],
                    ..SnezhnayaTrainState::default()
                };
                let resting = at_stop(trains, BIG_WORLD, &called).expect("a call at a station");
                let points = trains.path_in(BIG_WORLD, resting.route_id).unwrap();
                let place = place_on(points, resting.point_index, resting.route_progress);
                assert_eq!(place, Some(stop), "station {}", station.id);
                stopped.insert(station.id);
            }
        }

        eprintln!("a call past the platform stops at stations {stopped:?}");
        assert!(!stopped.is_empty());
    }

    #[test]
    fn a_ride_reports_each_station_and_stops_at_the_target() {
        let (mut harness, train) = called_on(TRAIN_PATH);
        told(&mut harness);

        ride_to_the_far_station(&mut harness, &[FAR_STATION]);
        let sent = harness.sent::<SnezhnayaTrainTravelNotify>();
        let [(_, notify)] = sent.as_slice() else {
            panic!("one notify at the start: {sent:?}");
        };
        assert_eq!(notify.state, SnezhnayaTrainTravelState::RUNNING);
        assert_eq!(notify.station_id_list, [MID_STATION, FAR_STATION]);
        assert_eq!(notify.passed_station_id_list, [MID_STATION]);
        assert_eq!(
            (notify.target_station_id, notify.source_id),
            (FAR_STATION, 3)
        );

        drive(&mut harness, train, MID_STOP);
        assert!(harness.sent::<SnezhnayaTrainTravelNotify>().is_empty());

        drive(&mut harness, train, FAR_STOP - Vec3::new(25.0, 0.0, 0.0));
        let sent = harness.sent::<SnezhnayaTrainTravelNotify>();
        let [(_, arrived)] = sent.as_slice() else {
            panic!("one notify at the end: {sent:?}");
        };
        assert_eq!(arrived.state, SnezhnayaTrainTravelState::STOPPED);
        assert_eq!(arrived.target_station_id, FAR_STATION);
        assert_eq!(arrived.passed_station_id_list, [MID_STATION, FAR_STATION]);
        assert_eq!(arrived.pos, Some(to_vector(FAR_STOP)));

        harness.tick();
        assert!(harness.sent::<SnezhnayaTrainTravelNotify>().is_empty());
    }

    #[test]
    fn a_ride_past_a_station_counts_it_as_passed() {
        let (mut harness, _) = called_on(TRAIN_PATH_ON);
        harness.sent::<SnezhnayaTrainTravelNotify>();

        ride_to_the_far_station(&mut harness, &[SIDING_STATION, MID_STATION, FAR_STATION]);

        let sent = harness.sent::<SnezhnayaTrainTravelNotify>();
        let passed: Vec<&[u32]> = sent
            .iter()
            .map(|(_, notify)| notify.passed_station_id_list.as_slice())
            .collect();
        let at_the_middle: &[u32] = &[MID_STATION];
        assert_eq!(passed, [&[], at_the_middle]);
        assert_eq!(sent[1].1.state, SnezhnayaTrainTravelState::RUNNING);
    }

    #[test]
    fn a_station_listed_twice_in_a_row_is_reported_once() {
        let (mut harness, train) = called_on(TRAIN_PATH_ON);
        harness.sent::<SnezhnayaTrainTravelNotify>();

        ride_to_the_far_station(&mut harness, &[MID_STATION, MID_STATION, FAR_STATION]);
        drive(&mut harness, train, MID_STOP);
        harness.tick();

        let sent = harness.sent::<SnezhnayaTrainTravelNotify>();
        let passed: Vec<&[u32]> = sent
            .iter()
            .map(|(_, notify)| notify.passed_station_id_list.as_slice())
            .collect();
        let at_the_middle: &[u32] = &[MID_STATION];
        assert_eq!(passed, [&[], at_the_middle]);
    }

    #[test]
    fn stations_close_together_are_reported_once_per_place_in_the_list() {
        let (mut harness, train) = called_on(TRAIN_PATH_ON);
        harness.sent::<SnezhnayaTrainTravelNotify>();
        let listed = [MID_STATION, NEAR_STATION, MID_STATION, FAR_STATION];

        ride_to_the_far_station(&mut harness, &listed);
        drive(&mut harness, train, MID_STOP);
        for _ in &listed {
            harness.tick();
        }

        let sent = harness.sent::<SnezhnayaTrainTravelNotify>();
        let passed: Vec<&[u32]> = sent
            .iter()
            .map(|(_, notify)| notify.passed_station_id_list.as_slice())
            .collect();
        assert_eq!(passed, [&[], &listed[..1], &listed[..2], &listed[..3]]);

        drive(&mut harness, train, FAR_STOP);
        let arrived = (
            SnezhnayaTrainTravelState::STOPPED,
            FAR_STATION,
            listed.to_vec(),
        );
        assert_eq!(told(&mut harness), arrived);
    }

    #[test]
    fn the_caller_hears_of_the_train_again_after_the_scene_loaded() {
        let (mut harness, _) = called_on(TRAIN_PATH);
        let before = told(&mut harness);
        let loaded = |uid| SceneInitFinished { uid, scene_id: BIG_WORLD };

        emit(&mut harness.world, loaded(OWNER));
        harness.settle();
        assert_eq!(told(&mut harness), before);

        let scene = harness.big_world();
        harness.add_guest();
        harness.enter(GUEST, scene, AT);
        harness.sent::<SnezhnayaTrainTravelNotify>();
        emit(&mut harness.world, loaded(GUEST));
        harness.settle();
        assert!(harness.sent::<SnezhnayaTrainTravelNotify>().is_empty());
    }
}
