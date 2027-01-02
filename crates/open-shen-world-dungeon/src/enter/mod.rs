//! Entering, quitting and restarting a dungeon, the world half.

pub mod candidate;
pub mod entry;
pub(crate) mod fresh;
pub mod restart_invite;

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_types::{DungeonId, PointId, Retcode, SceneId, SceneType, Uid, Vec3};
use open_shen_world_combat::all_avatars_dead;
use open_shen_world_group::challenge::SceneDungeonType;
use open_shen_world_group::event::raise;
use open_shen_world_group::load::AwaitsArrival;
use open_shen_world_scene::enter::{
    Entering, Replace, ScenePresence, TransferDest, TransferReason, begin_transfer,
    begin_transfer_anew, begin_transfer_replacing, can_transfer, can_transfer_replacing,
    set_return_location,
};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::movement::location::PlayerLocation;
use open_shen_world_scene::scene::tags::take_instance_tags;
use open_shen_world_scene::scene::{
    despawn_scene, get_or_spawn_scene, players_in_scene, scene_entity,
};
use tracing::{debug, warn};

use crate::config::DungeonConfig;
use crate::def::{DungeonDef, DungeonKind, ForbidMp, Involve};
use crate::enter::candidate::{CandidateTeam, check_activity, chosen_avatars};
use crate::error::DungeonError;
use crate::events::DungeonLeft;
use crate::instance::level_config::keep_dropped_level_configs;
use crate::instance::{
    DungeonPhase, DungeonScene, create, dungeon_of, reset, start, start_arrival,
};
use crate::revive::revives_left;
use crate::settle::{DungeonOutcome, FailReason, settle_with};
use crate::tower::TowerRun;

/// Where a quit without a `ReturnPoint` lands, with a warning.
const FALLBACK_SCENE: SceneId = SceneId(3);

#[derive(Clone, Debug, PartialEq)]
pub struct EnterPlan {
    pub dungeon_id: DungeonId,
    /// The entrance's scene and point, whose way out is where quit and a logout return to.
    pub entry_point: Option<(SceneId, PointId)>,
    /// Position and rotation to arrive at, else the scene's born point.
    pub arrival: Option<(Vec3, Vec3)>,
    /// The first is the creator.
    pub players: Vec<Entity>,
}

/// Runtime only: where `quit` sends the player. The saved return is `SavedPresence.prev_*`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct ReturnPoint {
    pub scene_id: SceneId,
    pub pos: Vec3,
    pub rot: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitReason {
    Client,
    /// The all-dead prompt's give up.
    DieOption,
    CountdownElapsed,
    /// The persistent scene was reset under the player.
    Reset,
    /// The whole team fell after the settle.
    AllDied,
    /// A teleport out to a scene point.
    Transfer,
}

/// `is_quit_immediately` of `PlayerQuitDungeonReq` and of `DungeonDieOptionReq`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Departure {
    Immediate,
    /// The run's quit countdown, or a second request, sends the player out.
    AfterSettle,
}

impl Departure {
    pub const fn from_flag(is_quit_immediately: bool) -> Self {
        if is_quit_immediately {
            Self::Immediate
        } else {
            Self::AfterSettle
        }
    }
}

/// Base `DungeonRestartReason`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestartReason {
    DieRetry,
    DailyRestart,
    /// Not a base reason: a card game dungeon entered again from inside the duel dungeon.
    Reenter,
}

/// Who may head a plan.
///
/// Only a card game seat skips the own-world check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryLead {
    /// Must be in their own world, else `MP_IN_MP_MODE`.
    Owner,
    /// Any player here, a co-op guest's seat too.
    AnyPlayer,
}

/// The world checks for an entry.
///
/// The first player must be in their own world.
pub fn check_enter(world: &World, plan: &EnterPlan) -> Result<(), DungeonError> {
    check_enter_led(world, plan, EntryLead::Owner)
}

pub fn check_enter_led(
    world: &World,
    plan: &EnterPlan,
    lead: EntryLead,
) -> Result<(), DungeonError> {
    let id = plan.dungeon_id;
    let refuse = |retcode| Err(DungeonError::Refused(id, retcode));
    let def = DungeonDef::resolve(world.resource::<GameData>(), id)?;
    let Some(creator) = plan.players.first() else {
        return refuse(Retcode::DUNGEON_ENTER_FAIL);
    };

    if !is_dungeon_scene(world, def.scene_id) {
        return refuse(Retcode::DUNGEON_ENTER_FAIL);
    }

    let co_op = world.resource::<PlayerIndex>().len() > 1;
    if co_op && matches!(def.kind, DungeonKind::Plot | DungeonKind::Dreamland) {
        return refuse(Retcode::DUNGEON_CANNOT_ENTER_PLOT_IN_MP);
    }

    if co_op && let Err(retcode) = check_forbid_mp(world, &def) {
        return refuse(retcode);
    }

    let owner = world.resource::<WorldOwner>().uid;
    let own_world = world.get::<PlayerUid>(*creator).map(|uid| uid.0) == Some(owner);
    if lead == EntryLead::Owner && !own_world {
        return refuse(Retcode::MP_IN_MP_MODE);
    }

    if let Err(retcode) = check_involve(world, &def, plan.players.len(), co_op) {
        return refuse(retcode);
    }

    for player in &plan.players {
        if let Err(code) = check_activity(world, *player, id, &def.kind) {
            return refuse(Retcode(code.0));
        }
    }

    if !may_join(world, &def) {
        return refuse(Retcode::DUNGEON_ENTER_FAIL);
    }

    for player in &plan.players {
        if in_instance(world, *player) {
            return refuse(Retcode::DUNGEON_ENTER_FAIL);
        }
        // Official replaces any unfinished jump, the strict switch only an unanswered one.
        if let Err(retcode) = can_transfer_replacing(world, *player, replace_rule(world)) {
            return refuse(retcode);
        }
    }

    Ok(())
}

/// Which unfinished entry a replacing transfer takes over, by `refuse_unfinished_entry`.
pub fn replace_rule(world: &World) -> Replace {
    let config = world.get_resource::<DungeonConfig>();
    match config.is_some_and(|config| config.refuse_unfinished_entry) {
        true => Replace::Unanswered,
        false => Replace::Unfinished,
    }
}

/// 3.4 had no `forbidMpType`, so this is stricter and waits on the co-op switch.
fn check_forbid_mp(world: &World, def: &DungeonDef) -> Result<(), Retcode> {
    let retcode = match def.forbid_mp {
        ForbidMp::None => return Ok(()),
        ForbidMp::Plot => Retcode::DUNGEON_CANNOT_ENTER_PLOT_IN_MP,
        // Stand-in retcode, the 7.2 one is unknown.
        ForbidMp::Activity => Retcode::MP_IN_MP_MODE,
    };
    if world.resource::<DungeonConfig>().single_only_in_co_op {
        return Err(retcode);
    }

    Ok(())
}

/// The involve check for a team.
///
/// One player may enter any type unless the switch is on.
fn check_involve(
    world: &World,
    def: &DungeonDef,
    players: usize,
    co_op: bool,
) -> Result<(), Retcode> {
    if def.involve != Involve::OnlySingle {
        return Ok(());
    }

    if players > 1 {
        return Err(Retcode::FAIL);
    }

    if co_op && world.resource::<DungeonConfig>().single_only_in_co_op {
        return Err(Retcode::DUNGEON_ENTER_FAIL);
    }

    Ok(())
}

/// The scene holds one instance: another dungeon's, or one past running, takes nobody new.
fn may_join(world: &World, def: &DungeonDef) -> bool {
    let Some(instance) =
        scene_entity(world, def.scene_id).and_then(|scene| world.get::<DungeonScene>(scene))
    else {
        return true;
    };
    instance.def.id == def.id
        && matches!(
            instance.phase,
            DungeonPhase::Created | DungeonPhase::Running
        )
}

/// Whether the player is on an instance's player list.
///
/// A pass jump takes the player off it before its entry.
fn in_instance(world: &World, player: Entity) -> bool {
    let Some(uid) = world.get::<PlayerUid>(player) else {
        return false;
    };
    dungeon_of(world, player)
        .and_then(|scene| world.get::<DungeonScene>(scene))
        .is_some_and(|instance| instance.players.contains(&uid.0))
}

fn is_dungeon_scene(world: &World, scene_id: SceneId) -> bool {
    let data = &world.resource::<GameData>().0;
    data.scene()
        .scenes
        .get(scene_id)
        .is_some_and(|row| row.scene_type == SceneType::Dungeon)
}

/// An instance already running joins the players.
///
/// Returns the dungeon's scene entity.
pub fn enter(world: &mut World, plan: EnterPlan) -> Result<Entity, DungeonError> {
    enter_led(world, plan, EntryLead::Owner)
}

pub fn enter_led(
    world: &mut World,
    plan: EnterPlan,
    lead: EntryLead,
) -> Result<Entity, DungeonError> {
    check_enter_led(world, &plan, lead)?;
    let id = plan.dungeon_id;
    let def = DungeonDef::resolve(world.resource::<GameData>(), id)?;
    let scene_id = def.scene_id;
    let scene = get_or_spawn_scene(world, scene_id)
        .map_err(|error| DungeonError::Refused(id, error.retcode()))?;
    let created = world.get::<DungeonScene>(scene).is_none();
    if created {
        create_instance(world, scene, def, &plan);
    }

    // The requester enters alone first; only its refusal fails the request.
    let Some((&requester, rest)) = plan.players.split_first() else {
        if created {
            drop_unused(world, scene);
        }
        return Err(DungeonError::Refused(id, Retcode::DUNGEON_ENTER_FAIL));
    };

    if let Err(retcode) = enter_one(world, requester, scene, &plan) {
        if created {
            drop_unused(world, scene);
        }
        return Err(DungeonError::Refused(id, retcode));
    }

    for player in rest {
        if let Err(retcode) = enter_one(world, *player, scene, &plan) {
            debug!("{player} cannot enter dungeon {id}: {retcode:?}");
        }
    }

    if created {
        let multi_player = allowed_players(world, id) > 1;
        if let Some(mut instance) = world.get_mut::<DungeonScene>(scene) {
            instance.multi_player = multi_player;
        }
        start(world, scene);
    }

    Ok(scene)
}

/// Makes the scene a dungeon instance led by the first player, its team all the players.
fn create_instance(world: &mut World, scene: Entity, def: DungeonDef, plan: &EnterPlan) {
    let creator = world
        .get::<PlayerUid>(plan.players[0])
        .map(|uid| uid.0)
        .unwrap_or_default();
    create(world, scene, def, creator, plan.entry_point);
    let team = plan
        .players
        .iter()
        .filter_map(|player| world.get::<PlayerUid>(*player).map(|uid| uid.0))
        .collect();
    if let Some(mut instance) = world.get_mut::<DungeonScene>(scene) {
        instance.team = team;
        instance.arrival = plan.arrival;
    }

    put_dungeon_type(world, scene, plan.dungeon_id);
}

/// The candidate team's chosen-avatar map, else 1.
fn allowed_players(world: &World, id: DungeonId) -> usize {
    let team = world.get_resource::<CandidateTeam>();
    if team.and_then(|team| team.dungeon_id) != Some(id) {
        return 1;
    }

    chosen_avatars(world).len().max(1)
}

fn enter_one(
    world: &mut World,
    player: Entity,
    scene: Entity,
    plan: &EnterPlan,
) -> Result<(), Retcode> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    let scene_id = world
        .get::<DungeonScene>(scene)
        .map(|instance| instance.def.scene_id)
        .ok_or(Retcode::FAIL)?;
    let back = match kept_way_out(world, player, plan.entry_point) {
        Some(back) => back,
        None => return_point(world, player, plan.entry_point)?,
    };
    let dest = TransferDest::Dungeon {
        scene_id,
        dungeon_id: plan.dungeon_id,
        at: plan.arrival,
    };

    let replace = replace_rule(world);
    begin_transfer_replacing(world, player, dest, TransferReason::DungeonEnter, replace)?;

    world.entity_mut(player).insert(back);
    if let Some(mut instance) = world.get_mut::<DungeonScene>(scene)
        && !instance.players.contains(&uid)
    {
        instance.players.push(uid);
        // A rejoin starts alive; `used` stays, the revive pool is shared.
        if let Some(state) = instance.revive.get_mut(&uid) {
            state.dead_since = None;
        }
    }

    Ok(())
}

/// For world-group's challenge rules.
///
/// The row's name as is, unknown types included.
fn put_dungeon_type(world: &mut World, scene: Entity, id: DungeonId) {
    let data = world.resource::<GameData>().0.clone();
    if let Some(row) = data.dungeon().dungeons.get(id) {
        let kind = SceneDungeonType(Arc::from(row.dungeon_type.as_str()));
        world.entity_mut(scene).insert(kind);
    }
}

/// A scene point's way out becomes the run's and the owner's logout spot.
pub fn set_exit_point(
    world: &mut World,
    player: Entity,
    dungeon_id: DungeonId,
    exit: (SceneId, PointId),
) -> Result<(), DungeonError> {
    let running = dungeon_of(world, player)
        .and_then(|scene| world.get::<DungeonScene>(scene))
        .map(|instance| instance.def.id);
    if running != Some(dungeon_id) {
        return Err(DungeonError::NotInDungeon);
    }

    let back = return_point(world, player, Some(exit))
        .map_err(|retcode| DungeonError::Refused(dungeon_id, retcode))?;
    world.entity_mut(player).insert(back);
    save_return_point(world, player, back);

    Ok(())
}

/// A guest keeps the saved spot it had in its own world.
pub(crate) fn save_return_point(world: &mut World, player: Entity, back: ReturnPoint) {
    let owner = world.resource::<WorldOwner>().uid;
    if world.get::<PlayerUid>(player).map(|uid| uid.0) != Some(owner) {
        return;
    }
    set_return_location(world, player, back.scene_id, back.pos, back.rot);
}

/// The way out the player has already, when the entrance is itself in a dungeon.
fn kept_way_out(
    world: &World,
    player: Entity,
    entry_point: Option<(SceneId, PointId)>,
) -> Option<ReturnPoint> {
    let is_inside = entry_point.is_some_and(|(scene_id, _)| is_dungeon_scene(world, scene_id));

    world
        .get::<ReturnPoint>(player)
        .copied()
        .filter(|_| is_inside)
}

/// The entrance's way out when given, else where the player stands.
fn return_point(
    world: &World,
    player: Entity,
    entry_point: Option<(SceneId, PointId)>,
) -> Result<ReturnPoint, Retcode> {
    if let Some((scene_id, point_id)) = entry_point {
        let data = &world.resource::<GameData>().0;
        let (pos, rot) = data
            .scene()
            .points
            .get(&scene_id)
            .and_then(|points| points.way_out(point_id))
            .ok_or(Retcode::NOT_FOUND_CONFIG)?;

        return Ok(ReturnPoint { scene_id, pos, rot });
    }

    let scene_id = world
        .get::<ScenePresence>(player)
        .ok_or(Retcode::CUR_SCENE_IS_NULL)?
        .scene_id;
    let location = world
        .get::<PlayerLocation>(player)
        .copied()
        .unwrap_or_default();

    Ok(ReturnPoint {
        scene_id,
        pos: location.last_valid_pos,
        rot: location.last_valid_rot,
    })
}

/// A scene this call spawned for nobody goes again, like any unused scene.
fn drop_unused(world: &mut World, scene: Entity) {
    let Some(scene_id) = world
        .get::<DungeonScene>(scene)
        .map(|instance| instance.def.scene_id)
    else {
        return;
    };

    let mut entering = world.query::<&Entering>();
    let heading = entering
        .iter(world)
        .any(|entering| entering.dest.scene_id == scene_id);
    if heading || !players_in_scene(world, scene).is_empty() {
        keep_dropped_level_configs(world, scene);
        world
            .entity_mut(scene)
            .remove::<(DungeonScene, SceneDungeonType)>();
        return;
    }

    despawn_scene(world, scene);
}

/// A lone run only settles unless immediate or a tower exit.
pub(crate) fn quit_request(
    world: &mut World,
    player: Entity,
    departure: Departure,
    reason: QuitReason,
) -> Result<(), DungeonError> {
    let Some(scene) = dungeon_of(world, player) else {
        return leave_bare_dungeon_scene(world, player);
    };

    // `is_temp_leave_tower` is read only for a player's own exit, not a give up.
    let leaves_tower = reason == QuitReason::Client && world.get::<TowerRun>(scene).is_some();
    if departure == Departure::AfterSettle
        && !leaves_tower
        && settle_lone_run(world, player, scene, reason)
    {
        return Ok(());
    }

    quit(world, player, reason)
}

/// A dungeon scene entered with no run, by a GM teleport, still has a way out.
fn leave_bare_dungeon_scene(world: &mut World, player: Entity) -> Result<(), DungeonError> {
    let in_dungeon_scene = world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| presence.kind == SceneKind::Dungeon);
    if !in_dungeon_scene {
        return Err(DungeonError::NotInDungeon);
    }

    let back = world.get::<ReturnPoint>(player).copied();
    begin_transfer(world, player, way_out(back), TransferReason::DungeonQuit)
        .map_err(|retcode| DungeonError::Refused(DungeonId(0), retcode))?;
    world.entity_mut(player).remove::<ReturnPoint>();

    Ok(())
}

/// The entrance a quit returns to, else scene 3's born point.
fn way_out(back: Option<ReturnPoint>) -> TransferDest {
    match back {
        Some(back) => TransferDest::Pos {
            scene_id: back.scene_id,
            pos: back.pos,
            rot: Some(back.rot),
        },
        None => TransferDest::Born { scene_id: FALLBACK_SCENE },
    }
}

/// A lone player leaving a running instance settles it first: a cancel, or a fail on giving up.
pub fn quit(world: &mut World, player: Entity, reason: QuitReason) -> Result<(), DungeonError> {
    let (scene, left) = leaving(world, player, reason)?;
    let jump = world
        .get::<DungeonScene>(scene)
        .and_then(|instance| pass_jump(instance).map(Jump::to_born).or(instance.quit_to));
    let has_left = is_on_the_way_out(world, player);
    let headed_for = entering_instance(world, player).map(|next| next.def.id);
    // The map may send the point before the quit, and a jump dungeon would replace that entry.
    if has_left && (jump.is_none() || jump.map(|jump| jump.dungeon_id) != headed_for) {
        return Err(DungeonError::Refused(left.dungeon_id, Retcode::IN_TRANSFER));
    }

    settle_lone_run(world, player, scene, reason);

    if let Some(jump) = jump {
        jump_on(world, player, left.uid, scene, jump)?;
        if !has_left {
            emit(world, left);
        }
        return Ok(());
    }

    let (uid, id) = (left.uid, left.dungeon_id);
    let back = world.get::<ReturnPoint>(player).copied();
    if back.is_none() {
        warn!("{uid} quits dungeon {id} without a return point, sent to the born point");
    }

    begin_transfer(world, player, way_out(back), TransferReason::DungeonQuit)
        .map_err(|retcode| DungeonError::Refused(id, retcode))?;
    depart(world, player, scene, left);

    Ok(())
}

/// The run `player` stands in, and the `DungeonLeft` its leaving raises.
fn leaving(
    world: &World,
    player: Entity,
    reason: QuitReason,
) -> Result<(Entity, DungeonLeft), DungeonError> {
    let scene = dungeon_of(world, player).ok_or(DungeonError::NotInDungeon)?;
    let uid = world
        .get::<PlayerUid>(player)
        .ok_or(DungeonError::NotInDungeon)?
        .0;
    let dungeon_id = world
        .get::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?
        .def
        .id;
    let left = DungeonLeft { uid, dungeon_id, reason };

    Ok((scene, left))
}

/// Off the run once the transfer started.
///
/// `DungeonLeft` runs the game's leave flows.
fn depart(world: &mut World, player: Entity, scene: Entity, left: DungeonLeft) {
    world.entity_mut(player).remove::<ReturnPoint>();
    if let Some(mut instance) = world.get_mut::<DungeonScene>(scene) {
        instance.players.retain(|other| *other != left.uid);
    }
    emit(world, left);
}

/// Alone in a run with no result yet.
pub fn in_lone_run(world: &World, player: Entity) -> bool {
    dungeon_of(world, player).is_some_and(|scene| lone_run(world, player, scene))
}

/// A teleport out: a lone run settles `Cancel`, every run skips its pass jump and `quit_to`.
///
/// The client's map sends a quit along with it, whose transfer this one replaces.
pub fn leave_to(
    world: &mut World,
    player: Entity,
    dest: TransferDest,
    reason: TransferReason,
) -> Result<(), DungeonError> {
    let (scene, left) = leaving(world, player, QuitReason::Transfer)?;
    if is_on_the_way_out(world, player) {
        return change_way_out(world, player, left.uid, dest, reason)
            .map_err(|retcode| DungeonError::Refused(left.dungeon_id, retcode));
    }

    begin_transfer(world, player, dest, reason)
        .map_err(|retcode| DungeonError::Refused(left.dungeon_id, retcode))?;

    // Settled once the transfer started, so a refused one leaves the run going.
    settle_lone_run(world, player, scene, QuitReason::Transfer);
    depart(world, player, scene, left);

    Ok(())
}

/// Off the run it still stands in: a quit started, and the client is yet to answer it.
///
/// A lounge's act entered with `enter_from` is no way out, as every quit comes back.
pub fn is_on_the_way_out(world: &World, player: Entity) -> bool {
    let Some(uid) = world.get::<PlayerUid>(player) else {
        return false;
    };
    if world.get::<Entering>(player).is_none() {
        return false;
    }
    let next = entering_instance(world, player);
    let goes_deeper = next.is_some_and(|next| next.quit_to.is_some());
    let instance = dungeon_of(world, player).and_then(|scene| world.get::<DungeonScene>(scene));

    !goes_deeper && instance.is_some_and(|instance| !instance.players.contains(&uid.0))
}

/// The run of the dungeon the client is yet to arrive in.
fn entering_instance(world: &World, player: Entity) -> Option<&DungeonScene> {
    let entering = world.get::<Entering>(player)?;
    let scene = scene_entity(world, entering.dest.scene_id)?;

    world.get::<DungeonScene>(scene)
}

/// The quit has settled the run and raised `DungeonLeft`, so only the transfer changes.
fn change_way_out(
    world: &mut World,
    player: Entity,
    uid: Uid,
    dest: TransferDest,
    reason: TransferReason,
) -> Result<(), Retcode> {
    // Off a jump dungeon first: the replaced entry's scene despawns with whom it lists.
    let next_run = world
        .get::<Entering>(player)
        .and_then(|entering| scene_entity(world, entering.dest.scene_id))
        .filter(|scene| world.get::<DungeonScene>(*scene).is_some());
    if let Some(mut next) = next_run.and_then(|scene| world.get_mut::<DungeonScene>(scene)) {
        next.players.retain(|other| *other != uid);
    }

    let replace = replace_rule(world);
    if let Err(retcode) = begin_transfer_replacing(world, player, dest, reason, replace) {
        if let Some(mut next) = next_run.and_then(|scene| world.get_mut::<DungeonScene>(scene)) {
            next.players.push(uid);
        }
        return Err(retcode);
    }
    world.entity_mut(player).remove::<ReturnPoint>();

    Ok(())
}

fn lone_run(world: &World, player: Entity, scene: Entity) -> bool {
    let Some(uid) = world.get::<PlayerUid>(player) else {
        return false;
    };
    world.get::<DungeonScene>(scene).is_some_and(|instance| {
        instance.phase == DungeonPhase::Running && instance.players == [uid.0]
    })
}

fn settle_lone_run(world: &mut World, player: Entity, scene: Entity, reason: QuitReason) -> bool {
    if !lone_run(world, player, scene) {
        return false;
    }

    let (outcome, by_quit) = match reason {
        QuitReason::DieOption => (DungeonOutcome::Fail(FailReason::Quit), false),
        QuitReason::Client
        | QuitReason::CountdownElapsed
        | QuitReason::Reset
        | QuitReason::AllDied
        | QuitReason::Transfer => (DungeonOutcome::Cancel, true),
    };

    settle_with(world, scene, outcome, by_quit, raise);

    true
}

/// A won single-player run moves on to the row's `passJumpDungeon`.
fn pass_jump(instance: &DungeonScene) -> Option<DungeonId> {
    let won = matches!(
        instance.phase,
        DungeonPhase::Settled(DungeonOutcome::Success)
            | DungeonPhase::Closing(DungeonOutcome::Success)
    );
    let single = instance.def.involve == Involve::OnlySingle;

    instance.def.pass_jump.filter(|_| won && single)
}

/// Off the instance the player stands in and into `dungeon_id`, whose every quit comes back.
pub fn enter_from(
    world: &mut World,
    player: Entity,
    dungeon_id: DungeonId,
) -> Result<Entity, DungeonError> {
    let scene = dungeon_of(world, player).ok_or(DungeonError::NotInDungeon)?;
    let uid = world
        .get::<PlayerUid>(player)
        .ok_or(DungeonError::NotInDungeon)?
        .0;
    let left = world
        .get::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?
        .def
        .id;

    let entered = jump_on(world, player, uid, scene, Jump::to_born(dungeon_id))?;
    if let Some(mut instance) = world.get_mut::<DungeonScene>(entered) {
        instance.quit_to = Some(Jump::to_born(left));
    }

    Ok(entered)
}

/// Off the instance the player stands in and into the next one, as a quest leads through several.
///
/// The way out is the new entrance, or stays the first one when the new one is in a dungeon.
///
/// With an exit beside an entrance of the dungeon left, every quit comes back there instead.
pub fn enter_onward(world: &mut World, player: Entity, jump: Jump) -> Result<Entity, DungeonError> {
    let (scene, left) = leaving(world, player, QuitReason::Transfer)?;
    let way_back = way_back(world, scene, jump.entry_point);
    let entered = jump_on(world, player, left.uid, scene, jump)?;
    if way_back.is_some()
        && let Some(mut instance) = world.get_mut::<DungeonScene>(entered)
    {
        instance.quit_to = way_back;
    }
    emit(world, left);

    Ok(entered)
}

/// Back into the dungeon of `scene`, at the exit beside one of its own entrances.
fn way_back(world: &World, scene: Entity, entrance: Option<(SceneId, PointId)>) -> Option<Jump> {
    let (scene_id, point_id) = entrance?;
    let left = &world.get::<DungeonScene>(scene)?.def;
    if left.scene_id != scene_id {
        return None;
    }

    let data = &world.resource::<GameData>().0;
    let points = data.scene().points.get(&scene_id)?;
    let exit = points.exit_beside(point_id)?;

    Some(Jump {
        dungeon_id: left.id,
        arrival: Some(exit.arrival()),
        entry_point: None,
    })
}

/// The way back into `dungeon_id`, when the player's run was entered from inside it.
///
/// A second press of a page's button finds the run on its way, the one it was pressed in gone.
pub fn way_back_into(world: &World, player: Entity, dungeon_id: DungeonId) -> Option<Jump> {
    let run = dungeon_of(world, player)
        .and_then(|scene| world.get::<DungeonScene>(scene))
        .or_else(|| entering_instance(world, player))?;

    run.quit_to.filter(|back| back.dungeon_id == dungeon_id)
}

/// The next dungeon, entered from inside another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jump {
    pub dungeon_id: DungeonId,
    /// Position and rotation to arrive at, else the scene's born point.
    pub arrival: Option<(Vec3, Vec3)>,
    /// The entrance asked at.
    pub entry_point: Option<(SceneId, PointId)>,
}

impl Jump {
    fn to_born(dungeon_id: DungeonId) -> Self {
        Self { dungeon_id, arrival: None, entry_point: None }
    }
}

/// Off the old instance first.
///
/// A refused entry puts them back so the countdown still moves them.
fn jump_on(
    world: &mut World,
    player: Entity,
    uid: Uid,
    scene: Entity,
    jump: Jump,
) -> Result<Entity, DungeonError> {
    let new_entrance = jump
        .entry_point
        .filter(|(scene_id, _)| !is_dungeon_scene(world, *scene_id));
    let first_entrance = world
        .get::<DungeonScene>(scene)
        .and_then(|instance| instance.entry_point);
    let back = world
        .get::<ReturnPoint>(player)
        .copied()
        .filter(|_| new_entrance.is_none());
    if let Some(mut instance) = world.get_mut::<DungeonScene>(scene) {
        instance.players.retain(|other| *other != uid);
    }

    debug!("{uid} enters dungeon {} from another", jump.dungeon_id);
    let plan = EnterPlan {
        dungeon_id: jump.dungeon_id,
        entry_point: new_entrance.or(first_entrance),
        arrival: jump.arrival,
        players: vec![player],
    };

    let entered = match enter(world, plan) {
        Ok(entered) => entered,
        Err(error) => {
            if let Some(mut instance) = world.get_mut::<DungeonScene>(scene)
                && !instance.players.contains(&uid)
            {
                instance.players.push(uid);
            }
            return Err(error);
        }
    };

    // With no entry point `enter` aims it at the old dungeon; the first entrance must stay.
    if let Some(back) = back {
        world.entity_mut(player).insert(back);
    }

    Ok(entered)
}

/// The restart's world checks, then the instance resets on its scene.
pub fn restart(
    world: &mut World,
    player: Entity,
    reason: RestartReason,
) -> Result<Entity, DungeonError> {
    let scene = check_restart(world, player, reason)?;
    let instance = world
        .get::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?;
    let (id, scene_id) = (instance.def.id, instance.def.scene_id);
    let (players, at) = (instance.players.clone(), start_arrival(world, scene));
    let anew = reason != RestartReason::Reenter && instance.def.kind.retries_anew();
    // In place the client keeps the lost run's team entity with its values and modifiers.
    let begin = if anew {
        begin_transfer_anew
    } else {
        begin_transfer
    };

    if anew {
        world.entity_mut(scene).insert(AwaitsArrival);
    }
    reset(world, scene);
    if anew {
        // The groups that put them back load too late for the entry notify.
        take_instance_tags(world, scene_id);
    }

    let mut is_anyone_coming = false;
    for uid in players {
        let Some(member) = world.resource::<PlayerIndex>().get(uid) else {
            continue;
        };

        let dest = TransferDest::Dungeon { scene_id, dungeon_id: id, at };

        match begin(world, member, dest, TransferReason::DungeonEnter) {
            Ok(_) => is_anyone_coming = true,
            Err(retcode) => {
                warn!("{uid} is not moved by the restart of dungeon {id}: {retcode:?}");
            }
        }
    }

    if !is_anyone_coming {
        world.entity_mut(scene).remove::<AwaitsArrival>();
    }

    Ok(scene)
}

/// The restart's world checks alone.
///
/// The dungeon scene on success.
pub(crate) fn check_restart(
    world: &World,
    player: Entity,
    reason: RestartReason,
) -> Result<Entity, DungeonError> {
    let scene = dungeon_of(world, player).ok_or(DungeonError::NotInDungeon)?;
    let instance = world
        .get::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?;
    may_restart(world, player, instance, reason)
        .map_err(|retcode| DungeonError::Refused(instance.def.id, retcode))?;

    Ok(scene)
}

fn may_restart(
    world: &World,
    player: Entity,
    instance: &DungeonScene,
    reason: RestartReason,
) -> Result<(), Retcode> {
    if matches!(instance.phase, DungeonPhase::Closing(_)) {
        return Err(Retcode::DUNGEON_IN_FORCE_QUIT);
    }

    let owner = world.resource::<WorldOwner>().uid;
    if world.get::<PlayerUid>(player).map(|uid| uid.0) != Some(owner) {
        return Err(Retcode::FAIL);
    }

    match reason {
        RestartReason::DailyRestart => {
            let daily = matches!(
                instance.def.kind,
                DungeonKind::DailyFight
                    | DungeonKind::BlitzRush
                    | DungeonKind::MiniEldritch
                    | DungeonKind::SummerV2
                    | DungeonKind::WindField
            );
            let succeeded = instance.phase == DungeonPhase::Settled(DungeonOutcome::Success);
            let forbidden =
                instance.def.forbid_restart && world.resource::<DungeonConfig>().forbid_restart;

            if !daily || !succeeded || forbidden {
                return Err(Retcode::FAIL);
            }
        }
        RestartReason::DieRetry => may_replay(world, instance)?,
        // These restart through their activity, which a reset in place would skip.
        RestartReason::Reenter if instance.def.kind.is_special_replay() => {
            return Err(Retcode::FAIL);
        }
        RestartReason::Reenter => {}
    }

    // Checked before the reset, which would leave the run created with nobody arriving.
    let index = world.resource::<PlayerIndex>();
    for member in instance.players.iter().filter_map(|uid| index.get(*uid)) {
        can_transfer(world, member)?;
    }

    Ok(())
}

/// The replay checks after the leader's.
fn may_replay(world: &World, instance: &DungeonScene) -> Result<(), Retcode> {
    if instance.def.kind.is_special_replay() {
        return Err(Retcode::FAIL);
    }

    if instance.multi_player && revives_left(instance) > 0 {
        return Err(Retcode::DUNGEON_REPLAY_HAS_REVIVE_COUNT);
    }

    let all_dead = instance.players.iter().all(|uid| {
        world
            .resource::<PlayerIndex>()
            .get(*uid)
            .is_some_and(|member| all_avatars_dead(world, member))
    });

    if !all_dead {
        return Err(Retcode::DUNGEON_REPLAY_NEED_ALL_PLAYER_DIE);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use open_shen_proto::game::PlayerEnterSceneNotify;
    use open_shen_world_scene::enter::{EnterState, jump_in_place};
    use open_shen_world_scene::info::InfoHooks;
    use open_shen_world_scene::movement::location::SavedPresence;
    use open_shen_world_scene::scene::level_config::LevelConfigs;

    use super::*;
    use crate::config::DungeonConfig;
    use crate::enter::candidate::CandidateChecks;
    use crate::events::DungeonStarted;
    use crate::instance::pass::PassInput;
    use crate::settle::{DungeonSettled, settle};
    use crate::testing::*;

    #[derive(Resource, Default)]
    struct LevelConfigChanges(u32);

    fn count_level_config_change(world: &mut World, _: Entity) {
        world.resource_mut::<LevelConfigChanges>().0 += 1;
    }

    /// `dungeon` created again on the scene a refused `LEVELLED` entry left behind.
    fn recreate_on_kept_scene(harness: &mut Harness, dungeon: DungeonId) -> Vec<String> {
        harness.enter(OWNER, LEVELLED);
        let scene = harness.dungeon_scene().unwrap();
        drop_unused(&mut harness.world, scene);
        let world = &mut harness.world;
        world.init_resource::<LevelConfigChanges>();
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.level_configs_changed.push(count_level_config_change);

        let def = DungeonDef::resolve(world.resource::<GameData>(), dungeon).unwrap();
        create(world, scene, def, OWNER, None);

        world.get::<LevelConfigs>(scene).unwrap().0.clone()
    }

    fn plan(harness: &Harness, dungeon_id: DungeonId) -> EnterPlan {
        EnterPlan {
            dungeon_id,
            entry_point: Some((BIG_WORLD, ENTRANCE)),
            arrival: None,
            players: vec![harness.player(OWNER)],
        }
    }

    #[test]
    fn an_entry_with_an_arrival_lands_there() {
        let mut harness = Harness::new();
        let at = (Vec3::new(30.0, 1.0, 30.0), Vec3::new(0.0, 90.0, 0.0));
        let plan = EnterPlan { arrival: Some(at), ..plan(&harness, FIGHT) };

        enter(&mut harness.world, plan).unwrap();

        let dest = harness.entering(OWNER).unwrap().dest;
        assert_eq!(
            (dest.scene_id, dest.pos, dest.rot),
            (DUNGEON_SCENE, at.0, at.1)
        );
    }

    #[test]
    fn an_unanswered_jump_in_place_does_not_hold_off_a_dungeon_entry() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);
        let jumped = jump_in_place(&mut harness.world, player).unwrap().unwrap();
        let plan = plan(&harness, FIGHT);

        enter(&mut harness.world, plan).unwrap();

        let entering = harness.entering(OWNER).unwrap();
        assert_ne!(entering.token, jumped);
        assert_eq!(entering.dest.scene_id, DUNGEON_SCENE);
        harness.settle();
        harness.arrive(OWNER);
        assert_eq!(harness.instance().players, [OWNER]);
    }

    /// A dungeon entry while a jump in place sits at `state`.
    fn enter_past_a_jump(state: EnterState, refuse_unfinished_entry: bool) -> Retcode {
        let mut harness = Harness::new();
        let config = DungeonConfig {
            refuse_unfinished_entry,
            ..DungeonConfig::default()
        };
        harness.world.insert_resource(config);
        let player = harness.player(OWNER);
        jump_in_place(&mut harness.world, player).unwrap();
        harness.world.get_mut::<Entering>(player).unwrap().state = state;
        let plan = plan(&harness, FIGHT);

        code_of(enter(&mut harness.world, plan))
    }

    #[test]
    fn an_unfinished_jump_in_place_is_replaced_by_a_dungeon_entry_as_official() {
        assert_eq!(enter_past_a_jump(EnterState::Done, false), Retcode::SUCC);
        assert_eq!(enter_past_a_jump(EnterState::Ready, false), Retcode::SUCC);
    }

    #[test]
    fn the_strict_switch_refuses_a_dungeon_entry_past_an_answered_jump() {
        assert_eq!(
            enter_past_a_jump(EnterState::Done, true),
            Retcode::IN_TRANSFER
        );
        assert_eq!(
            enter_past_a_jump(EnterState::Ready, true),
            Retcode::IN_TRANSFER
        );
    }

    #[test]
    fn a_teleport_inside_the_dungeon_keeps_its_dungeon_id_in_the_enter_notify() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        let teleport = TransferDest::Pos {
            scene_id: DUNGEON_SCENE,
            pos: Vec3::new(30.0, 1.0, 30.0),
            rot: None,
        };

        begin_transfer(&mut harness.world, player, teleport, TransferReason::Gm).unwrap();

        let dungeon_ids: Vec<u32> = harness
            .sent::<PlayerEnterSceneNotify>()
            .into_iter()
            .filter(|(_, notify)| notify.scene_id == DUNGEON_SCENE.0)
            .map(|(_, notify)| notify.dungeon_id)
            .collect();
        assert_eq!(dungeon_ids, [FIGHT.0, FIGHT.0]);
    }

    #[test]
    fn an_entry_point_with_tran_pos_sets_the_return_location() {
        let mut harness = Harness::new();

        harness.enter(OWNER, FIGHT);

        let player = harness.player(OWNER);
        let back = harness.world.get::<ReturnPoint>(player).copied().unwrap();
        assert_eq!((back.scene_id, back.pos), (BIG_WORLD, ENTRANCE_TRAN_POS));
        let saved = harness.world.get::<SavedPresence>(player).copied().unwrap();
        assert_eq!(saved.prev_scene, Some(BIG_WORLD));
        assert_eq!(saved.prev_pos, ENTRANCE_TRAN_POS);
        assert!(saved.resume_at_prev);
    }

    #[test]
    fn enter_puts_the_dungeon_type_on_the_scene() {
        let mut harness = Harness::new();

        let scene = harness.enter(OWNER, DAILY);

        let kind = harness.world.get::<SceneDungeonType>(scene).cloned();
        assert_eq!(kind, Some(SceneDungeonType("DUNGEON_DAILY_FIGHT".into())));
    }

    #[test]
    fn a_set_exit_point_is_where_the_quit_goes() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);

        set_exit_point(
            &mut harness.world,
            player,
            FIGHT,
            (DUNGEON_SCENE, SLIP_POINT),
        )
        .unwrap();
        quit(&mut harness.world, player, QuitReason::Client).unwrap();

        let dest = harness.entering(OWNER).unwrap().dest;
        assert_eq!((dest.scene_id, dest.pos), (DUNGEON_SCENE, SLIP_TRAN_POS));
    }

    #[test]
    fn a_set_exit_point_is_where_a_logout_in_the_run_comes_back() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);

        set_exit_point(
            &mut harness.world,
            player,
            FIGHT,
            (DUNGEON_SCENE, SLIP_POINT),
        )
        .unwrap();

        let saved = harness.world.get::<SavedPresence>(player).copied().unwrap();
        assert_eq!(
            (saved.prev_scene, saved.prev_pos),
            (Some(DUNGEON_SCENE), SLIP_TRAN_POS)
        );
    }

    fn own_world_spot() -> SavedPresence {
        SavedPresence {
            cur_scene: Some(SECOND_SCENE),
            prev_scene: Some(BIG_WORLD),
            prev_pos: Vec3::new(1.0, 2.0, 3.0),
            prev_rot: Vec3::new(0.0, 45.0, 0.0),
            resume_at_prev: false,
        }
    }

    #[test]
    fn a_guest_entering_the_hosts_dungeon_keeps_its_own_worlds_saved_spot() {
        let mut harness = Harness::new();
        let guest = harness.add_guest();
        harness.world.entity_mut(guest).insert(own_world_spot());

        harness.enter_together(&[OWNER, GUEST], COOP);

        let back = harness.world.get::<ReturnPoint>(guest).copied().unwrap();
        let saved = harness.world.get::<SavedPresence>(guest).copied();
        assert_eq!((back.scene_id, back.pos), (BIG_WORLD, ENTRANCE_TRAN_POS));
        assert_eq!(saved, Some(own_world_spot()));
    }

    #[test]
    fn the_owners_spot_is_saved_when_a_guest_seat_created_the_copy() {
        let mut harness = Harness::new();
        let guest = harness.add_guest();
        let plan = EnterPlan { players: vec![guest], ..plan(&harness, DAILY) };
        enter_led(&mut harness.world, plan, EntryLead::AnyPlayer).unwrap();
        harness.arrive(GUEST);

        harness.enter(OWNER, DAILY);

        let owner = harness.player(OWNER);
        let saved = harness.world.get::<SavedPresence>(owner).copied().unwrap();
        assert_eq!(saved.prev_scene, Some(BIG_WORLD));
        assert_eq!(saved.prev_pos, ENTRANCE_TRAN_POS);
        assert!(saved.resume_at_prev);
    }

    #[test]
    fn a_guests_exit_point_moves_its_quit_but_not_its_own_worlds_saved_spot() {
        let mut harness = Harness::new();
        let guest = harness.add_guest();
        harness.enter_together(&[OWNER, GUEST], COOP);
        harness.world.entity_mut(guest).insert(own_world_spot());

        let exit = (DUNGEON_SCENE, SLIP_POINT);
        set_exit_point(&mut harness.world, guest, COOP, exit).unwrap();

        let back = harness.world.get::<ReturnPoint>(guest).copied().unwrap();
        let saved = harness.world.get::<SavedPresence>(guest).copied();
        assert_eq!((back.scene_id, back.pos), (DUNGEON_SCENE, SLIP_TRAN_POS));
        assert_eq!(saved, Some(own_world_spot()));
    }

    #[test]
    fn a_quit_takes_the_set_exit_point_with_it() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        let exit = (DUNGEON_SCENE, SLIP_POINT);
        set_exit_point(&mut harness.world, player, FIGHT, exit).unwrap();

        quit(&mut harness.world, player, QuitReason::Client).unwrap();

        assert!(harness.world.get::<ReturnPoint>(player).is_none());
    }

    #[test]
    fn an_exit_point_for_another_dungeon_or_an_unknown_point_is_refused() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);

        let other = set_exit_point(&mut harness.world, player, DAILY, (BIG_WORLD, ENTRANCE));
        let unknown = set_exit_point(&mut harness.world, player, FIGHT, (BIG_WORLD, WAY_POINT));

        assert!(matches!(other, Err(DungeonError::NotInDungeon)));
        assert!(matches!(
            unknown,
            Err(DungeonError::Refused(FIGHT, Retcode::NOT_FOUND_CONFIG))
        ));
        let back = harness.world.get::<ReturnPoint>(player).copied().unwrap();
        assert_eq!((back.scene_id, back.pos), (BIG_WORLD, ENTRANCE_TRAN_POS));
    }

    #[test]
    fn quit_goes_back_to_the_return_point() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);

        quit(&mut harness.world, player, QuitReason::Client).unwrap();

        let entering = harness.entering(OWNER).unwrap();
        assert_eq!(entering.dest.scene_id, BIG_WORLD);
        assert_eq!(entering.dest.pos, ENTRANCE_TRAN_POS);
        assert!(harness.world.get::<ReturnPoint>(player).is_none());
    }

    #[test]
    fn a_won_run_with_a_pass_jump_moves_on_to_the_jump_dungeon() {
        let mut harness = Harness::new();
        harness.enter(OWNER, JUMP);
        pass(&mut harness);

        harness.advance(Duration::from_secs(10));

        let entering = harness.entering(OWNER).unwrap();
        assert_eq!(entering.dest.scene_id, SECOND_SCENE);
        assert_eq!(entering.reason, TransferReason::DungeonEnter);
        assert_eq!(harness.events::<DungeonLeft>()[0].dungeon_id, JUMP);

        harness.arrive(OWNER);

        let scene = scene_entity(&harness.world, SECOND_SCENE).unwrap();
        let instance = harness.world.get::<DungeonScene>(scene).unwrap();
        assert_eq!(
            (instance.def.id, instance.players.clone()),
            (REVISED, vec![OWNER])
        );
        let player = harness.player(OWNER);
        let back = harness.world.get::<ReturnPoint>(player).copied().unwrap();
        assert_eq!((back.scene_id, back.pos), (BIG_WORLD, ENTRANCE_TRAN_POS));
    }

    #[test]
    fn a_failed_run_with_a_pass_jump_returns_to_the_entrance() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, JUMP);
        let failed = DungeonOutcome::Fail(FailReason::Script);
        settle(&mut harness.world, scene, failed);
        harness.settle();

        harness.advance(Duration::from_secs(20));

        let dest = harness.entering(OWNER).unwrap().dest;
        assert_eq!((dest.scene_id, dest.pos), (BIG_WORLD, ENTRANCE_TRAN_POS));
    }

    #[test]
    fn a_client_quit_after_a_win_moves_on_to_the_jump_dungeon() {
        let mut harness = Harness::new();
        harness.enter(OWNER, JUMP);
        pass(&mut harness);
        let player = harness.player(OWNER);
        let won = DungeonPhase::Settled(DungeonOutcome::Success);
        assert_eq!(harness.instance().phase, won);

        quit(&mut harness.world, player, QuitReason::Client).unwrap();

        let entering = harness.entering(OWNER).unwrap();
        assert_eq!(entering.dest.scene_id, SECOND_SCENE);
        assert_eq!(entering.reason, TransferReason::DungeonEnter);
    }

    #[test]
    fn a_multi_player_row_with_a_pass_jump_returns_to_the_entrance() {
        let mut harness = Harness::new();
        harness.enter(OWNER, TEAM_JUMP);
        pass(&mut harness);

        harness.advance(Duration::from_secs(10));

        let dest = harness.entering(OWNER).unwrap().dest;
        assert_eq!((dest.scene_id, dest.pos), (BIG_WORLD, ENTRANCE_TRAN_POS));
    }

    #[test]
    fn a_jump_without_an_entry_point_keeps_the_first_return_point() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);
        let stood = Vec3::new(7.0, 0.0, 9.0);
        harness
            .world
            .get_mut::<PlayerLocation>(player)
            .unwrap()
            .last_valid_pos = stood;
        let plan = EnterPlan { entry_point: None, ..plan(&harness, JUMP) };
        enter(&mut harness.world, plan).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        pass(&mut harness);

        harness.advance(Duration::from_secs(10));
        harness.arrive(OWNER);

        let back = harness.world.get::<ReturnPoint>(player).copied().unwrap();
        assert_eq!((back.scene_id, back.pos), (BIG_WORLD, stood));
    }

    /// A passed jump dungeon whose player stands in a GM teleport the client has readied.
    fn ready_teleport_in_a_jump(refuse_unfinished_entry: bool) -> (Harness, Entity) {
        let mut harness = Harness::new();
        let config = DungeonConfig {
            refuse_unfinished_entry,
            ..DungeonConfig::default()
        };
        harness.world.insert_resource(config);
        harness.enter(OWNER, JUMP);
        pass(&mut harness);
        let player = harness.player(OWNER);
        let teleport = TransferDest::Pos {
            scene_id: DUNGEON_SCENE,
            pos: Vec3::new(30.0, 1.0, 30.0),
            rot: None,
        };

        begin_transfer(&mut harness.world, player, teleport, TransferReason::Gm).unwrap();
        harness.world.get_mut::<Entering>(player).unwrap().state = EnterState::Ready;

        (harness, player)
    }

    #[test]
    fn a_jump_replaces_a_ready_teleport_and_moves_the_player_to_one_instance() {
        let (mut harness, player) = ready_teleport_in_a_jump(false);

        quit(&mut harness.world, player, QuitReason::Client).unwrap();

        assert_eq!(harness.entering(OWNER).unwrap().dest.scene_id, SECOND_SCENE);
        let mut runs = harness.world.query::<&DungeonScene>();
        let holding = runs
            .iter(&harness.world)
            .filter(|run| run.players.contains(&OWNER))
            .count();
        assert_eq!(holding, 1);
    }

    #[test]
    fn a_refused_jump_keeps_the_player_on_the_old_instance() {
        let (mut harness, player) = ready_teleport_in_a_jump(true);

        let refused = quit(&mut harness.world, player, QuitReason::Client);

        assert_eq!(code_of(refused), Retcode::IN_TRANSFER);
        assert_eq!(harness.instance().players, [OWNER]);

        // Back to unanswered, so `arrive` runs the handshake from its first step.
        harness.world.get_mut::<Entering>(player).unwrap().state = EnterState::Notified;
        harness.arrive(OWNER);
        harness.advance(Duration::from_secs(10));

        assert_eq!(harness.entering(OWNER).unwrap().dest.scene_id, SECOND_SCENE);
    }

    #[test]
    fn a_dungeon_entered_from_another_comes_back_to_it_on_quit() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);

        enter_from(&mut harness.world, player, REVISED).unwrap();

        assert!(harness.instance().players.is_empty());
        harness.settle();
        harness.arrive(OWNER);
        let back = harness.world.get::<ReturnPoint>(player).copied().unwrap();
        assert_eq!((back.scene_id, back.pos), (BIG_WORLD, ENTRANCE_TRAN_POS));

        quit(&mut harness.world, player, QuitReason::Client).unwrap();
        harness.settle();
        harness.arrive(OWNER);

        assert_eq!(harness.instance().def.id, FIGHT);
        assert_eq!(harness.instance().players, [OWNER]);
        let back = harness.world.get::<ReturnPoint>(player).copied().unwrap();
        assert_eq!((back.scene_id, back.pos), (BIG_WORLD, ENTRANCE_TRAN_POS));
    }

    #[test]
    fn a_dungeon_entered_onward_lands_at_the_arrival_and_quits_to_the_first_entrance() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        let arrival = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 90.0, 0.0));
        let jump = Jump {
            dungeon_id: REVISED,
            arrival: Some(arrival),
            entry_point: Some((DUNGEON_SCENE, PointId(1))),
        };

        enter_onward(&mut harness.world, player, jump).unwrap();

        let dest = harness.entering(OWNER).unwrap().dest;
        assert_eq!((dest.pos, dest.rot), arrival);
        harness.settle();
        assert_eq!(harness.events::<DungeonLeft>()[0].dungeon_id, FIGHT);
        harness.arrive(OWNER);

        quit(&mut harness.world, player, QuitReason::Client).unwrap();

        let dest = harness.entering(OWNER).unwrap().dest;
        assert_eq!((dest.scene_id, dest.pos), (BIG_WORLD, ENTRANCE_TRAN_POS));
    }

    #[test]
    fn a_dungeon_entered_at_an_inner_entrance_quits_to_the_exit_beside_it() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        let jump = Jump {
            dungeon_id: REVISED,
            arrival: None,
            entry_point: Some((DUNGEON_SCENE, INNER_ENTRANCE)),
        };

        enter_onward(&mut harness.world, player, jump).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        quit(&mut harness.world, player, QuitReason::Client).unwrap();

        let dest = harness.entering(OWNER).unwrap().dest;
        assert_eq!((dest.scene_id, dest.pos), (DUNGEON_SCENE, INNER_EXIT_POS));
        harness.settle();
        harness.arrive(OWNER);
        assert_eq!(harness.instance().def.id, FIGHT);
        assert_eq!(harness.instance().players, [OWNER]);

        quit(&mut harness.world, player, QuitReason::Client).unwrap();

        let dest = harness.entering(OWNER).unwrap().dest;
        assert_eq!((dest.scene_id, dest.pos), (BIG_WORLD, ENTRANCE_TRAN_POS));
    }

    #[test]
    fn an_entrance_of_the_scene_just_left_for_a_new_run_is_no_way_out() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        let first = harness.world.get::<ReturnPoint>(player).copied();
        fresh::enter_again(&mut harness.world, player).unwrap();

        let plan = EnterPlan {
            entry_point: Some((DUNGEON_SCENE, INNER_ENTRANCE)),
            ..plan(&harness, FIGHT)
        };
        enter(&mut harness.world, plan).unwrap();

        assert_eq!(harness.world.get::<ReturnPoint>(player).copied(), first);
    }

    #[test]
    fn an_entrance_outside_becomes_the_way_out_of_a_dungeon_entered_onward() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        harness.world.entity_mut(player).insert(ReturnPoint {
            scene_id: BIG_WORLD,
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
        });
        let jump = Jump {
            dungeon_id: REVISED,
            arrival: None,
            entry_point: Some((BIG_WORLD, ENTRANCE)),
        };

        enter_onward(&mut harness.world, player, jump).unwrap();

        let back = harness.world.get::<ReturnPoint>(player).unwrap();
        assert_eq!((back.scene_id, back.pos), (BIG_WORLD, ENTRANCE_TRAN_POS));
    }

    #[test]
    fn a_refused_entry_from_a_dungeon_keeps_the_player_on_it() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);

        let refused = enter_from(&mut harness.world, player, DungeonId(999));

        assert!(refused.is_err());
        assert_eq!(harness.instance().players, [OWNER]);
        assert!(harness.entering(OWNER).is_none());
    }

    #[test]
    fn entering_from_a_dungeon_needs_one_to_stand_in() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);

        let refused = enter_from(&mut harness.world, player, FIGHT);

        assert!(matches!(refused, Err(DungeonError::NotInDungeon)));
        assert!(harness.dungeon_scene().is_none());
    }

    fn code(checked: Result<(), DungeonError>) -> Result<(), Retcode> {
        checked.map_err(|error| error.retcode())
    }

    fn code_of<T>(result: Result<T, DungeonError>) -> Retcode {
        result.map_or_else(|error| error.retcode(), |_| Retcode::SUCC)
    }

    fn pass(harness: &mut Harness) {
        let player = harness.player(OWNER);
        crate::pass_input(&mut harness.world, player, PassInput::QuestFinished(QUEST));
        harness.settle();
    }

    #[test]
    fn only_a_plot_dungeon_is_refused_to_the_host_in_co_op() {
        let mut harness = Harness::new();
        harness.add_guest();

        let fight = check_enter(&harness.world, &plan(&harness, FIGHT));
        let plot = check_enter(&harness.world, &plan(&harness, PLOT));
        let daily = check_enter(&harness.world, &plan(&harness, DAILY));

        assert_eq!(code(fight), Ok(()));
        assert_eq!(code(plot), Err(Retcode::DUNGEON_CANNOT_ENTER_PLOT_IN_MP));
        assert_eq!(code(daily), Ok(()));
    }

    fn co_op_switch(harness: &mut Harness, on: bool) {
        let config = DungeonConfig {
            single_only_in_co_op: on,
            ..DungeonConfig::default()
        };
        harness.world.insert_resource(config);
    }

    fn refuse_everyone(
        _: &World,
        _: Entity,
        _: DungeonId,
    ) -> Result<(), open_shen_proto::game::Retcode> {
        Err(open_shen_proto::game::Retcode(Retcode::ACTIVITY_CLOSE.0))
    }

    #[test]
    fn a_lone_entry_runs_the_activity_check_of_an_activity_kind_only() {
        let mut harness = Harness::new();
        let open = check_enter(&harness.world, &plan(&harness, CHESS));
        let mut checks = harness.world.resource_mut::<CandidateChecks>();
        checks.activity.push(refuse_everyone);

        let chess = check_enter(&harness.world, &plan(&harness, CHESS));
        let fight = check_enter(&harness.world, &plan(&harness, FIGHT));

        assert_eq!(code(open), Ok(()));
        assert_eq!(code(chess), Err(Retcode::ACTIVITY_CLOSE));
        assert_eq!(code(fight), Ok(()));
    }

    #[test]
    fn a_forbid_mp_dungeon_is_entered_in_co_op_while_the_switch_is_off() {
        let mut harness = Harness::new();
        harness.add_guest();
        co_op_switch(&mut harness, false);

        let activity = check_enter(&harness.world, &plan(&harness, THEATER));
        let plot = check_enter(&harness.world, &plan(&harness, PLOT_FORBIDDEN));

        assert_eq!(code(activity), Ok(()));
        assert_eq!(code(plot), Ok(()));
    }

    #[test]
    fn the_co_op_switch_refuses_both_forbid_mp_types_in_co_op_only() {
        let mut harness = Harness::new();
        co_op_switch(&mut harness, true);
        let alone =
            [THEATER, PLOT_FORBIDDEN].map(|id| check_enter(&harness.world, &plan(&harness, id)));
        harness.add_guest();

        let activity = check_enter(&harness.world, &plan(&harness, THEATER));
        let plot = check_enter(&harness.world, &plan(&harness, PLOT_FORBIDDEN));

        assert_eq!(alone.map(code), [Ok(()), Ok(())]);
        assert_eq!(code(activity), Err(Retcode::MP_IN_MP_MODE));
        assert_eq!(code(plot), Err(Retcode::DUNGEON_CANNOT_ENTER_PLOT_IN_MP));
    }

    #[test]
    fn the_co_op_switch_refuses_a_single_player_dungeon() {
        let mut harness = Harness::new();
        harness.add_guest();
        let config = DungeonConfig {
            single_only_in_co_op: true,
            ..DungeonConfig::default()
        };

        harness.world.insert_resource(config);

        let fight = check_enter(&harness.world, &plan(&harness, FIGHT));
        let daily = check_enter(&harness.world, &plan(&harness, DAILY));

        assert_eq!(code(fight), Err(Retcode::DUNGEON_ENTER_FAIL));
        assert_eq!(code(daily), Ok(()));
    }

    #[test]
    fn a_guest_cannot_enter_from_the_host_world() {
        let mut harness = Harness::new();
        let guest = harness.add_guest();
        let plan = EnterPlan { players: vec![guest], ..plan(&harness, DAILY) };

        let checked = check_enter(&harness.world, &plan);

        assert_eq!(code(checked), Err(Retcode::MP_IN_MP_MODE));
    }

    #[test]
    fn a_guest_seat_passes_the_own_world_check_only_with_any_player_leading() {
        let mut harness = Harness::new();
        let guest = harness.add_guest();
        let plan = EnterPlan { players: vec![guest], ..plan(&harness, DAILY) };

        let as_owner = check_enter_led(&harness.world, &plan, EntryLead::Owner);
        let as_seat = check_enter_led(&harness.world, &plan, EntryLead::AnyPlayer);

        assert_eq!(code(as_owner), Err(Retcode::MP_IN_MP_MODE));
        assert_eq!(code(as_seat), Ok(()));
    }

    #[test]
    fn a_guest_seat_joins_the_copy_the_host_seat_created() {
        let mut harness = Harness::new();
        let guest = harness.add_guest();
        let host_scene = harness.enter(OWNER, DAILY);
        let plan = EnterPlan { players: vec![guest], ..plan(&harness, DAILY) };

        let guest_scene = enter_led(&mut harness.world, plan, EntryLead::AnyPlayer).unwrap();

        let dest = harness.entering(GUEST).unwrap().dest;
        assert_eq!(guest_scene, host_scene);
        assert_eq!(harness.instance().players, [OWNER, GUEST]);
        assert_eq!(dest.scene_id, DUNGEON_SCENE);
    }

    #[test]
    fn a_single_player_dungeon_takes_no_second_player() {
        let mut harness = Harness::new();
        let guest = harness.add_guest();
        let plan = EnterPlan {
            players: vec![harness.player(OWNER), guest],
            ..plan(&harness, FIGHT)
        };

        let checked = check_enter(&harness.world, &plan);

        assert_eq!(code(checked), Err(Retcode::FAIL));
    }

    #[test]
    fn a_settled_instance_takes_no_new_entry() {
        let mut harness = Harness::new();
        harness.add_guest();
        harness.enter_together(&[OWNER, GUEST], DAILY);
        pass(&mut harness);
        let player = harness.player(OWNER);
        quit(&mut harness.world, player, QuitReason::Client).unwrap();
        harness.settle();
        harness.arrive(OWNER);

        let again = check_enter(&harness.world, &plan(&harness, DAILY));

        assert_eq!(code(again), Err(Retcode::DUNGEON_ENTER_FAIL));
    }

    #[test]
    fn a_special_replay_dungeon_refuses_a_replay_and_a_reenter() {
        let mut harness = Harness::new();
        harness.enter(OWNER, TOWER);
        harness.kill_team(OWNER);
        let player = harness.player(OWNER);

        let replay = restart(&mut harness.world, player, RestartReason::DieRetry);
        let reenter = restart(&mut harness.world, player, RestartReason::Reenter);

        assert_eq!(code_of(replay), Retcode::FAIL);
        assert_eq!(code_of(reenter), Retcode::FAIL);
        assert_eq!(harness.events::<DungeonStarted>().len(), 1);
    }

    #[test]
    fn replay_is_refused_while_a_co_op_run_has_revives_left() {
        let mut harness = Harness::new();
        harness.add_guest();
        harness.enter_together(&[OWNER, GUEST], COOP);
        harness.kill_team(OWNER);
        harness.kill_team(GUEST);
        let player = harness.player(OWNER);

        let replay = restart(&mut harness.world, player, RestartReason::DieRetry);

        assert_eq!(code_of(replay), Retcode::DUNGEON_REPLAY_HAS_REVIVE_COUNT);
    }

    #[test]
    fn a_run_only_one_player_joined_is_single_player() {
        let mut harness = Harness::new();
        harness.add_guest();
        let owner = harness.player(OWNER);
        let plan = EnterPlan {
            players: vec![owner, owner],
            ..plan(&harness, COOP)
        };

        enter(&mut harness.world, plan).unwrap();

        assert_eq!(harness.instance().players, [OWNER]);
        assert!(!harness.instance().multi_player);
    }

    #[test]
    fn a_plan_of_two_without_a_candidate_team_is_single_player() {
        let mut harness = Harness::new();
        let guest = harness.add_guest();
        let plan = EnterPlan {
            players: vec![harness.player(OWNER), guest],
            ..plan(&harness, COOP)
        };

        enter(&mut harness.world, plan).unwrap();

        assert_eq!(harness.instance().players, [OWNER, GUEST]);
        assert!(!harness.instance().multi_player);
    }

    #[test]
    fn a_candidate_team_s_run_counts_every_member_with_a_chosen_avatar() {
        let mut harness = Harness::new();
        harness.add_guest();
        harness.form_team(&[OWNER, GUEST], COOP);
        let plan = plan(&harness, COOP);

        enter(&mut harness.world, plan).unwrap();

        assert_eq!(harness.instance().players, [OWNER]);
        assert!(harness.instance().multi_player);
    }

    #[test]
    fn a_candidate_team_for_another_dungeon_leaves_the_run_single_player() {
        let mut harness = Harness::new();
        harness.add_guest();
        harness.form_team(&[OWNER, GUEST], CHESS);
        let owner = harness.player(OWNER);
        let guest = harness.player(GUEST);
        let plan = EnterPlan {
            players: vec![owner, guest],
            ..plan(&harness, COOP)
        };

        enter(&mut harness.world, plan).unwrap();

        assert!(!harness.instance().multi_player);
    }

    #[test]
    fn a_refused_leader_takes_nobody_in() {
        let mut harness = Harness::new();
        let guest = harness.add_guest();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .may_enter
            .push(|world, player, _| {
                world.get::<PlayerUid>(player).map(|uid| uid.0) != Some(OWNER)
            });

        let plan = EnterPlan {
            players: vec![harness.player(OWNER), guest],
            ..plan(&harness, COOP)
        };

        let entered = enter(&mut harness.world, plan);

        assert_eq!(code_of(entered), Retcode::FAIL);
        assert!(harness.entering(OWNER).is_none());
        assert!(harness.entering(GUEST).is_none());
        assert_eq!(harness.dungeon_scene(), None);
    }

    #[test]
    fn forbidden_restart_is_refused_only_with_the_switch() {
        let mut harness = Harness::new();
        harness.enter(OWNER, DAILY);
        pass(&mut harness);
        let config = DungeonConfig { forbid_restart: true, ..DungeonConfig::default() };
        harness.world.insert_resource(config);
        let player = harness.player(OWNER);

        let refused = restart(&mut harness.world, player, RestartReason::DailyRestart);

        assert_eq!(code_of(refused), Retcode::FAIL);
        let succeeded = DungeonPhase::Settled(DungeonOutcome::Success);
        assert_eq!(harness.instance().phase, succeeded);
    }

    #[test]
    fn a_quit_from_a_dungeon_scene_with_no_run_sends_the_player_out() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);
        let gm = TransferDest::Pos {
            scene_id: DUNGEON_SCENE,
            pos: Vec3::ZERO,
            rot: None,
        };

        begin_transfer(&mut harness.world, player, gm, TransferReason::Gm).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        assert_eq!(dungeon_of(&harness.world, player), None);

        let quit = quit_request(
            &mut harness.world,
            player,
            Departure::AfterSettle,
            QuitReason::Client,
        );

        assert!(quit.is_ok(), "{quit:?}");
        let entering = harness.entering(OWNER).unwrap();
        assert_eq!(entering.dest.scene_id, BIG_WORLD);
        assert_eq!(entering.reason, TransferReason::DungeonQuit);
    }

    #[test]
    fn a_quit_outside_any_dungeon_scene_is_refused() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);

        let quit = quit_request(
            &mut harness.world,
            player,
            Departure::Immediate,
            QuitReason::Client,
        );

        assert!(matches!(quit, Err(DungeonError::NotInDungeon)), "{quit:?}");
        assert!(harness.entering(OWNER).is_none());
    }

    #[test]
    fn a_restart_with_a_member_in_transfer_changes_nothing() {
        let mut harness = Harness::new();
        harness.enter(OWNER, DAILY);
        pass(&mut harness);
        let player = harness.player(OWNER);
        let born = TransferDest::Born { scene_id: DUNGEON_SCENE };
        begin_transfer(
            &mut harness.world,
            player,
            born,
            TransferReason::DungeonEnter,
        )
        .unwrap();

        let refused = restart(&mut harness.world, player, RestartReason::DailyRestart);

        assert_eq!(code_of(refused), Retcode::IN_TRANSFER);
        let succeeded = DungeonPhase::Settled(DungeonOutcome::Success);
        assert_eq!(harness.instance().phase, succeeded);
    }

    #[test]
    fn an_unknown_dungeon_is_refused_without_a_scene() {
        let mut harness = Harness::new();
        let unknown = plan(&harness, DungeonId(404));

        let entered = enter(&mut harness.world, unknown);

        assert!(matches!(entered, Err(DungeonError::UnknownDungeon(_))));
        assert_eq!(harness.dungeon_scene(), None);
    }

    #[test]
    fn a_player_in_a_dungeon_cannot_enter_another() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);

        let again = check_enter(&harness.world, &plan(&harness, FIGHT));

        assert!(matches!(again, Err(DungeonError::Refused(_, _))));
    }

    #[test]
    fn the_quit_request_answers_success() {
        use open_shen_proto::game::{PlayerQuitDungeonReq, PlayerQuitDungeonRsp};

        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);

        let req = PlayerQuitDungeonReq {
            point_id: ENTRANCE.0,
            ..PlayerQuitDungeonReq::default()
        };

        let rsp: PlayerQuitDungeonRsp = harness.request(OWNER, req);

        assert_eq!((rsp.retcode, rsp.point_id), (0, ENTRANCE.0));
    }

    #[test]
    fn a_quit_request_not_made_at_once_settles_and_leaves_on_the_quit_countdown() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);

        quit_request(
            &mut harness.world,
            player,
            Departure::AfterSettle,
            QuitReason::Client,
        )
        .unwrap();
        harness.settle();

        let cancelled = DungeonPhase::Settled(DungeonOutcome::Cancel);
        assert_eq!(harness.instance().phase, cancelled);
        assert!(harness.entering(OWNER).is_none());

        harness.advance(Duration::from_secs(3));

        let entering = harness.entering(OWNER).unwrap();
        assert_eq!(entering.dest.scene_id, BIG_WORLD);
        let left = harness.events::<DungeonLeft>();
        assert_eq!(left[0].reason, QuitReason::CountdownElapsed);
    }

    #[test]
    fn an_immediate_quit_request_settles_and_leaves_at_once() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);

        quit_request(
            &mut harness.world,
            player,
            Departure::Immediate,
            QuitReason::Client,
        )
        .unwrap();
        harness.settle();

        let cancelled = DungeonPhase::Settled(DungeonOutcome::Cancel);
        assert_eq!(harness.instance().phase, cancelled);
        assert_eq!(harness.entering(OWNER).unwrap().dest.scene_id, BIG_WORLD);
    }

    #[test]
    fn a_second_quit_request_after_the_settle_leaves_at_once() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        quit_request(
            &mut harness.world,
            player,
            Departure::AfterSettle,
            QuitReason::Client,
        )
        .unwrap();
        harness.settle();

        quit_request(
            &mut harness.world,
            player,
            Departure::AfterSettle,
            QuitReason::Client,
        )
        .unwrap();

        assert_eq!(harness.entering(OWNER).unwrap().dest.scene_id, BIG_WORLD);
    }

    /// A waypoint of the big world, picked on the map.
    const CHOSEN: Vec3 = Vec3::new(1.0, 2.0, 3.0);

    /// The client asks for the quit and the point in the same moment.
    fn quit_then_choose_a_point(harness: &mut Harness) {
        let player = harness.player(OWNER);
        let world = &mut harness.world;
        quit_request(world, player, Departure::Immediate, QuitReason::Client).unwrap();
        let chosen = TransferDest::Pos { scene_id: BIG_WORLD, pos: CHOSEN, rot: None };
        leave_to(world, player, chosen, TransferReason::TransPoint).unwrap();
        harness.settle();
    }

    #[test]
    fn a_point_chosen_with_the_quit_takes_over_its_transfer_and_the_run_ends_once() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);

        quit_then_choose_a_point(&mut harness);

        let entering = harness.entering(OWNER).unwrap();
        assert_eq!(
            (entering.dest.scene_id, entering.dest.pos),
            (BIG_WORLD, CHOSEN)
        );
        assert_eq!(entering.reason, TransferReason::TransPoint);
        assert_eq!(harness.events::<DungeonSettled>().len(), 1);
        let left = harness.events::<DungeonLeft>();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].reason, QuitReason::Client);

        harness.arrive(OWNER);

        let player = harness.player(OWNER);
        assert!(harness.world.get::<ReturnPoint>(player).is_none());
        let saved = harness.world.get::<SavedPresence>(player).unwrap();
        assert!(!saved.resume_at_prev);
    }

    #[test]
    fn a_point_chosen_with_the_quit_of_a_won_run_skips_its_jump_dungeon() {
        let mut harness = Harness::new();
        harness.enter(OWNER, JUMP);
        pass(&mut harness);

        quit_then_choose_a_point(&mut harness);

        assert_eq!(harness.entering(OWNER).unwrap().dest.pos, CHOSEN);
        let player = harness.player(OWNER);
        assert!(harness.world.get::<ReturnPoint>(player).is_none());
        assert!(scene_entity(&harness.world, SECOND_SCENE).is_none());
        let settled = harness.events::<DungeonSettled>();
        let settled = settled.iter().map(|it| (it.dungeon_id, it.players.len()));
        let settled: Vec<_> = settled.collect();
        assert_eq!(
            settled,
            [(JUMP, 1), (REVISED, 0)],
            "the jump dungeon ends unseen"
        );
    }

    #[test]
    fn a_quit_that_comes_after_the_chosen_point_changes_nothing() {
        let mut harness = Harness::new();
        harness.enter(OWNER, JUMP);
        pass(&mut harness);
        let player = harness.player(OWNER);
        let chosen = TransferDest::Pos { scene_id: BIG_WORLD, pos: CHOSEN, rot: None };
        let world = &mut harness.world;
        leave_to(world, player, chosen, TransferReason::TransPoint).unwrap();

        let late = quit(world, player, QuitReason::Client);

        assert_eq!(code_of(late), Retcode::IN_TRANSFER);
        harness.settle();
        assert_eq!(harness.entering(OWNER).unwrap().dest.pos, CHOSEN);
        assert_eq!(harness.events::<DungeonLeft>().len(), 1);
    }

    #[test]
    fn a_quit_asked_again_sends_the_unanswered_way_back_once_more() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        enter_from(&mut harness.world, player, REVISED).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        quit(&mut harness.world, player, QuitReason::Client).unwrap();
        harness.settle();
        harness.sent::<PlayerEnterSceneNotify>();

        quit(&mut harness.world, player, QuitReason::Client).unwrap();

        assert_eq!(harness.sent::<PlayerEnterSceneNotify>().len(), 1);
        harness.settle();
        harness.arrive(OWNER);
        assert_eq!(harness.instance().def.id, FIGHT);
        assert_eq!(harness.instance().players, [OWNER]);
        assert_eq!(harness.events::<DungeonLeft>().len(), 1);
    }

    #[test]
    fn a_point_chosen_on_the_way_deeper_does_not_drop_the_next_run() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        enter_from(&mut harness.world, player, REVISED).unwrap();

        assert!(!is_on_the_way_out(&harness.world, player));
    }

    #[test]
    fn a_dungeon_created_again_on_its_kept_scene_keeps_its_level_configs() {
        let mut harness = Harness::new();

        let held = recreate_on_kept_scene(&mut harness, LEVELLED);

        assert_eq!(held, [FIRE_LEVEL, WATER_LEVEL]);
        assert_eq!(harness.world.resource::<LevelConfigChanges>().0, 0);
        let kept = &harness.instance().level_config_ids;
        assert_eq!(kept, &BTreeMap::from([(3, LEVEL_SET)]));
    }

    #[test]
    fn another_dungeon_on_a_kept_scene_starts_from_the_rows_config() {
        let mut harness = Harness::new();

        let held = recreate_on_kept_scene(&mut harness, FIGHT);

        assert!(held.is_empty());
        assert!(harness.instance().level_config_ids.is_empty());
    }
}
