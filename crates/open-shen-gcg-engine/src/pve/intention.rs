use crate::ai::{VirtualDice, plan_skills};
use crate::catalog::CardCatalog;
use crate::ids::{CardGuid, Controller, SkillId};
use crate::ops::FORBIDDEN_ATTACK;
use crate::state::{Duel, Life};
use crate::view::output::{ActionKind, Msg};

impl Duel {
    /// Plans the new round of each monster side.
    pub(crate) fn plan_intentions(&mut self, catalog: &CardCatalog) {
        for controller in Controller::ALL {
            let Some(rule) = self.seats[controller.index()].pve_rule else {
                continue;
            };

            let field = &mut self.fields[controller.index()];
            field.virtual_dice = VirtualDice::of_round(&rule, self.round);
            field.intentions.clear();
            field.round_planned.clear();

            self.plan_unplanned(catalog, controller);
            self.announce_intentions(controller);
        }
    }

    /// Plans characters living since the roll, as `who`'s turn opens.
    pub(crate) fn plan_newcomers(&mut self, catalog: &CardCatalog, who: Controller) {
        if self.plan_unplanned(catalog, who) {
            self.open_pack(ActionKind::SendMessage, None);
            self.announce_intentions(who);
        }
    }

    /// Plans the living characters that haven't planned this round, with the dice the others left.
    ///
    /// False when there were none.
    fn plan_unplanned(&mut self, catalog: &CardCatalog, who: Controller) -> bool {
        let Some(rule) = self.seats[who.index()].pve_rule else {
            return false;
        };

        let mut newcomers = self.living_from_active(who);
        newcomers.retain(|card| !self.fields[who.index()].round_planned.contains(card));

        let mut dice = self.fields[who.index()].virtual_dice;
        let plan = plan_skills(self, catalog, who, &rule, &newcomers, &mut dice);

        let field = &mut self.fields[who.index()];
        field.virtual_dice = dice;
        field.intentions.extend(plan);
        field.round_planned.extend(newcomers.iter().copied());

        !newcomers.is_empty()
    }

    fn announce_intentions(&mut self, who: Controller) {
        let intentions = self.fields[who.index()].intentions.clone();

        self.emit(Msg::PveIntentionInfo { intentions: intentions.into_iter().collect() });
    }

    /// `who`'s living characters in switch order, the active one first.
    pub(crate) fn living_from_active(&self, who: Controller) -> Vec<CardGuid> {
        let mut characters = self.switch_order_from_active(who);
        characters.retain(|card| self.life(*card) == Some(Life::Alive));

        characters
    }

    /// An intended skill the character uses comes off its intention.
    pub(crate) fn use_intended(&mut self, card: CardGuid, skill: SkillId) {
        let owner = self.owner(card).index();
        let Some(skills) = self.fields[owner].intentions.get_mut(&card) else {
            return;
        };

        let Some(position) = skills.iter().position(|intended| *intended == skill) else {
            return;
        };

        skills.remove(position);
        self.emit(Msg::PveIntentionChange { removed: vec![(card, vec![skill])] });
    }

    /// Is `who` the opponent of a `PVE` game, which plays its intentions dice free?
    pub fn is_monster(&self, who: Controller) -> bool {
        self.seats[who.index()].pve_rule.is_some()
    }

    /// A forbidden-attack card ends its holder's plan.
    pub(crate) fn on_attached(&mut self, catalog: &CardCatalog, holder: CardGuid, card: CardGuid) {
        let def = catalog.card(self.cards[&card].id);
        if !def.is_some_and(|def| def.tags.iter().any(|tag| tag.0 == FORBIDDEN_ATTACK)) {
            return;
        }

        self.drop_intentions(holder);
    }

    /// Forgets the plan of a character about to change its card, as its skills change too.
    ///
    /// The dice of the skills it had left come back, and it plans again as its side's turn opens.
    pub(crate) fn forget_plan(&mut self, catalog: &CardCatalog, card: CardGuid) {
        let owner = self.owner(card).index();
        let Some(rule) = self.seats[owner].pve_rule else {
            return;
        };

        let round_dice = VirtualDice::of_round(&rule, self.round);
        let field = &mut self.fields[owner];
        for skill in field.intentions.get(&card).into_iter().flatten() {
            let cost = catalog.skill(*skill).and_then(|def| def.cost.as_ref());
            field.virtual_dice = field.virtual_dice.refund(cost, round_dice);
        }

        field.round_planned.remove(&card);
        self.drop_intentions(card);
    }

    /// Drops whatever the character had left.
    pub(crate) fn drop_intentions(&mut self, card: CardGuid) {
        let owner = self.owner(card).index();
        let Some(skills) = self.fields[owner].intentions.remove(&card) else {
            return;
        };

        if !skills.is_empty() {
            self.emit(Msg::PveIntentionChange { removed: vec![(card, skills)] });
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::GcgCardType;

    use crate::ai::{AiTree, VirtualDice, decide};
    use crate::catalog::SkillTag;
    use crate::dice::{CostKind, DieFace, Element};
    use crate::ids::{CardGuid, CardId, Controller, SkillId};
    use crate::script::{Effect, Place, Target};
    use crate::setup::{DuelSetup, PveRule, ReserveCard};
    use crate::state::{Duel, Life};
    use crate::testing::{
        T0, TestCatalog, create, give_omni, msgs, pass_round, run, set_hp, setup, started, to_main,
        with_card,
    };
    use crate::view::output::{Msg, Pack};
    use crate::{CardCatalog, GmChange, Operation};

    const BLOCK: u32 = 900_001;
    const IMMUNE: u32 = 900_002;
    const ON_ACTIVE: Place = Place::Status { on: Target::Active };
    const CHANGER: u32 = 900_003;
    /// What slot 0's 1101 turns into, with a Normal Attack of its own and nothing else.
    const CHANGED: u32 = 1102;
    const CHANGED_NORMAL: u32 = 11021;
    const CHANGE: &str = r#"{"type": "Henshin", "pairs": [[1101, 1102]]}"#;

    fn blocking_catalog() -> CardCatalog {
        with_card(CardCatalog::for_tests(), BLOCK, GcgCardType::State, "")
            .tags(BLOCK, &["GCG_TAG_FORBIDDEN_ATTACK"])
            .card(IMMUNE, GcgCardType::State, &[], &[])
            .tags(IMMUNE, &["GCG_TAG_IMMUNE_CONTROL"])
            .build()
    }

    /// B is a monster side on the default rule.
    fn monster_setup() -> DuelSetup {
        let mut setup = setup();
        setup.seats[Controller::B.index()].pve_rule = Some(PveRule::default());

        setup
    }

    /// `monster_setup` on A's first turn, B's slots intending `plan` alone.
    fn planned(catalog: &CardCatalog, plan: &[(usize, &[u32])]) -> Duel {
        let mut duel = started(catalog, monster_setup(), 1);
        to_main(catalog, &mut duel, [0, 0]);
        let intentions = plan
            .iter()
            .map(|(at, skills)| (slot(&duel, *at), skill_ids(skills)))
            .collect();
        duel.fields[Controller::B.index()].intentions = intentions;

        duel
    }

    fn skill_ids(skills: &[u32]) -> Vec<SkillId> {
        skills.iter().copied().map(SkillId).collect()
    }

    /// Keeps both hands, puts slot 0 on stage and returns the packs that open the dice.
    fn to_dice(catalog: &CardCatalog, duel: &mut Duel) -> Vec<Pack> {
        for controller in Controller::ALL {
            let op = Operation::Redraw { cards: Vec::new() };
            duel.apply(catalog, controller, op, T0).unwrap();
        }

        let mut packs = Vec::new();
        for controller in Controller::ALL {
            let character = duel.field(controller).characters[0];
            let op = Operation::SelectOnStage { character, dice: Vec::new() };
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
    fn a_monster_side_announces_its_plan_after_both_rolls() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, monster_setup(), 1);

        let packs = to_dice(&catalog, &mut duel);

        let expected = vec![
            (slot(&duel, 0), vec![SkillId(11012)]),
            (slot(&duel, 1), vec![SkillId(12011)]),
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
    fn a_monster_side_plans_every_round_anew_with_that_rounds_dice() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = planned(&catalog, &[(2, &[13011])]);
        let of_round_1 = vec![
            (slot(&duel, 0), vec![SkillId(11012)]),
            (slot(&duel, 1), vec![SkillId(12011)]),
        ];
        let mut of_round_4 = of_round_1.clone();
        of_round_4.push((slot(&duel, 2), vec![SkillId(13012)]));

        let round_2 = pass_round(&catalog, &mut duel);
        pass_round(&catalog, &mut duel);
        let round_4 = pass_round(&catalog, &mut duel);

        assert_eq!(infos(&round_2), [&of_round_1]);
        assert_eq!(infos(&round_4), [&of_round_4]);
    }

    #[test]
    fn a_side_without_a_rule_announces_nothing() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, setup(), 1);

        let packs = to_dice(&catalog, &mut duel);

        assert!(infos(&packs).is_empty());
    }

    #[test]
    fn using_an_intended_skill_takes_it_off_before_the_skill_runs() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = planned(&catalog, &[(0, &[11011, 11012, 11011])]);
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();
        give_omni(&mut duel, Controller::B, 8);

        let attack = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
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
        let mut duel = planned(&catalog, &[(0, &[11012])]);
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();
        give_omni(&mut duel, Controller::B, 8);

        let attack = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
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
        let mut duel = planned(&catalog, &[(0, &[11011, 11012]), (1, &[12011])]);
        let target = slot(&duel, 0);
        set_hp(&mut duel, target, 1);
        give_omni(&mut duel, Controller::A, 8);

        let attack = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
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
    fn a_character_revived_after_the_roll_plans_with_the_dice_the_others_left() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, monster_setup(), 1);
        let (first, revived) = (slot(&duel, 0), slot(&duel, 1));
        set_hp(&mut duel, revived, 0);
        let last = slot(&duel, 2);
        set_hp(&mut duel, last, 0);
        to_main(&catalog, &mut duel, [0, 0]);
        let after_the_roll = duel.field(Controller::B).intentions.clone();
        let character = duel.character_mut(revived).unwrap();
        character.hp = 5;
        character.life = Life::Alive;
        duel.fields[Controller::B.index()].virtual_dice =
            VirtualDice::of_round(&PveRule::default(), 1);

        let packs = duel
            .apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        assert_eq!(
            after_the_roll,
            [(first, vec![SkillId(11012), SkillId(11011)])].into()
        );
        let expected = vec![
            (first, vec![SkillId(11012), SkillId(11011)]),
            (revived, vec![SkillId(12012), SkillId(12011)]),
        ];
        assert_eq!(infos(&packs), [&expected]);
    }

    #[test]
    fn a_newcomer_plans_nothing_once_the_dice_are_used_up() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, monster_setup(), 1);
        let revived = slot(&duel, 2);
        set_hp(&mut duel, revived, 0);
        to_main(&catalog, &mut duel, [0, 0]);
        let character = duel.character_mut(revived).unwrap();
        character.hp = 5;
        character.life = Life::Alive;

        let packs = duel
            .apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        assert_eq!(infos(&packs).len(), 1);
        assert!(!duel.field(Controller::B).intentions.contains_key(&revived));
    }

    #[test]
    fn a_reserve_card_that_joined_plans_in_the_next_round() {
        let catalog = CardCatalog::for_tests().build();
        let mut setup = monster_setup();
        setup.seats[Controller::B.index()].reserve =
            vec![ReserveCard { id: CardId(1701), cond_count: 2 }];
        let mut duel = started(&catalog, setup, 1);
        to_main(&catalog, &mut duel, [0, 0]);
        let fallen = slot(&duel, 1);
        set_hp(&mut duel, fallen, 0);
        duel.fresh_defeats.push(fallen);
        duel.resolve(&catalog, Vec::new());
        duel.fields[Controller::B.index()].active = Some(3);

        pass_round(&catalog, &mut duel);

        let joined = slot(&duel, 3);
        assert_eq!(
            duel.field(Controller::B).intentions[&joined],
            [SkillId(17012)]
        );
    }

    #[test]
    fn a_turn_opening_with_no_newcomer_announces_nothing() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = planned(&catalog, &[(0, &[11011]), (1, &[12011])]);

        let packs = duel
            .apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        assert!(infos(&packs).is_empty());
    }

    #[test]
    fn a_forbidden_attack_status_drops_the_holders_rest_even_through_immune_control() {
        let catalog = blocking_catalog();
        let mut duel = planned(&catalog, &[(0, &[11011, 11012]), (1, &[12011])]);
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
        let mut duel = planned(&catalog, &[(0, &[11011])]);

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
        let mut duel = planned(&catalog, &[(0, &[11011])]);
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
        let mut duel = planned(&catalog, &[(0, &[11013])]);
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();
        let attacker = slot(&duel, 0);
        duel.character_mut(attacker).unwrap().energy = 2;
        let dice = duel.field(Controller::B).dice.len();

        let burst = Operation::Attack { skill: SkillId(11013), dice: Vec::new() };
        duel.apply(&catalog, Controller::B, burst, T0).unwrap();

        assert_eq!(duel.field(Controller::B).dice.len(), dice);
        assert_eq!(duel.character(attacker).unwrap().energy, 0);
    }

    #[test]
    fn a_monster_switches_without_dice() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = planned(&catalog, &[(0, &[11011])]);
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();
        give_omni(&mut duel, Controller::B, 0);

        let switch = Operation::SelectOnStage { character: slot(&duel, 1), dice: Vec::new() };
        duel.apply(&catalog, Controller::B, switch, T0).unwrap();

        assert_eq!(duel.active(Controller::B), Some(slot(&duel, 1)));
    }

    #[test]
    fn a_seat_without_a_rule_still_pays_dice_to_attack() {
        let catalog = CardCatalog::for_tests().build();
        let mut duel = started(&catalog, setup(), 1);
        to_main(&catalog, &mut duel, [0, 0]);

        let normal = Operation::Attack { skill: SkillId(11011), dice: Vec::new() };
        let refused = duel.apply(&catalog, Controller::A, normal, T0);

        assert!(refused.is_err());
    }

    fn changing_catalog() -> TestCatalog {
        let cost = [
            (CostKind::Element(Element::Pyro), 1),
            (CostKind::Unaligned, 2),
        ];

        CardCatalog::for_tests()
            .character(CHANGED, 10, 2, Element::Pyro, &[CHANGED_NORMAL])
            .skill(
                CHANGED_NORMAL,
                "Effect_Damage_Fire_1",
                SkillTag::Normal,
                &cost,
                1,
            )
    }

    /// `changing_catalog` with a status that changes its holder at `point`.
    fn changing_at(point: &str) -> CardCatalog {
        let body = format!(r#""triggers": [{{"point": "{point}", "then": [{CHANGE}]}}]"#);

        with_card(changing_catalog(), CHANGER, GcgCardType::State, &body).build()
    }

    /// `changing_catalog` with 1101's Elemental Skill changing its user.
    fn self_changing_catalog() -> CardCatalog {
        let on_use = format!(r#"{{"name": "Test_Change", "on_use": [{CHANGE}]}}"#);
        let cost = [(CostKind::Element(Element::Cryo), 3)];

        changing_catalog()
            .skill(11012, "Test_Change", SkillTag::Elemental, &cost, 1)
            .script("Test_Change", &on_use)
            .build()
    }

    /// Slot 0 turns into `CHANGED`.
    fn change(duel: &mut Duel, catalog: &CardCatalog) {
        let effect: Effect = serde_json::from_str(CHANGE).unwrap();
        let this = slot(duel, 0);

        run(duel, catalog, this, effect);
    }

    #[test]
    fn a_changed_character_loses_its_old_plan_just_before_its_card_changes() {
        let catalog = changing_catalog().build();
        let mut duel = planned(&catalog, &[(0, &[11012, 11011]), (1, &[12011])]);
        duel.take_log();

        change(&mut duel, &catalog);

        let changed = slot(&duel, 0);
        let log = duel.take_log();
        let [
            Msg::PveIntentionChange { removed },
            Msg::CardHenshin { card, .. },
        ] = msgs(&log)[..]
        else {
            panic!("{log:?}");
        };
        assert_eq!(removed, &[(changed, vec![SkillId(11012), SkillId(11011)])]);
        assert_eq!((card.guid, card.id), (changed, CardId(CHANGED)));
        let left: Vec<_> = duel.field(Controller::B).intentions.keys().collect();
        assert_eq!(left, [&slot(&duel, 1)]);
    }

    #[test]
    fn a_character_changed_in_the_other_sides_turn_plans_its_new_skills_as_its_own_turn_opens() {
        let catalog = changing_catalog().build();
        let mut duel = started(&catalog, monster_setup(), 1);
        to_main(&catalog, &mut duel, [0, 0]);
        change(&mut duel, &catalog);

        let packs = duel
            .apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        let expected = vec![
            (slot(&duel, 0), vec![SkillId(CHANGED_NORMAL)]),
            (slot(&duel, 1), vec![SkillId(12011)]),
        ];
        assert_eq!(infos(&packs), [&expected]);
    }

    #[test]
    fn a_character_changed_as_the_round_starts_attacks_in_that_round() {
        let catalog = changing_at("RoundStart");
        let mut duel = planned(&catalog, &[]);
        create(&mut duel, &catalog, Controller::B, CHANGER, ON_ACTIVE);
        pass_round(&catalog, &mut duel);

        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        let attack = Operation::Attack { skill: SkillId(CHANGED_NORMAL), dice: Vec::new() };
        assert_eq!(
            decide(&duel, &catalog, AiTree::built_in(), Controller::B),
            attack
        );
    }

    #[test]
    fn a_character_changed_by_its_own_skill_spends_only_the_dice_of_the_skills_it_had_left() {
        let catalog = self_changing_catalog();
        let mut duel = planned(&catalog, &[(0, &[11012, 11011])]);
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        let attack = Operation::Attack { skill: SkillId(11012), dice: Vec::new() };
        let packs = duel.apply(&catalog, Controller::B, attack, T0).unwrap();

        let expected = vec![(slot(&duel, 0), vec![SkillId(CHANGED_NORMAL)])];
        assert_eq!(infos(&packs), [&expected]);
        assert_eq!(removals(&packs).len(), 2);
    }

    #[test]
    fn a_changed_character_plans_only_the_skills_its_round_had_left() {
        let catalog = changing_catalog().max_intentions(CHANGED, 1).build();
        let mut duel = planned(&catalog, &[(0, &[11011])]);
        let changed = slot(&duel, 0);
        let used = (changed, SkillId(11012));
        let field = &mut duel.fields[Controller::B.index()];
        field.round_vars.skill_uses.insert(used, 1);
        change(&mut duel, &catalog);

        let packs = duel
            .apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        assert_eq!(infos(&packs), [&Vec::new()]);
    }

    /// Up to A's second turn, right after B's active character changed itself.
    fn operations_to_the_change(duel: &Duel) -> Vec<(Controller, Operation)> {
        let mut operations = Vec::new();
        for side in Controller::ALL {
            operations.push((side, Operation::Redraw { cards: Vec::new() }));
        }

        for side in Controller::ALL {
            let character = duel.field(side).characters[0];
            let pick = Operation::SelectOnStage { character, dice: Vec::new() };
            operations.push((side, pick));
        }

        for side in Controller::ALL {
            operations.push((side, Operation::Reroll { dice: Vec::new() }));
        }

        let omni = GmChange::SetDice { faces: vec![DieFace::Omni; 8] };
        let normal = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        let changing = Operation::Attack { skill: SkillId(11012), dice: Vec::new() };
        operations.push((Controller::A, Operation::Gm(omni)));
        operations.push((Controller::A, normal));
        operations.push((Controller::B, changing));

        operations
    }

    #[test]
    fn a_duel_resumed_right_after_a_change_plans_the_new_card_as_the_saved_one_does() {
        let catalog = self_changing_catalog();
        let mut duel = started(&catalog, monster_setup(), 1);
        let operations = operations_to_the_change(&duel);
        let saved_setup = monster_setup().to_bin();
        let mut resumed = started(&catalog, DuelSetup::from_bin(saved_setup).unwrap(), 1);
        for (side, operation) in operations {
            let saved = Operation::from_bin(operation.to_bin()).unwrap();
            duel.apply(&catalog, side, operation, T0).unwrap();
            resumed.apply(&catalog, side, saved, T0).unwrap();
        }

        let changed = slot(&duel, 0);
        assert_eq!(duel.cards[&changed].id, CardId(CHANGED));
        assert!(!duel.field(Controller::B).intentions.contains_key(&changed));
        assert_eq!(resumed.fields, duel.fields);

        let [packs, resumed_packs] = [&mut duel, &mut resumed].map(|duel| {
            duel.apply(&catalog, Controller::A, Operation::Pass, T0)
                .unwrap()
        });

        assert_eq!(infos(&packs).len(), 1);
        assert_eq!(resumed_packs, packs);
    }

    #[test]
    fn a_character_changed_in_the_end_phase_plans_once_with_the_new_rounds_dice() {
        let catalog = changing_at("EndPhase");
        let mut duel = planned(&catalog, &[(0, &[11012])]);
        create(&mut duel, &catalog, Controller::B, CHANGER, ON_ACTIVE);

        let packs = pass_round(&catalog, &mut duel);

        let changed = slot(&duel, 0);
        assert_eq!(removals(&packs), [&vec![(changed, vec![SkillId(11012)])]]);
        let expected = vec![
            (changed, vec![SkillId(CHANGED_NORMAL)]),
            (slot(&duel, 1), vec![SkillId(12012)]),
        ];
        assert_eq!(infos(&packs), [&expected]);
    }

    #[test]
    fn a_character_changed_while_it_cannot_attack_plans_nothing_until_the_next_roll() {
        let catalog = with_card(changing_catalog(), BLOCK, GcgCardType::State, "")
            .tags(BLOCK, &["GCG_TAG_FORBIDDEN_ATTACK"])
            .build();
        let mut duel = planned(&catalog, &[(0, &[11012]), (1, &[12011])]);
        create(&mut duel, &catalog, Controller::B, BLOCK, ON_ACTIVE);
        change(&mut duel, &catalog);

        let packs = duel
            .apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        let expected = vec![(slot(&duel, 1), vec![SkillId(12011)])];
        assert_eq!(infos(&packs), [&expected]);
    }
}
