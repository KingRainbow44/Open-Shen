use open_shen_ecs::prelude::*;
use open_shen_proto::game::RoleCombatState;
use open_shen_types::Retcode;

use crate::cast::CastSource;
use crate::{DifficultyId, ScheduleId};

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

    pub(crate) const fn wire(self) -> RoleCombatState {
        match self {
            Self::None => RoleCombatState::NONE,
            Self::ReadySelectAvatar => RoleCombatState::READY_SELECT_AVATAR,
            Self::ReadySelectCard => RoleCombatState::READY_SELECT_CARD,
            Self::ReadyEnterFight => RoleCombatState::READY_ENTER_FIGHT,
            Self::AllFinish => RoleCombatState::ALL_FINISH,
            Self::WaitAllFinish => RoleCombatState::WAIT_ALL_FINISH,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) schedule: ScheduleId,
    pub(crate) difficulty: DifficultyId,
    pub(crate) state: RunState,
    pub(crate) cast: Vec<CastSource>,
    pub(crate) coin: u32,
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
            state: RunState::ReadyEnterFight,
            cast,
            coin: 0,
        }
    }

    /// The coin after `delta`, `None` when it stays; no limit is known, so only `u32` bounds it.
    pub(crate) fn change_coin(&mut self, delta: i64) -> Result<Option<u32>, Retcode> {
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
        let Ok(next) = u32::try_from(next) else {
            return Err(Retcode::ROLE_COMBAT_COIN_EXCEED_LIMIT);
        };
        if next == self.coin {
            return Ok(None);
        }

        self.coin = next;
        Ok(Some(next))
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
    fn a_new_run_waits_on_its_first_act_with_its_cast_and_no_coin() {
        let cast = vec![CastSource::Own(AvatarId(10_000_089))];

        let run = Run::start(ScheduleId(31), DifficultyId(127), cast.clone());

        assert_eq!(run.state, RunState::ReadyEnterFight);
        assert_eq!(
            (run.schedule, run.difficulty),
            (ScheduleId(31), DifficultyId(127))
        );
        assert_eq!(run.cast, cast);
        assert_eq!(run.coin, 0);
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
