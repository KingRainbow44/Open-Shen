use std::collections::BTreeMap;

use crate::ids::{CardId, Controller, RuleId, SkillId};

/// Three characters and 30 cards when built.
///
/// A fixed deck holds one to four characters.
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
    /// A `GCGDeckExcelConfigData` deck: those break the limits, so only 1 to 4 characters.
    Fixed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatSetup {
    pub kind: SeatKind,
    pub deck: DeckList,
    pub card_faces: BTreeMap<CardId, u32>,
    pub card_back: u32,
    pub field_show: u32,
    /// Per character slot, 0 keeps the card's own HP.
    ///
    /// Empty for built decks.
    pub hp_override: Vec<u32>,
    /// A PvE monster side's intentions from the pack.
    ///
    /// Empty for every other seat.
    pub intentions: Vec<PlannedIntention>,
    /// An AI deck's reserve lineup, its waiting zone.
    ///
    /// Empty for a seat with no deck.
    pub reserve: Vec<ReserveCard>,
    /// The slot of the character the game opens this side with.
    ///
    /// `None` leaves the choice to the side.
    pub opening: Option<usize>,
}

/// A reserve entry.
///
/// Each enters once, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReserveCard {
    pub id: CardId,
    /// It enters once its side has this many living characters or fewer.
    pub cond_count: u32,
}

/// The character in starting slot `slot` intends to use `skills` in `round`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedIntention {
    pub round: u32,
    pub slot: usize,
    pub skills: Vec<SkillId>,
}

/// Each wait gets `turn_ms` plus what is left of its phase's pool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhaseTimers {
    /// `turnTime`, the base of every wait.
    pub turn_ms: u64,
    /// `startBonusTime`, the pool of the redraw and the opening character choice.
    pub start_bonus_ms: u64,
    /// `rollBonusTime`, the pool of the reroll.
    pub roll_bonus_ms: u64,
    /// `roundTime`, the pool of a round's actions and forced choices.
    pub round_bonus_ms: u64,
}

/// Any game row's own rules for both sides: Heated Battle Mode cards and the skipped steps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DuelMode {
    /// In each side's combat statuses before the first draw.
    pub combat_statuses: Vec<CardId>,
    /// On every character of both sides before the first draw.
    pub character_statuses: Vec<CardId>,
    /// The game row's `isIgnoreDicePhase`: the round goes from the roll straight to its actions.
    pub skip_reroll: bool,
    /// The game row's `isIgnoreRedraw`: the opening hands are kept as dealt.
    pub skip_redraw: bool,
    /// The game row's `isIgnoreDeckShuffle`: the deck list's last card is drawn first.
    pub keep_deck_order: bool,
    /// Automatic Artistry (`PVE_ABC`): a preparation, then a battle whose turns play themselves.
    pub automatic: bool,
    /// Discover offers each side may redraw, from the start.
    pub discover_refreshes: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuelSetup {
    pub rule: RuleId,
    pub first: FirstHand,
    /// Indexed by `Controller::index`.
    pub seats: [SeatSetup; 2],
    /// Multi's operator override: when set, it replaces the rule row's own timers.
    pub timers: Option<PhaseTimers>,
    pub mode: DuelMode,
    /// The duel ends after this round's End Phase at the latest.
    pub last_round: Option<u32>,
}
