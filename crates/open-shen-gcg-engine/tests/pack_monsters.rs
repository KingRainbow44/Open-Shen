//! Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: every `PVE` game against its opponent.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use open_shen_gcg_engine::ai::{self, AiTree};
use open_shen_gcg_engine::{
    CardCatalog, CardId, Controller, DeckId, DeckList, Duel, DuelMode, DuelSetup, DuelTime,
    FirstHand, Operation, PveRule, RuleId, SeatKind, SeatSetup,
};
use open_shen_resources::{GcgGameRow, GcgTables, PackDir, ResourcesConfig};

const T0: DuelTime = DuelTime(0);
const ROUNDS: u32 = 8;
const STEP_CAP: usize = 400;
const PLAYER_CHARACTERS: [u32; 3] = [1301, 1103, 1501];
/// Outlasts `ROUNDS` rounds of attacks.
const PLAYER_HP: u32 = 900;
/// Low enough for either side to win.
const SPARRING_HP: u32 = 10;
/// Outlasts a duel to its round limit.
const DUEL_STEP_CAP: usize = 4000;
/// The `PVE` games of the 7.3 pack whose skills are all scripted; card 3309 shuts 11 more.
const PLAYABLE_GAMES: usize = 411;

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
        opening: None,
        fixed_rolls: Vec::new(),
        starting_cards: Vec::new(),
    }
}

/// Each `PVE` game the pack scripts in full, with its opponent's deck.
fn playable_games<'a>(
    catalog: &'a CardCatalog,
    tables: &'a GcgTables,
) -> Vec<(&'a GcgGameRow, &'a DeckList)> {
    let mut playable = Vec::new();
    for game in tables.games.iter().filter(|game| game.game_type == "PVE") {
        let enemy = catalog.deck(DeckId(game.enemy_card_group_id)).unwrap();
        // `Duel::new` refuses a deck whose skills the pack leaves unscripted.
        let unplayable = catalog.unplayable(enemy);
        if unplayable.is_empty() {
            playable.push((game, enemy));
        } else {
            eprintln!("game {} skipped: {unplayable:?}", game.id);
        }
    }

    playable
}

/// `enemy` on a monster seat against `PLAYER_CHARACTERS` of `player_hp` each.
fn duel_against(catalog: &CardCatalog, enemy: DeckList, rule: RuleId, player_hp: u32) -> Duel {
    let player = DeckList {
        characters: PLAYER_CHARACTERS.map(CardId).to_vec(),
        cards: Vec::new(),
    };
    let setup = DuelSetup {
        rule,
        first: FirstHand::Fixed(Controller::A),
        seats: [
            seat(player, vec![player_hp; PLAYER_CHARACTERS.len()], None),
            seat(enemy, Vec::new(), Some(PveRule::default())),
        ],
        timers: None,
        mode: DuelMode::default(),
        last_round: None,
    };
    let mut duel = Duel::new(catalog, setup, 1).unwrap();
    duel.start(catalog, T0);

    duel
}

/// The rounds in which the opponent attacked a player who only passes.
fn rounds_attacked(catalog: &CardCatalog, enemy: DeckList, rule: RuleId) -> BTreeSet<u32> {
    let mut duel = duel_against(catalog, enemy, rule, PLAYER_HP);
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

    let mut idle = Vec::new();
    for (game, enemy) in playable_games(&catalog, &tables) {
        let attacked = rounds_attacked(&catalog, enemy.clone(), RuleId(game.rule_id));
        if attacked != (1..=ROUNDS).collect() {
            idle.push((game.id, attacked));
        }
    }

    assert!(idle.is_empty(), "{idle:?}");
}

#[test]
fn every_pve_game_starts_but_those_whose_skills_the_pack_leaves_unscripted() {
    let Some((catalog, tables)) = catalog() else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let playable = playable_games(&catalog, &tables).len();

    assert!(playable >= PLAYABLE_GAMES, "only {playable} games start");
}

#[test]
fn every_pve_duel_played_by_both_sides_own_choices_ends() {
    let Some((catalog, tables)) = catalog() else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    for (game, enemy) in playable_games(&catalog, &tables) {
        let mut duel = duel_against(&catalog, enemy.clone(), RuleId(game.rule_id), SPARRING_HP);
        for _ in 0..DUEL_STEP_CAP {
            for who in Controller::ALL {
                if duel.awaiting().waits_for(who) {
                    let op = ai::decide(&duel, &catalog, AiTree::built_in(), who);
                    duel.apply(&catalog, who, op, T0).unwrap();
                }
            }

            if duel.outcome().is_some() {
                break;
            }
        }

        assert!(duel.outcome().is_some(), "game {} never ends", game.id);
    }
}
