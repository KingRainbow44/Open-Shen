//! Pass conditions, official `DungeonCondition` and `DungeonScene::checkDungeonResult`.

use open_shen_resources::{DungeonPassCond, DungeonPassRow};
use open_shen_types::{GroupId, MonsterId, QuestId};
use open_shen_world_group::challenge::{ChallengeIndex, ChallengeResult};

use crate::settle::FailReason;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PassCond {
    InTime {
        seconds: u32,
    },
    FinishQuest {
        quest: QuestId,
    },
    /// Official matches the script's challenge index, not a `DungeonChallengeConfigData` id.
    FinishChallenge {
        index: ChallengeIndex,
    },
    EndMultistagePlay {
        group: GroupId,
        play_index: u32,
        force_success: bool,
    },
    KillGroupMonster {
        group: GroupId,
    },
    /// A count of 0 is met by the first kill, as official `count <= ++kills`.
    KillMonster {
        monster: MonsterId,
        count: u32,
    },
    KillMonsterCount {
        count: u32,
    },
    /// `monster_type` is the official `MonsterType` code.
    KillTypeMonster {
        monster_type: u32,
        count: u32,
    },
    Unknown(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PassLogic {
    #[default]
    And,
    Or,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PassRule {
    pub logic: PassLogic,
    pub conds: Vec<PassCond>,
}

impl PassRule {
    /// Padding conds without a `condType` are dropped; an absent `logicType` is and.
    pub fn from_row(row: &DungeonPassRow) -> Self {
        let logic = match row.logic_type.as_str() {
            "LOGIC_OR" => PassLogic::Or,
            _ => PassLogic::And,
        };
        let conds = row
            .conds
            .iter()
            .filter(|cond| !cond.cond_type.is_empty())
            .map(parse_cond)
            .collect();

        Self { logic, conds }
    }
}

fn parse_cond(cond: &DungeonPassCond) -> PassCond {
    let param = |index: usize| cond.param.get(index).copied().unwrap_or_default();
    match cond.cond_type.as_str() {
        "DUNGEON_COND_IN_TIME" => PassCond::InTime { seconds: param(0) },
        "DUNGEON_COND_FINISH_QUEST" => PassCond::FinishQuest {
            quest: QuestId(param(0)),
        },
        "DUNGEON_COND_FINISH_CHALLENGE" => PassCond::FinishChallenge {
            index: ChallengeIndex(param(0)),
        },
        "DUNGEON_COND_END_MULTISTAGE_PLAY" => PassCond::EndMultistagePlay {
            group: GroupId(param(0)),
            play_index: param(1),
            force_success: param(2) != 0,
        },
        "DUNGEON_COND_KILL_GROUP_MONSTER" => PassCond::KillGroupMonster {
            group: GroupId(param(0)),
        },
        "DUNGEON_COND_KILL_MONSTER" => PassCond::KillMonster {
            monster: MonsterId(param(0)),
            count: param(1),
        },
        "DUNGEON_COND_KILL_MONSTER_COUNT" => PassCond::KillMonsterCount { count: param(0) },
        "DUNGEON_COND_KILL_TYPE_MONSTER" => PassCond::KillTypeMonster {
            monster_type: param(0),
            count: param(1),
        },
        other => PassCond::Unknown(other.to_owned()),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PassInput {
    QuestFinished(QuestId),
    ChallengeFinished {
        index: ChallengeIndex,
        result: ChallengeResult,
    },
    MultistageEnded {
        group: GroupId,
        play_index: u32,
        success: bool,
    },
    GroupMonstersCleared(GroupId),
    MonsterKilled {
        monster: MonsterId,
        monster_type: u32,
    },
    /// Scene seconds since the dungeon started.
    Elapsed {
        seconds: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PassState {
    Pending,
    Passed,
    Failed(FailReason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CondState {
    None,
    Met,
    NotMet,
}

#[derive(Clone, Debug)]
pub struct PassTracker {
    rule: PassRule,
    states: Vec<CondState>,
    kills: Vec<u32>,
    state: PassState,
    /// Official `relax_secs_`, added to every `InTime`.
    relax_s: u32,
}

impl PassTracker {
    pub fn new(rule: PassRule) -> Self {
        let states = rule.conds.iter().map(initial_state).collect();
        let kills = vec![0; rule.conds.len()];
        Self {
            rule,
            states,
            kills,
            state: PassState::Pending,
            relax_s: 0,
        }
    }

    pub fn state(&self) -> PassState {
        self.state
    }

    /// The first `InTime` limit with the relax, which the instance's timer feeds back as `Elapsed`.
    pub fn time_limit(&self) -> Option<u32> {
        self.rule.conds.iter().find_map(|cond| match cond {
            PassCond::InTime { seconds } => Some(seconds.saturating_add(self.relax_s)),
            _ => None,
        })
    }

    /// Official `relaxTimeRestriction`; false when no `InTime` takes it.
    pub fn relax(&mut self, seconds: u32) -> bool {
        let timed = self
            .rule
            .conds
            .iter()
            .any(|cond| matches!(cond, PassCond::InTime { .. }));
        if timed {
            self.relax_s = self.relax_s.saturating_add(seconds);
        }
        timed
    }

    /// Official checks the result only when a condition changed, so a final state sticks.
    pub fn apply(&mut self, input: &PassInput) -> PassState {
        if self.state != PassState::Pending {
            return self.state;
        }

        let mut changed = false;
        for (index, cond) in self.rule.conds.iter().enumerate() {
            if self.states[index] != initial_state(cond) {
                continue;
            }
            if let Some(state) = step(cond, &mut self.kills[index], self.relax_s, input) {
                self.states[index] = state;
                changed = true;
            }
        }
        if changed {
            self.state = self.result();
        }

        self.state
    }

    /// Indices of the conditions not met, the client's `fail_cond_list`.
    pub fn unmet(&self) -> Vec<u32> {
        let unmet = self.states.iter().enumerate();
        unmet
            .filter(|(_, state)| **state != CondState::Met)
            .map(|(index, _)| index as u32)
            .collect()
    }

    fn result(&self) -> PassState {
        let total = self.states.len();
        let met = self
            .states
            .iter()
            .filter(|state| **state == CondState::Met)
            .count();
        let not_met = self
            .states
            .iter()
            .filter(|state| **state == CondState::NotMet)
            .count();
        let passed = match self.rule.logic {
            PassLogic::And => met >= total,
            PassLogic::Or => met > 0,
        };
        let failed = match self.rule.logic {
            PassLogic::And => not_met > 0,
            PassLogic::Or => not_met >= total,
        };

        if total == 0 {
            PassState::Pending
        } else if passed {
            PassState::Passed
        } else if failed {
            // Official settles a failed condition with no reason; `TimeOut` stands in.
            PassState::Failed(FailReason::TimeOut)
        } else {
            PassState::Pending
        }
    }
}

/// Official `DungeonCondInTime` starts met and only its timer can unset it.
fn initial_state(cond: &PassCond) -> CondState {
    match cond {
        PassCond::InTime { .. } => CondState::Met,
        _ => CondState::None,
    }
}

/// The condition's new state when `input` changes it.
fn step(cond: &PassCond, kills: &mut u32, relax_s: u32, input: &PassInput) -> Option<CondState> {
    let met = |hit: bool| hit.then_some(CondState::Met);
    match (cond, input) {
        (PassCond::InTime { seconds }, PassInput::Elapsed { seconds: now }) => {
            (*now > seconds.saturating_add(relax_s)).then_some(CondState::NotMet)
        }
        (PassCond::FinishQuest { quest }, PassInput::QuestFinished(done)) => met(quest == done),
        (
            PassCond::FinishChallenge { index },
            PassInput::ChallengeFinished {
                index: done,
                result,
            },
        ) => met(index == done && *result == ChallengeResult::Success),
        (
            PassCond::EndMultistagePlay {
                group,
                play_index,
                force_success,
            },
            PassInput::MultistageEnded {
                group: done,
                play_index: index,
                success,
            },
        ) if group == done && play_index == index => {
            let met = *success || *force_success;
            Some(if met {
                CondState::Met
            } else {
                CondState::NotMet
            })
        }
        (PassCond::KillGroupMonster { group }, PassInput::GroupMonstersCleared(done)) => {
            met(group == done)
        }
        (
            PassCond::KillMonster { monster, count },
            PassInput::MonsterKilled {
                monster: killed, ..
            },
        ) if monster == killed => count_kill(kills, *count),
        (PassCond::KillMonsterCount { count }, PassInput::MonsterKilled { .. }) => {
            count_kill(kills, *count)
        }
        (
            PassCond::KillTypeMonster {
                monster_type,
                count,
            },
            PassInput::MonsterKilled {
                monster_type: killed,
                ..
            },
        ) if monster_type == killed => count_kill(kills, *count),
        _ => None,
    }
}

fn count_kill(kills: &mut u32, needed: u32) -> Option<CondState> {
    *kills += 1;
    (needed <= *kills).then_some(CondState::Met)
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUEST: QuestId = QuestId(99902);
    const HILI: MonsterId = MonsterId(21010101);
    const BOSS: u32 = 2;

    fn tracker(logic: PassLogic, conds: Vec<PassCond>) -> PassTracker {
        PassTracker::new(PassRule { logic, conds })
    }

    fn challenge(index: u32, result: ChallengeResult) -> PassInput {
        PassInput::ChallengeFinished {
            index: ChallengeIndex(index),
            result,
        }
    }

    fn kill(monster_type: u32) -> PassInput {
        PassInput::MonsterKilled {
            monster: HILI,
            monster_type,
        }
    }

    fn multistage_ended(group: u32, play_index: u32) -> PassInput {
        PassInput::MultistageEnded {
            group: GroupId(group),
            play_index,
            success: true,
        }
    }

    fn finish_challenge(index: u32) -> PassCond {
        PassCond::FinishChallenge {
            index: ChallengeIndex(index),
        }
    }

    #[test]
    fn a_single_finish_challenge_condition_passes_on_success() {
        let mut pass = tracker(PassLogic::And, vec![finish_challenge(2)]);

        assert_eq!(
            pass.apply(&challenge(1, ChallengeResult::Success)),
            PassState::Pending
        );
        assert_eq!(
            pass.apply(&challenge(2, ChallengeResult::Success)),
            PassState::Passed
        );
    }

    #[test]
    fn and_logic_needs_every_condition() {
        let quest = PassCond::FinishQuest { quest: QUEST };
        let mut pass = tracker(PassLogic::And, vec![quest, finish_challenge(2)]);

        assert_eq!(
            pass.apply(&PassInput::QuestFinished(QUEST)),
            PassState::Pending
        );
        assert_eq!(
            pass.apply(&challenge(2, ChallengeResult::Success)),
            PassState::Passed
        );
    }

    #[test]
    fn or_logic_passes_on_the_first_met_condition() {
        let conds = vec![finish_challenge(1), finish_challenge(2)];
        let mut pass = tracker(PassLogic::Or, conds);

        assert_eq!(
            pass.apply(&challenge(2, ChallengeResult::Success)),
            PassState::Passed
        );
    }

    #[test]
    fn an_expired_in_time_condition_fails_the_dungeon() {
        let conds = vec![
            PassCond::FinishQuest { quest: QUEST },
            PassCond::InTime { seconds: 60 },
        ];
        let mut pass = tracker(PassLogic::And, conds);

        let failed = PassState::Failed(FailReason::TimeOut);
        assert_eq!(pass.apply(&PassInput::Elapsed { seconds: 61 }), failed);
    }

    #[test]
    fn in_time_counts_as_met_until_it_expires() {
        let conds = vec![
            PassCond::FinishQuest { quest: QUEST },
            PassCond::InTime { seconds: 60 },
        ];
        let mut pass = tracker(PassLogic::And, conds);

        assert_eq!(
            pass.apply(&PassInput::Elapsed { seconds: 60 }),
            PassState::Pending
        );
        assert_eq!(
            pass.apply(&PassInput::QuestFinished(QUEST)),
            PassState::Passed
        );
    }

    #[test]
    fn a_failed_challenge_leaves_its_condition_unmet() {
        let mut pass = tracker(PassLogic::And, vec![finish_challenge(2)]);

        assert_eq!(
            pass.apply(&challenge(2, ChallengeResult::Fail)),
            PassState::Pending
        );
        assert_eq!(pass.unmet(), [0]);
    }

    #[test]
    fn kill_monster_count_passes_at_the_exact_count() {
        let mut pass = tracker(
            PassLogic::And,
            vec![PassCond::KillMonsterCount { count: 3 }],
        );

        assert_eq!(pass.apply(&kill(1)), PassState::Pending);
        assert_eq!(pass.apply(&kill(1)), PassState::Pending);
        assert_eq!(pass.apply(&kill(1)), PassState::Passed);
    }

    #[test]
    fn kill_type_monster_counts_only_its_monster_type() {
        let cond = PassCond::KillTypeMonster {
            monster_type: BOSS,
            count: 2,
        };
        let mut pass = tracker(PassLogic::And, vec![cond]);

        assert_eq!(pass.apply(&kill(BOSS)), PassState::Pending);
        assert_eq!(pass.apply(&kill(1)), PassState::Pending);
        assert_eq!(pass.apply(&kill(BOSS)), PassState::Passed);
    }

    #[test]
    fn a_kill_monster_condition_with_a_zero_count_passes_on_the_first_kill() {
        let cond = PassCond::KillMonster {
            monster: HILI,
            count: 0,
        };
        let mut pass = tracker(PassLogic::And, vec![cond]);

        assert_eq!(pass.apply(&kill(1)), PassState::Passed);
    }

    #[test]
    fn a_rule_without_conditions_never_passes() {
        let mut pass = tracker(PassLogic::And, Vec::new());

        assert_eq!(pass.apply(&kill(1)), PassState::Pending);
        assert_eq!(
            pass.apply(&PassInput::Elapsed { seconds: 9999 }),
            PassState::Pending
        );
    }

    #[test]
    fn an_unknown_condition_blocks_and_but_not_or() {
        let unknown = PassCond::Unknown("DUNGEON_COND_NEW".to_owned());
        let mut and = tracker(PassLogic::And, vec![unknown.clone(), finish_challenge(1)]);
        let mut or = tracker(PassLogic::Or, vec![unknown, finish_challenge(1)]);

        assert_eq!(
            and.apply(&challenge(1, ChallengeResult::Success)),
            PassState::Pending
        );
        assert_eq!(
            or.apply(&challenge(1, ChallengeResult::Success)),
            PassState::Passed
        );
    }

    #[test]
    fn apply_after_a_final_state_changes_nothing() {
        let conds = vec![finish_challenge(1), PassCond::InTime { seconds: 10 }];
        let mut pass = tracker(PassLogic::And, conds);
        assert_eq!(
            pass.apply(&challenge(1, ChallengeResult::Success)),
            PassState::Passed
        );

        assert_eq!(
            pass.apply(&PassInput::Elapsed { seconds: 11 }),
            PassState::Passed
        );
        assert!(pass.unmet().is_empty());
    }

    #[test]
    fn unmet_lists_the_indices_of_unmet_conditions() {
        let conds = vec![
            finish_challenge(1),
            PassCond::FinishQuest { quest: QUEST },
            finish_challenge(3),
        ];
        let mut pass = tracker(PassLogic::And, conds);

        pass.apply(&PassInput::QuestFinished(QUEST));

        assert_eq!(pass.unmet(), [0, 2]);
    }

    #[test]
    fn the_time_limit_is_the_in_time_seconds() {
        let conds = vec![finish_challenge(1), PassCond::InTime { seconds: 480 }];

        assert_eq!(tracker(PassLogic::And, conds).time_limit(), Some(480));
        assert_eq!(tracker(PassLogic::And, Vec::new()).time_limit(), None);
    }

    #[test]
    fn a_relax_moves_the_in_time_limit() {
        let conds = vec![
            PassCond::FinishQuest { quest: QUEST },
            PassCond::InTime { seconds: 60 },
        ];
        let mut pass = tracker(PassLogic::And, conds);

        assert!(pass.relax(15));
        assert!(pass.relax(5));
        assert_eq!(pass.time_limit(), Some(80));
        let elapsed = |seconds| PassInput::Elapsed { seconds };
        assert_eq!(pass.apply(&elapsed(61)), PassState::Pending);
        let failed = PassState::Failed(FailReason::TimeOut);
        assert_eq!(pass.apply(&elapsed(81)), failed);
    }

    #[test]
    fn a_rule_without_in_time_takes_no_relax() {
        let mut pass = tracker(PassLogic::And, vec![finish_challenge(1)]);

        assert!(!pass.relax(20));
        assert_eq!(pass.time_limit(), None);
    }

    #[test]
    fn an_end_multistage_play_condition_needs_its_group_and_play_index() {
        let cond = PassCond::EndMultistagePlay {
            group: GroupId(242006031),
            play_index: 999,
            force_success: false,
        };
        let mut pass = tracker(PassLogic::And, vec![cond]);

        let other_group = pass.apply(&multistage_ended(242006001, 999));
        let other_index = pass.apply(&multistage_ended(242006031, 1));
        let ended = pass.apply(&multistage_ended(242006031, 999));

        assert_eq!(
            (other_group, other_index),
            (PassState::Pending, PassState::Pending)
        );
        assert_eq!(ended, PassState::Passed);
    }

    #[test]
    fn a_pass_row_reads_the_end_multistage_play_params() {
        let row = DungeonPassRow {
            id: 178,
            logic_type: String::new(),
            conds: vec![DungeonPassCond {
                cond_type: "DUNGEON_COND_END_MULTISTAGE_PLAY".to_owned(),
                param: vec![245000001, 999, 1],
            }],
        };

        let rule = PassRule::from_row(&row);

        let cond = PassCond::EndMultistagePlay {
            group: GroupId(245000001),
            play_index: 999,
            force_success: true,
        };
        assert_eq!(rule.conds, [cond]);
    }

    #[test]
    fn a_pass_row_drops_padding_and_reads_or() {
        let cond = |cond_type: &str, param: Vec<u32>| DungeonPassCond {
            cond_type: cond_type.to_owned(),
            param,
        };
        let row = DungeonPassRow {
            id: 13,
            logic_type: "LOGIC_OR".to_owned(),
            conds: vec![
                cond("DUNGEON_COND_KILL_MONSTER_COUNT", vec![100, 0, 0]),
                cond("DUNGEON_COND_KILL_TYPE_MONSTER", vec![2, 2, 0]),
                cond("", vec![0, 0, 0]),
            ],
        };

        let rule = PassRule::from_row(&row);

        assert_eq!(rule.logic, PassLogic::Or);
        let kill_type = PassCond::KillTypeMonster {
            monster_type: 2,
            count: 2,
        };
        assert_eq!(
            rule.conds,
            [PassCond::KillMonsterCount { count: 100 }, kill_type]
        );
    }
}
