use std::collections::BTreeMap;

use crate::dice::DieFace;
use crate::ids::{CardId, Controller, RuleId};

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
    /// What a PvE monster side plans its intentions with.
    ///
    /// `None` for every other seat.
    pub pve_rule: Option<PveRule>,
    /// An AI deck's reserve lineup, its waiting zone.
    ///
    /// Empty for a seat with no deck.
    pub reserve: Vec<ReserveCard>,
    /// The slot of the character the game opens this side with.
    ///
    /// `None` leaves the choice to the side.
    pub opening: Option<usize>,
    /// This side's scripted dice, one entry per round from round 1.
    ///
    /// Later rounds are random.
    pub fixed_rolls: Vec<FixedRoll>,
    /// In play before the first draw.
    ///
    /// Their entry skills and `EnterPlay` triggers don't run.
    pub starting_cards: Vec<StartingCard>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartingCard {
    pub id: CardId,
    /// The character slot it is equipped to, `None` for the Support Zone.
    pub slot: Option<usize>,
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

/// The virtual dice a monster side pays its planned skills with, and what it prefers.
///
/// The default is the commonest rule of the official decks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PveRule {
    /// Pay any cost.
    pub element_dice: DiceCurve,
    /// Pay unaligned and matching costs only.
    pub any_dice: DiceCurve,
    /// Added to a skill's priority per unaligned die it costs.
    pub unaligned_priority: i32,
    /// Added per energy it costs.
    pub energy_priority: i32,
}

impl Default for PveRule {
    fn default() -> Self {
        Self {
            element_dice: DiceCurve { first: 4, growth: 1, growth_max: 3 },
            any_dice: DiceCurve { first: 2, growth: 0, growth_max: 0 },
            unaligned_priority: 1,
            energy_priority: 3,
        }
    }
}

/// `first` dice in round 1, then `growth` more a round, up to `growth_max` more in all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiceCurve {
    pub first: u32,
    pub growth: u32,
    pub growth_max: u32,
}

impl DiceCurve {
    pub(crate) fn at(self, round: u32) -> u32 {
        let growth = self.growth.saturating_mul(round.saturating_sub(1));

        self.first.saturating_add(growth.min(self.growth_max))
    }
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

/// The dice a scripted round gives instead of random ones.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FixedRoll {
    pub roll: Vec<DieFace>,
    /// For the rerolled dice in order.
    ///
    /// Any past its end stay random.
    pub reroll: Vec<DieFace>,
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
    /// The game row's `isIgnoreDeckShuffle`: the deck list's first card is drawn first.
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
