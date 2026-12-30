//! The 7.2 Snezhnaya trains: their state in the appear, a player's call and its state notify.

pub(crate) mod curve;
pub mod figures;
pub(crate) mod ride;
pub(crate) mod station;
pub(crate) mod travel;

use open_shen_ecs::prelude::*;
use open_shen_lua::GadgetScript;
use open_shen_proto::game::{
    GadgetBornType, Retcode, SnezhnayaTrainCallReq, SnezhnayaTrainCallRsp, SnezhnayaTrainRouteLine,
    SnezhnayaTrainState, SnezhnayaTrainStateNotify,
};
use open_shen_resources::{SnezhnayaTrainTables, SnezhnayaTrainTrackRow};
use open_shen_types::{GadgetId, SceneId, Uid, Vec3};
use open_shen_world_ability::{PlayerTrainCalled, set_server_global_value};
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{Transform, despawn_entities};
use open_shen_world_scene::events::{LeftScene, SceneInitFinished};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::SceneRoot;
use open_shen_world_scene::team::current_avatar;
use tracing::debug;

use crate::error::GadgetError;
use crate::gadget::consts::GadgetState;
use crate::gadget::state::set_state;
use crate::gadget::{GadgetSpawn, Interactable, MISS, spawn_gadget};

/// The brake of a player's own train, which its ability reads. Only a released one drives off.
const BRAKE: &str = "SGV_SnezhnayaTrain_PlayerCallingStop";
const RELEASED: f32 = 0.0;
const PARKED: f32 = 2.0;

/// A train gadget's state, sent whole in its appear and in each `SnezhnayaTrainStateNotify`.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct SnezhnayaTrain {
    pub state: SnezhnayaTrainState,
    /// The player whose call brought it.
    ///
    /// None for a station train.
    pub caller: Option<Uid>,
}

/// The train a script asked for while its player was still loading into the scene.
#[derive(Component, Clone, Debug)]
struct AwaitedTrain {
    scene: Entity,
    curve: u32,
    line: Vec<u32>,
    gadget_state: u32,
}

/// `[game.world] station_train_state`, off: unknown if the client places a train by its state.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnezhnayaTrainRules {
    pub station_state: bool,
}

/// Why a call's state places no train.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CallRefused {
    OutOfScene,
    NoTrack,
    RouteOnNoLine,
    NotFinite,
    Negative,
}

/// `insert_kind`'s `CurveMoveGadget`: a quest's train and, with the switch on, a station's.
pub(crate) fn attach(
    world: &mut World,
    entity: Entity,
    scene: Entity,
    gadget_id: GadgetId,
    script: Option<&GadgetScript>,
) {
    if world.get::<SnezhnayaTrain>(entity).is_some() {
        return;
    }

    let Some(scene_id) = scene_id_of(world, scene) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let trains = &data.gadget().snezhnaya_trains;
    let track = trains.track_of(scene_id, gadget_id);
    let state = match track.filter(|_| !ride::has_ride(world, entity)) {
        Some(track) => tracked_state(world, scene, trains, track),
        None => script.and_then(|script| ride::ride_state(world, entity, scene, script)),
    };

    if let Some(state) = state {
        world
            .entity_mut(entity)
            .insert(SnezhnayaTrain { state, caller: None });
    }
}

fn tracked_state(
    world: &World,
    scene: Entity,
    trains: &SnezhnayaTrainTables,
    track: &SnezhnayaTrainTrackRow,
) -> Option<SnezhnayaTrainState> {
    if !world.resource::<SnezhnayaTrainRules>().station_state {
        return None;
    }

    let Some(lines) = trains.route_lines(track) else {
        debug!("train track {} names a curve the pack lacks", track.id);
        return None;
    };

    Some(station_state(track, lines, scene_time_ms(world, scene)))
}

/// A station train stopped at the start of its first line, at its track's speed.
fn station_state(
    track: &SnezhnayaTrainTrackRow,
    lines: Vec<Vec<u32>>,
    now_ms: u64,
) -> SnezhnayaTrainState {
    let route_id = lines.first().and_then(|line| line.first()).copied();
    let route_line_list = lines
        .into_iter()
        .map(|route_id_list| SnezhnayaTrainRouteLine {
            route_id_list,
            ..SnezhnayaTrainRouteLine::default()
        })
        .collect();

    SnezhnayaTrainState {
        start_time: now_ms,
        route_id: route_id.unwrap_or(0),
        speed: track.speed,
        route_line_list,
        ..SnezhnayaTrainState::default()
    }
}

/// A call `player` may make where they stand, and the state it gives the train.
fn checked_call(
    world: &World,
    player: Entity,
    requested: &SnezhnayaTrainState,
) -> Result<(ScenePresence, SnezhnayaTrainState), CallRefused> {
    let presence = world.get::<ScenePresence>(player).copied();
    let presence = presence.ok_or(CallRefused::OutOfScene)?;
    let line_cap = line_cap(world, presence.scene_id);
    if line_cap == 0 {
        return Err(CallRefused::NoTrack);
    }

    let state = called_state(requested, line_cap, scene_time_ms(world, presence.scene))?;

    Ok((presence, state))
}

/// One route line per curve of the scene's tracks.
///
/// 0 where no train runs, as in a domain.
fn line_cap(world: &World, scene_id: SceneId) -> usize {
    let data = &world.resource::<GameData>().0;
    data.gadget()
        .snezhnaya_trains
        .tracks
        .iter()
        .filter(|track| track.scene_id == scene_id)
        .map(|track| track.curve_ids.len())
        .sum()
}

/// The call's state from `now_ms`, under way, as the client only moves a started train.
fn called_state(
    requested: &SnezhnayaTrainState,
    line_cap: usize,
    now_ms: u64,
) -> Result<SnezhnayaTrainState, CallRefused> {
    if !requested.speed.is_finite() || !requested.route_progress.is_finite() {
        return Err(CallRefused::NotFinite);
    }

    if requested.speed < 0.0 || requested.route_progress < 0.0 {
        return Err(CallRefused::Negative);
    }

    let mut route_line_list = requested.route_line_list.clone();
    route_line_list.truncate(line_cap);
    // A station's call button names its curve and no line.
    if route_line_list.is_empty() {
        route_line_list.push(SnezhnayaTrainRouteLine {
            route_id_list: vec![requested.route_id],
            ..SnezhnayaTrainRouteLine::default()
        });
    }

    let on_a_line = route_line_list
        .iter()
        .any(|line| line.route_id_list.contains(&requested.route_id));
    if !on_a_line {
        return Err(CallRefused::RouteOnNoLine);
    }

    Ok(SnezhnayaTrainState {
        start_time: now_ms,
        route_progress: requested.route_progress.min(1.0),
        is_started: true,
        route_line_list,
        ..requested.clone()
    })
}

/// Where `progress`, clamped to 0..1, of the leg from `point_index` to the next lies.
fn place_on(points: &[Vec3], point_index: u32, progress: f32) -> Option<Vec3> {
    let index = usize::try_from(point_index).ok()?;
    let from = *points.get(index)?;
    let Some(&to) = points.get(index + 1) else {
        return Some(from);
    };

    Some(from + (to - from) * progress.clamp(0.0, 1.0))
}

/// 24039: the call menu's request, heard as world-ability's train call when it brings one.
pub(crate) fn on_call(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SnezhnayaTrainCallReq,
) -> SnezhnayaTrainCallRsp {
    let refusal = SnezhnayaTrainCallRsp {
        retcode: Retcode::FAIL.0,
        ..SnezhnayaTrainCallRsp::default()
    };
    let Some(state) = req.train_state else {
        debug!("{}: a train call with no state", ctx.uid);
        return refusal;
    };

    if let Err(refused) = checked_call(world, ctx.player, &state) {
        debug!("{}: train call refused: {refused:?}", ctx.uid);
        return refusal;
    }

    let called = PlayerTrainCalled { uid: ctx.uid, state: Some(state) };
    emit(world, called);

    SnezhnayaTrainCallRsp::default()
}

/// A call with a state brings the caller's train there: spawned once, then moved.
pub(crate) fn on_train_called(world: &mut World, event: &PlayerTrainCalled) {
    let Some(requested) = &event.state else {
        return;
    };

    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let (presence, called) = match checked_call(world, player, requested) {
        Ok(checked) => checked,
        Err(refused) => {
            debug!("{}: train call refused: {refused:?}", event.uid);
            return;
        }
    };

    let trains = &world.resource::<GameData>().0.gadget().snezhnaya_trains;
    let called = station::at_stop(trains, presence.scene_id, &called).unwrap_or(called);
    let parked = station::on_siding(trains, presence.scene_id, &called);
    let state = parked.unwrap_or_else(|| called.clone());

    let Some(pos) = call_place(world, player, presence.scene_id, &state) else {
        debug!("{}: no place to bring the train to", event.uid);
        return;
    };

    let train = match callers_train(world, presence.scene, event.uid) {
        Some(train) => {
            set_server_global_value(world, train, BRAKE, RELEASED);
            move_train(world, train, pos, state);
            Some(train)
        }
        None => spawn_train(world, presence.scene, pos, event.uid, state),
    };

    if let Some(train) = train {
        station::stand(world, train, &called);
    }
}

/// Stands a player's own train at the start of `curve`, with the curves of `line` ahead of it.
///
/// It parks there if `curve` is the last of them, else the client drives it off at once.
/// For a player still loading in, it waits until they have joined.
pub fn place_player_train(
    world: &mut World,
    scene: Entity,
    uid: Uid,
    curve: u32,
    line: Vec<u32>,
) -> Result<(), GadgetError> {
    let player = world.resource::<PlayerIndex>().get(uid);
    let player = player.ok_or(GadgetError::NoPlayerTrain(uid))?;
    let scene_id = scene_id_of(world, scene).ok_or(GadgetError::NoPlayerTrain(uid))?;

    let trains = &world.resource::<GameData>().0.gadget().snezhnaya_trains;
    let start = trains.path_in(scene_id, curve);
    let start = *start
        .and_then(<[Vec3]>::first)
        .ok_or(GadgetError::UnknownRoute(curve))?;

    let Some(presence) = world.get::<ScenePresence>(player) else {
        let gadget_state = GadgetState::DEFAULT;
        let awaited = AwaitedTrain { scene, curve, line, gadget_state };
        world.entity_mut(player).insert(awaited);
        return Ok(());
    };
    if presence.scene != scene {
        return Err(GadgetError::NoPlayerTrain(uid));
    }

    let behind = line.iter().take_while(|route| **route != curve);
    let came_in = on_line(curve, behind.copied().collect());
    let brake = if line.last() == Some(&curve) {
        PARKED
    } else {
        RELEASED
    };
    let state = SnezhnayaTrainState {
        start_time: scene_time_ms(world, scene),
        is_started: true,
        ..on_line(curve, line)
    };

    let train = match callers_train(world, scene, uid) {
        Some(train) => {
            move_train(world, train, start, state);
            Some(train)
        }
        None => spawn_train(world, scene, start, uid, state),
    };
    let train = train.ok_or(GadgetError::NoPlayerTrain(uid))?;
    set_server_global_value(world, train, BRAKE, brake);
    station::stand(world, train, &came_in);

    Ok(())
}

/// Sets the gadget state of a player's own train, which its quests hold and free it by.
pub fn set_player_train_state(
    world: &mut World,
    scene: Entity,
    uid: Uid,
    state: u32,
) -> Result<(), GadgetError> {
    let player = world.resource::<PlayerIndex>().get(uid);
    let awaited = player.and_then(|player| world.get_mut::<AwaitedTrain>(player));
    if let Some(mut awaited) = awaited {
        awaited.gadget_state = state;
        return Ok(());
    }

    let train = callers_train(world, scene, uid).ok_or(GadgetError::NoPlayerTrain(uid))?;

    set_state(world, train, state)
}

pub(crate) fn on_scene_init_finished(world: &mut World, event: &SceneInitFinished) {
    let uid = event.uid;
    let player = world.resource::<PlayerIndex>().get(uid);
    let awaited = player.and_then(|player| world.entity_mut(player).take::<AwaitedTrain>());
    let Some(AwaitedTrain { scene, curve, line, gadget_state }) = awaited else {
        return;
    };

    let placed = place_player_train(world, scene, uid, curve, line)
        .and_then(|()| set_player_train_state(world, scene, uid, gadget_state));
    if let Err(error) = placed {
        debug!("{uid}: awaited train not placed: {error}");
    }
}

/// A state at the start of `route_id`, on the one line.
fn on_line(route_id: u32, line: Vec<u32>) -> SnezhnayaTrainState {
    SnezhnayaTrainState {
        route_id,
        route_line_list: vec![SnezhnayaTrainRouteLine {
            route_id_list: line,
            ..SnezhnayaTrainRouteLine::default()
        }],
        ..SnezhnayaTrainState::default()
    }
}

/// The server position moves too, so whoever only now has it in sight gets it in its appear.
fn move_train(world: &mut World, train: Entity, pos: Vec3, state: SnezhnayaTrainState) {
    if let Some(mut held) = world.get_mut::<SnezhnayaTrain>(train) {
        held.state = state;
    }

    if let Some(mut transform) = world.get_mut::<Transform>(train) {
        transform.pos = pos;
    }

    notify_state(world, train);
}

/// The call's place on its curve, else the caller's avatar.
///
/// A scene route of the id is no curve.
fn call_place(
    world: &World,
    player: Entity,
    scene_id: SceneId,
    state: &SnezhnayaTrainState,
) -> Option<Vec3> {
    let data = &world.resource::<GameData>().0;
    let place = data
        .gadget()
        .snezhnaya_trains
        .path_in(scene_id, state.route_id)
        .and_then(|points| place_on(points, state.point_index, state.route_progress));
    if place.is_some() {
        return place;
    }

    let avatar = current_avatar(world, player)?;

    world.get::<Transform>(avatar).map(|at| at.pos)
}

fn callers_train(world: &mut World, scene: Entity, caller: Uid) -> Option<Entity> {
    let mut trains = world.query::<(Entity, &SnezhnayaTrain, &InScene)>();
    trains
        .iter(world)
        .find(|(_, train, at)| train.caller == Some(caller) && at.scene == scene)
        .map(|(train, ..)| train)
}

fn notify_state(world: &mut World, train: Entity) {
    let (Some(at), Some(held)) = (
        world.get::<InScene>(train).copied(),
        world.get::<SnezhnayaTrain>(train).cloned(),
    ) else {
        return;
    };

    let viewers = viewers_of(world, train);
    if viewers.is_empty() {
        return;
    }

    let notify = SnezhnayaTrainStateNotify {
        train_state: Some(held.state),
        entity_id: at.id.raw(),
        ..SnezhnayaTrainStateNotify::default()
    };

    send(world, Recipient::Players(viewers), notify);
}

/// The overall row's train, standing at `pos`.
fn spawn_train(
    world: &mut World,
    scene: Entity,
    pos: Vec3,
    caller: Uid,
    state: SnezhnayaTrainState,
) -> Option<Entity> {
    let data = &world.resource::<GameData>().0;
    let Some(gadget_id) = data.gadget().snezhnaya_trains.player_train() else {
        debug!("{caller}: the pack has no player train");
        return None;
    };

    let train = SnezhnayaTrain { state, caller: Some(caller) };
    let entity = world.spawn(train).id();
    figures::furnish(world, entity, caller);

    let spawn = GadgetSpawn {
        entity: Some(entity),
        scene,
        gadget_id,
        pos,
        rot: Vec3::ZERO,
        born: GadgetBornType::NONE,
        state: GadgetState::DEFAULT,
        interact: Interactable::Enabled,
        owner: None,
        script: None,
        level: 1,
    };

    if let Err(error) = spawn_gadget(world, spawn) {
        debug!(
            "{caller}: player train {} not spawned: {error}",
            gadget_id.0
        );
        world.despawn(entity);
        return None;
    }

    Some(entity)
}

/// A caller's train leaves its scene with them: a scene change, a logout or a co-op exit.
pub(crate) fn on_left_scene(world: &mut World, left: &LeftScene) {
    let mut trains = world.query::<(Entity, &SnezhnayaTrain, &InScene)>();
    let left_behind: Vec<Entity> = trains
        .iter(world)
        .filter(|(_, train, _)| train.caller == Some(left.uid))
        .filter(|(_, _, at)| scene_id_of(world, at.scene) == Some(left.scene_id))
        .map(|(train, ..)| train)
        .collect();
    despawn_entities(world, &left_behind, MISS);
}

fn scene_id_of(world: &World, scene: Entity) -> Option<SceneId> {
    world.get::<SceneRoot>(scene).map(|root| root.id)
}

/// The 7.2 train apply counts `start_time` on the scene time `SceneTimeNotify` syncs.
fn scene_time_ms(world: &World, scene: Entity) -> u64 {
    world
        .get::<PausableClock>(scene)
        .map_or(0, PausableClock::now_ms)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        SceneEntityAppearNotify, SceneEntityDisappearNotify, SceneEntityInfo,
        SnezhnayaTrainTravelNotify, SnezhnayaTrainTravelState, scene_entity_info,
    };

    use std::collections::BTreeSet;

    use open_shen_world_ability::{ServerGlobalValues, key_hash};

    use super::figures::{TrainFigures, show_figure};
    use super::*;
    use crate::gadget::scene_gadget_info;
    use crate::testing::{
        ALONG_X, BIG_WORLD, GUEST, Harness, MID_STATION, OWNER, PLAYER_TRAIN, STATION_TRAIN,
        STATION_TRAIN_CURVE_ROUTES, TRAIN_PATH, TRAIN_PATH_FAR, TRAIN_PATH_ON,
    };

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    /// Past the train's remote vision range from `AT`.
    const FAR: Vec3 = Vec3::new(1900.0, 0.0, 1900.0);
    const NOW_MS: u64 = 1_700_000_000_000;
    /// The test track's two curves.
    const LINE_CAP: usize = 2;

    fn line(route_ids: &[u32]) -> SnezhnayaTrainRouteLine {
        SnezhnayaTrainRouteLine {
            route_id_list: route_ids.to_vec(),
            ..SnezhnayaTrainRouteLine::default()
        }
    }

    /// A call's state as assumed: a route, its point and progress, a speed and one line.
    fn requested(route_id: u32, point_index: u32, route_progress: f32) -> SnezhnayaTrainState {
        SnezhnayaTrainState {
            route_id,
            point_index,
            route_progress,
            speed: 12.0,
            route_line_list: vec![line(&[route_id, 99])],
            ..SnezhnayaTrainState::default()
        }
    }

    fn trains(harness: &mut Harness) -> Vec<(Entity, SnezhnayaTrain)> {
        let mut query = harness.world.query::<(Entity, &SnezhnayaTrain)>();
        query
            .iter(&harness.world)
            .map(|(entity, train)| (entity, train.clone()))
            .collect()
    }

    fn appeared_state(harness: &mut Harness, train: Entity) -> Option<SnezhnayaTrainState> {
        let id = harness.entity_id(train).raw();
        let appeared = harness.sent::<SceneEntityAppearNotify>();
        let info = appeared
            .iter()
            .flat_map(|(_, notify)| &notify.entity_list)
            .find(|info| info.entity_id == id)?;
        match &info.entity {
            Some(scene_entity_info::Entity::Gadget(gadget)) => gadget.snezhnaya_train_state.clone(),
            _ => None,
        }
    }

    fn call(harness: &mut Harness, uid: Uid, state: Option<SnezhnayaTrainState>) {
        emit(&mut harness.world, PlayerTrainCalled { uid, state });
        harness.settle();
    }

    /// The call menu's request from the owner, and what it is answered.
    fn request(harness: &mut Harness, train_state: Option<SnezhnayaTrainState>) -> Retcode {
        let ctx = HandlerCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            client_seq: open_shen_types::ClientSeq(1),
            sent_ms: None,
        };
        let req = SnezhnayaTrainCallReq { train_state, ..SnezhnayaTrainCallReq::default() };
        let rsp = on_call(&mut harness.world, &ctx, req);
        harness.settle();

        Retcode(rsp.retcode)
    }

    fn place(harness: &mut Harness, curve: u32, line: Vec<u32>) -> Result<(), GadgetError> {
        let scene = harness.big_world();

        place_player_train(&mut harness.world, scene, OWNER, curve, line)
    }

    fn hold(harness: &mut Harness, state: u32) -> Result<(), GadgetError> {
        let scene = harness.big_world();

        set_player_train_state(&mut harness.world, scene, OWNER, state)
    }

    fn entered() -> Harness {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        harness.sent::<SceneEntityAppearNotify>();

        harness
    }

    #[test]
    fn a_called_train_drives_in_from_the_requested_point_from_now() {
        let called = called_state(&requested(ALONG_X, 0, 0.25), LINE_CAP, NOW_MS).unwrap();
        let expected = SnezhnayaTrainState {
            start_time: NOW_MS,
            is_started: true,
            ..requested(ALONG_X, 0, 0.25)
        };
        assert_eq!(called, expected);
    }

    #[test]
    fn a_call_past_the_end_of_its_leg_stands_at_the_end() {
        let past = called_state(&requested(ALONG_X, 0, 1.5), LINE_CAP, NOW_MS).unwrap();
        assert_eq!(past.route_progress, 1.0);
    }

    #[test]
    fn a_call_with_a_negative_speed_or_progress_is_refused() {
        let mut reversing = requested(ALONG_X, 0, 0.0);
        reversing.speed = -12.0;
        let before = requested(ALONG_X, 0, -0.5);

        let refused = [
            called_state(&reversing, LINE_CAP, NOW_MS),
            called_state(&before, LINE_CAP, NOW_MS),
        ];

        let negative = Err(CallRefused::Negative);
        assert_eq!(refused, [negative.clone(), negative]);
    }

    #[test]
    fn a_call_keeps_no_more_route_lines_than_the_cap() {
        let mut long = requested(ALONG_X, 0, 0.0);
        long.route_line_list.extend([line(&[1]), line(&[2])]);
        let mut beyond = requested(ALONG_X, 0, 0.0);
        beyond.route_line_list = vec![line(&[1]), line(&[2]), line(&[ALONG_X])];

        let kept = called_state(&long, LINE_CAP, NOW_MS).unwrap();

        assert_eq!(
            kept.route_line_list.as_slice(),
            &long.route_line_list[..LINE_CAP]
        );
        assert_eq!(
            called_state(&beyond, LINE_CAP, NOW_MS),
            Err(CallRefused::RouteOnNoLine)
        );
    }

    #[test]
    fn a_call_off_its_lines_is_refused_and_one_without_lines_keeps_to_its_curve() {
        let mut stray = requested(ALONG_X, 0, 0.0);
        stray.route_id = 5;
        let mut lineless = requested(ALONG_X, 0, 0.0);
        lineless.route_line_list.clear();

        assert_eq!(
            called_state(&stray, LINE_CAP, NOW_MS),
            Err(CallRefused::RouteOnNoLine)
        );
        let called = called_state(&lineless, LINE_CAP, NOW_MS).unwrap();
        assert_eq!(called.route_line_list.len(), 1, "the button's own curve");
        assert_eq!(called.route_line_list[0].route_id_list, [ALONG_X]);
    }

    #[test]
    fn a_call_with_a_speed_or_progress_that_is_not_finite_is_refused() {
        let mut fast = requested(ALONG_X, 0, 0.0);
        fast.speed = f32::INFINITY;
        let lost = requested(ALONG_X, 0, f32::NAN);

        assert_eq!(
            called_state(&fast, LINE_CAP, NOW_MS),
            Err(CallRefused::NotFinite)
        );
        assert_eq!(
            called_state(&lost, LINE_CAP, NOW_MS),
            Err(CallRefused::NotFinite)
        );
    }

    #[test]
    fn a_station_train_stands_at_the_first_route_of_its_first_line_at_the_track_speed() {
        let track = SnezhnayaTrainTrackRow {
            id: 1,
            gadget_id: STATION_TRAIN,
            scene_id: SceneId(3),
            speed: 16.0,
            curve_ids: vec![1, 2],
        };
        let state = station_state(&track, vec![vec![21, 22], vec![31]], NOW_MS);
        let expected = SnezhnayaTrainState {
            start_time: NOW_MS,
            route_id: 21,
            speed: 16.0,
            route_line_list: vec![line(&[21, 22]), line(&[31])],
            ..SnezhnayaTrainState::default()
        };
        assert_eq!(state, expected);
    }

    #[test]
    fn a_place_lies_between_its_point_and_the_next_by_the_clamped_progress() {
        let points = [150.0, 170.0, 200.0].map(|x| Vec3::new(x, 0.0, 150.0));

        assert_eq!(
            place_on(&points, 0, 0.25),
            Some(Vec3::new(155.0, 0.0, 150.0))
        );
        assert_eq!(
            place_on(&points, 1, 0.5),
            Some(Vec3::new(185.0, 0.0, 150.0))
        );
        assert_eq!(
            place_on(&points, 0, 1.5),
            Some(Vec3::new(170.0, 0.0, 150.0))
        );
        assert_eq!(
            place_on(&points, 1, -0.5),
            Some(Vec3::new(170.0, 0.0, 150.0))
        );
        assert_eq!(
            place_on(&points, 2, 0.5),
            Some(Vec3::new(200.0, 0.0, 150.0))
        );
        assert_eq!(place_on(&points, 3, 0.0), None);
    }

    #[test]
    fn a_call_on_a_curve_of_the_pack_brings_the_train_onto_the_curve() {
        let mut harness = entered();

        call(&mut harness, OWNER, Some(requested(TRAIN_PATH, 1, 0.5)));

        let trains = trains(&mut harness);
        let [(train, _)] = trains.as_slice() else {
            panic!("one train for the one call");
        };

        let at = harness.world.get::<Transform>(*train).unwrap().pos;
        assert_eq!(at, Vec3::new(160.0, 0.0, 170.0));
    }

    #[test]
    fn a_call_brings_the_player_train_onto_its_curve_with_its_state_in_the_appear() {
        let mut harness = entered();

        call(&mut harness, OWNER, Some(requested(TRAIN_PATH, 0, 0.5)));

        let trains = trains(&mut harness);
        let [(train, held)] = trains.as_slice() else {
            panic!("one train for the one call");
        };

        let (train, held) = (*train, held.clone());
        let gadget = harness.world.get::<crate::Gadget>(train).unwrap();
        assert_eq!(gadget.gadget_id, PLAYER_TRAIN);
        let at = harness.world.get::<Transform>(train).unwrap().pos;
        assert_eq!(at, Vec3::new(150.0, 0.0, 160.0));
        assert_eq!(held.caller, Some(OWNER));
        assert!(held.state.is_started);
        assert_eq!(appeared_state(&mut harness, train), Some(held.state));
    }

    #[test]
    fn a_placed_train_stands_at_the_start_of_its_curve_with_the_line_ahead() {
        let mut harness = entered();
        let line = vec![TRAIN_PATH, TRAIN_PATH_ON, TRAIN_PATH_FAR];

        place(&mut harness, TRAIN_PATH_ON, line.clone()).unwrap();
        harness.settle();

        let (train, held) = trains(&mut harness)[0].clone();
        let at = harness.world.get::<Transform>(train).unwrap().pos;
        assert_eq!(at, Vec3::new(170.0, 0.0, 170.0));
        assert_eq!(held.caller, Some(OWNER));
        assert_eq!(held.state.route_id, TRAIN_PATH_ON);
        assert_eq!(held.state.speed, 0.0);
        assert!(held.state.is_started);
        assert_eq!(held.state.route_line_list[0].route_id_list, line);
        assert_eq!(appeared_state(&mut harness, train), Some(held.state));
    }

    fn brake(harness: &mut Harness) -> Option<f32> {
        let (train, _) = trains(harness)[0].clone();
        let values = harness.world.get::<ServerGlobalValues>(train)?;

        values.get(key_hash(BRAKE))
    }

    #[test]
    fn a_placed_train_is_parked_until_its_line_goes_on() {
        let mut harness = entered();
        let mut brake_on = |line: &[u32]| {
            place(&mut harness, TRAIN_PATH_ON, line.to_vec()).unwrap();
            harness.settle();

            brake(&mut harness)
        };

        let waiting = brake_on(&[TRAIN_PATH, TRAIN_PATH_ON]);
        let leaving = brake_on(&[TRAIN_PATH, TRAIN_PATH_ON, TRAIN_PATH_FAR]);

        assert_eq!((waiting, leaving), (Some(PARKED), Some(RELEASED)));
    }

    #[test]
    fn a_call_releases_a_parked_train() {
        let mut harness = entered();
        let line = vec![TRAIN_PATH, TRAIN_PATH_ON];
        place(&mut harness, TRAIN_PATH_ON, line).unwrap();

        call(&mut harness, OWNER, Some(requested(TRAIN_PATH, 0, 0.5)));

        assert_eq!(brake(&mut harness), Some(RELEASED));
    }

    #[test]
    fn a_train_placed_past_a_station_is_on_the_map_as_stopped_there() {
        let mut harness = entered();

        let line = vec![TRAIN_PATH, TRAIN_PATH_ON];
        place(&mut harness, TRAIN_PATH_ON, line).unwrap();
        harness.settle();

        let told = harness.sent::<SnezhnayaTrainTravelNotify>();
        let stops: Vec<_> = told
            .iter()
            .map(|(_, notify)| (notify.state, notify.target_station_id))
            .collect();
        assert_eq!(stops, [(SnezhnayaTrainTravelState::STOPPED, MID_STATION)]);
    }

    #[test]
    fn placing_the_called_train_moves_it_and_tells_its_viewers() {
        let mut harness = entered();
        call(&mut harness, OWNER, Some(requested(TRAIN_PATH, 0, 0.5)));
        let (called, _) = trains(&mut harness)[0].clone();
        harness.sent::<SnezhnayaTrainStateNotify>();

        let line = vec![TRAIN_PATH, TRAIN_PATH_ON];
        place(&mut harness, TRAIN_PATH_ON, line).unwrap();
        harness.settle();

        let placed: Vec<Entity> = trains(&mut harness)
            .iter()
            .map(|(train, _)| *train)
            .collect();
        assert_eq!(placed, [called]);
        let told = harness.sent::<SnezhnayaTrainStateNotify>();
        let routes: Vec<_> = told
            .iter()
            .filter_map(|(_, notify)| Some(notify.train_state.as_ref()?.route_id))
            .collect();
        assert_eq!(routes, [TRAIN_PATH_ON]);
    }

    #[test]
    fn no_train_is_placed_off_the_curves_of_the_scene() {
        let mut harness = entered();

        let placed = place(&mut harness, ALONG_X, vec![ALONG_X]);

        assert!(matches!(placed, Err(GadgetError::UnknownRoute(ALONG_X))));
        assert!(trains(&mut harness).is_empty());
    }

    #[test]
    fn a_player_train_takes_a_state_only_where_its_player_has_one() {
        const HELD: u32 = 902;
        let mut harness = entered();
        let without = hold(&mut harness, HELD);
        call(&mut harness, OWNER, Some(requested(TRAIN_PATH, 0, 0.5)));

        hold(&mut harness, HELD).unwrap();

        assert!(matches!(without, Err(GadgetError::NoPlayerTrain(OWNER))));
        let (train, _) = trains(&mut harness)[0].clone();
        assert_eq!(crate::gadget_state(&harness.world, train), Some(HELD));
    }

    #[test]
    fn a_called_train_carries_its_callers_figures_and_takes_a_new_one() {
        let mut harness = entered();
        let figures = TrainFigures(|_, _| BTreeSet::from([2, 18]));
        harness.world.insert_resource(figures);

        call(&mut harness, OWNER, Some(requested(TRAIN_PATH, 0, 0.5)));
        let player = harness.player(OWNER);
        show_figure(&mut harness.world, player, 5, true);
        show_figure(&mut harness.world, player, 2, false);

        let (train, _) = trains(&mut harness)[0].clone();
        let shown = harness.world.get::<ServerGlobalValues>(train).unwrap();
        let shown = ["02", "05", "12", "01"]
            .map(|number| shown.get(key_hash(&format!("SGV_TrainCollection_{number}"))));
        assert_eq!(shown, [Some(0.0), Some(1.0), Some(1.0), None]);
    }

    #[test]
    fn a_call_on_a_scene_route_with_no_curve_brings_the_train_to_the_caller() {
        let mut harness = entered();

        call(&mut harness, OWNER, Some(requested(ALONG_X, 0, 0.5)));

        let trains = trains(&mut harness);
        let [(train, _)] = trains.as_slice() else {
            panic!("one train for the one call");
        };

        assert_eq!(harness.world.get::<Transform>(*train).unwrap().pos, AT);
    }

    #[test]
    fn a_called_trains_start_time_is_the_scene_time() {
        let mut harness = entered();
        let scene = harness.big_world();
        let now = harness.world.resource::<WallClock>().now();
        let clock = PausableClock::new(42_000, now);
        harness.world.entity_mut(scene).insert(clock);

        call(&mut harness, OWNER, Some(requested(ALONG_X, 0, 0.5)));

        let trains = trains(&mut harness);
        let [(_, held)] = trains.as_slice() else {
            panic!("one train for the one call");
        };

        assert_eq!(held.state.start_time, 42_000);
    }

    #[test]
    fn a_second_call_moves_the_same_train_and_tells_only_those_who_see_it() {
        let mut harness = entered();
        let scene = harness.big_world();
        harness.add_guest();
        harness.enter(GUEST, scene, FAR);
        call(&mut harness, OWNER, Some(requested(TRAIN_PATH, 0, 0.0)));
        let (first, _) = trains(&mut harness)[0].clone();
        harness.sent::<SnezhnayaTrainStateNotify>();
        harness.sent::<SceneEntityDisappearNotify>();

        call(&mut harness, OWNER, Some(requested(TRAIN_PATH, 0, 0.75)));

        let trains = trains(&mut harness);
        let [(train, held)] = trains.as_slice() else {
            panic!("the second call moves the first train");
        };

        assert_eq!((*train, held.state.route_progress), (first, 0.75));
        let at = harness.world.get::<Transform>(*train).unwrap().pos;
        assert_eq!(at, Vec3::new(150.0, 0.0, 165.0));
        assert!(harness.sent::<SceneEntityDisappearNotify>().is_empty());
        let sent = harness.sent::<SnezhnayaTrainStateNotify>();
        let [(Recipient::Players(viewers), notify)] = sent.as_slice() else {
            panic!("one notify to the train's viewers: {sent:?}");
        };
        assert_eq!(viewers, &[OWNER]);
        assert_eq!(notify.entity_id, harness.entity_id(*train).raw());
        assert_eq!(notify.train_state.as_ref(), Some(&held.state));
    }

    #[test]
    fn a_second_call_out_of_the_trains_sight_brings_it_into_the_callers() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        call(&mut harness, OWNER, Some(requested(ALONG_X, 0, 0.0)));
        harness.walk(avatar, FAR);
        harness.sent::<SceneEntityAppearNotify>();

        call(&mut harness, OWNER, Some(requested(4242, 0, 0.5)));
        harness.tick();

        let trains = trains(&mut harness);
        let [(train, held)] = trains.as_slice() else {
            panic!("the second call moves the first train");
        };

        assert_eq!(harness.world.get::<Transform>(*train).unwrap().pos, FAR);
        assert_eq!(
            appeared_state(&mut harness, *train),
            Some(held.state.clone())
        );
    }

    #[test]
    fn each_player_calls_a_train_of_their_own() {
        let mut harness = entered();
        let scene = harness.big_world();
        harness.add_guest();
        harness.enter(GUEST, scene, AT);

        call(&mut harness, OWNER, Some(requested(ALONG_X, 0, 0.0)));
        call(&mut harness, GUEST, Some(requested(ALONG_X, 0, 0.5)));

        let mut callers: Vec<_> = trains(&mut harness)
            .into_iter()
            .map(|(_, train)| train.caller)
            .collect();
        callers.sort();
        assert_eq!(callers, [Some(OWNER), Some(GUEST)]);
    }

    #[test]
    fn a_callers_train_leaves_the_scene_with_them_and_no_one_elses_does() {
        let mut harness = entered();
        let scene = harness.big_world();
        harness.add_guest();
        harness.enter(GUEST, scene, AT);
        call(&mut harness, OWNER, Some(requested(ALONG_X, 0, 0.0)));
        call(&mut harness, GUEST, Some(requested(ALONG_X, 0, 0.5)));

        let left = LeftScene { uid: GUEST, scene_id: BIG_WORLD };
        emit(&mut harness.world, left);
        harness.settle();

        let callers: Vec<_> = trains(&mut harness)
            .into_iter()
            .map(|(_, train)| train.caller)
            .collect();
        assert_eq!(callers, [Some(OWNER)]);
    }

    #[test]
    fn a_call_without_a_state_or_with_a_refused_one_brings_no_train() {
        let mut harness = entered();
        let mut stray = requested(ALONG_X, 0, 0.0);
        stray.route_id = 5;

        call(&mut harness, OWNER, None);
        call(&mut harness, OWNER, Some(stray));

        assert!(trains(&mut harness).is_empty());
    }

    #[test]
    fn a_call_in_a_scene_no_train_runs_in_brings_no_train() {
        let mut harness = Harness::new(&[]);
        let room = harness.room();
        harness.enter(OWNER, room, AT);

        call(&mut harness, OWNER, Some(requested(ALONG_X, 0, 0.5)));

        assert!(trains(&mut harness).is_empty());
    }

    #[test]
    fn only_a_call_request_that_brings_a_train_counts_as_a_train_call() {
        let mut harness = entered();
        let mut stray = requested(ALONG_X, 0, 0.0);
        stray.route_id = 5;

        assert_eq!(request(&mut harness, None), Retcode::FAIL);
        assert_eq!(request(&mut harness, Some(stray)), Retcode::FAIL);
        let good = requested(ALONG_X, 0, 0.5);
        assert_eq!(request(&mut harness, Some(good)), Retcode::SUCC);

        let called = harness.events::<PlayerTrainCalled>();
        let [only] = called.as_slice() else {
            panic!("only the call that brings a train counts: {called:?}");
        };

        assert_eq!(only.state, Some(requested(ALONG_X, 0, 0.5)));
    }

    #[test]
    fn the_call_request_brings_the_train_too() {
        let mut harness = entered();
        request(&mut harness, Some(requested(ALONG_X, 0, 0.5)));

        assert_eq!(trains(&mut harness).len(), 1);
    }

    fn station_train_harness(rules: SnezhnayaTrainRules) -> (Harness, Entity) {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {STATION_TRAIN}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        harness.world.insert_resource(rules);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let train = harness.gadget(group, 1).expect("spawned by the builder");

        (harness, train)
    }

    #[test]
    fn a_station_train_spawns_with_no_state_unless_station_train_state_is_on() {
        let (harness, train) = station_train_harness(SnezhnayaTrainRules::default());
        assert!(harness.world.get::<SnezhnayaTrain>(train).is_none());
    }

    #[test]
    fn a_station_train_spawns_with_its_tracks_state() {
        let on = SnezhnayaTrainRules { station_state: true };
        let (harness, train) = station_train_harness(on);

        let held = harness.world.get::<SnezhnayaTrain>(train).cloned().unwrap();
        assert_eq!(held.caller, None);
        assert_eq!(held.state.route_id, STATION_TRAIN_CURVE_ROUTES[0]);
        let mut info = SceneEntityInfo::default();
        scene_gadget_info(&harness.world, train, &mut info);
        let Some(scene_entity_info::Entity::Gadget(gadget)) = info.entity else {
            panic!("a gadget's info");
        };

        assert_eq!(gadget.snezhnaya_train_state, Some(held.state));
    }
}
