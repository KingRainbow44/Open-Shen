use std::collections::BTreeMap;

use crate::ids::{CardGuid, Controller, SkillId};
use crate::output::Msg;
use crate::state::{Duel, Life};

impl Duel {
    /// Official `genOperation(true)` from recorded rows: each planned side's living characters.
    pub(crate) fn plan_intentions(&mut self) {
        for controller in Controller::ALL {
            let Some(intentions) = self.round_intentions(controller) else {
                continue;
            };
            self.emit(Msg::PveIntentionInfo {
                intentions: intentions.clone().into_iter().collect(),
            });
            self.fields[controller.index()].intentions = intentions;
        }
    }

    /// `None` for a side with no plan; rows of a missing or defeated slot are skipped.
    fn round_intentions(&self, controller: Controller) -> Option<BTreeMap<CardGuid, Vec<SkillId>>> {
        let plan = &self.seats[controller.index()].intentions;
        if plan.is_empty() {
            return None;
        }

        let characters = &self.fields[controller.index()].characters;
        let mut intentions = BTreeMap::new();
        for row in plan.iter().filter(|row| row.round == self.round) {
            let Some(&card) = characters.get(row.slot) else {
                continue;
            };
            if self.life(card) == Some(Life::Alive) {
                intentions.insert(card, row.skills.clone());
            }
        }

        Some(intentions)
    }

    /// Official `doAttackOp`: an intended skill the character uses comes off its intention.
    pub(crate) fn use_intended(&mut self, card: CardGuid, skill: SkillId) {
        let owner = self.owner(card).index();
        let Some(skills) = self.fields[owner].intentions.get_mut(&card) else {
            return;
        };
        let Some(position) = skills.iter().position(|intended| *intended == skill) else {
            return;
        };

        skills.remove(position);
        self.emit(Msg::PveIntentionChange {
            removed: vec![(card, vec![skill])],
        });
    }

    /// Official `clearCharacterIntention` on a defeat: whatever the character had left.
    pub(crate) fn drop_intentions(&mut self, card: CardGuid) {
        let owner = self.owner(card).index();
        let Some(skills) = self.fields[owner].intentions.remove(&card) else {
            return;
        };

        if !skills.is_empty() {
            self.emit(Msg::PveIntentionChange {
                removed: vec![(card, skills)],
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ids::{CardGuid, Controller, SkillId};
    use crate::output::{Msg, Pack};
    use crate::setup::{DuelSetup, PlannedIntention};
    use crate::state::Duel;
    use crate::testing::{T0, give_omni, msgs, pass_round, set_hp, setup, started, to_main};
    use crate::{CardCatalog, Operation};

    fn planned(rows: &[(u32, usize, &[u32])]) -> DuelSetup {
        let mut setup = setup();
        setup.seats[Controller::B.index()].intentions = rows
            .iter()
            .map(|(round, slot, skills)| PlannedIntention {
                round: *round,
                slot: *slot,
                skills: skills.iter().copied().map(SkillId).collect(),
            })
            .collect();

        setup
    }

    /// Keeps both hands and puts slot 0 on stage; returns the packs that open the dice.
    fn to_dice(catalog: &CardCatalog, duel: &mut Duel) -> Vec<Pack> {
        for controller in Controller::ALL {
            let op = Operation::Redraw { cards: Vec::new() };
            duel.apply(catalog, controller, op, T0).unwrap();
        }

        let mut packs = Vec::new();
        for controller in Controller::ALL {
            let character = duel.field(controller).characters[0];
            let op = Operation::SelectOnStage {
                character,
                dice: Vec::new(),
            };
            packs = duel.apply(catalog, controller, op, T0).unwrap();
        }

        packs
    }

    fn infos(packs: &[Pack]) -> Vec<&Vec<(CardGuid, Vec<SkillId>)>> {
        msgs(packs)
            .into_iter()
            .filter_map(|msg| match msg {
                Msg::PveIntentionInfo { intentions } => Some(intentions),
                _ => None,
            })
            .collect()
    }

    fn removals(packs: &[Pack]) -> Vec<&Vec<(CardGuid, Vec<SkillId>)>> {
        msgs(packs)
            .into_iter()
            .filter_map(|msg| match msg {
                Msg::PveIntentionChange { removed } => Some(removed),
                _ => None,
            })
            .collect()
    }

    fn slot(duel: &Duel, slot: usize) -> CardGuid {
        duel.field(Controller::B).characters[slot]
    }

    #[test]
    fn a_planned_side_announces_its_rounds_intentions_after_both_rolls() {
        let catalog = CardCatalog::for_tests().build();
        let setup = planned(&[(1, 0, &[11011]), (1, 2, &[13012, 13011]), (2, 1, &[12013])]);
        let mut duel = started(&catalog, setup, 1);

        let packs = to_dice(&catalog, &mut duel);

        let expected = vec![
            (slot(&duel, 0), vec![SkillId(11011)]),
            (slot(&duel, 2), vec![SkillId(13012), SkillId(13011)]),
        ];
        assert_eq!(infos(&packs), [&expected]);
        let all = msgs(&packs);
        let info = all
            .iter()
            .position(|msg| matches!(msg, Msg::PveIntentionInfo { .. }));
        let last_roll = all
            .iter()
            .rposition(|msg| matches!(msg, Msg::DiceRoll { .. }));
        assert!(info > last_roll, "{all:?}");
        assert_eq!(
            duel.field(Controller::B).intentions,
            expected.into_iter().collect()
        );
    }

    #[test]
    fn each_round_replaces_the_last_and_a_round_without_rows_announces_none() {
        let catalog = CardCatalog::for_tests().build();
        let setup = planned(&[(1, 0, &[11011]), (3, 1, &[12013])]);
        let mut duel = started(&catalog, setup, 1);
        to_main(&catalog, &mut duel, [0, 0]);

        let packs = pass_round(&catalog, &mut duel);

        assert_eq!(infos(&packs), [&Vec::new()]);
        assert!(duel.field(Controller::B).intentions.is_empty());
    }

    #[test]
    fn a_side_without_a_plan_announces_nothing() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, setup(), 1);

        let packs = to_dice(&catalog, &mut duel);

        assert!(infos(&packs).is_empty());
    }

    #[test]
    fn using_an_intended_skill_takes_it_off_before_the_skill_runs() {
        let catalog = CardCatalog::for_tests().build();
        let setup = planned(&[(1, 0, &[11011, 11012, 11011])]);
        let mut duel = started(&catalog, setup, 1);
        to_main(&catalog, &mut duel, [0, 0]);
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();
        give_omni(&mut duel, Controller::B, 8);

        let attack = Operation::Attack {
            skill: SkillId(11011),
            dice: vec![0, 1, 2],
        };
        let packs = duel.apply(&catalog, Controller::B, attack, T0).unwrap();

        let card = slot(&duel, 0);
        assert_eq!(removals(&packs), [&vec![(card, vec![SkillId(11011)])]]);
        let all = msgs(&packs);
        let removal = all
            .iter()
            .position(|msg| matches!(msg, Msg::PveIntentionChange { .. }));
        let used = all
            .iter()
            .position(|msg| matches!(msg, Msg::UseSkill { .. }));
        assert!(removal < used, "{all:?}");
        assert_eq!(
            duel.field(Controller::B).intentions[&card],
            [SkillId(11012), SkillId(11011)]
        );
    }

    #[test]
    fn a_skill_outside_the_intention_changes_nothing() {
        let catalog = CardCatalog::for_tests().build();
        let setup = planned(&[(1, 0, &[11012])]);
        let mut duel = started(&catalog, setup, 1);
        to_main(&catalog, &mut duel, [0, 0]);
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();
        give_omni(&mut duel, Controller::B, 8);

        let attack = Operation::Attack {
            skill: SkillId(11011),
            dice: vec![0, 1, 2],
        };
        let packs = duel.apply(&catalog, Controller::B, attack, T0).unwrap();

        assert!(removals(&packs).is_empty());
        assert_eq!(
            duel.field(Controller::B).intentions[&slot(&duel, 0)],
            [SkillId(11012)]
        );
    }

    #[test]
    fn a_defeated_character_loses_what_it_had_left() {
        let catalog = CardCatalog::for_tests().build();
        let setup = planned(&[(1, 0, &[11011, 11012]), (1, 1, &[12011])]);
        let mut duel = started(&catalog, setup, 1);
        to_main(&catalog, &mut duel, [0, 0]);
        let target = slot(&duel, 0);
        set_hp(&mut duel, target, 1);
        give_omni(&mut duel, Controller::A, 8);

        let attack = Operation::Attack {
            skill: SkillId(11011),
            dice: vec![0, 1, 2],
        };
        let packs = duel.apply(&catalog, Controller::A, attack, T0).unwrap();

        let expected = vec![(target, vec![SkillId(11011), SkillId(11012)])];
        assert_eq!(removals(&packs), [&expected]);
        assert!(!duel.field(Controller::B).intentions.contains_key(&target));
        assert!(
            duel.field(Controller::B)
                .intentions
                .contains_key(&slot(&duel, 1))
        );
    }
}
