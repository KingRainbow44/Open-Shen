pub(crate) mod reaction;

use serde::Deserialize;

use crate::catalog::{CardCatalog, Reaction};
use crate::damage::reaction::attach_token;
use crate::dice::Element;
use crate::ids::{CardGuid, SkillId, TokenKey};
use crate::resolve::{Action, SkillUse};
use crate::script::modifier::Used;
use crate::script::trigger::{Event, ScriptCtx};
use crate::script::{Effect, Modifier, TriggerPoint};
use crate::state::{Duel, Life};
use crate::view::output::{DamageDetail, Msg, Reason};
use crate::view::preview::Attach;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
pub enum DamageElement {
    Physical,
    Piercing,
    Of(Element),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Damage {
    pub(crate) source: CardGuid,
    pub(crate) target: CardGuid,
    pub(crate) element: DamageElement,
    pub(crate) amount: u32,
    pub(crate) skill: SkillId,
    /// The result that set this damage off, 0 for none.
    pub(crate) from_seq: u32,
}

/// What shields left of a hit, what spending them set off, and each that took some of it.
struct Absorbed {
    left: u32,
    actions: Vec<Action>,
    shields: Vec<DamageDetail>,
}

/// What converting a hit's element and reacting to the target's aura gave.
struct Reacted {
    used: Vec<Used>,
    aura: Vec<Element>,
    reaction: Option<Reaction>,
    bonus: Option<(SkillId, i32, i32)>,
}

impl Duel {
    /// Element modifiers, reaction, revisions, shields, then HP.
    ///
    /// Piercing goes straight to HP.
    pub(crate) fn deal(&mut self, catalog: &CardCatalog, mut damage: Damage) -> Vec<Action> {
        if self.life(damage.target) != Some(Life::Alive) {
            return Vec::new();
        }

        let source_side = self.owner(damage.source).index();
        let target_side = self.owner(damage.target).index();
        let piercing = damage.element == DamageElement::Piercing;

        let Reacted { mut used, aura, reaction, bonus } =
            self.convert_and_react(catalog, &mut damage, source_side, piercing);

        let mut actions = Vec::new();
        let mut details = Vec::new();
        let mut decreased_by = Vec::new();
        let amount = if piercing {
            self.count_skill_damage(damage.source, damage.amount);
            damage.amount
        } else {
            let revision = self.revise_damage(catalog, &damage, bonus, &aura);
            self.count_skill_damage(damage.source, revision.amount);
            details.extend(used.iter().chain(&revision.added).map(Used::detail));
            details.extend(bonus.map(|(skill, ..)| DamageDetail { card: None, skill }));
            details.extend(revision.scaled.iter().map(Used::detail));
            used.extend(revision.added);
            used.extend(revision.scaled);

            self.stats[target_side].shield_absorbed += revision.halved;
            let absorbed = self.absorb(catalog, damage.target, revision.amount);
            decreased_by.extend(absorbed.shields.iter().filter_map(|shield| shield.card));
            details.extend(absorbed.shields);
            actions.extend(absorbed.actions);

            absorbed.left
        };

        let hp = self.take_hp(catalog, &damage, amount, &mut actions);
        let seq = self.report_hit(&damage, amount, hp, details);

        actions.extend(self.hit_follow_ups(&damage, amount, reaction, seq, decreased_by, used));

        actions
    }

    /// Counts the hit into both sides' stats and emits its result, returning its sequence.
    fn report_hit(
        &mut self,
        damage: &Damage,
        amount: u32,
        (hp_before, hp_after): (u32, u32),
        details: Vec<DamageDetail>,
    ) -> u32 {
        let source_side = self.owner(damage.source).index();
        let target_side = self.owner(damage.target).index();
        let stats = &mut self.stats;
        stats[target_side].damage_taken += hp_before - hp_after;
        stats[source_side].max_single_hit = stats[source_side].max_single_hit.max(amount);
        self.result_seq += 1;
        let seq = self.result_seq;
        self.emit(Msg::SkillResult {
            seq,
            from_seq: damage.from_seq,
            source: damage.source,
            target: damage.target,
            skill: damage.skill,
            element: damage.element,
            damage: amount,
            hp_before,
            hp_after,
            details,
        });

        seq
    }

    /// The reaction the hit sets off, and the modifiers spent converting its element.
    fn convert_and_react(
        &mut self,
        catalog: &CardCatalog,
        damage: &mut Damage,
        source_side: usize,
        piercing: bool,
    ) -> Reacted {
        let mut used = Vec::new();
        if !piercing {
            used.extend(self.convert_element(catalog, damage));
        }

        let aura = self
            .character(damage.target)
            .expect("checked alive above")
            .aura
            .elements()
            .to_vec();
        let reaction = match damage.element {
            DamageElement::Of(element) => self.react(catalog, damage.target, element),
            DamageElement::Physical | DamageElement::Piercing => None,
        };

        let bonus = reaction.map(|reaction| {
            self.stats[source_side].reactions += 1;
            self.skill_reactions.push(reaction.skill);

            let (delta, times) = self.reaction_revise(catalog, damage, reaction.skill);

            (reaction.skill, delta, times)
        });

        Reacted { used, aura, reaction, bonus }
    }

    /// Takes `amount` off the target's HP, queueing its defeat guard or marking it defeated.
    ///
    /// Gives the HP before and after.
    fn take_hp(
        &mut self,
        catalog: &CardCatalog,
        damage: &Damage,
        amount: u32,
        actions: &mut Vec<Action>,
    ) -> (u32, u32) {
        self.skill_hits.push(damage.element);
        let character = self
            .character_mut(damage.target)
            .expect("checked alive above");
        let hp_before = character.hp;
        character.hp = hp_before.saturating_sub(amount);
        let hp_after = character.hp;

        // The token change notifies even for an unchanged HP, ahead of the skill result.
        self.emit_token(
            damage.target,
            TokenKey::HP,
            hp_before,
            hp_after,
            Reason::EffectDamage,
        );

        if hp_after == 0 {
            match self.defeat_guard(catalog, damage.target) {
                Some(guard) => actions.push(guard),
                None => {
                    let character = self
                        .character_mut(damage.target)
                        .expect("checked alive above");
                    character.life = Life::Defeated;
                    self.fresh_defeats.push(damage.target);
                }
            }
        }

        (hp_before, hp_after)
    }

    /// The spent modifiers, the reaction's skill and the damage triggers a hit queues.
    fn hit_follow_ups(
        &self,
        damage: &Damage,
        amount: u32,
        reaction: Option<Reaction>,
        seq: u32,
        decreased_by: Vec<CardGuid>,
        used: Vec<Used>,
    ) -> Vec<Action> {
        let mut actions: Vec<Action> = used.into_iter().map(Action::Spend).collect();
        if let Some(reaction) = reaction {
            actions.extend([
                Action::ReactionBegin { card: damage.target, skill: reaction.skill },
                Action::UseSkill {
                    source: damage.source,
                    skill: reaction.skill,
                    from_seq: seq,
                    use_kind: SkillUse::Effect,
                    reacted: Some(damage.target),
                    targets: Vec::new(),
                },
                Action::ReactionEnd { skill: reaction.skill },
            ]);
        }

        let event = |point, side| Event {
            skill: Some(damage.skill),
            element: Some(damage.element),
            target: Some(damage.target),
            amount: Some(amount),
            reaction: reaction.map(|reaction| reaction.skill),
            ..Event::at(point, side)
        };

        let source = self.owner(damage.source);
        let actor = self.own_character(damage.source).or(Some(damage.source));
        actions.push(Action::Fire(Event {
            character: actor,
            ..event(TriggerPoint::DealDamage, source)
        }));
        actions.push(Action::Fire(Event {
            character: Some(damage.target),
            by: actor,
            decreased_by,
            ..event(TriggerPoint::TakeDamage, self.owner(damage.target))
        }));

        if let Some(reaction) = reaction {
            actions.push(Action::Fire(Event {
                character: actor,
                skill: Some(reaction.skill),
                ..Event::at(TriggerPoint::Reaction, source)
            }));
        }

        actions
    }

    /// Only the last skill user's side's hits count, not what a foe's card deals back meanwhile.
    fn count_skill_damage(&mut self, source: CardGuid, amount: u32) {
        if self.skill_side == Some(self.owner(source)) {
            self.skill_damage += amount;
        }
    }

    /// The reaction skill's `DamageRevise` and `DamageBonus`.
    fn reaction_revise(
        &self,
        catalog: &CardCatalog,
        damage: &Damage,
        skill: SkillId,
    ) -> (i32, i32) {
        let Some(script) = catalog.script(skill) else {
            return (0, 0);
        };

        let ctx = ScriptCtx {
            from_seq: damage.from_seq,
            ..ScriptCtx::new(damage.source, skill)
        };

        let mut revise = (0, 0);
        for effect in &script.on_use {
            match effect {
                Effect::DamageRevise { delta } => revise.0 += self.value(catalog, &ctx, *delta),
                Effect::DamageBonus { times } => revise.1 += self.value(catalog, &ctx, *times),
                _ => {}
            }
        }

        revise
    }

    /// Applies `element` to the target's aura.
    ///
    /// The caller queues the reaction it returns.
    pub(crate) fn react(
        &mut self,
        catalog: &CardCatalog,
        target: CardGuid,
        element: Element,
    ) -> Option<Reaction> {
        let enabled = self.rule.reactions.clone();
        let shell = self.shell(catalog, target);
        let aura = &mut self.character_mut(target).expect("checked alive").aura;
        let before = aura.elements().to_vec();
        let reaction = aura.apply(element, catalog.reactions(), &enabled);
        if let Some(shell) = shell {
            aura.keep(shell);
        }

        let after = aura.elements().to_vec();
        let reaction = reaction.map(|reaction| self.converted_reaction(catalog, target, reaction));
        if let Some(attaches) = &mut self.attaches {
            let reacted_with = reaction.and_then(|_| {
                before.iter().copied().find(|present| {
                    *present != element
                        && catalog
                            .reactions()
                            .find(*present, element, &enabled)
                            .is_some()
                })
            });
            attaches.push(Attach {
                target,
                before: before.clone(),
                incoming: element,
                reacted_with,
                after: after.clone(),
            });
        }

        for gone in before.iter().filter(|element| !after.contains(element)) {
            self.emit_token(target, attach_token(*gone), 1, 0, Reason::EffectDamage);
        }

        for added in after.iter().filter(|element| !before.contains(element)) {
            self.emit_token(target, attach_token(*added), 0, 1, Reason::EffectDamage);
        }

        reaction
    }

    /// Each `AddShield` covering `target` on what is left.
    fn absorb(&mut self, catalog: &CardCatalog, target: CardGuid, amount: u32) -> Absorbed {
        let owner = self.owner(target);
        let mut left = amount;
        let mut actions = Vec::new();
        let mut details = Vec::new();
        for shield in self.shields(catalog, target) {
            let Modifier::AddShield {
                points,
                token,
                deduction_per_shield,
                limit_one_times,
                min_damage_limit,
                ignore_shield_cost,
            } = shield.modifier
            else {
                continue;
            };

            let card = shield.card;
            let below = left == 0 || left < min_damage_limit;
            if below || deduction_per_shield == 0 || !self.in_play(card) {
                continue;
            }

            let held = self.cards[&card].tokens.get(&token).copied().unwrap_or(0);
            let held = u32::try_from(held).unwrap_or(0);
            let usable = match limit_one_times {
                0 => held,
                limit => held.min(limit),
            };

            if usable == 0 {
                continue;
            }

            let taken = left.min(usable.saturating_mul(deduction_per_shield));
            left -= taken;
            self.stats[owner.index()].shield_absorbed += taken;
            details.push(DamageDetail { card: Some(card), skill: shield.skill });
            if ignore_shield_cost {
                continue;
            }

            let after = held - taken.div_ceil(deduction_per_shield);
            let after_token = i32::try_from(after).expect("came from an i32");
            actions.extend(self.set_token(catalog, card, token, after_token, Reason::Effect));
            let spent = after == 0 && points.is_some() && self.in_play(card);
            if spent && self.prepared_skill(catalog, card).is_none() {
                actions.extend(self.leave_play(catalog, card, Reason::EffectDamage));
            }
        }

        Absorbed { left, actions, shields: details }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::GcgCardType;

    use super::*;
    use crate::catalog::SkillTag;
    use crate::ids::{CardId, Controller};
    use crate::ops::Operation;
    use crate::script::{Place, Side, Target, Value};
    use crate::state::Zone;
    use crate::testing::{T0, TestCatalog, create, give_omni, in_main, msgs, run, with_card};
    use crate::view::output::Msg;

    const ADD: u32 = 900_001;
    const DOUBLE: u32 = 900_002;
    const TRIPLE: u32 = 900_003;
    const LESSEN: u32 = 900_004;
    const LESSEN_TOO: u32 = 900_005;
    const HALVE: u32 = 900_006;
    const GUARD: u32 = 900_007;
    const INFUSE: u32 = 900_008;
    /// Its usages as shield, one a hit.
    const ONCE: u32 = 900_009;
    /// `ONCE` on a hit of at least 3.
    const LEAST_THREE: u32 = 900_010;
    /// `ONCE` that spends nothing.
    const FREE: u32 = 900_011;
    /// A combat status with 2 shield points.
    const WALL: u32 = 900_012;
    /// A summon with 1 `SHIELD` usage, 2 damage a point, one point a hit.
    const BUNNY: u32 = 900_013;
    /// Stonehide: 3 usages as shield, one a hit, one more when it decreased a Geo hit.
    const STONE: u32 = 900_014;
    /// `HALVE` that takes no usage.
    const HALVE_KEEPING: u32 = 900_015;
    const ON_ACTIVE: Place = Place::Status { on: Target::Active };

    /// One status per id above, each holding its one modifier and two usages.
    fn modifiers(catalog: TestCatalog) -> CardCatalog {
        let cards = [
            (ADD, r#"{"type": "DamageRevise", "delta": 1}"#),
            (DOUBLE, r#"{"type": "DamageMultiply", "factor": 2}"#),
            (TRIPLE, r#"{"type": "DamageMultiply", "factor": 3}"#),
            (LESSEN, r#"{"type": "BeingHitDamageRevise", "delta": -1}"#),
            (
                LESSEN_TOO,
                r#"{"type": "BeingHitDamageRevise", "delta": -1}"#,
            ),
            (HALVE, r#"{"type": "BeingHitDamageReduceToHalf"}"#),
            (
                HALVE_KEEPING,
                r#"{"type": "BeingHitDamageReduceToHalf", "keep_usage": true}"#,
            ),
            (GUARD, r#"{"type": "AddShield", "points": 2}"#),
            (
                INFUSE,
                r#"{"type": "AttachPhysicDamageToElement", "element": "Pyro"}"#,
            ),
            (
                ONCE,
                r#"{"type": "AddShield", "token": 8, "limit_one_times": 1}"#,
            ),
            (
                LEAST_THREE,
                r#"{"type": "AddShield", "token": 8, "limit_one_times": 1,
                    "min_damage_limit": 3}"#,
            ),
            (
                FREE,
                r#"{"type": "AddShield", "token": 8, "limit_one_times": 1,
                    "ignore_shield_cost": true}"#,
            ),
        ];
        let mut catalog = catalog;
        for (id, modifier) in cards {
            let body = format!(r#""modifiers": [{modifier}], "usage": {{"count": 2}}"#);
            catalog = with_card(catalog, id, GcgCardType::State, &body);
        }

        catalog.build()
    }

    /// `WALL` and `BUNNY` on top of `catalog`.
    fn shield_cards(catalog: TestCatalog) -> TestCatalog {
        let wall = r#""modifiers": [{"type": "AddShield", "points": 2}]"#;
        let bunny = r#""usage": {"count": 1, "token": 7}, "modifiers": [{"type": "AddShield",
            "deduction_per_shield": 2, "limit_one_times": 1}]"#;
        let catalog = with_card(catalog, WALL, GcgCardType::OnStage, wall);

        with_card(catalog, BUNNY, GcgCardType::Summon, bunny)
    }

    /// `STONE` on top of `catalog`.
    fn stonehide(catalog: TestCatalog) -> TestCatalog {
        let stone = r#""usage": {"count": 3},
            "modifiers": [{"type": "AddShield", "token": 8, "limit_one_times": 1}],
            "triggers": [{"point": "TakeDamage", "consume": 1, "then": [], "when": {"type": "All",
                "of": [{"type": "CurDamageElement", "of": [{"Of": "Geo"}]},
                    {"type": "DecreasedByThis"}]}}]"#;

        with_card(catalog, STONE, GcgCardType::State, stone)
    }

    /// Puts each status of `ids` on `owner`'s active character.
    fn statuses(
        duel: &mut Duel,
        catalog: &CardCatalog,
        owner: Controller,
        ids: &[u32],
    ) -> Vec<CardGuid> {
        ids.iter()
            .map(|id| create(duel, catalog, owner, *id, ON_ACTIVE))
            .collect()
    }

    /// HP `target`'s active character loses to `amount` of `element` from `from`'s active one.
    fn loss(
        duel: &mut Duel,
        catalog: &CardCatalog,
        from: Controller,
        target: Target,
        element: DamageElement,
        amount: i32,
    ) -> u32 {
        let struck = match target {
            Target::Active => duel.active(from).unwrap(),
            _ => duel.active(from.other()).unwrap(),
        };

        let before = duel.character(struck).unwrap().hp;
        let effect = Effect::Damage { element, amount: Value::Const(amount), target };
        let source = duel.active(from).unwrap();
        run(duel, catalog, source, effect);

        before - duel.character(struck).unwrap().hp
    }

    fn physical_hit(duel: &mut Duel, catalog: &CardCatalog, amount: i32) -> u32 {
        let physical = DamageElement::Physical;
        loss(
            duel,
            catalog,
            Controller::A,
            Target::OpponentActive,
            physical,
            amount,
        )
    }

    fn usages(duel: &Duel, owner: Controller, id: u32) -> i32 {
        let active = duel.active(owner).unwrap();
        let attachments = &duel.character(active).unwrap().attachments;
        let card = attachments
            .iter()
            .find(|card| duel.cards[*card].id == CardId(id))
            .expect("the status is on the active character");

        duel.cards[card].tokens[&TokenKey::LIFE]
    }

    fn hit(duel: &Duel, element: DamageElement, amount: u32) -> Damage {
        Damage {
            source: duel.active(Controller::A).unwrap(),
            target: duel.active(Controller::B).unwrap(),
            element,
            amount,
            skill: SkillId(1),
            from_seq: 0,
        }
    }

    fn reaction_bonus(catalog: TestCatalog) -> TestCatalog {
        catalog
            .skill(101, "Test_Reaction", SkillTag::Passive, &[], 0)
            .script(
                "Test_Reaction",
                r#"{"name": "Test_Reaction", "on_use": [{"type": "DamageRevise", "delta": 2}]}"#,
            )
    }

    fn cryo_aura(duel: &mut Duel, catalog: &CardCatalog, target: CardGuid) {
        let aura = &mut duel.character_mut(target).unwrap().aura;
        aura.apply(Element::Cryo, catalog.reactions(), &[101]);
    }

    #[test]
    fn a_converted_reaction_on_the_holders_opponent_runs_the_row_of_its_pair() {
        const VAPORIZE: u32 = 102;
        const LUNAR: u32 = 141;
        let body = format!(r#""modifiers": [{{"type": "ConvertReaction", "to": {LUNAR}}}]"#);
        let catalog = CardCatalog::for_tests()
            .reaction(LUNAR, Element::Hydro, Element::Pyro, LUNAR)
            .skill(LUNAR, "Effect_Damage_Physic_1", SkillTag::Passive, &[], 0);
        let catalog = with_card(catalog, ADD, GcgCardType::OnStage, &body).build();
        let mut duel = in_main(&catalog, [0, 0]);
        let combat = Place::CombatStatus { side: Side::Own };
        create(&mut duel, &catalog, Controller::A, ADD, combat);
        let own = duel.active(Controller::A).unwrap();
        let foe = duel.active(Controller::B).unwrap();
        for character in [own, foe] {
            let aura = &mut duel.character_mut(character).unwrap().aura;
            aura.keep(Element::Pyro);
        }

        let on_foe = duel.react(&catalog, foe, Element::Hydro);
        let on_own = duel.react(&catalog, own, Element::Hydro);

        assert_eq!(on_foe.map(|reaction| reaction.id), Some(LUNAR));
        assert_eq!(on_own.map(|reaction| reaction.id), Some(VAPORIZE));
    }

    #[test]
    fn a_hit_sends_the_hp_change_before_its_skill_result() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let target = duel.active(Controller::B).unwrap();

        let attack = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        let packs = duel.apply(&catalog, Controller::A, attack, T0).unwrap();

        let all = msgs(&packs);
        let hp = all.iter().position(|msg| {
            **msg
                == Msg::TokenChange {
                    card: target,
                    token: TokenKey::HP,
                    before: 10,
                    after: 8,
                    reason: Reason::EffectDamage,
                }
        });

        let result = all
            .iter()
            .position(|msg| matches!(msg, Msg::SkillResult { .. }));
        assert!(hp.is_some() && hp < result, "{all:?}");
    }

    #[test]
    fn piercing_damage_skips_shields_and_reactions() {
        let catalog = modifiers(CardCatalog::for_tests());
        let mut duel = in_main(&catalog, [0, 0]);
        let target = duel.active(Controller::B).unwrap();
        cryo_aura(&mut duel, &catalog, target);
        let guard = statuses(&mut duel, &catalog, Controller::B, &[GUARD])[0];

        let triggered = duel.deal(&catalog, hit(&duel, DamageElement::Piercing, 3));

        let reacted = |action: &Action| matches!(action, Action::UseSkill { .. });
        assert!(!triggered.iter().any(reacted));
        assert_eq!(duel.character(target).unwrap().hp, 7);
        assert_eq!(
            duel.character(target).unwrap().aura.elements(),
            [Element::Cryo]
        );
        assert_eq!(duel.cards[&guard].tokens[&TokenKey::SHIELD], 2);
    }

    #[test]
    fn stacked_shields_act_in_board_order_each_on_what_the_one_before_left() {
        let catalog = modifiers(shield_cards(CardCatalog::for_tests()));
        let mut duel = in_main(&catalog, [0, 0]);
        let summon = Place::Summon { side: Side::Own };
        let bunny = create(&mut duel, &catalog, Controller::B, BUNNY, summon);
        let combat = Place::CombatStatus { side: Side::Own };
        let wall = create(&mut duel, &catalog, Controller::B, WALL, combat);
        let once = statuses(&mut duel, &catalog, Controller::B, &[ONCE])[0];
        duel.take_log();

        let lost = physical_hit(&mut duel, &catalog, 6);

        assert_eq!(lost, 6 - 1 - 2 - 2);
        assert_eq!(duel.stats[1].shield_absorbed, 1 + 2 + 2);
        let spent: Vec<(CardGuid, i32)> = msgs(&duel.take_log())
            .into_iter()
            .filter_map(|msg| match msg {
                Msg::TokenChange { card, token, after, .. } if *token != TokenKey::HP => {
                    Some((*card, *after))
                }
                _ => None,
            })
            .collect();
        assert_eq!(spent, [(once, 1), (wall, 0), (bunny, 0)]);
    }

    #[test]
    fn elemental_damage_applies_its_element_and_physical_does_not() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let target = duel.active(Controller::B).unwrap();

        duel.deal(&catalog, hit(&duel, DamageElement::Physical, 1));
        let after_physical = duel.character(target).unwrap().aura.clone();
        duel.deal(&catalog, hit(&duel, DamageElement::Of(Element::Hydro), 1));

        assert!(after_physical.is_empty());
        assert_eq!(
            duel.character(target).unwrap().aura.elements(),
            [Element::Hydro]
        );
    }

    #[test]
    fn a_reaction_skills_damage_revise_adds_to_the_hit_that_set_it_off() {
        let catalog = CardCatalog::for_tests()
            .skill(101, "Test_Reaction", SkillTag::Passive, &[], 0)
            .script(
                "Test_Reaction",
                r#"{"name": "Test_Reaction", "on_use": [{"type": "DamageRevise", "delta": 2}]}"#,
            )
            .build();
        let mut duel = in_main(&catalog, [2, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let target = duel.active(Controller::B).unwrap();
        cryo_aura(&mut duel, &catalog, target);

        let attack = Operation::Attack { skill: SkillId(13012), dice: vec![0, 1, 2] };
        let packs = duel.apply(&catalog, Controller::A, attack, T0).unwrap();

        let hits: Vec<(SkillId, u32)> = msgs(&packs)
            .into_iter()
            .filter_map(|msg| match msg {
                Msg::SkillResult { skill, damage, .. } => Some((*skill, *damage)),
                _ => None,
            })
            .collect();
        assert_eq!(hits, [(SkillId(13012), 5)]);
        assert_eq!(duel.character(target).unwrap().hp, 5);
    }

    #[test]
    fn a_reaction_opens_after_the_hit_that_set_it_off_and_wraps_its_own_hit() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [2, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let target = duel.active(Controller::B).unwrap();
        cryo_aura(&mut duel, &catalog, target);

        let attack = Operation::Attack { skill: SkillId(13012), dice: vec![0, 1, 2] };
        let packs = duel.apply(&catalog, Controller::A, attack, T0).unwrap();

        let all = msgs(&packs);
        let position = |wanted: &dyn Fn(&Msg) -> bool| {
            all.iter()
                .position(|msg| wanted(msg))
                .expect("every ordered message is sent")
        };

        let hit = position(
            &|msg| matches!(msg, Msg::SkillResult { skill, .. } if *skill == SkillId(13012)),
        );
        let begin = position(&|msg| matches!(msg, Msg::ReactionBegin { .. }));
        let reaction_hit = position(
            &|msg| matches!(msg, Msg::SkillResult { skill, .. } if *skill == SkillId(101)),
        );
        let end = position(&|msg| matches!(msg, Msg::ReactionEnd { .. }));
        assert!(hit < begin, "{all:?}");
        assert!(begin < reaction_hit, "{all:?}");
        assert!(reaction_hit < end, "{all:?}");
    }

    #[test]
    fn a_reaction_runs_the_reaction_skill_named_by_the_matrix() {
        let catalog = CardCatalog::for_tests()
            .skill(101, "Effect_Damage_Physic_1", SkillTag::Passive, &[], 0)
            .build();
        let mut duel = in_main(&catalog, [2, 0]);
        give_omni(&mut duel, Controller::A, 8);
        let target = duel.active(Controller::B).unwrap();
        cryo_aura(&mut duel, &catalog, target);

        let attack = Operation::Attack { skill: SkillId(13012), dice: vec![0, 1, 2] };
        let packs = duel.apply(&catalog, Controller::A, attack, T0).unwrap();

        let all = msgs(&packs);
        assert!(all.contains(&&Msg::ReactionBegin { card: target, skill: SkillId(101) }));
        assert!(all.contains(&&Msg::ReactionEnd { skill: SkillId(101) }));
        let results: Vec<(SkillId, u32, u32, u32)> = all
            .iter()
            .filter_map(|msg| match msg {
                Msg::SkillResult { skill, damage, seq, from_seq, .. } => {
                    Some((*skill, *damage, *seq, *from_seq))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            results,
            [(SkillId(13012), 3, 1, 0), (SkillId(101), 1, 2, 1)]
        );
        assert_eq!(duel.character(target).unwrap().hp, 6);
        assert!(duel.character(target).unwrap().aura.is_empty());
        assert_eq!(duel.stats[0].reactions, 1);
    }

    #[test]
    fn the_damage_events_carry_the_reaction_the_hit_set_off() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let target = duel.active(Controller::B).unwrap();
        cryo_aura(&mut duel, &catalog, target);
        let damage_events = |actions: Vec<Action>| -> Vec<(TriggerPoint, Option<SkillId>)> {
            let mut events = Vec::new();
            for action in actions {
                if let Action::Fire(event) = action
                    && matches!(
                        event.point,
                        TriggerPoint::DealDamage | TriggerPoint::TakeDamage
                    )
                {
                    events.push((event.point, event.reaction));
                }
            }

            events
        };

        let pyro = hit(&duel, DamageElement::Of(Element::Pyro), 1);
        let melt = damage_events(duel.deal(&catalog, pyro));
        let physical = hit(&duel, DamageElement::Physical, 1);
        let plain = damage_events(duel.deal(&catalog, physical));

        let reacted = Some(SkillId(101));
        assert_eq!(
            melt,
            [
                (TriggerPoint::DealDamage, reacted),
                (TriggerPoint::TakeDamage, reacted)
            ]
        );
        assert_eq!(
            plain,
            [
                (TriggerPoint::DealDamage, None),
                (TriggerPoint::TakeDamage, None)
            ]
        );
    }

    #[test]
    fn the_target_sides_being_hit_revise_joins_the_flat_sum_before_the_multiply() {
        let catalog = modifiers(CardCatalog::for_tests());
        let mut duel = in_main(&catalog, [0, 0]);
        statuses(&mut duel, &catalog, Controller::A, &[ADD, DOUBLE]);
        statuses(&mut duel, &catalog, Controller::B, &[LESSEN]);

        let lost = physical_hit(&mut duel, &catalog, 2);

        assert_eq!(lost, (2 + 1 - 1) * 2);
    }

    #[test]
    fn a_reactions_bonus_joins_the_flat_sum_before_the_multiply() {
        let catalog = modifiers(reaction_bonus(CardCatalog::for_tests()));
        let mut duel = in_main(&catalog, [0, 0]);
        let target = duel.active(Controller::B).unwrap();
        cryo_aura(&mut duel, &catalog, target);
        statuses(&mut duel, &catalog, Controller::A, &[DOUBLE]);
        statuses(&mut duel, &catalog, Controller::B, &[LESSEN]);

        let pyro = DamageElement::Of(Element::Pyro);
        let lost = loss(
            &mut duel,
            &catalog,
            Controller::A,
            Target::OpponentActive,
            pyro,
            1,
        );

        assert_eq!(lost, (1 + 2 - 1) * 2);
    }

    #[test]
    fn multiply_factors_add_up_before_they_multiply() {
        let catalog = modifiers(CardCatalog::for_tests());
        let mut duel = in_main(&catalog, [0, 0]);
        statuses(&mut duel, &catalog, Controller::A, &[DOUBLE, TRIPLE]);

        let lost = physical_hit(&mut duel, &catalog, 1);

        assert_eq!(lost, 2 + 3);
    }

    #[test]
    fn halving_follows_the_multiply_and_counts_with_the_shields_points_as_absorbed() {
        let catalog = modifiers(CardCatalog::for_tests());
        let mut duel = in_main(&catalog, [0, 0]);
        statuses(&mut duel, &catalog, Controller::A, &[DOUBLE]);
        statuses(&mut duel, &catalog, Controller::B, &[HALVE, GUARD]);

        let lost = physical_hit(&mut duel, &catalog, 3);

        assert_eq!(lost, 1);
        assert_eq!(duel.stats[1].shield_absorbed, 3 + 2);
    }

    #[test]
    fn a_halving_keeping_its_usage_spends_none() {
        let catalog = modifiers(CardCatalog::for_tests());
        let mut duel = in_main(&catalog, [0, 0]);
        statuses(&mut duel, &catalog, Controller::B, &[HALVE, HALVE_KEEPING]);

        let lost = physical_hit(&mut duel, &catalog, 4);

        assert_eq!(lost, 1);
        assert_eq!(usages(&duel, Controller::B, HALVE), 1);
        assert_eq!(usages(&duel, Controller::B, HALVE_KEEPING), 2);
    }

    #[test]
    fn every_being_hit_revise_that_holds_acts_even_once_the_hit_is_at_zero() {
        let catalog = modifiers(CardCatalog::for_tests());
        let mut duel = in_main(&catalog, [0, 0]);
        statuses(&mut duel, &catalog, Controller::B, &[LESSEN, LESSEN_TOO]);

        let lost = physical_hit(&mut duel, &catalog, 1);

        assert_eq!(lost, 0);
        assert_eq!(usages(&duel, Controller::B, LESSEN), 1);
        assert_eq!(usages(&duel, Controller::B, LESSEN_TOO), 1);
    }

    #[test]
    fn a_hit_on_its_own_side_takes_no_being_hit_revise_or_halving() {
        let catalog = modifiers(CardCatalog::for_tests());
        let mut duel = in_main(&catalog, [0, 0]);
        statuses(&mut duel, &catalog, Controller::B, &[LESSEN, HALVE]);

        let physical = DamageElement::Physical;
        let lost = loss(
            &mut duel,
            &catalog,
            Controller::B,
            Target::Active,
            physical,
            3,
        );

        assert_eq!(lost, 3);
        assert_eq!(usages(&duel, Controller::B, LESSEN), 2);
    }

    #[test]
    fn a_shield_gives_up_its_points_as_an_effect() {
        let catalog = modifiers(CardCatalog::for_tests());
        let mut duel = in_main(&catalog, [0, 0]);
        statuses(&mut duel, &catalog, Controller::B, &[GUARD]);
        duel.take_log();

        physical_hit(&mut duel, &catalog, 1);

        let reasons: Vec<Reason> = msgs(&duel.take_log())
            .into_iter()
            .filter_map(|msg| match msg {
                Msg::TokenChange { token, reason, .. } if *token == TokenKey::SHIELD => {
                    Some(*reason)
                }
                _ => None,
            })
            .collect();
        assert_eq!(reasons, [Reason::Effect]);
    }

    #[test]
    fn a_hits_result_lists_the_skills_that_changed_it_in_the_order_they_applied() {
        let catalog = modifiers(reaction_bonus(CardCatalog::for_tests()));
        let mut duel = in_main(&catalog, [0, 0]);
        let target = duel.active(Controller::B).unwrap();
        cryo_aura(&mut duel, &catalog, target);
        let attacker = statuses(&mut duel, &catalog, Controller::A, &[DOUBLE, ADD, INFUSE]);
        let defender = statuses(&mut duel, &catalog, Controller::B, &[GUARD, HALVE, LESSEN]);
        duel.take_log();

        physical_hit(&mut duel, &catalog, 2);

        let details = msgs(&duel.take_log())
            .into_iter()
            .find_map(|msg| match msg {
                Msg::SkillResult { details, .. } => Some(details.clone()),
                _ => None,
            })
            .expect("the hit sends its result");
        let on =
            |card: CardGuid, id: u32| DamageDetail { card: Some(card), skill: SkillId(id * 10) };
        let melt = DamageDetail { card: None, skill: SkillId(101) };
        let expected = [
            on(attacker[2], INFUSE),
            on(attacker[1], ADD),
            on(defender[2], LESSEN),
            melt,
            on(attacker[0], DOUBLE),
            on(defender[1], HALVE),
            on(defender[0], GUARD),
        ];
        assert_eq!(details, expected);
    }

    #[test]
    fn a_shield_takes_what_the_multiply_and_halving_left() {
        let catalog = modifiers(CardCatalog::for_tests());
        let mut duel = in_main(&catalog, [0, 0]);
        statuses(&mut duel, &catalog, Controller::A, &[DOUBLE]);
        statuses(&mut duel, &catalog, Controller::B, &[HALVE, ONCE]);

        let lost = physical_hit(&mut duel, &catalog, 3);

        assert_eq!(lost, 3 * 2 / 2 - 1);
        assert_eq!(usages(&duel, Controller::B, ONCE), 1);
    }

    #[test]
    fn a_hit_already_at_zero_spends_no_shield() {
        let catalog = modifiers(CardCatalog::for_tests());
        let mut duel = in_main(&catalog, [0, 0]);
        statuses(&mut duel, &catalog, Controller::B, &[LESSEN, ONCE]);

        let first = physical_hit(&mut duel, &catalog, 1);
        let kept = usages(&duel, Controller::B, ONCE);
        let second = physical_hit(&mut duel, &catalog, 2);

        assert_eq!((first, kept), (0, 2));
        assert_eq!(second, 0);
        assert_eq!(usages(&duel, Controller::B, ONCE), 1);
    }

    #[test]
    fn a_hit_left_below_the_minimum_passes_the_shield_untouched() {
        let catalog = modifiers(CardCatalog::for_tests());
        let mut duel = in_main(&catalog, [0, 0]);
        statuses(&mut duel, &catalog, Controller::B, &[LEAST_THREE]);

        let small = physical_hit(&mut duel, &catalog, 2);
        let kept = usages(&duel, Controller::B, LEAST_THREE);
        let big = physical_hit(&mut duel, &catalog, 3);

        assert_eq!((small, kept), (2, 2));
        assert_eq!(big, 2);
        assert_eq!(usages(&duel, Controller::B, LEAST_THREE), 1);
    }

    #[test]
    fn a_shield_of_two_per_point_spends_a_whole_point_on_one_damage_and_stays_on_its_summon() {
        let catalog = modifiers(shield_cards(CardCatalog::for_tests()));
        let mut duel = in_main(&catalog, [0, 0]);
        let summon = Place::Summon { side: Side::Own };
        let bunny = create(&mut duel, &catalog, Controller::B, BUNNY, summon);

        let lost = physical_hit(&mut duel, &catalog, 1);

        assert_eq!(lost, 0);
        assert_eq!(duel.cards[&bunny].tokens[&TokenKey::SHIELD], 0);
        assert_eq!(duel.cards[&bunny].zone, Zone::Summon);
    }

    #[test]
    fn a_shield_ignoring_its_cost_takes_its_share_and_spends_nothing() {
        let catalog = modifiers(CardCatalog::for_tests());
        let mut duel = in_main(&catalog, [0, 0]);
        statuses(&mut duel, &catalog, Controller::B, &[FREE]);

        let first = physical_hit(&mut duel, &catalog, 2);
        let second = physical_hit(&mut duel, &catalog, 2);

        assert_eq!((first, second), (1, 1));
        assert_eq!(usages(&duel, Controller::B, FREE), 2);
    }

    #[test]
    fn a_take_damage_trigger_hears_whether_this_cards_shield_took_some_of_the_hit() {
        let catalog = modifiers(stonehide(CardCatalog::for_tests()));
        let mut duel = in_main(&catalog, [0, 0]);
        statuses(&mut duel, &catalog, Controller::B, &[LESSEN, STONE]);
        let geo = DamageElement::Of(Element::Geo);
        let opponent = Target::OpponentActive;

        let zero = loss(&mut duel, &catalog, Controller::A, opponent, geo, 1);
        let kept = usages(&duel, Controller::B, STONE);
        let lessened = loss(&mut duel, &catalog, Controller::A, opponent, geo, 3);

        assert_eq!((zero, kept), (0, 3));
        assert_eq!(lessened, 3 - 1 - 1);
        assert_eq!(usages(&duel, Controller::B, STONE), 3 - 2);
    }

    #[test]
    fn a_shield_counting_usages_leaves_with_its_last_one() {
        let catalog = modifiers(CardCatalog::for_tests());
        let mut duel = in_main(&catalog, [0, 0]);
        let once = statuses(&mut duel, &catalog, Controller::B, &[ONCE])[0];

        let lost = [1, 1].map(|amount| physical_hit(&mut duel, &catalog, amount));

        assert_eq!(lost, [0, 0]);
        assert_eq!(duel.cards[&once].zone, Zone::Removed);
    }
}
