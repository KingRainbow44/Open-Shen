//! One instance per dungeon scene of a world, kept on the scene entity: create, start, reset.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_types::{DungeonId, GroupId, PointId, SceneId, Uid};
use open_shen_world_gadget::MonsterDied;
use open_shen_world_gadget::{DungeonWorldLevel, SceneReviseLevel};
use open_shen_world_group::challenge::ChallengeFinished;
use open_shen_world_group::event::{GroupMonstersCleared, raise_now};
use open_shen_world_group::reset_instance_groups;
use open_shen_world_scene::area::reset_instance_forces;
use open_shen_world_scene::enter::{Entering, ScenePresence, TransferReason, set_return_location};
use open_shen_world_scene::events::{LeftScene, TransferFinished};
use open_shen_world_scene::level_config::reset_level_configs;
use open_shen_world_scene::scene::scene_entity;
use tracing::{debug, warn};

use crate::data::{notify_kills, notify_revise_level};
use crate::def::{DungeonDef, PlayType};
use crate::enter::{QuitReason, ReturnPoint, quit};
use crate::events::DungeonStarted;
use crate::level_config::add_rolled_level_config;
use crate::pass::{PassInput, PassState, PassTracker};
use crate::persistent;
use crate::revive::{ReviveState, revive_dead_avatars};
use crate::settle::{DungeonOutcome, settle, settle_with};

/// On the dungeon's scene entity; one per dungeon scene per world.
#[derive(Component, Clone, Debug)]
pub struct DungeonScene {
    pub def: DungeonDef,
    pub creator: Uid,
    pub phase: DungeonPhase,
    /// The scene clock when the instance started running.
    pub started_ms: Option<u64>,
    pub pass: PassTracker,
    pub revive: BTreeMap<Uid, ReviveState>,
    /// Entry order; a player drops out on quitting or leaving the scene.
    pub players: Vec<Uid>,
    /// Where `quit` returns to, kept for a restart.
    pub entry_point: Option<(SceneId, PointId)>,
    /// Activation order, the last is the newest.
    pub way_points: Vec<PointId>,
    pub slip_points: Vec<PointId>,
    /// Unix seconds of each list's newest activation, official's stamps; a save keeps neither.
    pub way_stamp: u64,
    pub slip_stamp: u64,
    pub kills: u32,
    pub timers: InstanceTimers,
    /// More than one player joined the creating entry, official `isMpDungeonMode`.
    pub multi_player: bool,
    /// Official `transaction_`, made at create; a reset keeps it.
    pub transaction: String,
    /// The creating plan's players, official `team_uid_set_`; nobody drops out of it.
    pub team: BTreeSet<Uid>,
    /// Official `is_reset_ban_`: a reset blocks way points, client and script, until the next arrival.
    pub reset_ban: bool,
    pub tower_time: TowerTime,
    pub challenge_left_times: ChallengeLeftTimes,
    /// Official `level_config_id_map_` by base `DungeonDataType`: the ids whose configs were added.
    pub level_config_ids: BTreeMap<u32, u32>,
    /// Not official: the dungeon `enter_from` left, which every quit re-enters.
    pub quit_to: Option<DungeonId>,
    /// Official `is_mark_reset_`: this persistent instance is not stored; a restart clears it.
    pub mark_reset: bool,
}

/// Official `challenge_left_time_map_`: seconds left at each timed challenge's finish.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChallengeLeftTimes(pub BTreeMap<(GroupId, u32), u32>);

impl ChallengeLeftTimes {
    /// Official `getChallengeLeftTime`: the least over the groups, none when none finished.
    pub fn least(&self, index: u32) -> Option<u32> {
        let times = self.0.iter().filter(|((_, held), _)| *held == index);
        times.map(|(_, left)| *left).min()
    }
}

/// Scene clock ms; 0 is unset, as official.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TowerTime {
    pub last_ms: u64,
    pub total_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DungeonPhase {
    Created,
    Running,
    Settled(DungeonOutcome),
    /// The settle's outcome stays: official `quitToOtherScene` reads it for `passJumpDungeon`.
    Closing(DungeonOutcome),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct InstanceTimers {
    pub time_limit: Option<TimerId>,
    pub countdown: Option<TimerId>,
}

impl DungeonScene {
    pub fn new(def: DungeonDef, creator: Uid, entry_point: Option<(SceneId, PointId)>) -> Self {
        Self {
            pass: PassTracker::new(def.pass.clone()),
            def,
            creator,
            phase: DungeonPhase::Created,
            started_ms: None,
            revive: BTreeMap::new(),
            players: Vec::new(),
            entry_point,
            way_points: Vec::new(),
            slip_points: Vec::new(),
            way_stamp: 0,
            slip_stamp: 0,
            kills: 0,
            timers: InstanceTimers::default(),
            multi_player: false,
            transaction: String::new(),
            team: BTreeSet::new(),
            reset_ban: false,
            tower_time: TowerTime::default(),
            challenge_left_times: ChallengeLeftTimes::default(),
            level_config_ids: BTreeMap::new(),
            quit_to: None,
            mark_reset: false,
        }
    }
}

/// Official `createTransaction`; the counter is process-wide, as official's static.
fn transaction(dungeon_id: DungeonId, owner: Uid, now_s: u64) -> String {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    transaction_text(dungeon_id, owner, now_s, counter)
}

fn transaction_text(dungeon_id: DungeonId, owner: Uid, now_s: u64, counter: u32) -> String {
    format!("{}-{}-{now_s}-{counter}", dungeon_id.0, owner.0)
}

/// The dungeon scene the player stands in, when it holds an instance.
pub fn dungeon_of(world: &World, player: Entity) -> Option<Entity> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    world.get::<DungeonScene>(scene).map(|_| scene)
}

/// 041's `InfoHooks::dungeon_id`, official `DungeonScene::getDungeonId`.
pub(crate) fn scene_dungeon_id(world: &World, scene: Entity) -> Option<DungeonId> {
    Some(world.get::<DungeonScene>(scene)?.def.id)
}

pub(crate) fn scene_ms(world: &World, scene: Entity) -> u64 {
    world
        .get::<PausableClock>(scene)
        .map_or(0, PausableClock::now_ms)
}

/// Fresh or stored persistent groups; a dynamic level dungeon's at the world level it was made at.
pub(crate) fn create(
    world: &mut World,
    scene: Entity,
    def: DungeonDef,
    creator: Uid,
    entry_point: Option<(SceneId, PointId)>,
) {
    if def.dynamic_level {
        let level = owner_world_level(world);
        world.entity_mut(scene).insert(DungeonWorldLevel(level));
    }
    debug!("dungeon {} created by {creator}", def.id);
    // Official `DungeonScene` adds the row's `levelRevise` to every group member's level.
    let revise = SceneReviseLevel(def.level_revise);
    let owner = world.resource::<WorldOwner>().uid;
    let now_s = world.resource::<WallClock>().now().0 / 1000;
    let weights = def.level_configs.clone();
    let mut instance = DungeonScene::new(def, creator, entry_point);
    instance.transaction = transaction(instance.def.id, owner, now_s);
    world.entity_mut(scene).insert((revise, instance));
    // drop_unused can leave the scene entity, so the last instance's configs go first.
    reset_level_configs(world, scene);
    add_rolled_level_config(world, scene, &weights);
    reset_instance_groups(world, scene);
    reset_instance_forces(world, scene);
    persistent::restore(world, scene);
}

/// Official `getCreatedWorldLevel`: the world's level, which is its owner's.
fn owner_world_level(world: &World) -> u32 {
    let owner = world.resource::<WorldOwner>().uid;
    world
        .resource::<PlayerIndex>()
        .get(owner)
        .and_then(|player| world.get::<WorldLevel>(player))
        .map_or(0, |level| level.0)
}

/// Restart in place: the groups start over, the instance starts over as created.
pub(crate) fn reset(world: &mut World, scene: Entity) {
    let Some(old) = world.get::<DungeonScene>(scene).cloned() else {
        return;
    };
    for timer in [old.timers.time_limit, old.timers.countdown]
        .into_iter()
        .flatten()
    {
        cancel(world, timer);
    }
    for uid in &old.players {
        if let Some(player) = world.resource::<PlayerIndex>().get(*uid) {
            revive_dead_avatars(world, player);
        }
    }
    reset_instance_groups(world, scene);
    reset_instance_forces(world, scene);

    let mut fresh = DungeonScene::new(old.def, old.creator, old.entry_point);
    fresh.players = old.players;
    fresh.multi_player = old.multi_player;
    fresh.transaction = old.transaction;
    fresh.team = old.team;
    fresh.level_config_ids = old.level_config_ids;
    fresh.quit_to = old.quit_to;
    fresh.reset_ban = true;
    debug!("dungeon {} reset in place", fresh.def.id);
    world.entity_mut(scene).insert(fresh);
    start(world, scene);
}

/// Every arrival lifts the reset ban and gets the revise level; a closing one leaves.
pub(crate) fn on_transfer_finished(world: &mut World, finished: &TransferFinished) {
    let Some(scene) = scene_entity(world, finished.scene_id) else {
        return;
    };
    let Some(mut instance) = world.get_mut::<DungeonScene>(scene) else {
        return;
    };
    instance.reset_ban = false;
    let phase = instance.phase;
    if finished.reason == TransferReason::DungeonEnter {
        keep_return_location(world, finished.uid);
    }
    notify_revise_level(world, scene, finished.uid);
    if matches!(phase, DungeonPhase::Closing(_)) {
        send_out(world, finished.uid);
    }
}

/// A countdown quit refused while the player was in transfer lands here on arrival.
fn send_out(world: &mut World, uid: Uid) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    if let Err(error) = quit(world, player, QuitReason::CountdownElapsed) {
        warn!("{uid} stays in the closing dungeon: {error}");
    }
}

/// After the join, which wrote `prev_*` from where the player stood, so a logout uses the entrance.
fn keep_return_location(world: &mut World, uid: Uid) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    if let Some(back) = world.get::<ReturnPoint>(player).copied() {
        set_return_location(world, player, back.scene_id, back.pos, back.rot);
    }
}

/// Official sets `start_time_` at the instance's creation and on a reset; it notifies nothing.
pub(crate) fn start(world: &mut World, scene: Entity) {
    let now = scene_ms(world, scene);
    let Some(mut instance) = world.get_mut::<DungeonScene>(scene) else {
        return;
    };
    instance.phase = DungeonPhase::Running;
    instance.started_ms = Some(now);
    let limit = instance.pass.time_limit();
    let started = DungeonStarted {
        scene,
        dungeon_id: instance.def.id,
        players: instance.players.clone(),
    };

    if let Some(seconds) = limit {
        schedule_time_limit(world, scene, seconds, 0);
    }
    debug!("dungeon {} started", started.dungeon_id);
    emit(world, started);
}

/// Official `onTimer` fails the run once the elapsed seconds pass `limit_s`, so one later.
pub(crate) fn schedule_time_limit(world: &mut World, scene: Entity, limit_s: u32, elapsed_ms: u64) {
    let fire_s = u64::from(limit_s) + 1;
    let delay_ms = (fire_s * 1000).saturating_sub(elapsed_ms);
    let spec = TimerSpec {
        clock: Clock::Game(scene),
        delay: Duration::from_millis(delay_ms),
        repeat: Repeat::Once,
        owner: scene,
        callback: on_time_limit,
        payload: fire_s,
    };

    match schedule(world, spec) {
        Ok(timer) => {
            if let Some(mut instance) = world.get_mut::<DungeonScene>(scene) {
                instance.timers.time_limit = Some(timer);
            }
        }
        Err(error) => warn!("dungeon time limit not scheduled, it never runs out: {error}"),
    }
}

fn on_time_limit(world: &mut World, fired: Fired) {
    let seconds = u32::try_from(fired.payload).unwrap_or(u32::MAX);
    apply_input(world, fired.owner, &PassInput::Elapsed { seconds });
}

/// Feeds a running instance's pass rule and settles it on a final state.
pub fn apply_input(world: &mut World, scene: Entity, input: &PassInput) {
    let Some(mut instance) = world.get_mut::<DungeonScene>(scene) else {
        return;
    };
    if instance.phase != DungeonPhase::Running {
        return;
    }
    match instance.pass.apply(input) {
        PassState::Pending => {}
        PassState::Passed => settle(world, scene, DungeonOutcome::Success),
        PassState::Failed(reason) => settle(world, scene, DungeonOutcome::Fail(reason)),
    }
}

/// The seam's way in for inputs this crate cannot see, a finished quest among them.
pub fn pass_input(world: &mut World, player: Entity, input: PassInput) {
    if let Some(scene) = dungeon_of(world, player) {
        apply_input(world, scene, &input);
    }
}

pub(crate) fn on_monster_died(world: &mut World, died: &MonsterDied) {
    let Some(mut instance) = world.get_mut::<DungeonScene>(died.scene) else {
        return;
    };
    let counted = instance.phase == DungeonPhase::Running;
    if counted {
        instance.kills += 1;
    }
    if counted && instance.def.play == PlayType::FoggyMaze {
        notify_kills(world, died.scene);
    }
    let input = PassInput::MonsterKilled {
        monster: died.monster_id,
        monster_type: died.kind.code(),
    };
    apply_input(world, died.scene, &input);
}

pub(crate) fn on_group_monsters_cleared(world: &mut World, cleared: &GroupMonstersCleared) {
    if let Some(scene) = scene_entity(world, cleared.scene_id) {
        let input = PassInput::GroupMonstersCleared(cleared.group_id);
        apply_input(world, scene, &input);
    }
}

pub(crate) fn on_challenge_finished(world: &mut World, finished: &ChallengeFinished) {
    if let Some(scene) = scene_entity(world, finished.scene_id) {
        record_left_time(world, scene, finished);
        let input = PassInput::ChallengeFinished {
            index: finished.index,
            result: finished.result,
        };
        apply_input(world, scene, &input);
    }
}

/// Official only records a challenge whose conditions keep a time limit.
fn record_left_time(world: &mut World, scene: Entity, finished: &ChallengeFinished) {
    if finished.left_time_s == 0 {
        return;
    }
    let Some(mut instance) = world.get_mut::<DungeonScene>(scene) else {
        return;
    };

    let key = (finished.group_id, finished.index.0);
    instance
        .challenge_left_times
        .0
        .insert(key, finished.left_time_s);
}

/// A logout or a move away without `quit`; the scene itself goes with its last player.
pub(crate) fn on_left_scene(world: &mut World, left: &LeftScene) {
    // Left a retired instance of the scene it heads into: the fresh one keeps the player.
    let heading_back = world
        .resource::<PlayerIndex>()
        .get(left.uid)
        .and_then(|player| world.get::<Entering>(player))
        .is_some_and(|entering| entering.dest.scene_id == left.scene_id);
    if heading_back {
        return;
    }
    let Some(scene) = scene_entity(world, left.scene_id) else {
        return;
    };
    if let Some(mut instance) = world.get_mut::<DungeonScene>(scene) {
        instance.players.retain(|uid| *uid != left.uid);
    }
}

/// 039's despawning hook: official `playerLeave` cancels a run its last player leaves.
pub(crate) fn on_scene_despawning(world: &mut World, scene: Entity) {
    let running = world
        .get::<DungeonScene>(scene)
        .is_some_and(|instance| instance.phase == DungeonPhase::Running);
    if running {
        // Raised now: world-group's despawning hook drops the groups right after this one.
        settle_with(world, scene, DungeonOutcome::Cancel, raise_now);
        crate::tower::keep_despawned(world, scene);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::SceneForceLockNotify;
    use open_shen_types::{ConfigId, GroupId};
    use open_shen_world_gadget::monster::Monster;
    use open_shen_world_group::challenge::{ChallengeId, ChallengeIndex, ChallengeResult};
    use open_shen_world_group::group::{GroupMembers, MemberKind};
    use open_shen_world_group::{is_group_dead, set_group_dead, set_variable, variable};
    use open_shen_world_scene::area::{scene_forces, unlock_instance_force};
    use open_shen_world_scene::enter::{
        LoginEnter, LoginEnterKind, TransferDest, begin_login_enter, begin_transfer,
    };
    use open_shen_world_scene::location::SavedPresence;

    use super::*;
    use crate::enter::{EnterPlan, QuitReason, RestartReason, enter, quit, restart};
    use crate::events::DungeonLeft;
    use crate::settle::{DungeonSettled, FailReason};
    use crate::testing::*;

    #[test]
    fn a_dungeon_group_monster_spawns_at_its_script_level_plus_the_level_revise() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, REVISED);

        let group = harness.group(scene, MONSTER_GROUP_ID);

        let members = harness.world.get::<GroupMembers>(group).unwrap();
        let slime = members.get(MemberKind::Monster, ConfigId(1)).unwrap();
        let level = harness.world.get::<Monster>(slime).unwrap().level;
        assert_eq!(level, 47);
    }

    fn finish_challenge(harness: &mut Harness, group: GroupId, index: u32, left_time_s: u32) {
        let finished = ChallengeFinished {
            scene_id: DUNGEON_SCENE,
            group_id: group,
            index: ChallengeIndex(index),
            challenge_id: ChallengeId(1),
            trans_no: String::new(),
            result: ChallengeResult::Fail,
            time_cost_s: 0,
            left_time_s,
            uids: vec![OWNER],
        };
        on_challenge_finished(&mut harness.world, &finished);
    }

    #[test]
    fn a_challenge_left_time_is_the_least_over_its_groups_and_untimed_ones_are_left_out() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);

        finish_challenge(&mut harness, SETTLE_GROUP_ID, 999, 360);
        finish_challenge(&mut harness, MONSTER_GROUP_ID, 999, 200);
        finish_challenge(&mut harness, MONSTER_GROUP_ID, 2, 0);
        finish_challenge(&mut harness, SETTLE_GROUP_ID, 999, 410);

        let times = &harness.instance().challenge_left_times;
        assert_eq!(times.least(999), Some(200));
        assert_eq!(times.least(2), None);
        assert_eq!(times.0[&(SETTLE_GROUP_ID, 999)], 410);
    }

    fn pass(harness: &mut Harness, uid: Uid) {
        let player = harness.player(uid);
        pass_input(&mut harness.world, player, PassInput::QuestFinished(QUEST));
        harness.settle();
    }

    fn outcomes(harness: &Harness) -> Vec<DungeonOutcome> {
        let settled = harness.events::<DungeonSettled>();
        settled
            .iter()
            .map(|settled| settled.result.outcome)
            .collect()
    }

    #[test]
    fn the_entry_starts_the_instance_before_any_arrival() {
        let mut harness = Harness::new();
        let plan = EnterPlan {
            dungeon_id: FIGHT,
            entry_point: None,
            arrival: None,
            players: vec![harness.player(OWNER)],
        };

        enter(&mut harness.world, plan).unwrap();
        harness.settle();
        assert_eq!(harness.instance().phase, DungeonPhase::Running);
        assert!(harness.instance().started_ms.is_some());
        harness.arrive(OWNER);

        assert_eq!(harness.events::<DungeonStarted>().len(), 1);
    }

    #[test]
    fn a_kill_or_quest_input_that_passes_settles_with_success() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);

        pass(&mut harness, OWNER);

        assert_eq!(outcomes(&harness), [DungeonOutcome::Success]);
        let settled = DungeonPhase::Settled(DungeonOutcome::Success);
        assert_eq!(harness.instance().phase, settled);
    }

    #[test]
    fn settle_runs_once_when_pass_and_fail_race() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);

        pass(&mut harness, OWNER);
        settle(
            &mut harness.world,
            scene,
            DungeonOutcome::Fail(FailReason::Script),
        );
        harness.settle();

        assert_eq!(outcomes(&harness), [DungeonOutcome::Success]);
    }

    #[test]
    fn the_last_player_leaving_destroys_the_instance() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);

        quit(&mut harness.world, player, QuitReason::Client).unwrap();
        harness.settle();
        harness.arrive(OWNER);

        assert_eq!(harness.dungeon_scene(), None);
    }

    #[test]
    fn quitting_a_running_single_player_instance_settles_it_as_cancelled() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);

        quit(&mut harness.world, player, QuitReason::Client).unwrap();
        harness.settle();

        assert_eq!(outcomes(&harness), [DungeonOutcome::Cancel]);
        let left = harness.events::<DungeonLeft>();
        assert_eq!((left[0].uid, left[0].reason), (OWNER, QuitReason::Client));
    }

    #[test]
    fn logging_out_of_a_running_single_player_instance_settles_it_as_cancelled() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);

        open_shen_world_scene::enter::leave_world(&mut harness.world, player);
        harness.settle();

        assert_eq!(outcomes(&harness), [DungeonOutcome::Cancel]);
        assert_eq!(harness.events::<DungeonSettled>()[0].players[0].uid, OWNER);
        assert_eq!(harness.dungeon_scene(), None);
    }

    #[test]
    fn a_relogin_back_into_the_same_dungeon_keeps_the_player_on_its_list() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);
        let saved = SavedPresence {
            cur_scene: Some(DUNGEON_SCENE),
            ..SavedPresence::default()
        };
        harness.world.entity_mut(player).insert(saved);
        let relogin = LoginEnter {
            kind: LoginEnterKind::Relogin,
        };

        begin_login_enter(&mut harness.world, player, relogin).unwrap();
        harness.settle();
        harness.arrive(OWNER);

        assert_eq!(dungeon_of(&harness.world, player), Some(scene));
        assert_eq!(harness.instance().players, [OWNER]);
    }

    #[test]
    fn a_dungeon_group_hears_the_cancel_settle_of_a_logout() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        harness.load_settle_group();
        let player = harness.player(OWNER);
        harness.sequence();

        open_shen_world_scene::enter::leave_world(&mut harness.world, player);
        harness.settle();

        let sequence = harness.sequence();
        let settles: Vec<&String> = sequence
            .iter()
            .filter(|entry| entry.contains("settle"))
            .collect();
        assert_eq!(settles, ["7 settle 0"]);
    }

    #[test]
    fn a_two_player_plan_shares_one_instance() {
        let mut harness = Harness::new();
        harness.add_guest();

        harness.enter_together(&[OWNER, GUEST], DAILY);

        assert_eq!(harness.instance().players, [OWNER, GUEST]);
        assert_eq!(harness.instance().creator, OWNER);
        assert_eq!(harness.events::<DungeonStarted>().len(), 1);
    }

    #[test]
    fn an_arrival_into_a_closing_instance_is_sent_back_out() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        pass(&mut harness, OWNER);
        let player = harness.player(OWNER);
        let born = TransferDest::Born {
            scene_id: DUNGEON_SCENE,
        };
        begin_transfer(
            &mut harness.world,
            player,
            born,
            TransferReason::DungeonEnter,
        )
        .unwrap();
        harness.advance(Duration::from_secs(10));
        let closing = DungeonPhase::Closing(DungeonOutcome::Success);
        assert_eq!(harness.instance().phase, closing);

        harness.arrive(OWNER);

        let entering = harness.entering(OWNER).unwrap();
        assert_eq!(entering.dest.scene_id, BIG_WORLD);
        assert_eq!(entering.reason, TransferReason::DungeonQuit);
    }

    #[test]
    fn restart_resets_in_place_and_keeps_the_scene_entity() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, DAILY);
        pass(&mut harness, OWNER);
        let player = harness.player(OWNER);

        let restarted = restart(&mut harness.world, player, RestartReason::DailyRestart).unwrap();
        harness.settle();
        assert_eq!(harness.instance().phase, DungeonPhase::Running);
        harness.arrive(OWNER);

        assert_eq!(restarted, scene);
        assert_eq!(harness.dungeon_scene(), Some(scene));
        assert_eq!(harness.instance().phase, DungeonPhase::Running);
        assert_eq!(harness.instance().players, [OWNER]);
        assert_eq!(harness.events::<DungeonStarted>().len(), 2);
    }

    #[test]
    fn restart_starts_the_groups_over() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, DAILY);
        let group = harness.load_settle_group();
        set_variable(&mut harness.world, group, "x", 5).unwrap();
        set_group_dead(&mut harness.world, scene, GroupId(7));
        pass(&mut harness, OWNER);
        let player = harness.player(OWNER);

        restart(&mut harness.world, player, RestartReason::DailyRestart).unwrap();
        harness.settle();

        assert!(!is_group_dead(&harness.world, scene, GroupId(7)));
        let group = harness.load_settle_group();
        assert_eq!(variable(&harness.world, group, "x"), Some(0));
    }

    #[test]
    fn restart_locks_the_unlocked_forces() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, DAILY);
        unlock_instance_force(&mut harness.world, scene, 8);
        pass(&mut harness, OWNER);
        harness.sent::<SceneForceLockNotify>();
        let player = harness.player(OWNER);

        restart(&mut harness.world, player, RestartReason::DailyRestart).unwrap();
        harness.settle();

        assert!(scene_forces(&harness.world, scene).is_empty());
        let locks: Vec<Vec<u32>> = harness
            .sent::<SceneForceLockNotify>()
            .into_iter()
            .map(|(_, notify)| notify.force_id_list)
            .collect();
        assert_eq!(locks, [[8]]);
    }

    #[test]
    fn a_reenter_restarts_a_running_run_in_place_and_keeps_its_way_back() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);

        let restarted = restart(&mut harness.world, player, RestartReason::Reenter).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        assert_eq!(restarted, scene);
        assert_eq!(harness.instance().phase, DungeonPhase::Running);
        assert_eq!(harness.events::<DungeonStarted>().len(), 2);
        quit(&mut harness.world, player, QuitReason::Client).unwrap();
        harness.settle();

        let entering = harness.entering(OWNER).unwrap();
        assert_eq!(entering.dest.scene_id, BIG_WORLD);
        assert_eq!(entering.reason, TransferReason::DungeonQuit);
    }

    #[test]
    fn a_daily_restart_before_success_is_refused() {
        let mut harness = Harness::new();
        harness.enter(OWNER, DAILY);
        let player = harness.player(OWNER);

        let refused = restart(&mut harness.world, player, RestartReason::DailyRestart);

        assert!(refused.is_err());
        assert_eq!(harness.instance().phase, DungeonPhase::Running);
    }

    #[test]
    fn an_expired_time_limit_fails_the_dungeon() {
        let mut harness = Harness::new();
        harness.enter(OWNER, PLOT);

        harness.advance(Duration::from_secs(60));
        assert!(outcomes(&harness).is_empty());
        harness.advance(Duration::from_secs(2));

        let timed_out = DungeonOutcome::Fail(FailReason::TimeOut);
        assert_eq!(outcomes(&harness), [timed_out]);
    }

    #[test]
    fn the_settle_countdown_sends_everyone_back_to_the_entrance() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        pass(&mut harness, OWNER);

        harness.advance(Duration::from_secs(9));
        assert!(harness.entering(OWNER).is_none());
        harness.advance(Duration::from_secs(1));

        let entering = harness.entering(OWNER).unwrap();
        assert_eq!(entering.dest.scene_id, BIG_WORLD);
        assert_eq!(entering.dest.pos, ENTRANCE_TRAN_POS);
        assert_eq!(entering.reason, TransferReason::DungeonQuit);
        let left = harness.events::<DungeonLeft>();
        assert_eq!(left[0].reason, QuitReason::CountdownElapsed);
    }

    #[test]
    fn a_transaction_joins_the_dungeon_owner_seconds_and_counter() {
        let text = transaction_text(DungeonId(6), Uid(1), 1_700_000_000, 7);

        assert_eq!(text, "6-1-1700000000-7");
    }

    #[test]
    fn each_transaction_takes_the_next_counter() {
        let first = transaction(DungeonId(6), Uid(1), 5);
        let second = transaction(DungeonId(6), Uid(1), 5);

        assert!(first.starts_with("6-1-5-"));
        assert_ne!(first, second);
    }

    #[test]
    fn create_stamps_a_transaction_that_a_reset_keeps() {
        let mut harness = Harness::new();
        harness.enter(OWNER, DAILY);
        let stamped = harness.instance().transaction.clone();
        pass(&mut harness, OWNER);
        let player = harness.player(OWNER);

        restart(&mut harness.world, player, RestartReason::DailyRestart).unwrap();
        harness.settle();

        let start_s = START.0 / 1000;
        assert!(stamped.starts_with(&format!("{}-{}-{start_s}-", DAILY.0, OWNER.0)));
        assert_eq!(harness.instance().transaction, stamped);
    }

    #[test]
    fn the_entry_team_keeps_a_player_who_left_and_survives_a_reset() {
        let mut harness = Harness::new();
        harness.add_guest();
        harness.enter_together(&[OWNER, GUEST], DAILY);
        let guest = harness.player(GUEST);

        quit(&mut harness.world, guest, QuitReason::Client).unwrap();
        harness.settle();
        pass(&mut harness, OWNER);
        let owner = harness.player(OWNER);
        restart(&mut harness.world, owner, RestartReason::DailyRestart).unwrap();
        harness.settle();

        assert_eq!(harness.instance().players, [OWNER]);
        assert_eq!(harness.instance().team, [OWNER, GUEST].into());
    }

    #[test]
    fn a_dynamic_level_dungeon_keeps_the_world_level_it_was_created_at() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);
        harness.world.entity_mut(player).insert(WorldLevel(5));

        let scene = harness.enter(OWNER, TRIAL);

        let level = harness.world.get::<DungeonWorldLevel>(scene).copied();
        assert_eq!(level, Some(DungeonWorldLevel(5)));
    }
}
