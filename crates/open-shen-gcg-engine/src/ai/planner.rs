use std::collections::BTreeMap;

use super::plans::{CostCounts, signed};
use super::{PhaseKind, Tick};
use crate::catalog::{CardCatalog, SkillDef, SkillTag};
use crate::dice::Cost;
use crate::ids::{CardGuid, Controller, SkillId};
use crate::setup::PveRule;
use crate::state::Duel;

/// Added to a skill's priority per element die it costs, as every official rule does.
const ELEMENT_PRIORITY: i32 = 3;
/// Added per matching die it costs.
const MATCHING_PRIORITY: i32 = 2;
/// Added per skill its character already plans.
const REPEAT_PRIORITY: i32 = -1000;
/// Added per living character ahead of its own.
const ORDER_PRIORITY: i32 = -100;
/// Added per planned skill of the same tag.
const SHARED_TAG_PRIORITY: i32 = -20;

/// The skills each character plans for the round, first planned first.
type Plan = BTreeMap<CardGuid, Vec<SkillId>>;

/// What a monster side plans with, apart from the real dice it rolls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct VirtualDice {
    element: u32,
    any: u32,
}

impl VirtualDice {
    pub(crate) fn of_round(rule: &PveRule, round: u32) -> Self {
        Self {
            element: rule.element_dice.at(round),
            any: rule.any_dice.at(round),
        }
    }

    /// The dice left after `cost`, or `None` when short.
    fn pay(self, cost: &CostCounts) -> Option<Self> {
        let elements: u32 = cost.elements.values().sum();
        let any = self.any.min(cost.unaligned + cost.matching);
        let rest = elements + cost.unaligned + cost.matching - any;

        Some(Self {
            element: self.element.checked_sub(rest)?,
            any: self.any - any,
        })
    }

    /// The dice once `cost`, paid out of `round_dice`, comes back.
    ///
    /// Any dice were spent first, so they come back up to what the round had.
    pub(crate) fn refund(self, cost: Option<&Cost>, round_dice: Self) -> Self {
        let cost = CostCounts::of(cost);
        let elements: u32 = cost.elements.values().sum();
        let flexible = cost.unaligned + cost.matching;
        let any = flexible.min(round_dice.any.saturating_sub(self.any));

        Self {
            element: self.element + elements + flexible - any,
            any: self.any + any,
        }
    }
}

/// Spends `dice` on the skills of `newcomers` until none is affordable.
pub(crate) fn plan_skills(
    duel: &Duel,
    catalog: &CardCatalog,
    who: Controller,
    rule: &PveRule,
    newcomers: &[CardGuid],
    dice: &mut VirtualDice,
) -> Plan {
    let tick = Tick::new(duel, catalog, who, PhaseKind::Action);
    let mut plan = Plan::new();
    while let Some(next) = tick.next_skill(rule, newcomers, *dice, &plan) {
        *dice = next.dice_left;
        plan.entry(next.character).or_default().push(next.skill);
    }

    plan
}

struct NextSkill {
    character: CardGuid,
    skill: SkillId,
    dice_left: VirtualDice,
    priority: i32,
}

impl Tick<'_> {
    /// The affordable skill of the highest priority, where the first of a tie wins.
    fn next_skill(
        &self,
        rule: &PveRule,
        newcomers: &[CardGuid],
        dice: VirtualDice,
        plan: &Plan,
    ) -> Option<NextSkill> {
        let mut best: Option<NextSkill> = None;
        let living = self.duel.living_from_active(self.who);
        for (order, character) in living.into_iter().enumerate() {
            let planned = plan.get(&character).map_or(&[][..], Vec::as_slice);
            let max = self.catalog.max_intentions(self.duel.cards[&character].id);
            let used = self.duel.skills_used(character);
            if !newcomers.contains(&character) || used + planned.len() >= max {
                continue;
            }

            let position = signed(order)
                .saturating_mul(ORDER_PRIORITY)
                .saturating_add(signed(planned.len()).saturating_mul(REPEAT_PRIORITY));
            let planned_energy = self.energy_of(planned);

            for (def, cost) in self.direct_skills(character) {
                let cost = CostCounts::of(Some(cost));
                let affordable = self.has_energy(character, planned_energy + cost.energy)
                    && !self.held_back_by_cards(def.id);
                // A skill free of dice would never use the plan up.
                let paid = dice.pay(&cost).filter(|left| affordable && *left != dice);
                let Some(dice_left) = paid else {
                    continue;
                };

                let priority = position
                    .saturating_add(cost_priority(rule, &cost))
                    .saturating_add(self.shared_tag_priority(def, plan));
                if best.as_ref().is_none_or(|best| priority > best.priority) {
                    best = Some(NextSkill { character, skill: def.id, dice_left, priority });
                }
            }
        }

        best
    }

    fn energy_of(&self, skills: &[SkillId]) -> u32 {
        let defs = skills.iter().filter_map(|skill| self.catalog.skill(*skill));

        defs.map(|def| CostCounts::of(def.cost.as_ref()).energy)
            .sum()
    }

    /// Bursts are exempt, so two characters with full energy both plan theirs.
    fn shared_tag_priority(&self, def: &SkillDef, plan: &Plan) -> i32 {
        if def.tag == Some(SkillTag::Burst) {
            return 0;
        }

        let planned = plan.values().flatten();
        let defs = planned.filter_map(|skill| self.catalog.skill(*skill));
        let shared = defs.filter(|planned| planned.tag == def.tag).count();

        signed(shared).saturating_mul(SHARED_TAG_PRIORITY)
    }
}

fn cost_priority(rule: &PveRule, cost: &CostCounts) -> i32 {
    let elements: u32 = cost.elements.values().sum();
    let parts = [
        (elements, ELEMENT_PRIORITY),
        (cost.matching, MATCHING_PRIORITY),
        (cost.unaligned, rule.unaligned_priority),
        (cost.energy, rule.energy_priority),
    ];

    parts.into_iter().fold(0, |priority: i32, (count, per)| {
        priority.saturating_add(per.saturating_mul(signed(count)))
    })
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{GcgCardType, GcgSkillAiRow};

    use super::*;
    use crate::dice::{CostItem, CostKind, Element};
    use crate::script::{Place, Target};
    use crate::setup::DiceCurve;
    use crate::state::Life;
    use crate::testing::{create, setup, started, to_main, with_card};

    const BLOCK: u32 = 900_001;
    const SHIELD: u32 = 900_002;
    const BIG_POOL: DiceCurve = DiceCurve { first: 20, growth: 0, growth_max: 0 };

    fn monster_duel(catalog: &CardCatalog) -> Duel {
        let mut duel = started(catalog, setup(), 1);
        to_main(catalog, &mut duel, [0, 0]);

        duel
    }

    /// B's plan for `round`, by slot.
    fn plan(duel: &Duel, catalog: &CardCatalog, rule: PveRule, round: u32) -> Vec<Vec<u32>> {
        let living = duel.living_from_active(Controller::B);
        let mut dice = VirtualDice::of_round(&rule, round);
        let plan = plan_skills(duel, catalog, Controller::B, &rule, &living, &mut dice);

        let characters = &duel.field(Controller::B).characters;
        let skills = characters
            .iter()
            .map(|card| plan.get(card).cloned().unwrap_or_default());

        skills
            .map(|skills| skills.into_iter().map(|skill| skill.0).collect())
            .collect()
    }

    fn fill_energy(duel: &mut Duel, slots: &[usize]) {
        for slot in slots {
            let character = duel.field(Controller::B).characters[*slot];
            duel.character_mut(character).unwrap().energy = 2;
        }
    }

    #[test]
    fn virtual_dice_grow_each_round_up_to_their_cap() {
        let rule = PveRule::default();

        let element = [1, 2, 3, 4, 5, 9].map(|round| VirtualDice::of_round(&rule, round).element);

        assert_eq!(element, [4, 5, 6, 7, 7, 7]);
    }

    #[test]
    fn refunded_costs_restore_the_rounds_dice_whichever_dice_paid_them() {
        let normal = Cost(vec![
            CostItem { kind: CostKind::Element(Element::Cryo), count: 1 },
            CostItem { kind: CostKind::Unaligned, count: 2 },
        ]);
        let round_dice = VirtualDice::of_round(&PveRule::default(), 1);
        let counts = CostCounts::of(Some(&normal));
        let spent = round_dice.pay(&counts).unwrap().pay(&counts).unwrap();

        let one_back = spent.refund(Some(&normal), round_dice);
        let both_back = one_back.refund(Some(&normal), round_dice);

        assert_eq!(spent, VirtualDice { element: 0, any: 0 });
        assert_eq!(one_back, VirtualDice { element: 1, any: 2 });
        assert_eq!(both_back, round_dice);
    }

    #[test]
    fn the_first_character_plans_its_skill_and_the_next_what_is_left_pays() {
        let catalog = CardCatalog::for_tests().build();
        let duel = monster_duel(&catalog);

        let plan = plan(&duel, &catalog, PveRule::default(), 1);

        assert_eq!(plan, [vec![11012], vec![12011], vec![]]);
    }

    #[test]
    fn a_second_character_prefers_a_skill_of_another_tag() {
        let catalog = CardCatalog::for_tests().build();
        let duel = monster_duel(&catalog);

        let plan = plan(&duel, &catalog, PveRule::default(), 4);

        assert_eq!(plan, [vec![11012], vec![12011], vec![13012]]);
    }

    #[test]
    fn two_characters_with_full_energy_both_plan_their_bursts() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = monster_duel(&catalog);
        fill_energy(&mut duel, &[0, 1]);

        let plan = plan(&duel, &catalog, PveRule::default(), 3);

        assert_eq!(plan, [vec![11013], vec![12013], vec![]]);
    }

    #[test]
    fn energy_is_planned_once() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = monster_duel(&catalog);
        fill_energy(&mut duel, &[0]);
        let rule = PveRule { element_dice: BIG_POOL, ..PveRule::default() };

        let plan = plan(&duel, &catalog, rule, 1);

        assert_eq!(plan[0], [11013, 11012]);
    }

    #[test]
    fn a_rule_that_marks_energy_down_plans_no_burst_over_a_skill() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = monster_duel(&catalog);
        fill_energy(&mut duel, &[0]);
        let rule = PveRule { energy_priority: -1000, ..PveRule::default() };

        let plan = plan(&duel, &catalog, rule, 1);

        assert_eq!(plan[0], [11012]);
    }

    #[test]
    fn a_character_plans_no_more_skills_than_its_row_allows() {
        let catalog = CardCatalog::for_tests().max_intentions(1101, 1).build();
        let duel = monster_duel(&catalog);
        let rule = PveRule { element_dice: BIG_POOL, ..PveRule::default() };

        let plan = plan(&duel, &catalog, rule, 1);

        let lengths: Vec<usize> = plan.iter().map(Vec::len).collect();
        assert_eq!(lengths, [1, 2, 2]);
    }

    #[test]
    fn a_row_of_no_skills_sets_no_limit() {
        let catalog = CardCatalog::for_tests().max_intentions(1101, 0).build();
        let duel = monster_duel(&catalog);
        let rule = PveRule { element_dice: BIG_POOL, ..PveRule::default() };

        let plan = plan(&duel, &catalog, rule, 1);

        let lengths: Vec<usize> = plan.iter().map(Vec::len).collect();
        assert_eq!(lengths, [3, 2, 2]);
    }

    #[test]
    fn the_plan_starts_with_the_character_on_stage() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = monster_duel(&catalog);
        duel.fields[Controller::B.index()].active = Some(2);

        let plan = plan(&duel, &catalog, PveRule::default(), 1);

        assert_eq!(plan, [vec![11011], vec![], vec![13012]]);
    }

    #[test]
    fn a_defeated_character_plans_nothing_and_the_last_one_plans_twice() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = monster_duel(&catalog);
        for slot in [0, 2] {
            let character = duel.field(Controller::B).characters[slot];
            duel.character_mut(character).unwrap().life = Life::Defeated;
        }

        let plan = plan(&duel, &catalog, PveRule::default(), 1);

        assert_eq!(plan, [vec![], vec![12012, 12011], vec![]]);
    }

    #[test]
    fn a_character_that_cannot_attack_leaves_its_dice_to_the_others() {
        let catalog = with_card(CardCatalog::for_tests(), BLOCK, GcgCardType::State, "")
            .tags(BLOCK, &["GCG_TAG_FORBIDDEN_ATTACK"])
            .build();
        let mut duel = monster_duel(&catalog);
        let on_active = Place::Status { on: Target::Active };
        create(&mut duel, &catalog, Controller::B, BLOCK, on_active);

        let plan = plan(&duel, &catalog, PveRule::default(), 1);

        assert_eq!(plan, [vec![], vec![12012], vec![13011]]);
    }

    #[test]
    fn a_skill_whose_blocking_card_is_in_play_is_not_planned() {
        let held_back = GcgSkillAiRow {
            skill_id: 11012,
            blocking_card_ids: vec![SHIELD],
            blocking_card_count: 1,
            ..GcgSkillAiRow::default()
        };
        let catalog = with_card(CardCatalog::for_tests(), SHIELD, GcgCardType::State, "")
            .skill_ai(held_back)
            .build();
        let mut duel = monster_duel(&catalog);
        let on_active = Place::Status { on: Target::Active };
        create(&mut duel, &catalog, Controller::B, SHIELD, on_active);

        let plan = plan(&duel, &catalog, PveRule::default(), 1);

        assert_eq!(plan, [vec![11011], vec![12012], vec![]]);
    }
}
