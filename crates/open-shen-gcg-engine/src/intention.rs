use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::CardCatalog;
use crate::ids::{CardGuid, Controller, SkillId};
use crate::ops::FORBIDDEN_ATTACK;
use crate::output::{ActionKind, Msg};
use crate::state::{Duel, Life};

impl Duel {
    /// Official `genOperation(true)` from the pack's rows: each planned side's living characters.
    pub(crate) fn plan_intentions(&mut self) {
        for controller in Controller::ALL {
            let Some(intentions) = self.round_intentions(controller) else {
                continue;
            };
            self.emit(Msg::PveIntentionInfo {
                intentions: intentions.clone().into_iter().collect(),
            });
            let living = self.living_characters(controller);
            let field = &mut self.fields[controller.index()];
            field.intentions = intentions;
            field.round_planned = living;
        }
    }

    fn living_characters(&self, controller: Controller) -> BTreeSet<CardGuid> {
        let characters = &self.fields[controller.index()].characters;

        characters
            .iter()
            .copied()
            .filter(|card| self.life(*card) == Some(Life::Alive))
            .collect()
    }

    /// `None` for a side with no plan; rows of a missing or defeated slot are skipped.
    fn round_intentions(&self, controller: Controller) -> Option<BTreeMap<CardGuid, Vec<SkillId>>> {
        let plan = &self.seats[controller.index()].intentions;
        if plan.is_empty() {
            return None;
        }

        let starting = &self.seats[controller.index()].starting_characters;
        let mut intentions = BTreeMap::new();
        for row in plan.iter().filter(|row| row.round == self.round) {
            let Some(&card) = starting.get(row.slot) else {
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

    /// Official `GCGMonsterController`: the seat with a plan plays its intentions, dice free.
    pub fn is_monster(&self, who: Controller) -> bool {
        !self.seats[who.index()].intentions.is_empty()
    }

    /// Whether `who` plays planned intentions; a reserve card on stage has none, so a tree plays.
    pub(crate) fn plays_intentions(&self, who: Controller) -> bool {
        let starting = &self.seats[who.index()].starting_characters;

        self.is_monster(who)
            && self
                .active(who)
                .is_none_or(|active| starting.contains(&active))
    }

    /// Official `genOperation(false)` as `who`'s turn opens: characters living since the roll.
    pub(crate) fn plan_newcomers(&mut self, who: Controller) {
        if !self.is_monster(who) {
            return;
        }

        let planned = &self.fields[who.index()].round_planned;
        let newcomers: Vec<CardGuid> = self
            .living_characters(who)
            .into_iter()
            .filter(|card| !planned.contains(card))
            .collect();
        if newcomers.is_empty() {
            return;
        }

        for card in newcomers {
            let skills = self.row_skills(who, card);
            let field = &mut self.fields[who.index()];
            field.round_planned.insert(card);
            if let Some(skills) = skills {
                field.intentions.insert(card, skills);
            }
        }

        let intentions = self.fields[who.index()].intentions.clone();
        self.open_pack(ActionKind::SendMessage, None);
        self.emit(Msg::PveIntentionInfo {
            intentions: intentions.into_iter().collect(),
        });
    }

    /// The skills of `card`'s starting slot in this round's row, if the pack has one.
    fn row_skills(&self, who: Controller, card: CardGuid) -> Option<Vec<SkillId>> {
        let seat = &self.seats[who.index()];
        let slot = seat
            .starting_characters
            .iter()
            .position(|guid| *guid == card)?;
        let plan = &seat.intentions;

        plan.iter()
            .find(|row| row.round == self.round && row.slot == slot)
            .map(|row| row.skills.clone())
    }

    /// Official `onCardModifiedBlockAttackCard`: a forbidden-attack card ends its holder's plan.
    pub(crate) fn on_attached(&mut self, catalog: &CardCatalog, holder: CardGuid, card: CardGuid) {
        let def = catalog.card(self.cards[&card].id);
        if !def.is_some_and(|def| def.tags.iter().any(|tag| tag.0 == FORBIDDEN_ATTACK)) {
            return;
        }

        self.drop_intentions(holder);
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
    use open_shen_resources::GcgCardType;

    use crate::ids::{CardGuid, Controller, SkillId};
    use crate::output::{Msg, Pack};
    use crate::script::{Place, Target};
    use crate::setup::{DuelSetup, PlannedIntention};
    use crate::state::{Duel, Life};
    use crate::testing::{
        T0, create, give_omni, msgs, pass_round, set_hp, setup, started, to_main, with_card,
    };
    use crate::{CardCatalog, Operation};

    const BLOCK: u32 = 900_001;
    const IMMUNE: u32 = 900_002;
    const ON_ACTIVE: Place = Place::Status { on: Target::Active };

    fn blocking_catalog() -> CardCatalog {
        with_card(CardCatalog::for_tests(), BLOCK, GcgCardType::State, "")
            .tags(BLOCK, &["GCG_TAG_FORBIDDEN_ATTACK"])
            .card(IMMUNE, GcgCardType::State, &[], &[])
            .tags(IMMUNE, &["GCG_TAG_IMMUNE_CONTROL"])
            .build()
    }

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

    #[test]
    fn a_character_revived_after_the_roll_takes_its_row_when_its_sides_turn_opens() {
        let catalog = CardCatalog::for_tests().build();
        let setup = planned(&[(1, 0, &[11011]), (1, 1, &[12011])]);
        let mut duel = started(&catalog, setup, 1);
        let revived = slot(&duel, 1);
        set_hp(&mut duel, revived, 0);
        to_main(&catalog, &mut duel, [0, 0]);
        assert!(!duel.field(Controller::B).intentions.contains_key(&revived));
        let character = duel.character_mut(revived).unwrap();
        character.hp = 5;
        character.life = Life::Alive;

        let packs = duel
            .apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        let expected = vec![
            (slot(&duel, 0), vec![SkillId(11011)]),
            (revived, vec![SkillId(12011)]),
        ];
        assert_eq!(infos(&packs), [&expected]);
        assert_eq!(
            duel.field(Controller::B).intentions,
            expected.into_iter().collect()
        );
    }

    /// Moves `duel`'s B slot 1 into slot 0 the way an Overloaded swap does.
    fn swap_first_two(duel: &mut Duel) {
        let field = &mut duel.fields[Controller::B.index()];
        field.characters.swap(0, 1);
        field.active = Some(1);
    }

    #[test]
    fn a_swapped_character_keeps_its_starting_slots_row_next_round() {
        let catalog = CardCatalog::for_tests().build();
        let setup = planned(&[(2, 0, &[11011]), (2, 1, &[12013])]);
        let mut duel = started(&catalog, setup, 1);
        to_main(&catalog, &mut duel, [0, 0]);
        let (first, second) = (slot(&duel, 0), slot(&duel, 1));
        swap_first_two(&mut duel);

        pass_round(&catalog, &mut duel);

        let expected = [
            (first, vec![SkillId(11011)]),
            (second, vec![SkillId(12013)]),
        ];
        assert_eq!(
            duel.field(Controller::B).intentions,
            expected.into_iter().collect()
        );
    }

    #[test]
    fn a_swapped_newcomer_takes_its_starting_slots_row() {
        let catalog = CardCatalog::for_tests().build();
        let setup = planned(&[(1, 0, &[11011]), (1, 1, &[12011])]);
        let mut duel = started(&catalog, setup, 1);
        let revived = slot(&duel, 1);
        set_hp(&mut duel, revived, 0);
        to_main(&catalog, &mut duel, [0, 0]);
        swap_first_two(&mut duel);
        let character = duel.character_mut(revived).unwrap();
        character.hp = 5;
        character.life = Life::Alive;

        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        assert_eq!(
            duel.field(Controller::B).intentions[&revived],
            [SkillId(12011)]
        );
    }

    #[test]
    fn a_turn_opening_with_no_newcomer_announces_nothing() {
        let catalog = CardCatalog::for_tests().build();
        let setup = planned(&[(1, 0, &[11011]), (1, 1, &[12011])]);
        let mut duel = started(&catalog, setup, 1);
        to_main(&catalog, &mut duel, [0, 0]);

        let packs = duel
            .apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        assert!(infos(&packs).is_empty());
    }

    #[test]
    fn a_forbidden_attack_status_drops_the_holders_rest_even_through_immune_control() {
        let catalog = blocking_catalog();
        let setup = planned(&[(1, 0, &[11011, 11012]), (1, 1, &[12011])]);
        let mut duel = started(&catalog, setup, 1);
        to_main(&catalog, &mut duel, [0, 0]);
        let holder = slot(&duel, 0);
        create(&mut duel, &catalog, Controller::B, IMMUNE, ON_ACTIVE);
        duel.log.clear();

        create(&mut duel, &catalog, Controller::B, BLOCK, ON_ACTIVE);

        let expected = vec![(holder, vec![SkillId(11011), SkillId(11012)])];
        assert_eq!(removals(&duel.log), [&expected]);
        assert!(!duel.field(Controller::B).intentions.contains_key(&holder));
        assert!(
            duel.field(Controller::B)
                .intentions
                .contains_key(&slot(&duel, 1))
        );
    }

    #[test]
    fn a_status_without_the_tag_leaves_the_intention() {
        let catalog = blocking_catalog();
        let setup = planned(&[(1, 0, &[11011])]);
        let mut duel = started(&catalog, setup, 1);
        to_main(&catalog, &mut duel, [0, 0]);

        create(&mut duel, &catalog, Controller::B, IMMUNE, ON_ACTIVE);

        assert!(removals(&duel.log).is_empty());
        assert_eq!(
            duel.field(Controller::B).intentions[&slot(&duel, 0)],
            [SkillId(11011)]
        );
    }

    #[test]
    fn a_blocked_character_gets_no_new_intention_until_the_next_roll() {
        let catalog = blocking_catalog();
        let setup = planned(&[(1, 0, &[11011]), (2, 0, &[11012])]);
        let mut duel = started(&catalog, setup, 1);
        to_main(&catalog, &mut duel, [0, 0]);
        create(&mut duel, &catalog, Controller::B, BLOCK, ON_ACTIVE);

        let packs = duel
            .apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        assert!(infos(&packs).is_empty());
        assert!(duel.field(Controller::B).intentions.is_empty());
    }

    #[test]
    fn a_monster_attacks_without_dice_and_still_pays_energy() {
        let catalog = CardCatalog::for_tests().build();
        let setup = planned(&[(1, 0, &[11013])]);
        let mut duel = started(&catalog, setup, 1);
        to_main(&catalog, &mut duel, [0, 0]);
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();
        let attacker = slot(&duel, 0);
        duel.character_mut(attacker).unwrap().energy = 2;
        let dice = duel.field(Controller::B).dice.len();

        let burst = Operation::Attack {
            skill: SkillId(11013),
            dice: Vec::new(),
        };
        duel.apply(&catalog, Controller::B, burst, T0).unwrap();

        assert_eq!(duel.field(Controller::B).dice.len(), dice);
        assert_eq!(duel.character(attacker).unwrap().energy, 0);
    }

    #[test]
    fn a_monster_switches_without_dice() {
        let catalog = CardCatalog::for_tests().build();
        let setup = planned(&[(1, 0, &[11011])]);
        let mut duel = started(&catalog, setup, 1);
        to_main(&catalog, &mut duel, [0, 0]);
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();
        give_omni(&mut duel, Controller::B, 0);

        let switch = Operation::SelectOnStage {
            character: slot(&duel, 1),
            dice: Vec::new(),
        };
        duel.apply(&catalog, Controller::B, switch, T0).unwrap();

        assert_eq!(duel.active(Controller::B), Some(slot(&duel, 1)));
    }

    #[test]
    fn a_seat_without_a_plan_still_pays_dice_to_attack() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, setup(), 1);
        to_main(&catalog, &mut duel, [0, 0]);

        let normal = Operation::Attack {
            skill: SkillId(11011),
            dice: Vec::new(),
        };
        let refused = duel.apply(&catalog, Controller::A, normal, T0);

        assert!(refused.is_err());
    }
}
