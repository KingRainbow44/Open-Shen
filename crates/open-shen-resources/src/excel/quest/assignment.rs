//! Tables of the Secret Tsarist Assignments, the quests a player gets one of each week.

use open_shen_types::QuestId;
use serde::Deserialize;

use crate::table::{Row, Table};

/// `ReputationSnezQuestExcelConfigData`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AssignmentRow {
    #[serde(alias = "BIICLMGJBMM")]
    pub id: u32,
    pub start_quest_id: QuestId,
}

/// `ReputationSnezStageExcelConfigData`: a part of the assignments, one after the other.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AssignmentStageRow {
    pub stage_id: u32,
    #[serde(alias = "GBILDLILPCP")]
    pub assignments: Vec<u32>,
    /// The quest global var that opens it, 0 for a part open from the start.
    #[serde(alias = "KNPDPPKKFMO")]
    pub open_var: u32,
}

/// `ReputationSnezOverallExcelConfigData`, one value per row.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct AssignmentConstRow {
    #[serde(rename = "type")]
    kind: String,
    param_list: Vec<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct AssignmentRules {
    /// The quest global vars that say the Tsaritsa's envoy left, and that she is back.
    pub leave_var: u32,
    pub back_var: u32,
    /// The refresh policy that brings the next assignment.
    pub refresh_id: u32,
}

impl AssignmentRules {
    /// A missing or unreadable value stays 0.
    pub(crate) fn from_rows(rows: &[AssignmentConstRow]) -> Self {
        let value = |kind: &str| {
            let row = rows.iter().find(|row| row.kind == kind);
            row.and_then(|row| row.param_list.first()?.parse().ok())
                .unwrap_or_default()
        };

        Self {
            leave_var: value("SNEZ_LEAVE_QUEST_GLOBAL_VAR"),
            back_var: value("SNEZ_BACK_QUEST_GLOBAL_VAR"),
            refresh_id: value("SNEZ_QUEST_REFRESH_ID"),
        }
    }
}

/// Empty in a pack older than Snezhnaya.
#[derive(Debug, Default)]
pub struct AssignmentTables {
    pub quests: Table<AssignmentRow>,
    pub stages: Table<AssignmentStageRow>,
    pub rules: AssignmentRules,
}

impl Row for AssignmentRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for AssignmentStageRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.stage_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_assignment_and_its_part_read_their_tables() {
        let row = r#"{"BIICLMGJBMM": 117, "rewardId": 177689, "startQuestId": 7768901}"#;
        let stage = r#"{"GBILDLILPCP": [117, 118], "KNPDPPKKFMO": 703701, "rewardId": 33658,
            "stageId": 3}"#;
        let row: AssignmentRow = serde_json::from_str(row).unwrap();
        let stage: AssignmentStageRow = serde_json::from_str(stage).unwrap();

        assert_eq!((row.id, row.start_quest_id), (117, QuestId(7768901)));
        assert_eq!((stage.stage_id, stage.open_var), (3, 703701));
        assert_eq!(stage.assignments, [117, 118]);
    }

    #[test]
    fn the_rules_read_their_values_by_name() {
        let rows = r#"[{"paramList": ["7021"], "type": "SNEZ_TPS_OPEN_STATE"},
            {"paramList": ["703301"], "type": "SNEZ_LEAVE_QUEST_GLOBAL_VAR"},
            {"paramList": ["703702"], "type": "SNEZ_BACK_QUEST_GLOBAL_VAR"},
            {"paramList": ["200006"], "type": "SNEZ_QUEST_REFRESH_ID"}]"#;
        let rows: Vec<AssignmentConstRow> = serde_json::from_str(rows).unwrap();

        let rules = AssignmentRules::from_rows(&rows);

        assert_eq!((rules.leave_var, rules.back_var), (703301, 703702));
        assert_eq!(rules.refresh_id, 200006);
    }
}
