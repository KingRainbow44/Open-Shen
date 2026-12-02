use std::collections::BTreeMap;

use crate::ids::{CardId, Controller, RuleId, SkillId};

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
    /// A PvE monster side's recorded intentions; empty for every other seat.
    pub intentions: Vec<PlannedIntention>,
    pub reserve: Reserve,
}

/// An Endless Swarm side's reserve lineup: each defeated character turns into the next card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reserve {
    pub cards: Vec<CardId>,
    /// Times the list runs before it is spent; `None` repeats it without end.
    pub repeats: Option<u32>,
}

impl Reserve {
    /// The card the `taken`th replacement brings in, none once the list is spent.
    pub fn nth(&self, taken: u32) -> Option<CardId> {
        let len = u32::try_from(self.cards.len())
            .ok()
            .filter(|len| *len > 0)?;
        if self
            .repeats
            .is_some_and(|repeats| taken >= repeats.saturating_mul(len))
        {
            return None;
        }
        let index = usize::try_from(taken % len).expect("an index below the length fits usize");

        Some(self.cards[index])
    }
}

/// The character in starting slot `slot` intends to use `skills` in `round`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedIntention {
    pub round: u32,
    pub slot: usize,
    pub skills: Vec<SkillId>,
}

/// Official `GCGOperationTimer`: each wait gets `turn_ms` plus what is left of its phase's pool.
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

/// Any game row's own rules for both sides: Heated Battle Mode cards and `isIgnoreDicePhase`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DuelMode {
    /// In each side's combat statuses before the first draw.
    pub combat_statuses: Vec<CardId>,
    /// On every character of both sides before the first draw.
    pub character_statuses: Vec<CardId>,
    /// The game row's `isIgnoreDicePhase`: the round goes from the roll straight to its actions.
    pub skip_reroll: bool,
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
    /// The duel ends after this round's End Phase, before the rule's own round limit.
    pub last_round: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reserve_runs_its_list_in_order_for_its_repeats_then_is_spent() {
        let reserve = Reserve {
            cards: vec![CardId(3201), CardId(3406)],
            repeats: Some(2),
        };

        let taken: Vec<Option<CardId>> = (0..5).map(|taken| reserve.nth(taken)).collect();

        let expected = [3201, 3406, 3201, 3406].map(|id| Some(CardId(id)));
        assert_eq!(taken[..4], expected);
        assert_eq!(taken[4], None);
    }

    #[test]
    fn a_reserve_without_repeats_never_runs_out_and_an_empty_one_brings_nothing() {
        let endless = Reserve {
            cards: vec![CardId(3201), CardId(3406)],
            repeats: None,
        };

        assert_eq!(endless.nth(1001), Some(CardId(3406)));
        assert_eq!(Reserve::default().nth(0), None);
    }
}
