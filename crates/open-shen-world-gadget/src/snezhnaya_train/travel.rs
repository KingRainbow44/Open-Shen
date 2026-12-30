//! The train map's "Travel to Target Station": the caller's own train rides to a station.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    Retcode, SnezhnayaTrainRouteLine, SnezhnayaTrainSetDestinationReq,
    SnezhnayaTrainSetDestinationRsp, SnezhnayaTrainState,
};
use open_shen_world_ability::set_server_global_value;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::Transform;
use tracing::debug;

use super::ride::{nearest_place, state_at};
use super::{BRAKE, RELEASED, SnezhnayaTrain, callers_train, notify_state, scene_time_ms, station};

/// Straight stretches cut a bend by 25 m at most, so a running train may be this far off.
const MAX_OFF_LINE_M: f32 = 30.0;
/// All 31 legs together have 80, so no path of the train map comes near this.
const MAX_CURVES: usize = 500;

/// Why a train stays where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TravelRefused {
    OutOfScene,
    NoTrain,
    NoLine,
    TooLong,
    UnknownCurve,
    NotOnFirstLine,
}

pub(crate) fn on_set_destination(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SnezhnayaTrainSetDestinationReq,
) -> SnezhnayaTrainSetDestinationRsp {
    let retcode = match travel(world, ctx, &req) {
        Ok(()) => Retcode::SUCC,
        Err(refused) => {
            debug!("{}: train travel refused: {refused:?}", ctx.uid);
            Retcode::FAIL
        }
    };

    SnezhnayaTrainSetDestinationRsp {
        retcode: retcode.0,
        route_line_list: req.route_line_list,
        station_id_list: req.station_id_list,
        target_station_id: req.target_station_id,
        source_id: req.source_id,
        ..SnezhnayaTrainSetDestinationRsp::default()
    }
}

fn travel(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &SnezhnayaTrainSetDestinationReq,
) -> Result<(), TravelRefused> {
    if req.station_id_list.len() > MAX_CURVES {
        return Err(TravelRefused::TooLong);
    }

    let presence = world.get::<ScenePresence>(ctx.player).copied();
    let presence = presence.ok_or(TravelRefused::OutOfScene)?;
    let train = callers_train(world, presence.scene, ctx.uid).ok_or(TravelRefused::NoTrain)?;
    let state = travel_state(world, train, presence, &req.route_line_list)?;

    if let Some(mut held) = world.get_mut::<SnezhnayaTrain>(train) {
        held.state = state;
    }
    set_server_global_value(world, train, BRAKE, RELEASED);
    notify_state(world, train);
    station::set_off(world, train, req);

    Ok(())
}

/// The train's state under way on `lines`, from the place it is at on the first one.
fn travel_state(
    world: &World,
    train: Entity,
    presence: ScenePresence,
    lines: &[SnezhnayaTrainRouteLine],
) -> Result<SnezhnayaTrainState, TravelRefused> {
    let first = lines.first().ok_or(TravelRefused::NoLine)?;
    let curves = lines.iter().map(|line| line.route_id_list.len());
    if lines.len() > MAX_CURVES || curves.sum::<usize>() > MAX_CURVES {
        return Err(TravelRefused::TooLong);
    }

    let trains = &world.resource::<GameData>().0.gadget().snezhnaya_trains;
    let known = |route_id: &u32| trains.path_in(presence.scene_id, *route_id).is_some();
    if !lines
        .iter()
        .all(|line| line.route_id_list.iter().all(known))
    {
        return Err(TravelRefused::UnknownCurve);
    }

    let held = world.get::<SnezhnayaTrain>(train);
    let held = held.ok_or(TravelRefused::NoTrain)?;
    let place = world
        .get::<Transform>(train)
        .and_then(|at| nearest_place(trains, presence.scene_id, &first.route_id_list, at.pos))
        .filter(|place| place.distance <= MAX_OFF_LINE_M)
        .ok_or(TravelRefused::NotOnFirstLine)?;

    let state = SnezhnayaTrainState {
        is_started: true,
        route_line_list: lines.to_vec(),
        ..held.state.clone()
    };

    Ok(state_at(state, place, scene_time_ms(world, presence.scene)))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::SnezhnayaTrainStateNotify;
    use open_shen_types::{Uid, Vec3};
    use open_shen_world_ability::{PlayerTrainCalled, ServerGlobalValues, key_hash};

    use super::super::{PARKED, place_player_train};
    use super::*;
    use crate::testing::{GUEST, Harness, OWNER, TRAIN_PATH, TRAIN_PATH_ON};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn line(route_ids: &[u32]) -> SnezhnayaTrainRouteLine {
        SnezhnayaTrainRouteLine {
            route_id_list: route_ids.to_vec(),
            ..SnezhnayaTrainRouteLine::default()
        }
    }

    /// The owner's train called halfway up `TRAIN_PATH`'s first stretch.
    fn called() -> (Harness, Entity) {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let state = SnezhnayaTrainState {
            route_id: TRAIN_PATH,
            route_progress: 0.5,
            speed: 12.0,
            route_line_list: vec![line(&[TRAIN_PATH])],
            ..SnezhnayaTrainState::default()
        };
        emit(
            &mut harness.world,
            PlayerTrainCalled { uid: OWNER, state: Some(state) },
        );
        harness.settle();
        harness.sent::<SnezhnayaTrainStateNotify>();
        let train = callers_train(&mut harness.world, scene, OWNER).expect("the called train");

        (harness, train)
    }

    fn set_destination(
        harness: &mut Harness,
        uid: Uid,
        lines: Vec<SnezhnayaTrainRouteLine>,
    ) -> SnezhnayaTrainSetDestinationRsp {
        let ctx = HandlerCtx {
            uid,
            player: harness.player(uid),
            client_seq: open_shen_types::ClientSeq(1),
            sent_ms: None,
        };
        let req = SnezhnayaTrainSetDestinationReq {
            route_line_list: lines,
            station_id_list: vec![6],
            target_station_id: 6,
            source_id: 3,
            ..SnezhnayaTrainSetDestinationReq::default()
        };
        let rsp = on_set_destination(&mut harness.world, &ctx, req);
        harness.settle();

        rsp
    }

    fn state(harness: &Harness, train: Entity) -> SnezhnayaTrainState {
        let held = harness.world.get::<SnezhnayaTrain>(train);

        held.unwrap().state.clone()
    }

    #[test]
    fn the_callers_train_leaves_from_where_it_stands_on_the_requested_lines() {
        let (mut harness, train) = called();
        let lines = vec![line(&[TRAIN_PATH, TRAIN_PATH_ON]), line(&[TRAIN_PATH])];

        let rsp = set_destination(&mut harness, OWNER, lines.clone());

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!((rsp.source_id, rsp.target_station_id), (3, 6));
        assert_eq!(rsp.station_id_list, [6]);
        assert_eq!(rsp.route_line_list, lines);
        let state = state(&harness, train);
        assert_eq!((state.is_started, state.speed), (true, 12.0));
        assert_eq!(state.route_line_list, lines);
        let place = (state.route_id, state.point_index, state.route_progress);
        assert_eq!(place, (TRAIN_PATH, 0, 0.5));
        let sent = harness.sent::<SnezhnayaTrainStateNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.train_state, Some(state));
    }

    #[test]
    fn a_parked_train_is_released_as_it_leaves() {
        let (mut harness, train) = called();
        let line_in = vec![TRAIN_PATH];
        let scene = harness.big_world();
        place_player_train(&mut harness.world, scene, OWNER, TRAIN_PATH, line_in).unwrap();
        let brake = |harness: &Harness| {
            let values = harness.world.get::<ServerGlobalValues>(train).unwrap();
            values.get(key_hash(BRAKE))
        };
        let parked = brake(&harness);

        set_destination(&mut harness, OWNER, vec![line(&[TRAIN_PATH])]);

        assert_eq!((parked, brake(&harness)), (Some(PARKED), Some(RELEASED)));
    }

    #[test]
    fn a_train_under_way_turns_to_a_new_line_from_the_place_it_has_reached() {
        let (mut harness, train) = called();
        set_destination(&mut harness, OWNER, vec![line(&[TRAIN_PATH])]);
        let mut transform = harness.world.get_mut::<Transform>(train).unwrap();
        transform.pos = Vec3::new(180.0, 0.0, 172.0);

        let rsp = set_destination(&mut harness, OWNER, vec![line(&[TRAIN_PATH_ON])]);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let state = state(&harness, train);
        assert_eq!((state.route_id, state.route_progress), (TRAIN_PATH_ON, 0.5));
    }

    #[test]
    fn a_path_the_train_cannot_take_is_refused_and_leaves_it_standing() {
        let (mut harness, train) = called();
        let before = state(&harness, train);
        let mut transform = harness.world.get_mut::<Transform>(train).unwrap();
        transform.pos = Vec3::new(150.0, 0.0, 100.0);

        let refused = [
            vec![],
            vec![line(&[])],
            vec![line(&[TRAIN_PATH, 99])],
            vec![line(&[TRAIN_PATH; MAX_CURVES + 1])],
            vec![line(&[TRAIN_PATH])],
        ];
        for lines in refused {
            let rsp = set_destination(&mut harness, OWNER, lines);
            assert_eq!(rsp.retcode, Retcode::FAIL.0);
        }

        assert_eq!(state(&harness, train), before);
        assert!(harness.sent::<SnezhnayaTrainStateNotify>().is_empty());
    }

    #[test]
    fn a_path_padded_with_empty_lines_is_refused() {
        let (mut harness, train) = called();
        let before = state(&harness, train);
        let mut padded = vec![line(&[]); MAX_CURVES];
        padded.insert(0, line(&[TRAIN_PATH]));

        let rsp = set_destination(&mut harness, OWNER, padded);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(state(&harness, train), before);
    }

    #[test]
    fn a_player_sends_only_their_own_train() {
        let (mut harness, train) = called();
        let before = state(&harness, train);
        let scene = harness.big_world();
        harness.add_guest();
        harness.enter(GUEST, scene, AT);

        let rsp = set_destination(&mut harness, GUEST, vec![line(&[TRAIN_PATH])]);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        assert_eq!(state(&harness, train), before);
    }
}
