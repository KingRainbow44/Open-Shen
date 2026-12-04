//! Card game PvE activity duels from the 7.2 client: the start's checks and the settle's score.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GCGLevelType, GCGPVEActivitySettle, GCGPVELevelDataInfo, GCGPVEStartGameReq,
    GCGPveInfiniteActivitySettle,
};
use open_shen_resources::{
    GcgChallengeRow, GcgPveChallengeRow, GcgPveStageRow, GcgTables, NewActivityType, Table,
};
use open_shen_types::PointId;
use tracing::debug;

use crate::challenge::{self, Settle};
use crate::deck::{self, DeckLimits};
use crate::duel::{DUEL_DUNGEON, DuelPlan, StartError};
use crate::model::{
    BusinessType, GameId, GcgCardId, GcgDeckSystem, GcgPve, PveBest, PveChoice, PveDuel,
};
use crate::watchers;

/// The affix type whose `param` is a `GCGChallengeExcelConfigData` id.
const CHALLENGE_AFFIX: &str = "GCG_AFFIX_CHALLENGE";
/// The affix type whose `param` is a skill no 7.2 table holds.
const SKILL_AFFIX: &str = "GCG_AFFIX_SKILL";
/// Each skill's "+N HP" from its affix text; the wiki puts it on the opponents (079).
const SKILL_HP: [(u32, u32); 11] = [
    (102_001, 1),
    (102_002, 2),
    (102_003, 3),
    (102_004, 4),
    (102_005, 5),
    (102_006, 6),
    (102_008, 10),
    (102_009, 15),
    (102_010, 20),
    (102_011, 25),
    (102_012, 30),
];

/// Filled by the game seam; until then no PvE activity is open and a new best tells nobody.
#[derive(Resource, Clone, Copy)]
pub struct GcgPveHooks {
    /// A new best or won stage of that kind; runs before its `GCGSettleNotify`, state first.
    pub best_kept: fn(&mut World, Entity, NewActivityType),
    /// The schedule of the player's opening activity of that type.
    pub opening_schedule: fn(&World, Entity, NewActivityType) -> Option<u32>,
}

impl Default for GcgPveHooks {
    fn default() -> Self {
        Self {
            best_kept: |_, _, _| {},
            opening_schedule: |_, _, _| None,
        }
    }
}

/// The 7.2 PvE stage activities; a stage id stands where a game's level id would.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PveStage {
    /// Endless Swarm: each defeated enemy card scores.
    Infinite,
    Puzzle,
}

impl PveStage {
    pub fn of(level_type: GCGLevelType) -> Option<Self> {
        match level_type {
            GCGLevelType::PVE_INFINITE => Some(Self::Infinite),
            GCGLevelType::PVE_PUZZLE => Some(Self::Puzzle),
            _ => None,
        }
    }

    pub const fn level_type(self) -> GCGLevelType {
        match self {
            Self::Infinite => GCGLevelType::PVE_INFINITE,
            Self::Puzzle => GCGLevelType::PVE_PUZZLE,
        }
    }

    pub fn activity_type(self) -> NewActivityType {
        match self {
            Self::Infinite => NewActivityType::GcgPveInfinite,
            Self::Puzzle => NewActivityType::GcgPvePuzzle,
        }
    }

    fn business(self) -> BusinessType {
        match self {
            Self::Infinite => BusinessType::PveInfinite,
            Self::Puzzle => BusinessType::PvePuzzle,
        }
    }

    fn stages(self, tables: &GcgTables) -> &Table<GcgPveStageRow> {
        match self {
            Self::Infinite => &tables.pve_infinite_stages,
            Self::Puzzle => &tables.pve_puzzle_stages,
        }
    }

    fn on_schedule(self, stage: u32, schedule: u32, tables: &GcgTables) -> bool {
        let row = self.stages(tables).get(stage);
        row.is_some_and(|row| row.schedule_id == schedule)
    }
}

/// The player's side of a PvE start; `schedule` is the opening `GCG_PVE` activity's.
pub struct PveView<'a> {
    pub schedule: Option<u32>,
    pub sys: &'a GcgDeckSystem,
    /// A duel still being created; an active one is given up instead, as a level start does.
    pub creating_duel: bool,
}

/// A challenge of the opening schedule, one of its levels and its affixes, then the duel's deck.
pub fn plan_start(
    view: &PveView<'_>,
    req: &GCGPVEStartGameReq,
    tables: &GcgTables,
    limits: &DeckLimits,
) -> Result<DuelPlan, StartError> {
    let schedule = view.schedule.ok_or(StartError::ActivityClosed)?;
    let challenge = tables.pve_challenges.get(req.level_id);
    let challenge = challenge.filter(|row| row.schedule_id == schedule);
    let challenge = challenge.ok_or(StartError::UnknownPveChallenge(req.level_id))?;

    let game_id = GameId(req.game_id);
    if !challenge
        .level_list
        .iter()
        .any(|level| level.id == req.game_id)
    {
        return Err(StartError::PveGameNotOffered(game_id));
    }
    check_affixes(challenge, &req.affix_list)?;
    if view.creating_duel {
        return Err(StartError::InDuel);
    }

    let game = tables.games.get(req.game_id);
    let game = game.ok_or(StartError::UnknownLevel(game_id))?;
    let deck = deck::duel_deck(view.sys, game, tables, limits)?;

    Ok(DuelPlan {
        business: BusinessType::PveActivity,
        game_id,
        deck: deck.deck,
        fixed_deck: deck.fixed,
        custom_params: Vec::new(),
        dungeon_id: DUEL_DUNGEON,
        point_id: PointId(0),
        forbid_finish_challenges: Vec::new(),
        pve: Some(PveChoice {
            level_id: req.level_id,
            affixes: req.affix_list.clone(),
        }),
        opponent: None,
        ai_hp_bonus: ai_hp_bonus(&req.affix_list, tables),
        challenges: affix_challenges(&req.affix_list, tables),
    })
}

/// A stage of the opening schedule, then its game's duel; the stage rides on to the settle.
pub fn plan_stage(
    view: &PveView<'_>,
    kind: PveStage,
    stage_id: u32,
    tables: &GcgTables,
    limits: &DeckLimits,
) -> Result<DuelPlan, StartError> {
    let schedule = view.schedule.ok_or(StartError::ActivityClosed)?;
    let stage = kind.stages(tables).get(stage_id);
    let stage = stage.filter(|row| row.schedule_id == schedule);
    let stage = stage.ok_or(StartError::UnknownPveChallenge(stage_id))?;
    if view.creating_duel {
        return Err(StartError::InDuel);
    }

    let game_id = GameId(stage.game_id);
    let game = tables.games.get(stage.game_id);
    let game = game.ok_or(StartError::UnknownLevel(game_id))?;
    let deck = deck::duel_deck(view.sys, game, tables, limits)?;

    Ok(DuelPlan {
        business: kind.business(),
        game_id,
        deck: deck.deck,
        fixed_deck: deck.fixed,
        custom_params: Vec::new(),
        dungeon_id: DUEL_DUNGEON,
        point_id: PointId(0),
        forbid_finish_challenges: Vec::new(),
        pve: Some(PveChoice {
            level_id: stage_id,
            affixes: Vec::new(),
        }),
        opponent: None,
        ai_hp_bonus: 0,
        challenges: Vec::new(),
    })
}

/// The challenge row each chosen challenge affix names, judged in the duel as a level's are.
fn affix_challenges(affixes: &[u32], tables: &GcgTables) -> Vec<GcgChallengeRow> {
    let rows = affixes
        .iter()
        .filter_map(|affix| tables.pve_affixes.get(*affix));
    let challenges = rows.filter(|row| row.affix_type == CHALLENGE_AFFIX);

    challenges
        .filter_map(|row| tables.challenges.get(row.param))
        .cloned()
        .collect()
}

/// Agent pick: every AI character gains each chosen skill affix's HP, as an equal fallback.
fn ai_hp_bonus(affixes: &[u32], tables: &GcgTables) -> u32 {
    let rows = affixes
        .iter()
        .filter_map(|affix| tables.pve_affixes.get(*affix));
    let skills = rows.filter(|row| row.affix_type == SKILL_AFFIX);
    let hp = skills.filter_map(|row| SKILL_HP.iter().find(|(skill, _)| *skill == row.param));

    hp.map(|(_, hp)| hp).sum()
}

/// One affix per list, in list order, 0 for none: the 7.2 client always sends exactly that.
fn check_affixes(challenge: &GcgPveChallengeRow, affixes: &[u32]) -> Result<(), StartError> {
    if affixes.len() != challenge.affix_lists.len() {
        return Err(StartError::AffixCount(affixes.len()));
    }
    let foreign = affixes
        .iter()
        .zip(&challenge.affix_lists)
        .find(|(affix, offered)| **affix != 0 && !offered.contains(affix));
    match foreign {
        Some((affix, _)) => Err(StartError::AffixNotOffered(*affix)),
        None => Ok(()),
    }
}

/// Keeps the created PvE duel's choice, saved, until its settle.
pub(crate) fn on_created(world: &mut World, player: Entity, duel_id: u32, choice: PveChoice) {
    let mut entity = world.entity_mut(player);
    let mut pve = entity.entry::<GcgPve>().or_default().into_mut();
    pve.running = Some(PveDuel { duel_id, choice });
}

/// `pve_activity_settle` for the running PvE duel's settle; a loss carries none.
pub(crate) fn on_settle(
    world: &mut World,
    player: Entity,
    settle: &Settle,
) -> Option<GCGPVEActivitySettle> {
    let data = world.resource::<GameData>().0.clone();
    let mut pve = world.get_mut::<GcgPve>(player)?;
    let running = pve.running.take_if(|duel| duel.duel_id == settle.duel_id)?;
    if !settle.is_win {
        return None;
    }

    let level_id = running.choice.level_id;
    let Some(challenge) = data.gcg().pve_challenges.get(level_id) else {
        debug!("PvE challenge {level_id} is gone, its win scores nothing");
        return None;
    };
    let score_list = score_list(challenge, settle, &running.choice.affixes, data.gcg());
    let total = score_list.iter().sum();
    let is_new_record = record(&mut pve, running.choice, settle.game_id, total);
    let best = pve.bests.get(&level_id).map_or(0, |best| best.max_score);
    if is_new_record {
        best_kept(world, player, NewActivityType::GcgPve);
    }
    watchers::report_pve_best(world, player, level_id, best);

    Some(GCGPVEActivitySettle {
        level_id,
        score_list,
        is_new_record,
        ..GCGPVEActivitySettle::default()
    })
}

/// Agent pick: every end of an Endless Swarm duel scores, a loss or a give up included.
pub(crate) fn on_infinite_settle(
    world: &mut World,
    player: Entity,
    settle: &Settle,
) -> Option<GCGPveInfiniteActivitySettle> {
    let data = world.resource::<GameData>().0.clone();
    let stage = take_running(world, player, settle)?;
    let score = infinite_score(settle.game_id, &settle.defeated_opponent_cards, data.gcg());

    let mut entity = world.entity_mut(player);
    let mut pve = entity.entry::<GcgPve>().or_default().into_mut();
    let previous = pve.infinite_bests.get(&stage).copied();
    let is_new_record = score > previous.unwrap_or(0);
    if !settle.defeated_opponent_cards.is_empty() || previous.is_some() {
        let best = previous.unwrap_or(0).max(score);
        pve.infinite_bests.insert(stage, best);
        debug!("Endless Swarm stage {stage} scored {score}, best {best}");

        if is_new_record {
            best_kept(world, player, NewActivityType::GcgPveInfinite);
        }
        watchers::report_pve_infinite_best(world, player, stage, best);
    }

    Some(GCGPveInfiniteActivitySettle {
        level_id: stage,
        score,
        is_new_record,
        ..GCGPveInfiniteActivitySettle::default()
    })
}

/// A won puzzle stage is kept; its watchers hear every win.
pub(crate) fn on_puzzle_settle(world: &mut World, player: Entity, settle: &Settle) {
    let Some(stage) = take_running(world, player, settle) else {
        return;
    };
    if !settle.is_win {
        return;
    }

    let mut entity = world.entity_mut(player);
    let mut pve = entity.entry::<GcgPve>().or_default().into_mut();
    if pve.puzzles_won.insert(stage) {
        best_kept(world, player, NewActivityType::GcgPvePuzzle);
    }

    watchers::report_pve_puzzle_win(world, player, stage);
}

fn best_kept(world: &mut World, player: Entity, activity_type: NewActivityType) {
    let hooks = world.get_resource::<GcgPveHooks>().copied();
    (hooks.unwrap_or_default().best_kept)(world, player, activity_type);
}

/// The running stage's id when this settle ends its duel; it stops running either way.
fn take_running(world: &mut World, player: Entity, settle: &Settle) -> Option<u32> {
    let mut pve = world.get_mut::<GcgPve>(player)?;
    let running = pve.running.take_if(|duel| duel.duel_id == settle.duel_id)?;

    Some(running.choice.level_id)
}

/// Each defeated enemy card's `ActivityGCGPVEInfiniteMonsterScoreExcelConfigData` score.
fn infinite_score(game_id: GameId, defeated: &[GcgCardId], tables: &GcgTables) -> u32 {
    let score_of = |card: &GcgCardId| {
        let mut rows = tables.pve_infinite_scores.iter();
        let row = rows.find(|row| row.game_id == game_id.0 && row.card_id == card.0);
        row.map_or(0, |row| row.score)
    };

    defeated.iter().map(score_of).sum()
}

/// The level's `baseScore`, then each chosen affix's score in slot order, 0 entries skipped.
fn score_list(
    challenge: &GcgPveChallengeRow,
    settle: &Settle,
    affixes: &[u32],
    tables: &GcgTables,
) -> Vec<u32> {
    let game = settle.game_id.0;
    let level = challenge.level_list.iter().find(|level| level.id == game);
    if level.is_none() {
        debug!(
            "game {game} is not a level of PvE challenge {}, its base scores 0",
            challenge.id
        );
    }
    let base = level.map_or(0, |level| level.base_score);

    let chosen = affixes.iter().filter(|affix| **affix != 0);
    let affix_scores = chosen.map(|affix| affix_score(*affix, settle, tables));

    std::iter::once(base).chain(affix_scores).collect()
}

/// The affix row's `score`; a challenge affix the duel missed scores 0, which 7.2 shows as text.
fn affix_score(affix: u32, settle: &Settle, tables: &GcgTables) -> u32 {
    let Some(row) = tables.pve_affixes.get(affix) else {
        return 0;
    };
    let judged = tables.challenges.get(row.param);
    let met = row.affix_type != CHALLENGE_AFFIX
        || judged.is_some_and(|challenge| challenge::judge(challenge, settle));

    if met { row.score } else { 0 }
}

/// Keeps the win as the challenge's best when `total` beats it; true for a new record.
fn record(pve: &mut GcgPve, choice: PveChoice, game_id: GameId, total: u32) -> bool {
    let best = pve
        .bests
        .get(&choice.level_id)
        .map_or(0, |best| best.max_score);
    if total <= best {
        return false;
    }

    let kept = PveBest {
        max_score: total,
        game_id,
        affixes: choice.affixes,
    };
    pve.bests.insert(choice.level_id, kept);

    true
}

/// `GCGPVEDetailInfo.level_data_list`: the best of each won challenge of `schedule`.
pub fn level_data(pve: &GcgPve, schedule: u32, tables: &GcgTables) -> Vec<GCGPVELevelDataInfo> {
    let mut levels = Vec::new();
    for (&level_id, best) in &pve.bests {
        let row = tables.pve_challenges.get(level_id);
        if !row.is_some_and(|challenge| challenge.schedule_id == schedule) {
            continue;
        }
        levels.push(GCGPVELevelDataInfo {
            level_id,
            max_score: best.max_score,
            game_id: best.game_id.0,
            affix_list: best.affixes.clone(),
            ..GCGPVELevelDataInfo::default()
        });
    }

    levels
}

/// `GCGPveInfiniteDetailInfo.level_best_score_map`: each kept Endless Swarm best of `schedule`.
pub fn infinite_bests(pve: &GcgPve, schedule: u32, tables: &GcgTables) -> BTreeMap<u32, u32> {
    let on_schedule = |stage: &u32| PveStage::Infinite.on_schedule(*stage, schedule, tables);
    let bests = pve
        .infinite_bests
        .iter()
        .filter(|(stage, _)| on_schedule(stage));

    bests.map(|(stage, best)| (*stage, *best)).collect()
}

/// `GCGPvePuzzleDetailInfo.passed_level_list`: each won puzzle stage of `schedule`.
pub fn puzzles_won(pve: &GcgPve, schedule: u32, tables: &GcgTables) -> Vec<u32> {
    let on_schedule = |stage: &&u32| PveStage::Puzzle.on_schedule(**stage, schedule, tables);

    pve.puzzles_won
        .iter()
        .filter(on_schedule)
        .copied()
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{GcgGameRow, GcgPveAffixRow, GcgPveInfiniteScoreRow, GcgPveLevel};

    use super::*;
    use crate::deck::tests::{limits, owner, tables};
    use crate::duel::tests::valid_deck_owner;

    const SCHEDULE: u32 = 5_143_001;
    const CHALLENGE: u32 = 1001;

    fn pve_tables() -> GcgTables {
        let level = |id| GcgPveLevel {
            id,
            base_score: (id % 10) * 1000,
        };
        let challenge = |id, schedule_id, games: [u32; 2]| GcgPveChallengeRow {
            id,
            schedule_id,
            level_list: games.into_iter().map(level).collect(),
            affix_lists: vec![vec![101, 102], vec![100_121]],
        };
        let challenges = vec![
            challenge(CHALLENGE, SCHEDULE, [60111, 60112]),
            challenge(1002, SCHEDULE + 1, [60121, 60122]),
        ];
        let game = |id| GcgGameRow {
            id,
            ..GcgGameRow::default()
        };

        let affix = |id, affix_type: &str, param, score| GcgPveAffixRow {
            id,
            affix_type: affix_type.into(),
            param,
            score,
        };
        let affixes = vec![
            affix(101, CHALLENGE_AFFIX, 16, 500),
            affix(102, SKILL_AFFIX, 102_001, 800),
            affix(104, CHALLENGE_AFFIX, 99, 1000),
            affix(100_121, SKILL_AFFIX, 102_003, 1500),
        ];
        let at_most_6_rounds = GcgChallengeRow {
            id: 16,
            challenge_type: "GCG_CHALLENGE_ROUND_NUM".into(),
            param_list: vec![String::new(); 4],
            progress: 7,
            is_achieve_fail: true,
        };

        GcgTables {
            pve_challenges: Table::from_rows("pve", challenges).unwrap(),
            pve_affixes: Table::from_rows("affixes", affixes).unwrap(),
            challenges: Table::from_rows("challenges", vec![at_most_6_rounds]).unwrap(),
            games: Table::from_rows("games", vec![game(60111), game(60121)]).unwrap(),
            ..tables()
        }
    }

    fn req(level_id: u32, game_id: u32, affix_list: Vec<u32>) -> GCGPVEStartGameReq {
        GCGPVEStartGameReq {
            level_id,
            game_id,
            affix_list,
            ..GCGPVEStartGameReq::default()
        }
    }

    fn won(game: u32, rounds: u32) -> Settle {
        Settle {
            game_id: GameId(game),
            is_win: true,
            rounds,
            ..Settle::default()
        }
    }

    fn plan(sys: &GcgDeckSystem, req: &GCGPVEStartGameReq) -> Result<DuelPlan, StartError> {
        let view = PveView {
            schedule: Some(SCHEDULE),
            sys,
            creating_duel: false,
        };
        plan_start(&view, req, &pve_tables(), &limits())
    }

    #[test]
    fn a_level_of_an_open_challenge_starts_a_pve_activity_duel_of_its_game() {
        let start = req(CHALLENGE, 60111, vec![101, 100_121]);

        let started = plan(&valid_deck_owner(), &start).unwrap();

        assert_eq!(started.business, BusinessType::PveActivity);
        assert_eq!(started.business.wire().0, 14);
        assert_eq!(started.game_id, GameId(60111));
        assert_eq!(started.dungeon_id, DUEL_DUNGEON);
        assert!(!started.fixed_deck);
    }

    #[test]
    fn each_chosen_skill_affix_adds_its_text_s_hp_to_the_ai_characters() {
        let sys = valid_deck_owner();
        let bonus = |affixes| {
            plan(&sys, &req(CHALLENGE, 60111, affixes))
                .unwrap()
                .ai_hp_bonus
        };

        assert_eq!(bonus(vec![101, 0]), 0);
        assert_eq!(bonus(vec![0, 100_121]), 3);
        assert_eq!(bonus(vec![102, 100_121]), 4);
    }

    #[test]
    fn no_open_activity_answers_activity_close() {
        let view = PveView {
            schedule: None,
            sys: &valid_deck_owner(),
            creating_duel: false,
        };
        let start = req(CHALLENGE, 60111, vec![0, 0]);

        let refused = plan_start(&view, &start, &pve_tables(), &limits());

        assert_eq!(refused, Err(StartError::ActivityClosed));
        assert_eq!(
            StartError::ActivityClosed.retcode(),
            open_shen_types::Retcode::ACTIVITY_CLOSE
        );
    }

    #[test]
    fn a_challenge_of_another_schedule_or_none_is_refused() {
        let sys = valid_deck_owner();

        let other_schedule = plan(&sys, &req(1002, 60121, vec![0, 0]));
        let unknown = plan(&sys, &req(9999, 60111, vec![0, 0]));

        assert_eq!(other_schedule, Err(StartError::UnknownPveChallenge(1002)));
        assert_eq!(unknown, Err(StartError::UnknownPveChallenge(9999)));
    }

    #[test]
    fn a_game_outside_the_challenges_levels_is_refused() {
        let refused = plan(&valid_deck_owner(), &req(CHALLENGE, 60121, vec![0, 0]));

        assert_eq!(refused, Err(StartError::PveGameNotOffered(GameId(60121))));
    }

    #[test]
    fn each_slot_takes_none_or_an_affix_of_its_own_list() {
        let sys = valid_deck_owner();

        let none_chosen = plan(&sys, &req(CHALLENGE, 60111, vec![0, 0]));
        let challenge_only = plan(&sys, &req(CHALLENGE, 60111, vec![102, 0]));
        let skill_only = plan(&sys, &req(CHALLENGE, 60111, vec![0, 100_121]));

        assert!(none_chosen.is_ok());
        assert!(challenge_only.is_ok());
        assert!(skill_only.is_ok());
    }

    #[test]
    fn an_affix_of_another_slot_or_none_a_repeat_or_a_wrong_count_is_refused() {
        let sys = valid_deck_owner();
        let start = |affixes| plan(&sys, &req(CHALLENGE, 60111, affixes));

        assert_eq!(start(vec![103, 0]), Err(StartError::AffixNotOffered(103)));
        assert_eq!(start(vec![102, 101]), Err(StartError::AffixNotOffered(101)));
        assert_eq!(
            start(vec![100_121, 101]),
            Err(StartError::AffixNotOffered(100_121))
        );
        assert_eq!(start(vec![101, 101]), Err(StartError::AffixNotOffered(101)));
        assert_eq!(start(vec![101, 100_121, 0]), Err(StartError::AffixCount(3)));
        assert_eq!(start(vec![101]), Err(StartError::AffixCount(1)));
        assert_eq!(start(Vec::new()), Err(StartError::AffixCount(0)));
    }

    #[test]
    fn a_duel_being_created_an_unknown_game_or_no_valid_deck_is_refused() {
        let creating = PveView {
            schedule: Some(SCHEDULE),
            sys: &valid_deck_owner(),
            creating_duel: true,
        };
        let start = req(CHALLENGE, 60111, vec![0, 0]);

        let in_duel = plan_start(&creating, &start, &pve_tables(), &limits());
        let no_game = plan(&valid_deck_owner(), &req(CHALLENGE, 60112, vec![0, 0]));
        let no_deck = plan(&owner(), &start);

        assert_eq!(in_duel, Err(StartError::InDuel));
        assert_eq!(no_game, Err(StartError::UnknownLevel(GameId(60112))));
        assert_eq!(no_deck, Err(StartError::NoValidDeck));
    }

    #[test]
    fn of_two_faults_the_earlier_check_answers() {
        let creating = PveView {
            schedule: Some(SCHEDULE),
            sys: &valid_deck_owner(),
            creating_duel: true,
        };
        let creating_start =
            |start: GCGPVEStartGameReq| plan_start(&creating, &start, &pve_tables(), &limits());

        let unknown_challenge = creating_start(req(9999, 60111, vec![0, 0]));
        let foreign_affix = creating_start(req(CHALLENGE, 60111, vec![103, 0]));
        let unknown_game = creating_start(req(CHALLENGE, 60112, vec![0, 0]));
        let game_and_affix = plan(&valid_deck_owner(), &req(CHALLENGE, 60121, vec![103, 0]));

        assert_eq!(
            unknown_challenge,
            Err(StartError::UnknownPveChallenge(9999))
        );
        assert_eq!(foreign_affix, Err(StartError::AffixNotOffered(103)));
        assert_eq!(unknown_game, Err(StartError::InDuel));
        assert_eq!(
            game_and_affix,
            Err(StartError::PveGameNotOffered(GameId(60121)))
        );
    }

    #[test]
    fn a_start_shows_each_chosen_challenge_affix_s_challenge_in_the_duel() {
        let sys = valid_deck_owner();
        let shown = |affixes| {
            plan(&sys, &req(CHALLENGE, 60111, affixes))
                .unwrap()
                .challenges
        };
        let tables = pve_tables();
        let at_most_6_rounds = tables.challenges.get(16).unwrap();

        assert_eq!(
            shown(vec![101, 100_121]),
            std::slice::from_ref(at_most_6_rounds)
        );
        assert_eq!(shown(vec![102, 100_121]), []);
        assert_eq!(shown(vec![0, 0]), []);
    }

    #[test]
    fn a_start_keeps_its_challenge_and_affixes_for_the_settle() {
        let start = req(CHALLENGE, 60111, vec![101, 0]);

        let started = plan(&valid_deck_owner(), &start).unwrap();

        let choice = PveChoice {
            level_id: CHALLENGE,
            affixes: vec![101, 0],
        };
        assert_eq!(started.pve, Some(choice));
    }

    #[test]
    fn a_win_scores_the_level_s_base_then_each_chosen_affix_in_slot_order() {
        let tables = pve_tables();
        let challenge = tables.pve_challenges.get(CHALLENGE).unwrap();
        let scores = |game, affixes: &[u32]| score_list(challenge, &won(game, 3), affixes, &tables);

        assert_eq!(scores(60112, &[102, 100_121]), [2000, 800, 1500]);
        assert_eq!(scores(60111, &[101, 0]), [1000, 500]);
        assert_eq!(scores(60111, &[0, 100_121]), [1000, 1500]);
        assert_eq!(scores(60112, &[0, 0]), [2000]);
    }

    #[test]
    fn an_affix_without_a_row_keeps_its_place_at_zero() {
        let tables = pve_tables();
        let challenge = tables.pve_challenges.get(CHALLENGE).unwrap();

        let scores = score_list(challenge, &won(60111, 3), &[103, 100_121], &tables);

        assert_eq!(scores, [1000, 0, 1500]);
    }

    #[test]
    fn a_challenge_affix_scores_only_when_the_duel_meets_its_challenge() {
        let tables = pve_tables();
        let challenge = tables.pve_challenges.get(CHALLENGE).unwrap();
        let scores =
            |rounds, affixes: &[u32]| score_list(challenge, &won(60111, rounds), affixes, &tables);

        assert_eq!(scores(6, &[101, 100_121]), [1000, 500, 1500]);
        assert_eq!(scores(7, &[101, 100_121]), [1000, 0, 1500]);
        assert_eq!(scores(7, &[102, 0]), [1000, 800]);
        assert_eq!(scores(1, &[104, 0]), [1000, 0]);
    }

    #[test]
    fn only_a_total_above_the_kept_best_is_a_new_record_and_keeps_its_game_and_affixes() {
        let mut pve = GcgPve::default();
        let choice = |level_id, affixes: [u32; 2]| PveChoice {
            level_id,
            affixes: affixes.to_vec(),
        };
        let mut win = |level_id, affixes, game, total| {
            record(&mut pve, choice(level_id, affixes), GameId(game), total)
        };

        let nothing = win(CHALLENGE, [0, 0], 60111, 0);
        let first = win(CHALLENGE, [101, 0], 60111, 1500);
        let equal = win(CHALLENGE, [0, 100_121], 60111, 1500);
        let lower = win(CHALLENGE, [0, 0], 60112, 1000);
        let other_level = win(1002, [0, 0], 60121, 900);
        let higher = win(CHALLENGE, [102, 100_121], 60112, 3000);

        assert_eq!(
            [nothing, first, equal, lower, other_level, higher],
            [false, true, false, false, true, true]
        );
        let best = PveBest {
            max_score: 3000,
            game_id: GameId(60112),
            affixes: vec![102, 100_121],
        };
        assert_eq!(pve.bests.get(&CHALLENGE), Some(&best));
        assert_eq!(pve.bests.get(&1002).map(|best| best.max_score), Some(900));
    }

    #[test]
    fn the_level_data_lists_each_best_of_the_schedule_with_its_game_and_affixes() {
        let best = |max_score, game, affixes: [u32; 2]| PveBest {
            max_score,
            game_id: GameId(game),
            affixes: affixes.to_vec(),
        };
        let pve = GcgPve {
            bests: [
                (CHALLENGE, best(2300, 60112, [0, 100_121])),
                (1002, best(900, 60121, [0, 0])),
                (9999, best(500, 60111, [0, 0])),
            ]
            .into(),
            ..GcgPve::default()
        };

        let levels = level_data(&pve, SCHEDULE, &pve_tables());

        let challenge = GCGPVELevelDataInfo {
            level_id: CHALLENGE,
            max_score: 2300,
            game_id: 60112,
            affix_list: vec![0, 100_121],
            ..GCGPVELevelDataInfo::default()
        };
        assert_eq!(levels, [challenge]);
        assert_eq!(level_data(&GcgPve::default(), SCHEDULE, &pve_tables()), []);
    }

    const INFINITE_SCHEDULE: u32 = 5_148_001;
    const PUZZLE_SCHEDULE: u32 = 5_152_001;

    /// Endless Swarm stages 1001 and 1011 of two schedules, puzzle stage 1002; 60112 is no game.
    fn stage_tables() -> GcgTables {
        let stage = |id, schedule_id, game_id| GcgPveStageRow {
            id,
            schedule_id,
            game_id,
            rounds: 0,
        };
        let infinite = vec![
            stage(1001, INFINITE_SCHEDULE, 60111),
            stage(1011, INFINITE_SCHEDULE + 1, 60121),
            stage(1003, INFINITE_SCHEDULE, 60112),
        ];
        let puzzle = vec![stage(1002, PUZZLE_SCHEDULE, 60121)];

        let score = |id, game_id, card_id, score| GcgPveInfiniteScoreRow {
            id,
            game_id,
            card_id,
            score,
        };
        let scores = vec![
            score(1, 60221, 3201, 800),
            score(2, 60221, 3202, 400),
            score(3, 60231, 3201, 1500),
        ];

        GcgTables {
            pve_infinite_stages: Table::from_rows("infinite", infinite).unwrap(),
            pve_puzzle_stages: Table::from_rows("puzzle", puzzle).unwrap(),
            pve_infinite_scores: Table::from_rows("scores", scores).unwrap(),
            ..pve_tables()
        }
    }

    fn stage_plan(
        sys: &GcgDeckSystem,
        kind: PveStage,
        schedule: Option<u32>,
        stage: u32,
    ) -> Result<DuelPlan, StartError> {
        let view = PveView {
            schedule,
            sys,
            creating_duel: false,
        };
        plan_stage(&view, kind, stage, &stage_tables(), &limits())
    }

    #[test]
    fn the_stage_details_list_only_the_bests_and_wins_of_their_schedule() {
        let pve = GcgPve {
            infinite_bests: BTreeMap::from([(1001, 1900), (1011, 400)]),
            puzzles_won: [1002, 1099].into(),
            ..GcgPve::default()
        };
        let tables = stage_tables();

        let bests = infinite_bests(&pve, INFINITE_SCHEDULE, &tables);
        let won = puzzles_won(&pve, PUZZLE_SCHEDULE, &tables);

        assert_eq!(bests, BTreeMap::from([(1001, 1900)]));
        assert_eq!(won, [1002]);
        assert!(puzzles_won(&pve, PUZZLE_SCHEDULE + 1, &tables).is_empty());
    }

    #[test]
    fn only_the_infinite_and_puzzle_level_types_are_pve_stages() {
        assert_eq!(PveStage::of(GCGLevelType(12)), Some(PveStage::Infinite));
        assert_eq!(PveStage::of(GCGLevelType(13)), Some(PveStage::Puzzle));
        assert_eq!(PveStage::of(GCGLevelType::PVE), None);
        assert_eq!(PveStage::Infinite.activity_type().code(), 3803);
        assert_eq!(PveStage::Puzzle.activity_type().code(), 4003);
    }

    #[test]
    fn a_stage_of_the_open_schedule_starts_a_duel_of_its_game_under_its_kind() {
        let sys = valid_deck_owner();

        let infinite = stage_plan(&sys, PveStage::Infinite, Some(INFINITE_SCHEDULE), 1001);
        let puzzle = stage_plan(&sys, PveStage::Puzzle, Some(PUZZLE_SCHEDULE), 1002);

        let infinite = infinite.unwrap();
        let puzzle = puzzle.unwrap();
        assert_eq!(
            (infinite.business, infinite.game_id),
            (BusinessType::PveInfinite, GameId(60111))
        );
        assert_eq!(
            (puzzle.business, puzzle.game_id),
            (BusinessType::PvePuzzle, GameId(60121))
        );
        let kept = PveChoice {
            level_id: 1001,
            affixes: Vec::new(),
        };
        assert_eq!(infinite.pve, Some(kept));
        assert_eq!(infinite.dungeon_id, DUEL_DUNGEON);
        assert_eq!(infinite.ai_hp_bonus, 0);
        assert!(infinite.challenges.is_empty());
    }

    #[test]
    fn a_stage_without_an_open_schedule_of_its_own_or_of_another_kind_is_refused() {
        let sys = valid_deck_owner();
        let plan = |kind, schedule, stage| stage_plan(&sys, kind, schedule, stage);

        let closed = plan(PveStage::Infinite, None, 1001);
        let other_schedule = plan(PveStage::Infinite, Some(INFINITE_SCHEDULE), 1011);
        let other_kind = plan(PveStage::Puzzle, Some(INFINITE_SCHEDULE), 1001);

        assert_eq!(closed, Err(StartError::ActivityClosed));
        assert_eq!(other_schedule, Err(StartError::UnknownPveChallenge(1011)));
        assert_eq!(other_kind, Err(StartError::UnknownPveChallenge(1001)));
    }

    #[test]
    fn a_stage_start_in_a_duel_being_created_of_no_game_or_no_deck_is_refused() {
        let sys = valid_deck_owner();
        let creating = PveView {
            schedule: Some(INFINITE_SCHEDULE),
            sys: &sys,
            creating_duel: true,
        };
        let open = Some(INFINITE_SCHEDULE);

        let in_duel = plan_stage(
            &creating,
            PveStage::Infinite,
            1001,
            &stage_tables(),
            &limits(),
        );
        let no_game = stage_plan(&sys, PveStage::Infinite, open, 1003);
        let no_deck = stage_plan(&owner(), PveStage::Infinite, open, 1001);

        assert_eq!(in_duel, Err(StartError::InDuel));
        assert_eq!(no_game, Err(StartError::UnknownLevel(GameId(60112))));
        assert_eq!(no_deck, Err(StartError::NoValidDeck));
    }

    #[test]
    fn each_defeated_enemy_card_scores_its_row_of_the_settled_game() {
        let defeated = [3201, 3202, 3201, 3999].map(GcgCardId);

        let swarm = infinite_score(GameId(60221), &defeated, &stage_tables());
        let other_game = infinite_score(GameId(60231), &defeated[1..2], &stage_tables());
        let none = infinite_score(GameId(60221), &[], &stage_tables());

        assert_eq!(swarm, 2000);
        assert_eq!(other_game, 0);
        assert_eq!(none, 0);
    }
}
