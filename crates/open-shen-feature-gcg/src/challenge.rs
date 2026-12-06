//! Level unlocks, challenge judgement and the pure core of the settle.

use std::collections::BTreeSet;

use open_shen_resources::{
    GcgChallengeRow, GcgGameRewardRow, GcgGameRow, GcgTables, GcgWeekLevelRow,
};
use open_shen_types::{ItemLimitType, RewardId};
use tracing::warn;

use crate::model::{BusinessType, ChallengeId, GameId, GcgCardId, GcgChallenges, GcgProgress};

/// A `condList` entry: `[level, count]`, the level's finished challenges needed.
pub(crate) const FINISH_LEVEL_CHALLENGE: &str = "FINISH_LEVEL_CHALLENGE";

/// Multi's `GcgSettle` offline op, as plain values.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settle {
    pub duel_id: u32,
    pub verify_code: u32,
    /// `GCGGameBusinessType`.
    pub business_type: u32,
    pub game_id: GameId,
    pub is_win: bool,
    /// `GCGEndReason`.
    pub end_reason: u32,
    pub rounds: u32,
    pub custom_params: Vec<u32>,
    pub stats: DuelStats,
    pub character_cards: Vec<GcgCardId>,
    /// The other seat's defeated characters in order, a card per defeat, reserve cards included.
    pub defeated_opponent_cards: Vec<GcgCardId>,
    /// `GCGControllerValue`; 0 when nobody won, the player's own for any Endless Swarm end.
    pub winner_controller: u32,
    /// Official `forbid_finish_challenge_list`: set at the start, carried back by multi.
    pub forbid_finish_challenges: Vec<ChallengeId>,
}

/// The settled player's own counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DuelStats {
    pub defeated_characters: u32,
    pub alive_hp_sum: u32,
    pub damage_taken: u32,
    pub healing_received: u32,
    pub shield_absorbed: u32,
    pub reactions: u32,
    pub max_single_hit: u32,
    pub cards_played: u32,
    pub summons_created: u32,
    pub bursts_used: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettleResult {
    pub newly_finished: Vec<ChallengeId>,
    /// `challengeRewardList` rewards of the newly finished challenges.
    pub rewards: Vec<RewardId>,
    /// Character cards that gain one proficiency point.
    pub proficiency: Vec<GcgCardId>,
}

/// Official multi's `challenge_progress_map` entry; `None` for a type with no counter.
pub fn progress(row: &GcgChallengeRow, settle: &Settle) -> Option<u32> {
    if row.param_list.iter().any(|param| !param.is_empty()) {
        return None;
    }
    let stats = &settle.stats;
    let value = match row.challenge_type.as_str() {
        "GCG_CHALLENGE_WIN" => u32::from(settle.is_win),
        "GCG_CHALLENGE_ROUND_NUM" => settle.rounds,
        "GCG_CHALLENGE_DEAD_CHARACTER_NUM" => stats.defeated_characters,
        "GCG_CHALLENGE_PLAY_CARD_TIMES" => stats.cards_played,
        "GCG_CHALLENGE_SKILL_TAG_Q_TIMES" => stats.bursts_used,
        "GCG_CHALLENGE_ELEMENT_REACTION_TIMES" => stats.reactions,
        "GCG_CHALLENGE_SUMMON_TIMES" => stats.summons_created,
        "GCG_CHALLENGE_BEING_HEAL_SUM" => stats.healing_received,
        "GCG_CHALLENGE_SHIELD_REDUCE_SUM" => stats.shield_absorbed,
        _ => return None,
    };
    Some(value)
}

/// Whether the settle finishes the challenge; `isAchieveFail` ones must stay under `progress`.
pub fn judge(row: &GcgChallengeRow, settle: &Settle) -> bool {
    match progress(row, settle) {
        Some(value) if row.is_achieve_fail => value < row.progress,
        Some(value) => value >= row.progress,
        None => false,
    }
}

/// Official `GCGLevelChallenge::onSettle`; only a win finishes challenges or gains proficiency.
pub fn settle(ch: &mut GcgChallenges, settle: &Settle, tables: &GcgTables) -> SettleResult {
    let mut result = proficiency(ch, settle, tables);
    if !settle.is_win {
        return result;
    }
    let Some(level) = tables.game_rewards.get(settle.game_id.0) else {
        return result;
    };
    let finished = ch.finished.entry(settle.game_id).or_default();
    for entry in &level.challenge_reward_list {
        let id = ChallengeId(entry.challenge_id);
        let row = tables.challenges.get(entry.challenge_id);
        let forbidden = settle.forbid_finish_challenges.contains(&id);
        if forbidden || finished.contains(&id) || !row.is_some_and(|row| judge(row, settle)) {
            continue;
        }
        finished.insert(id);
        result.newly_finished.push(id);
        result.rewards.push(entry.reward_id);
    }
    result
}

/// Official `isRepeatableLevel` picks: a level a weekly guest plays repeats its rewards.
pub fn reward_limit(tables: &GcgTables, level: GameId) -> ItemLimitType {
    let names = |row: &GcgWeekLevelRow| {
        row.level_cond_list
            .iter()
            .any(|cond| cond.level_id == level.0)
    };
    if tables.week_levels.iter().any(names) {
        return ItemLimitType::GCG_REPEATABLE_CHALLENGE_REWARD;
    }

    ItemLimitType::GCG_CHALLENGE_REWARD
}

/// A won settle's proficiency alone, for a settle whose challenges stay as they are.
pub fn proficiency(ch: &mut GcgChallenges, settle: &Settle, tables: &GcgTables) -> SettleResult {
    let mut result = SettleResult::default();
    if settle.is_win && gains_proficiency(ch, settle, tables) {
        result.proficiency.clone_from(&settle.character_cards);
    }
    result
}

/// Official `isLevelChallengeAllFinished`: some challenge done and every one of the level's.
pub fn all_finished(ch: &GcgChallenges, level: GameId, tables: &GcgTables) -> bool {
    let finished = ch.finished.get(&level);
    let any_done = finished.is_some_and(|done| !done.is_empty());
    any_done
        && tables.game_rewards.get(level.0).is_some()
        && unfinished_challenges(ch, level, tables).is_empty()
}

/// Official `PlayerGCGComp::settle`: no fixed or drafted deck; a level kind on its first win only.
fn gains_proficiency(ch: &mut GcgChallenges, settle: &Settle, tables: &GcgTables) -> bool {
    let game = tables.games.get(settle.game_id.0);
    let drafted = |game: &GcgGameRow| game.mode_type.is_pick();
    if game.is_some_and(|game| game.card_group_id != 0 || drafted(game)) {
        return false;
    }

    match BusinessType::from_wire(settle.business_type) {
        Some(BusinessType::Match | BusinessType::Pvp | BusinessType::TavernChallenge) => true,
        Some(
            BusinessType::ConstChallenge
            | BusinessType::WorldChallenge
            | BusinessType::BossChallenge
            | BusinessType::WeekChallenge
            | BusinessType::BreakChallenge
            | BusinessType::Quest
            | BusinessType::GuideGroup,
        ) => ch.won.insert(settle.game_id),
        Some(
            BusinessType::Other
            | BusinessType::Arena
            | BusinessType::PveActivity
            | BusinessType::ActivityJourney
            | BusinessType::PveInfinite
            | BusinessType::PvePuzzle,
        )
        | None => false,
    }
}

/// Official `getUnfinishedChallengeRewardIdSet`: rewards of the level's challenges not yet done.
pub fn unfinished_rewards(
    ch: &GcgChallenges,
    level: GameId,
    tables: &GcgTables,
) -> BTreeSet<RewardId> {
    let unfinished = unfinished_challenges(ch, level, tables);
    unfinished
        .into_iter()
        .map(|(_, reward_id)| reward_id)
        .collect()
}

/// The level's challenges not yet done, each with its reward.
pub fn unfinished_challenges(
    ch: &GcgChallenges,
    level: GameId,
    tables: &GcgTables,
) -> Vec<(ChallengeId, RewardId)> {
    let Some(row) = tables.game_rewards.get(level.0) else {
        return Vec::new();
    };
    let finished = ch.finished.get(&level);
    let is_finished =
        |challenge_id| finished.is_some_and(|done| done.contains(&ChallengeId(challenge_id)));

    row.challenge_reward_list
        .iter()
        .filter(|entry| !is_finished(entry.challenge_id))
        .map(|entry| (ChallengeId(entry.challenge_id), entry.reward_id))
        .collect()
}

/// Official `isLevelCanStart` over `condList`; any other condition type keeps the level locked.
pub fn is_unlocked(row: &GcgGameRewardRow, progress: &GcgProgress, ch: &GcgChallenges) -> bool {
    row.cond_list.iter().all(
        |cond| match (cond.cond_type.as_str(), cond.param_list.as_slice()) {
            ("GCG_LEVEL", [level, ..]) => progress.level >= *level,
            (FINISH_LEVEL_CHALLENGE, [level, count, ..]) => {
                finished_count(ch, GameId(*level)) >= *count
            }
            (other, params) => {
                warn!(
                    "level {} stays locked: no check for {other} {params:?}",
                    row.level_id
                );
                false
            }
        },
    )
}

fn finished_count(ch: &GcgChallenges, level: GameId) -> u32 {
    let finished = ch.finished.get(&level).map_or(0, BTreeSet::len);

    u32::try_from(finished).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        GcgChallengeReward, GcgFestivalMode, GcgLevelCond, GcgWeekLevelCond, Table,
    };

    use super::*;

    fn row(id: u32, kind: &str, progress: u32, is_achieve_fail: bool) -> GcgChallengeRow {
        GcgChallengeRow {
            id,
            challenge_type: kind.into(),
            param_list: vec![String::new(); 4],
            progress,
            is_achieve_fail,
        }
    }

    fn wire(business: BusinessType) -> u32 {
        u32::try_from(business.wire().0).unwrap()
    }

    fn won(rounds: u32) -> Settle {
        Settle {
            business_type: wire(BusinessType::WorldChallenge),
            game_id: GameId(11002),
            is_win: true,
            rounds,
            character_cards: vec![GcgCardId(1301)],
            ..Settle::default()
        }
    }

    fn tables() -> GcgTables {
        let challenges = vec![
            row(1, "GCG_CHALLENGE_WIN", 1, false),
            row(13, "GCG_CHALLENGE_ROUND_NUM", 4, true),
            row(902, "GCG_CHALLENGE_ONE_HIT_DAMAGE_TIMES", 1, false),
        ];
        let reward = |challenge_id, reward| GcgChallengeReward {
            challenge_id,
            reward_id: RewardId(reward),
        };
        let level = GcgGameRewardRow {
            level_id: 11002,
            challenge_reward_list: vec![reward(1, 41), reward(13, 42), reward(902, 43)],
            ..GcgGameRewardRow::default()
        };

        GcgTables {
            challenges: Table::from_rows("challenges", challenges).unwrap(),
            game_rewards: Table::from_rows("rewards", vec![level]).unwrap(),
            ..GcgTables::default()
        }
    }

    #[test]
    fn settle_finishes_each_challenge_once_and_returns_its_reward() {
        let mut ch = GcgChallenges::default();

        let first = settle(&mut ch, &won(3), &tables());
        let second = settle(&mut ch, &won(3), &tables());

        assert_eq!(first.newly_finished, [ChallengeId(1), ChallengeId(13)]);
        assert_eq!(first.rewards, [RewardId(41), RewardId(42)]);
        assert_eq!(first.proficiency, [GcgCardId(1301)]);
        assert!(second.newly_finished.is_empty() && second.rewards.is_empty());
        assert!(ch.won.contains(&GameId(11002)));
    }

    #[test]
    fn a_level_a_weekly_guest_names_rewards_as_repeatable_and_any_other_as_a_challenge() {
        let cond = |gcg_level, level_id| GcgWeekLevelCond {
            gcg_level,
            level_id,
        };
        let guest = GcgWeekLevelRow {
            id: 201,
            level_cond_list: vec![cond(1, 2011), cond(3, 2012)],
            ..GcgWeekLevelRow::default()
        };
        let tables = GcgTables {
            week_levels: Table::from_rows("week levels", vec![guest]).unwrap(),
            ..tables()
        };

        assert_eq!(
            reward_limit(&tables, GameId(2012)),
            ItemLimitType::GCG_REPEATABLE_CHALLENGE_REWARD
        );
        assert_eq!(
            reward_limit(&tables, GameId(11002)),
            ItemLimitType::GCG_CHALLENGE_REWARD
        );
    }

    #[test]
    fn a_level_kind_gains_proficiency_only_on_its_first_win() {
        let mut ch = GcgChallenges::default();

        let first = settle(&mut ch, &won(3), &tables());
        let again = settle(&mut ch, &won(3), &tables());

        assert_eq!(first.proficiency, [GcgCardId(1301)]);
        assert!(again.proficiency.is_empty());
    }

    #[test]
    fn a_tavern_win_gains_proficiency_every_time_and_a_fixed_deck_never() {
        let mut ch = GcgChallenges::default();
        let tavern = Settle {
            business_type: wire(BusinessType::TavernChallenge),
            ..won(3)
        };
        let fixed = GcgGameRow {
            id: 11002,
            card_group_id: 9,
            ..GcgGameRow::default()
        };
        let fixed_tables = GcgTables {
            games: Table::from_rows("games", vec![fixed]).unwrap(),
            ..tables()
        };

        let first = settle(&mut ch, &tavern, &tables());
        let again = settle(&mut ch, &tavern, &tables());
        let with_fixed_deck = settle(&mut GcgChallenges::default(), &won(3), &fixed_tables);

        assert_eq!(first.proficiency, [GcgCardId(1301)]);
        assert_eq!(again.proficiency, [GcgCardId(1301)]);
        assert!(ch.won.is_empty());
        assert!(with_fixed_deck.proficiency.is_empty());
    }

    #[test]
    fn a_won_pick_mode_match_gains_no_proficiency_for_the_drafted_deck() {
        let pick = |id, mode_type| GcgGameRow {
            id,
            mode_type,
            ..GcgGameRow::default()
        };
        let games = vec![
            pick(24, GcgFestivalMode::Pick),
            pick(25, GcgFestivalMode::RushPick),
        ];
        let pick_tables = GcgTables {
            games: Table::from_rows("games", games).unwrap(),
            ..tables()
        };
        let match_of = |game_id| Settle {
            business_type: wire(BusinessType::Match),
            game_id: GameId(game_id),
            ..won(3)
        };

        let mut ch = GcgChallenges::default();
        let plain = settle(&mut ch, &match_of(10), &pick_tables);
        let tactical = settle(&mut ch, &match_of(24), &pick_tables);
        let sprinting = settle(&mut ch, &match_of(25), &pick_tables);

        assert_eq!(plain.proficiency, [GcgCardId(1301)]);
        assert!(tactical.proficiency.is_empty());
        assert!(sprinting.proficiency.is_empty());
    }

    #[test]
    fn an_achieve_fail_challenge_finishes_only_when_its_stat_stays_under_progress() {
        let rounds = row(13, "GCG_CHALLENGE_ROUND_NUM", 4, true);

        assert!(judge(&rounds, &won(3)));
        assert!(!judge(&rounds, &won(4)));
    }

    #[test]
    fn a_counted_challenge_finishes_at_its_progress() {
        let reactions = row(212, "GCG_CHALLENGE_ELEMENT_REACTION_TIMES", 2, false);
        let mut settle = won(1);
        settle.stats.reactions = 1;
        assert!(!judge(&reactions, &settle));
        settle.stats.reactions = 2;
        assert!(judge(&reactions, &settle));
    }

    #[test]
    fn a_challenge_type_without_a_stat_or_with_params_stays_unfinished() {
        let one_hit = row(902, "GCG_CHALLENGE_ONE_HIT_DAMAGE_TIMES", 1, false);
        let mut tagged = row(101, "GCG_CHALLENGE_PLAY_CARD_TIMES", 1, false);
        tagged.param_list[0] = "GCG_TAG_WEAPON".into();
        let mut settle = won(1);
        settle.stats.max_single_hit = 99;
        settle.stats.cards_played = 9;

        assert!(!judge(&one_hit, &settle));
        assert!(!judge(&tagged, &settle));
    }

    #[test]
    fn a_challenge_counts_the_settled_controllers_own_counter() {
        let reactions = row(901, "GCG_CHALLENGE_ELEMENT_REACTION_TIMES", 1, false);
        let one_hit = row(902, "GCG_CHALLENGE_ONE_HIT_DAMAGE_TIMES", 1, false);
        let mut settle = won(1);
        settle.stats.reactions = 4;

        assert_eq!(progress(&reactions, &settle), Some(4));
        assert_eq!(progress(&one_hit, &settle), None);
    }

    #[test]
    fn proficiency_alone_leaves_the_challenges_as_they_are() {
        let mut ch = GcgChallenges::default();

        let result = proficiency(&mut ch, &won(3), &tables());
        let lost = proficiency(
            &mut ch,
            &Settle {
                is_win: false,
                ..won(3)
            },
            &tables(),
        );

        assert_eq!(result.proficiency, [GcgCardId(1301)]);
        assert!(result.newly_finished.is_empty() && result.rewards.is_empty());
        assert!(ch.finished.is_empty());
        assert_eq!(lost, SettleResult::default());
    }

    #[test]
    fn a_level_is_all_finished_only_once_each_of_its_challenges_is() {
        let mut ch = GcgChallenges::default();
        let level = GameId(11002);

        assert!(!all_finished(&ch, level, &tables()));
        ch.finished.insert(level, [1, 13].map(ChallengeId).into());
        assert!(!all_finished(&ch, level, &tables()));
        ch.finished
            .insert(level, [1, 13, 902].map(ChallengeId).into());
        assert!(all_finished(&ch, level, &tables()));
        assert!(!all_finished(&ch, GameId(1), &tables()));
    }

    #[test]
    fn a_forbidden_challenge_stays_unfinished_and_pays_nothing() {
        let mut ch = GcgChallenges::default();
        let forbidden = Settle {
            forbid_finish_challenges: vec![ChallengeId(13)],
            ..won(3)
        };

        let result = settle(&mut ch, &forbidden, &tables());

        assert_eq!(result.newly_finished, [ChallengeId(1)]);
        assert_eq!(result.rewards, [RewardId(41)]);
        let left: BTreeSet<RewardId> = [42, 43].map(RewardId).into();
        assert_eq!(unfinished_rewards(&ch, GameId(11002), &tables()), left);
    }

    #[test]
    fn a_lost_duel_finishes_nothing_and_gains_no_proficiency() {
        let mut ch = GcgChallenges::default();
        let lost = Settle {
            is_win: false,
            ..won(1)
        };

        let result = settle(&mut ch, &lost, &tables());

        assert_eq!(result, SettleResult::default());
        assert!(ch.won.is_empty());
    }

    #[test]
    fn unfinished_rewards_leave_out_the_challenges_the_level_already_finished() {
        let mut ch = GcgChallenges::default();
        let level = GameId(11002);
        let all: BTreeSet<RewardId> = [41, 42, 43].map(RewardId).into();

        assert_eq!(unfinished_rewards(&ch, level, &tables()), all);
        ch.finished.insert(level, BTreeSet::from([ChallengeId(13)]));
        let left: BTreeSet<RewardId> = [41, 43].map(RewardId).into();
        assert_eq!(unfinished_rewards(&ch, level, &tables()), left);
        assert!(unfinished_rewards(&ch, GameId(1), &tables()).is_empty());
    }

    #[test]
    fn a_condition_type_without_a_check_keeps_the_level_locked() {
        let cond = |kind: &str, level| GcgLevelCond {
            cond_type: kind.into(),
            param_list: vec![level, 0],
        };
        let gated = GcgGameRewardRow {
            cond_list: vec![cond("GCG_LEVEL", 2)],
            ..GcgGameRewardRow::default()
        };
        let other = GcgGameRewardRow {
            cond_list: vec![cond("GCG_LEVEL_UNKNOWN", 1)],
            ..GcgGameRewardRow::default()
        };
        let at = |level| GcgProgress {
            level,
            ..GcgProgress::default()
        };
        let ch = GcgChallenges::default();

        assert!(!is_unlocked(&gated, &at(1), &ch));
        assert!(is_unlocked(&gated, &at(2), &ch));
        assert!(!is_unlocked(&other, &at(10), &ch));
        assert!(is_unlocked(&GcgGameRewardRow::default(), &at(0), &ch));
    }

    #[test]
    fn a_finish_level_challenge_cond_counts_the_named_levels_finished_challenges() {
        let hard = GcgGameRewardRow {
            cond_list: vec![GcgLevelCond {
                cond_type: FINISH_LEVEL_CHALLENGE.into(),
                param_list: vec![220101, 2],
            }],
            ..GcgGameRewardRow::default()
        };
        let mut ch = GcgChallenges::default();
        let progress = GcgProgress::default();

        ch.finished
            .insert(GameId(220101), BTreeSet::from([ChallengeId(1)]));
        assert!(!is_unlocked(&hard, &progress, &ch));
        ch.finished.insert(
            GameId(220101),
            BTreeSet::from([ChallengeId(1), ChallengeId(2)]),
        );
        assert!(is_unlocked(&hard, &progress, &ch));
    }
}
