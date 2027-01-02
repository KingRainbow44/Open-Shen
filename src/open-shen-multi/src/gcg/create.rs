use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_gcg_engine::{
    CardCatalog, CardId, Controller, DeckId, DeckList, DiceCurve, DieFace, DuelMode, DuelSetup,
    Element, FirstHand, FixedRoll, PhaseTimers, PveRule, ReserveCard, RuleId, SeatKind, SeatSetup,
    SetupError, StartingCard,
};
use open_shen_resources::{GcgDiceCurve, GcgFestivalMode, GcgGameRow, GcgInitHand, GcgTables};
use open_shen_transport::ServerId;
use open_shen_transport::proto::{CreateGcgDuelReq, GcgPlayerData};
use open_shen_types::{Retcode, Uid};

use super::room::{Link, RoomTimes, Seat, is_endless_swarm};
use super::think::ThinkTimes;
use super::wire::SeatShow;
use crate::config::GcgConfig;

const TUTORIAL_1_1: u32 = 30_101;
const TUTORIAL_1_2: u32 = 30_102;
const TUTORIAL_1_4: u32 = 30_104;
/// Omnipotent Guide's mode card. Its skill fixes each roll to eight Omni.
const OMNIPOTENT_GUIDE: CardId = CardId(510_101);
/// Practice's combat status: the first card each round costs 2 less.
const PRACTICE: CardId = CardId(510_201);
/// Practice's character status: its character's first skill or Talent each round costs 1 less.
const PRACTICE_PER_CHARACTER: CardId = CardId(510_202);
/// Reinforcements' card: switches are fast, an opposing defeat by a Combat Action keeps the turn.
const REINFORCEMENTS: CardId = CardId(510_301);
/// Sprinting Stratagems' hidden card: 4 Omni and 4 different dice, fast switches, one card cut.
const SPRINTING_STRATAGEMS: CardId = CardId(510_401);
/// The `gameType` of Automatic Artistry, rule 3's only game.
const AUTOMATIC_ARTISTRY: &str = "PVE_ABC";
/// The `gameType` whose opponent shows its intentions and pays no dice.
const MONSTER_GAME: &str = "PVE";
/// Discover refreshes each Automatic Artistry side starts with. No pack column names it.
const ARTISTRY_DISCOVER_REFRESHES: u32 = 1;

/// What a create request turns into before a room is built around it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Plan {
    pub(crate) game_id: u32,
    pub(crate) setup: DuelSetup,
    pub(crate) seats: [Seat; 2],
    pub(crate) shows: [SeatShow; 2],
    pub(crate) times: RoomTimes,
}

/// The tables a create reads, beside the engine's catalog.
pub(crate) struct CreateData<'a> {
    pub(crate) tables: &'a GcgTables,
    pub(crate) catalog: &'a CardCatalog,
    /// `CONST_VALUE_GCG_DEFAULT_PVP_GAME_ID`, for a request naming game 0.
    pub(crate) default_pvp_game: Option<u32>,
}

/// Seats the request's players.
///
/// One player meets `ai_seat`, else `ai_deck`, else the enemy deck.
pub(crate) fn plan(
    request: &CreateGcgDuelReq,
    sender: ServerId,
    data: &CreateData<'_>,
    config: &GcgConfig,
) -> Result<Plan, Retcode> {
    let (game_id, game) = find_game(request, data)?;

    let rule = RuleId(game.rule_id);
    if data.catalog.rule(rule).is_none() {
        return Err(Retcode::GCG_GAME_ID_INVALID);
    }

    let mode = duel_mode(game)?;
    let endless_swarm = is_endless_swarm(request.business_type);
    let mut last_round = None;

    let [
        (first_seat, first_show, first_setup),
        (second_seat, second_show, second_setup),
    ] = match request.players.as_slice() {
        [one] => {
            let ai = ai_seat(request, game, data)?;
            if endless_swarm {
                last_round = stage_rounds(data.tables, game_id);
            }

            let (seat, show, mut setup) = player_seat(one, sender)?;
            setup.opening = preset_opening(game);
            setup.fixed_rolls = guide_rolls(game.id);
            setup.starting_cards = starting_supports(&game.init_card_list, data.catalog);

            [(seat, show, setup), ai]
        }
        [one, two] if one.uid != two.uid => [player_seat(one, sender)?, player_seat(two, sender)?],
        _ => return Err(Retcode::FAIL),
    };

    let times = room_times(data.tables, data.catalog, rule, config);
    let timers = phase_timers(config);

    Ok(Plan {
        game_id,
        setup: DuelSetup {
            rule,
            first: first_hand(game),
            seats: [first_setup, second_setup],
            timers,
            mode,
            last_round,
        },
        seats: [first_seat, second_seat],
        shows: [first_show, second_show],
        times,
    })
}

/// The game the request names, the match AI's or the default PvP game for id 0.
fn find_game<'a>(
    request: &CreateGcgDuelReq,
    data: &CreateData<'a>,
) -> Result<(u32, &'a GcgGameRow), Retcode> {
    let game_id = match (match_ai_game(request, data.tables), request.game_id) {
        (Some(id), _) => id,
        (None, 0) => data.default_pvp_game.ok_or(Retcode::GCG_GAME_ID_INVALID)?,
        (None, id) => id,
    };
    let Some(game) = data.tables.games.get(game_id) else {
        return Err(Retcode::GCG_GAME_ID_INVALID);
    };

    Ok((game_id, game))
}

fn player_seat(
    player: &GcgPlayerData,
    sender: ServerId,
) -> Result<(Seat, SeatShow, SeatSetup), Retcode> {
    let uid = Uid(player.uid);
    if uid == Uid(0) {
        return Err(Retcode::FAIL);
    }

    let game = ServerId::new(player.game).unwrap_or(sender);
    let seat = Seat::Player { uid, game, link: Link::Loading };

    Ok((seat, show(player), player_setup(player)))
}

fn phase_timers(config: &GcgConfig) -> Option<PhaseTimers> {
    config.operation_timers.map(|timers| PhaseTimers {
        turn_ms: timers.turn_ms,
        start_bonus_ms: timers.start_bonus_ms,
        roll_bonus_ms: timers.roll_bonus_ms,
        round_bonus_ms: timers.round_bonus_ms,
    })
}

/// The AI side of a one-player duel: its drafted or catalog deck, PvE rule, reserve and HP.
fn ai_seat(
    request: &CreateGcgDuelReq,
    game: &GcgGameRow,
    data: &CreateData<'_>,
) -> Result<(Seat, SeatShow, SeatSetup), Retcode> {
    let (deck, list) = match &request.ai_seat {
        Some(drafted) => (DeckId(0), deck_list(drafted)),
        None => ai_deck(request, game, data.catalog)?,
    };
    let mut setup = fixed(list);
    setup.pve_rule = (game.game_type == MONSTER_GAME).then(|| pve_rule(data.tables, deck));
    setup.reserve = reserve(data.tables, deck);
    setup.starting_cards = starting_supports(&game.init_enemy_card_list, data.catalog);
    setup
        .starting_cards
        .extend(starting_talents(game, data.catalog));
    if request.ai_hp_bonus > 0 {
        setup.hp_override = bonus_hp(&setup.deck, data.catalog, request.ai_hp_bonus);
    }

    Ok((Seat::Ai { deck }, SeatShow::default(), setup))
}

/// The rule's init and disconnect timeouts and AI think times, `[multi.gcg]` for the rest.
pub(crate) fn room_times(
    tables: &GcgTables,
    catalog: &CardCatalog,
    rule: RuleId,
    config: &GcgConfig,
) -> RoomTimes {
    let init = catalog
        .rule(rule)
        .and_then(|rule| rule.init_timeout_ms)
        .map(Duration::from_millis);
    let disconnect = match tables
        .rules
        .get(rule.0)
        .map_or(0, |row| row.disconnect_time_out)
    {
        0 => Duration::from_millis(config.reconnect_window_ms),
        secs => Duration::from_secs(u64::from(secs)),
    };

    RoomTimes {
        init,
        disconnect,
        ai_think: match tables.rule_ais.get(rule.0) {
            Some(row) => ThinkTimes::Rule(*row),
            None => ThinkTimes::Fixed(Duration::from_millis(config.ai_think_ms)),
        },
        heartbeat: Duration::from_millis(config.heartbeat_ms),
        linger: Duration::from_millis(config.linger_ms),
    }
}

/// A refused player deck is the client's deck error.
///
/// Anything else is the game's.
pub(crate) fn setup_retcode(error: &SetupError, seats: &[Seat; 2]) -> Retcode {
    let seat = match error {
        SetupError::DeckSize(seat, ..)
        | SetupError::CharacterCount(seat, ..)
        | SetupError::TooManyCopies(seat, ..)
        | SetupError::UnknownCard(seat, ..)
        | SetupError::OpeningSlot(seat, ..)
        | SetupError::StartingCardSlot(seat, ..)
        | SetupError::Unplayable(seat, ..) => Some(*seat),
        SetupError::UnknownRule(_)
        | SetupError::UnrunnableReactions(..)
        | SetupError::UnplayableMode(_) => None,
    };

    match seat.map(|seat: Controller| &seats[seat.index()]) {
        Some(Seat::Player { .. }) => Retcode::GCG_CUR_DECK_INVALID,
        _ => Retcode::GCG_GAME_ID_INVALID,
    }
}

/// The match row's `aiGameId`, `None` without one.
fn match_ai_game(request: &CreateGcgDuelReq, tables: &GcgTables) -> Option<u32> {
    let row = tables.matches.get(request.ai_match_id)?;
    Some(row.ai_game_id).filter(|&id| id != 0)
}

/// `ai_deck`, else the game's enemy deck, from the catalog.
fn ai_deck(
    request: &CreateGcgDuelReq,
    game: &GcgGameRow,
    catalog: &CardCatalog,
) -> Result<(DeckId, DeckList), Retcode> {
    let deck = match request.ai_deck {
        0 => DeckId(game.enemy_card_group_id),
        deck => DeckId(deck),
    };
    let list = catalog.deck(deck).ok_or(Retcode::GCG_GAME_ID_INVALID)?;

    Ok((deck, list.clone()))
}

/// The pick groups whose character and cards the engine can run, for a pick team's draft.
pub(crate) fn playable_pick_groups(tables: &GcgTables, catalog: &CardCatalog) -> Vec<u32> {
    let playable = |card: &u32| catalog.is_playable(CardId(*card));

    tables
        .pick_groups
        .iter()
        .filter(|group| playable(&group.character_id) && group.cards.iter().all(playable))
        .map(|group| group.id)
        .collect()
}

/// Any game row's mode.
///
/// `PVE_ABC` plays automatic, a festival mode with no rules is refused.
fn duel_mode(game: &GcgGameRow) -> Result<DuelMode, Retcode> {
    if game.game_type == AUTOMATIC_ARTISTRY || game.mode_type == GcgFestivalMode::Abc {
        return Ok(DuelMode {
            automatic: true,
            discover_refreshes: ARTISTRY_DISCOVER_REFRESHES,
            ..DuelMode::default()
        });
    }

    let combat_statuses = match game.mode_type {
        GcgFestivalMode::None | GcgFestivalMode::Pick => Vec::new(),
        GcgFestivalMode::Paimon => vec![OMNIPOTENT_GUIDE],
        GcgFestivalMode::CostReduction => vec![PRACTICE],
        GcgFestivalMode::Fast => vec![REINFORCEMENTS],
        GcgFestivalMode::RushPick => vec![SPRINTING_STRATAGEMS],
        GcgFestivalMode::Abc | GcgFestivalMode::Unknown => {
            return Err(Retcode::GCG_GAME_ID_INVALID);
        }
    };

    let character_statuses = match game.mode_type {
        GcgFestivalMode::CostReduction => vec![PRACTICE_PER_CHARACTER],
        _ => Vec::new(),
    };

    Ok(DuelMode {
        combat_statuses,
        character_statuses,
        skip_reroll: game.is_ignore_dice_phase,
        skip_redraw: game.is_ignore_redraw,
        keep_deck_order: game.is_ignore_deck_shuffle,
        ..DuelMode::default()
    })
}

/// A guide game's dice, inferred from its client tutorial, which takes no others.
///
/// Dice its steps never name are a guess.
fn guide_rolls(game: u32) -> Vec<FixedRoll> {
    const OMNI: DieFace = DieFace::Omni;
    const CRYO: DieFace = DieFace::Of(Element::Cryo);
    const HYDRO: DieFace = DieFace::Of(Element::Hydro);
    const PYRO: DieFace = DieFace::Of(Element::Pyro);
    const ELECTRO: DieFace = DieFace::Of(Element::Electro);
    const ANEMO: DieFace = DieFace::Of(Element::Anemo);
    const GEO: DieFace = DieFace::Of(Element::Geo);
    const DENDRO: DieFace = DieFace::Of(Element::Dendro);

    match game {
        TUTORIAL_1_1 => vec![
            FixedRoll {
                roll: vec![PYRO, PYRO, PYRO, PYRO, OMNI, OMNI, CRYO, ELECTRO],
                reroll: Vec::new(),
            },
            FixedRoll {
                roll: vec![PYRO, HYDRO, ELECTRO, ELECTRO, GEO, GEO, GEO, DENDRO],
                reroll: vec![PYRO, PYRO, HYDRO, HYDRO, OMNI, OMNI, CRYO],
            },
        ],
        TUTORIAL_1_2 => vec![FixedRoll {
            roll: vec![CRYO, CRYO, ELECTRO, ELECTRO, GEO, GEO, DENDRO, DENDRO],
            reroll: vec![CRYO, HYDRO, PYRO, PYRO, OMNI, ELECTRO],
        }],
        TUTORIAL_1_4 => vec![FixedRoll {
            roll: vec![DENDRO, DENDRO, DENDRO, GEO, GEO, ANEMO, ANEMO, HYDRO],
            reroll: vec![HYDRO, ELECTRO, GEO, GEO, DENDRO, DENDRO, ANEMO, ANEMO],
        }],
        _ => Vec::new(),
    }
}

/// The game's `initHand`.
///
/// The player is the first seat.
fn first_hand(game: &GcgGameRow) -> FirstHand {
    match game.init_hand {
        GcgInitHand::Random => FirstHand::Random,
        GcgInitHand::First => FirstHand::Fixed(Controller::A),
        GcgInitHand::Second => FirstHand::Fixed(Controller::B),
    }
}

/// The slot of the character the game opens the player's side with, `None` when they choose.
fn preset_opening(game: &GcgGameRow) -> Option<usize> {
    let slot = game.init_onstage_character_index.checked_sub(1)?;
    Some(slot as usize)
}

/// Skips a card the engine can't run yet, so it alone never refuses the game.
fn starting_supports(ids: &[u32], catalog: &CardCatalog) -> Vec<StartingCard> {
    ids.iter()
        .map(|id| StartingCard { id: CardId(*id), slot: None })
        .filter(|card| catalog.is_playable(card.id))
        .collect()
}

fn starting_talents(game: &GcgGameRow, catalog: &CardCatalog) -> Vec<StartingCard> {
    game.init_enemy_talent_list
        .iter()
        .filter_map(|talent| {
            let slot = talent.character_index.checked_sub(1)?;
            Some(StartingCard {
                id: CardId(talent.card_id),
                slot: Some(slot as usize),
            })
        })
        .filter(|card| catalog.is_playable(card.id))
        .collect()
}

fn deck_list(player: &GcgPlayerData) -> DeckList {
    DeckList {
        characters: player.characters.iter().copied().map(CardId).collect(),
        cards: player.cards.iter().copied().map(CardId).collect(),
    }
}

fn player_setup(player: &GcgPlayerData) -> SeatSetup {
    let deck = deck_list(player);
    let kind = if player.fixed_deck {
        SeatKind::Fixed
    } else {
        SeatKind::Built
    };

    SeatSetup {
        kind,
        deck,
        card_faces: player
            .card_faces
            .iter()
            .map(|(card, face)| (CardId(*card), *face))
            .collect(),
        card_back: player.card_back_id,
        field_show: player.field_id,
        hp_override: Vec::new(),
        pve_rule: None,
        reserve: Vec::new(),
        opening: None,
        fixed_rolls: Vec::new(),
        starting_cards: Vec::new(),
    }
}

fn fixed(deck: DeckList) -> SeatSetup {
    SeatSetup {
        kind: SeatKind::Fixed,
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

/// Each character's card HP plus `bonus`.
///
/// `check_seat` refuses an unknown character later.
fn bonus_hp(deck: &DeckList, catalog: &CardCatalog, bonus: u32) -> Vec<u32> {
    let hp = |id: &CardId| {
        catalog
            .character(*id)
            .map_or(0, |def| def.hp.saturating_add(bonus))
    };
    deck.characters.iter().map(hp).collect()
}

/// The deck row's reserve, padding dropped. Any deck gets it filled.
fn reserve(tables: &GcgTables, deck: DeckId) -> Vec<ReserveCard> {
    let Some(row) = tables.decks.get(deck.0) else {
        return Vec::new();
    };

    row.reserve
        .iter()
        .filter(|entry| entry.id != 0)
        .map(|entry| ReserveCard { id: CardId(entry.id), cond_count: entry.cond_count })
        .collect()
}

/// The round count of the Endless Swarm stage playing `game_id`.
fn stage_rounds(tables: &GcgTables, game_id: u32) -> Option<u32> {
    tables
        .pve_infinite_stages
        .iter()
        .find(|stage| stage.game_id == game_id && stage.rounds > 0)
        .map(|stage| stage.rounds)
}

/// The deck's own rule for its intentions, or the default one.
fn pve_rule(tables: &GcgTables, deck: DeckId) -> PveRule {
    let Some(row) = tables.pve_rules.get(deck.0) else {
        return PveRule::default();
    };

    PveRule {
        element_dice: dice_curve(row.element_dice),
        any_dice: dice_curve(row.any_dice),
        unaligned_priority: row.unaligned_priority,
        energy_priority: row.energy_priority,
    }
}

fn dice_curve(row: GcgDiceCurve) -> DiceCurve {
    DiceCurve {
        first: row.first,
        growth: row.growth,
        growth_max: row.growth_max,
    }
}

fn show(player: &GcgPlayerData) -> SeatShow {
    SeatShow {
        uid: player.uid,
        nickname: player.nickname.clone(),
        head_avatar_id: player.head_avatar_id,
        head_costume_id: player.head_costume_id,
        forbid_finish_challenges: player.forbid_finish_challenges.clone(),
        challenges: player.challenges.clone(),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_gcg_engine::TestCatalog;
    use open_shen_proto::game::GCGGameBusinessType;
    use open_shen_resources::{
        GcgDeckReserveRow, GcgDeckRow, GcgMatchRow, GcgPickGroupRow, GcgPveRuleRow, GcgPveStageRow,
        GcgRuleAiRow, GcgStartingTalentRow, Table,
    };

    use super::*;
    use crate::config::OperationTimers;

    const ENEMY: u32 = 7;
    const ENEMY_WITHOUT_RESERVE: u32 = 8;
    const GUIDE_GAME: u32 = 21;
    const PRACTICE_GAME: u32 = 22;
    const REINFORCEMENTS_GAME: u32 = 23;
    const TACTICAL_GAME: u32 = 24;
    const PRESET_OPENING_GAME: u32 = 30_102;
    const MONSTER_DECK_GAME: u32 = 25;
    const DEFAULT_RULE_GAME: u32 = 26;
    const STARTING_CARDS_GAME: u32 = 31;
    const UNKNOWN_CARD: u32 = 999_999;
    const AI_GAME_MATCH: u32 = 1;
    const PLAIN_MATCH: u32 = 2;

    fn tables() -> GcgTables {
        let deck = TestCatalog::deck();
        let enemy = GcgDeckRow {
            id: ENEMY,
            character_list: deck.characters.iter().map(|card| card.0).collect(),
            card_list: deck.cards.iter().map(|card| card.0).collect(),
            reserve: vec![
                GcgDeckReserveRow { id: 1701, cond_count: 2 },
                GcgDeckReserveRow { id: 1101, cond_count: 0 },
                GcgDeckReserveRow::default(),
            ],
        };
        let game = |id| GcgGameRow {
            id,
            rule_id: TestCatalog::RULE.0,
            enemy_card_group_id: ENEMY,
            ..GcgGameRow::default()
        };
        let mut tables = CardCatalog::for_tests().tables();
        let without_reserve = GcgDeckRow {
            id: ENEMY_WITHOUT_RESERVE,
            reserve: Vec::new(),
            ..enemy.clone()
        };
        tables.decks = Table::from_rows("decks", vec![enemy, without_reserve]).unwrap();
        let guide = GcgGameRow {
            mode_type: GcgFestivalMode::Paimon,
            is_ignore_dice_phase: true,
            ..game(GUIDE_GAME)
        };
        let practice = GcgGameRow {
            mode_type: GcgFestivalMode::CostReduction,
            ..game(PRACTICE_GAME)
        };
        let reinforcements = GcgGameRow {
            mode_type: GcgFestivalMode::Fast,
            ..game(REINFORCEMENTS_GAME)
        };
        let tactical = GcgGameRow {
            mode_type: GcgFestivalMode::Pick,
            enemy_card_group_id: 0,
            ..game(TACTICAL_GAME)
        };
        let preset_opening = GcgGameRow {
            init_onstage_character_index: 2,
            ..game(PRESET_OPENING_GAME)
        };
        let monster = GcgGameRow {
            game_type: "PVE".to_owned(),
            ..game(MONSTER_DECK_GAME)
        };
        let default_rule = GcgGameRow {
            game_type: "PVE".to_owned(),
            enemy_card_group_id: ENEMY_WITHOUT_RESERVE,
            ..game(DEFAULT_RULE_GAME)
        };
        let starting_cards = GcgGameRow {
            init_card_list: vec![TestCatalog::SUPPORT.0, UNKNOWN_CARD],
            init_enemy_card_list: vec![TestCatalog::SUPPORT.0],
            init_enemy_talent_list: vec![
                GcgStartingTalentRow {
                    character_index: 2,
                    card_id: TestCatalog::SUPPORT.0,
                },
                GcgStartingTalentRow { character_index: 1, card_id: UNKNOWN_CARD },
            ],
            ..game(STARTING_CARDS_GAME)
        };
        let games = vec![
            starting_cards,
            game(1101),
            game(10),
            guide,
            practice,
            reinforcements,
            tactical,
            monster,
            default_rule,
            preset_opening,
        ];
        tables.games = Table::from_rows("games", games).unwrap();
        let rule = GcgPveRuleRow {
            deck_id: ENEMY,
            element_dice: GcgDiceCurve { first: 6, growth: 1, growth_max: 2 },
            any_dice: GcgDiceCurve { first: 4, growth: 0, growth_max: 0 },
            unaligned_priority: 1,
            energy_priority: -1000,
        };
        tables.pve_rules = Table::from_rows("rules", vec![rule]).unwrap();
        let matches = vec![
            GcgMatchRow {
                id: AI_GAME_MATCH,
                ai_game_id: 1101,
                ..GcgMatchRow::default()
            },
            GcgMatchRow {
                id: PLAIN_MATCH,
                ai_game_id: 0,
                ..GcgMatchRow::default()
            },
        ];
        tables.matches = Table::from_rows("matches", matches).unwrap();
        let stage = GcgPveStageRow {
            id: 1001,
            schedule_id: 5_148_001,
            game_id: 1101,
            rounds: 4,
        };
        tables.pve_infinite_stages = Table::from_rows("stages", vec![stage]).unwrap();
        tables
    }

    fn player(uid: u32) -> GcgPlayerData {
        let deck = TestCatalog::deck();
        GcgPlayerData {
            uid,
            characters: deck.characters.iter().map(|card| card.0).collect(),
            cards: deck.cards.iter().map(|card| card.0).collect(),
            ..GcgPlayerData::default()
        }
    }

    fn request(game_id: u32, players: Vec<GcgPlayerData>) -> CreateGcgDuelReq {
        CreateGcgDuelReq { game_id, players, ..CreateGcgDuelReq::default() }
    }

    fn planned(request: &CreateGcgDuelReq, config: &GcgConfig) -> Result<Plan, Retcode> {
        let tables = tables();
        let catalog = CardCatalog::load(&tables).unwrap();
        let data = CreateData {
            tables: &tables,
            catalog: &catalog,
            default_pvp_game: Some(10),
        };
        plan(request, ServerId::new(4).unwrap(), &data, config)
    }

    #[test]
    fn a_created_duel_takes_its_timers_from_config_and_none_by_default() {
        let lone = request(1101, vec![player(1)]);
        let timers = OperationTimers {
            turn_ms: 25_000,
            round_bonus_ms: 60_000,
            ..OperationTimers::default()
        };
        let timed = GcgConfig {
            operation_timers: Some(timers),
            ..GcgConfig::default()
        };

        let untimed = planned(&lone, &GcgConfig::default()).unwrap();
        let timed = planned(&lone, &timed).unwrap();

        assert_eq!(untimed.setup.timers, None);
        let timers = timed.setup.timers.unwrap();
        assert_eq!((timers.turn_ms, timers.round_bonus_ms), (25_000, 60_000));
    }

    #[test]
    fn a_lone_player_meets_the_games_enemy_deck_as_a_fixed_ai_seat() {
        let planned = planned(&request(1101, vec![player(1)]), &GcgConfig::default()).unwrap();

        assert_eq!(planned.seats[1], Seat::Ai { deck: DeckId(ENEMY) });
        assert_eq!(planned.setup.seats[1].kind, SeatKind::Fixed);
        assert_eq!(planned.setup.seats[0].kind, SeatKind::Built);
        let Seat::Player { game, .. } = planned.seats[0] else {
            panic!("the first seat is the player's");
        };
        assert_eq!(game, ServerId::new(4).unwrap());
    }

    #[test]
    fn a_lone_player_with_a_drafted_opponent_meets_it_as_a_fixed_ai_seat() {
        let drafted = player(0);
        let lone = CreateGcgDuelReq {
            ai_seat: Some(drafted.clone()),
            ..request(TACTICAL_GAME, vec![player(1)])
        };

        let drafted_plan = planned(&lone, &GcgConfig::default()).unwrap();

        assert_eq!(drafted_plan.seats[1], Seat::Ai { deck: DeckId(0) });
        let ai = &drafted_plan.setup.seats[1];
        assert_eq!(ai.kind, SeatKind::Fixed);
        assert_eq!(ai.deck, deck_list(&drafted));
        assert_eq!(drafted_plan.setup.mode, DuelMode::default());
        let without = request(TACTICAL_GAME, vec![player(1)]);
        assert_eq!(
            planned(&without, &GcgConfig::default()),
            Err(Retcode::GCG_GAME_ID_INVALID),
            "a pick game has no enemy deck of its own"
        );
    }

    #[test]
    fn a_match_ai_fallback_plays_its_match_row_s_ai_game_else_the_match_s_game() {
        let fallback =
            |ai_match_id| CreateGcgDuelReq { ai_match_id, ..request(10, vec![player(1)]) };
        let config = GcgConfig::default();

        let ai_game = planned(&fallback(AI_GAME_MATCH), &config).unwrap();
        let without_ai_game = planned(&fallback(PLAIN_MATCH), &config).unwrap();
        let without_row = planned(&fallback(99), &config).unwrap();

        assert_eq!(ai_game.game_id, 1101);
        assert_eq!(without_ai_game.game_id, 10);
        assert_eq!(without_row.game_id, 10);
    }

    #[test]
    fn playable_pick_groups_leave_out_a_group_with_a_card_the_engine_cannot_run() {
        let deck = TestCatalog::deck();
        let ids = |cards: &[CardId]| -> Vec<u32> { cards.iter().map(|card| card.0).collect() };
        let group = |id, cards: Vec<u32>| GcgPickGroupRow {
            id,
            character_id: deck.characters[0].0,
            cards,
            weight: 100,
        };
        let mut tables = tables();
        let groups = vec![
            group(171_101, ids(&deck.cards[..4])),
            group(171_102, vec![TestCatalog::UNWRITTEN.0]),
        ];
        tables.pick_groups = Table::from_rows("groups", groups).unwrap();
        let catalog = CardCatalog::load(&tables).unwrap();

        assert_eq!(playable_pick_groups(&tables, &catalog), [171_101]);
    }

    #[test]
    fn only_the_ai_seat_of_a_pve_game_carries_a_rule_its_decks_own_or_the_default() {
        let rules = |game| {
            let planned = planned(&request(game, vec![player(1)]), &GcgConfig::default());
            planned.unwrap().setup.seats.map(|seat| seat.pve_rule)
        };

        let own = PveRule {
            element_dice: DiceCurve { first: 6, growth: 1, growth_max: 2 },
            any_dice: DiceCurve { first: 4, growth: 0, growth_max: 0 },
            unaligned_priority: 1,
            energy_priority: -1000,
        };
        assert_eq!(rules(MONSTER_DECK_GAME), [None, Some(own)]);
        assert_eq!(rules(DEFAULT_RULE_GAME), [None, Some(PveRule::default())]);
        assert_eq!(rules(1101), [None, None]);
    }

    #[test]
    fn an_ai_hp_bonus_raises_each_ai_character_s_hp_and_leaves_the_player_s() {
        let tables = tables();
        let catalog = CardCatalog::load(&tables).unwrap();
        let bonused = CreateGcgDuelReq { ai_hp_bonus: 3, ..request(1101, vec![player(1)]) };

        let plain = planned(&request(1101, vec![player(1)]), &GcgConfig::default()).unwrap();
        let bonused = planned(&bonused, &GcgConfig::default()).unwrap();

        let hp = |id: &CardId| catalog.character(*id).unwrap().hp + 3;
        let expected: Vec<u32> = TestCatalog::deck().characters.iter().map(hp).collect();
        assert!(plain.setup.seats[1].hp_override.is_empty());
        assert_eq!(bonused.setup.seats[1].hp_override, expected);
        assert!(bonused.setup.seats[0].hp_override.is_empty());
    }

    #[test]
    fn every_ai_seat_takes_its_deck_s_reserve_whatever_the_business_type() {
        let expected = [(1701, 2), (1101, 0)]
            .map(|(id, cond_count)| ReserveCard { id: CardId(id), cond_count });

        for business in [
            GCGGameBusinessType::NONE,
            GCGGameBusinessType::WORLD_CHALLENGE,
            GCGGameBusinessType::QUEST,
            GCGGameBusinessType::ACTIVITY_PVE_PUZZLE,
        ] {
            let request = CreateGcgDuelReq {
                business_type: u32::try_from(business.0).unwrap(),
                ..request(1101, vec![player(1)])
            };

            let planned = planned(&request, &GcgConfig::default()).unwrap();

            assert_eq!(planned.setup.seats[1].reserve, expected, "{}", business.0);
            assert_eq!(planned.setup.seats[0].reserve, [], "{}", business.0);
        }
    }

    #[test]
    fn a_drafted_ai_seat_has_no_reserve() {
        let lone = CreateGcgDuelReq {
            ai_seat: Some(player(0)),
            ..request(1101, vec![player(1)])
        };

        let planned = planned(&lone, &GcgConfig::default()).unwrap();

        assert_eq!(planned.seats[1], Seat::Ai { deck: DeckId(0) });
        assert_eq!(planned.setup.seats[1].reserve, []);
    }

    #[test]
    fn an_ai_deck_without_reserve_entries_has_no_reserve() {
        let request = CreateGcgDuelReq {
            ai_deck: ENEMY_WITHOUT_RESERVE,
            ..request(1101, vec![player(1)])
        };

        let planned = planned(&request, &GcgConfig::default()).unwrap();

        assert_eq!(planned.setup.seats[1].reserve, []);
    }

    #[test]
    fn only_an_endless_swarm_duel_takes_its_stage_s_rounds() {
        let swarm = CreateGcgDuelReq {
            business_type: 16,
            ..request(1101, vec![player(1)])
        };

        let plain = planned(&request(1101, vec![player(1)]), &GcgConfig::default()).unwrap();
        let swarm = planned(&swarm, &GcgConfig::default()).unwrap();

        assert_eq!(swarm.setup.last_round, Some(4));
        assert_eq!(plain.setup.last_round, None);
    }

    #[test]
    fn game_zero_is_the_default_pvp_game_and_an_unknown_game_is_refused() {
        let two = request(0, vec![player(1), player(2)]);
        let unknown = request(99, vec![player(1)]);
        let twice = request(0, vec![player(1), player(1)]);

        assert_eq!(planned(&two, &GcgConfig::default()).unwrap().game_id, 10);
        assert_eq!(
            planned(&unknown, &GcgConfig::default()),
            Err(Retcode::GCG_GAME_ID_INVALID)
        );
        assert_eq!(planned(&twice, &GcgConfig::default()), Err(Retcode::FAIL));
    }

    #[test]
    fn an_omnipotent_guide_game_starts_both_sides_on_its_status_with_no_reroll() {
        let two = request(GUIDE_GAME, vec![player(1), player(2)]);
        let plain = request(10, vec![player(1), player(2)]);

        let guide = planned(&two, &GcgConfig::default()).unwrap().setup.mode;
        let plain = planned(&plain, &GcgConfig::default()).unwrap().setup.mode;

        let expected = DuelMode {
            combat_statuses: vec![CardId(510_101)],
            skip_reroll: true,
            ..DuelMode::default()
        };
        assert_eq!(guide, expected);
        assert_eq!(plain, DuelMode::default());
    }

    #[test]
    fn the_first_hand_is_the_games_init_hand_and_random_without_one() {
        let game = |init_hand| GcgGameRow { init_hand, ..GcgGameRow::default() };

        assert_eq!(first_hand(&game(GcgInitHand::Random)), FirstHand::Random);
        assert_eq!(
            first_hand(&game(GcgInitHand::First)),
            FirstHand::Fixed(Controller::A)
        );
        assert_eq!(
            first_hand(&game(GcgInitHand::Second)),
            FirstHand::Fixed(Controller::B)
        );
    }

    #[test]
    fn a_practice_game_starts_both_sides_on_its_round_and_character_statuses() {
        let two = request(PRACTICE_GAME, vec![player(1), player(2)]);

        let practice = planned(&two, &GcgConfig::default()).unwrap().setup.mode;

        let expected = DuelMode {
            combat_statuses: vec![CardId(510_201)],
            character_statuses: vec![CardId(510_202)],
            skip_reroll: false,
            ..DuelMode::default()
        };
        assert_eq!(practice, expected);
    }

    #[test]
    fn a_reinforcements_game_starts_both_sides_on_its_combat_status() {
        let two = request(REINFORCEMENTS_GAME, vec![player(1), player(2)]);

        let reinforcements = planned(&two, &GcgConfig::default()).unwrap().setup.mode;

        let expected = DuelMode {
            combat_statuses: vec![CardId(510_301)],
            ..DuelMode::default()
        };
        assert_eq!(reinforcements, expected);
    }

    #[test]
    fn a_guide_game_keeps_its_deck_order_and_dealt_hands() {
        let game = GcgGameRow {
            is_ignore_deck_shuffle: true,
            is_ignore_redraw: true,
            ..GcgGameRow::default()
        };

        let mode = duel_mode(&game);

        let expected = DuelMode {
            skip_redraw: true,
            keep_deck_order: true,
            ..DuelMode::default()
        };
        assert_eq!(mode, Ok(expected));
    }

    /// `GCGDiceSideType` values, as the client's tutorial scripts write them.
    struct TutorialRound {
        rerolled: &'static [u32],
        spent: &'static [u32],
    }

    fn take(held: &mut Vec<u32>, sides: &[u32]) {
        for side in sides {
            let index = held.iter().position(|die| die == side);
            held.remove(index.unwrap_or_else(|| panic!("no die {side} in {held:?}")));
        }
    }

    fn assert_dice_allow(game: u32, rounds: &[TutorialRound]) {
        let sides =
            |faces: &[DieFace]| -> Vec<u32> { faces.iter().map(|face| face.wire()).collect() };
        let rolls = guide_rolls(game);
        assert_eq!(rolls.len(), rounds.len());

        for (fixed, round) in rolls.iter().zip(rounds) {
            let mut held = sides(&fixed.roll);
            assert_eq!(held.len(), 8);
            assert_eq!(fixed.reroll.len(), round.rerolled.len());

            take(&mut held, round.rerolled);
            held.extend(sides(&fixed.reroll));
            take(&mut held, round.spent);
        }
    }

    #[test]
    fn a_guide_game_s_dice_allow_every_step_of_its_tutorial() {
        let first = [
            TutorialRound { rerolled: &[], spent: &[3, 3, 3, 3, 8, 8] },
            TutorialRound {
                rerolled: &[2, 4, 4, 5, 5, 5, 6],
                spent: &[3, 2, 2, 3, 3, 8, 8],
            },
        ];
        let second = [TutorialRound {
            rerolled: &[4, 4, 5, 5, 6, 6],
            spent: &[1, 1, 1, 2, 3, 3, 8],
        }];
        let fourth = [TutorialRound {
            rerolled: &[6, 6, 6, 5, 5, 7, 7, 2],
            spent: &[2, 4, 5, 5, 6, 6, 7, 7],
        }];

        assert_dice_allow(TUTORIAL_1_1, &first);
        assert_dice_allow(TUTORIAL_1_2, &second);
        assert_dice_allow(TUTORIAL_1_4, &fourth);
    }

    #[test]
    fn a_guide_game_s_dice_go_to_the_player_s_side_only() {
        let guide = request(TUTORIAL_1_2, vec![player(1)]);

        let setup = planned(&guide, &GcgConfig::default()).unwrap().setup;

        let rolls = setup.seats.map(|seat| seat.fixed_rolls);
        assert_eq!(rolls, [guide_rolls(TUTORIAL_1_2), Vec::new()]);
    }

    #[test]
    fn a_game_s_opening_character_index_presets_the_player_s_side_only() {
        let preset = request(PRESET_OPENING_GAME, vec![player(1)]);
        let plain = request(1101, vec![player(1)]);

        let openings = |request| {
            let setup = planned(request, &GcgConfig::default()).unwrap().setup;
            setup.seats.map(|seat| seat.opening)
        };

        assert_eq!(openings(&preset), [Some(1), None]);
        assert_eq!(openings(&plain), [None, None]);
    }

    #[test]
    fn a_game_s_starting_cards_go_to_their_sides_without_the_ones_that_cannot_run() {
        let starting = request(STARTING_CARDS_GAME, vec![player(1)]);
        let support = StartingCard { id: TestCatalog::SUPPORT, slot: None };
        let equipped = StartingCard { slot: Some(1), ..support };

        let setup = planned(&starting, &GcgConfig::default()).unwrap().setup;

        let cards = setup.seats.map(|seat| seat.starting_cards);
        assert_eq!(cards, [vec![support], vec![support, equipped]]);
    }

    #[test]
    fn a_heated_battle_mode_whose_rules_are_not_built_is_refused() {
        let game = GcgGameRow {
            mode_type: GcgFestivalMode::Unknown,
            ..GcgGameRow::default()
        };

        let refused = duel_mode(&game);

        assert_eq!(refused, Err(Retcode::GCG_GAME_ID_INVALID));
    }

    #[test]
    fn an_automatic_artistry_game_plays_automatic_with_its_refreshes() {
        let by_type = GcgGameRow {
            game_type: "PVE_ABC".to_owned(),
            ..GcgGameRow::default()
        };
        let by_mode = GcgGameRow {
            mode_type: GcgFestivalMode::Abc,
            ..GcgGameRow::default()
        };

        let expected = DuelMode {
            automatic: true,
            discover_refreshes: 1,
            ..DuelMode::default()
        };
        assert_eq!(duel_mode(&by_type), Ok(expected.clone()));
        assert_eq!(duel_mode(&by_mode), Ok(expected));
    }

    #[test]
    fn a_pick_game_has_no_mode_status_and_sprinting_stratagems_its_hidden_card() {
        let game = |mode_type| GcgGameRow {
            mode_type,
            is_ignore_dice_phase: mode_type == GcgFestivalMode::RushPick,
            ..GcgGameRow::default()
        };

        let tactical = duel_mode(&game(GcgFestivalMode::Pick));
        let sprinting = duel_mode(&game(GcgFestivalMode::RushPick));

        assert_eq!(tactical, Ok(DuelMode::default()));
        let expected = DuelMode {
            combat_statuses: vec![CardId(510_401)],
            skip_reroll: true,
            ..DuelMode::default()
        };
        assert_eq!(sprinting, Ok(expected));
    }

    #[test]
    fn duel_mode_runs_every_festival_mode_resources_call_built() {
        let modes = [
            GcgFestivalMode::None,
            GcgFestivalMode::Paimon,
            GcgFestivalMode::CostReduction,
            GcgFestivalMode::Fast,
            GcgFestivalMode::Pick,
            GcgFestivalMode::RushPick,
            GcgFestivalMode::Abc,
            GcgFestivalMode::Unknown,
        ];

        for mode_type in modes {
            let game = GcgGameRow { mode_type, ..GcgGameRow::default() };
            let runs = duel_mode(&game).is_ok();
            let built = mode_type == GcgFestivalMode::None || mode_type.is_built();
            assert!(runs || !built, "{mode_type:?}");
        }
    }

    #[test]
    fn init_waits_for_the_rules_init_timeout() {
        let tables = tables();
        let catalog = CardCatalog::load(&tables).unwrap();

        let times = room_times(&tables, &catalog, TestCatalog::RULE, &GcgConfig::default());

        assert_eq!(times.init, Some(Duration::from_secs(100)));
    }

    #[test]
    fn a_rule_with_a_rule_ai_row_thinks_by_it_and_one_without_waits_the_configured_time() {
        let mut tables = tables();
        let catalog = CardCatalog::load(&tables).unwrap();
        let config = GcgConfig { ai_think_ms: 1500, ..GcgConfig::default() };
        let row = GcgRuleAiRow {
            rule_id: TestCatalog::RULE.0,
            swap_think_secs: [5, 7],
            ..GcgRuleAiRow::default()
        };

        let fixed = room_times(&tables, &catalog, TestCatalog::RULE, &config).ai_think;
        tables.rule_ais = Table::from_rows("rule ai", vec![row]).unwrap();
        let ruled = room_times(&tables, &catalog, TestCatalog::RULE, &config).ai_think;

        assert_eq!(fixed, ThinkTimes::Fixed(Duration::from_millis(1500)));
        assert_eq!(ruled, ThinkTimes::Rule(row));
    }

    #[test]
    fn a_rule_without_disconnect_timeout_uses_the_configured_window() {
        let mut tables = tables();
        let catalog = CardCatalog::load(&tables).unwrap();
        let config = GcgConfig::default();

        let window = room_times(&tables, &catalog, TestCatalog::RULE, &config).disconnect;
        let mut rule = tables.rules.get(TestCatalog::RULE.0).unwrap().clone();
        rule.disconnect_time_out = 120;
        tables.rules = Table::from_rows("rules", vec![rule]).unwrap();
        let ruled = room_times(&tables, &catalog, TestCatalog::RULE, &config).disconnect;

        assert_eq!(window, Duration::from_millis(180_000));
        assert_eq!(ruled, Duration::from_secs(120));
    }

    #[test]
    fn a_refused_player_deck_is_the_deck_retcode_and_an_npc_deck_the_games() {
        let seats = [
            Seat::Player {
                uid: Uid(1),
                game: ServerId::new(4).unwrap(),
                link: Link::Loading,
            },
            Seat::Ai { deck: DeckId(ENEMY) },
        ];
        let card = CardId(1);

        let own = SetupError::UnknownCard(Controller::A, card);
        let npc = SetupError::Unplayable(Controller::B, vec![card]);

        assert_eq!(setup_retcode(&own, &seats), Retcode::GCG_CUR_DECK_INVALID);
        assert_eq!(setup_retcode(&npc, &seats), Retcode::GCG_GAME_ID_INVALID);
    }
}
