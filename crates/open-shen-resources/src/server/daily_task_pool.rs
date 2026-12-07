use serde::Deserialize;

use crate::error::PackError;
use crate::excel::quest::LogicType;
use crate::json::{Presence, read_rows};
use crate::pack::PackDir;
use crate::table::{Row, Table};

pub(crate) const DAILY_TASK_POOL_OVERLAY: &str = "Server/DailyTaskPool.json";

/// The 3.4 `DailyTaskExcelConfigData` columns 7.2 strips, which the common pool draws by.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct DailyTaskPoolRow {
    pub id: u32,
    pub weight: u32,
    pub tag_vec: Vec<DailyTaskTag>,
    pub related_tag: u32,
    /// 3.4 spells it `statisfied`.
    #[serde(rename = "statisfiedCondComb")]
    pub satisfied_cond_comb: LogicType,
    #[serde(rename = "statisfiedCond")]
    pub satisfied_cond: Vec<DailyTaskSatisfiedCond>,
}

/// 3.4's `DailyTaskTagType`.
///
/// A zero value is no tag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DailyTaskTag {
    pub value: u32,
}

/// 3.4's `DailyTaskStatisfiedCond`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DailyTaskSatisfiedCond {
    #[serde(rename = "type")]
    pub cond_type: DailyTaskConditionType,
    pub param1: u32,
    pub param2: u32,
    pub param3: u32,
}

/// 3.4's `ConditionType`, as `isDailyTaskSatisfiedCondition` reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum DailyTaskConditionType {
    #[default]
    #[serde(rename = "CONDITION_NONE")]
    None,
    #[serde(rename = "CONDITION_QUEST")]
    Quest,
    #[serde(rename = "CONDITION_PLAYER_LEVEL")]
    PlayerLevel,
    #[serde(rename = "CONDITION_PLAYER_LEVEL_GT_EQ")]
    PlayerLevelGtEq,
    #[serde(rename = "CONDITION_PLAYER_LEVEL_LT")]
    PlayerLevelLt,
    #[serde(rename = "CONDITION_VAR_EQ")]
    VarEq,
    #[serde(rename = "CONDITION_VAR_NE")]
    VarNe,
    #[serde(rename = "CONDITION_VAR_GT")]
    VarGt,
    #[serde(rename = "CONDITION_VAR_LT")]
    VarLt,
    #[serde(rename = "CONDITION_UNLOCK_POINT")]
    UnlockPoint,
    #[serde(rename = "CONDITION_SPECIFIC_ACTIVITY_OPEN")]
    SpecificActivityOpen,
    #[serde(rename = "CONDITION_ACTIVITY_TYPE_OPEN")]
    ActivityTypeOpen,
    #[serde(rename = "CONDITION_QUEST_GLOBAL_VAR_EQUAL")]
    QuestGlobalVarEqual,
    #[serde(rename = "CONDITION_QUEST_GLOBAL_VAR_GREATER")]
    QuestGlobalVarGreater,
    #[serde(rename = "CONDITION_QUEST_GLOBAL_VAR_LESS")]
    QuestGlobalVarLess,
    #[serde(rename = "CONDITION_FINISH_ACHIEVEMENT")]
    FinishAchievement,
}

impl Row for DailyTaskPoolRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// An absent file is an empty pool.
///
/// A present one must parse with unique ids.
pub(crate) fn read_pool(pack: &PackDir) -> Result<Table<DailyTaskPoolRow>, PackError> {
    let rows = read_rows(pack, DAILY_TASK_POOL_OVERLAY, Presence::Optional)?;
    Table::from_rows(DAILY_TASK_POOL_OVERLAY, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pool_row_reads_the_3_4_columns() {
        let json = r#"{"id": 10100, "weight": 30, "tagVec": [{"value": 3}, {}, {"value": 7}],
            "relatedTag": 2, "statisfiedCondComb": "LOGIC_AND", "statisfiedCond": [
            {"type": "CONDITION_PLAYER_LEVEL_GT_EQ", "param1": 20},
            {"type": "CONDITION_QUEST", "param1": 35104}]}"#;

        let row: DailyTaskPoolRow = serde_json::from_str(json).unwrap();

        let tags: Vec<u32> = row.tag_vec.iter().map(|tag| tag.value).collect();

        assert_eq!((row.id, row.weight, row.related_tag), (10100, 30, 2));
        assert_eq!(tags, [3, 0, 7]);
        assert_eq!(row.satisfied_cond_comb, LogicType::And);

        let level = DailyTaskSatisfiedCond {
            cond_type: DailyTaskConditionType::PlayerLevelGtEq,
            param1: 20,
            ..DailyTaskSatisfiedCond::default()
        };

        assert_eq!(row.satisfied_cond[0], level);
        assert_eq!(
            row.satisfied_cond[1].cond_type,
            DailyTaskConditionType::Quest
        );
    }

    #[test]
    fn a_row_with_only_an_id_and_a_weight_has_no_tags_and_no_conds() {
        let row: DailyTaskPoolRow = serde_json::from_str(r#"{"id": 2, "weight": 5}"#).unwrap();

        assert!(row.tag_vec.is_empty() && row.satisfied_cond.is_empty());
        assert_eq!(row.satisfied_cond_comb, LogicType::None);
    }

    #[test]
    fn an_unknown_column_is_refused() {
        let parsed = serde_json::from_str::<DailyTaskPoolRow>(r#"{"id": 2, "poolId": 1001}"#);

        assert!(parsed.is_err());
    }
}
