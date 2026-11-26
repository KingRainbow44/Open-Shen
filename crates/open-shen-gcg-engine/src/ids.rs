use std::num::NonZeroU32;

use serde::Deserialize;

/// One side of a duel; `A` is the seat at index 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Controller {
    A,
    B,
}

impl Controller {
    pub const ALL: [Self; 2] = [Self::A, Self::B];

    /// `GCGControllerValue`: `GCG_CONTROLLER_A` is 1, `GCG_CONTROLLER_B` is 2.
    pub const fn wire(self) -> u32 {
        match self {
            Self::A => 1,
            Self::B => 2,
        }
    }

    pub const fn from_wire(value: u32) -> Option<Self> {
        match value {
            1 => Some(Self::A),
            2 => Some(Self::B),
            _ => None,
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::A => 0,
            Self::B => 1,
        }
    }

    pub const fn other(self) -> Self {
        match self {
            Self::A => Self::B,
            Self::B => Self::A,
        }
    }
}

/// Per duel, from 1, never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CardGuid(NonZeroU32);

impl CardGuid {
    pub const fn new(value: u32) -> Option<Self> {
        match NonZeroU32::new(value) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

/// A `GCGCharExcelConfigData` or `GCGCardExcelConfigData` id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
pub struct CardId(pub u32);

/// A `GCGSkillExcelConfigData` id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
pub struct SkillId(pub u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RuleId(pub u32);

/// A `GCGDeckExcelConfigData` id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeckId(pub u32);

/// `GCGToken.key`, a client `GCGTokenType` value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
pub struct TokenKey(pub u32);

impl TokenKey {
    pub const HP: Self = Self(1);
    pub const MAX_HP: Self = Self(2);
    pub const ENERGY: Self = Self(4);
    pub const MAX_ENERGY: Self = Self(5);
    /// Rounds left; official `onRoundChange` takes one from every card on the table.
    pub const ROUND_COUNT: Self = Self(6);
    pub const SHIELD: Self = Self(7);
    pub const LIFE: Self = Self(8);
    pub const ATTACH_CRYO: Self = Self(9);
    pub const ATTACH_HYDRO: Self = Self(10);
    pub const ATTACH_PYRO: Self = Self(11);
    pub const ATTACH_ELECTRO: Self = Self(12);
    pub const ATTACH_GEO: Self = Self(13);
    pub const ATTACH_DENDRO: Self = Self(14);
    pub const ATTACH_ANEMO: Self = Self(15);
    pub const COUNTER: Self = Self(16);
    pub const SET_DAMAGE_ELEMENT: Self = Self(17);
    /// Nightsoul points; official `GCGTokenType` runs on past 17 in this order.
    pub const NYX_VALUE: Self = Self(25);
    /// Mavuika's Fighting Spirit, as the 7.1 client numbers `GCG_TOKEN_SPECIAL_ENERGY`.
    pub const SPECIAL_ENERGY: Self = Self(28);
    pub const MAX_SPECIAL_ENERGY: Self = Self(29);
}

/// Milliseconds since the duel was created; the host converts its clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DuelTime(pub u64);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_wire_values_match_gcg_controller_value() {
        assert_eq!(Controller::A.wire(), 1);
        assert_eq!(Controller::B.wire(), 2);
        assert_eq!(Controller::from_wire(2), Some(Controller::B));
        assert_eq!(Controller::from_wire(0), None);
        assert_eq!(Controller::from_wire(3), None);
        assert_eq!(Controller::B.index(), 1);
        assert_eq!(Controller::A.other(), Controller::B);
        assert_eq!(Controller::B.other(), Controller::A);
    }

    #[test]
    fn a_card_guid_is_never_zero() {
        assert_eq!(CardGuid::new(0), None);
        assert_eq!(CardGuid::new(7).map(CardGuid::get), Some(7));
    }
}
