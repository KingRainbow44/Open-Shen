use open_shen_ecs::prelude::*;
use open_shen_types::Retcode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EnterToken(pub u32);

const TOKEN_MIN: u32 = 1000;
const TOKEN_MAX: u32 = 99_999;

impl EnterToken {
    /// Uniform in 1000..=99999 (AstaPS's range), never equal to `previous`.
    pub fn generate(rng: &mut WorldRng, previous: Option<EnterToken>) -> Self {
        loop {
            let token = Self(TOKEN_MIN + rng.next_u32() % (TOKEN_MAX - TOKEN_MIN + 1));
            if Some(token) != previous {
                return token;
            }
        }
    }
}

/// Official `ENTER_SCENE_NOTIFY` to `DONE`; none and post are the absence of `Entering`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnterState {
    Notified,
    Ready,
    Initialized,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnterStep {
    Ready,
    InitFinish,
    Done,
    Post,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Advanced {
    To(EnterState),
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EnterError {
    #[error("enter token {got} does not match {expected:?}")]
    TokenMismatch { expected: EnterToken, got: u32 },
    #[error("{step:?} is not valid in state {state:?}")]
    OutOfOrder { state: EnterState, step: EnterStep },
    #[error("no transfer in progress")]
    NotEntering,
}

impl EnterError {
    pub const fn retcode(self) -> Retcode {
        match self {
            Self::TokenMismatch { .. } => Retcode::ENTER_SCENE_TOKEN_INVALID,
            Self::OutOfOrder { .. } | Self::NotEntering => Retcode::FAIL,
        }
    }
}

/// Pure transition; the token is checked before the state, as the official handlers do.
pub fn advance(
    state: EnterState,
    token: EnterToken,
    step: EnterStep,
    got: u32,
) -> Result<Advanced, EnterError> {
    if got != token.0 {
        return Err(EnterError::TokenMismatch {
            expected: token,
            got,
        });
    }
    match (state, step) {
        (EnterState::Notified, EnterStep::Ready) => Ok(Advanced::To(EnterState::Ready)),
        (EnterState::Ready, EnterStep::InitFinish) => Ok(Advanced::To(EnterState::Initialized)),
        (EnterState::Initialized, EnterStep::Done) => Ok(Advanced::To(EnterState::Done)),
        (EnterState::Done, EnterStep::Post) => Ok(Advanced::Finished),
        _ => Err(EnterError::OutOfOrder { state, step }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: EnterToken = EnterToken(4242);

    #[test]
    fn the_four_steps_advance_in_order_and_finish() {
        let steps = [
            (
                EnterState::Notified,
                EnterStep::Ready,
                Advanced::To(EnterState::Ready),
            ),
            (
                EnterState::Ready,
                EnterStep::InitFinish,
                Advanced::To(EnterState::Initialized),
            ),
            (
                EnterState::Initialized,
                EnterStep::Done,
                Advanced::To(EnterState::Done),
            ),
            (EnterState::Done, EnterStep::Post, Advanced::Finished),
        ];
        for (state, step, next) in steps {
            assert_eq!(advance(state, TOKEN, step, TOKEN.0), Ok(next));
        }
    }

    #[test]
    fn a_wrong_token_is_reported_before_the_state() {
        assert_eq!(
            advance(EnterState::Notified, TOKEN, EnterStep::Post, 7),
            Err(EnterError::TokenMismatch {
                expected: TOKEN,
                got: 7
            })
        );
    }

    #[test]
    fn a_repeated_step_is_out_of_order() {
        assert_eq!(
            advance(EnterState::Ready, TOKEN, EnterStep::Ready, TOKEN.0),
            Err(EnterError::OutOfOrder {
                state: EnterState::Ready,
                step: EnterStep::Ready
            })
        );
        assert!(advance(EnterState::Notified, TOKEN, EnterStep::Done, TOKEN.0).is_err());
    }

    #[test]
    fn token_mismatch_maps_to_enter_scene_token_invalid() {
        let mismatch = EnterError::TokenMismatch {
            expected: TOKEN,
            got: 1,
        };
        assert_eq!(mismatch.retcode(), Retcode::ENTER_SCENE_TOKEN_INVALID);
        assert_eq!(EnterError::NotEntering.retcode(), Retcode::FAIL);
    }

    #[test]
    fn generated_tokens_stay_in_range_and_differ_from_the_previous() {
        let mut rng = WorldRng::from_seed(9);
        let mut previous = None;
        for _ in 0..2000 {
            let token = EnterToken::generate(&mut rng, previous);
            assert!((TOKEN_MIN..=TOKEN_MAX).contains(&token.0));
            assert_ne!(Some(token), previous);
            previous = Some(token);
        }
    }
}
