use crate::catalog::CardCatalog;
use crate::damage::{Damage, DamageElement};
use crate::dice::{Dice, DieFace};
use crate::ids::{CardGuid, CardId, Controller, TokenKey};
use crate::output::{Msg, Reason};
use crate::resolve::{Action, SkillUse};
use crate::script::{
    CardFilter, DiceGen, Effect, Modifier, Place, Side, SwitchTo, Target, TriggerPoint, Value,
    VarOp,
};
use crate::state::{Duel, EndReason, Life, Zone};
use crate::trigger::{Event, ScriptCtx};

/// Official `GCGRule` `summon_zone_max_size`.
const SUMMONS_MAX: usize = 4;
/// Official `GCGRule` `assit_zone_max_size`.
pub(crate) const SUPPORTS_MAX: usize = 4;
/// Official `GCGRule` `max_dice_num`.
const DICE_MAX: usize = 16;

impl Duel {
    /// Runs one script effect; what it sets off comes back to go first.
    pub(crate) fn run_effect(
        &mut self,
        catalog: &CardCatalog,
        ctx: &ScriptCtx,
        effect: &Effect,
    ) -> Vec<Action> {
        let owner = self.owner(ctx.this);
        let amount = |duel: &Self, value: Value| duel.value(catalog, ctx, value).max(0);
        match effect {
            Effect::Damage {
                element,
                amount: value,
                target,
            } => {
                let amount = amount(self, *value).unsigned_abs();
                self.living(ctx, *target)
                    .into_iter()
                    .map(|target| {
                        Action::Damage(Damage {
                            source: ctx.this,
                            target,
                            element: *element,
                            amount,
                            skill: ctx.skill,
                            from_seq: ctx.from_seq,
                        })
                    })
                    .collect()
            }

            Effect::Heal {
                amount: value,
                target,
            } => {
                let amount = amount(self, *value).unsigned_abs();
                for target in self.living(ctx, *target) {
                    self.heal(target, amount);
                }
                Vec::new()
            }

            Effect::Revive { hp, target } => {
                let hp = amount(self, *hp).unsigned_abs();
                for target in self.targets(ctx, *target) {
                    self.revive(target, hp);
                }
                Vec::new()
            }

            Effect::AttachElement { element, target } => {
                let mut actions = Vec::new();
                for target in self.living(ctx, *target) {
                    let Some(reaction) = self.react(catalog, target, *element) else {
                        continue;
                    };
                    self.stats[owner.index()].reactions += 1;
                    self.result_seq += 1;
                    let seq = self.result_seq;
                    self.emit(Msg::NoDamageSkillResult {
                        seq,
                        from_seq: ctx.from_seq,
                        source: ctx.this,
                        target,
                        skill: ctx.skill,
                        element: DamageElement::Of(*element),
                        reaction: reaction.skill,
                    });

                    actions.extend([
                        Action::ReactionBegin {
                            card: target,
                            skill: reaction.skill,
                        },
                        Action::UseSkill {
                            source: ctx.this,
                            skill: reaction.skill,
                            from_seq: seq,
                            use_kind: SkillUse::Effect,
                            reacted: Some(target),
                        },
                        Action::ReactionEnd {
                            skill: reaction.skill,
                        },
                    ]);
                    let event = Event {
                        character: self.own_character(ctx.this).or(Some(ctx.this)),
                        skill: Some(reaction.skill),
                        ..Event::at(TriggerPoint::Reaction, owner)
                    };
                    actions.push(Action::Fire(event));
                }

                actions
            }

            Effect::CreateCard {
                card,
                place,
                max_stack,
            } => self.create_card(catalog, ctx, *card, *place, *max_stack),

            Effect::DestroyCard { target } => {
                let mut actions = Vec::new();
                for card in self.targets(ctx, *target) {
                    if self.in_play(card) && self.cards[&card].character.is_none() {
                        actions.extend(self.leave_play(catalog, card, Reason::Effect));
                    }
                }

                actions
            }

            Effect::TransferModifyCard { target } => {
                let to = self.living(ctx, *target).into_iter().next();
                if let Some(to) = to {
                    self.transfer(ctx.this, to);
                }
                Vec::new()
            }

            Effect::Draw { count, filter } => {
                let count = amount(self, *count).unsigned_abs() as usize;
                let drawn = self.pick_draws(catalog, owner, count, filter.as_ref());
                self.draw_cards(owner, drawn);
                Vec::new()
            }

            Effect::GenDice { face, count } => {
                let count = amount(self, *count).unsigned_abs() as usize;
                self.gen_dice(owner, *face, count);
                Vec::new()
            }

            Effect::Reroll { times } => {
                let times = u8::try_from(amount(self, *times)).unwrap_or(u8::MAX);
                let pending = &mut self.pending_rerolls[owner.index()];
                *pending = pending.saturating_add(times);
                Vec::new()
            }

            Effect::AbsorbUnusedDice { max, token } => {
                let max = amount(self, *max).unsigned_abs() as usize;
                self.absorb_dice(catalog, ctx.this, max, *token)
            }

            Effect::Charge {
                amount: value,
                target,
            } => {
                let delta = self.value(catalog, ctx, *value);
                for target in self.living(ctx, *target) {
                    self.charge(target, delta);
                }
                Vec::new()
            }

            Effect::TransferEnergy { from, to } => {
                let from = self.living(ctx, *from);
                let to = self.living(ctx, *to);
                self.transfer_energy(&from, &to);
                Vec::new()
            }

            Effect::ChangeOnstage { to } => match self.switching(ctx, *to) {
                Some((side, step_back)) => self.change_onstage(catalog, side, step_back),
                None => Vec::new(),
            },

            Effect::ChangeCardVar { token, op, value } => {
                let value = self.value(catalog, ctx, *value);
                let before = self.cards[&ctx.this]
                    .tokens
                    .get(token)
                    .copied()
                    .unwrap_or(0);
                let after = match op {
                    VarOp::Set => value,
                    VarOp::Add => before.saturating_add(value),
                    VarOp::Sub => before.saturating_sub(value),
                };
                self.set_token(catalog, ctx.this, *token, after, Reason::Effect)
            }

            Effect::DamageRevise { .. } => Vec::new(),

            Effect::FinishDuel { winner } => {
                let winner = match winner {
                    Side::Own => owner,
                    Side::Opponent => owner.other(),
                };
                self.finish(Some(winner), EndReason::Effect);
                Vec::new()
            }
        }
    }

    /// The cards `target` names for this script, defeated characters included.
    pub(crate) fn targets(&self, ctx: &ScriptCtx, target: Target) -> Vec<CardGuid> {
        let owner = self.owner(ctx.this);
        let standby = |side: Controller| -> Vec<CardGuid> {
            let active = self.active(side);
            self.fields[side.index()]
                .characters
                .iter()
                .copied()
                .filter(|guid| Some(*guid) != active)
                .collect()
        };
        match target {
            Target::This => vec![ctx.this],
            Target::Character => self.cur_character(ctx.this).into_iter().collect(),
            Target::Active => self.active(owner).into_iter().collect(),
            Target::Standby => standby(owner),
            Target::AllCharacters => self.fields[owner.index()].characters.clone(),
            Target::OpponentActive => self.active(owner.other()).into_iter().collect(),
            Target::OpponentStandby => standby(owner.other()),
            Target::OpponentCharacters => self.fields[owner.other().index()].characters.clone(),
            Target::EventCharacter => ctx
                .event
                .as_ref()
                .and_then(|event| event.character)
                .into_iter()
                .collect(),
            Target::EventCharacterOthers => {
                let Some(character) = ctx.event.as_ref().and_then(|event| event.character) else {
                    return Vec::new();
                };
                let mut others = self.fields[self.owner(character).index()]
                    .characters
                    .clone();
                others.retain(|guid| *guid != character);
                others
            }
        }
    }

    fn living(&self, ctx: &ScriptCtx, target: Target) -> Vec<CardGuid> {
        let mut targets = self.targets(ctx, target);
        targets.retain(|guid| self.life(*guid) == Some(Life::Alive));

        targets
    }

    fn heal(&mut self, target: CardGuid, amount: u32) {
        let owner = self.owner(target);
        let character = self
            .character_mut(target)
            .expect("living targets are characters");
        let before = character.hp;
        character.hp = (before + amount).min(character.max_hp);
        let after = character.hp;
        if after == before {
            return;
        }

        self.stats[owner.index()].healing_received += after - before;
        self.emit_token(target, TokenKey::HP, before, after, Reason::EffectHeal);
    }

    fn revive(&mut self, target: CardGuid, hp: u32) {
        let Some(character) = self.character_mut(target) else {
            return;
        };
        if character.life != Life::Defeated || hp == 0 {
            return;
        }

        character.life = Life::Alive;
        character.hp = hp.min(character.max_hp);
        let after = character.hp;
        self.emit_token(target, TokenKey::HP, 0, after, Reason::EffectRevive);
    }

    fn charge(&mut self, target: CardGuid, delta: i32) {
        let character = self
            .character_mut(target)
            .expect("living targets are characters");
        let before = character.energy;
        character.energy = before
            .saturating_add_signed(delta)
            .min(character.max_energy);
        let after = character.energy;
        if after != before {
            self.emit_token(target, TokenKey::ENERGY, before, after, Reason::Effect);
        }
    }

    /// One point from the first giver that has some to the first taker with room.
    fn transfer_energy(&mut self, from: &[CardGuid], to: &[CardGuid]) {
        let giver = from
            .iter()
            .copied()
            .find(|guid| self.character(*guid).is_some_and(|state| state.energy > 0));
        let Some(giver) = giver else {
            return;
        };
        let taker = to.iter().copied().find(|guid| {
            *guid != giver
                && self
                    .character(*guid)
                    .is_some_and(|state| state.energy < state.max_energy)
        });
        let Some(taker) = taker else {
            return;
        };

        self.charge(giver, -1);
        self.charge(taker, 1);
    }

    /// Moves an attached card to another living character of its owner.
    fn transfer(&mut self, card: CardGuid, to: CardGuid) {
        let Some(from) = self.cards[&card].attached_to else {
            return;
        };
        let owner = self.owner(card);
        if from == to || self.owner(to) != owner {
            return;
        }

        self.character_mut(from)
            .expect("attached to a character")
            .attachments
            .retain(|guid| *guid != card);
        self.emit(Msg::ModifyRemove {
            controller: owner,
            owner: from,
            cards: vec![card],
            reason: Reason::Effect,
        });
        self.character_mut(to)
            .expect("living targets are characters")
            .attachments
            .push(card);
        self.cards.get_mut(&card).expect("in play").attached_to = Some(to);
        self.emit(Msg::ModifyAdd {
            controller: owner,
            owner: to,
            cards: vec![card],
            reason: Reason::Effect,
        });
    }

    /// The top `count` deck cards, or with a filter the matching ones nearest the top.
    fn pick_draws(
        &self,
        catalog: &CardCatalog,
        owner: Controller,
        count: usize,
        filter: Option<&CardFilter>,
    ) -> Vec<CardGuid> {
        let matches = |guid: &CardGuid| {
            let Some(filter) = filter else {
                return true;
            };
            let Some(def) = catalog.card(self.cards[guid].id) else {
                return false;
            };
            filter.kind.is_none_or(|kind| def.kind == kind)
                && filter.tag.as_ref().is_none_or(|tag| def.tags.contains(tag))
        };

        self.fields[owner.index()]
            .deck
            .iter()
            .rev()
            .copied()
            .filter(matches)
            .take(count)
            .collect()
    }

    fn gen_dice(&mut self, owner: Controller, face: DiceGen, count: usize) {
        let face = match face {
            DiceGen::Omni => DieFace::Omni,
            DiceGen::Of(element) => DieFace::Of(element),
            DiceGen::ActiveElement => {
                let element = self
                    .active(owner)
                    .and_then(|active| self.character_element(active));
                let Some(element) = element else {
                    return;
                };
                DieFace::Of(element)
            }
        };
        let before = self.fields[owner.index()].dice.faces().to_vec();
        let room = DICE_MAX.saturating_sub(before.len()).min(count);
        if room == 0 {
            return;
        }

        let mut after = before.clone();
        after.extend(std::iter::repeat_n(face, room));
        let mut dice = Dice::new(after);
        dice.sort(&self.dice_priority(owner));
        let after = dice.faces().to_vec();
        self.fields[owner.index()].dice = dice;
        self.emit(Msg::AddDice {
            controller: owner,
            before,
            after,
            reason: Reason::Effect,
        });
    }

    /// Takes up to `max` of the owner's dice from the end and adds the count to `token`.
    fn absorb_dice(
        &mut self,
        catalog: &CardCatalog,
        card: CardGuid,
        max: usize,
        token: TokenKey,
    ) -> Vec<Action> {
        let owner = self.owner(card);
        let held = self.fields[owner.index()].dice.len();
        let taken = max.min(held);
        if taken == 0 {
            return Vec::new();
        }

        let selected: Vec<u32> = (held - taken..held)
            .map(|index| u32::try_from(index).expect("a handful of dice"))
            .collect();
        self.fields[owner.index()].dice.remove(&selected);
        self.emit(Msg::CostDice {
            controller: owner,
            selected,
            reason: Reason::Effect,
        });
        let before = self.cards[&card].tokens.get(&token).copied().unwrap_or(0);
        let after = before.saturating_add(i32::try_from(taken).expect("a handful of dice"));

        self.set_token(catalog, card, token, after, Reason::Effect)
    }

    /// The side `to` switches and whether it steps back; `None` when nothing switches.
    fn switching(&self, ctx: &ScriptCtx, to: SwitchTo) -> Option<(Controller, bool)> {
        let owner = self.owner(ctx.this);
        match to {
            SwitchTo::Next => Some((owner, false)),
            SwitchTo::Previous => Some((owner, true)),
            SwitchTo::OpponentNext => Some((owner.other(), false)),
            SwitchTo::OpponentPrevious => Some((owner.other(), true)),
            SwitchTo::EventCharacterNext => {
                let character = ctx.event.as_ref()?.character?;
                let side = self.owner(character);
                let active = self.active(side) == Some(character);
                (active && self.life(character) == Some(Life::Alive)).then_some((side, false))
            }
        }
    }

    /// Switches `side`'s active character to the next living one, wrapping.
    fn change_onstage(
        &mut self,
        catalog: &CardCatalog,
        side: Controller,
        step_back: bool,
    ) -> Vec<Action> {
        let field = &self.fields[side.index()];
        let Some(from) = field.active else {
            return Vec::new();
        };
        let count = field.characters.len();
        let next = (1..count)
            .map(|step| match step_back {
                false => (from + step) % count,
                true => (from + count - step) % count,
            })
            .find(|slot| self.life(field.characters[*slot]) == Some(Life::Alive));
        let Some(slot) = next else {
            return Vec::new();
        };

        let card = field.characters[slot];
        self.fields[side.index()].active = Some(slot);
        self.emit(Msg::SelectOnStage {
            controller: side,
            card,
            reason: Reason::Effect,
        });
        let event = Event {
            character: Some(card),
            ..Event::at(TriggerPoint::AfterSwitch, side)
        };

        self.collect(catalog, &event)
    }

    /// Sets a token; a `LIFE` reaching 0 takes the card out of play, as official `onTokenChange`.
    pub(crate) fn set_token(
        &mut self,
        catalog: &CardCatalog,
        card: CardGuid,
        token: TokenKey,
        after: i32,
        reason: Reason,
    ) -> Vec<Action> {
        let tokens = &mut self.cards.get_mut(&card).expect("token cards exist").tokens;
        let before = tokens.insert(token, after).unwrap_or(0);
        if before != after {
            self.emit(Msg::TokenChange {
                card,
                token,
                before,
                after,
                reason,
            });
        }

        if token == TokenKey::LIFE && after <= 0 && self.in_play(card) {
            return self.leave_play(catalog, card, reason);
        }

        Vec::new()
    }

    /// Takes `count` usages from a card that has a `LIFE` token.
    pub(crate) fn consume(
        &mut self,
        catalog: &CardCatalog,
        card: CardGuid,
        count: u8,
    ) -> Vec<Action> {
        if !self.in_play(card) {
            return Vec::new();
        }
        let Some(&life) = self.cards[&card].tokens.get(&TokenKey::LIFE) else {
            return Vec::new();
        };

        let after = life.saturating_sub(i32::from(count)).max(0);

        self.set_token(catalog, card, TokenKey::LIFE, after, Reason::Effect)
    }

    /// The usage and shield a card starts with, from its scripts.
    pub(crate) fn starting_tokens(
        &self,
        catalog: &CardCatalog,
        card: CardGuid,
    ) -> Vec<(TokenKey, i32)> {
        let mut tokens = Vec::new();
        for skill in self.scripted_skills(catalog, card) {
            let script = catalog.script(skill).expect("scripted");
            let ctx = ScriptCtx::new(card, skill);
            if let Some(usage) = &script.usage {
                tokens.push((TokenKey::LIFE, self.value(catalog, &ctx, usage.count)));
            }
            for modifier in &script.modifiers {
                if let Modifier::AddShield { points } = modifier {
                    tokens.push((TokenKey::SHIELD, self.value(catalog, &ctx, *points)));
                }
            }
        }

        tokens
    }

    /// A card placed from the hand takes its starting tokens, each announced.
    pub(crate) fn start_tokens(&mut self, catalog: &CardCatalog, card: CardGuid) -> Vec<Action> {
        let mut actions = Vec::new();
        for (token, value) in self.starting_tokens(catalog, card) {
            actions.extend(self.set_token(catalog, card, token, value, Reason::PlayCard));
        }

        actions
    }

    /// Adds `id` to `place`, or refreshes the copy already there; a new card runs its `on_use`.
    fn create_card(
        &mut self,
        catalog: &CardCatalog,
        ctx: &ScriptCtx,
        id: CardId,
        place: Place,
        max_stack: Option<Value>,
    ) -> Vec<Action> {
        let owner = self.owner(ctx.this);
        let side = |side: Side| match side {
            Side::Own => owner,
            Side::Opponent => owner.other(),
        };
        let (controller, zone, holder) = match place {
            Place::Status { on } => {
                let Some(character) = self.living(ctx, on).into_iter().next() else {
                    return Vec::new();
                };
                (self.owner(character), Zone::Modify, Some(character))
            }
            Place::CombatStatus { side: which } => (side(which), Zone::OnStage, None),
            Place::Summon { side: which } => (side(which), Zone::Summon, None),
            Place::Support { side: which } => (side(which), Zone::Assist, None),
        };

        let zone_cards = self.zone_cards(controller, zone, holder);
        let existing = zone_cards
            .iter()
            .copied()
            .find(|guid| self.cards[guid].id == id);
        if let Some(existing) = existing {
            let cap = max_stack.map(|max| self.value(catalog, ctx, max));
            let mut actions = Vec::new();
            for (token, start) in self.starting_tokens(catalog, existing) {
                let held = self.cards[&existing].tokens.get(&token).copied();
                let value = stacked(held.unwrap_or(0), start, cap);
                actions.extend(self.set_token(catalog, existing, token, value, Reason::Effect));
            }
            return actions;
        }
        let limit = match zone {
            Zone::Summon => SUMMONS_MAX,
            Zone::Assist => SUPPORTS_MAX,
            _ => usize::MAX,
        };
        if zone_cards.len() >= limit {
            return Vec::new();
        }

        let card = self.add_card(id, controller, zone);
        for (token, value) in self.starting_tokens(catalog, card) {
            self.cards
                .get_mut(&card)
                .expect("just added")
                .tokens
                .insert(token, value);
        }
        self.place_created(controller, zone, holder, card);
        if zone == Zone::Summon {
            self.stats[controller.index()].summons_created += 1;
        }

        let mut actions = Vec::new();
        let life = self.cards[&card].tokens.get(&TokenKey::LIFE);
        if life.is_some_and(|life| *life <= 0) {
            actions.extend(self.leave_play(catalog, card, Reason::Effect));
        }
        let skills = catalog
            .card(id)
            .map(|def| def.skills.clone())
            .unwrap_or_default();
        actions.extend(skills.into_iter().map(|skill| Action::UseSkill {
            source: card,
            skill,
            from_seq: 0,
            use_kind: SkillUse::Effect,
            reacted: None,
        }));
        let event = Event {
            card: Some(card),
            ..Event::at(TriggerPoint::EnterPlay, controller)
        };
        actions.push(Action::Fire(event));

        actions
    }

    fn zone_cards(
        &self,
        controller: Controller,
        zone: Zone,
        holder: Option<CardGuid>,
    ) -> Vec<CardGuid> {
        let field = &self.fields[controller.index()];
        match (zone, holder) {
            (Zone::Modify, Some(character)) => self
                .character(character)
                .map(|state| state.attachments.clone())
                .unwrap_or_default(),
            (Zone::OnStage, _) => field.combat_statuses.clone(),
            (Zone::Summon, _) => field.summons.clone(),
            (Zone::Assist, _) => field.supports.clone(),
            _ => Vec::new(),
        }
    }

    fn place_created(
        &mut self,
        controller: Controller,
        zone: Zone,
        holder: Option<CardGuid>,
        card: CardGuid,
    ) {
        let field = &mut self.fields[controller.index()];
        match zone {
            Zone::OnStage => field.combat_statuses.push(card),
            Zone::Summon => field.summons.push(card),
            Zone::Assist => field.supports.push(card),
            _ => {}
        }
        let snapshot = self.snapshot(card);
        self.emit(Msg::NewCard { card: snapshot });

        let Some(character) = holder else {
            self.emit(Msg::AddCards {
                controller,
                zone,
                cards: vec![card],
                reason: Reason::Effect,
            });
            return;
        };
        self.cards.get_mut(&card).expect("just added").attached_to = Some(character);
        self.character_mut(character)
            .expect("statuses go on characters")
            .attachments
            .push(card);
        self.emit(Msg::ModifyAdd {
            controller,
            owner: character,
            cards: vec![card],
            reason: Reason::Effect,
        });
    }

    /// Takes a card out of play; its `LeavePlay` triggers are collected first and come back.
    pub(crate) fn leave_play(
        &mut self,
        catalog: &CardCatalog,
        card: CardGuid,
        reason: Reason,
    ) -> Vec<Action> {
        let owner = self.owner(card);
        let event = Event {
            card: Some(card),
            ..Event::at(TriggerPoint::LeavePlay, owner)
        };
        let actions = self.collect(catalog, &event);

        let state = self.cards.get_mut(&card).expect("in play");
        let zone = state.zone;
        let holder = state.attached_to.take();
        state.zone = Zone::Removed;
        if let Some(character) = holder {
            self.character_mut(character)
                .expect("attached to a character")
                .attachments
                .retain(|guid| *guid != card);
            self.emit(Msg::ModifyRemove {
                controller: owner,
                owner: character,
                cards: vec![card],
                reason,
            });
            return actions;
        }

        let field = &mut self.fields[owner.index()];
        for cards in [
            &mut field.combat_statuses,
            &mut field.summons,
            &mut field.supports,
        ] {
            cards.retain(|guid| *guid != card);
        }
        self.emit(Msg::RemoveCards {
            controller: owner,
            zone,
            cards: vec![card],
            reason,
        });

        actions
    }
}

/// A refreshed token: reset to `start`, or with a cap, `start` added up to it (never lowered).
fn stacked(held: i32, start: i32, cap: Option<i32>) -> i32 {
    match cap {
        None => start,
        Some(cap) if held >= cap => held,
        Some(cap) => held.saturating_add(start).min(cap),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::GcgCardType;

    use super::*;
    use crate::damage::DamageElement;
    use crate::dice::Element;
    use crate::ids::SkillId;
    use crate::ops::Operation;
    use crate::phase::{Awaiting, Phase};
    use crate::testing::{
        T0, TestCatalog, create, give_omni, in_main, msgs, pass_round, run, set_hp, with_card,
    };

    const STATUS: u32 = 900_001;
    const SUMMON: u32 = 900_002;
    const EVENT: u32 = 900_003;
    const STAT: TokenKey = TokenKey(100);

    const ON_CHARACTER: Place = Place::Status {
        on: Target::Character,
    };

    fn status(body: &str) -> CardCatalog {
        with_card(CardCatalog::for_tests(), STATUS, GcgCardType::State, body).build()
    }

    fn hp(duel: &Duel, characters: &[CardGuid]) -> Vec<u32> {
        characters
            .iter()
            .map(|guid| duel.character(*guid).unwrap().hp)
            .collect()
    }

    fn token(duel: &Duel, card: CardGuid, token: TokenKey) -> Option<i32> {
        duel.cards[&card].tokens.get(&token).copied()
    }

    #[test]
    fn damage_hits_each_living_target_and_skips_the_defeated() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let foes = duel.field(Controller::B).characters.clone();
        set_hp(&mut duel, foes[2], 0);

        let effect = Effect::Damage {
            element: DamageElement::Piercing,
            amount: Value::Const(2),
            target: Target::OpponentCharacters,
        };
        run(&mut duel, &catalog, a, effect);

        assert_eq!(hp(&duel, &foes), [8, 8, 0]);
    }

    #[test]
    fn heal_restores_hp_up_to_the_maximum_and_counts_the_healing() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        set_hp(&mut duel, own[0], 9);
        set_hp(&mut duel, own[1], 5);

        let effect = Effect::Heal {
            amount: Value::Const(3),
            target: Target::AllCharacters,
        };
        run(&mut duel, &catalog, own[0], effect);

        assert_eq!(hp(&duel, &own), [10, 8, 10]);
        assert_eq!(duel.stats[0].healing_received, 4);
    }

    #[test]
    fn revive_brings_back_only_defeated_characters_with_its_hp() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        set_hp(&mut duel, own[0], 6);
        set_hp(&mut duel, own[1], 0);

        let effect = Effect::Revive {
            hp: Value::Const(4),
            target: Target::AllCharacters,
        };
        run(&mut duel, &catalog, own[0], effect);

        assert_eq!(hp(&duel, &own), [6, 4, 10]);
        assert_eq!(duel.life(own[1]), Some(Life::Alive));
        let revived = Msg::TokenChange {
            card: own[1],
            token: TokenKey::HP,
            before: 0,
            after: 4,
            reason: Reason::EffectRevive,
        };
        assert!(msgs(&duel.take_log()).contains(&&revived));
    }

    #[test]
    fn attach_element_applies_without_damage_and_reacts_with_an_aura() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        let attach = |element| Effect::AttachElement {
            element,
            target: Target::OpponentActive,
        };

        run(&mut duel, &catalog, a, attach(Element::Cryo));
        let aura = duel.character(b).unwrap().aura.elements().to_vec();
        run(&mut duel, &catalog, a, attach(Element::Pyro));

        assert_eq!(aura, [Element::Cryo]);
        assert!(duel.character(b).unwrap().aura.is_empty());
        assert_eq!(hp(&duel, &[b]), [9]);
        assert_eq!(duel.stats[0].reactions, 1);
    }

    #[test]
    fn each_attach_reaction_opens_just_before_its_own_reaction_skill() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let foes = duel.field(Controller::B).characters.clone();
        for foe in &foes[..2] {
            let aura = &mut duel.character_mut(*foe).unwrap().aura;
            aura.apply(Element::Cryo, catalog.reactions(), &[101]);
        }
        duel.take_log();

        let attach = Effect::AttachElement {
            element: Element::Pyro,
            target: Target::OpponentCharacters,
        };
        run(&mut duel, &catalog, a, attach);

        let log = duel.take_log();
        let order: Vec<&str> = msgs(&log)
            .into_iter()
            .filter_map(|msg| match msg {
                Msg::ReactionBegin { .. } => Some("begin"),
                Msg::SkillResult { .. } => Some("hit"),
                Msg::ReactionEnd { .. } => Some("end"),
                _ => None,
            })
            .collect();
        assert_eq!(order, ["begin", "hit", "end", "begin", "hit", "end"]);
    }

    #[test]
    fn an_attach_that_reacts_reports_a_no_damage_result_the_reaction_hit_follows() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        let attach = |element| Effect::AttachElement {
            element,
            target: Target::OpponentActive,
        };
        let is_no_damage = |msg: &&Msg| matches!(msg, Msg::NoDamageSkillResult { .. });

        run(&mut duel, &catalog, a, attach(Element::Cryo));
        assert!(!msgs(&duel.take_log()).iter().any(is_no_damage));
        run(&mut duel, &catalog, a, attach(Element::Pyro));

        let log = duel.take_log();
        let all = msgs(&log);
        let reported = all.iter().position(is_no_damage).unwrap();
        let begin = all
            .iter()
            .position(|msg| matches!(msg, Msg::ReactionBegin { .. }));
        assert!(Some(reported) < begin);
        let Msg::NoDamageSkillResult {
            seq,
            source,
            target,
            element,
            ..
        } = all[reported]
        else {
            unreachable!("found by position");
        };
        assert_eq!(
            (*source, *target, *element),
            (a, b, DamageElement::Of(Element::Pyro))
        );
        let hit_from = all.iter().find_map(|msg| match msg {
            Msg::SkillResult { from_seq, .. } => Some(*from_seq),
            _ => None,
        });
        assert_eq!(hit_from, Some(*seq));
    }

    #[test]
    fn create_card_places_each_kind_and_refreshes_a_copy_already_there() {
        let catalog = with_card(
            with_card(
                CardCatalog::for_tests(),
                STATUS,
                GcgCardType::State,
                r#""usage": {"count": 2}"#,
            ),
            SUMMON,
            GcgCardType::Summon,
            r#""usage": {"count": 1}"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();

        let status = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        duel.cards
            .get_mut(&status)
            .unwrap()
            .tokens
            .insert(TokenKey::LIFE, 1);
        let next = duel.next_guid;
        create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let combat = Place::CombatStatus {
            side: Side::Opponent,
        };
        let foreign = create(&mut duel, &catalog, Controller::A, STATUS, combat);
        let support = Place::Support { side: Side::Own };
        let assist = create(&mut duel, &catalog, Controller::A, STATUS, support);
        let summon = Place::Summon { side: Side::Own };
        let summoned = create(&mut duel, &catalog, Controller::A, SUMMON, summon);

        assert_eq!(duel.character(a).unwrap().attachments, [status]);
        assert_eq!(duel.cards[&status].zone, Zone::Modify);
        assert_eq!(token(&duel, status, TokenKey::LIFE), Some(2));
        assert_eq!(foreign.get(), next);
        assert_eq!(duel.field(Controller::B).combat_statuses, [foreign]);
        assert_eq!(duel.field(Controller::A).supports, [assist]);
        assert_eq!(duel.field(Controller::A).summons, [summoned]);
        assert_eq!(duel.stats[0].summons_created, 1);
        for _ in 0..3 {
            let filler = duel.add_card(CardId(1), Controller::A, Zone::Summon);
            duel.fields[0].summons.push(filler);
        }
        let full = duel.next_guid;
        run(
            &mut duel,
            &catalog,
            a,
            Effect::CreateCard {
                card: CardId(SUMMON + 1),
                place: summon,
                max_stack: None,
            },
        );
        assert_eq!(duel.next_guid, full);
    }

    #[test]
    fn a_created_card_runs_its_on_use() {
        let catalog = status(r#""on_use": [{"type": "GenDice", "face": "Omni", "count": 1}]"#);
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 2);

        create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);

        assert_eq!(duel.field(Controller::A).dice.len(), 3);
    }

    #[test]
    fn a_created_card_with_no_usage_left_leaves_play_at_once() {
        let catalog = status(
            r#""usage": {"count": 0}, "triggers": [{"point": "LeavePlay", "then": [
                {"type": "Damage", "element": "Piercing", "amount": 1,
                 "target": "OpponentActive"}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();

        let status = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);

        assert_eq!(duel.cards[&status].zone, Zone::Removed);
        assert!(duel.character(a).unwrap().attachments.is_empty());
        assert_eq!(hp(&duel, &[b]), [9]);
    }

    #[test]
    fn destroy_card_takes_this_card_out_of_play_and_runs_its_leave_play() {
        let catalog = status(
            r#""triggers": [{"point": "LeavePlay", "then": [{"type": "Damage",
                "element": "Piercing", "amount": 1, "target": "OpponentActive"}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        let status = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);

        run(
            &mut duel,
            &catalog,
            status,
            Effect::DestroyCard {
                target: Target::This,
            },
        );

        assert_eq!(duel.cards[&status].zone, Zone::Removed);
        assert!(duel.character(a).unwrap().attachments.is_empty());
        assert_eq!(hp(&duel, &[b]), [9]);
    }

    #[test]
    fn transfer_modify_card_moves_an_attached_card_to_another_character() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let status = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);

        let effect = Effect::TransferModifyCard {
            target: Target::Standby,
        };
        run(&mut duel, &catalog, status, effect);

        assert!(duel.character(own[0]).unwrap().attachments.is_empty());
        assert_eq!(duel.character(own[1]).unwrap().attachments, [status]);
        assert_eq!(duel.cards[&status].attached_to, Some(own[1]));
    }

    #[test]
    fn draw_takes_the_top_cards_or_with_a_filter_the_matching_ones() {
        let food = TestCatalog::EVENT.0 + 4;
        let catalog = CardCatalog::for_tests()
            .tags(food, &["GCG_TAG_FOOD"])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let deck = duel.field(Controller::A).deck.clone();
        let in_deck = deck
            .iter()
            .filter(|guid| duel.cards[guid].id.0 == food)
            .count();

        run(
            &mut duel,
            &catalog,
            a,
            Effect::Draw {
                count: Value::Const(2),
                filter: None,
            },
        );
        let hand = duel.field(Controller::A).hand.clone();
        let filter = crate::script::CardFilter {
            kind: None,
            tag: Some(crate::script::CardTag("GCG_TAG_FOOD".into())),
        };
        run(
            &mut duel,
            &catalog,
            a,
            Effect::Draw {
                count: Value::Const(5),
                filter: Some(filter),
            },
        );

        assert_eq!(
            hand[hand.len() - 2..],
            [deck[deck.len() - 1], deck[deck.len() - 2]]
        );
        let drawn = &duel.field(Controller::A).hand[hand.len()..];
        assert!(drawn.iter().all(|guid| duel.cards[guid].id.0 == food));
        let top_two_food = deck[deck.len() - 2..]
            .iter()
            .filter(|guid| duel.cards[guid].id.0 == food)
            .count();
        assert_eq!(drawn.len(), in_deck - top_two_food);
    }

    #[test]
    fn gen_dice_adds_faces_up_to_sixteen() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        give_omni(&mut duel, Controller::A, 15);

        let pyro = Effect::GenDice {
            face: DiceGen::Of(Element::Pyro),
            count: Value::Const(3),
        };
        run(&mut duel, &catalog, a, pyro);
        let full = duel.field(Controller::A).dice.faces().to_vec();
        give_omni(&mut duel, Controller::A, 1);
        let own = Effect::GenDice {
            face: DiceGen::ActiveElement,
            count: Value::Const(1),
        };
        run(&mut duel, &catalog, a, own);

        assert_eq!(full.len(), 16);
        assert_eq!(full.last(), Some(&DieFace::Of(Element::Pyro)));
        assert_eq!(
            duel.field(Controller::A).dice.faces(),
            [DieFace::Omni, DieFace::Of(Element::Cryo)]
        );
    }

    #[test]
    fn reroll_opens_a_reroll_phase_once_the_operation_resolves_then_main_resumes() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            EVENT,
            GcgCardType::Event,
            r#""on_use": [{"type": "Reroll", "times": 1}]"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let card = duel.add_card(CardId(EVENT), Controller::A, Zone::Hand);
        duel.fields[0].hand.push(card);

        let play = Operation::PlayCard {
            card,
            dice: vec![0],
            targets: Vec::new(),
            replace: None,
        };
        duel.apply(&catalog, Controller::A, play, T0).unwrap();
        let waiting = duel.awaiting().clone();
        let phase = duel.phase();
        let reroll = Operation::Reroll { dice: vec![0] };
        let packs = duel.apply(&catalog, Controller::A, reroll, T0).unwrap();

        let premain = Msg::PhaseChange {
            before: Phase::Reroll,
            after: Phase::PreMain,
            allowed: Vec::new(),
        };
        assert!(!msgs(&packs).contains(&&premain));
        assert_eq!(phase, Phase::Reroll);
        assert_eq!(
            waiting,
            Awaiting::Reroll {
                who: [Controller::A].into(),
                left: [1, 0]
            }
        );
        assert_eq!(duel.phase(), Phase::Main);
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
        assert_eq!(duel.field(Controller::A).dice.len(), 7);
    }

    #[test]
    fn a_reroll_granted_in_the_end_phase_opens_no_reroll_phase_next_round() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            STATUS,
            GcgCardType::OnStage,
            r#""triggers": [{"point": "EndPhase", "then": [{"type": "Reroll", "times": 1}]}]"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let combat = Place::CombatStatus { side: Side::Own };
        create(&mut duel, &catalog, Controller::A, STATUS, combat);

        pass_round(&catalog, &mut duel);

        assert_eq!(duel.phase(), Phase::Main);
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
    }

    #[test]
    fn absorb_unused_dice_takes_up_to_max_into_the_token() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 5);
        let status = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);

        let effect = Effect::AbsorbUnusedDice {
            max: Value::Const(3),
            token: STAT,
        };
        run(&mut duel, &catalog, status, effect);

        assert_eq!(duel.field(Controller::A).dice.len(), 2);
        assert_eq!(token(&duel, status, STAT), Some(3));
    }

    #[test]
    fn absorb_unused_dice_takes_from_the_end() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let faces = [
            DieFace::Omni,
            DieFace::Of(Element::Cryo),
            DieFace::Of(Element::Pyro),
        ];
        duel.fields[0].dice = Dice::new(faces.to_vec());
        let status = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);

        let effect = Effect::AbsorbUnusedDice {
            max: Value::Const(1),
            token: STAT,
        };
        run(&mut duel, &catalog, status, effect);

        assert_eq!(duel.field(Controller::A).dice.faces(), &faces[..2]);
    }

    #[test]
    fn charge_adds_energy_within_zero_and_the_maximum() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let charge = |amount| Effect::Charge {
            amount: Value::Const(amount),
            target: Target::Active,
        };

        run(&mut duel, &catalog, a, charge(5));
        let full = duel.character(a).unwrap().energy;
        run(&mut duel, &catalog, a, charge(-1));

        assert_eq!(full, 2);
        assert_eq!(duel.character(a).unwrap().energy, 1);
    }

    #[test]
    fn transfer_energy_moves_one_point_from_giver_to_taker() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        duel.character_mut(own[1]).unwrap().energy = 2;

        let effect = Effect::TransferEnergy {
            from: Target::Standby,
            to: Target::Active,
        };
        run(&mut duel, &catalog, own[0], effect);

        let energy: Vec<u32> = own
            .iter()
            .map(|guid| duel.character(*guid).unwrap().energy)
            .collect();
        assert_eq!(energy, [1, 1, 0]);
    }

    #[test]
    fn change_onstage_skips_the_defeated_and_wraps_on_either_side() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let foes = duel.field(Controller::B).characters.clone();
        set_hp(&mut duel, own[1], 0);
        let switch = |to| Effect::ChangeOnstage { to };

        run(&mut duel, &catalog, own[0], switch(SwitchTo::Next));
        let next = duel.active(Controller::A);
        run(&mut duel, &catalog, own[0], switch(SwitchTo::Previous));
        run(
            &mut duel,
            &catalog,
            own[0],
            switch(SwitchTo::OpponentPrevious),
        );

        assert_eq!(next, Some(own[2]));
        assert_eq!(duel.active(Controller::A), Some(own[0]));
        assert_eq!(duel.active(Controller::B), Some(foes[2]));
    }

    /// A context on `this` for an event about `character`, as a reaction skill runs.
    fn about(this: CardGuid, character: CardGuid) -> ScriptCtx {
        ScriptCtx {
            event: Some(Event {
                character: Some(character),
                ..Event::at(TriggerPoint::Reaction, Controller::A)
            }),
            ..ScriptCtx::new(this, SkillId(0))
        }
    }

    #[test]
    fn event_character_others_names_the_event_characters_side_but_it() {
        let catalog = CardCatalog::for_tests().build();
        let duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let foes = duel.field(Controller::B).characters.clone();

        let others = duel.targets(&about(a, foes[1]), Target::EventCharacterOthers);
        let no_event = duel.targets(&ScriptCtx::new(a, SkillId(0)), Target::EventCharacterOthers);

        assert_eq!(others, [foes[0], foes[2]]);
        assert!(no_event.is_empty());
    }

    #[test]
    fn change_onstage_to_the_event_characters_next_needs_it_active_and_alive() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let foes = duel.field(Controller::B).characters.clone();
        let switch = |duel: &mut Duel, character| {
            let effect = Effect::ChangeOnstage {
                to: SwitchTo::EventCharacterNext,
            };
            let ctx = about(a, character);
            duel.resolve(&catalog, vec![Action::Effect { ctx, effect }]);
            duel.active(Controller::B)
        };

        let after_standby = switch(&mut duel, foes[1]);
        let after_active = switch(&mut duel, foes[0]);
        set_hp(&mut duel, foes[1], 0);
        let after_defeated = switch(&mut duel, foes[1]);

        assert_eq!(after_standby, Some(foes[0]));
        assert_eq!(after_active, Some(foes[1]));
        assert_eq!(after_defeated, Some(foes[1]));
        assert_eq!(duel.active(Controller::A), Some(a));
    }

    #[test]
    fn create_card_with_a_max_stack_adds_its_starting_tokens_up_to_it() {
        let catalog = status(r#""usage": {"count": 2}"#);
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let stacked = Effect::CreateCard {
            card: CardId(STATUS),
            place: ON_CHARACTER,
            max_stack: Some(Value::Const(5)),
        };

        let mut usages = Vec::new();
        for _ in 0..3 {
            run(&mut duel, &catalog, a, stacked.clone());
            let status = duel.character(a).unwrap().attachments[0];
            usages.push(token(&duel, status, TokenKey::LIFE));
        }

        assert_eq!(usages, [Some(2), Some(4), Some(5)]);
        assert_eq!(duel.character(a).unwrap().attachments.len(), 1);
    }

    #[test]
    fn change_card_var_sets_adds_and_subtracts_and_a_life_at_zero_removes_the_card() {
        let catalog = status(r#""usage": {"count": 2}"#);
        let mut duel = in_main(&catalog, [0, 0]);
        let status = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let change = |token, op, value| Effect::ChangeCardVar {
            token,
            op,
            value: Value::Const(value),
        };

        run(&mut duel, &catalog, status, change(STAT, VarOp::Set, 5));
        run(&mut duel, &catalog, status, change(STAT, VarOp::Add, 2));
        run(&mut duel, &catalog, status, change(STAT, VarOp::Sub, 3));
        let stat = token(&duel, status, STAT);
        run(
            &mut duel,
            &catalog,
            status,
            change(TokenKey::LIFE, VarOp::Sub, 2),
        );

        assert_eq!(stat, Some(4));
        assert_eq!(duel.cards[&status].zone, Zone::Removed);
    }

    #[test]
    fn finish_duel_ends_the_duel_for_the_named_side_with_effect() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();

        let effect = Effect::FinishDuel {
            winner: Side::Opponent,
        };
        run(&mut duel, &catalog, a, effect);

        let outcome = duel.outcome().unwrap();
        assert_eq!(outcome.winner, Some(Controller::B));
        assert_eq!(outcome.reason, EndReason::Effect);
    }
}
