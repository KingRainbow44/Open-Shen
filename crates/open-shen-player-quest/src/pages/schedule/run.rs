//! One run through the two weeks, and the rules that move it on.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_resources::{
    QuestTables, ScheduleBuffRow, ScheduleChange, ScheduleCond, ScheduleCondType, ScheduleDayKind,
    ScheduleEffect, ScheduleEndingRow, ScheduleEventRow, ScheduleOperationRow, ScheduleStoryRow,
};

/// `ADBNBMJGJKE.CNDJGHPMFGO`, the client's step of the day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub(super) enum Stage {
    #[default]
    ScheduleSelect = 0,
    SchedulePending = 1,
    ScheduleActive = 2,
    EventSelect = 3,
    EventDone = 4,
    ScheduleResult = 5,
    StoryPending = 6,
    StoryActive = 7,
    DaySettle = 8,
}

impl Stage {
    pub fn from_wire(value: u32) -> Option<Self> {
        let stages = [
            Self::ScheduleSelect,
            Self::SchedulePending,
            Self::ScheduleActive,
            Self::EventSelect,
            Self::EventDone,
            Self::ScheduleResult,
            Self::StoryPending,
            Self::StoryActive,
            Self::DaySettle,
        ];

        stages.into_iter().find(|stage| *stage as u32 == value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(super) enum Outcome {
    Perfect = 1,
    Success = 2,
    Failure = 3,
}

impl Outcome {
    pub fn from_wire(value: u32) -> Option<Self> {
        let outcomes = [Self::Perfect, Self::Success, Self::Failure];
        outcomes
            .into_iter()
            .find(|outcome| *outcome as u32 == value)
    }
}

/// Our own guess: no table or client text holds the odds of a perfect success.
const PERFECT_PERCENT: u32 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct HeldBuff {
    pub id: u32,
    pub left: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Run {
    pub day: u32,
    pub stage: Stage,
    pub white: u32,
    pub black: u32,
    pub energy: u32,
    /// What the day has changed so far.
    pub change: ScheduleChange,
    pub gained_buffs: Vec<u32>,
    pub schedule: u32,
    pub event: u32,
    pub option: u32,
    pub outcome: Option<Outcome>,
    pub story: u32,
    pub ending: u32,
    pub is_new_ending: bool,
    /// The schedule of each day so far, 0 for a day a story filled.
    pub picks: Vec<u32>,
    pub events: BTreeSet<u32>,
    pub stories: BTreeSet<u32>,
    pub buffs: Vec<HeldBuff>,
}

fn moved(value: u32, by: i32, max: u32) -> u32 {
    value.saturating_add_signed(by).min(max)
}

fn difference(new: u32, old: u32) -> i32 {
    i32::try_from(i64::from(new) - i64::from(old)).unwrap_or_default()
}

/// A perfect day doubles an event's gains and drops its losses, a failed one the reverse.
fn scaled(change: ScheduleChange, outcome: Option<Outcome>) -> ScheduleChange {
    change.map(|value| match outcome {
        Some(Outcome::Perfect) => value.max(0) * 2,
        Some(Outcome::Failure) => value.min(0) * 2,
        Some(Outcome::Success) | None => value,
    })
}

impl Run {
    pub fn new(data: &QuestTables) -> Self {
        let rules = &data.schedule.overall;
        let [white, black, _] = rules.first_attributes;
        let mut run = Self {
            white: moved(0, white, rules.white_max),
            black: moved(0, black, rules.black_max),
            energy: rules.energy_max,
            ..Self::default()
        };
        run.enter_day(data, 1);

        run
    }

    /// A day a story fills starts at that story.
    pub fn enter_day(&mut self, data: &QuestTables, day: u32) {
        let story = data.schedule.days.get(day).map_or(0, |row| row.story);
        self.day = day;
        self.story = story;
        self.stage = if story == 0 {
            Stage::ScheduleSelect
        } else {
            Stage::StoryPending
        };
        self.schedule = 0;
        self.event = 0;
        self.option = 0;
        self.outcome = None;
        self.change = ScheduleChange::default();
        self.gained_buffs.clear();
    }

    pub fn apply(&mut self, data: &QuestTables, change: ScheduleChange) {
        let rules = &data.schedule.overall;
        let old = [self.white, self.black, self.energy];
        self.white = moved(self.white, change[0], rules.white_max);
        self.black = moved(self.black, change[1], rules.black_max);
        self.energy = moved(self.energy, change[2], rules.energy_max);

        let new = [self.white, self.black, self.energy];
        for (total, (new, old)) in self.change.iter_mut().zip(new.into_iter().zip(old)) {
            *total += difference(new, old);
        }
    }

    /// A buff takes the place of any other that waits for the same schedule.
    pub fn gain_buff(&mut self, data: &QuestTables, id: u32) {
        let Some(row) = data.schedule.buffs.get(id) else {
            return;
        };

        let shares = |held: &HeldBuff| {
            let other = data.schedule.buffs.get(held.id);
            other.is_some_and(|other| other.schedules == row.schedules)
        };
        self.buffs.retain(|held| !shares(held));
        self.buffs.push(HeldBuff { id, left: row.uses });
        self.gained_buffs.push(id);
    }

    fn effects(&self, data: &QuestTables, schedule: u32) -> Vec<ScheduleEffect> {
        let rows = self
            .buffs
            .iter()
            .filter_map(|held| data.schedule.buffs.get(held.id));
        rows.filter(|row| row.schedules.contains(&schedule))
            .map(|row| row.effect_type)
            .collect()
    }

    /// The day's schedule done: how it went, what it changed, and the buffs it used up.
    pub fn perform(
        &mut self,
        data: &QuestTables,
        row: &ScheduleOperationRow,
        incentive: bool,
        rng: &mut WorldRng,
    ) {
        let effects = self.effects(data, row.schedule_id);
        let (outcome, change) = self.outcome(row, &effects, incentive, rng);

        self.outcome = Some(outcome);
        self.apply(data, change);
        self.picks.push(row.schedule_id);
        self.stage = Stage::EventSelect;

        let uses = |buff: &ScheduleBuffRow| buff.schedules.contains(&row.schedule_id);
        for held in &mut self.buffs {
            if data.schedule.buffs.get(held.id).is_some_and(uses) {
                held.left = held.left.saturating_sub(1);
            }
        }
        self.buffs.retain(|held| held.left > 0);
    }

    /// Too little energy fails the day, as the client warns before it is picked.
    fn outcome(
        &self,
        row: &ScheduleOperationRow,
        effects: &[ScheduleEffect],
        incentive: bool,
        rng: &mut WorldRng,
    ) -> (Outcome, ScheduleChange) {
        let mut change = row.success;
        if effects.contains(&ScheduleEffect::NoEnergy) {
            change[2] = change[2].max(0);
        } else if effects.contains(&ScheduleEffect::EnergyDouble) {
            change[2] *= 2;
        }

        let Some(perfect) = row.perfect else {
            return (Outcome::Success, change);
        };
        if incentive || effects.contains(&ScheduleEffect::AlwaysBigSuccess) {
            return (Outcome::Perfect, perfect);
        }

        let tired = change[2] < 0 && self.energy < change[2].unsigned_abs();
        if tired || effects.contains(&ScheduleEffect::AlwaysFailure) {
            return (Outcome::Failure, row.failure);
        }
        if rng.below(100) < PERFECT_PERCENT {
            return (Outcome::Perfect, perfect);
        }

        (Outcome::Success, change)
    }

    /// The day's event answered; `false` for an answer the event has not got.
    pub fn answer(&mut self, data: &QuestTables, option: u32) -> bool {
        let row = data.schedule.events.get(self.event);
        let index = usize::try_from(option).unwrap_or(usize::MAX);
        let Some(answer) = row.and_then(|row| row.options.get(index)) else {
            return false;
        };
        let Some(change) = answer.change.first_chunk::<3>() else {
            return false;
        };

        self.apply(data, scaled(*change, self.outcome));
        self.gain_buff(data, answer.buff_id);
        self.events.insert(self.event);
        self.option = option;
        self.stage = Stage::EventDone;

        true
    }

    /// An event comes once a run, except the plain ones left when nothing else fits.
    pub fn draw_event(&self, data: &QuestTables, incentive: bool, rng: &mut WorldRng) -> u32 {
        let fits = |row: &&ScheduleEventRow| self.meets(&row.conds, incentive);
        let rows = || data.schedule.events.iter().filter(fits);
        let mut pool: Vec<u32> = rows()
            .filter(|row| !row.is_fallback && !self.events.contains(&row.id))
            .map(|row| row.id)
            .collect();
        if pool.is_empty() {
            pool = rows()
                .filter(|row| row.is_fallback)
                .map(|row| row.id)
                .collect();
        }

        let count = u32::try_from(pool.len()).unwrap_or(u32::MAX);
        if count == 0 {
            return 0;
        }

        pool[rng.below(count) as usize]
    }

    /// The story that follows the day's schedule, if one does.
    pub fn next_story<'a>(
        &self,
        data: &'a QuestTables,
        incentive: bool,
    ) -> Option<&'a ScheduleStoryRow> {
        let rows = data.schedule.stories.iter();
        rows.filter(|row| row.priority > 0 && !self.stories.contains(&row.story_id))
            .filter(|row| self.meets(&row.conds, incentive))
            .min_by_key(|row| row.priority)
    }

    pub fn is_final_day(&self, data: &QuestTables) -> bool {
        let day = data.schedule.days.get(self.day);
        day.is_some_and(|row| row.kind == ScheduleDayKind::FinalTestDay)
    }

    pub fn reached_ending<'a>(&self, data: &'a QuestTables) -> Option<&'a ScheduleEndingRow> {
        let reached = |row: &&ScheduleEndingRow| {
            self.white >= row.white
                && self.black >= row.black
                && row.stories.iter().all(|story| self.stories.contains(story))
        };

        data.schedule
            .endings
            .iter()
            .filter(reached)
            .min_by_key(|row| row.priority)
    }

    fn meets(&self, conds: &[ScheduleCond], incentive: bool) -> bool {
        conds.iter().all(|cond| self.meets_one(cond, incentive))
    }

    fn meets_one(&self, cond: &ScheduleCond, incentive: bool) -> bool {
        let ids = |index: usize| {
            let text = cond.param.get(index).map_or("", String::as_str);
            text.split(',').filter_map(|id| id.trim().parse().ok())
        };
        let first = ids(0).next().unwrap_or(0);

        match cond.kind {
            ScheduleCondType::BlackLess => self.black < first,
            ScheduleCondType::BlackEqual => self.black == first,
            ScheduleCondType::BlackGreater => self.black > first,
            ScheduleCondType::WhiteLess => self.white < first,
            ScheduleCondType::WhiteEqual => self.white == first,
            ScheduleCondType::WhiteGreater => self.white > first,
            ScheduleCondType::EnergyLess => self.energy < first,
            ScheduleCondType::EnergyEqual => self.energy == first,
            ScheduleCondType::EnergyGreater => self.energy > first,
            ScheduleCondType::DayGreater => self.day > first,
            ScheduleCondType::Schedule => self.schedule == first,
            ScheduleCondType::EventFinished => ids(0).all(|id| self.events.contains(&id)),
            ScheduleCondType::StoryFinished => ids(0).all(|id| self.stories.contains(&id)),
            ScheduleCondType::ScheduleCountGreater => {
                let picked = self.picks.iter().filter(|pick| **pick == first).count();
                picked > ids(1).next().unwrap_or(0) as usize
            }
            ScheduleCondType::NoBigSuccess => !incentive,
            ScheduleCondType::None => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FAN_MEETING, REST, test_tables};

    fn perform(run: &mut Run, schedule: u32, incentive: bool) {
        let data = test_tables();
        let row = data.schedule.operations.get(schedule).unwrap();
        run.schedule = schedule;
        run.perform(&data, row, incentive, &mut WorldRng::from_seed(1));
    }

    #[test]
    fn a_tired_day_fails_and_takes_what_the_failure_row_says() {
        let mut run = Run::new(&test_tables());
        run.energy = 20;

        perform(&mut run, FAN_MEETING, false);

        assert_eq!(run.outcome, Some(Outcome::Failure));
        assert_eq!((run.white, run.black, run.energy), (0, 35, 0));
        assert_eq!(run.change, [0, -5, -20]);
    }

    #[test]
    fn incentive_mode_makes_a_perfect_day_that_costs_no_energy() {
        let mut run = Run::new(&test_tables());

        perform(&mut run, FAN_MEETING, true);

        assert_eq!(run.outcome, Some(Outcome::Perfect));
        assert_eq!((run.white, run.black, run.energy), (20, 40, 100));
    }

    #[test]
    fn a_buff_waits_for_its_own_schedule_and_is_used_up_there() {
        let data = test_tables();
        let mut run = Run::new(&data);
        run.gain_buff(&data, 7);
        run.gain_buff(&data, 1);

        perform(&mut run, REST, false);
        let kept = run.buffs.clone();
        perform(&mut run, FAN_MEETING, false);

        assert_eq!(kept, [HeldBuff { id: 1, left: 1 }]);
        assert_eq!(run.outcome, Some(Outcome::Perfect));
        assert!(run.buffs.is_empty());
    }

    #[test]
    fn an_event_doubles_its_gains_after_a_perfect_day_and_its_losses_after_a_failed_one() {
        let change = [5, -2, -10];

        assert_eq!(scaled(change, Some(Outcome::Perfect)), [10, 0, 0]);
        assert_eq!(scaled(change, Some(Outcome::Success)), change);
        assert_eq!(scaled(change, Some(Outcome::Failure)), [0, -4, -20]);
    }

    #[test]
    fn an_event_comes_once_and_then_leaves_the_plain_one() {
        let data = test_tables();
        let mut rng = WorldRng::from_seed(1);
        let mut run = Run::new(&data);
        run.schedule = FAN_MEETING;

        let first = run.draw_event(&data, false, &mut rng);
        run.events.insert(first);
        let second = run.draw_event(&data, false, &mut rng);

        assert_eq!((first, second), (17, 8));
    }

    #[test]
    fn a_story_follows_once_its_attribute_and_schedule_fit() {
        let data = test_tables();
        let mut run = Run::new(&data);
        run.schedule = FAN_MEETING;
        let story = |run: &Run| run.next_story(&data, false).map(|row| row.story_id);

        let early = story(&run);
        run.white = 31;
        let ready = story(&run);
        run.stories.insert(5);

        assert_eq!((early, ready, story(&run)), (None, Some(5), None));
    }

    #[test]
    fn the_best_ending_the_attributes_and_stories_reach_is_told() {
        let data = test_tables();
        let mut run = Run::new(&data);
        let ending = |run: &Run| run.reached_ending(&data).unwrap().id;

        let none = ending(&run);
        run.white = 85;
        let applause_untold = ending(&run);
        run.stories.insert(6);

        assert_eq!((none, applause_untold, ending(&run)), (5, 3, 1));
    }
}
