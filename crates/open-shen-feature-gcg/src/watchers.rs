//! The card game's watcher reports and refreshes, and the quest trigger of its settles.

use open_shen_ecs::prelude::*;
use open_shen_player_quest::{QuestTrigger, trigger};
use std::collections::BTreeSet;

use open_shen_player_watcher::table::{Cx, RefreshFn, id_set};
use open_shen_player_watcher::{
    Step, WatcherConfig, report_with, report_with_cx, set_leaf_refresh,
};
use open_shen_resources::{GcgFestivalMode, GcgTables, WatcherTriggerType};

use crate::challenge::{self, Settle};
use crate::deck::{self, DeckLimits};
use crate::festival::AUTOMATIC_ARTISTRY;
use crate::items::GOLD_FACE;
use crate::model::{BusinessType, GameId, GcgCardId, GcgChallenges, GcgDeckSystem, GcgTavern};

use WatcherTriggerType as T;

/// Every official GCG watcher with a refresh; each refresh only ever raises the progress.
const REFRESHES: [(WatcherTriggerType, RefreshFn); 10] = [
    (T::GcgObtainCard, obtain_card_now),
    (T::GcgObtainCharacterCard, obtain_character_card_now),
    (T::GcgWorldChallengeTotalStarNum, world_stars_now),
    (T::GcgValidDeckNum, valid_deck_num_now),
    (T::GcgUnlockGoldFaceNum, gold_faces_now),
    (T::GcgUnlockCharacterGoldFaceNum, character_gold_faces_now),
    (T::GcgFullProficiencyCharacterNum, full_proficiency_now),
    (T::GcgFinishHardCharacterChallenge, hard_character_now),
    (T::GcgFinishNormalBossChallenge, normal_boss_now),
    (T::GcgFinishHardBossChallenge, hard_boss_now),
];

pub(crate) fn install_refreshes(world: &mut World) {
    for (kind, refresh) in REFRESHES {
        set_leaf_refresh(world, kind, refresh);
    }
}

/// Official `GCGAddCardEvent`; once per batch, as both watchers recount the totals.
pub(crate) fn report_cards_added(world: &mut World, player: Entity) {
    recount(world, player, T::GcgObtainCard, obtain_card_now);
    recount(
        world,
        player,
        T::GcgObtainCharacterCard,
        obtain_character_card_now,
    );
}

/// Official `GCGUnlockCardFaceEvent`.
pub(crate) fn report_face_unlocked(world: &mut World, player: Entity) {
    recount(world, player, T::GcgUnlockGoldFaceNum, gold_faces_now);
    recount(
        world,
        player,
        T::GcgUnlockCharacterGoldFaceNum,
        character_gold_faces_now,
    );
}

/// Official `GCGSaveDeckEvent`, valid or not.
pub(crate) fn report_deck_saved(world: &mut World, player: Entity) {
    recount(world, player, T::GcgValidDeckNum, valid_deck_num_now);
}

/// Official `GCGAddCardProficiencyEvent`.
pub(crate) fn report_proficiency(world: &mut World, player: Entity) {
    recount(
        world,
        player,
        T::GcgFullProficiencyCharacterNum,
        full_proficiency_now,
    );
}

/// Official `GCGFinishWeekChallengeEvent`: a week guest's last challenge done, any week.
pub(crate) fn report_week_finished(world: &mut World, player: Entity) {
    report_with(world, player, T::GcgFinishWeekChallenge, &(), |_, ()| {
        Some(Step::Add(1))
    });
}

/// Official `GCGLevelSettleEvent`: a won world, tavern or boss duel recounts its watchers.
pub(crate) fn report_settle(world: &mut World, player: Entity, settle: &Settle) {
    if settle.is_win {
        match BusinessType::from_wire(settle.business_type) {
            Some(BusinessType::WorldChallenge) => {
                recount(
                    world,
                    player,
                    T::GcgWorldChallengeTotalStarNum,
                    world_stars_now,
                );
            }
            Some(BusinessType::TavernChallenge) => {
                recount(
                    world,
                    player,
                    T::GcgFinishHardCharacterChallenge,
                    hard_character_now,
                );
            }
            Some(BusinessType::BossChallenge) => {
                recount(
                    world,
                    player,
                    T::GcgFinishNormalBossChallenge,
                    normal_boss_now,
                );
                recount(world, player, T::GcgFinishHardBossChallenge, hard_boss_now);
            }
            _ => {}
        }
    }

    let data = world.resource::<GameData>().0.clone();
    if let Some(mode) = festival_mode(settle, data.gcg()) {
        report_with(
            world,
            player,
            T::GcgPlayFestivalMode,
            &mode,
            |config, mode| festival_play(config, *mode),
        );
    }

    for kind in artistry_rounds(settle, data.gcg()) {
        report_with(world, player, kind, &(), artistry_round);
    }

    let settled = QuestTrigger::GcgLevelSettle {
        level_id: settle.game_id.0,
        won: settle.is_win,
    };
    trigger(world, player, settled);
    report_with_cx(
        world,
        player,
        T::GcgChallengeProgress,
        settle,
        challenge_progress_now,
    );
}

/// A match or an invite duel, the only ways a festival game is seated.
fn is_match_or_invite(settle: &Settle) -> bool {
    let business = BusinessType::from_wire(settle.business_type);
    matches!(business, Some(BusinessType::Match | BusinessType::Pvp))
}

/// The festival mode a settled match or invite duel's game plays, if any.
fn festival_mode(settle: &Settle, tables: &GcgTables) -> Option<GcgFestivalMode> {
    if !is_match_or_invite(settle) {
        return None;
    }
    let mode = tables.games.get(settle.game_id.0)?.mode_type;

    (mode != GcgFestivalMode::None).then_some(mode)
}

/// Activity 5119's "Complete N matches": param 0 a mode's number, 0 for any (agent).
fn festival_play(config: &WatcherConfig, mode: GcgFestivalMode) -> Option<Step> {
    let wanted = config.param(0).unwrap_or(0);

    (wanted == 0 || wanted == mode.number()).then_some(Step::Add(1))
}

/// Activity 5230's watchers a settle steps: each Automatic Artistry duel is a round of its run.
fn artistry_rounds(settle: &Settle, tables: &GcgTables) -> Vec<WatcherTriggerType> {
    let game = tables.games.get(settle.game_id.0);
    if !is_match_or_invite(settle) || game.is_none_or(|game| game.game_type != AUTOMATIC_ARTISTRY) {
        return Vec::new();
    }

    let mut rounds = vec![T::GcgAutoBattleCardFinishRoundNumReach];
    if settle.is_win {
        rounds.push(T::GcgAutoBattleCardRoundWinNumReach);
    }

    rounds
}

/// Every 7.2 row's param 0 is 0; what another value asks for is not known.
fn artistry_round(config: &WatcherConfig, (): &()) -> Option<Step> {
    (config.param(0).unwrap_or(0) == 0).then_some(Step::Add(1))
}

fn challenge_progress_now(cx: &Cx, config: &WatcherConfig, settle: &Settle) -> Option<Step> {
    let data = cx.world.resource::<GameData>();
    challenge_progress(config, settle, data.0.gcg())
}

/// Official `GCGChallengeProgressWatcher`: param 0 asks for a win, param 1 lists challenges.
fn challenge_progress(config: &WatcherConfig, settle: &Settle, tables: &GcgTables) -> Option<Step> {
    let needs_win = config.param(0).is_some_and(|is_win| is_win != 0);
    if needs_win && !settle.is_win {
        return None;
    }

    let ids: BTreeSet<u32> = id_set(config, 1).into_iter().collect();
    let rows = ids.into_iter().filter_map(|id| tables.challenges.get(id));
    let total = rows
        .filter_map(|row| challenge::progress(row, settle))
        .fold(0, u32::saturating_add);
    (total > 0).then_some(Step::Add(total))
}

/// A won PvE duel's challenge and that challenge's kept best, for its score watchers.
pub(crate) fn report_pve_best(world: &mut World, player: Entity, challenge: u32, best: u32) {
    let (kind, reached) = (T::GcgPveModeScroeReach, (challenge, best));
    report_with(world, player, kind, &reached, pve_score_reach);
}

/// An Endless Swarm stage's kept best, counted as the `GCG_PVE` challenge's.
pub(crate) fn report_pve_infinite_best(world: &mut World, player: Entity, stage: u32, best: u32) {
    let (kind, reached) = (T::GcgPveInfiniteScroeReach, (stage, best));
    report_with(world, player, kind, &reached, pve_score_reach);
}

pub(crate) fn report_pve_puzzle_win(world: &mut World, player: Entity, stage: u32) {
    report_with(world, player, T::GcgPvePuzzleWin, &stage, puzzle_win);
}

/// Agent pick: param 0 the puzzle stage, one step per win of it.
fn puzzle_win(config: &WatcherConfig, stage: &u32) -> Option<Step> {
    (config.param(0) == Some(*stage)).then_some(Step::Add(1))
}

/// Agent pick, as `CrystalLinkLevelScoreReach`: param 0 the PvE challenge, param 1 the score.
fn pve_score_reach(config: &WatcherConfig, &(challenge, best): &(u32, u32)) -> Option<Step> {
    let reached =
        config.param(0) == Some(challenge) && config.param(1).is_some_and(|target| best >= target);

    reached.then_some(Step::Add(1))
}

/// The event's step is the refresh itself, as each official GCG watcher calls it.
fn recount(world: &mut World, player: Entity, kind: WatcherTriggerType, refresh: RefreshFn) {
    report_with_cx(world, player, kind, &refresh, run_refresh);
}

fn run_refresh(cx: &Cx, config: &WatcherConfig, refresh: &RefreshFn) -> Option<Step> {
    refresh(cx, config)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CardKind {
    Any,
    Character,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Difficulty {
    Normal,
    Hard,
}

fn obtain_card_now(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    deck_count(cx, |sys, tables| owned_cards(sys, tables, CardKind::Any))
}

fn obtain_character_card_now(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    deck_count(cx, |sys, tables| {
        owned_cards(sys, tables, CardKind::Character)
    })
}

fn gold_faces_now(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    deck_count(cx, |sys, tables| gold_faces(sys, tables, CardKind::Any))
}

fn character_gold_faces_now(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    deck_count(cx, |sys, tables| {
        gold_faces(sys, tables, CardKind::Character)
    })
}

/// Param 0 is the proficiency a character card must reach.
fn full_proficiency_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let at_least = config.param(0).unwrap_or(0);
    deck_count(cx, |sys, tables| {
        proficient_characters(sys, tables, at_least)
    })
}

/// Official adds one, not the count, once param 0 valid decks are saved.
fn valid_deck_num_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let sys = cx.world.get::<GcgDeckSystem>(cx.player)?;
    let data = &cx.world.resource::<GameData>().0;
    let limits = DeckLimits::load(data.gcg(), &data.item().const_values);
    let enough = valid_decks(sys, data.gcg(), &limits) >= config.param(0).unwrap_or(0);
    enough.then_some(Step::Add(1))
}

fn world_stars_now(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    challenge_count(cx, world_stars)
}

fn normal_boss_now(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    challenge_count(cx, |ch, tables| boss_levels(ch, tables, Difficulty::Normal))
}

fn hard_boss_now(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    challenge_count(cx, |ch, tables| boss_levels(ch, tables, Difficulty::Hard))
}

fn hard_character_now(cx: &Cx, _: &WatcherConfig) -> Option<Step> {
    let tavern = cx.world.get::<GcgTavern>(cx.player)?;
    let challenges = cx.world.get::<GcgChallenges>(cx.player)?;
    let data = cx.world.resource::<GameData>();
    Some(Step::Max(hard_tavern_levels(
        tavern,
        challenges,
        data.0.gcg(),
    )))
}

fn deck_count(cx: &Cx, count: impl Fn(&GcgDeckSystem, &GcgTables) -> u32) -> Option<Step> {
    let sys = cx.world.get::<GcgDeckSystem>(cx.player)?;
    let data = cx.world.resource::<GameData>();
    Some(Step::Max(count(sys, data.0.gcg())))
}

fn challenge_count(cx: &Cx, count: impl Fn(&GcgChallenges, &GcgTables) -> u32) -> Option<Step> {
    let challenges = cx.world.get::<GcgChallenges>(cx.player)?;
    let data = cx.world.resource::<GameData>();
    Some(Step::Max(count(challenges, data.0.gcg())))
}

fn is_character(tables: &GcgTables, card: GcgCardId) -> bool {
    tables.characters.get(card.0).is_some()
}

fn of_kind(tables: &GcgTables, card: GcgCardId, kind: CardKind) -> bool {
    kind == CardKind::Any || is_character(tables, card)
}

fn saturating_len(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// Official `getTotalCardNum`: the copies owned, a face-only card counting none.
fn owned_cards(sys: &GcgDeckSystem, tables: &GcgTables, kind: CardKind) -> u32 {
    sys.cards
        .iter()
        .filter(|(card, _)| of_kind(tables, **card, kind))
        .fold(0, |total: u32, (_, owned)| {
            total.saturating_add(owned.count)
        })
}

/// Official `getUnlockGoldFaceNum`: the cards whose gold face is unlocked.
fn gold_faces(sys: &GcgDeckSystem, tables: &GcgTables, kind: CardKind) -> u32 {
    let unlocked = sys
        .cards
        .iter()
        .filter(|(card, owned)| of_kind(tables, **card, kind) && owned.faces.contains(&GOLD_FACE));
    saturating_len(unlocked.count())
}

/// Official `getReachProficiencyCharacterNum`.
fn proficient_characters(sys: &GcgDeckSystem, tables: &GcgTables, at_least: u32) -> u32 {
    let reached = sys
        .cards
        .iter()
        .filter(|(card, owned)| is_character(tables, **card) && owned.proficiency >= at_least);
    saturating_len(reached.count())
}

/// Official `getValidDeckNum`.
fn valid_decks(sys: &GcgDeckSystem, tables: &GcgTables, limits: &DeckLimits) -> u32 {
    let valid = sys
        .decks
        .values()
        .filter(|saved| deck::is_valid(saved, tables, limits));
    saturating_len(valid.count())
}

/// Official `getWorldChallengeTotalStarNum`: finished challenges of each unlocked world level.
fn world_stars(ch: &GcgChallenges, tables: &GcgTables) -> u32 {
    let mut stars: u32 = 0;
    for world_level in &ch.world_unlocked {
        let Some(row) = tables.world_levels.get(*world_level) else {
            continue;
        };
        let finished = ch.finished.get(&GameId(row.level_id));
        let count = finished.map_or(0, |finished| saturating_len(finished.len()));
        stars = stars.saturating_add(count);
    }

    stars
}

/// Official `getFinishSpecifiedDifficultyBossChallengeNum`: bosses holding that level, won once.
fn boss_levels(ch: &GcgChallenges, tables: &GcgTables, difficulty: Difficulty) -> u32 {
    let holding = ch.boss_unlocked.iter().filter(|(boss, levels)| {
        let Some(row) = tables.boss_levels.get(**boss) else {
            return false;
        };
        let level = match difficulty {
            Difficulty::Normal => GameId(row.normal_level_id),
            Difficulty::Hard => GameId(row.hard_level_id),
        };
        levels.contains(&level) && ch.finished.contains_key(&level)
    });
    saturating_len(holding.count())
}

/// Official `getFinishSpecifiedDifficultyCharacterChallengeNum` for the hard level, won once.
fn hard_tavern_levels(tavern: &GcgTavern, ch: &GcgChallenges, tables: &GcgTables) -> u32 {
    let holding = tavern.characters.iter().filter(|(character, levels)| {
        let Some(row) = tables.character_levels.get(**character) else {
            return false;
        };
        let level = GameId(row.hard_level_id);
        levels.contains(&level) && ch.finished.contains_key(&level)
    });
    saturating_len(holding.count())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use open_shen_player_watcher::{WatcherId, WatcherKind};
    use open_shen_resources::{
        GcgBossLevelRow, GcgChallengeRow, GcgCharRow, GcgCharacterLevelRow, GcgGameRow,
        GcgWorldLevelRow, Table, TypeName,
    };

    use super::*;
    use crate::DECK_SYSTEM_OPEN_STATE;
    use crate::challenge::DuelStats;
    use crate::deck::tests::limits;
    use crate::model::{ChallengeId, Deck, DeckSlot, OwnedCard};
    use crate::testing::{Harness, gcg_tables, test_pack};

    /// Character 1301 and action card 311101 owned; the character's gold face and 10 points.
    fn deck_system() -> GcgDeckSystem {
        let mut sys = GcgDeckSystem::default();
        let character = OwnedCard {
            count: 1,
            faces: BTreeSet::from([GOLD_FACE]),
            proficiency: 10,
            ..OwnedCard::default()
        };
        let card = OwnedCard {
            count: 2,
            faces: BTreeSet::from([GOLD_FACE, 2]),
            ..OwnedCard::default()
        };
        let face_only = OwnedCard {
            faces: BTreeSet::from([2]),
            ..OwnedCard::default()
        };
        sys.cards.insert(GcgCardId(1301), character);
        sys.cards.insert(GcgCardId(311101), card);
        sys.cards.insert(GcgCardId(1302), face_only);
        sys
    }

    fn tables() -> GcgTables {
        let character = |id| GcgCharRow {
            id,
            ..GcgCharRow::default()
        };
        let world_level = GcgWorldLevelRow {
            id: 1,
            level_id: 1101,
            ..GcgWorldLevelRow::default()
        };
        let boss = GcgBossLevelRow {
            id: 2,
            normal_level_id: 2101,
            hard_level_id: 2102,
            ..GcgBossLevelRow::default()
        };
        let tavern = GcgCharacterLevelRow {
            id: 3,
            hard_level_id: 3104,
            ..GcgCharacterLevelRow::default()
        };

        GcgTables {
            characters: Table::from_rows("chars", vec![character(1301), character(1302)]).unwrap(),
            world_levels: Table::from_rows("world", vec![world_level]).unwrap(),
            boss_levels: Table::from_rows("boss", vec![boss]).unwrap(),
            character_levels: Table::from_rows("tavern", vec![tavern]).unwrap(),
            ..GcgTables::default()
        }
    }

    fn watcher(kind: WatcherTriggerType, params: [&str; 2]) -> WatcherConfig {
        WatcherConfig {
            trigger: TypeName::Known(kind),
            params: [params[0], params[1], "", "", ""].map(Box::from),
            progress: 100,
        }
    }

    /// Challenge 901 counts reactions, 906 healing; 1 and 5 have no row.
    fn challenge_tables() -> GcgTables {
        let row = |id, kind: &str| GcgChallengeRow {
            id,
            challenge_type: kind.into(),
            param_list: vec![String::new(); 4],
            progress: 1,
            is_achieve_fail: false,
        };
        let rows = vec![
            row(901, "GCG_CHALLENGE_ELEMENT_REACTION_TIMES"),
            row(906, "GCG_CHALLENGE_BEING_HEAL_SUM"),
        ];

        GcgTables {
            challenges: Table::from_rows("challenges", rows).unwrap(),
            ..GcgTables::default()
        }
    }

    #[test]
    fn a_challenge_progress_watcher_adds_its_challenges_and_may_ask_for_a_win() {
        let settle = |is_win| Settle {
            is_win,
            stats: DuelStats {
                reactions: 4,
                healing_received: 30,
                ..DuelStats::default()
            },
            ..Settle::default()
        };
        let tables = challenge_tables();
        let both = watcher(T::GcgChallengeProgress, ["1", "906,901,906"]);
        let any = watcher(T::GcgChallengeProgress, ["0", "901"]);
        let unknown = watcher(T::GcgChallengeProgress, ["", "1;5"]);

        let progress =
            |config: &WatcherConfig, won| challenge_progress(config, &settle(won), &tables);

        assert_eq!(progress(&both, true), Some(Step::Add(34)));
        assert_eq!(progress(&both, false), None);
        assert_eq!(progress(&any, false), Some(Step::Add(4)));
        assert_eq!(progress(&unknown, true), None);
    }

    #[test]
    fn a_puzzle_win_steps_only_the_watchers_of_its_stage() {
        let own = watcher(T::GcgPvePuzzleWin, ["1001", ""]);
        let other = watcher(T::GcgPvePuzzleWin, ["1002", ""]);

        assert_eq!(puzzle_win(&own, &1001), Some(Step::Add(1)));
        assert_eq!(puzzle_win(&other, &1001), None);
    }

    #[test]
    fn a_pve_best_reaches_only_the_score_watchers_of_its_challenge_at_or_below_it() {
        let low = watcher(T::GcgPveModeScroeReach, ["1001", "1000"]);
        let high = watcher(T::GcgPveModeScroeReach, ["1001", "2000"]);
        let other = watcher(T::GcgPveModeScroeReach, ["1002", "1000"]);

        assert_eq!(pve_score_reach(&low, &(1001, 1500)), Some(Step::Add(1)));
        assert_eq!(pve_score_reach(&low, &(1001, 1000)), Some(Step::Add(1)));
        assert_eq!(pve_score_reach(&high, &(1001, 1500)), None);
        assert_eq!(pve_score_reach(&other, &(1001, 1500)), None);
    }

    #[test]
    fn a_festival_match_counts_for_its_mode_or_any_mode() {
        let any = watcher(T::GcgPlayFestivalMode, ["0", ""]);
        let fast = watcher(T::GcgPlayFestivalMode, ["3", ""]);

        assert_eq!(
            festival_play(&any, GcgFestivalMode::Paimon),
            Some(Step::Add(1))
        );
        assert_eq!(
            festival_play(&fast, GcgFestivalMode::Fast),
            Some(Step::Add(1))
        );
        assert_eq!(festival_play(&fast, GcgFestivalMode::RushPick), None);
    }

    #[test]
    fn only_a_settled_match_or_invite_of_a_festival_game_reports_its_mode() {
        let tables = GcgTables {
            games: Table::from_rows("games", vec![festival_game(21, GcgFestivalMode::Paimon)])
                .unwrap(),
            ..GcgTables::default()
        };
        let settle = |business: BusinessType, game| Settle {
            business_type: u32::try_from(business.wire().0).unwrap(),
            game_id: GameId(game),
            ..Settle::default()
        };

        let festival = festival_mode(&settle(BusinessType::Match, 21), &tables);
        let invite = festival_mode(&settle(BusinessType::Pvp, 21), &tables);
        let plain = festival_mode(&settle(BusinessType::Match, 1), &tables);
        let world = festival_mode(&settle(BusinessType::WorldChallenge, 21), &tables);

        assert_eq!(festival, Some(GcgFestivalMode::Paimon));
        assert_eq!(invite, Some(GcgFestivalMode::Paimon));
        assert_eq!((plain, world), (None, None));
    }

    #[test]
    fn an_automatic_artistry_settle_steps_its_rounds_and_a_win_its_wins() {
        let tables = GcgTables {
            games: Table::from_rows("games", artistry_and_festival_games()).unwrap(),
            ..GcgTables::default()
        };
        let rounds =
            |business, game, is_win| artistry_rounds(&settled(business, game, is_win), &tables);

        let won = rounds(BusinessType::Match, 26, true);
        let lost = rounds(BusinessType::Pvp, 26, false);
        let other = rounds(BusinessType::Match, 21, true);
        let world = rounds(BusinessType::WorldChallenge, 26, true);

        let finished = T::GcgAutoBattleCardFinishRoundNumReach;
        assert_eq!(won, vec![finished, T::GcgAutoBattleCardRoundWinNumReach]);
        assert_eq!(lost, vec![finished]);
        assert_eq!((other, world), (Vec::new(), Vec::new()));
    }

    #[test]
    fn a_settled_artistry_or_festival_duel_steps_its_activity_watchers() {
        let mut harness = Harness::new();
        let mut pack = test_pack();
        pack.set_gcg(GcgTables {
            games: Table::from_rows("games", artistry_and_festival_games()).unwrap(),
            ..gcg_tables()
        });
        harness.world.insert_resource(GameData(Arc::new(pack)));
        let id = |raw| WatcherId::new(WatcherKind::Activity, raw);
        let watchers = [
            (1523001, T::GcgAutoBattleCardFinishRoundNumReach),
            (1523002, T::GcgAutoBattleCardRoundWinNumReach),
            (1511901, T::GcgPlayFestivalMode),
        ];
        for (raw, kind) in watchers {
            let config = watcher(kind, ["0", ""]);
            open_shen_player_watcher::add(&mut harness.world, harness.player, id(raw), &config);
        }
        harness.settle();

        for (game, is_win) in [(26, true), (26, false), (21, false)] {
            let settle = settled(BusinessType::Match, game, is_win);
            report_settle(&mut harness.world, harness.player, &settle);
        }

        let cur = |raw| {
            open_shen_player_watcher::progress(&harness.world, harness.player, id(raw))
                .map(|progress| progress.cur)
        };
        assert_eq!(
            [cur(1523001), cur(1523002), cur(1511901)],
            [Some(2), Some(1), Some(1)]
        );
    }

    fn settled(business: BusinessType, game: u32, is_win: bool) -> Settle {
        Settle {
            business_type: u32::try_from(business.wire().0).unwrap(),
            game_id: GameId(game),
            is_win,
            ..Settle::default()
        }
    }

    /// Game 26 is Automatic Artistry's, game 21 plays Paimon's festival mode.
    fn artistry_and_festival_games() -> Vec<GcgGameRow> {
        let artistry = GcgGameRow {
            id: 26,
            game_type: AUTOMATIC_ARTISTRY.to_owned(),
            ..GcgGameRow::default()
        };

        vec![artistry, festival_game(21, GcgFestivalMode::Paimon)]
    }

    #[test]
    fn only_a_param_0_of_0_takes_an_automatic_artistry_step() {
        let any = watcher(T::GcgAutoBattleCardRoundWinNumReach, ["0", ""]);
        let unset = watcher(T::GcgAutoBattleCardFinishRoundNumReach, ["", ""]);
        let other = watcher(T::GcgAutoBattleCardRoundWinNumReach, ["4", ""]);

        assert_eq!(artistry_round(&any, &()), Some(Step::Add(1)));
        assert_eq!(artistry_round(&unset, &()), Some(Step::Add(1)));
        assert_eq!(artistry_round(&other, &()), None);
    }

    fn festival_game(id: u32, mode_type: GcgFestivalMode) -> GcgGameRow {
        GcgGameRow {
            id,
            mode_type,
            ..GcgGameRow::default()
        }
    }

    #[test]
    fn a_finished_week_guest_adds_one_to_its_watcher() {
        let mut harness = Harness::new();
        let id = WatcherId::new(WatcherKind::Investigation, 330102);
        let config = watcher(T::GcgFinishWeekChallenge, ["", ""]);
        open_shen_player_watcher::add(&mut harness.world, harness.player, id, &config);
        harness.settle();

        report_week_finished(&mut harness.world, harness.player);
        report_week_finished(&mut harness.world, harness.player);

        let progress = open_shen_player_watcher::progress(&harness.world, harness.player, id);
        assert_eq!(progress.unwrap().cur, 2);
    }

    #[test]
    fn card_counts_add_copies_and_a_face_only_card_counts_none() {
        let (sys, tables) = (deck_system(), tables());
        assert_eq!(owned_cards(&sys, &tables, CardKind::Any), 3);
        assert_eq!(owned_cards(&sys, &tables, CardKind::Character), 1);
    }

    #[test]
    fn gold_faces_count_cards_with_the_gold_face_only() {
        let (sys, tables) = (deck_system(), tables());
        assert_eq!(gold_faces(&sys, &tables, CardKind::Any), 2);
        assert_eq!(gold_faces(&sys, &tables, CardKind::Character), 1);
    }

    #[test]
    fn proficient_characters_count_from_the_watchers_threshold() {
        let (sys, tables) = (deck_system(), tables());
        assert_eq!(proficient_characters(&sys, &tables, 10), 1);
        assert_eq!(proficient_characters(&sys, &tables, 11), 0);
        assert_eq!(proficient_characters(&sys, &tables, 0), 2);
    }

    #[test]
    fn world_stars_sum_the_finished_challenges_of_unlocked_world_levels() {
        let mut ch = GcgChallenges::default();
        let finished = BTreeSet::from([ChallengeId(1), ChallengeId(2)]);
        ch.finished.insert(GameId(1101), finished);
        ch.finished
            .insert(GameId(9999), BTreeSet::from([ChallengeId(1)]));

        assert_eq!(world_stars(&ch, &tables()), 0);
        ch.world_unlocked.extend([1, 7]);
        assert_eq!(world_stars(&ch, &tables()), 2);
    }

    #[test]
    fn boss_and_tavern_counts_look_for_their_difficultys_level() {
        let mut ch = GcgChallenges::default();
        ch.boss_unlocked.insert(2, BTreeSet::from([GameId(2101)]));
        ch.finished.insert(GameId(2101), BTreeSet::new());
        ch.finished.insert(GameId(3104), BTreeSet::new());
        let mut tavern = GcgTavern::default();
        tavern
            .characters
            .insert(3, BTreeSet::from([GameId(3101), GameId(3104)]));

        assert_eq!(boss_levels(&ch, &tables(), Difficulty::Normal), 1);
        assert_eq!(boss_levels(&ch, &tables(), Difficulty::Hard), 0);
        assert_eq!(hard_tavern_levels(&tavern, &ch, &tables()), 1);
    }

    #[test]
    fn an_unlocked_level_never_won_counts_for_no_boss_or_tavern_watcher() {
        let mut ch = GcgChallenges::default();
        let both = BTreeSet::from([GameId(2101), GameId(2102)]);
        ch.boss_unlocked.insert(2, both);
        ch.finished.insert(GameId(2101), BTreeSet::new());
        let mut tavern = GcgTavern::default();
        tavern.characters.insert(3, BTreeSet::from([GameId(3104)]));

        assert_eq!(boss_levels(&ch, &tables(), Difficulty::Normal), 1);
        assert_eq!(boss_levels(&ch, &tables(), Difficulty::Hard), 0);
        assert_eq!(hard_tavern_levels(&tavern, &ch, &tables()), 0);
    }

    #[test]
    fn valid_decks_count_only_decks_the_client_shows_valid() {
        let deck = |cards: &[u32]| Deck {
            characters: vec![GcgCardId(1), GcgCardId(2)],
            cards: cards.iter().copied().map(GcgCardId).collect(),
            ..Deck::default()
        };
        let mut sys = GcgDeckSystem::default();
        sys.decks.insert(DeckSlot(1), deck(&[101, 102, 103, 104]));
        sys.decks.insert(DeckSlot(2), deck(&[101, 102, 103]));

        let valid = valid_decks(&sys, &crate::deck::tests::tables(), &limits());

        assert_eq!(valid, 1);
    }

    #[test]
    fn a_character_card_watcher_counts_the_initial_decks_characters() {
        let mut harness = Harness::new();
        let id = WatcherId::new(WatcherKind::Investigation, 330101);
        let config = WatcherConfig {
            trigger: TypeName::Known(T::GcgObtainCharacterCard),
            params: ["", "", "", "", ""].map(Box::from),
            progress: 3,
        };
        open_shen_player_watcher::add(&mut harness.world, harness.player, id, &config);
        harness.settle();

        harness.open(DECK_SYSTEM_OPEN_STATE);

        let progress = open_shen_player_watcher::progress(&harness.world, harness.player, id);
        assert_eq!(progress.unwrap().cur, 2);
    }
}
