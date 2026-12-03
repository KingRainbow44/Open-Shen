//! Official `SceneTransferGuardComp`: a play holds a world scene for the players it moves in.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_types::{SceneId, Uid, UnixMillis, Vec3};

use crate::enter::{ScenePresence, TransferReason};
use crate::events::{LeftScene, TransferFinished, TransferGuardKick};
use crate::kind::SceneKind;
use crate::scene::{SceneRoot, players_in_scene, scene_entity};

/// Official's timeout when the play names no duration.
const DEFAULT_DURATION: Duration = Duration::from_secs(60);

/// Official checks the guard on its scene timer.
const GUARD_PERIOD: Duration = Duration::from_secs(1);

/// Official `checkTransferGuardParam`: one point per player of a full world.
const MAX_POINTS: usize = 4;

/// Official `WHITE_ENTER_REASON_SET` minus `TRANSFER_GUARD_STOP`, which no stop here sends.
const WHITE_REASONS: [TransferReason; 8] = [
    TransferReason::Login,
    TransferReason::Gm,
    TransferReason::Revival,
    TransferReason::TeamKick,
    TransferReason::TeamJoin,
    TransferReason::TeamBack,
    TransferReason::HostFromSingleToMp,
    TransferReason::GalleryBack,
];

/// Official `TransferGuardParam`, the fields its coin collect caller sets.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GuardParam {
    /// Each guarded player and the position and rotation it is moved to.
    pub points: BTreeMap<Uid, (Vec3, Vec3)>,
    pub entered: BTreeSet<Uid>,
    pub allowed: Vec<TransferReason>,
    /// Zero is official's 60 s.
    pub duration: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum GuardRefused {
    #[error("a transfer guard runs only on a big world scene")]
    NotWorldScene,
    #[error("the scene's transfer guard already runs")]
    AlreadyStarted,
    #[error("the scene runs no transfer guard")]
    NotStarted,
    #[error("a transfer guard holds four players at most")]
    TooManyPoints,
    #[error("the scene owner is not guarded")]
    OwnerNotGuarded,
    #[error("an entered player is not guarded")]
    EnteredNotGuarded,
}

/// On the scene entity while the guard runs.
#[derive(Component, Debug)]
pub struct TransferGuard {
    points: BTreeMap<Uid, (Vec3, Vec3)>,
    entered: BTreeSet<Uid>,
    allowed: Vec<TransferReason>,
    timeout: UnixMillis,
    attached: bool,
    timer: TimerId,
}

impl TransferGuard {
    pub fn guards(&self, uid: Uid) -> bool {
        self.points.contains_key(&uid)
    }

    pub fn entered(&self) -> &BTreeSet<Uid> {
        &self.entered
    }
}

pub(crate) fn register(r: &mut Registrar) {
    r.on_event(on_transfer_finished);
    r.on_event(on_left_scene);
}

/// Official `startTransferGuard` without its transfer on start, which its callers here never ask.
pub fn start_guard(
    world: &mut World,
    scene: Entity,
    param: GuardParam,
) -> Result<(), GuardRefused> {
    let root = world.get::<SceneRoot>(scene).copied();
    let Some(root) = root.filter(|root| root.kind == SceneKind::BigWorld) else {
        return Err(GuardRefused::NotWorldScene);
    };
    if world.get::<TransferGuard>(scene).is_some() {
        return Err(GuardRefused::AlreadyStarted);
    }
    if param.points.len() > MAX_POINTS {
        return Err(GuardRefused::TooManyPoints);
    }
    if !param.points.contains_key(&root.owner) {
        return Err(GuardRefused::OwnerNotGuarded);
    }
    if !param
        .entered
        .iter()
        .all(|uid| param.points.contains_key(uid))
    {
        return Err(GuardRefused::EnteredNotGuarded);
    }

    let duration = match param.duration {
        Duration::ZERO => DEFAULT_DURATION,
        duration => duration,
    };
    let timeout = world.resource::<WallClock>().now().saturating_add(duration);
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: GUARD_PERIOD,
        repeat: Repeat::Every(GUARD_PERIOD),
        owner: scene,
        callback: on_guard_timer,
        payload: 0,
    };
    let timer = schedule(world, spec).expect("a wall timer with a non-zero period");

    world.entity_mut(scene).insert(TransferGuard {
        points: param.points,
        entered: param.entered,
        allowed: param.allowed,
        timeout,
        attached: false,
        timer,
    });

    Ok(())
}

/// Official `attachTransferGuard`: the play now owns the guard's end, its timeout no longer counts.
pub fn attach_guard(world: &mut World, scene: Entity) -> Result<(), GuardRefused> {
    let mut guard = world
        .get_mut::<TransferGuard>(scene)
        .ok_or(GuardRefused::NotStarted)?;
    guard.attached = true;

    Ok(())
}

/// Official `stopTransferGuard(false)`: nobody is moved back.
pub fn stop_guard(world: &mut World, scene: Entity) {
    let Ok(mut entity) = world.get_entity_mut(scene) else {
        return;
    };
    let Some(guard) = entity.take::<TransferGuard>() else {
        return;
    };
    cancel(world, guard.timer);
}

/// Official `checkJumpToSceneValid` on the current scene's guard.
pub fn guard_refuses_jump(world: &World, player: Entity, reason: TransferReason) -> bool {
    world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| refuses(world, presence.scene, player, reason))
}

/// Official `checkJumpToSceneValid` on the destination scene's guard, which official asks first.
pub fn guard_refuses_entry(
    world: &World,
    player: Entity,
    scene_id: SceneId,
    reason: TransferReason,
) -> bool {
    scene_entity(world, scene_id).is_some_and(|scene| refuses(world, scene, player, reason))
}

/// A guarded player moves only for a white reason or one the guard allows.
fn refuses(world: &World, scene: Entity, player: Entity, reason: TransferReason) -> bool {
    let Some(guard) = world.get::<TransferGuard>(scene) else {
        return false;
    };
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    if !uid.is_some_and(|uid| guard.guards(uid)) {
        return false;
    }

    !WHITE_REASONS.contains(&reason) && !guard.allowed.contains(&reason)
}

/// Official `checkMpSceneEnterable(0)`: uid 0 is never guarded, so a running guard unlists.
pub fn guard_unlists(world: &World, scene: Entity) -> bool {
    world.get::<TransferGuard>(scene).is_some()
}

fn on_guard_timer(world: &mut World, fired: Fired) {
    check_guard(world, fired.owner);
}

/// Official `onTimer`: strangers are kicked, then an unattached guard past its timeout stops.
fn check_guard(world: &mut World, scene: Entity) {
    let Some(guard) = world.get::<TransferGuard>(scene) else {
        return;
    };
    let owner = world.get::<SceneRoot>(scene).map(|root| root.owner);
    let strangers: Vec<Uid> = players_in_scene(world, scene)
        .into_iter()
        .filter(|&uid| Some(uid) != owner && !guard.guards(uid))
        .collect();
    let now = world.resource::<WallClock>().now();
    let expired = !guard.attached && now >= guard.timeout;

    for uid in strangers {
        emit(world, TransferGuardKick { uid });
    }
    if expired {
        stop_guard(world, scene);
    }
}

/// Official `onPlayerPostEnterScene`, which a jump within the scene runs too.
fn on_transfer_finished(world: &mut World, event: &TransferFinished) {
    let Some(mut guard) = guard_of(world, event.scene_id) else {
        return;
    };
    if guard.guards(event.uid) {
        guard.entered.insert(event.uid);
    }
}

/// Official `onPlayerLeaveScene`: a player gone from the scene is no longer guarded.
fn on_left_scene(world: &mut World, event: &LeftScene) {
    let Some(mut guard) = guard_of(world, event.scene_id) else {
        return;
    };
    guard.points.remove(&event.uid);
    guard.entered.remove(&event.uid);
}

fn guard_of(world: &mut World, scene_id: SceneId) -> Option<Mut<'_, TransferGuard>> {
    let scene = scene_entity(world, scene_id)?;
    world.get_mut::<TransferGuard>(scene)
}

#[cfg(test)]
mod tests {
    use open_shen_types::Retcode;

    use super::*;
    use crate::enter::{TransferDest, begin_transfer};
    use crate::testing::{DUNGEON, Harness, OWNER, harness};

    const GUEST: Uid = Uid(2);
    const STRANGER: Uid = Uid(3);

    fn point(x: f32) -> (Vec3, Vec3) {
        (Vec3::new(x, 0.0, 0.0), Vec3::default())
    }

    fn param(uids: &[Uid]) -> GuardParam {
        GuardParam {
            points: uids.iter().map(|&uid| (uid, point(uid.0 as f32))).collect(),
            ..GuardParam::default()
        }
    }

    fn guard(harness: &Harness, scene: Entity) -> Option<&TransferGuard> {
        harness.world.get::<TransferGuard>(scene)
    }

    fn pass(harness: &mut Harness, after: Duration) {
        let now = harness.world.resource::<WallClock>().now();
        harness
            .world
            .resource_mut::<WallClock>()
            .set(now.saturating_add(after));
    }

    #[test]
    fn a_guard_starts_only_on_a_world_scene_holding_its_owner() {
        let mut harness = harness();
        let world_scene = harness.big_world();
        let dungeon = harness.scene(DUNGEON, SceneKind::Dungeon);

        let started = start_guard(&mut harness.world, dungeon, param(&[OWNER]));
        assert_eq!(started, Err(GuardRefused::NotWorldScene));
        let started = start_guard(&mut harness.world, world_scene, param(&[GUEST]));
        assert_eq!(started, Err(GuardRefused::OwnerNotGuarded));
        let five = [OWNER, GUEST, STRANGER, Uid(4), Uid(5)];
        let started = start_guard(&mut harness.world, world_scene, param(&five));
        assert_eq!(started, Err(GuardRefused::TooManyPoints));
        let mut outside = param(&[OWNER]);
        outside.entered.insert(GUEST);
        let started = start_guard(&mut harness.world, world_scene, outside);
        assert_eq!(started, Err(GuardRefused::EnteredNotGuarded));
        assert!(guard(&harness, world_scene).is_none());

        let started = start_guard(&mut harness.world, world_scene, param(&[OWNER, GUEST]));
        assert_eq!(started, Ok(()));
        let again = start_guard(&mut harness.world, world_scene, param(&[OWNER]));
        assert_eq!(again, Err(GuardRefused::AlreadyStarted));
        assert!(guard(&harness, world_scene).is_some_and(|guard| guard.guards(GUEST)));
    }

    #[test]
    fn an_unattached_guard_stops_after_official_60_s_and_an_attached_one_runs_on() {
        let mut harness = harness();
        let scene = harness.big_world();
        start_guard(&mut harness.world, scene, param(&[OWNER])).unwrap();

        pass(&mut harness, Duration::from_secs(59));
        check_guard(&mut harness.world, scene);
        assert!(guard(&harness, scene).is_some());
        pass(&mut harness, Duration::from_secs(1));
        check_guard(&mut harness.world, scene);
        assert!(guard(&harness, scene).is_none());

        start_guard(&mut harness.world, scene, param(&[OWNER])).unwrap();
        attach_guard(&mut harness.world, scene).unwrap();
        pass(&mut harness, Duration::from_secs(600));
        check_guard(&mut harness.world, scene);
        assert!(guard(&harness, scene).is_some());
        stop_guard(&mut harness.world, scene);
        assert_eq!(
            attach_guard(&mut harness.world, scene),
            Err(GuardRefused::NotStarted)
        );
    }

    #[test]
    fn the_guard_kicks_each_player_in_its_scene_it_does_not_guard_but_the_owner() {
        let mut harness = harness();
        let scene = harness.big_world();
        let owner = harness.player(OWNER);
        harness.join(owner, scene);
        for uid in [GUEST, STRANGER] {
            let player = harness.add_player(uid);
            harness.join(player, scene);
        }
        start_guard(&mut harness.world, scene, param(&[OWNER, GUEST])).unwrap();

        check_guard(&mut harness.world, scene);
        harness.settle();

        let kicks = harness.events::<TransferGuardKick>();
        assert_eq!(kicks, [TransferGuardKick { uid: STRANGER }]);
    }

    #[test]
    fn a_guarded_players_arrival_counts_as_entered_and_its_leave_drops_it() {
        let mut harness = harness();
        let owner = harness.entered_owner();
        let scene = harness.big_world();
        let to_point = TransferDest::Pos {
            scene_id: SceneId(3),
            pos: point(1.0).0,
            rot: None,
        };
        begin_transfer(
            &mut harness.world,
            owner,
            to_point,
            TransferReason::DraftTransfer,
        )
        .unwrap();
        start_guard(&mut harness.world, scene, param(&[OWNER, GUEST])).unwrap();

        harness.ready_and_init(OWNER);
        harness.done_and_post(OWNER);
        assert!(guard(&harness, scene).is_some_and(|guard| guard.entered().contains(&OWNER)));

        let left = LeftScene {
            uid: OWNER,
            scene_id: SceneId(3),
        };
        emit(&mut harness.world, left);
        harness.settle();
        let guard = guard(&harness, scene).unwrap();
        assert!(!guard.guards(OWNER) && guard.entered().is_empty());
    }

    #[test]
    fn a_guarded_player_jumps_only_for_a_white_or_allowed_reason() {
        let mut harness = harness();
        let owner = harness.entered_owner();
        let scene = harness.big_world();
        let guest = harness.add_player(GUEST);
        harness.join(guest, scene);
        let mut guarded = param(&[OWNER]);
        guarded.allowed.push(TransferReason::Lua);
        start_guard(&mut harness.world, scene, guarded).unwrap();

        let refuses = |reason| guard_refuses_jump(&harness.world, owner, reason);
        assert!(refuses(TransferReason::TransPoint));
        assert!(!refuses(TransferReason::TeamBack));
        assert!(!refuses(TransferReason::Lua));
        assert!(!guard_refuses_jump(
            &harness.world,
            guest,
            TransferReason::TransPoint
        ));

        let away = TransferDest::Born { scene_id: DUNGEON };
        let jumped = begin_transfer(&mut harness.world, owner, away, TransferReason::TransPoint);
        assert_eq!(jumped, Err(Retcode::CUR_PLAY_CANNOT_TRANSFER));
    }

    #[test]
    fn a_guarded_player_not_yet_in_the_guarded_scene_enters_it_only_for_a_white_or_allowed_reason()
    {
        let mut harness = harness();
        let scene = harness.big_world();
        let dungeon = harness.scene(DUNGEON, SceneKind::Dungeon);
        let guest = harness.add_player(GUEST);
        harness.join(guest, dungeon);
        let mut guarded = param(&[OWNER, GUEST]);
        guarded.allowed.push(TransferReason::Lua);
        start_guard(&mut harness.world, scene, guarded).unwrap();
        let into = TransferDest::Pos {
            scene_id: SceneId(3),
            pos: point(2.0).0,
            rot: None,
        };

        let refused = begin_transfer(
            &mut harness.world,
            guest,
            into.clone(),
            TransferReason::TransPoint,
        );
        assert_eq!(refused, Err(Retcode::CUR_PLAY_CANNOT_TRANSFER));
        let allowed = begin_transfer(&mut harness.world, guest, into, TransferReason::Lua);
        assert!(allowed.is_ok());
    }

    #[test]
    fn a_running_guard_unlists_its_scene() {
        let mut harness = harness();
        let scene = harness.big_world();
        assert!(!guard_unlists(&harness.world, scene));

        start_guard(&mut harness.world, scene, param(&[OWNER])).unwrap();
        assert!(guard_unlists(&harness.world, scene));
        stop_guard(&mut harness.world, scene);
        assert!(!guard_unlists(&harness.world, scene));
    }
}
