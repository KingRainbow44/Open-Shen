//! `TowerRecords`: floor records, stars, monthly summaries and the schedule rollover.

pub mod schedule;
pub mod skip;

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic;
use open_shen_player_core::basic::daily::{self, DailyRules};
use open_shen_resources::TowerTables;
use open_shen_types::{AvatarId, UnixMillis};
use tracing::warn;

use crate::progress::{RunState, TowerProgress};
use crate::record::schedule::CurrentSchedule;
use crate::{OPEN_STATE, StarMask, TowerBuffId, TowerFloorId, TowerScheduleId, handlers};

/// Finished summaries kept beside the running one, the lowest id going first.
pub const MAX_SUMMARIES: usize = 24;

/// Three levels at three stars, which the skip needs a floor at.
const FULL_STARS: u32 = 9;

/// Four avatars are kept in `most_reveal_avatar_list`.
const MOST_REVEALED: usize = 4;

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct TowerRecords {
    pub schedule: Option<TowerScheduleId>,
    /// How often the schedule ran before, as `CurrentSchedule` counts it.
    pub repeat: u32,
    pub floors: BTreeMap<TowerFloorId, FloorRecord>,
    pub summaries: BTreeMap<TowerScheduleId, MonthlySummary>,
    /// Cleared when the schedule changes.
    pub first_interact_done: bool,
    /// The running schedule's, cleared when it changes.
    pub fight: FightStatistic,
    pub daily_offers: DailyOffers,
}

impl TowerRecords {
    pub fn entrance_stars(&self, entrance: &[TowerFloorId]) -> u32 {
        self.floors
            .iter()
            .filter(|(floor, _)| entrance.contains(floor))
            .map(|(_, record)| record.stars())
            .sum()
    }
}

/// Each level's offers rolled today, shown again on re-entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DailyOffers {
    /// Level id to its offers.
    pub levels: BTreeMap<u32, Vec<TowerBuffId>>,
    /// The last clear, 0 before the first.
    pub cleared: UnixMillis,
}

/// A floor the player may enter, holding only the levels passed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FloorRecord {
    /// Level index, 1 to 3, to its best stars.
    pub levels: BTreeMap<u32, StarMask>,
    /// Index of the highest chest claimed, 0 for none: 1 is the 3-star chest, 3 the 9-star.
    pub star_reward_progress: u32,
}

impl FloorRecord {
    pub fn stars(&self) -> u32 {
        self.levels.values().map(|mask| mask.count()).sum()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MonthlySummary {
    pub best_floor_index: u32,
    pub best_level_index: u32,
    pub total_stars: u32,
    pub combat: FightSummary,
    /// A later period's first visit already read it.
    pub interacted: bool,
    /// The highest floor past the corridor at full stars when the period ended, 0 for none.
    pub full_star_floor_index: u32,
    /// The last floor index this period's first visit skipped, 0 for no skip.
    pub skip_to_floor_index: u32,
}

impl MonthlySummary {
    /// A period's summary is kept only once a level past the corridor was passed.
    pub fn passed_corridor(&self, corridor: u32) -> bool {
        self.best_floor_index > corridor && self.best_level_index != 0
    }
}

/// The monthly combat record, filled by settle.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FightSummary {
    pub most_revealed: Vec<FightPair>,
    pub most_kills: FightPair,
    pub highest_hit: FightPair,
    pub most_damage_taken: FightPair,
    pub most_normal_skills: FightPair,
    pub most_bursts: FightPair,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FightPair {
    pub avatar: AvatarId,
    pub value: u32,
}

/// A level's own statistic, from the dungeon through the seam, which has no reveals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FightStatistic {
    /// Levels passed past the entrance, per avatar.
    pub reveals: BTreeMap<AvatarId, u32>,
    pub kills: BTreeMap<AvatarId, u32>,
    pub highest_hit: FightPair,
    pub damage_taken: BTreeMap<AvatarId, u32>,
    /// Elemental skills.
    pub normal_skills: BTreeMap<AvatarId, u32>,
    pub bursts: BTreeMap<AvatarId, u32>,
}

impl FightStatistic {
    /// One per avatar of every chosen team.
    pub fn add_level(&mut self, avatars: &[AvatarId]) {
        for avatar in avatars {
            *self.reveals.entry(*avatar).or_default() += 1;
        }
    }

    /// The four most revealed, most first, a tie by avatar id.
    pub fn most_revealed(&self) -> Vec<FightPair> {
        let mut pairs: Vec<FightPair> = self
            .reveals
            .iter()
            .map(|(&avatar, &value)| FightPair { avatar, value })
            .collect();
        // Stable, so equal counts keep the map's avatar id order.
        pairs.sort_by_key(|pair| std::cmp::Reverse(pair.value));
        pairs.truncate(MOST_REVEALED);

        pairs
    }

    /// Sums added, the highest hit kept unless beaten.
    pub fn merge(&mut self, level: &FightStatistic) {
        let sums = [
            (&mut self.reveals, &level.reveals),
            (&mut self.kills, &level.kills),
            (&mut self.damage_taken, &level.damage_taken),
            (&mut self.normal_skills, &level.normal_skills),
            (&mut self.bursts, &level.bursts),
        ];
        for (total, added) in sums {
            for (avatar, count) in added {
                *total.entry(*avatar).or_default() += count;
            }
        }

        if level.highest_hit.value > self.highest_hit.value {
            self.highest_hit = level.highest_hit;
        }
    }

    /// An empty count keeps its pair.
    pub fn summarize(&self, combat: &mut FightSummary) {
        combat.most_revealed = self.most_revealed();
        combat.highest_hit = self.highest_hit;
        let largest = [
            (&mut combat.most_kills, &self.kills),
            (&mut combat.most_damage_taken, &self.damage_taken),
            (&mut combat.most_normal_skills, &self.normal_skills),
            (&mut combat.most_bursts, &self.bursts),
        ];
        for (pair, counts) in largest {
            if let Some(most) = largest_count(counts) {
                *pair = most;
            }
        }
    }
}

/// The first largest, so the lower avatar id on a tie.
fn largest_count(counts: &BTreeMap<AvatarId, u32>) -> Option<FightPair> {
    let mut largest: Option<FightPair> = None;
    for (&avatar, &value) in counts {
        if largest.is_none_or(|kept| value > kept.value) {
            largest = Some(FightPair { avatar, value });
        }
    }

    largest
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleChange {
    Unchanged,
    Started(TowerScheduleId),
    Ended(TowerScheduleId),
}

/// The highest index of `lineup` past the corridor whose floor holds every star, 0 for none.
pub fn full_star_floor_index(
    records: &TowerRecords,
    lineup: &[TowerFloorId],
    entrance: &[TowerFloorId],
) -> u32 {
    let mut full = 0;
    for (floor, index) in lineup.iter().zip(1..).skip(entrance.len()) {
        if records
            .floors
            .get(floor)
            .is_some_and(|record| record.stars() >= FULL_STARS)
        {
            full = index;
        }
    }

    full
}

/// Runtime only, rebuilt on spawn: the wall timer set at `schedule::next_change`.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct ScheduleTimer(TimerId);

/// Refreshes the schedule, finishing the old one and starting the new one.
pub fn refresh_schedule(
    records: &mut TowerRecords,
    run: &mut TowerProgress,
    current: Option<(TowerScheduleId, u32)>,
    entrance: &[TowerFloorId],
) -> ScheduleChange {
    let old = records.schedule;
    if old.map(|id| (id, records.repeat)) == current {
        return ScheduleChange::Unchanged;
    }

    let (current, repeat) = (
        current.map(|(id, _)| id),
        current.map_or(0, |(_, repeat)| repeat),
    );
    if let Some(started) = current.filter(|_| repeat > 0) {
        archive_repeated(&mut records.summaries, started);
    }

    records.floors.retain(|floor, _| entrance.contains(floor));
    records.first_interact_done = false;
    records.fight = FightStatistic::default();
    records.schedule = current;
    records.repeat = repeat;

    // Entrance floors keep their records, so a run on one outlives the rollover.
    if run.floor.is_some_and(|floor| !entrance.contains(&floor)) {
        run.reset_pending = true;
        reset_stale_run(run);
    }

    if let Some(started) = current {
        records.summaries.entry(started).or_default();
    }

    trim_summaries(&mut records.summaries, current, entrance.len() as u32);

    let Some(started) = current else {
        let ended = old.expect("an unchanged schedule returned above");
        return ScheduleChange::Ended(ended);
    };

    if let Some(first) = entrance.first() {
        records.floors.entry(*first).or_default();
    }

    ScheduleChange::Started(started)
}

/// A schedule starting over: its last summary takes the place of the month before it.
///
/// The client asks for last month by the id one below.
fn archive_repeated(
    summaries: &mut BTreeMap<TowerScheduleId, MonthlySummary>,
    started: TowerScheduleId,
) {
    let Some(summary) = summaries.remove(&started) else {
        return;
    };

    summaries.insert(TowerScheduleId(started.0.saturating_sub(1)), summary);
}

/// A finished period keeps its summary only past the corridor.
fn trim_summaries(
    summaries: &mut BTreeMap<TowerScheduleId, MonthlySummary>,
    running: Option<TowerScheduleId>,
    corridor: u32,
) {
    summaries.retain(|id, summary| Some(*id) == running || summary.passed_corridor(corridor));

    let kept = MAX_SUMMARIES + usize::from(running.is_some());
    let mut excess = summaries.len().saturating_sub(kept);
    summaries.retain(|id, _| {
        let drop = excess > 0 && Some(*id) != running;
        excess -= usize::from(drop);

        !drop
    });
}

/// Due past the reset boundary, never inside a level.
pub fn daily_offers_due(
    offers: &DailyOffers,
    run: &TowerProgress,
    now: UnixMillis,
    rules: DailyRules,
) -> bool {
    // A clear stamped at a later clock, which only a rewind leaves, holds through its own day.
    let cleared_today =
        daily::last_boundary(offers.cleared, rules) >= daily::last_boundary(now, rules);
    !cleared_today && run.state != RunState::InLevel
}

/// Resets a run a rollover found inside a level, once it is out of it, true when it did.
pub fn reset_stale_run(run: &mut TowerProgress) -> bool {
    let stale = run.reset_pending && run.state != RunState::InLevel;
    if stale {
        *run = TowerProgress {
            last_team_select: run.last_team_select,
            ..TowerProgress::default()
        };
    }

    stale
}

/// The schedule the tables name for now, against the saved one.
///
/// Nothing while the tower is closed.
pub(crate) fn refresh(world: &mut World, player: Entity) -> ScheduleChange {
    if !basic::is_open(world, player, OPEN_STATE) {
        return ScheduleChange::Unchanged;
    }

    let data = world.resource::<GameData>().0.clone();
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let tables = data.tower();
    let (sched, entrance) = lookup(tables, rules, now);

    let mut records = world
        .get::<TowerRecords>(player)
        .cloned()
        .unwrap_or_default();
    let mut run = world
        .get::<TowerProgress>(player)
        .cloned()
        .unwrap_or_default();
    let current = sched.as_ref().map(|sched| (sched.id(), sched.repeat));
    if records.schedule.map(|id| (id, records.repeat)) != current {
        save_full_star_floor(tables, &mut records, &entrance);
    }

    let change = refresh_schedule(&mut records, &mut run, current, &entrance);
    let reset = reset_stale_run(&mut run);
    if change != ScheduleChange::Unchanged || reset {
        world.entity_mut(player).insert((records, run));
    }

    arm_timer(world, player, schedule::next_change(tables, rules, now));

    change
}

/// Keeps the ending period's full star floor on its summary before the rollover drops it.
fn save_full_star_floor(
    tables: &TowerTables,
    records: &mut TowerRecords,
    entrance: &[TowerFloorId],
) {
    let Some(ended) = records.schedule else {
        return;
    };

    let Some(row) = tables.schedules.get(ended.0) else {
        return;
    };

    let floors = row.schedules.iter().flat_map(|detail| &detail.floor_list);
    let lineup: Vec<_> = entrance
        .iter()
        .copied()
        .chain(floors.map(|&floor| TowerFloorId(floor)))
        .collect();

    let index = full_star_floor_index(records, &lineup, entrance);
    if let Some(summary) = records.summaries.get_mut(&ended) {
        summary.full_star_floor_index = index;
    }
}

/// The day's offers, then the schedule.
pub(crate) fn check_and_refresh(world: &mut World, player: Entity) {
    clear_daily_offers(world, player);
    refresh_and_notify(world, player);
}

fn clear_daily_offers(world: &mut World, player: Entity) {
    if !basic::is_open(world, player, OPEN_STATE) {
        return;
    }

    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let run = world
        .get::<TowerProgress>(player)
        .cloned()
        .unwrap_or_default();
    let mut records = world
        .get::<TowerRecords>(player)
        .cloned()
        .unwrap_or_default();
    if !daily_offers_due(&records.daily_offers, &run, now, rules) {
        return;
    }

    records.daily_offers = DailyOffers { cleared: now, ..DailyOffers::default() };
    world.entity_mut(player).insert(records);
}

/// `refresh`, then the brief for a changed schedule and the run notify for a reset run.
pub(crate) fn refresh_and_notify(world: &mut World, player: Entity) {
    let run_before = world.get::<TowerProgress>(player).and_then(|run| run.floor);
    let change = refresh(world, player);
    let run_after = world.get::<TowerProgress>(player).and_then(|run| run.floor);

    if change != ScheduleChange::Unchanged {
        handlers::notify_brief(world, player);
    }

    if run_before.is_some() && run_after.is_none() {
        handlers::notify_cur_level(world, player);
    }
}

fn arm_timer(world: &mut World, player: Entity, next: Option<UnixMillis>) {
    if let Some(ScheduleTimer(old)) = world.get::<ScheduleTimer>(player).copied() {
        cancel(world, old);
        world.entity_mut(player).remove::<ScheduleTimer>();
    }

    let Some(next) = next else {
        return;
    };

    let now = world.resource::<WallClock>().now();
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: Duration::from_millis(next.0.saturating_sub(now.0).max(1)),
        repeat: Repeat::Once,
        owner: player,
        callback: timer_fired,
        payload: 0,
    };

    match schedule(world, spec) {
        Ok(id) => {
            world.entity_mut(player).insert(ScheduleTimer(id));
        }
        Err(error) => warn!("tower schedule timer not set: {error}"),
    }
}

fn timer_fired(world: &mut World, fired: Fired) {
    world.entity_mut(fired.owner).remove::<ScheduleTimer>();
    refresh_and_notify(world, fired.owner);
}

/// The schedule current at `now`, and the entrance floors.
pub(crate) fn lookup(
    tables: &TowerTables,
    rules: DailyRules,
    now: UnixMillis,
) -> (Option<CurrentSchedule<'_>>, Vec<TowerFloorId>) {
    (
        schedule::current(tables, rules, now),
        schedule::entrance(tables),
    )
}

/// Re-arms the timer the save does not keep.
///
/// The refresh itself waits for login.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    arm_timer(
        world,
        player,
        schedule::next_change(data.tower(), rules, now),
    );
}

pub(crate) fn on_login(world: &mut World, player: Entity) {
    check_and_refresh(world, player);
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::event::{PlayerEventKind, emit_player};
    use open_shen_proto::game::{TowerBriefDataNotify, TowerCurLevelRecordChangeNotify};

    use super::*;
    use crate::progress::enter_level;
    use crate::testing::*;

    fn entrance() -> Vec<TowerFloorId> {
        vec![TowerFloorId(FLOOR_1), TowerFloorId(FLOOR_2)]
    }

    fn with_floors(schedule: u32) -> TowerRecords {
        let floors = [FLOOR_1, FLOOR_2, FLOOR_3, FLOOR_4]
            .map(|floor| {
                let record = FloorRecord {
                    levels: BTreeMap::from([(1, StarMask(0b111))]),
                    star_reward_progress: 3,
                };
                (TowerFloorId(floor), record)
            })
            .into();
        TowerRecords {
            schedule: Some(TowerScheduleId(schedule)),
            floors,
            summaries: BTreeMap::from([(TowerScheduleId(schedule), cleared())]),
            first_interact_done: true,
            fight: FightStatistic {
                reveals: BTreeMap::from([(KEQING, 2)]),
                ..FightStatistic::default()
            },
            ..TowerRecords::default()
        }
    }

    /// A period whose first level past `entrance()` was passed.
    fn cleared() -> MonthlySummary {
        MonthlySummary {
            best_floor_index: 3,
            best_level_index: 1,
            ..MonthlySummary::default()
        }
    }

    fn chosen() -> TowerProgress {
        TowerProgress {
            floor: Some(TowerFloorId(FLOOR_3)),
            level_index: 2,
            state: RunState::TeamsChosen,
            ..TowerProgress::default()
        }
    }

    /// The schedule on its own dates.
    fn first_run(schedule: u32) -> Option<(TowerScheduleId, u32)> {
        Some((TowerScheduleId(schedule), 0))
    }

    #[test]
    fn a_schedule_starting_over_is_a_change_and_moves_its_summary_to_last_month() {
        let again = Some((TowerScheduleId(SCHEDULE), 1));
        let online = |records: &mut TowerRecords| {
            refresh_schedule(records, &mut TowerProgress::default(), None, &entrance());
        };
        let offline = |_: &mut TowerRecords| {};

        for before in [online as fn(&mut TowerRecords), offline] {
            let mut records = with_floors(SCHEDULE);
            before(&mut records);

            let change = refresh_schedule(
                &mut records,
                &mut TowerProgress::default(),
                again,
                &entrance(),
            );

            assert_eq!(change, ScheduleChange::Started(TowerScheduleId(SCHEDULE)));
            assert_eq!(records.floors.len(), 2);
            assert_eq!(records.repeat, 1);
            let last_month = TowerScheduleId(SCHEDULE - 1);
            assert_eq!(records.summaries[&last_month], cleared());
            assert_eq!(
                records.summaries[&TowerScheduleId(SCHEDULE)],
                MonthlySummary::default()
            );
        }
    }

    #[test]
    fn a_schedule_change_clears_schedule_floors_and_keeps_entrance_floors() {
        let mut records = with_floors(PREVIOUS_SCHEDULE);
        let mut run = chosen();
        let next = first_run(SCHEDULE);

        let change = refresh_schedule(&mut records, &mut run, next, &entrance());

        assert_eq!(change, ScheduleChange::Started(TowerScheduleId(SCHEDULE)));
        let kept: Vec<_> = records.floors.keys().map(|floor| floor.0).collect();
        assert_eq!(kept, [FLOOR_1, FLOOR_2]);
        assert_eq!(
            records.floors[&TowerFloorId(FLOOR_1)].star_reward_progress,
            3
        );
        assert_eq!(records.schedule, Some(TowerScheduleId(SCHEDULE)));
        assert!(
            records
                .summaries
                .contains_key(&TowerScheduleId(PREVIOUS_SCHEDULE))
        );
        assert!(records.summaries.contains_key(&TowerScheduleId(SCHEDULE)));
        assert!(!records.first_interact_done);
        assert_eq!(run, TowerProgress::default());
    }

    #[test]
    fn the_same_schedule_changes_nothing() {
        let mut records = with_floors(SCHEDULE);
        let mut run = chosen();
        let before = records.clone();

        let change = refresh_schedule(&mut records, &mut run, first_run(SCHEDULE), &entrance());

        assert_eq!(change, ScheduleChange::Unchanged);
        assert_eq!(records, before);
        assert_eq!(run, chosen());
    }

    #[test]
    fn a_first_schedule_opens_the_first_entrance_floor() {
        let mut records = TowerRecords::default();
        let mut run = TowerProgress::default();
        let next = first_run(SCHEDULE);

        refresh_schedule(&mut records, &mut run, next, &entrance());

        let opened: Vec<_> = records.floors.keys().map(|floor| floor.0).collect();
        assert_eq!(opened, [FLOOR_1]);
    }

    #[test]
    fn an_ended_schedule_clears_its_floors_and_starts_nothing() {
        let mut records = with_floors(SCHEDULE);
        let mut run = TowerProgress::default();

        let change = refresh_schedule(&mut records, &mut run, None, &entrance());

        assert_eq!(change, ScheduleChange::Ended(TowerScheduleId(SCHEDULE)));
        assert_eq!(records.schedule, None);
        assert_eq!(records.floors.len(), 2);
        assert_eq!(records.summaries.len(), 1);
    }

    #[test]
    fn a_run_inside_a_level_is_left_for_its_settle() {
        let mut records = with_floors(PREVIOUS_SCHEDULE);
        let mut run = TowerProgress { state: RunState::InLevel, ..chosen() };
        let before = run.clone();

        refresh_schedule(&mut records, &mut run, first_run(SCHEDULE), &entrance());

        let pending = TowerProgress { reset_pending: true, ..before };
        assert_eq!(run, pending);
    }

    #[test]
    fn a_run_on_an_entrance_floor_survives_a_rollover() {
        for state in [RunState::TeamsChosen, RunState::InLevel] {
            let mut records = with_floors(PREVIOUS_SCHEDULE);
            let run = TowerProgress {
                floor: Some(TowerFloorId(FLOOR_2)),
                state,
                ..chosen()
            };

            let mut kept = run.clone();

            refresh_schedule(&mut records, &mut kept, first_run(SCHEDULE), &entrance());

            assert_eq!(kept, run);
        }
    }

    #[test]
    fn a_pending_reset_waits_for_the_level_to_end() {
        let pending = TowerProgress {
            reset_pending: true,
            last_team_select: NOW,
            ..chosen()
        };

        let mut in_level = TowerProgress { state: RunState::InLevel, ..pending.clone() };
        let mut out = pending;
        let mut not_pending = chosen();

        let reset = [
            reset_stale_run(&mut in_level),
            reset_stale_run(&mut out),
            reset_stale_run(&mut not_pending),
        ];

        assert_eq!(reset, [false, true, false]);
        assert_eq!(in_level.state, RunState::InLevel);
        let idle = TowerProgress { last_team_select: NOW, ..TowerProgress::default() };
        assert_eq!(out, idle);
        assert_eq!(not_pending, chosen());
    }

    #[test]
    fn summaries_keep_only_the_latest_twenty_four_finished() {
        let mut records = TowerRecords::default();
        for id in 1..=25 {
            records.summaries.insert(TowerScheduleId(id), cleared());
        }

        records.schedule = Some(TowerScheduleId(25));

        let next = first_run(26);
        refresh_schedule(
            &mut records,
            &mut TowerProgress::default(),
            next,
            &entrance(),
        );

        assert_eq!(records.summaries.len(), MAX_SUMMARIES + 1);
        assert_eq!(records.summaries.keys().next(), Some(&TowerScheduleId(2)));
        assert!(records.summaries.contains_key(&TowerScheduleId(26)));
    }

    #[test]
    fn the_trim_never_drops_the_summary_just_started() {
        let mut records = TowerRecords::default();
        for id in 200..225 {
            records.summaries.insert(TowerScheduleId(id), cleared());
        }

        records.schedule = Some(TowerScheduleId(224));

        let pinned = first_run(112);
        refresh_schedule(
            &mut records,
            &mut TowerProgress::default(),
            pinned,
            &entrance(),
        );

        assert_eq!(records.summaries.len(), MAX_SUMMARIES + 1);
        assert!(records.summaries.contains_key(&TowerScheduleId(112)));
        assert!(!records.summaries.contains_key(&TowerScheduleId(200)));
    }

    #[test]
    fn a_cleared_period_survives_later_periods_short_of_the_corridor() {
        let mut records = with_floors(1);

        for id in 2..=40 {
            let next = first_run(id);
            refresh_schedule(
                &mut records,
                &mut TowerProgress::default(),
                next,
                &entrance(),
            );
        }

        refresh_schedule(
            &mut records,
            &mut TowerProgress::default(),
            None,
            &entrance(),
        );

        let kept: Vec<_> = records.summaries.keys().map(|id| id.0).collect();
        assert_eq!(kept, [1]);
    }

    #[test]
    fn a_run_left_in_a_level_at_rollover_resets_once_out_of_it() {
        let mut harness = Harness::new();
        let in_level = TowerProgress { state: RunState::InLevel, ..chosen() };
        let mut player = harness.world.entity_mut(harness.player);
        player.insert((with_floors(PREVIOUS_SCHEDULE), in_level));

        refresh_and_notify(&mut harness.world, harness.player);
        let mut run = harness
            .world
            .get_mut::<TowerProgress>(harness.player)
            .unwrap();
        let kept = run.state;
        run.state = RunState::TeamsChosen;
        harness.sent();
        refresh_and_notify(&mut harness.world, harness.player);

        assert_eq!(kept, RunState::InLevel);
        let run = harness.world.get::<TowerProgress>(harness.player).unwrap();
        assert_eq!((run.floor, run.state), (None, RunState::Idle));
        let sent = harness.sent();
        assert_eq!(sent.len(), 1);
        assert!(TowerCurLevelRecordChangeNotify::try_from(sent[0].clone()).is_ok());
    }

    #[test]
    fn a_chosen_run_with_no_rollover_survives_every_refresh() {
        for floor in [FLOOR_3, FLOOR_1] {
            let mut harness = Harness::new();
            let run = TowerProgress { floor: Some(TowerFloorId(floor)), ..chosen() };
            harness.world.entity_mut(harness.player).insert(run.clone());

            refresh_and_notify(&mut harness.world, harness.player);

            let kept = harness.world.get::<TowerProgress>(harness.player);
            assert_eq!(kept, Some(&run));
            assert!(harness.sent().is_empty());
        }
    }

    #[test]
    fn two_missed_rotations_reset_once_at_login() {
        let mut harness = Harness::new();
        let mut stale = with_floors(PREVIOUS_SCHEDULE - 1);
        stale.schedule = Some(TowerScheduleId(0));
        harness.world.entity_mut(harness.player).insert(stale);
        harness.world.entity_mut(harness.player).insert(chosen());

        on_login(&mut harness.world, harness.player);

        let records = harness.world.get::<TowerRecords>(harness.player).unwrap();
        assert_eq!(records.schedule, Some(TowerScheduleId(SCHEDULE)));
        let summaries: Vec<_> = records.summaries.keys().map(|id| id.0).collect();
        assert_eq!(summaries, [0, SCHEDULE]);
        assert_eq!(records.floors.len(), 2);
        let run = harness.world.get::<TowerProgress>(harness.player).unwrap();
        assert_eq!(run.state, RunState::Idle);
        assert_eq!(harness.sent_of::<TowerBriefDataNotify>().len(), 1);
    }

    #[test]
    fn a_reset_run_is_notified_with_the_brief() {
        let mut harness = Harness::new();
        harness
            .world
            .entity_mut(harness.player)
            .insert(with_floors(PREVIOUS_SCHEDULE));
        harness.world.entity_mut(harness.player).insert(chosen());

        refresh_and_notify(&mut harness.world, harness.player);

        let sent = harness.sent();
        let run = sent
            .iter()
            .cloned()
            .filter_map(|packet| TowerCurLevelRecordChangeNotify::try_from(packet).ok())
            .next()
            .unwrap();
        assert!(run.cur_level_record.unwrap().is_empty);
        assert_eq!(sent.len(), 2);
    }

    #[test]
    fn the_schedule_timer_refreshes_at_the_close_time() {
        let mut harness = Harness::new();
        let schedule = |harness: &Harness| {
            let records = harness.world.get::<TowerRecords>(harness.player).unwrap();
            records.schedule
        };

        assert_eq!(schedule(&harness), Some(TowerScheduleId(SCHEDULE)));

        harness.advance_to(at("2026-12-16 03:59:59"));

        assert_eq!(schedule(&harness), None);
        let brief = harness.sent_of::<TowerBriefDataNotify>();
        assert_eq!(brief.len(), 1);
        assert_eq!(brief[0].tower_schedule_id, 0);
    }

    fn offers_cleared_at(cleared: UnixMillis) -> DailyOffers {
        DailyOffers {
            levels: BTreeMap::from([(LEVEL_1, vec![LEVEL_BUFF])]),
            cleared,
        }
    }

    fn daily_offers(harness: &Harness) -> DailyOffers {
        let records = harness.world.get::<TowerRecords>(harness.player).unwrap();
        records.daily_offers.clone()
    }

    fn daily_refresh(harness: &mut Harness) {
        let refresh = PlayerEventKind::DailyRefresh { boundaries: 1 };
        emit_player(&mut harness.world, harness.player, refresh);
        harness.settle();
    }

    #[test]
    fn offers_cleared_today_are_not_due_again() {
        let offers = offers_cleared_at(at("2026-11-18 04:00:00"));
        let rules = DailyRules::default();

        let due = [at("2026-11-18 12:00:00"), at("2026-11-19 03:59:59")]
            .map(|now| daily_offers_due(&offers, &chosen(), now, rules));

        assert_eq!(due, [false, false]);
    }

    #[test]
    fn offers_from_yesterday_are_due_after_the_reset_hour() {
        let yesterday = offers_cleared_at(at("2026-11-18 03:59:59"));
        let never = offers_cleared_at(UnixMillis(0));
        let rules = DailyRules::default();

        let due = [
            daily_offers_due(&yesterday, &chosen(), at("2026-11-18 04:00:00"), rules),
            daily_offers_due(&never, &TowerProgress::default(), NOW, rules),
        ];

        assert_eq!(due, [true, true]);
    }

    #[test]
    fn offers_cleared_at_a_later_clock_stay_until_that_day_has_passed() {
        let offers = offers_cleared_at(at("2026-11-19 12:00:00"));
        let rules = DailyRules::default();

        let due = [
            at("2026-11-18 13:00:00"),
            at("2026-11-19 12:00:00"),
            at("2026-11-20 04:00:00"),
        ]
        .map(|now| daily_offers_due(&offers, &chosen(), now, rules));

        assert_eq!(due, [false, false, true]);
    }

    #[test]
    fn offers_are_never_due_inside_a_level() {
        let offers = offers_cleared_at(UnixMillis(0));
        let in_level = TowerProgress { state: RunState::InLevel, ..chosen() };

        assert!(!daily_offers_due(
            &offers,
            &in_level,
            NOW,
            DailyRules::default()
        ));
    }

    #[test]
    fn the_daily_refresh_clears_the_offers_and_stamps_now() {
        let mut harness = Harness::new();
        let at_login = daily_offers(&harness);
        let mut records = harness
            .world
            .get_mut::<TowerRecords>(harness.player)
            .unwrap();
        records.daily_offers = offers_cleared_at(NOW);
        let next_day = at("2026-11-19 04:00:00");
        harness.set_now(next_day);

        daily_refresh(&mut harness);

        let stamped = |cleared| DailyOffers { cleared, ..DailyOffers::default() };
        assert_eq!(at_login, stamped(NOW));
        assert_eq!(daily_offers(&harness), stamped(next_day));
    }

    #[test]
    fn a_daily_refresh_inside_a_level_keeps_the_offers() {
        let mut harness = Harness::new();
        harness.choose_teams(FLOOR_1);
        enter_level(&mut harness.world, harness.player, 0).unwrap();
        let entered = daily_offers(&harness);
        harness.set_now(at("2026-11-19 04:00:00"));

        daily_refresh(&mut harness);

        assert!(entered.levels.contains_key(&LEVEL_1));
        assert_eq!(daily_offers(&harness), entered);
    }

    #[test]
    fn a_closed_tower_keeps_its_saved_schedule() {
        let mut harness = Harness::new();
        let mut records = with_floors(PREVIOUS_SCHEDULE);
        records.schedule = Some(TowerScheduleId(PREVIOUS_SCHEDULE));
        harness.world.entity_mut(harness.player).insert(records);
        harness.close_tower();

        let change = refresh(&mut harness.world, harness.player);

        assert_eq!(change, ScheduleChange::Unchanged);
    }

    #[test]
    fn a_schedule_change_clears_the_statistic() {
        let mut records = with_floors(PREVIOUS_SCHEDULE);
        let next = first_run(SCHEDULE);

        refresh_schedule(&mut records, &mut chosen(), next, &entrance());

        assert_eq!(records.fight, FightStatistic::default());
    }

    fn full_floor() -> FloorRecord {
        FloorRecord {
            levels: (1..=3).map(|index| (index, StarMask(0b111))).collect(),
            star_reward_progress: 0,
        }
    }

    #[test]
    fn the_full_star_floor_is_the_highest_past_the_corridor_with_every_star() {
        let lineup = [FLOOR_1, FLOOR_2, FLOOR_3, FLOOR_4].map(TowerFloorId);
        let mut records = with_floors(SCHEDULE);
        for floor in [FLOOR_1, FLOOR_2, FLOOR_3] {
            records.floors.insert(TowerFloorId(floor), full_floor());
        }

        assert_eq!(full_star_floor_index(&records, &lineup, &entrance()), 3);
        records.floors.remove(&TowerFloorId(FLOOR_3));
        assert_eq!(full_star_floor_index(&records, &lineup, &entrance()), 0);
    }

    #[test]
    fn the_rollover_keeps_the_ended_periods_full_star_floor_on_its_summary() {
        let mut harness = Harness::new();
        let mut records = with_floors(PREVIOUS_SCHEDULE);
        records.floors.insert(TowerFloorId(FLOOR_3), full_floor());
        harness.world.entity_mut(harness.player).insert(records);

        refresh(&mut harness.world, harness.player);

        let records = harness.world.get::<TowerRecords>(harness.player).unwrap();
        let ended = &records.summaries[&TowerScheduleId(PREVIOUS_SCHEDULE)];
        assert_eq!(ended.full_star_floor_index, 3);
        assert_eq!(records.schedule, Some(TowerScheduleId(SCHEDULE)));
    }

    #[test]
    fn entrance_stars_count_only_the_entrance_floors() {
        let mut records = with_floors(SCHEDULE);
        let floor_2 = records.floors.get_mut(&TowerFloorId(FLOOR_2)).unwrap();
        floor_2.levels.insert(2, StarMask(0b011));

        assert_eq!(records.entrance_stars(&entrance()), 3 + 5);
        assert_eq!(TowerRecords::default().entrance_stars(&entrance()), 0);
    }

    #[test]
    fn the_four_most_revealed_come_most_first() {
        let mut fight = FightStatistic::default();
        fight.add_level(&[KEQING, BENNETT]);
        fight.add_level(&[XIANGLING, BENNETT]);
        fight.add_level(&[AvatarId(10000904), AvatarId(10000905), BENNETT]);

        let pair = |avatar, value| FightPair { avatar, value };
        let most = fight.most_revealed();

        assert_eq!(fight.reveals[&BENNETT], 3);
        assert_eq!(
            most,
            [
                pair(BENNETT, 3),
                pair(KEQING, 1),
                pair(XIANGLING, 1),
                pair(AvatarId(10000904), 1),
            ]
        );
    }

    fn counts(pairs: &[(AvatarId, u32)]) -> BTreeMap<AvatarId, u32> {
        pairs.iter().copied().collect()
    }

    fn pair(avatar: AvatarId, value: u32) -> FightPair {
        FightPair { avatar, value }
    }

    #[test]
    fn merging_a_level_sums_the_counts_and_keeps_the_highest_hit() {
        let mut total = FightStatistic {
            reveals: counts(&[(KEQING, 2)]),
            kills: counts(&[(KEQING, 5)]),
            highest_hit: pair(KEQING, 9_000),
            damage_taken: counts(&[(BENNETT, 300)]),
            ..FightStatistic::default()
        };

        let level = |hit| FightStatistic {
            kills: counts(&[(KEQING, 2), (BENNETT, 1)]),
            highest_hit: pair(BENNETT, hit),
            damage_taken: counts(&[(BENNETT, 120)]),
            normal_skills: counts(&[(KEQING, 4)]),
            bursts: counts(&[(BENNETT, 1)]),
            ..FightStatistic::default()
        };

        total.merge(&level(9_000));
        let kept = total.highest_hit;
        total.merge(&level(9_001));

        assert_eq!(kept, pair(KEQING, 9_000));
        assert_eq!(total.highest_hit, pair(BENNETT, 9_001));
        assert_eq!(total.reveals, counts(&[(KEQING, 2)]));
        assert_eq!(total.kills, counts(&[(KEQING, 9), (BENNETT, 2)]));
        assert_eq!(total.damage_taken, counts(&[(BENNETT, 540)]));
        assert_eq!(total.normal_skills, counts(&[(KEQING, 8)]));
        assert_eq!(total.bursts, counts(&[(BENNETT, 2)]));
    }

    #[test]
    fn the_summary_takes_each_largest_count_and_the_lower_avatar_on_a_tie() {
        let fight = FightStatistic {
            reveals: counts(&[(KEQING, 1), (BENNETT, 3)]),
            kills: counts(&[(KEQING, 4), (BENNETT, 4)]),
            highest_hit: pair(BENNETT, 12_000),
            damage_taken: counts(&[(KEQING, 50), (BENNETT, 70)]),
            normal_skills: counts(&[(XIANGLING, 6), (KEQING, 6)]),
            bursts: counts(&[(BENNETT, 2)]),
        };

        let mut combat = FightSummary::default();

        fight.summarize(&mut combat);

        let expected = FightSummary {
            most_revealed: vec![pair(BENNETT, 3), pair(KEQING, 1)],
            most_kills: pair(KEQING, 4),
            highest_hit: pair(BENNETT, 12_000),
            most_damage_taken: pair(BENNETT, 70),
            most_normal_skills: pair(KEQING, 6),
            most_bursts: pair(BENNETT, 2),
        };

        assert_eq!(combat, expected);
    }

    #[test]
    fn an_empty_count_leaves_its_summary_pair() {
        let fight = FightStatistic {
            kills: counts(&[(KEQING, 1)]),
            ..FightStatistic::default()
        };

        let mut combat = FightSummary {
            most_bursts: pair(BENNETT, 3),
            highest_hit: pair(BENNETT, 800),
            ..FightSummary::default()
        };

        fight.summarize(&mut combat);

        assert_eq!(combat.most_bursts, pair(BENNETT, 3));
        assert_eq!(combat.most_kills, pair(KEQING, 1));
        assert_eq!(combat.highest_hit, FightPair::default());
    }
}
