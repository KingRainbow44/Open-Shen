use std::collections::BTreeMap;

use crate::ids::{CardId, Controller, RuleId};

/// Three characters and 30 cards when built; a fixed deck holds one to four characters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeckList {
    pub characters: Vec<CardId>,
    pub cards: Vec<CardId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstHand {
    Random,
    Fixed(Controller),
}

/// A game row's `cardGroupId` deck goes in as `Fixed` even for a player, as an NPC's does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatKind {
    /// Size, character count and copy limits apply.
    Built,
    /// A `GCGDeckExcelConfigData` deck: official ones break the limits, so only 1 to 4 characters.
    Fixed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatSetup {
    pub kind: SeatKind,
    pub deck: DeckList,
    pub card_faces: BTreeMap<CardId, u32>,
    pub card_back: u32,
    pub field_show: u32,
    /// Per character slot, 0 keeps the card's own HP; empty for built decks.
    pub hp_override: Vec<u32>,
}

/// How long each wait lasts; no default exists, so without one nothing times out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhaseTimers {
    /// Redraw and the opening character choice.
    pub init_ms: u64,
    pub reroll_ms: u64,
    pub action_ms: u64,
    pub die_select_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuelSetup {
    pub rule: RuleId,
    pub first: FirstHand,
    /// Indexed by `Controller::index`.
    pub seats: [SeatSetup; 2],
    /// Multi's configured fallback while the rule rows' timer fields stay unnamed.
    pub timers: Option<PhaseTimers>,
}
