//! Random PvP matching: official `checkCanMatch` and the punishment for refusing a match.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::is_open;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::basic::profile::Profile;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_resources::GcgTables;
use open_shen_types::{Retcode, Uid, UnixMillis};
use tracing::debug;

use crate::arena;
use crate::duel::{DuelProfile, check_free, enter_deck};
use crate::festival::match_game;
use crate::model::{GameId, GcgDeck, GcgProgress};

/// Official `OPEN_STATE_GCG_MATCH`.
pub const MATCH_OPEN_STATE: OpenStateId = OpenStateId(3302);

/// The match rows' `punishTimeList`, which 7.2 rows lack: `game.gcg.match_punish_secs`.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct MatchRules {
    pub punish: Vec<Duration>,
}

/// Set by the game: the card game match the player is starting, queued or confirming for.
#[derive(Resource, Clone, Copy, Default)]
pub struct QueuedMatch {
    pub of: Option<fn(&World, Entity) -> Option<u32>>,
}

/// What multi seats for the player once a team forms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchSeat {
    pub deck: GcgDeck,
    pub player: DuelProfile,
    /// The game the match plays; 0 is the default PvP game.
    pub game_id: GameId,
}

impl MatchSeat {
    pub(crate) fn of(world: &World, player: Entity, deck: GcgDeck) -> Self {
        let profile = world.get::<Profile>(player).map(DuelProfile::of);
        Self {
            deck,
            player: profile.unwrap_or_default(),
            game_id: GameId(0),
        }
    }
}

/// Official `checkCanMatch` and a festival's own check, then `checkCanEnterGame` without a level.
pub fn check_can_match(world: &World, player: Entity, match_id: u32) -> Result<MatchSeat, Retcode> {
    if !is_open(world, player, MATCH_OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    let now = world.resource::<WallClock>().now();
    let progress = world
        .get::<GcgProgress>(player)
        .cloned()
        .unwrap_or_default();
    if now < progress.ban_match_until {
        return Err(Retcode::GCG_BAN_MATCH);
    }
    let data = &world.resource::<GameData>().0;
    if data.gcg().matches.get(match_id).is_none() {
        return Err(Retcode::FAIL);
    }
    let punished = progress.matches.get(&match_id);
    if punished.is_some_and(|record| now < record.punish_end) {
        return Err(Retcode::GCG_MATCH_IN_PUNISH);
    }

    let game_id = match_game(world, player, match_id)?;

    let deck = if is_arena_match(data.gcg(), match_id) {
        if WorldFacts::of(world, player).in_mp() {
            return Err(Retcode::GCG_ARENA_START_CHALLENGE_IN_MP_MODE);
        }
        check_free(world, player).map_err(|error| error.retcode())?;
        arena::run_deck(world, player).ok_or(Retcode::FAIL)?
    } else {
        enter_deck(world, player, None)
            .map_err(|error| error.retcode())?
            .deck
    };

    Ok(MatchSeat {
        game_id,
        ..MatchSeat::of(world, player, deck)
    })
}

/// Agent pick: the arena value row's `matchId` queues the running run's arena duels.
pub fn is_arena_match(tables: &GcgTables, match_id: u32) -> bool {
    let value = tables.arena_values.get(arena::VALUE_ROW);
    value.is_some_and(|row| row.match_id == match_id)
}

/// The ban or punishment end official `checkCanMatch` writes into the start answer with `retcode`.
pub fn refusal_end(progress: &GcgProgress, match_id: u32, retcode: Retcode) -> Option<UnixMillis> {
    match retcode {
        Retcode::GCG_BAN_MATCH => Some(progress.ban_match_until),
        Retcode::GCG_MATCH_IN_PUNISH => {
            let record = progress.matches.get(&match_id)?;
            Some(record.punish_end)
        }
        _ => None,
    }
}

/// Official `onMatchConfirmRefuse`: the punishment grows with each refusal, capped at the last.
pub fn on_match_refused(
    progress: &mut GcgProgress,
    punish: &[Duration],
    match_id: u32,
    now: UnixMillis,
) {
    let record = progress.matches.entry(match_id).or_default();
    let refused = record.refuse_count;
    record.refuse_count = refused.saturating_add(1);
    let Some(last) = punish.len().checked_sub(1) else {
        return;
    };

    let index = usize::try_from(refused).map_or(last, |refused| refused.min(last));
    let millis = u64::try_from(punish[index].as_millis()).unwrap_or(u64::MAX);
    record.punish_end = UnixMillis(now.0.saturating_add(millis));
}

/// A match without a row keeps no record, as official `getMatchData`.
pub fn refuse_match(world: &mut World, uid: Uid, match_id: u32) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return debug!("{uid} refused card game match {match_id} after leaving");
    };
    let data = world.resource::<GameData>().0.clone();
    if data.gcg().matches.get(match_id).is_none() {
        return debug!("{uid} refused card game match {match_id}, which has no row");
    }

    let punish = world
        .get_resource::<MatchRules>()
        .cloned()
        .unwrap_or_default()
        .punish;
    let now = world.resource::<WallClock>().now();
    let mut entity = world.entity_mut(player);
    let mut progress = entity.entry::<GcgProgress>().or_default().into_mut();
    on_match_refused(&mut progress, &punish, match_id, now);
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        GcgArenaValueRow, GcgFestivalMode, GcgFestivalRow, GcgGameRow, GcgMatchRow, GcgTables,
        Table,
    };
    use open_shen_types::ActivityScheduleId;

    use super::*;
    use crate::festival::GcgFestivalReads;
    use crate::model::{
        ArenaDeck, BusinessType, Deck, DeckSlot, GcgActiveDuel, GcgArena, GcgCardId, GcgDeckSystem,
    };
    use crate::testing::{Harness, NOW, UID, gcg_tables, test_pack};

    const MATCH: u32 = 101;
    const GUIDE_SCHEDULE: ActivityScheduleId = ActivityScheduleId(5_119_001);
    const GUIDE_GAME: GameId = GameId(21);
    const LATER: UnixMillis = UnixMillis(NOW.0 + 60_000);

    fn match_harness() -> Harness {
        let mut harness = Harness::new();
        let mut pack = test_pack();
        let matches = vec![GcgMatchRow {
            id: MATCH,
            ..GcgMatchRow::default()
        }];
        pack.set_gcg(GcgTables {
            matches: Table::from_rows("matches", matches).unwrap(),
            ..gcg_tables()
        });
        harness
            .world
            .insert_resource(GameData(std::sync::Arc::new(pack)));
        harness
    }

    fn with_valid_deck(harness: &mut Harness) {
        let ids = |list: &[u32]| list.iter().copied().map(GcgCardId).collect();
        let deck = Deck {
            characters: ids(&[1, 2]),
            cards: ids(&[101, 102, 103, 104]),
            card_back: 7,
            ..Deck::default()
        };
        let mut sys = GcgDeckSystem::default();
        for card in [1, 2, 101, 102, 103, 104] {
            sys.cards.entry(GcgCardId(card)).or_default().count = 1;
        }
        sys.decks.insert(DeckSlot(1), deck);
        sys.current = Some(DeckSlot(1));
        harness.world.entity_mut(harness.player).insert(sys);
    }

    fn edit_progress(harness: &mut Harness, edit: impl FnOnce(&mut GcgProgress)) {
        let mut player = harness.world.entity_mut(harness.player);
        edit(&mut player.entry::<GcgProgress>().or_default().into_mut());
    }

    fn check(harness: &Harness, match_id: u32) -> Result<MatchSeat, Retcode> {
        check_can_match(&harness.world, harness.player, match_id)
    }

    #[test]
    fn check_can_match_refuses_a_ban_a_punishment_and_an_unknown_match_id() {
        let mut harness = match_harness();
        with_valid_deck(&mut harness);

        assert_eq!(check(&harness, MATCH), Err(Retcode::OPEN_STATE_NOT_OPEN));
        harness.open(MATCH_OPEN_STATE);
        edit_progress(&mut harness, |progress| progress.ban_match_until = LATER);
        assert_eq!(check(&harness, MATCH), Err(Retcode::GCG_BAN_MATCH));
        edit_progress(&mut harness, |progress| progress.ban_match_until = NOW);
        assert_eq!(check(&harness, MATCH + 1), Err(Retcode::FAIL));
        edit_progress(&mut harness, |progress| {
            progress.matches.entry(MATCH).or_default().punish_end = LATER;
        });
        assert_eq!(check(&harness, MATCH), Err(Retcode::GCG_MATCH_IN_PUNISH));
        edit_progress(&mut harness, |progress| progress.matches.clear());
        assert!(check(&harness, MATCH).is_ok());
    }

    #[test]
    fn a_festival_match_seats_its_mode_s_game_only_while_its_schedule_is_open() {
        let mut harness = match_harness();
        with_valid_deck(&mut harness);
        harness.open(MATCH_OPEN_STATE);
        let mut pack = test_pack();
        let festival = GcgFestivalRow {
            id: GUIDE_SCHEDULE.0,
            match_id: MATCH,
            mode_type: GcgFestivalMode::Paimon,
            open_day: 1,
            close_day: 10,
        };
        let game = GcgGameRow {
            id: GUIDE_GAME.0,
            mode_type: GcgFestivalMode::Paimon,
            ..GcgGameRow::default()
        };
        let matches = vec![GcgMatchRow {
            id: MATCH,
            ..GcgMatchRow::default()
        }];
        pack.set_gcg(GcgTables {
            matches: Table::from_rows("matches", matches).unwrap(),
            festivals: Table::from_rows("festivals", vec![festival]).unwrap(),
            games: Table::from_rows("games", vec![game]).unwrap(),
            ..gcg_tables()
        });
        harness
            .world
            .insert_resource(GameData(std::sync::Arc::new(pack)));

        let closed = check(&harness, MATCH);
        harness.world.insert_resource(GcgFestivalReads {
            open_schedules: |_, _| vec![GUIDE_SCHEDULE],
        });
        let open = check(&harness, MATCH);

        assert_eq!(closed, Err(Retcode::GCG_FESTIVAL_MODE_NOT_OPEN));
        assert_eq!(open.map(|seat| seat.game_id), Ok(GUIDE_GAME));
    }

    #[test]
    fn the_arena_match_needs_a_running_run_outside_co_op_and_seats_the_run_s_deck() {
        const ARENA_MATCH: u32 = 201;
        let mut harness = Harness::new();
        let mut pack = test_pack();
        let matches = [MATCH, ARENA_MATCH].map(|id| GcgMatchRow {
            id,
            ..GcgMatchRow::default()
        });
        let value = GcgArenaValueRow {
            id: 1,
            match_id: ARENA_MATCH,
            fail_limit: 3,
            win_limit: 5,
        };
        pack.set_gcg(GcgTables {
            matches: Table::from_rows("matches", matches.to_vec()).unwrap(),
            arena_values: Table::from_rows("arena values", vec![value]).unwrap(),
            ..gcg_tables()
        });
        harness
            .world
            .insert_resource(GameData(std::sync::Arc::new(pack)));
        harness.open(MATCH_OPEN_STATE);
        let ids = |list: &[u32]| list.iter().copied().map(GcgCardId).collect();
        let deck = ArenaDeck {
            name: "Run".into(),
            characters: ids(&[3, 4, 5]),
            cards: ids(&[201, 202]),
        };
        let arena = GcgArena {
            deck: Some(deck),
            ..GcgArena::default()
        };
        harness.world.entity_mut(harness.player).insert(arena);

        let idle = check(&harness, ARENA_MATCH);
        harness
            .world
            .get_mut::<GcgArena>(harness.player)
            .unwrap()
            .in_challenge = true;
        let seat = check(&harness, ARENA_MATCH).unwrap();
        let plain = check(&harness, MATCH);

        assert_eq!(idle, Err(Retcode::FAIL));
        assert_eq!(seat.deck.characters, ids(&[3, 4, 5]));
        assert_eq!(seat.deck.cards, ids(&[201, 202]));
        assert_eq!(plain, Err(Retcode::GCG_CUR_DECK_INVALID));
        let co_op = WorldFacts {
            players: 2,
            ..WorldFacts::default()
        };
        harness.world.entity_mut(harness.player).insert(co_op);
        assert_eq!(
            check(&harness, ARENA_MATCH),
            Err(Retcode::GCG_ARENA_START_CHALLENGE_IN_MP_MODE)
        );
        assert_eq!(check(&harness, MATCH), Err(Retcode::GCG_CUR_DECK_INVALID));
        harness
            .world
            .entity_mut(harness.player)
            .insert(WorldFacts::default());
        let active = GcgActiveDuel {
            duel_id: 5,
            verify_code: 7,
            business: BusinessType::Arena,
            game_id: GameId(10),
            custom_params: Vec::new(),
        };
        harness.world.entity_mut(harness.player).insert(active);
        assert_eq!(
            check(&harness, ARENA_MATCH),
            Err(Retcode::GCG_ALREADY_IN_DUEL)
        );
    }

    #[test]
    fn a_ban_or_a_punishment_refusal_names_its_end() {
        let mut progress = GcgProgress {
            ban_match_until: LATER,
            ..GcgProgress::default()
        };
        progress.matches.entry(MATCH).or_default().punish_end = NOW;

        let end = |retcode| refusal_end(&progress, MATCH, retcode);

        assert_eq!(end(Retcode::GCG_BAN_MATCH), Some(LATER));
        assert_eq!(end(Retcode::GCG_MATCH_IN_PUNISH), Some(NOW));
        assert_eq!(end(Retcode::GCG_CUR_DECK_INVALID), None);
        let other = refusal_end(&progress, MATCH + 1, Retcode::GCG_MATCH_IN_PUNISH);
        assert_eq!(other, None);
    }

    #[test]
    fn a_match_needs_a_valid_current_deck_and_no_duel() {
        let mut harness = match_harness();
        harness.open(MATCH_OPEN_STATE);

        assert_eq!(check(&harness, MATCH), Err(Retcode::GCG_CUR_DECK_INVALID));
        with_valid_deck(&mut harness);
        harness
            .world
            .get_mut::<Profile>(harness.player)
            .unwrap()
            .nickname = "Traveler".into();
        let seat = check(&harness, MATCH).unwrap();
        assert_eq!(seat.deck.card_back, 7);
        assert_eq!(seat.player.nickname, "Traveler");
        let active = GcgActiveDuel {
            duel_id: 5,
            verify_code: 7,
            business: crate::model::BusinessType::Match,
            game_id: crate::model::GameId(10),
            custom_params: Vec::new(),
        };
        harness.world.entity_mut(harness.player).insert(active);
        assert_eq!(check(&harness, MATCH), Err(Retcode::GCG_ALREADY_IN_DUEL));
    }

    #[test]
    fn refusing_a_match_punishes_by_the_refuse_count_capped_at_the_list_end() {
        let mut progress = GcgProgress::default();
        let punish = [Duration::from_secs(60), Duration::from_secs(300)];
        let ends = |progress: &GcgProgress| {
            let record = progress.matches[&MATCH];
            (record.refuse_count, record.punish_end)
        };

        on_match_refused(&mut progress, &punish, MATCH, NOW);
        assert_eq!(ends(&progress), (1, UnixMillis(NOW.0 + 60_000)));
        on_match_refused(&mut progress, &punish, MATCH, NOW);
        assert_eq!(ends(&progress), (2, UnixMillis(NOW.0 + 300_000)));
        on_match_refused(&mut progress, &punish, MATCH, NOW);
        assert_eq!(ends(&progress), (3, UnixMillis(NOW.0 + 300_000)));
    }

    #[test]
    fn an_empty_punish_list_never_punishes() {
        let mut progress = GcgProgress::default();

        on_match_refused(&mut progress, &[], MATCH, NOW);

        let record = progress.matches[&MATCH];
        assert_eq!(record.refuse_count, 1);
        assert_eq!(record.punish_end, UnixMillis(0));
    }

    #[test]
    fn refusing_a_match_without_a_row_records_nothing() {
        let mut harness = match_harness();
        let rules = MatchRules {
            punish: vec![Duration::from_secs(60)],
        };
        harness.world.insert_resource(rules);

        refuse_match(&mut harness.world, UID, MATCH + 1);
        refuse_match(&mut harness.world, UID, MATCH);

        let progress = harness.world.get::<GcgProgress>(harness.player).unwrap();
        let ids: Vec<u32> = progress.matches.keys().copied().collect();
        assert_eq!(ids, [MATCH]);
        let end = progress.matches[&MATCH].punish_end;
        assert_eq!(end, UnixMillis(NOW.0 + 60_000));
    }
}
