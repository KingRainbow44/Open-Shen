use crate::catalog::CardCatalog;
use crate::damage::{Damage, DamageElement};
use crate::dice::{Cost, CostItem, CostKind, DieFace};
use crate::ids::{CardGuid, Controller, SkillId};
use crate::script::{CostDelta, Modifier, ReviseScope, TriggerPoint};
use crate::state::{Duel, Zone};
use crate::trigger::{Event, ScriptCtx};

/// Official `on_stage_change_cost_dice`.
const SWITCH_DICE: u8 = 1;

/// A modifier in play: the card holding it and the skill whose script declares it.
#[derive(Clone, Debug)]
struct Held {
    card: CardGuid,
    skill: SkillId,
    modifier: Modifier,
}

/// A revised cost and the cards whose modifiers changed it, each to give up one usage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Revised {
    pub(crate) cost: Cost,
    pub(crate) used: Vec<CardGuid>,
}

impl Duel {
    /// Every modifier of `side`'s cards in play, in board order.
    fn held(&self, catalog: &CardCatalog, side: Controller) -> Vec<Held> {
        let mut held = Vec::new();
        for card in self.board(catalog, side) {
            if self.owner(card) != side {
                continue;
            }
            for skill in self.scripted_skills(catalog, card) {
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

    /// Physical damage turned elemental by cards covering the source.
    pub(crate) fn convert_element(
        &self,
        catalog: &CardCatalog,
        damage: &mut Damage,
    ) -> Vec<CardGuid> {
        if damage.element != DamageElement::Physical {
            return Vec::new();
        }
        let side = self.owner(damage.source);
        for held in self.held(catalog, side) {
            if let Modifier::AttachPhysicDamageToElement { element } = held.modifier
                && self.covers(held.card, damage.source)
            {
                damage.element = DamageElement::Of(element);
                return vec![held.card];
            }
        }

        Vec::new()
    }

    /// `DamageRevise` of cards covering the source, then the target's being-hit modifiers.
    pub(crate) fn revise_damage(
        &self,
        catalog: &CardCatalog,
        damage: &mut Damage,
    ) -> Vec<CardGuid> {
        let mut used = Vec::new();
        let source_side = self.owner(damage.source);
        let event = Event {
            character: Some(damage.source),
            skill: Some(damage.skill),
            element: Some(damage.element),
            target: Some(damage.target),
            ..Event::at(TriggerPoint::DealDamage, source_side)
        };
        for held in self.held(catalog, source_side) {
            let Modifier::DamageRevise { delta, when, scope } = &held.modifier else {
                continue;
            };
            let ctx = self.ctx(&held, event.clone());
            let covered = match scope {
                ReviseScope::Covered => self.covers(held.card, damage.source),
                ReviseScope::OwnSide => true,
            };
            if !covered || !self.holds(catalog, &ctx, when) {
                continue;
            }
            let delta = self.value(catalog, &ctx, *delta);
            damage.amount = damage.amount.saturating_add_signed(delta);
            used.push(held.card);
        }

        let target_side = self.owner(damage.target);
        let mut halves = Vec::new();
        for held in self.held(catalog, target_side) {
            if !self.covers(held.card, damage.target) || damage.amount == 0 {
                continue;
            }
            match &held.modifier {
                Modifier::BeingHitDamageRevise { delta, when } => {
                    let ctx = self.ctx(&held, event.clone());
                    if !self.holds(catalog, &ctx, when) {
                        continue;
                    }
                    let delta = self.value(catalog, &ctx, *delta);
                    damage.amount = damage.amount.saturating_add_signed(delta);
                    used.push(held.card);
                }
                Modifier::BeingHitDamageReduceToHalf => halves.push(held.card),
                _ => {}
            }
        }
        for card in halves {
            if damage.amount == 0 {
                break;
            }
            damage.amount = damage.amount.div_ceil(2);
            used.push(card);
        }

        used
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

        self.revise_cost(catalog, who, cost, |duel, held| match &held.modifier {
            Modifier::SkillUseCostRevise { delta, when } => {
                let ctx = duel.ctx(held, event.clone());
                let applies = duel.covers(held.card, character) && duel.holds(catalog, &ctx, when);
                applies.then_some(*delta)
            }
            _ => None,
        })
    }

    /// The cost of playing `card` after `PlayCardCostRevise`.
    pub(crate) fn card_cost(
        &self,
        catalog: &CardCatalog,
        who: Controller,
        card: CardGuid,
        cost: &Cost,
    ) -> Revised {
        let event = Event {
            card: Some(card),
            ..Event::at(TriggerPoint::AfterPlayCard, who)
        };

        self.revise_cost(catalog, who, cost, |duel, held| match &held.modifier {
            Modifier::PlayCardCostRevise { delta, when } => {
                let ctx = duel.ctx(held, event.clone());
                duel.holds(catalog, &ctx, when).then_some(*delta)
            }
            _ => None,
        })
    }

    /// A switch's cost after `ChangeCharacterReviseCost`, and whether a modifier makes it fast.
    pub(crate) fn switch_cost(&self, catalog: &CardCatalog, who: Controller) -> (Revised, bool) {
        let base = Cost(vec![CostItem {
            kind: CostKind::Unaligned,
            count: SWITCH_DICE,
        }]);
        let mut revised = self.revise_cost(catalog, who, &base, |_, held| match held.modifier {
            Modifier::ChangeCharacterReviseCost { delta } => Some(delta),
            _ => None,
        });
        let quick = self
            .held(catalog, who)
            .iter()
            .find(|held| held.modifier == Modifier::ChangeCharacterSetQuick)
            .map(|held| held.card);
        if let Some(card) = quick {
            revised.used.push(card);
        }

        (revised, quick.is_some())
    }

    fn revise_cost(
        &self,
        catalog: &CardCatalog,
        who: Controller,
        cost: &Cost,
        delta_of: impl Fn(&Self, &Held) -> Option<CostDelta>,
    ) -> Revised {
        let mut revised = Revised {
            cost: cost.clone(),
            used: Vec::new(),
        };
        for held in self.held(catalog, who) {
            let Some(delta) = delta_of(self, &held) else {
                continue;
            };
            let next = apply_delta(&revised.cost, delta);
            if next != revised.cost {
                revised.cost = next;
                revised.used.push(held.card);
            }
        }

        revised
    }

    /// One fixed face per `FixRerollDice` of `side`, for its Dice phase roll.
    pub(crate) fn fixed_faces(&self, catalog: &CardCatalog, side: Controller) -> Vec<DieFace> {
        self.held(catalog, side)
            .into_iter()
            .filter_map(|held| match held.modifier {
                Modifier::FixRerollDice { face } => Some(face),
                _ => None,
            })
            .collect()
    }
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
            None => items.push(CostItem {
                kind: CostKind::Unaligned,
                count: added,
            }),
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

#[cfg(test)]
mod tests {
    use open_shen_resources::GcgCardType;

    use super::*;
    use crate::dice::Element;
    use crate::error::OpError;
    use crate::ids::{CardId, TokenKey};
    use crate::ops::Operation;
    use crate::phase::Awaiting;
    use crate::script::{Effect, Place, Side, Target, Value};
    use crate::testing::{T0, TestCatalog, create, give_omni, in_main, pass_round, run, with_card};

    const CARD: u32 = 900_001;
    const ON_CHARACTER: Place = Place::Status {
        on: Target::Character,
    };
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
        let normal = Operation::Attack {
            skill: SkillId(11011),
            dice: vec![0, 1, 2],
        };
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
        let standby = Place::Status {
            on: Target::Standby,
        };
        create(&mut duel, &catalog, Controller::A, CARD, standby);

        let normal = Operation::Attack {
            skill: SkillId(11011),
            dice: vec![0, 1, 2],
        };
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

        let normal = Operation::Attack {
            skill: SkillId(11011),
            dice: vec![0, 1],
        };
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
}
