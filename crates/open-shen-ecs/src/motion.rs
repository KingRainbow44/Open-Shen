//! Motion state classes that both sides read.

use open_shen_proto::game::MotionState;

/// Official 3.4 tests only `FLY`; the 7.2 client glides in the three split states instead.
pub fn is_gliding(state: MotionState) -> bool {
    matches!(
        state,
        MotionState::FLY | MotionState::FLY_IDLE | MotionState::FLY_SLOW | MotionState::FLY_FAST
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fly_and_the_split_glide_states_are_gliding() {
        let gliding = [
            MotionState::FLY,
            MotionState::FLY_IDLE,
            MotionState::FLY_SLOW,
            MotionState::FLY_FAST,
        ];
        for state in gliding {
            assert!(is_gliding(state), "{state:?}");
        }
    }

    #[test]
    fn powered_flight_drops_and_swimming_are_not_gliding() {
        let other = [
            MotionState::POWERED_FLY,
            MotionState::DROP,
            MotionState::LAND_SPEED,
            MotionState::SWIM_MOVE,
            MotionState::RUN,
        ];
        for state in other {
            assert!(!is_gliding(state), "{state:?}");
        }
    }
}
