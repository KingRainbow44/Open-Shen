pub(crate) mod gm;

use std::collections::BTreeSet;

use crate::ai::free_play_targets;
use crate::catalog::{CardCatalog, CardDef, CardKind, SkillDef, SkillRun, SkillTag};
use crate::dice::{Cost, CostKind, Dice, DieFace, Payment, pay};
use crate::error::OpError;
use crate::ids::{CardGuid, CardId, Controller, DuelTime, SkillId, TokenKey};
use crate::ops::gm::GmChange;
use crate::phase::{Awaiting, Phase};
use crate::resolve::{Action, SkillUse};
use crate::script::effect::{Created, SUPPORTS_MAX};
use crate::script::modifier::Used;
use crate::script::trigger::{Event, ScriptCtx};
use crate::script::{CardMark, CardTag, TriggerPoint};
use crate::state::{Duel, EndReason, Life, Zone};
use crate::view::output::{ActionKind, CardSnapshot, Msg, Pack, Reason};

/// The tag that blocks an attack, on Frozen among others.
pub(crate) const FORBIDDEN_ATTACK: &str = "GCG_TAG_FORBIDDEN_ATTACK";
const IMMUNE_CONTROL: &str = "GCG_TAG_IMMUNE_CONTROL";
/// A played card with this tag is a combat action.
const SLOWLY: &str = "GCG_TAG_SLOWLY";
/// A character holds at most one card of each.
///
/// Equipping another replaces it.
const EQUIP_SLOTS: [&str; 4] = [
    "GCG_TAG_WEAPON",
    "GCG_TAG_ARTIFACT",
    "GCG_TAG_TALENT",
    "GCG_TAG_VEHICLE",
];

/// One client operation (`GCGOperation`).
///
/// The host logs each applied one for replay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operation {
    Redraw {
        cards: Vec<CardGuid>,
    },
    /// The opening choice, a forced choice after a defeat, or a switch in `Main`.
    SelectOnStage {
        character: CardGuid,
        dice: Vec<u32>,
    },
    Reroll {
        dice: Vec<u32>,
    },
    Attack {
        skill: SkillId,
        dice: Vec<u32>,
    },
    PlayCard {
        card: CardGuid,
        dice: Vec<u32>,
        targets: Vec<CardGuid>,
        replace: Option<CardGuid>,
    },
    /// `GCGOperationReboot`: a hand card turns one die into the active character's element.
    Tune {
        card: CardGuid,
        die: u32,
    },
    Pass,
    Surrender,
    /// `GCGOperationDiscover`: the offered card picked.
    Discover {
        card: CardGuid,
    },
    /// `GCGOperationDiscoverRefresh`: a new offer for one of the side's refreshes.
    DiscoverRefresh,
    /// `GCGOperationChangeCharacterIndex`: the side's characters in a new zone order.
    ChangeCharacterIndex {
        characters: Vec<CardGuid>,
    },
    /// A console change, which no client sends and which waits for nobody's turn.
    Gm(GmChange),
}

impl Operation {
    /// The same operation with each die index passed through `map`, as from client slots.
    pub fn map_dice(
        self,
        map: impl Fn(&[u32]) -> Result<Vec<u32>, OpError>,
    ) -> Result<Self, OpError> {
        Ok(match self {
            Self::SelectOnStage { character, dice } => {
                Self::SelectOnStage { character, dice: map(&dice)? }
            }
            Self::Reroll { dice } => Self::Reroll { dice: map(&dice)? },
            Self::Attack { skill, dice } => Self::Attack { skill, dice: map(&dice)? },
            Self::PlayCard { card, dice, targets, replace } => {
                Self::PlayCard { card, dice: map(&dice)?, targets, replace }
            }
            Self::Tune { card, die } => Self::Tune { card, die: map(&[die])?[0] },
            other => other,
        })
    }
}

/// Where a played card goes once paid.
enum Placement {
    Event { targets: Vec<CardGuid> },
    Support { replace: Option<CardGuid> },
    Equip { target: CardGuid },
}

impl Duel {
    /// Applies `op` for `who`.
    ///
    /// An error changes nothing and produces no pack.
    pub fn apply(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        op: Operation,
        now: DuelTime,
    ) -> Result<Vec<Pack>, OpError> {
        if self.outcome.is_some() {
            return Err(OpError::Finished);
        }

        self.now = now;
        let op = match op {
            Operation::Gm(change) => return self.apply_gm(catalog, who, change),
            op => op,
        };

        let (clocks, deadlines) = (self.clocks, self.deadlines);
        self.stop_clock(who);

        match self.dispatch(catalog, who, op) {
            Ok(()) => {
                self.play_automatic_turns(catalog);
                // A side still waiting (another reroll) restarts.
                if self.awaiting.waits_for(who) && self.deadlines[who.index()].is_none() {
                    self.arm(who);
                }

                Ok(self.take_log())
            }
            Err(error) => {
                self.log.clear();
                (self.clocks, self.deadlines) = (clocks, deadlines);

                Err(error)
            }
        }
    }

    fn dispatch(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        op: Operation,
    ) -> Result<(), OpError> {
        if op == Operation::Surrender {
            self.finish(Some(who.other()), EndReason::Surrender);
            return Ok(());
        }

        if !self.awaiting.waits_for(who) {
            return Err(OpError::NotYourTurn);
        }

        match (&self.awaiting, op) {
            (Awaiting::Redraw { .. }, Operation::Redraw { cards }) => {
                self.redraw(catalog, who, cards)
            }
            (Awaiting::SelectOnStage { .. }, Operation::SelectOnStage { character, dice }) => {
                self.choose_opening(catalog, who, character, &dice)
            }
            (Awaiting::Reroll { .. }, Operation::Reroll { dice }) => {
                self.reroll(catalog, who, dice)
            }
            (Awaiting::DieSelect { .. }, Operation::SelectOnStage { character, dice }) => {
                self.choose_after_defeat(catalog, who, character, &dice)
            }
            (Awaiting::Discover { offered, .. }, Operation::Discover { card }) => {
                match offered.contains(&card) {
                    true => self.discover(catalog, who, card),
                    false => Err(OpError::BadCard(card)),
                }
            }
            (Awaiting::Discover { .. }, Operation::DiscoverRefresh) => self.refresh_discover(who),
            (Awaiting::Prep { .. }, Operation::ChangeCharacterIndex { characters }) => {
                self.reorder(who, characters)
            }
            (Awaiting::Prep { .. }, Operation::Pass) => {
                self.ready(catalog, who);
                Ok(())
            }
            (Awaiting::Action { .. }, op) => self.main_operation(catalog, who, op),
            _ => Err(OpError::WrongPhase(self.phase)),
        }
    }

    fn main_operation(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        op: Operation,
    ) -> Result<(), OpError> {
        match op {
            Operation::Attack { skill, dice } => self.attack(catalog, who, skill, &dice),
            Operation::PlayCard { card, dice, targets, replace } => {
                self.play_card(catalog, who, card, &dice, &targets, replace)
            }
            Operation::Tune { card, die } => self.tune(catalog, who, card, die),
            Operation::SelectOnStage { character, dice } => {
                self.switch(catalog, who, character, &dice)
            }
            Operation::Pass => {
                self.pass(catalog, who);
                Ok(())
            }
            Operation::Redraw { .. }
            | Operation::Reroll { .. }
            | Operation::Surrender
            | Operation::Discover { .. }
            | Operation::DiscoverRefresh
            | Operation::ChangeCharacterIndex { .. }
            | Operation::Gm(_) => Err(OpError::WrongPhase(self.phase)),
        }
    }

    /// The opening redraw, or one an effect granted mid-turn, after which the turn goes on.
    fn redraw(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        cards: Vec<CardGuid>,
    ) -> Result<(), OpError> {
        self.check_hand_cards(who, &cards)?;

        if !cards.is_empty() {
            self.open_pack(ActionKind::Redraw, Some(who));
            let field = &mut self.fields[who.index()];
            field.hand.retain(|guid| !cards.contains(guid));
            field.deck.extend(&cards);
            self.rng.shuffle(&mut self.fields[who.index()].deck);
            for guid in &cards {
                self.cards.get_mut(guid).expect("hand cards exist").zone = Zone::Deck;
            }

            self.emit(Msg::MoveCard {
                controller: who,
                from: Zone::Hand,
                to: Zone::Deck,
                cards: cards.clone(),
                failed: Vec::new(),
                reason: Reason::Default,
            });

            let picks = self.redraw_picks(who, &cards);
            // 3.4 sends these in the `Redraw` pack; 7.2 carries a `Draw` one.
            self.open_pack(ActionKind::Draw, Some(who));
            self.draw_cards(who, picks, Reason::Default);
        }

        self.done_waiting(who);

        let opening = self.fields.iter().all(|field| field.active.is_none());
        if !opening {
            self.hand_turn(catalog);
        } else if !self.awaiting.waits_for(who.other()) {
            self.finish_redraw(catalog);
        }

        Ok(())
    }

    /// `is_redraw_same` is off: a returned id comes back only when nothing else is left.
    fn redraw_picks(&self, who: Controller, returned: &[CardGuid]) -> Vec<CardGuid> {
        let ids: BTreeSet<CardId> = returned.iter().map(|guid| self.cards[guid].id).collect();
        let top_first = self.fields[who.index()].deck.iter().rev().copied();
        let (other, same): (Vec<CardGuid>, Vec<CardGuid>) =
            top_first.partition(|guid| !ids.contains(&self.cards[guid].id));

        other.into_iter().chain(same).take(returned.len()).collect()
    }

    fn check_hand_cards(&self, who: Controller, cards: &[CardGuid]) -> Result<(), OpError> {
        let hand = &self.fields[who.index()].hand;
        for (index, guid) in cards.iter().enumerate() {
            if !hand.contains(guid) || cards[..index].contains(guid) {
                return Err(OpError::BadCard(*guid));
            }
        }

        Ok(())
    }

    fn choose_opening(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        character: CardGuid,
        dice: &[u32],
    ) -> Result<(), OpError> {
        if !dice.is_empty() {
            return Err(OpError::CannotPay);
        }

        let slot = self.living_slot(who, character)?;

        self.opening[who.index()] = Some(slot);
        self.done_waiting(who);
        if !self.awaiting.waits_for(who.other()) {
            self.reveal_opening(catalog);
        }

        Ok(())
    }

    /// Puts both opening characters on stage and rolls round 1's dice.
    pub(crate) fn reveal_opening(&mut self, catalog: &CardCatalog) {
        self.open_pack(ActionKind::SelectOnStage, None);
        for controller in Controller::ALL {
            let slot = self.opening[controller.index()].expect("both opening slots are set");
            let field = &mut self.fields[controller.index()];
            field.active = Some(slot);
            let card = field.characters[slot];
            self.emit(Msg::SelectOnStage { controller, card, reason: Reason::InitOnStage });
        }

        // Round 1 is announced here, later ones in End.
        self.open_pack(ActionKind::SendMessage, None);
        self.emit(Msg::DuelDataChange { round: self.round });
        self.enter_dice(catalog);
    }

    /// The character's slot on `who`'s side, if it lives there and is alive.
    fn living_slot(&self, who: Controller, character: CardGuid) -> Result<usize, OpError> {
        let field = &self.fields[who.index()];
        let slot = field
            .characters
            .iter()
            .position(|guid| *guid == character)
            .ok_or(OpError::BadCard(character))?;
        if self.life(character) != Some(Life::Alive) {
            return Err(OpError::Defeated);
        }

        Ok(slot)
    }

    fn reroll(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        dice: Vec<u32>,
    ) -> Result<(), OpError> {
        let mut selected = dice;
        selected.sort_unstable();
        let count = self.fields[who.index()].dice.len();
        for (index, die) in selected.iter().enumerate() {
            if *die as usize >= count || (index > 0 && selected[index - 1] == *die) {
                return Err(OpError::BadDie(*die));
            }
        }

        let finished = match &mut self.awaiting {
            Awaiting::Reroll { left, .. } if !selected.is_empty() => {
                left[who.index()] = left[who.index()].saturating_sub(1);
                left[who.index()] == 0
            }
            _ => true,
        };

        // The side is marked done before the reroll is enqueued.
        if finished {
            self.done_waiting(who);
        }

        if !selected.is_empty() {
            self.reroll_dice(who, selected);
        }

        if finished {
            if self.phase == Phase::Reroll {
                self.hand_turn(catalog);
            } else if !self.awaiting.waits_for(who.other()) {
                self.enter_main(catalog);
            }
        }

        Ok(())
    }

    /// Rolls the `selected` dice again, sorted, in their own `Reroll` pack.
    fn reroll_dice(&mut self, who: Controller, selected: Vec<u32>) {
        self.open_pack(ActionKind::Reroll, Some(who));
        let rolled = Dice::roll(
            u8::try_from(selected.len()).expect("a handful of dice"),
            &mut self.rng,
        );
        let mut faces = rolled.faces().to_vec();
        if let Some(fixed) = self.fixed_roll(who) {
            for (face, fixed) in faces.iter_mut().zip(&fixed.reroll) {
                *face = *fixed;
            }
        }

        let priority = self.dice_priority(who);
        let dice = &mut self.fields[who.index()].dice;
        let slots = dice.slots_of(&selected);
        for (die, face) in selected.iter().zip(&faces) {
            dice.set(*die as usize, *face);
        }

        dice.sort(&priority);
        let faces = dice.slot_faces();
        self.emit(Msg::DiceReroll { controller: who, selected: slots, faces });
    }

    /// Redraws the pending offer from its pool, as many cards, for one of the side's refreshes.
    fn refresh_discover(&mut self, who: Controller) -> Result<(), OpError> {
        let field = &mut self.fields[who.index()];
        if field.discover_refreshes == 0 {
            return Err(OpError::NoRefresh);
        }

        field.discover_refreshes -= 1;
        let count = field.discover_refreshes;

        let pending = &self.discovers[0];
        let (pool, size) = (pending.pool.clone(), pending.offered.len());
        let offered = self.draw_offer(who, &pool, size);
        let stale = std::mem::replace(&mut self.discovers[0].offered, offered.clone());
        for card in stale {
            self.cards.remove(&card);
        }

        self.open_pack(ActionKind::Trigger, Some(who));
        for card in &offered {
            let card = self.snapshot(*card);
            self.emit(Msg::NewCard { card });
        }

        self.emit(Msg::DiscoverRefresh { controller: who, offered: offered.clone(), count });
        self.emit(Msg::DiscoverRefreshCount { controller: who, count });
        self.wait(Awaiting::Discover { who, offered });

        Ok(())
    }

    /// Places the picked offer itself where its effect named, then opens the turn again.
    fn discover(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        card: CardGuid,
    ) -> Result<(), OpError> {
        let pending = self.discovers.remove(0);
        for unpicked in pending.offered.iter().filter(|offered| **offered != card) {
            self.cards.remove(unpicked);
        }

        let picked = Created::picked(card, self.cards[&card].id, pending.place);

        let selected = Event {
            card: Some(card),
            ..Event::at(TriggerPoint::Select, who)
        };

        self.open_pack(ActionKind::Trigger, Some(who));
        // Assumed first in the pick's pack: the 7.2 client finishes the offer page on it.
        self.emit(Msg::DiscoverEnd { controller: who, card });
        self.done_waiting(who);
        let mut actions = self.create_card(catalog, &pending.ctx, picked);
        actions.push(Action::Fire(selected));
        self.resolve(catalog, actions);
        if self.outcome.is_none() {
            self.hand_turn(catalog);
        }

        Ok(())
    }

    pub(crate) fn choose_after_defeat(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        character: CardGuid,
        dice: &[u32],
    ) -> Result<(), OpError> {
        if !dice.is_empty() {
            return Err(OpError::CannotPay);
        }

        let slot = self.living_slot(who, character)?;

        self.open_pack(ActionKind::SelectOnStage, Some(who));
        let field = &mut self.fields[who.index()];
        field.active = Some(slot);
        field.vacated = None;
        field.round_vars.switched_in.insert(character);
        self.emit(Msg::SelectOnStage {
            controller: who,
            card: character,
            reason: Reason::DieOnStage,
        });

        self.place_chosen_statuses(catalog, who);
        self.die_queue.retain(|queued| *queued != who);
        self.done_waiting(who);
        if self.die_queue.is_empty() {
            self.hand_turn(catalog);
        }

        Ok(())
    }

    pub(crate) fn attack(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        skill: SkillId,
        dice: &[u32],
    ) -> Result<(), OpError> {
        let active = self.active(who).ok_or(OpError::SkillUnavailable(skill))?;
        let character = self.character(active).ok_or(OpError::Defeated)?;
        let (skill_def, cost, technique) = self.attackable_skill(catalog, active, skill)?;
        let source = technique.unwrap_or(active);
        let revised = self.skill_cost(catalog, who, active, skill, cost);
        let payment = self.check_action_payment(who, dice, &revised.cost, character.energy)?;

        self.end_turn();
        self.open_pack(ActionKind::Attack, Some(who));
        self.attack_dice = Some(self.fields[who.index()].dice.len());
        self.spend(who, &payment, active);
        let uncounted = catalog
            .skill_ai(skill)
            .is_some_and(|ai| ai.not_in_skill_limit);
        if technique.is_none() && !uncounted {
            self.fields[who.index()].round_vars.skills += 1;
        }

        if skill_def.tag == Some(SkillTag::Burst) {
            self.stats[who.index()].bursts_used += 1;
        }

        let mut actions = consumed(revised.used);
        actions.push(Action::UseSkill {
            source,
            skill,
            from_seq: 0,
            use_kind: match technique {
                Some(_) => SkillUse::Technique,
                None => SkillUse::Active,
            },
            reacted: None,
            targets: Vec::new(),
        });

        self.resolve(catalog, actions);
        self.attack_dice = None;
        self.after_combat_action(catalog, who);

        Ok(())
    }

    /// The skill row, its cost and its Technique card, when `active` may use `skill` directly.
    fn attackable_skill<'a>(
        &self,
        catalog: &'a CardCatalog,
        active: CardGuid,
        skill: SkillId,
    ) -> Result<(&'a SkillDef, &'a Cost, Option<CardGuid>), OpError> {
        let def = catalog
            .character(self.cards[&active].id)
            .ok_or(OpError::SkillUnavailable(skill))?;
        let technique = self.technique_card(catalog, active, skill);
        let skill_def = catalog
            .skill(skill)
            .filter(|_| def.skills.contains(&skill) || technique.is_some())
            .ok_or(OpError::SkillUnavailable(skill))?;
        let runnable = skill_def.run != SkillRun::Unwritten;
        let (Some(cost), true) = (&skill_def.cost, runnable) else {
            return Err(OpError::SkillUnavailable(skill));
        };

        let direct = skill_def.tag != Some(SkillTag::Passive) && !skill_def.not_active;
        let source = technique.unwrap_or(active);
        if !direct || !self.can_attack(catalog, active) || !self.may_use(catalog, source, skill) {
            return Err(OpError::SkillUnavailable(skill));
        }

        Ok((skill_def, cost, technique))
    }

    /// The card attached to `character` whose Technique `skill` is.
    fn technique_card(
        &self,
        catalog: &CardCatalog,
        character: CardGuid,
        skill: SkillId,
    ) -> Option<CardGuid> {
        let is_technique = catalog
            .skill(skill)
            .is_some_and(|def| def.tag == Some(SkillTag::Vehicle));
        let attachments = &self.character(character)?.attachments;

        attachments.iter().copied().find(|card| {
            is_technique
                && catalog
                    .card(self.cards[card].id)
                    .is_some_and(|def| def.skills.contains(&skill))
        })
    }

    /// Alive, with no `FORBIDDEN_ATTACK` card unless `IMMUNE_CONTROL`.
    pub(crate) fn can_attack(&self, catalog: &CardCatalog, character: CardGuid) -> bool {
        let Some(state) = self.character(character) else {
            return false;
        };
        let holds = |tag: &str| {
            state.attachments.iter().any(|card| {
                catalog
                    .card(self.cards[card].id)
                    .is_some_and(|def| def.tags.iter().any(|held| held.0 == tag))
            })
        };

        state.life == Life::Alive && (holds(IMMUNE_CONTROL) || !holds(FORBIDDEN_ATTACK))
    }

    fn check_payment(
        &self,
        who: Controller,
        dice: &[u32],
        cost: &Cost,
        energy: u32,
    ) -> Result<Payment, OpError> {
        let field = &self.fields[who.index()];
        let payment = pay(&field.dice, dice, cost, energy)?;
        if payment.legend && field.used_legend {
            return Err(OpError::CannotPay);
        }

        Ok(payment)
    }

    /// Read by attacks and switches alone: a monster's dice are ignored.
    fn check_action_payment(
        &self,
        who: Controller,
        dice: &[u32],
        cost: &Cost,
        energy: u32,
    ) -> Result<Payment, OpError> {
        if !self.is_monster(who) && !self.automatic {
            return self.check_payment(who, dice, cost, energy);
        }

        let undiced = cost.0.iter().filter(|item| {
            matches!(
                item.kind,
                CostKind::Energy
                    | CostKind::Legend
                    | CostKind::SpecialEnergy
                    | CostKind::SkirkSpecialEnergy
            )
        });

        self.check_payment(who, &[], &Cost(undiced.copied().collect()), energy)
    }

    /// Takes the paid dice, the energy of `payer` and the legend use.
    fn spend(&mut self, who: Controller, payment: &Payment, payer: CardGuid) {
        let field = &mut self.fields[who.index()];
        field.used_legend |= payment.legend;
        if !payment.dice.is_empty() {
            let selected = field.dice.slots_of(&payment.dice);
            field.dice.remove(&payment.dice);
            self.emit(Msg::CostDice { controller: who, selected, reason: Reason::Cost });
        }

        if payment.energy == 0 {
            return;
        }

        let character = self
            .character_mut(payer)
            .expect("only characters pay energy");
        let before = character.energy;
        character.energy -= payment.energy;
        let after = character.energy;
        self.emit_token(payer, TokenKey::ENERGY, before, after, Reason::Cost);
    }

    fn play_card(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        card: CardGuid,
        dice: &[u32],
        targets: &[CardGuid],
        replace: Option<CardGuid>,
    ) -> Result<(), OpError> {
        let (def, cost, placement) = self.checked_play(catalog, who, card, targets, replace)?;
        let equipped = match placement {
            Placement::Equip { target } => Some(target),
            Placement::Event { .. } | Placement::Support { .. } => None,
        };

        let revised = self.card_cost(catalog, who, card, equipped, cost);
        // A talent's energy comes from the character it equips.
        let payer = equipped.unwrap_or(card);
        let energy = self.character(payer).map_or(0, |state| state.energy);
        let payment = self.check_payment(who, dice, &revised.cost, energy)?;

        self.open_pack(ActionKind::PlayCard, Some(who));
        self.spend(who, &payment, payer);

        let used = consumed(revised.used);
        let mut actions = self.put_into_play(catalog, who, card, def, placement, used);
        actions.push(Action::Fire(Event {
            card: Some(card),
            created_before: Some(self.next_guid),
            ..Event::at(TriggerPoint::AfterPlayCard, who)
        }));

        self.resolve(catalog, actions);

        *self.fields[who.index()].played.entry(def.id).or_default() += 1;
        if def.tags.iter().any(|tag| tag.0 == SLOWLY) {
            self.after_combat_action(catalog, who);
        } else {
            self.after_fast_action(catalog);
        }

        Ok(())
    }

    /// Plays a hand card free for `skill`'s effect on the targets the NPC would pick.
    ///
    /// The turn does not end.
    pub(crate) fn play_free(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        card: CardGuid,
        skill: SkillId,
    ) -> Option<Vec<Action>> {
        let targets = free_play_targets(self, catalog, who, card)?;
        let (def, cost, placement) = self.checked_play(catalog, who, card, &targets, None).ok()?;
        let field = &mut self.fields[who.index()];
        if cost.legend() && field.used_legend {
            return None;
        }

        field.used_legend |= cost.legend();

        let mut actions = self.put_into_play(catalog, who, card, def, placement, Vec::new());
        actions.push(Action::Fire(Event {
            card: Some(card),
            created_before: Some(self.next_guid),
            effect: Some(skill),
            ..Event::at(TriggerPoint::AfterPlayCard, who)
        }));
        actions.push(Action::CountPlayed { who, card: def.id });

        Some(actions)
    }

    /// No dice, energy, after-play or turn end, as a preview runs it.
    pub(crate) fn preview_play(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        card: CardGuid,
        targets: &[CardGuid],
    ) -> bool {
        let Ok((def, _, placement)) = self.checked_play(catalog, who, card, targets, None) else {
            return false;
        };

        self.open_pack(ActionKind::PlayCard, Some(who));

        let actions = self.put_into_play(catalog, who, card, def, placement, Vec::new());
        self.resolve(catalog, actions);
        *self.fields[who.index()].played.entry(def.id).or_default() += 1;

        true
    }

    /// The hand card's def, cost and placement once `targets` let it be played.
    fn checked_play<'c>(
        &self,
        catalog: &'c CardCatalog,
        who: Controller,
        card: CardGuid,
        targets: &[CardGuid],
        replace: Option<CardGuid>,
    ) -> Result<(&'c CardDef, &'c Cost, Placement), OpError> {
        self.check_hand_cards(who, &[card])?;
        let id = self.cards[&card].id;
        let def = catalog.card(id).ok_or(OpError::BadCard(card))?;
        let Some(cost) = def.cost.as_ref().filter(|_| catalog.is_playable(id)) else {
            return Err(OpError::BadCard(card));
        };

        let placement = self.placement(who, def, card, targets, replace)?;
        if !self.may_play(catalog, card, targets) {
            return Err(OpError::BadCard(card));
        }

        Ok((def, cost, placement))
    }

    /// Puts the card out of the hand into play, giving its entry skills and `EnterPlay` unresolved.
    fn put_into_play(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        card: CardGuid,
        def: &CardDef,
        placement: Placement,
        mut actions: Vec<Action>,
    ) -> Vec<Action> {
        let invalidated = self.cards[&card].invalidated;
        let placement = match invalidated {
            true => Placement::Event { targets: Vec::new() },
            false => placement,
        };

        self.fields[who.index()].hand.retain(|guid| *guid != card);
        let stays = !matches!(placement, Placement::Event { .. });
        actions.extend(self.place(catalog, who, card, &placement));
        if stays {
            actions.extend(self.start_tokens(catalog, card));
        }

        self.stats[who.index()].cards_played += 1;
        self.fields[who.index()].round_vars.plays += 1;
        *self.fields[who.index()]
            .round_vars
            .played
            .entry(def.id)
            .or_default() += 1;
        let targets = match placement {
            Placement::Event { targets } => targets,
            Placement::Support { .. } | Placement::Equip { .. } => Vec::new(),
        };

        let skills = match invalidated {
            true => Vec::new(),
            false => catalog.entry_skills(def.id),
        };

        actions.extend(skills.into_iter().map(|skill| Action::UseSkill {
            source: card,
            skill,
            from_seq: 0,
            use_kind: SkillUse::Effect,
            reacted: None,
            targets: targets.clone(),
        }));

        if stays {
            actions.push(Action::Fire(Event {
                card: Some(card),
                ..Event::at(TriggerPoint::EnterPlay, who)
            }));
        }

        actions
    }

    /// `play_when_holds`, with the Fighting Spirit and Serpent's Subtlety the cost asks for.
    pub(crate) fn may_use(&self, catalog: &CardCatalog, source: CardGuid, skill: SkillId) -> bool {
        self.holds_special_energy(catalog, source, skill)
            && self.play_when_holds(catalog, source, skill)
    }

    /// The `play_when` of `skill`'s script, read on `source`, the character or Technique card.
    pub(crate) fn play_when_holds(
        &self,
        catalog: &CardCatalog,
        source: CardGuid,
        skill: SkillId,
    ) -> bool {
        catalog.script(skill).is_none_or(|script| {
            self.holds(catalog, &ScriptCtx::new(source, skill), &script.play_when)
        })
    }

    /// Whether `source` holds the Fighting Spirit and Serpent's Subtlety `skill`'s cost asks for.
    fn holds_special_energy(
        &self,
        catalog: &CardCatalog,
        source: CardGuid,
        skill: SkillId,
    ) -> bool {
        let Some(cost) = catalog.skill(skill).and_then(|def| def.cost.as_ref()) else {
            return true;
        };

        let holds = |token: TokenKey, needed: u32| {
            let held = self.cards[&source].tokens.get(&token).copied().unwrap_or(0);
            held >= i32::try_from(needed).unwrap_or(i32::MAX)
        };

        holds(TokenKey::SPECIAL_ENERGY, cost.special_energy())
            && holds(TokenKey::SKIRK_SPECIAL_ENERGY, cost.skirk_special_energy())
    }

    /// Every `play_when` of the card's scripts, read with the chosen targets.
    pub(crate) fn may_play(
        &self,
        catalog: &CardCatalog,
        card: CardGuid,
        targets: &[CardGuid],
    ) -> bool {
        let Some(def) = catalog.card(self.cards[&card].id) else {
            return false;
        };

        def.skills.iter().all(|skill| {
            let Some(script) = catalog.script(*skill) else {
                return true;
            };
            let ctx = ScriptCtx {
                targets: targets.to_vec(),
                ..ScriptCtx::new(card, *skill)
            };

            self.holds(catalog, &ctx, &script.play_when)
        })
    }

    fn placement(
        &self,
        who: Controller,
        def: &CardDef,
        card: CardGuid,
        targets: &[CardGuid],
        replace: Option<CardGuid>,
    ) -> Result<Placement, OpError> {
        let field = &self.fields[who.index()];
        let on_table = |target: &CardGuid| match def.targets_defeated {
            true => field.characters.contains(target) && self.life(*target) == Some(Life::Defeated),
            false => self.in_play(*target),
        };

        match (def.kind, targets) {
            (CardKind::Event, targets) if replace.is_none() && targets.iter().all(on_table) => {
                Ok(Placement::Event { targets: targets.to_vec() })
            }
            (CardKind::Assist, []) => {
                let full = field.supports.len() >= SUPPORTS_MAX;
                match replace {
                    None if !full => Ok(Placement::Support { replace }),
                    Some(old) if full && field.supports.contains(&old) => {
                        Ok(Placement::Support { replace })
                    }
                    _ => Err(OpError::BadTarget),
                }
            }
            (CardKind::Modify, [target]) if replace.is_none() => {
                let own = field.characters.contains(target);
                if own && self.life(*target) == Some(Life::Alive) {
                    Ok(Placement::Equip { target: *target })
                } else {
                    Err(OpError::BadTarget)
                }
            }
            (CardKind::Event | CardKind::Assist | CardKind::Modify, _) => Err(OpError::BadTarget),
            _ => Err(OpError::BadCard(card)),
        }
    }

    /// Opens with a `CardUpdate` from the hand, revealed to both.
    fn place(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        card: CardGuid,
        placement: &Placement,
    ) -> Vec<Action> {
        let reveal = CardSnapshot { revealed: true, ..self.snapshot(card) };
        self.emit(Msg::CardUpdate { card: reveal });
        self.emit(Msg::RemoveCards {
            controller: who,
            zone: Zone::Hand,
            cards: vec![card],
            reason: Reason::PlayCard,
        });

        let mut replaced = Vec::new();
        match placement {
            Placement::Event { .. } => {
                self.cards.get_mut(&card).expect("played card exists").zone = Zone::Removed;
            }
            Placement::Support { replace } => {
                if let Some(old) = *replace {
                    replaced = self.leave_play(catalog, old, Reason::PlayCard);
                }
                self.add_support(who, card);
            }
            Placement::Equip { target } => {
                let target = *target;
                replaced = self.free_slot(catalog, card, target);
                let state = self.cards.get_mut(&card).expect("played card exists");
                state.zone = Zone::Modify;
                state.attached_to = Some(target);
                let attachments = &mut self
                    .character_mut(target)
                    .expect("equip target is a character")
                    .attachments;
                let pos = u32::try_from(attachments.len()).expect("a character holds a handful");
                attachments.push(card);
                self.emit(Msg::ModifyAdd {
                    controller: who,
                    owner: target,
                    cards: vec![card],
                    reason: Reason::PlayCard,
                    pos,
                });
                self.on_attached(catalog, target, card);
            }
        }

        replaced
    }

    /// Takes off the equipment `card` would share a slot with.
    fn free_slot(
        &mut self,
        catalog: &CardCatalog,
        card: CardGuid,
        target: CardGuid,
    ) -> Vec<Action> {
        let tags = |guid: &CardGuid| -> Vec<CardTag> {
            catalog
                .card(self.cards[guid].id)
                .map(|def| def.tags.clone())
                .unwrap_or_default()
        };

        let incoming = tags(&card);
        let slots: Vec<&str> = EQUIP_SLOTS
            .into_iter()
            .filter(|slot| incoming.iter().any(|tag| tag.0 == *slot))
            .collect();
        let attachments = self
            .character(target)
            .map(|state| state.attachments.clone())
            .unwrap_or_default();
        let taken: Vec<CardGuid> = attachments
            .into_iter()
            .filter(|guid| tags(guid).iter().any(|tag| slots.contains(&tag.0.as_str())))
            .collect();

        let mut actions = Vec::new();
        for old in taken {
            actions.extend(self.leave_play(catalog, old, Reason::PlayCard));
        }

        actions
    }

    /// `AddCards`, not a `MoveCard` from the hand: the 7.2 client leaves a moved support hidden.
    fn add_support(&mut self, who: Controller, card: CardGuid) {
        let supports = &mut self.fields[who.index()].supports;
        let pos = u32::try_from(supports.len()).expect("a support zone holds a handful");
        supports.push(card);
        self.cards.get_mut(&card).expect("played card exists").zone = Zone::Assist;

        self.emit(Msg::AddCards {
            controller: who,
            zone: Zone::Assist,
            cards: vec![card],
            reason: Reason::PlayCard,
            pos,
        });
    }

    /// The face tuning `card` gives: Omni when empowered, else the active character's element.
    pub(crate) fn tune_face(&self, who: Controller, card: CardGuid) -> Option<DieFace> {
        let marks = &self.cards[&card].marks;
        if marks.contains_key(&CardMark::Untunable) {
            return None;
        }

        match marks.contains_key(&CardMark::Empowerment) {
            true => Some(DieFace::Omni),
            false => self
                .active(who)
                .and_then(|active| self.character_element(active))
                .map(DieFace::Of),
        }
    }

    fn tune(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        card: CardGuid,
        die: u32,
    ) -> Result<(), OpError> {
        let face = self.check_tune(who, card, die)?;

        self.open_pack(ActionKind::Reboot, Some(who));
        self.discard_tuned_card(who, card);
        self.retune_die(who, die, face);

        let discarded = Event {
            card: Some(card),
            left: Some(Zone::Hand),
            ..Event::at(TriggerPoint::Discard, who)
        };
        self.resolve(catalog, vec![Action::Fire(discarded)]);
        if self.outcome.is_some() {
            return Ok(());
        }

        self.after_fast_action(catalog);

        Ok(())
    }

    /// The face `die` turns into when `card` is tuned into it.
    fn check_tune(&self, who: Controller, card: CardGuid, die: u32) -> Result<DieFace, OpError> {
        self.check_hand_cards(who, &[card])?;
        // Only the index is checked: an Omni or own-element die is taken too.
        if self.fields[who.index()]
            .dice
            .faces()
            .get(die as usize)
            .is_none()
        {
            return Err(OpError::BadDie(die));
        }

        if self.cards[&card].marks.contains_key(&CardMark::Untunable) {
            return Err(OpError::BadCard(card));
        }

        self.tune_face(who, card).ok_or(OpError::BadTarget)
    }

    fn discard_tuned_card(&mut self, who: Controller, card: CardGuid) {
        self.fields[who.index()].round_vars.tunes += 1;
        self.fields[who.index()].round_vars.discards += 1;
        self.fields[who.index()].hand.retain(|guid| *guid != card);
        self.cards.get_mut(&card).expect("hand card exists").zone = Zone::Removed;
        self.emit(Msg::RemoveCards {
            controller: who,
            zone: Zone::Hand,
            cards: vec![card],
            reason: Reason::Reboot,
        });
    }

    fn retune_die(&mut self, who: Controller, die: u32, face: DieFace) {
        let priority = self.dice_priority(who);
        let dice = &mut self.fields[who.index()].dice;
        let before = dice.slot_faces();
        dice.set(die as usize, face);
        dice.sort(&priority);
        let after = dice.slot_faces();
        self.emit(Msg::AddDice {
            controller: who,
            before,
            after,
            reason: Reason::Reboot,
        });
    }

    fn switch(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
        character: CardGuid,
        dice: &[u32],
    ) -> Result<(), OpError> {
        let slot = self.living_slot(who, character)?;
        if self.fields[who.index()].active == Some(slot) {
            return Err(OpError::BadCard(character));
        }

        let (revised, quick) = self.switch_cost(catalog, who, Some(character));
        let payment = self.check_action_payment(who, dice, &revised.cost, 0)?;

        if !quick {
            self.end_turn();
        }

        self.open_pack(ActionKind::SelectOnStage, Some(who));
        self.spend(who, &payment, character);
        let from = self.active(who);
        let field = &mut self.fields[who.index()];
        field.active = Some(slot);
        field.round_vars.switches += 1;
        field.round_vars.switched_in.insert(character);
        self.emit(Msg::SelectOnStage {
            controller: who,
            card: character,
            reason: Reason::SelectOnStage,
        });

        let decreased_by = revised.used.iter().map(|used| used.card).collect();
        let mut actions = consumed(revised.used);
        actions.push(Action::Fire(Event {
            character: Some(character),
            from,
            decreased_by,
            ..Event::at(TriggerPoint::AfterSwitch, who)
        }));

        self.resolve(catalog, actions);
        if quick {
            self.after_fast_action(catalog);
        } else {
            self.after_combat_action(catalog, who);
        }

        Ok(())
    }

    fn pass(&mut self, catalog: &CardCatalog, who: Controller) {
        self.end_turn();
        self.open_pack(ActionKind::Pass, Some(who));
        self.fields[who.index()].passed = true;
        self.first_passer.get_or_insert(who);
        self.emit(Msg::Pass { controller: who });
        let declared = Event::at(TriggerPoint::DeclareEnd, who);
        self.resolve(catalog, vec![Action::Fire(declared)]);
        if self.outcome.is_some() {
            return;
        }

        // The turn goes to the other side even when both passed: End is theirs.
        self.current = who.other();
        if self.fields[who.other().index()].passed {
            self.enter_end(catalog);
            return;
        }

        self.next_turn(catalog);
    }

    /// The turn goes to the other side unless it already passed.
    pub(crate) fn after_combat_action(&mut self, catalog: &CardCatalog, who: Controller) {
        if self.outcome.is_some() {
            return;
        }

        let again = std::mem::take(&mut self.fields[who.index()].round_vars.act_again);
        if !again && !self.fields[who.other().index()].passed {
            self.current = who.other();
        }

        self.next_turn(catalog);
    }

    /// Opens a new `Main` for `current`, a defeat going first.
    fn next_turn(&mut self, catalog: &CardCatalog) {
        // 7.2 never hands the turn over on a bare `UpdateController`.
        if self.die_queue.is_empty() && !self.automatic {
            self.open_pack(ActionKind::NextPhase, None);
            self.change_phase_in_pack(Phase::Main, vec![self.current]);
        }

        self.hand_turn(catalog);
    }

    /// A granted extra action is spent on the fast action that earned it.
    fn after_fast_action(&mut self, catalog: &CardCatalog) {
        self.fields[self.current.index()].round_vars.act_again = false;
        if self.outcome.is_some() {
            return;
        }

        // The client's tutorials wait for this. An interrupt changes back to `Main` by itself.
        if self.phase == Phase::Main && !self.interrupted() {
            self.emit(Msg::PhaseContinue);
        }

        self.hand_turn(catalog);
    }
}

/// One usage from each card whose modifier changed a cost.
fn consumed(used: Vec<Used>) -> Vec<Action> {
    used.into_iter().map(Action::Spend).collect()
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{GcgCardType, GcgSkillAiRow};

    use super::*;
    use crate::dice::CostItem;
    use crate::dice::{CostKind, Dice, Element};
    use crate::phase::Phase;
    use crate::script::{Place, Side, Target};
    use crate::testing::{
        T0, TestCatalog, add_to_hand, create, give_omni, in_main, msgs, with_card,
    };

    const SCRIPTED: u32 = 900_001;

    #[test]
    fn a_technique_of_a_card_on_the_active_character_runs_when_used_not_on_entering_play() {
        let body = r#""usage": {"count": 2}, "on_use": [
            {"type": "Damage", "element": "Piercing", "amount": 1, "target": "OpponentActive"},
            {"type": "ChangeCardVar", "token": 8, "op": "Sub", "value": 1}]"#;
        let technique = &[(CostKind::Unaligned, 1)];
        let catalog = with_card(
            CardCatalog::for_tests(),
            SCRIPTED,
            GcgCardType::Modify,
            body,
        )
        .skill(
            SCRIPTED * 10,
            "Test_900001",
            SkillTag::Vehicle,
            technique,
            0,
        )
        .tags(SCRIPTED, &["GCG_TAG_VEHICLE"])
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let b = duel.active(Controller::B).unwrap();
        let on_active = Place::Status { on: Target::Active };
        let vehicle = create(&mut duel, &catalog, Controller::A, SCRIPTED, on_active);
        let entered = duel.character(b).unwrap().hp;
        let attack = Operation::Attack { skill: SkillId(SCRIPTED * 10), dice: vec![0] };

        duel.apply(&catalog, Controller::A, attack, T0).unwrap();

        assert_eq!(entered, 10);
        assert_eq!(duel.character(b).unwrap().hp, 9);
        assert_eq!(duel.cards[&vehicle].tokens.get(&TokenKey::LIFE), Some(&1));
    }

    #[test]
    fn only_a_characters_own_skill_outside_no_row_counts_toward_the_ai_skill_limit() {
        for (not_in_skill_limit, counted) in [(false, 1), (true, 0)] {
            let catalog = CardCatalog::for_tests()
                .skill_ai(GcgSkillAiRow {
                    skill_id: 11011,
                    not_in_skill_limit,
                    ..GcgSkillAiRow::default()
                })
                .build();
            let mut duel = in_main(&catalog, [0, 0]);
            give_omni(&mut duel, Controller::A, 8);
            let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };

            duel.apply(&catalog, Controller::A, normal, T0).unwrap();

            let skills = duel.fields[Controller::A.index()].round_vars.skills;
            assert_eq!(skills, counted, "not_in_skill_limit {not_in_skill_limit}");
        }
    }

    #[test]
    fn a_technique_does_not_count_toward_the_ai_skill_limit() {
        let technique = &[(CostKind::Unaligned, 1)];
        let catalog = with_card(
            CardCatalog::for_tests(),
            SCRIPTED,
            GcgCardType::Modify,
            r#""usage": {"count": 2}"#,
        )
        .skill(
            SCRIPTED * 10,
            "Test_900001",
            SkillTag::Vehicle,
            technique,
            0,
        )
        .tags(SCRIPTED, &["GCG_TAG_VEHICLE"])
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let on_active = Place::Status { on: Target::Active };
        create(&mut duel, &catalog, Controller::A, SCRIPTED, on_active);
        let attack = Operation::Attack { skill: SkillId(SCRIPTED * 10), dice: vec![0] };

        duel.apply(&catalog, Controller::A, attack, T0).unwrap();

        assert_eq!(duel.fields[Controller::A.index()].round_vars.skills, 0);
    }

    #[test]
    fn a_technique_raises_after_technique_about_its_holder_with_its_card_as_the_cur_card() {
        const WATCHING: u32 = 900_002;
        let technique = &[(CostKind::Unaligned, 1)];
        let catalog = with_card(
            CardCatalog::for_tests(),
            SCRIPTED,
            GcgCardType::Modify,
            r#""usage": {"count": 2}"#,
        )
        .skill(
            SCRIPTED * 10,
            "Test_900001",
            SkillTag::Vehicle,
            technique,
            0,
        )
        .tags(SCRIPTED, &["GCG_TAG_VEHICLE"]);
        let catalog = with_card(
            catalog,
            WATCHING,
            GcgCardType::State,
            r#""triggers": [{"point": "AfterTechnique",
                "when": {"type": "CurCardIs", "card": 900001},
                "then": [{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]}]"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let on_active = Place::Status { on: Target::Active };
        create(&mut duel, &catalog, Controller::A, SCRIPTED, on_active);
        let watching = create(&mut duel, &catalog, Controller::A, WATCHING, on_active);
        let attack = Operation::Attack { skill: SkillId(SCRIPTED * 10), dice: vec![0] };

        duel.apply(&catalog, Controller::A, attack, T0).unwrap();

        let count = duel.cards[&watching].tokens.get(&TokenKey(100)).copied();
        assert_eq!(count, Some(1));
    }

    #[test]
    fn a_skill_whose_play_when_fails_is_refused_as_an_attack() {
        let catalog = CardCatalog::for_tests()
            .script(
                "Effect_Damage_Ice_3",
                r#"{"name": "Effect_Damage_Ice_3",
                    "play_when": {"type": "CheckParity", "of": "Round", "parity": "Even"}}"#,
            )
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let elemental = Operation::Attack { skill: SkillId(11012), dice: vec![0, 1, 2] };

        let refused = duel.apply(&catalog, Controller::A, elemental, T0);

        assert_eq!(refused, Err(OpError::SkillUnavailable(SkillId(11012))));
    }

    #[test]
    fn an_invalidated_card_is_paid_and_counted_as_played_but_does_nothing() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 2);
        let b = duel.active(Controller::B).unwrap();
        let card = add_to_hand(&mut duel, Controller::A, TestCatalog::EVENT.0);
        duel.cards.get_mut(&card).unwrap().invalidated = true;
        let play = Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };

        duel.apply(&catalog, Controller::A, play, T0).unwrap();

        assert_eq!(duel.character(b).unwrap().hp, 10);
        assert_eq!(duel.field(Controller::A).dice.len(), 1);
        assert!(!duel.field(Controller::A).hand.contains(&card));
        assert_eq!(duel.field(Controller::A).round_vars.plays, 1);
        let played = std::collections::BTreeMap::from([(TestCatalog::EVENT, 1)]);
        assert_eq!(duel.field(Controller::A).round_vars.played, played);
    }

    #[test]
    fn an_op_error_changes_nothing_and_emits_no_pack() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 2);
        let before = duel.clone();
        let foreign = duel.field(Controller::B).hand[0];
        let event = duel.field(Controller::A).hand[0];

        let refused = [
            (Controller::B, Operation::Pass, OpError::NotYourTurn),
            (
                Controller::A,
                Operation::Reroll { dice: Vec::new() },
                OpError::WrongPhase(Phase::Main),
            ),
            (
                Controller::A,
                Operation::Attack { skill: SkillId(11011), dice: vec![0, 1] },
                OpError::CannotPay,
            ),
            (
                Controller::A,
                Operation::Attack { skill: SkillId(12011), dice: vec![0, 1] },
                OpError::SkillUnavailable(SkillId(12011)),
            ),
            (
                Controller::A,
                Operation::PlayCard {
                    card: foreign,
                    dice: vec![0],
                    targets: Vec::new(),
                    replace: None,
                },
                OpError::BadCard(foreign),
            ),
            (
                Controller::A,
                Operation::PlayCard {
                    card: event,
                    dice: vec![5],
                    targets: Vec::new(),
                    replace: None,
                },
                OpError::BadDie(5),
            ),
            (
                Controller::A,
                Operation::PlayCard {
                    card: event,
                    dice: vec![0],
                    targets: vec![event],
                    replace: None,
                },
                OpError::BadTarget,
            ),
            (
                Controller::A,
                Operation::Tune { card: event, die: 5 },
                OpError::BadDie(5),
            ),
        ];

        for (who, op, error) in refused {
            assert_eq!(
                duel.apply(&catalog, who, op.clone(), T0),
                Err(error),
                "{op:?}"
            );
            assert_eq!(
                duel.view(Controller::A),
                before.view(Controller::A),
                "{op:?}"
            );
            assert_eq!(
                duel.view(Controller::B),
                before.view(Controller::B),
                "{op:?}"
            );
            assert!(duel.log.is_empty());
        }

        duel.apply(&catalog, Controller::A, Operation::Surrender, T0)
            .unwrap();
        let after = duel.apply(&catalog, Controller::B, Operation::Pass, T0);
        assert_eq!(after, Err(OpError::Finished));
    }

    #[test]
    fn a_fast_action_keeps_the_turn_and_a_combat_action_passes_it() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let event = duel.field(Controller::A).hand[0];

        let play = Operation::PlayCard {
            card: event,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };

        duel.apply(&catalog, Controller::A, play, T0).unwrap();
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
        let attack = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        duel.apply(&catalog, Controller::A, attack, T0).unwrap();

        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::B });
        assert_eq!(duel.field(Controller::A).dice.len(), 4);
    }

    #[test]
    fn only_a_fast_action_that_keeps_the_turn_continues_the_phase() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        duel.fields[0].dice.set(7, DieFace::Of(Element::Geo));
        let hand = duel.field(Controller::A).hand.clone();
        let play = Operation::PlayCard {
            card: hand[0],
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };
        let tune = Operation::Tune { card: hand[1], die: 6 };
        let attack = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };

        let continued = [play, tune, attack].map(|op| {
            let packs = duel.apply(&catalog, Controller::A, op, T0).unwrap();
            let all = msgs(&packs);
            all.iter()
                .filter(|msg| ***msg == Msg::PhaseContinue)
                .count()
        });

        assert_eq!(continued, [1, 1, 0]);
    }

    #[test]
    fn after_the_opponent_passed_a_combat_action_keeps_the_turn() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::B, 8);
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        let attack = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        duel.apply(&catalog, Controller::B, attack, T0).unwrap();

        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::B });
    }

    #[test]
    fn an_attack_pays_its_dice_deals_damage_and_gains_energy() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let attacker = duel.active(Controller::A).unwrap();
        let target = duel.active(Controller::B).unwrap();

        let attack = Operation::Attack { skill: SkillId(11011), dice: vec![5, 6, 7] };
        let packs = duel.apply(&catalog, Controller::A, attack, T0).unwrap();

        assert_eq!(packs[1].action, ActionKind::Attack);
        let all = msgs(&packs[1..]);
        assert_eq!(
            all[0],
            &Msg::CostDice {
                controller: Controller::A,
                selected: vec![5, 6, 7],
                reason: Reason::Cost
            }
        );
        assert_eq!(
            all[1],
            &Msg::UseSkill { card: attacker, skill: SkillId(11011) }
        );
        assert_eq!(
            all[2],
            &Msg::TokenChange {
                card: target,
                token: TokenKey::HP,
                before: 10,
                after: 8,
                reason: Reason::EffectDamage
            }
        );
        assert!(matches!(
            all[3],
            Msg::SkillResult { target: t, damage: 2, hp_before: 10, hp_after: 8, .. } if *t == target
        ));
        assert_eq!(
            all[4],
            &Msg::TokenChange {
                card: attacker,
                token: TokenKey::ENERGY,
                before: 0,
                after: 1,
                reason: Reason::Attack
            }
        );
        assert_eq!(
            all[5],
            &Msg::UseSkillEnd { card: attacker, skill: SkillId(11011) }
        );
        assert_eq!(duel.character(attacker).unwrap().energy, 1);
        assert_eq!(duel.character(target).unwrap().hp, 8);
    }

    #[test]
    fn a_skill_that_draws_keeps_its_draws_and_its_end_in_its_attack_pack() {
        let script = r#"{"name": "Test_Drawing_Skill", "on_use": [
            {"type": "Damage", "element": "Physical", "amount": 1, "target": "OpponentActive"},
            {"type": "Draw", "count": 2}]}"#;
        let cryo = &[(CostKind::Element(Element::Cryo), 3)];
        let catalog = CardCatalog::for_tests()
            .skill(11012, "Test_Drawing_Skill", SkillTag::Elemental, cryo, 1)
            .script("Test_Drawing_Skill", script)
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let attacker = duel.active(Controller::A).unwrap();
        let drawn = duel.deck_top(Controller::A, 2);

        let attack = Operation::Attack { skill: SkillId(11012), dice: vec![0, 1, 2] };
        let packs = duel.apply(&catalog, Controller::A, attack, T0).unwrap();

        assert!(packs.iter().all(|pack| pack.action != ActionKind::Draw));
        let attack = packs
            .iter()
            .find(|pack| pack.action == ActionKind::Attack)
            .unwrap();
        assert_eq!(attack.controller, Some(Controller::A));
        let names: Vec<String> = attack
            .msgs
            .iter()
            .map(|msg| {
                format!("{msg:?}")
                    .split([' ', '{'])
                    .next()
                    .unwrap()
                    .to_owned()
            })
            .collect();

        let golden = [
            "CostDice",
            "UseSkill",
            "TokenChange",
            "SkillResult",
            "NewCard",
            "NewCard",
            "MoveCard",
            "TokenChange",
            "UseSkillEnd",
        ];
        assert_eq!(names, golden);
        assert_eq!(
            attack.msgs[6],
            Msg::MoveCard {
                controller: Controller::A,
                from: Zone::Deck,
                to: Zone::Hand,
                cards: drawn,
                failed: Vec::new(),
                reason: Reason::Effect,
            }
        );
        assert_eq!(
            attack.msgs[8],
            Msg::UseSkillEnd { card: attacker, skill: SkillId(11012) }
        );
    }

    #[test]
    fn a_character_holding_a_forbidden_attack_card_cannot_attack() {
        let catalog = with_card(CardCatalog::for_tests(), 900_001, GcgCardType::State, "")
            .tags(900_001, &["GCG_TAG_FORBIDDEN_ATTACK"])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let on_active = Place::Status { on: Target::Active };
        create(&mut duel, &catalog, Controller::A, 900_001, on_active);

        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        let refused = duel.apply(&catalog, Controller::A, normal, T0);
        let switch = Operation::SelectOnStage {
            character: duel.field(Controller::A).characters[1],
            dice: vec![0],
        };

        duel.apply(&catalog, Controller::A, switch, T0).unwrap();

        assert_eq!(
            refused.unwrap_err(),
            OpError::SkillUnavailable(SkillId(11011))
        );
        assert_eq!(duel.current(), Controller::B);
    }

    #[test]
    fn a_holder_of_an_immune_control_card_attacks_through_a_forbidden_attack_card() {
        let catalog = with_card(CardCatalog::for_tests(), 900_001, GcgCardType::State, "")
            .tags(900_001, &["GCG_TAG_FORBIDDEN_ATTACK"])
            .card(900_002, GcgCardType::State, &[], &[])
            .tags(900_002, &["GCG_TAG_IMMUNE_CONTROL"])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let on_active = Place::Status { on: Target::Active };
        create(&mut duel, &catalog, Controller::A, 900_001, on_active);
        assert!(!duel.can_attack(&catalog, a));

        create(&mut duel, &catalog, Controller::A, 900_002, on_active);

        assert!(duel.can_attack(&catalog, a));
    }

    #[test]
    fn picking_a_discover_offer_raises_select_for_the_picker() {
        let (event, doll, counting) = (900_020, 900_021, 900_030);
        let body = r#""on_use": [{"type": "Discover", "cards": [900021],
            "place": {"type": "Summon", "side": "Own"}}]"#;
        let counts = r#""triggers": [{"point": "Select", "when": {"type": "CurCardIs",
            "card": 900021}, "then": [{"type": "ChangeCardVar", "token": 16, "op": "Add",
            "value": 1}]}]"#;
        let catalog = CardCatalog::for_tests().card(doll, GcgCardType::Summon, &[], &[]);
        let catalog = with_card(catalog, event, GcgCardType::Event, body);
        let catalog = with_card(catalog, counting, GcgCardType::OnStage, counts).build();
        let mut duel = in_main(&catalog, [0, 0]);
        let counter = create(
            &mut duel,
            &catalog,
            Controller::A,
            counting,
            Place::CombatStatus { side: Side::Own },
        );
        let card = add_to_hand(&mut duel, Controller::A, event);
        give_omni(&mut duel, Controller::A, 1);
        let play = Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };

        duel.apply(&catalog, Controller::A, play, T0).unwrap();
        let Awaiting::Discover { offered, .. } = duel.awaiting().clone() else {
            panic!("no discover wait: {:?}", duel.awaiting());
        };

        let pick = Operation::Discover { card: offered[0] };
        duel.apply(&catalog, Controller::A, pick, T0).unwrap();

        assert_eq!(
            duel.cards[&counter].tokens.get(&TokenKey::COUNTER),
            Some(&1)
        );
    }

    #[test]
    fn a_discover_waits_for_its_owner_then_creates_the_chosen_card_and_resumes() {
        let (event, dolls) = (900_020, [900_021, 900_022, 900_023]);
        let body = r#""on_use": [{"type": "Discover", "cards": [900021, 900022, 900023],
            "offer": 2, "place": {"type": "Summon", "side": "Own"}}]"#;
        let catalog = dolls
            .into_iter()
            .fold(CardCatalog::for_tests(), |catalog, doll| {
                catalog.card(doll, GcgCardType::Summon, &[], &[])
            });

        let catalog = with_card(catalog, event, GcgCardType::Event, body).build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 4);
        let card = duel.add_card(CardId(event), Controller::A, Zone::Hand);
        duel.fields[0].hand.push(card);
        let play = Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };

        let packs = duel.apply(&catalog, Controller::A, play, T0).unwrap();
        let Awaiting::Discover { who, offered } = duel.awaiting().clone() else {
            panic!("no discover wait: {:?}", duel.awaiting());
        };

        let offer = Msg::PhaseChange {
            before: Phase::Main,
            after: Phase::Discover,
            allowed: vec![Controller::A],
            offered: offered.clone(),
            can_refresh: false,
        };

        let shown: Vec<CardGuid> = msgs(&packs)
            .iter()
            .filter_map(|msg| match msg {
                Msg::NewCard { card } => Some(card.guid),
                _ => None,
            })
            .collect();
        assert!(msgs(&packs).contains(&&offer));
        assert!(offered.iter().all(|guid| shown.contains(guid)));
        let not_offered = Operation::Discover { card };
        let refused = duel.apply(&catalog, Controller::A, not_offered, T0);
        let chosen = offered[1];
        let pick = Operation::Discover { card: chosen };
        duel.apply(&catalog, Controller::A, pick, T0).unwrap();

        assert_eq!(who, Controller::A);
        assert_eq!(offered.len(), 2);
        assert_eq!(refused.unwrap_err(), OpError::BadCard(card));
        let summons = &duel.field(Controller::A).summons;
        assert_eq!(summons.len(), 1);
        assert_eq!(duel.cards[&summons[0]].id, duel.cards[&chosen].id);
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
        assert_eq!(duel.phase(), Phase::Main);
    }

    /// A Discover of two of three summons, played by A and waiting for the pick, with the packs.
    fn discovering(refreshes: u32) -> (CardCatalog, Duel, Vec<CardGuid>, Vec<Pack>) {
        let (event, dolls) = (900_020, [900_021, 900_022, 900_023]);
        let body = r#""on_use": [{"type": "Discover", "cards": [900021, 900022, 900023],
            "offer": 2, "place": {"type": "Summon", "side": "Own"}}]"#;
        let catalog = dolls
            .into_iter()
            .fold(CardCatalog::for_tests(), |catalog, doll| {
                catalog.card(doll, GcgCardType::Summon, &[], &[])
            });

        let catalog = with_card(catalog, event, GcgCardType::Event, body).build();
        let mut duel = in_main(&catalog, [0, 0]);
        duel.fields[0].discover_refreshes = refreshes;
        give_omni(&mut duel, Controller::A, 1);
        let card = add_to_hand(&mut duel, Controller::A, event);
        let play = Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };

        let packs = duel.apply(&catalog, Controller::A, play, T0).unwrap();
        let Awaiting::Discover { offered, .. } = duel.awaiting().clone() else {
            panic!("no discover wait: {:?}", duel.awaiting());
        };

        (catalog, duel, offered, packs)
    }

    #[test]
    fn a_pick_opens_its_pack_with_the_discover_end_naming_the_picked_card() {
        let (catalog, mut duel, offered, _) = discovering(0);

        let pick = Operation::Discover { card: offered[1] };
        let packs = duel.apply(&catalog, Controller::A, pick, T0).unwrap();

        let end = Msg::DiscoverEnd { controller: Controller::A, card: offered[1] };
        assert_eq!(packs[0].msgs.first(), Some(&end));
        assert_eq!(msgs(&packs).iter().filter(|msg| ***msg == end).count(), 1);
    }

    #[test]
    fn a_pick_frees_the_pickers_seat_before_the_phase_leaves_discover() {
        let (catalog, mut duel, offered, _) = discovering(0);

        let pick = Operation::Discover { card: offered[1] };
        let packs = duel.apply(&catalog, Controller::A, pick, T0).unwrap();

        let sent = msgs(&packs);
        let freed = sent
            .iter()
            .position(|msg| matches!(msg, Msg::UpdateController { allowed } if allowed.is_empty()));
        let left = sent
            .iter()
            .position(|msg| matches!(msg, Msg::PhaseChange { before: Phase::Discover, .. }));
        assert!(freed.is_some(), "no seat freed: {sent:?}");
        assert!(
            freed < left,
            "seat freed after the phase left Discover: {sent:?}"
        );
    }

    #[test]
    fn a_pick_places_the_offered_card_itself_and_drops_the_unpicked_ones() {
        let (catalog, mut duel, offered, _) = discovering(0);

        let pick = Operation::Discover { card: offered[1] };
        let packs = duel.apply(&catalog, Controller::A, pick, T0).unwrap();

        let placed = Msg::AddCards {
            controller: Controller::A,
            zone: Zone::Summon,
            cards: vec![offered[1]],
            reason: Reason::Effect,
            pos: 0,
        };

        assert_eq!(duel.field(Controller::A).summons, vec![offered[1]]);
        assert_eq!(duel.card(offered[1]).unwrap().zone, Zone::Summon);
        assert!(msgs(&packs).contains(&&placed));
        assert!(duel.card(offered[0]).is_none());
    }

    #[test]
    fn a_pick_adds_the_offered_card_without_a_second_new_card() {
        let (catalog, mut duel, offered, _) = discovering(0);

        let pick = Operation::Discover { card: offered[1] };
        let packs = duel.apply(&catalog, Controller::A, pick, T0).unwrap();

        let sent = msgs(&packs);
        let announced =
            |msg: &&Msg| matches!(msg, Msg::NewCard { card } if card.guid == offered[1]);
        let added =
            |msg: &&Msg| matches!(msg, Msg::AddCards { cards, .. } if cards == &[offered[1]]);
        assert!(!sent.iter().any(announced));
        assert!(sent.iter().any(added));
    }

    #[test]
    fn a_picked_card_shows_its_starting_tokens_as_token_changes() {
        let (event, doll) = (900_020, 900_021);
        let body = r#""on_use": [{"type": "Discover", "cards": [900021], "offer": 1,
            "place": {"type": "Summon", "side": "Own"}}]"#;
        let catalog = with_card(
            CardCatalog::for_tests(),
            doll,
            GcgCardType::Summon,
            r#""usage": {"count": 2}"#,
        );
        let catalog = with_card(catalog, event, GcgCardType::Event, body).build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 1);
        let card = add_to_hand(&mut duel, Controller::A, event);
        let play = Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };

        duel.apply(&catalog, Controller::A, play, T0).unwrap();
        let Awaiting::Discover { offered, .. } = duel.awaiting().clone() else {
            panic!("no discover wait: {:?}", duel.awaiting());
        };

        let pick = Operation::Discover { card: offered[0] };
        let packs = duel.apply(&catalog, Controller::A, pick, T0).unwrap();

        let usage = Msg::TokenChange {
            card: offered[0],
            token: TokenKey::LIFE,
            before: 0,
            after: 2,
            reason: Reason::Effect,
        };

        assert!(msgs(&packs).contains(&&usage));
    }

    #[test]
    fn a_pick_into_the_hand_moves_the_offered_card_there() {
        let (event, doll) = (900_020, 900_021);
        let body = r#""on_use": [{"type": "Discover", "cards": [900021], "offer": 1,
            "place": {"type": "Hand"}}]"#;
        let catalog = CardCatalog::for_tests().card(doll, GcgCardType::Event, &[], &[]);
        let catalog = with_card(catalog, event, GcgCardType::Event, body).build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 1);
        let card = add_to_hand(&mut duel, Controller::A, event);
        let play = Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };

        duel.apply(&catalog, Controller::A, play, T0).unwrap();
        let Awaiting::Discover { offered, .. } = duel.awaiting().clone() else {
            panic!("no discover wait: {:?}", duel.awaiting());
        };

        let pick = Operation::Discover { card: offered[0] };
        let packs = duel.apply(&catalog, Controller::A, pick, T0).unwrap();

        let announced =
            |msg: &&Msg| matches!(msg, Msg::NewCard { card } if card.guid == offered[0]);
        assert!(duel.field(Controller::A).hand.contains(&offered[0]));
        assert_eq!(duel.card(offered[0]).unwrap().zone, Zone::Hand);
        assert!(!msgs(&packs).iter().any(announced));
    }

    #[test]
    fn a_pick_whose_summon_is_already_out_burns_the_picked_card() {
        let (catalog, mut duel, offered, _) = discovering(0);
        let id = duel.card(offered[1]).unwrap().id;
        let out = duel.add_card(id, Controller::A, Zone::Summon);
        duel.fields[0].summons.push(out);

        let pick = Operation::Discover { card: offered[1] };
        let packs = duel.apply(&catalog, Controller::A, pick, T0).unwrap();

        let burned = Msg::MoveCard {
            controller: Controller::A,
            from: Zone::Hand,
            to: Zone::Removed,
            cards: vec![offered[1]],
            failed: vec![offered[1]],
            reason: Reason::Effect,
        };

        assert_eq!(duel.field(Controller::A).summons, vec![out]);
        assert!(msgs(&packs).contains(&&burned));
    }

    #[test]
    fn a_pick_into_a_full_hand_burns_the_picked_card() {
        let (event, doll) = (900_020, 900_021);
        let body = r#""on_use": [{"type": "Discover", "cards": [900021], "offer": 1,
            "place": {"type": "Hand"}}]"#;
        let catalog = CardCatalog::for_tests().card(doll, GcgCardType::Event, &[], &[]);
        let catalog = with_card(catalog, event, GcgCardType::Event, body).build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 1);
        let card = add_to_hand(&mut duel, Controller::A, event);
        let play = Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };

        duel.apply(&catalog, Controller::A, play, T0).unwrap();
        let Awaiting::Discover { offered, .. } = duel.awaiting().clone() else {
            panic!("no discover wait: {:?}", duel.awaiting());
        };

        let limit = usize::try_from(duel.rule.hand_limit).unwrap();
        while duel.field(Controller::A).hand.len() < limit {
            add_to_hand(&mut duel, Controller::A, doll);
        }

        let pick = Operation::Discover { card: offered[0] };
        let packs = duel.apply(&catalog, Controller::A, pick, T0).unwrap();

        let burned = Msg::MoveCard {
            controller: Controller::A,
            from: Zone::Hand,
            to: Zone::Removed,
            cards: vec![offered[0]],
            failed: vec![offered[0]],
            reason: Reason::Effect,
        };

        assert!(!duel.field(Controller::A).hand.contains(&offered[0]));
        assert!(msgs(&packs).contains(&&burned));
    }

    #[test]
    fn a_discover_refresh_spends_one_and_waits_on_a_new_offer_of_the_same_size() {
        let (catalog, mut duel, first, _) = discovering(1);

        let packs = duel
            .apply(&catalog, Controller::A, Operation::DiscoverRefresh, T0)
            .unwrap();
        let Awaiting::Discover { who, offered } = duel.awaiting().clone() else {
            panic!("no discover wait: {:?}", duel.awaiting());
        };

        let stale = duel.apply(
            &catalog,
            Controller::A,
            Operation::Discover { card: first[0] },
            T0,
        );
        let pick = Operation::Discover { card: offered[0] };
        duel.apply(&catalog, Controller::A, pick, T0).unwrap();

        assert_eq!(who, Controller::A);
        assert_eq!(offered.len(), 2);
        assert!(offered.iter().all(|guid| !first.contains(guid)));
        let refreshed = Msg::DiscoverRefresh {
            controller: Controller::A,
            offered: offered.clone(),
            count: 0,
        };

        let count = Msg::DiscoverRefreshCount { controller: Controller::A, count: 0 };
        let all = msgs(&packs);
        let at = |wanted: &Msg| all.iter().position(|msg| *msg == wanted);
        assert!(
            at(&refreshed).is_some() && at(&refreshed) < at(&count),
            "{all:?}"
        );
        assert_eq!(duel.field(Controller::A).discover_refreshes, 0);
        assert_eq!(stale.unwrap_err(), OpError::BadCard(first[0]));
        assert!(first.iter().all(|guid| duel.card(*guid).is_none()));
        let summons = &duel.field(Controller::A).summons;
        assert_eq!(duel.cards[&summons[0]].id, duel.cards[&offered[0]].id);
    }

    #[test]
    fn a_discover_refresh_with_none_left_or_outside_a_discover_is_refused() {
        let (catalog, mut duel, _, _) = discovering(0);

        let none_left = duel.apply(&catalog, Controller::A, Operation::DiscoverRefresh, T0);
        let mut main = in_main(&catalog, [0, 0]);
        main.fields[0].discover_refreshes = 1;
        let in_main = main.apply(&catalog, Controller::A, Operation::DiscoverRefresh, T0);

        assert_eq!(none_left.unwrap_err(), OpError::NoRefresh);
        assert_eq!(in_main.unwrap_err(), OpError::WrongPhase(Phase::Main));
    }

    #[test]
    fn a_discover_offer_can_be_refreshed_only_while_its_picker_has_a_refresh() {
        let refreshable = |refreshes| {
            let (_, _, _, packs) = discovering(refreshes);
            msgs(&packs).into_iter().find_map(|msg| match msg {
                Msg::PhaseChange { after: Phase::Discover, can_refresh, .. } => Some(*can_refresh),
                _ => None,
            })
        };

        assert_eq!(refreshable(1), Some(true));
        assert_eq!(refreshable(0), Some(false));
    }

    #[test]
    fn a_character_order_change_is_refused_outside_the_preparation() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let mut characters = duel.field(Controller::A).characters.clone();
        characters.reverse();

        let refused = duel.apply(
            &catalog,
            Controller::A,
            Operation::ChangeCharacterIndex { characters },
            T0,
        );

        assert_eq!(refused.unwrap_err(), OpError::WrongPhase(Phase::Main));
    }

    #[test]
    fn a_burst_needs_full_energy_and_empties_it() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let attacker = duel.active(Controller::A).unwrap();
        let burst = Operation::Attack { skill: SkillId(11013), dice: vec![0, 1, 2] };

        let early = duel.apply(&catalog, Controller::A, burst.clone(), T0);
        duel.character_mut(attacker).unwrap().energy = 2;
        duel.apply(&catalog, Controller::A, burst, T0).unwrap();

        assert_eq!(early, Err(OpError::CannotPay));
        assert_eq!(duel.character(attacker).unwrap().energy, 0);
        assert_eq!(duel.stats[0].bursts_used, 1);
        let target = duel.active(Controller::B).unwrap();
        assert_eq!(duel.character(target).unwrap().hp, 5);
    }

    #[test]
    fn switching_costs_one_die_and_passes_the_turn() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 3);
        let next = duel.field(Controller::A).characters[2];

        let switch = Operation::SelectOnStage { character: next, dice: vec![1] };
        let packs = duel.apply(&catalog, Controller::A, switch, T0).unwrap();

        assert_eq!(duel.active(Controller::A), Some(next));
        assert_eq!(duel.field(Controller::A).dice.len(), 2);
        assert!(msgs(&packs).contains(&&Msg::SelectOnStage {
            controller: Controller::A,
            card: next,
            reason: Reason::SelectOnStage
        }));
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::B });
        let current = duel.field(Controller::B).characters[0];
        let same = Operation::SelectOnStage { character: current, dice: vec![0] };
        assert_eq!(
            duel.apply(&catalog, Controller::B, same, T0),
            Err(OpError::BadCard(current))
        );
    }

    /// Who each change from `Main` to `Main` in `packs` allows, in order.
    fn main_to_main(packs: &[Pack]) -> Vec<Vec<Controller>> {
        msgs(packs)
            .into_iter()
            .filter_map(|msg| match msg {
                Msg::PhaseChange {
                    before: Phase::Main, after: Phase::Main, allowed, ..
                } => Some(allowed.clone()),
                _ => None,
            })
            .collect()
    }

    /// A switches from its first character to its second, a combat action.
    fn switch_in_main(catalog: &CardCatalog, duel: &mut Duel) -> Vec<Pack> {
        give_omni(duel, Controller::A, 3);
        let switch = Operation::SelectOnStage {
            character: duel.field(Controller::A).characters[1],
            dice: vec![0],
        };

        duel.apply(catalog, Controller::A, switch, T0).unwrap()
    }

    #[test]
    fn a_combat_action_hands_the_turn_over_through_a_change_from_main_to_main() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);

        let packs = switch_in_main(&catalog, &mut duel);

        assert_eq!(main_to_main(&packs), [vec![Controller::B]]);
        let change = packs
            .iter()
            .position(|pack| pack.action == ActionKind::NextPhase);
        let switch = packs
            .iter()
            .position(|pack| pack.action == ActionKind::SelectOnStage);
        assert!(switch.is_some() && switch < change, "{packs:?}");
    }

    #[test]
    fn a_combat_action_ends_the_acting_sides_turn_before_its_action_pack() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);

        let packs = switch_in_main(&catalog, &mut duel);

        let ended = Msg::UpdateController { allowed: Vec::new() };
        assert_eq!(packs[0].action, ActionKind::SendMessage);
        assert_eq!(packs[0].msgs, [ended]);
        assert_eq!(packs[1].action, ActionKind::SelectOnStage);
    }

    #[test]
    fn passing_hands_the_turn_over_through_a_change_from_main_to_main() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);

        let packs = duel
            .apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        assert_eq!(main_to_main(&packs), [vec![Controller::B]]);
    }

    #[test]
    fn tuning_turns_a_die_into_the_active_element_and_discards_the_card() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let faces = vec![
            DieFace::Omni,
            DieFace::Of(Element::Cryo),
            DieFace::Of(Element::Geo),
        ];
        duel.fields[0].dice = Dice::new(faces);
        let card = duel.field(Controller::A).hand[0];

        let tune = Operation::Tune { card, die: 2 };
        let packs = duel.apply(&catalog, Controller::A, tune, T0).unwrap();

        assert_eq!(
            duel.field(Controller::A).dice.faces(),
            [
                DieFace::Omni,
                DieFace::Of(Element::Cryo),
                DieFace::Of(Element::Cryo)
            ]
        );
        assert!(!duel.field(Controller::A).hand.contains(&card));
        assert_eq!(duel.card(card).unwrap().zone, Zone::Removed);
        assert_eq!(packs[0].action, ActionKind::Reboot);
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
        let omni = Operation::Tune { card: duel.field(Controller::A).hand[0], die: 0 };
        duel.apply(&catalog, Controller::A, omni, T0).unwrap();
        assert_eq!(
            duel.field(Controller::A).dice.faces(),
            [DieFace::Of(Element::Cryo); 3]
        );
    }

    #[test]
    fn cost_marks_change_the_play_cost_and_empowerment_unaligns_it() {
        const PYRO_CARD: u32 = 330_900;
        let pyro = CostKind::Element(Element::Pyro);
        let catalog = CardCatalog::for_tests()
            .card(
                PYRO_CARD,
                GcgCardType::Event,
                &[(pyro, 2)],
                &[TestCatalog::EVENT_SKILL],
            )
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let card = add_to_hand(&mut duel, Controller::A, PYRO_CARD);
        let filler = duel.field(Controller::A).hand[0];
        let marks = &mut duel.cards.get_mut(&card).unwrap().marks;
        marks.extend([(CardMark::CostIncrease, 2), (CardMark::CostReduction, 1)]);
        marks.insert(CardMark::Empowerment, 1);
        duel.cards
            .get_mut(&filler)
            .unwrap()
            .marks
            .insert(CardMark::CostReduction, 1);

        let cost = |duel: &Duel, card: CardGuid| {
            let row = catalog
                .card(duel.cards[&card].id)
                .unwrap()
                .cost
                .clone()
                .unwrap();
            duel.card_cost(&catalog, Controller::A, card, None, &row)
                .cost
        };

        let unaligned = |count| Cost(vec![CostItem { kind: CostKind::Unaligned, count }]);

        assert_eq!(cost(&duel, card), unaligned(3));
        assert_eq!(cost(&duel, filler), Cost(Vec::new()));
    }

    #[test]
    fn an_untunable_card_is_refused_and_an_empowered_one_tunes_to_omni() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        duel.fields[0].dice = Dice::new(vec![DieFace::Of(Element::Geo); 2]);
        let hand = duel.field(Controller::A).hand.clone();
        let mark = |duel: &mut Duel, card: CardGuid, mark| {
            duel.cards.get_mut(&card).unwrap().marks.insert(mark, 1);
        };

        mark(&mut duel, hand[0], CardMark::Untunable);
        mark(&mut duel, hand[1], CardMark::Empowerment);

        let untunable = Operation::Tune { card: hand[0], die: 0 };
        let refused = duel.apply(&catalog, Controller::A, untunable, T0);
        let empowered = Operation::Tune { card: hand[1], die: 1 };
        duel.apply(&catalog, Controller::A, empowered, T0).unwrap();

        assert_eq!(refused.unwrap_err(), OpError::BadCard(hand[0]));
        assert_eq!(
            duel.field(Controller::A).dice.faces(),
            [DieFace::Omni, DieFace::Of(Element::Geo)]
        );
    }

    #[test]
    fn a_legend_card_can_be_played_once_per_duel() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let first = add_to_hand(&mut duel, Controller::A, TestCatalog::LEGEND.0);
        let second = add_to_hand(&mut duel, Controller::A, TestCatalog::LEGEND.0);
        let play = |card| Operation::PlayCard {
            card,
            dice: Vec::new(),
            targets: Vec::new(),
            replace: None,
        };

        duel.apply(&catalog, Controller::A, play(first), T0)
            .unwrap();
        let again = duel.apply(&catalog, Controller::A, play(second), T0);

        assert_eq!(again, Err(OpError::CannotPay));
        assert!(duel.field(Controller::A).used_legend);
    }

    #[test]
    fn a_full_support_zone_needs_a_replaced_support() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let play = |card, replace| Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace,
        };

        for _ in 0..4 {
            let card = add_to_hand(&mut duel, Controller::A, TestCatalog::SUPPORT.0);
            duel.apply(&catalog, Controller::A, play(card, None), T0)
                .unwrap();
        }

        let fifth = add_to_hand(&mut duel, Controller::A, TestCatalog::SUPPORT.0);
        let oldest = duel.field(Controller::A).supports[0];

        let refused = duel.apply(&catalog, Controller::A, play(fifth, None), T0);
        duel.apply(&catalog, Controller::A, play(fifth, Some(oldest)), T0)
            .unwrap();

        assert_eq!(refused, Err(OpError::BadTarget));
        let supports = &duel.field(Controller::A).supports;
        assert_eq!(supports.len(), 4);
        assert!(!supports.contains(&oldest));
        assert_eq!(supports[3], fifth);
        assert_eq!(duel.card(oldest).unwrap().zone, Zone::Removed);
    }

    #[test]
    fn a_played_support_leaves_the_hand_and_is_added_at_its_support_slot() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 2);
        let play = |card| Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };

        let first = add_to_hand(&mut duel, Controller::A, TestCatalog::SUPPORT.0);
        duel.apply(&catalog, Controller::A, play(first), T0)
            .unwrap();
        let second = add_to_hand(&mut duel, Controller::A, TestCatalog::SUPPORT.0);

        let packs = duel
            .apply(&catalog, Controller::A, play(second), T0)
            .unwrap();

        let placement: Vec<&Msg> = msgs(&packs)
            .into_iter()
            .filter(|msg| {
                matches!(
                    msg,
                    Msg::CardUpdate { .. }
                        | Msg::RemoveCards { .. }
                        | Msg::AddCards { .. }
                        | Msg::MoveCard { .. }
                )
            })
            .collect();

        let revealed = CardSnapshot {
            revealed: true,
            zone: Zone::Hand,
            ..duel.snapshot(second)
        };

        let removed = Msg::RemoveCards {
            controller: Controller::A,
            zone: Zone::Hand,
            cards: vec![second],
            reason: Reason::PlayCard,
        };

        let added = Msg::AddCards {
            controller: Controller::A,
            zone: Zone::Assist,
            cards: vec![second],
            reason: Reason::PlayCard,
            pos: 1,
        };

        assert_eq!(
            placement,
            [&Msg::CardUpdate { card: revealed }, &removed, &added]
        );
    }

    /// The reveal and the zone changes of a play, in order.
    fn placement(packs: &[Pack]) -> Vec<&Msg> {
        msgs(packs)
            .into_iter()
            .filter(|msg| {
                matches!(
                    msg,
                    Msg::CardUpdate { .. }
                        | Msg::RemoveCards { .. }
                        | Msg::AddCards { .. }
                        | Msg::MoveCard { .. }
                        | Msg::ModifyAdd { .. }
                        | Msg::ModifyRemove { .. }
                )
            })
            .collect()
    }

    #[test]
    fn a_replacing_support_joins_the_last_slot_after_the_replaced_one_leaves() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let play = |card, replace| Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace,
        };

        for _ in 0..4 {
            let card = add_to_hand(&mut duel, Controller::A, TestCatalog::SUPPORT.0);
            duel.apply(&catalog, Controller::A, play(card, None), T0)
                .unwrap();
        }

        let fifth = add_to_hand(&mut duel, Controller::A, TestCatalog::SUPPORT.0);
        let oldest = duel.field(Controller::A).supports[0];

        let packs = duel
            .apply(&catalog, Controller::A, play(fifth, Some(oldest)), T0)
            .unwrap();

        let revealed = CardSnapshot {
            revealed: true,
            zone: Zone::Hand,
            ..duel.snapshot(fifth)
        };

        let from_hand = Msg::RemoveCards {
            controller: Controller::A,
            zone: Zone::Hand,
            cards: vec![fifth],
            reason: Reason::PlayCard,
        };

        let replaced = Msg::RemoveCards {
            controller: Controller::A,
            zone: Zone::Assist,
            cards: vec![oldest],
            reason: Reason::PlayCard,
        };

        let added = Msg::AddCards {
            controller: Controller::A,
            zone: Zone::Assist,
            cards: vec![fifth],
            reason: Reason::PlayCard,
            pos: 3,
        };

        assert_eq!(
            placement(&packs),
            [
                &Msg::CardUpdate { card: revealed },
                &from_hand,
                &replaced,
                &added
            ]
        );
    }

    #[test]
    fn a_played_equipment_leaves_the_hand_and_is_added_after_its_holders_cards() {
        const STATE: u32 = 900_002;
        let catalog = with_card(CardCatalog::for_tests(), SCRIPTED, GcgCardType::Modify, "")
            .tags(SCRIPTED, &["GCG_TAG_WEAPON"])
            .card(STATE, GcgCardType::State, &[], &[])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 1);
        let active = duel.active(Controller::A).unwrap();
        let on_active = Place::Status { on: Target::Active };
        create(&mut duel, &catalog, Controller::A, STATE, on_active);
        duel.log.clear();
        let weapon = add_to_hand(&mut duel, Controller::A, SCRIPTED);
        let equip = Operation::PlayCard {
            card: weapon,
            dice: vec![0],
            targets: vec![active],
            replace: None,
        };

        let packs = duel.apply(&catalog, Controller::A, equip, T0).unwrap();

        let revealed = CardSnapshot {
            revealed: true,
            zone: Zone::Hand,
            ..duel.snapshot(weapon)
        };

        let from_hand = Msg::RemoveCards {
            controller: Controller::A,
            zone: Zone::Hand,
            cards: vec![weapon],
            reason: Reason::PlayCard,
        };

        let added = Msg::ModifyAdd {
            controller: Controller::A,
            owner: active,
            cards: vec![weapon],
            reason: Reason::PlayCard,
            pos: 1,
        };

        assert_eq!(
            placement(&packs),
            [&Msg::CardUpdate { card: revealed }, &from_hand, &added]
        );
        assert_eq!(duel.card(weapon).unwrap().zone, Zone::Modify);
    }

    #[test]
    fn an_event_card_runs_its_skill_and_leaves_play() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 1);
        let card = duel.field(Controller::A).hand[0];
        let target = duel.active(Controller::B).unwrap();

        let play = Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };

        duel.apply(&catalog, Controller::A, play, T0).unwrap();

        assert_eq!(duel.character(target).unwrap().hp, 9);
        assert_eq!(duel.card(card).unwrap().zone, Zone::Removed);
        assert_eq!(duel.stats[0].cards_played, 1);
        assert_eq!(duel.field(Controller::A).round_vars.plays, 1);
    }

    #[test]
    fn a_replaced_support_runs_its_leave_play() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            SCRIPTED,
            GcgCardType::Assist,
            r#""triggers": [{"point": "LeavePlay", "then": [{"type": "Damage",
                "element": "Piercing", "amount": 1, "target": "OpponentActive"}]}]"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let b = duel.active(Controller::B).unwrap();
        let play = |card, replace| Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace,
        };

        let scripted = add_to_hand(&mut duel, Controller::A, SCRIPTED);
        duel.apply(&catalog, Controller::A, play(scripted, None), T0)
            .unwrap();
        for _ in 0..3 {
            let card = add_to_hand(&mut duel, Controller::A, TestCatalog::SUPPORT.0);
            duel.apply(&catalog, Controller::A, play(card, None), T0)
                .unwrap();
        }

        let fifth = add_to_hand(&mut duel, Controller::A, TestCatalog::SUPPORT.0);

        duel.apply(&catalog, Controller::A, play(fifth, Some(scripted)), T0)
            .unwrap();

        assert_eq!(duel.card(scripted).unwrap().zone, Zone::Removed);
        assert_eq!(duel.character(b).unwrap().hp, 9);
    }

    #[test]
    fn a_played_support_takes_its_usage_and_shield_and_hears_enter_play() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            SCRIPTED,
            GcgCardType::Assist,
            r#""usage": {"count": 2}, "modifiers": [{"type": "AddShield", "points": 1}],
                "triggers": [{"point": "EnterPlay", "then": [{"type": "ChangeCardVar",
                "token": 100, "op": "Add", "value": 1}]}]"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 1);
        let card = add_to_hand(&mut duel, Controller::A, SCRIPTED);

        let play = Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };

        duel.apply(&catalog, Controller::A, play, T0).unwrap();

        let tokens = &duel.card(card).unwrap().tokens;
        assert_eq!(tokens.get(&TokenKey::LIFE), Some(&2));
        assert_eq!(tokens.get(&TokenKey::SHIELD), Some(&1));
        assert_eq!(tokens.get(&TokenKey(100)), Some(&1));
    }

    #[test]
    fn card_and_switch_cost_modifiers_each_spend_one_usage() {
        let usage = r#""usage": {"count": 2}, "modifiers": "#;
        let catalog = [
            r#"[{"type": "PlayCardCostRevise", "delta": -1}]"#,
            r#"[{"type": "ChangeCharacterReviseCost", "delta": -1}]"#,
            r#"[{"type": "ChangeCharacterSetQuick"}]"#,
        ]
        .into_iter()
        .zip(SCRIPTED..)
        .fold(CardCatalog::for_tests(), |catalog, (modifiers, id)| {
            with_card(
                catalog,
                id,
                GcgCardType::OnStage,
                &format!("{usage}{modifiers}"),
            )
        })
        .build();

        let mut duel = in_main(&catalog, [0, 0]);
        let combat = Place::CombatStatus { side: Side::Own };
        let cards: Vec<CardGuid> = (SCRIPTED..SCRIPTED + 3)
            .map(|id| create(&mut duel, &catalog, Controller::A, id, combat))
            .collect();
        let event = duel.field(Controller::A).hand[0];
        let character = duel.field(Controller::A).characters[1];

        let play = Operation::PlayCard {
            card: event,
            dice: Vec::new(),
            targets: Vec::new(),
            replace: None,
        };

        duel.apply(&catalog, Controller::A, play, T0).unwrap();
        let switch = Operation::SelectOnStage { character, dice: Vec::new() };
        duel.apply(&catalog, Controller::A, switch, T0).unwrap();

        let usages: Vec<i32> = cards
            .iter()
            .map(|card| duel.card(*card).unwrap().tokens[&TokenKey::LIFE])
            .collect();
        assert_eq!(usages, [1, 1, 1]);
    }

    #[test]
    fn surrender_ends_the_duel_for_the_other_side() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);

        let packs = duel
            .apply(&catalog, Controller::B, Operation::Surrender, T0)
            .unwrap();

        let outcome = duel.outcome().unwrap();
        assert_eq!(outcome.winner, Some(Controller::A));
        assert_eq!(outcome.reason, EndReason::Surrender);
        assert_eq!(packs.last().unwrap().action, ActionKind::GameOver);
    }

    /// Plays `card` with the first die.
    fn play(card: CardGuid, targets: Vec<CardGuid>) -> Operation {
        Operation::PlayCard { card, dice: vec![0], targets, replace: None }
    }

    #[test]
    fn an_event_card_runs_its_script_on_the_chosen_target() {
        let body = r#""on_use": [{"type": "Heal", "amount": 2, "target": "Selected"}]"#;
        let catalog =
            with_card(CardCatalog::for_tests(), SCRIPTED, GcgCardType::Event, body).build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 1);
        let standby = duel.field(Controller::A).characters[1];
        duel.character_mut(standby).unwrap().hp = 5;
        let card = add_to_hand(&mut duel, Controller::A, SCRIPTED);

        duel.apply(&catalog, Controller::A, play(card, vec![standby]), T0)
            .unwrap();

        assert_eq!(duel.character(standby).unwrap().hp, 7);
    }

    #[test]
    fn a_card_whose_play_when_fails_is_refused() {
        let body = r#""play_when": {"type": "CurRoundHasCharacterDie"},
            "on_use": [{"type": "Draw", "count": 1}]"#;
        let catalog =
            with_card(CardCatalog::for_tests(), SCRIPTED, GcgCardType::Event, body).build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 2);
        let card = add_to_hand(&mut duel, Controller::A, SCRIPTED);

        let refused = duel.apply(&catalog, Controller::A, play(card, Vec::new()), T0);
        duel.fields[0].round_vars.defeats = 1;
        let allowed = duel.apply(&catalog, Controller::A, play(card, Vec::new()), T0);

        assert_eq!(refused.unwrap_err(), OpError::BadCard(card));
        assert!(allowed.is_ok());
    }

    #[test]
    fn equipping_a_second_weapon_replaces_the_first() {
        let catalog = with_card(CardCatalog::for_tests(), SCRIPTED, GcgCardType::Modify, "")
            .tags(SCRIPTED, &["GCG_TAG_WEAPON"])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 2);
        let active = duel.active(Controller::A).unwrap();
        let first = add_to_hand(&mut duel, Controller::A, SCRIPTED);
        let second = add_to_hand(&mut duel, Controller::A, SCRIPTED);
        let equip = |card| Operation::PlayCard {
            card,
            dice: vec![0],
            targets: vec![active],
            replace: None,
        };

        duel.apply(&catalog, Controller::A, equip(first), T0)
            .unwrap();
        duel.apply(&catalog, Controller::A, equip(second), T0)
            .unwrap();

        assert_eq!(duel.character(active).unwrap().attachments, [second]);
        assert_eq!(duel.card(first).unwrap().zone, Zone::Removed);
    }

    #[test]
    fn a_slowly_card_is_a_combat_action() {
        let catalog = with_card(CardCatalog::for_tests(), SCRIPTED, GcgCardType::Event, "")
            .tags(SCRIPTED, &["GCG_TAG_SLOWLY"])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 1);
        let card = add_to_hand(&mut duel, Controller::A, SCRIPTED);

        let play = Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };

        duel.apply(&catalog, Controller::A, play, T0).unwrap();

        assert_eq!(duel.current(), Controller::B);
    }

    #[test]
    fn a_talents_energy_cost_comes_from_the_character_it_equips() {
        let body = r#""on_use": [{"type": "UseSkill", "skill": 11012}]"#;
        let catalog = with_card(
            CardCatalog::for_tests(),
            SCRIPTED,
            GcgCardType::Modify,
            body,
        )
        .tags(SCRIPTED, &["GCG_TAG_TALENT", "GCG_TAG_SLOWLY"])
        .card(
            SCRIPTED,
            GcgCardType::Modify,
            &[(CostKind::Energy, 2)],
            &[SCRIPTED * 10],
        )
        .tags(SCRIPTED, &["GCG_TAG_TALENT", "GCG_TAG_SLOWLY"])
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let active = duel.active(Controller::A).unwrap();
        duel.character_mut(active).unwrap().energy = 2;
        let b = duel.active(Controller::B).unwrap();
        let card = add_to_hand(&mut duel, Controller::A, SCRIPTED);

        let equip = Operation::PlayCard {
            card,
            dice: Vec::new(),
            targets: vec![active],
            replace: None,
        };

        duel.apply(&catalog, Controller::A, equip, T0).unwrap();

        assert_eq!(duel.character(b).unwrap().hp, 7);
        assert_eq!(duel.character(active).unwrap().energy, 1);
        assert_eq!(duel.current(), Controller::B);
    }

    #[test]
    fn a_skill_needs_the_fighting_spirit_it_costs_and_its_cost_spends_none() {
        let burst_cost = [
            (CostKind::Element(Element::Cryo), 3),
            (CostKind::SpecialEnergy, 3),
        ];
        let catalog = CardCatalog::for_tests()
            .skill(
                11013,
                "Effect_Damage_Ice_5",
                SkillTag::Burst,
                &burst_cost,
                0,
            )
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let active = duel.active(Controller::A).unwrap();
        let burst = || Operation::Attack { skill: SkillId(11013), dice: vec![0, 1, 2] };
        let spirit = |duel: &mut Duel, value| {
            let tokens = &mut duel.cards.get_mut(&active).unwrap().tokens;
            tokens.insert(TokenKey::SPECIAL_ENERGY, value);
        };

        spirit(&mut duel, 2);
        let short = duel.clone().apply(&catalog, Controller::A, burst(), T0);
        spirit(&mut duel, 3);
        duel.apply(&catalog, Controller::A, burst(), T0).unwrap();

        assert_eq!(
            short.unwrap_err(),
            OpError::SkillUnavailable(SkillId(11013))
        );
        assert_eq!(duel.cards[&active].tokens[&TokenKey::SPECIAL_ENERGY], 3);
    }

    #[test]
    fn a_skill_needs_the_serpents_subtlety_it_costs_and_its_cost_spends_none() {
        let burst_cost = [
            (CostKind::Element(Element::Cryo), 3),
            (CostKind::SkirkSpecialEnergy, 2),
        ];
        let catalog = CardCatalog::for_tests()
            .skill(
                11013,
                "Effect_Damage_Ice_5",
                SkillTag::Burst,
                &burst_cost,
                0,
            )
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let active = duel.active(Controller::A).unwrap();
        let burst = || Operation::Attack { skill: SkillId(11013), dice: vec![0, 1, 2] };
        let hold = |duel: &mut Duel, key, value| {
            let tokens = &mut duel.cards.get_mut(&active).unwrap().tokens;
            tokens.insert(key, value);
        };

        hold(&mut duel, TokenKey::SPECIAL_ENERGY, 6);
        hold(&mut duel, TokenKey::SKIRK_SPECIAL_ENERGY, 1);
        let short = duel.clone().apply(&catalog, Controller::A, burst(), T0);
        hold(&mut duel, TokenKey::SKIRK_SPECIAL_ENERGY, 2);
        duel.apply(&catalog, Controller::A, burst(), T0).unwrap();

        assert_eq!(
            short.unwrap_err(),
            OpError::SkillUnavailable(SkillId(11013))
        );
        assert_eq!(
            duel.cards[&active].tokens[&TokenKey::SKIRK_SPECIAL_ENERGY],
            2
        );
    }

    #[test]
    fn a_not_active_skill_is_refused_as_an_attack() {
        let catalog = CardCatalog::for_tests().not_active(11012).build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);

        let elemental = Operation::Attack { skill: SkillId(11012), dice: vec![0, 1, 2] };
        let refused = duel.apply(&catalog, Controller::A, elemental, T0);

        assert_eq!(
            refused.unwrap_err(),
            OpError::SkillUnavailable(SkillId(11012))
        );
    }

    #[test]
    fn a_card_choosing_a_defeated_character_takes_only_the_owners_defeated_ones() {
        let body = r#""on_use": [{"type": "Revive", "hp": 1, "target": "Selected"}]"#;
        let catalog = with_card(CardCatalog::for_tests(), SCRIPTED, GcgCardType::Event, body)
            .choose(SCRIPTED, &[105])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 2);
        let own = duel.field(Controller::A).characters.clone();
        let fallen = own[1];
        duel.character_mut(fallen).unwrap().hp = 0;
        duel.character_mut(fallen).unwrap().life = Life::Defeated;
        let card = add_to_hand(&mut duel, Controller::A, SCRIPTED);

        let living = duel.apply(&catalog, Controller::A, play(card, vec![own[2]]), T0);
        duel.apply(&catalog, Controller::A, play(card, vec![fallen]), T0)
            .unwrap();

        assert_eq!(living.unwrap_err(), OpError::BadTarget);
        assert_eq!(duel.character(fallen).unwrap().hp, 1);
    }

    #[test]
    fn a_card_choosing_from_play_refuses_a_defeated_character() {
        let body = r#""on_use": [{"type": "Revive", "hp": 1, "target": "Selected"}]"#;
        let catalog =
            with_card(CardCatalog::for_tests(), SCRIPTED, GcgCardType::Event, body).build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 2);
        let fallen = duel.field(Controller::A).characters[1];
        duel.character_mut(fallen).unwrap().hp = 0;
        duel.character_mut(fallen).unwrap().life = Life::Defeated;
        let card = add_to_hand(&mut duel, Controller::A, SCRIPTED);

        let refused = duel.apply(&catalog, Controller::A, play(card, vec![fallen]), T0);

        assert_eq!(refused.unwrap_err(), OpError::BadTarget);
    }

    #[test]
    fn a_normal_attack_right_after_switching_in_is_a_plunging_attack() {
        let body = r#""modifiers": [{"type": "DamageRevise", "delta": 2, "scope": "OwnSide",
            "when": {"type": "PlungingAttack"}}]"#;
        let catalog = with_card(
            CardCatalog::for_tests(),
            SCRIPTED,
            GcgCardType::OnStage,
            body,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 16);
        let combat = Place::CombatStatus { side: Side::Own };
        create(&mut duel, &catalog, Controller::A, SCRIPTED, combat);
        let foe = duel.active(Controller::B).unwrap();
        let standby = duel.field(Controller::A).characters[1];
        let switch = Operation::SelectOnStage { character: standby, dice: vec![0] };
        duel.apply(&catalog, Controller::A, switch, T0).unwrap();
        duel.apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();
        let attack = || Operation::Attack { skill: SkillId(12011), dice: vec![0, 1, 2] };

        duel.apply(&catalog, Controller::A, attack(), T0).unwrap();
        let plunged = duel.character(foe).unwrap().hp;
        duel.apply(&catalog, Controller::A, attack(), T0).unwrap();

        assert_eq!(plunged, 10 - 4);
        assert_eq!(duel.character(foe).unwrap().hp, 10 - 4 - 2);
    }
}
