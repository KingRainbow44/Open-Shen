pub(super) mod dest;
pub mod guard;

use std::time::Duration;

use open_shen_ecs::checks::{self, Check, SceneEnter, Verdict};
use open_shen_ecs::prelude::*;
use open_shen_proto::game::EnterType;
use open_shen_types::{Retcode, SceneId, Vec3};
use tracing::{debug, warn};

use crate::enter::ScenePresence;
use crate::enter::handshake::notify::player_enter_scene_notify;
use crate::enter::handshake::state::{EnterState, EnterToken};
use crate::enter::membership::drop_entry;
use crate::enter::transfer::dest::{
    CrossWorldDest, Destination, OwnWorld, Resolved, TransferDest, TransferReason, enter_type,
    resolve,
};
use crate::enter::transfer::guard::{guard_refuses_entry, guard_refuses_jump};
use crate::entity::VisionContext;
use crate::events::{CrossWorldTransfer, PointJumpStarted};
use crate::info::InfoHooks;
use crate::kind::SceneKind;
use crate::movement::location::{PlayerLocation, SavedPresence};
use crate::scene::{get_or_spawn_scene, is_retired};
use crate::world::WorldState;

/// A transfer in progress: from `PlayerEnterSceneNotify` until `PostEnterSceneReq`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Entering {
    pub token: EnterToken,
    pub state: EnterState,
    pub dest: Destination,
    pub reason: TransferReason,
    pub enter_type: EnterType,
    pub origin: Origin,
    pub vision: VisionContext,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    Login(LoginEnterKind),
    Arrival(ArrivalFrom),
    InWorld {
        scene_id: SceneId,
        pos: Vec3,
        same_scene: SameScene,
    },
}

impl Origin {
    pub const fn same_scene(&self) -> SameScene {
        match self {
            Self::InWorld { same_scene, .. } => *same_scene,
            Self::Login(_) | Self::Arrival(_) => SameScene::No,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SameScene {
    Yes,
    No,
}

/// A transfer out of this world is under way.
///
/// The game removes it if that move fails.
#[derive(Component, Clone, Copy, Debug)]
pub struct LeavingWorld;

/// The token of the player's last transfer, kept so the next one differs, runtime only.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct LastEnterToken(pub EnterToken);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferStart {
    Started(EnterToken),
    OtherWorld,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoginEnter {
    pub kind: LoginEnterKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginEnterKind {
    Fresh,
    Relogin,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Arrival {
    pub dest: TransferDest,
    pub reason: TransferReason,
    pub from: ArrivalFrom,
}

/// Where an arrival comes from.
///
/// `enter_type` reads it in the own big world and on a home relogin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrivalFrom {
    OwnHome,
    Elsewhere,
    /// A guest's relogin into this world, mid-entry or not.
    Relogin,
}

/// In a scene and no transfer running: `CUR_SCENE_IS_NULL` or `IN_TRANSFER` otherwise.
pub fn can_transfer(world: &World, player: Entity) -> Result<(), Retcode> {
    if world.get::<ScenePresence>(player).is_none() {
        return Err(Retcode::CUR_SCENE_IS_NULL);
    }
    if is_entering(world, player) {
        return Err(Retcode::IN_TRANSFER);
    }

    Ok(())
}

/// Which unfinished entry a replacing transfer takes over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replace {
    /// Official: any unfinished entry, which `beginEnterScene` only warns about.
    Unfinished,
    /// Stricter: only an entry whose notify the client has not answered yet.
    Unanswered,
}

/// `can_transfer`, except an entry `replace` takes over does not count.
pub fn can_transfer_replacing(
    world: &World,
    player: Entity,
    replace: Replace,
) -> Result<(), Retcode> {
    let replaced = world.get::<Entering>(player).is_some_and(|entering| {
        replace == Replace::Unfinished || entering.state == EnterState::Notified
    });
    let leaving = world.get::<LeavingWorld>(player).is_some();
    if replaced && !leaving && world.get::<ScenePresence>(player).is_some() {
        return Ok(());
    }

    can_transfer(world, player)
}

/// A refusal keeps the entry `replace` would have taken over.
pub fn begin_transfer_replacing(
    world: &mut World,
    player: Entity,
    dest: TransferDest,
    reason: TransferReason,
    replace: Replace,
) -> Result<TransferStart, Retcode> {
    can_transfer_replacing(world, player, replace)?;
    let Some(unfinished) = world.entity_mut(player).take::<Entering>() else {
        return begin_transfer(world, player, dest, reason);
    };

    let started = begin_transfer(world, player, dest, reason);
    match started {
        Ok(_) => {
            match unfinished.state {
                EnterState::Notified => {
                    debug!("{player} replaces an entry its client never answered")
                }
                state => warn!("{player} replaces an unfinished entry at {state:?}"),
            }
            drop_entry(world, player, unfinished.dest.scene_id);
        }
        Err(_) => {
            world.entity_mut(player).insert(unfinished);
        }
    }

    started
}

/// An unanswered entry this old gives way to the move held behind it.
const STALLED_ENTRY: Duration = Duration::from_secs(30);

type StillWanted = Box<dyn Fn(&World, Entity) -> Result<(), &'static str> + Send + Sync>;

/// A move held until the running entry posts, runtime only.
#[derive(Component)]
struct QueuedTransfer {
    dest: TransferDest,
    reason: TransferReason,
    still_wanted: StillWanted,
}

/// Holds the move behind a login, done or same-reason entry, else `begin_transfer_replacing`.
pub fn begin_transfer_or_queue(
    world: &mut World,
    player: Entity,
    dest: TransferDest,
    reason: TransferReason,
    replace: Replace,
    still_wanted: impl Fn(&World, Entity) -> Result<(), &'static str> + Send + Sync + 'static,
) -> Result<(), Retcode> {
    let running = world.get::<Entering>(player).copied();
    let Some(running) = running.filter(|running| holds(world, player, running, &dest, reason))
    else {
        return begin_transfer_replacing(world, player, dest, reason, replace).map(|_| ());
    };

    can_transfer_replacing(world, player, Replace::Unfinished)?;
    if let Resolved::Here(at) = vet(world, player, &dest, reason)? {
        get_or_spawn_scene(world, at.scene_id).map_err(|error| error.retcode())?;
    }

    debug!("{player} holds a {reason:?} move until the running one posts");
    let still_wanted = Box::new(still_wanted);
    world
        .entity_mut(player)
        .insert(QueuedTransfer { dest, reason, still_wanted });
    if running.state == EnterState::Notified {
        let token = u64::from(running.token.0);
        schedule_once(world, player, STALLED_ENTRY, replace_stalled_entry, token);
    }

    Ok(())
}

/// A notify between done and post, or a second enter flow, leaves the client loading forever.
fn holds(
    world: &World,
    player: Entity,
    running: &Entering,
    dest: &TransferDest,
    reason: TransferReason,
) -> bool {
    if running.state == EnterState::Done || running.reason == TransferReason::Login {
        return true;
    }

    // A resend to an unanswered entry's spot replaces it: the client dropped that notify.
    let resent =
        running.state == EnterState::Notified && resends(world, player, dest, running.dest);
    running.reason == reason && !resent
}

fn resends(world: &World, player: Entity, dest: &TransferDest, running: Destination) -> bool {
    matches!(resolve(world, player, dest), Ok(Resolved::Here(at)) if at == running)
}

/// Runs the held move on the next timer pass, after the `PostEnterSceneRsp` is out.
pub(crate) fn release_queued_transfer(world: &mut World, player: Entity) {
    if world.get::<QueuedTransfer>(player).is_some() {
        schedule_once(world, player, Duration::ZERO, run_queued_transfer, 0);
    }
}

fn schedule_once(
    world: &mut World,
    player: Entity,
    delay: Duration,
    callback: fn(&mut World, Fired),
    payload: u64,
) {
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay,
        repeat: Repeat::Once,
        owner: player,
        callback,
        payload,
    };
    schedule(world, spec).expect("a one-shot wall timer");
}

fn run_queued_transfer(world: &mut World, fired: Fired) {
    // An entry started since the post releases the move again when it posts.
    if is_entering(world, fired.owner) {
        return;
    }

    let Some(queued) = take_wanted(world, fired.owner) else {
        return;
    };

    let reason = queued.reason;
    if let Err(retcode) = begin_transfer(world, fired.owner, queued.dest, reason) {
        warn!(
            "{} drops its held {reason:?} move: {retcode:?}",
            fired.owner
        );
    }
}

/// The payload is the token of the entry the move was held behind.
fn replace_stalled_entry(world: &mut World, fired: Fired) {
    let stalled = world.get::<Entering>(fired.owner).is_some_and(|entering| {
        entering.state == EnterState::Notified && u64::from(entering.token.0) == fired.payload
    });
    if !stalled {
        return;
    }

    let Some(queued) = take_wanted(world, fired.owner) else {
        return;
    };

    let reason = queued.reason;
    let replace = Replace::Unanswered;
    if let Err(retcode) = begin_transfer_replacing(world, fired.owner, queued.dest, reason, replace)
    {
        warn!(
            "{} drops its held {reason:?} move: {retcode:?}",
            fired.owner
        );
    }
}

fn take_wanted(world: &mut World, player: Entity) -> Option<QueuedTransfer> {
    let queued = world
        .get_entity_mut(player)
        .ok()?
        .take::<QueuedTransfer>()?;
    if let Err(why) = (queued.still_wanted)(world, player) {
        warn!("{player} drops its held {:?} move: {why}", queued.reason);
        return None;
    }

    Some(queued)
}

pub fn begin_transfer(
    world: &mut World,
    player: Entity,
    dest: TransferDest,
    reason: TransferReason,
) -> Result<TransferStart, Retcode> {
    begin_within(world, player, dest, reason, Stay::InScene)
}

/// `begin_transfer`, but its own scene is entered as from outside.
///
/// The client loads it again, and the player's team and avatar entities are made anew.
pub fn begin_transfer_anew(
    world: &mut World,
    player: Entity,
    dest: TransferDest,
    reason: TransferReason,
) -> Result<TransferStart, Retcode> {
    begin_within(world, player, dest, reason, Stay::LeaveFirst)
}

/// What a transfer into the scene the player stands in does with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stay {
    InScene,
    LeaveFirst,
}

fn begin_within(
    world: &mut World,
    player: Entity,
    dest: TransferDest,
    reason: TransferReason,
    stay: Stay,
) -> Result<TransferStart, Retcode> {
    can_transfer(world, player)?;
    let jump = point_jump(world, player, &dest);
    let dest = match vet(world, player, &dest, reason)? {
        Resolved::Here(dest) => dest,
        Resolved::OtherWorld(cross) => {
            other_world(world, player, cross, reason);
            return Ok(TransferStart::OtherWorld);
        }
    };

    let presence = *world
        .get::<ScenePresence>(player)
        .expect("can_transfer checked the presence");
    let pos = world
        .get::<PlayerLocation>(player)
        .map(|location| location.pos)
        .unwrap_or_default();
    // A retired instance's own id is another scene: a fresh instance stands in for it.
    let in_scene = presence.scene_id == dest.scene_id && !is_retired(world, presence.scene);
    let same_scene = if in_scene && stay == Stay::InScene {
        SameScene::Yes
    } else {
        SameScene::No
    };

    let origin = Origin::InWorld { scene_id: presence.scene_id, pos, same_scene };
    let token = start(world, player, dest, reason, origin)?;
    if let Some(jump) = jump {
        emit(world, jump);
    }

    Ok(TransferStart::Started(token))
}

/// The guards, hooks and checks a move must pass, wherever it resolves.
fn vet(
    world: &mut World,
    player: Entity,
    dest: &TransferDest,
    reason: TransferReason,
) -> Result<Resolved, Retcode> {
    if guard_refuses_jump(world, player, reason) {
        return Err(Retcode::CUR_PLAY_CANNOT_TRANSFER);
    }

    let dest = match resolve(world, player, dest)? {
        Resolved::Here(dest) => dest,
        Resolved::OtherWorld(cross) => {
            if let Some((scene_id, pos)) = cross_target(&cross.dest)
                && checks_refuse(world, player, scene_id, pos, reason)
            {
                debug!("{player} was refused {scene_id} in another world by a check");
                return Err(Retcode::FAIL);
            }

            return Ok(Resolved::OtherWorld(cross));
        }
    };

    let hooks = &world.resource::<InfoHooks>().may_enter;
    if !hooks
        .iter()
        .all(|may_enter| may_enter(world, player, dest.scene_id))
    {
        debug!("{player} may not enter {}", dest.scene_id);
        return Err(Retcode::FAIL);
    }

    if checks_refuse(world, player, dest.scene_id, dest.pos, reason) {
        debug!("{player} was refused {} by a check", dest.scene_id);
        return Err(Retcode::FAIL);
    }

    if guard_refuses_entry(world, player, dest.scene_id, reason) {
        return Err(Retcode::CUR_PLAY_CANNOT_TRANSFER);
    }

    Ok(Resolved::Here(dest))
}

fn checks_refuse(
    world: &mut World,
    player: Entity,
    to: SceneId,
    pos: Vec3,
    reason: TransferReason,
) -> bool {
    let (Some(&PlayerUid(uid)), Some(presence)) = (
        world.get::<PlayerUid>(player),
        world.get::<ScenePresence>(player),
    ) else {
        return false;
    };
    let enter = SceneEnter {
        uid,
        from: presence.scene_id,
        to,
        pos,
        reason: reason.code(),
    };

    matches!(
        checks::ask(world, &Check::SceneEnter(enter)),
        Verdict::Deny(_)
    )
}

/// The scene another world resolves, at the position only when the request names one.
///
/// `Resume` never resolves to another world, so it has none.
fn cross_target(dest: &TransferDest) -> Option<(SceneId, Vec3)> {
    match *dest {
        TransferDest::Pos { scene_id, pos, .. } => Some((scene_id, pos)),
        TransferDest::Dungeon { scene_id, at, .. } => {
            Some((scene_id, at.map_or(Vec3::ZERO, |(pos, _)| pos)))
        }
        TransferDest::Point { scene_id, .. }
        | TransferDest::Born { scene_id }
        | TransferDest::DummyPoint { scene_id, .. } => Some((scene_id, Vec3::ZERO)),
        TransferDest::Resume => None,
    }
}

fn point_jump(world: &World, player: Entity, dest: &TransferDest) -> Option<PointJumpStarted> {
    let TransferDest::Point { scene_id, point_id } = *dest else {
        return None;
    };
    let uid = world.get::<PlayerUid>(player)?.0;

    Some(PointJumpStarted { uid, scene_id, point_id })
}

/// Into this world from outside any scene: a login or an arrival.
fn begin_entry(
    world: &mut World,
    player: Entity,
    dest: &TransferDest,
    reason: TransferReason,
    origin: Origin,
) -> Result<EnterToken, Retcode> {
    if is_entering(world, player) {
        return Err(Retcode::IN_TRANSFER);
    }
    start_here(world, player, dest, reason, origin)
}

/// Overwrites `Entering` only once the new entry starts, so a refusal changes nothing.
fn start_here(
    world: &mut World,
    player: Entity,
    dest: &TransferDest,
    reason: TransferReason,
    origin: Origin,
) -> Result<EnterToken, Retcode> {
    match resolve(world, player, dest)? {
        Resolved::Here(dest) => start(world, player, dest, reason, origin),
        Resolved::OtherWorld(cross) => {
            debug!("{player} cannot enter {:?} from this world", cross.dest);
            Err(Retcode::FAIL)
        }
    }
}

/// A relogin replaces an unfinished entry and only warns about it.
pub fn begin_login_enter(
    world: &mut World,
    player: Entity,
    login: LoginEnter,
) -> Result<EnterToken, Retcode> {
    let origin = Origin::Login(login.kind);
    let reason = TransferReason::Login;
    if login.kind == LoginEnterKind::Fresh || !is_entering(world, player) {
        return begin_entry(world, player, &TransferDest::Resume, reason, origin);
    }

    let heading = world
        .get::<Entering>(player)
        .map(|entering| entering.dest.scene_id);
    let token = start_here(world, player, &TransferDest::Resume, reason, origin)?;
    debug!("{player} logs in again with the last entry not finished, replaced");
    world.entity_mut(player).remove::<LeavingWorld>();
    if let Some(scene_id) = heading {
        drop_entry(world, player, scene_id);
    }

    Ok(token)
}

/// The arrival in this world after a cross-world move, called by the game.
pub fn begin_arrival(
    world: &mut World,
    player: Entity,
    arrival: Arrival,
) -> Result<EnterToken, Retcode> {
    let origin = Origin::Arrival(arrival.from);
    begin_entry(world, player, &arrival.dest, arrival.reason, origin)
}

/// Re-enters the current scene where the player stands.
///
/// None when skipped mid-entry.
pub fn jump_in_place(world: &mut World, player: Entity) -> Result<Option<EnterToken>, Retcode> {
    let Some(presence) = world.get::<ScenePresence>(player).copied() else {
        return Err(Retcode::CUR_SCENE_IS_NULL);
    };

    if is_entering(world, player) {
        debug!("{player} jumps in place with the last entry not finished, skipped");
        return Ok(None);
    }

    let location = world
        .get::<PlayerLocation>(player)
        .copied()
        .unwrap_or_default();
    let dest = TransferDest::Pos {
        scene_id: presence.scene_id,
        pos: location.pos,
        rot: Some(location.rot),
    };

    match begin_transfer(world, player, dest, TransferReason::HostFromSingleToMp)? {
        TransferStart::Started(token) => Ok(Some(token)),
        TransferStart::OtherWorld => Ok(None),
    }
}

pub fn can_change_team(world: &World, player: Entity) -> Result<(), Retcode> {
    can_transfer(world, player)
}

pub fn can_change_equip(world: &World, avatar: Entity) -> Result<(), Retcode> {
    let Some((player, _)) = owner_of(world, avatar) else {
        return Err(Retcode::FAIL);
    };
    can_transfer(world, player)
}

/// `Entering` or `LeavingWorld`.
pub fn is_entering(world: &World, player: Entity) -> bool {
    world.get::<Entering>(player).is_some() || world.get::<LeavingWorld>(player).is_some()
}

/// The avatar stays on its scene until `EnterSceneReadyReq`, however late that comes.
pub fn past_enter_ready(world: &World, player: Entity) -> bool {
    let answered = world
        .get::<Entering>(player)
        .is_some_and(|entering| entering.state != EnterState::Notified);

    answered || world.get::<LeavingWorld>(player).is_some()
}

/// In a big-world scene of the world this player owns.
pub fn in_own_main_world(world: &World, player: Entity) -> bool {
    let owns = world.get::<PlayerUid>(player).map(|uid| uid.0)
        == Some(world.resource::<WorldState>().owner);
    owns && world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| presence.kind == SceneKind::BigWorld)
}

pub fn in_dungeon(world: &World, player: Entity) -> bool {
    world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| presence.kind == SceneKind::Dungeon)
}

/// Overwrites `SavedPresence.prev_*` and sets `resume_at_prev`: the next `Resume` goes there.
pub fn set_return_location(
    world: &mut World,
    player: Entity,
    scene_id: SceneId,
    pos: Vec3,
    rot: Vec3,
) {
    let mut saved = world
        .get::<SavedPresence>(player)
        .copied()
        .unwrap_or_default();
    saved.prev_scene = Some(scene_id);
    saved.prev_pos = pos;
    saved.prev_rot = rot;
    saved.resume_at_prev = true;
    world.entity_mut(player).insert(saved);
}

pub(crate) fn own_world(world: &World, player: Entity) -> OwnWorld {
    let owner = world.resource::<WorldState>().owner;
    match world.get::<PlayerUid>(player) {
        Some(uid) if uid.0 == owner => OwnWorld::Yes,
        _ => OwnWorld::No,
    }
}

/// Spawns the destination before the notify, which names its begin time.
fn start(
    world: &mut World,
    player: Entity,
    dest: Destination,
    reason: TransferReason,
    origin: Origin,
) -> Result<EnterToken, Retcode> {
    get_or_spawn_scene(world, dest.scene_id).map_err(|error| {
        debug!("{player} cannot start into {}: {error}", dest.scene_id);
        error.retcode()
    })?;

    let previous = world.get::<LastEnterToken>(player).map(|last| last.0);
    let token = EnterToken::generate(&mut world.resource_mut::<WorldRng>(), previous);
    let entering = Entering {
        token,
        state: EnterState::Notified,
        dest,
        reason,
        enter_type: enter_type(&origin, dest.kind, own_world(world, player)),
        origin,
        vision: VisionContext { kind: reason.vision(), param: 0 },
    };

    let notify = player_enter_scene_notify(world, player, &entering);
    world
        .entity_mut(player)
        .insert((entering, LastEnterToken(token)))
        .remove::<QueuedTransfer>();
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        send(world, Recipient::Player(uid), notify);
    }

    Ok(token)
}

fn other_world(world: &mut World, player: Entity, dest: CrossWorldDest, reason: TransferReason) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    debug!(
        "{uid} leaves for the {:?} world of {}",
        dest.kind, dest.owner
    );
    world.entity_mut(player).insert(LeavingWorld);
    emit(world, CrossWorldTransfer { uid, dest, reason });
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::checks::Checks;
    use open_shen_proto::game::{
        EnterSceneDoneReq, EnterSceneReadyReq, PlayerEnterSceneNotify, PostEnterSceneReq,
        SceneInitFinishReq,
    };
    use open_shen_types::{PointId, Uid, UnixMillis};

    use super::*;
    use crate::enter::handshake::handlers::{
        on_enter_scene_done, on_enter_scene_ready, on_post_enter_scene, on_scene_init_finish,
    };
    use crate::scene::scene_entity;
    use crate::team::current_avatar;
    use crate::testing::{self, Harness};

    fn waypoint() -> TransferDest {
        TransferDest::Point { scene_id: SceneId(3), point_id: testing::WAYPOINT }
    }

    #[test]
    fn a_transfer_to_a_point_tells_who_jumped_where() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let reason = TransferReason::TransPoint;
        let born = TransferDest::Born { scene_id: SceneId(3) };
        begin_transfer(&mut harness.world, owner, born, reason).unwrap();
        harness.settle();
        assert!(harness.events::<PointJumpStarted>().is_empty());
        harness.world.entity_mut(owner).remove::<Entering>();

        begin_transfer(&mut harness.world, owner, waypoint(), reason).unwrap();
        harness.settle();

        let jumped = PointJumpStarted {
            uid: harness.world.get::<PlayerUid>(owner).unwrap().0,
            scene_id: SceneId(3),
            point_id: testing::WAYPOINT,
        };

        assert_eq!(harness.events::<PointJumpStarted>(), [jumped]);
    }

    #[test]
    fn a_transfer_during_a_transfer_is_in_transfer() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let reason = TransferReason::TransPoint;
        begin_transfer(&mut harness.world, owner, waypoint(), reason).unwrap();
        assert_eq!(
            begin_transfer(&mut harness.world, owner, waypoint(), reason),
            Err(Retcode::IN_TRANSFER)
        );
        let fresh = harness.add_player(Uid(20));
        assert_eq!(
            begin_transfer(&mut harness.world, fresh, waypoint(), reason),
            Err(Retcode::CUR_SCENE_IS_NULL)
        );
        assert!(is_entering(&harness.world, owner));
        assert!(!is_entering(&harness.world, fresh));
    }

    #[test]
    fn a_replacing_transfer_takes_over_an_unanswered_jump_in_place() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let jumped = jump_in_place(&mut harness.world, owner).unwrap().unwrap();
        harness.clear_sent();

        let reason = TransferReason::TransPoint;
        let replace = Replace::Unanswered;
        let started =
            begin_transfer_replacing(&mut harness.world, owner, waypoint(), reason, replace);

        let Ok(TransferStart::Started(token)) = started else {
            panic!("transfer not started: {started:?}");
        };

        assert_ne!(token, jumped);
        let entering = harness.world.get::<Entering>(owner).copied().unwrap();
        assert_eq!((entering.token, entering.reason), (token, reason));
        let sent = harness.sent::<PlayerEnterSceneNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.enter_scene_token, token.0);
    }

    /// A teleport over an entry the client has readied in the scene it already stands in.
    fn replace_a_ready_entry(replace: Replace) -> (Result<TransferStart, Retcode>, bool) {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let reason = TransferReason::TransPoint;
        let first = begin_transfer(&mut harness.world, owner, waypoint(), reason).unwrap();
        harness.world.get_mut::<Entering>(owner).unwrap().state = EnterState::Ready;

        let world = &mut harness.world;
        let started = begin_transfer_replacing(world, owner, waypoint(), reason, replace);
        let kept = world.get::<Entering>(owner).map(|entering| entering.token);

        (started, kept.map(TransferStart::Started) == Some(first))
    }

    #[test]
    fn a_ready_entry_is_replaced_as_official_and_held_off_only_under_the_strict_rule() {
        let (replaced, kept) = replace_a_ready_entry(Replace::Unfinished);
        assert!(matches!(replaced, Ok(TransferStart::Started(_))));
        assert!(!kept);

        let (refused, kept) = replace_a_ready_entry(Replace::Unanswered);
        assert_eq!(refused, Err(Retcode::IN_TRANSFER));
        assert!(kept);
    }

    #[test]
    fn a_ready_entry_into_another_scene_refuses_a_replacing_transfer_as_cur_scene_null() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let reason = TransferReason::TransPoint;
        begin_transfer(&mut harness.world, owner, waypoint(), reason).unwrap();
        harness.world.get_mut::<Entering>(owner).unwrap().state = EnterState::Ready;
        harness.world.entity_mut(owner).remove::<ScenePresence>();

        for replace in [Replace::Unfinished, Replace::Unanswered] {
            assert_eq!(
                can_transfer_replacing(&harness.world, owner, replace),
                Err(Retcode::CUR_SCENE_IS_NULL)
            );
        }
    }

    /// A teleport over an entry the client has initialised in the scene but not posted.
    fn replace_an_initialized_entry(replace: Replace) -> Result<TransferStart, Retcode> {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let reason = TransferReason::TransPoint;
        begin_transfer(&mut harness.world, owner, waypoint(), reason).unwrap();
        harness.world.get_mut::<Entering>(owner).unwrap().state = EnterState::Initialized;

        begin_transfer_replacing(&mut harness.world, owner, waypoint(), reason, replace)
    }

    #[test]
    fn an_initialized_entry_is_replaced_as_official() {
        let replaced = replace_an_initialized_entry(Replace::Unfinished);

        assert!(matches!(replaced, Ok(TransferStart::Started(_))));
    }

    #[test]
    fn only_an_unanswered_entry_is_replaced_under_the_strict_rule() {
        let refused = replace_an_initialized_entry(Replace::Unanswered);

        assert_eq!(refused, Err(Retcode::IN_TRANSFER));
    }

    fn transmit_to(x: f32) -> TransferDest {
        TransferDest::Pos {
            scene_id: SceneId(3),
            pos: Vec3::new(x, 0.0, 0.0),
            rot: None,
        }
    }

    fn done(harness: &mut Harness, player: Entity) {
        let token = harness.world.get::<Entering>(player).unwrap().token.0;
        let ctx = harness.ctx(testing::OWNER);
        let done = EnterSceneDoneReq {
            enter_scene_token: token,
            ..EnterSceneDoneReq::default()
        };

        assert_eq!(
            on_enter_scene_done(&mut harness.world, &ctx, done).retcode,
            0
        );
        harness.settle();
    }

    fn post(harness: &mut Harness, player: Entity) {
        let token = harness.world.get::<Entering>(player).unwrap().token.0;
        let ctx = harness.ctx(testing::OWNER);
        let post = PostEnterSceneReq {
            enter_scene_token: token,
            ..PostEnterSceneReq::default()
        };

        assert_eq!(
            on_post_enter_scene(&mut harness.world, &ctx, post).retcode,
            0
        );
        harness.settle();
    }

    fn transmit(harness: &mut Harness, player: Entity, x: f32) -> Result<(), Retcode> {
        transmit_if(harness, player, transmit_to(x), |_, _| Ok(()))
    }

    fn transmit_if(
        harness: &mut Harness,
        player: Entity,
        dest: TransferDest,
        still_wanted: impl Fn(&World, Entity) -> Result<(), &'static str> + Send + Sync + 'static,
    ) -> Result<(), Retcode> {
        let (reason, replace) = (TransferReason::ClientTransmit, Replace::Unfinished);
        begin_transfer_or_queue(
            &mut harness.world,
            player,
            dest,
            reason,
            replace,
            still_wanted,
        )
    }

    fn heading_x(harness: &Harness, player: Entity) -> Option<f32> {
        harness
            .world
            .get::<Entering>(player)
            .map(|entering| entering.dest.pos.x)
    }

    fn pass(harness: &mut Harness, after: Duration) {
        let now = harness.world.resource::<WallClock>().now();
        harness
            .world
            .resource_mut::<WallClock>()
            .set(now.saturating_add(after));
        fire_due(&mut harness.world, &mut |_| {});
    }

    fn token(harness: &Harness, player: Entity) -> Option<EnterToken> {
        harness
            .world
            .get::<Entering>(player)
            .map(|entering| entering.token)
    }

    #[test]
    fn two_transmits_in_one_login_burst_wait_for_the_login_and_the_later_wins() {
        let mut harness = testing::harness();
        let owner = harness.initialized_owner();
        let login = token(&harness, owner);
        harness.clear_sent();

        assert_eq!(transmit(&mut harness, owner, 10.0), Ok(()));
        assert_eq!(transmit(&mut harness, owner, 20.0), Ok(()));
        assert_eq!(token(&harness, owner), login);
        assert!(harness.sent::<PlayerEnterSceneNotify>().is_empty());

        harness.done_and_post(testing::OWNER);
        fire_due(&mut harness.world, &mut |_| {});
        assert_eq!(heading_x(&harness, owner), Some(20.0));
        assert_eq!(harness.sent::<PlayerEnterSceneNotify>().len(), 1);

        harness.ready_and_init(testing::OWNER);
        harness.done_and_post(testing::OWNER);
        fire_due(&mut harness.world, &mut |_| {});
        assert!(!is_entering(&harness.world, owner));
        assert!(harness.sent::<PlayerEnterSceneNotify>().is_empty());
    }

    #[test]
    fn a_transmit_before_the_login_entry_joins_its_scene_is_cur_scene_null() {
        let mut harness = testing::harness();
        harness.set_layout(SceneId(3), testing::layout());
        harness.give_team(testing::OWNER);
        let owner = harness.player(testing::OWNER);
        let login = LoginEnter { kind: LoginEnterKind::Fresh };
        begin_login_enter(&mut harness.world, owner, login).unwrap();
        let login = token(&harness, owner);

        assert_eq!(
            transmit(&mut harness, owner, 10.0),
            Err(Retcode::CUR_SCENE_IS_NULL)
        );
        harness.world.get_mut::<Entering>(owner).unwrap().state = EnterState::Ready;
        assert_eq!(
            transmit(&mut harness, owner, 10.0),
            Err(Retcode::CUR_SCENE_IS_NULL)
        );
        assert_eq!(token(&harness, owner), login);
        assert!(harness.world.get::<QueuedTransfer>(owner).is_none());
    }

    #[test]
    fn a_move_held_behind_a_newer_entry_waits_for_that_entry_to_post() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        transmit(&mut harness, owner, 10.0).unwrap();
        transmit(&mut harness, owner, 20.0).unwrap();
        harness.ready_and_init(testing::OWNER);
        harness.done_and_post(testing::OWNER);

        transmit(&mut harness, owner, 30.0).unwrap();
        transmit(&mut harness, owner, 40.0).unwrap();
        fire_due(&mut harness.world, &mut |_| {});
        assert_eq!(heading_x(&harness, owner), Some(30.0));

        harness.ready_and_init(testing::OWNER);
        harness.done_and_post(testing::OWNER);
        fire_due(&mut harness.world, &mut |_| {});
        assert_eq!(heading_x(&harness, owner), Some(40.0));
    }

    #[test]
    fn a_held_move_answers_a_refusing_check_at_once() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        transmit(&mut harness, owner, 10.0).unwrap();
        harness
            .world
            .insert_resource(Checks { ask: refuse_the_room });
        let room = TransferDest::Pos {
            scene_id: testing::ROOM,
            pos: Vec3::ZERO,
            rot: None,
        };

        let refused = transmit_if(&mut harness, owner, room, |_, _| Ok(()));

        assert_eq!(refused, Err(Retcode::FAIL));
        assert!(harness.world.get::<QueuedTransfer>(owner).is_none());
    }

    #[test]
    fn a_held_transmit_replaces_a_transmit_entry_left_unanswered_too_long() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        transmit(&mut harness, owner, 10.0).unwrap();
        let unanswered = token(&harness, owner);
        transmit(&mut harness, owner, 20.0).unwrap();

        pass(&mut harness, STALLED_ENTRY - Duration::from_millis(1));
        assert_eq!(token(&harness, owner), unanswered);

        pass(&mut harness, Duration::from_millis(1));
        assert_ne!(token(&harness, owner), unanswered);
        assert_eq!(heading_x(&harness, owner), Some(20.0));
    }

    #[test]
    fn a_held_transmit_keeps_waiting_behind_an_entry_its_client_answered() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        transmit(&mut harness, owner, 10.0).unwrap();
        transmit(&mut harness, owner, 20.0).unwrap();
        harness.ready_and_init(testing::OWNER);
        let answered = token(&harness, owner);

        pass(&mut harness, STALLED_ENTRY);
        assert_eq!(token(&harness, owner), answered);

        harness.done_and_post(testing::OWNER);
        fire_due(&mut harness.world, &mut |_| {});
        assert_eq!(heading_x(&harness, owner), Some(20.0));
    }

    #[derive(Resource)]
    struct Unwanted;

    #[test]
    fn a_held_move_no_longer_wanted_when_it_runs_is_dropped() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        transmit(&mut harness, owner, 10.0).unwrap();
        let still_wanted = |world: &World, _| {
            if world.contains_resource::<Unwanted>() {
                return Err("unwanted");
            }
            Ok(())
        };
        transmit_if(&mut harness, owner, transmit_to(20.0), still_wanted).unwrap();

        harness.ready_and_init(testing::OWNER);
        harness.world.insert_resource(Unwanted);
        harness.done_and_post(testing::OWNER);
        fire_due(&mut harness.world, &mut |_| {});

        assert!(!is_entering(&harness.world, owner));
    }

    #[test]
    fn a_resent_transmit_waits_behind_the_entry_its_client_answered() {
        for state in [EnterState::Ready, EnterState::Initialized] {
            let mut harness = testing::harness();
            let owner = harness.entered_owner();
            transmit(&mut harness, owner, 10.0).unwrap();
            harness.world.get_mut::<Entering>(owner).unwrap().state = state;
            let answered = token(&harness, owner);

            assert_eq!(transmit(&mut harness, owner, 10.0), Ok(()));
            assert_eq!(token(&harness, owner), answered, "{state:?}");
        }
    }

    #[test]
    fn a_transmit_over_the_done_login_entry_waits_for_its_post() {
        let mut harness = testing::harness();
        let owner = harness.initialized_owner();
        done(&mut harness, owner);
        let login = token(&harness, owner);
        harness.clear_sent();

        assert_eq!(transmit(&mut harness, owner, 10.0), Ok(()));
        assert_eq!(token(&harness, owner), login);
        assert!(harness.sent::<PlayerEnterSceneNotify>().is_empty());

        post(&mut harness, owner);
        fire_due(&mut harness.world, &mut |_| {});
        let entering = harness.world.get::<Entering>(owner).copied().unwrap();
        assert_eq!(entering.dest.pos.x, 10.0);
        assert_eq!(harness.sent::<PlayerEnterSceneNotify>().len(), 1);
    }

    #[test]
    fn a_transmit_over_a_done_transmit_entry_waits_for_its_post() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        transmit(&mut harness, owner, 10.0).unwrap();
        harness.ready_and_init(testing::OWNER);
        done(&mut harness, owner);
        let first = token(&harness, owner);

        assert_eq!(transmit(&mut harness, owner, 20.0), Ok(()));
        assert_eq!(token(&harness, owner), first);
        post(&mut harness, owner);
        fire_due(&mut harness.world, &mut |_| {});
        let entering = harness.world.get::<Entering>(owner).copied().unwrap();
        assert_eq!(entering.dest.pos.x, 20.0);
    }

    #[test]
    fn a_transmit_still_replaces_an_unfinished_entry_of_another_kind_as_official() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let reason = TransferReason::TransPoint;
        begin_transfer(&mut harness.world, owner, waypoint(), reason).unwrap();
        harness.ready_and_init(testing::OWNER);
        let jumped = token(&harness, owner);

        assert_eq!(transmit(&mut harness, owner, 10.0), Ok(()));
        assert_ne!(token(&harness, owner), jumped);
    }

    #[test]
    fn a_resent_transmit_replaces_the_entry_its_client_never_answered() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        transmit(&mut harness, owner, 10.0).unwrap();
        let unanswered = token(&harness, owner);

        assert_eq!(transmit(&mut harness, owner, 10.0), Ok(()));
        assert_ne!(token(&harness, owner), unanswered);
    }

    #[test]
    fn a_newer_entry_drops_a_held_transmit() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        transmit(&mut harness, owner, 10.0).unwrap();
        transmit(&mut harness, owner, 20.0).unwrap();

        let (world, gm) = (&mut harness.world, TransferReason::Gm);
        begin_transfer_replacing(world, owner, transmit_to(30.0), gm, Replace::Unfinished).unwrap();
        harness.ready_and_init(testing::OWNER);
        harness.done_and_post(testing::OWNER);
        fire_due(&mut harness.world, &mut |_| {});

        assert!(!is_entering(&harness.world, owner));
    }

    #[test]
    fn a_refused_replacing_transfer_keeps_the_unanswered_entry() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let jumped = jump_in_place(&mut harness.world, owner).unwrap().unwrap();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .may_enter
            .push(|_, _, scene_id| scene_id != SceneId(3));

        let reason = TransferReason::TransPoint;
        let replace = Replace::Unanswered;
        let refused =
            begin_transfer_replacing(&mut harness.world, owner, waypoint(), reason, replace);

        assert_eq!(refused, Err(Retcode::FAIL));
        let entering = harness.world.get::<Entering>(owner).copied().unwrap();
        assert_eq!(entering.token, jumped);
    }

    #[test]
    fn a_may_enter_hook_refuses_the_transfer_before_it_starts() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .may_enter
            .push(|_, _, scene_id| scene_id != testing::ROOM);
        let reason = TransferReason::TransPoint;
        let room = TransferDest::Pos {
            scene_id: testing::ROOM,
            pos: Vec3::ZERO,
            rot: None,
        };

        let refused = begin_transfer(&mut harness.world, owner, room, reason);

        assert_eq!(refused, Err(Retcode::FAIL));
        assert!(!is_entering(&harness.world, owner));

        let started = begin_transfer(&mut harness.world, owner, waypoint(), reason);

        assert!(matches!(started, Ok(TransferStart::Started(_))));
    }

    #[derive(Resource)]
    struct Asked(SceneEnter);

    fn refuse_the_room(world: &mut World, check: &Check) -> Verdict {
        let Check::SceneEnter(enter) = check else {
            return Verdict::Allow;
        };
        world.insert_resource(Asked(*enter));

        match enter.to {
            testing::ROOM | testing::HOME => Verdict::Deny("no rooms".into()),
            _ => Verdict::Allow,
        }
    }

    #[test]
    fn a_denied_cross_world_transfer_keeps_the_player_in_this_world() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness
            .world
            .insert_resource(Checks { ask: refuse_the_room });
        let home = TransferDest::Born { scene_id: testing::HOME };

        let refused = begin_transfer(&mut harness.world, owner, home, TransferReason::EnterHome);

        assert_eq!(refused, Err(Retcode::FAIL));
        assert!(harness.world.get::<LeavingWorld>(owner).is_none());
        harness.settle();
        assert!(harness.events::<CrossWorldTransfer>().is_empty());
        assert_eq!(harness.world.resource::<Asked>().0.to, testing::HOME);
    }

    #[test]
    fn a_denied_scene_enter_check_keeps_the_player_where_they_are() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness
            .world
            .insert_resource(Checks { ask: refuse_the_room });
        let at = Vec3::new(1.0, 2.0, 3.0);
        let room = TransferDest::Pos { scene_id: testing::ROOM, pos: at, rot: None };

        let refused = begin_transfer(&mut harness.world, owner, room, TransferReason::Gm);

        assert_eq!(refused, Err(Retcode::FAIL));
        assert!(!is_entering(&harness.world, owner));
        let presence = harness.world.get::<ScenePresence>(owner).unwrap();
        assert_eq!(presence.scene_id, SceneId(3));
        let asked = harness.world.resource::<Asked>().0;
        let expected = SceneEnter {
            uid: harness.owner,
            from: SceneId(3),
            to: testing::ROOM,
            pos: at,
            reason: TransferReason::Gm.code(),
        };
        assert_eq!(asked, expected);
    }

    #[test]
    fn an_allowed_scene_enter_check_lets_the_transfer_start() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness
            .world
            .insert_resource(Checks { ask: refuse_the_room });

        let started = begin_transfer(&mut harness.world, owner, waypoint(), TransferReason::Gm);

        assert!(matches!(started, Ok(TransferStart::Started(_))));
        assert_eq!(harness.world.resource::<Asked>().0.to, SceneId(3));
    }

    #[test]
    fn begin_transfer_pushes_player_enter_scene_notify_with_the_new_token() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.clear_sent();
        let started = begin_transfer(
            &mut harness.world,
            owner,
            waypoint(),
            TransferReason::TransPoint,
        );
        let Ok(TransferStart::Started(token)) = started else {
            panic!("transfer not started: {started:?}");
        };

        let sent = harness.sent::<PlayerEnterSceneNotify>();
        assert_eq!(sent.len(), 1);
        let (to, notify) = &sent[0];
        assert_eq!(*to, Recipient::Player(harness.owner));
        assert_eq!(notify.enter_scene_token, token.0);
        assert_eq!(notify.scene_id, 3);
        assert_eq!(notify.prev_scene_id, 3);
        assert_eq!(notify.r#type, EnterType::ENTER_GOTO);
        assert_eq!(notify.enter_reason, 42);
        assert_eq!(notify.target_uid, harness.owner.0);
        assert_eq!(notify.world_type, 1);
    }

    #[test]
    fn a_cross_world_destination_emits_once_and_holds_off_another_transfer() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.clear_sent();
        let home = TransferDest::Born { scene_id: testing::HOME };
        let started = begin_transfer(
            &mut harness.world,
            owner,
            home.clone(),
            TransferReason::EnterHome,
        );
        assert_eq!(started, Ok(TransferStart::OtherWorld));
        harness.settle();
        assert_eq!(
            harness.events::<CrossWorldTransfer>(),
            [CrossWorldTransfer {
                uid: harness.owner,
                dest: CrossWorldDest {
                    kind: WorldKind::Home,
                    owner: harness.owner,
                    dest: home.clone(),
                },
                reason: TransferReason::EnterHome,
            }]
        );
        assert!(harness.world.get::<Entering>(owner).is_none());
        assert!(harness.sent::<PlayerEnterSceneNotify>().is_empty());
        assert_eq!(
            begin_transfer(&mut harness.world, owner, home, TransferReason::EnterHome),
            Err(Retcode::IN_TRANSFER)
        );
        harness.settle();
        assert_eq!(harness.events::<CrossWorldTransfer>().len(), 1);
    }

    #[test]
    fn jump_in_place_reenters_the_current_scene_at_the_current_position() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let location = *harness.world.get::<PlayerLocation>(owner).unwrap();
        let token = jump_in_place(&mut harness.world, owner).unwrap();
        assert!(token.is_some());
        let entering = *harness.world.get::<Entering>(owner).unwrap();
        assert_eq!(entering.dest.scene_id, SceneId(3));
        assert_eq!(
            (entering.dest.pos, entering.dest.rot),
            (location.pos, location.rot)
        );
        assert_eq!(entering.origin.same_scene(), SameScene::Yes);
        assert_eq!(entering.enter_type, EnterType::ENTER_GOTO);
    }

    #[test]
    fn jump_in_place_uses_host_from_single_to_mp() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        jump_in_place(&mut harness.world, owner).unwrap();
        let entering = harness.world.get::<Entering>(owner).unwrap();
        assert_eq!(entering.reason, TransferReason::HostFromSingleToMp);
    }

    #[test]
    fn jump_in_place_mid_entry_is_skipped() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        begin_transfer(
            &mut harness.world,
            owner,
            waypoint(),
            TransferReason::TransPoint,
        )
        .unwrap();
        assert_eq!(jump_in_place(&mut harness.world, owner), Ok(None));
        let outside = harness.add_player(Uid(20));
        assert_eq!(
            jump_in_place(&mut harness.world, outside),
            Err(Retcode::CUR_SCENE_IS_NULL)
        );
    }

    #[test]
    fn is_entering_follows_the_entering_component() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        assert!(!is_entering(&harness.world, owner));
        let login = LoginEnter { kind: LoginEnterKind::Fresh };
        harness.set_layout(SceneId(3), testing::layout());
        begin_login_enter(&mut harness.world, owner, login).unwrap();
        assert!(is_entering(&harness.world, owner));
        assert_eq!(
            begin_login_enter(&mut harness.world, owner, login),
            Err(Retcode::IN_TRANSFER)
        );
    }

    #[test]
    fn an_unanswered_goto_is_not_past_ready_until_the_client_answers() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        assert!(!past_enter_ready(&harness.world, owner));

        let reason = TransferReason::Gm;
        begin_transfer(&mut harness.world, owner, waypoint(), reason).unwrap();
        assert!(is_entering(&harness.world, owner));
        assert!(!past_enter_ready(&harness.world, owner));

        let ctx = harness.ctx(harness.owner);
        let token = harness.world.get::<Entering>(owner).unwrap().token.0;
        let ready = EnterSceneReadyReq {
            enter_scene_token: token,
            ..EnterSceneReadyReq::default()
        };

        on_enter_scene_ready(&mut harness.world, &ctx, ready);
        assert!(past_enter_ready(&harness.world, owner));

        let init = SceneInitFinishReq {
            enter_scene_token: token,
            ..SceneInitFinishReq::default()
        };

        on_scene_init_finish(&mut harness.world, &ctx, init);
        harness.done_and_post(harness.owner);
        assert!(!past_enter_ready(&harness.world, owner));
    }

    #[test]
    fn a_move_out_of_the_world_is_past_ready() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let home = TransferDest::Born { scene_id: testing::HOME };

        let started = begin_transfer(&mut harness.world, owner, home, TransferReason::EnterHome);

        assert_eq!(started, Ok(TransferStart::OtherWorld));
        assert!(past_enter_ready(&harness.world, owner));
    }

    #[test]
    fn a_relogin_mid_entry_replaces_the_old_entry_and_finishes() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let dungeon = TransferDest::Pos {
            scene_id: testing::DUNGEON,
            pos: Vec3::ZERO,
            rot: None,
        };

        begin_transfer(
            &mut harness.world,
            owner,
            dungeon,
            TransferReason::DungeonEnter,
        )
        .unwrap();
        let old = harness.world.get::<Entering>(owner).unwrap().token;
        let relogin = LoginEnter { kind: LoginEnterKind::Relogin };

        let token = begin_login_enter(&mut harness.world, owner, relogin).unwrap();

        let entering = *harness.world.get::<Entering>(owner).unwrap();
        assert_ne!(token, old);
        assert_eq!(entering.token, token);
        assert_eq!(entering.origin, Origin::Login(LoginEnterKind::Relogin));
        assert_eq!(scene_entity(&harness.world, testing::DUNGEON), None);
        harness.ready_and_init(harness.owner);
        harness.done_and_post(harness.owner);
        let presence = harness.world.get::<ScenePresence>(owner).unwrap();
        assert_eq!(presence.scene_id, SceneId(3));
        assert_eq!(scene_entity(&harness.world, testing::DUNGEON), None);
    }

    #[test]
    fn a_refused_relogin_keeps_the_old_entry() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let guest = harness.add_player(Uid(20));
        harness.arrive_until_init(Uid(20));
        harness.done_and_post(Uid(20));
        let dungeon = TransferDest::Pos {
            scene_id: testing::DUNGEON,
            pos: Vec3::ZERO,
            rot: None,
        };

        begin_transfer(
            &mut harness.world,
            guest,
            dungeon,
            TransferReason::DungeonEnter,
        )
        .unwrap();
        let old = *harness.world.get::<Entering>(guest).unwrap();
        let relogin = LoginEnter { kind: LoginEnterKind::Relogin };

        assert_eq!(
            begin_login_enter(&mut harness.world, guest, relogin),
            Err(Retcode::FAIL)
        );

        assert_eq!(harness.world.get::<Entering>(guest), Some(&old));
        assert!(scene_entity(&harness.world, testing::DUNGEON).is_some());
    }

    #[test]
    fn only_the_first_entry_of_a_session_is_a_first_login_enter() {
        let mut harness = testing::harness();
        harness.initialized_owner();
        let first = harness.sent::<PlayerEnterSceneNotify>();
        assert!(first[0].1.is_first_login_enter_scene);
        harness.done_and_post(harness.owner);
        let owner = harness.player(harness.owner);
        harness.clear_sent();

        begin_transfer(
            &mut harness.world,
            owner,
            waypoint(),
            TransferReason::TransPoint,
        )
        .unwrap();
        harness.world.entity_mut(owner).remove::<Entering>();
        let relogin = LoginEnter { kind: LoginEnterKind::Relogin };
        begin_login_enter(&mut harness.world, owner, relogin).unwrap();

        let later = harness.sent::<PlayerEnterSceneNotify>();
        assert_eq!(later.len(), 2);
        assert!(
            later
                .iter()
                .all(|(_, notify)| !notify.is_first_login_enter_scene)
        );
    }

    /// Walks to `valid` and a step past it, then logs in again up to init finish.
    fn relogged_after_walking(harness: &mut Harness, owner: Entity, valid: Vec3) -> Destination {
        let avatar = current_avatar(&harness.world, owner).unwrap();
        let then = valid + Vec3::new(1.0, 0.0, 0.0);
        harness.walk_past_last_valid(harness.owner, avatar, valid, then);
        let relogin = LoginEnter { kind: LoginEnterKind::Relogin };
        begin_login_enter(&mut harness.world, owner, relogin).unwrap();
        let dest = harness.world.get::<Entering>(owner).unwrap().dest;
        harness.ready_and_init(harness.owner);

        dest
    }

    #[test]
    fn each_relogin_while_still_in_the_scene_resumes_at_the_live_last_valid_position() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let first = Vec3::new(11.0, 2.0, 3.0);
        let dest = relogged_after_walking(&mut harness, owner, first);
        assert_eq!((dest.scene_id, dest.pos), (SceneId(3), first));
        let location = harness.world.get::<PlayerLocation>(owner).unwrap();
        assert_eq!(location.pos, first);

        harness.done_and_post(harness.owner);
        let second = Vec3::new(21.0, 2.0, 3.0);
        let dest = relogged_after_walking(&mut harness, owner, second);
        assert_eq!(dest.pos, second);
    }

    #[test]
    fn an_arrival_is_not_a_first_login_enter() {
        let mut harness = testing::harness();
        harness.entered_owner();
        harness.add_player(Uid(20));
        harness.clear_sent();

        harness.arrive_until_init(Uid(20));

        let sent = harness.sent::<PlayerEnterSceneNotify>();
        assert_eq!(sent[0].0, Recipient::Player(Uid(20)));
        assert!(!sent[0].1.is_first_login_enter_scene);
    }

    #[test]
    fn set_return_location_is_where_resume_from_a_dungeon_goes() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        harness.world.entity_mut(owner).insert(SavedPresence {
            cur_scene: Some(testing::DUNGEON),
            ..SavedPresence::default()
        });

        let pos = Vec3::new(4.0, 5.0, 6.0);
        set_return_location(&mut harness.world, owner, SceneId(3), pos, Vec3::ZERO);
        let Ok(Resolved::Here(dest)) = resolve(&harness.world, owner, &TransferDest::Resume) else {
            panic!("resume did not resolve here");
        };

        assert_eq!((dest.scene_id, dest.pos), (SceneId(3), pos));
    }

    #[test]
    fn a_return_location_set_from_a_home_is_where_resume_goes() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        let pos = Vec3::new(7.0, 8.0, 9.0);
        set_return_location(&mut harness.world, owner, SceneId(3), pos, Vec3::ZERO);
        let saved = harness.world.get::<SavedPresence>(owner).unwrap();
        assert!(saved.resume_at_prev);
        let Ok(Resolved::Here(dest)) = resolve(&harness.world, owner, &TransferDest::Resume) else {
            panic!("resume did not resolve here");
        };

        assert_eq!((dest.scene_id, dest.pos), (SceneId(3), pos));
    }

    #[test]
    fn a_big_world_entry_clears_the_resume_flag() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        set_return_location(
            &mut harness.world,
            owner,
            SceneId(3),
            Vec3::ZERO,
            Vec3::ZERO,
        );
        harness.transfer(owner, waypoint(), TransferReason::TransPoint);
        let saved = harness.world.get::<SavedPresence>(owner).unwrap();
        assert!(!saved.resume_at_prev);
        assert_eq!(saved.cur_scene, Some(SceneId(3)));
    }

    #[test]
    fn entries_into_one_scene_share_its_begin_time_and_transaction() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let first = harness.sent::<PlayerEnterSceneNotify>().remove(0).1;
        let later = UnixMillis(first.scene_begin_time + 60_000);
        harness.world.resource_mut::<WallClock>().set(later);
        harness.add_player(Uid(20));
        harness.clear_sent();

        harness.arrive_until_init(Uid(20));

        let second = harness.sent::<PlayerEnterSceneNotify>().remove(0).1;
        assert_eq!(second.scene_begin_time, first.scene_begin_time);
        assert_eq!(second.scene_transaction, first.scene_transaction);
    }

    #[test]
    fn the_enter_notify_names_the_active_tags_of_the_destination() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.clear_sent();

        begin_transfer(
            &mut harness.world,
            owner,
            waypoint(),
            TransferReason::TransPoint,
        )
        .unwrap();

        let notify = harness.sent::<PlayerEnterSceneNotify>().remove(0).1;
        assert_eq!(
            notify.scene_tag_id_list,
            [testing::DEFAULT_TAG.0, testing::COND_TAG.0]
        );
    }

    #[test]
    fn scene_transaction_has_four_dash_separated_parts() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.clear_sent();
        let point = TransferDest::Point {
            scene_id: SceneId(3),
            point_id: PointId(testing::WAYPOINT.0),
        };

        begin_transfer(&mut harness.world, owner, point, TransferReason::TransPoint).unwrap();
        let notify = harness.sent::<PlayerEnterSceneNotify>().remove(0).1;
        let parts: Vec<&str> = notify.scene_transaction.split('-').collect();
        assert_eq!(parts.len(), 4);
        assert_eq!(parts[0], "3");
        assert_eq!(parts[1], "1");
        assert_eq!(parts[2], "1700000000");
        assert_eq!(parts[3].len(), 5);
    }
}
