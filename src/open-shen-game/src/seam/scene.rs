//! Teleport points: unlocking, teleporting, personal scene jumps and the point lists.

use open_shen_ecs::convert::{from_vector, to_vector};
use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::intent;
use open_shen_player_core::scene_progress::{
    ClientUnlock, MapAreas, check_client_unlock, fill_scene_area_rsp, fill_scene_point_rsp,
    is_point_unlocked, is_trans_point, map_areas, notify_all_marks, send_owner_levels,
    unlock_point,
};
use open_shen_player_quest::QuestTrigger;
use open_shen_proto::game::{
    CreateVehicleReq, CreateVehicleRsp, GetMapAreaReq, GetMapAreaRsp, GetSceneAreaReq,
    GetSceneAreaRsp, GetScenePointReq, GetScenePointRsp, PersonalSceneJumpReq,
    PersonalSceneJumpRsp, Retcode, SceneTransToPointReq, SceneTransToPointRsp, UnlockTransPointReq,
    UnlockTransPointRsp,
};
use open_shen_resources::ScenePointKind;
use open_shen_types::{EntityId, GadgetId, LifeState, PointId, SceneId, SceneType, Uid, Vec3};
use open_shen_world_combat::life::Life;
use open_shen_world_dungeon::{in_lone_run, leave_to};
use open_shen_world_gadget::env_zones::reset_env_animal_zones;
use open_shen_world_gadget::vehicle::{check_create, start_create_cooldown};
use open_shen_world_gadget::{VehicleSpawn, create_player_vehicle};
use open_shen_world_scene::enter::{
    ScenePresence, TransferDest, TransferReason, announce_point_unlock, begin_transfer,
    check_point_reach,
};
use open_shen_world_scene::events::SceneInitFinished;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::world::WorldState;
use tracing::debug;

use crate::coop::PlayerJoinedWorld;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(unlock_trans_point);
    r.on_request(scene_trans_to_point);
    r.on_request(personal_scene_jump);
    r.on_request(get_scene_point);
    r.on_request(get_scene_area);
    r.on_request(get_map_area);
    r.on_event(send_marks);
    r.on_event(send_owner_chain_levels);
    r.on_event(env_zones_after_login);
}

pub(super) fn register_vehicle(r: &mut Registrar) {
    r.on_request(create_vehicle);
}

/// Official `playerEnterScene` sends every map pin on each entry, same-scene teleports included.
fn send_marks(world: &mut World, event: &SceneInitFinished) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        notify_all_marks(world, player);
    }
}

fn send_owner_chain_levels(world: &mut World, event: &PlayerJoinedWorld) {
    if let Some(owner) = world.resource::<PlayerIndex>().get(event.host) {
        send_owner_levels(world, owner, event.uid);
    }
}

/// World-gadget's zone counts load with the owner, so official `fromBin`'s day check runs here.
fn env_zones_after_login(world: &mut World, event: &PlayerEvent) {
    if let PlayerEventKind::LoggedIn { last, now } = event.kind {
        reset_env_animal_zones(world, event.player, last, now);
    }
}

fn unlock_trans_point(
    world: &mut World,
    ctx: &HandlerCtx,
    req: UnlockTransPointReq,
) -> UnlockTransPointRsp {
    let scene = SceneId(req.scene_id);
    let point = PointId(req.point_id);
    UnlockTransPointRsp {
        retcode: retcode(try_unlock(world, ctx, scene, point)),
        ..UnlockTransPointRsp::default()
    }
}

/// Official `onUnlockTransPointReq`, then `unlockPointFromClient`; only in one's own world.
fn try_unlock(
    world: &mut World,
    ctx: &HandlerCtx,
    scene: SceneId,
    point: PointId,
) -> Result<(), Retcode> {
    if world.resource::<WorldState>().owner != ctx.uid {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }
    let unlock = check_client_unlock(world, scene, point)?;
    check_point_reach(world, ctx.player, scene, point).map_err(reach_retcode)?;
    if unlock == ClientUnlock::Ignore {
        return Ok(());
    }

    if !unlock_point(world, ctx.player, scene, point) {
        return Err(Retcode::FAIL);
    }
    announce_point_unlock(world, ctx.player, scene, point);
    Ok(())
}

/// Official `onCreateVehicleReq`.
fn create_vehicle(world: &mut World, ctx: &HandlerCtx, req: CreateVehicleReq) -> CreateVehicleRsp {
    let Some(presence) = world.get::<ScenePresence>(ctx.player).copied() else {
        return CreateVehicleRsp {
            retcode: Retcode::FAIL.0,
            ..CreateVehicleRsp::default()
        };
    };
    let point = PointId(req.scene_point_id);
    if !is_point_unlocked(world, owner_or(world, ctx.player), presence.scene_id, point) {
        return CreateVehicleRsp {
            retcode: Retcode::VEHICLE_POINT_NOT_UNLOCK.0,
            ..CreateVehicleRsp::default()
        };
    }

    let (retcode, entity_id) = match spawn_vehicle(world, ctx, presence, &req) {
        Ok(id) => (Retcode::SUCC, id.raw()),
        Err(retcode) => (retcode, 0),
    };
    CreateVehicleRsp {
        retcode: retcode.0,
        vehicle_id: req.vehicle_id,
        entity_id,
        ..CreateVehicleRsp::default()
    }
}

fn spawn_vehicle(
    world: &mut World,
    ctx: &HandlerCtx,
    presence: ScenePresence,
    req: &CreateVehicleReq,
) -> Result<EntityId, Retcode> {
    let point = PointId(req.scene_point_id);
    let point_pos = point_pos(world, presence.scene_id, point).ok_or(Retcode::FAIL)?;
    let pos = req.pos.as_ref().map(from_vector).unwrap_or_default();
    check_create(world, ctx.player, point_pos, pos)?;

    let spawn = VehicleSpawn {
        scene: presence.scene,
        owner: ctx.uid,
        gadget_id: GadgetId(req.vehicle_id),
        pos,
        rot: req.rot.as_ref().map(from_vector).unwrap_or_default(),
    };
    let vehicle = create_player_vehicle(world, spawn).map_err(|error| {
        debug!("{} summons no vehicle {}: {error}", ctx.uid, req.vehicle_id);
        Retcode::FAIL
    })?;
    start_create_cooldown(world, ctx.player);

    world
        .get::<InScene>(vehicle)
        .map(|in_scene| in_scene.id)
        .ok_or(Retcode::FAIL)
}

fn scene_trans_to_point(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SceneTransToPointReq,
) -> SceneTransToPointRsp {
    let scene = SceneId(req.scene_id);
    let point = PointId(req.point_id);
    SceneTransToPointRsp {
        scene_id: req.scene_id,
        point_id: req.point_id,
        retcode: retcode(try_trans_to_point(world, ctx.player, scene, point)),
        ..SceneTransToPointRsp::default()
    }
}

/// Official `onSceneTransToPointReq`: point 0 is the scene's born spot, refused from a domain.
fn try_trans_to_point(
    world: &mut World,
    player: Entity,
    scene: SceneId,
    point: PointId,
) -> Result<(), Retcode> {
    let presence = *world.get::<ScenePresence>(player).ok_or(Retcode::FAIL)?;
    let in_dungeon = presence.kind == SceneKind::Dungeon;
    if in_dungeon && (point == PointId(0) || scene == presence.scene_id) {
        return Err(Retcode::FAIL);
    }
    // Official settles a lone run before its life check, so a fallen team still leaves.
    let settles = in_dungeon && in_lone_run(world, player);
    if !settles && !current_avatar_alive(world, player) {
        return Err(Retcode::AVATAR_NOT_ALIVE);
    }

    let dest_type = world
        .resource::<GameData>()
        .0
        .scene()
        .scenes
        .get(scene)
        .map(|row| row.scene_type);
    check_dest_scene(presence.scene_id, scene, dest_type)?;
    let dest = if point == PointId(0) {
        TransferDest::Born { scene_id: scene }
    } else {
        let kind = point_kind(world, scene, point).ok_or(Retcode::FAIL)?;
        if !is_trans_point(kind) {
            return Err(Retcode::FAIL);
        }
        if !is_point_unlocked(world, owner_or(world, player), scene, point) {
            return Err(Retcode::POINT_NOT_UNLOCKED);
        }
        TransferDest::Point {
            scene_id: scene,
            point_id: point,
        }
    };

    if in_dungeon {
        leave_to(world, player, dest, TransferReason::TransPoint)
            .map_err(|error| proto_retcode(error.retcode()))?;
    } else {
        begin_transfer(world, player, dest, TransferReason::TransPoint).map_err(proto_retcode)?;
    }
    super::quest::raise(world, player, QuestTrigger::ManualTransport);

    Ok(())
}

/// Official `jumpToScene`: another scene must be a world or a room.
fn check_dest_scene(
    here: SceneId,
    dest: SceneId,
    dest_type: Option<SceneType>,
) -> Result<(), Retcode> {
    if dest == here || matches!(dest_type, Some(SceneType::World | SceneType::Room)) {
        return Ok(());
    }
    Err(Retcode::FAIL)
}

fn personal_scene_jump(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PersonalSceneJumpReq,
) -> PersonalSceneJumpRsp {
    match try_personal_jump(world, ctx.player, PointId(req.point_id)) {
        Ok((scene, pos)) => PersonalSceneJumpRsp {
            dest_scene_id: scene.0,
            dest_pos: Some(to_vector(pos)),
            ..PersonalSceneJumpRsp::default()
        },
        Err(retcode) => PersonalSceneJumpRsp {
            retcode: retcode.0,
            ..PersonalSceneJumpRsp::default()
        },
    }
}

/// Official `PlayerSceneComp::onPersonalSceneJumpReq`, without the jump points' open hours.
fn try_personal_jump(
    world: &mut World,
    player: Entity,
    point: PointId,
) -> Result<(SceneId, Vec3), Retcode> {
    let presence = *world.get::<ScenePresence>(player).ok_or(Retcode::FAIL)?;
    if current_avatar(world, player).is_none() || presence.kind == SceneKind::Dungeon {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    let config = data
        .scene()
        .points
        .get(&presence.scene_id)
        .and_then(|points| points.get(point))
        .filter(|config| config.kind == ScenePointKind::PersonalSceneJumpPoint)
        .filter(|config| config.tran_pos != Vec3::ZERO)
        .ok_or(Retcode::FAIL)?;
    let dest_type = data
        .scene()
        .scenes
        .get(config.tran_scene_id)
        .map(|row| row.scene_type);
    if dest_type.is_none_or(|scene_type| scene_type == SceneType::Dungeon) {
        return Err(Retcode::FAIL);
    }
    if !is_point_unlocked(world, owner_or(world, player), presence.scene_id, point) {
        return Err(Retcode::FAIL);
    }

    let dest = TransferDest::Point {
        scene_id: presence.scene_id,
        point_id: point,
    };
    begin_transfer(world, player, dest, TransferReason::PersonalScene).map_err(proto_retcode)?;
    Ok((config.tran_scene_id, config.tran_pos))
}

fn get_scene_point(world: &mut World, _: &HandlerCtx, req: GetScenePointReq) -> GetScenePointRsp {
    let Some(belong) = belong_player(world, Uid(req.belong_uid)) else {
        return GetScenePointRsp {
            retcode: Retcode::FAIL.0,
            ..GetScenePointRsp::default()
        };
    };
    let mut rsp = GetScenePointRsp {
        scene_id: req.scene_id,
        ..GetScenePointRsp::default()
    };
    fill_scene_point_rsp(world, belong, &mut rsp);
    rsp
}

fn get_scene_area(world: &mut World, ctx: &HandlerCtx, req: GetSceneAreaReq) -> GetSceneAreaRsp {
    // Official reads 0 as the sender here, but not in `GetScenePointReq`.
    let belong = match req.belong_uid {
        0 => ctx.uid,
        uid => Uid(uid),
    };
    let Some(belong) = belong_player(world, belong) else {
        return GetSceneAreaRsp {
            retcode: Retcode::FAIL.0,
            ..GetSceneAreaRsp::default()
        };
    };
    let mut rsp = GetSceneAreaRsp {
        scene_id: req.scene_id,
        ..GetSceneAreaRsp::default()
    };
    fill_scene_area_rsp(world, belong, &mut rsp);
    #[cfg(feature = "feature-exploration")]
    open_shen_feature_exploration::city::fill_scene_area_rsp(world, belong, &mut rsp);
    rsp
}

/// Official `GetMapAreaReq`: the world owner's map areas, as guests see the host's map.
fn get_map_area(world: &mut World, ctx: &HandlerCtx, _: GetMapAreaReq) -> GetMapAreaRsp {
    let data = world.resource::<GameData>().0.clone();
    let owner = owner_or(world, ctx.player);
    let changed = world.get::<MapAreas>(owner);
    GetMapAreaRsp {
        map_area_info_list: map_areas(&data.scene().map_areas, changed),
        ..GetMapAreaRsp::default()
    }
}

/// Official accepts any online player; a world task only knows its own.
fn belong_player(world: &World, belong: Uid) -> Option<Entity> {
    world.resource::<PlayerIndex>().get(belong)
}

/// Points live on the world owner's save, so a guest teleports by the host's unlocks.
pub(super) fn owner_or(world: &World, player: Entity) -> Entity {
    let owner = world.resource::<WorldState>().owner;
    world.resource::<PlayerIndex>().get(owner).unwrap_or(player)
}

fn current_avatar_alive(world: &World, player: Entity) -> bool {
    current_avatar(world, player).is_some_and(|avatar| {
        world
            .get::<Life>(avatar)
            .is_none_or(|life| life.state == LifeState::Alive)
    })
}

fn point_pos(world: &World, scene: SceneId, point: PointId) -> Option<Vec3> {
    let data = &world.resource::<GameData>().0;
    let config = data.scene().points.get(&scene)?.get(point)?;
    Some(config.pos)
}

fn point_kind(world: &World, scene: SceneId, point: PointId) -> Option<ScenePointKind> {
    let data = &world.resource::<GameData>().0;
    let config = data.scene().points.get(&scene)?.get(point)?;
    Some(config.kind)
}

/// 054's destinations are player-core's own; a dungeon is never one of them.
pub(super) fn map_dest(dest: intent::TransferDest) -> TransferDest {
    match dest {
        intent::TransferDest::Point { scene_id, point_id } => {
            TransferDest::Point { scene_id, point_id }
        }
        intent::TransferDest::Position { scene_id, pos, rot } => TransferDest::Pos {
            scene_id,
            pos,
            rot: Some(rot),
        },
        intent::TransferDest::DummyPoint { scene_id, name } => {
            TransferDest::DummyPoint { scene_id, name }
        }
    }
}

pub(super) fn map_reason(reason: intent::TransferReason) -> TransferReason {
    match reason {
        // Official `movePosAfterRollbackQuest` enters with `QUEST_ROLLBACK`, not `LUA`.
        intent::TransferReason::Quest => TransferReason::QuestRollback,
        intent::TransferReason::Waypoint => TransferReason::TransPoint,
        intent::TransferReason::Command => TransferReason::Gm,
        intent::TransferReason::ItemUse => TransferReason::ClientTransmit,
        intent::TransferReason::Dungeon => TransferReason::DungeonQuit,
    }
}

/// Official answers a waypoint out of reach with `DISTANCE_LONG`, not world-scene's code.
fn reach_retcode(code: open_shen_types::Retcode) -> Retcode {
    if code == open_shen_types::Retcode::POINT_TOO_FAR {
        return Retcode::DISTANCE_LONG;
    }
    proto_retcode(code)
}

/// World-scene answers with the shared `Retcode` of `open-shen-types`; same numbers.
fn proto_retcode(code: open_shen_types::Retcode) -> Retcode {
    Retcode(code.0)
}

pub(super) fn retcode(result: Result<(), Retcode>) -> i32 {
    match result {
        Ok(()) => Retcode::SUCC.0,
        Err(retcode) => retcode.0,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_proto::MessageKind;
    use open_shen_types::DungeonId;
    use open_shen_world_dungeon::def::DungeonKind;
    use open_shen_world_dungeon::{DungeonOutcome, DungeonPhase, DungeonScene, ReturnPoint};
    use open_shen_world_scene::enter::Entering;
    use open_shen_world_scene::team::{CurrentAvatar, OnField};

    use super::*;
    use crate::coop::testing::{self, GUEST, HOST};
    use crate::runtime::testing::LEVEL;

    /// Scene 3's fixture waypoint, which lands on its `tranPos`.
    const WAYPOINT: PointId = PointId(1);
    const LANDING: Vec3 = Vec3::new(101.0, 200.0, -300.0);

    struct Domain {
        world: World,
        host: Entity,
        scene: Entity,
    }

    impl Domain {
        /// The host, its waypoint unlocked and its avatar on the field, in a run of `players`.
        fn new(players: &[Uid], phase: DungeonPhase) -> Self {
            let mut registrar = Registrar::new();
            registrar.add(crate::login::plugin());
            registrar.add(crate::coop::plugin());
            registrar.add(open_shen_world_dungeon::PLUGIN);
            registrar.add(crate::seam::PLUGIN);
            registrar.persist(LEVEL);
            let registry = Arc::new(registrar.finish().unwrap());
            let mut world = testing::world(&registry, HOST);
            let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
            assert!(unlock_point(&mut world, host, SceneId(3), WAYPOINT));

            let field = OnField {
                slot: 0,
                weapon_id: EntityId::from_raw(0),
            };
            world.spawn((field, CurrentAvatar, ChildOf(host)));

            testing::into_dungeon(&mut world, host, DungeonKind::Plot);
            let scene = world.get::<ScenePresence>(host).unwrap().scene;
            let mut instance = world.get_mut::<DungeonScene>(scene).unwrap();
            instance.players = players.to_vec();
            instance.phase = phase;
            let entrance = ReturnPoint {
                scene_id: SceneId(3),
                pos: Vec3::ZERO,
                rot: Vec3::ZERO,
            };
            world.entity_mut(host).insert(entrance);

            Self { world, host, scene }
        }

        fn teleport(&mut self, scene: SceneId, point: PointId) -> Result<(), Retcode> {
            try_trans_to_point(&mut self.world, self.host, scene, point)
        }

        fn instance(&self) -> &DungeonScene {
            self.world.get::<DungeonScene>(self.scene).unwrap()
        }

        fn instance_mut(&mut self) -> Mut<'_, DungeonScene> {
            self.world.get_mut::<DungeonScene>(self.scene).unwrap()
        }

        /// The scene and spot the host is heading to, if a transfer started.
        fn heading(&self) -> Option<(SceneId, Vec3, Option<DungeonId>)> {
            let dest = self.world.get::<Entering>(self.host)?.dest;
            Some((dest.scene_id, dest.pos, dest.dungeon))
        }

        fn left_the_waypoint(&self) -> bool {
            self.heading() == Some((SceneId(3), LANDING, None))
                && self.world.get::<ReturnPoint>(self.host).is_none()
                && !self.instance().players.contains(&HOST)
        }
    }

    #[test]
    fn a_lone_running_domain_settles_cancelled_and_lands_on_the_waypoint() {
        let mut domain = Domain::new(&[HOST], DungeonPhase::Running);

        let teleported = domain.teleport(SceneId(3), WAYPOINT);

        assert_eq!(teleported, Ok(()));
        let cancelled = DungeonPhase::Settled(DungeonOutcome::Cancel);
        assert_eq!(domain.instance().phase, cancelled);
        assert!(domain.left_the_waypoint());
    }

    #[test]
    fn a_won_pass_jump_run_or_a_quit_to_run_still_goes_to_the_waypoint() {
        let won = DungeonPhase::Settled(DungeonOutcome::Success);
        let mut chained = Domain::new(&[HOST], won);
        let next = DungeonId(1);
        chained.instance_mut().def.pass_jump = Some(next);
        let mut lounge = Domain::new(&[HOST, GUEST], DungeonPhase::Running);
        lounge.instance_mut().quit_to = Some(next);

        for mut domain in [chained, lounge] {
            let teleported = domain.teleport(SceneId(3), WAYPOINT);

            assert_eq!(teleported, Ok(()));
            assert!(domain.left_the_waypoint(), "{:?}", domain.heading());
        }
    }

    #[test]
    fn a_refused_transfer_leaves_the_lone_run_unsettled() {
        let mut domain = Domain::new(&[HOST], DungeonPhase::Running);
        testing::bound_for_dungeon(&mut domain.world, domain.host);

        let teleported = domain.teleport(SceneId(3), WAYPOINT);

        assert_eq!(teleported, Err(Retcode::IN_TRANSFER));
        assert_eq!(domain.instance().phase, DungeonPhase::Running);
        assert!(domain.world.get::<ReturnPoint>(domain.host).is_some());
    }

    #[test]
    fn a_dead_avatar_in_a_co_op_domain_is_not_alive() {
        let mut domain = Domain::new(&[HOST, GUEST], DungeonPhase::Running);
        let avatar = current_avatar(&domain.world, domain.host).unwrap();
        let dead = Life {
            state: LifeState::Dead,
            ..Life::ALIVE
        };
        domain.world.entity_mut(avatar).insert(dead);

        let teleported = domain.teleport(SceneId(3), WAYPOINT);

        assert_eq!(teleported, Err(Retcode::AVATAR_NOT_ALIVE));
        assert_eq!(domain.instance().phase, DungeonPhase::Running);
    }

    #[test]
    fn a_domain_refuses_point_zero_and_its_own_scene() {
        let mut domain = Domain::new(&[HOST], DungeonPhase::Running);

        let born = domain.teleport(SceneId(3), PointId(0));
        let own = domain.teleport(testing::DUNGEON_SCENE, WAYPOINT);

        assert_eq!((born, own), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
        assert_eq!(domain.instance().phase, DungeonPhase::Running);
    }

    #[test]
    fn a_teleport_to_another_scene_needs_a_world_or_a_room() {
        let here = SceneId(3);
        let check = |dest, dest_type| check_dest_scene(here, SceneId(dest), dest_type);
        assert_eq!(check(3, Some(SceneType::Dungeon)), Ok(()));
        assert_eq!(check(5, Some(SceneType::World)), Ok(()));
        assert_eq!(check(1001, Some(SceneType::Room)), Ok(()));
        assert_eq!(check(4001, Some(SceneType::Dungeon)), Err(Retcode::FAIL));
        assert_eq!(check(404, None), Err(Retcode::FAIL));
    }

    #[test]
    fn map_dest_covers_every_player_core_destination() {
        let (scene_id, point_id) = (SceneId(3), PointId(7));
        let point = intent::TransferDest::Point { scene_id, point_id };
        assert_eq!(map_dest(point), TransferDest::Point { scene_id, point_id });

        let (pos, rot) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 90.0, 0.0));
        let position = intent::TransferDest::Position { scene_id, pos, rot };
        let rot = Some(rot);
        assert_eq!(map_dest(position), TransferDest::Pos { scene_id, pos, rot });

        let name: std::sync::Arc<str> = "Qixing_01".into();
        let dummy = intent::TransferDest::DummyPoint {
            scene_id,
            name: name.clone(),
        };
        assert_eq!(map_dest(dummy), TransferDest::DummyPoint { scene_id, name });
    }

    #[test]
    fn map_reason_covers_every_player_core_reason() {
        use intent::TransferReason as Pushed;

        let reasons = [
            (Pushed::Quest, TransferReason::QuestRollback),
            (Pushed::Waypoint, TransferReason::TransPoint),
            (Pushed::Command, TransferReason::Gm),
            (Pushed::ItemUse, TransferReason::ClientTransmit),
            (Pushed::Dungeon, TransferReason::DungeonQuit),
        ];
        for (pushed, mapped) in reasons {
            assert_eq!(map_reason(pushed), mapped, "{pushed:?}");
        }
    }

    #[test]
    fn a_waypoint_out_of_reach_answers_distance_long() {
        use open_shen_types::Retcode as SceneRetcode;

        let far = reach_retcode(SceneRetcode::POINT_TOO_FAR);
        assert_eq!(far, Retcode::DISTANCE_LONG);
        let unknown = reach_retcode(SceneRetcode::NOT_FOUND_CONFIG);
        assert_eq!(unknown, Retcode::NOT_FOUND_CONFIG);
    }

    #[test]
    fn a_same_scene_entry_sends_every_map_pin() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        testing::emitted::<SceneInitFinished>(&mut world, &registry);
        world.resource_mut::<Outbox>().take();

        let finished = SceneInitFinished {
            uid: HOST,
            scene_id: SceneId(3),
        };
        emit(&mut world, finished);
        testing::emitted::<SceneInitFinished>(&mut world, &registry);

        let sent = world.resource_mut::<Outbox>().take();
        let marks = sent.iter().filter(|outbound| {
            outbound.to == Recipient::Player(HOST)
                && outbound.packet.kind() == MessageKind::AllMarkPointNotify
        });
        assert_eq!(marks.count(), 1);
    }
}
