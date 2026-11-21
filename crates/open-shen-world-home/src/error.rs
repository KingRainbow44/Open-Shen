use open_shen_types::Retcode;

use crate::visitors::{HomeAction, HomeRole};

#[derive(Debug, thiserror::Error)]
pub enum HomeError {
    #[error("not a home world")]
    NotHome,
    #[error("module {0} has no table row")]
    UnknownModule(u32),
    #[error("scene {0} has no default arrangement")]
    NoDefaultSave(u32),
    #[error("{action:?} refused for {role:?}")]
    Forbidden { role: HomeRole, action: HomeAction },
    #[error("arrangement refused: {0:?}")]
    Arrangement(ArrangementError),
    #[error("refused: {0:?}")]
    Refused(Retcode),
}

impl HomeError {
    pub fn retcode(&self) -> Retcode {
        match self {
            Self::NotHome => Retcode::HOME_PLAYER_NOT_IN_HOME_WORLD,
            Self::UnknownModule(_) | Self::NoDefaultSave(_) => Retcode::HOME_CLIENT_PARAM_INVALID,
            Self::Forbidden { .. } => Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD,
            Self::Arrangement(error) => error.code,
            Self::Refused(code) => *code,
        }
    }
}

/// The first failing check of `validate`, with the block and index it failed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArrangementError {
    pub code: Retcode,
    pub block: Option<u32>,
    pub index: Option<u32>,
}

impl ArrangementError {
    pub(crate) const fn scene(code: Retcode) -> Self {
        Self {
            code,
            block: None,
            index: None,
        }
    }

    pub(crate) const fn block(code: Retcode, block: u32) -> Self {
        Self {
            code,
            block: Some(block),
            index: None,
        }
    }

    pub(crate) const fn at(code: Retcode, block: u32, index: usize) -> Self {
        Self {
            code,
            block: Some(block),
            index: Some(index as u32),
        }
    }
}
