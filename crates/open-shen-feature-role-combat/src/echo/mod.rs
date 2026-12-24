//! Envisaged Echoes: keys from ended Theater runs, the stages they unlock and each first clear.

pub(crate) mod handlers;
pub(crate) mod persist;
pub(crate) mod trial;

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_resources::{
    CharMasterKeyRow, CharMasterLevelRow, CharMasterOverallRow, CharMasterTables,
};
use open_shen_types::Retcode;

use crate::ScheduleId;

/// 7.3 `OpenStateConfigData` 4805: quest 7068001 finished and Adventure Rank 35.
pub(crate) const ECHO_OPEN_STATE: OpenStateId = OpenStateId(4805);

/// A `CharMasterLevelExcelConfigData` id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EchoLevelId(pub u32);

/// A `CharMasterKeyExcelConfigData` id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct EchoKeyId(pub(crate) u32);

/// What the ended runs of one Theater season cleared, and the keys taken for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeySeason {
    pub(crate) schedule: ScheduleId,
    pub(crate) best_act: u32,
    pub(crate) taken: BTreeSet<EchoKeyId>,
}

/// An unlocked stage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct EchoLevel {
    /// 1 once the first of two phases fell, which Current Progress resumes after.
    pub(crate) cleared_phases: u32,
    pub(crate) finished: bool,
}

/// Player entity: Envisaged Echoes progress.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Echoes {
    pub(crate) keys: u32,
    pub(crate) season: Option<KeySeason>,
    pub(crate) levels: BTreeMap<EchoLevelId, EchoLevel>,
    pub(crate) viewed: BTreeSet<EchoLevelId>,
    /// The client's own bits: 0 the map mark's first look, 1 the update banner.
    pub(crate) view_mark: u64,
}

impl Echoes {
    /// Unclaimed keys go with their season, as the client's own hint says.
    pub(crate) fn record_run(&mut self, schedule: ScheduleId, acts: u32) {
        match self
            .season
            .as_mut()
            .filter(|kept| kept.schedule == schedule)
        {
            Some(season) => season.best_act = season.best_act.max(acts),
            None => {
                self.season = Some(KeySeason { schedule, best_act: acts, taken: BTreeSet::new() });
            }
        }
    }

    pub(crate) fn season_of(&self, schedule: ScheduleId) -> Option<&KeySeason> {
        self.season
            .as_ref()
            .filter(|kept| kept.schedule == schedule)
    }

    /// Returns the keys gained.
    pub(crate) fn take_key(
        &mut self,
        schedule: ScheduleId,
        row: &CharMasterKeyRow,
        rules: &CharMasterOverallRow,
    ) -> Result<u32, Retcode> {
        let key = EchoKeyId(row.id);
        let season = self
            .season
            .as_mut()
            .filter(|kept| kept.schedule == schedule)
            .ok_or(Retcode::FAIL)?;
        if !season.has_finished(row) || season.taken.contains(&key) {
            return Err(Retcode::FAIL);
        }

        let held = self.keys.saturating_add(row.key_count);
        if held > rules.max_keys {
            return Err(Retcode::CHAR_MASTER_KEY_EXCEED_LIMIT);
        }

        season.taken.insert(key);
        self.keys = held;

        Ok(row.key_count)
    }

    pub(crate) fn unlock(
        &mut self,
        level: EchoLevelId,
        rules: &CharMasterOverallRow,
    ) -> Result<(), Retcode> {
        if self.levels.contains_key(&level) {
            return Err(Retcode::FAIL);
        }

        let left = self
            .keys
            .checked_sub(rules.unlock_cost)
            .ok_or(Retcode::CHAR_MASTER_KEY_NOT_ENOUGH)?;
        self.keys = left;
        self.levels.insert(level, EchoLevel::default());

        Ok(())
    }
}

impl KeySeason {
    pub(crate) fn has_finished(&self, row: &CharMasterKeyRow) -> bool {
        row.theater_act().is_some_and(|act| self.best_act >= act)
    }
}

impl EchoLevel {
    /// Current Progress is offered between a stage's two phases, until its first clear.
    pub(crate) fn can_continue(self) -> bool {
        !self.finished && self.cleared_phases > 0
    }

    /// The phases Current Progress leaves behind, none on a restart.
    pub(crate) fn phases_behind(self, resume: bool) -> u32 {
        if resume && self.can_continue() {
            self.cleared_phases
        } else {
            0
        }
    }

    /// True on the first clear.
    pub(crate) fn finish(&mut self) -> bool {
        self.cleared_phases = 0;
        let first = !self.finished;
        self.finished = true;

        first
    }
}

/// The phase after `cleared` that a stage goes on to, `None` past its last.
///
/// One the pack lists no waves for is passed over, unless it lists none for the whole stage.
pub(crate) fn next_phase(
    tables: &CharMasterTables,
    row: &CharMasterLevelRow,
    cleared: u32,
) -> Option<u32> {
    let listed = |phase: &u32| tables.phases.contains((row.level_id, *phase));
    let any_listed = (1..=row.phase_count).any(|phase| listed(&phase));

    (cleared + 1..=row.phase_count).find(|phase| !any_listed || listed(phase))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{CharMasterPhaseRow, Table};

    use super::*;

    const SEASON: ScheduleId = ScheduleId { id: 31, repeat: 0 };
    const NEXT_SEASON: ScheduleId = ScheduleId { id: 31, repeat: 1 };
    const LEVEL: EchoLevelId = EchoLevelId(2);

    fn rules() -> CharMasterOverallRow {
        CharMasterOverallRow {
            id: 1,
            max_keys: 4,
            unlock_cost: 2,
            min_friendship: 8,
            min_avatar_level: 90,
        }
    }

    fn key(id: u32, act: u32) -> CharMasterKeyRow {
        CharMasterKeyRow {
            id,
            cond_type: "PASS_ROLE_COMBAT_ROUND".to_owned(),
            params: vec![act],
            key_count: 1,
        }
    }

    fn after_acts(acts: u32) -> Echoes {
        let mut echoes = Echoes::default();
        echoes.record_run(SEASON, acts);

        echoes
    }

    #[test]
    fn a_key_opens_at_its_act_and_is_taken_once() {
        let mut echoes = after_acts(6);

        let sixth = echoes.take_key(SEASON, &key(1, 6), &rules());
        let again = echoes.take_key(SEASON, &key(1, 6), &rules());
        let tenth = echoes.take_key(SEASON, &key(2, 10), &rules());

        assert_eq!(sixth, Ok(1));
        assert_eq!((again, tenth), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
        assert_eq!(echoes.keys, 1);
    }

    #[test]
    fn a_key_past_the_held_limit_is_refused_and_stays_untaken() {
        let mut echoes = after_acts(10);
        echoes.keys = 4;

        let taken = echoes.take_key(SEASON, &key(1, 6), &rules());

        assert_eq!(taken, Err(Retcode::CHAR_MASTER_KEY_EXCEED_LIMIT));
        assert_eq!(echoes.keys, 4);
        assert!(echoes.season_of(SEASON).unwrap().taken.is_empty());
    }

    #[test]
    fn a_new_season_forgets_the_old_one_s_acts_and_unclaimed_keys() {
        let mut echoes = after_acts(10);

        echoes.record_run(NEXT_SEASON, 3);

        let late = echoes.take_key(SEASON, &key(1, 6), &rules());
        let early = echoes.take_key(NEXT_SEASON, &key(1, 6), &rules());
        assert_eq!((late, early), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
    }

    #[test]
    fn a_worse_run_keeps_the_season_s_best_act() {
        let mut echoes = after_acts(8);

        echoes.record_run(SEASON, 2);

        assert_eq!(echoes.season_of(SEASON).unwrap().best_act, 8);
    }

    #[test]
    fn unlocking_a_stage_pays_its_keys_once() {
        let mut echoes = Echoes { keys: 3, ..Echoes::default() };

        let unlocked = echoes.unlock(LEVEL, &rules());
        let again = echoes.unlock(LEVEL, &rules());
        let other = echoes.unlock(EchoLevelId(3), &rules());

        assert_eq!(unlocked, Ok(()));
        assert_eq!(again, Err(Retcode::FAIL));
        assert_eq!(other, Err(Retcode::CHAR_MASTER_KEY_NOT_ENOUGH));
        assert_eq!(echoes.keys, 1);
    }

    #[test]
    fn a_stage_resumes_after_its_cleared_phase_until_its_first_clear() {
        let fresh = EchoLevel::default();
        let halfway = EchoLevel { cleared_phases: 1, finished: false };
        let mut won = halfway;
        won.finish();

        let behind = [fresh, halfway, won].map(|level| level.phases_behind(true));

        assert_eq!(behind, [0, 1, 0]);
        assert_eq!(halfway.phases_behind(false), 0);
    }

    /// A two-phase stage whose pack lists waves for `phases`.
    fn phases_listed(phases: &[u32]) -> CharMasterTables {
        let row = |phase: &u32| CharMasterPhaseRow {
            level_id: LEVEL.0,
            phase: *phase,
            ..CharMasterPhaseRow::default()
        };
        let rows = phases.iter().map(row).collect();

        CharMasterTables {
            phases: Table::from_rows("phases", rows).unwrap(),
            ..CharMasterTables::default()
        }
    }

    #[test]
    fn a_phase_without_waves_is_passed_over_unless_the_stage_has_none() {
        let row = CharMasterLevelRow {
            level_id: LEVEL.0,
            phase_count: 2,
            ..CharMasterLevelRow::default()
        };
        let path = |listed: &[u32]| {
            let tables = phases_listed(listed);
            [0, 1, 2].map(|cleared| next_phase(&tables, &row, cleared))
        };

        assert_eq!(path(&[1, 2]), [Some(1), Some(2), None]);
        assert_eq!(path(&[2]), [Some(2), Some(2), None]);
        assert_eq!(path(&[1]), [Some(1), None, None]);
        assert_eq!(path(&[]), [Some(1), Some(2), None]);
    }

    #[test]
    fn only_the_first_clear_reports_itself() {
        let mut level = EchoLevel::default();

        assert!(level.finish());
        assert!(!level.finish());
    }
}
