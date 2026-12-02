//! Post-3.4 activity play levels as their watchers read them; the ranked match plays report.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_resources::WatcherTriggerType;

/// One finished level of a play named by its 7.2 key, `RankedMatchShooting` or `FruitPick`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayLevelFinish {
    pub play: String,
    pub level: u32,
    pub succeeded: bool,
    pub score: u32,
    pub elapsed_secs: u32,
    pub collect_num: u32,
    pub hit_point: u32,
    pub difficulty: u32,
    pub sub_scores: [u32; 3],
}

type Meets = fn(&WatcherConfig, &PlayLevelFinish) -> bool;

/// Each kind with what it asks of a finish beyond its play (`params[0]`) and level (`params[1]`).
const KINDS: [(WatcherTriggerType, Meets); 6] = [
    (WatcherTriggerType::FinishActivityPlayLevel, meets_cond),
    (WatcherTriggerType::ActivityPlayLevelSucc, succeeded),
    (WatcherTriggerType::ActivityPlayLevelSuccInTime, in_time),
    (
        WatcherTriggerType::ActivityPlayLevelSuccScoreReach,
        score_reached,
    ),
    (
        WatcherTriggerType::ActivityPlayLevelSuccWithCollectNum,
        collected,
    ),
    (
        WatcherTriggerType::ActivityPlayLevelSuccWithHitPoint,
        hit_points_kept,
    ),
];

/// Built on assumed readings (061): each finish a kind's check passes adds one.
pub fn play_level_finished(world: &mut World, player: Entity, finish: &PlayLevelFinish) {
    for (kind, meets) in KINDS {
        watcher::report_with(world, player, kind, &(finish, meets), finished_level);
    }
}

/// A settled gallery a ranked match level names reports that level; any other gallery is skipped.
pub fn ranked_match_settled(
    world: &mut World,
    player: Entity,
    gallery_id: u32,
    succeeded: bool,
    score: u32,
    elapsed_secs: u32,
) {
    let data = world.resource::<GameData>().0.clone();
    let Some((play, level)) = data.activity().ranked_match.level_of_gallery(gallery_id) else {
        return;
    };

    let finish = PlayLevelFinish {
        play: play.to_owned(),
        level,
        succeeded,
        score,
        elapsed_secs,
        ..PlayLevelFinish::default()
    };
    play_level_finished(world, player, &finish);
}

fn finished_level(
    config: &WatcherConfig,
    &(finish, meets): &(&PlayLevelFinish, Meets),
) -> Option<Step> {
    let play = config.params[0].trim() == finish.play;
    let level = config.param(1) == Some(finish.level);

    (play && level && meets(config, finish)).then_some(Step::Add(1))
}

fn succeeded(_: &WatcherConfig, finish: &PlayLevelFinish) -> bool {
    finish.succeeded
}

/// `params[2]` the most seconds.
fn in_time(config: &WatcherConfig, finish: &PlayLevelFinish) -> bool {
    finish.succeeded
        && config
            .param(2)
            .is_some_and(|limit| finish.elapsed_secs <= limit)
}

fn score_reached(config: &WatcherConfig, finish: &PlayLevelFinish) -> bool {
    finish.succeeded && config.param(2).is_some_and(|least| finish.score >= least)
}

fn collected(config: &WatcherConfig, finish: &PlayLevelFinish) -> bool {
    finish.succeeded
        && config
            .param(2)
            .is_some_and(|least| finish.collect_num >= least)
}

/// The goal texts read "at least {param3} HP remaining".
fn hit_points_kept(config: &WatcherConfig, finish: &PlayLevelFinish) -> bool {
    finish.succeeded
        && config
            .param(2)
            .is_some_and(|least| finish.hit_point >= least)
}

/// `IS_SUCC==1&&SCORE>={param4}` in `params[2]`, empty for any finish.
fn meets_cond(config: &WatcherConfig, finish: &PlayLevelFinish) -> bool {
    let expression = config.params[2].trim();
    if expression.is_empty() {
        return true;
    }

    expression
        .split("&&")
        .all(|term| term_holds(config, finish, term))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Comparison {
    Equal,
    AtLeast,
}

/// The data holds only `==` and `>=`; any other term, or an unknown field, never holds.
fn term_holds(config: &WatcherConfig, finish: &PlayLevelFinish, term: &str) -> bool {
    let split = match term.split_once(">=") {
        Some(sides) => Some((sides, Comparison::AtLeast)),
        None => term
            .split_once("==")
            .map(|sides| (sides, Comparison::Equal)),
    };
    let Some(((field, value), comparison)) = split else {
        return false;
    };
    let (Some(actual), Some(wanted)) = (field_value(finish, field.trim()), operand(config, value))
    else {
        return false;
    };

    match comparison {
        Comparison::Equal => actual == wanted,
        Comparison::AtLeast => actual >= wanted,
    }
}

fn field_value(finish: &PlayLevelFinish, field: &str) -> Option<u32> {
    let value = match field {
        "IS_SUCC" => u32::from(finish.succeeded),
        "SCORE" => finish.score,
        "COLLECT_NUM" => finish.collect_num,
        "HIT_POINT" => finish.hit_point,
        "DIFFICULTY" => finish.difficulty,
        "SUB_SCORE1" => finish.sub_scores[0],
        "SUB_SCORE2" => finish.sub_scores[1],
        "SUB_SCORE3" => finish.sub_scores[2],
        _ => return None,
    };

    Some(value)
}

/// A number, or `{paramN}`: the row's param N counted from 1, as the goal texts count them.
fn operand(config: &WatcherConfig, value: &str) -> Option<u32> {
    let value = value.trim();
    let Some(slot) = value
        .strip_prefix("{param")
        .and_then(|rest| rest.strip_suffix('}'))
    else {
        return value.parse().ok();
    };

    config.param(slot.parse::<usize>().ok()?.checked_sub(1)?)
}

#[cfg(test)]
mod tests {
    use open_shen_player_watcher::{WatcherId, WatcherKind};
    use open_shen_resources::{RankedMatchLevelRow, RankedMatchTables, Table, TypeName};

    use super::*;
    use crate::testing::Harness;

    fn config(kind: WatcherTriggerType, params: [&str; 4]) -> WatcherConfig {
        WatcherConfig {
            trigger: TypeName::Known(kind),
            params: [params[0], params[1], params[2], params[3], ""].map(Box::from),
            progress: 1,
        }
    }

    fn finish_of(play: &str, level: u32) -> PlayLevelFinish {
        PlayLevelFinish {
            play: play.to_owned(),
            level,
            succeeded: true,
            ..PlayLevelFinish::default()
        }
    }

    fn cond(expression: &str, param4: &str) -> WatcherConfig {
        let kind = WatcherTriggerType::FinishActivityPlayLevel;
        config(kind, ["DigV2", "5", expression, param4])
    }

    #[test]
    fn an_empty_cond_takes_any_finish_and_every_term_must_hold() {
        let lost = PlayLevelFinish {
            succeeded: false,
            score: 6000,
            ..finish_of("DigV2", 5)
        };
        let won = PlayLevelFinish {
            succeeded: true,
            ..lost.clone()
        };

        assert!(meets_cond(&cond("", ""), &lost));
        assert!(!meets_cond(&cond("IS_SUCC==1&&SCORE>=5000", ""), &lost));
        assert!(meets_cond(&cond("IS_SUCC==1&&SCORE>=5000", ""), &won));
        assert!(!meets_cond(&cond("IS_SUCC==1&&SCORE>=6001", ""), &won));
    }

    #[test]
    fn a_param_reference_reads_the_rows_param_counted_from_one() {
        let finish = PlayLevelFinish {
            score: 5000,
            ..finish_of("DigV2", 5)
        };
        let short = PlayLevelFinish {
            score: 4999,
            ..finish.clone()
        };

        assert!(meets_cond(&cond("SCORE>={param4}", "5000"), &finish));
        assert!(!meets_cond(&cond("SCORE>={param4}", "5000"), &short));
        assert!(!meets_cond(&cond("SCORE>={param9}", "5000"), &finish));
    }

    #[test]
    fn each_field_the_data_names_is_read_and_an_unknown_one_never_holds() {
        let finish = PlayLevelFinish {
            difficulty: 3,
            hit_point: 0,
            collect_num: 5,
            sub_scores: [100, 3, 30],
            ..finish_of("BladeHeart", 1)
        };

        let holds = |expression| meets_cond(&cond(expression, ""), &finish);
        assert!(holds("IS_SUCC==1&&DIFFICULTY==3&&SUB_SCORE1>=100"));
        assert!(holds("HIT_POINT==0&&COLLECT_NUM>=5"));
        assert!(holds("SUB_SCORE2>=3&&SUB_SCORE3>=30"));
        assert!(!holds("DIFFICULTY>=4"));
        assert!(!holds("SPEED>=1"));
        assert!(!holds("SCORE<=1"));
    }

    #[test]
    fn each_kind_moves_only_on_its_play_level_and_threshold() {
        let mut harness = Harness::new();
        let player = harness.player;
        let watchers = [
            config(
                WatcherTriggerType::ActivityPlayLevelSucc,
                ["Party", "2", "", ""],
            ),
            config(
                WatcherTriggerType::ActivityPlayLevelSuccScoreReach,
                ["Party", "2", "1000", ""],
            ),
            config(
                WatcherTriggerType::ActivityPlayLevelSuccInTime,
                ["Party", "2", "80", ""],
            ),
            config(
                WatcherTriggerType::ActivityPlayLevelSuccWithCollectNum,
                ["Party", "2", "3", ""],
            ),
            config(
                WatcherTriggerType::ActivityPlayLevelSuccWithHitPoint,
                ["Party", "2", "6", ""],
            ),
            config(
                WatcherTriggerType::FinishActivityPlayLevel,
                ["Party", "2", "", ""],
            ),
            config(
                WatcherTriggerType::ActivityPlayLevelSucc,
                ["Party", "3", "", ""],
            ),
            config(
                WatcherTriggerType::ActivityPlayLevelSucc,
                ["Golf", "2", "", ""],
            ),
        ];
        let ids: Vec<WatcherId> = (0..watchers.len() as u32)
            .map(|index| WatcherId::new(WatcherKind::BattlePass, 40_000 + index))
            .collect();
        for (id, watcher) in ids.iter().zip(&watchers) {
            watcher::add(&mut harness.world, player, *id, watcher);
        }

        let finish = PlayLevelFinish {
            score: 1000,
            elapsed_secs: 81,
            collect_num: 2,
            hit_point: 6,
            ..finish_of("Party", 2)
        };
        play_level_finished(&mut harness.world, player, &finish);
        harness.settle();

        let cur = |id: &WatcherId| watcher::progress(&harness.world, player, *id).unwrap().cur;
        let progress: Vec<u32> = ids.iter().map(cur).collect();
        assert_eq!(progress, [1, 1, 0, 0, 1, 1, 0, 0]);
    }

    #[test]
    fn a_lost_level_moves_only_the_finish_kind() {
        let mut harness = Harness::new();
        let player = harness.player;
        let finished = WatcherId::new(WatcherKind::BattlePass, 40_304);
        let succeeded = WatcherId::new(WatcherKind::BattlePass, 40_305);
        let kind = WatcherTriggerType::FinishActivityPlayLevel;
        watcher::add(
            &mut harness.world,
            player,
            finished,
            &config(kind, ["TeyvatRescue", "301", "", ""]),
        );
        let kind = WatcherTriggerType::ActivityPlayLevelSucc;
        watcher::add(
            &mut harness.world,
            player,
            succeeded,
            &config(kind, ["TeyvatRescue", "301", "", ""]),
        );

        let lost = PlayLevelFinish {
            succeeded: false,
            ..finish_of("TeyvatRescue", 301)
        };
        play_level_finished(&mut harness.world, player, &lost);
        harness.settle();

        let cur = |id| watcher::progress(&harness.world, player, id).unwrap().cur;
        assert_eq!((cur(finished), cur(succeeded)), (1, 0));
    }

    fn ranked_match_harness() -> Harness {
        let level = |level_id, gallery_id| RankedMatchLevelRow {
            level_id,
            gallery_id,
        };
        let shooting = vec![level(1, 90_401), level(2, 90_402)];
        let puzzle = vec![level(6, 90_606)];

        Harness::with_ranked_match(RankedMatchTables {
            shooting: Table::from_rows("shooting", shooting).unwrap(),
            puzzle: Table::from_rows("puzzle", puzzle).unwrap(),
            ..RankedMatchTables::default()
        })
    }

    #[test]
    fn a_settled_ranked_match_gallery_reports_its_play_and_level() {
        let mut harness = ranked_match_harness();
        let player = harness.player;
        let score_reach = WatcherTriggerType::ActivityPlayLevelSuccScoreReach;
        let watchers = [
            config(score_reach, ["RankedMatchShooting", "2", "4000", ""]),
            config(score_reach, ["RankedMatchShooting", "1", "4000", ""]),
            config(score_reach, ["RankedMatchShooting", "2", "6000", ""]),
            config(
                WatcherTriggerType::ActivityPlayLevelSucc,
                ["RankedMatchPuzzle", "6", "", ""],
            ),
        ];
        let ids: Vec<WatcherId> = (0..watchers.len() as u32)
            .map(|index| WatcherId::new(WatcherKind::BattlePass, 40_104 + index))
            .collect();
        for (id, watcher) in ids.iter().zip(&watchers) {
            watcher::add(&mut harness.world, player, *id, watcher);
        }

        ranked_match_settled(&mut harness.world, player, 90_402, true, 4000, 90);
        ranked_match_settled(&mut harness.world, player, 90_606, true, 0, 30);
        harness.settle();

        let cur = |id: &WatcherId| watcher::progress(&harness.world, player, *id).unwrap().cur;
        let progress: Vec<u32> = ids.iter().map(cur).collect();
        assert_eq!(progress, [1, 0, 0, 1]);
    }

    #[test]
    fn a_lost_or_other_gallery_moves_no_ranked_match_watcher() {
        let mut harness = ranked_match_harness();
        let player = harness.player;
        let id = WatcherId::new(WatcherKind::BattlePass, 40_105);
        let kind = WatcherTriggerType::ActivityPlayLevelSucc;
        let watcher = config(kind, ["RankedMatchPuzzle", "6", "", ""]);
        watcher::add(&mut harness.world, player, id, &watcher);

        ranked_match_settled(&mut harness.world, player, 90_606, false, 0, 30);
        ranked_match_settled(&mut harness.world, player, 90_801, true, 0, 30);
        harness.settle();

        let cur = watcher::progress(&harness.world, player, id).unwrap().cur;
        assert_eq!(cur, 0);
    }
}
