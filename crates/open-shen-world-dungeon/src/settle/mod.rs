//! Settling a dungeon: the outcome, the event the player side grants from, the countdown.

pub mod statue;

use std::collections::HashMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_types::{DungeonId, ElementType, SkillDepotId, Uid, UnixMillis};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use tracing::{debug, warn};

use crate::def::SettleShow;
use crate::enter::{QuitReason, quit};
use crate::instance::{DungeonPhase, DungeonScene, scene_ms};
use crate::revive::revive_dead_avatars;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DungeonOutcome {
    Success,
    Fail(FailReason),
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailReason {
    TimeOut,
    AllDead,
    Challenge,
    Script,
    Quit,
    Gm,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettleResult {
    pub outcome: DungeonOutcome,
    pub use_time: Duration,
    /// `DungeonSettleNotify.close_time`.
    pub close_at: UnixMillis,
    pub creator: Uid,
    /// `DungeonSettleNotify.fail_cond_list`.
    pub fail_conds: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlayerSettle {
    pub uid: Uid,
    pub stats: PlayerStats,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerStats {
    pub avatars_by_element: HashMap<ElementType, u32>,
    /// Only the dungeon's `settleShows`: seconds for the time cost, else a count.
    pub settle_show: Vec<(SettleShow, u32)>,
    pub revives_used: u32,
}

/// The seam grants rewards and sends `DungeonSettleNotify` from it, never this crate.
#[derive(Clone, Debug, PartialEq)]
pub struct DungeonSettled {
    pub scene: Entity,
    pub dungeon_id: DungeonId,
    pub result: SettleResult,
    /// The instance's players in entry order.
    pub players: Vec<PlayerSettle>,
}

impl Event for DungeonSettled {}

/// Settles an unsettled instance once, `Created` too.
///
/// A second call is ignored.
pub fn settle(world: &mut World, scene: Entity, outcome: DungeonOutcome) {
    settle_with(world, scene, outcome, false, raise);
}

/// `settle` with its groups' event raised through `raise_event`.
///
/// `by_quit` for a lone exit.
pub(crate) fn settle_with(
    world: &mut World,
    scene: Entity,
    outcome: DungeonOutcome,
    by_quit: bool,
    raise_event: fn(&mut World, GroupEvent),
) {
    let now_ms = scene_ms(world, scene);
    let Some(instance) = close_phase(world, scene, outcome) else {
        return;
    };

    // The fallen are revived only on success.
    if outcome == DungeonOutcome::Success {
        revive_fallen(world, &instance);
    }

    let countdown = countdown(&instance, outcome, by_quit);
    let settled = settled_event(world, scene, &instance, outcome, countdown, now_ms);
    debug!("dungeon {} settled: {outcome:?}", instance.def.id);
    emit(world, settled);
    raise_event(world, settle_event(scene, outcome));

    schedule_countdown(world, scene, countdown);
}

/// Moves a created or running instance to settled and stops its time limit.
///
/// `None` when the scene holds no instance or it settled already.
fn close_phase(world: &mut World, scene: Entity, outcome: DungeonOutcome) -> Option<DungeonScene> {
    let mut instance = world.get_mut::<DungeonScene>(scene)?;
    if !matches!(
        instance.phase,
        DungeonPhase::Created | DungeonPhase::Running
    ) {
        debug!(
            "dungeon {} settles {outcome:?} again, ignored",
            instance.def.id
        );
        return None;
    }

    instance.phase = DungeonPhase::Settled(outcome);
    let time_limit = instance.timers.time_limit.take();
    let instance = instance.clone();
    if let Some(timer) = time_limit {
        cancel(world, timer);
    }

    Some(instance)
}

fn revive_fallen(world: &mut World, instance: &DungeonScene) {
    for uid in &instance.players {
        if let Some(player) = world.resource::<PlayerIndex>().get(*uid) {
            revive_dead_avatars(world, player);
        }
    }
}

fn settled_event(
    world: &mut World,
    scene: Entity,
    instance: &DungeonScene,
    outcome: DungeonOutcome,
    countdown: Duration,
    now_ms: u64,
) -> DungeonSettled {
    let use_time =
        Duration::from_millis(now_ms.saturating_sub(instance.started_ms.unwrap_or(now_ms)));
    let result = SettleResult {
        outcome,
        use_time,
        close_at: world
            .resource::<WallClock>()
            .now()
            .saturating_add(countdown),
        creator: instance.creator,
        fail_conds: instance.pass.unmet(),
    };

    let players = instance
        .players
        .iter()
        .map(|uid| PlayerSettle {
            uid: *uid,
            stats: player_stats(world, instance, *uid, use_time),
        })
        .collect();

    DungeonSettled {
        scene,
        dungeon_id: instance.def.id,
        result,
        players,
    }
}

/// `param1` is 1 on success.
///
/// Each player's notify is sent before the groups hear.
fn settle_event(scene: Entity, outcome: DungeonOutcome) -> GroupEvent {
    let evt = ScriptEvent {
        param1: i64::from(outcome == DungeonOutcome::Success),
        ..ScriptEvent::default()
    };
    GroupEvent::new(EventType::DungeonSettle, GroupTarget::Scene(scene), evt)
}

/// Only a lone player's own exit waits the quit countdown, never a give up.
fn countdown(instance: &DungeonScene, outcome: DungeonOutcome, by_quit: bool) -> Duration {
    let countdowns = instance.def.countdowns;
    match outcome {
        DungeonOutcome::Success => countdowns.success,
        _ if by_quit => countdowns.quit,
        DungeonOutcome::Fail(_) | DungeonOutcome::Cancel => countdowns.fail,
    }
}

fn player_stats(
    world: &World,
    instance: &DungeonScene,
    uid: Uid,
    use_time: Duration,
) -> PlayerStats {
    let settle_show = instance
        .def
        .settle_shows
        .iter()
        .map(|show| {
            let value = match show {
                SettleShow::TimeCost => u32::try_from(use_time.as_secs()).unwrap_or(u32::MAX),
                SettleShow::KillMonsterCount => instance.kills,
                SettleShow::OpenChestCount | SettleShow::Blackscreen => 0,
            };
            (*show, value)
        })
        .collect();
    PlayerStats {
        avatars_by_element: avatars_by_element(world, uid),
        settle_show,
        revives_used: instance.revive.get(&uid).map_or(0, |state| state.used),
    }
}

/// Each team avatar under its burst's element.
pub(crate) fn avatars_by_element(world: &World, uid: Uid) -> HashMap<ElementType, u32> {
    let mut counts = HashMap::new();
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return counts;
    };

    let Some(team) = world.get::<ActiveTeam>(player) else {
        return counts;
    };

    let tables = world.resource::<GameData>().0.avatar();
    for avatar in &team.avatars {
        let Some(info) = world.get::<AvatarSceneInfo>(*avatar) else {
            continue;
        };

        let element = tables
            .skill_depots
            .get(SkillDepotId(info.0.skill_depot_id))
            .and_then(|depot| tables.skills.get(depot.energy_skill))
            .map(|skill| skill.cost_elem_type);

        if let Some(element) = element {
            *counts.entry(element).or_default() += 1;
        }
    }

    counts
}

fn schedule_countdown(world: &mut World, scene: Entity, delay: Duration) {
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay,
        repeat: Repeat::Once,
        owner: scene,
        callback: on_countdown,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(timer) => {
            if let Some(mut instance) = world.get_mut::<DungeonScene>(scene) {
                instance.timers.countdown = Some(timer);
            }
        }
        Err(error) => warn!("dungeon settle countdown not scheduled, nobody is sent out: {error}"),
    }
}

fn on_countdown(world: &mut World, fired: Fired) {
    let Some(mut instance) = world.get_mut::<DungeonScene>(fired.owner) else {
        return;
    };

    let DungeonPhase::Settled(outcome) = instance.phase else {
        warn!(
            "dungeon {} countdown fired while {:?}",
            instance.def.id, instance.phase
        );
        return;
    };

    instance.phase = DungeonPhase::Closing(outcome);
    instance.timers.countdown = None;
    let players = instance.players.clone();

    for uid in players {
        let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
            continue;
        };
        if let Err(error) = quit(world, player, QuitReason::CountdownElapsed) {
            warn!("{uid} stays in the closing dungeon: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        DungeonStarted, EnterPlan, instance::pass::PassInput, instance::pass_input, testing::*,
    };

    fn pass(harness: &mut Harness, uid: Uid) {
        let player = harness.player(uid);
        pass_input(&mut harness.world, player, PassInput::QuestFinished(QUEST));
        harness.settle();
    }

    #[test]
    fn settle_emits_dungeon_settled_before_raising_the_lua_event() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        harness.load_settle_group();
        harness.sequence();

        pass(&mut harness, OWNER);

        assert_eq!(harness.sequence(), ["DungeonSettled", "7 settle 1"]);
    }

    #[test]
    fn a_failed_settle_tells_lua_zero() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);
        harness.load_settle_group();
        harness.sequence();

        settle(
            &mut harness.world,
            scene,
            DungeonOutcome::Fail(FailReason::Script),
        );
        harness.settle();

        assert_eq!(harness.sequence(), ["DungeonSettled", "7 settle 0"]);
    }

    #[test]
    fn settled_players_keep_entry_order() {
        let mut harness = Harness::new();
        harness.add_guest();
        harness.enter_together(&[OWNER, GUEST], DAILY);

        pass(&mut harness, GUEST);

        let settled = harness.events::<DungeonSettled>();
        let uids: Vec<Uid> = settled[0].players.iter().map(|player| player.uid).collect();
        assert_eq!(uids, [OWNER, GUEST]);
    }

    #[test]
    fn element_counts_come_from_the_team() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);

        pass(&mut harness, OWNER);

        let stats = &harness.events::<DungeonSettled>()[0].players[0].stats;
        let counts = [(ElementType::Fire, 1), (ElementType::Ice, 1)].into();
        assert_eq!(stats.avatars_by_element, counts);
        assert_eq!(stats.settle_show, [(SettleShow::TimeCost, 0)]);
    }

    #[test]
    fn the_close_time_adds_the_countdown_of_the_result() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);
        let now = harness.world.resource::<WallClock>().now();

        settle(
            &mut harness.world,
            scene,
            DungeonOutcome::Fail(FailReason::Script),
        );
        harness.settle();

        let result = &harness.events::<DungeonSettled>()[0].result;
        assert_eq!(result.close_at, now.saturating_add(Duration::from_secs(20)));
        assert_eq!(result.fail_conds, [0]);
        assert_eq!(result.creator, OWNER);
    }

    #[test]
    fn a_run_settled_before_its_first_arrival_stays_settled_on_it() {
        let mut harness = Harness::new();
        let plan = EnterPlan {
            dungeon_id: FIGHT,
            entry_point: Some((BIG_WORLD, ENTRANCE)),
            arrival: None,
            players: vec![harness.player(OWNER)],
        };

        let scene = crate::enter(&mut harness.world, plan).unwrap();
        harness.settle();

        settle(&mut harness.world, scene, DungeonOutcome::Success);
        harness.settle();
        harness.arrive(OWNER);

        let settled = DungeonPhase::Settled(DungeonOutcome::Success);
        assert_eq!(harness.instance().phase, settled);
        assert_eq!(harness.events::<DungeonSettled>().len(), 1);
        assert_eq!(harness.events::<DungeonStarted>().len(), 1);
    }

    #[test]
    fn a_success_revives_the_fallen() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        harness.kill_team(OWNER);

        pass(&mut harness, OWNER);

        let player = harness.player(OWNER);
        let team = harness.world.get::<ActiveTeam>(player).unwrap().clone();
        assert!(harness.hp(team.avatars[0]) > 0.0);
    }
}
