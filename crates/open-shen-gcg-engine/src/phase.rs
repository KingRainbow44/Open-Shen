use std::collections::BTreeSet;

use crate::ids::Controller;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Start,
    Draw,
    OnStage,
    Dice,
    PreMain,
    Main,
    End,
    Die,
    Reroll,
    Redraw,
    Fin,
}

impl Phase {
    /// `GCGPhaseType`.
    pub const fn wire(self) -> u32 {
        match self {
            Self::Start => 1,
            Self::Draw => 2,
            Self::OnStage => 3,
            Self::Dice => 4,
            Self::Main => 5,
            Self::End => 6,
            Self::Die => 7,
            Self::Fin => 8,
            Self::PreMain => 9,
            Self::Reroll => 10,
            Self::Redraw => 11,
        }
    }
}

/// Whose operation the duel waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Awaiting {
    Redraw {
        who: BTreeSet<Controller>,
    },
    SelectOnStage {
        who: BTreeSet<Controller>,
    },
    Reroll {
        who: BTreeSet<Controller>,
        left: [u8; 2],
    },
    Action {
        who: Controller,
    },
    DieSelect {
        who: Controller,
    },
    Nothing,
}
