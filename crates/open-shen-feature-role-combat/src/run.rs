use open_shen_ecs::prelude::*;
use open_shen_proto::game::RoleCombatState;
use open_shen_resources::{MultiTable, RoleCombatActRow};
use open_shen_types::{AvatarId, DungeonId, Retcode};

use crate::cast::CastSource;
use crate::fight::act_row;
use crate::settle::ActOutcome;
use crate::target::TargetProgress;
use crate::{DifficultyId, ScheduleId};

const FIRST_ACT: u32 = 1;

/// The 7.2 run state enum, with its wire values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum RunState {
    #[default]
    None = 0,
    ReadySelectAvatar = 1,
    ReadySelectCard = 2,
    ReadyEnterFight = 3,
    AllFinish = 4,
    WaitAllFinish = 5,
}

impl RunState {
    pub(crate) const ALL: [Self; 6] = [
        Self::None,
        Self::ReadySelectAvatar,
        Self::ReadySelectCard,
        Self::ReadyEnterFight,
        Self::AllFinish,
        Self::WaitAllFinish,
    ];

    /// An unknown saved value reads as `None`, the state the client clears the run on.
    pub(crate) fn from_wire(value: u32) -> Self {
        Self::ALL
            .into_iter()
            .find(|state| *state as u32 == value)
            .unwrap_or_default()
    }

    /// 29804 enters from each: the avatar and card picks have no paired request yet (082).
    pub(crate) const fn is_ready(self) -> bool {
        matches!(
            self,
            Self::ReadySelectAvatar | Self::ReadySelectCard | Self::ReadyEnterFight
        )
    }

    pub(crate) const fn wire(self) -> RoleCombatState {
        match self {
            Self::None => RoleCombatState::NONE,
            // Unpaired requests leave the pick states, so the client sees the one it can leave.
            Self::ReadySelectAvatar | Self::ReadySelectCard | Self::ReadyEnterFight => {
                RoleCombatState::READY_ENTER_FIGHT
            }
            Self::AllFinish => RoleCombatState::ALL_FINISH,
            Self::WaitAllFinish => RoleCombatState::WAIT_ALL_FINISH,
        }
    }
}

/// The act's fight, unsaved: no instance outlives a session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Fight {
    #[default]
    Idle,
    /// 29804 entered this dungeon; the fight starts once the player arrives in it.
    Entering(DungeonId),
    UnderWay,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) schedule: ScheduleId,
    pub(crate) difficulty: DifficultyId,
    pub(crate) state: RunState,
    pub(crate) cast: Vec<CastSource>,
    pub(crate) coin: u32,
    /// 1-based; a won act moves it on, so a won act is never entered again.
    pub(crate) act: u32,
    /// The last act team 24372 had accepted; fielded when the act is entered.
    pub(crate) team: Vec<AvatarId>,
    /// The level the cast pick rolled for each act, act 1 first; 0 where nothing was rolled.
    pub(crate) levels: Vec<u32>,
    /// 312's field 1: official counts one per won act.
    pub(crate) won_rounds: u32,
    pub(crate) fight: Fight,
    /// Unsaved: the fight's reaction targets, counted from 0 on each arrival.
    pub(crate) targets: Vec<TargetProgress>,
}

impl Run {
    /// The opening coin is server-only (079), so a run starts at 0 until it is recovered.
    pub(crate) fn start(
        schedule: ScheduleId,
        difficulty: DifficultyId,
        cast: Vec<CastSource>,
    ) -> Self {
        Self {
            schedule,
            difficulty,
            state: RunState::ReadySelectCard,
            cast,
            coin: 0,
            act: FIRST_ACT,
            team: Vec::new(),
            levels: Vec::new(),
            won_rounds: 0,
            fight: Fight::Idle,
            targets: Vec::new(),
        }
    }

    /// `None` for an act the cast pick rolled nothing for.
    pub(crate) fn rolled_level(&self, act_index: u32) -> Option<u32> {
        let index = usize::try_from(act_index.checked_sub(1)?).ok()?;
        self.levels.get(index).copied().filter(|level| *level != 0)
    }

    /// Ends the fight on a win or a quit and returns the act won; a loss keeps it for a retry.
    pub(crate) fn end_act(&mut self, outcome: ActOutcome) -> Option<u32> {
        if self.fight != Fight::UnderWay {
            return None;
        }

        match outcome {
            ActOutcome::Fail => None,
            ActOutcome::Cancel => {
                self.fight = Fight::Idle;
                None
            }
            ActOutcome::Success => {
                self.fight = Fight::Idle;
                Some(self.act)
            }
        }
    }

    /// Past the last act with a row the run is finished, and a cast pick may start a new one.
    pub(crate) fn move_on(&mut self, acts: &MultiTable<RoleCombatActRow>) {
        self.act = self.act.saturating_add(1);
        self.won_rounds = self.won_rounds.saturating_add(1);
        self.state = match act_row(acts, self, self.act) {
            Some(_) => RunState::ReadySelectAvatar,
            None => RunState::WaitAllFinish,
        };
    }

    /// The fight 29804 entered starts on arriving in its dungeon; a die retry's rejoin keeps it.
    pub(crate) fn arrive(&mut self, dungeon: DungeonId) -> bool {
        if self.fight != Fight::Entering(dungeon) {
            return false;
        }

        self.fight = Fight::UnderWay;
        self.state = RunState::ReadyEnterFight;
        true
    }

    /// Official follows the last win's `WaitAllFinish` with `AllFinish`; Open Shen does on leaving.
    pub(crate) fn finish_waiting(&mut self) -> bool {
        if self.state != RunState::WaitAllFinish {
            return false;
        }

        self.state = RunState::AllFinish;
        true
    }

    /// Leaving the act's scene ends a fight that a loss kept for its retry.
    pub(crate) fn leave(&mut self) {
        if self.fight == Fight::UnderWay {
            self.fight = Fight::Idle;
        }
    }

    pub(crate) fn is_finished(&self) -> bool {
        matches!(self.state, RunState::WaitAllFinish | RunState::AllFinish)
    }

    /// The coin after `delta`, `None` when it stays.
    pub(crate) fn change_coin(&mut self, delta: i64) -> Result<Option<u32>, Retcode> {
        let next = self.coin_after(delta)?;
        if next == self.coin {
            return Ok(None);
        }

        self.coin = next;
        Ok(Some(next))
    }

    /// No limit is known, so only `u32` bounds the coin.
    pub(crate) fn coin_after(&self, delta: i64) -> Result<u32, Retcode> {
        let Some(next) = i64::from(self.coin).checked_add(delta) else {
            return Err(if delta > 0 {
                Retcode::ROLE_COMBAT_COIN_EXCEED_LIMIT
            } else {
                Retcode::ROLE_COMBAT_COIN_NOT_ENOUGH
            });
        };
        if next < 0 {
            return Err(Retcode::ROLE_COMBAT_COIN_NOT_ENOUGH);
        }

        u32::try_from(next).map_err(|_| Retcode::ROLE_COMBAT_COIN_EXCEED_LIMIT)
    }
}

/// Player entity: the Theater run, `None` between runs.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RoleCombat {
    pub(crate) run: Option<Run>,
}

#[cfg(test)]
mod tests {
    use open_shen_types::AvatarId;

    use super::*;

    #[test]
    fn a_new_run_picks_its_cards_for_act_one_with_its_cast_no_coin_and_no_round_won() {
        let cast = vec![CastSource::Own(AvatarId(10_000_089))];

        let run = Run::start(ScheduleId(31), DifficultyId(127), cast.clone());

        assert_eq!((run.state, run.won_rounds), (RunState::ReadySelectCard, 0));
        assert_eq!(
            (run.schedule, run.difficulty),
            (ScheduleId(31), DifficultyId(127))
        );
        assert_eq!(run.cast, cast);
        assert_eq!(run.coin, 0);
        assert_eq!((run.act, run.team.len(), run.fight), (1, 0, Fight::Idle));
        assert!(run.levels.is_empty());
    }

    #[test]
    fn an_act_s_rolled_level_is_found_by_its_index_and_a_zero_is_none() {
        let mut run = run_with_coin(0);
        run.levels = vec![911, 0];

        let rolled = [0, 1, 2, 3].map(|act_index| run.rolled_level(act_index));

        assert_eq!(rolled, [None, Some(911), None, None]);
    }

    const ACT_DUNGEON: DungeonId = DungeonId(149);

    fn under_way() -> Run {
        let mut run = run_with_coin(0);
        run.fight = Fight::Entering(ACT_DUNGEON);
        run.arrive(ACT_DUNGEON);
        run
    }

    #[test]
    fn arriving_in_the_entered_act_readies_the_run_for_its_fight_once() {
        let mut run = run_with_coin(0);
        run.fight = Fight::Entering(ACT_DUNGEON);

        let started = run.arrive(ACT_DUNGEON);
        let rejoined = run.arrive(ACT_DUNGEON);

        assert_eq!((started, rejoined), (true, false));
        assert_eq!(run.state, RunState::ReadyEnterFight);
    }

    #[test]
    fn the_fight_starts_on_arriving_in_the_dungeon_29804_entered() {
        let mut elsewhere = run_with_coin(0);
        elsewhere.fight = Fight::Entering(ACT_DUNGEON);
        let mut unentered = run_with_coin(0);

        elsewhere.arrive(DungeonId(150));
        unentered.arrive(ACT_DUNGEON);

        assert_eq!(under_way().fight, Fight::UnderWay);
        assert_eq!(elsewhere.fight, Fight::Entering(ACT_DUNGEON));
        assert_eq!(unentered.fight, Fight::Idle);
    }

    #[test]
    fn a_won_act_ends_the_fight_and_is_reported_once() {
        let mut run = under_way();

        let won = run.end_act(ActOutcome::Success);
        let again = run.end_act(ActOutcome::Success);

        assert_eq!((won, again), (Some(1), None));
        assert_eq!((run.act, run.fight), (1, Fight::Idle));
    }

    #[test]
    fn a_lost_act_keeps_the_fight_for_a_retry_until_the_act_is_left() {
        let mut run = under_way();

        let lost = run.end_act(ActOutcome::Fail);
        let retried = run.clone().end_act(ActOutcome::Success);
        run.leave();

        assert_eq!((lost, retried), (None, Some(1)));
        assert_eq!((run.act, run.fight), (1, Fight::Idle));
    }

    #[test]
    fn a_quit_act_ends_the_fight_and_keeps_the_act() {
        let mut run = under_way();

        assert_eq!(run.end_act(ActOutcome::Cancel), None);
        assert_eq!((run.act, run.fight), (1, Fight::Idle));
    }

    #[test]
    fn leaving_a_scene_on_the_way_into_the_act_keeps_the_entry() {
        let mut run = run_with_coin(0);
        run.fight = Fight::Entering(ACT_DUNGEON);

        run.leave();

        assert_eq!(run.fight, Fight::Entering(ACT_DUNGEON));
    }

    #[test]
    fn a_win_with_no_fight_under_way_reports_nothing() {
        let mut entering = run_with_coin(0);
        entering.fight = Fight::Entering(ACT_DUNGEON);

        assert_eq!(run_with_coin(0).end_act(ActOutcome::Success), None);
        assert_eq!(entering.end_act(ActOutcome::Success), None);
    }

    fn act_rows(count: u32) -> MultiTable<RoleCombatActRow> {
        let row = |act_index| RoleCombatActRow {
            schedule_id: 31,
            difficulty_id: 127,
            act_index,
            dungeon_id: Some(ACT_DUNGEON),
            ..RoleCombatActRow::default()
        };
        MultiTable::from_rows("acts", (1..=count).map(row).collect())
    }

    #[test]
    fn a_won_act_counts_its_round_and_moves_on_to_pick_an_avatar_while_a_next_row_exists() {
        let mut run = run_with_coin(0);

        run.move_on(&act_rows(2));

        let moved = (run.act, run.state, run.won_rounds);
        assert_eq!(moved, (2, RunState::ReadySelectAvatar, 1));
        assert!(!run.is_finished());
    }

    #[test]
    fn winning_the_last_act_with_a_row_waits_on_all_finish() {
        let mut run = run_with_coin(0);

        run.move_on(&act_rows(1));

        assert_eq!(
            (run.act, run.state, run.won_rounds),
            (2, RunState::WaitAllFinish, 1)
        );
        assert!(run.is_finished());
    }

    #[test]
    fn the_pick_states_go_out_as_ready_enter_fight_until_their_requests_are_paired() {
        let wire = RunState::ALL.map(RunState::wire);

        let expected = [
            RoleCombatState::NONE,
            RoleCombatState::READY_ENTER_FIGHT,
            RoleCombatState::READY_ENTER_FIGHT,
            RoleCombatState::READY_ENTER_FIGHT,
            RoleCombatState::ALL_FINISH,
            RoleCombatState::WAIT_ALL_FINISH,
        ];
        assert_eq!(wire, expected);
    }

    #[test]
    fn only_a_run_waiting_on_all_finish_finishes_on_leaving_the_act() {
        let mut waiting = run_with_coin(0);
        waiting.state = RunState::WaitAllFinish;
        let mut ready = run_with_coin(0);

        assert!(waiting.finish_waiting());
        assert!(!waiting.finish_waiting());
        assert!(!ready.finish_waiting());
        assert_eq!(
            (waiting.state, ready.state),
            (RunState::AllFinish, RunState::ReadySelectCard)
        );
    }

    #[test]
    fn every_ready_state_may_enter_the_act_and_the_rest_may_not() {
        let ready = RunState::ALL.map(RunState::is_ready);

        assert_eq!(ready, [false, true, true, true, false, false]);
    }

    fn run_with_coin(coin: u32) -> Run {
        let cast = vec![CastSource::Own(AvatarId(10_000_089))];
        let mut run = Run::start(ScheduleId(31), DifficultyId(127), cast);
        run.coin = coin;
        run
    }

    #[test]
    fn a_coin_change_moves_the_coin_and_reports_the_new_amount() {
        let mut run = run_with_coin(40);

        assert_eq!(run.change_coin(20), Ok(Some(60)));
        assert_eq!(run.change_coin(-60), Ok(Some(0)));
        assert_eq!(run.coin, 0);
    }

    #[test]
    fn a_zero_change_reports_nothing() {
        let mut run = run_with_coin(40);

        assert_eq!(run.change_coin(0), Ok(None));
        assert_eq!(run.coin, 40);
    }

    #[test]
    fn a_coin_change_past_either_bound_is_refused_and_leaves_the_coin() {
        let mut short = run_with_coin(10);
        let mut full = run_with_coin(u32::MAX);

        assert_eq!(
            short.change_coin(-11),
            Err(Retcode::ROLE_COMBAT_COIN_NOT_ENOUGH)
        );
        assert_eq!(
            full.change_coin(1),
            Err(Retcode::ROLE_COMBAT_COIN_EXCEED_LIMIT)
        );
        assert_eq!((short.coin, full.coin), (10, u32::MAX));
    }

    #[test]
    fn a_delta_past_i64_is_refused_by_its_sign() {
        let mut run = run_with_coin(10);

        assert_eq!(
            run.change_coin(i64::MAX),
            Err(Retcode::ROLE_COMBAT_COIN_EXCEED_LIMIT)
        );
        assert_eq!(
            run.change_coin(i64::MIN),
            Err(Retcode::ROLE_COMBAT_COIN_NOT_ENOUGH)
        );
        assert_eq!(run.coin, 10);
    }

    #[test]
    fn run_states_round_trip_through_their_wire_values() {
        for state in RunState::ALL {
            assert_eq!(RunState::from_wire(state as u32), state);
        }
        assert_eq!(RunState::from_wire(99), RunState::None);
        assert_eq!(
            RunState::ReadyEnterFight.wire(),
            RoleCombatState::READY_ENTER_FIGHT
        );
    }
}
