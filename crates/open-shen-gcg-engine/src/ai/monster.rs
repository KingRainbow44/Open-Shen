use crate::catalog::CardCatalog;
use crate::dice::Cost;
use crate::ids::{CardGuid, Controller, SkillId};
use crate::ops::Operation;
use crate::phase::Awaiting;
use crate::state::Duel;

/// The monster's choice per tick.
///
/// `None` plays the wait's default operation.
pub(super) fn monster_choice(
    duel: &Duel,
    catalog: &CardCatalog,
    who: Controller,
) -> Option<Operation> {
    let attack = match duel.awaiting() {
        Awaiting::Action { .. } => duel
            .active(who)
            .and_then(|active| usable_skill(duel, catalog, who, active)),
        Awaiting::DieSelect { .. } => None,
        _ => return None,
    };

    if let Some(skill) = attack {
        return Some(Operation::Attack { skill, dice: Vec::new() });
    }

    let character = standby_with_usable_skill(duel, catalog, who)?;

    Some(Operation::SelectOnStage { character, dice: Vec::new() })
}

/// The first skill of `card`'s intention its energy covers.
fn usable_skill(
    duel: &Duel,
    catalog: &CardCatalog,
    who: Controller,
    card: CardGuid,
) -> Option<SkillId> {
    if !duel.can_attack(catalog, card) {
        return None;
    }

    let energy = duel.character(card)?.energy;
    let intended = duel.field(who).intentions.get(&card)?;

    intended.iter().copied().find(|skill| {
        catalog
            .skill(*skill)
            .is_some_and(|def| def.cost.as_ref().map_or(0, Cost::energy) <= energy)
    })
}

/// The first backstage character after the active one with a usable intended skill.
fn standby_with_usable_skill(
    duel: &Duel,
    catalog: &CardCatalog,
    who: Controller,
) -> Option<CardGuid> {
    let active = duel.active(who);

    duel.living_from_active(who)
        .into_iter()
        .find(|card| Some(*card) != active && usable_skill(duel, catalog, who, *card).is_some())
}

#[cfg(test)]
mod tests {
    use crate::CardCatalog;
    use crate::ai::{AiTree, decide};
    use crate::ids::{CardGuid, Controller, SkillId};
    use crate::ops::Operation;
    use crate::setup::{DuelSetup, PveRule};
    use crate::state::Duel;
    use crate::testing::{T0, give_omni, set_hp, setup, started, to_main};

    /// B a monster whose slots intend `plan` in round 1, on A's first turn.
    fn planned_duel(catalog: &CardCatalog, plan: &[(usize, &[u32])]) -> Duel {
        let mut setup: DuelSetup = setup();
        setup.seats[Controller::B.index()].pve_rule = Some(PveRule::default());
        let mut duel = started(catalog, setup, 1);
        to_main(catalog, &mut duel, [0, 0]);
        let intentions = plan
            .iter()
            .map(|(at, skills)| {
                let skills = skills.iter().copied().map(SkillId).collect();
                (slot(&duel, *at), skills)
            })
            .collect();
        duel.fields[Controller::B.index()].intentions = intentions;

        duel
    }

    /// `planned_duel` on B's first turn, with no dice and no energy.
    fn monster_turn(catalog: &CardCatalog, plan: &[(usize, &[u32])]) -> Duel {
        let mut duel = planned_duel(catalog, plan);
        duel.apply(catalog, Controller::A, Operation::Pass, T0)
            .unwrap();
        give_omni(&mut duel, Controller::B, 0);

        duel
    }

    fn slot(duel: &Duel, slot: usize) -> CardGuid {
        duel.field(Controller::B).characters[slot]
    }

    fn monster_decides(duel: &Duel, catalog: &CardCatalog) -> Operation {
        decide(duel, catalog, AiTree::built_in(), Controller::B)
    }

    #[test]
    fn a_monster_uses_its_first_intended_skill_it_has_energy_for() {
        let catalog = CardCatalog::for_tests().build();
        let duel = monster_turn(&catalog, &[(0, &[11013, 11012, 11011])]);

        let op = monster_decides(&duel, &catalog);

        let expected = Operation::Attack { skill: SkillId(11012), dice: Vec::new() };
        assert_eq!(op, expected);
    }

    #[test]
    fn a_monster_with_nothing_usable_on_stage_switches_to_a_standby_character_that_has_some() {
        let catalog = CardCatalog::for_tests().build();
        let duel = monster_turn(&catalog, &[(0, &[11013]), (1, &[12013]), (2, &[13011])]);

        let op = monster_decides(&duel, &catalog);

        let expected = Operation::SelectOnStage { character: slot(&duel, 2), dice: Vec::new() };
        assert_eq!(op, expected);
    }

    #[test]
    fn a_monster_with_no_usable_intention_passes() {
        let catalog = CardCatalog::for_tests().build();
        let duel = monster_turn(&catalog, &[(0, &[11013])]);

        let op = monster_decides(&duel, &catalog);

        assert_eq!(op, Operation::Pass);
    }

    #[test]
    fn a_monster_switches_to_the_next_character_after_its_active_one() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = monster_turn(&catalog, &[(0, &[11011]), (2, &[13011])]);
        duel.fields[Controller::B.index()].active = Some(1);

        let op = monster_decides(&duel, &catalog);

        let expected = Operation::SelectOnStage { character: slot(&duel, 2), dice: Vec::new() };
        assert_eq!(op, expected);
    }

    #[test]
    fn a_monster_whose_active_falls_picks_the_character_with_a_usable_intention() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = planned_duel(&catalog, &[(0, &[11011]), (2, &[13011])]);
        let active = slot(&duel, 0);
        set_hp(&mut duel, active, 1);
        give_omni(&mut duel, Controller::A, 8);
        let attack = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        duel.apply(&catalog, Controller::A, attack, T0).unwrap();

        let op = monster_decides(&duel, &catalog);

        let expected = Operation::SelectOnStage { character: slot(&duel, 2), dice: Vec::new() };
        assert_eq!(op, expected);
    }
}
