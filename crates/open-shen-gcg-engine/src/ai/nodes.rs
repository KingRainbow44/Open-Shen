use std::cmp::Reverse;
use std::collections::BTreeMap;

use serde::Deserialize;

use super::plans::{CostCounts, DiceCounts, OMNI, Plan, PlanRevise, dice_counts, has_any, signed};
use super::{Tick, take_one};
use crate::catalog::SkillTag;
use crate::dice::DieFace;
use crate::ids::{CardGuid, CardId};
use crate::ops::Operation;
use crate::script::CardTag;

/// One official `card_ai/actions` node with its `BTAction*Config` block.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub enum AiAction {
    Redraw,
    RerollDice,
    SelectOnstage,
    ReserveDiceByRole,
    SortAndExecPlan,
    DoPass,
    GenCandidateOnstageCharacter(CandidateParams),
    GenCharacterAttackPlan(SkillPlanParams),
    GenPlayCardPlan(CardPlanParams),
    GenChangeCharacter(ChangeParams),
    GenChangeToCanAttackCharacter(SkillPlanParams),
    GenRebootPlan(RebootParams),
    ReserveDiceByHand(HandDiceParams),
    ReserveHandCardByTag(HandCardParams),
}

/// Official `OnstageCharacterPriorReviseType`.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum OnstageRevise {
    /// Omni dice plus dice of the character's element.
    AvailableCost,
    RestHp,
    ProtectedPrior,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct CandidateParams {
    pub base: i32,
    pub revise: BTreeMap<OnstageRevise, i32>,
}

/// Attack plans and switch-to-attack plans; an empty tag list allows every skill.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct SkillPlanParams {
    pub skill_tags: Vec<SkillTag>,
    pub base: i32,
    pub revise: BTreeMap<PlanRevise, i32>,
    /// Skills used this round past which no plan is made; 0 is no limit.
    pub max_skills_per_round: u32,
}

/// Untargeted hand cards; an empty tag list allows every card.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct CardPlanParams {
    pub tags: Vec<CardTag>,
    /// Plays this round of any tag the card carries past which it is skipped; 0 is no limit.
    pub max_times_per_round: u32,
    pub base: i32,
    pub revise: BTreeMap<PlanRevise, i32>,
    pub per_character_die: i32,
    pub per_omni_die: i32,
}

/// Official `BehaviorConfigSortType` for a plain switch; no sort makes no plan, as official `INIT`.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum ChangeSort {
    MaxHp,
    ProtectedPrior,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct ChangeParams {
    pub sort: Option<ChangeSort>,
    /// Leaves the active character out of the targets.
    pub must_change: bool,
    pub base: i32,
    pub revise: BTreeMap<PlanRevise, i32>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct RebootParams {
    /// 0 is no limit.
    pub max_per_round: u32,
    pub exclude_tags: Vec<CardTag>,
    pub min_dice: usize,
    pub base: i32,
    pub revise: BTreeMap<PlanRevise, i32>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum HandSort {
    #[default]
    FetchedOrder,
    TotalCost,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct HandDiceParams {
    /// 0 is no limit.
    pub max_cards: u32,
    pub sort: HandSort,
    pub descending: bool,
}

/// Cards kept on redraw; an empty tag list allows every card.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct HandCardParams {
    pub tags: Vec<CardTag>,
    /// 0 is no limit.
    pub max_cards: u32,
    pub revise: BTreeMap<PlanRevise, i32>,
    pub allow_repeat: bool,
}

/// Official `CandidateOnstageCharacterInfo`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Candidate {
    pub(super) character: CardGuid,
    pub(super) priority: i32,
}

/// A payable hand card as official `calReserveDiceMap` ranks it.
struct HandCard {
    card: CardGuid,
    order: u32,
    total: u32,
}

/// Official `tryUsePayCardCost`: exact element dice, then the first face covering a matching cost.
fn reserve_card_dice(cost: &CostCounts, dice: &mut DiceCounts) -> Option<DiceCounts> {
    let mut left = dice.clone();
    let mut reserved = DiceCounts::new();
    for (element, need) in &cost.elements {
        let side = DieFace::Of(*element).wire();
        let held = left.get_mut(&side).filter(|held| **held >= *need)?;
        *held -= need;
        *reserved.entry(side).or_default() += need;
    }
    if cost.matching > 0 {
        let (side, held) = left.iter_mut().find(|(_, held)| **held >= cost.matching)?;
        *held -= cost.matching;
        *reserved.entry(*side).or_default() += cost.matching;
    }

    *dice = left;
    Some(reserved)
}

fn add_counts<K: Ord + Copy>(into: &mut BTreeMap<K, u32>, from: &BTreeMap<K, u32>) {
    for (key, count) in from {
        *into.entry(*key).or_default() += count;
    }
}

impl Tick<'_> {
    pub(super) fn act(&mut self, action: &AiAction) {
        match action {
            AiAction::Redraw => self.redraw(),
            AiAction::RerollDice => self.reroll(),
            AiAction::SelectOnstage => self.select_onstage(),
            AiAction::ReserveDiceByRole => self.reserve_dice_by_role(),
            AiAction::SortAndExecPlan => self.sort_and_exec(),
            AiAction::DoPass => {
                let op = self.duel.default_operation(self.who);
                self.choose(op);
            }
            AiAction::GenCandidateOnstageCharacter(params) => self.gen_candidates(params),
            AiAction::GenCharacterAttackPlan(params) => self.add_plans(Self::attack_plans, params),
            AiAction::GenPlayCardPlan(params) => self.add_plans(Self::card_plans, params),
            AiAction::GenChangeCharacter(params) => self.add_plans(Self::change_plans, params),
            AiAction::GenChangeToCanAttackCharacter(params) => {
                self.add_plans(Self::switch_to_attack_plans, params);
            }
            AiAction::GenRebootPlan(params) => self.add_plans(Self::tune_plans, params),
            AiAction::ReserveDiceByHand(params) => self.reserve_dice_by_hand(params),
            AiAction::ReserveHandCardByTag(params) => self.reserve_hand_cards(params),
        }
    }

    fn add_plans<P>(&mut self, generate: fn(&Self, &P) -> Vec<Plan>, params: &P) {
        let plans = generate(self, params);
        self.board.plans.extend(plans);
    }

    /// Official `ActionRedraw`: every hand card the pool does not hold is redrawn.
    fn redraw(&mut self) {
        let mut pool = std::mem::take(&mut self.board.reserved_cards);
        let cards = self
            .field()
            .hand
            .iter()
            .copied()
            .filter(|card| !take_one(&mut pool, &self.duel.cards[card].id))
            .collect();

        self.choose(Operation::Redraw { cards });
    }

    /// Official `ActionRerollDice`: every die the pool does not hold is rerolled.
    fn reroll(&mut self) {
        let mut pool = std::mem::take(&mut self.board.reserved_dice);
        let dice = (0..)
            .zip(self.field().dice.faces())
            .filter(|(_, face)| !take_one(&mut pool, &face.wire()))
            .map(|(index, _)| index)
            .collect();

        self.choose(Operation::Reroll { dice });
    }

    /// Official `ActionSelectOnstage`: the first candidate of the highest priority.
    fn select_onstage(&mut self) {
        let candidates = std::mem::take(&mut self.board.candidates);
        // `max_by_key` keeps the last maximum, official `std::max_element` the first.
        let Some(best) = candidates
            .iter()
            .rev()
            .max_by_key(|candidate| candidate.priority)
        else {
            return;
        };

        self.choose(Operation::SelectOnStage {
            character: best.character,
            dice: Vec::new(),
        });
    }

    /// Official `ActionGenCandidateOnstageCharacter`, over living characters with an element.
    fn gen_candidates(&mut self, params: &CandidateParams) {
        let dice = dice_counts(self.field().dice.faces());
        let held = |side: u32| dice.get(&side).copied().unwrap_or(0);
        for character in &self.field().characters {
            if !self.alive(*character) {
                continue;
            }
            let Some(element) = self.duel.character_element(*character) else {
                continue;
            };
            let hp = self.duel.character(*character).map_or(0, |state| state.hp);
            let available = held(OMNI) + held(DieFace::Of(element).wire());

            let mut priority = params.base;
            for (kind, per) in &params.revise {
                let value = match kind {
                    OnstageRevise::AvailableCost => signed(available),
                    OnstageRevise::RestHp => signed(hp),
                    OnstageRevise::ProtectedPrior => signed(self.protected_priority(*character)),
                };
                priority = priority.saturating_add(per.saturating_mul(value));
            }
            self.board.candidates.push(Candidate {
                character: *character,
                priority,
            });
        }
    }

    /// Official `ActionReserveDiceByRole`: Omni and every living character's element.
    fn reserve_dice_by_role(&mut self) {
        let living = self.living_sides();
        let kept = self
            .field()
            .dice
            .faces()
            .iter()
            .map(|face| face.wire())
            .filter(|side| *side == OMNI || living.contains(side));

        for side in kept {
            *self.board.reserved_dice.entry(side).or_default() += 1;
        }
    }

    /// Official `ActionReserveHandCardByTag`, priced by the printed cost.
    fn reserve_hand_cards(&mut self, params: &HandCardParams) {
        let mut candidates: Vec<(i32, CardId)> = Vec::new();
        for card in &self.field().hand {
            if params.tags.is_empty() || has_any(self.card_tags(*card), &params.tags) {
                let priority = self.printed_cost(*card).priority(&params.revise);
                candidates.push((priority, self.duel.cards[card].id));
            }
        }
        candidates.sort_by_key(|(priority, _)| Reverse(*priority));

        let mut reserved: BTreeMap<CardId, u32> = BTreeMap::new();
        let mut count = 0;
        for (_, id) in candidates {
            if !params.allow_repeat && reserved.contains_key(&id) {
                continue;
            }
            *reserved.entry(id).or_default() += 1;
            count += 1;
            if params.max_cards != 0 && count >= params.max_cards {
                break;
            }
        }

        add_counts(&mut self.board.reserved_cards, &reserved);
    }

    /// Official `ActionReserveDiceByHand`: keeps the best payable card's dice until none is left.
    fn reserve_dice_by_hand(&mut self, params: &HandDiceParams) {
        let mut dice = dice_counts(self.field().dice.faces());
        let mut hand: Vec<(u32, CardGuid)> = (0..).zip(self.field().hand.iter().copied()).collect();
        let mut reserved = DiceCounts::new();
        let mut kept = 0;
        while let Some(best) = self.best_payable(&hand, &dice, params) {
            hand.retain(|(_, card)| *card != best);
            let cost = self.printed_cost(best);
            if let Some(paid) = reserve_card_dice(&cost, &mut dice) {
                add_counts(&mut reserved, &paid);
            }
            kept += 1;
            if params.max_cards != 0 && kept >= params.max_cards {
                break;
            }
        }

        add_counts(&mut self.board.reserved_dice, &reserved);
    }

    fn best_payable(
        &self,
        hand: &[(u32, CardGuid)],
        dice: &DiceCounts,
        params: &HandDiceParams,
    ) -> Option<CardGuid> {
        let mut payable = Vec::new();
        for (order, card) in hand {
            let cost = self.printed_cost(*card);
            if reserve_card_dice(&cost, &mut dice.clone()).is_some() {
                payable.push(HandCard {
                    card: *card,
                    order: *order,
                    total: cost.total(),
                });
            }
        }
        payable.sort_by(|first, second| {
            let ordering = match params.sort {
                HandSort::FetchedOrder => first.order.cmp(&second.order),
                HandSort::TotalCost => first.total.cmp(&second.total),
            };
            if params.descending {
                ordering.reverse()
            } else {
                ordering
            }
        });

        payable.first().map(|best| best.card)
    }

    /// Official `ActionSortAndExecPlan`: only the top plan is tried, else the default operation.
    pub(super) fn sort_and_exec(&mut self) {
        let mut plans = std::mem::take(&mut self.board.plans);
        plans.sort_by_key(|plan| Reverse(plan.priority));

        let faces = self.field().dice.faces();
        let op = plans.first().and_then(|plan| plan.operation(faces));
        let op = op.unwrap_or_else(|| self.duel.default_operation(self.who));
        self.choose(op);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::GcgCardType;

    use super::*;
    use crate::ai::PhaseKind;
    use crate::catalog::CardCatalog;
    use crate::dice::{CostKind, Dice, Element};
    use crate::ids::Controller;
    use crate::state::Duel;
    use crate::testing::{T0, in_main, set_hp, setup, started};

    fn hand_ids(duel: &Duel, who: Controller) -> Vec<CardId> {
        let hand = &duel.field(who).hand;

        hand.iter().map(|card| duel.cards[card].id).collect()
    }

    #[test]
    fn an_empty_card_pool_redraws_the_whole_hand() {
        let catalog = CardCatalog::for_tests().build();
        let duel = started(&catalog, setup(), 1);
        let mut tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Draw);

        tick.act(&AiAction::Redraw);

        let cards = duel.field(Controller::A).hand.clone();
        assert_eq!(tick.board.chosen, Some(Operation::Redraw { cards }));
    }

    #[test]
    fn reserved_cards_stay_in_hand_on_redraw() {
        let catalog = CardCatalog::for_tests().build();
        let duel = started(&catalog, setup(), 1);
        let hand = duel.field(Controller::A).hand.clone();
        let kept = hand_ids(&duel, Controller::A)[0];
        let mut tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Draw);
        tick.board.reserved_cards.insert(kept, 1);

        tick.act(&AiAction::Redraw);

        let redrawn = hand[1..].to_vec();
        assert_eq!(
            tick.board.chosen,
            Some(Operation::Redraw { cards: redrawn })
        );
    }

    #[test]
    fn dice_reserved_by_role_keep_omni_and_living_elements() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let faces = vec![
            DieFace::Omni,
            DieFace::Of(Element::Geo),
            DieFace::Of(Element::Cryo),
            DieFace::Of(Element::Pyro),
            DieFace::Of(Element::Pyro),
        ];
        duel.fields[Controller::A.index()].dice = Dice::new(faces);
        let pyro = duel.field(Controller::A).characters[2];
        set_hp(&mut duel, pyro, 0);
        let mut tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Reroll);

        tick.act(&AiAction::ReserveDiceByRole);
        tick.act(&AiAction::RerollDice);

        let rerolled = Operation::Reroll {
            dice: vec![1, 3, 4],
        };
        assert_eq!(tick.board.chosen, Some(rerolled));
    }

    #[test]
    fn dice_reserved_by_hand_follow_the_cheapest_payable_card() {
        let (three, two) = (CardId(330_200), CardId(330_201));
        let catalog = CardCatalog::for_tests()
            .card(three.0, GcgCardType::Event, &[(CostKind::Matching, 3)], &[])
            .card(two.0, GcgCardType::Event, &[(CostKind::Matching, 2)], &[])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let (hydro, geo) = (DieFace::Of(Element::Hydro), DieFace::Of(Element::Geo));
        let field = &mut duel.fields[Controller::A.index()];
        field.dice = Dice::new(vec![hydro, geo, hydro, geo, hydro]);
        field.hand.truncate(2);
        let hand = field.hand.clone();
        duel.cards.get_mut(&hand[0]).unwrap().id = three;
        duel.cards.get_mut(&hand[1]).unwrap().id = two;
        let mut tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Reroll);
        let params = HandDiceParams {
            sort: HandSort::TotalCost,
            ..HandDiceParams::default()
        };

        tick.act(&AiAction::ReserveDiceByHand(params));
        tick.act(&AiAction::RerollDice);

        // The two-dice card keeps two Hydro, which leaves no face for the three-dice card.
        let rerolled = Operation::Reroll {
            dice: vec![1, 3, 4],
        };
        assert_eq!(tick.board.chosen, Some(rerolled));
    }

    #[test]
    fn the_candidate_with_the_highest_priority_goes_on_stage() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, setup(), 1);
        for controller in Controller::ALL {
            let op = Operation::Redraw { cards: Vec::new() };
            duel.apply(&catalog, controller, op, T0).unwrap();
        }
        let characters = duel.field(Controller::A).characters.clone();
        set_hp(&mut duel, characters[0], 4);
        set_hp(&mut duel, characters[2], 4);
        let mut tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::ChangeOnstage);
        let params = CandidateParams {
            revise: BTreeMap::from([(OnstageRevise::RestHp, 1)]),
            ..CandidateParams::default()
        };

        tick.act(&AiAction::GenCandidateOnstageCharacter(params));
        tick.act(&AiAction::SelectOnstage);

        let hydro = Operation::SelectOnStage {
            character: characters[1],
            dice: Vec::new(),
        };
        assert_eq!(tick.board.chosen, Some(hydro));
    }

    #[test]
    fn the_onstage_choice_prefers_the_decks_most_protected_character() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, setup(), 1);
        for controller in Controller::ALL {
            let op = Operation::Redraw { cards: Vec::new() };
            duel.apply(&catalog, controller, op, T0).unwrap();
        }
        let characters = duel.field(Controller::A).characters.clone();
        let protected = BTreeMap::from([(CardId(1201), 1), (CardId(1301), 2)]);
        let mut tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::ChangeOnstage);
        tick.protected = &protected;
        let params = CandidateParams {
            revise: BTreeMap::from([(OnstageRevise::ProtectedPrior, 100)]),
            ..CandidateParams::default()
        };

        tick.act(&AiAction::GenCandidateOnstageCharacter(params));
        tick.act(&AiAction::SelectOnstage);

        let pyro = Operation::SelectOnStage {
            character: characters[2],
            dice: Vec::new(),
        };
        assert_eq!(tick.board.chosen, Some(pyro));
    }
}
