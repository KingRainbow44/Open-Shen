//! The reaction skills, the cards they create and the Heated Battle Mode rules, where missing.

use std::collections::BTreeMap;

use open_shen_resources::GcgTables;

/// Open Shen's reading of the 7.2 client's rule text by `skillJson`, not recovered configs.
const SCRIPTS: [(&str, &str); 48] = [
    ("Reaction_101", include_str!("reactions/Reaction_101.json")),
    ("Reaction_102", include_str!("reactions/Reaction_102.json")),
    ("Reaction_103", include_str!("reactions/Reaction_103.json")),
    ("Reaction_104", include_str!("reactions/Reaction_104.json")),
    ("Reaction_105", include_str!("reactions/Reaction_105.json")),
    ("Reaction_106", include_str!("reactions/Reaction_106.json")),
    ("Reaction_107", include_str!("reactions/Reaction_107.json")),
    ("Reaction_108", include_str!("reactions/Reaction_108.json")),
    ("Reaction_109", include_str!("reactions/Reaction_109.json")),
    ("Reaction_110", include_str!("reactions/Reaction_110.json")),
    ("Reaction_111", include_str!("reactions/Reaction_111.json")),
    ("Reaction_115", include_str!("reactions/Reaction_115.json")),
    ("Reaction_116", include_str!("reactions/Reaction_116.json")),
    ("Reaction_117", include_str!("reactions/Reaction_117.json")),
    (
        "Reaction_1061",
        include_str!("reactions/Reaction_1061.json"),
    ),
    (
        "Reaction_1151",
        include_str!("reactions/Reaction_1151.json"),
    ),
    (
        "Reaction_1161",
        include_str!("reactions/Reaction_1161.json"),
    ),
    (
        "Reaction_1171",
        include_str!("reactions/Reaction_1171.json"),
    ),
    ("Reaction_121", include_str!("reactions/Reaction_121.json")),
    ("Reaction_122", include_str!("reactions/Reaction_122.json")),
    ("Reaction_123", include_str!("reactions/Reaction_123.json")),
    ("Reaction_124", include_str!("reactions/Reaction_124.json")),
    ("Reaction_125", include_str!("reactions/Reaction_125.json")),
    ("Reaction_126", include_str!("reactions/Reaction_126.json")),
    ("Reaction_127", include_str!("reactions/Reaction_127.json")),
    ("Reaction_128", include_str!("reactions/Reaction_128.json")),
    ("Reaction_129", include_str!("reactions/Reaction_129.json")),
    ("Reaction_130", include_str!("reactions/Reaction_130.json")),
    ("Reaction_131", include_str!("reactions/Reaction_131.json")),
    ("Reaction_135", include_str!("reactions/Reaction_135.json")),
    ("Reaction_136", include_str!("reactions/Reaction_136.json")),
    ("Reaction_137", include_str!("reactions/Reaction_137.json")),
    (
        "Reaction_1311",
        include_str!("reactions/Reaction_1311.json"),
    ),
    (
        "Reaction_1331",
        include_str!("reactions/Reaction_1331.json"),
    ),
    (
        "Reaction_1391",
        include_str!("reactions/Reaction_1391.json"),
    ),
    (
        "Reaction_1442",
        include_str!("reactions/Reaction_1442.json"),
    ),
    (
        "Reaction_1501",
        include_str!("reactions/Reaction_1501.json"),
    ),
    (
        "Reaction_1511",
        include_str!("reactions/Reaction_1511.json"),
    ),
    (
        "Reaction_1512",
        include_str!("reactions/Reaction_1512.json"),
    ),
    (
        "Effect_Fix_Paimon_8",
        include_str!("effects/Effect_Fix_Paimon_8.json"),
    ),
    (
        "Effect_Fix_Paimon_4",
        include_str!("effects/Effect_Fix_Paimon_4.json"),
    ),
    (
        "Effect_Fix_Random_4",
        include_str!("effects/Effect_Fix_Random_4.json"),
    ),
    (
        "Card_Rule_5102011",
        include_str!("rules/Card_Rule_5102011.json"),
    ),
    (
        "Card_Rule_5102021",
        include_str!("rules/Card_Rule_5102021.json"),
    ),
    (
        "Card_Rule_5103011",
        include_str!("rules/Card_Rule_5103011.json"),
    ),
    (
        "Card_Rule_5103012",
        include_str!("rules/Card_Rule_5103012.json"),
    ),
    (
        "Card_Rule_5104011",
        include_str!("rules/Card_Rule_5104011.json"),
    ),
    (
        "_Global_LifeAsShield",
        include_str!("rules/_Global_LifeAsShield.json"),
    ),
];

/// The pack's scripts plus each built-in a skill row names that the pack lacks.
pub(crate) fn with_builtins(tables: &GcgTables) -> BTreeMap<String, Box<[u8]>> {
    let mut files = tables.scripts.clone();
    for row in tables.skills.iter() {
        let builtin = SCRIPTS.iter().find(|(name, _)| *name == row.skill_json);
        if let Some((name, json)) = builtin {
            files
                .entry((*name).to_owned())
                .or_insert_with(|| Box::from(json.as_bytes()));
        }
    }

    files
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    use open_shen_resources::{GcgCardType, PackDir, ResourcesConfig};

    use super::*;
    use crate::catalog::{CardCatalog, SkillRun, SkillTag};
    use crate::damage::DamageElement;
    use crate::damage::reaction::Aura;
    use crate::dice::{CostKind, DieFace, Element};
    use crate::error::OpError;
    use crate::ids::{CardGuid, CardId, Controller, RuleId, SkillId, TokenKey};
    use crate::ops::Operation;
    use crate::phase::Awaiting;
    use crate::script::Side;
    use crate::script::SkillScript;
    use crate::script::{Effect, Place, Target, Value};
    use crate::setup::DuelMode;
    use crate::state::Duel;
    use crate::testing::{
        T0, TestCatalog, add_to_hand, create, give_omni, in_main, msgs, pass_round, run, set_hp,
        setup, started, to_main,
    };
    use crate::view::output::{Msg, Pack};

    use Element::{Anemo, Cryo, Dendro, Electro, Geo, Hydro, Pyro};

    const RULE_2: [u32; 17] = [
        101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 116, 117,
    ];
    /// The 7.2 `GCGElementReactionExcelConfigData` rows of rules 1 and 2.
    const ROWS: [(u32, Element, Element); 17] = [
        (101, Cryo, Pyro),
        (102, Hydro, Pyro),
        (103, Electro, Pyro),
        (104, Electro, Cryo),
        (105, Electro, Hydro),
        (106, Cryo, Hydro),
        (107, Cryo, Anemo),
        (108, Hydro, Anemo),
        (109, Pyro, Anemo),
        (110, Electro, Anemo),
        (111, Cryo, Geo),
        (112, Hydro, Geo),
        (113, Pyro, Geo),
        (114, Electro, Geo),
        (115, Pyro, Dendro),
        (116, Hydro, Dendro),
        (117, Electro, Dendro),
    ];
    const FROZEN: u32 = 106;
    const CRYSTALLIZE: u32 = 111;
    const BURNING_FLAME: u32 = 115;
    const DENDRO_CORE: u32 = 116;
    const CATALYZING_FIELD: u32 = 117;

    /// The test catalog with the 7.2 reaction rows, skills and created cards on its rule.
    fn reactions() -> TestCatalog {
        let mut catalog = CardCatalog::for_tests().rule(TestCatalog::RULE.0, 2, &RULE_2);
        for (id, first, second) in ROWS {
            let script = match id {
                112..=114 => "Reaction_111".to_owned(),
                _ => format!("Reaction_{id}"),
            };
            catalog = catalog.reaction(id, first, second, id).skill(
                id,
                &script,
                SkillTag::Passive,
                &[],
                0,
            );
        }

        let created = [
            (FROZEN, GcgCardType::State, 1061, "Reaction_1061"),
            (
                CRYSTALLIZE,
                GcgCardType::OnStage,
                10,
                "_Global_LifeAsShield",
            ),
            (BURNING_FLAME, GcgCardType::Summon, 1151, "Reaction_1151"),
            (DENDRO_CORE, GcgCardType::OnStage, 1161, "Reaction_1161"),
            (
                CATALYZING_FIELD,
                GcgCardType::OnStage,
                1171,
                "Reaction_1171",
            ),
        ];
        for (card, card_type, skill, script) in created {
            catalog = catalog
                .skill(skill, script, SkillTag::Passive, &[], 0)
                .card(card, card_type, &[], &[skill]);
        }

        catalog.tags(FROZEN, &["GCG_TAG_FORBIDDEN_ATTACK"])
    }

    fn foes(duel: &Duel) -> Vec<CardGuid> {
        duel.field(Controller::B).characters.clone()
    }

    fn hp(duel: &Duel) -> Vec<u32> {
        foes(duel)
            .iter()
            .map(|guid| duel.character(*guid).unwrap().hp)
            .collect()
    }

    fn put_aura(duel: &mut Duel, catalog: &CardCatalog, target: CardGuid, element: Element) {
        let aura = &mut duel.character_mut(target).unwrap().aura;
        aura.apply(element, catalog.reactions(), &[]);
    }

    /// `A`'s active character deals `amount` of `element` to `target`.
    fn hit(duel: &mut Duel, catalog: &CardCatalog, element: Element, amount: i32, target: Target) {
        let a = duel.active(Controller::A).unwrap();
        let effect = Effect::Damage {
            element: DamageElement::Of(element),
            amount: Value::Const(amount),
            target,
        };
        run(duel, catalog, a, effect);
    }

    fn of(duel: &Duel, cards: &[CardGuid], id: u32) -> Option<CardGuid> {
        cards
            .iter()
            .copied()
            .find(|card| duel.cards[card].id == CardId(id))
    }

    fn token(duel: &Duel, card: CardGuid, token: TokenKey) -> Option<i32> {
        duel.cards[&card].tokens.get(&token).copied()
    }

    #[test]
    fn melt_and_vaporize_add_two_to_the_hit_either_way_round() {
        let catalog = reactions().build();
        for (aura, incoming) in [(Cryo, Pyro), (Pyro, Cryo), (Hydro, Pyro), (Pyro, Hydro)] {
            let mut duel = in_main(&catalog, [0, 0]);
            let target = foes(&duel)[0];
            put_aura(&mut duel, &catalog, target, aura);

            hit(&mut duel, &catalog, incoming, 1, Target::OpponentActive);

            assert_eq!(hp(&duel), [7, 10, 10], "{aura:?} then {incoming:?}");
            assert!(duel.character(target).unwrap().aura.is_empty());
        }
    }

    #[test]
    fn overloaded_adds_two_and_switches_the_targets_side_to_its_next_character() {
        let catalog = reactions().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let foes = foes(&duel);
        put_aura(&mut duel, &catalog, foes[0], Electro);

        hit(&mut duel, &catalog, Pyro, 1, Target::OpponentActive);

        assert_eq!(hp(&duel), [7, 10, 10]);
        assert_eq!(duel.active(Controller::B), Some(foes[1]));
        assert_eq!(
            duel.active(Controller::A),
            Some(duel.field(Controller::A).characters[0])
        );
    }

    #[test]
    fn overloaded_on_a_standby_or_defeated_target_switches_nothing() {
        let catalog = reactions().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let foes = foes(&duel);
        put_aura(&mut duel, &catalog, foes[1], Electro);
        put_aura(&mut duel, &catalog, foes[0], Electro);
        set_hp(&mut duel, foes[0], 2);

        hit(&mut duel, &catalog, Pyro, 1, Target::OpponentStandby);
        let after_standby = duel.active(Controller::B);
        hit(&mut duel, &catalog, Pyro, 1, Target::OpponentActive);

        assert_eq!(after_standby, Some(foes[0]));
        assert_eq!(hp(&duel), [0, 7, 9]);
        assert_eq!(duel.active(Controller::B), Some(foes[0]));
    }

    #[test]
    fn superconduct_and_electro_charged_add_one_and_pierce_the_targets_side_for_one() {
        let catalog = reactions().build();
        for aura in [Cryo, Hydro] {
            let mut duel = in_main(&catalog, [0, 0]);
            let target = foes(&duel)[0];
            put_aura(&mut duel, &catalog, target, aura);

            hit(&mut duel, &catalog, Electro, 1, Target::OpponentActive);

            assert_eq!(hp(&duel), [8, 9, 9], "{aura:?}");
            let own_hp: Vec<u32> = duel
                .field(Controller::A)
                .characters
                .iter()
                .map(|guid| duel.character(*guid).unwrap().hp)
                .collect();
            assert_eq!(own_hp, [10, 10, 10]);
        }
    }

    #[test]
    fn frozen_adds_one_and_stops_the_target_attacking_until_the_round_ends() {
        let catalog = reactions().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let target = foes(&duel)[0];
        put_aura(&mut duel, &catalog, target, Cryo);

        hit(&mut duel, &catalog, Hydro, 1, Target::OpponentActive);
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();
        give_omni(&mut duel, Controller::B, 8);
        let attack = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };
        let refused = duel.apply(&catalog, Controller::B, attack, T0);

        assert_eq!(hp(&duel), [8, 10, 10]);
        let attachments = duel.character(target).unwrap().attachments.clone();
        assert!(of(&duel, &attachments, FROZEN).is_some());
        assert_eq!(
            refused.unwrap_err(),
            OpError::SkillUnavailable(SkillId(11011))
        );
        duel.apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();
        assert!(duel.character(target).unwrap().attachments.is_empty());
    }

    #[test]
    fn frozen_breaks_on_physical_or_pyro_damage_for_two_more_and_not_on_hydro() {
        let catalog = reactions().build();
        for (element, damage, breaks) in [
            (DamageElement::Physical, 3, true),
            (DamageElement::Of(Pyro), 3, true),
            (DamageElement::Of(Hydro), 1, false),
        ] {
            let mut duel = in_main(&catalog, [0, 0]);
            let target = foes(&duel)[0];
            put_aura(&mut duel, &catalog, target, Cryo);
            hit(&mut duel, &catalog, Hydro, 1, Target::OpponentActive);

            let a = duel.active(Controller::A).unwrap();
            let effect = Effect::Damage {
                element,
                amount: Value::Const(1),
                target: Target::OpponentActive,
            };

            run(&mut duel, &catalog, a, effect);

            assert_eq!(hp(&duel)[0], 8 - damage, "{element:?}");
            let attachments = duel.character(target).unwrap().attachments.clone();
            assert_eq!(
                of(&duel, &attachments, FROZEN).is_none(),
                breaks,
                "{element:?}"
            );
        }
    }

    #[test]
    fn swirl_spreads_one_of_the_swirled_element_to_the_rest_of_the_targets_side() {
        let catalog = reactions().build();
        for swirled in [Cryo, Hydro, Pyro, Electro] {
            let mut duel = in_main(&catalog, [0, 0]);
            let foes = foes(&duel);
            put_aura(&mut duel, &catalog, foes[0], swirled);

            hit(&mut duel, &catalog, Anemo, 1, Target::OpponentActive);

            assert_eq!(hp(&duel), [9, 9, 9], "{swirled:?}");
            assert!(duel.character(foes[0]).unwrap().aura.is_empty());

            for other in &foes[1..] {
                assert_eq!(duel.character(*other).unwrap().aura.elements(), [swirled]);
            }
        }
    }

    #[test]
    fn crystallize_adds_one_and_shields_the_attackers_side_up_to_two_points() {
        let catalog = reactions().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let target = foes(&duel)[0];

        let mut shields = Vec::new();
        for aura in [Cryo, Hydro, Electro] {
            put_aura(&mut duel, &catalog, target, aura);
            hit(&mut duel, &catalog, Geo, 1, Target::OpponentActive);
            let combat = duel.field(Controller::A).combat_statuses.clone();
            let crystal = of(&duel, &combat, CRYSTALLIZE).unwrap();
            shields.push(token(&duel, crystal, TokenKey::LIFE));
        }

        assert_eq!(hp(&duel), [4, 10, 10]);
        assert_eq!(shields, [Some(1), Some(2), Some(2)]);
        assert_eq!(duel.field(Controller::A).combat_statuses.len(), 1);
    }

    #[test]
    fn burning_adds_one_and_summons_a_flame_that_stacks_to_two_and_burns_at_the_end_phase() {
        let catalog = reactions().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let target = foes(&duel)[0];

        let mut usages = Vec::new();
        for incoming in [Pyro, Pyro, Pyro] {
            put_aura(&mut duel, &catalog, target, Dendro);
            hit(&mut duel, &catalog, incoming, 1, Target::OpponentActive);
            let summons = duel.field(Controller::A).summons.clone();
            let flame = of(&duel, &summons, BURNING_FLAME).unwrap();
            usages.push(token(&duel, flame, TokenKey::LIFE));
        }

        assert_eq!(hp(&duel), [4, 10, 10]);
        assert_eq!(usages, [Some(1), Some(2), Some(2)]);

        pass_round(&catalog, &mut duel);

        let flame = duel.field(Controller::A).summons[0];
        assert_eq!(hp(&duel), [3, 10, 10]);
        assert_eq!(token(&duel, flame, TokenKey::LIFE), Some(1));
    }

    #[test]
    fn bloom_adds_one_and_its_dendro_core_adds_two_to_the_next_pyro_or_electro_hit() {
        let catalog = reactions().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let target = foes(&duel)[0];
        put_aura(&mut duel, &catalog, target, Hydro);

        hit(&mut duel, &catalog, Dendro, 1, Target::OpponentActive);
        let combat = duel.field(Controller::A).combat_statuses.clone();
        let core = of(&duel, &combat, DENDRO_CORE).unwrap();
        hit(&mut duel, &catalog, Cryo, 1, Target::OpponentActive);
        hit(&mut duel, &catalog, Electro, 1, Target::OpponentStandby);
        let kept = duel.field(Controller::A).combat_statuses.contains(&core);
        duel.character_mut(target).unwrap().aura = Aura::default();
        hit(&mut duel, &catalog, Pyro, 1, Target::OpponentActive);

        assert!(kept);
        assert_eq!(hp(&duel), [10 - 2 - 1 - 3, 9, 9]);
        assert!(!duel.field(Controller::A).combat_statuses.contains(&core));
    }

    #[test]
    fn quicken_adds_one_and_its_catalyzing_field_adds_one_to_the_next_two_hits() {
        let catalog = reactions().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let target = foes(&duel)[0];
        put_aura(&mut duel, &catalog, target, Dendro);

        hit(&mut duel, &catalog, Electro, 1, Target::OpponentActive);
        let combat = duel.field(Controller::A).combat_statuses.clone();
        let field = of(&duel, &combat, CATALYZING_FIELD).unwrap();
        let usages = token(&duel, field, TokenKey::LIFE);
        for _ in 0..3 {
            hit(&mut duel, &catalog, Dendro, 1, Target::OpponentActive);
        }

        assert_eq!(usages, Some(2));
        assert_eq!(hp(&duel), [10 - 2 - 2 - 2 - 1, 10, 10]);
        assert!(duel.field(Controller::A).combat_statuses.is_empty());
    }

    #[test]
    fn every_reaction_of_the_rule_runs_and_the_duel_starts() {
        let catalog = reactions().build();
        let rule = catalog.rule(TestCatalog::RULE).unwrap();

        assert!(catalog.unrunnable_reactions(rule).is_empty());
        for (id, ..) in ROWS {
            assert_eq!(
                catalog.skill(SkillId(id)).unwrap().run,
                SkillRun::Script,
                "{id}"
            );
        }

        in_main(&catalog, [0, 0]);
    }

    const RULE_3: [u32; 17] = [
        121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135, 136, 137,
    ];
    const CATALYZING_STACKS: u32 = 131;
    const PERPETUAL_BURN: u32 = 133;
    const SHIELDS: u32 = 135;
    const FROSTBITE: u32 = 150;
    const STACKED_CORE: u32 = 151;
    const MASTERY: TokenKey = TokenKey::ABC_ELEMENT_MASTERY_ADD;

    /// The test catalog with rule 3's reaction rows, skills and created cards on its rule.
    fn rule_3() -> TestCatalog {
        let mut catalog = CardCatalog::for_tests().rule(TestCatalog::RULE.0, 2, &RULE_3);
        for (row, first, second) in ROWS {
            let id = row + 20;
            let script = match id {
                132..=134 => "Reaction_131".to_owned(),
                _ => format!("Reaction_{id}"),
            };
            catalog = catalog.reaction(id, first, second, id).skill(
                id,
                &script,
                SkillTag::Passive,
                &[],
                0,
            );
        }

        let created: [(u32, GcgCardType, &[u32]); 5] = [
            (CATALYZING_STACKS, GcgCardType::OnStage, &[1311]),
            (PERPETUAL_BURN, GcgCardType::State, &[1331, 1442]),
            (SHIELDS, GcgCardType::OnStage, &[10]),
            (FROSTBITE, GcgCardType::State, &[1501, 1391]),
            (STACKED_CORE, GcgCardType::OnStage, &[1511, 1512]),
        ];
        for (card, card_type, skills) in created {
            for skill in skills {
                let script = match skill {
                    10 => "_Global_LifeAsShield".to_owned(),
                    _ => format!("Reaction_{skill}"),
                };
                catalog = catalog.skill(*skill, &script, SkillTag::Passive, &[], 0);
            }
            catalog = catalog.card(card, card_type, &[], skills);
        }

        catalog
    }

    fn set_mastery(duel: &mut Duel, mastery: i32) {
        let a = duel.active(Controller::A).unwrap();
        let tokens = &mut duel.cards.get_mut(&a).unwrap().tokens;
        tokens.insert(MASTERY, mastery);
    }

    fn set_stacks(duel: &mut Duel, card: CardGuid, stacks: i32) {
        let tokens = &mut duel.cards.get_mut(&card).unwrap().tokens;
        tokens.insert(TokenKey::LIFE, stacks);
    }

    fn stacks(duel: &Duel, holder: CardGuid, id: u32) -> Option<i32> {
        let attachments = &duel.character(holder).unwrap().attachments;
        let card = of(duel, attachments, id)?;

        token(duel, card, TokenKey::LIFE)
    }

    fn combat_stacks(duel: &Duel, side: Controller, id: u32) -> Option<i32> {
        let combat = &duel.field(side).combat_statuses;
        let card = of(duel, combat, id)?;

        token(duel, card, TokenKey::LIFE)
    }

    /// `A`'s active character uses its 3 dice Normal Attack on Omni dice.
    fn a_attacks(duel: &mut Duel, catalog: &CardCatalog) -> Vec<Pack> {
        give_omni(duel, Controller::A, 3);
        let attack = Operation::Attack { skill: SkillId(11011), dice: vec![0, 1, 2] };

        duel.apply(catalog, Controller::A, attack, T0).unwrap()
    }

    #[test]
    fn rule_3_melt_and_vaporize_double_the_hit_and_add_it_again_per_8_mastery() {
        let catalog = rule_3().build();
        for (aura, incoming, mastery, left) in [
            (Cryo, Pyro, 0, 6),
            (Pyro, Hydro, 0, 6),
            (Cryo, Pyro, 7, 6),
            (Hydro, Pyro, 8, 4),
            (Pyro, Cryo, 16, 2),
        ] {
            let mut duel = in_main(&catalog, [0, 0]);
            let target = foes(&duel)[0];
            set_mastery(&mut duel, mastery);
            put_aura(&mut duel, &catalog, target, aura);

            hit(&mut duel, &catalog, incoming, 2, Target::OpponentActive);

            assert_eq!(
                hp(&duel)[0],
                left,
                "{aura:?} then {incoming:?} at {mastery}"
            );
        }
    }

    #[test]
    fn rule_3_mastery_is_the_reacting_sides_sum_over_its_cards_rows_included() {
        const ARTIFACT: u32 = 900_002;
        let catalog = rule_3()
            .card(ARTIFACT, GcgCardType::Modify, &[], &[])
            .row_tokens(ARTIFACT, &[("GCG_TOKEN_ABC_ELEMENT_MASTERY_ADD", 8)])
            .build();
        let mut duel = in_main(&catalog, [0, 0]);
        let target = foes(&duel)[0];
        let on_standby = Place::Status { on: Target::OwnCharacter(CardId(1201)) };
        create(&mut duel, &catalog, Controller::A, ARTIFACT, on_standby);
        let foe_tokens = &mut duel.cards.get_mut(&target).unwrap().tokens;
        foe_tokens.insert(TokenKey::ABC_ELEMENT_MASTERY_ADD, 50);
        put_aura(&mut duel, &catalog, target, Cryo);

        hit(&mut duel, &catalog, Pyro, 2, Target::OpponentActive);

        assert_eq!(hp(&duel)[0], 4);
    }

    #[test]
    fn rule_3_overloaded_adds_one_swaps_the_target_with_its_previous_character_and_pierces_both() {
        let catalog = rule_3().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let foes = foes(&duel);
        put_aura(&mut duel, &catalog, foes[0], Electro);
        let a = duel.active(Controller::A).unwrap();

        let effect = Effect::Damage {
            element: DamageElement::Of(Pyro),
            amount: Value::Const(1),
            target: Target::OpponentActive,
        };

        duel.take_log();
        run(&mut duel, &catalog, a, effect);
        let packs = duel.take_log();

        let order = vec![foes[2], foes[1], foes[0]];
        assert_eq!(duel.field(Controller::B).characters, order);
        assert_eq!(duel.active(Controller::B), Some(foes[2]));
        let hp_of = |guid| duel.character(guid).unwrap().hp;
        assert_eq!([hp_of(foes[0]), hp_of(foes[1]), hp_of(foes[2])], [7, 10, 9]);
        let reordered = Msg::CharacterOrder { controller: Controller::B, characters: order };
        assert!(msgs(&packs).contains(&&reordered));
    }

    #[test]
    fn rule_3_overloaded_on_a_standby_target_only_adds_its_bonus() {
        let catalog = rule_3().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let foes = foes(&duel);
        put_aura(&mut duel, &catalog, foes[1], Electro);

        hit(&mut duel, &catalog, Pyro, 1, Target::OpponentStandby);

        assert_eq!(duel.field(Controller::B).characters, foes);
        assert_eq!(hp(&duel), [10, 8, 9]);
    }

    #[test]
    fn rule_3_superconduct_frostbites_the_targets_side_and_frozen_the_target_four_times() {
        let catalog = rule_3().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let foes = foes(&duel);
        put_aura(&mut duel, &catalog, foes[0], Cryo);

        hit(&mut duel, &catalog, Electro, 1, Target::OpponentActive);
        let superconducted: Vec<Option<i32>> = foes
            .iter()
            .map(|foe| stacks(&duel, *foe, FROSTBITE))
            .collect();
        put_aura(&mut duel, &catalog, foes[0], Hydro);
        hit(&mut duel, &catalog, Cryo, 1, Target::OpponentActive);

        assert_eq!(superconducted, [Some(1), Some(1), Some(1)]);
        assert_eq!(stacks(&duel, foes[0], FROSTBITE), Some(5));
        assert_eq!(hp(&duel), [8, 10, 10]);
    }

    #[test]
    fn rule_3_frostbite_adds_its_stacks_to_the_next_physical_hit_then_leaves() {
        let catalog = rule_3().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let target = foes(&duel)[0];
        put_aura(&mut duel, &catalog, target, Cryo);
        hit(&mut duel, &catalog, Hydro, 1, Target::OpponentActive);
        let a = duel.active(Controller::A).unwrap();
        let physical = Effect::Damage {
            element: DamageElement::Physical,
            amount: Value::Const(1),
            target: Target::OpponentActive,
        };

        run(&mut duel, &catalog, a, physical.clone());
        let after_first = hp(&duel)[0];
        run(&mut duel, &catalog, a, physical);

        assert_eq!(after_first, 9 - 5);
        assert_eq!(hp(&duel)[0], 9 - 5 - 1);
        assert_eq!(stacks(&duel, target, FROSTBITE), None);
    }

    #[test]
    fn rule_3_frostbite_leaves_once_its_holder_uses_a_skill() {
        let catalog = rule_3().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let bite = Place::Status { on: Target::Active };
        create(&mut duel, &catalog, Controller::A, FROSTBITE, bite);
        let held = stacks(&duel, a, FROSTBITE);

        a_attacks(&mut duel, &catalog);

        assert!(held.is_some());
        assert_eq!(stacks(&duel, a, FROSTBITE), None);
    }

    #[test]
    fn rule_3_electro_charged_and_swirl_hit_the_whole_side_and_grow_with_mastery() {
        let catalog = rule_3().build();
        let mut charged = in_main(&catalog, [0, 0]);
        let target = foes(&charged)[0];
        put_aura(&mut charged, &catalog, target, Hydro);
        hit(&mut charged, &catalog, Electro, 1, Target::OpponentActive);
        let mut swirled = in_main(&catalog, [0, 0]);
        let foes = foes(&swirled);
        set_mastery(&mut swirled, 2);
        put_aura(&mut swirled, &catalog, foes[0], Cryo);

        hit(&mut swirled, &catalog, Anemo, 1, Target::OpponentActive);

        assert_eq!(hp(&charged), [8, 9, 9]);
        assert_eq!(hp(&swirled), [6, 9, 9]);

        for other in &foes[1..] {
            assert_eq!(swirled.character(*other).unwrap().aura.elements(), [Cryo]);
        }
    }

    #[test]
    fn rule_3_crystallize_shields_the_attackers_side_three_points_a_mastery_without_a_limit() {
        let catalog = rule_3().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let target = foes(&duel)[0];

        let mut shields = Vec::new();
        for (aura, mastery) in [(Cryo, 0), (Hydro, 0), (Electro, 1)] {
            set_mastery(&mut duel, mastery);
            put_aura(&mut duel, &catalog, target, aura);
            hit(&mut duel, &catalog, Geo, 1, Target::OpponentActive);
            shields.push(combat_stacks(&duel, Controller::A, SHIELDS));
        }

        assert_eq!(shields, [Some(3), Some(6), Some(12)]);
        assert_eq!(hp(&duel), [7, 10, 10]);
    }

    #[test]
    fn rule_3_burning_stacks_a_perpetual_burn_that_burns_after_each_skill_and_halves_at_the_end() {
        let catalog = rule_3().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let a = duel.active(Controller::A).unwrap();
        let burn = Place::Status { on: Target::Active };
        let own_burn = create(&mut duel, &catalog, Controller::A, PERPETUAL_BURN, burn);
        set_stacks(&mut duel, own_burn, 2);
        let target = foes(&duel)[0];
        put_aura(&mut duel, &catalog, target, Dendro);
        hit(&mut duel, &catalog, Pyro, 1, Target::OpponentActive);
        let foe_stacks = stacks(&duel, target, PERPETUAL_BURN);
        let own_stacks = stacks(&duel, a, PERPETUAL_BURN);

        a_attacks(&mut duel, &catalog);
        let burnt = duel.character(a).unwrap().hp;
        duel.apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();
        duel.apply(&catalog, Controller::A, Operation::Pass, T0)
            .unwrap();

        assert_eq!(foe_stacks, Some(1));
        assert_eq!(own_stacks, Some(2));
        assert_eq!(burnt, 10 - 2);
        assert_eq!(stacks(&duel, a, PERPETUAL_BURN), Some(1));
        assert_eq!(stacks(&duel, target, PERPETUAL_BURN), None);
    }

    #[test]
    fn rule_3_bloom_stacks_a_dendro_core_and_pierces_a_random_foe_for_a_third_of_it() {
        let catalog = rule_3().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let target = foes(&duel)[0];

        let mut cores = Vec::new();
        for _ in 0..3 {
            put_aura(&mut duel, &catalog, target, Hydro);
            hit(&mut duel, &catalog, Dendro, 1, Target::OpponentActive);
            cores.push(combat_stacks(&duel, Controller::A, STACKED_CORE));
        }

        assert_eq!(cores, [Some(1), Some(2), Some(3)]);
        assert_eq!(hp(&duel).iter().sum::<u32>(), 30 - 3 - 1);
    }

    #[test]
    fn rule_3_a_dendro_core_burgeons_on_pyro_and_hyperblooms_on_electro_then_leaves() {
        let catalog = rule_3().build();
        let core = Place::CombatStatus { side: Side::Own };
        let mut burgeon = in_main(&catalog, [0, 0]);
        let card = create(&mut burgeon, &catalog, Controller::A, STACKED_CORE, core);
        set_stacks(&mut burgeon, card, 2);
        let mut hyperbloom = in_main(&catalog, [0, 0]);
        let card = create(&mut hyperbloom, &catalog, Controller::A, STACKED_CORE, core);
        set_stacks(&mut hyperbloom, card, 2);
        let foes = foes(&hyperbloom);
        set_hp(&mut hyperbloom, foes[1], 5);
        set_hp(&mut hyperbloom, foes[2], 6);

        hit(&mut burgeon, &catalog, Pyro, 1, Target::OpponentActive);
        hit(
            &mut hyperbloom,
            &catalog,
            Electro,
            1,
            Target::OpponentActive,
        );

        assert_eq!(hp(&burgeon), [7, 8, 8]);
        assert_eq!(hp(&hyperbloom), [9, 3, 4]);
        assert_eq!(combat_stacks(&burgeon, Controller::A, STACKED_CORE), None);
        assert_eq!(
            combat_stacks(&hyperbloom, Controller::A, STACKED_CORE),
            None
        );
    }

    #[test]
    fn rule_3_quicken_makes_two_catalyzing_stacks_each_adding_one_to_an_electro_or_dendro_hit() {
        let catalog = rule_3().build();
        let mut duel = in_main(&catalog, [0, 0]);
        let target = foes(&duel)[0];
        put_aura(&mut duel, &catalog, target, Dendro);

        hit(&mut duel, &catalog, Electro, 1, Target::OpponentActive);
        let made = combat_stacks(&duel, Controller::A, CATALYZING_STACKS);
        for _ in 0..3 {
            hit(&mut duel, &catalog, Dendro, 1, Target::OpponentActive);
        }

        assert_eq!(made, Some(2));
        assert_eq!(hp(&duel), [9 - 2 - 2 - 1, 10, 10]);
        assert_eq!(combat_stacks(&duel, Controller::A, CATALYZING_STACKS), None);
    }

    #[test]
    fn every_reaction_of_rule_3_runs_and_its_duel_starts() {
        let catalog = rule_3().build();
        let rule = catalog.rule(TestCatalog::RULE).unwrap();

        assert!(catalog.unrunnable_reactions(rule).is_empty());
        for id in RULE_3 {
            assert_eq!(
                catalog.skill(SkillId(id)).unwrap().run,
                SkillRun::Script,
                "{id}"
            );
        }

        for card in [
            CATALYZING_STACKS,
            PERPETUAL_BURN,
            SHIELDS,
            FROSTBITE,
            STACKED_CORE,
        ] {
            assert!(catalog.is_playable(CardId(card)), "{card}");
        }

        in_main(&catalog, [0, 0]);
    }

    #[test]
    fn a_pack_script_replaces_the_builtin_of_the_same_name() {
        let melt = r#"{"name": "Reaction_101", "on_use": [{"type": "DamageRevise", "delta": 5}]}"#;
        let catalog = reactions().script("Reaction_101", melt).build();
        let mut duel = in_main(&catalog, [0, 0]);
        let target = foes(&duel)[0];
        put_aura(&mut duel, &catalog, target, Cryo);

        hit(&mut duel, &catalog, Pyro, 1, Target::OpponentActive);

        assert_eq!(hp(&duel), [4, 10, 10]);
    }

    #[test]
    fn builtins_load_only_for_the_skills_a_row_names() {
        let standard = CardCatalog::for_tests().build();
        let named = CardCatalog::for_tests()
            .skill(102, "Reaction_102", SkillTag::Passive, &[], 0)
            .build();

        assert!(standard.script(SkillId(101)).is_none());
        assert_eq!(named.skill(SkillId(102)).unwrap().run, SkillRun::Script);
        assert_eq!(named.script(SkillId(102)).unwrap().name, "Reaction_102");
    }

    #[test]
    fn every_builtin_parses_and_names_itself() {
        for (name, json) in SCRIPTS {
            let script: SkillScript = serde_json::from_str(json).unwrap();
            assert_eq!(script.name, name);
        }
    }

    #[test]
    fn the_test_pack_s_omnipotent_guide_status_runs_on_the_builtin_eight_omni() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            return;
        };

        let pack = PackDir::open(&ResourcesConfig { path: PathBuf::from(path) }).unwrap();
        let tables = GcgTables::load(&pack).unwrap();

        let catalog = CardCatalog::load(&tables).unwrap();

        assert!(catalog.is_playable(CardId(510_101)));
        assert_eq!(
            catalog.script(SkillId(77)).unwrap().name,
            "Effect_Fix_Paimon_8"
        );
    }

    /// Practice's round and character cards, then Reinforcements', by their 7.2 card ids.
    const PRACTICE: u32 = 510_201;
    const PRACTICE_PER_CHARACTER: u32 = 510_202;
    const REINFORCEMENTS: u32 = 510_301;
    /// Sprinting Stratagems' hidden card and its two roll skills.
    const SPRINTING_STRATAGEMS: u32 = 510_401;
    const OMNI_FOUR: u32 = 76;
    const RANDOM_FOUR: u32 = 78;
    /// An event of three unaligned dice dealing Physical 1.
    const PRICEY_EVENT: u32 = 330_300;
    /// An event of no dice dealing Physical 1.
    const FREE_EVENT: u32 = 330_301;
    /// A Talent card of two Cryo dice, cheap enough that the order of the cuts shows.
    const TALENT: u32 = 211_011;
    /// A Talent card of three Hydro dice.
    const PRICEY_TALENT: u32 = 212_011;
    /// A Technique card whose Technique costs two unaligned dice.
    const VEHICLE: u32 = 313_001;
    const VEHICLE_SKILL: u32 = 3_130_011;

    fn heated_battle_modes() -> CardCatalog {
        let mode_skill = |catalog: TestCatalog, skill: u32| {
            let script = format!("Card_Rule_{skill}");
            catalog.skill(skill, &script, SkillTag::Passive, &[], 0)
        };

        let catalog = CardCatalog::for_tests();
        let catalog =
            mode_skill(catalog, 5_102_011).card(PRACTICE, GcgCardType::OnStage, &[], &[5_102_011]);
        let catalog = mode_skill(catalog, 5_102_021).card(
            PRACTICE_PER_CHARACTER,
            GcgCardType::State,
            &[],
            &[5_102_021],
        );
        let catalog = mode_skill(mode_skill(catalog, 5_103_011), 5_103_012).card(
            REINFORCEMENTS,
            GcgCardType::OnStage,
            &[],
            &[5_103_011, 5_103_012],
        );
        let catalog = mode_skill(catalog, 5_104_011)
            .skill(OMNI_FOUR, "Effect_Fix_Paimon_4", SkillTag::Passive, &[], 0)
            .skill(
                RANDOM_FOUR,
                "Effect_Fix_Random_4",
                SkillTag::Passive,
                &[],
                0,
            )
            .card(
                SPRINTING_STRATAGEMS,
                GcgCardType::OnStage,
                &[],
                &[5_104_011, 5_103_011, OMNI_FOUR, RANDOM_FOUR],
            );
        let unaligned = |count| [(CostKind::Unaligned, count)];

        catalog
            .card(
                PRICEY_EVENT,
                GcgCardType::Event,
                &unaligned(3),
                &[TestCatalog::EVENT_SKILL],
            )
            .card(
                FREE_EVENT,
                GcgCardType::Event,
                &[],
                &[TestCatalog::EVENT_SKILL],
            )
            .card(
                TALENT,
                GcgCardType::Modify,
                &[(CostKind::Element(Cryo), 2)],
                &[],
            )
            .card(
                PRICEY_TALENT,
                GcgCardType::Modify,
                &[(CostKind::Element(Hydro), 3)],
                &[],
            )
            .tags(TALENT, &["GCG_TAG_TALENT"])
            .tags(PRICEY_TALENT, &["GCG_TAG_TALENT"])
            .skill(
                VEHICLE_SKILL,
                "Effect_Damage_Physic_1",
                SkillTag::Vehicle,
                &unaligned(2),
                0,
            )
            .card(VEHICLE, GcgCardType::Modify, &[], &[VEHICLE_SKILL])
            .build()
    }

    fn practice() -> DuelMode {
        DuelMode {
            combat_statuses: vec![CardId(PRACTICE)],
            character_statuses: vec![CardId(PRACTICE_PER_CHARACTER)],
            skip_reroll: false,
            ..DuelMode::default()
        }
    }

    fn reinforcements() -> DuelMode {
        DuelMode {
            combat_statuses: vec![CardId(REINFORCEMENTS)],
            ..DuelMode::default()
        }
    }

    fn sprinting_stratagems(skip_reroll: bool) -> DuelMode {
        DuelMode {
            combat_statuses: vec![CardId(SPRINTING_STRATAGEMS)],
            skip_reroll,
            ..DuelMode::default()
        }
    }

    /// A's turn in round 1 of a duel of `mode`, A holding eight Omni dice.
    fn in_mode(catalog: &CardCatalog, mode: DuelMode) -> Duel {
        let mut setup = setup();
        setup.mode = mode;
        let mut duel = started(catalog, setup, 1);
        to_main(catalog, &mut duel, [0, 0]);
        give_omni(&mut duel, Controller::A, 8);

        duel
    }

    fn dice(count: u32) -> Vec<u32> {
        (0..count).collect()
    }

    fn play(card: CardGuid, paid: u32, targets: Vec<CardGuid>) -> Operation {
        Operation::PlayCard { card, dice: dice(paid), targets, replace: None }
    }

    /// The active character's Normal Attack, whose skill id is the test character's id then 1.
    fn attack(duel: &Duel, who: Controller, paid: u32) -> Operation {
        let active = duel.active(who).unwrap();
        let character = duel.card(active).unwrap().id.0;

        Operation::Attack {
            skill: SkillId(character * 10 + 1),
            dice: dice(paid),
        }
    }

    fn select(duel: &Duel, who: Controller, slot: usize, paid: u32) -> Operation {
        Operation::SelectOnStage {
            character: duel.field(who).characters[slot],
            dice: dice(paid),
        }
    }

    fn attachment_ids(duel: &Duel, character: CardGuid) -> Vec<CardId> {
        let attachments = &duel.character(character).unwrap().attachments;

        attachments
            .iter()
            .map(|guid| duel.card(*guid).unwrap().id)
            .collect()
    }

    #[test]
    fn practice_takes_two_dice_off_the_first_card_each_round() {
        let catalog = heated_battle_modes();
        let mut duel = in_mode(&catalog, practice());
        let [first, second] = [(); 2].map(|()| add_to_hand(&mut duel, Controller::A, PRICEY_EVENT));

        duel.apply(&catalog, Controller::A, play(first, 1, Vec::new()), T0)
            .unwrap();
        let second_at_one = duel.apply(&catalog, Controller::A, play(second, 1, Vec::new()), T0);
        duel.apply(&catalog, Controller::A, play(second, 3, Vec::new()), T0)
            .unwrap();
        pass_round(&catalog, &mut duel);
        give_omni(&mut duel, Controller::A, 8);
        let next_round = add_to_hand(&mut duel, Controller::A, PRICEY_EVENT);
        let next_round_at_one =
            duel.apply(&catalog, Controller::A, play(next_round, 1, Vec::new()), T0);

        assert_eq!(second_at_one.err(), Some(OpError::CannotPay));
        assert!(next_round_at_one.is_ok());
    }

    #[test]
    fn a_free_first_card_leaves_practice_s_two_for_the_next_card() {
        let catalog = heated_battle_modes();
        let mut duel = in_mode(&catalog, practice());
        let free = add_to_hand(&mut duel, Controller::A, FREE_EVENT);
        let pricey = add_to_hand(&mut duel, Controller::A, PRICEY_EVENT);

        duel.apply(&catalog, Controller::A, play(free, 0, Vec::new()), T0)
            .unwrap();
        let pricey_at_one = duel.apply(&catalog, Controller::A, play(pricey, 1, Vec::new()), T0);

        assert!(pricey_at_one.is_ok());
    }

    #[test]
    fn each_character_s_first_skill_each_round_costs_one_less() {
        let catalog = heated_battle_modes();
        let mut duel = in_mode(&catalog, practice());

        duel.apply(&catalog, Controller::A, attack(&duel, Controller::A, 2), T0)
            .unwrap();
        duel.apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();
        let again_at_two = duel.apply(&catalog, Controller::A, attack(&duel, Controller::A, 2), T0);
        duel.apply(&catalog, Controller::A, attack(&duel, Controller::A, 3), T0)
            .unwrap();
        let switch = select(&duel, Controller::A, 1, 1);
        duel.apply(&catalog, Controller::A, switch, T0).unwrap();
        let other_at_two = duel.apply(&catalog, Controller::A, attack(&duel, Controller::A, 2), T0);

        assert!(again_at_two.is_err());
        assert!(other_at_two.is_ok());
    }

    #[test]
    fn a_technique_takes_no_cut_from_its_character_s_practice_status() {
        let catalog = heated_battle_modes();
        let mut duel = in_mode(&catalog, practice());
        let on_active = Place::Status { on: Target::Active };
        create(&mut duel, &catalog, Controller::A, VEHICLE, on_active);
        let technique = Operation::Attack { skill: SkillId(VEHICLE_SKILL), dice: dice(2) };

        let at_full_cost = duel.apply(&catalog, Controller::A, technique, T0);
        duel.apply(&catalog, Controller::B, Operation::Pass, T0)
            .unwrap();
        let attack_at_two =
            duel.apply(&catalog, Controller::A, attack(&duel, Controller::A, 2), T0);

        assert!(at_full_cost.is_ok());
        assert!(attack_at_two.is_ok());
    }

    #[test]
    fn a_talent_card_takes_one_from_its_character_before_two_from_the_round() {
        let catalog = heated_battle_modes();
        let mut duel = in_mode(&catalog, practice());
        let active = duel.active(Controller::A).unwrap();
        let talent = add_to_hand(&mut duel, Controller::A, TALENT);

        duel.apply(&catalog, Controller::A, play(talent, 0, vec![active]), T0)
            .unwrap();
        let attack_at_two =
            duel.apply(&catalog, Controller::A, attack(&duel, Controller::A, 2), T0);

        assert!(attack_at_two.is_err());
        assert_eq!(duel.character(active).unwrap().attachments.len(), 2);
    }

    #[test]
    fn a_talent_for_a_standby_character_takes_that_character_s_cut() {
        let catalog = heated_battle_modes();
        let mut duel = in_mode(&catalog, practice());
        let standby = duel.field(Controller::A).characters[1];
        let talent = add_to_hand(&mut duel, Controller::A, PRICEY_TALENT);

        let free_talent = duel.apply(&catalog, Controller::A, play(talent, 0, vec![standby]), T0);
        let attack_at_two =
            duel.apply(&catalog, Controller::A, attack(&duel, Controller::A, 2), T0);

        assert!(free_talent.is_ok());
        assert!(attack_at_two.is_ok());
    }

    #[test]
    fn a_revived_character_gets_practice_s_character_status_back() {
        let catalog = heated_battle_modes();
        let mut duel = in_mode(&catalog, practice());
        let active = duel.active(Controller::A).unwrap();
        let standby = duel.field(Controller::A).characters[1];
        let defeat = Effect::Damage {
            element: DamageElement::Piercing,
            amount: Value::Const(10),
            target: Target::Standby,
        };

        let revive = Effect::Revive { hp: Value::Const(1), target: Target::AllCharacters };

        run(&mut duel, &catalog, active, defeat);
        let defeated = attachment_ids(&duel, standby);
        run(&mut duel, &catalog, active, revive);

        assert_eq!(defeated, []);
        assert_eq!(
            attachment_ids(&duel, standby),
            [CardId(PRACTICE_PER_CHARACTER)]
        );
    }

    #[test]
    fn reinforcements_makes_every_switch_a_fast_action() {
        let catalog = heated_battle_modes();
        let mut duel = in_mode(&catalog, reinforcements());

        for slot in [1, 2, 0] {
            let switch = select(&duel, Controller::A, slot, 1);
            duel.apply(&catalog, Controller::A, switch, T0).unwrap();

            assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
            assert_eq!(duel.field(Controller::A).active, Some(slot));
        }
    }

    #[test]
    fn defeating_an_opposing_character_with_a_combat_action_keeps_the_turn() {
        let catalog = heated_battle_modes();
        let mut duel = in_mode(&catalog, reinforcements());
        let b = duel.active(Controller::B).unwrap();
        set_hp(&mut duel, b, 1);

        duel.apply(&catalog, Controller::A, attack(&duel, Controller::A, 3), T0)
            .unwrap();
        let next = select(&duel, Controller::B, 1, 0);
        duel.apply(&catalog, Controller::B, next, T0).unwrap();
        let after_defeat = duel.awaiting().clone();
        duel.apply(&catalog, Controller::A, attack(&duel, Controller::A, 3), T0)
            .unwrap();

        assert_eq!(after_defeat, Awaiting::Action { who: Controller::A });
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::B });
    }

    #[test]
    fn a_defeat_by_a_fast_action_keeps_no_extra_turn_but_a_later_combat_defeat_does() {
        let catalog = heated_battle_modes();
        let mut duel = in_mode(&catalog, reinforcements());
        let b = duel.active(Controller::B).unwrap();
        set_hp(&mut duel, b, 1);
        let event = add_to_hand(&mut duel, Controller::A, TestCatalog::EVENT.0);

        duel.apply(&catalog, Controller::A, play(event, 1, Vec::new()), T0)
            .unwrap();
        let next = select(&duel, Controller::B, 1, 0);
        duel.apply(&catalog, Controller::B, next, T0).unwrap();
        duel.apply(&catalog, Controller::A, attack(&duel, Controller::A, 3), T0)
            .unwrap();
        let after_fast_defeat = duel.awaiting().clone();
        give_omni(&mut duel, Controller::B, 3);
        duel.apply(&catalog, Controller::B, attack(&duel, Controller::B, 3), T0)
            .unwrap();
        let b_next = duel.active(Controller::B).unwrap();
        set_hp(&mut duel, b_next, 1);
        duel.apply(&catalog, Controller::A, attack(&duel, Controller::A, 3), T0)
            .unwrap();
        let last = select(&duel, Controller::B, 2, 0);
        duel.apply(&catalog, Controller::B, last, T0).unwrap();

        assert_eq!(after_fast_defeat, Awaiting::Action { who: Controller::B });
        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
    }

    /// Keeps both hands and puts each side's first character on stage, which rolls the dice.
    fn to_roll(catalog: &CardCatalog, duel: &mut Duel) {
        for controller in Controller::ALL {
            let redraw = Operation::Redraw { cards: Vec::new() };
            duel.apply(catalog, controller, redraw, T0).unwrap();
        }

        for controller in Controller::ALL {
            duel.apply(catalog, controller, select(duel, controller, 0, 0), T0)
                .unwrap();
        }
    }

    /// Four Omni and four dice of four different elements.
    fn is_sprinting_roll(duel: &Duel, who: Controller) -> bool {
        let faces = duel.field(who).dice.faces();
        let omni = faces.iter().filter(|face| **face == DieFace::Omni).count();
        let elements: BTreeSet<Element> = faces
            .iter()
            .filter_map(|face| match face {
                DieFace::Of(element) => Some(*element),
                DieFace::Omni => None,
            })
            .collect();

        faces.len() == 8 && omni == 4 && elements.len() == 4
    }

    #[test]
    fn sprinting_stratagems_rolls_four_omni_and_four_different_elements_with_no_reroll() {
        let catalog = heated_battle_modes();
        for seed in 1..=20 {
            let mut setup = setup();
            setup.mode = sprinting_stratagems(true);
            let mut duel = started(&catalog, setup, seed);

            to_roll(&catalog, &mut duel);
            let first_round = Controller::ALL.map(|side| is_sprinting_roll(&duel, side));
            let first_wait = duel.awaiting().clone();
            let first = duel.current();
            duel.apply(&catalog, first, Operation::Pass, T0).unwrap();
            duel.apply(&catalog, first.other(), Operation::Pass, T0)
                .unwrap();

            assert_eq!(first_round, [true; 2], "seed {seed}");
            assert!(matches!(first_wait, Awaiting::Action { .. }), "seed {seed}");
            assert_eq!(duel.round(), 2);
            let second_wait = duel.awaiting();
            assert!(
                matches!(second_wait, Awaiting::Action { .. }),
                "seed {seed}"
            );

            for side in Controller::ALL {
                assert!(is_sprinting_roll(&duel, side), "seed {seed} {side:?}");
            }
        }
    }

    #[test]
    fn sprinting_stratagems_makes_every_switch_a_fast_action() {
        let catalog = heated_battle_modes();
        let mut duel = in_mode(&catalog, sprinting_stratagems(false));

        for slot in [1, 2, 0] {
            let switch = select(&duel, Controller::A, slot, 1);
            duel.apply(&catalog, Controller::A, switch, T0).unwrap();

            assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::A });
            assert_eq!(duel.field(Controller::A).active, Some(slot));
        }
    }

    #[test]
    fn a_combat_defeat_under_sprinting_stratagems_passes_the_turn() {
        let catalog = heated_battle_modes();
        let mut duel = in_mode(&catalog, sprinting_stratagems(false));
        let b = duel.active(Controller::B).unwrap();
        set_hp(&mut duel, b, 1);

        duel.apply(&catalog, Controller::A, attack(&duel, Controller::A, 3), T0)
            .unwrap();
        let next = select(&duel, Controller::B, 1, 0);
        duel.apply(&catalog, Controller::B, next, T0).unwrap();

        assert_eq!(duel.awaiting(), &Awaiting::Action { who: Controller::B });
    }

    #[test]
    fn sprinting_stratagems_takes_two_dice_off_one_card_each_round() {
        let catalog = heated_battle_modes();
        let mut duel = in_mode(&catalog, sprinting_stratagems(false));
        let free = add_to_hand(&mut duel, Controller::A, FREE_EVENT);
        let [first, second] = [(); 2].map(|()| add_to_hand(&mut duel, Controller::A, PRICEY_EVENT));

        duel.apply(&catalog, Controller::A, play(free, 0, Vec::new()), T0)
            .unwrap();
        duel.apply(&catalog, Controller::A, play(first, 1, Vec::new()), T0)
            .unwrap();
        let second_at_one = duel.apply(&catalog, Controller::A, play(second, 1, Vec::new()), T0);
        pass_round(&catalog, &mut duel);
        give_omni(&mut duel, Controller::A, 8);
        let next_round = add_to_hand(&mut duel, Controller::A, PRICEY_EVENT);
        let next_round_at_one =
            duel.apply(&catalog, Controller::A, play(next_round, 1, Vec::new()), T0);

        assert_eq!(second_at_one.err(), Some(OpError::CannotPay));
        assert!(next_round_at_one.is_ok());
    }

    #[test]
    fn the_test_pack_s_practice_and_reinforcements_cards_run_on_the_builtins() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            return;
        };

        let pack = PackDir::open(&ResourcesConfig { path: PathBuf::from(path) }).unwrap();
        let tables = GcgTables::load(&pack).unwrap();

        let catalog = CardCatalog::load(&tables).unwrap();

        for card in [PRACTICE, PRACTICE_PER_CHARACTER, REINFORCEMENTS] {
            assert!(catalog.is_playable(CardId(card)), "{card}");
        }
    }

    #[test]
    fn the_test_pack_s_sprinting_stratagems_card_runs_on_the_builtins() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            return;
        };

        let pack = PackDir::open(&ResourcesConfig { path: PathBuf::from(path) }).unwrap();
        let tables = GcgTables::load(&pack).unwrap();

        let catalog = CardCatalog::load(&tables).unwrap();

        assert!(catalog.is_playable(CardId(SPRINTING_STRATAGEMS)));
    }

    #[test]
    fn the_test_packs_rules_1_and_2_run_every_reaction() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            return;
        };

        let pack = PackDir::open(&ResourcesConfig { path: PathBuf::from(path) }).unwrap();
        let tables = GcgTables::load(&pack).unwrap();

        let catalog = CardCatalog::load(&tables).unwrap();

        for rule in [RuleId(1), RuleId(2)] {
            let rule = catalog.rule(rule).unwrap();
            assert_eq!(catalog.unrunnable_reactions(rule), [], "{:?}", rule.id);
        }

        let frozen = catalog.card(CardId(FROZEN)).unwrap();
        assert!(
            frozen
                .tags
                .iter()
                .any(|tag| tag.0 == "GCG_TAG_FORBIDDEN_ATTACK")
        );

        for card in [
            FROZEN,
            CRYSTALLIZE,
            BURNING_FLAME,
            DENDRO_CORE,
            CATALYZING_FIELD,
        ] {
            assert!(catalog.is_playable(CardId(card)), "{card}");
        }
    }
}
