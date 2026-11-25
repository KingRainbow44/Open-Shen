use serde::Deserialize;

use crate::error::PackError;
use crate::json::{Presence, read_rows};
use crate::pack::PackDir;
use crate::table::{Row, Table};

pub(crate) const DAILY_TASK_FINISH_EXEC_OVERLAY: &str = "Server/DailyTaskFinishExec.json";

/// The 3.4 `DailyTaskExcelConfigData` finish actions and quest cycle count 7.2 strips.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct DailyTaskFinishExecRow {
    pub id: u32,
    /// Official `task_cycle_refresh_times`: finishes before a quest task leaves the common pool.
    pub cycle_count: u32,
    pub finish_exec: Vec<DailyTaskAction>,
}

/// 3.4's `DailyTaskAction`; a param list shorter than three reads 0 past its end.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct DailyTaskAction {
    pub cond_type: DailyTaskCondType,
    pub cond_param: Vec<i32>,
    #[serde(rename = "type")]
    pub action_type: DailyTaskActionType,
    pub param: Vec<i32>,
}

impl DailyTaskAction {
    pub fn cond_param(&self, index: usize) -> i32 {
        self.cond_param.get(index).copied().unwrap_or(0)
    }

    pub fn param(&self, index: usize) -> i32 {
        self.param.get(index).copied().unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum DailyTaskCondType {
    #[default]
    #[serde(rename = "DAILY_TASK_COND_NONE")]
    None,
    #[serde(rename = "DAILY_TASK_COND_VAR_EQ")]
    VarEq,
    #[serde(rename = "DAILY_TASK_COND_VAR_NE")]
    VarNe,
    #[serde(rename = "DAILY_TASK_COND_VAR_GT")]
    VarGt,
    #[serde(rename = "DAILY_TASK_COND_VAR_LT")]
    VarLt,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum DailyTaskActionType {
    #[default]
    #[serde(rename = "DAILY_TASK_ACTION_NONE")]
    None,
    /// Task, index, value.
    #[serde(rename = "DAILY_TASK_ACTION_SET_VAR")]
    SetVar,
    /// Task, index.
    #[serde(rename = "DAILY_TASK_ACTION_INC_VAR")]
    IncVar,
    #[serde(rename = "DAILY_TASK_ACTION_DEC_VAR")]
    DecVar,
    /// Task.
    #[serde(rename = "DAILY_TASK_ACTION_ADD_SURE_POOL")]
    AddSurePool,
    /// Task, then the refreshes to skip before the pool it joins.
    #[serde(rename = "DAILY_TASK_ACTION_ADD_POSSIBLE_POOL")]
    AddPossiblePool,
}

impl Row for DailyTaskFinishExecRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// An absent file is no finish actions and no cycle limits; a present one must parse.
pub(crate) fn read_finish_execs(
    pack: &PackDir,
) -> Result<Table<DailyTaskFinishExecRow>, PackError> {
    let rows = read_rows(pack, DAILY_TASK_FINISH_EXEC_OVERLAY, Presence::Optional)?;
    Table::from_rows(DAILY_TASK_FINISH_EXEC_OVERLAY, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finish_exec_row_reads_its_actions_and_cycle_count() {
        let json = r#"{"id": 20700, "cycleCount": 3, "finishExec": [
            {"condType": "DAILY_TASK_COND_NONE", "condParam": [],
             "type": "DAILY_TASK_ACTION_INC_VAR", "param": [20700, 2]},
            {"condType": "DAILY_TASK_COND_VAR_GT", "condParam": [20700, 2, 2],
             "type": "DAILY_TASK_ACTION_ADD_POSSIBLE_POOL", "param": [23300, 3]}]}"#;

        let row: DailyTaskFinishExecRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.cycle_count), (20700, 3));
        let [inc, add] = &row.finish_exec[..] else {
            panic!("two actions");
        };
        assert_eq!(inc.action_type, DailyTaskActionType::IncVar);
        assert_eq!((inc.param(0), inc.param(1), inc.param(2)), (20700, 2, 0));
        assert_eq!(inc.cond_type, DailyTaskCondType::None);
        assert_eq!(add.action_type, DailyTaskActionType::AddPossiblePool);
        assert_eq!(add.cond_type, DailyTaskCondType::VarGt);
        let cond = (add.cond_param(0), add.cond_param(1), add.cond_param(2));
        assert_eq!(cond, (20700, 2, 2));
    }

    #[test]
    fn a_row_without_finish_execs_reads_none() {
        let row: DailyTaskFinishExecRow =
            serde_json::from_str(r#"{"id": 20100, "cycleCount": 1}"#).unwrap();

        assert!(row.finish_exec.is_empty());
    }

    #[test]
    fn an_unknown_action_type_is_refused() {
        let json = r#"{"id": 1, "finishExec": [{"type": "DAILY_TASK_ACTION_GRANT"}]}"#;

        assert!(serde_json::from_str::<DailyTaskFinishExecRow>(json).is_err());
    }
}
