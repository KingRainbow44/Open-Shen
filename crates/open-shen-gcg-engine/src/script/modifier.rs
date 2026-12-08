use crate::catalog::{CardCatalog, Reaction};
use crate::damage::{Damage, DamageElement};
use crate::dice::{Cost, CostItem, CostKind, DieFace, Element};
use crate::ids::{CardGuid, CardId, Controller, SkillId, TokenKey};
use crate::script::trigger::{Event, ScriptCtx};
use crate::script::{
    CardMark, CostDelta, CostSlot, DiceGen, HitScope, Modifier, ReviseScope, Side, TriggerPoint,
};
use crate::state::{Duel, Zone};
use crate::view::output::DamageDetail;

/// Dice a switch costs before modifiers.
const SWITCH_DICE: u8 = 1;

/// A modifier in play: the card holding it and the skill whose script declares it.
#[derive(Clone, Debug)]
pub(crate) struct Held {
    pub(crate) card: CardGuid,
    pub(crate) skill: SkillId,
    pub(crate) modifier: Modifier,
}

/// A modifier that acted, to give up what `spend` names and a per-round use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Used {
    pub(crate) card: CardGuid,
    pub(crate) skill: SkillId,
    pub(crate) spend: Spend,
}

/// What a modifier that acted takes from its card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spend {
    /// That many usages.
    Usage(u8),
    /// That much of the token, never below 0.
    ///
    /// The card never leaves play for it.
    Token(TokenKey, i32),
    Nothing,
}

impl Used {
    fn of(held: &Held) -> Self {
        Self {
            card: held.card,
            skill: held.skill,
            spend: Spend::Usage(1),
        }
    }

    fn sparing(held: &Held) -> Self {
        Self { spend: Spend::Nothing, ..Self::of(held) }
    }

    pub(crate) fn detail(&self) -> DamageDetail {
        DamageDetail { card: Some(self.card), skill: self.skill }
    }
}

/// One cost modifier's change, and what acting takes from its card.
struct CostChange {
    delta: CostDelta,
    on: Option<CostSlot>,
    spend: Spend,
}

impl CostChange {
    fn of(delta: CostDelta, on: Option<CostSlot>) -> Self {
        Self { delta, on, spend: Spend::Usage(1) }
    }
}

/// The attacker side's share of a hit revision: the running sum and what acted on it.
struct AttackerRevision {
    sum: i64,
    added: Vec<Used>,
    factor: i64,
    scaled: Vec<Used>,
}

/// A hit as damage revision sees it, and the modifiers that acted, in order.
#[derive(Debug)]
pub(crate) struct HitRevision {
    pub(crate) amount: u32,
    /// The attacker's flat revisions, then the target's.
    ///
    /// The reaction's comes next.
    pub(crate) added: Vec<Used>,
    /// Multiplies, then halvings.
    pub(crate) scaled: Vec<Used>,
    /// What halving took off, which counts as shield absorption.
    pub(crate) halved: u32,
}

/// A revised cost and the modifiers that changed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Revised {
    pub(crate) cost: Cost,
    pub(crate) used: Vec<Used>,
}

impl Duel {
    /// Every modifier of `side`'s cards in play with a use left this round, in board order.
    fn held(&self, catalog: &CardCatalog, side: Controller) -> Vec<Held> {
        let mut held = Vec::new();
        for card in self.board(side) {
            if self.owner(card) != side {
                continue;
            }

            for skill in self.scripted_skills(catalog, card) {
                if !self.round_use_left(catalog, card, skill) {
                    continue;
                }
                let script = catalog.script(skill).expect("scripted");
                held.extend(script.modifiers.iter().map(|modifier| Held {
                    card,
                    skill,
                    modifier: modifier.clone(),
                }));
            }
        }

        held
    }

    /// `target`'s side's `AddShield`s covering it, in board order.
    pub(crate) fn shields(&self, catalog: &CardCatalog, target: CardGuid) -> Vec<Held> {
        let side = self.owner(target);
        let covers = |card: CardGuid| match self.own_character(card) {
            Some(character) => character == target,
            None => self.active(side) == Some(target),
        };

        self.held(catalog, side)
            .into_iter()
            .filter(|held| matches!(held.modifier, Modifier::AddShield { .. }))
            .filter(|held| covers(held.card))
            .collect()
    }

    /// Whether `card`'s modifiers act for `subject` (a character, or a summon's own damage).
    fn covers(&self, card: CardGuid, subject: CardGuid) -> bool {
        if let Some(character) = self.own_character(card) {
            return character == subject;
        }

        match self.cards[&card].zone {
            Zone::Summon => card == subject,
            Zone::OnStage | Zone::Assist => self.active(self.owner(card)) == Some(subject),
            _ => false,
        }
    }

    fn ctx(&self, held: &Held, event: Event) -> ScriptCtx {
        ScriptCtx {
            event: Some(event),
            ..ScriptCtx::new(held.card, held.skill)
        }
    }

    /// Damage of the source made elemental (or another element) by cards covering it.
    pub(crate) fn convert_element(&self, catalog: &CardCatalog, damage: &mut Damage) -> Vec<Used> {
        let side = self.owner(damage.source);
        let event = Event {
            character: Some(damage.source),
            skill: Some(damage.skill),
            element: Some(damage.element),
            target: Some(damage.target),
            ..Event::at(TriggerPoint::DealDamage, side)
        };

        for held in self.held(catalog, side) {
            if !self.covers(held.card, damage.source) {
                continue;
            }

            let element = match &held.modifier {
                Modifier::AttachPhysicDamageToElement { element, when }
                    if damage.element == DamageElement::Physical
                        && self.holds(catalog, &self.ctx(&held, event.clone()), when) =>
                {
                    *element
                }
                Modifier::SetDamageElement { element, when }
                    if damage.element != DamageElement::Piercing
                        && self.holds(catalog, &self.ctx(&held, event.clone()), when) =>
                {
                    *element
                }
                _ => continue,
            };

            damage.element = DamageElement::Of(element);

            return vec![Used::sparing(&held)];
        }

        Vec::new()
    }

    /// `reaction` on `target`, or the row a `ConvertReaction` of the target's opponent makes it.
    pub(crate) fn converted_reaction(
        &self,
        catalog: &CardCatalog,
        target: CardGuid,
        reaction: Reaction,
    ) -> Reaction {
        let converted = self
            .held(catalog, self.owner(target).other())
            .into_iter()
            .find_map(|held| match held.modifier {
                Modifier::ConvertReaction { to } => catalog.reactions().paired(reaction.id, to),
                _ => None,
            });

        converted.unwrap_or(reaction)
    }

    /// The element `character`'s `ElementShell` keeps applied, if it holds one.
    pub(crate) fn shell(&self, catalog: &CardCatalog, character: CardGuid) -> Option<Element> {
        let attachments = &self.character(character)?.attachments;
        attachments.iter().find_map(|card| {
            self.scripted_skills(catalog, *card)
                .into_iter()
                .filter_map(|skill| catalog.script(skill))
                .flat_map(|script| &script.modifiers)
                .find_map(|modifier| match modifier {
                    Modifier::ElementShell { element } => Some(*element),
                    _ => None,
                })
        })
    }

    /// `(amount + bonus + revisions) * factors`, halved, never below 0.
    pub(crate) fn revise_damage(
        &self,
        catalog: &CardCatalog,
        damage: &Damage,
        reaction: Option<(SkillId, i32, i32)>,
        aura: &[Element],
    ) -> HitRevision {
        let source_side = self.owner(damage.source);
        let target_side = self.owner(damage.target);
        let (bonus, times) = reaction.map_or((0, 0), |(_, bonus, times)| (bonus, times));
        let at = |sum: i64| Event {
            character: Some(damage.source),
            skill: Some(damage.skill),
            element: Some(damage.element),
            target: Some(damage.target),
            amount: Some(u32::try_from(sum.max(0)).unwrap_or(u32::MAX)),
            reaction: reaction.map(|(skill, ..)| skill),
            aura: aura.to_vec(),
            ..Event::at(TriggerPoint::DealDamage, source_side)
        };

        let mut revision = self.revise_by_attacker(catalog, damage, bonus, &at);

        let shelled = matches!(damage.element, DamageElement::Of(element)
            if self.shell(catalog, damage.target) == Some(element));
        let mut halvings = 0;
        let mut halves = Vec::new();
        // Only a hit from the other side is revised and halved.
        if target_side != source_side && !shelled {
            (halvings, halves) = self.revise_by_target(catalog, damage, &at, &mut revision);
        }

        let AttackerRevision { sum, added, factor, mut scaled } = revision;
        scaled.extend(halves);

        let factor = if factor == 0 { 1 } else { factor };
        let factor = factor * (1 + i64::from(times));
        let multiplied = u32::try_from((sum * factor).max(0)).unwrap_or(u32::MAX);
        let amount = halve(multiplied, halvings);

        HitRevision {
            amount: if shelled { 0 } else { amount },
            added,
            scaled,
            halved: multiplied - amount,
        }
    }

    /// The attacker side's flat revisions and multipliers on top of the base amount and bonus.
    fn revise_by_attacker(
        &self,
        catalog: &CardCatalog,
        damage: &Damage,
        bonus: i32,
        at: &dyn Fn(i64) -> Event,
    ) -> AttackerRevision {
        let source_side = self.owner(damage.source);
        let mut sum = i64::from(damage.amount) + i64::from(bonus);
        let mut added = Vec::new();
        let mut factor = 0;
        let mut scaled = Vec::new();
        for held in self.held(catalog, source_side) {
            let ctx = self.ctx(&held, at(sum));
            match &held.modifier {
                Modifier::DamageRevise { delta, when, scope, keep_usage } => {
                    let covered = match scope {
                        ReviseScope::Covered => self.covers(held.card, damage.source),
                        ReviseScope::OwnSide => true,
                    };

                    if !covered || !self.holds(catalog, &ctx, when) {
                        continue;
                    }

                    sum += i64::from(self.value(catalog, &ctx, *delta));
                    added.push(match keep_usage {
                        true => Used::sparing(&held),
                        false => Used::of(&held),
                    });
                }
                Modifier::DamageMultiply { factor: times, when }
                    if self.covers(held.card, damage.source) && self.holds(catalog, &ctx, when) =>
                {
                    factor += i64::from(self.value(catalog, &ctx, *times));
                    scaled.push(Used::of(&held));
                }
                _ => {}
            }
        }

        AttackerRevision { sum, added, factor, scaled }
    }

    /// The target side's revisions, added to `revision`, and the halvings it counts, with their uses.
    fn revise_by_target(
        &self,
        catalog: &CardCatalog,
        damage: &Damage,
        at: &dyn Fn(i64) -> Event,
        revision: &mut AttackerRevision,
    ) -> (u32, Vec<Used>) {
        let target_side = self.owner(damage.target);
        let mut halvings = 0;
        let mut halves = Vec::new();
        for held in self.held(catalog, target_side) {
            let ctx = self.ctx(&held, at(revision.sum));
            match &held.modifier {
                Modifier::BeingHitDamageRevise {
                    delta,
                    when,
                    scope,
                    spend,
                    keep_usage,
                    usages,
                } => {
                    let covered = match scope {
                        HitScope::Covered => self.covers(held.card, damage.target),
                        HitScope::OwnActive => self.active(target_side) == Some(damage.target),
                    };

                    if !covered || !self.holds(catalog, &ctx, when) {
                        continue;
                    }

                    revision.sum += i64::from(self.value(catalog, &ctx, *delta));
                    let spend = match (keep_usage, spend) {
                        (true, _) => Spend::Nothing,
                        (false, None) => Spend::Usage(*usages),
                        (false, Some(token)) => Spend::Token(*token, 1),
                    };

                    revision.added.push(Used { spend, ..Used::of(&held) });
                }
                Modifier::BeingHitDamageReduceToHalf { when, keep_usage }
                    if self.covers(held.card, damage.target) && self.holds(catalog, &ctx, when) =>
                {
                    halvings += 1;
                    halves.push(match keep_usage {
                        true => Used::sparing(&held),
                        false => Used::of(&held),
                    });
                }
                _ => {}
            }
        }

        (halvings, halves)
    }

    /// The card of the first `ConvertHealing` covering `target` that holds for this heal.
    pub(crate) fn heal_conversion(
        &self,
        catalog: &CardCatalog,
        ctx: &ScriptCtx,
        target: CardGuid,
        amount: u32,
    ) -> Option<CardId> {
        let side = self.owner(target);
        let event = heal_event(ctx, side, target, amount);

        self.held(catalog, side)
            .into_iter()
            .filter(|held| self.covers(held.card, target))
            .find_map(|held| match &held.modifier {
                Modifier::ConvertHealing { card, when }
                    if self.holds(catalog, &self.ctx(&held, event.clone()), when) =>
                {
                    Some(*card)
                }
                _ => None,
            })
    }

    /// The heal `target` gets after `NoHealing` and `NegateHealing`, and each negator's usage left.
    pub(crate) fn revise_heal(
        &self,
        catalog: &CardCatalog,
        ctx: &ScriptCtx,
        target: CardGuid,
        amount: u32,
    ) -> (u32, Vec<(CardGuid, i32)>) {
        let side = self.owner(target);
        let event = heal_event(ctx, side, target, amount);
        let covering: Vec<Held> = self
            .held(catalog, side)
            .into_iter()
            .filter(|held| self.covers(held.card, target))
            .collect();
        let blocked = covering.iter().any(|held| match &held.modifier {
            Modifier::NoHealing { when } => {
                self.holds(catalog, &self.ctx(held, event.clone()), when)
            }
            _ => false,
        });

        if blocked {
            return (0, Vec::new());
        }

        let mut left = amount;
        let mut negated = Vec::new();
        for held in covering {
            if left == 0 {
                break;
            }

            if held.modifier != Modifier::NegateHealing {
                continue;
            }

            let usage = self.cards[&held.card].tokens.get(&TokenKey::LIFE).copied();
            let usage = u32::try_from(usage.unwrap_or(0)).unwrap_or(0);
            let taken = usage.min(left);
            left -= taken;
            negated.push((held.card, i32::try_from(usage - taken).unwrap_or(i32::MAX)));
        }

        (left, negated)
    }

    /// The cost of `skill` for `character` after `SkillUseCostRevise`.
    pub(crate) fn skill_cost(
        &self,
        catalog: &CardCatalog,
        who: Controller,
        character: CardGuid,
        skill: SkillId,
        cost: &Cost,
    ) -> Revised {
        let event = Event {
            character: Some(character),
            skill: Some(skill),
            ..Event::at(TriggerPoint::BeforeSkill, who)
        };

        self.revise_cost(catalog, who, cost, |duel, held, _| match &held.modifier {
            Modifier::SkillUseCostRevise { delta, when, on, keep_usage, scope, spend } => {
                let ctx = duel.ctx(held, event.clone());
                let covered = match scope {
                    ReviseScope::Covered => duel.covers(held.card, character),
                    ReviseScope::OwnSide => true,
                };

                let applies = covered && duel.holds(catalog, &ctx, when);
                let spend = match (keep_usage, spend) {
                    (true, _) => Spend::Nothing,
                    (false, None) => Spend::Usage(1),
                    (false, Some(token)) => Spend::Token(*token, 1),
                };

                applies.then_some(CostChange { delta: *delta, on: *on, spend })
            }
            _ => None,
        })
    }

    /// `card`'s cost onto `character`: `PlayCardCostRevise`, then `PlayCardCostFromToken`.
    pub(crate) fn card_cost(
        &self,
        catalog: &CardCatalog,
        who: Controller,
        card: CardGuid,
        character: Option<CardGuid>,
        cost: &Cost,
    ) -> Revised {
        let event = Event {
            card: Some(card),
            character,
            ..Event::at(TriggerPoint::AfterPlayCard, who)
        };

        let marked = self.marked_cost(card, cost);
        let mut revised = self.revise_play_cost(catalog, who, &marked, &event);
        self.pay_cost_from_token(catalog, who, &event, &mut revised);

        revised
    }

    fn revise_play_cost(
        &self,
        catalog: &CardCatalog,
        who: Controller,
        marked: &Cost,
        event: &Event,
    ) -> Revised {
        self.revise_cost(catalog, who, marked, |duel, held, so_far| {
            match &held.modifier {
                Modifier::PlayCardCostRevise { delta, when, on, spend } => {
                    let dice = u32::try_from(so_far.dice_count()).unwrap_or(u32::MAX);
                    let event = Event { amount: Some(dice), ..event.clone() };
                    let ctx = duel.ctx(held, event);
                    let spend = spend.map_or(Spend::Usage(1), |token| Spend::Token(token, 1));

                    duel.holds(catalog, &ctx, when).then_some(CostChange {
                        delta: *delta,
                        on: *on,
                        spend,
                    })
                }
                _ => None,
            }
        })
    }

    /// Lets the first `PlayCardCostFromToken` holder pay the dice with its tokens.
    fn pay_cost_from_token(
        &self,
        catalog: &CardCatalog,
        who: Controller,
        event: &Event,
        revised: &mut Revised,
    ) {
        let dice = i32::try_from(revised.cost.dice_count()).unwrap_or(i32::MAX);
        if dice == 0 {
            return;
        }

        for held in self.held(catalog, who) {
            let Modifier::PlayCardCostFromToken { token, when } = &held.modifier else {
                continue;
            };

            let held_count = self.cards[&held.card].tokens.get(token).copied();
            let ctx = self.ctx(&held, event.clone());
            if held_count.unwrap_or(0) < dice || !self.holds(catalog, &ctx, when) {
                continue;
            }

            revised
                .cost
                .0
                .retain(|item| matches!(item.kind, CostKind::Energy | CostKind::Legend));
            revised.used.push(Used {
                spend: Spend::Token(*token, dice),
                ..Used::of(&held)
            });

            break;
        }
    }

    /// `cost` after the marks `card` holds: increases, then reductions, then Empowerment.
    pub(crate) fn marked_cost(&self, card: CardGuid, cost: &Cost) -> Cost {
        let marks = &self.cards[&card].marks;
        let count = |mark| u8::try_from(marks.get(&mark).copied().unwrap_or(0)).unwrap_or(u8::MAX);
        let mut items = cost.0.clone();

        let increase = count(CardMark::CostIncrease);
        let dice_item = items
            .iter_mut()
            .find(|item| !matches!(item.kind, CostKind::Energy | CostKind::Legend));
        match dice_item {
            Some(item) => item.count = item.count.saturating_add(increase),
            None if increase > 0 => {
                items.push(CostItem { kind: CostKind::Unaligned, count: increase })
            }
            None => {}
        }

        let reduction = i8::try_from(count(CardMark::CostReduction)).unwrap_or(i8::MAX);
        let mut marked = apply_delta(&Cost(items), CostDelta(-reduction));
        if count(CardMark::Empowerment) > 0 {
            marked = unaligned(&marked);
        }

        marked
    }

    /// A switch to `to` (any, unnamed) after `ChangeCharacterReviseCost`, and whether it is fast.
    pub(crate) fn switch_cost(
        &self,
        catalog: &CardCatalog,
        who: Controller,
        to: Option<CardGuid>,
    ) -> (Revised, bool) {
        let base = Cost(vec![CostItem {
            kind: CostKind::Unaligned,
            count: SWITCH_DICE,
        }]);

        let event = Event {
            character: to,
            ..Event::at(TriggerPoint::AfterSwitch, who)
        };

        let at = &event;
        let revise = |of: Side| {
            move |duel: &Self, held: &Held, _: &Cost| match &held.modifier {
                Modifier::ChangeCharacterReviseCost { delta, when, side } if *side == of => {
                    let ctx = duel.ctx(held, at.clone());
                    duel.holds(catalog, &ctx, when)
                        .then_some(CostChange::of(*delta, None))
                }
                _ => None,
            }
        };

        let mut revised = self.revise_cost(catalog, who, &base, revise(Side::Own));
        let taxed = self.revise_cost(catalog, who.other(), &revised.cost, revise(Side::Opponent));
        revised.cost = taxed.cost;
        revised.used.extend(taxed.used);
        let quick = self
            .held(catalog, who)
            .iter()
            .find(|held| match &held.modifier {
                Modifier::ChangeCharacterSetQuick { when } => {
                    self.holds(catalog, &self.ctx(held, event.clone()), when)
                }
                _ => false,
            })
            .map(Used::of);
        if let Some(used) = quick {
            revised.used.push(used);
        }

        (revised, quick.is_some())
    }

    fn revise_cost(
        &self,
        catalog: &CardCatalog,
        who: Controller,
        cost: &Cost,
        change_of: impl Fn(&Self, &Held, &Cost) -> Option<CostChange>,
    ) -> Revised {
        let mut revised = Revised { cost: cost.clone(), used: Vec::new() };
        for held in self.held(catalog, who) {
            let Some(change) = change_of(self, &held, &revised.cost) else {
                continue;
            };

            let next = match change.on {
                None => apply_delta(&revised.cost, change.delta),
                Some(slot) => apply_delta_on(&revised.cost, change.delta, slot),
            };

            if next != revised.cost {
                revised.cost = next;
                revised
                    .used
                    .push(Used { spend: change.spend, ..Used::of(&held) });
            }
        }

        revised
    }

    /// Whether a `NoEnergyGain` of `character`'s side stops the energy `skill` would give it.
    pub(crate) fn energy_blocked(
        &self,
        catalog: &CardCatalog,
        character: CardGuid,
        skill: SkillId,
    ) -> bool {
        let event = Event {
            character: Some(character),
            skill: Some(skill),
            ..Event::at(TriggerPoint::AfterSkill, self.owner(character))
        };

        self.held(catalog, self.owner(character))
            .iter()
            .any(|held| match &held.modifier {
                Modifier::NoEnergyGain { when } => {
                    self.holds(catalog, &self.ctx(held, event.clone()), when)
                }
                _ => false,
            })
    }

    /// The Dice phase's rerolls for `side`: the rule's plus every `ExtraReroll` in play.
    pub(crate) fn rerolls(&self, catalog: &CardCatalog, side: Controller, base: u8) -> u8 {
        self.held(catalog, side)
            .into_iter()
            .filter_map(|held| match held.modifier {
                Modifier::ExtraReroll { count } => Some(count),
                _ => None,
            })
            .fold(base, u8::saturating_add)
    }

    /// One fixed face per `FixRerollDice` of `side`, for its Dice phase roll.
    pub(crate) fn fixed_faces(&mut self, catalog: &CardCatalog, side: Controller) -> Vec<DieFace> {
        let mut held = self.held(catalog, side);
        // Mode cards first: Omnipotent Guide's text replaces the whole roll, artifacts included.
        held.sort_by_key(|held| !self.mode_cards.contains(&held.card));

        let mut faces = Vec::new();
        let mut different = Vec::new();
        for held in held {
            let Modifier::FixRerollDice { face, when } = &held.modifier else {
                continue;
            };

            if !self.holds(catalog, &ScriptCtx::new(held.card, held.skill), when) {
                continue;
            }

            let character = match *face {
                DiceGen::Omni => {
                    faces.push(Some(DieFace::Omni));
                    continue;
                }
                DiceGen::Of(element) => {
                    faces.push(Some(DieFace::Of(element)));
                    continue;
                }
                DiceGen::DifferentBasic => {
                    different.push(faces.len());
                    faces.push(None);
                    continue;
                }
                DiceGen::ActiveElement => self.active(side),
                DiceGen::CharacterElement => self.cur_character(held.card),
                DiceGen::NextElement => self.next_character(side),
            };

            let element = character.and_then(|guid| self.character_element(guid));
            faces.extend(element.map(|element| Some(DieFace::Of(element))));
        }

        if !different.is_empty() {
            let mut elements = Element::ALL.to_vec();
            self.rng.shuffle(&mut elements);

            for (position, element) in different.into_iter().zip(elements) {
                faces[position] = Some(DieFace::Of(element));
            }
        }

        faces.into_iter().flatten().collect()
    }
}

/// `ceil(amount / 2^times)`.
///
/// Past 30 halvings a hit is at most 1.
fn halve(amount: u32, times: u32) -> u32 {
    match times {
        0 => amount,
        1..=30 => amount.div_ceil(1 << times),
        _ => amount.min(1),
    }
}

/// Takes dice from the `slot` part only.
///
/// A positive delta adds there instead.
pub(crate) fn apply_delta_on(cost: &Cost, delta: CostDelta, slot: CostSlot) -> Cost {
    let kind = match slot {
        CostSlot::Element(element) => CostKind::Element(element),
        CostSlot::Matching => CostKind::Matching,
        CostSlot::Unaligned => CostKind::Unaligned,
    };

    let mut items = cost.0.clone();
    let Some(item) = items.iter_mut().find(|item| item.kind == kind) else {
        return cost.clone();
    };

    item.count = item.count.saturating_add_signed(delta.0);
    items.retain(|item| item.count > 0);

    Cost(items)
}

/// `cost` with its element and matching dice made unaligned.
fn unaligned(cost: &Cost) -> Cost {
    let mut dice = 0;
    let mut items: Vec<CostItem> = Vec::new();
    for item in &cost.0 {
        match item.kind {
            CostKind::Energy | CostKind::Legend => items.push(*item),
            _ => dice += item.count,
        }
    }

    items.push(CostItem { kind: CostKind::Unaligned, count: dice });
    items.retain(|item| item.count > 0);

    Cost(items)
}

/// Adds unaligned dice, or takes dice from the element, then matching, then unaligned part.
pub(crate) fn apply_delta(cost: &Cost, delta: CostDelta) -> Cost {
    let mut items = cost.0.clone();
    if delta.0 > 0 {
        let added = delta.0.unsigned_abs();
        match items
            .iter_mut()
            .find(|item| item.kind == CostKind::Unaligned)
        {
            Some(item) => item.count = item.count.saturating_add(added),
            None => items.push(CostItem { kind: CostKind::Unaligned, count: added }),
        }

        return Cost(items);
    }

    let mut left = delta.0.unsigned_abs();
    let order: [fn(CostKind) -> bool; 3] = [
        |kind| matches!(kind, CostKind::Element(_)),
        |kind| kind == CostKind::Matching,
        |kind| kind == CostKind::Unaligned,
    ];
    for is_kind in order {
        for item in items.iter_mut().filter(|item| is_kind(item.kind)) {
            let taken = left.min(item.count);
            item.count -= taken;
            left -= taken;
        }
    }

    items.retain(|item| item.count > 0);

    Cost(items)
}

/// A heal to `target` as a modifier hears it, its skill the cur one.
fn heal_event(ctx: &ScriptCtx, side: Controller, target: CardGuid, amount: u32) -> Event {
    Event {
        character: Some(target),
        skill: Some(ctx.skill),
        amount: Some(amount),
        ..Event::at(TriggerPoint::Healed, side)
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::GcgCardType;

    use super::*;
    use crate::dice::Element;
    use crate::error::OpError;
    use crate::ids::{CardId, TokenKey};
    use crate::ops::Operation;
    use crate::phase::Awaiting;
    use crate::resolve::Action;
    use crate::script::{Effect, Place, Side, Target, Value};
    use crate::testing::{
        T0, TestCatalog, create, give_omni, in_main, pass_round, run, set_hp, with_card,
    };

    const CARD: u32 = 900_001;
    const ON_CHARACTER: Place = Place::Status { on: Target::Character };
    const COMBAT: Place = Place::CombatStatus { side: Side::Own };

    fn holding(card_type: GcgCardType, body: &str) -> CardCatalog {
        with_card(CardCatalog::for_tests(), CARD, card_type, body).build()
    }

    /// `B`'s active character hits `target` for `amount` Physical.
    fn hit_from_b(duel: &mut Duel, catalog: &CardCatalog, target: Target, amount: i32) {
        let b = duel.active(Controller::B).unwrap();
        let effect = Effect::Damage {
            element: DamageElement::Physical,
            amount: Value::Const(amount),
            target,
        };
        run(duel, catalog, b, effect);
    }

    fn hp(duel: &Duel, character: CardGuid) -> u32 {
        duel.character(character).unwrap().hp
    }

    fn switch(duel: &Duel, slot: usize, dice: Vec<u32>) -> Operation {
        Operation::SelectOnStage {
            character: duel.field(Controller::A).characters[slot],
            dice,
        }
    }

    #[test]
    fn add_shield_absorbs_damage_and_its_card_leaves_once_emptied() {
        let catalog = holding(
            GcgCardType::OnStage,
            r#""modifiers": [{"type": "AddShield", "points": 2}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let shield = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let points = duel.cards[&shield].tokens.get(&TokenKey::SHIELD).copied();

        hit_from_b(&mut duel, &catalog, Target::OpponentActive, 3);

        assert_eq!(points, Some(2));
        assert_eq!(hp(&duel, a), 9);
        assert!(duel.field(Controller::A).combat_statuses.is_empty());
        assert_eq!(duel.cards[&shield].zone, Zone::Removed);
    }

    #[test]
    fn a_combat_status_shield_leaves_a_hit_on_a_standby_character_untouched() {
        let catalog = holding(
            GcgCardType::OnStage,
            r#""modifiers": [{"type": "AddShield", "points": 2}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let standby = duel.field(Controller::A).characters[1];
        let shield = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);

        hit_from_b(&mut duel, &catalog, Target::OpponentStandby, 3);

        assert_eq!(hp(&duel, standby), 7);
        assert_eq!(duel.cards[&shield].tokens[&TokenKey::SHIELD], 2);
    }

    #[test]
    fn being_hit_damage_revise_cuts_damage_to_its_character_and_spends_a_usage() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "BeingHitDamageRevise", "delta": -1}],
                "usage": {"count": 2}"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let status = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        hit_from_b(&mut duel, &catalog, Target::OpponentActive, 3);
        hit_from_b(&mut duel, &catalog, Target::OpponentStandby, 3);

        assert_eq!(hp(&duel, own[0]), 8);
        assert_eq!(hp(&duel, own[1]), 7);
        assert_eq!(duel.cards[&status].tokens[&TokenKey::LIFE], 1);
    }

    #[test]
    fn being_hit_damage_revise_applies_only_while_its_condition_holds() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "BeingHitDamageRevise", "delta": 2,
                "when": {"type": "CurDamageElement", "of": [{"Of": "Pyro"}]}}],
                "usage": {"count": 1}"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let status = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let b = duel.active(Controller::B).unwrap();
        let pyro = Effect::Damage {
            element: DamageElement::Of(Element::Pyro),
            amount: Value::Const(1),
            target: Target::OpponentActive,
        };

        hit_from_b(&mut duel, &catalog, Target::OpponentActive, 1);
        let after_physical = hp(&duel, a);
        run(&mut duel, &catalog, b, pyro);

        assert_eq!(after_physical, 9);
        assert_eq!(hp(&duel, a), 6);
        assert_eq!(duel.cards[&status].zone, Zone::Removed);
    }

    #[test]
    fn an_own_side_damage_revise_covers_its_sides_summons_and_standby_characters() {
        let catalog = holding(
            GcgCardType::OnStage,
            r#""modifiers": [{"type": "DamageRevise", "delta": 1, "scope": "OwnSide"}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let standby = duel.field(Controller::A).characters[1];
        let b = duel.active(Controller::B).unwrap();
        create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let summon = duel.add_card(CardId(1), Controller::A, Zone::Summon);
        duel.fields[0].summons.push(summon);
        let physical = || Effect::Damage {
            element: DamageElement::Physical,
            amount: Value::Const(1),
            target: Target::OpponentActive,
        };

        run(&mut duel, &catalog, summon, physical());
        run(&mut duel, &catalog, standby, physical());
        hit_from_b(&mut duel, &catalog, Target::OpponentActive, 1);

        assert_eq!(hp(&duel, b), 10 - 2 - 2);
        assert_eq!(hp(&duel, duel.active(Controller::A).unwrap()), 9);
    }

    #[test]
    fn being_hit_damage_reduce_to_half_rounds_up() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "BeingHitDamageReduceToHalf"}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        hit_from_b(&mut duel, &catalog, Target::OpponentActive, 3);

        assert_eq!(hp(&duel, a), 8);
    }

    #[test]
    fn damage_revise_adds_to_its_characters_damage_while_the_condition_holds() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "DamageRevise", "delta": 2,
                "when": {"type": "CurSkillHasTag", "tag": "Normal"}}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let (a, b) = (
            duel.active(Controller::A).unwrap(),
            duel.active(Controller::B).unwrap(),
        );
        give_omni(&mut duel, Controller::A, 8);
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        let effect = Effect::Damage {
            element: DamageElement::Physical,
            amount: Value::Const(1),
            target: Target::OpponentActive,
        };

        run(&mut duel, &catalog, a, effect);
        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        assert_eq!(hp(&duel, b), 10 - 1 - 4);
    }

    #[test]
    fn a_standby_characters_status_changes_neither_the_active_damage_nor_its_cost() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "DamageRevise", "delta": 2},
                {"type": "AttachPhysicDamageToElement", "element": "Pyro"},
                {"type": "SkillUseCostRevise", "delta": -1}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let b = duel.active(Controller::B).unwrap();
        give_omni(&mut duel, Controller::A, 8);
        let standby = Place::Status { on: Target::Standby };
        create(&mut duel, &catalog, Controller::A, CARD, standby);

        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        assert_eq!(hp(&duel, b), 8);
        assert!(duel.character(b).unwrap().aura.is_empty());
    }

    #[test]
    fn a_combat_status_does_not_cover_a_standby_target() {
        let catalog = holding(
            GcgCardType::OnStage,
            r#""modifiers": [{"type": "BeingHitDamageRevise", "delta": -1}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let standby = duel.field(Controller::A).characters[1];
        create(&mut duel, &catalog, Controller::A, CARD, COMBAT);

        hit_from_b(&mut duel, &catalog, Target::OpponentStandby, 3);

        assert_eq!(hp(&duel, standby), 7);
    }

    #[test]
    fn a_summons_damage_revise_adds_to_its_own_damage_only_and_spends_a_usage() {
        let catalog = holding(
            GcgCardType::Summon,
            r#""modifiers": [{"type": "DamageRevise", "delta": 1}], "usage": {"count": 2}"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let (a, b) = (
            duel.active(Controller::A).unwrap(),
            duel.active(Controller::B).unwrap(),
        );
        let summon = Place::Summon { side: Side::Own };
        let summon = create(&mut duel, &catalog, Controller::A, CARD, summon);
        let physical = || Effect::Damage {
            element: DamageElement::Physical,
            amount: Value::Const(1),
            target: Target::OpponentActive,
        };

        run(&mut duel, &catalog, summon, physical());
        let after_summon = hp(&duel, b);
        run(&mut duel, &catalog, a, physical());

        assert_eq!(after_summon, 8);
        assert_eq!(hp(&duel, b), 7);
        assert_eq!(duel.cards[&summon].tokens[&TokenKey::LIFE], 1);
    }

    #[test]
    fn attach_physic_damage_to_element_turns_its_characters_physical_damage() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "AttachPhysicDamageToElement", "element": "Pyro"}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let (a, b) = (
            duel.active(Controller::A).unwrap(),
            duel.active(Controller::B).unwrap(),
        );
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        let effect = Effect::Damage {
            element: DamageElement::Physical,
            amount: Value::Const(1),
            target: Target::OpponentActive,
        };

        run(&mut duel, &catalog, a, effect);

        assert_eq!(duel.character(b).unwrap().aura.elements(), [Element::Pyro]);
    }

    #[test]
    fn skill_use_cost_revise_makes_its_characters_skill_cheaper_and_is_used_up() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "SkillUseCostRevise", "delta": -1,
                "when": {"type": "CurSkillHasTag", "tag": "Normal"}}], "usage": {"count": 1}"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let status = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1] };
        duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        assert_eq!(duel.field(Controller::A).dice.len(), 6);
        assert_eq!(duel.cards[&status].zone, Zone::Removed);
    }

    #[test]
    fn play_card_cost_revise_applies_to_cards_with_the_tag() {
        let food = TestCatalog::EVENT.0 + 4;
        let catalog = with_card(
            CardCatalog::for_tests().tags(food, &["GCG_TAG_FOOD"]),
            CARD,
            GcgCardType::OnStage,
            r#""modifiers": [{"type": "PlayCardCostRevise", "delta": -1,
                "when": {"type": "CurCardHasTag", "tag": "GCG_TAG_FOOD"}}]"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let mut hand_card = |id| {
            let guid = duel.add_card(CardId(id), Controller::A, Zone::Hand);
            duel.fields[0].hand.push(guid);

            guid
        };

        let (tagged, plain) = (hand_card(food), hand_card(food + 1));
        let free = |card| Operation::PlayCard {
            card,
            dice: Vec::new(),
            targets: Vec::new(),
            replace: None,
        };

        let refused = duel.apply(&catalog, Controller::A, free(plain), T0);
        duel.apply(&catalog, Controller::A, free(tagged), T0)
            .unwrap();

        assert_eq!(refused, Err(OpError::CannotPay));
        assert!(!duel.field(Controller::A).hand.contains(&tagged));
    }

    #[test]
    fn change_character_revise_cost_makes_a_switch_free() {
        let catalog = holding(
            GcgCardType::OnStage,
            r#""modifiers": [{"type": "ChangeCharacterReviseCost", "delta": -1}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        create(&mut duel, &catalog, Controller::A, CARD, COMBAT);

        duel.apply(&catalog, Controller::A, switch(&duel, 1, Vec::new()), T0)
            .unwrap();

        assert_eq!(duel.field(Controller::A).active, Some(1));
        assert_eq!(duel.field(Controller::A).dice.len(), 8);
    }

    #[test]
    fn change_character_set_quick_keeps_the_turn_after_a_switch() {
        let catalog = holding(
            GcgCardType::OnStage,
            r#""modifiers": [{"type": "ChangeCharacterSetQuick"}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        create(&mut duel, &catalog, Controller::A, CARD, COMBAT);

        duel.apply(&catalog, Controller::A, switch(&duel, 1, vec![0]), T0)
            .unwrap();

        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
        assert_eq!(duel.field(Controller::A).active, Some(1));
    }

    #[test]
    fn fix_reroll_dice_turns_one_die_of_the_round_roll_each() {
        let fixed = r#"{"type": "FixRerollDice", "face": {"Of": "Geo"}}"#;
        let body = format!(r#""modifiers": [{}]"#, [fixed; 8].join(", "));
        let catalog = holding(GcgCardType::OnStage, &body);
        let mut duel = in_main(&catalog, [0, 0]);
        create(&mut duel, &catalog, Controller::A, CARD, COMBAT);

        pass_round(&catalog, &mut duel);

        assert_eq!(
            duel.field(Controller::A).dice.faces(),
            [DieFace::Of(Element::Geo); 8]
        );
    }

    #[test]
    fn fix_reroll_dice_fixes_its_die_only_while_its_condition_holds() {
        let fixed = r#"{"type": "FixRerollDice", "face": {"Of": "Geo"},
            "when": {"type": "CountOf", "of": "Round", "cmp": "Ge", "value": 3}}"#;
        let body = format!(r#""modifiers": [{}]"#, [fixed; 8].join(", "));
        let catalog = holding(GcgCardType::OnStage, &body);
        let mut duel = in_main(&catalog, [0, 0]);
        create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let all_geo = |duel: &Duel| {
            duel.field(Controller::A)
                .dice
                .faces()
                .iter()
                .all(|face| *face == DieFace::Of(Element::Geo))
        };

        pass_round(&catalog, &mut duel);
        let round_two = all_geo(&duel);
        pass_round(&catalog, &mut duel);

        assert!(!round_two);
        assert!(all_geo(&duel));
    }

    #[test]
    fn cost_deltas_take_element_then_matching_then_unaligned_and_add_unaligned() {
        let item = |kind, count| CostItem { kind, count };
        let cost = Cost(vec![
            item(CostKind::Unaligned, 2),
            item(CostKind::Element(Element::Cryo), 1),
            item(CostKind::Energy, 2),
        ]);

        let cheaper = apply_delta(&cost, CostDelta(-2));
        let dearer = apply_delta(&cost, CostDelta(1));
        let free = apply_delta(&cost, CostDelta(-9));

        assert_eq!(
            cheaper.0,
            [item(CostKind::Unaligned, 1), item(CostKind::Energy, 2)]
        );
        assert_eq!(dearer.0[0], item(CostKind::Unaligned, 3));
        assert_eq!(free.0, [item(CostKind::Energy, 2)]);
    }

    fn hit_with(duel: &mut Duel, catalog: &CardCatalog, element: DamageElement, amount: i32) {
        let b = duel.active(Controller::B).unwrap();
        let effect = Effect::Damage {
            element,
            amount: Value::Const(amount),
            target: Target::OpponentActive,
        };
        run(duel, catalog, b, effect);
    }

    #[test]
    fn set_damage_element_turns_a_summons_damage_while_its_condition_holds() {
        let catalog = holding(
            GcgCardType::Summon,
            r#""modifiers": [{"type": "SetDamageElement", "element": "Pyro",
                "when": {"type": "CardVar", "token": 17, "cmp": "Eq", "value": 3}}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let summon = create(
            &mut duel,
            &catalog,
            Controller::A,
            CARD,
            Place::Summon { side: Side::Own },
        );
        let b = duel.active(Controller::B).unwrap();
        let blow = Effect::Damage {
            element: DamageElement::Of(Element::Anemo),
            amount: Value::Const(1),
            target: Target::OpponentActive,
        };

        run(&mut duel, &catalog, summon, blow.clone());
        let unset = duel.character(b).unwrap().aura.elements().to_vec();
        duel.cards
            .get_mut(&summon)
            .unwrap()
            .tokens
            .insert(TokenKey::SET_DAMAGE_ELEMENT, 3);
        run(&mut duel, &catalog, summon, blow);

        assert!(unset.is_empty());
        assert_eq!(duel.character(b).unwrap().aura.elements(), [Element::Pyro]);
    }

    #[test]
    fn an_element_shell_keeps_its_element_applied_and_takes_no_damage_of_it() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "ElementShell", "element": "Hydro"}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        hit_with(&mut duel, &catalog, DamageElement::Of(Element::Hydro), 3);
        let after_hydro = hp(&duel, a);
        hit_with(&mut duel, &catalog, DamageElement::Of(Element::Pyro), 1);

        assert_eq!(after_hydro, 10);
        assert!(duel.stats[1].reactions == 1);
        assert_eq!(duel.character(a).unwrap().aura.elements(), [Element::Hydro]);
    }

    #[test]
    fn a_summon_lessens_hits_on_the_active_character_by_spending_its_shield_token() {
        let catalog = holding(
            GcgCardType::Summon,
            r#""usage": {"count": 1, "token": 7},
                "modifiers": [{"type": "BeingHitDamageRevise", "delta": -1,
                "scope": "OwnActive", "spend": 7,
                "when": {"type": "CardVar", "token": 7, "cmp": "Gt", "value": 0}}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let frog = create(
            &mut duel,
            &catalog,
            Controller::A,
            CARD,
            Place::Summon { side: Side::Own },
        );

        hit_from_b(&mut duel, &catalog, Target::OpponentActive, 2);
        hit_from_b(&mut duel, &catalog, Target::OpponentActive, 2);

        assert_eq!(hp(&duel, a), 7);
        assert_eq!(duel.cards[&frog].tokens[&TokenKey::SHIELD], 0);
        assert_eq!(duel.cards[&frog].zone, Zone::Summon);
    }

    #[test]
    fn a_hit_lessened_with_usages_takes_that_many_and_the_card_leaves_once_they_run_out() {
        let catalog = holding(
            GcgCardType::Summon,
            r#""usage": {"count": 3}, "modifiers": [{"type": "BeingHitDamageRevise",
                "delta": -1, "scope": "OwnActive", "usages": 2}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let summon = Place::Summon { side: Side::Own };
        let shadow = create(&mut duel, &catalog, Controller::A, CARD, summon);

        hit_from_b(&mut duel, &catalog, Target::OpponentActive, 2);
        let left = duel.cards[&shadow].tokens[&TokenKey::LIFE];
        hit_from_b(&mut duel, &catalog, Target::OpponentActive, 2);

        assert_eq!((hp(&duel, a), left), (8, 1));
        assert_eq!(duel.cards[&shadow].zone, Zone::Removed);
    }

    #[test]
    fn a_hit_lessened_with_keep_usage_leaves_the_cards_usage_alone() {
        let catalog = holding(
            GcgCardType::Summon,
            r#""usage": {"count": 2}, "modifiers": [{"type": "BeingHitDamageRevise",
                "delta": -1, "scope": "OwnActive", "keep_usage": true}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let summon = Place::Summon { side: Side::Own };
        let box_summon = create(&mut duel, &catalog, Controller::A, CARD, summon);

        hit_from_b(&mut duel, &catalog, Target::OpponentActive, 2);

        assert_eq!(hp(&duel, a), 9);
        assert_eq!(duel.cards[&box_summon].tokens[&TokenKey::LIFE], 2);
    }

    #[test]
    fn target_aura_reads_the_elements_on_the_target_before_the_hit() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "DamageRevise", "delta": 2,
                "when": {"type": "TargetAura", "element": "Pyro"}}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let [a, b] = Controller::ALL.map(|side| duel.active(side).unwrap());
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let pyro = || Effect::Damage {
            element: DamageElement::Of(Element::Pyro),
            amount: Value::Const(3),
            target: Target::OpponentActive,
        };

        run(&mut duel, &catalog, a, pyro());
        let after_first = hp(&duel, b);
        run(&mut duel, &catalog, a, pyro());

        assert_eq!(after_first, 7);
        assert_eq!(hp(&duel, b), 2);
    }

    #[test]
    fn a_cost_revise_on_a_slot_takes_only_from_that_part_of_the_cost() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "SkillUseCostRevise", "delta": -1,
                "on": "Unaligned"}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let normal = catalog.skill(SkillId(11011)).unwrap().cost.clone().unwrap();
        let elemental = catalog.skill(SkillId(11012)).unwrap().cost.clone().unwrap();

        let cheaper = duel.skill_cost(&catalog, Controller::A, a, SkillId(11011), &normal);
        let same = duel.skill_cost(&catalog, Controller::A, a, SkillId(11012), &elemental);

        assert_eq!(
            cheaper.cost.0,
            [
                CostItem { kind: CostKind::Element(Element::Cryo), count: 1 },
                CostItem { kind: CostKind::Unaligned, count: 1 }
            ]
        );
        assert_eq!(same.cost, elemental);
        assert!(same.used.is_empty());
    }

    #[test]
    fn a_per_round_modifier_acts_once_a_round() {
        let catalog = holding(
            GcgCardType::OnStage,
            r#""per_round": 1, "modifiers": [{"type": "ChangeCharacterReviseCost",
                "delta": -1}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        give_omni(&mut duel, Controller::A, 1);

        duel.apply(&catalog, Controller::A, switch(&duel, 1, Vec::new()), T0)
            .unwrap();
        let (second, _) = duel.switch_cost(&catalog, Controller::A, None);
        pass_round(&catalog, &mut duel);
        let (next_round, _) = duel.switch_cost(&catalog, Controller::A, None);

        assert_eq!(second.cost.dice_count(), 1);
        assert_eq!(next_round.cost.dice_count(), 0);
    }

    #[test]
    fn extra_reroll_adds_a_reroll_to_each_dice_phase() {
        let catalog = holding(
            GcgCardType::Assist,
            r#""modifiers": [{"type": "ExtraReroll", "count": 1}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        create(
            &mut duel,
            &catalog,
            Controller::A,
            CARD,
            Place::Support { side: Side::Own },
        );

        let first = duel.current();
        duel.apply(&catalog, first, Operation::Pass, T0).unwrap();
        duel.apply(&catalog, first.other(), Operation::Pass, T0)
            .unwrap();

        assert!(matches!(
            duel.awaiting(),
            Awaiting::Reroll { left: [2, 1], .. }
        ));
    }

    #[test]
    fn a_switch_cost_revise_applies_only_while_its_condition_holds() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "ChangeCharacterReviseCost", "delta": 1,
                "when": {"type": "CurCharacterActive"}}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        create(
            &mut duel,
            &catalog,
            Controller::A,
            CARD,
            Place::Status { on: Target::Standby },
        );
        let (on_standby, _) = duel.switch_cost(&catalog, Controller::A, None);
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        let (on_active, _) = duel.switch_cost(&catalog, Controller::A, None);

        assert_eq!(on_standby.cost.dice_count(), 1);
        assert_eq!(on_active.cost.dice_count(), 2);
    }

    #[test]
    fn an_opponent_side_switch_cost_revise_taxes_only_the_other_sides_switches() {
        let catalog = holding(
            GcgCardType::Summon,
            r#""modifiers": [{"type": "ChangeCharacterReviseCost", "delta": 1, "side": "Opponent"}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let summons = Place::Summon { side: Side::Own };
        create(&mut duel, &catalog, Controller::A, CARD, summons);

        let (own, _) = duel.switch_cost(&catalog, Controller::A, None);
        let (theirs, _) = duel.switch_cost(&catalog, Controller::B, None);

        assert_eq!(own.cost.dice_count(), 1);
        assert_eq!(theirs.cost.dice_count(), 2);
    }

    fn physical_from_a(duel: &mut Duel, catalog: &CardCatalog, amount: i32) {
        let a = duel.active(Controller::A).unwrap();
        let effect = Effect::Damage {
            element: DamageElement::Physical,
            amount: Value::Const(amount),
            target: Target::OpponentActive,
        };
        run(duel, catalog, a, effect);
    }

    #[test]
    fn damage_multiply_acts_after_every_revise_and_keep_usage_takes_no_usage() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "DamageRevise", "delta": 1, "keep_usage": true},
                {"type": "DamageMultiply", "factor": 2}], "usage": {"count": 2}"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let b = duel.active(Controller::B).unwrap();
        let status = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        physical_from_a(&mut duel, &catalog, 1);

        assert_eq!(hp(&duel, b), 10 - 4);
        assert_eq!(duel.cards[&status].tokens[&TokenKey::LIFE], 1);
    }

    #[test]
    fn an_infusion_takes_no_usage() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "AttachPhysicDamageToElement", "element": "Pyro"}],
                "usage": {"count": 1}"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let b = duel.active(Controller::B).unwrap();
        let status = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        physical_from_a(&mut duel, &catalog, 1);

        assert_eq!(duel.character(b).unwrap().aura.elements(), [Element::Pyro]);
        assert_eq!(duel.cards[&status].tokens[&TokenKey::LIFE], 1);
    }

    #[test]
    fn a_quick_switch_needs_its_condition_and_a_switch_revise_reads_who_is_switched_to() {
        let catalog = holding(
            GcgCardType::OnStage,
            r#""modifiers": [{"type": "ChangeCharacterSetQuick",
                "when": {"type": "CardVar", "token": 100, "cmp": "Eq", "value": 1}},
                {"type": "ChangeCharacterReviseCost", "delta": -1,
                "when": {"type": "EventCharacterIs", "card": 1301}}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let status = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);

        let (to_hydro, slow) = duel.switch_cost(&catalog, Controller::A, Some(own[1]));
        let (to_pyro, _) = duel.switch_cost(&catalog, Controller::A, Some(own[2]));
        duel.cards
            .get_mut(&status)
            .unwrap()
            .tokens
            .insert(TokenKey(100), 1);
        let (_, quick) = duel.switch_cost(&catalog, Controller::A, Some(own[1]));

        assert_eq!((to_hydro.cost.dice_count(), slow), (1, false));
        assert_eq!(to_pyro.cost.dice_count(), 0);
        assert!(quick);
    }

    #[test]
    fn a_cost_revise_with_spend_takes_one_of_its_token_per_use() {
        let catalog = holding(
            GcgCardType::State,
            r#""usage": {"count": 2, "token": 16}, "modifiers": [
                {"type": "SkillUseCostRevise", "delta": -1, "spend": 16,
                    "when": {"type": "CardVar", "token": 16, "cmp": "Ge", "value": 1}},
                {"type": "SkillUseCostRevise", "delta": -1, "spend": 16,
                    "when": {"type": "CardVar", "token": 16, "cmp": "Ge", "value": 2}}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let status = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        let elemental = Operation::Attack { skill: SkillId(11012), dice: vec![0] };
        duel.apply(&catalog, Controller::A, elemental, T0).unwrap();

        assert_eq!(duel.cards[&status].tokens[&TokenKey::COUNTER], 0);
        assert_eq!(duel.cards[&status].zone, Zone::Modify);
    }

    #[test]
    fn cost_dice_reads_the_cost_being_revised_as_revised_so_far() {
        let catalog = holding(
            GcgCardType::Assist,
            r#""modifiers": [{"type": "PlayCardCostRevise", "delta": -1,
                "when": {"type": "CostDice", "cmp": "Ge", "value": 2}}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let support = Place::Support { side: Side::Own };
        create(&mut duel, &catalog, Controller::A, CARD, support);
        let card = duel.field(Controller::A).hand[0];
        let unaligned = |count| Cost(vec![CostItem { kind: CostKind::Unaligned, count }]);

        let two = duel.card_cost(&catalog, Controller::A, card, None, &unaligned(2));
        let one = duel.card_cost(&catalog, Controller::A, card, None, &unaligned(1));

        assert_eq!(two.cost, unaligned(1));
        assert_eq!(one.cost, unaligned(1));
    }

    #[test]
    fn play_card_cost_from_token_frees_a_card_the_token_can_pay_and_spends_it() {
        let weapon = TestCatalog::EVENT.0 + 1;
        let catalog = with_card(
            CardCatalog::for_tests().tags(weapon, &["GCG_TAG_WEAPON"]),
            CARD,
            GcgCardType::Assist,
            r#""usage": {"count": 1, "token": 16}, "modifiers": [{"type": "PlayCardCostFromToken",
                "token": 16, "when": {"type": "CurCardHasTag", "tag": "GCG_TAG_WEAPON"}}]"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let support = create(
            &mut duel,
            &catalog,
            Controller::A,
            CARD,
            Place::Support { side: Side::Own },
        );
        let hand = |duel: &mut Duel, id: u32| {
            let card = duel.add_card(CardId(id), Controller::A, Zone::Hand);
            duel.fields[0].hand.push(card);

            card
        };

        let other = hand(&mut duel, TestCatalog::EVENT.0);
        let tagged = hand(&mut duel, weapon);
        let cost = Cost(vec![CostItem { kind: CostKind::Unaligned, count: 1 }]);

        let other_cost = duel.card_cost(&catalog, Controller::A, other, None, &cost);
        let play = Operation::PlayCard {
            card: tagged,
            dice: Vec::new(),
            targets: Vec::new(),
            replace: None,
        };

        duel.apply(&catalog, Controller::A, play, T0).unwrap();

        assert_eq!(other_cost.cost.dice_count(), 1);
        assert_eq!(duel.cards[&support].tokens[&TokenKey::COUNTER], 0);
        assert!(duel.in_play(support));
    }

    #[test]
    fn being_hit_modifiers_read_the_amount_so_far_and_halving_takes_its_condition() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "BeingHitDamageRevise", "delta": -1,
                "when": {"type": "DamageAmount", "cmp": "Ge", "value": 3}},
                {"type": "BeingHitDamageReduceToHalf",
                "when": {"type": "CurDamageElement", "of": ["Physical"]}}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        hit_from_b(&mut duel, &catalog, Target::OpponentActive, 2);
        let after_two = hp(&duel, a);
        hit_from_b(&mut duel, &catalog, Target::OpponentActive, 5);

        assert_eq!(after_two, 10 - 1);
        assert_eq!(hp(&duel, a), 9 - 2);
    }

    #[test]
    fn a_revise_reads_the_reaction_its_hit_sets_off_and_an_infusion_its_condition() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "DamageRevise", "delta": 3,
                "when": {"type": "HitReactionIn", "skills": [101]}},
                {"type": "AttachPhysicDamageToElement", "element": "Cryo",
                "when": {"type": "CardVar", "token": 100, "cmp": "Eq", "value": 1}}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let b = duel.active(Controller::B).unwrap();
        let status = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        physical_from_a(&mut duel, &catalog, 1);
        let still_physical = duel.character(b).unwrap().aura.is_empty();
        let aura = &mut duel.character_mut(b).unwrap().aura;
        aura.apply(Element::Pyro, catalog.reactions(), &[101]);
        duel.cards
            .get_mut(&status)
            .unwrap()
            .tokens
            .insert(TokenKey(100), 1);
        physical_from_a(&mut duel, &catalog, 1);

        assert!(still_physical);
        assert_eq!(hp(&duel, b), 10 - 1 - (1 + 3) - 1);
    }

    #[test]
    fn fix_reroll_dice_can_fix_the_active_characters_element() {
        let catalog = holding(
            GcgCardType::Assist,
            r#""modifiers": [{"type": "FixRerollDice", "face": "ActiveElement"}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        create(
            &mut duel,
            &catalog,
            Controller::A,
            CARD,
            Place::Support { side: Side::Own },
        );

        assert_eq!(
            duel.fixed_faces(&catalog, Controller::A),
            [DieFace::Of(Element::Cryo)]
        );
    }

    #[test]
    fn a_cost_cut_keeping_its_usage_leaves_it_for_the_damage_bonus_of_the_same_card() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [
                {"type": "SkillUseCostRevise", "delta": -1, "keep_usage": true,
                    "on": {"Element": "Cryo"}, "when": {"type": "ChargedAttack"}},
                {"type": "DamageRevise", "delta": 1, "when": {"type": "ChargedAttack"}}],
                "usage": {"count": 1}"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        let status = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1] };
        duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        assert_eq!(duel.field(Controller::A).dice.len(), 6);
        assert_eq!(hp(&duel, b), 10 - 3);
        assert_eq!(duel.cards[&status].zone, Zone::Removed);
        assert_eq!(duel.character(a).unwrap().energy, 1);
    }

    #[test]
    fn no_energy_gain_keeps_a_skill_from_charging_while_its_condition_holds() {
        let catalog = holding(
            GcgCardType::Summon,
            r#""modifiers": [{"type": "NoEnergyGain",
                "when": {"type": "CurSkillHasTag", "tag": "Elemental"}}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let summon = Place::Summon { side: Side::Own };
        create(&mut duel, &catalog, Controller::A, CARD, summon);
        let a = duel.active(Controller::A).unwrap();
        let attack = |skill| Operation::Attack { skill: SkillId(skill), dice: vec![0, 1, 2] };

        duel.apply(&catalog, Controller::A, attack(11012), T0)
            .unwrap();
        let after_elemental = duel.character(a).unwrap().energy;
        duel.apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();
        duel.apply(&catalog, Controller::A, attack(11011), T0)
            .unwrap();

        assert_eq!(after_elemental, 0);
        assert_eq!(duel.character(a).unwrap().energy, 1);
    }

    #[test]
    fn a_skill_cost_cut_scoped_to_its_side_covers_every_own_character() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "SkillUseCostRevise", "delta": -1, "scope": "OwnSide"}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let standby = Place::Status { on: Target::Standby };
        create(&mut duel, &catalog, Controller::A, CARD, standby);
        let normal = catalog.skill(SkillId(11011)).unwrap().cost.clone().unwrap();

        let revised = duel.skill_cost(&catalog, Controller::A, a, SkillId(11011), &normal);

        assert_eq!(revised.cost.dice_count(), normal.dice_count() - 1);
    }

    fn heal(amount: i32) -> Effect {
        Effect::Heal {
            amount: Value::Const(amount),
            target: Target::Active,
            tag: None,
            lowest: false,
        }
    }

    #[test]
    fn negate_healing_takes_one_usage_per_hp_it_negates_and_leaves_when_used_up() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "NegateHealing"}], "usage": {"count": 3}"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let bond = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        set_hp(&mut duel, a, 4);

        run(&mut duel, &catalog, a, heal(2));
        let first = (hp(&duel, a), duel.cards[&bond].tokens[&TokenKey::LIFE]);
        run(&mut duel, &catalog, a, heal(3));

        assert_eq!(first, (4, 1));
        assert_eq!(hp(&duel, a), 6);
        assert_eq!(duel.cards[&bond].zone, Zone::Removed);
    }

    #[test]
    fn no_healing_blocks_heals_to_its_character_unless_its_condition_fails() {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "NoHealing", "when": {"type": "Not",
                "of": {"type": "CurSkillIn", "skills": [7]}}}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        set_hp(&mut duel, a, 4);

        run(&mut duel, &catalog, a, heal(2));
        let blocked = hp(&duel, a);
        let ctx = ScriptCtx::new(a, SkillId(7));
        duel.resolve(&catalog, vec![Action::Effect { ctx, effect: heal(2) }]);

        assert_eq!(blocked, 4);
        assert_eq!(hp(&duel, a), 6);
    }

    #[test]
    fn convert_healing_stacks_the_heal_onto_its_card_unless_its_condition_fails() {
        let bond = CARD + 1;
        let body = format!(
            r#""modifiers": [{{"type": "ConvertHealing", "card": {bond}, "when": {{"type": "Not",
                "of": {{"type": "CurSkillIn", "skills": [7]}}}}}}]"#
        );
        let catalog = with_card(
            with_card(CardCatalog::for_tests(), CARD, GcgCardType::State, &body),
            bond,
            GcgCardType::State,
            r#""usage": {"count": 1}"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        set_hp(&mut duel, a, 9);

        run(&mut duel, &catalog, a, heal(2));
        run(&mut duel, &catalog, a, heal(3));
        let converted = duel.character(a).unwrap().attachments.clone();
        let stacks = duel.cards[&converted[1]].tokens[&TokenKey::LIFE];
        let ctx = ScriptCtx::new(a, SkillId(7));
        duel.resolve(&catalog, vec![Action::Effect { ctx, effect: heal(2) }]);

        assert_eq!(converted.len(), 2);
        assert_eq!(duel.cards[&converted[1]].id, CardId(bond));
        assert_eq!(stacks, 5);
        assert_eq!(hp(&duel, a), 10);
    }
}
