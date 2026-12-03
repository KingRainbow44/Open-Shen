use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use super::nodes::{CardPlanParams, ChangeParams, ChangeSort, RebootParams, SkillPlanParams};
use super::{Tick, take_one};
use crate::catalog::{CardKind, SkillRun, SkillTag};
use crate::dice::{Cost, CostKind, DieFace, Element};
use crate::effect::SUPPORTS_MAX;
use crate::ids::{CardGuid, CardId, SkillId};
use crate::ops::Operation;
use crate::script::CardTag;
use crate::state::{CardState, Life, Zone};

pub(super) const OMNI: u32 = DieFace::Omni.wire();

/// Dice per `GCGDiceSideType`, so iteration runs Cryo to Anemo, then Omni, as official maps do.
pub(super) type DiceCounts = BTreeMap<u32, u32>;

/// Official `ActionPlanPriorReviseType`: each multiplies its cost count into a plan's priority.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlanRevise {
    /// Element dice of any element.
    Specify,
    /// Energy.
    Recharge,
    Same,
    CostVoid,
}

/// A cost as official `std::map<GCGCostType, uint32_t>`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct CostCounts {
    pub(super) elements: BTreeMap<Element, u32>,
    pub(super) matching: u32,
    pub(super) unaligned: u32,
    pub(super) energy: u32,
    pub(super) legend: u32,
}

impl CostCounts {
    pub(super) fn of(cost: Option<&Cost>) -> Self {
        let mut counts = Self::default();
        for item in cost.map(|cost| cost.0.as_slice()).unwrap_or_default() {
            let count = u32::from(item.count);
            match item.kind {
                CostKind::Element(element) => *counts.elements.entry(element).or_default() += count,
                CostKind::Matching => counts.matching += count,
                CostKind::Unaligned => counts.unaligned += count,
                CostKind::Energy => counts.energy += count,
                CostKind::Legend => counts.legend += count,
                CostKind::SpecialEnergy | CostKind::SkirkSpecialEnergy => {}
            }
        }
        counts.elements.retain(|_, count| *count > 0);

        counts
    }

    pub(super) fn unaligned(count: u32) -> Self {
        Self {
            unaligned: count,
            ..Self::default()
        }
    }

    pub(super) fn total(&self) -> u32 {
        let dice: u32 = self.elements.values().sum();

        dice + self.matching + self.unaligned + self.energy + self.legend
    }

    /// Official `calculatePriority`: each revise times its cost count, 0 for a free cost.
    pub(super) fn priority(&self, revise: &BTreeMap<PlanRevise, i32>) -> i32 {
        if self.total() == 0 {
            return 0;
        }

        let mut priority = 0i32;
        for (kind, per) in revise {
            let count = match kind {
                PlanRevise::Specify => self.elements.values().sum(),
                PlanRevise::Recharge => self.energy,
                PlanRevise::Same => self.matching,
                PlanRevise::CostVoid => self.unaligned,
            };
            priority = priority.saturating_add(per.saturating_mul(signed(count)));
        }

        priority
    }

    /// Official `payPlan`: element costs, then matching, then unaligned; `None` when short.
    pub(super) fn pay(&self, dice: &DiceCounts, living: &BTreeSet<u32>) -> Option<DiceCounts> {
        let mut payer = Payer::new(dice.clone(), living.clone());
        let paid = self
            .elements
            .iter()
            .all(|(element, need)| payer.element(DieFace::Of(*element).wire(), *need))
            && (self.matching == 0 || payer.matching(self.matching))
            && (self.unaligned == 0 || payer.unaligned(self.unaligned));

        paid.then_some(payer.chosen)
    }
}

/// Which element set a die belongs to; official `tryPayDiceWithFilter` weighs unused ones higher.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    Living,
    Unused,
}

#[derive(Clone, Copy, Debug)]
struct Alternative {
    side: u32,
    owner: Owner,
    count: u32,
}

/// Dice left and dice chosen while one cost is paid.
struct Payer {
    dice: DiceCounts,
    chosen: DiceCounts,
    living: BTreeSet<u32>,
    unused: BTreeSet<u32>,
}

impl Payer {
    fn new(dice: DiceCounts, living: BTreeSet<u32>) -> Self {
        let unused = Element::ALL
            .into_iter()
            .map(|element| DieFace::Of(element).wire())
            .filter(|side| !living.contains(side))
            .collect();

        Self {
            dice,
            chosen: DiceCounts::new(),
            living,
            unused,
        }
    }

    fn count(&self, side: u32) -> u32 {
        self.dice.get(&side).copied().unwrap_or(0)
    }

    /// Official `useAndChooseDice`; a face used up leaves the map.
    fn take(&mut self, side: u32, count: u32) -> bool {
        let left = self.count(side);
        if left < count {
            return false;
        }

        match left - count {
            0 => self.dice.remove(&side),
            rest => self.dice.insert(side, rest),
        };
        *self.chosen.entry(side).or_default() += count;

        true
    }

    /// Official `tryPaySpecifyDice`: the element's own dice, then Omni.
    fn element(&mut self, side: u32, need: u32) -> bool {
        let mut need = need;
        for face in [side, OMNI] {
            let used = self.count(face).min(need);
            if used > 0 {
                self.take(face, used);
                need -= used;
            }
        }

        need == 0
    }

    /// Official `GCG_COST_DICE_SAME`: the face that covers it, else the biggest face plus Omni.
    fn matching(&mut self, need: u32) -> bool {
        let alternatives = self.alternatives();
        let full = alternatives
            .iter()
            .filter(|alternative| alternative.count >= need)
            .min_by_key(|alternative| (Reverse(alternative.owner), alternative.count));
        if let Some(full) = full {
            return self.take(full.side, need);
        }

        let Some(best) = alternatives
            .iter()
            .min_by_key(|alternative| (Reverse(alternative.count), Reverse(alternative.owner)))
        else {
            return false;
        };
        let rest = need - best.count;

        self.count(OMNI) >= rest && self.take(best.side, best.count) && self.take(OMNI, rest)
    }

    /// Every element face left, unused elements first, each set in side order.
    fn alternatives(&self) -> Vec<Alternative> {
        let unused = self.unused.iter().map(|side| (*side, Owner::Unused));
        let living = self.living.iter().map(|side| (*side, Owner::Living));

        unused
            .chain(living)
            .map(|(side, owner)| Alternative {
                side,
                owner,
                count: self.count(side),
            })
            .filter(|alternative| alternative.count > 0)
            .collect()
    }

    /// Official `GCG_COST_DICE_VOID`: unused, then living elements, smallest face first, then Omni.
    fn unaligned(&mut self, need: u32) -> bool {
        let mut need = need;
        for owner in [Owner::Unused, Owner::Living] {
            let mut faces: Vec<Alternative> = self
                .alternatives()
                .into_iter()
                .filter(|alternative| alternative.owner == owner)
                .collect();
            faces.sort_by_key(|alternative| alternative.count);
            for face in faces {
                let used = face.count.min(need);
                self.take(face.side, used);
                need -= used;
                if need == 0 {
                    return true;
                }
            }
        }

        self.take(OMNI, need)
    }
}

/// Official `calculatePayPriority`: per Omni die, and per die of a living character's element.
fn pay_priority(params: &CardPlanParams, living: &BTreeSet<u32>, chosen: &DiceCounts) -> i32 {
    let mut priority = 0i32;
    for (side, count) in chosen {
        let per = match *side {
            OMNI => params.per_omni_die,
            side if living.contains(&side) => params.per_character_die,
            _ => continue,
        };
        priority = priority.saturating_add(per.saturating_mul(signed(*count)));
    }

    priority
}

pub(super) fn signed(count: impl TryInto<i32>) -> i32 {
    count.try_into().unwrap_or(i32::MAX)
}

pub(super) fn dice_counts(faces: &[DieFace]) -> DiceCounts {
    let mut counts = DiceCounts::new();
    for face in faces {
        *counts.entry(face.wire()).or_default() += 1;
    }

    counts
}

/// Official `calSelectDiceSet`: the first dice of each chosen face, in display order.
pub(super) fn select(faces: &[DieFace], chosen: &DiceCounts) -> Option<Vec<u32>> {
    let mut left = chosen.clone();
    let selected: Vec<u32> = (0..)
        .zip(faces)
        .filter(|(_, face)| take_one(&mut left, &face.wire()))
        .map(|(index, _)| index)
        .collect();

    left.values().all(|count| *count == 0).then_some(selected)
}

/// Official `foreachFieldStageCard`'s zones.
fn on_table(card: &CardState) -> bool {
    matches!(
        card.zone,
        Zone::Character | Zone::Modify | Zone::Summon | Zone::Assist | Zone::OnStage
    )
}

pub(super) fn has_any(tags: &[CardTag], filter: &[CardTag]) -> bool {
    filter.iter().any(|tag| tags.contains(tag))
}

/// One candidate the plan manager may execute (official `ActionPlanBase`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Plan {
    pub(super) priority: i32,
    pub(super) action: PlanAction,
    pub(super) dice: DiceCounts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PlanAction {
    Attack {
        skill: SkillId,
    },
    PlayCard {
        card: CardGuid,
        targets: Vec<CardGuid>,
    },
    Switch {
        character: CardGuid,
    },
    Tune {
        card: CardGuid,
    },
}

impl Plan {
    /// Official `doPlan`; `None` when the chosen dice are not all there.
    pub(super) fn operation(&self, faces: &[DieFace]) -> Option<Operation> {
        let dice = select(faces, &self.dice)?;

        let op = match &self.action {
            PlanAction::Attack { skill } => Operation::Attack {
                skill: *skill,
                dice,
            },
            PlanAction::PlayCard { card, targets } => Operation::PlayCard {
                card: *card,
                dice,
                targets: targets.clone(),
                replace: None,
            },
            PlanAction::Switch { character } => Operation::SelectOnStage {
                character: *character,
                dice,
            },
            PlanAction::Tune { card } => Operation::Tune {
                card: *card,
                die: *dice.first()?,
            },
        };

        Some(op)
    }
}

/// A living character a plain switch may go to (official `InnerAlternativeCardInfo`).
struct SwitchTarget {
    character: CardGuid,
    hp: u32,
    cost: CostCounts,
    dice: DiceCounts,
}

impl<'a> Tick<'a> {
    /// Official `getCurCharacterExistDiceSideSet`: living characters' element sides.
    pub(super) fn living_sides(&self) -> BTreeSet<u32> {
        self.field()
            .characters
            .iter()
            .filter(|guid| self.alive(**guid))
            .filter_map(|guid| self.duel.character_element(*guid))
            .map(|element| DieFace::Of(element).wire())
            .collect()
    }

    pub(super) fn alive(&self, character: CardGuid) -> bool {
        self.duel.life(character) == Some(Life::Alive)
    }

    fn has_energy(&self, character: CardGuid, need: u32) -> bool {
        need == 0
            || self
                .duel
                .character(character)
                .is_some_and(|state| state.energy >= need)
    }

    /// Official `getAIDirectUseSkillTotalNum` against a node's per-round limit; 0 is none.
    fn skill_limit_reached(&self, limit: u32) -> bool {
        limit != 0 && self.field().round_vars.skills >= limit
    }

    /// Dice a switch to `to` costs now (official `getReviseOnStageChangeCostPreview`).
    fn switch_dice(&self, to: CardGuid) -> u32 {
        let (revised, _) = self.duel.switch_cost(self.catalog, self.who, Some(to));

        u32::try_from(revised.cost.dice_count()).unwrap_or(u32::MAX)
    }

    /// The card's printed cost, which official reserve and reboot pricing reads unrevised.
    pub(super) fn printed_cost(&self, card: CardGuid) -> CostCounts {
        let def = self.catalog.card(self.duel.cards[&card].id);

        CostCounts::of(def.and_then(|def| def.cost.as_ref()))
    }

    pub(super) fn card_tags(&self, card: CardGuid) -> &'a [CardTag] {
        let def = self.catalog.card(self.duel.cards[&card].id);

        def.map(|def| def.tags.as_slice()).unwrap_or_default()
    }

    /// The character's skills official `checkAICanUseSkill` allows, with their revised costs.
    fn usable_skills(&self, character: CardGuid, tags: &[SkillTag]) -> Vec<(SkillId, CostCounts)> {
        let id = self.duel.cards[&character].id;
        let Some(def) = self.catalog.character(id) else {
            return Vec::new();
        };
        if !self.duel.can_attack(self.catalog, character) {
            return Vec::new();
        }

        let mut skills = Vec::new();
        for skill in &def.skills {
            let Some(skill_def) = self.catalog.skill(*skill) else {
                continue;
            };
            let Some(cost) = &skill_def.cost else {
                continue;
            };
            let usable = skill_def.tag != Some(SkillTag::Passive)
                && skill_def.run != SkillRun::Unwritten
                && !skill_def.not_active
                && self.duel.may_use(self.catalog, character, *skill)
                && self.skill_ai_allows(*skill);
            let tagged = tags.is_empty() || skill_def.tag.is_some_and(|tag| tags.contains(&tag));
            if usable && tagged {
                let revised = self
                    .duel
                    .skill_cost(self.catalog, self.who, character, *skill, cost);
                skills.push((*skill, CostCounts::of(Some(&revised.cost))));
            }
        }

        skills
    }

    /// Official `createCurCharacterAttackPlan`.
    pub(super) fn attack_plans(&self, params: &SkillPlanParams) -> Vec<Plan> {
        let Some(active) = self.duel.active(self.who) else {
            return Vec::new();
        };
        if self.skill_limit_reached(params.max_skills_per_round) || !self.alive(active) {
            return Vec::new();
        }

        let living = self.living_sides();
        let dice = dice_counts(self.field().dice.faces());
        let mut plans = Vec::new();
        for (skill, cost) in self.usable_skills(active, &params.skill_tags) {
            if !self.has_energy(active, cost.energy) {
                continue;
            }
            let Some(chosen) = cost.pay(&dice, &living) else {
                continue;
            };
            plans.push(Plan {
                priority: params.base.saturating_add(cost.priority(&params.revise)),
                action: PlanAction::Attack { skill },
                dice: chosen,
            });
        }

        plans
    }

    /// Official `createChangeToCanAttackCharacterPlan`: a switch paid with a skill's dice in mind.
    pub(super) fn switch_to_attack_plans(&self, params: &SkillPlanParams) -> Vec<Plan> {
        let Some(active) = self.duel.active(self.who) else {
            return Vec::new();
        };
        if self.skill_limit_reached(params.max_skills_per_round) {
            return Vec::new();
        }

        let living = self.living_sides();
        let dice = dice_counts(self.field().dice.faces());
        let mut plans = Vec::new();
        for character in &self.field().characters {
            if *character == active || !self.alive(*character) {
                continue;
            }
            let switch_dice = self.switch_dice(*character);
            for (_, mut cost) in self.usable_skills(*character, &params.skill_tags) {
                if !self.has_energy(*character, cost.energy) {
                    continue;
                }
                cost.unaligned += switch_dice;
                if let Some(chosen) = self.switch_dice_for(&cost, switch_dice, &dice, &living) {
                    plans.push(Plan {
                        priority: params.base.saturating_add(cost.priority(&params.revise)),
                        action: PlanAction::Switch {
                            character: *character,
                        },
                        dice: chosen,
                    });
                }
            }
        }

        plans
    }

    /// The switch's own dice once `with_skill` is affordable; a free switch sends none.
    fn switch_dice_for(
        &self,
        with_skill: &CostCounts,
        switch_dice: u32,
        dice: &DiceCounts,
        living: &BTreeSet<u32>,
    ) -> Option<DiceCounts> {
        with_skill.pay(dice, living)?;
        if switch_dice == 0 {
            return Some(DiceCounts::new());
        }

        CostCounts::unaligned(switch_dice).pay(dice, living)
    }

    /// Official `createPlayCardPlan`.
    pub(super) fn card_plans(&self, params: &CardPlanParams) -> Vec<Plan> {
        let living = self.living_sides();
        let dice = dice_counts(self.field().dice.faces());
        let mut plans = Vec::new();
        for card in &self.field().hand {
            if !self.card_ai_allows(*card, params.max_times_per_round) {
                continue;
            }
            let Some((cost, targets)) = self.playable_cost(*card, &params.tags) else {
                continue;
            };
            let Some(chosen) = cost.pay(&dice, &living) else {
                continue;
            };
            let id = self.duel.cards[card].id;
            let fix = self.catalog.card_ai(id).map_or(0, |ai| ai.priority_fix);
            let priority = params
                .base
                .saturating_add(cost.priority(&params.revise))
                .saturating_add(fix)
                .saturating_add(pay_priority(params, &living, &chosen));
            plans.push(Plan {
                priority,
                action: PlanAction::PlayCard {
                    card: *card,
                    targets,
                },
                dice: chosen,
            });
        }

        plans
    }

    /// Official `createPlayCardPlan`'s tag round limit, `block_ai_card_id` and dice bounds.
    fn card_ai_allows(&self, card: CardGuid, max_times_per_round: u32) -> bool {
        let limited = max_times_per_round != 0
            && self
                .card_tags(card)
                .iter()
                .any(|tag| self.plays_with_tag(tag) >= max_times_per_round);
        if limited {
            return false;
        }
        let Some(ai) = self.catalog.card_ai(self.duel.cards[&card].id) else {
            return true;
        };

        let dice = self.field().dice.len();
        let blocked = ai.blocking.iter().any(|id| self.has_in_play(*id));
        !blocked && dice >= ai.min_dice && (ai.max_dice == 0 || dice <= ai.max_dice)
    }

    /// Official `getRoundPlayCardTimesWithCardTag`: this round's plays of every card with `tag`.
    fn plays_with_tag(&self, tag: &CardTag) -> u32 {
        let mut plays = 0;
        for (id, times) in &self.field().round_vars.played {
            if self
                .catalog
                .card(*id)
                .is_some_and(|def| def.tags.contains(tag))
            {
                plays += times;
            }
        }

        plays
    }

    /// Official `checkAICanUseSkill` and `checkSkillIntentionNeedBlock` on the skill's AI row.
    fn skill_ai_allows(&self, skill: SkillId) -> bool {
        let Some(ai) = self.catalog.skill_ai(skill) else {
            return true;
        };

        let summons = self.in_zone_count(|card| card.zone == Zone::Summon);
        let summoned_out = ai.blocking_summons != 0 && summons >= ai.blocking_summons;
        let blocking = self.in_zone_count(|card| on_table(card) && ai.blocking.contains(&card.id));
        let blocked = !ai.blocking.is_empty() && blocking >= ai.blocking_count;

        !summoned_out && !blocked
    }

    /// Own cards that `counts`, which official reads off the zones.
    fn in_zone_count(&self, counts: impl Fn(&CardState) -> bool) -> u32 {
        let cards = self.duel.cards.values();
        let own = cards.filter(|card| card.owner == self.who && counts(card));

        u32::try_from(own.count()).unwrap_or(u32::MAX)
    }

    /// Official `foreachFieldStageCard`: an own card of `id` on the table.
    fn has_in_play(&self, id: CardId) -> bool {
        self.in_zone_count(|card| on_table(card) && card.id == id) > 0
    }

    /// Official `getDeckCardProtectedPriority`; 0 for a character the deck row gives none.
    pub(super) fn protected_priority(&self, character: CardGuid) -> u32 {
        let id = self.duel.cards[&character].id;

        self.protected.get(&id).copied().unwrap_or(0)
    }

    /// A playable hand card carrying a `tags` tag: its revised cost and official target choice.
    fn playable_cost(
        &self,
        card: CardGuid,
        tags: &[CardTag],
    ) -> Option<(CostCounts, Vec<CardGuid>)> {
        let id = self.duel.cards[&card].id;
        let def = self.catalog.card(id)?;
        let cost = def.cost.as_ref().filter(|_| self.catalog.is_playable(id))?;
        if !tags.is_empty() && !has_any(&def.tags, tags) {
            return None;
        }
        let room = match def.kind {
            CardKind::Event | CardKind::Modify => true,
            CardKind::Assist => self.field().supports.len() < SUPPORTS_MAX,
            _ => false,
        };
        if !room {
            return None;
        }
        let targets = self.card_targets(card)?;
        if !self.duel.may_play(self.catalog, card, &targets) {
            return None;
        }

        let revised = self
            .duel
            .card_cost(self.catalog, self.who, card, None, cost);
        let cost = CostCounts::of(Some(&revised.cost));
        let legend_spent = cost.legend > 0 && self.field().used_legend;
        // Official pays energy from the first target, and refuses a card with none.
        let energy_held = cost.energy == 0
            || targets
                .first()
                .is_some_and(|target| self.has_energy(*target, cost.energy));

        (!legend_spent && energy_held).then_some((cost, targets))
    }

    /// Official `createRebootPlan`: tuning one die away with each hand card.
    pub(super) fn tune_plans(&self, params: &RebootParams) -> Vec<Plan> {
        let field = self.field();
        let limited = params.max_per_round != 0 && field.round_vars.tunes >= params.max_per_round;
        if limited || field.dice.len() < params.min_dice {
            return Vec::new();
        }

        let living = self.living_sides();
        let dice = dice_counts(field.dice.faces());
        let mut plans = Vec::new();
        for card in &field.hand {
            let untunable = self.duel.cards[card]
                .marks
                .contains_key(&crate::script::CardMark::Untunable);
            if untunable || has_any(self.card_tags(*card), &params.exclude_tags) {
                continue;
            }
            let Some(chosen) = CostCounts::unaligned(1).pay(&dice, &living) else {
                continue;
            };
            let printed = self.printed_cost(*card);
            plans.push(Plan {
                priority: params.base.saturating_add(printed.priority(&params.revise)),
                action: PlanAction::Tune { card: *card },
                dice: chosen,
            });
        }

        plans
    }

    /// Official `createChangeCharacterPlan`: one plain switch to the first of the sorted targets.
    pub(super) fn change_plans(&self, params: &ChangeParams) -> Vec<Plan> {
        let (Some(sort), Some(active)) = (params.sort, self.duel.active(self.who)) else {
            return Vec::new();
        };

        let mut targets = self.switch_targets(params.must_change.then_some(active));
        match sort {
            ChangeSort::MaxHp => targets.sort_by_key(|target| Reverse(target.hp)),
            ChangeSort::ProtectedPrior => {
                targets.sort_by_key(|target| self.protected_priority(target.character));
            }
        }

        let Some(first) = targets
            .into_iter()
            .next()
            .filter(|first| first.character != active)
        else {
            return Vec::new();
        };

        vec![Plan {
            priority: params
                .base
                .saturating_add(first.cost.priority(&params.revise)),
            action: PlanAction::Switch {
                character: first.character,
            },
            dice: first.dice,
        }]
    }

    fn switch_targets(&self, excluded: Option<CardGuid>) -> Vec<SwitchTarget> {
        let living = self.living_sides();
        let dice = dice_counts(self.field().dice.faces());
        let mut targets = Vec::new();
        for character in &self.field().characters {
            if Some(*character) == excluded || !self.alive(*character) {
                continue;
            }
            let cost = CostCounts::unaligned(self.switch_dice(*character));
            let Some(chosen) = cost.pay(&dice, &living) else {
                continue;
            };
            let hp = self.duel.character(*character).map_or(0, |state| state.hp);
            targets.push(SwitchTarget {
                character: *character,
                hp,
                cost,
                dice: chosen,
            });
        }

        targets
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        GcgCardAiRow, GcgCardType, GcgChooseCamp, GcgChooseCond, GcgChooseCondType, GcgChooseRow,
        GcgChooseSort, GcgChooseSortType, GcgSkillAiRow,
    };

    use super::*;
    use crate::ai::PhaseKind;
    use crate::catalog::CardCatalog;
    use crate::dice::Dice;
    use crate::ids::{Controller, TokenKey};
    use crate::script::{Place, Side, Target};
    use crate::state::Duel;
    use crate::testing::{T0, TestCatalog, create, in_main, set_hp, with_card};

    const FREE_SWITCH: u32 = 900_001;
    const BLOCKER: u32 = 900_002;
    const SUMMON: u32 = 900_003;
    /// The Cryo character's Elemental Skill.
    const CRYO_SKILL: u32 = 11012;

    fn side(element: Element) -> u32 {
        DieFace::Of(element).wire()
    }

    fn dice(counts: &[(u32, u32)]) -> DiceCounts {
        counts.iter().copied().collect()
    }

    fn living(elements: &[Element]) -> BTreeSet<u32> {
        elements.iter().map(|element| side(*element)).collect()
    }

    fn cost(items: &[(CostKind, u8)]) -> CostCounts {
        let items = items
            .iter()
            .map(|(kind, count)| crate::dice::CostItem {
                kind: *kind,
                count: *count,
            })
            .collect();

        CostCounts::of(Some(&Cost(items)))
    }

    #[test]
    fn an_element_cost_takes_own_element_dice_before_omni() {
        let pyro = side(Element::Pyro);
        let held = dice(&[(pyro, 1), (OMNI, 2)]);

        let chosen = cost(&[(CostKind::Element(Element::Pyro), 2)]).pay(&held, &living(&[]));

        assert_eq!(chosen, Some(dice(&[(pyro, 1), (OMNI, 1)])));
    }

    #[test]
    fn a_matching_cost_prefers_an_unused_element_with_the_fewest_dice() {
        let (cryo, hydro, pyro) = (
            side(Element::Cryo),
            side(Element::Hydro),
            side(Element::Pyro),
        );
        let held = dice(&[(cryo, 3), (hydro, 2), (pyro, 2)]);

        let chosen = cost(&[(CostKind::Matching, 2)]).pay(&held, &living(&[Element::Pyro]));

        assert_eq!(chosen, Some(dice(&[(hydro, 2)])));
    }

    #[test]
    fn a_matching_cost_without_a_full_face_tops_up_with_omni() {
        let (cryo, pyro) = (side(Element::Cryo), side(Element::Pyro));
        let held = dice(&[(cryo, 1), (pyro, 2), (OMNI, 1)]);

        let chosen = cost(&[(CostKind::Matching, 3)]).pay(&held, &living(&[Element::Pyro]));

        assert_eq!(chosen, Some(dice(&[(pyro, 2), (OMNI, 1)])));
    }

    #[test]
    fn an_unaligned_cost_spends_the_smallest_unused_element_first() {
        let (cryo, hydro, pyro) = (
            side(Element::Cryo),
            side(Element::Hydro),
            side(Element::Pyro),
        );
        let held = dice(&[(cryo, 2), (hydro, 1), (pyro, 1), (OMNI, 1)]);

        let chosen = cost(&[(CostKind::Unaligned, 2)]).pay(&held, &living(&[Element::Pyro]));

        assert_eq!(chosen, Some(dice(&[(cryo, 1), (hydro, 1)])));
    }

    #[test]
    fn priority_sums_each_revise_times_its_cost_count() {
        let revise = BTreeMap::from([
            (PlanRevise::Specify, 10),
            (PlanRevise::Recharge, 100),
            (PlanRevise::CostVoid, -1),
        ]);
        let burst = cost(&[
            (CostKind::Element(Element::Pyro), 3),
            (CostKind::Energy, 2),
            (CostKind::Unaligned, 1),
        ]);

        assert_eq!(burst.priority(&revise), 229);
        assert_eq!(CostCounts::default().priority(&revise), 0);
    }

    #[test]
    fn pay_priority_counts_omni_and_living_element_dice() {
        let params = CardPlanParams {
            per_character_die: 3,
            per_omni_die: -5,
            ..CardPlanParams::default()
        };
        let (cryo, pyro) = (side(Element::Cryo), side(Element::Pyro));
        let chosen = dice(&[(cryo, 1), (pyro, 2), (OMNI, 1)]);

        assert_eq!(pay_priority(&params, &living(&[Element::Pyro]), &chosen), 1);
    }

    #[test]
    fn selected_dice_are_the_first_indices_of_each_chosen_face() {
        let faces = [
            DieFace::Omni,
            DieFace::Omni,
            DieFace::Of(Element::Pyro),
            DieFace::Of(Element::Pyro),
        ];
        let pyro = side(Element::Pyro);

        assert_eq!(
            select(&faces, &dice(&[(OMNI, 1), (pyro, 1)])),
            Some(vec![0, 2])
        );
        assert_eq!(select(&faces, &dice(&[(pyro, 3)])), None);
    }

    /// A in Main with the Cryo character active and these dice.
    fn main_with(catalog: &CardCatalog, faces: Vec<DieFace>) -> Duel {
        let mut duel = in_main(catalog, [0, 0]);
        duel.fields[Controller::A.index()].dice = Dice::new(faces);

        duel
    }

    #[test]
    fn the_highest_priority_plan_whose_dice_can_be_paid_is_executed() {
        let catalog = CardCatalog::for_tests().build();
        let faces = vec![
            DieFace::Omni,
            DieFace::Of(Element::Cryo),
            DieFace::Of(Element::Hydro),
        ];
        let duel = main_with(&catalog, faces);
        let mut tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);
        let params = SkillPlanParams {
            revise: BTreeMap::from([(PlanRevise::Specify, 10)]),
            ..SkillPlanParams::default()
        };

        tick.board.plans = tick.attack_plans(&params);
        tick.sort_and_exec();

        let normal = Operation::Attack {
            skill: SkillId(11011),
            dice: vec![0, 1, 2],
        };
        assert_eq!(tick.board.chosen, Some(normal));
    }

    #[test]
    fn equal_priorities_keep_generation_order() {
        let catalog = CardCatalog::for_tests().build();
        let duel = main_with(&catalog, vec![DieFace::Of(Element::Geo); 2]);
        let mut tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);
        let hand = duel.field(Controller::A).hand.clone();

        tick.board.plans = tick.tune_plans(&RebootParams::default());
        tick.sort_and_exec();

        let first = Operation::Tune {
            card: hand[0],
            die: 0,
        };
        assert_eq!(tick.board.chosen, Some(first));
    }

    #[test]
    fn no_tune_plan_names_an_untunable_card() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = main_with(&catalog, vec![DieFace::Of(Element::Geo); 2]);
        let hand = duel.field(Controller::A).hand.clone();
        duel.cards
            .get_mut(&hand[0])
            .unwrap()
            .marks
            .insert(crate::script::CardMark::Untunable, 1);
        let tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);

        let plans = tick.tune_plans(&RebootParams::default());

        assert_eq!(plans.len(), hand.len() - 1);
        let untuned = PlanAction::Tune { card: hand[0] };
        assert!(plans.iter().all(|plan| plan.action != untuned));
    }

    #[test]
    fn a_free_switch_to_attack_sends_no_dice_and_is_accepted() {
        let modifier = r#""modifiers": [{"type": "ChangeCharacterReviseCost", "delta": -1}]"#;
        let catalog = with_card(
            CardCatalog::for_tests(),
            FREE_SWITCH,
            GcgCardType::OnStage,
            modifier,
        )
        .build();
        let mut duel = main_with(&catalog, vec![DieFace::Of(Element::Pyro); 3]);
        let combat = Place::CombatStatus { side: Side::Own };
        create(&mut duel, &catalog, Controller::A, FREE_SWITCH, combat);
        let tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);

        let plans = tick.switch_to_attack_plans(&SkillPlanParams::default());

        assert!(!plans.is_empty());
        let faces = duel.field(Controller::A).dice.faces();
        for plan in &plans {
            let op = plan.operation(faces).unwrap();
            let Operation::SelectOnStage { dice, .. } = &op else {
                panic!("{op:?} is not a switch");
            };
            assert!(dice.is_empty(), "{op:?}");
            let applied = duel.clone().apply(&catalog, Controller::A, op.clone(), T0);
            assert!(applied.is_ok(), "{op:?} refused: {applied:?}");
        }
    }

    #[test]
    fn a_switch_is_priced_for_its_own_target_and_is_accepted() {
        let modifier = r#""modifiers": [{"type": "ChangeCharacterReviseCost", "delta": -1,
            "when": {"type": "EventCharacterHasTag", "tag": "GCG_TAG_ELEMENT_PYRO"}}]"#;
        let catalog = with_card(
            CardCatalog::for_tests(),
            FREE_SWITCH,
            GcgCardType::OnStage,
            modifier,
        )
        .build();
        let mut duel = main_with(&catalog, vec![DieFace::Omni; 8]);
        let combat = Place::CombatStatus { side: Side::Own };
        create(&mut duel, &catalog, Controller::A, FREE_SWITCH, combat);
        let tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);
        let change = ChangeParams {
            sort: Some(ChangeSort::MaxHp),
            must_change: true,
            ..ChangeParams::default()
        };

        let mut plans = tick.switch_to_attack_plans(&SkillPlanParams::default());
        plans.extend(tick.change_plans(&change));

        let pyro = duel.field(Controller::A).characters[2];
        let faces = duel.field(Controller::A).dice.faces();
        assert!(
            plans
                .iter()
                .any(|plan| plan.action == PlanAction::Switch { character: pyro })
        );
        for plan in &plans {
            let op = plan.operation(faces).unwrap();
            let Operation::SelectOnStage { character, dice } = &op else {
                panic!("{op:?} is not a switch");
            };
            assert_eq!(dice.is_empty(), *character == pyro, "{op:?}");
            let applied = duel.clone().apply(&catalog, Controller::A, op.clone(), T0);
            assert!(applied.is_ok(), "{op:?} refused: {applied:?}");
        }
    }

    #[test]
    fn a_character_that_cannot_attack_gets_no_attack_plan() {
        let catalog = with_card(CardCatalog::for_tests(), BLOCKER, GcgCardType::State, "")
            .tags(BLOCKER, &["GCG_TAG_FORBIDDEN_ATTACK"])
            .build();
        let mut duel = main_with(&catalog, vec![DieFace::Omni; 8]);
        let on_active = Place::Status { on: Target::Active };
        create(&mut duel, &catalog, Controller::A, BLOCKER, on_active);
        let tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);

        let plans = tick.attack_plans(&SkillPlanParams::default());

        assert!(plans.is_empty(), "{plans:?}");
    }

    #[test]
    fn a_switch_to_attack_skips_a_skill_its_target_lacks_the_energy_for() {
        let catalog = CardCatalog::for_tests().build();
        let duel = main_with(&catalog, vec![DieFace::Omni; 8]);
        let tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);
        let bursts = SkillPlanParams {
            skill_tags: vec![SkillTag::Burst],
            ..SkillPlanParams::default()
        };

        let plans = tick.switch_to_attack_plans(&bursts);

        assert!(plans.is_empty(), "{plans:?}");
    }

    fn holds_back(row: GcgSkillAiRow) -> CardCatalog {
        with_card(CardCatalog::for_tests(), SUMMON, GcgCardType::Summon, "")
            .skill_ai(row)
            .build()
    }

    fn plans_skill(plans: &[Plan], skill: u32) -> bool {
        let attack = PlanAction::Attack {
            skill: SkillId(skill),
        };

        plans.iter().any(|plan| plan.action == attack)
    }

    #[test]
    fn a_skill_is_held_back_while_its_side_has_its_blocking_summon_count() {
        let catalog = holds_back(GcgSkillAiRow {
            skill_id: CRYO_SKILL,
            blocking_summon_count: 1,
            ..GcgSkillAiRow::default()
        });
        let mut duel = main_with(&catalog, vec![DieFace::Omni; 8]);
        let params = SkillPlanParams::default();
        let plans =
            Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action).attack_plans(&params);
        assert!(plans_skill(&plans, CRYO_SKILL), "{plans:?}");

        let summon = Place::Summon { side: Side::Own };
        create(&mut duel, &catalog, Controller::A, SUMMON, summon);
        let tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);

        let plans = tick.attack_plans(&params);

        assert!(!plans_skill(&plans, CRYO_SKILL), "{plans:?}");
        assert!(plans_skill(&plans, CRYO_SKILL - 1), "{plans:?}");
    }

    #[test]
    fn an_opposing_summon_holds_nothing_back() {
        let catalog = holds_back(GcgSkillAiRow {
            skill_id: CRYO_SKILL,
            blocking_summon_count: 1,
            ..GcgSkillAiRow::default()
        });
        let mut duel = main_with(&catalog, vec![DieFace::Omni; 8]);
        let summon = Place::Summon { side: Side::Own };
        create(&mut duel, &catalog, Controller::B, SUMMON, summon);
        let tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);

        let plans = tick.attack_plans(&SkillPlanParams::default());

        assert!(plans_skill(&plans, CRYO_SKILL), "{plans:?}");
    }

    #[test]
    fn a_skill_is_held_back_once_its_blocking_cards_in_play_reach_the_count() {
        let row = |count| GcgSkillAiRow {
            skill_id: CRYO_SKILL,
            blocking_card_ids: vec![TestCatalog::SUPPORT.0, SUMMON],
            blocking_card_count: count,
            ..GcgSkillAiRow::default()
        };
        let params = SkillPlanParams::default();
        for (count, held_back) in [(1, true), (2, false)] {
            let catalog = holds_back(row(count));
            let mut duel = main_with(&catalog, vec![DieFace::Omni; 8]);
            let support = Place::Support { side: Side::Own };
            create(
                &mut duel,
                &catalog,
                Controller::A,
                TestCatalog::SUPPORT.0,
                support,
            );
            let tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);

            let plans = tick.attack_plans(&params);

            assert_eq!(
                plans_skill(&plans, CRYO_SKILL),
                !held_back,
                "{count}: {plans:?}"
            );
        }
    }

    #[test]
    fn a_switch_to_attack_skips_a_held_back_skill() {
        let catalog = holds_back(GcgSkillAiRow {
            skill_id: 12012,
            blocking_card_ids: vec![TestCatalog::SUPPORT.0],
            blocking_card_count: 1,
            ..GcgSkillAiRow::default()
        });
        let mut duel = main_with(&catalog, vec![DieFace::Omni; 8]);
        let elementals = SkillPlanParams {
            skill_tags: vec![SkillTag::Elemental],
            ..SkillPlanParams::default()
        };
        let before = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action)
            .switch_to_attack_plans(&elementals)
            .len();

        let support = Place::Support { side: Side::Own };
        create(
            &mut duel,
            &catalog,
            Controller::A,
            TestCatalog::SUPPORT.0,
            support,
        );
        let tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);

        assert_eq!(tick.switch_to_attack_plans(&elementals).len(), before - 1);
    }

    #[test]
    fn a_skill_whose_play_when_fails_gets_no_attack_plan() {
        let catalog = CardCatalog::for_tests()
            .script(
                "Effect_Damage_Ice_3",
                r#"{"name": "Effect_Damage_Ice_3",
                    "play_when": {"type": "CheckParity", "of": "Round", "parity": "Even"}}"#,
            )
            .build();
        let duel = main_with(&catalog, vec![DieFace::Omni; 8]);
        let tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);

        let plans = tick.attack_plans(&SkillPlanParams::default());

        let refused = PlanAction::Attack {
            skill: SkillId(11012),
        };
        assert!(!plans.is_empty());
        assert!(plans.iter().all(|plan| plan.action != refused), "{plans:?}");
    }

    #[test]
    fn a_protected_prior_switch_goes_to_the_least_protected_character() {
        let catalog = CardCatalog::for_tests().build();
        let duel = main_with(&catalog, vec![DieFace::Omni; 8]);
        let protected = BTreeMap::from([(CardId(1201), 3), (CardId(1301), 1)]);
        let mut tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);
        tick.protected = &protected;
        let params = ChangeParams {
            sort: Some(ChangeSort::ProtectedPrior),
            must_change: true,
            ..ChangeParams::default()
        };

        let plans = tick.change_plans(&params);

        let pyro = duel.field(Controller::A).characters[2];
        let actions: Vec<PlanAction> = plans.iter().map(|plan| plan.action.clone()).collect();
        assert_eq!(actions, [PlanAction::Switch { character: pyro }]);
    }

    /// A in Main with three Pyro dice and only `card` in hand.
    fn holding(catalog: &CardCatalog, card: u32) -> Duel {
        let mut duel = main_with(catalog, vec![DieFace::Of(Element::Pyro); 3]);
        let field = &mut duel.fields[Controller::A.index()];
        field.hand.truncate(1);
        let guid = field.hand[0];
        duel.cards.get_mut(&guid).unwrap().id = CardId(card);

        duel
    }

    fn artifact_catalog(ai: Option<GcgCardAiRow>) -> CardCatalog {
        let artifact = TestCatalog::EVENT.0 + 1;
        let catalog = CardCatalog::for_tests().tags(artifact, &["GCG_TAG_ARTIFACT"]);
        match ai {
            Some(row) => catalog.card_ai(row).build(),
            None => catalog.build(),
        }
    }

    fn artifact_plans(catalog: &CardCatalog, duel: &Duel) -> Vec<Plan> {
        let tick = Tick::new(duel, catalog, Controller::A, PhaseKind::Action);
        let params = CardPlanParams {
            tags: vec![CardTag("GCG_TAG_ARTIFACT".to_owned())],
            max_times_per_round: 1,
            base: 100,
            ..CardPlanParams::default()
        };

        tick.card_plans(&params)
    }

    #[test]
    fn a_card_whose_tag_reached_its_round_limit_gets_no_plan() {
        let artifact = TestCatalog::EVENT.0 + 1;
        let catalog = artifact_catalog(None);
        let mut duel = holding(&catalog, artifact);
        assert_eq!(artifact_plans(&catalog, &duel).len(), 1);

        let played = &mut duel.fields[Controller::A.index()].round_vars.played;
        played.insert(CardId(artifact), 1);

        assert!(artifact_plans(&catalog, &duel).is_empty());
    }

    #[test]
    fn a_card_blocked_by_an_own_card_in_play_gets_no_plan() {
        let artifact = TestCatalog::EVENT.0 + 1;
        let row = GcgCardAiRow {
            card_id: artifact,
            blocking_card_ids: vec![TestCatalog::SUPPORT.0],
            ..GcgCardAiRow::default()
        };
        let catalog = artifact_catalog(Some(row));
        let mut duel = holding(&catalog, artifact);
        assert_eq!(artifact_plans(&catalog, &duel).len(), 1);

        let support = Place::Support { side: Side::Own };
        create(
            &mut duel,
            &catalog,
            Controller::A,
            TestCatalog::SUPPORT.0,
            support,
        );

        assert!(artifact_plans(&catalog, &duel).is_empty());
    }

    #[test]
    fn a_card_outside_its_dice_bounds_gets_no_plan() {
        let artifact = TestCatalog::EVENT.0 + 1;
        let bounded = |min_dice, max_dice| GcgCardAiRow {
            card_id: artifact,
            min_dice,
            max_dice,
            ..GcgCardAiRow::default()
        };

        for (min, max, planned) in [(4, 0, 0), (3, 0, 1), (0, 2, 0), (0, 3, 1)] {
            let catalog = artifact_catalog(Some(bounded(min, max)));
            let duel = holding(&catalog, artifact);

            assert_eq!(
                artifact_plans(&catalog, &duel).len(),
                planned,
                "{min} to {max}"
            );
        }
    }

    #[test]
    fn a_cards_priority_fix_adds_to_its_plan() {
        let artifact = TestCatalog::EVENT.0 + 1;
        let row = GcgCardAiRow {
            card_id: artifact,
            ai_priority_fix: 250,
            ..GcgCardAiRow::default()
        };
        let catalog = artifact_catalog(Some(row));
        let duel = holding(&catalog, artifact);

        let plans = artifact_plans(&catalog, &duel);

        let priorities: Vec<i32> = plans.iter().map(|plan| plan.priority).collect();
        assert_eq!(priorities, [350]);
    }

    const WEAPON: u32 = 311_101;
    const TALENT: u32 = 211_011;
    const HEAL: u32 = 332_005;
    const CHOICE: u32 = 111;

    fn choice(
        card_type: GcgCardType,
        tags: &[&str],
        conds: &[(GcgChooseCondType, u32)],
        sorts: &[(GcgChooseSortType, bool)],
    ) -> GcgChooseRow {
        let conds = conds.iter().map(|&(kind, value)| GcgChooseCond {
            kind: Some(kind),
            value,
        });
        let sorts = sorts.iter().map(|&(kind, larger)| GcgChooseSort {
            kind: Some(kind),
            larger,
            tag: String::new(),
        });

        GcgChooseRow {
            id: CHOICE,
            target_camp: GcgChooseCamp::Friendly,
            card_type,
            tag_list: tags.iter().map(|tag| (*tag).to_owned()).collect(),
            cond_list: conds.collect(),
            sort_list: sorts.collect(),
        }
    }

    /// The test catalog with `card` choosing by `row`; Hydro and Pyro wield catalysts.
    fn choosing(
        card: u32,
        kind: GcgCardType,
        cost: &[(CostKind, u8)],
        row: GcgChooseRow,
    ) -> TestCatalog {
        CardCatalog::for_tests()
            .card(card, kind, cost, &[])
            .tags(card, &["GCG_TAG_WEAPON", "GCG_TAG_WEAPON_CATALYST"])
            .choose(card, &[CHOICE])
            .choose_row(row)
            .character_tags(1201, &["GCG_TAG_WEAPON_CATALYST"])
            .character_tags(1301, &["GCG_TAG_WEAPON_CATALYST"])
    }

    fn catalyst_choice() -> GcgChooseRow {
        choice(
            GcgCardType::Character,
            &["GCG_TAG_WEAPON_CATALYST"],
            &[(GcgChooseCondType::IsAliveCharacter, 1)],
            &[(GcgChooseSortType::CharacterOrder, true)],
        )
    }

    #[test]
    fn the_preview_target_check_takes_any_listed_tag_on_its_own_camp_only() {
        let card = TestCatalog::EVENT.0 + 1;
        let row = choice(
            GcgCardType::Character,
            &["GCG_TAG_WEAPON_CATALYST", "GCG_TAG_WEAPON_BOW"],
            &[(GcgChooseCondType::IsAliveCharacter, 1)],
            &[],
        );
        let catalog = CardCatalog::for_tests()
            .choose(card, &[CHOICE])
            .choose_row(row)
            .character_tags(1101, &["GCG_TAG_WEAPON_BOW"])
            .character_tags(1201, &["GCG_TAG_WEAPON_CATALYST"])
            .build();
        let duel = main_with(&catalog, Vec::new());
        let accepts = |side: Controller, slot: usize| {
            let target = duel.field(side).characters[slot];
            crate::ai::choose_accepts(&duel, &catalog, Controller::A, CardId(card), &[target])
        };

        let own: Vec<bool> = (0..3).map(|slot| accepts(Controller::A, slot)).collect();

        assert_eq!(own, [true, true, false]);
        assert!(!accepts(Controller::B, 0));
        let both = duel.field(Controller::A).characters[..2].to_vec();
        assert!(!crate::ai::choose_accepts(
            &duel,
            &catalog,
            Controller::A,
            CardId(card),
            &both
        ));
    }

    fn weapon_plans(catalog: &CardCatalog, duel: &Duel) -> Vec<Plan> {
        let tick = Tick::new(duel, catalog, Controller::A, PhaseKind::Action);
        let params = CardPlanParams {
            tags: vec![CardTag("GCG_TAG_WEAPON".to_owned())],
            max_times_per_round: 1,
            base: 190,
            ..CardPlanParams::default()
        };

        tick.card_plans(&params)
    }

    fn targets(plans: &[Plan]) -> Vec<Vec<CardGuid>> {
        plans
            .iter()
            .filter_map(|plan| match &plan.action {
                PlanAction::PlayCard { targets, .. } => Some(targets.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_weapon_goes_to_the_first_living_character_its_choice_allows_and_is_accepted() {
        let catalog = choosing(
            WEAPON,
            GcgCardType::Modify,
            &[(CostKind::Matching, 2)],
            catalyst_choice(),
        )
        .build();
        let duel = holding(&catalog, WEAPON);

        let plans = weapon_plans(&catalog, &duel);

        let hydro = duel.field(Controller::A).characters[1];
        assert_eq!(targets(&plans), [vec![hydro]]);
        let op = plans[0]
            .operation(duel.field(Controller::A).dice.faces())
            .unwrap();
        let applied = duel.clone().apply(&catalog, Controller::A, op.clone(), T0);
        assert!(applied.is_ok(), "{op:?} refused: {applied:?}");
    }

    #[test]
    fn a_choice_no_living_character_meets_makes_no_plan() {
        let row = choice(
            GcgCardType::Character,
            &["GCG_TAG_WEAPON_BOW"],
            &[(GcgChooseCondType::IsAliveCharacter, 1)],
            &[],
        );
        let catalog =
            choosing(WEAPON, GcgCardType::Modify, &[(CostKind::Matching, 2)], row).build();
        let mut duel = holding(&catalog, WEAPON);
        assert!(weapon_plans(&catalog, &duel).is_empty());

        let catalog = choosing(
            WEAPON,
            GcgCardType::Modify,
            &[(CostKind::Matching, 2)],
            catalyst_choice(),
        )
        .build();
        let characters = duel.field(Controller::A).characters.clone();
        set_hp(&mut duel, characters[1], 0);
        set_hp(&mut duel, characters[2], 0);

        assert!(weapon_plans(&catalog, &duel).is_empty());
    }

    #[test]
    fn a_character_holding_a_card_with_an_excluded_tag_is_passed_over() {
        let row = choice(
            GcgCardType::Character,
            &[],
            &[(GcgChooseCondType::IsAliveCharacter, 1)],
            &[(GcgChooseSortType::CharacterOrder, true)],
        );
        let exclude = GcgCardAiRow {
            card_id: WEAPON,
            target_exclude_tags: vec![3],
            ..GcgCardAiRow::default()
        };
        let catalog = choosing(WEAPON, GcgCardType::Modify, &[(CostKind::Matching, 2)], row)
            .card_ai(exclude)
            .build();
        let mut duel = holding(&catalog, WEAPON);
        let cryo = duel.field(Controller::A).characters[0];
        assert_eq!(targets(&weapon_plans(&catalog, &duel)), [vec![cryo]]);

        let on_active = Place::Status { on: Target::Active };
        create(&mut duel, &catalog, Controller::A, WEAPON, on_active);

        let hydro = duel.field(Controller::A).characters[1];
        assert_eq!(targets(&weapon_plans(&catalog, &duel)), [vec![hydro]]);
    }

    #[test]
    fn an_hp_sort_picks_the_lowest_hp_and_larger_the_highest() {
        for (larger, expected) in [(false, 1), (true, 0)] {
            let row = choice(
                GcgCardType::Character,
                &[],
                &[(GcgChooseCondType::IsAliveCharacter, 1)],
                &[(GcgChooseSortType::Hp, larger)],
            );
            let catalog = choosing(HEAL, GcgCardType::Event, &[(CostKind::Unaligned, 1)], row)
                .tags(HEAL, &["GCG_TAG_FOOD"])
                .build();
            let mut duel = holding(&catalog, HEAL);
            let characters = duel.field(Controller::A).characters.clone();
            for (character, hp) in characters.iter().zip([8, 3, 5]) {
                set_hp(&mut duel, *character, hp);
            }
            let tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);

            let plans = tick.card_plans(&CardPlanParams::default());

            assert_eq!(
                targets(&plans),
                [vec![characters[expected]]],
                "larger {larger}"
            );
        }
    }

    #[test]
    fn a_talent_targets_its_active_character_and_needs_that_characters_energy() {
        let row = choice(
            GcgCardType::Character,
            &[],
            &[
                (GcgChooseCondType::IsAliveCharacter, 1),
                (GcgChooseCondType::Card, 1101),
                (GcgChooseCondType::Onstage, 1),
            ],
            &[],
        );
        let cost = [(CostKind::Element(Element::Cryo), 1), (CostKind::Energy, 2)];
        let catalog = choosing(TALENT, GcgCardType::Modify, &cost, row)
            .tags(TALENT, &["GCG_TAG_TALENT"])
            .build();
        let mut duel = holding(&catalog, TALENT);
        duel.fields[Controller::A.index()].dice = Dice::new(vec![DieFace::Omni; 3]);
        let tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);
        assert!(tick.card_plans(&CardPlanParams::default()).is_empty());

        let cryo = duel.field(Controller::A).characters[0];
        duel.character_mut(cryo).unwrap().energy = 2;
        let tick = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action);

        let plans = tick.card_plans(&CardPlanParams::default());

        assert_eq!(targets(&plans), [vec![cryo]]);
    }

    const OTHER_SUMMON: u32 = 900_004;
    const BOTH_SUMMONS: &[u32] = &[SUMMON, OTHER_SUMMON];

    fn summon_choice(camp: GcgChooseCamp, sorts: &[(GcgChooseSortType, bool)]) -> GcgChooseRow {
        GcgChooseRow {
            target_camp: camp,
            ..choice(GcgCardType::Summon, &[], &[], sorts)
        }
    }

    /// Two summons and an event choosing one by `row`, as Quick Knit's and Send Off's rows.
    fn summon_choosing(row: GcgChooseRow) -> TestCatalog {
        let catalog = choosing(HEAL, GcgCardType::Event, &[(CostKind::Unaligned, 1)], row);
        let catalog = with_card(catalog, SUMMON, GcgCardType::Summon, "");

        with_card(catalog, OTHER_SUMMON, GcgCardType::Summon, "")
    }

    /// As `summon_choosing`, the `showing_usages` summons showing their usages.
    fn summon_sorting(
        camp: GcgChooseCamp,
        sorts: &[(GcgChooseSortType, bool)],
        showing_usages: &[u32],
    ) -> CardCatalog {
        let catalog = summon_choosing(summon_choice(camp, sorts));

        showing_usages
            .iter()
            .fold(catalog, |catalog, id| {
                catalog.shown_token(*id, "GCG_TOKEN_LIFE")
            })
            .build()
    }

    /// The event in hand and `usages` summons on `owner`'s side, in creation order.
    fn summoned(
        catalog: &CardCatalog,
        owner: Controller,
        usages: [i32; 2],
    ) -> (Duel, Vec<CardGuid>) {
        let mut duel = holding(catalog, HEAL);
        let mut summons = Vec::new();
        for (id, usage) in [SUMMON, OTHER_SUMMON].into_iter().zip(usages) {
            let summon = create(
                &mut duel,
                catalog,
                owner,
                id,
                Place::Summon { side: Side::Own },
            );
            duel.cards
                .get_mut(&summon)
                .unwrap()
                .tokens
                .insert(TokenKey::LIFE, usage);
            summons.push(summon);
        }

        (duel, summons)
    }

    fn summon_targets(catalog: &CardCatalog, duel: &Duel) -> Vec<Vec<CardGuid>> {
        let tick = Tick::new(duel, catalog, Controller::A, PhaseKind::Action);

        targets(&tick.card_plans(&CardPlanParams::default()))
    }

    #[test]
    fn a_summon_choice_with_no_summon_on_its_side_makes_no_plan() {
        let catalog = summon_sorting(GcgChooseCamp::Friendly, &[], &[]);
        let duel = holding(&catalog, HEAL);
        assert!(summon_targets(&catalog, &duel).is_empty());

        let (duel, _) = summoned(&catalog, Controller::B, [1, 1]);

        assert!(summon_targets(&catalog, &duel).is_empty());
    }

    #[test]
    fn a_create_order_sort_picks_the_newest_summon_and_larger_the_oldest() {
        for (larger, expected) in [(false, 1), (true, 0)] {
            let catalog = summon_sorting(
                GcgChooseCamp::Friendly,
                &[(GcgChooseSortType::CreateOrder, larger)],
                BOTH_SUMMONS,
            );
            let (duel, summons) = summoned(&catalog, Controller::A, [1, 1]);

            let plans = Tick::new(&duel, &catalog, Controller::A, PhaseKind::Action)
                .card_plans(&CardPlanParams::default());

            assert_eq!(
                targets(&plans),
                [vec![summons[expected]]],
                "larger {larger}"
            );
            let op = plans[0]
                .operation(duel.field(Controller::A).dice.faces())
                .unwrap();
            let applied = duel.clone().apply(&catalog, Controller::A, op.clone(), T0);
            assert!(applied.is_ok(), "{op:?} refused: {applied:?}");
        }
    }

    #[test]
    fn a_token_to_show_sort_picks_the_fewest_usages_and_larger_the_most() {
        for (larger, expected) in [(false, 0), (true, 1)] {
            let catalog = summon_sorting(
                GcgChooseCamp::Enemy,
                &[(GcgChooseSortType::TokenToShow, larger)],
                BOTH_SUMMONS,
            );
            let (duel, summons) = summoned(&catalog, Controller::B, [1, 3]);

            assert_eq!(
                summon_targets(&catalog, &duel),
                [vec![summons[expected]]],
                "larger {larger}"
            );
        }
    }

    #[test]
    fn a_tie_on_the_shown_token_falls_to_the_next_sort() {
        let catalog = summon_sorting(
            GcgChooseCamp::Enemy,
            &[
                (GcgChooseSortType::TokenToShow, true),
                (GcgChooseSortType::CreateOrder, false),
            ],
            BOTH_SUMMONS,
        );
        let (duel, summons) = summoned(&catalog, Controller::B, [2, 2]);

        assert_eq!(summon_targets(&catalog, &duel), [vec![summons[1]]]);
    }

    #[test]
    fn a_summon_without_a_shown_token_reads_zero() {
        let sorts = [
            (GcgChooseSortType::TokenToShow, true),
            (GcgChooseSortType::CreateOrder, false),
        ];
        let catalog = summon_sorting(GcgChooseCamp::Friendly, &sorts, &[SUMMON]);
        let (duel, summons) = summoned(&catalog, Controller::A, [1, 3]);

        assert_eq!(summon_targets(&catalog, &duel), [vec![summons[0]]]);
    }

    #[test]
    fn a_has_tag_sort_puts_an_untagged_summon_first_and_larger_a_tagged_one() {
        for (larger, expected) in [(false, 1), (true, 0)] {
            let mut row =
                summon_choice(GcgChooseCamp::Enemy, &[(GcgChooseSortType::HasTag, larger)]);
            row.sort_list[0].tag = "GCG_TAG_UNIQUE".to_owned();
            let catalog = summon_choosing(row)
                .tags(SUMMON, &["GCG_TAG_UNIQUE"])
                .build();
            let (duel, summons) = summoned(&catalog, Controller::B, [1, 1]);

            assert_eq!(
                summon_targets(&catalog, &duel),
                [vec![summons[expected]]],
                "larger {larger}"
            );
        }
    }

    #[test]
    fn a_second_summon_choice_passes_over_the_summon_the_first_took() {
        let newest = (GcgChooseSortType::CreateOrder, false);
        let second = GcgChooseRow {
            id: CHOICE + 1,
            ..summon_choice(GcgChooseCamp::Friendly, &[newest])
        };
        let catalog = summon_choosing(summon_choice(GcgChooseCamp::Friendly, &[newest]))
            .choose(HEAL, &[CHOICE, CHOICE + 1])
            .choose_row(second)
            .build();
        let (duel, summons) = summoned(&catalog, Controller::A, [1, 1]);

        assert_eq!(
            summon_targets(&catalog, &duel),
            [vec![summons[1], summons[0]]]
        );
    }

    /// `ai_easy_1.xml`'s Action branch, its talent and switch plans left out.
    const EASY_ACTION: &str = r#"<root entry_id="main"><BehaviorTree ID="main"><Selector>
        <Sequence><Condition name="ConditionCheckIsActionPhase"/>
        <Action name="ActionGenPlayCardPlan" param1="GCG_TAG_ARTIFACT" param2="1" param3="200" param4="SPECIFY:3;SAME:2;COST_VOID:1;RECHARGE:10" param5="-50" param6="-50"/>
        <Action name="ActionGenPlayCardPlan" param1="GCG_TAG_WEAPON" param2="1" param3="190" param4="SPECIFY:3;SAME:2;COST_VOID:1;RECHARGE:10" param5="-50" param6="-50"/>
        <Action name="ActionGenCharacterPlan" param1="GCG_SKILL_TAG_Q" param2="180" param3="SPECIFY:3;SAME:3;COST_VOID:-30" param4="1"/>
        <Action name="ActionGenCharacterPlan" param1="" param2="160" param3="SPECIFY:3;SAME:3;COST_VOID:-30" param4="1"/>
        <Action name="ActionSortAndExecPlan"/>
        </Sequence></Selector></BehaviorTree></root>"#;

    #[test]
    fn an_easy_tree_equips_its_weapon_before_attacking() {
        let catalog = choosing(
            WEAPON,
            GcgCardType::Modify,
            &[(CostKind::Matching, 2)],
            catalyst_choice(),
        )
        .build();
        let dice = [vec![DieFace::Omni; 2], vec![DieFace::Of(Element::Geo); 6]].concat();
        let mut duel = main_with(&catalog, dice);
        let weapon = duel.field(Controller::A).hand[0];
        duel.cards.get_mut(&weapon).unwrap().id = CardId(WEAPON);
        let tree = crate::ai::AiTree {
            root: crate::ai::xml::parse("ai_easy_1", EASY_ACTION.as_bytes()).unwrap(),
            protected: BTreeMap::new(),
        };

        let op = crate::ai::decide(&duel, &catalog, &tree, Controller::A);

        let hydro = duel.field(Controller::A).characters[1];
        let Operation::PlayCard { card, targets, .. } = op else {
            panic!("{op:?} is not a card play");
        };
        assert_eq!((card, targets), (weapon, vec![hydro]));
    }
}
