//! What a season keeps of its runs, and the rewards that open with it.

pub(crate) mod claim;

use open_shen_ecs::prelude::*;

use crate::ScheduleId;
use crate::echo;
use crate::handlers::current_season;
use crate::run::{RoleCombat, Run};
use crate::watchers::report_ended_run;

/// Player entity: the best run of the season and the rewards taken for it.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SeasonRecord {
    pub(crate) schedule: ScheduleId,
    pub(crate) best_round: u32,
    pub(crate) best_difficulty: u32,
    pub(crate) star_rounds: Vec<u32>,
    pub(crate) star_tarots: Vec<u32>,
    pub(crate) medal_count: u32,
    pub(crate) tarot_count: u32,
    pub(crate) taken_rounds: Vec<u32>,
    /// The arcana counts whose extra round reward was taken.
    pub(crate) taken_tarots: Vec<u32>,
    /// The medal counts whose reward was taken.
    pub(crate) taken_medals: Vec<u32>,
    /// Runs ended over all seasons.
    pub(crate) finished_runs: u32,
    /// The best round over all seasons.
    pub(crate) history_round: u32,
    /// The most arcana acts won in one run over all seasons.
    pub(crate) history_tarots: u32,
    /// The rounds and arcana counts whose one-off reward was taken, ever.
    pub(crate) taken_one_offs: Vec<u32>,
    pub(crate) taken_one_off_tarots: Vec<u32>,
}

impl SeasonRecord {
    /// A new season starts over, the counts over all seasons stay.
    pub(crate) fn enter_season(&mut self, schedule: ScheduleId) {
        if self.schedule == schedule {
            return;
        }

        *self = Self {
            schedule,
            finished_runs: self.finished_runs,
            history_round: self.history_round,
            history_tarots: self.history_tarots,
            taken_one_offs: std::mem::take(&mut self.taken_one_offs),
            taken_one_off_tarots: std::mem::take(&mut self.taken_one_off_tarots),
            ..Self::default()
        };
    }

    /// Counts an ended run, whose rounds, then stars, replace a lesser best.
    fn count(&mut self, run: &Run) {
        self.finished_runs += 1;
        self.history_round = self.history_round.max(run.won_rounds);
        self.tarot_count = self.tarot_count.max(run.won_tarots());
        self.history_tarots = self.history_tarots.max(run.won_tarots());

        let reached = (run.won_rounds, run.medal_count());
        if reached > (self.best_round, self.medal_count) {
            self.best_round = run.won_rounds;
            self.best_difficulty = run.difficulty.0;
            self.medal_count = run.medal_count();
            self.star_rounds.clone_from(&run.star_rounds);
            self.star_tarots = run.star_tarots();
        }
    }
}

/// Counts the player's ended run, unless its season is over.
pub(crate) fn close_run(world: &mut World, player: Entity) {
    let current = current_season(world).map(|season| season.schedule);
    let run = world
        .get::<RoleCombat>(player)
        .and_then(|role_combat| role_combat.run.clone());
    let Some(run) = run.filter(|run| Some(run.schedule) == current && run.won_rounds > 0) else {
        return;
    };

    let mut record = record_of(world, player, run.schedule);
    record.count(&run);
    world.entity_mut(player).insert(record);
    echo::handlers::on_run_ended(world, player, run.schedule, run.won_rounds);
    report_ended_run(world, player, run.won_rounds);
}

/// The record as `schedule` sees it.
pub(crate) fn record_of(world: &World, player: Entity, schedule: ScheduleId) -> SeasonRecord {
    let mut record = world
        .get::<SeasonRecord>(player)
        .cloned()
        .unwrap_or_default();
    record.enter_season(schedule);

    record
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn run(won_rounds: u32, star_rounds: &[u32]) -> Run {
        Run {
            won_rounds,
            star_rounds: star_rounds.to_vec(),
            ..run_at_start()
        }
    }

    #[test]
    fn a_run_replaces_the_best_only_with_more_rounds_or_as_many_and_more_stars() {
        let mut record = SeasonRecord::default();

        record.count(&run(3, &[1]));
        record.count(&run(2, &[1, 2]));
        let after_fewer_rounds = (record.best_round, record.medal_count);
        record.count(&run(3, &[1, 3]));

        assert_eq!(after_fewer_rounds, (3, 1));
        assert_eq!(
            (record.best_round, &record.star_rounds[..]),
            (3, &[1, 3][..])
        );
        assert_eq!(record.finished_runs, 3);
    }

    #[test]
    fn a_new_season_starts_over_and_keeps_the_counts_over_all_seasons() {
        let mut record = SeasonRecord {
            schedule: ScheduleId { id: 30, repeat: 0 },
            ..SeasonRecord::default()
        };
        record.count(&run(3, &[1]));
        record.taken_rounds = vec![1, 2];
        record.taken_medals = vec![3];
        record.taken_one_offs = vec![1];

        let mut again = record.clone();

        record.enter_season(ScheduleId { id: 31, repeat: 0 });
        again.enter_season(ScheduleId { id: 30, repeat: 1 });

        for record in [record, again] {
            assert_eq!((record.best_round, record.taken_rounds.len()), (0, 0));
            assert_eq!((record.finished_runs, record.history_round), (1, 3));
            assert_eq!(
                (record.taken_medals, record.taken_one_offs),
                (vec![], vec![1])
            );
        }
    }
}
