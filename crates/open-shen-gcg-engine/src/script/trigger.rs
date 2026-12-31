use std::collections::BTreeSet;

use tracing::debug;

use crate::catalog::{CardCatalog, SkillTag};
use crate::damage::DamageElement;
use crate::dice::{Cost, CostKind, DieFace, Element};
use crate::ids::{CardGuid, CardId, Controller, SkillId, TokenKey};
use crate::phase::Phase;
use crate::resolve::Action;
use crate::script::{
    CardMark, CardTag, Condition, Count, Effect, EventValue, Modifier, Parity, Side, Trigger,
    TriggerPoint, Value,
};
use crate::state::{CharacterState, Duel, Life, Zone};

/// A card that makes its holder's Normal Attacks Plunging Attacks.
const FALL_ATTACK: &str = "GCG_TAG_FALL_ATTACK";

/// Something that happened, as the cards of `side` hear it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Event {
    pub(crate) point: TriggerPoint,
    pub(crate) side: Controller,
    /// The character it is about, and only that character's own cards hear it.
    pub(crate) character: Option<CardGuid>,
    /// The cur card: the card played, entering or leaving play.
    pub(crate) card: Option<CardGuid>,
    /// The cur skill.
    pub(crate) skill: Option<SkillId>,
    /// The element of the damage being revised.
    pub(crate) element: Option<DamageElement>,
    /// The character the damage being revised goes to.
    pub(crate) target: Option<CardGuid>,
    /// Only cards with a lower guid hear it: an `AfterSkill` skips what its skill created.
    pub(crate) created_before: Option<u32>,
    /// The damage being revised, as revised so far.
    pub(crate) amount: Option<u32>,
    /// The reaction skill the damage being revised sets off.
    pub(crate) reaction: Option<SkillId>,
    /// The elements on the damage's target before the hit.
    pub(crate) aura: Vec<Element>,
    /// The character a switch left.
    pub(crate) from: Option<CardGuid>,
    /// The character that dealt the damage taken.
    pub(crate) by: Option<CardGuid>,
    /// The character the card leaving play was attached to.
    pub(crate) holder: Option<CardGuid>,
    /// The mark a `Marked` event's card gained.
    pub(crate) mark: Option<CardMark>,
    /// The cards whose shields took some of the damage taken, or whose modifiers a switch used.
    pub(crate) decreased_by: Vec<CardGuid>,
    /// The skill whose effect switched or played a card for the side, not its own action.
    pub(crate) effect: Option<SkillId>,
    /// The zone a `Discard` event's card left.
    pub(crate) left: Option<Zone>,
}

impl Event {
    pub(crate) fn at(point: TriggerPoint, side: Controller) -> Self {
        Self {
            point,
            side,
            character: None,
            card: None,
            skill: None,
            element: None,
            target: None,
            created_before: None,
            amount: None,
            reaction: None,
            aura: Vec::new(),
            from: None,
            by: None,
            holder: None,
            mark: None,
            decreased_by: Vec::new(),
            effect: None,
            left: None,
        }
    }
}

/// Where a script runs: its card, the skill the script belongs to, what fired it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScriptCtx {
    pub(crate) this: CardGuid,
    pub(crate) skill: SkillId,
    pub(crate) event: Option<Event>,
    /// The result that set the script off, 0 for none.
    pub(crate) from_seq: u32,
    /// What the player chose for the played card, in order.
    pub(crate) targets: Vec<CardGuid>,
}

impl ScriptCtx {
    pub(crate) fn new(this: CardGuid, skill: SkillId) -> Self {
        Self {
            this,
            skill,
            event: None,
            from_seq: 0,
            targets: Vec::new(),
        }
    }
}

impl Duel {
    /// The cards on the board, `first`'s side then the other.
    pub(crate) fn board(&self, first: Controller) -> Vec<CardGuid> {
        let mut board = Vec::new();
        for side in [first, first.other()] {
            let field = &self.fields[side.index()];
            let active = self.active(side);
            if let Some(active) = active {
                self.push_character(&mut board, active);
            }

            board.extend(&field.combat_statuses);
            for character in &field.characters {
                if Some(*character) != active {
                    self.push_character(&mut board, *character);
                }
            }

            board.extend(&field.summons);
            board.extend(&field.supports);
        }

        board
    }

    /// A living character, then what is attached to it in the order it came.
    fn push_character(&self, board: &mut Vec<CardGuid>, character: CardGuid) {
        let Some(state) = self.character(character) else {
            return;
        };

        if state.life == Life::Alive {
            board.push(character);
            board.extend(&state.attachments);
        }
    }

    /// The skills of `card` that have a script, in its row's order.
    pub(crate) fn scripted_skills(&self, catalog: &CardCatalog, card: CardGuid) -> Vec<SkillId> {
        let id = self.cards[&card].id;
        let skills = match (catalog.character(id), catalog.card(id)) {
            (Some(character), _) => &character.skills,
            (None, Some(card)) => &card.skills,
            (None, None) => return Vec::new(),
        };

        skills
            .iter()
            .copied()
            .filter(|skill| catalog.script(*skill).is_some())
            .collect()
    }

    pub(crate) fn in_play(&self, card: CardGuid) -> bool {
        let Some(state) = self.cards.get(&card) else {
            return false;
        };
        match state.zone {
            Zone::Character => self.life(card) == Some(Life::Alive),
            Zone::Modify | Zone::Summon | Zone::Assist | Zone::OnStage => true,
            Zone::Deck | Zone::Hand | Zone::Removed => false,
        }
    }

    /// Every trigger on the board for `event`, in board order, then the hands' `in_hand` ones.
    pub(crate) fn collect(&self, catalog: &CardCatalog, event: &Event) -> Vec<Action> {
        // A trigger starts from the current controller, not the event's.
        let mut board = self.board(self.current);
        if let Some(card) = event.card.filter(|card| !board.contains(card)) {
            board.push(card);
        }

        let held = [event.side, event.side.other()]
            .into_iter()
            .flat_map(|side| self.fields[side.index()].hand.iter().copied());
        let listeners = board
            .into_iter()
            .map(|card| (card, false))
            .chain(held.map(|card| (card, true)));

        let mut actions = Vec::new();
        for (card, in_hand) in listeners {
            let fresh = event
                .created_before
                .is_some_and(|before| card.get() >= before);
            if fresh {
                continue;
            }

            for skill in self.scripted_skills(catalog, card) {
                let script = catalog
                    .script(skill)
                    .expect("scripted skills have a script");
                for (index, trigger) in script.triggers.iter().enumerate() {
                    if trigger.point == event.point
                        && trigger.in_hand == in_hand
                        && self.hears(card, event, trigger.either_side)
                    {
                        actions.push(Action::Trigger { card, skill, index, event: event.clone() });
                    }
                }
            }
        }

        actions
    }

    /// The End Phase triggers of `card`, as the End Phase would collect them now.
    pub(crate) fn end_phase_triggers(&self, catalog: &CardCatalog, card: CardGuid) -> Vec<Action> {
        let event = Event::at(TriggerPoint::EndPhase, self.owner(card));
        let mut actions = Vec::new();
        for skill in self.scripted_skills(catalog, card) {
            let script = catalog
                .script(skill)
                .expect("scripted skills have a script");
            for (index, trigger) in script.triggers.iter().enumerate() {
                if trigger.point == TriggerPoint::EndPhase {
                    actions.push(Action::Trigger { card, skill, index, event: event.clone() });
                }
            }
        }

        actions
    }

    /// Whether `card` hears `event`.
    ///
    /// `either_side` also lets it hear the other side's.
    fn hears(&self, card: CardGuid, event: &Event, either_side: bool) -> bool {
        if matches!(
            event.point,
            TriggerPoint::EnterPlay | TriggerPoint::LeavePlay
        ) {
            return event.card == Some(card);
        }

        if either_side {
            return true;
        }

        let state = &self.cards[&card];
        if state.owner != event.side {
            return false;
        }

        match (self.own_character(card), event.character) {
            (Some(mine), Some(about)) => mine == about,
            _ => true,
        }
    }

    /// The character `card` is attached to, or `card` itself when it is one.
    pub(crate) fn own_character(&self, card: CardGuid) -> Option<CardGuid> {
        let state = &self.cards[&card];

        state
            .attached_to
            .or_else(|| state.character.as_ref().map(|_| card))
    }

    /// The condition's "cur character": its own character, else the owner's active one.
    pub(crate) fn cur_character(&self, card: CardGuid) -> Option<CardGuid> {
        self.own_character(card)
            .or_else(|| self.active(self.owner(card)))
    }

    /// A `Draw` and an `AddHandCard` per card `who` kept past the first `before` of its hand.
    pub(crate) fn draw_events(&self, who: Controller, before: usize) -> Vec<Event> {
        let mut events = Vec::new();
        for card in &self.fields[who.index()].hand[before..] {
            for point in [TriggerPoint::Draw, TriggerPoint::AddHandCard] {
                events.push(Event { card: Some(*card), ..Event::at(point, who) });
            }
        }

        events
    }

    /// The first `WouldBeDefeated` trigger that holds now: `character`'s attachments', then the
    /// `either_side` ones of its owner's other cards in board order.
    pub(crate) fn defeat_guard(
        &self,
        catalog: &CardCatalog,
        character: CardGuid,
    ) -> Option<Action> {
        let owner = self.owner(character);
        let event = Event {
            character: Some(character),
            ..Event::at(TriggerPoint::WouldBeDefeated, owner)
        };

        let attachments = self.character(character)?.attachments.clone();
        let elsewhere: Vec<CardGuid> = self
            .board(owner)
            .into_iter()
            .filter(|card| self.owner(*card) == owner && !attachments.contains(card))
            .collect();

        attachments
            .into_iter()
            .find_map(|card| self.defeat_guard_of(catalog, card, &event, |_| true))
            .or_else(|| {
                elsewhere.into_iter().find_map(|card| {
                    self.defeat_guard_of(catalog, card, &event, |trigger| trigger.either_side)
                })
            })
    }

    fn defeat_guard_of(
        &self,
        catalog: &CardCatalog,
        card: CardGuid,
        event: &Event,
        heard: impl Fn(&Trigger) -> bool,
    ) -> Option<Action> {
        self.scripted_skills(catalog, card)
            .into_iter()
            .find_map(|skill| {
                let script = catalog.script(skill)?;
                let ctx = ScriptCtx {
                    event: Some(event.clone()),
                    ..ScriptCtx::new(card, skill)
                };
                let index = script.triggers.iter().position(|trigger| {
                    trigger.point == TriggerPoint::WouldBeDefeated
                        && heard(trigger)
                        && self.holds(catalog, &ctx, &trigger.when)
                })?;

                self.round_use_left(catalog, card, skill)
                    .then(|| Action::Trigger { card, skill, index, event: event.clone() })
            })
    }

    /// Whether the script of `skill` on `card` may still act this round.
    pub(crate) fn round_use_left(
        &self,
        catalog: &CardCatalog,
        card: CardGuid,
        skill: SkillId,
    ) -> bool {
        let Some(limit) = catalog.script(skill).and_then(|script| script.per_round) else {
            return true;
        };
        let used = self.cards[&card]
            .round_uses
            .get(&skill)
            .copied()
            .unwrap_or(0);

        used < limit
    }

    /// Counts one act of a script with a `per_round` limit.
    pub(crate) fn mark_round_use(&mut self, catalog: &CardCatalog, card: CardGuid, skill: SkillId) {
        let limited = catalog
            .script(skill)
            .is_some_and(|script| script.per_round.is_some());
        if !limited {
            return;
        }

        let uses = &mut self.cards.get_mut(&card).expect("in play").round_uses;
        *uses.entry(skill).or_default() += 1;
    }

    /// Runs one collected trigger: still in play (or leaving), its condition, then its effects.
    pub(crate) fn run_trigger(
        &mut self,
        catalog: &CardCatalog,
        card: CardGuid,
        skill: SkillId,
        index: usize,
        event: Event,
    ) -> Vec<Action> {
        let trigger = &catalog
            .script(skill)
            .expect("collected from a script")
            .triggers[index];
        let own_card = event.card == Some(card);
        let drawn = own_card && event.point == TriggerPoint::Draw;
        let discarded = own_card && event.point == TriggerPoint::Discard;
        let held = self.cards[&card].zone == Zone::Hand;
        let gone = match trigger.in_hand {
            true => !held,
            false => {
                event.point != TriggerPoint::LeavePlay
                    && !drawn
                    && !discarded
                    && !self.in_play(card)
            }
        };

        if gone {
            return Vec::new();
        }

        let ctx = ScriptCtx { event: Some(event), ..ScriptCtx::new(card, skill) };
        if !self.round_use_left(catalog, card, skill) || !self.holds(catalog, &ctx, &trigger.when) {
            return Vec::new();
        }

        self.mark_round_use(catalog, card, skill);

        let mut actions: Vec<Action> = trigger
            .then
            .iter()
            .map(|effect| Action::Effect { ctx: ctx.clone(), effect: effect.clone() })
            .collect();
        if trigger.consume > 0 {
            actions.push(Action::Consume { card, count: trigger.consume });
        }

        // Frames can't nest, and a card played for free can make a character use a skill too.
        let character_acts = trigger.then.iter().any(|effect| {
            matches!(
                effect,
                Effect::UseSkill { .. }
                    | Effect::UseNormalAttack { .. }
                    | Effect::PlayHighest { .. }
            )
        });
        // The client only animates a card between its `UseSkill` and `UseSkillEnd`.
        if !trigger.then.is_empty() && !character_acts && !self.skill_open && self.in_play(card) {
            self.open_skill(card, skill);
            actions.push(Action::CardSkillEnd { card, skill });
        }

        actions
    }

    pub(crate) fn holds(
        &self,
        catalog: &CardCatalog,
        ctx: &ScriptCtx,
        condition: &Condition,
    ) -> bool {
        let event = ctx.event.as_ref();
        let owner = self.owner(ctx.this);

        match condition {
            Condition::Always => true,
            Condition::All { of } => of.iter().all(|inner| self.holds(catalog, ctx, inner)),
            Condition::Any { of } => of.iter().any(|inner| self.holds(catalog, ctx, inner)),
            Condition::Not { of } => !self.holds(catalog, ctx, of),
            Condition::CurSkillHasTag { tag } => event
                .and_then(|event| event.skill)
                .and_then(|skill| catalog.skill(skill))
                .is_some_and(|def| def.tag == Some(*tag)),
            Condition::CurCharacterHp { cmp, value } => {
                let hp = self.cur_state(ctx.this).map(|state| state.hp);
                hp.is_some_and(|hp| cmp.holds(number(hp), self.value(catalog, ctx, *value)))
            }
            Condition::CurCharacterEnergy { cmp, value } => {
                let energy = self.cur_state(ctx.this).map(|state| state.energy);
                energy.is_some_and(|energy| {
                    cmp.holds(number(energy), self.value(catalog, ctx, *value))
                })
            }
            Condition::CurCardHasTag { tag } => event
                .and_then(|event| event.card)
                .and_then(|card| catalog.card(self.cards[&card].id))
                .is_some_and(|def| def.tags.contains(tag)),
            Condition::CheckParity { of, parity } => {
                let even = self.count_of(catalog, owner, *of).is_multiple_of(2);
                even == (*parity == Parity::Even)
            }
            Condition::CurRoundHasCharacterDie => self.fields[owner.index()].round_vars.defeats > 0,
            Condition::CurDamageElement { of } => event
                .and_then(|event| event.element)
                .is_some_and(|element| of.contains(&element)),
            Condition::DamageToOpponentActive => {
                event.and_then(|event| event.target).is_some_and(|target| {
                    let side = self.owner(target);
                    side != owner && self.active(side) == Some(target)
                })
            }
            Condition::SkillUsesThisRound { cmp, value, skill } => {
                let skill = skill
                    .or_else(|| event.and_then(|event| event.skill))
                    .unwrap_or(ctx.skill);
                let character = event
                    .and_then(|event| event.character)
                    .or_else(|| self.cur_character(ctx.this));
                let uses = character.map_or(0, |character| self.skill_uses(character, skill));

                cmp.holds(number(uses), self.value(catalog, ctx, *value))
            }
            Condition::CountOf { of, cmp, value, side } => {
                let whose = match side {
                    Side::Own => owner,
                    Side::Opponent => owner.other(),
                };
                let count = u32::try_from(self.count_of(catalog, whose, *of)).unwrap_or(u32::MAX);

                cmp.holds(number(count), self.value(catalog, ctx, *value))
            }
            Condition::CardVar { token, cmp, value } => {
                let held = self.cards[&ctx.this]
                    .tokens
                    .get(token)
                    .copied()
                    .unwrap_or(0);
                cmp.holds(held, self.value(catalog, ctx, *value))
            }
            Condition::CurSkillIn { skills } => event
                .and_then(|event| event.skill)
                .is_some_and(|skill| skills.contains(&skill)),
            Condition::CardInPlay { card, side } => {
                let side = match side {
                    Side::Own => owner,
                    Side::Opponent => owner.other(),
                };
                self.cards.values().any(|state| {
                    state.id == *card && state.owner == side && self.in_play(state.guid)
                })
            }
            Condition::TargetExists { target } => !self.targets(catalog, ctx, *target).is_empty(),
            Condition::CurCharacterActive => self
                .cur_character(ctx.this)
                .is_some_and(|character| self.active(self.owner(character)) == Some(character)),
            Condition::TargetHp { cmp, value } => {
                let hp = event
                    .and_then(|event| event.target)
                    .and_then(|target| self.character(target))
                    .map(|state| state.hp);
                hp.is_some_and(|hp| cmp.holds(number(hp), self.value(catalog, ctx, *value)))
            }
            Condition::TargetDefeated => event
                .and_then(|event| event.target)
                .is_some_and(|target| self.life(target) == Some(Life::Defeated)),
            Condition::DeckTagKinds { tags, cmp, value } => {
                let deck = &self.starting_decks[owner.index()];
                let kinds = tags
                    .iter()
                    .filter(|tag| deck.iter().any(|id| card_has(catalog, *id, tag)))
                    .count();

                cmp.holds(count(kinds), self.value(catalog, ctx, *value))
            }
            Condition::DeckTagCards { tag, cmp, value, distinct } => {
                let deck = &self.starting_decks[owner.index()];
                let tagged = deck.iter().filter(|id| card_has(catalog, **id, tag));
                let cards = match distinct {
                    true => tagged.collect::<BTreeSet<_>>().len(),
                    false => tagged.count(),
                };

                cmp.holds(count(cards), self.value(catalog, ctx, *value))
            }
            Condition::SkillDealt { of } => self.skill_hits.iter().any(|hit| of.contains(hit)),
            Condition::SkillReacted => !self.skill_reactions.is_empty(),
            Condition::CurCardKind { kind } => event
                .and_then(|event| event.card)
                .and_then(|card| catalog.card(self.cards[&card].id))
                .is_some_and(|def| def.kind == *kind),
            Condition::CostDice { cmp, value } => event
                .and_then(|event| event.amount)
                .is_some_and(|dice| cmp.holds(number(dice), self.value(catalog, ctx, *value))),
            Condition::HasAura { target, element } => self
                .targets(catalog, ctx, *target)
                .first()
                .and_then(|guid| self.character(*guid))
                .is_some_and(|state| state.aura.elements().contains(element)),
            Condition::SwitchedFrom { card } => event
                .and_then(|event| event.from)
                .is_some_and(|from| self.cards[&from].id == *card),
            Condition::TargetAura { element } => {
                event.is_some_and(|event| event.aura.contains(element))
            }
            Condition::CurCardPlayedBefore => {
                event.and_then(|event| event.card).is_some_and(|card| {
                    self.fields[owner.index()]
                        .played
                        .contains_key(&self.cards[&card].id)
                })
            }
            Condition::CurCardIs { card } => event
                .and_then(|event| event.card)
                .is_some_and(|guid| self.cards[&guid].id == *card),
            Condition::Tuned => event
                .is_some_and(|event| event.point == TriggerPoint::Discard && event.skill.is_none()),
            Condition::FromHand => event.is_some_and(|event| event.left == Some(Zone::Hand)),
            Condition::PlayerAction => event.is_some_and(|event| event.effect.is_none()),
            Condition::CurCardIsThis => event.is_some_and(|event| event.card == Some(ctx.this)),
            Condition::MarkIn { marks } => event
                .and_then(|event| event.mark)
                .is_some_and(|mark| marks.contains(&mark)),
            Condition::SkillReactionIn { skills } => self
                .skill_reactions
                .iter()
                .any(|reaction| skills.contains(reaction)),
            Condition::SkillUsesThisMatch { cmp, value } => {
                let skill = event.and_then(|event| event.skill).unwrap_or(ctx.skill);
                let character = event
                    .and_then(|event| event.character)
                    .or_else(|| self.cur_character(ctx.this));
                let uses = character.map_or(0, |character| {
                    self.match_skill_uses
                        .get(&(character, skill))
                        .copied()
                        .unwrap_or(0)
                });

                cmp.holds(number(uses), self.value(catalog, ctx, *value))
            }
            Condition::EventOnSide { side } => {
                let wanted = match side {
                    Side::Own => owner,
                    Side::Opponent => owner.other(),
                };
                event.is_some_and(|event| {
                    let side = event
                        .character
                        .map_or(event.side, |character| self.owner(character));
                    side == wanted
                })
            }
            Condition::DamageAmount { cmp, value } => event
                .and_then(|event| event.amount)
                .is_some_and(|amount| cmp.holds(number(amount), self.value(catalog, ctx, *value))),
            Condition::HitReactionIn { skills } => event
                .and_then(|event| event.reaction)
                .is_some_and(|reaction| skills.contains(&reaction)),
            Condition::CurCharacterHasTag { tag } => self
                .cur_character(ctx.this)
                .and_then(|character| catalog.character(self.cards[&character].id))
                .is_some_and(|def| def.tags.contains(tag)),
            Condition::CurCardNotInStartingDeck { side } => {
                let whose = match side {
                    Side::Own => owner,
                    Side::Opponent => owner.other(),
                };
                event.and_then(|event| event.card).is_some_and(|card| {
                    !self.starting_decks[whose.index()].contains(&self.cards[&card].id)
                })
            }
            Condition::DamagedByTag { tag } => event
                .and_then(|event| event.by)
                .and_then(|character| catalog.character(self.cards[&character].id))
                .is_some_and(|def| def.tags.contains(tag)),
            Condition::CharactersWithTag { tag, cmp, value } => {
                let tagged = self.fields[owner.index()]
                    .characters
                    .iter()
                    .filter_map(|guid| catalog.character(self.cards[guid].id))
                    .filter(|def| def.tags.contains(tag))
                    .count();
                cmp.holds(count(tagged), self.value(catalog, ctx, *value))
            }
            Condition::AttachmentVar { card, token, cmp, value } => {
                let held = self
                    .cur_state(ctx.this)
                    .and_then(|state| {
                        state
                            .attachments
                            .iter()
                            .find(|guid| self.cards[*guid].id == *card)
                    })
                    .and_then(|guid| self.cards[guid].tokens.get(token).copied())
                    .unwrap_or(0);
                cmp.holds(held, self.value(catalog, ctx, *value))
            }
            Condition::EventCharacterIs { card } => event
                .and_then(|event| event.character)
                .is_some_and(|character| self.cards[&character].id == *card),
            Condition::EventByCharacter => event
                .and_then(|event| event.character)
                .is_some_and(|character| self.cards[&character].character.is_some()),
            Condition::HandCards { tags, cmp, value } => {
                let held = self.fields[owner.index()].hand.iter().filter(|guid| {
                    let id = self.cards[*guid].id;
                    tags.iter().any(|tag| card_has(catalog, id, tag))
                });
                cmp.holds(count(held.count()), self.value(catalog, ctx, *value))
            }
            Condition::Marked { mark } => self.cards[&ctx.this].marks.contains_key(mark),
            Condition::EventAboutHolder => {
                let holder = self.cards[&ctx.this].attached_to;
                holder.is_some() && event.and_then(|event| event.character) == holder
            }
            Condition::Shielded { target } => self
                .targets(catalog, ctx, *target)
                .first()
                .is_some_and(|character| self.shielded(catalog, *character)),
            Condition::EventCharacterHasTag { tag } => event
                .and_then(|event| event.character)
                .and_then(|character| catalog.character(self.cards[&character].id))
                .is_some_and(|def| def.tags.contains(tag)),
            Condition::Acting => self.phase == Phase::Main && self.current == owner,
            Condition::DecreasedByThis => {
                event.is_some_and(|event| event.decreased_by.contains(&ctx.this))
            }
            Condition::DamageToOpponent => event
                .and_then(|event| event.target)
                .is_some_and(|target| self.owner(target) != owner),
            Condition::SwitchedFromHolder => {
                let holder = self.cards[&ctx.this].attached_to;
                holder.is_some() && event.and_then(|event| event.from) == holder
            }
            Condition::HandOutsideStartingDeck => {
                let deck = &self.starting_decks[owner.index()];
                self.fields[owner.index()]
                    .hand
                    .iter()
                    .any(|guid| !deck.contains(&self.cards[guid].id))
            }
            Condition::PlayedWithTag { tag, cmp, value } => {
                let played = &self.fields[owner.index()].played;
                let tagged: u32 = played
                    .iter()
                    .filter(|(id, _)| card_has(catalog, **id, tag))
                    .map(|(_, times)| *times)
                    .sum();

                cmp.holds(number(tagged), self.value(catalog, ctx, *value))
            }
            Condition::TargetHoldsTag { target, tag } => self
                .targets(catalog, ctx, *target)
                .first()
                .and_then(|character| self.character(*character))
                .is_some_and(|state| {
                    state
                        .attachments
                        .iter()
                        .any(|card| card_has(catalog, self.cards[card].id, tag))
                }),
            Condition::CharacterIs { target, card } => self
                .targets(catalog, ctx, *target)
                .first()
                .is_some_and(|character| self.cards[character].id == *card),
            Condition::AnyCharacterHp { cmp, value } => {
                let value = self.value(catalog, ctx, *value);
                self.fields[owner.index()].characters.iter().any(|guid| {
                    self.character(*guid).is_some_and(|state| {
                        state.life == Life::Alive && cmp.holds(number(state.hp), value)
                    })
                })
            }
            Condition::HandMatching { filter, cmp, value } => {
                let held = self.fields[owner.index()]
                    .hand
                    .iter()
                    .filter(|guid| self.fits(catalog, **guid, filter));
                cmp.holds(count(held.count()), self.value(catalog, ctx, *value))
            }
            Condition::CardInHand { card } => self.fields[owner.index()]
                .hand
                .iter()
                .any(|guid| self.cards[guid].id == *card),
            Condition::ChargedAttack => {
                let normal = event
                    .and_then(|event| event.skill)
                    .and_then(|skill| catalog.skill(skill))
                    .is_some_and(|def| def.tag == Some(SkillTag::Normal));
                let side = event
                    .and_then(|event| event.character)
                    .map_or(owner, |character| self.owner(character));
                let dice = self
                    .attack_dice
                    .unwrap_or_else(|| self.fields[side.index()].dice.len());

                normal && dice.is_multiple_of(2)
            }
            Condition::CurSkillDice { cmp, value } => {
                let dice = event
                    .and_then(|event| event.skill)
                    .and_then(|skill| catalog.skill(skill)?.cost.as_ref())
                    .map_or(0, Cost::dice_count);
                cmp.holds(count(dice), self.value(catalog, ctx, *value))
            }
            Condition::Passed { side } => {
                let whose = match side {
                    Side::Own => owner,
                    Side::Opponent => owner.other(),
                };
                self.fields[whose.index()].passed
            }
            Condition::CurSkillCost { cmp, value } => {
                let total: u32 = event
                    .and_then(|event| event.skill)
                    .and_then(|skill| catalog.skill(skill)?.cost.as_ref())
                    .map_or(0, |cost| {
                        cost.0
                            .iter()
                            .filter(|item| item.kind != CostKind::Legend)
                            .map(|item| u32::from(item.count))
                            .sum()
                    });
                cmp.holds(number(total), self.value(catalog, ctx, *value))
            }
            Condition::InPlayVar { card, token, cmp, value } => {
                let held = self
                    .cards
                    .values()
                    .find(|state| {
                        state.id == *card && state.owner == owner && self.in_play(state.guid)
                    })
                    .and_then(|state| state.tokens.get(token).copied())
                    .unwrap_or(0);
                cmp.holds(held, self.value(catalog, ctx, *value))
            }
            Condition::HitReacted => event.is_some_and(|event| event.reaction.is_some()),
            Condition::PlungingAttack => {
                let normal = event
                    .map_or(Some(ctx.skill), |event| event.skill)
                    .and_then(|skill| catalog.skill(skill))
                    .is_some_and(|def| def.tag == Some(SkillTag::Normal));
                let character = event
                    .and_then(|event| event.character)
                    .or_else(|| self.cur_character(ctx.this));
                let falling = |character: CardGuid| {
                    self.character(character).is_some_and(|state| {
                        state.attachments.iter().any(|card| {
                            catalog
                                .card(self.cards[card].id)
                                .is_some_and(|def| def.tags.iter().any(|tag| tag.0 == FALL_ATTACK))
                        })
                    })
                };

                character.is_some_and(|character| {
                    let field = &self.fields[self.owner(character).index()];
                    let switched_in = field.round_vars.switched_in.contains(&character);

                    (normal && switched_in) || falling(character)
                })
            }
            Condition::CurCardCost { cmp, value } => {
                let dice = event
                    .and_then(|event| event.card)
                    .and_then(|card| catalog.card(self.cards[&card].id)?.cost.as_ref())
                    .map_or(0, Cost::dice_count);
                cmp.holds(count(dice), self.value(catalog, ctx, *value))
            }
            Condition::CharactersHolding { tag, cmp, value } => {
                let holding = self.fields[owner.index()]
                    .characters
                    .iter()
                    .filter_map(|guid| self.character(*guid))
                    .filter(|state| state.life == Life::Alive)
                    .filter(|state| {
                        state
                            .attachments
                            .iter()
                            .any(|card| card_has(catalog, self.cards[card].id, tag))
                    })
                    .count();
                cmp.holds(count(holding), self.value(catalog, ctx, *value))
            }
            Condition::CharacterHp { target, cmp, value } => {
                let hp = self
                    .living(catalog, ctx, *target)
                    .first()
                    .and_then(|guid| self.character(*guid))
                    .map(|state| state.hp);
                hp.is_some_and(|hp| cmp.holds(number(hp), self.value(catalog, ctx, *value)))
            }
            Condition::CharacterEnergy { target, cmp, value } => {
                let energy = self
                    .living(catalog, ctx, *target)
                    .first()
                    .and_then(|guid| self.character(*guid))
                    .map(|state| state.energy);
                energy.is_some_and(|energy| {
                    cmp.holds(number(energy), self.value(catalog, ctx, *value))
                })
            }
            Condition::Compare { value, cmp, than } => cmp.holds(
                self.value(catalog, ctx, *value),
                self.value(catalog, ctx, *than),
            ),
            Condition::DamagedBy { cards } => event
                .and_then(|event| event.by.or(event.character))
                .is_some_and(|dealer| cards.contains(&self.cards[&dealer].id)),
            Condition::CurCharacterElement { element } => self
                .cur_character(ctx.this)
                .and_then(|character| self.character_element(character))
                .is_some_and(|own| own == *element),
            Condition::EventBySummon => event
                .and_then(|event| event.character)
                .is_some_and(|character| self.cards[&character].zone == Zone::Summon),
            Condition::Active { target } => self
                .living(catalog, ctx, *target)
                .first()
                .is_some_and(|character| self.active(self.owner(*character)) == Some(*character)),
            Condition::Hurt { target } => self
                .targets(catalog, ctx, *target)
                .first()
                .and_then(|guid| self.character(*guid))
                .is_some_and(|state| state.hp < state.max_hp),
            Condition::TargetHolds { target, card } => {
                let holder = self.targets(catalog, ctx, *target).into_iter().next();
                holder
                    .and_then(|holder| self.character(holder))
                    .is_some_and(|state| {
                        state
                            .attachments
                            .iter()
                            .any(|guid| self.cards[guid].id == *card)
                    })
            }
        }
    }

    fn count_of(&self, catalog: &CardCatalog, owner: Controller, of: Count) -> usize {
        let field = &self.fields[owner.index()];
        match of {
            Count::Round => self.round as usize,
            Count::Dice => field.dice.len(),
            Count::Hand => field.hand.len(),
            Count::Summons => field.summons.len(),
            Count::Plays => field.round_vars.plays as usize,
            Count::DiceKinds => {
                let faces: BTreeSet<DieFace> = field.dice.faces().iter().copied().collect();
                faces.len()
            }
            Count::SupportsDiscarded => field.supports_discarded as usize,
            Count::Supports => field.supports.len(),
            Count::Discards => field.round_vars.discards as usize,
            Count::SkillDamage => self.skill_damage as usize,
            Count::Defeated => field
                .characters
                .iter()
                .filter(|guid| self.life(**guid) == Some(Life::Defeated))
                .count(),
            Count::HandMarkKinds => {
                let mut kinds: BTreeSet<Option<CardMark>> = BTreeSet::new();
                for card in field.hand.iter().map(|guid| &self.cards[guid]) {
                    kinds.extend(card.marks.keys().copied().map(Some));
                    if card.invalidated {
                        kinds.insert(None);
                    }
                }

                kinds.len()
            }
            Count::ElementKinds => {
                let elements: BTreeSet<Element> = field
                    .characters
                    .iter()
                    .filter_map(|guid| self.character_element(*guid))
                    .collect();
                elements.len()
            }
            Count::EquippedCost => field
                .characters
                .iter()
                .filter_map(|guid| self.character(*guid))
                .flat_map(|state| &state.attachments)
                .filter_map(|card| catalog.card(self.cards[card].id)?.cost.as_ref())
                .map(Cost::dice_count)
                .sum(),
        }
    }

    /// Uses of `skill` by `character` this round.
    pub(crate) fn skill_uses(&self, character: CardGuid, skill: SkillId) -> u32 {
        let field = &self.fields[self.owner(character).index()];
        field
            .round_vars
            .skill_uses
            .get(&(character, skill))
            .copied()
            .unwrap_or(0)
    }

    /// Skills `character` used this round, under any card it was.
    pub(crate) fn skills_used(&self, character: CardGuid) -> usize {
        let uses = &self.field(self.owner(character)).round_vars.skill_uses;

        uses.iter()
            .filter(|((user, _), _)| *user == character)
            .map(|(_, count)| *count as usize)
            .sum()
    }

    /// Whether a hit on `character` meets shield points first, as `Duel::deal` absorbs them.
    fn shielded(&self, catalog: &CardCatalog, character: CardGuid) -> bool {
        let Some(state) = self.character(character) else {
            return false;
        };

        let owner = self.owner(character);
        let combat: &[CardGuid] = if self.active(owner) == Some(character) {
            &self.fields[owner.index()].combat_statuses
        } else {
            &[]
        };

        state
            .attachments
            .iter()
            .chain(combat)
            .any(|card| self.holds_shield(catalog, *card))
    }

    /// `card` holds an `AddShield` with points and no per-hit limit.
    ///
    /// A limited one is a reduction.
    pub(crate) fn holds_shield(&self, catalog: &CardCatalog, card: CardGuid) -> bool {
        let tokens = &self.cards[&card].tokens;
        let has_points = |token: &TokenKey| tokens.get(token).is_some_and(|points| *points > 0);

        self.scripted_skills(catalog, card)
            .into_iter()
            .filter_map(|skill| catalog.script(skill))
            .flat_map(|script| &script.modifiers)
            .any(|modifier| match modifier {
                Modifier::AddShield { token, limit_one_times: 0, .. } => has_points(token),
                _ => false,
            })
    }

    fn cur_state(&self, card: CardGuid) -> Option<&CharacterState> {
        self.character(self.cur_character(card)?)
    }

    /// A missing declared file or key reads 0.
    pub(crate) fn value(&self, catalog: &CardCatalog, ctx: &ScriptCtx, value: Value) -> i32 {
        match value {
            Value::Const(number) => number,
            Value::Declared { declared } => {
                let found = catalog
                    .declared(ctx.skill)
                    .and_then(|values| values.get(declared));
                found.unwrap_or_else(|| {
                    debug!(
                        "skill {:?} declares no value {declared}; reading 0",
                        ctx.skill
                    );
                    0
                })
            }
            Value::Count { count: of, of: side } => {
                let owner = self.owner(ctx.this);
                let whose = match side {
                    Side::Own => owner,
                    Side::Opponent => owner.other(),
                };

                count(self.count_of(catalog, whose, of))
            }
            Value::Event { event: EventValue::Amount } => ctx
                .event
                .as_ref()
                .and_then(|event| event.amount)
                .map_or(0, number),
            Value::Event { event: EventValue::Card } => ctx
                .event
                .as_ref()
                .and_then(|event| event.card)
                .map_or(0, |card| number(self.cards[&card].id.0)),
            Value::Event { event: EventValue::CardCost } => ctx
                .event
                .as_ref()
                .and_then(|event| event.card)
                .map_or(0, |card| {
                    i32::try_from(self.current_dice(catalog, card)).unwrap_or(i32::MAX)
                }),
            Value::Attached { attached, token, target } => {
                let holder = self.targets(catalog, ctx, target).into_iter().next();
                let attachment =
                    holder
                        .and_then(|holder| self.character(holder))
                        .and_then(|state| {
                            state
                                .attachments
                                .iter()
                                .find(|guid| self.cards[*guid].id == attached)
                        });

                attachment
                    .and_then(|guid| self.cards[guid].tokens.get(&token).copied())
                    .unwrap_or(0)
            }
            Value::Card { card, token } => self
                .targets(catalog, ctx, card)
                .first()
                .and_then(|guid| self.cards[guid].tokens.get(&token).copied())
                .unwrap_or(0),
            Value::InPlay { in_play, token, side, per } => {
                let owner = self.owner(ctx.this);
                let whose = match side {
                    Side::Own => owner,
                    Side::Opponent => owner.other(),
                };

                let first = self.cards.values().find(|card| {
                    card.owner == whose && card.id == in_play && self.in_play(card.guid)
                });

                let held = first
                    .and_then(|card| card.tokens.get(&token).copied())
                    .unwrap_or(0);

                held / per.max(1)
            }
            Value::Mastery { mastery, every } => {
                let reacting = self.cur_character(ctx.this).unwrap_or(ctx.this);
                let held = self.mastery_of(catalog, self.owner(reacting));
                let raised = held / every.max(1);

                mastery.saturating_mul(raised.saturating_add(1))
            }
            Value::Var { token } => self
                .cards
                .get(&ctx.this)
                .and_then(|card| card.tokens.get(&token))
                .copied()
                .unwrap_or(0),
        }
    }
}

fn number(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn count(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn card_has(catalog: &CardCatalog, card: CardId, tag: &CardTag) -> bool {
    catalog.card(card).is_some_and(|def| def.tags.contains(tag))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::GcgCardType;

    use super::*;
    use crate::catalog::SkillTag;
    use crate::damage::Damage;
    use crate::dice::Dice;
    use crate::dice::{DieFace, Element};
    use crate::ids::{CardId, TokenKey};
    use crate::ops::Operation;
    use crate::phase::Awaiting;
    use crate::script::{CardTag, Cmp, DiceGen, Effect, Place, Side, SwitchTo, Target, Value};
    use crate::testing::{
        T0, TestCatalog, create, give_omni, in_main, msgs, pass_round, run, set_hp, with_card,
    };
    use crate::view::output::{ActionKind, Msg, Pack};

    const CARD: u32 = 900_001;
    const OTHER: u32 = 900_002;
    const STAT: TokenKey = TokenKey(100);
    const ON_CHARACTER: Place = Place::Status { on: Target::Character };
    const COMBAT: Place = Place::CombatStatus { side: Side::Own };

    /// A trigger at `point` that adds 1 to token 100 of its card.
    fn counting(point: &str) -> String {
        format!(
            r#""triggers": [{{"point": "{point}", "then": [{{"type": "ChangeCardVar",
                "token": 100, "op": "Add", "value": 1}}]}}]"#
        )
    }

    fn holding(card_type: GcgCardType, body: &str) -> CardCatalog {
        with_card(CardCatalog::for_tests(), CARD, card_type, body).build()
    }

    fn count(duel: &Duel, card: CardGuid) -> i32 {
        duel.cards[&card].tokens.get(&STAT).copied().unwrap_or(0)
    }

    /// A combat status of `A` and a context on it for `event`.
    fn ctx_on_status(event: Event) -> (CardCatalog, Duel, ScriptCtx) {
        let food = TestCatalog::EVENT.0 + 4;
        let catalog = with_card(
            CardCatalog::for_tests().tags(food, &["GCG_TAG_FOOD"]),
            CARD,
            GcgCardType::OnStage,
            "",
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let status = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let ctx = ScriptCtx {
            event: Some(event),
            ..ScriptCtx::new(status, SkillId(0))
        };

        (catalog, duel, ctx)
    }

    fn any_event() -> Event {
        Event::at(TriggerPoint::AfterPlayCard, Controller::A)
    }

    #[test]
    fn always_holds() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());

        assert!(duel.holds(&catalog, &ctx, &Condition::Always));
    }

    #[test]
    fn all_holds_only_when_every_inner_condition_does() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());
        let never = Condition::Not { of: Box::new(Condition::Always) };

        let both = Condition::All { of: vec![Condition::Always, Condition::Always] };
        let one = Condition::All { of: vec![Condition::Always, never] };

        assert!(duel.holds(&catalog, &ctx, &both));
        assert!(!duel.holds(&catalog, &ctx, &one));
    }

    #[test]
    fn any_holds_when_one_inner_condition_does() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());
        let never = || Condition::Not { of: Box::new(Condition::Always) };

        let one = Condition::Any { of: vec![never(), Condition::Always] };
        let none = Condition::Any { of: vec![never(), never()] };

        assert!(duel.holds(&catalog, &ctx, &one));
        assert!(!duel.holds(&catalog, &ctx, &none));
    }

    #[test]
    fn not_inverts_its_condition() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());

        let never = Condition::Not { of: Box::new(Condition::Always) };

        assert!(!duel.holds(&catalog, &ctx, &never));
    }

    #[test]
    fn cur_damage_element_reads_the_damage_being_revised() {
        let pyro = DamageElement::Of(Element::Pyro);
        let event = Event { element: Some(pyro), ..any_event() };
        let (catalog, duel, ctx) = ctx_on_status(event);
        let (_, _, without) = ctx_on_status(any_event());
        let of = |of: &[DamageElement]| Condition::CurDamageElement { of: of.to_vec() };

        assert!(duel.holds(&catalog, &ctx, &of(&[DamageElement::Physical, pyro])));
        assert!(!duel.holds(&catalog, &ctx, &of(&[DamageElement::Physical])));
        assert!(!duel.holds(&catalog, &without, &of(&[pyro])));
    }

    #[test]
    fn damage_to_opponent_active_needs_the_opposing_active_character_as_target() {
        let (catalog, duel, _) = ctx_on_status(any_event());
        let foes = duel.field(Controller::B).characters.clone();
        let own = duel.active(Controller::A).unwrap();
        let status = duel.field(Controller::A).combat_statuses[0];
        let to = |target| ScriptCtx {
            event: Some(Event { target: Some(target), ..any_event() }),
            ..ScriptCtx::new(status, SkillId(0))
        };
        let holds = |target| duel.holds(&catalog, &to(target), &Condition::DamageToOpponentActive);

        assert!(holds(foes[0]));
        assert!(!holds(foes[1]));
        assert!(!holds(own));
    }

    #[test]
    fn cur_skill_has_tag_reads_the_events_skill() {
        let event = Event { skill: Some(SkillId(11011)), ..any_event() };
        let (catalog, duel, ctx) = ctx_on_status(event);
        let tagged = |tag| Condition::CurSkillHasTag { tag };

        assert!(duel.holds(&catalog, &ctx, &tagged(SkillTag::Normal)));
        assert!(!duel.holds(&catalog, &ctx, &tagged(SkillTag::Burst)));
    }

    #[test]
    fn cur_character_hp_reads_the_owners_active_character_for_a_combat_status() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let a = duel.active(Controller::A).unwrap();
        set_hp(&mut duel, a, 4);
        let hp = |cmp, value| Condition::CurCharacterHp { cmp, value: Value::Const(value) };

        assert!(duel.holds(&catalog, &ctx, &hp(Cmp::Le, 5)));
        assert!(!duel.holds(&catalog, &ctx, &hp(Cmp::Gt, 5)));
    }

    #[test]
    fn cur_character_energy_compares_the_characters_energy() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let a = duel.active(Controller::A).unwrap();
        duel.character_mut(a).unwrap().energy = 2;
        let energy = |cmp, value| Condition::CurCharacterEnergy { cmp, value: Value::Const(value) };

        assert!(duel.holds(&catalog, &ctx, &energy(Cmp::Eq, 2)));
        assert!(!duel.holds(&catalog, &ctx, &energy(Cmp::Lt, 2)));
    }

    #[test]
    fn cur_character_element_reads_the_cur_characters_element() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());
        let a = duel.active(Controller::A).unwrap();
        let own = duel.character_element(a).unwrap();
        let other = Element::ALL
            .into_iter()
            .find(|element| *element != own)
            .unwrap();
        let of = |element| Condition::CurCharacterElement { element };

        assert!(duel.holds(&catalog, &ctx, &of(own)));
        assert!(!duel.holds(&catalog, &ctx, &of(other)));
    }

    #[test]
    fn cur_card_has_tag_reads_the_events_card() {
        let (catalog, mut duel, mut ctx) = ctx_on_status(any_event());
        let food = duel.add_card(CardId(TestCatalog::EVENT.0 + 4), Controller::A, Zone::Hand);
        let plain = duel.add_card(TestCatalog::EVENT, Controller::A, Zone::Hand);
        let tagged = Condition::CurCardHasTag { tag: CardTag("GCG_TAG_FOOD".into()) };

        ctx.event.as_mut().unwrap().card = Some(food);
        let on_food = duel.holds(&catalog, &ctx, &tagged);
        ctx.event.as_mut().unwrap().card = Some(plain);

        assert!(on_food);
        assert!(!duel.holds(&catalog, &ctx, &tagged));
    }

    #[test]
    fn check_parity_reads_the_round_the_owners_dice_and_hand() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        give_omni(&mut duel, Controller::A, 2);
        let parity = |of, parity| Condition::CheckParity { of, parity };

        assert!(duel.holds(&catalog, &ctx, &parity(Count::Round, Parity::Odd)));
        assert!(duel.holds(&catalog, &ctx, &parity(Count::Dice, Parity::Even)));
        assert!(duel.holds(&catalog, &ctx, &parity(Count::Hand, Parity::Odd)));
        assert!(!duel.holds(&catalog, &ctx, &parity(Count::Hand, Parity::Even)));
    }

    #[test]
    fn cur_round_has_character_die_counts_the_owners_defeats_this_round() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let died = Condition::CurRoundHasCharacterDie;

        let before = duel.holds(&catalog, &ctx, &died);
        duel.fields[0].round_vars.defeats = 1;

        assert!(!before);
        assert!(duel.holds(&catalog, &ctx, &died));
    }

    #[test]
    fn a_declared_value_reads_the_skills_file_and_a_missing_key_reads_zero() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            CARD,
            GcgCardType::OnStage,
            r#""usage": {"count": {"declared": -2060930438}}"#,
        )
        .declared("Test_900001", &[(-2_060_930_438, 3), (7, 9)])
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let status = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let ctx = ScriptCtx::new(status, SkillId(CARD * 10));
        let other = ScriptCtx::new(status, SkillId(0));

        let missing = duel.value(&catalog, &ctx, Value::Declared { declared: 8 });
        let elsewhere = duel.value(&catalog, &other, Value::Declared { declared: 7 });

        assert_eq!(duel.cards[&status].tokens[&TokenKey::LIFE], 3);
        assert_eq!(
            duel.value(&catalog, &ctx, Value::Declared { declared: 7 }),
            9
        );
        assert_eq!((missing, elsewhere), (0, 0));
    }

    #[test]
    fn board_order_is_active_character_combat_statuses_then_the_bench() {
        let catalog = with_card(
            with_card(CardCatalog::for_tests(), CARD, GcgCardType::Modify, ""),
            OTHER,
            GcgCardType::State,
            "",
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let equipment = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let status = create(&mut duel, &catalog, Controller::A, OTHER, ON_CHARACTER);
        let combat = create(&mut duel, &catalog, Controller::A, OTHER, COMBAT);
        let own = duel.field(Controller::A).characters.clone();
        let foes = duel.field(Controller::B).characters.clone();

        let board = duel.board(Controller::B);

        assert_eq!(board[..3], foes);
        assert_eq!(
            board[3..],
            [own[0], equipment, status, combat, own[1], own[2]]
        );
    }

    #[test]
    fn triggers_collect_from_the_current_sides_cards_first_whoever_the_event_is_about() {
        let body = r#""triggers": [{"point": "AfterSkill", "either_side": true, "then": []}]"#;
        let catalog = holding(GcgCardType::OnStage, body);
        let mut duel = in_main(&catalog, [0, 0]);
        let theirs = create(&mut duel, &catalog, Controller::B, CARD, COMBAT);
        let ours = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let event = Event::at(TriggerPoint::AfterSkill, Controller::B);

        let cards: Vec<CardGuid> = duel
            .collect(&catalog, &event)
            .into_iter()
            .filter_map(|action| match action {
                Action::Trigger { card, .. } => Some(card),
                _ => None,
            })
            .collect();

        assert_eq!(duel.current(), Controller::A);
        assert_eq!(cards, [ours, theirs]);
    }

    #[test]
    fn round_start_triggers_run_in_premain_first_side_first() {
        let body = r#""triggers": [{"point": "RoundStart", "then": [{"type": "GenDice",
            "face": "Omni", "count": 1}]}]"#;
        let catalog = holding(GcgCardType::OnStage, body);
        let mut duel = in_main(&catalog, [0, 0]);
        create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        create(&mut duel, &catalog, Controller::B, CARD, COMBAT);

        let packs = pass_round(&catalog, &mut duel);

        assert_eq!(duel.field(Controller::A).dice.len(), 9);
        assert_eq!(duel.field(Controller::B).dice.len(), 9);
        let trigger = packs
            .iter()
            .rev()
            .find(|pack| pack.action == ActionKind::Trigger);
        let gains: Vec<Controller> = trigger
            .unwrap()
            .msgs
            .iter()
            .filter_map(|msg| match msg {
                Msg::AddDice { controller, .. } => Some(*controller),
                _ => None,
            })
            .collect();
        assert_eq!(gains, [Controller::A, Controller::B]);
    }

    #[test]
    fn end_phase_triggers_run_before_the_draws_and_use_up_their_card() {
        let body = r#""triggers": [{"point": "EndPhase", "consume": 1, "then": [{"type": "Damage",
            "element": "Physical", "amount": 1, "target": "OpponentActive"}]}],
            "usage": {"count": 2}"#;
        let catalog = holding(GcgCardType::Summon, body);
        let mut duel = in_main(&catalog, [0, 0]);
        let b = duel.active(Controller::B).unwrap();
        let summon = Place::Summon { side: Side::Own };
        let summon = create(&mut duel, &catalog, Controller::A, CARD, summon);

        let packs = pass_round(&catalog, &mut duel);
        let after_one = duel.character(b).unwrap().hp;
        pass_round(&catalog, &mut duel);

        let trigger = packs
            .iter()
            .position(|pack| pack.action == ActionKind::Trigger);
        let draw = packs
            .iter()
            .position(|pack| pack.action == ActionKind::Draw);
        assert!(trigger.is_some() && trigger < draw);
        assert_eq!(after_one, 9);
        assert_eq!(duel.character(b).unwrap().hp, 8);
        assert_eq!(duel.cards[&summon].zone, Zone::Removed);
    }

    #[test]
    fn before_and_after_skill_fire_around_a_characters_skill() {
        let body = r#""triggers": [
            {"point": "BeforeSkill", "then": [{"type": "Damage", "element": "Piercing",
                "amount": 1, "target": "OpponentActive"}]},
            {"point": "AfterSkill", "then": [{"type": "Damage", "element": "Piercing",
                "amount": 3, "target": "OpponentActive"}]}]"#;
        let catalog = holding(GcgCardType::State, body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        let packs = duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        let all = msgs(&packs);
        let hits: Vec<u32> = all
            .iter()
            .filter_map(|msg| match msg {
                Msg::SkillResult { damage, .. } => Some(*damage),
                _ => None,
            })
            .collect();
        assert_eq!(hits, [1, 2, 3]);
        let last_hit = all
            .iter()
            .rposition(|msg| matches!(msg, Msg::SkillResult { .. }));
        let end = all
            .iter()
            .position(|msg| matches!(msg, Msg::UseSkillEnd { .. }));
        assert!(last_hit < end);
    }

    /// The skill messages and hits of `packs`, as `(kind, skill)`.
    fn skill_frames(packs: &[Pack]) -> Vec<(&'static str, u32)> {
        msgs(packs)
            .iter()
            .filter_map(|msg| match msg {
                Msg::UseSkill { skill, .. } => Some(("use", skill.0)),
                Msg::SkillResult { skill, .. } => Some(("hit", skill.0)),
                Msg::UseSkillEnd { skill, .. } => Some(("end", skill.0)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_card_s_hit_outside_a_skill_is_framed_as_its_skill() {
        let body = r#""usage": {"count": 1}, "triggers": [{"point": "EndPhase", "consume": 1,
            "then": [{"type": "Damage", "element": "Piercing", "amount": 1,
                "target": "OpponentActive"}]}]"#;
        let catalog = holding(GcgCardType::Summon, body);
        let mut duel = in_main(&catalog, [0, 0]);
        let summon = Place::Summon { side: Side::Own };
        create(&mut duel, &catalog, Controller::A, CARD, summon);

        let packs = pass_round(&catalog, &mut duel);

        let frames = skill_frames(&packs);
        let skill = frames[0].1;
        assert_eq!(frames, [("use", skill), ("hit", skill), ("end", skill)]);
    }

    #[test]
    fn a_card_s_hit_during_a_skill_opens_no_frame_inside_it() {
        let body = r#""triggers": [{"point": "AfterSkill", "then": [{"type": "Damage",
            "element": "Piercing", "amount": 3, "target": "OpponentActive"}]}]"#;
        let catalog = holding(GcgCardType::State, body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        let packs = duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        let kinds: Vec<&str> = skill_frames(&packs).iter().map(|(kind, _)| *kind).collect();
        assert_eq!(kinds, ["use", "hit", "hit", "end"]);
    }

    #[test]
    fn a_card_that_makes_a_character_use_a_skill_opens_no_frame_of_its_own() {
        let body = r#""usage": {"count": 1}, "triggers": [{"point": "EndPhase", "consume": 1,
            "then": [{"type": "UseSkill", "skill": 11012}]}]"#;
        let catalog = holding(GcgCardType::State, body);
        let mut duel = in_main(&catalog, [0, 0]);
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        let packs = pass_round(&catalog, &mut duel);

        let frames = skill_frames(&packs);
        assert_eq!(frames, [("use", 11012), ("hit", 11012), ("end", 11012)]);
    }

    #[test]
    fn a_card_that_plays_another_for_free_opens_no_frame_around_a_character_s_skill() {
        let plays = r#""usage": {"count": 1}, "triggers": [{"point": "EndPhase", "consume": 1,
            "then": [{"type": "PlayHighest"}]}]"#;
        let acts = format!(
            r#""on_use": [{{"type": "UseSkill", "skill": 11012, "by": {}}}]"#,
            TestCatalog::deck().characters[0].0
        );
        let tests = with_card(CardCatalog::for_tests(), CARD, GcgCardType::State, plays);
        let catalog = with_card(tests, OTHER, GcgCardType::Event, &acts).build();
        let mut duel = in_main(&catalog, [0, 0]);
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let free = duel.add_card(CardId(OTHER), Controller::A, Zone::Hand);
        duel.fields[0].hand = vec![free];

        let packs = pass_round(&catalog, &mut duel);

        let kinds: Vec<&str> = skill_frames(&packs).iter().map(|(kind, _)| *kind).collect();
        assert_eq!(duel.cards[&free].zone, Zone::Removed);
        assert!(
            !kinds.windows(2).any(|pair| pair == ["use", "use"]),
            "{kinds:?}"
        );
        assert!(kinds.contains(&"hit"), "{kinds:?}");
    }

    #[test]
    fn after_play_card_fires_after_the_card_and_reads_its_tags() {
        let food = TestCatalog::EVENT.0 + 4;
        let body = r#""triggers": [{"point": "AfterPlayCard",
            "when": {"type": "CurCardHasTag", "tag": "GCG_TAG_FOOD"},
            "then": [{"type": "GenDice", "face": "Omni", "count": 2}]}]"#;
        let catalog = with_card(
            CardCatalog::for_tests().tags(food, &["GCG_TAG_FOOD"]),
            CARD,
            GcgCardType::OnStage,
            body,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 4);
        create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let play = |duel: &mut Duel, id| {
            let card = duel.add_card(CardId(id), Controller::A, Zone::Hand);
            duel.fields[0].hand.push(card);
            let op = Operation::PlayCard {
                card,
                dice: vec![0],
                targets: Vec::new(),
                replace: None,
            };

            duel.apply(&catalog, Controller::A, op, T0).unwrap();

            duel.field(Controller::A).dice.len()
        };

        let after_plain = play(&mut duel, food + 1);
        let after_food = play(&mut duel, food);

        assert_eq!((after_plain, after_food), (3, 4));
    }

    #[test]
    fn after_play_card_counts_a_card_as_played_before_only_from_its_second_play() {
        let food = TestCatalog::EVENT.0 + 4;
        let body = r#""triggers": [{"point": "AfterPlayCard",
            "when": {"type": "Not", "of": {"type": "CurCardPlayedBefore"}},
            "then": [{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]}]"#;
        let catalog = with_card(
            CardCatalog::for_tests().tags(food, &["GCG_TAG_FOOD"]),
            CARD,
            GcgCardType::OnStage,
            body,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 4);
        let status = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let mut play = |id| {
            let card = duel.add_card(CardId(id), Controller::A, Zone::Hand);
            duel.fields[0].hand.push(card);
            let op = Operation::PlayCard {
                card,
                dice: vec![0],
                targets: Vec::new(),
                replace: None,
            };
            duel.apply(&catalog, Controller::A, op, T0).unwrap();
        };

        play(food);
        play(food);

        assert_eq!(count(&duel, status), 1);
    }

    #[test]
    fn after_switch_is_heard_only_by_the_new_active_characters_own_status() {
        let catalog = holding(GcgCardType::State, &counting("AfterSwitch"));
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let own = duel.field(Controller::A).characters.clone();
        let on = |slot| Place::Status { on: [Target::Active, Target::Standby][slot] };
        let active_status = create(&mut duel, &catalog, Controller::A, CARD, on(0));
        let standby_status = create(&mut duel, &catalog, Controller::A, CARD, on(1));

        let switch = Operation::SelectOnStage { character: own[1], dice: vec![0] };
        duel.apply(&catalog, Controller::A, switch, T0).unwrap();

        assert_eq!(duel.cards[&standby_status].attached_to, Some(own[1]));
        assert_eq!(count(&duel, standby_status), 1);
        assert_eq!(count(&duel, active_status), 0);
    }

    #[test]
    fn deal_and_take_damage_fire_for_the_source_and_target_sides() {
        let body = r#""triggers": [
            {"point": "DealDamage", "then": [{"type": "ChangeCardVar", "token": 100,
                "op": "Add", "value": 1}]},
            {"point": "TakeDamage", "then": [{"type": "ChangeCardVar", "token": 101,
                "op": "Add", "value": 1}]}]"#;
        let catalog = holding(GcgCardType::OnStage, body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let mine = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let theirs = create(&mut duel, &catalog, Controller::B, CARD, COMBAT);

        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        let tokens = |card| {
            let tokens = &duel.cards[&card].tokens;
            (
                tokens.get(&STAT).copied(),
                tokens.get(&TokenKey(101)).copied(),
            )
        };

        assert_eq!(tokens(mine), (Some(1), None));
        assert_eq!(tokens(theirs), (None, Some(1)));
    }

    #[test]
    fn reaction_fires_on_the_reacting_side() {
        let catalog = holding(GcgCardType::OnStage, &counting("Reaction"));
        let mut duel = in_main(&catalog, [2, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let mine = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let theirs = create(&mut duel, &catalog, Controller::B, CARD, COMBAT);
        let b = duel.active(Controller::B).unwrap();
        let aura = &mut duel.character_mut(b).unwrap().aura;
        aura.apply(Element::Cryo, catalog.reactions(), &[101]);

        let elemental = Operation::Attack { skill: SkillId(13012), dice: vec![0, 1, 2] };
        duel.apply(&catalog, Controller::A, elemental, T0).unwrap();

        assert_eq!((count(&duel, mine), count(&duel, theirs)), (1, 0));
    }

    #[test]
    fn a_reaction_from_attach_element_is_heard_by_the_acting_characters_status() {
        let catalog = holding(GcgCardType::State, &counting("Reaction"));
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        let status = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let aura = &mut duel.character_mut(b).unwrap().aura;
        aura.apply(Element::Cryo, catalog.reactions(), &[101]);

        let attach = Effect::AttachElement {
            element: Element::Pyro,
            target: Target::OpponentActive,
        };

        run(&mut duel, &catalog, a, attach);

        assert_eq!(count(&duel, status), 1);
    }

    #[test]
    fn a_status_hit_raises_deal_damage_and_reaction_for_the_character_it_is_on() {
        let hitting = r#""triggers": [{"point": "EndPhase", "then": [{"type": "Damage",
            "element": {"Of": "Pyro"}, "amount": 1, "target": "OpponentActive"}]}]"#;
        let listening = r#""triggers": [
            {"point": "DealDamage", "then": [{"type": "ChangeCardVar", "token": 100,
                "op": "Add", "value": 1}]},
            {"point": "Reaction", "then": [{"type": "ChangeCardVar", "token": 101,
                "op": "Add", "value": 1}]}]"#;
        let catalog = with_card(
            with_card(CardCatalog::for_tests(), CARD, GcgCardType::State, hitting),
            OTHER,
            GcgCardType::State,
            listening,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let listener = create(&mut duel, &catalog, Controller::A, OTHER, ON_CHARACTER);
        let b = duel.active(Controller::B).unwrap();
        let aura = &mut duel.character_mut(b).unwrap().aura;
        aura.apply(Element::Cryo, catalog.reactions(), &[101]);

        pass_round(&catalog, &mut duel);

        let reactions = duel.cards[&listener].tokens.get(&TokenKey(101)).copied();
        assert_eq!(count(&duel, listener), 2);
        assert_eq!(reactions, Some(1));
    }

    #[test]
    fn a_character_defeated_revive_cannot_save_the_last_character() {
        let body = r#""triggers": [{"point": "CharacterDefeated", "then": [{"type": "Revive",
            "hp": 1, "target": "EventCharacter"}]}]"#;
        let catalog = holding(GcgCardType::OnStage, body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        create(&mut duel, &catalog, Controller::B, CARD, COMBAT);
        let foes = duel.field(Controller::B).characters.clone();
        set_hp(&mut duel, foes[1], 0);
        set_hp(&mut duel, foes[2], 0);
        set_hp(&mut duel, foes[0], 2);

        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        let packs = duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        assert!(msgs(&packs).contains(&&Msg::CharDie { controller: Controller::B, card: foes[0] }));
        assert_eq!(duel.outcome().unwrap().winner, Some(Controller::A));
        assert_eq!(duel.life(foes[0]), Some(Life::Defeated));
    }

    #[test]
    fn a_take_damage_revive_saves_the_character_before_it_is_defeated() {
        let body = r#""triggers": [{"point": "TakeDamage", "then": [{"type": "Revive",
            "hp": 1, "target": "EventCharacter"}]}]"#;
        let catalog = holding(GcgCardType::OnStage, body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let b = duel.active(Controller::B).unwrap();
        create(&mut duel, &catalog, Controller::B, CARD, COMBAT);
        set_hp(&mut duel, b, 2);

        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        let packs = duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        assert!(!msgs(&packs).contains(&&Msg::CharDie { controller: Controller::B, card: b }));
        assert_eq!(duel.life(b), Some(Life::Alive));
        assert_eq!(duel.field(Controller::B).round_vars.defeats, 0);
    }

    #[test]
    fn a_card_used_up_by_its_first_trigger_does_not_run_its_second() {
        let gain = r#"{"type": "GenDice", "face": "Omni", "count": 1}"#;
        let body = format!(
            r#""usage": {{"count": 1}}, "triggers": [
                {{"point": "RoundStart", "consume": 1, "then": [{gain}]}},
                {{"point": "RoundStart", "then": [{gain}]}}]"#
        );
        let catalog = holding(GcgCardType::OnStage, &body);
        let mut duel = in_main(&catalog, [0, 0]);
        create(&mut duel, &catalog, Controller::A, CARD, COMBAT);

        pass_round(&catalog, &mut duel);

        assert_eq!(duel.field(Controller::A).dice.len(), 9);
    }

    #[test]
    fn change_onstage_fires_after_switch_for_the_new_active_character() {
        let catalog = holding(GcgCardType::State, &counting("AfterSwitch"));
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let standby = Place::Status { on: Target::Standby };
        let status = create(&mut duel, &catalog, Controller::A, CARD, standby);

        let next = Effect::ChangeOnstage { to: SwitchTo::Next };
        run(&mut duel, &catalog, a, next);

        assert_eq!(count(&duel, status), 1);
    }

    #[test]
    fn enter_play_is_heard_by_the_entering_card_alone() {
        let catalog = with_card(
            with_card(
                CardCatalog::for_tests(),
                CARD,
                GcgCardType::OnStage,
                &counting("EnterPlay"),
            ),
            OTHER,
            GcgCardType::OnStage,
            "",
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);

        let first = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        create(&mut duel, &catalog, Controller::A, OTHER, COMBAT);

        assert_eq!(count(&duel, first), 1);
    }

    fn holds_on(duel: &Duel, catalog: &CardCatalog, ctx: &ScriptCtx, json: &str) -> bool {
        let condition: Condition = serde_json::from_str(json).unwrap();
        duel.holds(catalog, ctx, &condition)
    }

    #[test]
    fn skill_uses_this_round_counts_the_cur_skill_of_the_cur_character() {
        let (catalog, mut duel, mut ctx) = ctx_on_status(any_event());
        let a = duel.active(Controller::A).unwrap();
        let skill = SkillId(11012);
        duel.fields[0].round_vars.skill_uses.insert((a, skill), 2);
        let twice = r#"{"type": "SkillUsesThisRound", "cmp": "Eq", "value": 2}"#;

        let other_skill = holds_on(&duel, &catalog, &ctx, twice);
        ctx.event = Some(Event {
            character: Some(a),
            skill: Some(skill),
            ..any_event()
        });

        assert!(!other_skill);
        assert!(holds_on(&duel, &catalog, &ctx, twice));
    }

    #[test]
    fn count_of_summons_counts_the_owners_summons() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let summon = Place::Summon { side: Side::Own };
        let one = r#"{"type": "CountOf", "of": "Summons", "cmp": "Eq", "value": 1}"#;

        let none = holds_on(&duel, &catalog, &ctx, one);
        create(&mut duel, &catalog, Controller::A, CARD, summon);

        assert!(!none);
        assert!(holds_on(&duel, &catalog, &ctx, one));
    }

    #[test]
    fn card_var_reads_a_token_of_this_card_and_zero_when_absent() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let zero = r#"{"type": "CardVar", "token": 100, "cmp": "Eq", "value": 0}"#;
        let three = r#"{"type": "CardVar", "token": 100, "cmp": "Ge", "value": 3}"#;

        assert!(holds_on(&duel, &catalog, &ctx, zero));
        duel.cards
            .get_mut(&ctx.this)
            .unwrap()
            .tokens
            .insert(STAT, 3);

        assert!(holds_on(&duel, &catalog, &ctx, three));
    }

    #[test]
    fn cur_skill_in_reads_the_events_skill() {
        let event = Event { skill: Some(SkillId(107)), ..any_event() };
        let (catalog, duel, ctx) = ctx_on_status(event);

        assert!(holds_on(
            &duel,
            &catalog,
            &ctx,
            r#"{"type": "CurSkillIn", "skills": [107]}"#
        ));
        assert!(!holds_on(
            &duel,
            &catalog,
            &ctx,
            r#"{"type": "CurSkillIn", "skills": [108]}"#
        ));
    }

    #[test]
    fn card_in_play_looks_at_the_named_side() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());
        let own = format!(r#"{{"type": "CardInPlay", "card": {CARD}, "side": "Own"}}"#);
        let theirs = format!(r#"{{"type": "CardInPlay", "card": {CARD}, "side": "Opponent"}}"#);

        assert!(holds_on(&duel, &catalog, &ctx, &own));
        assert!(!holds_on(&duel, &catalog, &ctx, &theirs));
    }

    #[test]
    fn target_holds_reads_the_selected_characters_attachments() {
        let (catalog, mut duel, mut ctx) = ctx_on_status(any_event());
        let a = duel.active(Controller::A).unwrap();
        let held = format!(r#"{{"type": "TargetHolds", "target": "Selected", "card": {CARD}}}"#);
        ctx.targets = vec![a];

        let bare = holds_on(&duel, &catalog, &ctx, &held);
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);

        assert!(!bare);
        assert!(holds_on(&duel, &catalog, &ctx, &held));
    }

    #[test]
    fn a_per_round_limit_stops_a_trigger_until_the_next_round() {
        let body = format!(r#""per_round": 1, {}"#, counting("AfterSwitch"));
        let catalog = holding(GcgCardType::OnStage, &body);
        let mut duel = in_main(&catalog, [0, 0]);
        let status = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let switch = |duel: &mut Duel| {
            let a = duel.active(Controller::A).unwrap();
            let next = Effect::ChangeOnstage { to: SwitchTo::Next };
            run(duel, &catalog, a, next);
        };

        switch(&mut duel);
        switch(&mut duel);
        let in_round_one = count(&duel, status);
        pass_round(&catalog, &mut duel);
        switch(&mut duel);

        assert_eq!(in_round_one, 1);
        assert_eq!(count(&duel, status), 2);
    }

    #[test]
    fn add_character_fires_once_for_each_character_in_round_one() {
        let body = r#"{"name": "Test_Passive", "triggers": [{"point": "AddCharacter",
            "then": [{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]}]}"#;
        let catalog = CardCatalog::for_tests()
            .character(1101, 10, 2, Element::Cryo, &[11011, 11012, 11013, 11014])
            .skill(11014, "Test_Passive", SkillTag::Passive, &[], 0)
            .script("Test_Passive", body)
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let cryo = [Controller::A, Controller::B].map(|side| duel.field(side).characters[0]);

        pass_round(&catalog, &mut duel);

        assert_eq!(cryo.map(|character| count(&duel, character)), [1, 1]);
        let other = duel.field(Controller::A).characters[1];
        assert_eq!(count(&duel, other), 0);
    }

    #[test]
    fn after_skill_is_not_heard_by_a_card_the_skill_created() {
        let skill = r#"{"name": "Test_Burst", "on_use": [{"type": "CreateCard", "card": 900001,
            "place": {"type": "CombatStatus", "side": "Own"}}]}"#;
        let body = counting("AfterSkill");
        let catalog = with_card(CardCatalog::for_tests(), CARD, GcgCardType::OnStage, &body)
            .skill(11012, "Test_Burst", SkillTag::Elemental, &[], 1)
            .script("Test_Burst", skill)
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let attack = Operation::Attack { skill: SkillId(11012), dice: Vec::new() };

        duel.apply(&catalog, Controller::A, attack.clone(), T0)
            .unwrap();
        let status = duel.field(Controller::A).combat_statuses[0];
        let after_first = count(&duel, status);
        duel.apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();
        duel.apply(&catalog, Controller::A, attack, T0).unwrap();

        assert_eq!(after_first, 0);
        assert_eq!(count(&duel, status), 1);
    }

    #[test]
    fn cur_character_active_reads_whether_the_status_holder_is_active() {
        let (catalog, mut duel, _) = ctx_on_status(any_event());
        let own = duel.field(Controller::A).characters.clone();
        let on_standby = Place::Status { on: Target::Standby };
        let active = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let standby = create(&mut duel, &catalog, Controller::A, CARD, on_standby);
        let ctx = |card| ScriptCtx::new(card, SkillId(0));

        assert!(duel.holds(&catalog, &ctx(active), &Condition::CurCharacterActive));
        assert!(!duel.holds(&catalog, &ctx(standby), &Condition::CurCharacterActive));
        assert_eq!(duel.cards[&standby].attached_to, Some(own[1]));
    }

    #[test]
    fn target_exists_holds_when_the_target_names_a_card() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());
        let exists = |target| Condition::TargetExists { target };

        assert!(duel.holds(&catalog, &ctx, &exists(Target::Active)));
        assert!(!duel.holds(&catalog, &ctx, &exists(Target::Summons)));
    }

    #[test]
    fn target_hp_and_target_defeated_read_the_damages_target() {
        let (catalog, mut duel, _) = ctx_on_status(any_event());
        let foes = duel.field(Controller::B).characters.clone();
        let status = duel.field(Controller::A).combat_statuses[0];
        set_hp(&mut duel, foes[0], 6);
        set_hp(&mut duel, foes[1], 0);
        let to = |target| ScriptCtx {
            event: Some(Event { target: Some(target), ..any_event() }),
            ..ScriptCtx::new(status, SkillId(0))
        };
        let at_most_six = r#"{"type": "TargetHp", "cmp": "Le", "value": 6}"#;
        let defeated = r#"{"type": "TargetDefeated"}"#;

        assert!(holds_on(&duel, &catalog, &to(foes[0]), at_most_six));
        assert!(!holds_on(&duel, &catalog, &to(foes[2]), at_most_six));
        assert!(holds_on(&duel, &catalog, &to(foes[1]), defeated));
        assert!(!holds_on(&duel, &catalog, &to(foes[0]), defeated));
    }

    #[test]
    fn deck_tag_kinds_and_cards_count_the_owners_starting_deck() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let food = CardId(TestCatalog::EVENT.0 + 4);
        let starting = duel.starting_decks[0]
            .iter()
            .filter(|id| **id == food)
            .count();
        duel.fields[0].deck.clear();
        let kinds = r#"{"type": "DeckTagKinds", "tags": ["GCG_TAG_FOOD", "GCG_TAG_WEAPON"],
            "cmp": "Eq", "value": 1}"#;
        let cards = format!(
            r#"{{"type": "DeckTagCards", "tag": "GCG_TAG_FOOD", "cmp": "Eq", "value": {starting}}}"#
        );

        assert_eq!(starting, 2);
        assert!(holds_on(&duel, &catalog, &ctx, kinds));
        assert!(holds_on(&duel, &catalog, &ctx, &cards));
    }

    #[test]
    fn skill_dealt_reads_the_hits_of_the_last_skill_and_the_next_skill_clears_them() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        give_omni(&mut duel, Controller::A, 8);
        give_omni(&mut duel, Controller::B, 8);
        let dealt = r#"{"type": "SkillDealt", "of": [{"Of": "Cryo"}]}"#;
        let attack = |skill, dice: Vec<u32>| Operation::Attack { skill: SkillId(skill), dice };

        duel.apply(&catalog, Controller::A, attack(11012, vec![0, 1, 2]), T0)
            .unwrap();
        let after_elemental = holds_on(&duel, &catalog, &ctx, dealt);
        duel.apply(&catalog, Controller::B, attack(11011, vec![0, 1, 2]), T0)
            .unwrap();

        assert!(after_elemental);
        assert!(!holds_on(&duel, &catalog, &ctx, dealt));
    }

    #[test]
    fn skill_damage_sums_what_the_last_skill_dealt_and_the_next_skill_starts_over() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        give_omni(&mut duel, Controller::A, 8);
        give_omni(&mut duel, Controller::B, 8);
        let dealt = |than: i32| {
            format!(
                r#"{{"type": "Compare", "value": {{"count": "SkillDamage"}}, "cmp": "Eq",
                "than": {than}}}"#
            )
        };

        let attack = |skill, dice: Vec<u32>| Operation::Attack { skill: SkillId(skill), dice };

        duel.apply(&catalog, Controller::A, attack(11012, vec![0, 1, 2]), T0)
            .unwrap();
        let after_elemental = holds_on(&duel, &catalog, &ctx, &dealt(3));
        duel.apply(&catalog, Controller::B, attack(11011, vec![0, 1, 2]), T0)
            .unwrap();

        assert!(after_elemental);
        assert!(holds_on(&duel, &catalog, &ctx, &dealt(2)));
    }

    #[test]
    fn tuned_tells_a_tuned_card_from_a_discarded_one() {
        let (catalog, duel, mut ctx) = ctx_on_status(any_event());
        let tuned = r#"{"type": "Tuned"}"#;
        let discard = Event::at(TriggerPoint::Discard, Controller::A);

        ctx.event = Some(discard.clone());
        let by_tune = holds_on(&duel, &catalog, &ctx, tuned);
        ctx.event = Some(Event { skill: Some(SkillId(11012)), ..discard });
        let by_effect = holds_on(&duel, &catalog, &ctx, tuned);
        ctx.event = Some(any_event());

        assert_eq!((by_tune, by_effect), (true, false));
        assert!(!holds_on(&duel, &catalog, &ctx, tuned));
    }

    #[test]
    fn skill_damage_leaves_out_what_the_other_side_deals_during_the_skill() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        give_omni(&mut duel, Controller::A, 8);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        let pierce = |source, target| Damage {
            source,
            target,
            element: DamageElement::Piercing,
            amount: 1,
            skill: SkillId(11012),
            from_seq: 0,
        };
        let elemental = Operation::Attack { skill: SkillId(11012), dice: vec![0, 1, 2] };
        duel.apply(&catalog, Controller::A, elemental, T0).unwrap();

        duel.deal(&catalog, pierce(b, a));
        duel.deal(&catalog, pierce(a, b));

        let dealt = r#"{"type": "Compare", "value": {"count": "SkillDamage"}, "cmp": "Eq",
            "than": 4}"#;
        assert!(holds_on(&duel, &catalog, &ctx, dealt));
    }

    #[test]
    fn player_action_leaves_out_the_switches_and_plays_an_effect_made() {
        let add = r#"[{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]"#;
        let body = format!(
            r#""triggers": [
                {{"point": "AfterSwitch", "when": {{"type": "PlayerAction"}}, "then": {add}}},
                {{"point": "AfterPlayCard", "when": {{"type": "PlayerAction"}}, "then": {add}}}]"#
        );
        let catalog = holding(GcgCardType::OnStage, &body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let status = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let a = duel.active(Controller::A).unwrap();

        run(&mut duel, &catalog, a, Effect::PlayHighest { filter: None });
        let next = Effect::ChangeOnstage { to: SwitchTo::Next };
        run(&mut duel, &catalog, a, next);
        let by_effects = count(&duel, status);
        let play = Operation::PlayCard {
            card: duel.field(Controller::A).hand[0],
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };

        duel.apply(&catalog, Controller::A, play, T0).unwrap();
        let back = Operation::SelectOnStage { character: a, dice: vec![0] };
        duel.apply(&catalog, Controller::A, back, T0).unwrap();

        assert_eq!((by_effects, count(&duel, status)), (0, 2));
    }

    #[test]
    fn a_reroll_granted_as_a_turn_opens_is_taken_before_that_turns_action() {
        let body = r#""triggers": [{"point": "BeforeAction", "then": [
            {"type": "Reroll", "times": 1}, {"type": "DestroyCard", "target": "This"}]}]"#;
        let catalog = holding(GcgCardType::OnStage, body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        give_omni(&mut duel, Controller::B, 8);
        create(&mut duel, &catalog, Controller::B, CARD, COMBAT);
        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };

        duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        let Awaiting::Reroll { who, .. } = duel.awaiting() else {
            panic!("no reroll as B's turn opened: {:?}", duel.awaiting());
        };

        assert_eq!(who, &BTreeSet::from([Controller::B]));
    }

    #[test]
    fn event_character_is_and_event_by_character_read_the_events_character() {
        let (catalog, duel, mut ctx) = ctx_on_status(any_event());
        let a = duel.active(Controller::A).unwrap();
        let status = duel.field(Controller::A).combat_statuses[0];
        let is_cryo = r#"{"type": "EventCharacterIs", "card": 1101}"#;
        let is_pyro = r#"{"type": "EventCharacterIs", "card": 1301}"#;
        let by_character = r#"{"type": "EventByCharacter"}"#;

        ctx.event = Some(Event { character: Some(a), ..any_event() });
        let about_a =
            [is_cryo, is_pyro, by_character].map(|json| holds_on(&duel, &catalog, &ctx, json));
        ctx.event = Some(Event { character: Some(status), ..any_event() });

        assert_eq!(about_a, [true, false, true]);
        assert!(!holds_on(&duel, &catalog, &ctx, by_character));
    }

    #[test]
    fn card_in_hand_looks_for_the_id_in_the_owners_hand() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());
        let held = duel.cards[&duel.field(Controller::A).hand[0]].id;
        let json = |id: CardId| format!(r#"{{"type": "CardInHand", "card": {}}}"#, id.0);

        assert!(holds_on(&duel, &catalog, &ctx, &json(held)));
        assert!(!holds_on(&duel, &catalog, &ctx, &json(CardId(CARD))));
    }

    #[test]
    fn an_either_side_trigger_hears_the_other_sides_events_and_a_plain_one_does_not() {
        let body = r#""triggers": [
            {"point": "AfterSkill", "either_side": true, "then": [{"type": "ChangeCardVar",
                "token": 100, "op": "Add", "value": 1}]},
            {"point": "AfterSkill", "then": [{"type": "ChangeCardVar", "token": 101,
                "op": "Add", "value": 1}]}]"#;
        let catalog = holding(GcgCardType::Assist, body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::B, 8);
        let support = create(
            &mut duel,
            &catalog,
            Controller::A,
            CARD,
            Place::Support { side: Side::Own },
        );
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        duel.apply(&catalog, Controller::B, normal, T0).unwrap();

        assert_eq!(count(&duel, support), 1);
        assert_eq!(duel.cards[&support].tokens.get(&TokenKey(101)), None);
    }

    #[test]
    fn skill_uses_this_match_counts_past_rounds_and_event_on_side_reads_whose_character() {
        let (catalog, mut duel, mut ctx) = ctx_on_status(any_event());
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        duel.match_skill_uses.insert((a, SkillId(11013)), 2);
        ctx.event = Some(Event {
            character: Some(a),
            skill: Some(SkillId(11013)),
            ..any_event()
        });
        let twice = r#"{"type": "SkillUsesThisMatch", "cmp": "Ge", "value": 2}"#;
        let own = r#"{"type": "EventOnSide", "side": "Own"}"#;

        let mine = [twice, own].map(|json| holds_on(&duel, &catalog, &ctx, json));
        ctx.event = Some(Event { character: Some(b), ..any_event() });

        assert_eq!(mine, [true, true]);
        assert!(!holds_on(&duel, &catalog, &ctx, own));
    }

    #[test]
    fn character_tags_and_attachment_vars_read_the_rows_and_the_attached_card() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let attached = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        duel.cards
            .get_mut(&attached)
            .unwrap()
            .tokens
            .insert(STAT, 2);
        let cryo = r#"{"type": "CurCharacterHasTag", "tag": "GCG_TAG_ELEMENT_CRYO"}"#;
        let hydro_count = r#"{"type": "CharactersWithTag", "tag": "GCG_TAG_ELEMENT_HYDRO",
            "cmp": "Eq", "value": 1}"#;
        let var = |at_least: i32| {
            format!(
                r#"{{"type": "AttachmentVar", "card": {CARD}, "token": 100, "cmp": "Ge",
                    "value": {at_least}}}"#
            )
        };

        assert!(holds_on(&duel, &catalog, &ctx, cryo));
        assert!(holds_on(&duel, &catalog, &ctx, hydro_count));
        assert!(holds_on(&duel, &catalog, &ctx, &var(2)));
        assert!(!holds_on(&duel, &catalog, &ctx, &var(3)));
    }

    #[test]
    fn skill_reacted_and_skill_dealt_piercing_follow_the_last_skills_hits() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let b = duel.active(Controller::B).unwrap();
        let aura = &mut duel.character_mut(b).unwrap().aura;
        aura.apply(Element::Pyro, catalog.reactions(), &[101]);
        give_omni(&mut duel, Controller::A, 8);
        let reacted = r#"{"type": "SkillReacted"}"#;
        let piercing = r#"{"type": "SkillDealt", "of": ["Piercing"]}"#;

        let elemental = Operation::Attack { skill: SkillId(11012), dice: vec![0, 1, 2] };
        duel.apply(&catalog, Controller::A, elemental, T0).unwrap();

        assert!(holds_on(&duel, &catalog, &ctx, reacted));
        assert!(!holds_on(&duel, &catalog, &ctx, piercing));
    }

    #[test]
    fn an_either_side_trigger_on_a_status_hears_events_about_the_other_sides_characters() {
        let body = r#""triggers": [{"point": "AfterSkill", "either_side": true,
            "when": {"type": "EventOnSide", "side": "Opponent"},
            "then": [{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]}]"#;
        let catalog = holding(GcgCardType::State, body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::B, 8);
        let status = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        duel.apply(&catalog, Controller::B, normal, T0).unwrap();

        assert_eq!(count(&duel, status), 1);
    }

    #[test]
    fn skill_uses_this_round_counts_a_named_skill_instead_of_the_cur_one() {
        let (catalog, mut duel, mut ctx) = ctx_on_status(any_event());
        let a = duel.active(Controller::A).unwrap();
        duel.fields[0]
            .round_vars
            .skill_uses
            .insert((a, SkillId(11012)), 1);
        ctx.event = Some(Event {
            character: Some(a),
            skill: Some(SkillId(11011)),
            ..any_event()
        });
        let named = r#"{"type": "SkillUsesThisRound", "cmp": "Eq", "value": 1, "skill": 11012}"#;
        let cur = r#"{"type": "SkillUsesThisRound", "cmp": "Eq", "value": 1}"#;

        assert!(holds_on(&duel, &catalog, &ctx, named));
        assert!(!holds_on(&duel, &catalog, &ctx, cur));
    }

    /// A's normal attack against B with `dice` Omni held, under a +1 on charged attacks.
    fn normal_attack_with(dice: usize) -> u32 {
        let catalog = holding(
            GcgCardType::State,
            r#""modifiers": [{"type": "DamageRevise", "delta": 1,
                "when": {"type": "ChargedAttack"}}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, dice);
        create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let b = duel.active(Controller::B).unwrap();
        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        duel.character(b).unwrap().hp
    }

    #[test]
    fn a_charged_attack_is_a_normal_attack_begun_on_an_even_dice_count() {
        let (catalog, mut duel, mut ctx) = ctx_on_status(any_event());
        give_omni(&mut duel, Controller::A, 4);
        let charged = r#"{"type": "ChargedAttack"}"#;
        ctx.event = Some(Event { skill: Some(SkillId(11012)), ..any_event() });
        let elemental = holds_on(&duel, &catalog, &ctx, charged);
        ctx.event = Some(Event { skill: Some(SkillId(11011)), ..any_event() });

        assert!(!elemental);
        assert!(holds_on(&duel, &catalog, &ctx, charged));
        assert_eq!(normal_attack_with(8), 10 - 3);
        assert_eq!(normal_attack_with(7), 10 - 2);
    }

    #[test]
    fn cur_skill_cost_counts_the_dice_and_energy_of_the_skill_row() {
        let (catalog, duel, mut ctx) = ctx_on_status(any_event());
        let five = r#"{"type": "CurSkillCost", "cmp": "Ge", "value": 5}"#;
        ctx.event = Some(Event { skill: Some(SkillId(11011)), ..any_event() });
        let normal = holds_on(&duel, &catalog, &ctx, five);
        ctx.event = Some(Event { skill: Some(SkillId(11013)), ..any_event() });

        assert!(!normal);
        assert!(holds_on(&duel, &catalog, &ctx, five));
    }

    #[test]
    fn in_play_var_reads_a_token_of_the_owners_first_card_of_that_id() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let theirs = create(&mut duel, &catalog, Controller::B, CARD, COMBAT);
        duel.cards
            .get_mut(&ctx.this)
            .unwrap()
            .tokens
            .insert(STAT, 2);
        duel.cards.get_mut(&theirs).unwrap().tokens.insert(STAT, 5);
        let reads = |card: u32, value: i32| {
            format!(
                r#"{{"type": "InPlayVar", "card": {card}, "token": 100, "cmp": "Eq",
                    "value": {value}}}"#
            )
        };

        assert!(holds_on(&duel, &catalog, &ctx, &reads(CARD, 2)));
        assert!(holds_on(&duel, &catalog, &ctx, &reads(OTHER, 0)));
    }

    #[test]
    fn hit_reacted_reads_whether_the_events_damage_set_off_a_reaction() {
        let melt = Event { reaction: Some(SkillId(101)), ..any_event() };
        let (catalog, duel, ctx) = ctx_on_status(melt);
        let (_, _, plain) = ctx_on_status(any_event());

        assert!(duel.holds(&catalog, &ctx, &Condition::HitReacted));
        assert!(!duel.holds(&catalog, &plain, &Condition::HitReacted));
    }

    #[test]
    fn hurt_holds_while_the_first_character_target_names_is_below_its_maximum_hp() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let hurt = r#"{"type": "Hurt", "target": "Active"}"#;
        let full = holds_on(&duel, &catalog, &ctx, hurt);

        let a = duel.active(Controller::A).unwrap();
        set_hp(&mut duel, a, 9);

        assert!(!full);
        assert!(holds_on(&duel, &catalog, &ctx, hurt));
    }

    #[test]
    fn a_count_value_reads_that_count_of_the_owner() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());
        let hand: Value = serde_json::from_str(r#"{"count": "Hand"}"#).unwrap();
        let dice: Value = serde_json::from_str(r#"{"count": "Dice"}"#).unwrap();

        let field = duel.field(Controller::A);
        assert_eq!(duel.value(&catalog, &ctx, hand), 5);
        assert_eq!(
            duel.value(&catalog, &ctx, dice),
            i32::try_from(field.dice.len()).unwrap()
        );
    }

    #[test]
    fn cur_card_cost_counts_the_dice_of_the_cur_cards_row() {
        let (catalog, duel, mut ctx) = ctx_on_status(any_event());
        let card = duel.field(Controller::A).hand[0];
        ctx.event = Some(Event { card: Some(card), ..any_event() });

        let one = r#"{"type": "CurCardCost", "cmp": "Eq", "value": 1}"#;
        let three = r#"{"type": "CurCardCost", "cmp": "Ge", "value": 3}"#;

        assert!(holds_on(&duel, &catalog, &ctx, one));
        assert!(!holds_on(&duel, &catalog, &ctx, three));
    }

    #[test]
    fn characters_holding_counts_the_owners_characters_with_a_tagged_card() {
        let catalog = with_card(CardCatalog::for_tests(), CARD, GcgCardType::Modify, "")
            .tags(CARD, &["GCG_TAG_WEAPON"])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let first = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let standby = Place::Status { on: Target::OwnCharacter(CardId(1201)) };
        create(&mut duel, &catalog, Controller::A, CARD, standby);
        let ctx = ScriptCtx::new(first, SkillId(0));

        let two = r#"{"type": "CharactersHolding", "tag": "GCG_TAG_WEAPON", "cmp": "Eq",
            "value": 2}"#;
        let holding_two = holds_on(&duel, &catalog, &ctx, two);
        set_hp(&mut duel, own[1], 0);

        assert!(holding_two);
        assert!(!holds_on(&duel, &catalog, &ctx, two));
    }

    #[test]
    fn character_hp_reads_the_first_living_character_target_names() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let full = r#"{"type": "CharacterHp", "target": "Active", "cmp": "Eq", "value": 10}"#;
        let any = r#"{"type": "CharacterHp", "target": "Active", "cmp": "Le", "value": 10}"#;
        let living = holds_on(&duel, &catalog, &ctx, full);

        let a = duel.active(Controller::A).unwrap();
        set_hp(&mut duel, a, 0);

        assert!(living);
        assert!(!holds_on(&duel, &catalog, &ctx, any));
    }

    #[test]
    fn character_energy_reads_the_first_living_character_target_names() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let a = duel.active(Controller::A).unwrap();
        duel.character_mut(a).unwrap().energy = 1;
        let low = r#"{"type": "CharacterEnergy", "target": "Active", "cmp": "Le", "value": 1}"#;
        let two = r#"{"type": "CharacterEnergy", "target": "Active", "cmp": "Eq", "value": 2}"#;
        let living = holds_on(&duel, &catalog, &ctx, low);
        let full = holds_on(&duel, &catalog, &ctx, two);

        set_hp(&mut duel, a, 0);

        assert!(living);
        assert!(!full);
        assert!(!holds_on(&duel, &catalog, &ctx, low));
    }

    #[test]
    fn active_holds_for_its_sides_living_active_character_only() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());

        let cryo = r#"{"type": "Active", "target": {"OwnCharacter": 1101}}"#;
        let hydro = r#"{"type": "Active", "target": {"OwnCharacter": 1201}}"#;

        assert!(holds_on(&duel, &catalog, &ctx, cryo));
        assert!(!holds_on(&duel, &catalog, &ctx, hydro));
    }

    #[test]
    fn an_event_amount_value_reads_the_events_amount_or_zero() {
        let (catalog, duel, mut ctx) = ctx_on_status(any_event());
        let amount: Value = serde_json::from_str(r#"{"event": "Amount"}"#).unwrap();
        let none = duel.value(&catalog, &ctx, amount);

        ctx.event = Some(Event { amount: Some(3), ..any_event() });

        assert_eq!(none, 0);
        assert_eq!(duel.value(&catalog, &ctx, amount), 3);
    }

    #[test]
    fn count_of_plays_reads_the_cards_the_owner_played_this_round() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let one = r#"{"type": "CountOf", "of": "Plays", "cmp": "Eq", "value": 1}"#;
        let none = holds_on(&duel, &catalog, &ctx, one);

        duel.fields[0].round_vars.plays = 1;

        assert!(!none);
        assert!(holds_on(&duel, &catalog, &ctx, one));
    }

    #[test]
    fn declare_end_is_heard_by_the_side_that_passed() {
        let catalog = holding(GcgCardType::OnStage, &counting("DeclareEnd"));
        let mut duel = in_main(&catalog, [0, 0]);
        let own = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let theirs = create(&mut duel, &catalog, Controller::B, CARD, COMBAT);

        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        assert_eq!(count(&duel, own), 1);
        assert_eq!(count(&duel, theirs), 0);
    }

    #[test]
    fn before_action_is_heard_as_each_turn_of_its_side_opens() {
        let catalog = holding(GcgCardType::OnStage, &counting("BeforeAction"));
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        give_omni(&mut duel, Controller::B, 8);
        let own = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let theirs = create(&mut duel, &catalog, Controller::B, CARD, COMBAT);
        let normal = || Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };

        duel.apply(&catalog, Controller::A, normal(), T0).unwrap();
        let after_one = (count(&duel, own), count(&duel, theirs));
        duel.apply(&catalog, Controller::B, normal(), T0).unwrap();

        assert_eq!(after_one, (0, 1));
        assert_eq!((count(&duel, own), count(&duel, theirs)), (1, 1));
    }

    #[test]
    fn a_discover_offered_as_a_turn_opens_waits_before_that_turns_action() {
        let event = TestCatalog::EVENT.0;
        let body = format!(
            r#""triggers": [{{"point": "BeforeAction", "then": [
                {{"type": "Discover", "cards": [{event}, {}], "offer": 2,
                    "place": {{"type": "Hand"}}}},
                {{"type": "DestroyCard", "target": "This"}}]}}]"#,
            event + 1
        );
        let catalog = holding(GcgCardType::OnStage, &body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        create(&mut duel, &catalog, Controller::B, CARD, COMBAT);
        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };

        duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        assert!(matches!(
            duel.awaiting(),
            Awaiting::Discover { who: Controller::B, .. }
        ));
    }

    #[test]
    fn a_discover_picked_as_a_turn_opens_leaves_before_action_heard_once() {
        let event = TestCatalog::EVENT.0;
        let offer = format!(
            r#""triggers": [{{"point": "BeforeAction", "then": [
                {{"type": "Discover", "cards": [{event}, {}], "offer": 2,
                    "place": {{"type": "Hand"}}}},
                {{"type": "DestroyCard", "target": "This"}}]}}]"#,
            event + 1
        );
        let catalog = with_card(CardCatalog::for_tests(), CARD, GcgCardType::OnStage, &offer);
        let catalog = with_card(
            catalog,
            OTHER,
            GcgCardType::OnStage,
            &counting("BeforeAction"),
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        create(&mut duel, &catalog, Controller::B, CARD, COMBAT);
        let listener = create(&mut duel, &catalog, Controller::B, OTHER, COMBAT);
        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        duel.apply(&catalog, Controller::A, normal, T0).unwrap();
        let Awaiting::Discover { offered, .. } = duel.awaiting().clone() else {
            panic!("no Discover offered as B's turn opened");
        };

        let pick = Operation::Discover { card: offered[0] };
        duel.apply(&catalog, Controller::B, pick, T0).unwrap();

        assert_eq!(count(&duel, listener), 1);
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::B });
    }

    #[test]
    fn card_leave_play_is_heard_by_the_owners_cards_and_either_side_ones_hear_both() {
        let summon_id = 900_003;
        let either = r#""triggers": [{"point": "CardLeavePlay", "either_side": true,
            "then": [{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]}]"#;
        let catalog = with_card(
            CardCatalog::for_tests(),
            CARD,
            GcgCardType::Assist,
            &counting("CardLeavePlay"),
        );
        let catalog = with_card(catalog, OTHER, GcgCardType::Assist, either);
        let catalog = with_card(catalog, summon_id, GcgCardType::Summon, "").build();
        let mut duel = in_main(&catalog, [0, 0]);
        let support = Place::Support { side: Side::Own };
        let plain = create(&mut duel, &catalog, Controller::A, CARD, support);
        let both = create(&mut duel, &catalog, Controller::A, OTHER, support);
        let summon = Place::Summon { side: Side::Own };
        let destroy = || Effect::DestroyCard {
            target: Target::This,
            card: None,
            random: false,
            tag: None,
            except: None,
        };

        let own = create(&mut duel, &catalog, Controller::A, summon_id, summon);
        run(&mut duel, &catalog, own, destroy());
        let theirs = create(&mut duel, &catalog, Controller::B, summon_id, summon);
        run(&mut duel, &catalog, theirs, destroy());
        let a = duel.active(Controller::A).unwrap();
        create(&mut duel, &catalog, Controller::A, summon_id, ON_CHARACTER);
        let lethal = Effect::Damage {
            element: DamageElement::Piercing,
            amount: Value::Const(10),
            target: Target::Active,
        };

        run(&mut duel, &catalog, a, lethal);

        assert_eq!(count(&duel, plain), 2);
        assert_eq!(count(&duel, both), 3);
    }

    #[test]
    fn cur_card_kind_and_cur_card_is_read_the_events_card() {
        let (catalog, duel, mut ctx) = ctx_on_status(any_event());
        ctx.event = Some(Event { card: Some(ctx.this), ..any_event() });

        let kind = |kind| format!(r#"{{"type": "CurCardKind", "kind": "{kind}"}}"#);
        let is = |card| format!(r#"{{"type": "CurCardIs", "card": {card}}}"#);

        assert!(holds_on(&duel, &catalog, &ctx, &kind("OnStage")));
        assert!(!holds_on(&duel, &catalog, &ctx, &kind("Summon")));
        assert!(holds_on(&duel, &catalog, &ctx, &is(CARD)));
        assert!(!holds_on(&duel, &catalog, &ctx, &is(OTHER)));
    }

    #[test]
    fn skill_reaction_in_reads_the_reaction_skills_the_last_skill_set_off() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let b = duel.active(Controller::B).unwrap();
        let aura = &mut duel.character_mut(b).unwrap().aura;
        aura.apply(Element::Pyro, catalog.reactions(), &[101]);
        give_omni(&mut duel, Controller::A, 8);
        let melt = r#"{"type": "SkillReactionIn", "skills": [101]}"#;
        let vaporize = r#"{"type": "SkillReactionIn", "skills": [102]}"#;
        let before = holds_on(&duel, &catalog, &ctx, melt);

        let elemental = Operation::Attack { skill: SkillId(11012), dice: vec![0, 1, 2] };
        duel.apply(&catalog, Controller::A, elemental, T0).unwrap();

        assert!(!before);
        assert!(holds_on(&duel, &catalog, &ctx, melt));
        assert!(!holds_on(&duel, &catalog, &ctx, vaporize));
    }

    #[test]
    fn count_of_element_kinds_counts_the_distinct_elements_of_the_owners_characters() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());
        let three = r#"{"type": "CountOf", "of": "ElementKinds", "cmp": "Eq", "value": 3}"#;

        assert!(holds_on(&duel, &catalog, &ctx, three));
    }

    #[test]
    fn equipped_cost_sums_attached_card_dice_and_a_count_value_can_read_the_opponent() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        create(&mut duel, &catalog, Controller::B, CARD, ON_CHARACTER);
        let own: Value = serde_json::from_str(r#"{"count": "EquippedCost"}"#).unwrap();
        let theirs: Value =
            serde_json::from_str(r#"{"count": "EquippedCost", "of": "Opponent"}"#).unwrap();

        assert_eq!(duel.value(&catalog, &ctx, own), 0);
        assert_eq!(duel.value(&catalog, &ctx, theirs), 1);
    }

    #[test]
    fn cur_card_played_before_holds_once_its_owner_played_that_id_this_match() {
        let (catalog, mut duel, mut ctx) = ctx_on_status(any_event());
        give_omni(&mut duel, Controller::A, 4);
        let card = duel.field(Controller::A).hand[0];
        ctx.event = Some(Event { card: Some(card), ..any_event() });
        let before = r#"{"type": "CurCardPlayedBefore"}"#;
        let fresh = holds_on(&duel, &catalog, &ctx, before);

        let op = Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };

        duel.apply(&catalog, Controller::A, op, T0).unwrap();

        assert!(!fresh);
        assert!(holds_on(&duel, &catalog, &ctx, before));
    }

    #[test]
    fn count_of_dice_kinds_counts_the_distinct_faces_of_the_owners_dice() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        duel.fields[0].dice = Dice::new(vec![
            DieFace::Omni,
            DieFace::Omni,
            DieFace::Of(Element::Geo),
        ]);
        let two = r#"{"type": "CountOf", "of": "DiceKinds", "cmp": "Eq", "value": 2}"#;

        assert!(holds_on(&duel, &catalog, &ctx, two));
    }

    #[test]
    fn count_of_supports_discarded_counts_the_owners_supports_that_left_play_this_match() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let support = Place::Support { side: Side::Own };
        let kept = create(
            &mut duel,
            &catalog,
            Controller::A,
            TestCatalog::SUPPORT.0,
            support,
        );
        let gone = create(&mut duel, &catalog, Controller::A, CARD, support);
        let destroy = Effect::DestroyCard {
            target: Target::This,
            card: None,
            random: false,
            tag: None,
            except: None,
        };

        run(&mut duel, &catalog, gone, destroy);

        let one = r#"{"type": "CountOf", "of": "SupportsDiscarded", "cmp": "Eq", "value": 1}"#;
        assert!(duel.in_play(kept));
        assert!(holds_on(&duel, &catalog, &ctx, one));
    }

    #[test]
    fn count_of_supports_counts_the_supports_in_play_of_the_side_it_names() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let support = Place::Support { side: Side::Own };
        create(&mut duel, &catalog, Controller::B, CARD, support);
        let own = r#"{"type": "CountOf", "of": "Supports", "cmp": "Eq", "value": 0}"#;
        let theirs = r#"{"type": "CountOf", "of": "Supports", "cmp": "Eq", "value": 1,
            "side": "Opponent"}"#;

        assert!(holds_on(&duel, &catalog, &ctx, own));
        assert!(holds_on(&duel, &catalog, &ctx, theirs));
    }

    #[test]
    fn a_tune_is_heard_as_a_discard_and_counted_among_the_rounds_discards() {
        let catalog = holding(GcgCardType::OnStage, &counting("Discard"));
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let own = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let theirs = create(&mut duel, &catalog, Controller::B, CARD, COMBAT);
        let card = duel.field(Controller::A).hand[0];

        duel.apply(
            &catalog,
            Controller::A,
            Operation::Tune { card, die: 0 },
            T0,
        )
        .unwrap();

        let ctx = ScriptCtx::new(own, SkillId(0));
        let one = r#"{"type": "CountOf", "of": "Discards", "cmp": "Eq", "value": 1}"#;
        assert_eq!(count(&duel, own), 1);
        assert_eq!(count(&duel, theirs), 0);
        assert!(holds_on(&duel, &catalog, &ctx, one));
    }

    #[test]
    fn deck_tag_cards_distinct_counts_each_id_once() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());
        let distinct = r#"{"type": "DeckTagCards", "tag": "GCG_TAG_FOOD", "cmp": "Eq", "value": 1,
            "distinct": true}"#;

        assert!(holds_on(&duel, &catalog, &ctx, distinct));
    }

    #[test]
    fn cur_skill_dice_counts_the_dice_of_the_skill_row_without_energy() {
        let (catalog, duel, mut ctx) = ctx_on_status(any_event());
        let three = r#"{"type": "CurSkillDice", "cmp": "Eq", "value": 3}"#;
        ctx.event = Some(Event { skill: Some(SkillId(11013)), ..any_event() });

        assert!(holds_on(&duel, &catalog, &ctx, three));
    }

    #[test]
    fn passed_reads_whether_the_side_declared_the_end_of_its_round() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let own = r#"{"type": "Passed", "side": "Own"}"#;
        let theirs = r#"{"type": "Passed", "side": "Opponent"}"#;

        duel.fields[1].passed = true;

        assert!(!holds_on(&duel, &catalog, &ctx, own));
        assert!(holds_on(&duel, &catalog, &ctx, theirs));
    }

    #[test]
    fn event_on_side_reads_the_events_side_when_it_names_no_character() {
        let (catalog, duel, ctx) = ctx_on_status(Event::at(TriggerPoint::GainDice, Controller::B));
        let theirs = r#"{"type": "EventOnSide", "side": "Opponent"}"#;

        assert!(holds_on(&duel, &catalog, &ctx, theirs));
    }

    #[test]
    fn gain_dice_is_heard_once_per_die_an_effect_gives() {
        let catalog = holding(GcgCardType::OnStage, &counting("GainDice"));
        let mut duel = in_main(&catalog, [0, 0]);
        let own = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let theirs = create(&mut duel, &catalog, Controller::B, CARD, COMBAT);
        let two = Effect::GenDice { face: DiceGen::Omni, count: Value::Const(2) };

        run(&mut duel, &catalog, own, two);

        assert_eq!(count(&duel, own), 2);
        assert_eq!(count(&duel, theirs), 0);
    }

    #[test]
    fn a_normal_attack_by_a_holder_of_a_fall_attack_card_is_plunging() {
        let fall = TestCatalog::EVENT.0 + 5;
        let catalog = with_card(
            CardCatalog::for_tests().tags(fall, &["GCG_TAG_FALL_ATTACK"]),
            CARD,
            GcgCardType::OnStage,
            "",
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let on_a = Place::Status { on: Target::Active };
        let status = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let normal = Event {
            character: Some(a),
            skill: Some(SkillId(11011)),
            ..any_event()
        };

        let ctx = ScriptCtx {
            event: Some(normal),
            ..ScriptCtx::new(status, SkillId(0))
        };

        let plunging = r#"{"type": "PlungingAttack"}"#;
        let before = holds_on(&duel, &catalog, &ctx, plunging);

        create(&mut duel, &catalog, Controller::A, fall, on_a);

        assert!(!before);
        assert!(holds_on(&duel, &catalog, &ctx, plunging));
    }

    #[test]
    fn any_skill_of_a_holder_of_a_fall_attack_card_is_plunging() {
        let fall = TestCatalog::EVENT.0 + 5;
        let catalog = with_card(
            CardCatalog::for_tests().tags(fall, &["GCG_TAG_FALL_ATTACK"]),
            CARD,
            GcgCardType::OnStage,
            "",
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let status = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let elemental = Event {
            character: Some(a),
            skill: Some(SkillId(11012)),
            ..any_event()
        };

        let ctx = ScriptCtx {
            event: Some(elemental),
            ..ScriptCtx::new(status, SkillId(0))
        };

        let plunging = r#"{"type": "PlungingAttack"}"#;
        duel.fields[0].round_vars.switched_in.insert(a);
        let switched_in = holds_on(&duel, &catalog, &ctx, plunging);

        create(
            &mut duel,
            &catalog,
            Controller::A,
            fall,
            Place::Status { on: Target::Active },
        );

        assert!(!switched_in);
        assert!(holds_on(&duel, &catalog, &ctx, plunging));
    }

    #[test]
    fn plunging_attack_in_a_skills_own_effects_reads_the_running_skill() {
        let catalog = holding(GcgCardType::OnStage, "");
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let plunging = r#"{"type": "PlungingAttack"}"#;
        let running = |skill| ScriptCtx::new(a, SkillId(skill));
        let before = holds_on(&duel, &catalog, &running(11011), plunging);

        duel.fields[0].round_vars.switched_in.insert(a);

        assert!(!before);
        assert!(holds_on(&duel, &catalog, &running(11011), plunging));
        assert!(!holds_on(&duel, &catalog, &running(11012), plunging));
    }

    #[test]
    fn has_aura_reads_the_elements_on_the_first_character_target_names() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let b = duel.active(Controller::B).unwrap();
        let aura = &mut duel.character_mut(b).unwrap().aura;
        aura.apply(Element::Cryo, catalog.reactions(), &[]);
        let has = |element| {
            format!(r#"{{"type": "HasAura", "target": "OpponentActive", "element": "{element}"}}"#)
        };

        assert!(holds_on(&duel, &catalog, &ctx, &has("Cryo")));
        assert!(!holds_on(&duel, &catalog, &ctx, &has("Pyro")));
    }

    #[test]
    fn switched_from_reads_the_character_a_switch_left() {
        let body = r#""triggers": [{"point": "AfterSwitch",
            "when": {"type": "SwitchedFrom", "card": 1101},
            "then": [{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]}]"#;
        let catalog = holding(GcgCardType::OnStage, body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        give_omni(&mut duel, Controller::B, 8);
        let status = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let to = |duel: &Duel, slot: usize| Operation::SelectOnStage {
            character: duel.field(Controller::A).characters[slot],
            dice: vec![0],
        };
        let pass_b = Operation::Pass;

        duel.apply(&catalog, Controller::A, to(&duel, 1), T0)
            .unwrap();
        duel.apply(&catalog, Controller::B, pass_b, T0).unwrap();
        duel.apply(&catalog, Controller::A, to(&duel, 0), T0)
            .unwrap();

        assert_eq!(count(&duel, status), 1);
    }

    #[test]
    fn decreased_by_this_reads_a_switch_whose_cost_this_card_cut() {
        let body = r#""usage": {"count": 2},
            "modifiers": [{"type": "ChangeCharacterReviseCost", "delta": -1}],
            "triggers": [{"point": "AfterSwitch", "when": {"type": "DecreasedByThis"},
                "then": [{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]}]"#;
        let catalog = holding(GcgCardType::OnStage, body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let status = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let character = duel.field(Controller::A).characters[2];
        let switch = Operation::SelectOnStage { character, dice: Vec::new() };
        let by_effect = Effect::ChangeOnstage { to: SwitchTo::Next };

        run(&mut duel, &catalog, status, by_effect);
        let after_effect = count(&duel, status);
        duel.apply(&catalog, Controller::A, switch, T0).unwrap();

        assert_eq!(after_effect, 0);
        assert_eq!(count(&duel, status), 1);
    }

    #[test]
    fn draw_is_heard_once_per_card_an_effect_draws() {
        let catalog = holding(GcgCardType::OnStage, &counting("Draw"));
        let mut duel = in_main(&catalog, [0, 0]);
        let own = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);
        let theirs = create(&mut duel, &catalog, Controller::B, CARD, COMBAT);
        let two = Effect::Draw {
            count: Value::Const(2),
            filter: None,
            side: Side::Own,
            extreme_cost: false,
        };

        run(&mut duel, &catalog, own, two);

        assert_eq!(count(&duel, own), 2);
        assert_eq!(count(&duel, theirs), 0);
    }

    #[test]
    fn the_end_phase_draws_are_heard() {
        let catalog = holding(GcgCardType::OnStage, &counting("Draw"));
        let mut duel = in_main(&catalog, [0, 0]);
        let own = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);

        duel.enter_end(&catalog);

        assert_eq!(count(&duel, own), 2);
    }

    #[test]
    fn cur_card_not_in_starting_deck_reads_the_named_sides_starting_deck() {
        let (catalog, mut duel, mut ctx) = ctx_on_status(any_event());
        let from_deck = duel.fields[0].deck[0];
        let created = ctx.this;
        let own = r#"{"type": "CurCardNotInStartingDeck", "side": "Own"}"#;
        let theirs = r#"{"type": "CurCardNotInStartingDeck", "side": "Opponent"}"#;
        duel.starting_decks[1].clear();

        ctx.event.as_mut().unwrap().card = Some(from_deck);
        assert!(!holds_on(&duel, &catalog, &ctx, own));
        assert!(holds_on(&duel, &catalog, &ctx, theirs));
        ctx.event.as_mut().unwrap().card = Some(created);
        assert!(holds_on(&duel, &catalog, &ctx, own));
    }

    #[test]
    fn damaged_by_tag_reads_the_tags_of_the_character_that_dealt_the_hit() {
        let attacker = {
            let (_, duel, _) = ctx_on_status(any_event());
            duel.active(Controller::B).unwrap()
        };

        let hit = Event {
            by: Some(attacker),
            ..Event::at(TriggerPoint::TakeDamage, Controller::A)
        };

        let (catalog, duel, ctx) = ctx_on_status(hit);
        let cryo = r#"{"type": "DamagedByTag", "tag": "GCG_TAG_ELEMENT_CRYO"}"#;
        let hydro = r#"{"type": "DamagedByTag", "tag": "GCG_TAG_ELEMENT_HYDRO"}"#;
        let (_, _, unnamed) = ctx_on_status(any_event());

        assert!(holds_on(&duel, &catalog, &ctx, cryo));
        assert!(!holds_on(&duel, &catalog, &ctx, hydro));
        assert!(!holds_on(&duel, &catalog, &unnamed, cryo));
    }

    #[test]
    fn damaged_by_reads_the_hits_dealer_else_the_source_of_the_damage_being_revised() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());
        let b = duel.active(Controller::B).unwrap();
        let taken = ScriptCtx {
            event: Some(Event {
                by: Some(b),
                character: Some(duel.active(Controller::A).unwrap()),
                ..Event::at(TriggerPoint::TakeDamage, Controller::A)
            }),
            ..ctx.clone()
        };

        let revised = ScriptCtx {
            event: Some(Event {
                character: Some(b),
                ..Event::at(TriggerPoint::DealDamage, Controller::B)
            }),
            ..ctx
        };

        let cryo = r#"{"type": "DamagedBy", "cards": [1201, 1101]}"#;
        let hydro = r#"{"type": "DamagedBy", "cards": [1201]}"#;

        assert!(holds_on(&duel, &catalog, &taken, cryo));
        assert!(!holds_on(&duel, &catalog, &taken, hydro));
        assert!(holds_on(&duel, &catalog, &revised, cryo));
    }

    #[test]
    fn hand_cards_counts_the_owners_hand_cards_carrying_any_of_the_tags() {
        let food = TestCatalog::EVENT.0 + 4;
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        duel.fields[0].hand.clear();
        for _ in 0..2 {
            create(&mut duel, &catalog, Controller::A, food, Place::Hand);
        }

        create(
            &mut duel,
            &catalog,
            Controller::A,
            TestCatalog::EVENT.0,
            Place::Hand,
        );
        let foods = r#"{"type": "HandCards", "tags": ["GCG_TAG_FOOD", "GCG_TAG_WEAPON"],
            "cmp": "Eq", "value": 2}"#;

        assert!(holds_on(&duel, &catalog, &ctx, foods));
    }

    #[test]
    fn marked_reads_the_marks_this_card_holds() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let empowered = r#"{"type": "Marked", "mark": "Empowerment"}"#;
        let before = holds_on(&duel, &catalog, &ctx, empowered);

        let marks = &mut duel.cards.get_mut(&ctx.this).unwrap().marks;
        marks.insert(CardMark::Empowerment, 1);

        assert!(!before);
        assert!(holds_on(&duel, &catalog, &ctx, empowered));
    }

    #[test]
    fn event_about_holder_holds_only_for_the_character_the_card_is_attached_to() {
        let catalog = holding(GcgCardType::State, "");
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let status = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let about = |character| ScriptCtx {
            event: Some(Event { character: Some(character), ..any_event() }),
            ..ScriptCtx::new(status, SkillId(0))
        };

        assert!(duel.holds(&catalog, &about(own[0]), &Condition::EventAboutHolder));
        assert!(!duel.holds(&catalog, &about(own[1]), &Condition::EventAboutHolder));
    }

    #[test]
    fn defeated_and_hand_mark_kinds_count_the_owners_fallen_and_its_kinds_of_hand_mark() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let own = duel.field(Controller::A).characters.clone();
        set_hp(&mut duel, own[2], 0);
        let hand = duel.field(Controller::A).hand.clone();
        duel.cards
            .get_mut(&hand[0])
            .unwrap()
            .marks
            .insert(CardMark::CostReduction, 2);
        duel.cards
            .get_mut(&hand[1])
            .unwrap()
            .marks
            .insert(CardMark::CostReduction, 1);
        duel.cards.get_mut(&hand[2]).unwrap().invalidated = true;
        let count = |count| duel.value(&catalog, &ctx, Value::Count { count, of: Side::Own });

        assert_eq!(count(Count::Defeated), 1);
        assert_eq!(count(Count::HandMarkKinds), 2);
    }

    #[test]
    fn hand_matching_counts_the_hand_cards_its_filter_takes() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let hand = duel.field(Controller::A).hand.clone();
        let id = duel.cards[&hand[0]].id;
        let copies = hand
            .iter()
            .filter(|card| duel.cards[*card].id == id)
            .count();
        let theirs = duel.field(Controller::B).hand[0];
        for card in [hand[1], theirs] {
            duel.cards
                .get_mut(&card)
                .unwrap()
                .marks
                .insert(CardMark::Empowerment, 1);
        }

        let matching = |filter: &str, count: usize| {
            format!(
                r#"{{"type": "HandMatching", "filter": {filter}, "cmp": "Eq", "value": {count}}}"#
            )
        };

        let by_id = format!(r#"{{"card": {}}}"#, id.0);

        assert!(holds_on(&duel, &catalog, &ctx, &matching(&by_id, copies)));
        let empowered = matching(r#"{"mark": "Empowerment"}"#, 1);
        assert!(holds_on(&duel, &catalog, &ctx, &empowered));
        let increased = matching(r#"{"mark": "CostIncrease"}"#, 0);
        assert!(holds_on(&duel, &catalog, &ctx, &increased));
    }

    #[test]
    fn card_and_in_play_values_read_a_token_of_a_named_card_or_of_a_sides_card() {
        let catalog = holding(GcgCardType::Summon, "");
        let mut duel = in_main(&catalog, [0, 0]);
        let ours = create(
            &mut duel,
            &catalog,
            Controller::A,
            CARD,
            Place::Summon { side: Side::Own },
        );
        let theirs = create(
            &mut duel,
            &catalog,
            Controller::B,
            CARD,
            Place::Summon { side: Side::Own },
        );
        duel.cards.get_mut(&ours).unwrap().tokens.insert(STAT, 3);
        duel.cards.get_mut(&theirs).unwrap().tokens.insert(STAT, 5);
        let ctx = ScriptCtx {
            targets: vec![ours],
            ..ScriptCtx::new(ours, SkillId(0))
        };

        let read = |json: &str| duel.value(&catalog, &ctx, serde_json::from_str(json).unwrap());

        assert_eq!(read(r#"{"card": "Selected", "token": 100}"#), 3);
        assert_eq!(
            read(r#"{"in_play": 900001, "token": 100, "side": "Opponent"}"#),
            5
        );
        assert_eq!(read(r#"{"in_play": 900001, "token": 100}"#), 3);
        assert_eq!(read(r#"{"token": 100}"#), 3);
    }

    #[test]
    fn shielded_reads_shield_points_in_any_token_but_not_a_reduction_of_one_a_hit() {
        let shield = r#""modifiers": [{"type": "AddShield", "token": 8, "points": 1}]"#;
        let reduction = r#""usage": {"count": 2},
            "modifiers": [{"type": "AddShield", "token": 8, "limit_one_times": 1}]"#;
        let catalog = with_card(CardCatalog::for_tests(), CARD, GcgCardType::OnStage, shield);
        let catalog = with_card(catalog, OTHER, GcgCardType::OnStage, reduction).build();
        let mut duel = in_main(&catalog, [0, 0]);
        let reduced = create(&mut duel, &catalog, Controller::A, OTHER, COMBAT);
        let ctx = ScriptCtx::new(reduced, SkillId(0));
        let active = r#"{"type": "Shielded", "target": "Active"}"#;
        let standby = r#"{"type": "Shielded", "target": "Standby"}"#;

        let by_reduction = holds_on(&duel, &catalog, &ctx, active);
        let attached = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let by_status = holds_on(&duel, &catalog, &ctx, active);
        let tokens = &mut duel.cards.get_mut(&attached).unwrap().tokens;
        tokens.insert(TokenKey::LIFE, 0);
        let emptied = holds_on(&duel, &catalog, &ctx, active);
        create(&mut duel, &catalog, Controller::A, CARD, COMBAT);

        assert!(!by_reduction);
        assert!(by_status && !emptied);
        assert!(holds_on(&duel, &catalog, &ctx, active));
        assert!(!holds_on(&duel, &catalog, &ctx, standby));
    }

    #[test]
    fn event_character_has_tag_reads_the_row_of_the_events_character() {
        let (catalog, duel, _) = ctx_on_status(any_event());
        let a = duel.active(Controller::A).unwrap();
        let ctx = ScriptCtx {
            event: Some(Event { character: Some(a), ..any_event() }),
            ..ScriptCtx::new(a, SkillId(0))
        };

        let tagged = |tag: &str| format!(r#"{{"type": "EventCharacterHasTag", "tag": "{tag}"}}"#);

        assert!(holds_on(
            &duel,
            &catalog,
            &ctx,
            &tagged("GCG_TAG_ELEMENT_CRYO")
        ));
        assert!(!holds_on(
            &duel,
            &catalog,
            &ctx,
            &tagged("GCG_TAG_ELEMENT_HYDRO")
        ));
    }

    #[test]
    fn target_holds_tag_reads_the_rows_of_the_cards_its_character_holds() {
        let catalog = with_card(CardCatalog::for_tests(), CARD, GcgCardType::Modify, "")
            .tags(CARD, &["GCG_TAG_TALENT"])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let held = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let about = |character| ScriptCtx {
            event: Some(Event { character: Some(character), ..any_event() }),
            ..ScriptCtx::new(held, SkillId(0))
        };
        let talent =
            r#"{"type": "TargetHoldsTag", "target": "EventCharacter", "tag": "GCG_TAG_TALENT"}"#;
        let weapon =
            r#"{"type": "TargetHoldsTag", "target": "EventCharacter", "tag": "GCG_TAG_WEAPON"}"#;

        let active = duel.active(Controller::A).unwrap();
        let standby = duel.field(Controller::A).characters[1];

        assert!(holds_on(&duel, &catalog, &about(active), talent));
        assert!(!holds_on(&duel, &catalog, &about(active), weapon));
        assert!(!holds_on(&duel, &catalog, &about(standby), talent));
        assert!(!holds_on(&duel, &catalog, &about(held), talent));
    }

    #[test]
    fn character_is_reads_the_id_the_character_has_now() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let active = duel.active(Controller::A).unwrap();
        let is =
            |id: u32| format!(r#"{{"type": "CharacterIs", "target": "Active", "card": {id}}}"#);

        let before = holds_on(&duel, &catalog, &ctx, &is(1101));
        duel.cards.get_mut(&active).unwrap().id = CardId(1201);

        assert!(before);
        assert!(!holds_on(&duel, &catalog, &ctx, &is(1101)));
        assert!(holds_on(&duel, &catalog, &ctx, &is(1201)));
    }

    #[test]
    fn cur_card_is_this_holds_only_for_the_card_running_the_script() {
        let (catalog, mut duel, mut ctx) = ctx_on_status(any_event());
        let copy = duel.add_card(CardId(CARD), Controller::A, Zone::Hand);
        let this = r#"{"type": "CurCardIsThis"}"#;

        let without = holds_on(&duel, &catalog, &ctx, this);
        ctx.event = Some(Event { card: Some(copy), ..any_event() });
        let other = holds_on(&duel, &catalog, &ctx, this);
        ctx.event = Some(Event { card: Some(ctx.this), ..any_event() });

        assert!(!without && !other);
        assert!(holds_on(&duel, &catalog, &ctx, this));
    }

    #[test]
    fn any_character_hp_holds_when_one_living_character_of_the_owner_matches() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let own = duel.field(Controller::A).characters.clone();
        let foe = duel.active(Controller::B).unwrap();
        let low = r#"{"type": "AnyCharacterHp", "cmp": "Le", "value": 5}"#;

        set_hp(&mut duel, foe, 3);
        let theirs = holds_on(&duel, &catalog, &ctx, low);
        set_hp(&mut duel, own[2], 0);
        let defeated = holds_on(&duel, &catalog, &ctx, low);
        set_hp(&mut duel, own[1], 5);

        assert!(!theirs);
        assert!(!defeated);
        assert!(holds_on(&duel, &catalog, &ctx, low));
    }

    #[test]
    fn acting_holds_only_on_the_owners_turn_in_the_action_phase() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let theirs = create(&mut duel, &catalog, Controller::B, CARD, COMBAT);
        let acting = r#"{"type": "Acting"}"#;

        assert!(holds_on(&duel, &catalog, &ctx, acting));
        let ctx = ScriptCtx::new(theirs, SkillId(0));
        assert!(!holds_on(&duel, &catalog, &ctx, acting));
    }

    #[test]
    fn damage_to_opponent_reads_whose_character_the_hit_goes_to() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());
        let status = ctx.this;
        let hit = |target| ScriptCtx {
            event: Some(Event { target: Some(target), ..any_event() }),
            ..ScriptCtx::new(status, SkillId(0))
        };
        let [ours, theirs] = Controller::ALL.map(|side| duel.field(side).characters[1]);
        let opposing = r#"{"type": "DamageToOpponent"}"#;

        assert!(holds_on(&duel, &catalog, &hit(theirs), opposing));
        assert!(!holds_on(&duel, &catalog, &hit(ours), opposing));
    }

    #[test]
    fn switched_from_holder_reads_whether_the_switch_left_the_cards_holder() {
        let (catalog, mut duel, _) = ctx_on_status(any_event());
        let attached = create(&mut duel, &catalog, Controller::A, CARD, ON_CHARACTER);
        let own = duel.field(Controller::A).characters.clone();
        let left = |from| ScriptCtx {
            event: Some(Event {
                character: Some(own[2]),
                from: Some(from),
                ..Event::at(TriggerPoint::AfterSwitch, Controller::A)
            }),
            ..ScriptCtx::new(attached, SkillId(0))
        };

        assert!(duel.holds(&catalog, &left(own[0]), &Condition::SwitchedFromHolder));
        assert!(!duel.holds(&catalog, &left(own[1]), &Condition::SwitchedFromHolder));
    }

    #[test]
    fn hand_outside_starting_deck_looks_for_a_hand_card_the_deck_did_not_start_with() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let outside = Condition::HandOutsideStartingDeck;
        let before = duel.holds(&catalog, &ctx, &outside);

        let support = TestCatalog::SUPPORT.0;
        create(&mut duel, &catalog, Controller::A, support, Place::Hand);

        assert!(!before);
        assert!(duel.holds(&catalog, &ctx, &outside));
    }

    #[test]
    fn played_with_tag_counts_the_owners_plays_of_tagged_cards_this_match() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let food = CardId(TestCatalog::EVENT.0 + 4);
        let played = &mut duel.fields[Controller::A.index()].played;
        played.insert(food, 2);
        played.insert(TestCatalog::EVENT, 3);
        let foods = |count: u32| {
            format!(
                r#"{{"type": "PlayedWithTag", "tag": "GCG_TAG_FOOD", "cmp": "Eq",
                    "value": {count}}}"#
            )
        };

        assert!(holds_on(&duel, &catalog, &ctx, &foods(2)));
        assert!(!holds_on(&duel, &catalog, &ctx, &foods(5)));
    }

    #[test]
    fn an_event_card_value_reads_the_id_of_the_events_cur_card() {
        let (catalog, duel, ctx) = ctx_on_status(any_event());
        let hand = duel.field(Controller::A).hand[0];
        let ctx = ScriptCtx {
            event: Some(Event { card: Some(hand), ..any_event() }),
            ..ctx
        };

        let card = Value::Event { event: EventValue::Card };

        let id = i32::try_from(duel.cards[&hand].id.0).unwrap();
        assert_eq!(duel.value(&catalog, &ctx, card), id);
    }

    #[test]
    fn an_event_card_cost_value_reads_the_current_dice_cost_of_the_events_cur_card() {
        let (catalog, mut duel, ctx) = ctx_on_status(any_event());
        let card = duel.add_card(TestCatalog::EVENT, Controller::A, Zone::Removed);
        let marks = &mut duel.cards.get_mut(&card).unwrap().marks;
        marks.insert(CardMark::CostIncrease, 2);
        let ctx = ScriptCtx {
            event: Some(Event { card: Some(card), ..any_event() }),
            ..ctx
        };

        let cost = Value::Event { event: EventValue::CardCost };

        assert_eq!(duel.value(&catalog, &ctx, cost), 3);
    }

    #[test]
    fn an_in_hand_trigger_is_heard_only_while_its_card_is_in_the_hand() {
        let body = r#""triggers": [{"point": "AfterSkill", "in_hand": true, "then": [
            {"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]}]"#;
        let catalog = holding(GcgCardType::Event, body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let held = create(&mut duel, &catalog, Controller::A, CARD, Place::Hand);
        let in_play = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);

        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        assert_eq!(count(&duel, held), 1);
        assert_eq!(count(&duel, in_play), 0);
    }

    #[test]
    fn after_play_card_is_not_heard_by_what_the_played_card_created() {
        let create_other = format!(
            r#""on_use": [{{"type": "CreateCard", "card": {OTHER},
                "place": {{"type": "CombatStatus", "side": "Own"}}}}]"#
        );
        let catalog = with_card(
            with_card(
                CardCatalog::for_tests(),
                CARD,
                GcgCardType::Event,
                &create_other,
            ),
            OTHER,
            GcgCardType::OnStage,
            &counting("AfterPlayCard"),
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let play = |duel: &mut Duel| {
            let card = create(duel, &catalog, Controller::A, CARD, Place::Hand);
            let op = Operation::PlayCard {
                card,
                dice: vec![0],
                targets: Vec::new(),
                replace: None,
            };
            duel.apply(&catalog, Controller::A, op, T0).unwrap();
        };

        play(&mut duel);
        let status = duel.field(Controller::A).combat_statuses[0];
        let first = count(&duel, status);
        play(&mut duel);

        assert_eq!(first, 0);
        assert_eq!(count(&duel, status), 1);
    }

    #[test]
    fn deal_and_take_damage_carry_the_damage_dealt() {
        let body = r#""triggers": [{"point": "DealDamage", "then": [{"type": "ChangeCardVar",
            "token": 100, "op": "Add", "value": {"event": "Amount"}}]}]"#;
        let catalog = holding(GcgCardType::OnStage, body);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let mine = create(&mut duel, &catalog, Controller::A, CARD, COMBAT);

        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        duel.apply(&catalog, Controller::A, normal, T0).unwrap();

        assert_eq!(count(&duel, mine), 2);
    }
}
