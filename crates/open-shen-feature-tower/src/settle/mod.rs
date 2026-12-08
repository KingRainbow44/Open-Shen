//! A tower level's settle: records, first pass reward, the end notify.

pub mod reward;

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::item::ActionReason;
use open_shen_player_core::{avatar, basic};
use open_shen_proto::game::{ActionReasonType, ItemParam, TowerLevelEndNotify};
use open_shen_resources::{TowerFloorRow, TowerLevelRow, TowerTables, formula};
use open_shen_types::{AvatarId, GadgetId, Guid};
use tracing::warn;

use crate::progress::mirror::AvatarState;
use crate::progress::{self, RunState, TowerProgress};
use crate::record::schedule::{self, CurrentSchedule};
use crate::record::{self, FightStatistic, TowerRecords};
use crate::{OPEN_STATE, StarMask, TowerFloorId, handlers, watchers};

const CONTINUE_NONE: u32 = 0;
const CONTINUE_NEXT_LEVEL: u32 = 1;
const CONTINUE_NEXT_FLOOR: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LevelOutcome {
    Success,
    Fail,
    Cancel,
}

/// What the seam hands over from the dungeon's `DungeonSettled` and `tower::outcome`.
#[derive(Clone, Debug, PartialEq)]
pub struct TowerSettle {
    pub attempt: u32,
    pub outcome: LevelOutcome,
    /// The conditions met at settle, read only by a success.
    pub stars: StarMask,
    /// The team's values at settle, which a pass carries into the next level.
    pub avatars: BTreeMap<Guid, AvatarState>,
    /// The dungeon's hurt mark: an avatar of the player took a damaging hit in the level.
    pub hurt: bool,
    pub hurt_gadgets: BTreeSet<GadgetId>,
    /// The level's own sums, reveals empty.
    pub fight: FightStatistic,
}

/// The notify goes in `DungeonSettleNotify.tower_level_end_notify`.
pub fn on_dungeon_settled(
    world: &mut World,
    player: Entity,
    settle: &TowerSettle,
) -> TowerLevelEndNotify {
    let Some(mut run) = world.get::<TowerProgress>(player).cloned() else {
        return TowerLevelEndNotify::default();
    };

    if run.attempt != settle.attempt || run.state != RunState::InLevel {
        return TowerLevelEndNotify::default();
    }

    run.state = RunState::TeamsChosen;
    // A fail's notify is the default one; the rollover is checked before the outcome.
    let passed = settle.outcome == LevelOutcome::Success && !run.reset_pending;
    let notify = if passed {
        pass_level(world, player, run, settle)
    } else {
        world.entity_mut(player).insert(run);
        TowerLevelEndNotify::default()
    };

    record::refresh_and_notify(world, player);

    notify
}

/// What a pass reads besides the run, `None` when a row went missing since the entry.
struct Passed<'a> {
    tables: &'a TowerTables,
    sched: Option<CurrentSchedule<'a>>,
    entrance: Vec<TowerFloorId>,
    floor: TowerFloorId,
    floor_row: &'a TowerFloorRow,
    level_row: &'a TowerLevelRow,
}

/// Updates the floor record, then composes the settle info.
fn pass_level(
    world: &mut World,
    player: Entity,
    mut run: TowerProgress,
    settle: &TowerSettle,
) -> TowerLevelEndNotify {
    let data = world.resource::<GameData>().0.clone();
    let rules = *world.resource::<DailyRules>();
    let now = world.resource::<WallClock>().now();
    let (sched, entrance) = record::lookup(data.tower(), rules, now);
    let Some(passed) = Passed::of(data.tower(), sched, entrance, &run) else {
        warn!("tower floor {:?} lost its rows during the level", run.floor);
        world.entity_mut(player).insert(run);

        return TowerLevelEndNotify::default();
    };

    // Step 1: Record the level result.
    let level_index = run.level_index;
    let LevelRecord { records, first_pass, new_stars, next } =
        record_level(world, player, &passed, &run, settle);

    // Step 2: Advance the run.
    let levels = schedule::level_count(passed.tables, passed.floor_row.level_group_id);
    let finished = level_index >= levels;
    if finished {
        run.state = RunState::FloorFinished;
    } else {
        progress::next_level(passed.tables, &mut run);
        run.mirror = settle.avatars.clone();
    }

    // Step 3: Store, notify and report.
    world.entity_mut(player).insert((records, run));
    handlers::notify_cur_level(world, player);
    let floors: Vec<_> = [Some(passed.floor), next].into_iter().flatten().collect();
    handlers::notify_floor_records(world, player, &floors);
    watchers::report_stars(world, player, new_stars);
    watchers::report_unhurt(world, player, passed.floor_index(), level_index, settle);

    // Step 4: Grant the first pass reward.
    let reward_item_list = if first_pass {
        grant_first_pass(world, player, &passed)
    } else {
        Vec::new()
    };

    watchers::report_finish(world, player, passed.floor_index(), level_index);
    let (continue_state, next_floor_id) = match (finished, next) {
        (false, _) => (CONTINUE_NEXT_LEVEL, 0),
        (true, Some(next)) => (CONTINUE_NEXT_FLOOR, next.0),
        (true, None) => (CONTINUE_NONE, 0),
    };

    TowerLevelEndNotify {
        reward_item_list,
        finished_star_cond_list: settle.stars.conds(),
        is_success: true,
        continue_state,
        next_floor_id,
        ..TowerLevelEndNotify::default()
    }
}

/// What recording a passed level changed.
struct LevelRecord {
    records: TowerRecords,
    first_pass: bool,
    new_stars: u32,
    next: Option<TowerFloorId>,
}

/// Records the stars, the fight statistics and the summary of the level the run just passed.
fn record_level(
    world: &World,
    player: Entity,
    passed: &Passed,
    run: &TowerProgress,
    settle: &TowerSettle,
) -> LevelRecord {
    let level_index = run.level_index;
    let open = basic::is_open(world, player, OPEN_STATE);

    let mut records = world
        .get::<TowerRecords>(player)
        .cloned()
        .unwrap_or_default();
    let floor_record = records.floors.entry(passed.floor).or_default();
    let first_pass = !floor_record.levels.contains_key(&level_index);
    let best = floor_record.levels.entry(level_index).or_default();
    let new_stars = StarMask(settle.stars.0 & !best.0).count();
    best.0 |= settle.stars.0;
    let next = passed.open_next_floor(&mut records, open);
    if passed.is_past_entrance() {
        records
            .fight
            .add_level(&team_avatars(world, player, &run.teams));
        records.fight.merge(&settle.fight);
    }

    passed.update_summary(&mut records, level_index);

    LevelRecord { records, first_pass, new_stars, next }
}

impl<'a> Passed<'a> {
    fn of(
        tables: &'a TowerTables,
        sched: Option<CurrentSchedule<'a>>,
        entrance: Vec<TowerFloorId>,
        run: &TowerProgress,
    ) -> Option<Self> {
        let floor = run.floor?;
        let floor_row = tables.floors.get(floor.0)?;
        let level_row = schedule::level_row(tables, floor_row.level_group_id, run.level_index)?;

        Some(Self {
            tables,
            sched,
            entrance,
            floor,
            floor_row,
            level_row,
        })
    }

    fn lineup(&self) -> Vec<TowerFloorId> {
        schedule::lineup(&self.entrance, self.sched.as_ref())
    }

    /// 1 to 12, entrance floors first.
    fn floor_index(&self) -> u32 {
        schedule::floor_index(&self.lineup(), self.floor).unwrap_or(0)
    }

    fn is_past_entrance(&self) -> bool {
        !self.entrance.contains(&self.floor)
    }

    /// The floor after this one gets a record once it may be entered, `Some` while it has one.
    fn open_next_floor(&self, records: &mut TowerRecords, open: bool) -> Option<TowerFloorId> {
        let lineup = self.lineup();
        let index = schedule::floor_index(&lineup, self.floor)?;
        let next = *lineup.get(index as usize)?;
        let sched = self.sched.as_ref();
        let enterable = schedule::check_floor_enterable(
            records,
            sched,
            &self.entrance,
            self.tables,
            index + 1,
            open,
        );
        if enterable.is_ok() {
            records.floors.entry(next).or_default();
        }

        records.floors.contains_key(&next).then_some(next)
    }

    fn update_summary(&self, records: &mut TowerRecords, level_index: u32) {
        let Some(sched) = &self.sched else {
            return;
        };

        let floor_index = self.floor_index();
        let total_stars = records
            .floors
            .iter()
            .filter(|(floor, _)| !self.entrance.contains(floor))
            .map(|(_, record)| record.stars())
            .sum();
        let summary = records.summaries.entry(sched.id()).or_default();
        let best = (summary.best_floor_index, summary.best_level_index);
        if (floor_index, level_index) > best {
            summary.best_floor_index = floor_index;
            summary.best_level_index = level_index;
        }

        summary.total_stars = total_stars;
        if self.is_past_entrance() {
            records.fight.summarize(&mut summary.combat);
        }
    }
}

/// Every chosen team's avatars, counted as each tower team's mirror avatars.
fn team_avatars(world: &World, player: Entity, teams: &[Vec<Guid>]) -> Vec<AvatarId> {
    teams
        .iter()
        .flatten()
        .filter_map(|guid| avatar::by_guid(world, player, *guid))
        .filter_map(|entity| world.get::<Avatar>(entity))
        .map(|found| found.avatar_id)
        .collect()
}

/// A full bag mails the `TOWER_FIRST_PASS_REWARD` items.
fn grant_first_pass(world: &mut World, player: Entity, passed: &Passed) -> Vec<ItemParam> {
    let Some(sched) = &passed.sched else {
        return Vec::new();
    };

    let reward_id =
        reward::chamber_reward(passed.tables, sched.row, passed.floor_row, passed.level_row);
    let Some(reward_id) = reward_id else {
        return Vec::new();
    };

    let limit = reward::item_limit(passed.tables, passed.floor);
    let reason = ActionReason::limited(ActionReasonType::TOWER_FIRST_PASS_REWARD, limit);
    if let Err(error) = reward::grant_or_mail(world, player, reward_id, reason) {
        warn!(
            "tower level {} first pass reward: {error}",
            passed.level_row.level_id
        );
        return Vec::new();
    }

    // The reward's items are listed even when the item limit refused the grant.
    let data = world.resource::<GameData>().0.clone();

    formula::reward::items(&data, reward_id)
        .unwrap_or_default()
        .into_iter()
        .map(|line| ItemParam {
            item_id: line.item.0,
            count: line.count,
            ..ItemParam::default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_proto::game::{
        ItemParam, TowerCurLevelRecordChangeNotify, TowerFloorRecordChangeNotify,
    };

    use super::*;
    use crate::progress::{RunState, TowerProgress, enter_level, select_buff};
    use crate::record::{FightPair, FloorRecord, TowerRecords};
    use crate::testing::*;
    use crate::{TowerFloorId, TowerScheduleId};

    fn run(harness: &Harness) -> TowerProgress {
        harness
            .world
            .get::<TowerProgress>(harness.player)
            .cloned()
            .unwrap()
    }

    fn records(harness: &Harness) -> TowerRecords {
        harness
            .world
            .get::<TowerRecords>(harness.player)
            .cloned()
            .unwrap()
    }

    /// Teams on `floor`, then into its current level, returning the attempt.
    fn in_level(harness: &mut Harness, floor: u32) -> u32 {
        harness.choose_teams(floor);
        enter(harness)
    }

    fn enter(harness: &mut Harness) -> u32 {
        enter_level(&mut harness.world, harness.player, 0).unwrap();
        harness.settle();
        harness.sent();

        run(harness).attempt
    }

    /// One star, no values, unhurt, and an empty fight.
    fn passed(attempt: u32, outcome: LevelOutcome) -> TowerSettle {
        TowerSettle {
            attempt,
            outcome,
            stars: StarMask(0b001),
            avatars: BTreeMap::new(),
            hurt: false,
            hurt_gadgets: BTreeSet::new(),
            fight: FightStatistic::default(),
        }
    }

    fn settle(
        harness: &mut Harness,
        attempt: u32,
        outcome: LevelOutcome,
        stars: u8,
    ) -> TowerLevelEndNotify {
        let settle = TowerSettle { stars: StarMask(stars), ..passed(attempt, outcome) };
        let player = harness.player;
        let notify = on_dungeon_settled(&mut harness.world, player, &settle);
        harness.settle();

        notify
    }

    const HURT: AvatarState = AvatarState { hp: 0.25, energy: 0.5 };

    /// Settles with Keqing at `state` and the rest of the team absent.
    fn settle_keqing(
        harness: &mut Harness,
        attempt: u32,
        outcome: LevelOutcome,
        state: AvatarState,
    ) {
        let settle = TowerSettle {
            avatars: BTreeMap::from([(harness.guid(KEQING), state)]),
            ..passed(attempt, outcome)
        };
        let player = harness.player;
        on_dungeon_settled(&mut harness.world, player, &settle);
        harness.settle();
    }

    /// Enters the run's level.
    ///
    /// The attempt and the start values the seam puts on the avatars.
    fn enter_with_values(harness: &mut Harness) -> (u32, Vec<(Guid, AvatarState)>) {
        let (_, entered) = enter_level(&mut harness.world, harness.player, 0).unwrap();
        harness.settle();
        harness.sent();

        (entered.attempt, entered.avatars)
    }

    #[test]
    fn a_pass_carries_the_team_values_into_the_next_level() {
        let mut harness = Harness::new();
        let attempt = in_level(&mut harness, FLOOR_1);
        settle_keqing(&mut harness, attempt, LevelOutcome::Success, HURT);

        let (_, start) = enter_with_values(&mut harness);

        assert!(start.contains(&(harness.guid(KEQING), HURT)));
    }

    #[test]
    fn a_retry_after_a_fail_starts_from_the_level_start_values() {
        let mut harness = Harness::new();
        let attempt = in_level(&mut harness, FLOOR_1);
        settle_keqing(&mut harness, attempt, LevelOutcome::Success, HURT);
        let (attempt, first) = enter_with_values(&mut harness);
        let dead = AvatarState { hp: 0.0, energy: 0.0 };
        settle_keqing(&mut harness, attempt, LevelOutcome::Fail, dead);

        let (_, retry) = enter_with_values(&mut harness);

        assert_eq!(retry, first);
        assert!(retry.contains(&(harness.guid(KEQING), HURT)));
    }

    #[test]
    fn the_last_level_keeps_the_run_as_a_finished_floor() {
        let mut harness = Harness::new();
        let attempt = in_level(&mut harness, FLOOR_1);
        settle_keqing(&mut harness, attempt, LevelOutcome::Success, HURT);
        let (attempt, _) = enter_with_values(&mut harness);
        settle_keqing(&mut harness, attempt, LevelOutcome::Success, HURT);
        let (attempt, _) = enter_with_values(&mut harness);

        settle_keqing(&mut harness, attempt, LevelOutcome::Success, HURT);

        let run = run(&harness);
        assert_eq!(run.state, RunState::FloorFinished);
        assert_eq!(
            (run.floor, run.level_index),
            (Some(TowerFloorId(FLOOR_1)), 3)
        );
        let notifies = harness.sent_of::<TowerCurLevelRecordChangeNotify>();
        let record = notifies.last().unwrap().cur_level_record.clone().unwrap();
        assert!(!record.is_empty);
        assert_eq!((record.cur_floor_id, record.cur_level_index), (FLOOR_1, 3));
        assert_eq!(record.tower_team_list.len(), run.teams.len());
    }

    #[test]
    fn a_new_run_enters_with_every_team_avatar_full() {
        let mut harness = Harness::new();
        let attempt = in_level(&mut harness, FLOOR_1);
        settle_keqing(&mut harness, attempt, LevelOutcome::Success, HURT);
        harness.choose_teams(FLOOR_1);

        let (_, start) = enter_with_values(&mut harness);

        let teams = run(&harness).teams.concat();
        let full: Vec<_> = teams
            .into_iter()
            .map(|guid| (guid, AvatarState::FULL))
            .collect();
        assert!(!full.is_empty());
        assert_eq!(start, full);
    }

    fn level_stars(harness: &Harness, floor: u32, level: u32) -> Option<StarMask> {
        let records = records(harness);
        records
            .floors
            .get(&TowerFloorId(floor))?
            .levels
            .get(&level)
            .copied()
    }

    #[test]
    fn a_pass_records_its_stars_and_moves_to_the_next_level() {
        let mut harness = Harness::new();
        let attempt = in_level(&mut harness, FLOOR_1);

        let notify = settle(&mut harness, attempt, LevelOutcome::Success, 0b101);

        assert!(notify.is_success);
        assert_eq!(notify.finished_star_cond_list, [1, 3]);
        assert_eq!(notify.continue_state, 1);
        assert_eq!(level_stars(&harness, FLOOR_1, 1), Some(StarMask(0b101)));
        let run = run(&harness);
        assert_eq!((run.level_index, run.state), (2, RunState::TeamsChosen));
    }

    #[test]
    fn stars_keep_the_best_bits_per_level() {
        let mut harness = Harness::new();
        let attempt = in_level(&mut harness, FLOOR_1);
        settle(&mut harness, attempt, LevelOutcome::Success, 0b011);
        let attempt = in_level(&mut harness, FLOOR_1);

        settle(&mut harness, attempt, LevelOutcome::Success, 0b100);

        assert_eq!(level_stars(&harness, FLOOR_1, 1), Some(StarMask(0b111)));
    }

    #[test]
    fn the_first_pass_reward_is_granted_once() {
        let mut harness = Harness::new();
        let attempt = in_level(&mut harness, FLOOR_1);
        let first = settle(&mut harness, attempt, LevelOutcome::Success, 0b001);
        let attempt = in_level(&mut harness, FLOOR_1);

        let second = settle(&mut harness, attempt, LevelOutcome::Success, 0b001);

        let gems = ItemParam { item_id: GEM.0, count: 5, ..ItemParam::default() };
        assert_eq!(first.reward_item_list, [gems]);
        assert!(second.reward_item_list.is_empty());
        assert_eq!(harness.count(GEM), 5);
    }

    #[test]
    fn a_schedule_floor_takes_the_reward_group_room_reward() {
        let mut harness = Harness::new();
        open_through(&mut harness, FLOOR_2);
        let attempt = in_level(&mut harness, FLOOR_3);

        settle(&mut harness, attempt, LevelOutcome::Success, 0b001);

        assert_eq!(harness.count(GEM), 50);
    }

    /// Every level of the floors before `floor` passed with three stars.
    fn open_through(harness: &mut Harness, floor: u32) {
        let full = FloorRecord {
            levels: [1, 2, 3].map(|index| (index, StarMask(0b111))).into(),
            star_reward_progress: 0,
        };

        let mut records = harness
            .world
            .get_mut::<TowerRecords>(harness.player)
            .unwrap();
        for passed in [FLOOR_1, FLOOR_2, FLOOR_3] {
            records.floors.insert(TowerFloorId(passed), full.clone());
            if passed == floor {
                break;
            }
        }
    }

    #[test]
    fn the_last_level_opens_the_next_floor_and_names_it() {
        let mut harness = Harness::new();
        let attempt = in_level(&mut harness, FLOOR_1);
        settle(&mut harness, attempt, LevelOutcome::Success, 0b111);
        let attempt = enter(&mut harness);
        settle(&mut harness, attempt, LevelOutcome::Success, 0b111);
        let attempt = enter(&mut harness);

        let notify = settle(&mut harness, attempt, LevelOutcome::Success, 0b111);

        assert_eq!((notify.continue_state, notify.next_floor_id), (2, FLOOR_2));
        assert!(
            records(&harness)
                .floors
                .contains_key(&TowerFloorId(FLOOR_2))
        );
        assert_eq!(run(&harness).state, RunState::FloorFinished);
        let floors = harness.sent_of::<TowerFloorRecordChangeNotify>();
        let ids: Vec<u32> = floors[0]
            .tower_floor_record_list
            .iter()
            .map(|floor| floor.floor_id)
            .collect();
        assert_eq!(ids, [FLOOR_1, FLOOR_2]);
    }

    #[test]
    fn a_floor_without_the_stars_for_the_next_ends_with_no_next_floor() {
        let mut harness = Harness::new();
        let attempt = in_level(&mut harness, FLOOR_1);
        settle(&mut harness, attempt, LevelOutcome::Success, 0b001);
        let attempt = enter(&mut harness);
        settle(&mut harness, attempt, LevelOutcome::Success, 0b001);
        let attempt = enter(&mut harness);

        let notify = settle(&mut harness, attempt, LevelOutcome::Success, 0b001);

        assert_eq!((notify.continue_state, notify.next_floor_id), (0, 0));
        assert!(
            !records(&harness)
                .floors
                .contains_key(&TowerFloorId(FLOOR_2))
        );
    }

    #[test]
    fn a_failed_level_keeps_the_records_and_the_level() {
        let mut harness = Harness::new();
        let attempt = in_level(&mut harness, FLOOR_1);

        let notify = settle(&mut harness, attempt, LevelOutcome::Fail, 0b111);

        assert!(!notify.is_success);
        assert_eq!(notify.continue_state, 0);
        assert_eq!(level_stars(&harness, FLOOR_1, 1), None);
        let run = run(&harness);
        assert_eq!((run.level_index, run.state), (1, RunState::TeamsChosen));
    }

    #[test]
    fn a_cancel_answers_an_empty_notify() {
        let mut harness = Harness::new();
        let attempt = in_level(&mut harness, FLOOR_1);

        let notify = settle(&mut harness, attempt, LevelOutcome::Cancel, 0b111);

        assert_eq!(notify, TowerLevelEndNotify::default());
        assert_eq!(run(&harness).state, RunState::TeamsChosen);
    }

    #[test]
    fn a_stale_attempt_changes_nothing() {
        let mut harness = Harness::new();
        let first = in_level(&mut harness, FLOOR_1);
        enter(&mut harness);

        let notify = settle(&mut harness, first, LevelOutcome::Success, 0b111);

        assert_eq!(notify, TowerLevelEndNotify::default());
        assert_eq!(level_stars(&harness, FLOOR_1, 1), None);
        assert_eq!(run(&harness).state, RunState::InLevel);
    }

    #[test]
    fn a_floor_pick_carries_to_the_next_level_and_a_level_pick_does_not() {
        let mut harness = Harness::new();
        let attempt = in_level(&mut harness, FLOOR_1);
        select_buff(&mut harness.world, harness.player, FLOOR_BUFF).unwrap();
        settle(&mut harness, attempt, LevelOutcome::Success, 0b001);
        let attempt = enter(&mut harness);
        select_buff(&mut harness.world, harness.player, LEVEL_BUFF).unwrap();

        settle(&mut harness, attempt, LevelOutcome::Success, 0b001);

        let run = run(&harness);
        assert_eq!(run.buffs, [FLOOR_BUFF]);
        assert_eq!(run.level_buff, None);
    }

    #[test]
    fn a_pass_sends_the_run_then_the_floor_records() {
        let mut harness = Harness::new();
        let attempt = in_level(&mut harness, FLOOR_1);

        settle(&mut harness, attempt, LevelOutcome::Success, 0b001);

        let kinds: Vec<_> = harness
            .sent()
            .into_iter()
            .filter_map(|packet| {
                let run = TowerCurLevelRecordChangeNotify::try_from(packet.clone()).is_ok();
                let floors = TowerFloorRecordChangeNotify::try_from(packet).is_ok();

                (run || floors).then_some(if run { "run" } else { "floors" })
            })
            .collect();
        assert_eq!(kinds, ["run", "floors"]);
    }

    #[test]
    fn a_run_a_rollover_marked_resets_on_its_settle() {
        let mut harness = Harness::new();
        let attempt = in_level(&mut harness, FLOOR_1);
        harness
            .world
            .get_mut::<TowerProgress>(harness.player)
            .unwrap()
            .reset_pending = true;

        let notify = settle(&mut harness, attempt, LevelOutcome::Success, 0b111);

        assert_eq!(notify, TowerLevelEndNotify::default());
        assert_eq!(run(&harness).floor, None);
        assert_eq!(level_stars(&harness, FLOOR_1, 1), None);
    }

    #[test]
    fn a_pass_on_a_schedule_floor_updates_the_summary() {
        let mut harness = Harness::new();
        open_through(&mut harness, FLOOR_2);
        let attempt = in_level(&mut harness, FLOOR_3);

        settle(&mut harness, attempt, LevelOutcome::Success, 0b011);

        let records = records(&harness);
        let summary = &records.summaries[&TowerScheduleId(SCHEDULE)];
        assert_eq!(
            (
                summary.best_floor_index,
                summary.best_level_index,
                summary.total_stars
            ),
            (3, 1, 2)
        );
    }

    #[test]
    fn a_pass_past_the_entrance_counts_every_team_avatar_once() {
        let mut harness = Harness::new();
        open_through(&mut harness, FLOOR_2);
        let attempt = in_level(&mut harness, FLOOR_3);

        settle(&mut harness, attempt, LevelOutcome::Success, 0b001);

        let records = records(&harness);
        let reveals: Vec<_> = records.fight.reveals.into_iter().collect();
        assert_eq!(reveals, [(KEQING, 1), (BENNETT, 1)]);
        let summary = &records.summaries[&TowerScheduleId(SCHEDULE)];
        let revealed: Vec<_> = summary
            .combat
            .most_revealed
            .iter()
            .map(|pair| (pair.avatar, pair.value))
            .collect();
        assert_eq!(revealed, [(KEQING, 1), (BENNETT, 1)]);
    }

    #[test]
    fn a_pass_on_an_entrance_floor_counts_no_reveal() {
        let mut harness = Harness::new();
        let attempt = in_level(&mut harness, FLOOR_1);

        settle(&mut harness, attempt, LevelOutcome::Success, 0b111);

        assert!(records(&harness).fight.reveals.is_empty());
    }

    #[test]
    fn a_pass_past_the_entrance_merges_the_level_fight_into_the_summary() {
        let mut harness = Harness::new();
        open_through(&mut harness, FLOOR_2);
        let attempt = in_level(&mut harness, FLOOR_3);
        let hit = FightPair { avatar: BENNETT, value: 7_500 };
        let settle = TowerSettle {
            fight: FightStatistic {
                kills: BTreeMap::from([(KEQING, 6)]),
                highest_hit: hit,
                ..FightStatistic::default()
            },
            ..passed(attempt, LevelOutcome::Success)
        };

        on_dungeon_settled(&mut harness.world, harness.player, &settle);
        harness.settle();

        let records = records(&harness);
        assert_eq!(records.fight.kills, BTreeMap::from([(KEQING, 6)]));
        let combat = &records.summaries[&TowerScheduleId(SCHEDULE)].combat;
        let kills = FightPair { avatar: KEQING, value: 6 };
        assert_eq!((combat.most_kills, combat.highest_hit), (kills, hit));
    }

    #[test]
    fn an_unhurt_pass_moves_both_unhurt_watchers_and_a_hurt_one_neither() {
        use open_shen_player_watcher::{WatcherConfig, WatcherId, WatcherKind};
        use open_shen_resources::{TypeName, WatcherTriggerType};

        let mut harness = Harness::new();
        let player = harness.player;
        let watchers = [
            (82047, WatcherTriggerType::DoneTowerUnhurt, ["1", "1", ""]),
            (
                82050,
                WatcherTriggerType::DoneTowerGadgetUnhurt,
                ["1", "1", "70350035"],
            ),
        ]
        .map(|(id, kind, [floor, level, gadget])| {
            let id = WatcherId::new(WatcherKind::Achievement, id);
            let config = WatcherConfig {
                trigger: TypeName::Known(kind),
                params: [floor, level, gadget, "", ""].map(Box::from),
                progress: 5,
            };
            open_shen_player_watcher::add(&mut harness.world, player, id, &config);

            id
        });

        let cur = |harness: &Harness| {
            watchers.map(|id| {
                let progress = open_shen_player_watcher::progress(&harness.world, player, id);
                progress.unwrap().cur
            })
        };

        let attempt = in_level(&mut harness, FLOOR_1);
        let unhurt = passed(attempt, LevelOutcome::Success);
        on_dungeon_settled(&mut harness.world, player, &unhurt);
        harness.settle();
        let after_unhurt = cur(&harness);
        let attempt = in_level(&mut harness, FLOOR_1);
        let hurt = TowerSettle {
            hurt: true,
            hurt_gadgets: BTreeSet::from([GadgetId(70350035)]),
            ..passed(attempt, LevelOutcome::Success)
        };

        on_dungeon_settled(&mut harness.world, player, &hurt);
        harness.settle();

        assert_eq!(after_unhurt, [1, 1]);
        assert_eq!(cur(&harness), [1, 1]);
    }

    #[test]
    fn a_settled_pass_moves_every_tower_watcher() {
        use open_shen_player_watcher::{WatcherConfig, WatcherId, WatcherKind};
        use open_shen_resources::{TypeName, WatcherTriggerType};

        let mut harness = Harness::new();
        let player = harness.player;
        let watchers = [
            (75402, WatcherTriggerType::TowerStarsNum, ""),
            (82051, WatcherTriggerType::DoneTowerStars, ""),
            (82044, WatcherTriggerType::FinishTowerLevel, "1"),
        ]
        .map(|(id, kind, floor)| {
            let id = WatcherId::new(WatcherKind::Achievement, id);
            let config = WatcherConfig {
                trigger: TypeName::Known(kind),
                params: [floor, floor, "", "", ""].map(Box::from),
                progress: 72,
            };
            open_shen_player_watcher::add(&mut harness.world, player, id, &config);

            id
        });

        let cur = |harness: &Harness| {
            watchers.map(|id| {
                let progress = open_shen_player_watcher::progress(&harness.world, player, id);
                progress.unwrap().cur
            })
        };

        let attempt = in_level(&mut harness, FLOOR_1);
        settle(&mut harness, attempt, LevelOutcome::Success, 0b101);
        assert_eq!(cur(&harness), [2, 2, 1]);
        let attempt = in_level(&mut harness, FLOOR_1);

        settle(&mut harness, attempt, LevelOutcome::Success, 0b111);

        assert_eq!(cur(&harness), [3, 3, 2]);
    }
}
