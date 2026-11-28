use open_shen_ecs::prelude::*;
use open_shen_proto::game::RoleCombatState;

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
