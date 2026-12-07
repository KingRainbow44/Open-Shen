use std::num::NonZeroU32;

use serde::Deserialize;

/// One side of a duel.
///
/// `A` is the seat at index 0.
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
    /// Rounds left; the round change takes one from every card on the table.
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
    /// The id a henshin turned the card into; the 7.2 client draws the card by it, not its id.
    pub const HENSHIN_CARD_ID: Self = Self(18);
    /// Nightsoul points; the client's `GCGTokenType` skips 24 and 25.
    pub const NYX_VALUE: Self = Self(27);
    /// Mavuika's Fighting Spirit, as the 7.1 client numbers `GCG_TOKEN_SPECIAL_ENERGY`.
    pub const SPECIAL_ENERGY: Self = Self(28);
    pub const MAX_SPECIAL_ENERGY: Self = Self(29);
    /// Skirk's Serpent's Subtlety, as the 7.1 client numbers `GCG_TOKEN_SKIRK_SPECIAL_ENERGY`.
    pub const SKIRK_SPECIAL_ENERGY: Self = Self(30);
    pub const MAX_SKIRK_SPECIAL_ENERGY: Self = Self(31);
    /// Automatic Artistry's Elemental Mastery, raised and lowered, as the 7.1 client numbers them.
    pub const ABC_ELEMENT_MASTERY_ADD: Self = Self(1001);
    pub const ABC_ELEMENT_MASTERY_DOWN: Self = Self(1002);
    /// Automatic Artistry's ATK as the client shows it; the engine sums the three below.
    pub const ABC_ATK: Self = Self(1003);
    pub const ABC_ATK_BASE: Self = Self(1004);
    pub const ABC_ATK_ADD: Self = Self(1005);
    pub const ABC_ATK_DOWN: Self = Self(1006);

    /// The Automatic Artistry token a row's `GCG_TOKEN_*` name stands for.
    ///
    /// `None` for the rest.
    pub fn abc_named(name: &str) -> Option<Self> {
        let key = match name.strip_prefix("GCG_TOKEN_ABC_")? {
            "ELEMENT_MASTERY_ADD" => Self::ABC_ELEMENT_MASTERY_ADD,
            "ELEMENT_MASTERY_DOWN" => Self::ABC_ELEMENT_MASTERY_DOWN,
            "ATK" => Self::ABC_ATK,
            "ATK_BASE" => Self::ABC_ATK_BASE,
            "ATK_ADD" => Self::ABC_ATK_ADD,
            "ATK_DOWN" => Self::ABC_ATK_DOWN,
            _ => return None,
        };

        Some(key)
    }

    /// A token a character row starts with: Automatic Artistry, Fighting Spirit and its gauges.
    pub fn starting_named(name: &str) -> Option<Self> {
        let key = match name {
            "GCG_TOKEN_SPECIAL_ENERGY" => Self::SPECIAL_ENERGY,
            "GCG_TOKEN_MAX_SPECIAL_ENERGY" => Self::MAX_SPECIAL_ENERGY,
            "GCG_TOKEN_SKIRK_SPECIAL_ENERGY" => Self::SKIRK_SPECIAL_ENERGY,
            "GCG_TOKEN_MAX_SKIRK_SPECIAL_ENERGY" => Self::MAX_SKIRK_SPECIAL_ENERGY,
            _ => return Self::abc_named(name),
        };

        Some(key)
    }

    /// The token a summon row's `tokenToShow` names.
    ///
    /// `None` for the rest.
    pub fn shown_named(name: &str) -> Option<Self> {
        let key = match name {
            "GCG_TOKEN_SHIELD" => Self::SHIELD,
            "GCG_TOKEN_LIFE" => Self::LIFE,
            "GCG_TOKEN_COUNTER" => Self::COUNTER,
            _ => return None,
        };

        Some(key)
    }
}

/// Milliseconds since the duel was created.
///
/// The host converts its clock.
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
    fn token_keys_match_the_7_2_client_gcg_token_type() {
        let client = [
            (TokenKey::HP, 1),
            (TokenKey::MAX_HP, 2),
            (TokenKey::ENERGY, 4),
            (TokenKey::MAX_ENERGY, 5),
            (TokenKey::ROUND_COUNT, 6),
            (TokenKey::SHIELD, 7),
            (TokenKey::LIFE, 8),
            (TokenKey::ATTACH_CRYO, 9),
            (TokenKey::ATTACH_HYDRO, 10),
            (TokenKey::ATTACH_PYRO, 11),
            (TokenKey::ATTACH_ELECTRO, 12),
            (TokenKey::ATTACH_GEO, 13),
            (TokenKey::ATTACH_DENDRO, 14),
            (TokenKey::ATTACH_ANEMO, 15),
            (TokenKey::COUNTER, 16),
            (TokenKey::SET_DAMAGE_ELEMENT, 17),
            (TokenKey::NYX_VALUE, 27),
            (TokenKey::SPECIAL_ENERGY, 28),
            (TokenKey::MAX_SPECIAL_ENERGY, 29),
            (TokenKey::SKIRK_SPECIAL_ENERGY, 30),
            (TokenKey::MAX_SKIRK_SPECIAL_ENERGY, 31),
        ];

        for (key, value) in client {
            assert_eq!(key, TokenKey(value));
        }
    }

    #[test]
    fn automatic_artistry_token_names_take_the_7_1_client_numbers() {
        let client = [
            ("GCG_TOKEN_ABC_ELEMENT_MASTERY_ADD", 1001),
            ("GCG_TOKEN_ABC_ELEMENT_MASTERY_DOWN", 1002),
            ("GCG_TOKEN_ABC_ATK", 1003),
            ("GCG_TOKEN_ABC_ATK_BASE", 1004),
            ("GCG_TOKEN_ABC_ATK_ADD", 1005),
            ("GCG_TOKEN_ABC_ATK_DOWN", 1006),
        ];

        for (name, value) in client {
            assert_eq!(TokenKey::abc_named(name), Some(TokenKey(value)), "{name}");
        }

        assert_eq!(TokenKey::abc_named("GCG_TOKEN_LIFE"), None);
        assert_eq!(TokenKey::abc_named("GCG_TOKEN_ABC_CHARGE_UP"), None);
    }

    #[test]
    fn the_tokens_a_summon_shows_take_the_7_2_client_numbers() {
        let client = [
            ("GCG_TOKEN_SHIELD", TokenKey::SHIELD),
            ("GCG_TOKEN_LIFE", TokenKey::LIFE),
            ("GCG_TOKEN_COUNTER", TokenKey::COUNTER),
        ];

        for (name, key) in client {
            assert_eq!(TokenKey::shown_named(name), Some(key), "{name}");
        }
        assert_eq!(TokenKey::shown_named(""), None);
    }

    #[test]
    fn a_card_guid_is_never_zero() {
        assert_eq!(CardGuid::new(0), None);
        assert_eq!(CardGuid::new(7).map(CardGuid::get), Some(7));
    }
}
