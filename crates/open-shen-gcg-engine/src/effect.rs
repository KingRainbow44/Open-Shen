use open_shen_resources::GcgChooseCondType;

use crate::catalog::{CardCatalog, SkillTag};
use crate::damage::{Damage, DamageElement};
use crate::dice::{DieFace, Element};
use crate::ids::{CardGuid, CardId, Controller, SkillId, TokenKey};
use crate::output::{Msg, Reason};
use crate::reaction::attach_token;
use crate::resolve::{Action, SkillUse};
use crate::script::{
    CardFilter, CardMark, CardTag, DeckSpot, DiceGen, Effect, HandPick, MarkPick, Modifier, Place,
    Side, SwitchTo, Target, TriggerPoint, Value, VarOp,
};
use crate::state::{Duel, EndReason, Life, PendingDiscover, Zone};
use crate::trigger::{Event, ScriptCtx};

/// Official `GCGRule` `summon_zone_max_size`.
const SUMMONS_MAX: usize = 4;
/// Official `GCGRule` `assit_zone_max_size`.
pub(crate) const SUPPORTS_MAX: usize = 4;
/// Official `GCGRule` `max_dice_num`.
pub const DICE_MAX: usize = 16;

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
                let mut targets = self.living(catalog, ctx, *target);
                if *target == Target::OpponentRandom && !targets.is_empty() {
                    let bound = u32::try_from(targets.len()).expect("a side's characters");
                    targets = vec![targets[self.rng.below(bound) as usize]];
                }
                targets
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
                tag,
                lowest,
            } => {
                let amount = amount(self, *value).unsigned_abs();
                let mut targets = self.living(catalog, ctx, *target);
                if let Some(tag) = tag {
                    targets.retain(|guid| {
                        catalog
                            .character(self.cards[guid].id)
                            .is_some_and(|def| def.tags.contains(tag))
                    });
                }
                if *lowest {
                    let hp = |guid: &CardGuid| self.character(*guid).map_or(0, |state| state.hp);
                    targets = targets
                        .iter()
                        .min_by_key(|guid| hp(guid))
                        .into_iter()
                        .copied()
                        .collect();
                }

                let mut actions = Vec::new();
                for target in targets {
                    if amount > 0
                        && let Some(card) = self.heal_conversion(catalog, ctx, target, amount)
                    {
                        actions.extend(self.convert_heal(catalog, ctx, target, card, amount));
                        continue;
                    }
                    let (amount, negated) = self.revise_heal(catalog, ctx, target, amount);
                    for (card, left) in negated {
                        actions.extend(self.set_token(
                            catalog,
                            card,
                            TokenKey::LIFE,
                            left,
                            Reason::Effect,
                        ));
                    }
                    let gained = self.heal(target, amount);
                    if gained > 0 {
                        actions.push(Action::Fire(Event {
                            character: Some(target),
                            card: Some(ctx.this),
                            amount: Some(gained),
                            ..Event::at(TriggerPoint::Healed, self.owner(target))
                        }));
                    }
                }

                actions
            }

            Effect::IncreaseMaxHp {
                amount: value,
                target,
                tag,
                random,
            } => {
                let amount = amount(self, *value).unsigned_abs();
                let mut targets = self.living(catalog, ctx, *target);
                if let Some(tag) = tag {
                    targets.retain(|guid| {
                        catalog
                            .character(self.cards[guid].id)
                            .is_some_and(|def| def.tags.contains(tag))
                    });
                }
                if *random && !targets.is_empty() {
                    let bound = u32::try_from(targets.len()).expect("a side fits u32");
                    targets = vec![targets[self.rng.below(bound) as usize]];
                }
                for target in targets {
                    self.increase_max_hp(target, amount);
                }
                Vec::new()
            }

            Effect::TriggerEndPhase {
                target,
                random,
                tag,
                card,
            } => {
                let mut summons = self.targets(catalog, ctx, *target);
                summons.retain(|card| self.cards[card].zone == Zone::Summon);
                if let Some(id) = card {
                    summons.retain(|guid| self.cards[guid].id == *id);
                }
                if let Some(tag) = tag {
                    summons.retain(|card| {
                        catalog
                            .card(self.cards[card].id)
                            .is_some_and(|def| def.tags.contains(tag))
                    });
                }
                if *random && !summons.is_empty() {
                    let bound = u32::try_from(summons.len()).expect("at most four summons");
                    summons = vec![summons[self.rng.below(bound) as usize]];
                }
                summons
                    .into_iter()
                    .flat_map(|summon| self.end_phase_triggers(catalog, summon))
                    .collect()
            }

            Effect::PlayHighest { filter } => {
                let mut hand = self.fields[owner.index()].hand.clone();
                if let Some(filter) = filter {
                    hand.retain(|card| self.fits(catalog, *card, filter));
                }
                let count = hand.len();
                let by_cost = self.highest_cost(catalog, hand, count);
                by_cost
                    .into_iter()
                    .find_map(|card| self.play_free(catalog, owner, card, ctx.skill))
                    .unwrap_or_default()
            }

            Effect::StealHand { highest } => {
                let count = amount(self, *highest).unsigned_abs() as usize;
                let hand = self.fields[owner.other().index()].hand.clone();
                let stolen = self.highest_cost(catalog, hand, count);
                let mut actions = Vec::new();
                for card in stolen {
                    self.use_up_in_hand(card);
                    actions.extend(self.create_in_hand(owner, self.cards[&card].id, None));
                }
                actions
            }

            Effect::Revive { hp, target } => {
                let hp = amount(self, *hp).unsigned_abs();
                for target in self.targets(catalog, ctx, *target) {
                    self.revive(target, hp);
                }
                Vec::new()
            }

            Effect::AttachElement { element, target } => {
                let mut actions = Vec::new();
                for target in self.living(catalog, ctx, *target) {
                    let Some(reaction) = self.react(catalog, target, *element) else {
                        continue;
                    };
                    self.stats[owner.index()].reactions += 1;
                    self.skill_reactions.push(reaction.skill);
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
                            targets: Vec::new(),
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
                duration,
                counter,
                one_per_side,
                usage,
                shield,
                prepare,
            } => {
                let created = Created {
                    id: *card,
                    place: *place,
                    max_stack: *max_stack,
                    duration: *duration,
                    counter: *counter,
                    one_per_side: *one_per_side,
                    usage: *usage,
                    shield: *shield,
                    prepare: *prepare,
                    offered: None,
                };
                self.create_card(catalog, ctx, created)
            }

            Effect::CreateRandomCard {
                cards,
                count,
                place,
                prefer_absent,
            } => {
                let count = amount(self, *count).unsigned_abs();
                let mut actions = Vec::new();
                for id in self.random_picks(ctx, cards, count, *place, *prefer_absent) {
                    let created = Created {
                        id,
                        place: *place,
                        max_stack: None,
                        duration: None,
                        counter: None,
                        one_per_side: false,
                        usage: None,
                        shield: None,
                        prepare: None,
                        offered: None,
                    };
                    actions.extend(self.create_card(catalog, ctx, created));
                }

                actions
            }

            Effect::DestroyCard {
                target,
                card,
                random,
                tag,
                except,
            } => {
                let in_hand = self.cards[&ctx.this].zone == Zone::Hand;
                if *target == Target::This && in_hand {
                    self.use_up_in_hand(ctx.this);
                    return Vec::new();
                }
                let mut doomed = self.targets(catalog, ctx, *target);
                if let Some(id) = card {
                    doomed = self.attachments_of(&doomed, *id);
                }
                if let Some(tag) = tag {
                    doomed = self.tagged_cards(catalog, &doomed, tag);
                }
                if let Some(id) = except {
                    doomed.retain(|guid| self.cards[guid].id != *id);
                }
                doomed.retain(|card| self.in_play(*card) && self.cards[card].character.is_none());
                if *random && !doomed.is_empty() {
                    let bound = u32::try_from(doomed.len()).expect("a zone fits u32");
                    doomed = vec![doomed[self.rng.below(bound) as usize]];
                }
                let mut actions = Vec::new();
                for card in doomed {
                    if self.in_play(card) {
                        actions.extend(self.leave_play(catalog, card, Reason::Effect));
                    }
                }

                actions
            }

            Effect::DiscardHand {
                highest,
                random,
                cost,
            } => {
                let mut hand = self.fields[owner.index()].hand.clone();
                if let Some(cost) = cost {
                    let dice = amount(self, *cost).unsigned_abs() as usize;
                    hand.retain(|card| self.current_dice(catalog, *card) == dice);
                }
                let picked = match (highest, random) {
                    (_, Some(count)) => {
                        let mut hand = hand;
                        self.rng.shuffle(&mut hand);
                        hand.truncate(amount(self, *count).unsigned_abs() as usize);
                        hand
                    }
                    (None, None) => hand,
                    (Some(count), None) => {
                        let count = amount(self, *count).unsigned_abs() as usize;
                        self.highest_cost(catalog, hand, count)
                    }
                };
                picked
                    .into_iter()
                    .map(|card| self.discard(owner, card, ctx.skill))
                    .collect()
            }
            Effect::CycleHand { highest } => {
                let count = amount(self, *highest).unsigned_abs() as usize;
                let hand = self.fields[owner.index()].hand.clone();
                let picked = self.highest_cost(catalog, hand, count);
                self.hand_to_deck_bottom(owner, &picked);
                let before = self.fields[owner.index()].hand.len();
                let top = self.deck_top(owner, picked.len());
                self.draw_cards(owner, top, Reason::Effect);
                let draws = self.draw_events(owner, before);
                draws.into_iter().map(Action::Fire).collect()
            }
            Effect::DiscardDeckTop { then, side } => {
                let whose = match side {
                    Side::Own => owner,
                    Side::Opponent => owner.other(),
                };
                let Some(top) = self.fields[whose.index()].deck.pop() else {
                    return Vec::new();
                };
                let dice = self.current_dice(catalog, top);
                self.fields[whose.index()].round_vars.discards += 1;
                self.cards.get_mut(&top).expect("deck cards exist").zone = Zone::Removed;
                self.emit(Msg::RemoveCards {
                    controller: whose,
                    zone: Zone::Deck,
                    cards: vec![top],
                    reason: Reason::Effect,
                });
                let discarded = Event {
                    card: Some(top),
                    skill: Some(ctx.skill),
                    amount: Some(u32::try_from(dice).unwrap_or(u32::MAX)),
                    left: Some(Zone::Deck),
                    ..Event::at(TriggerPoint::Discard, whose)
                };
                let heard = ScriptCtx {
                    event: Some(discarded.clone()),
                    ..ctx.clone()
                };
                let mut actions: Vec<Action> = then
                    .iter()
                    .map(|effect| Action::Effect {
                        ctx: heard.clone(),
                        effect: effect.clone(),
                    })
                    .collect();
                actions.push(Action::Fire(discarded));

                actions
            }
            Effect::ConvertDice {
                face,
                count,
                keep_omni,
            } => {
                let dice = self.fields[owner.index()].dice.faces();
                let convertible = |face: &&DieFace| !keep_omni || **face != DieFace::Omni;
                let held = dice.iter().filter(convertible).count();
                let count = count.map_or(held, |count| amount(self, count).unsigned_abs() as usize);
                let faces = self.dice_faces(ctx, *face, count.min(held));
                self.convert_dice(owner, faces);
                Vec::new()
            }
            Effect::Invalidate { side, kind } => {
                let whose = match side {
                    Side::Own => owner,
                    Side::Opponent => owner.other(),
                };
                let open: Vec<CardGuid> = self.fields[whose.index()]
                    .hand
                    .iter()
                    .copied()
                    .filter(|card| !self.cards[card].invalidated)
                    .collect();
                if let Some(kind) = kind {
                    let of_kind = open.into_iter().filter(|card| {
                        catalog
                            .card(self.cards[card].id)
                            .is_some_and(|def| def.kind == *kind)
                    });
                    for card in of_kind.collect::<Vec<_>>() {
                        self.cards
                            .get_mut(&card)
                            .expect("hand cards exist")
                            .invalidated = true;
                    }
                } else if !open.is_empty() {
                    let bound = u32::try_from(open.len()).expect("a hand fits u32");
                    let card = open[self.rng.below(bound) as usize];
                    self.cards
                        .get_mut(&card)
                        .expect("hand cards exist")
                        .invalidated = true;
                }
                Vec::new()
            }
            Effect::MarkCards {
                marks,
                pick,
                side,
                count,
                filter,
            } => {
                let whose = match side {
                    Side::Own => owner,
                    Side::Opponent => owner.other(),
                };
                let count = amount(self, *count).unsigned_abs() as usize;
                let in_hand = |card: Option<CardGuid>| -> Vec<CardGuid> {
                    let hand = &self.fields[whose.index()].hand;
                    card.filter(|card| hand.contains(card))
                        .into_iter()
                        .collect()
                };
                let picked = match pick {
                    MarkPick::This => in_hand(Some(ctx.this)),
                    MarkPick::EventCard => in_hand(ctx.event.as_ref().and_then(|event| event.card)),
                    _ => self.mark_picks(catalog, whose, *pick, count, filter.as_ref()),
                };
                self.mark_cards(whose, &picked, marks)
            }
            Effect::SetHp { hp, target } => {
                let hp = amount(self, *hp).unsigned_abs();
                for target in self.living(catalog, ctx, *target) {
                    self.set_hp(target, hp);
                }
                Vec::new()
            }
            Effect::HandToDeckTop { filter } => {
                let mut taken = self.fields[owner.index()].hand.clone();
                taken.retain(|card| self.fits(catalog, *card, filter));
                if !taken.is_empty() {
                    let bound = u32::try_from(taken.len()).expect("a hand fits u32");
                    let card = taken[self.rng.below(bound) as usize];
                    self.hand_to_deck_top(owner, card);
                }

                Vec::new()
            }
            Effect::HandToDeckBottom { count, pick, side } => {
                let whose = match side {
                    Side::Own => owner,
                    Side::Opponent => owner.other(),
                };
                let count = amount(self, *count).unsigned_abs() as usize;
                let hand = self.fields[whose.index()].hand.clone();
                let picked = match pick {
                    HandPick::Highest => self.highest_cost(catalog, hand, count),
                    HandPick::Lowest => self.lowest_cost(catalog, hand, count),
                };
                self.hand_to_deck_bottom(whose, &picked);
                Vec::new()
            }
            Effect::SwapHands => {
                let ids = Controller::ALL.map(|side| {
                    let hand = self.fields[side.index()].hand.clone();
                    let ids: Vec<CardId> = hand.iter().map(|card| self.cards[card].id).collect();
                    for card in hand {
                        self.use_up_in_hand(card);
                    }
                    ids
                });
                let mut actions = Vec::new();
                for side in Controller::ALL {
                    for id in &ids[side.other().index()] {
                        actions.extend(self.create_in_hand(side, *id, None));
                    }
                }
                actions
            }
            Effect::EqualizeHp => {
                self.equalize_hp(owner);
                Vec::new()
            }
            Effect::Redraw => {
                self.pending_redraws[owner.index()] = true;
                Vec::new()
            }
            Effect::Henshin { pairs } => {
                self.henshin(catalog, owner, pairs);
                Vec::new()
            }
            Effect::HenshinInHand { card } => {
                if self.fields[owner.index()].hand.contains(&ctx.this) {
                    self.henshin_card(catalog, ctx.this, *card);
                }
                Vec::new()
            }

            Effect::Unmark { mark } => {
                let holding: Vec<CardGuid> = self.fields[owner.index()]
                    .hand
                    .iter()
                    .copied()
                    .filter(|card| self.cards[card].marks.contains_key(mark))
                    .collect();
                if !holding.is_empty() {
                    let bound = u32::try_from(holding.len()).expect("a hand fits u32");
                    let card = holding[self.rng.below(bound) as usize];
                    let state = self.cards.get_mut(&card).expect("hand cards exist");
                    state.marks.remove(mark);
                }
                Vec::new()
            }
            Effect::CopyOpponentHand { count } => {
                let count = amount(self, *count).unsigned_abs() as usize;
                let mut theirs = self.fields[owner.other().index()].hand.clone();
                self.rng.shuffle(&mut theirs);
                theirs.truncate(count);
                let ids: Vec<CardId> = theirs.iter().map(|card| self.cards[card].id).collect();

                let mut actions = Vec::new();
                for id in ids {
                    actions.extend(self.create_in_hand(owner, id, None));
                }
                actions
            }

            Effect::RemoveAura { elements, target } => {
                for target in self.living(catalog, ctx, *target) {
                    for element in elements {
                        let aura = &mut self.character_mut(target).expect("living").aura;
                        if aura.remove(*element) {
                            let token = attach_token(*element);
                            self.emit_token(target, token, 1, 0, Reason::Effect);
                        }
                    }
                }
                Vec::new()
            }

            Effect::ActAgain => {
                self.fields[owner.index()].round_vars.act_again = true;
                Vec::new()
            }
            Effect::CreateFromToken { token, marks } => {
                let held = self.cards[&ctx.this].tokens.get(token).copied();
                let Some(id) = held
                    .and_then(|id| u32::try_from(id).ok())
                    .filter(|id| *id > 0)
                else {
                    return Vec::new();
                };
                let mut actions = self.create_in_hand(owner, CardId(id), None);
                if !actions.is_empty() {
                    let card = *self.fields[owner.index()].hand.last().expect("just added");
                    actions.extend(self.mark_cards(owner, &[card], marks));
                }
                actions
            }
            Effect::CopyEventCard => {
                let card = ctx.event.as_ref().and_then(|event| event.card);
                match card {
                    Some(card) => self.create_in_hand(owner, self.cards[&card].id, None),
                    None => Vec::new(),
                }
            }
            Effect::CopyDeckTop { side, count } => {
                let count = amount(self, *count).unsigned_abs() as usize;
                let from = match side {
                    Side::Own => owner,
                    Side::Opponent => owner.other(),
                };
                let tops: Vec<CardId> = self.fields[from.index()]
                    .deck
                    .iter()
                    .rev()
                    .take(count)
                    .map(|top| self.cards[top].id)
                    .collect();

                tops.into_iter()
                    .flat_map(|id| self.create_in_hand(owner, id, None))
                    .collect()
            }
            Effect::DiscardCard { card } => {
                let held = self.fields[owner.index()]
                    .hand
                    .iter()
                    .copied()
                    .find(|guid| self.cards[guid].id == *card);
                held.map(|guid| self.discard(owner, guid, ctx.skill))
                    .into_iter()
                    .collect()
            }

            Effect::TransferModifyCard {
                target,
                from,
                tag,
                reset_round_uses,
            } => {
                let card = match from {
                    None => Some(ctx.this),
                    Some(from) => self.attachment_with(catalog, ctx, *from, tag.as_ref()),
                };
                let Some(card) = card else {
                    return Vec::new();
                };
                let holder = self.cards[&card].attached_to;
                let to = self
                    .living(catalog, ctx, *target)
                    .into_iter()
                    .find(|to| Some(*to) != holder);
                if let Some(to) = to {
                    self.transfer(card, to);
                    self.on_attached(catalog, to, card);
                    if *reset_round_uses {
                        self.cards.get_mut(&card).expect("moved").round_uses.clear();
                    }
                }
                Vec::new()
            }

            Effect::Draw {
                count,
                filter,
                side,
                extreme_cost,
            } => {
                let drawer = match side {
                    Side::Own => owner,
                    Side::Opponent => owner.other(),
                };
                let count = amount(self, *count).unsigned_abs() as usize;
                let drawn = match extreme_cost {
                    true => self.extreme_cost_draws(catalog, drawer, count),
                    false => self.pick_draws(catalog, drawer, count, filter.as_ref()),
                };
                let before = self.fields[drawer.index()].hand.len();
                self.draw_cards(drawer, drawn, Reason::Effect);
                let draws = self.draw_events(drawer, before);
                draws.into_iter().map(Action::Fire).collect()
            }

            Effect::GenDice { face, count } => {
                let count = amount(self, *count).unsigned_abs() as usize;
                let gained = self.gen_dice(ctx, *face, count);
                let gain = Event::at(TriggerPoint::GainDice, owner);
                vec![Action::Fire(gain); gained]
            }

            Effect::Reroll { times } => {
                let times = u8::try_from(amount(self, *times)).unwrap_or(u8::MAX);
                let pending = &mut self.pending_rerolls[owner.index()];
                *pending = pending.saturating_add(times);
                Vec::new()
            }

            Effect::AbsorbUnusedDice {
                max,
                token,
                distinct,
            } => {
                let max = amount(self, *max);
                self.absorb_dice(catalog, ctx.this, max, *token, *distinct)
            }

            Effect::Charge {
                amount: value,
                target,
                element,
                tag,
                first,
            } => {
                let delta = self.value(catalog, ctx, *value);
                let mut targets = self.living(catalog, ctx, *target);
                if let Some(element) = element {
                    targets.retain(|guid| self.character_element(*guid) == Some(*element));
                }
                if let Some(tag) = tag {
                    targets.retain(|guid| {
                        catalog
                            .character(self.cards[guid].id)
                            .is_some_and(|def| def.tags.contains(tag))
                    });
                }
                if *first {
                    targets.truncate(1);
                }
                for target in targets {
                    self.charge(target, delta);
                }
                Vec::new()
            }

            Effect::TransferEnergy { from, to, givers } => {
                let mut from = self.living(catalog, ctx, *from);
                let to = self.living(catalog, ctx, *to);
                for _ in 0..*givers {
                    let Some(giver) = self.transfer_energy(&from, &to) else {
                        break;
                    };
                    from.retain(|guid| *guid != giver);
                }
                Vec::new()
            }

            Effect::ChangeOnstage { to } => {
                let Some((side, hop)) = self.switching(ctx, *to) else {
                    return Vec::new();
                };
                let left = self.active(side);
                let actions = self.change_onstage(catalog, side, hop, ctx.skill);
                if *to == SwitchTo::EventCharacterPreviousSwapping
                    && let Some(left) = left
                {
                    self.swap_with_active(side, left);
                }

                actions
            }

            Effect::ChangeCardVar {
                token,
                op,
                value,
                target,
                card: only,
                tag,
                max,
            } => {
                let value = self.value(catalog, ctx, *value);
                let max = max.map(|max| self.value(catalog, ctx, max));
                let mut changed = self.targets(catalog, ctx, *target);
                if let Some(id) = only {
                    changed = self.attachments_of(&changed, *id);
                }
                if let Some(tag) = tag {
                    changed = self.tagged_attachments(catalog, &changed, tag);
                }
                let mut actions = Vec::new();
                for card in changed {
                    if card != ctx.this && !self.in_play(card) {
                        continue;
                    }
                    let before = self.cards[&card].tokens.get(token).copied().unwrap_or(0);
                    let after = match op {
                        VarOp::Set => value,
                        VarOp::Add => match max {
                            Some(max) => before.max(before.saturating_add(value).min(max)),
                            None => before.saturating_add(value),
                        },
                        VarOp::Sub => before.saturating_sub(value),
                        VarOp::Halve => before / 2,
                    };
                    actions.extend(self.set_token(catalog, card, *token, after, Reason::Effect));
                }

                actions
            }

            Effect::DamageRevise { .. } | Effect::DamageBonus { .. } => Vec::new(),

            Effect::UseSkill { skill, by } => {
                let user = match by {
                    Some(id) => self.living_of(owner, *id),
                    None => self.own_character(ctx.this),
                };
                let Some(character) = user else {
                    return Vec::new();
                };
                if self.life(character) != Some(Life::Alive) {
                    return Vec::new();
                }
                vec![Action::UseSkill {
                    source: character,
                    skill: *skill,
                    from_seq: 0,
                    use_kind: SkillUse::Active,
                    reacted: None,
                    targets: Vec::new(),
                }]
            }

            Effect::FinishDuel { winner } => {
                let winner = match winner {
                    Side::Own => owner,
                    Side::Opponent => owner.other(),
                };
                self.finish(Some(winner), EndReason::Effect);
                Vec::new()
            }

            Effect::ForEach { target, then } => {
                let mut actions = Vec::new();
                for character in self.living(catalog, ctx, *target) {
                    let each = ScriptCtx {
                        targets: vec![character],
                        ..ctx.clone()
                    };
                    actions.extend(then.iter().map(|effect| Action::Effect {
                        ctx: each.clone(),
                        effect: effect.clone(),
                    }));
                }

                actions
            }

            Effect::UseNormalAttack { by } => {
                let Some(character) = self.living(catalog, ctx, *by).into_iter().next() else {
                    return Vec::new();
                };
                self.normal_attack(catalog, character)
                    .map(|skill| Action::UseSkill {
                        source: character,
                        skill,
                        from_seq: 0,
                        use_kind: SkillUse::Active,
                        reacted: None,
                        targets: Vec::new(),
                    })
                    .into_iter()
                    .collect()
            }

            Effect::ReturnToHand { target } => {
                let mut actions = Vec::new();
                for card in self.targets(catalog, ctx, *target) {
                    for returned in self.returned_cards(catalog, ctx, card) {
                        actions.extend(self.return_to_hand(catalog, returned));
                    }
                }

                actions
            }

            Effect::ReclaimDice { token } => {
                let faces =
                    std::mem::take(&mut self.cards.get_mut(&ctx.this).expect("in play").absorbed);
                self.add_dice(owner, faces);
                self.set_token(catalog, ctx.this, *token, 0, Reason::Effect)
            }

            Effect::TransferToOpponent => {
                self.transfer_to_opponent(ctx.this);
                Vec::new()
            }

            Effect::Discover {
                cards,
                offer,
                place,
            } => {
                let offer = amount(self, *offer).unsigned_abs() as usize;
                let offered = self.draw_offer(owner, cards, offer);
                if !offered.is_empty() {
                    self.discovers.push(PendingDiscover {
                        ctx: ctx.clone(),
                        offered,
                        place: *place,
                        pool: cards.clone(),
                    });
                }
                Vec::new()
            }

            Effect::Adventure { spots } => {
                let held = self.fields[owner.index()]
                    .supports
                    .iter()
                    .copied()
                    .find(|support| spots.contains(&self.cards[support].id));
                let mut actions = match held {
                    Some(spot) => {
                        let experience = self.cards[&spot].tokens.get(&TokenKey::COUNTER);
                        let risen = experience.copied().unwrap_or(0) + 1;
                        self.set_token(catalog, spot, TokenKey::COUNTER, risen, Reason::Effect)
                    }
                    None => {
                        let offer = Effect::Discover {
                            cards: spots.clone(),
                            offer: Value::Const(3),
                            place: Place::Support { side: Side::Own },
                        };
                        self.run_effect(catalog, ctx, &offer)
                    }
                };
                actions.push(Action::Fire(Event {
                    card: held,
                    ..Event::at(TriggerPoint::Adventure, owner)
                }));

                actions
            }

            Effect::PickRandom { options, times } => {
                let times = amount(self, *times).unsigned_abs();
                let Ok(bound) = u32::try_from(options.len()) else {
                    return Vec::new();
                };
                if bound == 0 {
                    return Vec::new();
                }

                (0..times)
                    .map(|_| Action::Effect {
                        ctx: ctx.clone(),
                        effect: options[self.rng.below(bound) as usize].clone(),
                    })
                    .collect()
            }

            Effect::RestoreLegend => {
                for field in &mut self.fields {
                    field.used_legend = false;
                }
                Vec::new()
            }

            Effect::Chance {
                percent,
                times,
                then,
            } => {
                let percent = self.value(catalog, ctx, *percent);
                let odds = percent.saturating_mul(self.value(catalog, ctx, *times));
                if i32::try_from(self.rng.below(100)).is_ok_and(|roll| roll >= odds) {
                    return Vec::new();
                }
                then.iter()
                    .map(|effect| Action::Effect {
                        ctx: ctx.clone(),
                        effect: effect.clone(),
                    })
                    .collect()
            }

            Effect::Conditional {
                when,
                then,
                otherwise,
            } => {
                let branch = match self.holds(catalog, ctx, when) {
                    true => then,
                    false => otherwise,
                };
                branch
                    .iter()
                    .map(|effect| Action::Effect {
                        ctx: ctx.clone(),
                        effect: effect.clone(),
                    })
                    .collect()
            }
        }
    }

    /// Up to `offer` distinct picks of `pool`, created outside every zone for a Discover.
    pub(crate) fn draw_offer(
        &mut self,
        owner: Controller,
        pool: &[CardId],
        offer: usize,
    ) -> Vec<CardGuid> {
        let mut pool = pool.to_vec();
        let mut offered = Vec::new();
        while offered.len() < offer && !pool.is_empty() {
            let bound = u32::try_from(pool.len()).expect("a pool fits u32");
            let id = pool.remove(self.rng.below(bound) as usize);
            offered.push(self.add_card(id, owner, Zone::Removed));
        }

        offered
    }

    /// The cards `target` names for this script, defeated characters included.
    pub(crate) fn targets(
        &self,
        catalog: &CardCatalog,
        ctx: &ScriptCtx,
        target: Target,
    ) -> Vec<CardGuid> {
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
            Target::Selected => ctx.targets.first().copied().into_iter().collect(),
            Target::SelectedSecond => ctx.targets.get(1).copied().into_iter().collect(),
            Target::Summons => self.fields[owner.index()].summons.clone(),
            Target::StandbyMostHurt => self.most_hurt(standby(owner)).into_iter().collect(),
            Target::MostHurt => {
                let own = self.fields[owner.index()].characters.clone();
                self.most_hurt(own).into_iter().collect()
            }
            Target::OpponentSummons => self.fields[owner.other().index()].summons.clone(),
            Target::CombatStatuses => self.fields[owner.index()].combat_statuses.clone(),
            Target::OwnCharacter(id) => self.fields[owner.index()]
                .characters
                .iter()
                .copied()
                .filter(|guid| self.cards[guid].id == id)
                .collect(),
            Target::EventHolder => ctx
                .event
                .as_ref()
                .and_then(|event| event.holder)
                .into_iter()
                .collect(),
            Target::OpponentCharacter(id) => self.fields[owner.other().index()]
                .characters
                .iter()
                .copied()
                .filter(|guid| self.cards[guid].id == id)
                .collect(),
            Target::DamageTarget => ctx
                .event
                .as_ref()
                .and_then(|event| event.target)
                .into_iter()
                .collect(),
            Target::OpponentNext => self.next_character(owner.other()).into_iter().collect(),
            Target::ActiveOrChosen => self.active(owner).into_iter().collect(),
            Target::EventCard => ctx
                .event
                .as_ref()
                .and_then(|event| event.card)
                .into_iter()
                .collect(),
            Target::OpponentNearest => self.nearest_foe(ctx.this).into_iter().collect(),
            Target::Next => self.next_character(owner).into_iter().collect(),
            Target::FieldHighestHp => self.field_highest_hp(owner).into_iter().collect(),
            Target::OpponentLowestHp => self.lowest_hp(owner.other()).into_iter().collect(),
            Target::OpponentHighestHp => self.highest_hp(owner.other()).into_iter().collect(),
            Target::OpponentTwoLowestHp => self.lowest_hp_two(owner.other()),
            Target::OpponentRandom => self.fields[owner.other().index()].characters.clone(),
            Target::EventCharacterSide => ctx
                .event
                .as_ref()
                .and_then(|event| event.character)
                .map(|character| {
                    self.fields[self.owner(character).index()]
                        .characters
                        .clone()
                })
                .unwrap_or_default(),
            Target::EventCharacterPrevious => ctx
                .event
                .as_ref()
                .and_then(|event| event.character)
                .and_then(|character| self.previous_character(self.owner(character)))
                .into_iter()
                .collect(),
            Target::LowestHp => self.lowest_hp(owner).into_iter().collect(),
            Target::Previous => self.previous_character(owner).into_iter().collect(),
            Target::OwnCharacterWithSkill(skill) => self.fields[owner.index()]
                .characters
                .iter()
                .copied()
                .filter(|guid| {
                    catalog
                        .character(self.cards[guid].id)
                        .is_some_and(|def| def.skills.contains(&skill))
                })
                .collect(),
            Target::OpponentPrevious => {
                self.previous_character(owner.other()).into_iter().collect()
            }
            Target::LeastHurt => {
                let own = self.fields[owner.index()].characters.clone();
                self.least_hurt(own).into_iter().collect()
            }
            Target::ShieldCombatStatus => self.fields[owner.index()]
                .combat_statuses
                .iter()
                .copied()
                .find(|card| self.holds_shield(catalog, *card))
                .into_iter()
                .collect(),
            Target::MissingEnergy | Target::StandbyMissingEnergy => {
                let mut characters = self.switch_order_from_active(owner);
                if target == Target::StandbyMissingEnergy {
                    characters.retain(|guid| Some(*guid) != self.active(owner));
                }
                characters.retain(|guid| {
                    self.character(*guid).is_some_and(|state| {
                        state.life == Life::Alive && state.energy < state.max_energy
                    })
                });
                characters
            }
        }
    }

    /// The skill of `character`'s row tagged Normal Attack.
    pub(crate) fn normal_attack(
        &self,
        catalog: &CardCatalog,
        character: CardGuid,
    ) -> Option<SkillId> {
        let def = catalog.character(self.cards[&character].id)?;

        def.skills.iter().copied().find(|skill| {
            catalog
                .skill(*skill)
                .is_some_and(|def| def.tag == Some(SkillTag::Normal))
        })
    }

    /// The living one of `candidates` missing the most HP, the first of a tie; none unhurt.
    fn most_hurt(&self, candidates: Vec<CardGuid>) -> Option<CardGuid> {
        let hurt = |guid: &CardGuid| {
            self.character(*guid)
                .filter(|state| state.life == Life::Alive)
                .map_or(0, |state| state.max_hp - state.hp)
        };
        let most = candidates.iter().map(hurt).max().unwrap_or(0);

        candidates
            .into_iter()
            .find(|guid| most > 0 && hurt(guid) == most)
    }

    /// The living one of `candidates` missing the least HP, the first of a tie.
    fn least_hurt(&self, candidates: Vec<CardGuid>) -> Option<CardGuid> {
        let missing = |guid: &CardGuid| {
            self.character(*guid)
                .filter(|state| state.life == Life::Alive)
                .map(|state| state.max_hp - state.hp)
        };
        let least = candidates.iter().filter_map(missing).min()?;

        candidates
            .into_iter()
            .find(|guid| missing(guid) == Some(least))
    }

    /// The living character with the most HP on the field, `owner`'s opponent's first on a tie.
    fn field_highest_hp(&self, owner: Controller) -> Option<CardGuid> {
        let theirs = &self.fields[owner.other().index()].characters;
        let ours = &self.fields[owner.index()].characters;
        let alive = |guid: &&CardGuid| self.life(**guid) == Some(Life::Alive);
        let hp = |guid: &CardGuid| self.character(*guid).map_or(0, |state| state.hp);
        let most = theirs.iter().chain(ours).filter(alive).map(hp).max()?;

        theirs
            .iter()
            .chain(ours)
            .filter(alive)
            .find(|guid| hp(guid) == most)
            .copied()
    }

    /// `side`'s living character with the most HP, the first of a tie.
    pub(crate) fn highest_hp(&self, side: Controller) -> Option<CardGuid> {
        let living = self.fields[side.index()]
            .characters
            .iter()
            .copied()
            .filter(|guid| self.life(*guid) == Some(Life::Alive));

        living
            .rev()
            .max_by_key(|guid| self.character(*guid).map_or(0, |state| state.hp))
    }

    /// `side`'s living character with the least HP, the first of a tie.
    fn lowest_hp(&self, side: Controller) -> Option<CardGuid> {
        let living = self.fields[side.index()]
            .characters
            .iter()
            .copied()
            .filter(|guid| self.life(*guid) == Some(Life::Alive));

        living.min_by_key(|guid| self.character(*guid).map_or(0, |state| state.hp))
    }

    /// `side`'s 2 living characters with the least HP, the first of a tie.
    fn lowest_hp_two(&self, side: Controller) -> Vec<CardGuid> {
        let mut living: Vec<CardGuid> = self.fields[side.index()]
            .characters
            .iter()
            .copied()
            .filter(|guid| self.life(*guid) == Some(Life::Alive))
            .collect();
        living.sort_by_key(|guid| self.character(*guid).map_or(0, |state| state.hp));
        living.truncate(2);

        living
    }

    /// The new active character of `side` takes the slot `left` held, and `left` its slot.
    fn swap_with_active(&mut self, side: Controller, left: CardGuid) {
        let field = &mut self.fields[side.index()];
        let (Some(active), Some(from)) = (
            field.active,
            field.characters.iter().position(|guid| *guid == left),
        ) else {
            return;
        };
        if active == from {
            return;
        }

        field.characters.swap(active, from);
        field.active = Some(from);
        let characters = field.characters.clone();
        self.emit(Msg::CharacterOrder {
            controller: side,
            characters,
        });
    }

    /// `owner`'s next living character after the active one.
    pub(crate) fn next_character(&self, owner: Controller) -> Option<CardGuid> {
        self.switch_order_from_active(owner)
            .into_iter()
            .skip(1)
            .find(|guid| self.life(*guid) == Some(Life::Alive))
    }

    /// `owner`'s living character before its active one, wrapping; none when it is alone.
    fn previous_character(&self, owner: Controller) -> Option<CardGuid> {
        self.switch_order_from_active(owner)
            .into_iter()
            .skip(1)
            .rev()
            .find(|guid| self.life(*guid) == Some(Life::Alive))
    }

    /// The opposing living character nearest the position of `card`'s cur character.
    fn nearest_foe(&self, card: CardGuid) -> Option<CardGuid> {
        let character = self.cur_character(card)?;
        let owner = self.owner(character);
        let position = self.fields[owner.index()]
            .characters
            .iter()
            .position(|guid| *guid == character)?;
        let foes = &self.fields[owner.other().index()].characters;

        foes.iter()
            .enumerate()
            .filter(|(_, guid)| self.life(**guid) == Some(Life::Alive))
            .min_by_key(|(at, _)| (at.abs_diff(position), *at))
            .map(|(_, guid)| *guid)
    }

    /// `owner`'s characters from the active one on, in switch order.
    fn switch_order_from_active(&self, owner: Controller) -> Vec<CardGuid> {
        let field = &self.fields[owner.index()];
        let start = field.active.or(field.vacated).unwrap_or(0);
        let count = field.characters.len();

        (0..count)
            .map(|step| field.characters[(start + step) % count])
            .collect()
    }

    /// Cards of id `card`: attachments of the characters among `holders`, and the rest of them.
    fn attachments_of(&self, holders: &[CardGuid], card: CardId) -> Vec<CardGuid> {
        self.attachments_or_loose(holders)
            .into_iter()
            .filter(|guid| self.cards[guid].id == card)
            .collect()
    }

    /// As `attachments_of`, the cards whose rows carry `tag`.
    fn tagged_cards(
        &self,
        catalog: &CardCatalog,
        holders: &[CardGuid],
        tag: &CardTag,
    ) -> Vec<CardGuid> {
        self.attachments_or_loose(holders)
            .into_iter()
            .filter(|guid| {
                catalog
                    .card(self.cards[guid].id)
                    .is_some_and(|def| def.tags.contains(tag))
            })
            .collect()
    }

    /// The attachments of the characters among `holders`, then the other `holders`.
    fn attachments_or_loose(&self, holders: &[CardGuid]) -> Vec<CardGuid> {
        let attached = holders
            .iter()
            .filter_map(|holder| self.character(*holder))
            .flat_map(|state| state.attachments.iter().copied());
        let loose = holders
            .iter()
            .copied()
            .filter(|holder| self.character(*holder).is_none());

        attached.chain(loose).collect()
    }

    /// Attachments of the characters among `holders` whose rows carry `tag`.
    fn tagged_attachments(
        &self,
        catalog: &CardCatalog,
        holders: &[CardGuid],
        tag: &CardTag,
    ) -> Vec<CardGuid> {
        holders
            .iter()
            .filter_map(|holder| self.character(*holder))
            .flat_map(|state| state.attachments.iter().copied())
            .filter(|guid| {
                catalog
                    .card(self.cards[guid].id)
                    .is_some_and(|def| def.tags.contains(tag))
            })
            .collect()
    }

    /// `owner`'s living character of id `card`.
    fn living_of(&self, owner: Controller, card: CardId) -> Option<CardGuid> {
        self.fields[owner.index()]
            .characters
            .iter()
            .copied()
            .find(|guid| self.cards[guid].id == card && self.life(*guid) == Some(Life::Alive))
    }

    /// Takes `card` out of `owner`'s hand by `skill`'s effect and counts it among the discards.
    pub(crate) fn discard(&mut self, owner: Controller, card: CardGuid, skill: SkillId) -> Action {
        let field = &mut self.fields[owner.index()];
        field.hand.retain(|guid| *guid != card);
        field.round_vars.discards += 1;
        self.cards.get_mut(&card).expect("hand cards exist").zone = Zone::Removed;
        self.emit(Msg::RemoveCards {
            controller: owner,
            zone: Zone::Hand,
            cards: vec![card],
            reason: Reason::Effect,
        });

        Action::Fire(Event {
            card: Some(card),
            skill: Some(skill),
            left: Some(Zone::Hand),
            ..Event::at(TriggerPoint::Discard, owner)
        })
    }

    /// A hand card used up by its own effect: it leaves the hand, and no discard is counted.
    fn use_up_in_hand(&mut self, card: CardGuid) {
        let owner = self.owner(card);
        self.fields[owner.index()].hand.retain(|guid| *guid != card);
        self.cards.get_mut(&card).expect("hand cards exist").zone = Zone::Removed;
        self.emit(Msg::RemoveCards {
            controller: owner,
            zone: Zone::Hand,
            cards: vec![card],
            reason: Reason::Effect,
        });
    }

    fn increase_max_hp(&mut self, target: CardGuid, amount: u32) {
        let character = self
            .character_mut(target)
            .expect("living targets are characters");
        let (max_before, hp_before) = (character.max_hp, character.hp);
        character.max_hp += amount;
        character.hp += amount;
        let (max_after, hp_after) = (character.max_hp, character.hp);
        self.emit_token(
            target,
            TokenKey::MAX_HP,
            max_before,
            max_after,
            Reason::Effect,
        );
        self.emit_token(
            target,
            TokenKey::HP,
            hp_before,
            hp_after,
            Reason::RefreshLifeToken,
        );
    }

    /// The dice `card` costs after its marks, play cost revises left out (keyword 3002).
    pub(crate) fn current_dice(&self, catalog: &CardCatalog, card: CardGuid) -> usize {
        let row = catalog
            .card(self.cards[&card].id)
            .and_then(|def| def.cost.clone());

        row.map_or(0, |cost| self.marked_cost(card, &cost).dice_count())
    }

    /// `count` cards of `whose` hand or deck as `pick` chooses them.
    fn mark_picks(
        &mut self,
        catalog: &CardCatalog,
        whose: Controller,
        pick: MarkPick,
        count: usize,
        filter: Option<&CardFilter>,
    ) -> Vec<CardGuid> {
        let field = &self.fields[whose.index()];
        let fits = |card: &CardGuid| filter.is_none_or(|filter| self.fits(catalog, *card, filter));
        let hand: Vec<CardGuid> = field.hand.iter().copied().filter(fits).collect();
        let deck: Vec<CardGuid> = field.deck.iter().copied().filter(fits).collect();
        let mut pool = match pick {
            MarkPick::Highest => return self.highest_cost(catalog, hand, count),
            MarkPick::DeckTop => return deck.iter().rev().take(count).copied().collect(),
            MarkPick::Random => hand,
            MarkPick::AtLeast(dice) => hand
                .into_iter()
                .filter(|card| self.current_dice(catalog, *card) >= dice as usize)
                .collect(),
            MarkPick::DeckRandom => deck,
            MarkPick::All => return hand,
            MarkPick::DeckAll => return deck,
            MarkPick::This | MarkPick::EventCard => Vec::new(),
        };
        self.rng.shuffle(&mut pool);
        pool.truncate(count);

        pool
    }

    /// Gives each of `cards` one of every mark, each raising `Marked` on `whose` side.
    fn mark_cards(
        &mut self,
        whose: Controller,
        cards: &[CardGuid],
        marks: &[CardMark],
    ) -> Vec<Action> {
        let mut fired = Vec::new();
        for card in cards {
            for mark in marks {
                let state = self.cards.get_mut(card).expect("picked cards exist");
                *state.marks.entry(*mark).or_default() += 1;
                fired.push(Action::Fire(Event {
                    card: Some(*card),
                    mark: Some(*mark),
                    ..Event::at(TriggerPoint::Marked, whose)
                }));
            }
        }

        fired
    }

    /// `count` of `hand` with the highest current dice cost, ties broken at random.
    /// Puts `cards` of `whose` hand at its deck's bottom.
    fn hand_to_deck_bottom(&mut self, whose: Controller, cards: &[CardGuid]) {
        let field = &mut self.fields[whose.index()];
        field.hand.retain(|card| !cards.contains(card));
        field.deck.splice(0..0, cards.iter().copied());
        for card in cards {
            self.cards.get_mut(card).expect("hand cards exist").zone = Zone::Deck;
        }
        self.emit(Msg::MoveCard {
            controller: whose,
            from: Zone::Hand,
            to: Zone::Deck,
            cards: cards.to_vec(),
            failed: Vec::new(),
            reason: Reason::Effect,
        });
    }

    /// Puts `card` of `whose` hand on its deck's top.
    fn hand_to_deck_top(&mut self, whose: Controller, card: CardGuid) {
        let field = &mut self.fields[whose.index()];
        field.hand.retain(|held| *held != card);
        field.deck.push(card);
        self.cards.get_mut(&card).expect("hand cards exist").zone = Zone::Deck;
        self.emit(Msg::MoveCard {
            controller: whose,
            from: Zone::Hand,
            to: Zone::Deck,
            cards: vec![card],
            failed: Vec::new(),
            reason: Reason::Effect,
        });
    }

    fn set_hp(&mut self, character: CardGuid, hp: u32) {
        let state = self
            .character_mut(character)
            .expect("living targets are characters");
        let before = state.hp;
        state.hp = hp.min(state.max_hp);
        let after = state.hp;
        if before != after {
            self.emit_token(character, TokenKey::HP, before, after, Reason::Effect);
        }
    }

    /// Each living character gets the floor share, the remainder one each from the active on.
    fn equalize_hp(&mut self, owner: Controller) {
        let field = &self.fields[owner.index()];
        let start = field.active.or(field.vacated).unwrap_or(0);
        let count = field.characters.len();
        let living: Vec<CardGuid> = (0..count)
            .map(|offset| field.characters[(start + offset) % count])
            .filter(|guid| self.life(*guid) == Some(Life::Alive))
            .collect();
        let Some(share_count) = u32::try_from(living.len()).ok().filter(|count| *count > 0) else {
            return;
        };
        let total: u32 = living
            .iter()
            .filter_map(|guid| self.character(*guid))
            .map(|state| state.hp)
            .sum();
        let (share, remainder) = (total / share_count, total % share_count);

        for (index, character) in living.into_iter().enumerate() {
            let extra = u32::from(u32::try_from(index).unwrap_or(u32::MAX) < remainder);
            self.set_hp(character, share + extra);
        }
    }

    /// `count` of `hand` with the lowest current cost, ties at random.
    fn lowest_cost(
        &mut self,
        catalog: &CardCatalog,
        mut hand: Vec<CardGuid>,
        count: usize,
    ) -> Vec<CardGuid> {
        self.rng.shuffle(&mut hand);
        hand.sort_by_key(|card| self.current_dice(catalog, *card));
        hand.truncate(count);

        hand
    }

    fn highest_cost(
        &mut self,
        catalog: &CardCatalog,
        mut hand: Vec<CardGuid>,
        count: usize,
    ) -> Vec<CardGuid> {
        self.rng.shuffle(&mut hand);
        let mut costed: Vec<(usize, CardGuid)> = hand
            .into_iter()
            .map(|card| (self.current_dice(catalog, card), card))
            .collect();
        costed.sort_by_key(|(dice, _)| std::cmp::Reverse(*dice));

        costed
            .into_iter()
            .take(count)
            .map(|(_, card)| card)
            .collect()
    }

    /// The first attachment with `tag` (any, without one) of the first character `from` names.
    fn attachment_with(
        &self,
        catalog: &CardCatalog,
        ctx: &ScriptCtx,
        from: Target,
        tag: Option<&CardTag>,
    ) -> Option<CardGuid> {
        let holder = self.living(catalog, ctx, from).into_iter().next()?;
        let tagged = |card: &CardGuid| {
            let def = catalog.card(self.cards[card].id);
            tag.is_none_or(|tag| def.is_some_and(|def| def.tags.contains(tag)))
        };

        self.character(holder)?
            .attachments
            .iter()
            .copied()
            .find(tagged)
    }

    /// The ids `CreateRandomCard` creates, in order, drawn from the duel's generator.
    fn random_picks(
        &mut self,
        ctx: &ScriptCtx,
        cards: &[CardId],
        count: u32,
        place: Place,
        prefer_absent: bool,
    ) -> Vec<CardId> {
        let owner = self.owner(ctx.this);
        let present: Vec<CardId> = match place {
            Place::Summon { side } | Place::CombatStatus { side } | Place::Support { side } => {
                let side = match side {
                    Side::Own => owner,
                    Side::Opponent => owner.other(),
                };
                let field = &self.fields[side.index()];
                let zone = match place {
                    Place::Summon { .. } => &field.summons,
                    Place::CombatStatus { .. } => &field.combat_statuses,
                    _ => &field.supports,
                };
                zone.iter().map(|guid| self.cards[guid].id).collect()
            }
            Place::Status { .. } | Place::Hand | Place::Deck { .. } => Vec::new(),
        };

        let mut picks = Vec::new();
        for _ in 0..count {
            let absent: Vec<CardId> = cards
                .iter()
                .copied()
                .filter(|id| !present.contains(id) && !picks.contains(id))
                .collect();
            let pool = match prefer_absent && !absent.is_empty() {
                true => absent,
                false => cards.to_vec(),
            };
            if pool.is_empty() {
                break;
            }
            let bound = u32::try_from(pool.len()).expect("a handful of cards");
            picks.push(pool[self.rng.below(bound) as usize]);
        }

        picks
    }

    pub(crate) fn living(
        &self,
        catalog: &CardCatalog,
        ctx: &ScriptCtx,
        target: Target,
    ) -> Vec<CardGuid> {
        let mut targets = self.targets(catalog, ctx, target);
        targets.retain(|guid| self.life(*guid) == Some(Life::Alive));

        targets
    }

    /// The HP the heal gave.
    fn heal(&mut self, target: CardGuid, amount: u32) -> u32 {
        let owner = self.owner(target);
        let character = self
            .character_mut(target)
            .expect("living targets are characters");
        let before = character.hp;
        character.hp = (before + amount).min(character.max_hp);
        let after = character.hp;
        if after == before {
            return 0;
        }

        self.stats[owner.index()].healing_received += after - before;
        self.emit_token(target, TokenKey::HP, before, after, Reason::EffectHeal);

        after - before
    }

    /// A heal turned into `amount` more usages of a `card` status on `target`, no cap.
    fn convert_heal(
        &mut self,
        catalog: &CardCatalog,
        ctx: &ScriptCtx,
        target: CardGuid,
        card: CardId,
        amount: u32,
    ) -> Vec<Action> {
        let holder = ScriptCtx::new(target, ctx.skill);
        let created = Created {
            id: card,
            place: Place::Status {
                on: Target::Character,
            },
            max_stack: Some(Value::Const(i32::MAX)),
            duration: None,
            counter: None,
            one_per_side: false,
            usage: Some(Value::Const(i32::try_from(amount).unwrap_or(i32::MAX))),
            shield: None,
            prepare: None,
            offered: None,
        };

        self.create_card(catalog, &holder, created)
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
        self.place_mode_statuses(target);
    }

    /// Puts the Heated Battle Mode's character statuses back on a character that lost them.
    pub(crate) fn place_mode_statuses(&mut self, target: CardGuid) {
        let owner = self.owner(target);
        for id in self.mode_character_statuses.clone() {
            let card = self.add_card(id, owner, Zone::Modify);
            self.place_created(owner, Zone::Modify, Some(target), card, None);
            self.mode_cards.push(card);
        }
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

    /// One point from the first giver that has some to the first taker with room; the giver.
    fn transfer_energy(&mut self, from: &[CardGuid], to: &[CardGuid]) -> Option<CardGuid> {
        let giver = from
            .iter()
            .copied()
            .find(|guid| self.character(*guid).is_some_and(|state| state.energy > 0))?;
        let taker = to.iter().copied().find(|guid| {
            *guid != giver
                && self
                    .character(*guid)
                    .is_some_and(|state| state.energy < state.max_energy)
        })?;

        self.charge(giver, -1);
        self.charge(taker, 1);

        Some(giver)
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
        let attachments = &mut self
            .character_mut(to)
            .expect("living targets are characters")
            .attachments;
        let pos = u32::try_from(attachments.len()).expect("a character holds a handful");
        attachments.push(card);
        self.cards.get_mut(&card).expect("in play").attached_to = Some(to);
        self.emit(Msg::ModifyAdd {
            controller: owner,
            owner: to,
            cards: vec![card],
            reason: Reason::Effect,
            pos,
        });
    }

    /// The top `count` deck cards, or with a filter the matching ones nearest the top.
    /// Whether `card` passes `filter`.
    pub(crate) fn fits(&self, catalog: &CardCatalog, card: CardGuid, filter: &CardFilter) -> bool {
        let Some(def) = catalog.card(self.cards[&card].id) else {
            return false;
        };

        filter.kind.is_none_or(|kind| def.kind == kind)
            && filter.tag.as_ref().is_none_or(|tag| def.tags.contains(tag))
            && filter
                .mark
                .is_none_or(|mark| self.cards[&card].marks.contains_key(&mark))
            && filter.card.is_none_or(|id| self.cards[&card].id == id)
    }

    fn pick_draws(
        &self,
        catalog: &CardCatalog,
        owner: Controller,
        count: usize,
        filter: Option<&CardFilter>,
    ) -> Vec<CardGuid> {
        let matches =
            |guid: &CardGuid| filter.is_none_or(|filter| self.fits(catalog, *guid, filter));

        self.fields[owner.index()]
            .deck
            .iter()
            .rev()
            .copied()
            .filter(matches)
            .take(count)
            .collect()
    }

    /// `count` random deck cards whose current cost is the deck's highest or its lowest.
    fn extreme_cost_draws(
        &mut self,
        catalog: &CardCatalog,
        owner: Controller,
        count: usize,
    ) -> Vec<CardGuid> {
        let deck = self.fields[owner.index()].deck.clone();
        let costs: Vec<usize> = deck
            .iter()
            .map(|card| self.current_dice(catalog, *card))
            .collect();
        let (Some(lowest), Some(highest)) = (costs.iter().min(), costs.iter().max()) else {
            return Vec::new();
        };
        let mut picks: Vec<CardGuid> = deck
            .into_iter()
            .zip(&costs)
            .filter(|(_, cost)| *cost == lowest || *cost == highest)
            .map(|(card, _)| card)
            .collect();
        self.rng.shuffle(&mut picks);
        picks.truncate(count);

        picks
    }

    /// Gives the owner up to `count` dice of `face` and returns how many it got.
    fn gen_dice(&mut self, ctx: &ScriptCtx, face: DiceGen, count: usize) -> usize {
        let owner = self.owner(ctx.this);
        let held = self.fields[owner.index()].dice.len();
        let faces = self.dice_faces(ctx, face, DICE_MAX.saturating_sub(held).min(count));
        let gained = faces.len();
        self.add_dice(owner, faces);

        gained
    }

    /// Turns the last of `owner`'s dice not already Omni into `faces`, then sorts and announces them.
    fn convert_dice(&mut self, owner: Controller, faces: Vec<DieFace>) {
        let priority = self.dice_priority(owner);
        let dice = &mut self.fields[owner.index()].dice;
        let before = dice.slot_faces();
        let mut positions: Vec<usize> = (0..dice.len()).rev().collect();
        positions.sort_by_key(|&position| dice.faces()[position] == DieFace::Omni);
        for (position, face) in positions.into_iter().zip(faces) {
            dice.set(position, face);
        }
        dice.sort(&priority);
        let after = dice.slot_faces();
        self.emit(Msg::AddDice {
            controller: owner,
            before,
            after,
            reason: Reason::Effect,
        });
    }

    /// `room` dice of `face` for the owner of `ctx`'s card, fewer when the face has no element.
    fn dice_faces(&mut self, ctx: &ScriptCtx, face: DiceGen, room: usize) -> Vec<DieFace> {
        let owner = self.owner(ctx.this);
        match face {
            DiceGen::Omni => vec![DieFace::Omni; room],
            DiceGen::Of(element) => vec![DieFace::Of(element); room],
            DiceGen::ActiveElement | DiceGen::CharacterElement | DiceGen::NextElement => {
                let character = match face {
                    DiceGen::ActiveElement => self.active(owner),
                    DiceGen::NextElement => self.next_character(owner),
                    _ => self.cur_character(ctx.this),
                };
                let element = character.and_then(|guid| self.character_element(guid));
                element.map_or_else(Vec::new, |element| vec![DieFace::Of(element); room])
            }
            DiceGen::DifferentBasic => {
                let mut elements = Element::ALL.to_vec();
                self.rng.shuffle(&mut elements);
                elements.truncate(room);
                elements.into_iter().map(DieFace::Of).collect()
            }
        }
    }

    /// Adds `faces` to `owner`'s dice up to the limit, sorted, and announces them.
    fn add_dice(&mut self, owner: Controller, mut faces: Vec<DieFace>) {
        let priority = self.dice_priority(owner);
        let dice = &mut self.fields[owner.index()].dice;
        let before = dice.slot_faces();
        faces.truncate(DICE_MAX.saturating_sub(before.len()));
        if faces.is_empty() {
            return;
        }

        for face in faces {
            dice.push(face);
        }
        dice.sort(&priority);
        let after = dice.slot_faces();
        self.emit(Msg::AddDice {
            controller: owner,
            before,
            after,
            reason: Reason::Effect,
        });
    }

    /// Takes the owner's dice from the end into `token` until it holds `max`.
    fn absorb_dice(
        &mut self,
        catalog: &CardCatalog,
        card: CardGuid,
        max: i32,
        token: TokenKey,
        distinct: bool,
    ) -> Vec<Action> {
        let owner = self.owner(card);
        let before = self.cards[&card].tokens.get(&token).copied().unwrap_or(0);
        let room = usize::try_from(max.saturating_sub(before)).unwrap_or(0);
        let selected = absorbed(self.fields[owner.index()].dice.faces(), room, distinct);
        if selected.is_empty() {
            return Vec::new();
        }

        let faces = self.fields[owner.index()].dice.faces();
        let taken_faces: Vec<DieFace> = selected
            .iter()
            .map(|index| faces[*index as usize])
            .collect();
        self.cards
            .get_mut(&card)
            .expect("absorbing cards exist")
            .absorbed
            .extend(taken_faces);
        let slots = self.fields[owner.index()].dice.slots_of(&selected);
        self.fields[owner.index()].dice.remove(&selected);
        let taken = i32::try_from(selected.len()).expect("a handful of dice");
        self.emit(Msg::CostDice {
            controller: owner,
            selected: slots,
            reason: Reason::Effect,
        });

        self.set_token(catalog, card, token, before + taken, Reason::Effect)
    }

    /// The side `to` switches and how; `None` when nothing switches.
    fn switching(&self, ctx: &ScriptCtx, to: SwitchTo) -> Option<(Controller, Hop)> {
        let owner = self.owner(ctx.this);
        match to {
            SwitchTo::Next => Some((owner, Hop::Next)),
            SwitchTo::Previous => Some((owner, Hop::Back)),
            SwitchTo::OpponentNext => Some((owner.other(), Hop::Next)),
            SwitchTo::OpponentPrevious => Some((owner.other(), Hop::Back)),
            SwitchTo::Character(id) => {
                let target = self.living_of(owner, id)?;
                let field = &self.fields[owner.index()];
                let slot = field.characters.iter().position(|guid| *guid == target)?;
                (field.active != Some(slot)).then_some((owner, Hop::To(slot)))
            }
            SwitchTo::Selected => {
                let target = ctx.targets.first().copied()?;
                let field = &self.fields[owner.index()];
                let slot = field.characters.iter().position(|guid| *guid == target)?;
                let living = self.life(target) == Some(Life::Alive);
                (living && field.active != Some(slot)).then_some((owner, Hop::To(slot)))
            }
            SwitchTo::Holder => {
                let holder = self.cards[&ctx.this].attached_to?;
                let field = &self.fields[owner.index()];
                let slot = field.characters.iter().position(|guid| *guid == holder)?;
                let living = self.life(holder) == Some(Life::Alive);
                (living && field.active != Some(slot)).then_some((owner, Hop::To(slot)))
            }
            SwitchTo::OpponentNearest => {
                let target = self.nearest_foe(ctx.this)?;
                let field = &self.fields[owner.other().index()];
                let slot = field.characters.iter().position(|guid| *guid == target)?;
                (field.active != Some(slot)).then_some((owner.other(), Hop::To(slot)))
            }
            SwitchTo::EventCharacterNext | SwitchTo::EventCharacterPreviousSwapping => {
                let character = ctx.event.as_ref()?.character?;
                let side = self.owner(character);
                let active = self.active(side) == Some(character);
                let hop = match to {
                    SwitchTo::EventCharacterNext => Hop::Next,
                    _ => Hop::Back,
                };
                (active && self.life(character) == Some(Life::Alive)).then_some((side, hop))
            }
        }
    }

    /// Switches `side`'s active character to the next or previous living one, wrapping, or a slot.
    fn change_onstage(
        &mut self,
        catalog: &CardCatalog,
        side: Controller,
        hop: Hop,
        skill: SkillId,
    ) -> Vec<Action> {
        let field = &self.fields[side.index()];
        let Some(from) = field.active else {
            return Vec::new();
        };
        let count = field.characters.len();
        let next = match hop {
            Hop::To(slot) => Some(slot),
            Hop::Next | Hop::Back => (1..count)
                .map(|step| match hop {
                    Hop::Back => (from + count - step) % count,
                    _ => (from + step) % count,
                })
                .find(|slot| self.life(field.characters[*slot]) == Some(Life::Alive)),
        };
        let Some(slot) = next else {
            return Vec::new();
        };

        let card = field.characters[slot];
        let left = field.characters[from];
        self.fields[side.index()].active = Some(slot);
        self.fields[side.index()]
            .round_vars
            .switched_in
            .insert(card);
        self.emit(Msg::SelectOnStageByEffect {
            controller: side,
            card,
            skill,
        });
        let event = Event {
            character: Some(card),
            from: Some(left),
            effect: Some(skill),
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

        let spent = token == TokenKey::LIFE && after <= 0 && self.in_play(card);
        // A preparing card leaves once its skill is used, so an emptied shield keeps it.
        if spent && self.prepared_skill(catalog, card).is_none() {
            return self.leave_play(catalog, card, reason);
        }
        if token == TokenKey::NYX_VALUE && after != before && self.in_play(card) {
            let point = match after < before {
                true => TriggerPoint::NightsoulSpent,
                false => TriggerPoint::NightsoulGained,
            };
            let changed = Event {
                character: self.own_character(card),
                card: Some(card),
                amount: Some(before.abs_diff(after)),
                ..Event::at(point, self.owner(card))
            };
            return vec![Action::Fire(changed)];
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
                let token = usage.token.unwrap_or(TokenKey::LIFE);
                tokens.push((token, self.value(catalog, &ctx, usage.count)));
            }
            if let Some(duration) = &script.duration {
                tokens.push((
                    TokenKey::ROUND_COUNT,
                    self.value(catalog, &ctx, duration.rounds),
                ));
            }
            for modifier in &script.modifiers {
                if let Modifier::AddShield {
                    points: Some(points),
                    token,
                    ..
                } = modifier
                {
                    tokens.push((*token, self.value(catalog, &ctx, *points)));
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
    pub(crate) fn create_card(
        &mut self,
        catalog: &CardCatalog,
        ctx: &ScriptCtx,
        created: Created,
    ) -> Vec<Action> {
        let Created {
            id,
            place,
            max_stack,
            duration,
            counter,
            one_per_side,
            usage,
            shield,
            prepare,
            offered,
        } = created;
        let duration =
            duration.map(|rounds| (TokenKey::ROUND_COUNT, self.value(catalog, ctx, rounds)));
        let counter = counter.map(|start| (TokenKey::COUNTER, self.value(catalog, ctx, start)));
        let usage = usage.map(|count| (TokenKey::LIFE, self.value(catalog, ctx, count)));
        let shield =
            shield.map(|points| (shield_token(catalog, id), self.value(catalog, ctx, points)));
        let overrides: Vec<(TokenKey, i32)> = [duration, counter, usage, shield]
            .into_iter()
            .flatten()
            .collect();
        let owner = self.owner(ctx.this);
        let side = |side: Side| match side {
            Side::Own => owner,
            Side::Opponent => owner.other(),
        };
        let (controller, zone, holder) = match place {
            Place::Status { on } => {
                let removed = self.fields[owner.index()].vacated.is_some();
                let fallen = removed
                    || self
                        .active(owner)
                        .is_some_and(|active| self.life(active) == Some(Life::Defeated));
                if on == Target::ActiveOrChosen && fallen {
                    self.chosen_statuses.push((ctx.clone(), created));
                    return Vec::new();
                }
                let Some(character) = self.living(catalog, ctx, on).into_iter().next() else {
                    self.burn_pick(offered, owner);
                    return Vec::new();
                };
                (self.owner(character), Zone::Modify, Some(character))
            }
            Place::CombatStatus { side: which } => (side(which), Zone::OnStage, None),
            Place::Summon { side: which } => (side(which), Zone::Summon, None),
            Place::Support { side: which } => (side(which), Zone::Assist, None),
            Place::Hand => return self.create_in_hand(owner, id, offered),
            Place::Deck { side: which, at } => {
                return self.create_in_deck(side(which), id, at, offered);
            }
        };

        let mut actions = Vec::new();
        if one_per_side && let Some(holder) = holder {
            actions.extend(self.drop_elsewhere(catalog, controller, id, holder));
        }
        let zone_cards = self.zone_cards(controller, zone, holder);
        let existing = zone_cards
            .iter()
            .copied()
            .find(|guid| self.cards[guid].id == id);
        if let Some(existing) = existing {
            let cap = max_stack.map(|max| self.value(catalog, ctx, max));
            let mut starts = self.starting_tokens(catalog, existing);
            starts.retain(|(token, _)| overrides.iter().all(|(over, _)| over != token));
            starts.extend(overrides);
            for (token, start) in starts {
                let held = self.cards[&existing].tokens.get(&token).copied();
                let value = stacked(held.unwrap_or(0), start, cap);
                actions.extend(self.set_token(catalog, existing, token, value, Reason::Effect));
            }
            if prepare.is_some() {
                self.cards.get_mut(&existing).expect("in play").prepares = prepare;
            }
            self.burn_pick(offered, controller);
            return actions;
        }
        let limit = match zone {
            Zone::Summon => SUMMONS_MAX,
            Zone::Assist => SUPPORTS_MAX,
            _ => usize::MAX,
        };
        if zone_cards.len() >= limit {
            self.burn_pick(offered, controller);
            return actions;
        }

        let card = self.take_or_add(offered, id, controller, zone);
        let tokens = self.starting_tokens(catalog, card);
        let state = self.cards.get_mut(&card).expect("just added");
        state.tokens.extend(tokens.into_iter().chain(overrides));
        state.prepares = prepare;
        self.place_created(controller, zone, holder, card, offered);
        if let Some(holder) = holder {
            self.on_attached(catalog, holder, card);
        }
        if zone == Zone::Summon {
            self.stats[controller.index()].summons_created += 1;
        }

        let life = self.cards[&card].tokens.get(&TokenKey::LIFE);
        if life.is_some_and(|life| *life <= 0) {
            actions.extend(self.leave_play(catalog, card, Reason::Effect));
        }
        let skills = catalog.entry_skills(id);
        actions.extend(skills.into_iter().map(|skill| Action::UseSkill {
            source: card,
            skill,
            from_seq: 0,
            use_kind: SkillUse::Effect,
            reacted: None,
            targets: Vec::new(),
        }));
        let event = Event {
            card: Some(card),
            ..Event::at(TriggerPoint::EnterPlay, controller)
        };
        actions.push(Action::Fire(event));
        if zone == Zone::Summon {
            actions.push(Action::Fire(Event {
                card: Some(card),
                ..Event::at(TriggerPoint::AddSummon, controller)
            }));
        }
        if holder.is_some() && self.prepared_skill(catalog, card).is_some() {
            actions.push(Action::Fire(Event {
                character: holder,
                card: Some(card),
                ..Event::at(TriggerPoint::Prepare, controller)
            }));
        }

        actions
    }

    /// Each of `owner`'s cards in play of one id of a pair takes the other, one `CardHenshin` each.
    fn henshin(&mut self, catalog: &CardCatalog, owner: Controller, pairs: &[[CardId; 2]]) {
        let changing: Vec<(CardGuid, CardId)> = self
            .cards
            .values()
            .filter(|card| card.owner == owner)
            .filter(|card| !matches!(card.zone, Zone::Deck | Zone::Hand | Zone::Removed))
            .filter_map(|card| henshin_to(pairs, card.id).map(|to| (card.guid, to)))
            .collect();

        for (guid, to) in changing {
            self.henshin_card(catalog, guid, to);
        }
    }

    /// Card `guid` takes the id `to`, keeping all it holds, with one `CardHenshin`.
    fn henshin_card(&mut self, catalog: &CardCatalog, guid: CardGuid, to: CardId) {
        let card = self.cards.get_mut(&guid).expect("changing card exists");
        card.id = to;
        card.tokens.insert(
            TokenKey::HENSHIN_CARD_ID,
            i32::try_from(to.0).unwrap_or_default(),
        );

        let skills = match (catalog.character(to), catalog.card(to)) {
            (Some(character), _) => character.skills.clone(),
            (None, Some(card)) => card.skills.clone(),
            (None, None) => Vec::new(),
        };
        let card = self.snapshot(guid);
        self.emit(Msg::CardHenshin { card, skills });
    }

    /// Creates the statuses `ActiveOrChosen` held back for `who` on its newly picked active one.
    pub(crate) fn place_chosen_statuses(&mut self, catalog: &CardCatalog, who: Controller) {
        let actions = self.create_chosen_statuses(catalog, who);
        self.resolve(catalog, actions);
    }

    /// Creates `who`'s held `ActiveOrChosen` statuses on its active one; what they set off returns.
    pub(crate) fn create_chosen_statuses(
        &mut self,
        catalog: &CardCatalog,
        who: Controller,
    ) -> Vec<Action> {
        let held = std::mem::take(&mut self.chosen_statuses);
        let (mine, others): (Vec<_>, Vec<_>) = held
            .into_iter()
            .partition(|(ctx, _)| self.owner(ctx.this) == who);
        self.chosen_statuses = others;

        let mut actions = Vec::new();
        for (ctx, created) in mine {
            let created = Created {
                place: Place::Status { on: Target::Active },
                ..created
            };
            actions.extend(self.create_card(catalog, &ctx, created));
        }

        actions
    }

    /// Takes an attached card out of play and back into its owner's hand, unless that is full.
    /// `target` itself if attached; a chosen character gives what the played card's choice
    /// asks it to hold (`HAS_MODIFY_STATE_WITH_TAG`), as the 7.2 client picks the holder.
    fn returned_cards(
        &self,
        catalog: &CardCatalog,
        ctx: &ScriptCtx,
        target: CardGuid,
    ) -> Vec<CardGuid> {
        let state = &self.cards[&target];
        if state.attached_to.is_some() {
            return match self.in_play(target) {
                true => vec![target],
                false => Vec::new(),
            };
        }
        let Some(character) = state.character.as_ref() else {
            return Vec::new();
        };

        let played = self.cards[&ctx.this].id;
        let wanted: Vec<u32> = catalog
            .choose_configs(played)
            .iter()
            .flat_map(|config| &config.conds)
            .filter(|cond| cond.kind == Some(GcgChooseCondType::HasModifyStateWithTag))
            .map(|cond| cond.value)
            .collect();
        let held = |card: &CardGuid| {
            catalog.card(self.cards[card].id).is_some_and(|def| {
                def.tags
                    .iter()
                    .any(|tag| tag.wire().is_some_and(|value| wanted.contains(&value)))
            })
        };

        character.attachments.iter().copied().filter(held).collect()
    }

    fn return_to_hand(&mut self, catalog: &CardCatalog, card: CardGuid) -> Vec<Action> {
        let owner = self.owner(card);
        let mut actions = self.leave_play(catalog, card, Reason::Effect);
        let limit = usize::try_from(self.rule.hand_limit).expect("a hand limit fits usize");
        if self.fields[owner.index()].hand.len() >= limit {
            return actions;
        }

        let state = self.cards.get_mut(&card).expect("left play");
        state.zone = Zone::Hand;
        state.tokens.clear();
        state.round_uses.clear();
        state.absorbed.clear();
        let hand = &mut self.fields[owner.index()].hand;
        let pos = u32::try_from(hand.len()).expect("a hand fits u32");
        hand.push(card);
        let snapshot = self.snapshot(card);
        self.emit(Msg::NewCard { card: snapshot });
        self.emit(Msg::AddCards {
            controller: owner,
            zone: Zone::Hand,
            cards: vec![card],
            reason: Reason::Effect,
            pos,
        });
        actions.push(Action::Fire(Event {
            card: Some(card),
            ..Event::at(TriggerPoint::AddHandCard, owner)
        }));

        actions
    }

    /// Moves a support to the other side's support zone when that zone has room.
    fn transfer_to_opponent(&mut self, card: CardGuid) {
        let owner = self.owner(card);
        let to = owner.other();
        let supported = self.fields[owner.index()].supports.contains(&card);
        if !supported || self.fields[to.index()].supports.len() >= SUPPORTS_MAX {
            return;
        }

        self.fields[owner.index()]
            .supports
            .retain(|guid| *guid != card);
        self.emit(Msg::RemoveCards {
            controller: owner,
            zone: Zone::Assist,
            cards: vec![card],
            reason: Reason::Effect,
        });
        self.cards.get_mut(&card).expect("in play").owner = to;
        let supports = &mut self.fields[to.index()].supports;
        let pos = u32::try_from(supports.len()).expect("a support zone holds a handful");
        supports.push(card);
        let snapshot = self.snapshot(card);
        self.emit(Msg::NewCard { card: snapshot });
        self.emit(Msg::AddCards {
            controller: to,
            zone: Zone::Assist,
            cards: vec![card],
            reason: Reason::Effect,
            pos,
        });
    }

    /// Adds `id` to `owner`'s hand, shown to its owner as a drawn card; nothing on a full hand.
    fn create_in_hand(
        &mut self,
        owner: Controller,
        id: CardId,
        offered: Option<CardGuid>,
    ) -> Vec<Action> {
        let limit = usize::try_from(self.rule.hand_limit).expect("a hand limit fits usize");
        if self.fields[owner.index()].hand.len() >= limit {
            self.burn_pick(offered, owner);
            return Vec::new();
        }

        let card = self.take_or_add(offered, id, owner, Zone::Hand);
        let hand = &mut self.fields[owner.index()].hand;
        let pos = u32::try_from(hand.len()).expect("a hand fits u32");
        hand.push(card);
        self.announce(card, offered);
        self.emit(Msg::AddCards {
            controller: owner,
            zone: Zone::Hand,
            cards: vec![card],
            reason: Reason::Effect,
            pos,
        });

        vec![Action::Fire(Event {
            card: Some(card),
            ..Event::at(TriggerPoint::AddHandCard, owner)
        })]
    }

    fn create_in_deck(
        &mut self,
        owner: Controller,
        id: CardId,
        at: DeckSpot,
        offered: Option<CardGuid>,
    ) -> Vec<Action> {
        let length = self.fields[owner.index()].deck.len();
        let slot = match at {
            DeckSpot::Top => length,
            DeckSpot::Random => {
                let bound = u32::try_from(length + 1).expect("a deck fits u32");
                self.rng.below(bound) as usize
            }
            DeckSpot::Spread { part, parts } => {
                length * usize::from(part) / usize::from(parts.max(1))
            }
            DeckSpot::FromTop(from_top) => length.saturating_sub(usize::from(from_top).max(1) - 1),
            DeckSpot::WithinTop(top) => {
                let span = u32::try_from(usize::from(top).min(length)).expect("a deck fits u32");
                length - self.rng.below(span + 1) as usize
            }
        };
        let card = self.take_or_add(offered, id, owner, Zone::Deck);
        self.fields[owner.index()].deck.insert(slot, card);
        self.announce(card, offered);
        self.emit(Msg::AddCards {
            controller: owner,
            zone: Zone::Deck,
            cards: vec![card],
            reason: Reason::Effect,
            pos: 0,
        });

        Vec::new()
    }

    /// Takes statuses of `id` off `controller`'s characters other than `holder`.
    fn drop_elsewhere(
        &mut self,
        catalog: &CardCatalog,
        controller: Controller,
        id: CardId,
        holder: CardGuid,
    ) -> Vec<Action> {
        let elsewhere: Vec<CardGuid> = self.fields[controller.index()]
            .characters
            .iter()
            .filter(|character| **character != holder)
            .filter_map(|character| self.character(*character))
            .flat_map(|state| state.attachments.iter().copied())
            .filter(|card| self.cards[card].id == id)
            .collect();

        let mut actions = Vec::new();
        for card in elsewhere {
            actions.extend(self.leave_play(catalog, card, Reason::Effect));
        }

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

    /// The offered card moved to `zone` for `owner`, else a new card there.
    fn take_or_add(
        &mut self,
        offered: Option<CardGuid>,
        id: CardId,
        owner: Controller,
        zone: Zone,
    ) -> CardGuid {
        let Some(card) = offered else {
            return self.add_card(id, owner, zone);
        };

        let state = self.cards.get_mut(&card).expect("offered cards exist");
        state.owner = owner;
        state.zone = zone;

        card
    }

    /// Shows a created card; a Select pick went out with its offer, so only its tokens follow.
    fn announce(&mut self, card: CardGuid, offered: Option<CardGuid>) {
        if offered.is_none() {
            let snapshot = self.snapshot(card);
            self.emit(Msg::NewCard { card: snapshot });
            return;
        }

        let tokens: Vec<(TokenKey, i32)> = self.cards[&card]
            .tokens
            .iter()
            .map(|(token, value)| (*token, *value))
            .collect();
        for (token, after) in tokens {
            self.emit(Msg::TokenChange {
                card,
                token,
                before: 0,
                after,
                reason: Reason::Effect,
            });
        }
    }

    /// A Select pick with no room, burned as a discard; 7.2 moves cards only out of deck or hand.
    fn burn_pick(&mut self, offered: Option<CardGuid>, controller: Controller) {
        let Some(card) = offered else {
            return;
        };

        self.emit(Msg::MoveCard {
            controller,
            from: Zone::Hand,
            to: Zone::Removed,
            cards: vec![card],
            failed: vec![card],
            reason: Reason::Effect,
        });
    }

    fn place_created(
        &mut self,
        controller: Controller,
        zone: Zone,
        holder: Option<CardGuid>,
        card: CardGuid,
        offered: Option<CardGuid>,
    ) {
        let held = self.zone_cards(controller, zone, holder).len();
        let pos = u32::try_from(held).expect("a zone holds a handful");
        let field = &mut self.fields[controller.index()];
        match zone {
            Zone::OnStage => field.combat_statuses.push(card),
            Zone::Summon => field.summons.push(card),
            Zone::Assist => field.supports.push(card),
            _ => {}
        }
        self.announce(card, offered);

        let Some(character) = holder else {
            self.emit(Msg::AddCards {
                controller,
                zone,
                cards: vec![card],
                reason: Reason::Effect,
                pos,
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
            pos,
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
            holder: self.cards[&card].attached_to,
            ..Event::at(TriggerPoint::LeavePlay, owner)
        };
        let mut actions = self.collect(catalog, &event);
        actions.push(Action::Fire(Event {
            point: TriggerPoint::CardLeavePlay,
            ..event
        }));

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
        if zone == Zone::Assist {
            field.supports_discarded += 1;
        }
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

/// Where a `ChangeOnstage` goes from the active character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hop {
    Next,
    Back,
    To(usize),
}

/// The dice indices an absorb of up to `room` takes from the end; `distinct` keeps one per element.
/// The other half of the pair holding `id`.
fn henshin_to(pairs: &[[CardId; 2]], id: CardId) -> Option<CardId> {
    pairs.iter().find_map(|&[first, second]| {
        if id == first {
            Some(second)
        } else if id == second {
            Some(first)
        } else {
            None
        }
    })
}

fn absorbed(faces: &[DieFace], room: usize, distinct: bool) -> Vec<u32> {
    let mut taken: Vec<usize> = Vec::new();
    for index in (0..faces.len()).rev() {
        if taken.len() == room {
            break;
        }
        let face = faces[index];
        let repeat = taken.iter().any(|other| faces[*other] == face);
        if distinct && (face == DieFace::Omni || repeat) {
            continue;
        }
        taken.push(index);
    }
    taken.sort_unstable();

    taken
        .into_iter()
        .map(|index| u32::try_from(index).expect("a handful of dice"))
        .collect()
}

/// One `CreateCard`, its values unread.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Created {
    id: CardId,
    place: Place,
    max_stack: Option<Value>,
    duration: Option<Value>,
    counter: Option<Value>,
    one_per_side: bool,
    usage: Option<Value>,
    shield: Option<Value>,
    prepare: Option<SkillId>,
    /// The Select offer's picked card, placed in its stead.
    offered: Option<CardGuid>,
}

impl Created {
    /// A Select offer's pick, placed as itself so the 7.2 client clears it from the offer.
    pub(crate) fn picked(card: CardGuid, id: CardId, place: Place) -> Self {
        Self {
            id,
            place,
            max_stack: None,
            duration: None,
            counter: None,
            one_per_side: false,
            usage: None,
            shield: None,
            prepare: None,
            offered: Some(card),
        }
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

/// The token card `id`'s first `AddShield` counts its points in, `SHIELD` when it has none.
fn shield_token(catalog: &CardCatalog, id: CardId) -> TokenKey {
    let skills = catalog.card(id).map_or(&[][..], |card| &card.skills);
    skills
        .iter()
        .filter_map(|skill| catalog.script(*skill))
        .flat_map(|script| &script.modifiers)
        .find_map(|modifier| match modifier {
            Modifier::AddShield { token, .. } => Some(*token),
            _ => None,
        })
        .unwrap_or(TokenKey::SHIELD)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        GcgCardType, GcgChooseCamp, GcgChooseCond, GcgChooseCondType, GcgChooseRow, GcgChooseSort,
        GcgChooseSortType,
    };

    use super::*;
    use crate::damage::DamageElement;
    use crate::dice::{CostKind, Dice, Element};
    use crate::ids::SkillId;
    use crate::ops::Operation;
    use crate::phase::{Awaiting, Phase};
    use crate::script::{Cmp, Condition};
    use crate::testing::{
        T0, TestCatalog, add_to_hand, create, give_omni, in_main, msgs, pass_round, run, set_hp,
        with_card,
    };

    const STATUS: u32 = 900_001;
    const SUMMON: u32 = 900_002;
    const EVENT: u32 = 900_003;
    const STAT: TokenKey = TokenKey(100);

    const ON_CHARACTER: Place = Place::Status {
        on: Target::Character,
    };
    const COMBAT: Place = Place::CombatStatus { side: Side::Own };
    const OWN_SUMMON: Place = Place::Summon { side: Side::Own };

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
            tag: None,
            lowest: false,
        };
        run(&mut duel, &catalog, own[0], effect);

        assert_eq!(hp(&duel, &own), [10, 8, 10]);
        assert_eq!(duel.stats[0].healing_received, 4);
    }

    #[test]
    fn a_lowest_heal_takes_the_tagged_living_character_with_the_least_hp() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        set_hp(&mut duel, own[0], 3);
        set_hp(&mut duel, own[1], 6);
        set_hp(&mut duel, own[2], 5);

        let hydro = r#"{"type": "Heal", "amount": 1, "target": "AllCharacters",
            "tag": "GCG_TAG_ELEMENT_HYDRO", "lowest": true}"#;
        run(&mut duel, &catalog, own[0], effect(hydro));
        let tagged = hp(&duel, &own);
        let any = r#"{"type": "Heal", "amount": 1, "target": "AllCharacters", "lowest": true}"#;
        run(&mut duel, &catalog, own[0], effect(any));

        assert_eq!(tagged, [3, 7, 5]);
        assert_eq!(hp(&duel, &own), [4, 7, 5]);
    }

    #[test]
    fn a_lowest_heal_takes_the_first_in_field_order_of_a_tie() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        set_hp(&mut duel, own[0], 5);
        set_hp(&mut duel, own[1], 3);
        set_hp(&mut duel, own[2], 3);

        let any = r#"{"type": "Heal", "amount": 1, "target": "AllCharacters", "lowest": true}"#;
        run(&mut duel, &catalog, own[0], effect(any));

        assert_eq!(hp(&duel, &own), [5, 4, 3]);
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
    fn remove_aura_takes_only_the_named_elements_and_sets_off_nothing() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        let aura = &mut duel.character_mut(b).unwrap().aura;
        aura.apply(Element::Cryo, catalog.reactions(), &[]);
        aura.apply(Element::Dendro, catalog.reactions(), &[]);
        let remove = |elements: &[Element]| Effect::RemoveAura {
            elements: elements.to_vec(),
            target: Target::OpponentActive,
        };

        let cryo_and_pyro = remove(&[Element::Cryo, Element::Pyro]);
        run(&mut duel, &catalog, a, cryo_and_pyro);
        let left = duel.character(b).unwrap().aura.elements().to_vec();
        run(&mut duel, &catalog, a, remove(&[Element::Dendro]));

        assert_eq!(left, [Element::Dendro]);
        assert!(duel.character(b).unwrap().aura.is_empty());
        assert_eq!(duel.stats[0].reactions, 0);
        let gone = Msg::TokenChange {
            card: b,
            token: attach_token(Element::Dendro),
            before: 1,
            after: 0,
            reason: Reason::Effect,
        };
        assert!(msgs(&duel.take_log()).contains(&&gone));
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
                duration: None,
                counter: None,
                one_per_side: false,
                usage: None,
                shield: None,
                prepare: None,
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
                card: None,
                random: false,
                tag: None,
                except: None,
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
            from: None,
            tag: None,
            reset_round_uses: false,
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
                side: Side::Own,
                extreme_cost: false,
            },
        );
        let hand = duel.field(Controller::A).hand.clone();
        let filter = crate::script::CardFilter {
            kind: None,
            tag: Some(crate::script::CardTag("GCG_TAG_FOOD".into())),
            mark: None,
            card: None,
        };
        run(
            &mut duel,
            &catalog,
            a,
            Effect::Draw {
                count: Value::Const(5),
                filter: Some(filter),
                side: Side::Own,
                extreme_cost: false,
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
    fn a_draw_filtered_by_card_takes_only_copies_of_that_card() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let wanted = TestCatalog::EVENT.0 + 7;
        let before = duel.field(Controller::A).hand.len();
        let filter = crate::script::CardFilter {
            kind: None,
            tag: None,
            mark: None,
            card: Some(CardId(wanted)),
        };

        run(
            &mut duel,
            &catalog,
            a,
            Effect::Draw {
                count: Value::Const(3),
                filter: Some(filter),
                side: Side::Own,
                extreme_cost: false,
            },
        );

        let drawn = &duel.field(Controller::A).hand[before..];
        assert_eq!(drawn.len(), 2);
        assert!(drawn.iter().all(|guid| duel.cards[guid].id.0 == wanted));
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
            offered: Vec::new(),
            can_refresh: false,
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
            distinct: false,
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
            distinct: false,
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
            element: None,
            tag: None,
            first: false,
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
            givers: 1,
        };
        run(&mut duel, &catalog, own[0], effect);

        let energy: Vec<u32> = own
            .iter()
            .map(|guid| duel.character(*guid).unwrap().energy)
            .collect();
        assert_eq!(energy, [1, 1, 0]);
    }

    #[test]
    fn an_effect_switch_names_the_skill_running_it() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let ctx = ScriptCtx::new(own[0], SkillId(13011));
        let effect = Effect::ChangeOnstage { to: SwitchTo::Next };
        duel.log.clear();

        duel.resolve(&catalog, vec![Action::Effect { ctx, effect }]);

        let msgs: Vec<&Msg> = duel.log.iter().flat_map(|pack| &pack.msgs).collect();
        let by_effect = Msg::SelectOnStageByEffect {
            controller: Controller::A,
            card: own[1],
            skill: SkillId(13011),
        };
        assert!(msgs.contains(&&by_effect), "{msgs:?}");
        assert!(
            !msgs
                .iter()
                .any(|msg| matches!(msg, Msg::SelectOnStage { .. }))
        );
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

        let others = duel.targets(&catalog, &about(a, foes[1]), Target::EventCharacterOthers);
        let no_event = duel.targets(
            &catalog,
            &ScriptCtx::new(a, SkillId(0)),
            Target::EventCharacterOthers,
        );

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
            duration: None,
            counter: None,
            one_per_side: false,
            usage: None,
            shield: None,
            prepare: None,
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
    fn create_card_with_a_max_stack_adds_its_usage_override_up_to_it() {
        let catalog = status(r#""usage": {"count": 1}"#);
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let stacked = Effect::CreateCard {
            card: CardId(STATUS),
            place: ON_CHARACTER,
            max_stack: Some(Value::Const(7)),
            duration: None,
            counter: None,
            one_per_side: false,
            usage: Some(Value::Const(3)),
            shield: None,
            prepare: None,
        };

        let mut usages = Vec::new();
        for _ in 0..3 {
            run(&mut duel, &catalog, a, stacked.clone());
            let status = duel.character(a).unwrap().attachments[0];
            usages.push(token(&duel, status, TokenKey::LIFE));
        }

        assert_eq!(usages, [Some(3), Some(6), Some(7)]);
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
            target: Target::This,
            card: None,
            tag: None,
            max: None,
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
    fn halve_rounds_down_and_a_life_halved_to_zero_removes_the_card() {
        let catalog = status(r#""usage": {"count": 1}"#);
        let mut duel = in_main(&catalog, [0, 0]);
        let status = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let halve = |token| Effect::ChangeCardVar {
            token,
            op: VarOp::Halve,
            value: Value::Const(0),
            target: Target::This,
            card: None,
            tag: None,
            max: None,
        };
        duel.cards.get_mut(&status).unwrap().tokens.insert(STAT, 7);

        run(&mut duel, &catalog, status, halve(STAT));
        let stat = token(&duel, status, STAT);
        run(&mut duel, &catalog, status, halve(TokenKey::LIFE));

        assert_eq!(stat, Some(3));
        assert_eq!(duel.cards[&status].zone, Zone::Removed);
    }

    #[test]
    fn chance_runs_then_at_percent_times_times_out_of_a_hundred() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let status = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let chance = |percent, times| {
            effect(&format!(
                r#"{{"type": "Chance", "percent": {percent}, "times": {times}, "then": [
                {{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}}]}}"#
            ))
        };

        for _ in 0..20 {
            run(&mut duel, &catalog, status, chance(10, 10));
            run(&mut duel, &catalog, status, chance(10, 0));
            run(&mut duel, &catalog, status, chance(0, 5));
        }

        assert_eq!(token(&duel, status, STAT), Some(20));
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

    fn effect(json: &str) -> Effect {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn conditional_runs_then_when_it_holds_and_otherwise_when_not() {
        let catalog = with_card(CardCatalog::for_tests(), SUMMON, GcgCardType::Summon, "").build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        let branch = effect(
            r#"{"type": "Conditional", "when": {"type": "CountOf", "of": "Summons",
                "cmp": "Eq", "value": 0},
                "then": [{"type": "Damage", "element": "Piercing", "amount": 1,
                    "target": "OpponentActive"}],
                "otherwise": [{"type": "Damage", "element": "Piercing", "amount": 3,
                    "target": "OpponentActive"}]}"#,
        );

        run(&mut duel, &catalog, a, branch.clone());
        create(
            &mut duel,
            &catalog,
            Controller::A,
            SUMMON,
            Place::Summon { side: Side::Own },
        );
        run(&mut duel, &catalog, a, branch);

        assert_eq!(duel.character(b).unwrap().hp, 6);
    }

    #[test]
    fn create_random_card_prefers_ids_not_yet_in_the_zone() {
        let catalog = with_card(
            with_card(CardCatalog::for_tests(), SUMMON, GcgCardType::Summon, ""),
            SUMMON + 1,
            GcgCardType::Summon,
            "",
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let summon = Place::Summon { side: Side::Own };
        create(&mut duel, &catalog, Controller::A, SUMMON, summon);
        let two = effect(&format!(
            r#"{{"type": "CreateRandomCard", "cards": [{SUMMON}, {}], "count": 2,
                "place": {{"type": "Summon", "side": "Own"}}, "prefer_absent": true}}"#,
            SUMMON + 1
        ));

        run(&mut duel, &catalog, a, two);

        let ids: Vec<u32> = duel
            .field(Controller::A)
            .summons
            .iter()
            .map(|guid| duel.cards[guid].id.0)
            .collect();
        assert_eq!(ids, [SUMMON, SUMMON + 1]);
    }

    #[test]
    fn a_created_cards_duration_counts_down_each_round_and_removes_it_at_zero() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let lasting = effect(&format!(
            r#"{{"type": "CreateCard", "card": {STATUS},
                "place": {{"type": "Status", "on": "Character"}}, "duration": 2}}"#
        ));
        run(&mut duel, &catalog, a, lasting);
        let card = CardGuid::new(duel.next_guid - 1).unwrap();

        pass_round(&catalog, &mut duel);
        let after_one = token(&duel, card, TokenKey::ROUND_COUNT);
        pass_round(&catalog, &mut duel);

        assert_eq!(after_one, Some(1));
        assert_eq!(duel.cards[&card].zone, Zone::Removed);
        assert!(duel.character(a).unwrap().attachments.is_empty());
    }

    #[test]
    fn a_scripts_duration_is_a_starting_round_count() {
        let catalog = status(r#""duration": {"rounds": 3}"#);
        let mut duel = in_main(&catalog, [0, 0]);

        let card = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);

        assert_eq!(token(&duel, card, TokenKey::ROUND_COUNT), Some(3));
    }

    #[test]
    fn change_card_var_on_selected_summons_changes_their_usage() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            SUMMON,
            GcgCardType::Summon,
            r#""usage": {"count": 2}"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let summon = Place::Summon { side: Side::Own };
        let theirs = create(&mut duel, &catalog, Controller::B, SUMMON, summon);
        let a = duel.active(Controller::A).unwrap();
        let send_off = effect(
            r#"{"type": "ChangeCardVar", "token": 8, "op": "Sub", "value": 2,
                "target": "Selected"}"#,
        );

        let ctx = ScriptCtx {
            targets: vec![theirs],
            ..ScriptCtx::new(a, SkillId(0))
        };
        duel.resolve(
            &catalog,
            vec![Action::Effect {
                ctx,
                effect: send_off,
            }],
        );

        assert_eq!(duel.cards[&theirs].zone, Zone::Removed);
        assert!(duel.field(Controller::B).summons.is_empty());
    }

    #[test]
    fn summons_targets_every_summon_of_a_side() {
        let catalog = with_card(CardCatalog::for_tests(), SUMMON, GcgCardType::Summon, "").build();
        let mut duel = in_main(&catalog, [0, 0]);
        let summon = Place::Summon { side: Side::Own };
        create(&mut duel, &catalog, Controller::A, SUMMON, summon);
        create(&mut duel, &catalog, Controller::B, SUMMON, summon);
        let a = duel.active(Controller::A).unwrap();

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "DestroyCard", "target": "Summons"}"#),
        );
        let own_left = duel.field(Controller::A).summons.len();
        let oath = r#"{"type": "DestroyCard", "target": "OpponentSummons"}"#;
        run(&mut duel, &catalog, a, effect(oath));

        assert_eq!(own_left, 0);
        assert!(duel.field(Controller::B).summons.is_empty());
    }

    #[test]
    fn combat_statuses_names_the_owners_combat_statuses_only() {
        let catalog = with_card(CardCatalog::for_tests(), SUMMON, GcgCardType::OnStage, "").build();
        let mut duel = in_main(&catalog, [0, 0]);
        let combat = Place::CombatStatus { side: Side::Own };
        create(&mut duel, &catalog, Controller::A, SUMMON, combat);
        create(&mut duel, &catalog, Controller::B, SUMMON, combat);
        let a = duel.active(Controller::A).unwrap();

        let destroy = r#"{"type": "DestroyCard", "target": "CombatStatuses"}"#;
        run(&mut duel, &catalog, a, effect(destroy));

        assert!(duel.field(Controller::A).combat_statuses.is_empty());
        assert_eq!(duel.field(Controller::B).combat_statuses.len(), 1);
    }

    #[test]
    fn transfer_energy_takes_one_point_from_each_of_up_to_givers_characters() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        duel.character_mut(own[1]).unwrap().energy = 2;
        duel.character_mut(own[2]).unwrap().energy = 2;

        let effect = Effect::TransferEnergy {
            from: Target::Standby,
            to: Target::Active,
            givers: 2,
        };
        run(&mut duel, &catalog, own[0], effect);

        let energy: Vec<u32> = own
            .iter()
            .map(|guid| duel.character(*guid).unwrap().energy)
            .collect();
        assert_eq!(energy, [2, 1, 1]);
    }

    #[test]
    fn transfer_modify_card_from_a_character_moves_its_tagged_card_and_resets_round_uses() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            STATUS,
            GcgCardType::Modify,
            r#""per_round": 1"#,
        )
        .tags(STATUS, &["GCG_TAG_WEAPON"])
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let weapon = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        duel.cards
            .get_mut(&weapon)
            .unwrap()
            .round_uses
            .insert(SkillId(STATUS * 10), 1);
        let master = effect(
            r#"{"type": "TransferModifyCard", "from": "Selected", "tag": "GCG_TAG_WEAPON",
                "target": "SelectedSecond", "reset_round_uses": true}"#,
        );

        let ctx = ScriptCtx {
            targets: vec![own[0], own[2]],
            ..ScriptCtx::new(own[0], SkillId(0))
        };
        duel.resolve(
            &catalog,
            vec![Action::Effect {
                ctx,
                effect: master,
            }],
        );

        assert_eq!(duel.character(own[2]).unwrap().attachments, [weapon]);
        assert!(duel.cards[&weapon].round_uses.is_empty());
    }

    #[test]
    fn use_skill_makes_the_cards_character_use_the_skill_as_its_own() {
        let catalog = status(r#""on_use": [{"type": "UseSkill", "skill": 11012}]"#);
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();

        create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);

        assert_eq!(duel.character(b).unwrap().hp, 7);
        assert_eq!(duel.skill_uses(a, SkillId(11012)), 1);
        assert_eq!(duel.character(a).unwrap().energy, 1);
    }

    #[test]
    fn standby_most_hurt_names_the_standby_character_missing_the_most_hp() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let heal = effect(r#"{"type": "Heal", "amount": 2, "target": "StandbyMostHurt"}"#);

        run(&mut duel, &catalog, own[0], heal.clone());
        let unhurt = hp(&duel, &own);
        duel.character_mut(own[0]).unwrap().hp = 1;
        duel.character_mut(own[1]).unwrap().hp = 7;
        duel.character_mut(own[2]).unwrap().hp = 5;
        run(&mut duel, &catalog, own[0], heal);

        assert_eq!(unhurt, [10, 10, 10]);
        assert_eq!(hp(&duel, &own), [1, 7, 7]);
    }

    #[test]
    fn a_one_per_side_status_leaves_the_sides_other_characters_and_keeps_its_counter() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let foes = duel.field(Controller::B).characters.clone();
        let refraction = |on: &str| {
            effect(&format!(
                r#"{{"type": "CreateCard", "card": {STATUS}, "one_per_side": true,
                    "counter": 1, "place": {{"type": "Status", "on": "{on}"}}}}"#
            ))
        };

        run(&mut duel, &catalog, a, refraction("OpponentActive"));
        let first = CardGuid::new(duel.next_guid - 1).unwrap();
        run(&mut duel, &catalog, a, refraction("OpponentStandby"));
        let second = CardGuid::new(duel.next_guid - 1).unwrap();

        assert_eq!(duel.cards[&first].zone, Zone::Removed);
        assert_eq!(duel.character(foes[1]).unwrap().attachments, [second]);
        assert_eq!(token(&duel, second, TokenKey::COUNTER), Some(1));
    }

    #[test]
    fn create_card_usage_starts_its_life_over_the_scripts_own() {
        let catalog = status(r#""usage": {"count": 2}"#);
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let stronger = r#"{"type": "CreateCard", "card": 900001,
            "place": {"type": "Status", "on": "Character"}, "usage": 3}"#;
        let plain = r#"{"type": "CreateCard", "card": 900001,
            "place": {"type": "Status", "on": "Character"}}"#;

        run(&mut duel, &catalog, a, effect(stronger));
        let status = duel.character(a).unwrap().attachments[0];
        let first = token(&duel, status, TokenKey::LIFE);
        run(&mut duel, &catalog, a, effect(plain));

        assert_eq!(first, Some(3));
        assert_eq!(token(&duel, status, TokenKey::LIFE), Some(2));
    }

    #[test]
    fn destroy_card_with_an_id_takes_only_the_characters_attachments_of_that_id() {
        let catalog = with_card(
            with_card(CardCatalog::for_tests(), STATUS, GcgCardType::State, ""),
            SUMMON,
            GcgCardType::State,
            "",
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let kept = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let gone = create(&mut duel, &catalog, Controller::A, SUMMON, ON_CHARACTER);

        let destroy = r#"{"type": "DestroyCard", "target": "Character", "card": 900002}"#;
        run(&mut duel, &catalog, a, effect(destroy));

        assert_eq!(duel.character(a).unwrap().attachments, [kept]);
        assert_eq!(duel.cards[&gone].zone, Zone::Removed);
    }

    #[test]
    fn destroy_card_with_an_id_takes_the_targets_of_that_id_that_are_not_characters() {
        let catalog = with_card(
            with_card(CardCatalog::for_tests(), STATUS, GcgCardType::OnStage, ""),
            SUMMON,
            GcgCardType::OnStage,
            "",
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let combat = Place::CombatStatus { side: Side::Own };
        let kept = create(&mut duel, &catalog, Controller::A, STATUS, combat);
        let gone = create(&mut duel, &catalog, Controller::A, SUMMON, combat);

        let destroy = r#"{"type": "DestroyCard", "target": "CombatStatuses", "card": 900002}"#;
        run(&mut duel, &catalog, a, effect(destroy));

        assert_eq!(duel.field(Controller::A).combat_statuses, [kept]);
        assert_eq!(duel.cards[&gone].zone, Zone::Removed);
    }

    #[test]
    fn discard_card_takes_one_copy_of_the_id_out_of_the_owners_hand() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let hand = duel.field(Controller::A).hand.clone();
        let id = duel.cards[&hand[0]].id;

        run(
            &mut duel,
            &catalog,
            a,
            effect(&format!(r#"{{"type": "DiscardCard", "card": {}}}"#, id.0)),
        );

        assert_eq!(duel.field(Controller::A).hand, hand[1..]);
        assert_eq!(duel.cards[&hand[0]].zone, Zone::Removed);
    }

    #[test]
    fn absorb_unused_dice_fills_the_token_up_to_max_and_distinct_takes_one_per_element() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let (cryo, pyro) = (DieFace::Of(Element::Cryo), DieFace::Of(Element::Pyro));
        let status = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        duel.cards.get_mut(&status).unwrap().tokens.insert(STAT, 1);
        duel.fields[0].dice = Dice::new(vec![cryo, DieFace::Omni, pyro, pyro]);

        let absorb = r#"{"type": "AbsorbUnusedDice", "max": 4, "token": 100, "distinct": true}"#;
        run(&mut duel, &catalog, status, effect(absorb));

        assert_eq!(
            duel.field(Controller::A).dice.faces(),
            [DieFace::Omni, pyro]
        );
        assert_eq!(token(&duel, status, STAT), Some(3));
    }

    #[test]
    fn charge_keeps_its_element_and_first_and_missing_energy_puts_the_active_one_first() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let energy = |duel: &Duel| -> Vec<u32> {
            let energy = |guid: &CardGuid| duel.character(*guid).unwrap().energy;
            own.iter().map(energy).collect()
        };

        let hydro = r#"{"type": "Charge", "amount": 1, "target": "AllCharacters",
            "element": "Hydro"}"#;
        run(&mut duel, &catalog, own[0], effect(hydro));
        let after_hydro = energy(&duel);
        let first = r#"{"type": "Charge", "amount": 2, "target": "MissingEnergy", "first": true}"#;
        run(&mut duel, &catalog, own[0], effect(first));
        let after_active = energy(&duel);
        run(&mut duel, &catalog, own[0], effect(first));

        assert_eq!(after_hydro, [0, 1, 0]);
        assert_eq!(after_active, [2, 1, 0]);
        assert_eq!(energy(&duel), [2, 2, 0]);
    }

    #[test]
    fn gen_dice_of_different_basic_elements_never_repeats_and_character_element_reads_the_holder() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let standby = Place::Status {
            on: Target::Standby,
        };
        let status = create(&mut duel, &catalog, Controller::A, STATUS, standby);
        duel.fields[0].dice = Dice::new(Vec::new());

        run(
            &mut duel,
            &catalog,
            status,
            effect(r#"{"type": "GenDice", "face": "DifferentBasic", "count": 7}"#),
        );
        let mut faces = duel.field(Controller::A).dice.faces().to_vec();
        faces.sort_unstable();
        faces.dedup();
        duel.fields[0].dice = Dice::new(Vec::new());
        run(
            &mut duel,
            &catalog,
            status,
            effect(r#"{"type": "GenDice", "face": "CharacterElement", "count": 1}"#),
        );

        assert_eq!(faces.len(), 7);
        assert!(!faces.contains(&DieFace::Omni));
        assert_eq!(
            duel.field(Controller::A).dice.faces(),
            [DieFace::Of(Element::Hydro)]
        );
    }

    #[test]
    fn use_skill_by_a_character_id_has_that_character_use_it() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let hydro = duel.field(Controller::A).characters[1];
        let b = duel.active(Controller::B).unwrap();

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "UseSkill", "skill": 12012, "by": 1201}"#),
        );

        assert_eq!(hp(&duel, &[b]), [7]);
        assert_eq!(duel.skill_uses(hydro, SkillId(12012)), 1);
    }

    #[test]
    fn change_onstage_to_a_character_id_switches_straight_to_it() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();

        run(
            &mut duel,
            &catalog,
            own[0],
            effect(r#"{"type": "ChangeOnstage", "to": {"Character": 1301}}"#),
        );

        assert_eq!(duel.active(Controller::A), Some(own[2]));
    }

    #[test]
    fn create_card_in_hand_adds_it_to_the_owners_hand_up_to_the_limit() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let before = duel.field(Controller::A).hand.len();
        let to_hand = r#"{"type": "CreateCard", "card": 330001, "place": {"type": "Hand"}}"#;

        run(&mut duel, &catalog, a, effect(to_hand));
        let added = *duel.field(Controller::A).hand.last().unwrap();
        duel.rule.hand_limit = u32::try_from(before + 1).unwrap();
        run(&mut duel, &catalog, a, effect(to_hand));

        assert_eq!(duel.field(Controller::A).hand.len(), before + 1);
        assert_eq!(duel.cards[&added].zone, Zone::Hand);
        assert_eq!(duel.cards[&added].id, CardId(330_001));
    }

    #[test]
    fn create_card_in_a_deck_goes_on_top_into_its_stretch_or_anywhere() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let into = |side: &str, at: &str| {
            effect(&format!(
                r#"{{"type": "CreateCard", "card": 332001,
                "place": {{"type": "Deck", "side": "{side}", "at": {at}}}}}"#
            ))
        };
        let length = duel.field(Controller::A).deck.len();
        let ids = |duel: &Duel, who: Controller| -> Vec<CardId> {
            let deck = &duel.field(who).deck;
            deck.iter().map(|guid| duel.cards[guid].id).collect()
        };

        run(&mut duel, &catalog, a, into("Own", r#""Top""#));
        run(
            &mut duel,
            &catalog,
            a,
            into("Own", r#"{"Spread": {"part": 1, "parts": 2}}"#),
        );
        run(&mut duel, &catalog, a, into("Opponent", r#""Random""#));

        let own = ids(&duel, Controller::A);
        let top = *duel.field(Controller::A).deck.last().unwrap();
        let spread_into = length + 1;
        assert_eq!(own.len(), length + 2);
        assert_eq!(own[own.len() - 1], TestCatalog::UNWRITTEN);
        assert_eq!(own[spread_into / 2], TestCatalog::UNWRITTEN);
        assert_eq!(duel.cards[&top].zone, Zone::Deck);
        assert!(ids(&duel, Controller::B).contains(&TestCatalog::UNWRITTEN));
    }

    #[test]
    fn a_card_created_within_the_top_lands_among_those_cards() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let within = effect(
            r#"{"type": "CreateCard", "card": 332001,
            "place": {"type": "Deck", "side": "Own", "at": {"WithinTop": 2}}}"#,
        );

        for _ in 0..8 {
            run(&mut duel, &catalog, a, within.clone());
        }

        let deck = &duel.field(Controller::A).deck;
        let created = deck
            .iter()
            .filter(|guid| duel.cards[guid].id == TestCatalog::UNWRITTEN)
            .count();
        let from_top = deck.len() - created;
        assert_eq!(created, 8);
        assert!(
            deck[..from_top.saturating_sub(2)]
                .iter()
                .all(|guid| duel.cards[guid].id != TestCatalog::UNWRITTEN)
        );
    }

    #[test]
    fn cycle_hand_puts_the_costliest_cards_at_the_bottom_and_draws_as_many() {
        let costly = 900_004;
        let catalog = CardCatalog::for_tests()
            .card(costly, GcgCardType::Event, &[(CostKind::Unaligned, 3)], &[])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let hand: Vec<CardGuid> = [TestCatalog::EVENT.0, costly, costly]
            .into_iter()
            .map(|id| duel.add_card(CardId(id), Controller::A, Zone::Hand))
            .collect();
        duel.fields[0].hand = hand.clone();
        let deck = duel.field(Controller::A).deck.clone();

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "CycleHand", "highest": 2}"#),
        );

        let field = duel.field(Controller::A);
        assert_eq!(field.hand[0], hand[0]);
        assert_eq!(
            field.hand[1..],
            [deck[deck.len() - 1], deck[deck.len() - 2]]
        );
        let mut bottom = field.deck[..2].to_vec();
        bottom.sort();
        assert_eq!(bottom, hand[1..]);
        assert!(
            bottom
                .iter()
                .all(|guid| duel.cards[guid].zone == Zone::Deck)
        );
    }

    #[test]
    fn discard_hand_with_random_discards_that_many_random_hand_cards() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let hand = duel.field(Controller::A).hand.clone();

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "DiscardHand", "random": 2}"#),
        );

        let left = &duel.field(Controller::A).hand;
        assert_eq!(left.len(), hand.len() - 2);
        assert!(left.iter().all(|card| hand.contains(card)));
        assert_eq!(duel.field(Controller::A).round_vars.discards, 2);
    }

    #[test]
    fn discard_hand_with_a_cost_takes_only_hand_cards_of_that_current_cost() {
        let costly = 900_004;
        let catalog = CardCatalog::for_tests()
            .card(costly, GcgCardType::Event, &[(CostKind::Unaligned, 3)], &[])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let hand: Vec<CardGuid> = [TestCatalog::EVENT.0, costly, costly, costly]
            .into_iter()
            .map(|id| duel.add_card(CardId(id), Controller::A, Zone::Hand))
            .collect();
        duel.fields[0].hand = hand.clone();
        let reduced = hand[3];
        let marks = &mut duel.cards.get_mut(&reduced).unwrap().marks;
        marks.insert(CardMark::CostReduction, 1);

        let discard = r#"{"type": "DiscardHand", "random": 5, "cost": 3}"#;
        run(&mut duel, &catalog, a, effect(discard));

        assert_eq!(duel.field(Controller::A).hand, [hand[0], reduced]);
        assert_eq!(duel.field(Controller::A).round_vars.discards, 2);
    }

    #[test]
    fn discard_hand_takes_the_highest_cost_cards_or_all_and_counts_each_discard() {
        let costly = 900_004;
        let catalog = CardCatalog::for_tests()
            .card(costly, GcgCardType::Event, &[(CostKind::Unaligned, 3)], &[])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let hand: Vec<CardGuid> = [
            TestCatalog::EVENT.0,
            costly,
            costly,
            TestCatalog::UNWRITTEN.0,
        ]
        .into_iter()
        .map(|id| duel.add_card(CardId(id), Controller::A, Zone::Hand))
        .collect();
        duel.fields[0].hand = hand.clone();

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "DiscardHand", "highest": 1}"#),
        );
        let left = duel.field(Controller::A).hand.clone();
        run(&mut duel, &catalog, a, effect(r#"{"type": "DiscardHand"}"#));

        let ids: Vec<u32> = left.iter().map(|guid| duel.cards[guid].id.0).collect();
        assert_eq!(left.len(), 3);
        assert_eq!(ids.iter().filter(|id| **id == costly).count(), 1);
        assert!(duel.field(Controller::A).hand.is_empty());
        assert_eq!(duel.field(Controller::A).round_vars.discards, 4);
        assert!(
            hand.iter()
                .all(|guid| duel.cards[guid].zone == Zone::Removed)
        );
    }

    #[test]
    fn discard_deck_top_runs_then_on_the_discarded_card_and_its_current_cost() {
        let costly = 900_004;
        let catalog = CardCatalog::for_tests()
            .card(costly, GcgCardType::Event, &[(CostKind::Unaligned, 3)], &[])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        let top = duel.add_card(CardId(costly), Controller::A, Zone::Deck);
        duel.fields[0].deck.push(top);
        let length = duel.field(Controller::A).deck.len();
        let discard = effect(
            r#"{"type": "DiscardDeckTop", "then": [{"type": "CopyEventCard"},
            {"type": "Damage", "element": "Piercing", "amount": {"event": "Amount"},
            "target": "OpponentActive"}]}"#,
        );

        run(&mut duel, &catalog, a, discard);

        let copy = *duel.field(Controller::A).hand.last().unwrap();
        assert_eq!(duel.field(Controller::A).deck.len(), length - 1);
        assert_eq!(duel.cards[&top].zone, Zone::Removed);
        assert_eq!(duel.cards[&copy].id, CardId(costly));
        assert_eq!(duel.character(b).unwrap().hp, 7);
        assert_eq!(duel.field(Controller::A).round_vars.discards, 1);
    }

    #[test]
    fn discard_deck_top_of_the_opponent_takes_their_top_card_and_counts_their_discard() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let (ours, theirs) = (
            duel.field(Controller::A).deck.clone(),
            duel.field(Controller::B).deck.clone(),
        );

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "DiscardDeckTop", "side": "Opponent"}"#),
        );

        assert_eq!(duel.field(Controller::A).deck, ours);
        assert_eq!(duel.field(Controller::B).deck, theirs[..theirs.len() - 1]);
        assert_eq!(duel.cards[theirs.last().unwrap()].zone, Zone::Removed);
        assert_eq!(duel.field(Controller::B).round_vars.discards, 1);
    }

    #[test]
    fn charge_with_a_tag_charges_only_the_targets_whose_rows_carry_it() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let charge = r#"{"type": "Charge", "amount": 1, "target": "AllCharacters",
            "tag": "GCG_TAG_ELEMENT_HYDRO"}"#;

        run(&mut duel, &catalog, own[0], effect(charge));

        let energy: Vec<u32> = own
            .iter()
            .map(|guid| duel.character(*guid).unwrap().energy)
            .collect();
        assert_eq!(energy, [0, 1, 0]);
    }

    #[test]
    fn convert_dice_turns_that_many_dice_or_all_of_them_to_the_face() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        duel.fields[0].dice = Dice::new(vec![DieFace::Of(Element::Pyro); 4]);
        let omni = |dice: &Duel| {
            let faces = dice.field(Controller::A).dice.faces();
            faces.iter().filter(|face| **face == DieFace::Omni).count()
        };

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "ConvertDice", "face": "Omni", "count": 1}"#),
        );
        let one = omni(&duel);
        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "ConvertDice", "face": "Omni"}"#),
        );

        assert_eq!(one, 1);
        assert_eq!(omni(&duel), 4);
    }

    #[test]
    fn convert_dice_keeping_omni_turns_only_the_other_dice() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let mut faces = vec![DieFace::Omni; 2];
        faces.push(DieFace::Of(Element::Pyro));
        duel.fields[0].dice = Dice::new(faces);

        run(
            &mut duel,
            &catalog,
            a,
            effect(
                r#"{"type": "ConvertDice", "face": {"Of": "Cryo"}, "count": 2, "keep_omni": true}"#,
            ),
        );

        let mut faces = duel.field(Controller::A).dice.faces().to_vec();
        faces.sort_by_key(|face| *face == DieFace::Omni);
        assert_eq!(
            faces,
            [DieFace::Of(Element::Cryo), DieFace::Omni, DieFace::Omni]
        );
    }

    #[test]
    fn a_would_be_defeated_trigger_keeps_its_holder_alive_for_its_effects() {
        let catalog = status(
            r#""triggers": [{"point": "WouldBeDefeated", "then": [
            {"type": "Heal", "amount": 4, "target": "Character"},
            {"type": "DestroyCard", "target": "This"}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        let guard = create(
            &mut duel,
            &catalog,
            Controller::B,
            STATUS,
            Place::Status { on: Target::Active },
        );
        set_hp(&mut duel, b, 2);
        let five =
            r#"{"type": "Damage", "element": "Piercing", "amount": 5, "target": "OpponentActive"}"#;

        run(&mut duel, &catalog, a, effect(five));
        let saved = duel.character(b).unwrap().clone();
        run(&mut duel, &catalog, a, effect(five));

        assert_eq!(saved.life, Life::Alive);
        assert_eq!(saved.hp, 4);
        assert!(!duel.in_play(guard));
        assert_eq!(duel.character(b).unwrap().life, Life::Defeated);
    }

    #[test]
    fn an_either_side_would_be_defeated_trigger_elsewhere_saves_only_its_owners_characters() {
        let catalog = status(
            r#""triggers": [{"point": "WouldBeDefeated", "either_side": true, "then": [
            {"type": "Heal", "amount": 2, "target": "EventCharacter"}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        let on_standby = Place::Status {
            on: Target::Standby,
        };
        create(&mut duel, &catalog, Controller::B, STATUS, on_standby);
        set_hp(&mut duel, a, 1);
        set_hp(&mut duel, b, 2);
        let five =
            r#"{"type": "Damage", "element": "Piercing", "amount": 5, "target": "OpponentActive"}"#;

        run(&mut duel, &catalog, a, effect(five));
        run(&mut duel, &catalog, b, effect(five));

        let saved = duel.character(b).unwrap();
        assert_eq!((saved.life, saved.hp), (Life::Alive, 2));
        assert_eq!(duel.character(a).unwrap().life, Life::Defeated);
    }

    #[test]
    fn invalidate_marks_one_card_of_that_sides_hand_not_yet_marked() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let theirs = duel.field(Controller::B).hand.clone();
        let invalidate = r#"{"type": "Invalidate", "side": "Opponent"}"#;

        run(&mut duel, &catalog, a, effect(invalidate));
        run(&mut duel, &catalog, a, effect(invalidate));

        let marked = |hand: &[CardGuid]| {
            hand.iter()
                .filter(|card| duel.cards[card].invalidated)
                .count()
        };
        assert_eq!(marked(&theirs), 2);
        assert_eq!(marked(&duel.field(Controller::A).hand), 0);
    }

    fn marks(duel: &Duel, card: CardGuid) -> Vec<(CardMark, u32)> {
        duel.cards[&card]
            .marks
            .iter()
            .map(|(mark, count)| (*mark, *count))
            .collect()
    }

    fn marked(duel: &Duel, cards: &[CardGuid]) -> Vec<CardGuid> {
        cards
            .iter()
            .copied()
            .filter(|card| !duel.cards[card].marks.is_empty())
            .collect()
    }

    #[test]
    fn mark_cards_gives_random_hand_cards_of_that_side_each_mark_and_raises_marked_per_mark() {
        let catalog = status(
            r#""triggers": [{"point": "Marked", "either_side": true,
                "when": {"type": "MarkIn", "marks": ["Untunable"]},
                "then": [{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let counter = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let theirs = duel.field(Controller::B).hand.clone();

        run(
            &mut duel,
            &catalog,
            a,
            effect(
                r#"{"type": "MarkCards", "marks": ["CostIncrease", "Untunable"],
                "pick": "Random", "side": "Opponent", "count": 2}"#,
            ),
        );

        let picked = marked(&duel, &theirs);
        assert_eq!(picked.len(), 2);
        for card in picked {
            let both = [(CardMark::CostIncrease, 1), (CardMark::Untunable, 1)];
            assert_eq!(marks(&duel, card), both);
        }
        assert!(marked(&duel, &duel.field(Controller::A).hand).is_empty());
        assert_eq!(token(&duel, counter, STAT), Some(2));
    }

    #[test]
    fn mark_cards_picks_the_highest_current_cost_or_cards_costing_at_least_that_many() {
        const DEAR: u32 = 330_900;
        let catalog = CardCatalog::for_tests()
            .card(
                DEAR,
                GcgCardType::Event,
                &[(CostKind::Matching, 3)],
                &[TestCatalog::EVENT_SKILL],
            )
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let dear = duel.add_card(CardId(DEAR), Controller::A, Zone::Hand);
        duel.fields[0].hand.insert(0, dear);
        let hand = duel.field(Controller::A).hand.clone();

        let highest = r#"{"type": "MarkCards", "marks": ["CostReduction"], "pick": "Highest"}"#;
        run(&mut duel, &catalog, a, effect(highest));
        let after_highest = marked(&duel, &hand);
        let at_least = r#"{"type": "MarkCards", "marks": ["Empowerment"],
            "pick": {"AtLeast": 2}, "count": 2}"#;
        run(&mut duel, &catalog, a, effect(at_least));

        assert_eq!(after_highest, [dear]);
        let reduced = [(CardMark::CostReduction, 1), (CardMark::Empowerment, 1)];
        assert_eq!(marks(&duel, dear), reduced);
        assert_eq!(marked(&duel, &hand), [dear]);
    }

    #[test]
    fn play_highest_plays_the_costliest_hand_card_for_free_without_ending_the_turn() {
        const DEAR: u32 = 330_900;
        let catalog = CardCatalog::for_tests()
            .card(
                DEAR,
                GcgCardType::Event,
                &[(CostKind::Matching, 3)],
                &[TestCatalog::EVENT_SKILL],
            )
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 2);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        let dear = duel.add_card(CardId(DEAR), Controller::A, Zone::Hand);
        duel.fields[0].hand.insert(0, dear);
        let hand = duel.field(Controller::A).hand.len();
        let hp = duel.character(b).unwrap().hp;

        run(&mut duel, &catalog, a, effect(r#"{"type": "PlayHighest"}"#));

        let field = duel.field(Controller::A);
        assert_eq!(
            (field.hand.len(), duel.cards[&dear].zone),
            (hand - 1, Zone::Removed)
        );
        assert_eq!(field.played.get(&CardId(DEAR)), Some(&1));
        assert_eq!(field.dice.len(), 2);
        assert_eq!(duel.character(b).unwrap().hp, hp - 1);
        assert_eq!(duel.current, Controller::A);
    }

    const PLAY_HIGHEST: &str = r#"{"type": "PlayHighest"}"#;

    #[test]
    fn play_highest_with_a_filter_plays_only_a_hand_card_it_takes() {
        const DEAR: u32 = 330_900;
        let catalog = CardCatalog::for_tests()
            .card(
                DEAR,
                GcgCardType::Event,
                &[(CostKind::Matching, 3)],
                &[TestCatalog::EVENT_SKILL],
            )
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let dear = add_to_hand(&mut duel, Controller::A, DEAR);
        let cheap = add_to_hand(&mut duel, Controller::A, TestCatalog::EVENT.0);
        let only_cheap = format!(
            r#"{{"type": "PlayHighest", "filter": {{"card": {}}}}}"#,
            TestCatalog::EVENT.0
        );

        run(&mut duel, &catalog, a, effect(&only_cheap));

        assert_eq!(duel.cards[&dear].zone, Zone::Hand);
        assert_eq!(duel.cards[&cheap].zone, Zone::Removed);
    }

    #[test]
    fn hand_to_deck_top_puts_a_hand_card_the_filter_takes_on_the_deck_top() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let reduced = duel.field(Controller::A).hand[1];
        let marks = &mut duel.cards.get_mut(&reduced).unwrap().marks;
        marks.insert(CardMark::CostReduction, 1);
        let hand = duel.field(Controller::A).hand.len();
        let top = r#"{"type": "HandToDeckTop", "filter": {"mark": "CostReduction"}}"#;

        run(&mut duel, &catalog, a, effect(top));
        run(&mut duel, &catalog, a, effect(top));

        let field = duel.field(Controller::A);
        assert_eq!(field.hand.len(), hand - 1);
        assert_eq!(field.deck.last(), Some(&reduced));
        assert_eq!(duel.cards[&reduced].zone, Zone::Deck);
    }
    const ALIVE: (GcgChooseCondType, u32) = (GcgChooseCondType::IsAliveCharacter, 1);

    /// A character choice of `camp` taking `tags` and `conds`, numbered as card `id`.
    fn choice(
        id: u32,
        camp: GcgChooseCamp,
        tags: &[&str],
        conds: &[(GcgChooseCondType, u32)],
    ) -> GcgChooseRow {
        let conds = conds.iter().map(|&(kind, value)| GcgChooseCond {
            kind: Some(kind),
            value,
        });

        GcgChooseRow {
            id,
            target_camp: camp,
            card_type: GcgCardType::Character,
            tag_list: tags.iter().map(|tag| (*tag).to_owned()).collect(),
            cond_list: conds.collect(),
            ..GcgChooseRow::default()
        }
    }

    /// Card `id` costing 3 whose one skill runs `body`, its target chosen by `row`.
    fn chosen_by(
        catalog: TestCatalog,
        id: u32,
        card_type: GcgCardType,
        body: &str,
        row: GcgChooseRow,
    ) -> TestCatalog {
        with_card(catalog, id, card_type, body)
            .card(id, card_type, &[(CostKind::Unaligned, 3)], &[id * 10])
            .choose(id, &[row.id])
            .choose_row(row)
    }

    #[test]
    fn play_highest_equips_a_talent_only_to_its_own_character() {
        const TALENT: u32 = 330_910;
        let own = (GcgChooseCondType::Card, 1201);
        let row = choice(TALENT, GcgChooseCamp::Friendly, &[], &[ALIVE, own]);
        let catalog = chosen_by(
            CardCatalog::for_tests(),
            TALENT,
            GcgCardType::Modify,
            "",
            row,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let hydro = duel.field(Controller::A).characters[1];
        let talent = add_to_hand(&mut duel, Controller::A, TALENT);

        run(&mut duel, &catalog, a, effect(PLAY_HIGHEST));

        assert_eq!(duel.cards[&talent].attached_to, Some(hydro));
    }

    #[test]
    fn play_highest_skips_a_weapon_no_character_wields_for_the_next_costliest_card() {
        const BOW: u32 = 330_911;
        const SECOND: u32 = 330_912;
        let row = choice(
            BOW,
            GcgChooseCamp::Friendly,
            &["GCG_TAG_WEAPON_BOW"],
            &[ALIVE],
        );
        let catalog = chosen_by(CardCatalog::for_tests(), BOW, GcgCardType::Modify, "", row)
            .tags(BOW, &["GCG_TAG_WEAPON", "GCG_TAG_WEAPON_BOW"])
            .card(
                SECOND,
                GcgCardType::Event,
                &[(CostKind::Unaligned, 2)],
                &[TestCatalog::EVENT_SKILL],
            )
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        let bow = add_to_hand(&mut duel, Controller::A, BOW);
        let second = add_to_hand(&mut duel, Controller::A, SECOND);
        let hp = duel.character(b).unwrap().hp;

        run(&mut duel, &catalog, a, effect(PLAY_HIGHEST));

        let zones = (duel.cards[&bow].zone, duel.cards[&second].zone);
        assert_eq!(zones, (Zone::Hand, Zone::Removed));
        assert_eq!(duel.character(b).unwrap().hp, hp - 1);
    }

    #[test]
    fn play_highest_feeds_a_food_to_the_character_its_choice_sorts_first() {
        const FOOD: u32 = 330_913;
        let mut row = choice(FOOD, GcgChooseCamp::Friendly, &[], &[ALIVE]);
        row.sort_list = vec![GcgChooseSort {
            kind: Some(GcgChooseSortType::Hp),
            larger: false,
            tag: String::new(),
        }];
        let heal = r#""on_use": [{"type": "Heal", "amount": 2, "target": "Selected"}]"#;
        let catalog = chosen_by(
            CardCatalog::for_tests(),
            FOOD,
            GcgCardType::Event,
            heal,
            row,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let hydro = duel.field(Controller::A).characters[1];
        set_hp(&mut duel, hydro, 5);
        add_to_hand(&mut duel, Controller::A, FOOD);

        run(&mut duel, &catalog, a, effect(PLAY_HIGHEST));

        assert_eq!(duel.character(hydro).unwrap().hp, 7);
    }

    #[test]
    fn play_highest_aims_a_foe_card_at_the_opposing_character_it_takes() {
        const AIMED: u32 = 330_914;
        let standby = (GcgChooseCondType::Onstage, 0);
        let row = choice(AIMED, GcgChooseCamp::Enemy, &[], &[ALIVE, standby]);
        let hit = r#""on_use": [{"type": "Damage", "element": "Piercing", "amount": 1,
            "target": "Selected"}]"#;
        let catalog = chosen_by(
            CardCatalog::for_tests(),
            AIMED,
            GcgCardType::Event,
            hit,
            row,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let foe = duel.field(Controller::B).characters[1];
        let hp = duel.character(foe).unwrap().hp;
        add_to_hand(&mut duel, Controller::A, AIMED);

        run(&mut duel, &catalog, a, effect(PLAY_HIGHEST));

        assert_eq!(duel.character(foe).unwrap().hp, hp - 1);
    }

    #[test]
    fn play_highest_counts_the_card_as_played_only_once_its_effects_resolved() {
        const DEAR: u32 = 330_915;
        let first_play = r#""triggers": [{"point": "AfterPlayCard",
            "when": {"type": "Not", "of": {"type": "CurCardPlayedBefore"}},
            "then": [{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]}]"#;
        let catalog = with_card(
            CardCatalog::for_tests(),
            STATUS,
            GcgCardType::OnStage,
            first_play,
        )
        .card(
            DEAR,
            GcgCardType::Event,
            &[(CostKind::Unaligned, 3)],
            &[TestCatalog::EVENT_SKILL],
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let listener = create(&mut duel, &catalog, Controller::A, STATUS, COMBAT);
        add_to_hand(&mut duel, Controller::A, DEAR);

        run(&mut duel, &catalog, a, effect(PLAY_HIGHEST));

        assert_eq!(duel.cards[&listener].tokens.get(&STAT), Some(&1));
        assert_eq!(
            duel.field(Controller::A).played.get(&CardId(DEAR)),
            Some(&1)
        );
    }

    #[test]
    fn play_highest_spends_the_matchs_legend_and_skips_a_legend_card_once_it_is_spent() {
        const ARCANE: u32 = 330_916;
        let catalog = CardCatalog::for_tests()
            .card(
                ARCANE,
                GcgCardType::Event,
                &[(CostKind::Unaligned, 3), (CostKind::Legend, 1)],
                &[TestCatalog::EVENT_SKILL],
            )
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let first = add_to_hand(&mut duel, Controller::A, ARCANE);

        run(&mut duel, &catalog, a, effect(PLAY_HIGHEST));
        let spent = duel.field(Controller::A).used_legend;
        let second = add_to_hand(&mut duel, Controller::A, ARCANE);
        run(&mut duel, &catalog, a, effect(PLAY_HIGHEST));

        assert!(spent);
        let zones = (duel.cards[&first].zone, duel.cards[&second].zone);
        assert_eq!(zones, (Zone::Removed, Zone::Hand));
    }

    #[test]
    fn mark_cards_on_the_deck_marks_its_top_card_or_random_ones() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let deck = duel.field(Controller::A).deck.clone();

        let top = r#"{"type": "MarkCards", "marks": ["CostIncrease"], "pick": "DeckTop"}"#;
        run(&mut duel, &catalog, a, effect(top));
        let after_top = marked(&duel, &deck);
        let random = r#"{"type": "MarkCards", "marks": ["Empowerment"], "pick": "DeckRandom",
            "count": 2}"#;
        run(&mut duel, &catalog, a, effect(random));

        assert_eq!(after_top, [deck[deck.len() - 1]]);
        let empowered = deck
            .iter()
            .filter(|card| duel.cards[card].marks.contains_key(&CardMark::Empowerment))
            .count();
        assert_eq!(empowered, 2);
    }

    #[test]
    fn a_draw_filtered_by_mark_takes_only_deck_cards_holding_it() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let deck = duel.field(Controller::A).deck.clone();
        let wanted = [deck[0], deck[2]];
        for card in wanted {
            duel.cards
                .get_mut(&card)
                .unwrap()
                .marks
                .insert(CardMark::Empowerment, 1);
        }
        let hand = duel.field(Controller::A).hand.len();

        let draw = r#"{"type": "Draw", "count": 3, "filter": {"mark": "Empowerment"}}"#;
        run(&mut duel, &catalog, a, effect(draw));

        assert_eq!(duel.field(Controller::A).hand[hand..], [deck[2], deck[0]]);
    }

    #[test]
    fn the_current_cost_counts_marks_and_no_play_cost_revise() {
        let catalog = status(r#""modifiers": [{"type": "PlayCardCostRevise", "delta": -1}]"#);
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        create(&mut duel, &catalog, Controller::A, STATUS, COMBAT);
        let hand = duel.field(Controller::A).hand.clone();
        let raised = hand[1];
        duel.cards
            .get_mut(&raised)
            .unwrap()
            .marks
            .insert(CardMark::CostIncrease, 2);

        let costs: Vec<usize> = hand
            .iter()
            .map(|card| duel.current_dice(&catalog, *card))
            .collect();
        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "DiscardHand", "highest": 1}"#),
        );

        assert_eq!(costs[..2], [1, 3]);
        assert!(!duel.field(Controller::A).hand.contains(&raised));
    }

    #[test]
    fn a_card_that_prepares_a_skill_entering_play_raises_prepare_about_its_holder() {
        const PLAIN: u32 = STATUS + 10;
        const PREPARING: u32 = STATUS + 20;
        let counting = r#""triggers": [{"point": "Prepare",
            "when": {"type": "EventCharacterIs", "card": 1101},
            "then": [{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]}]"#;
        let catalog = with_card(
            CardCatalog::for_tests(),
            STATUS,
            GcgCardType::OnStage,
            counting,
        );
        let catalog = with_card(catalog, PLAIN, GcgCardType::State, "");
        let catalog = with_card(catalog, PREPARING, GcgCardType::State, "").build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let counter = create(&mut duel, &catalog, Controller::A, STATUS, COMBAT);
        let create_on_a = |card: u32, prepares: &str| {
            effect(&format!(
                r#"{{"type": "CreateCard", "card": {card},
                "place": {{"type": "Status", "on": "Character"}}{prepares}}}"#
            ))
        };

        run(&mut duel, &catalog, a, create_on_a(PLAIN, ""));
        let unprepared = token(&duel, counter, STAT);
        let prepare = r#", "prepare": 11012"#;
        run(&mut duel, &catalog, a, create_on_a(PREPARING, prepare));
        run(&mut duel, &catalog, a, create_on_a(PREPARING, prepare));

        assert_eq!(unprepared, None);
        assert_eq!(token(&duel, counter, STAT), Some(1));
    }

    #[test]
    fn drawn_and_created_hand_cards_each_raise_add_hand_card_on_their_side() {
        let catalog = status(
            r#""triggers": [{"point": "AddHandCard", "then": [{"type": "ChangeCardVar",
                "token": 100, "op": "Add", "value": 1}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let counter = create(&mut duel, &catalog, Controller::A, STATUS, COMBAT);

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "Draw", "count": 2}"#),
        );
        let created = format!(
            r#"{{"type": "CreateCard", "card": {}, "place": {{"type": "Hand"}}}}"#,
            TestCatalog::EVENT.0
        );
        run(&mut duel, &catalog, a, effect(&created));
        let theirs = r#"{"type": "Draw", "count": 1, "side": "Opponent"}"#;
        run(&mut duel, &catalog, a, effect(theirs));

        assert_eq!(token(&duel, counter, STAT), Some(3));
    }

    #[test]
    fn copy_deck_top_with_a_count_copies_that_many_cards_from_the_top() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let theirs = duel.field(Controller::B).deck.clone();
        let tops: Vec<CardId> = theirs
            .iter()
            .rev()
            .take(3)
            .map(|guid| duel.cards[guid].id)
            .collect();
        let before = duel.field(Controller::A).hand.len();

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "CopyDeckTop", "side": "Opponent", "count": 3}"#),
        );

        let hand = &duel.field(Controller::A).hand;
        let copies: Vec<CardId> = hand[before..]
            .iter()
            .map(|guid| duel.cards[guid].id)
            .collect();
        assert_eq!(copies, tops);
        assert_eq!(duel.field(Controller::B).deck, theirs);
    }

    #[test]
    fn destroy_card_random_takes_only_one_of_its_targets() {
        let (first, second) = (900_050, 900_051);
        let catalog = CardCatalog::for_tests()
            .card(first, GcgCardType::Summon, &[], &[])
            .card(second, GcgCardType::Summon, &[], &[])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        create(&mut duel, &catalog, Controller::A, first, OWN_SUMMON);
        create(&mut duel, &catalog, Controller::A, second, OWN_SUMMON);

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "DestroyCard", "target": "Summons", "random": true}"#),
        );

        assert_eq!(duel.field(Controller::A).summons.len(), 1);
    }

    #[test]
    fn field_highest_hp_names_the_living_character_with_the_most_hp_of_either_side() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let foes = duel.field(Controller::B).characters.clone();
        let ctx = ScriptCtx::new(own[0], SkillId(0));
        for character in own.iter().chain(&foes) {
            set_hp(&mut duel, *character, 1);
        }
        set_hp(&mut duel, foes[1], 3);

        assert_eq!(
            duel.targets(&catalog, &ctx, Target::FieldHighestHp),
            [foes[1]]
        );

        set_hp(&mut duel, own[2], 4);
        assert_eq!(
            duel.targets(&catalog, &ctx, Target::FieldHighestHp),
            [own[2]]
        );

        set_hp(&mut duel, foes[2], 4);
        assert_eq!(
            duel.targets(&catalog, &ctx, Target::FieldHighestHp),
            [foes[2]]
        );
    }

    #[test]
    fn pick_random_runs_one_of_its_options_each_time_with_repeats() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let status = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let pick = effect(
            r#"{"type": "PickRandom", "times": 20, "options": [
            {"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1},
            {"type": "ChangeCardVar", "token": 101, "op": "Add", "value": 1}]}"#,
        );

        run(&mut duel, &catalog, status, pick);

        let first = token(&duel, status, STAT).unwrap_or(0);
        let second = token(&duel, status, TokenKey(101)).unwrap_or(0);
        assert_eq!(first + second, 20);
        assert!(first > 0 && second > 0);
    }

    #[test]
    fn restore_legend_lets_both_sides_play_an_arcane_legend_again() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        duel.fields[0].used_legend = true;
        duel.fields[1].used_legend = true;

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "RestoreLegend"}"#),
        );

        assert!(!duel.field(Controller::A).used_legend);
        assert!(!duel.field(Controller::B).used_legend);
    }

    #[test]
    fn adventure_offers_the_spots_then_raises_the_held_spots_experience() {
        let (spot, other_spot, listener) = (900_040, 900_041, 900_042);
        let spot_body = r#""usage": {"count": 1, "token": 16}, "triggers": [{"point": "Adventure",
            "when": {"type": "CardVar", "token": 16, "cmp": "Eq", "value": 2},
            "then": [{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]}]"#;
        let counts = r#""triggers": [{"point": "Adventure", "then": [{"type": "ChangeCardVar",
            "token": 100, "op": "Add", "value": 1}]}]"#;
        let catalog = with_card(
            CardCatalog::for_tests(),
            spot,
            GcgCardType::Assist,
            spot_body,
        );
        let catalog = with_card(catalog, other_spot, GcgCardType::Assist, "");
        let catalog = with_card(catalog, listener, GcgCardType::OnStage, counts).build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let counter = create(&mut duel, &catalog, Controller::A, listener, COMBAT);
        let adventure = || effect(r#"{"type": "Adventure", "spots": [900040, 900041]}"#);

        run(&mut duel, &catalog, a, adventure());

        assert_eq!(duel.discovers.len(), 1);
        assert_eq!(duel.discovers[0].offered.len(), 2);
        assert_eq!(token(&duel, counter, STAT), Some(1));

        duel.discovers.clear();
        let support = Place::Support { side: Side::Own };
        let held = create(&mut duel, &catalog, Controller::A, spot, support);
        assert_eq!(token(&duel, held, TokenKey::COUNTER), Some(1));
        run(&mut duel, &catalog, a, adventure());

        assert!(duel.discovers.is_empty());
        assert_eq!(token(&duel, held, TokenKey::COUNTER), Some(2));
        assert_eq!(token(&duel, held, STAT), Some(1));
        assert_eq!(token(&duel, counter, STAT), Some(2));
    }

    #[test]
    fn copy_deck_top_adds_a_copy_of_the_top_of_that_sides_deck_to_the_owners_hand() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let theirs = duel.field(Controller::B).deck.clone();
        let top = duel.cards[theirs.last().unwrap()].id;

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "CopyDeckTop", "side": "Opponent"}"#),
        );

        let copy = *duel.field(Controller::A).hand.last().unwrap();
        assert_eq!(duel.cards[&copy].id, top);
        assert_eq!(duel.field(Controller::B).deck, theirs);
    }

    #[test]
    fn create_card_shield_starts_its_points_over_the_scripts_own() {
        let catalog = status(r#""modifiers": [{"type": "AddShield", "points": 1}]"#);
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let shielded = r#"{"type": "CreateCard", "card": 900001,
            "place": {"type": "CombatStatus", "side": "Own"}, "shield": 3}"#;

        run(&mut duel, &catalog, a, effect(shielded));
        let card = duel.field(Controller::A).combat_statuses[0];

        assert_eq!(token(&duel, card, TokenKey::SHIELD), Some(3));
    }

    #[test]
    fn create_card_shield_fills_the_token_its_shield_counts_in() {
        let catalog = status(r#""modifiers": [{"type": "AddShield", "token": 8, "points": 1}]"#);
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let shielded = r#"{"type": "CreateCard", "card": 900001,
            "place": {"type": "CombatStatus", "side": "Own"}, "shield": 3}"#;

        run(&mut duel, &catalog, a, effect(shielded));
        let card = duel.field(Controller::A).combat_statuses[0];

        assert_eq!(token(&duel, card, TokenKey::LIFE), Some(3));
        assert_eq!(token(&duel, card, TokenKey::SHIELD), None);
    }

    #[test]
    fn standby_missing_energy_takes_the_characters_after_the_active_one_in_switch_order() {
        let catalog = CardCatalog::for_tests().build();
        let duel = in_main(&catalog, [1, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let ctx = ScriptCtx::new(own[1], SkillId(0));

        assert_eq!(
            duel.targets(&catalog, &ctx, Target::MissingEnergy),
            [own[1], own[2], own[0]]
        );
        assert_eq!(
            duel.targets(&catalog, &ctx, Target::StandbyMissingEnergy),
            [own[2], own[0]]
        );
    }

    #[test]
    fn change_card_var_with_a_card_changes_only_the_targets_of_that_id() {
        let catalog = with_card(
            with_card(CardCatalog::for_tests(), STATUS, GcgCardType::Summon, ""),
            SUMMON,
            GcgCardType::Summon,
            "",
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let summon = Place::Summon { side: Side::Own };
        let first = create(&mut duel, &catalog, Controller::A, STATUS, summon);
        let second = create(&mut duel, &catalog, Controller::A, SUMMON, summon);

        let add = Effect::ChangeCardVar {
            token: STAT,
            op: VarOp::Add,
            value: Value::Const(1),
            target: Target::Summons,
            card: Some(CardId(SUMMON)),
            tag: None,
            max: None,
        };
        run(&mut duel, &catalog, first, add);

        assert_eq!(token(&duel, first, STAT), None);
        assert_eq!(token(&duel, second, STAT), Some(1));
    }

    #[test]
    fn own_character_names_the_owners_character_of_that_id() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let hydro = duel.field(Controller::A).characters[1];

        let on_hydro = Place::Status {
            on: Target::OwnCharacter(CardId(1201)),
        };
        let status = create(&mut duel, &catalog, Controller::A, STATUS, on_hydro);

        assert_eq!(duel.character(hydro).unwrap().attachments, [status]);
    }

    #[test]
    fn gen_dice_of_next_element_follows_the_next_living_character() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let hydro = duel.field(Controller::A).characters[1];
        duel.fields[0].dice = Dice::new(Vec::new());
        let next = Effect::GenDice {
            face: DiceGen::NextElement,
            count: Value::Const(1),
        };

        run(&mut duel, &catalog, a, next.clone());
        let first = duel.field(Controller::A).dice.faces().to_vec();
        set_hp(&mut duel, hydro, 0);
        duel.fields[0].dice = Dice::new(Vec::new());
        run(&mut duel, &catalog, a, next);

        assert_eq!(first, [DieFace::Of(Element::Hydro)]);
        assert_eq!(
            duel.field(Controller::A).dice.faces(),
            [DieFace::Of(Element::Pyro)]
        );
    }

    #[test]
    fn damage_target_names_the_character_the_events_damage_goes_to() {
        let catalog = CardCatalog::for_tests().build();
        let duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let foe = duel.field(Controller::B).characters[1];
        let hit = ScriptCtx {
            event: Some(Event {
                target: Some(foe),
                ..Event::at(TriggerPoint::DealDamage, Controller::A)
            }),
            ..ScriptCtx::new(a, SkillId(0))
        };

        assert_eq!(duel.targets(&catalog, &hit, Target::DamageTarget), [foe]);
        let none = ScriptCtx::new(a, SkillId(0));
        assert_eq!(duel.targets(&catalog, &none, Target::DamageTarget), []);
    }

    #[test]
    fn opponent_next_names_the_opponents_next_living_character() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let foes = duel.field(Controller::B).characters.clone();
        set_hp(&mut duel, foes[1], 0);

        let ctx = ScriptCtx::new(a, SkillId(0));

        assert_eq!(
            duel.targets(&catalog, &ctx, Target::OpponentNext),
            [foes[2]]
        );
    }

    #[test]
    fn opponent_previous_names_the_opponents_living_character_before_the_active_one() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let foes = duel.field(Controller::B).characters.clone();
        let ctx = ScriptCtx::new(a, SkillId(0));

        let wrapped = duel.targets(&catalog, &ctx, Target::OpponentPrevious);
        set_hp(&mut duel, foes[2], 0);

        assert_eq!(wrapped, [foes[2]]);
        assert_eq!(
            duel.targets(&catalog, &ctx, Target::OpponentPrevious),
            [foes[1]]
        );
    }

    #[test]
    fn active_or_chosen_names_the_living_active_character() {
        let catalog = CardCatalog::for_tests().build();
        let duel = in_main(&catalog, [1, 0]);
        let a = duel.active(Controller::A).unwrap();

        let ctx = ScriptCtx::new(a, SkillId(0));

        assert_eq!(duel.targets(&catalog, &ctx, Target::ActiveOrChosen), [a]);
    }

    #[test]
    fn a_status_on_a_defeated_active_or_chosen_goes_on_the_character_picked_next() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let foes = duel.field(Controller::B).characters.clone();
        set_hp(&mut duel, foes[0], 1);
        let attack = Operation::Attack {
            skill: SkillId(11011),
            dice: vec![0, 1, 2],
        };
        duel.apply(&catalog, Controller::A, attack, T0).unwrap();
        let held = |duel: &Duel| -> Vec<usize> {
            foes.iter()
                .map(|foe| duel.character(*foe).unwrap().attachments.len())
                .collect()
        };

        let place = Place::Status {
            on: Target::ActiveOrChosen,
        };
        create(&mut duel, &catalog, Controller::B, STATUS, place);
        let waiting = held(&duel);
        let pick = Operation::SelectOnStage {
            character: foes[2],
            dice: Vec::new(),
        };
        duel.apply(&catalog, Controller::B, pick, T0).unwrap();

        assert_eq!(waiting, [0, 0, 0]);
        assert_eq!(held(&duel), [0, 0, 1]);
        let status = duel.character(foes[2]).unwrap().attachments[0];
        assert_eq!(duel.cards[&status].id, CardId(STATUS));
    }

    #[test]
    fn a_status_recreated_on_a_removed_active_or_chosen_goes_on_the_character_picked_next() {
        let body = format!(
            r#""triggers": [{{"point": "LeavePlay", "then": [{{"type": "CreateCard",
                "card": {STATUS}, "place": {{"type": "Status", "on": "ActiveOrChosen"}}}}]}}]"#
        );
        let catalog = with_card(CardCatalog::for_tests(), STATUS, GcgCardType::State, &body)
            .remove_after_die(&[1101])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let foes = duel.field(Controller::B).characters.clone();
        create(&mut duel, &catalog, Controller::B, STATUS, ON_CHARACTER);
        set_hp(&mut duel, foes[0], 1);
        let attack = Operation::Attack {
            skill: SkillId(11011),
            dice: vec![0, 1, 2],
        };
        let pick = Operation::SelectOnStage {
            character: foes[2],
            dice: Vec::new(),
        };

        duel.apply(&catalog, Controller::A, attack, T0).unwrap();
        let removed = duel.cards[&foes[0]].zone;
        duel.apply(&catalog, Controller::B, pick, T0).unwrap();

        assert_eq!(removed, Zone::Removed);
        assert!(duel.character(foes[1]).unwrap().attachments.is_empty());
        let held = &duel.character(foes[2]).unwrap().attachments;
        assert_eq!(held.len(), 1);
        assert_eq!(duel.cards[&held[0]].id, CardId(STATUS));
    }

    #[test]
    fn transfer_to_opponent_moves_this_support_to_the_opponents_zone() {
        let catalog = with_card(CardCatalog::for_tests(), STATUS, GcgCardType::Assist, "").build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = Place::Support { side: Side::Own };
        let support = create(&mut duel, &catalog, Controller::A, STATUS, own);

        run(&mut duel, &catalog, support, Effect::TransferToOpponent);

        assert_eq!(duel.field(Controller::A).supports, []);
        assert_eq!(duel.field(Controller::B).supports, [support]);
        assert_eq!(duel.owner(support), Controller::B);
    }

    #[test]
    fn transfer_to_opponent_adds_the_support_after_the_opponents_supports() {
        let catalog = with_card(CardCatalog::for_tests(), STATUS, GcgCardType::Assist, "").build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = Place::Support { side: Side::Own };
        let support = create(&mut duel, &catalog, Controller::A, STATUS, own);
        let theirs = duel.add_card(TestCatalog::SUPPORT, Controller::B, Zone::Assist);
        duel.fields[1].supports.push(theirs);
        duel.log.clear();

        run(&mut duel, &catalog, support, Effect::TransferToOpponent);

        let msgs: Vec<&Msg> = duel.log.iter().flat_map(|pack| &pack.msgs).collect();
        let added = Msg::AddCards {
            controller: Controller::B,
            zone: Zone::Assist,
            cards: vec![support],
            reason: Reason::Effect,
            pos: 1,
        };
        assert!(msgs.contains(&&added), "{msgs:?}");
    }

    #[test]
    fn a_created_support_is_added_after_the_supports_already_out() {
        let catalog = with_card(CardCatalog::for_tests(), STATUS, GcgCardType::Assist, "").build();
        let mut duel = in_main(&catalog, [0, 0]);
        for _ in 0..2 {
            let out = duel.add_card(TestCatalog::SUPPORT, Controller::A, Zone::Assist);
            duel.fields[0].supports.push(out);
        }
        duel.log.clear();

        let own = Place::Support { side: Side::Own };
        let support = create(&mut duel, &catalog, Controller::A, STATUS, own);

        let msgs: Vec<&Msg> = duel.log.iter().flat_map(|pack| &pack.msgs).collect();
        let added = Msg::AddCards {
            controller: Controller::A,
            zone: Zone::Assist,
            cards: vec![support],
            reason: Reason::Effect,
            pos: 2,
        };
        assert!(msgs.contains(&&added), "{msgs:?}");
    }

    #[test]
    fn a_created_status_is_added_after_its_holders_attached_cards() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let active = duel.active(Controller::A).unwrap();
        let held = duel.add_card(TestCatalog::SUPPORT, Controller::A, Zone::Modify);
        duel.character_mut(active).unwrap().attachments.push(held);
        duel.log.clear();

        let created = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);

        let msgs: Vec<&Msg> = duel.log.iter().flat_map(|pack| &pack.msgs).collect();
        let added = Msg::ModifyAdd {
            controller: Controller::A,
            owner: active,
            cards: vec![created],
            reason: Reason::Effect,
            pos: 1,
        };
        assert!(msgs.contains(&&added), "{msgs:?}");
    }

    #[test]
    fn a_card_created_in_hand_is_added_after_the_cards_held() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let held = duel.field(Controller::A).hand.len();
        duel.log.clear();

        let to_hand = r#"{"type": "CreateCard", "card": 330001, "place": {"type": "Hand"}}"#;
        run(&mut duel, &catalog, a, effect(to_hand));

        let created = *duel.field(Controller::A).hand.last().unwrap();
        let msgs: Vec<&Msg> = duel.log.iter().flat_map(|pack| &pack.msgs).collect();
        let added = Msg::AddCards {
            controller: Controller::A,
            zone: Zone::Hand,
            cards: vec![created],
            reason: Reason::Effect,
            pos: u32::try_from(held).unwrap(),
        };
        assert!(msgs.contains(&&added), "{msgs:?}");
    }

    #[test]
    fn a_card_created_in_a_deck_is_added_at_pos_zero_whatever_its_slot() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let into = |at: &str| {
            effect(&format!(
                r#"{{"type": "CreateCard", "card": 332001,
                "place": {{"type": "Deck", "side": "Own", "at": {at}}}}}"#
            ))
        };
        let length = duel.field(Controller::A).deck.len();
        duel.log.clear();

        run(&mut duel, &catalog, a, into(r#""Top""#));
        run(
            &mut duel,
            &catalog,
            a,
            into(r#"{"Spread": {"part": 1, "parts": 2}}"#),
        );

        let deck = &duel.field(Controller::A).deck;
        let (top, spread) = (deck[length + 1], deck[length.div_ceil(2)]);
        let added = |card: CardGuid| Msg::AddCards {
            controller: Controller::A,
            zone: Zone::Deck,
            cards: vec![card],
            reason: Reason::Effect,
            pos: 0,
        };
        let msgs: Vec<&Msg> = duel.log.iter().flat_map(|pack| &pack.msgs).collect();
        assert!(msgs.contains(&&added(top)), "{msgs:?}");
        assert!(msgs.contains(&&added(spread)), "{msgs:?}");
    }

    #[test]
    fn a_card_returned_to_hand_is_added_after_the_cards_held() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let card = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let held = duel.field(Controller::A).hand.len();
        duel.log.clear();

        let back = r#"{"type": "ReturnToHand", "target": "Selected"}"#;
        run_on(&mut duel, &catalog, a, vec![card], back);

        let msgs: Vec<&Msg> = duel.log.iter().flat_map(|pack| &pack.msgs).collect();
        let added = Msg::AddCards {
            controller: Controller::A,
            zone: Zone::Hand,
            cards: vec![card],
            reason: Reason::Effect,
            pos: u32::try_from(held).unwrap(),
        };
        assert!(msgs.contains(&&added), "{msgs:?}");
    }

    #[test]
    fn transfer_to_opponent_keeps_a_support_when_their_zone_is_full() {
        let catalog = with_card(CardCatalog::for_tests(), STATUS, GcgCardType::Assist, "").build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = Place::Support { side: Side::Own };
        let support = create(&mut duel, &catalog, Controller::A, STATUS, own);
        for _ in 0..SUPPORTS_MAX {
            let theirs = duel.add_card(TestCatalog::SUPPORT, Controller::B, Zone::Assist);
            duel.fields[1].supports.push(theirs);
        }

        run(&mut duel, &catalog, support, Effect::TransferToOpponent);

        assert_eq!(duel.field(Controller::A).supports, [support]);
        assert_eq!(duel.owner(support), Controller::A);
    }

    #[test]
    fn for_each_runs_its_effects_once_per_living_target_as_the_selected_one() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        set_hp(&mut duel, own[2], 0);
        let each: Effect = serde_json::from_str(&format!(
            r#"{{"type": "ForEach", "target": "AllCharacters", "then": [{{"type": "CreateCard",
                "card": {STATUS}, "place": {{"type": "Status", "on": "Selected"}}}}]}}"#
        ))
        .unwrap();

        run(&mut duel, &catalog, own[0], each);

        let held: Vec<usize> = own
            .iter()
            .map(|guid| duel.character(*guid).unwrap().attachments.len())
            .collect();
        assert_eq!(held, [1, 1, 0]);
    }

    #[test]
    fn most_hurt_names_the_owners_living_character_missing_the_most_hp() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let ctx = ScriptCtx::new(own[0], SkillId(0));
        let unhurt = duel.targets(&catalog, &ctx, Target::MostHurt);

        set_hp(&mut duel, own[0], 7);
        set_hp(&mut duel, own[1], 6);
        set_hp(&mut duel, own[2], 0);

        assert_eq!(unhurt, []);
        assert_eq!(duel.targets(&catalog, &ctx, Target::MostHurt), [own[1]]);
    }

    #[test]
    fn least_hurt_names_the_owners_living_character_missing_the_least_hp() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let ctx = ScriptCtx::new(own[0], SkillId(0));
        let unhurt = duel.targets(&catalog, &ctx, Target::LeastHurt);

        set_hp(&mut duel, own[0], 7);
        set_hp(&mut duel, own[1], 9);
        set_hp(&mut duel, own[2], 0);

        assert_eq!(unhurt, [own[0]]);
        assert_eq!(duel.targets(&catalog, &ctx, Target::LeastHurt), [own[1]]);
    }

    #[test]
    fn lowest_hp_names_the_owners_living_character_with_the_least_hp() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let foes = duel.field(Controller::B).characters.clone();
        let ctx = ScriptCtx::new(own[0], SkillId(0));
        let tied = duel.targets(&catalog, &ctx, Target::LowestHp);

        set_hp(&mut duel, foes[1], 1);
        set_hp(&mut duel, own[0], 6);
        set_hp(&mut duel, own[1], 0);
        set_hp(&mut duel, own[2], 4);

        assert_eq!(tied, [own[0]]);
        assert_eq!(duel.targets(&catalog, &ctx, Target::LowestHp), [own[2]]);
    }

    #[test]
    fn previous_names_the_owners_living_character_before_the_active_one() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let ctx = ScriptCtx::new(own[0], SkillId(0));

        let wrapped = duel.targets(&catalog, &ctx, Target::Previous);
        set_hp(&mut duel, own[2], 0);
        let skipped = duel.targets(&catalog, &ctx, Target::Previous);
        set_hp(&mut duel, own[1], 0);

        assert_eq!((wrapped, skipped), (vec![own[2]], vec![own[1]]));
        assert_eq!(duel.targets(&catalog, &ctx, Target::Previous), []);
    }

    #[test]
    fn own_character_with_skill_names_the_owners_characters_whose_kit_holds_it() {
        let catalog = CardCatalog::for_tests().build();
        let duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let ctx = ScriptCtx::new(own[0], SkillId(0));
        let with = |skill| Target::OwnCharacterWithSkill(SkillId(skill));

        assert_eq!(duel.cards[&own[1]].id, CardId(1201));
        assert_eq!(duel.targets(&catalog, &ctx, with(12012)), [own[1]]);
        assert_eq!(duel.targets(&catalog, &ctx, with(17012)), []);
    }

    #[test]
    fn opponent_lowest_hp_names_the_opposing_living_character_with_the_least_hp() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let foes = duel.field(Controller::B).characters.clone();
        let ctx = ScriptCtx::new(own[0], SkillId(0));
        let tied = duel.targets(&catalog, &ctx, Target::OpponentLowestHp);

        set_hp(&mut duel, own[1], 1);
        set_hp(&mut duel, foes[0], 6);
        set_hp(&mut duel, foes[1], 0);
        duel.character_mut(foes[1]).unwrap().life = Life::Defeated;
        set_hp(&mut duel, foes[2], 4);

        assert_eq!(tied, [foes[0]]);
        assert_eq!(
            duel.targets(&catalog, &ctx, Target::OpponentLowestHp),
            [foes[2]]
        );
    }

    #[test]
    fn opponent_highest_hp_names_the_opposing_living_character_with_the_most_hp() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let foes = duel.field(Controller::B).characters.clone();
        let ctx = ScriptCtx::new(own[0], SkillId(0));
        let tied = duel.targets(&catalog, &ctx, Target::OpponentHighestHp);

        set_hp(&mut duel, foes[0], 4);
        set_hp(&mut duel, foes[1], 9);
        duel.character_mut(foes[1]).unwrap().life = Life::Defeated;
        set_hp(&mut duel, foes[2], 6);

        assert_eq!(tied, [foes[0]]);
        assert_eq!(
            duel.targets(&catalog, &ctx, Target::OpponentHighestHp),
            [foes[2]]
        );
    }

    #[test]
    fn unmark_takes_every_stack_of_the_mark_off_one_hand_card_holding_it() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let hand = duel.field(Controller::A).hand.clone();
        let theirs = duel.field(Controller::B).hand[0];
        let mut give = |card: CardGuid, held: &[(CardMark, u32)]| {
            duel.cards
                .get_mut(&card)
                .unwrap()
                .marks
                .extend(held.iter().copied());
        };
        give(hand[0], &[(CardMark::CostReduction, 2)]);
        give(
            hand[1],
            &[(CardMark::CostReduction, 1), (CardMark::Untunable, 1)],
        );
        give(theirs, &[(CardMark::CostReduction, 1)]);

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "Unmark", "mark": "CostReduction"}"#),
        );

        let left = [marks(&duel, hand[0]), marks(&duel, hand[1])];
        let first_lost = [
            vec![],
            vec![(CardMark::CostReduction, 1), (CardMark::Untunable, 1)],
        ];
        let second_lost = [
            vec![(CardMark::CostReduction, 2)],
            vec![(CardMark::Untunable, 1)],
        ];
        assert!(left == first_lost || left == second_lost, "{left:?}");
        assert!(marked(&duel, &hand[2..]).is_empty());
        assert_eq!(marks(&duel, theirs), [(CardMark::CostReduction, 1)]);
    }

    #[test]
    fn mark_cards_all_marks_every_hand_or_deck_card_its_filter_takes() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let picked = duel.cards[&duel.field(Controller::A).deck[0]].id;

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "MarkCards", "marks": ["CostReduction"], "pick": "All"}"#),
        );
        run(
            &mut duel,
            &catalog,
            a,
            effect(&format!(
                r#"{{"type": "MarkCards", "marks": ["Untunable"], "pick": "DeckAll",
                "filter": {{"card": {}}}}}"#,
                picked.0
            )),
        );

        let field = duel.field(Controller::A);
        for card in &field.hand {
            assert_eq!(marks(&duel, *card), [(CardMark::CostReduction, 1)]);
        }
        for card in &field.deck {
            let expected = match duel.cards[card].id == picked {
                true => vec![(CardMark::Untunable, 1)],
                false => Vec::new(),
            };
            assert_eq!(marks(&duel, *card), expected);
        }
        assert!(marked(&duel, &duel.field(Controller::B).hand).is_empty());
    }

    #[test]
    fn mark_cards_on_an_opposing_event_card_marks_that_card_in_its_owners_hand() {
        let catalog = status(
            r#""triggers": [{"point": "Marked", "either_side": true,
                "when": {"type": "All", "of": [{"type": "EventOnSide", "side": "Opponent"},
                    {"type": "MarkIn", "marks": ["CostIncrease"]}]},
                "then": [{"type": "MarkCards", "marks": ["Untunable"], "pick": "EventCard",
                    "side": "Opponent"}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let theirs = duel.field(Controller::B).hand.clone();

        run(
            &mut duel,
            &catalog,
            a,
            effect(
                r#"{"type": "MarkCards", "marks": ["CostIncrease"], "pick": "Random",
                "side": "Opponent"}"#,
            ),
        );

        let picked = marked(&duel, &theirs);
        assert_eq!(picked.len(), 1);
        let both = [(CardMark::CostIncrease, 1), (CardMark::Untunable, 1)];
        assert_eq!(marks(&duel, picked[0]), both);
        assert!(marked(&duel, &duel.field(Controller::A).hand).is_empty());
    }

    #[test]
    fn copy_opponent_hand_copies_distinct_random_cards_of_the_opposing_hand() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let theirs = duel.field(Controller::B).hand.clone();
        let own = duel.field(Controller::A).hand.clone();

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "CopyOpponentHand", "count": 2}"#),
        );

        let copies: Vec<CardId> = duel
            .field(Controller::A)
            .hand
            .iter()
            .filter(|card| !own.contains(card))
            .map(|card| duel.cards[card].id)
            .collect();
        let mut sources: Vec<CardId> = theirs.iter().map(|card| duel.cards[card].id).collect();
        assert_eq!(copies.len(), 2);
        for id in copies {
            let index = sources.iter().position(|source| *source == id).unwrap();
            sources.remove(index);
        }
        assert_eq!(duel.field(Controller::B).hand, theirs);
    }

    #[test]
    fn henshin_turns_the_owners_cards_into_their_pair_keeping_what_they_hold() {
        const OTHER_SUMMON: u32 = 900_004;
        let catalog = with_card(CardCatalog::for_tests(), STATUS, GcgCardType::State, "");
        let catalog = with_card(
            catalog,
            SUMMON,
            GcgCardType::Summon,
            r#""usage": {"count": 2}"#,
        );
        let catalog = with_card(catalog, OTHER_SUMMON, GcgCardType::Summon, "")
            .character(1202, 12, 3, Element::Hydro, &[12011, 12012])
            .build();
        let mut duel = in_main(&catalog, [1, 1]);
        let own = duel.field(Controller::A).characters[1];
        let theirs = duel.field(Controller::B).characters[1];
        let status = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let summon = create(&mut duel, &catalog, Controller::A, SUMMON, OWN_SUMMON);
        set_hp(&mut duel, own, 6);
        duel.character_mut(own).unwrap().energy = 1;
        duel.take_log();
        let henshin = Effect::Henshin {
            pairs: vec![
                [CardId(1201), CardId(1202)],
                [CardId(SUMMON), CardId(OTHER_SUMMON)],
            ],
        };

        run(&mut duel, &catalog, own, henshin.clone());
        let log = duel.take_log();
        let state = duel.character(own).unwrap().clone();
        let changed = Msg::CardHenshin {
            card: duel.snapshot(own),
            skills: vec![SkillId(12011), SkillId(12012)],
        };
        let summoned = Msg::CardHenshin {
            card: duel.snapshot(summon),
            skills: vec![SkillId(OTHER_SUMMON * 10)],
        };
        let after = [duel.cards[&own].id, duel.cards[&summon].id];
        let marked = [own, summon].map(|card| token(&duel, card, TokenKey::HENSHIN_CARD_ID));
        run(&mut duel, &catalog, own, henshin);
        let unmarked = [own, summon].map(|card| token(&duel, card, TokenKey::HENSHIN_CARD_ID));

        assert_eq!(after, [CardId(1202), CardId(OTHER_SUMMON)]);
        assert_eq!(marked, [Some(1202), Some(900_004)]);
        assert_eq!(unmarked, [Some(1201), Some(900_002)]);
        assert_eq!(
            (state.hp, state.energy, state.attachments),
            (6, 1, vec![status])
        );
        assert_eq!(token(&duel, summon, TokenKey::LIFE), Some(2));
        assert_eq!(msgs(&log), [&changed, &summoned]);
        assert_eq!(duel.cards[&theirs].id, CardId(1201));
        assert_eq!(duel.cards[&own].id, CardId(1201));
        assert_eq!(duel.cards[&summon].id, CardId(SUMMON));
    }

    #[test]
    fn henshin_in_hand_turns_only_this_card_and_only_while_it_is_in_the_hand() {
        const OTHER: u32 = EVENT + 10;
        let catalog = with_card(CardCatalog::for_tests(), EVENT, GcgCardType::Event, "");
        let catalog = with_card(catalog, OTHER, GcgCardType::Event, "");
        let catalog = with_card(catalog, SUMMON, GcgCardType::Summon, "").build();
        let mut duel = in_main(&catalog, [0, 0]);
        let card = duel.add_card(CardId(EVENT), Controller::A, Zone::Hand);
        let kept = duel.add_card(CardId(EVENT), Controller::A, Zone::Hand);
        duel.fields[0].hand.extend([card, kept]);
        let summon = create(&mut duel, &catalog, Controller::A, SUMMON, OWN_SUMMON);
        let into = format!(r#"{{"type": "HenshinInHand", "card": {OTHER}}}"#);

        run(&mut duel, &catalog, card, effect(&into));
        run(&mut duel, &catalog, summon, effect(&into));

        assert_eq!(duel.cards[&card].id, CardId(OTHER));
        assert_eq!(duel.cards[&kept].id, CardId(EVENT));
        assert_eq!(duel.cards[&summon].id, CardId(SUMMON));
    }

    /// Resolves `effect` from `this` as if the played card had chosen `targets`.
    fn run_on(
        duel: &mut Duel,
        catalog: &CardCatalog,
        this: CardGuid,
        targets: Vec<CardGuid>,
        effect: &str,
    ) {
        let ctx = ScriptCtx {
            targets,
            ..ScriptCtx::new(this, SkillId(0))
        };
        let effect = serde_json::from_str(effect).unwrap();
        duel.resolve(catalog, vec![Action::Effect { ctx, effect }]);
    }

    #[test]
    fn change_onstage_to_selected_switches_to_the_chosen_character() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();

        let switch = r#"{"type": "ChangeOnstage", "to": "Selected"}"#;
        run_on(&mut duel, &catalog, own[0], vec![own[2]], switch);

        assert_eq!(duel.active(Controller::A), Some(own[2]));
    }

    #[test]
    fn use_normal_attack_has_the_named_character_use_its_normal_attack() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let foe = duel.active(Controller::B).unwrap();

        let attack = r#"{"type": "UseNormalAttack", "by": "Selected"}"#;
        run_on(&mut duel, &catalog, own[0], vec![own[1]], attack);

        assert_eq!(duel.character(foe).unwrap().hp, 8);
        assert_eq!(duel.skill_uses(own[1], SkillId(12011)), 1);
    }

    #[test]
    fn return_to_hand_takes_an_attached_card_back_fresh() {
        let catalog = status(r#""usage": {"count": 2}"#);
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let card = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);

        let back = r#"{"type": "ReturnToHand", "target": "Selected"}"#;
        run_on(&mut duel, &catalog, a, vec![card], back);

        assert!(duel.character(a).unwrap().attachments.is_empty());
        assert!(duel.field(Controller::A).hand.contains(&card));
        assert_eq!(duel.cards[&card].zone, Zone::Hand);
        assert!(duel.cards[&card].tokens.is_empty());
    }

    #[test]
    fn return_to_hand_on_a_chosen_character_takes_back_what_the_choice_asks_it_to_hold() {
        const RAZOR: u32 = 330_920;
        const WEAPON: u32 = 900_004;
        let holds_weapon = (GcgChooseCondType::HasModifyStateWithTag, 3);
        let row = choice(RAZOR, GcgChooseCamp::Friendly, &[], &[ALIVE, holds_weapon]);
        let catalog = with_card(CardCatalog::for_tests(), STATUS, GcgCardType::State, "");
        let catalog = chosen_by(catalog, RAZOR, GcgCardType::Event, "", row);
        let catalog = with_card(catalog, WEAPON, GcgCardType::Modify, "")
            .tags(WEAPON, &["GCG_TAG_WEAPON"])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let weapon = create(&mut duel, &catalog, Controller::A, WEAPON, ON_CHARACTER);
        let status = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let razor = add_to_hand(&mut duel, Controller::A, RAZOR);

        let back = r#"{"type": "ReturnToHand", "target": "Selected"}"#;
        run_on(&mut duel, &catalog, razor, vec![a], back);

        assert!(duel.field(Controller::A).hand.contains(&weapon));
        assert_eq!(duel.cards[&weapon].zone, Zone::Hand);
        assert_eq!(duel.character(a).unwrap().attachments, [status]);
    }

    #[test]
    fn reclaim_dice_returns_the_faces_this_card_absorbed() {
        let catalog = with_card(CardCatalog::for_tests(), STATUS, GcgCardType::Assist, "").build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = Place::Support { side: Side::Own };
        let support = create(&mut duel, &catalog, Controller::A, STATUS, own);
        let faces = [Element::Cryo, Element::Hydro, Element::Pyro].map(DieFace::Of);
        duel.fields[0].dice = Dice::new(faces.to_vec());
        let absorb = Effect::AbsorbUnusedDice {
            max: Value::Const(2),
            token: STAT,
            distinct: false,
        };
        run(&mut duel, &catalog, support, absorb);
        let left = duel.field(Controller::A).dice.len();

        run(
            &mut duel,
            &catalog,
            support,
            Effect::ReclaimDice { token: STAT },
        );

        let mut after = duel.field(Controller::A).dice.faces().to_vec();
        after.sort();
        let mut before = faces.to_vec();
        before.sort();
        assert_eq!(left, 1);
        assert_eq!(after, before);
        assert_eq!(token(&duel, support, STAT), Some(0));
    }

    #[test]
    fn a_heal_fires_healed_with_the_hp_it_gave() {
        let catalog = status(
            r#""triggers": [{"point": "Healed", "then": [{"type": "ChangeCardVar",
                "token": 100, "op": "Add", "value": {"event": "Amount"}}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let card = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        set_hp(&mut duel, a, 7);

        let heal = Effect::Heal {
            amount: Value::Const(5),
            target: Target::Active,
            tag: None,
            lowest: false,
        };
        run(&mut duel, &catalog, a, heal);

        assert_eq!(token(&duel, card, STAT), Some(3));
    }

    #[test]
    fn an_attached_value_reads_a_token_of_the_targets_attachment_of_that_id() {
        let catalog = status(r#""usage": {"count": 3}"#);
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        create(&mut duel, &catalog, Controller::B, STATUS, ON_CHARACTER);
        let read = |target| Effect::ChangeCardVar {
            token: STAT,
            op: VarOp::Set,
            value: Value::Attached {
                attached: CardId(STATUS),
                token: TokenKey::LIFE,
                target,
            },
            target: Target::This,
            card: None,
            tag: None,
            max: None,
        };

        run(&mut duel, &catalog, a, read(Target::OpponentActive));
        let found = token(&duel, a, STAT);
        run(&mut duel, &catalog, a, read(Target::Character));

        assert_eq!(found, Some(3));
        assert_eq!(token(&duel, a, STAT), Some(0));
    }

    #[test]
    fn change_card_var_with_a_card_reaches_that_attachment_of_the_target_characters() {
        let catalog = status(r#""usage": {"count": 3}"#);
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let bond = create(&mut duel, &catalog, Controller::B, STATUS, ON_CHARACTER);
        let take = Effect::ChangeCardVar {
            token: TokenKey::LIFE,
            op: VarOp::Sub,
            value: Value::Const(2),
            target: Target::OpponentActive,
            card: Some(CardId(STATUS)),
            tag: None,
            max: None,
        };

        run(&mut duel, &catalog, a, take.clone());
        let left = token(&duel, bond, TokenKey::LIFE);
        run(&mut duel, &catalog, a, take);

        assert_eq!(left, Some(1));
        assert_eq!(duel.cards[&bond].zone, Zone::Removed);
    }

    #[test]
    fn opponent_character_names_the_opponents_character_of_that_id() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let foes = duel.field(Controller::B).characters.clone();

        let effect = Effect::Damage {
            element: DamageElement::Piercing,
            amount: Value::Const(2),
            target: Target::OpponentCharacter(CardId(1201)),
        };
        run(&mut duel, &catalog, a, effect);

        assert_eq!(hp(&duel, &foes), [10, 8, 10]);
    }

    #[test]
    fn a_card_created_from_the_top_goes_that_many_cards_down() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let third = Place::Deck {
            side: Side::Own,
            at: DeckSpot::FromTop(3),
        };

        let card = create(&mut duel, &catalog, Controller::A, STATUS, third);

        let deck = &duel.field(Controller::A).deck;
        assert_eq!(deck[deck.len() - 3], card);
    }

    #[test]
    fn increase_max_hp_raises_the_maximum_and_the_hp_of_living_targets() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        set_hp(&mut duel, own[0], 7);
        set_hp(&mut duel, own[2], 0);

        let effect = Effect::IncreaseMaxHp {
            amount: Value::Const(2),
            target: Target::AllCharacters,
            tag: None,
            random: false,
        };
        run(&mut duel, &catalog, own[0], effect);

        let max: Vec<u32> = own
            .iter()
            .map(|guid| duel.character(*guid).unwrap().max_hp)
            .collect();
        assert_eq!(hp(&duel, &own), [9, 12, 0]);
        assert_eq!(max, [12, 12, 10]);
    }

    #[test]
    fn increase_max_hp_sends_the_max_then_the_hp_as_a_life_token_refresh() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters[0];
        set_hp(&mut duel, own, 7);
        duel.take_log();

        let effect = Effect::IncreaseMaxHp {
            amount: Value::Const(1),
            target: Target::AllCharacters,
            tag: None,
            random: false,
        };
        run(&mut duel, &catalog, own, effect);

        let log = duel.take_log();
        let sent: Vec<&Msg> = msgs(&log)
            .into_iter()
            .filter(|msg| matches!(msg, Msg::TokenChange { card, .. } if *card == own))
            .collect();
        let max = Msg::TokenChange {
            card: own,
            token: TokenKey::MAX_HP,
            before: 10,
            after: 11,
            reason: Reason::Effect,
        };
        let hp = Msg::TokenChange {
            card: own,
            token: TokenKey::HP,
            before: 7,
            after: 8,
            reason: Reason::RefreshLifeToken,
        };
        assert_eq!(sent, [&max, &hp]);
    }

    #[test]
    fn compare_holds_when_its_two_numbers_compare() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let mark = |than| Effect::Conditional {
            when: Condition::Compare {
                value: Value::Const(3),
                cmp: Cmp::Gt,
                than: Value::Const(than),
            },
            then: vec![Effect::ChangeCardVar {
                token: STAT,
                op: VarOp::Add,
                value: Value::Const(1),
                target: Target::This,
                card: None,
                tag: None,
                max: None,
            }],
            otherwise: Vec::new(),
        };

        run(&mut duel, &catalog, a, mark(2));
        run(&mut duel, &catalog, a, mark(3));

        assert_eq!(token(&duel, a, STAT), Some(1));
    }

    #[test]
    fn event_by_summon_holds_for_a_summons_damage_only() {
        let catalog = with_card(
            with_card(
                CardCatalog::for_tests(),
                STATUS,
                GcgCardType::OnStage,
                r#""modifiers": [{"type": "DamageRevise", "delta": 1, "scope": "OwnSide",
                    "when": {"type": "EventBySummon"}}]"#,
            ),
            SUMMON,
            GcgCardType::Summon,
            "",
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let foe = duel.active(Controller::B).unwrap();
        create(&mut duel, &catalog, Controller::A, STATUS, COMBAT);
        let summon = create(&mut duel, &catalog, Controller::A, SUMMON, OWN_SUMMON);
        let hit = Effect::Damage {
            element: DamageElement::Physical,
            amount: Value::Const(1),
            target: Target::OpponentActive,
        };

        run(&mut duel, &catalog, summon, hit.clone());
        let after_summon = hp(&duel, &[foe]);
        run(&mut duel, &catalog, a, hit);

        assert_eq!(after_summon, [8]);
        assert_eq!(hp(&duel, &[foe]), [7]);
    }

    #[test]
    fn a_card_leaving_play_names_the_character_it_was_attached_to() {
        let catalog = status(
            r#""triggers": [{"point": "LeavePlay", "then": [{"type": "Damage",
                "element": "Piercing", "amount": 1, "target": "EventHolder"}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let on_standby = Place::Status {
            on: Target::Standby,
        };
        let card = create(&mut duel, &catalog, Controller::A, STATUS, on_standby);

        let effect = Effect::DestroyCard {
            target: Target::Standby,
            card: Some(CardId(STATUS)),
            random: false,
            tag: None,
            except: None,
        };
        run(&mut duel, &catalog, own[0], effect);

        assert_eq!(duel.cards[&card].zone, Zone::Removed);
        assert_eq!(hp(&duel, &own), [10, 9, 10]);
    }

    #[test]
    fn a_heal_names_the_healing_card_as_the_cur_card() {
        let catalog = status(
            r#""triggers": [{"point": "Healed", "when": {"type": "CurCardIs", "card": 1101},
                "then": [{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let card = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        set_hp(&mut duel, own[0], 5);
        let heal = Effect::Heal {
            amount: Value::Const(1),
            target: Target::Active,
            tag: None,
            lowest: false,
        };

        run(&mut duel, &catalog, own[0], heal.clone());
        run(&mut duel, &catalog, own[1], heal);

        assert_eq!(token(&duel, card, STAT), Some(1));
    }

    #[test]
    fn a_drawn_card_hears_its_own_draw_and_leaves_the_hand_without_a_discard() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            EVENT,
            GcgCardType::Event,
            r#""triggers": [{"point": "Draw", "then": [{"type": "GenDice", "face": "Omni",
                "count": 1}, {"type": "DestroyCard", "target": "This"}]}]"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        give_omni(&mut duel, Controller::A, 0);
        let top = Place::Deck {
            side: Side::Own,
            at: DeckSpot::Top,
        };
        let card = create(&mut duel, &catalog, Controller::A, EVENT, top);

        let draw = Effect::Draw {
            count: Value::Const(1),
            filter: None,
            side: Side::Own,
            extreme_cost: false,
        };
        run(&mut duel, &catalog, a, draw);

        let field = duel.field(Controller::A);
        assert_eq!(field.dice.faces().len(), 1);
        assert!(!field.hand.contains(&card));
        assert_eq!(duel.cards[&card].zone, Zone::Removed);
        assert_eq!(field.round_vars.discards, 0);
    }

    #[test]
    fn a_discarded_card_hears_its_own_discard_from_out_of_the_hand() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            EVENT,
            GcgCardType::Event,
            r#""triggers": [{"point": "Discard", "then": [{"type": "GenDice", "face": "Omni",
                "count": 1}]}]"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        give_omni(&mut duel, Controller::A, 0);
        duel.fields[0].hand.clear();
        let card = create(&mut duel, &catalog, Controller::A, EVENT, Place::Hand);

        run(&mut duel, &catalog, a, effect(r#"{"type": "DiscardHand"}"#));

        assert_eq!(duel.cards[&card].zone, Zone::Removed);
        assert_eq!(duel.field(Controller::A).dice.faces().len(), 1);
    }

    #[test]
    fn switching_the_opponent_to_the_nearest_takes_the_living_foe_closest_to_the_own_active() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [2, 0]);
        let a = duel.active(Controller::A).unwrap();
        let foes = duel.field(Controller::B).characters.clone();
        let nearest = || effect(r#"{"type": "ChangeOnstage", "to": "OpponentNearest"}"#);

        run(&mut duel, &catalog, a, nearest());
        let first = duel.active(Controller::B);
        duel.fields[1].active = Some(0);
        set_hp(&mut duel, foes[2], 0);
        run(&mut duel, &catalog, a, nearest());

        assert_eq!(first, Some(foes[2]));
        assert_eq!(duel.active(Controller::B), Some(foes[1]));
    }

    #[test]
    fn switching_to_the_holder_brings_in_the_character_the_card_is_attached_to() {
        let catalog = status(
            r#""triggers": [{"point": "EndPhase", "then": [{"type": "ChangeOnstage",
            "to": "Holder"}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let on_second = Place::Status { on: Target::Next };
        create(&mut duel, &catalog, Controller::A, STATUS, on_second);

        pass_round(&catalog, &mut duel);

        assert_eq!(duel.active(Controller::A), Some(own[1]));
    }

    #[test]
    fn set_hp_sets_living_targets_hp_up_to_their_maximum() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        set_hp(&mut duel, b, 2);

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "SetHp", "hp": 5, "target": "Active"}"#),
        );
        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "SetHp", "hp": 5, "target": "OpponentActive"}"#),
        );
        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "SetHp", "hp": 50, "target": "OpponentActive"}"#),
        );

        assert_eq!(hp(&duel, &[a, b]), [5, 10]);
    }

    #[test]
    fn hand_to_deck_bottom_moves_the_picked_cards_of_the_named_side_without_a_draw() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let hand = duel.field(Controller::B).hand.len();
        let lowest =
            r#"{"type": "HandToDeckBottom", "count": 2, "pick": "Lowest", "side": "Opponent"}"#;

        run(&mut duel, &catalog, a, effect(lowest));

        let field = duel.field(Controller::B);
        assert_eq!(field.hand.len(), hand - 2);
        assert_eq!(duel.cards[&field.deck[0]].zone, Zone::Deck);
        assert_eq!(duel.cards[&field.deck[1]].zone, Zone::Deck);
    }

    #[test]
    fn hand_to_deck_bottom_takes_the_lowest_or_highest_current_cost() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let cheap = duel.field(Controller::A).hand[0];
        duel.cards
            .get_mut(&cheap)
            .unwrap()
            .marks
            .insert(CardMark::CostReduction, 1);
        let dear = duel.field(Controller::A).hand[1];
        duel.cards
            .get_mut(&dear)
            .unwrap()
            .marks
            .insert(CardMark::CostIncrease, 1);

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "HandToDeckBottom", "count": 1, "pick": "Lowest"}"#),
        );
        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "HandToDeckBottom", "count": 1, "pick": "Highest"}"#),
        );

        assert_eq!(duel.field(Controller::A).deck[..2], [dear, cheap]);
    }

    #[test]
    fn swap_hands_exchanges_the_two_hands_and_their_owners() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let ids = |duel: &Duel, side: Controller| -> Vec<CardId> {
            duel.field(side)
                .hand
                .iter()
                .map(|card| duel.cards[card].id)
                .collect()
        };
        duel.fields[1].hand.truncate(2);
        let (ours, theirs) = (ids(&duel, Controller::A), ids(&duel, Controller::B));

        run(&mut duel, &catalog, a, effect(r#"{"type": "SwapHands"}"#));

        assert_eq!(ids(&duel, Controller::A), theirs);
        assert_eq!(ids(&duel, Controller::B), ours);
    }

    #[test]
    fn equalize_hp_shares_living_hp_out_with_the_remainder_from_the_active_on() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [1, 0]);
        let own = duel.field(Controller::A).characters.clone();
        set_hp(&mut duel, own[0], 10);
        set_hp(&mut duel, own[1], 1);
        set_hp(&mut duel, own[2], 0);

        run(
            &mut duel,
            &catalog,
            own[1],
            effect(r#"{"type": "EqualizeHp"}"#),
        );

        assert_eq!(hp(&duel, &own), [5, 6, 0]);
    }

    #[test]
    fn equalize_hp_shares_the_remainder_from_a_removed_actives_slot_on() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        set_hp(&mut duel, own[0], 10);
        set_hp(&mut duel, own[1], 1);
        set_hp(&mut duel, own[2], 0);
        duel.fields[0].active = None;
        duel.fields[0].vacated = Some(1);

        duel.equalize_hp(Controller::A);

        assert_eq!(hp(&duel, &own), [5, 6, 0]);
    }

    #[test]
    fn the_switch_order_starts_at_a_removed_actives_slot() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        duel.fields[0].active = None;
        duel.fields[0].vacated = Some(1);

        let order = duel.switch_order_from_active(Controller::A);

        assert_eq!(order, [own[1], own[2], own[0]]);
    }

    #[test]
    fn invalidate_with_a_kind_invalidates_every_hand_card_of_it() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "Invalidate", "side": "Own", "kind": "Event"}"#),
        );

        let hand = &duel.field(Controller::A).hand;
        assert!(hand.iter().all(|card| duel.cards[card].invalidated));
    }

    #[test]
    fn mark_cards_with_a_filter_picks_only_the_cards_it_takes() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let support = create(
            &mut duel,
            &catalog,
            Controller::A,
            TestCatalog::SUPPORT.0,
            Place::Hand,
        );

        run(
            &mut duel,
            &catalog,
            a,
            effect(
                r#"{"type": "MarkCards", "marks": ["CostReduction"],
            "pick": "Highest", "filter": {"kind": "Assist"}}"#,
            ),
        );

        let marked: Vec<CardGuid> = duel
            .field(Controller::A)
            .hand
            .iter()
            .copied()
            .filter(|card| !duel.cards[card].marks.is_empty())
            .collect();
        assert_eq!(marked, [support]);
    }

    #[test]
    fn a_new_summon_raises_add_summon_and_event_card_names_it_but_a_refresh_does_not() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            STATUS,
            GcgCardType::OnStage,
            r#""triggers": [{"point": "AddSummon", "then": [{"type": "ChangeCardVar",
                "token": 8, "op": "Add", "value": 1, "target": "EventCard"}]}]"#,
        );
        let catalog = with_card(
            catalog,
            SUMMON,
            GcgCardType::Summon,
            r#""usage": {"count": 2}"#,
        )
        .build();
        let mut duel = in_main(&catalog, [0, 0]);
        create(&mut duel, &catalog, Controller::A, STATUS, COMBAT);

        let summon = create(&mut duel, &catalog, Controller::A, SUMMON, OWN_SUMMON);
        let entered = token(&duel, summon, TokenKey::LIFE);
        create(&mut duel, &catalog, Controller::A, SUMMON, OWN_SUMMON);

        assert_eq!(entered, Some(3));
        assert_eq!(token(&duel, summon, TokenKey::LIFE), Some(2));
    }

    #[test]
    fn lowering_nightsoul_points_raises_nightsoul_spent_with_the_points_spent() {
        let catalog = status(
            r#""triggers": [{"point": "NightsoulSpent", "then": [{"type": "ChangeCardVar",
                "token": 100, "op": "Add", "value": {"event": "Amount"}}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let card = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let points = |op: VarOp, value: i32| Effect::ChangeCardVar {
            token: TokenKey::NYX_VALUE,
            op,
            value: Value::Const(value),
            target: Target::This,
            card: None,
            tag: None,
            max: None,
        };

        run(&mut duel, &catalog, card, points(VarOp::Set, 2));
        let after_gain = token(&duel, card, STAT);
        run(&mut duel, &catalog, card, points(VarOp::Sub, 2));

        assert_eq!(after_gain, None);
        assert_eq!(token(&duel, card, STAT), Some(2));
    }

    #[test]
    fn raising_nightsoul_points_raises_nightsoul_gained_with_the_points_gained() {
        let catalog = status(
            r#""triggers": [{"point": "NightsoulGained", "then": [{"type": "ChangeCardVar",
                "token": 100, "op": "Add", "value": {"event": "Amount"}}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let card = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let points = |op: &str, value: i32| {
            effect(&format!(
                r#"{{"type": "ChangeCardVar", "token": 27, "op": "{op}", "value": {value}}}"#
            ))
        };

        run(&mut duel, &catalog, card, points("Set", 2));
        let after_gain = token(&duel, card, STAT);
        run(&mut duel, &catalog, card, points("Sub", 1));
        run(&mut duel, &catalog, card, points("Add", 1));

        assert_eq!(after_gain, Some(2));
        assert_eq!(token(&duel, card, STAT), Some(3));
    }

    #[test]
    fn change_card_var_adds_up_to_its_max_and_keeps_a_value_already_above_it() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let card = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let add = |value: i32| {
            effect(&format!(
                r#"{{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": {value},
                    "max": 2}}"#
            ))
        };

        run(&mut duel, &catalog, card, add(1));
        let below = token(&duel, card, STAT);
        run(&mut duel, &catalog, card, add(5));
        let capped = token(&duel, card, STAT);
        duel.cards.get_mut(&card).unwrap().tokens.insert(STAT, 4);
        run(&mut duel, &catalog, card, add(1));

        assert_eq!((below, capped), (Some(1), Some(2)));
        assert_eq!(token(&duel, card, STAT), Some(4));
    }

    #[test]
    fn change_card_var_with_a_tag_changes_only_the_targets_attachments_carrying_it() {
        const OTHER: u32 = STATUS + 10;
        let catalog = with_card(CardCatalog::for_tests(), STATUS, GcgCardType::State, "");
        let catalog = with_card(catalog, OTHER, GcgCardType::State, "")
            .tags(STATUS, &["GCG_TAG_NYX_STATE"])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let tagged = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let untagged = create(&mut duel, &catalog, Controller::A, OTHER, ON_CHARACTER);
        let a = duel.active(Controller::A).unwrap();

        let add = r#"{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1,
            "target": "Active", "tag": "GCG_TAG_NYX_STATE"}"#;
        run(&mut duel, &catalog, a, effect(add));

        assert_eq!(token(&duel, tagged, STAT), Some(1));
        assert_eq!(token(&duel, untagged, STAT), None);
    }

    #[test]
    fn destroy_card_with_a_tag_takes_only_the_tagged_cards_but_the_kept_id() {
        const KEPT: u32 = STATUS + 10;
        const OTHER: u32 = STATUS + 20;
        const TAGGED_COMBAT: u32 = STATUS + 30;
        let catalog = with_card(CardCatalog::for_tests(), STATUS, GcgCardType::State, "");
        let catalog = with_card(catalog, KEPT, GcgCardType::State, "");
        let catalog = with_card(catalog, OTHER, GcgCardType::State, "");
        let catalog = with_card(catalog, TAGGED_COMBAT, GcgCardType::OnStage, "")
            .tags(STATUS, &["GCG_TAG_SHEILD"])
            .tags(KEPT, &["GCG_TAG_SHEILD"])
            .tags(TAGGED_COMBAT, &["GCG_TAG_SHEILD"])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let tagged = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let kept = create(&mut duel, &catalog, Controller::A, KEPT, ON_CHARACTER);
        let untagged = create(&mut duel, &catalog, Controller::A, OTHER, ON_CHARACTER);
        let combat = create(&mut duel, &catalog, Controller::A, TAGGED_COMBAT, COMBAT);
        let a = duel.active(Controller::A).unwrap();

        let attached = format!(
            r#"{{"type": "DestroyCard", "target": "AllCharacters", "tag": "GCG_TAG_SHEILD",
            "except": {KEPT}}}"#
        );
        run(&mut duel, &catalog, a, effect(&attached));
        let loose = r#"{"type": "DestroyCard", "target": "CombatStatuses",
            "tag": "GCG_TAG_SHEILD"}"#;
        run(&mut duel, &catalog, a, effect(loose));

        let zone = |card: CardGuid| duel.cards[&card].zone;
        assert_eq!(zone(tagged), Zone::Removed);
        assert_eq!((zone(kept), zone(untagged)), (Zone::Modify, Zone::Modify));
        assert_eq!(zone(combat), Zone::Removed);
    }

    #[test]
    fn trigger_end_phase_runs_the_summons_end_phase_triggers_now_or_one_at_random() {
        const OTHER: u32 = SUMMON + 10;
        let body = r#""usage": {"count": 2}, "triggers": [{"point": "EndPhase", "consume": 1,
            "then": [{"type": "Damage", "element": "Piercing", "amount": 1,
            "target": "OpponentActive"}]}]"#;
        let catalog = with_card(CardCatalog::for_tests(), SUMMON, GcgCardType::Summon, body);
        let catalog = with_card(catalog, OTHER, GcgCardType::Summon, body).build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let b = duel.active(Controller::B).unwrap();
        let first = create(&mut duel, &catalog, Controller::A, SUMMON, OWN_SUMMON);
        let second = create(&mut duel, &catalog, Controller::A, OTHER, OWN_SUMMON);

        let every = r#"{"type": "TriggerEndPhase", "target": "Summons"}"#;
        run(&mut duel, &catalog, a, effect(every));
        let after_every = duel.character(b).unwrap().hp;
        let one = r#"{"type": "TriggerEndPhase", "target": "Summons", "random": true}"#;
        run(&mut duel, &catalog, a, effect(one));

        assert_eq!(after_every, 8);
        assert_eq!(duel.character(b).unwrap().hp, 7);
        let left = &duel.field(Controller::A).summons;
        assert_eq!(left.len(), 1);
        assert!([first, second].contains(&left[0]));
        assert_eq!(token(&duel, left[0], TokenKey::LIFE), Some(1));
    }

    #[test]
    fn steal_hand_takes_the_opponents_costliest_card_and_an_opponent_draw_draws_for_them() {
        const COSTLY: u32 = 900_020;
        let catalog = CardCatalog::for_tests()
            .card(
                COSTLY,
                GcgCardType::Event,
                &[(CostKind::Unaligned, 3)],
                &[TestCatalog::EVENT_SKILL],
            )
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let costly = create(&mut duel, &catalog, Controller::B, COSTLY, Place::Hand);
        let theirs = duel.field(Controller::B).hand.len();
        let ours = duel.field(Controller::A).hand.len();

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "StealHand", "highest": 1}"#),
        );
        let stolen = duel.field(Controller::A).hand.last().copied().unwrap();
        let draw = r#"{"type": "Draw", "count": 1, "side": "Opponent"}"#;
        run(&mut duel, &catalog, a, effect(draw));

        assert!(!duel.field(Controller::B).hand.contains(&costly));
        assert_eq!(duel.cards[&stolen].id, CardId(COSTLY));
        assert_eq!(duel.cards[&stolen].owner, Controller::A);
        assert_eq!(duel.field(Controller::A).hand.len(), ours + 1);
        assert_eq!(duel.field(Controller::B).hand.len(), theirs);
    }

    #[test]
    fn opponent_nearest_names_the_opposing_living_character_nearest_the_cur_ones_position() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [1, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let foes = duel.field(Controller::B).characters.clone();
        let ctx = ScriptCtx::new(own[1], SkillId(0));

        let facing = duel.targets(&catalog, &ctx, Target::OpponentNearest);
        duel.character_mut(foes[1]).unwrap().life = Life::Defeated;
        let tie = duel.targets(&catalog, &ctx, Target::OpponentNearest);

        assert_eq!(facing, [foes[1]]);
        assert_eq!(tie, [foes[0]]);
    }

    #[test]
    fn next_names_the_owners_next_living_character_after_the_active_one() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [2, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let ctx = ScriptCtx::new(own[2], SkillId(0));

        let wrapped = duel.targets(&catalog, &ctx, Target::Next);
        duel.character_mut(own[0]).unwrap().life = Life::Defeated;
        let skipped = duel.targets(&catalog, &ctx, Target::Next);

        assert_eq!(wrapped, [own[0]]);
        assert_eq!(skipped, [own[1]]);
    }

    #[test]
    fn trigger_end_phase_with_a_tag_runs_only_the_summons_so_tagged() {
        const OTHER: u32 = SUMMON + 10;
        let body = r#""usage": {"count": 2}, "triggers": [{"point": "EndPhase", "consume": 1,
            "then": [{"type": "Damage", "element": "Piercing", "amount": 1,
            "target": "OpponentActive"}]}]"#;
        let catalog = with_card(CardCatalog::for_tests(), SUMMON, GcgCardType::Summon, body);
        let catalog = with_card(catalog, OTHER, GcgCardType::Summon, body)
            .tags(OTHER, &["GCG_TAG_NATION_SIMULANKA"])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let untagged = create(&mut duel, &catalog, Controller::A, SUMMON, OWN_SUMMON);
        let tagged = create(&mut duel, &catalog, Controller::A, OTHER, OWN_SUMMON);

        let simulanka = r#"{"type": "TriggerEndPhase", "target": "Summons", "random": true,
            "tag": "GCG_TAG_NATION_SIMULANKA"}"#;
        run(&mut duel, &catalog, a, effect(simulanka));

        assert_eq!(token(&duel, untagged, TokenKey::LIFE), Some(2));
        assert_eq!(token(&duel, tagged, TokenKey::LIFE), Some(1));
    }

    #[test]
    fn trigger_end_phase_with_a_card_runs_only_the_summons_of_that_id() {
        const OTHER: u32 = SUMMON + 10;
        let body = r#""usage": {"count": 2}, "triggers": [{"point": "EndPhase", "consume": 1,
            "then": [{"type": "Damage", "element": "Piercing", "amount": 1,
            "target": "OpponentActive"}]}]"#;
        let catalog = with_card(CardCatalog::for_tests(), SUMMON, GcgCardType::Summon, body);
        let catalog = with_card(catalog, OTHER, GcgCardType::Summon, body).build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let first = create(&mut duel, &catalog, Controller::A, SUMMON, OWN_SUMMON);
        let other = create(&mut duel, &catalog, Controller::A, OTHER, OWN_SUMMON);

        let named =
            format!(r#"{{"type": "TriggerEndPhase", "target": "Summons", "card": {OTHER}}}"#);
        run(&mut duel, &catalog, a, effect(&named));

        assert_eq!(token(&duel, first, TokenKey::LIFE), Some(2));
        assert_eq!(token(&duel, other, TokenKey::LIFE), Some(1));
    }

    #[test]
    fn redraw_opens_a_redraw_phase_for_the_owner_then_the_turn_goes_on() {
        let catalog = with_card(
            CardCatalog::for_tests(),
            EVENT,
            GcgCardType::Event,
            r#""on_use": [{"type": "Redraw"}]"#,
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
        let (phase, waiting) = (duel.phase(), duel.awaiting().clone());
        let returned = duel.field(Controller::A).hand[0];
        let held = duel.field(Controller::A).hand.len();
        let redraw = Operation::Redraw {
            cards: vec![returned],
        };
        duel.apply(&catalog, Controller::A, redraw, T0).unwrap();

        assert_eq!(phase, Phase::Redraw);
        assert_eq!(
            waiting,
            Awaiting::Redraw {
                who: [Controller::A].into()
            }
        );
        assert_eq!(duel.phase(), Phase::Main);
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
        assert_eq!(duel.field(Controller::A).hand.len(), held);
        assert_eq!(duel.card(returned).unwrap().zone, Zone::Deck);
    }

    #[test]
    fn create_from_token_adds_the_card_a_token_holds_to_the_hand_with_its_marks() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let recorder = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let tokens = &mut duel.cards.get_mut(&recorder).unwrap().tokens;
        tokens.insert(STAT, i32::try_from(TestCatalog::SUPPORT.0).unwrap());
        let held = duel.field(Controller::A).hand.len();
        let from = |token: u32| {
            effect(&format!(
                r#"{{"type": "CreateFromToken", "token": {token},
                    "marks": ["CostReduction", "CostReduction"]}}"#
            ))
        };

        run(&mut duel, &catalog, recorder, from(101));
        let unrecorded = duel.field(Controller::A).hand.len();
        run(&mut duel, &catalog, recorder, from(100));

        assert_eq!(unrecorded, held);
        let added = *duel.field(Controller::A).hand.last().unwrap();
        assert_eq!(duel.cards[&added].id, TestCatalog::SUPPORT);
        assert_eq!(marks(&duel, added), [(CardMark::CostReduction, 2)]);
    }

    #[test]
    fn increase_max_hp_with_a_tag_or_random_grows_only_those_characters() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let own = duel.field(Controller::A).characters.clone();
        let a = own[0];
        let max_hp = |duel: &Duel| -> Vec<u32> {
            own.iter()
                .map(|guid| duel.character(*guid).unwrap().max_hp)
                .collect()
        };

        run(
            &mut duel,
            &catalog,
            a,
            effect(
                r#"{"type": "IncreaseMaxHp", "amount": 1, "target": "AllCharacters",
                    "tag": "GCG_TAG_ELEMENT_HYDRO"}"#,
            ),
        );
        let tagged = max_hp(&duel);
        run(
            &mut duel,
            &catalog,
            a,
            effect(
                r#"{"type": "IncreaseMaxHp", "amount": 1, "target": "AllCharacters",
                    "random": true}"#,
            ),
        );

        assert_eq!(tagged, [10, 11, 10]);
        assert_eq!(max_hp(&duel).iter().sum::<u32>(), 32);
    }

    #[test]
    fn a_draw_of_extreme_cost_takes_deck_cards_of_the_highest_or_lowest_cost() {
        const TWO: u32 = 900_010;
        const THREE: u32 = 900_011;
        let catalog = CardCatalog::for_tests()
            .card(TWO, GcgCardType::Event, &[(CostKind::Unaligned, 2)], &[])
            .card(THREE, GcgCardType::Event, &[(CostKind::Unaligned, 3)], &[])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        duel.fields[0].deck.clear();
        for id in [TestCatalog::EVENT.0, TWO, TestCatalog::EVENT.0, THREE] {
            let card = duel.add_card(CardId(id), Controller::A, Zone::Deck);
            duel.fields[0].deck.push(card);
        }

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "Draw", "count": 3, "extreme_cost": true}"#),
        );

        let left = &duel.field(Controller::A).deck;
        assert_eq!(left.len(), 1);
        assert_eq!(duel.cards[&left[0]].id, CardId(TWO));
    }

    #[test]
    fn mark_cards_on_this_marks_the_hand_card_running_it_and_nothing_out_of_the_hand() {
        let catalog = status("");
        let mut duel = in_main(&catalog, [0, 0]);
        let hand = duel.field(Controller::A).hand.clone();
        let in_play = create(&mut duel, &catalog, Controller::A, STATUS, ON_CHARACTER);
        let this =
            || effect(r#"{"type": "MarkCards", "marks": ["CostReduction"], "pick": "This"}"#);

        run(&mut duel, &catalog, hand[1], this());
        run(&mut duel, &catalog, in_play, this());

        assert_eq!(marked(&duel, &hand), [hand[1]]);
        assert!(duel.cards[&in_play].marks.is_empty());
    }

    #[test]
    fn mark_cards_on_the_event_card_marks_only_the_card_that_joined_the_hand() {
        let catalog = status(
            r#""triggers": [{"point": "AddHandCard", "then": [{"type": "MarkCards",
                "marks": ["CostReduction"], "pick": "EventCard"}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let before = duel.field(Controller::A).hand.clone();
        create(&mut duel, &catalog, Controller::A, STATUS, COMBAT);

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "Draw", "count": 1}"#),
        );

        let hand = duel.field(Controller::A).hand.clone();
        let drawn = *hand.last().unwrap();
        assert!(!before.contains(&drawn));
        assert_eq!(marked(&duel, &hand), [drawn]);
    }

    #[test]
    fn shield_combat_status_names_the_first_combat_status_holding_shield_points_in_any_token() {
        let reduction = r#""usage": {"count": 2},
            "modifiers": [{"type": "AddShield", "token": 8, "limit_one_times": 1}]"#;
        let shield = r#""modifiers": [{"type": "AddShield", "token": 8, "points": 1}]"#;
        let first = with_card(
            CardCatalog::for_tests(),
            STATUS,
            GcgCardType::OnStage,
            reduction,
        );
        let catalog = with_card(first, SUMMON, GcgCardType::OnStage, shield).build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let reduced = create(&mut duel, &catalog, Controller::A, STATUS, COMBAT);
        let shielded = create(&mut duel, &catalog, Controller::A, SUMMON, COMBAT);

        run(
            &mut duel,
            &catalog,
            a,
            effect(
                r#"{"type": "ChangeCardVar", "token": 8, "op": "Add", "value": 1,
                    "target": "ShieldCombatStatus"}"#,
            ),
        );

        assert_eq!(token(&duel, reduced, TokenKey::LIFE), Some(2));
        assert_eq!(token(&duel, shielded, TokenKey::LIFE), Some(2));
    }

    #[test]
    fn an_effects_discards_carry_its_skill_and_a_tune_carries_none() {
        let catalog = status(
            r#""triggers": [{"point": "Discard", "when": {"type": "CurSkillIn", "skills": [0]},
                "then": [{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let a = duel.active(Controller::A).unwrap();
        let counter = create(&mut duel, &catalog, Controller::A, STATUS, COMBAT);

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "DiscardHand", "random": 1}"#),
        );
        let card = duel.field(Controller::A).hand[0];
        let tune = Operation::Tune { card, die: 0 };
        duel.apply(&catalog, Controller::A, tune, T0).unwrap();

        assert_eq!(token(&duel, counter, STAT), Some(1));
    }

    #[test]
    fn from_hand_hears_hand_discards_and_tunes_but_not_a_deck_top_discard() {
        let catalog = status(
            r#""triggers": [{"point": "Discard", "when": {"type": "FromHand"},
                "then": [{"type": "ChangeCardVar", "token": 100, "op": "Add", "value": 1}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let a = duel.active(Controller::A).unwrap();
        let counter = create(&mut duel, &catalog, Controller::A, STATUS, COMBAT);

        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "DiscardDeckTop"}"#),
        );
        run(
            &mut duel,
            &catalog,
            a,
            effect(r#"{"type": "DiscardHand", "random": 1}"#),
        );
        let card = duel.field(Controller::A).hand[0];
        let tune = Operation::Tune { card, die: 0 };
        duel.apply(&catalog, Controller::A, tune, T0).unwrap();

        assert_eq!(token(&duel, counter, STAT), Some(2));
    }

    #[test]
    fn act_again_keeps_the_turn_once_after_a_combat_action() {
        let catalog = status(
            r#""usage": {"count": 1}, "triggers": [{"point": "AfterSkill", "consume": 1,
                "then": [{"type": "ActAgain"}]}]"#,
        );
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        create(&mut duel, &catalog, Controller::A, STATUS, COMBAT);
        let normal = || Operation::Attack {
            skill: SkillId(11011),
            dice: vec![0, 1, 2],
        };

        duel.apply(&catalog, Controller::A, normal(), T0).unwrap();
        let again = duel.awaiting().clone();
        duel.apply(&catalog, Controller::A, normal(), T0).unwrap();

        assert_eq!(again, Awaiting::Action { who: Controller::A });
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::B });
    }
}
