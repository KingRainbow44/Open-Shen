//! The reaction skills, the cards they create and Omnipotent Guide's dice, for any the pack lacks.

use std::collections::BTreeMap;

use open_shen_resources::GcgTables;

/// Open Shen's reading of the 7.2 client's rule text, by `skillJson`; not recovered configs.
const SCRIPTS: [(&str, &str); 20] = [
    ("Reaction_101", include_str!("builtin/Reaction_101.json")),
    ("Reaction_102", include_str!("builtin/Reaction_102.json")),
    ("Reaction_103", include_str!("builtin/Reaction_103.json")),
    ("Reaction_104", include_str!("builtin/Reaction_104.json")),
    ("Reaction_105", include_str!("builtin/Reaction_105.json")),
    ("Reaction_106", include_str!("builtin/Reaction_106.json")),
    ("Reaction_107", include_str!("builtin/Reaction_107.json")),
    ("Reaction_108", include_str!("builtin/Reaction_108.json")),
    ("Reaction_109", include_str!("builtin/Reaction_109.json")),
    ("Reaction_110", include_str!("builtin/Reaction_110.json")),
    ("Reaction_111", include_str!("builtin/Reaction_111.json")),
    ("Reaction_115", include_str!("builtin/Reaction_115.json")),
    ("Reaction_116", include_str!("builtin/Reaction_116.json")),
    ("Reaction_117", include_str!("builtin/Reaction_117.json")),
    ("Reaction_1061", include_str!("builtin/Reaction_1061.json")),
    ("Reaction_1151", include_str!("builtin/Reaction_1151.json")),
    ("Reaction_1161", include_str!("builtin/Reaction_1161.json")),
    ("Reaction_1171", include_str!("builtin/Reaction_1171.json")),
    (
        "Effect_Fix_Paimon_8",
        include_str!("builtin/Effect_Fix_Paimon_8.json"),
    ),
    (
        "_Global_LifeAsShield",
        include_str!("builtin/_Global_LifeAsShield.json"),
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
    use std::path::PathBuf;

    use open_shen_resources::{GcgCardType, PackDir, ResourcesConfig};

    use super::*;
    use crate::catalog::{CardCatalog, SkillRun, SkillTag};
    use crate::damage::DamageElement;
    use crate::dice::Element;
    use crate::error::OpError;
    use crate::ids::{CardGuid, CardId, Controller, RuleId, SkillId, TokenKey};
    use crate::ops::Operation;
    use crate::reaction::Aura;
    use crate::script::{Effect, Target, Value};
    use crate::state::Duel;
    use crate::testing::{T0, TestCatalog, give_omni, in_main, pass_round, run, set_hp};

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
        let attack = Operation::Attack {
            skill: SkillId(11011),
            dice: vec![0, 1, 2],
        };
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
            let script: crate::script::SkillScript = serde_json::from_str(json).unwrap();
            assert_eq!(script.name, name);
        }
    }

    #[test]
    fn the_test_pack_s_omnipotent_guide_status_runs_on_the_builtin_eight_omni() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            return;
        };
        let pack = PackDir::open(&ResourcesConfig {
            path: PathBuf::from(path),
        })
        .unwrap();
        let tables = GcgTables::load(&pack).unwrap();

        let catalog = CardCatalog::load(&tables).unwrap();

        assert!(catalog.is_playable(CardId(510_101)));
        assert_eq!(
            catalog.script(SkillId(77)).unwrap().name,
            "Effect_Fix_Paimon_8"
        );
    }

    #[test]
    fn the_test_packs_rules_1_and_2_run_every_reaction() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            return;
        };
        let pack = PackDir::open(&ResourcesConfig {
            path: PathBuf::from(path),
        })
        .unwrap();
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
