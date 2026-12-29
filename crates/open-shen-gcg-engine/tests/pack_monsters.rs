//! Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: every `PVE` game's opponent acts each round.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use open_shen_gcg_engine::ai::{self, AiTree};
use open_shen_gcg_engine::{
    CardCatalog, CardId, Controller, DeckId, DeckList, Duel, DuelMode, DuelSetup, DuelTime,
    FirstHand, Operation, PveRule, RuleId, SeatKind, SeatSetup,
};
use open_shen_resources::{GcgTables, PackDir, ResourcesConfig};

const T0: DuelTime = DuelTime(0);
const ROUNDS: u32 = 8;
const STEP_CAP: usize = 400;
const PLAYER_CHARACTERS: [u32; 3] = [1301, 1103, 1501];
/// Outlasts `ROUNDS` rounds of attacks.
const PLAYER_HP: u32 = 900;
/// The `PVE` games of the 7.3 pack whose skills are all scripted.
const PLAYABLE_GAMES: usize = 243;

fn catalog() -> Option<(CardCatalog, GcgTables)> {
    let path = std::env::var_os("OPEN_SHEN_TEST_PACK")?;
    let pack = PackDir::open(&ResourcesConfig { path: PathBuf::from(path) }).unwrap();
    let tables = GcgTables::load(&pack).unwrap();

    Some((CardCatalog::load(&tables).unwrap(), tables))
}

fn seat(deck: DeckList, hp_override: Vec<u32>, pve_rule: Option<PveRule>) -> SeatSetup {
    SeatSetup {
        kind: SeatKind::Fixed,
        deck,
        card_faces: BTreeMap::new(),
        card_back: 0,
        field_show: 0,
        hp_override,
        pve_rule,
        reserve: Vec::new(),
    }
}

/// The rounds in which the opponent attacked a player who only passes.
fn rounds_attacked(catalog: &CardCatalog, enemy: DeckList, rule: RuleId) -> BTreeSet<u32> {
    let player = DeckList {
        characters: PLAYER_CHARACTERS.map(CardId).to_vec(),
        cards: Vec::new(),
    };
    let setup = DuelSetup {
        rule,
        first: FirstHand::Fixed(Controller::A),
        seats: [
            seat(player, vec![PLAYER_HP; PLAYER_CHARACTERS.len()], None),
            seat(enemy, Vec::new(), Some(PveRule::default())),
        ],
        timers: None,
        mode: DuelMode::default(),
        last_round: None,
    };
    let mut duel = Duel::new(catalog, setup, 1).unwrap();
    duel.start(catalog, T0);

    let mut attacked = BTreeSet::new();
    for _ in 0..STEP_CAP {
        if duel.outcome().is_some() || duel.round() > ROUNDS {
            return attacked;
        }

        for who in Controller::ALL {
            if !duel.awaiting().waits_for(who) {
                continue;
            }

            let op = match who {
                Controller::A => duel.default_operation(who),
                Controller::B => ai::decide(&duel, catalog, AiTree::built_in(), who),
            };
            if let Operation::Attack { .. } = op {
                attacked.insert(duel.round());
            }
            duel.apply(catalog, who, op, T0).unwrap();
        }
    }

    panic!("the duel stalled in round {}", duel.round());
}

#[test]
fn every_pve_opponent_attacks_in_each_of_the_first_eight_rounds() {
    let Some((catalog, tables)) = catalog() else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let games = tables.games.iter().filter(|game| game.game_type == "PVE");
    let mut idle = Vec::new();
    let mut played = 0;
    for game in games {
        let enemy = catalog.deck(DeckId(game.enemy_card_group_id)).unwrap();
        // `Duel::new` refuses a deck whose skills the pack leaves unscripted.
        let unplayable = catalog.unplayable(enemy);
        if !unplayable.is_empty() {
            eprintln!("game {} skipped: {unplayable:?}", game.id);
            continue;
        }

        played += 1;
        let attacked = rounds_attacked(&catalog, enemy.clone(), RuleId(game.rule_id));
        if attacked != (1..=ROUNDS).collect() {
            idle.push((game.id, attacked));
        }
    }

    assert!(idle.is_empty(), "{idle:?}");
    assert!(played >= PLAYABLE_GAMES, "only {played} games played");
}
