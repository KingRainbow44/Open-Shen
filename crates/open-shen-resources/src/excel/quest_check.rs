use open_shen_types::MainQuestId;
use serde::Deserialize;

use crate::excel::quest::{LogicType, Typed, drop_padding};
use crate::table::Row;

/// `QuestCheckExcelConfigData`: a 7.2 quest check, a die against a target.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuestCheckRow {
    pub id: u32,
    pub parent_quest_id: MainQuestId,
    /// Agent reading: the total the die and the bonuses must reach (5 to 25).
    #[serde(rename = "AECAABHGOAD")]
    pub target_point: u32,
    /// Agent reading: the die's faces, 20 on every 7.2 row.
    #[serde(rename = "FLPBAICJCIB")]
    pub dice_faces: u32,
    pub bonus_list: Vec<u32>,
}

impl Row for QuestCheckRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// `QuestCheckBonusExcelConfigData`: points a check adds while the conds hold.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuestCheckBonusRow {
    pub id: u32,
    /// Agent reading: the points, the value the 7.2 check reply's handler sums per listed bonus.
    #[serde(rename = "CNBKJGKCOPK")]
    pub point: u32,
    #[serde(deserialize_with = "drop_padding")]
    pub cond_list: Vec<QuestCheckBonusCond>,
    pub logic_type: LogicType,
}

/// A bonus cond: `{"type": "QUEST_GLOBAL_VAR_EQUAL", "paramList": [1918206, 0]}`, var then value.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct QuestCheckBonusCond {
    #[serde(rename = "type")]
    pub kind: CheckBonusCondType,
    #[serde(rename = "paramList")]
    pub params: Vec<i64>,
}

/// The 7.2 client's own bonus cond enum, a global var against the second param.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CheckBonusCondType {
    QuestGlobalVarEqual,
    QuestGlobalVarGreater,
    QuestGlobalVarLess,
    #[default]
    #[serde(other)]
    None,
}

impl Typed for QuestCheckBonusCond {
    fn is_padding(&self) -> bool {
        self.kind == CheckBonusCondType::None
    }
}

impl Row for QuestCheckBonusRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_row_reads_its_parent_target_faces_and_bonuses() {
        let json = r#"{"AECAABHGOAD": 15, "FLPBAICJCIB": 20, "NIGJFDGEMKL": 3674900435,
            "bonusList": [100501], "descContentTextMapHash": 2298628059, "id": 1005,
            "parentQuestId": 19182}"#;

        let row: QuestCheckRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.key(), 1005);
        assert_eq!(row.parent_quest_id, MainQuestId(19182));
        assert_eq!((row.target_point, row.dice_faces), (15, 20));
        assert_eq!(row.bonus_list, [100501]);
    }

    #[test]
    fn a_bonus_row_reads_its_points_and_drops_its_typeless_cond() {
        let json = r#"{"CNBKJGKCOPK": 5, "EMOGMLCIEPG": 1005, "condList": [{"paramList":
            [1918206, 0], "type": "QUEST_GLOBAL_VAR_EQUAL"}, {"paramList": [0, 0]}],
            "id": 100501, "logicType": "LOGIC_OR"}"#;

        let row: QuestCheckBonusRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.key(), row.point), (100501, 5));
        assert_eq!(row.logic_type, LogicType::Or);
        assert_eq!(row.cond_list.len(), 1);

        let cond = &row.cond_list[0];
        assert_eq!(cond.kind, CheckBonusCondType::QuestGlobalVarEqual);
        assert_eq!(cond.params, [1918206, 0]);
    }
}
