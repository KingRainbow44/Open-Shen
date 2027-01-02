//! Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: its decks against the authored scripts.

use std::collections::BTreeMap;
use std::path::PathBuf;

use open_shen_gcg_engine::ai::{self, AiTree, AiTrees};
use open_shen_gcg_engine::{
    CardCatalog, CardGuid, CardId, CardKind, Controller, DeckId, DeckList, Duel, DuelMode,
    DuelSetup, DuelTime, FirstHand, Operation, ReserveCard, RuleId, SeatKind, SeatSetup,
    SetupError,
};
use open_shen_resources::{GcgTables, PackDir, ResourcesConfig};

/// `CONST_VALUE_GCG_DECK_SYSTEM_INIT_DECK` of the 7.2 `ConstValueExcelConfigData`.
const STARTER_CHARACTERS: [u32; 3] = [1301, 1103, 1501];
const STARTER_CARDS: [u32; 30] = [
    311101, 311201, 311301, 311401, 311501, 312401, 312301, 312101, 312601, 312201, 312501, 312701,
    322001, 321004, 321006, 332001, 332002, 333008, 332004, 332006, 332012, 332013, 332014, 332008,
    332009, 333005, 332007, 332010, 332011, 332005,
];
/// Game ids whose enemy deck the pack scripts in full: The Oceanid and the five tavern regulars.
const PLAYABLE_GAMES: [u32; 6] = [220101, 40001, 40002, 40003, 40004, 40005];
/// One game per enemy deck of weekly guests 201 to 221 (`GCGWeekLevelExcelConfigData`).
const GUEST_GAMES: [u32; 76] = [
    2011, 2012, 2013, 2015, 2021, 2022, 2023, 2025, 2031, 2032, 2033, 2035, 2041, 2042, 2043, 2045,
    2061, 2062, 2063, 2065, 2071, 2072, 2073, 2075, 2081, 2082, 2083, 2085, 2091, 2092, 2093, 2095,
    2101, 2102, 2103, 2105, 2111, 2112, 2113, 2115, 2131, 2132, 2133, 2135, 2141, 2142, 2143, 2145,
    2151, 2152, 2153, 2155, 2161, 2162, 2163, 2165, 2171, 2172, 2173, 2175, 2181, 2182, 2183, 2185,
    2191, 2192, 2193, 2195, 2201, 2202, 2203, 2205, 2211, 2212, 2213, 2215,
];
/// One game per enemy deck of weekly guests 222 to 230.
const WAVE3_GUEST_GAMES: [u32; 36] = [
    2221, 2222, 2223, 2225, 2231, 2232, 2233, 2235, 2241, 2242, 2243, 2245, 2251, 2252, 2253, 2255,
    2261, 2262, 2263, 2265, 2271, 2272, 2273, 2275, 2281, 2282, 2283, 2285, 2291, 2292, 2293, 2295,
    2301, 2302, 2303, 2305,
];
/// One game per enemy deck of weekly guests 231 to 242, but Yae Miko (234) and Kazuha (236).
const WAVE4_GUEST_GAMES: [u32; 40] = [
    2311, 2312, 2313, 2315, 2321, 2322, 2323, 2325, 2331, 2332, 2333, 2335, 2351, 2352, 2353, 2355,
    2371, 2372, 2373, 2375, 2381, 2382, 2383, 2385, 2391, 2392, 2393, 2395, 2401, 2402, 2403, 2405,
    2411, 2412, 2413, 2415, 2421, 2422, 2423, 2425,
];
/// One game per enemy deck of weekly guests 234, 236, 243 to 245, 247 and 249 to 253.
const WAVE5_GUEST_GAMES: [u32; 44] = [
    2341, 2342, 2343, 2345, 2361, 2362, 2363, 2365, 2431, 2432, 2433, 2435, 2441, 2442, 2443, 2445,
    2451, 2452, 2453, 2455, 2471, 2472, 2473, 2475, 2491, 2492, 2493, 2495, 2501, 2502, 2503, 2505,
    2511, 2512, 2513, 2515, 2521, 2522, 2523, 2525, 2531, 2532, 2533, 2535,
];
/// One game per enemy deck of weekly guests 255, 257 to 259 and 262.
const WAVE6_GUEST_GAMES: [u32; 20] = [
    2551, 2552, 2553, 2555, 2571, 2572, 2573, 2575, 2581, 2582, 2583, 2585, 2591, 2592, 2593, 2595,
    2621, 2622, 2623, 2625,
];
/// One game per enemy deck of weekly guest 254.
const WAVE7_GUEST_GAMES: [u32; 4] = [2541, 2542, 2543, 2545];
/// One game per enemy deck of weekly guests 263 and 265.
const WAVE9_GUEST_GAMES: [u32; 8] = [2631, 2632, 2633, 2635, 2651, 2652, 2653, 2655];
/// One game per enemy deck of weekly guests 266 and 270.
const WAVE12_GUEST_GAMES: [u32; 8] = [2661, 2662, 2663, 2665, 2701, 2702, 2703, 2705];
/// One game per enemy deck of weekly guest 267.
const WAVE13_GUEST_GAMES: [u32; 4] = [2671, 2672, 2673, 2675];
/// One game per enemy deck of weekly guests 246, 248, 264 and 269.
const WAVE16_GUEST_GAMES: [u32; 16] = [
    2461, 2462, 2463, 2465, 2481, 2482, 2483, 2485, 2641, 2642, 2643, 2645, 2691, 2692, 2693, 2695,
];
/// One game per enemy deck of weekly guests 256, 260 and 261.
const WAVE17_GUEST_GAMES: [u32; 12] = [
    2561, 2562, 2563, 2565, 2601, 2602, 2603, 2605, 2611, 2612, 2613, 2615,
];
/// One game per enemy deck of weekly guest 268, whose Furina changes her card mid-duel.
const WAVE18_GUEST_GAMES: [u32; 4] = [2681, 2682, 2683, 2685];
/// Clorinde's character invitation games, whose decks hold Furina.
const WAVE18_INVITATION_GAMES: [u32; 4] = [141201, 141202, 141203, 141204];
/// One game per enemy deck of weekly guests 271, 274 and 277, whose decks hold Nightsoul
/// characters.
const NIGHTSOUL_GUEST_GAMES: [u32; 12] = [
    2711, 2712, 2713, 2715, 2741, 2742, 2743, 2745, 2771, 2772, 2773, 2775,
];
/// The character invitation games of Kachina, Xilonen and Citlali.
const NIGHTSOUL_INVITATION_GAMES: [u32; 12] = [
    161001, 161002, 161003, 161004, 161101, 161102, 161103, 161104, 111401, 111402, 111403, 111404,
];
/// Mavuika's character invitation games, whose decks hold her, Xilonen and Citlali.
const MAVUIKA_INVITATION_GAMES: [u32; 4] = [131501, 131502, 131503, 131504];
/// One game per enemy deck of weekly guests 273, 278, 281, 284, 289 and 296.
const LATER_GUEST_GAMES: [u32; 24] = [
    2731, 2732, 2733, 2735, 2781, 2782, 2783, 2785, 2811, 2812, 2813, 2815, 2841, 2842, 2843, 2845,
    2891, 2892, 2893, 2895, 2961, 2962, 2963, 2965,
];
/// The character invitation games of Sethos, Lan Yan, Mizuki, Escoffier, Dahlia and Illuga.
const LATER_INVITATION_GAMES: [u32; 24] = [
    141301, 141302, 141303, 141304, 151201, 151202, 151203, 151204, 151401, 151402, 151403, 151404,
    111501, 111502, 111503, 111504, 121501, 121502, 121503, 121504, 161201, 161202, 161203, 161204,
];
/// One game per enemy deck of weekly guests 272, 275, 279, 283, 286 and 294.
const LATEST_GUEST_GAMES: [u32; 24] = [
    2721, 2722, 2723, 2725, 2751, 2752, 2753, 2755, 2791, 2792, 2793, 2795, 2831, 2832, 2833, 2835,
    2861, 2862, 2863, 2865, 2941, 2942, 2943, 2945,
];
/// The character invitation games of Emilie, Chasca, Heizou, Ifa, Ororon and Durin.
const LATEST_INVITATION_GAMES: [u32; 24] = [
    171001, 171002, 171003, 171004, 151101, 151102, 151103, 151104, 151301, 151302, 151303, 151304,
    151501, 151502, 151503, 151504, 141601, 141602, 141603, 141604, 131701, 131702, 131703, 131704,
];
/// One game per enemy deck of weekly guests 287, 290 to 293 and 295, whose decks hold Moonsign
/// characters.
const MOONSIGN_GUEST_GAMES: [u32; 24] = [
    2871, 2872, 2873, 2875, 2901, 2902, 2903, 2905, 2911, 2912, 2913, 2915, 2921, 2922, 2923, 2925,
    2931, 2932, 2933, 2935, 2951, 2952, 2953, 2955,
];
/// The character invitation games of Ineffa, Aino, Flins, Lauma, Nefer and Jahoda.
const MOONSIGN_INVITATION_GAMES: [u32; 24] = [
    141701, 141702, 141703, 141704, 121601, 121602, 121603, 121604, 141801, 141802, 141803, 141804,
    171101, 171102, 171103, 171104, 171201, 171202, 171203, 171204, 151601, 151602, 151603, 151604,
];
/// One game per enemy deck of weekly guests 280, 282, 285, 288 and 297, whose decks hold Iansan,
/// Varesa, Gaming, Mika or Varka.
const LAST_GUEST_GAMES: [u32; 20] = [
    2801, 2802, 2803, 2805, 2821, 2822, 2823, 2825, 2851, 2852, 2853, 2855, 2881, 2882, 2883, 2885,
    2971, 2972, 2973, 2975,
];
/// The character invitation games of Iansan, Varesa, Gaming, Mika and Varka.
const LAST_INVITATION_GAMES: [u32; 20] = [
    141401, 141402, 141403, 141404, 141501, 141502, 141503, 141504, 131601, 131602, 131603, 131604,
    111701, 111702, 111703, 111704, 151701, 151702, 151703, 151704,
];
/// Candace's character invitation games, whose decks hold her talent The Overflow.
const TALENT_INVITATION_GAMES: [u32; 4] = [120701, 120702, 120703, 120704];
/// The character invitation games of Wriothesley, Chevreuse, Zhongli and Navia.
const WAVE17_INVITATION_GAMES: [u32; 16] = [
    111101, 111102, 111103, 111104, 131301, 131302, 131303, 131304, 160301, 160302, 160303, 160304,
    160801, 160802, 160803, 160804,
];
/// Every game of NPC guests 101 to 120.
const NPC_GUEST_GAMES: [u32; 60] = [
    1011, 1012, 1013, 1014, 1015, 1021, 1022, 1023, 1024, 1025, 1031, 1032, 1033, 1034, 1035, 1041,
    1042, 1043, 1044, 1045, 1051, 1052, 1053, 1054, 1055, 1061, 1062, 1063, 1064, 1065, 1071, 1072,
    1073, 1074, 1075, 1081, 1082, 1083, 1084, 1085, 1091, 1092, 1093, 1094, 1095, 1101, 1102, 1103,
    1104, 1105, 1115, 1125, 1135, 1145, 1155, 1165, 1175, 1185, 1195, 1205,
];
/// Wave 15 cards whose random pools are scripted: Roulette Special, Chenyu Brew, three
/// adventure spots and four Melusine Supports.
const WAVE15_PLAYABLE_CARDS: [u32; 9] = [
    333030, 333029, 321032, 321033, 321034, 302206, 302211, 302214, 302215,
];
/// The 7.2 decks with reserve entries outside the Endless Swarm and puzzle stages.
const RESERVE_DECKS: [u32; 21] = [
    100, 101, 102, 202, 206, 207, 211, 11101, 12105, 12302, 12307, 13101, 13102, 14001, 14004,
    14101, 14104, 14204, 15302, 20001, 20004,
];
/// Reserve cards whose skill script the pack lacks.
const UNSCRIPTED_RESERVE: [(u32, u32); 0] = [];
const T0: DuelTime = DuelTime(0);
const ROUNDS: u32 = 4;
const SEEDS: [u64; 3] = [1, 2, 3];
/// More operations than this without reaching `ROUNDS` is a stalled duel.
const STEP_CAP: usize = 2000;

fn catalog() -> Option<(CardCatalog, GcgTables)> {
    let path = std::env::var_os("OPEN_SHEN_TEST_PACK")?;
    let pack = PackDir::open(&ResourcesConfig { path: PathBuf::from(path) }).unwrap();
    let tables = GcgTables::load(&pack).unwrap();

    Some((CardCatalog::load(&tables).unwrap(), tables))
}

fn scripted_games() -> impl Iterator<Item = u32> {
    PLAYABLE_GAMES
        .into_iter()
        .chain(GUEST_GAMES)
        .chain(WAVE3_GUEST_GAMES)
        .chain(WAVE4_GUEST_GAMES)
        .chain(WAVE5_GUEST_GAMES)
        .chain(WAVE6_GUEST_GAMES)
        .chain(WAVE7_GUEST_GAMES)
        .chain(NPC_GUEST_GAMES)
        .chain(WAVE9_GUEST_GAMES)
        .chain(WAVE12_GUEST_GAMES)
        .chain(WAVE13_GUEST_GAMES)
        .chain(WAVE16_GUEST_GAMES)
        .chain(WAVE17_GUEST_GAMES)
        .chain(TALENT_INVITATION_GAMES)
        .chain(WAVE17_INVITATION_GAMES)
        .chain(WAVE18_GUEST_GAMES)
        .chain(WAVE18_INVITATION_GAMES)
        .chain(NIGHTSOUL_GUEST_GAMES)
        .chain(NIGHTSOUL_INVITATION_GAMES)
        .chain(MAVUIKA_INVITATION_GAMES)
        .chain(LATER_GUEST_GAMES)
        .chain(LATER_INVITATION_GAMES)
        .chain(LATEST_GUEST_GAMES)
        .chain(LATEST_INVITATION_GAMES)
        .chain(MOONSIGN_GUEST_GAMES)
        .chain(MOONSIGN_INVITATION_GAMES)
        .chain(LAST_GUEST_GAMES)
        .chain(LAST_INVITATION_GAMES)
}

fn starter() -> DeckList {
    DeckList {
        characters: STARTER_CHARACTERS.map(CardId).to_vec(),
        cards: STARTER_CARDS.map(CardId).to_vec(),
    }
}

fn seat(kind: SeatKind, deck: DeckList) -> SeatSetup {
    SeatSetup {
        kind,
        deck,
        card_faces: BTreeMap::new(),
        card_back: 0,
        field_show: 0,
        hp_override: Vec::new(),
        pve_rule: None,
        reserve: Vec::new(),
        opening: None,
        fixed_rolls: Vec::new(),
        starting_cards: Vec::new(),
    }
}

/// Linnea's Talent, the only starting card without a script.
const UNWRITTEN_TALENT: u32 = 216_141;

#[test]
fn every_starting_card_but_the_unwritten_talent_is_playable() {
    let Some((catalog, tables)) = catalog() else {
        return;
    };

    let mut unplayable = Vec::new();
    for game in tables.games.iter() {
        let supports = game.init_card_list.iter().chain(&game.init_enemy_card_list);
        let talents = game.init_enemy_talent_list.iter();
        let cards = supports
            .copied()
            .chain(talents.map(|talent| talent.card_id));
        unplayable.extend(cards.filter(|card| !catalog.is_playable(CardId(*card))));
    }

    assert!(
        unplayable.iter().all(|card| *card == UNWRITTEN_TALENT),
        "{unplayable:?}"
    );
}

#[test]
fn every_starting_talent_names_a_slot_of_its_enemy_deck() {
    let Some((_, tables)) = catalog() else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    for game in tables.games.iter() {
        for talent in &game.init_enemy_talent_list {
            let deck = tables.decks.get(game.enemy_card_group_id);
            let size = deck.map_or(0, |deck| deck.character_list.len());
            let index = talent.character_index as usize;
            assert!((1..=size).contains(&index), "game {} slot {index}", game.id);
        }
    }
}

/// The starter deck against game `game`'s enemy deck, under the game's rule.
fn against(catalog: &CardCatalog, tables: &GcgTables, game: u32) -> DuelSetup {
    let row = tables.games.get(game).unwrap();
    let enemy = catalog
        .deck(DeckId(row.enemy_card_group_id))
        .unwrap()
        .clone();

    DuelSetup {
        rule: RuleId(row.rule_id),
        first: FirstHand::Random,
        seats: [
            seat(SeatKind::Built, starter()),
            seat(SeatKind::Fixed, enemy),
        ],
        timers: None,
        mode: DuelMode::default(),
        last_round: None,
    }
}

/// Dice selections worth trying for a cost of up to four: a prefix, or one face plus Omni.
fn selections(duel: &Duel, who: Controller) -> Vec<Vec<u32>> {
    let faces = duel.field(who).dice.faces().to_vec();
    let mut selections = vec![Vec::new()];
    for count in 1..=4.min(faces.len()) {
        let indices = 0..u32::try_from(faces.len()).unwrap();
        selections.push(indices.clone().take(count).collect());

        for face in &faces {
            let matching: Vec<u32> = indices
                .clone()
                .filter(|index| faces[*index as usize] == *face)
                .take(count)
                .collect();
            if matching.len() == count && !selections.contains(&matching) {
                selections.push(matching);
            }
        }
    }

    selections
}

/// Target lists a hand card may take: none, one own or opposing card, or two own characters.
fn target_lists(duel: &Duel, who: Controller) -> Vec<Vec<CardGuid>> {
    let own = duel.field(who);
    let theirs = duel.field(who.other());
    let mut lists = vec![Vec::new()];
    for card in own
        .characters
        .iter()
        .chain(&own.summons)
        .chain(&theirs.summons)
    {
        lists.push(vec![*card]);
    }

    for first in &own.characters {
        for second in &own.characters {
            if first != second {
                lists.push(vec![*first, *second]);
            }
        }
    }

    lists
}

/// The first hand card the duel accepts with some targets and dice, played on a copy.
fn play_any(duel: &Duel, catalog: &CardCatalog, who: Controller) -> Option<Operation> {
    for card in &duel.field(who).hand {
        for targets in target_lists(duel, who) {
            for dice in selections(duel, who) {
                let op = Operation::PlayCard {
                    card: *card,
                    dice,
                    targets: targets.clone(),
                    replace: None,
                };
                if duel.clone().apply(catalog, who, op.clone(), T0).is_ok() {
                    return Some(op);
                }
            }
        }
    }

    None
}

/// Plays `ROUNDS` rounds: every hand card the duel takes first, else `tree`'s choice.
fn play_out(catalog: &CardCatalog, setup: DuelSetup, seed: u64, tree: &AiTree) -> Duel {
    let mut duel = Duel::new(catalog, setup, seed).unwrap();
    duel.start(catalog, T0);

    for _ in 0..STEP_CAP {
        if duel.outcome().is_some() || duel.round() > ROUNDS {
            return duel;
        }

        for who in Controller::ALL {
            if !duel.awaiting().waits_for(who) {
                continue;
            }

            let acting = duel.awaiting() == &open_shen_gcg_engine::Awaiting::Action { who };
            let op = acting
                .then(|| play_any(&duel, catalog, who))
                .flatten()
                .unwrap_or_else(|| ai::decide(&duel, catalog, tree, who));

            if let Err(error) = duel.apply(catalog, who, op.clone(), T0) {
                panic!("round {}: {op:?} by {who:?} refused: {error}", duel.round());
            }
        }
    }

    panic!("the duel stalled in round {}", duel.round());
}

#[test]
fn the_starter_deck_and_every_scripted_deck_have_every_card_playable() {
    let Some((catalog, tables)) = catalog() else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    assert_eq!(catalog.unplayable(&starter()), []);

    for game in scripted_games() {
        let setup = against(&catalog, &tables, game);
        assert_eq!(catalog.unplayable(&setup.seats[1].deck), [], "game {game}");
        assert!(Duel::new(&catalog, setup, 1).is_ok(), "game {game}");
    }
}

#[test]
fn the_wave15_cards_with_scripted_pools_are_playable() {
    let Some((catalog, _)) = catalog() else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    for card in WAVE15_PLAYABLE_CARDS {
        assert!(catalog.is_playable(CardId(card)), "card {card}");
    }
}

#[test]
fn starter_deck_duels_against_each_scripted_deck_run_a_few_rounds() {
    let Some((catalog, tables)) = catalog() else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    for game in scripted_games() {
        for seed in SEEDS {
            let setup = against(&catalog, &tables, game);
            let duel = play_out(&catalog, setup, seed, AiTree::built_in());
            assert!(
                duel.outcome().is_some() || duel.round() > ROUNDS,
                "game {game} seed {seed}"
            );
        }
    }
}

#[test]
fn the_starter_deck_mirror_runs_a_few_rounds() {
    let Some((catalog, _)) = catalog() else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let setup = DuelSetup {
        rule: RuleId(1),
        first: FirstHand::Random,
        seats: [
            seat(SeatKind::Built, starter()),
            seat(SeatKind::Built, starter()),
        ],
        timers: None,
        mode: DuelMode::default(),
        last_round: None,
    };

    for seed in SEEDS {
        play_out(&catalog, setup.clone(), seed, AiTree::built_in());
    }
}

/// Plays `ROUNDS` rounds of `game`, its enemy seat on `tree` alone, giving the equipment played.
fn play_tree(
    catalog: &CardCatalog,
    tables: &GcgTables,
    game: u32,
    seed: u64,
    tree: &AiTree,
) -> u32 {
    let mut duel = Duel::new(catalog, against(catalog, tables, game), seed).unwrap();
    duel.start(catalog, T0);

    let mut equipped = 0;
    for _ in 0..STEP_CAP {
        if duel.outcome().is_some() || duel.round() > ROUNDS {
            return equipped;
        }

        for who in Controller::ALL {
            if !duel.awaiting().waits_for(who) {
                continue;
            }

            let op = match who {
                Controller::A => player_op(&duel, catalog, who),
                Controller::B => match ai::tree_choice(&duel, catalog, tree, who) {
                    Some(op) => op,
                    None => ai::decide(&duel, catalog, tree, who),
                },
            };

            if who == Controller::B && is_equipment(&duel, catalog, &op) {
                equipped += 1;
            }

            if let Err(error) = duel.apply(catalog, who, op.clone(), T0) {
                let round = duel.round();
                panic!("game {game} seed {seed} round {round}: {op:?} by {who:?} refused: {error}");
            }
        }
    }

    panic!(
        "game {game} seed {seed}: the duel stalled in round {}",
        duel.round()
    );
}

/// The starter seat: every hand card the duel takes first, else the default tree.
fn player_op(duel: &Duel, catalog: &CardCatalog, who: Controller) -> Operation {
    let acting = duel.awaiting() == &open_shen_gcg_engine::Awaiting::Action { who };

    acting
        .then(|| play_any(duel, catalog, who))
        .flatten()
        .unwrap_or_else(|| ai::decide(duel, catalog, AiTree::built_in(), who))
}

fn is_equipment(duel: &Duel, catalog: &CardCatalog, op: &Operation) -> bool {
    let Operation::PlayCard { card, .. } = op else {
        return false;
    };
    let id = duel.card(*card).map(|state| state.id);

    id.and_then(|id| catalog.card(id))
        .is_some_and(|def| def.kind == CardKind::Modify)
}

#[test]
fn every_deck_ai_row_loads_and_no_tree_choice_against_the_scripted_decks_is_refused() {
    let Some((catalog, tables)) = catalog() else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let (trees, errors) = AiTrees::load(&tables, &catalog);
    assert!(errors.is_empty(), "{errors:?}");

    for game in scripted_games() {
        let deck = DeckId(tables.games.get(game).unwrap().enemy_card_group_id);
        for seed in SEEDS {
            play_tree(&catalog, &tables, game, seed, trees.for_deck(deck));
        }
    }
}

#[test]
fn each_easy_one_deck_holding_equipment_plays_some() {
    let Some((catalog, tables)) = catalog() else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let (trees, _) = AiTrees::load(&tables, &catalog);
    let easy_one = |deck: DeckId| {
        let row = tables.deck_ais.get(deck.0);
        row.is_some_and(|row| row.behavior_tree == "ai_easy_1")
    };

    let holds_equipment = |deck: DeckId| {
        let cards = catalog
            .deck(deck)
            .map_or(&[][..], |list| list.cards.as_slice());
        let kind = |id: &CardId| catalog.card(*id).map(|def| def.kind);

        cards.iter().any(|id| kind(id) == Some(CardKind::Modify))
    };

    let mut decks = 0;
    for game in scripted_games() {
        let deck = DeckId(tables.games.get(game).unwrap().enemy_card_group_id);
        if !easy_one(deck) || !holds_equipment(deck) {
            continue;
        }

        decks += 1;
        let equipped: u32 = SEEDS
            .into_iter()
            .map(|seed| play_tree(&catalog, &tables, game, seed, trees.for_deck(deck)))
            .sum();
        assert!(equipped > 0, "game {game} deck {deck:?}");
    }

    assert!(decks > 0, "no scripted ai_easy_1 deck holds equipment");
}

#[test]
fn every_reserve_deck_seats_its_reserve_and_each_reserve_character_loads_with_its_skills() {
    let Some((catalog, tables)) = catalog() else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let mut unplayable = Vec::new();
    for deck in RESERVE_DECKS {
        let row = tables.decks.get(deck).unwrap();
        let reserve: Vec<ReserveCard> = row
            .reserve
            .iter()
            .filter(|entry| entry.id != 0)
            .map(|entry| ReserveCard { id: CardId(entry.id), cond_count: entry.cond_count })
            .collect();
        assert!(!reserve.is_empty(), "deck {deck}");
        let characters = reserve.iter().map(|card| card.id).collect();
        let lineup = DeckList { characters, cards: Vec::new() };
        for card in catalog.unplayable(&lineup) {
            unplayable.push((deck, card.0));
        }

        for card in &reserve {
            let def = catalog.character(card.id);
            let def = def.unwrap_or_else(|| panic!("deck {deck}: no character {:?}", card.id));
            for skill in &def.skills {
                assert!(catalog.skill(*skill).is_some(), "deck {deck}: {skill:?}");
            }
        }

        let enemy = catalog.deck(DeckId(deck)).unwrap().clone();
        let ai = SeatSetup { reserve, ..seat(SeatKind::Fixed, enemy) };
        let duel = DuelSetup {
            rule: RuleId(1),
            first: FirstHand::Random,
            seats: [seat(SeatKind::Built, starter()), ai],
            timers: None,
            mode: DuelMode::default(),
            last_round: None,
        };

        let refused = Duel::new(&catalog, duel, 1).err();
        let unknown = matches!(refused, Some(SetupError::UnknownCard(..)));
        assert!(!unknown, "deck {deck}: {refused:?}");
    }

    assert_eq!(
        unplayable, UNSCRIPTED_RESERVE,
        "(deck, reserve card) pairs that cannot run"
    );
}
