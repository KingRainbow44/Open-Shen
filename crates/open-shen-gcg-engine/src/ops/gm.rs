//! Console changes to a running duel: GM `TOKEN`, `KILL`, `DICE` and `HAND`.

use crate::catalog::{CardCatalog, CardKind};
use crate::dice::{Dice, DieFace};
use crate::error::OpError;
use crate::ids::{CardGuid, CardId, Controller, TokenKey};
use crate::phase::Awaiting;
use crate::script::effect::DICE_MAX;
use crate::state::{Duel, Life, Zone};
use crate::view::output::{ActionKind, Msg, Pack, Reason};

/// What the console changes.
///
/// Logged with the operations, so a replay repeats it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GmChange {
    /// The character's HP, capped at its max.
    ///
    /// A 0 defeats it as a hit would, in a turn only.
    SetHp { character: CardGuid, hp: u32 },
    /// The operator's dice become `faces`, sorted as a roll is.
    SetDice { faces: Vec<DieFace> },
    /// A new `card` joins the operator's hand, unless it is full.
    AddHand { card: CardId },
}

impl Duel {
    /// Applies `change` for `who`.
    ///
    /// An error changes nothing and produces no pack.
    pub(crate) fn apply_gm(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        change: GmChange,
    ) -> Result<Vec<Pack>, OpError> {
        match change {
            GmChange::SetHp { character, hp } => self.gm_set_hp(catalog, character, hp)?,
            GmChange::SetDice { faces } => self.gm_set_dice(catalog, who, faces)?,
            GmChange::AddHand { card } => self.gm_add_hand(catalog, who, card)?,
        }

        Ok(self.take_log())
    }

    /// The character card with this guid, on either side.
    pub fn character_by_guid(&self, guid: CardGuid) -> Option<CardGuid> {
        self.character(guid).is_some().then_some(guid)
    }

    /// The character with this card id on `side`, defeated or not.
    pub fn character_on(&self, side: Controller, id: CardId) -> Option<CardGuid> {
        self.fields[side.index()]
            .characters
            .iter()
            .copied()
            .find(|guid| self.cards[guid].id == id)
    }

    /// As `character_on` on `who`'s side, or the other side's when `who` fields no copy.
    ///
    /// A defeated own copy is still the one named, so setting its HP is refused.
    pub fn character_by_id(&self, who: Controller, id: CardId) -> Option<CardGuid> {
        self.character_on(who, id)
            .or_else(|| self.character_on(who.other(), id))
    }

    /// At 0 the defeat runs, then the turn reopens as after a card.
    fn gm_set_hp(
        &mut self,
        catalog: &CardCatalog,
        character: CardGuid,
        hp: u32,
    ) -> Result<(), OpError> {
        let state = self
            .character(character)
            .ok_or(OpError::BadCard(character))?;
        if state.life != Life::Alive {
            return Err(OpError::Defeated);
        }

        let in_turn = matches!(self.awaiting, Awaiting::Action { .. });
        if hp == 0 && !in_turn {
            return Err(OpError::WrongPhase(self.phase));
        }

        let before = state.hp;
        let after = hp.min(state.max_hp);
        self.open_pack(ActionKind::SendMessage, None);
        self.character_mut(character).expect("checked above").hp = after;
        self.emit_token(character, TokenKey::HP, before, after, Reason::Gm);
        if after > 0 {
            self.notify_cost_in_turn(catalog);
            return Ok(());
        }

        let guard = self.defeat_guard(catalog, character);
        if guard.is_none() {
            self.character_mut(character).expect("checked above").life = Life::Defeated;
            self.fresh_defeats.push(character);
        }

        self.resolve(catalog, guard.into_iter().collect());
        if self.outcome.is_none() {
            self.stop_clock(self.current);
            self.hand_turn(catalog);
        }

        Ok(())
    }

    /// At most as many dice as a side may hold.
    fn gm_set_dice(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        faces: Vec<DieFace>,
    ) -> Result<(), OpError> {
        if faces.len() > DICE_MAX {
            return Err(OpError::BadDie(u32::try_from(DICE_MAX).expect("16 fits")));
        }

        let priority = self.dice_priority(who);
        let mut dice = Dice::new(faces);
        dice.sort(&priority);
        let before = self.fields[who.index()].dice.slot_faces();
        let after = dice.slot_faces();
        self.fields[who.index()].dice = dice;

        self.open_pack(ActionKind::SendMessage, None);
        self.emit(Msg::AddDice { controller: who, before, after, reason: Reason::Gm });
        self.notify_cost_in_turn(catalog);

        Ok(())
    }

    /// Narrowed to action cards.
    fn gm_add_hand(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        id: CardId,
    ) -> Result<(), OpError> {
        let kind = catalog.card(id).map(|card| card.kind);
        let action = matches!(
            kind,
            Some(CardKind::Event | CardKind::Modify | CardKind::Assist)
        );
        let limit = usize::try_from(self.rule.hand_limit).expect("a hand limit fits usize");
        if !action || self.fields[who.index()].hand.len() >= limit {
            return Err(OpError::CannotAdd(id));
        }

        self.open_pack(ActionKind::SendMessage, None);
        let card = self.add_card(id, who, Zone::Hand);
        let hand = &mut self.fields[who.index()].hand;
        let pos = u32::try_from(hand.len()).expect("a hand fits u32");
        hand.push(card);
        let snapshot = self.snapshot(card);
        self.emit(Msg::NewCard { card: snapshot });
        self.emit(Msg::AddCards {
            controller: who,
            zone: Zone::Hand,
            cards: vec![card],
            reason: Reason::Gm,
            pos,
        });
        self.notify_cost_in_turn(catalog);

        Ok(())
    }

    /// The 7.2 client reads usable skills and playable cards only from the latest costs.
    fn notify_cost_in_turn(&mut self, catalog: &CardCatalog) {
        if matches!(self.awaiting, Awaiting::Action { .. }) {
            self.notify_cost(catalog);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_resources::GcgCardType;

    use super::*;
    use crate::dice::Element;
    use crate::ops::Operation;
    use crate::phase::Phase;
    use crate::state::EndReason;
    use crate::testing::{T0, in_main, msgs, set_hp};

    fn set_hp_op(character: CardGuid, hp: u32) -> Operation {
        Operation::Gm(GmChange::SetHp { character, hp })
    }

    #[test]
    fn a_gm_hp_above_zero_is_capped_at_the_max_and_sent_as_a_token_change() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let target = duel.active(Controller::B).unwrap();
        let max = duel.character(target).unwrap().max_hp;

        let packs = duel
            .apply(&catalog, Controller::A, set_hp_op(target, 3), T0)
            .unwrap();
        let capped = duel
            .apply(&catalog, Controller::A, set_hp_op(target, max + 5), T0)
            .unwrap();

        assert!(msgs(&packs).contains(&&Msg::TokenChange {
            card: target,
            token: TokenKey::HP,
            before: i32::try_from(max).unwrap(),
            after: 3,
            reason: Reason::Gm,
        }));
        assert_eq!(packs.last().unwrap().action, ActionKind::NotifyCost);
        assert_eq!(duel.character(target).unwrap().hp, max);
        assert!(msgs(&capped).contains(&&Msg::TokenChange {
            card: target,
            token: TokenKey::HP,
            before: 3,
            after: i32::try_from(max).unwrap(),
            reason: Reason::Gm,
        }));
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
    }

    #[test]
    fn a_gm_hp_of_zero_defeats_the_active_character_into_its_die_select() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let victim = duel.active(Controller::B).unwrap();

        let packs = duel
            .apply(&catalog, Controller::A, set_hp_op(victim, 0), T0)
            .unwrap();

        assert!(msgs(&packs).contains(&&Msg::CharDie { controller: Controller::B, card: victim }));
        assert_eq!(duel.character(victim).unwrap().life, Life::Defeated);
        assert_eq!(duel.phase(), Phase::Die);
        assert_eq!(
            duel.awaiting(),
            &Awaiting::DieSelect { who: BTreeSet::from([Controller::B]) }
        );
        let next = duel.field(Controller::B).characters[1];
        let pick = Operation::SelectOnStage { character: next, dice: Vec::new() };
        duel.apply(&catalog, Controller::B, pick, T0).unwrap();
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
    }

    #[test]
    fn a_gm_hp_of_zero_on_the_last_living_character_ends_the_duel() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let characters = duel.field(Controller::B).characters.clone();
        set_hp(&mut duel, characters[1], 0);
        set_hp(&mut duel, characters[2], 0);

        duel.apply(&catalog, Controller::A, set_hp_op(characters[0], 0), T0)
            .unwrap();

        let outcome = duel.outcome().unwrap();
        assert_eq!(outcome.winner, Some(Controller::A));
        assert_eq!(outcome.reason, EndReason::Defeated);
    }

    #[test]
    fn a_gm_hp_refuses_a_defeated_character_a_non_character_and_a_kill_outside_a_turn() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let fallen = duel.field(Controller::B).characters[2];
        set_hp(&mut duel, fallen, 0);
        let hand_card = duel.field(Controller::A).hand[0];
        let victim = duel.active(Controller::B).unwrap();

        assert_eq!(
            duel.apply(&catalog, Controller::A, set_hp_op(fallen, 5), T0),
            Err(OpError::Defeated)
        );
        assert_eq!(
            duel.apply(&catalog, Controller::A, set_hp_op(hand_card, 5), T0),
            Err(OpError::BadCard(hand_card))
        );
        duel.apply(&catalog, Controller::A, set_hp_op(victim, 0), T0)
            .unwrap();
        let survivor = duel.field(Controller::A).characters[1];
        assert_eq!(
            duel.apply(&catalog, Controller::A, set_hp_op(survivor, 0), T0),
            Err(OpError::WrongPhase(Phase::Die))
        );
        assert_eq!(duel.character(survivor).unwrap().life, Life::Alive);
    }

    #[test]
    fn gm_dice_replace_the_operators_dice_sorted_and_refuse_more_than_sixteen() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let pyro = DieFace::Of(Element::Pyro);
        let faces = vec![pyro, DieFace::Omni, pyro];
        let set = Operation::Gm(GmChange::SetDice { faces });

        let packs = duel.apply(&catalog, Controller::A, set, T0).unwrap();

        assert_eq!(
            duel.field(Controller::A).dice.faces(),
            &[DieFace::Omni, pyro, pyro]
        );
        let changed = msgs(&packs).into_iter().any(|msg| {
            matches!(msg, Msg::AddDice { controller: Controller::A, after, reason: Reason::Gm, .. }
                if after.len() == 3)
        });

        assert!(changed);
        assert_eq!(packs.last().unwrap().action, ActionKind::NotifyCost);
        let too_many = Operation::Gm(GmChange::SetDice { faces: vec![pyro; 17] });
        assert_eq!(
            duel.apply(&catalog, Controller::A, too_many, T0),
            Err(OpError::BadDie(16))
        );
        assert_eq!(duel.field(Controller::A).dice.len(), 3);
    }

    #[test]
    fn a_gm_hand_card_joins_the_operators_hand_as_a_new_card() {
        let catalog = CardCatalog::for_tests()
            .card(900_021, GcgCardType::Event, &[], &[])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let held = duel.field(Controller::A).hand.len();
        let add = Operation::Gm(GmChange::AddHand { card: CardId(900_021) });

        let packs = duel.apply(&catalog, Controller::A, add, T0).unwrap();

        let hand = &duel.field(Controller::A).hand;
        assert_eq!(hand.len(), held + 1);
        let added = *hand.last().unwrap();
        assert_eq!(duel.card(added).unwrap().id, CardId(900_021));
        assert!(
            msgs(&packs)
                .iter()
                .any(|msg| matches!(msg, Msg::NewCard { card }
            if card.guid == added && card.zone == Zone::Hand))
        );
        assert!(msgs(&packs).contains(&&Msg::AddCards {
            controller: Controller::A,
            zone: Zone::Hand,
            cards: vec![added],
            reason: Reason::Gm,
            pos: u32::try_from(held).unwrap(),
        }));
        assert_eq!(packs.last().unwrap().action, ActionKind::NotifyCost);
    }

    #[test]
    fn a_gm_hand_card_is_refused_when_unknown_or_the_hand_is_full() {
        let catalog = CardCatalog::for_tests()
            .card(900_021, GcgCardType::Event, &[], &[])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let add = |card| Operation::Gm(GmChange::AddHand { card: CardId(card) });

        let unknown = duel.apply(&catalog, Controller::A, add(999_999), T0);
        let limit = usize::try_from(duel.rule.hand_limit).unwrap();
        while duel.field(Controller::A).hand.len() < limit {
            duel.apply(&catalog, Controller::A, add(900_021), T0)
                .unwrap();
        }

        let full = duel.apply(&catalog, Controller::A, add(900_021), T0);

        assert_eq!(unknown, Err(OpError::CannotAdd(CardId(999_999))));
        assert_eq!(full, Err(OpError::CannotAdd(CardId(900_021))));
    }

    #[test]
    fn a_gm_hand_card_is_refused_unless_it_is_an_action_card() {
        let catalog = CardCatalog::for_tests()
            .card(900_021, GcgCardType::Summon, &[], &[])
            .card(900_022, GcgCardType::State, &[], &[])
            .card(900_023, GcgCardType::Assist, &[], &[])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let add = |card| Operation::Gm(GmChange::AddHand { card: CardId(card) });

        let summon = duel.apply(&catalog, Controller::A, add(900_021), T0);
        let status = duel.apply(&catalog, Controller::A, add(900_022), T0);
        let support = duel.apply(&catalog, Controller::A, add(900_023), T0);

        assert_eq!(summon, Err(OpError::CannotAdd(CardId(900_021))));
        assert_eq!(status, Err(OpError::CannotAdd(CardId(900_022))));
        assert!(support.is_ok());
    }

    #[test]
    fn a_character_is_found_by_its_guid_or_by_its_id_on_the_own_side_first() {
        let catalog = CardCatalog::for_tests().build();
        let duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters[1];
        let other = duel.field(Controller::B).characters[1];
        let id = duel.card(own).unwrap().id;
        let hand_card = duel.field(Controller::A).hand[0];

        assert_eq!(duel.character_by_guid(other), Some(other));
        assert_eq!(duel.character_by_guid(hand_card), None);
        assert_eq!(duel.character_by_id(Controller::A, id), Some(own));
        assert_eq!(duel.character_by_id(Controller::B, id), Some(other));
        assert_eq!(duel.character_on(Controller::B, id), Some(other));
        assert_eq!(
            duel.character_by_id(Controller::A, CardId(other.get())),
            None
        );
        assert_eq!(duel.character_by_id(Controller::A, CardId(999_999)), None);
    }

    #[test]
    fn a_defeated_own_copy_of_a_mirror_character_is_named_and_refused_as_defeated() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters[1];
        let other = duel.field(Controller::B).characters[1];
        let id = duel.card(own).unwrap().id;
        duel.character_mut(own).unwrap().life = Life::Defeated;
        let set = Operation::Gm(GmChange::SetHp { character: own, hp: 3 });

        assert_eq!(duel.character_by_id(Controller::A, id), Some(own));
        assert_eq!(
            duel.apply(&catalog, Controller::A, set, T0),
            Err(OpError::Defeated)
        );
        assert_eq!(duel.character_on(Controller::B, id), Some(other));
    }

    #[test]
    fn an_id_the_own_side_does_not_field_is_found_on_the_other_side() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters[1];
        let other = duel.field(Controller::B).characters[1];
        let id = duel.card(own).unwrap().id;
        duel.cards.get_mut(&own).unwrap().id = CardId(999_998);

        assert_eq!(duel.character_on(Controller::A, id), None);
        assert_eq!(duel.character_by_id(Controller::A, id), Some(other));
    }
}
