//! The gacha activity tables: its base row, robots, stages and the server-only targets.

use open_shen_types::ItemId;
use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const BASE_EXCEL: &str = "ExcelBinOutput/ActivityGachaBaseExcelConfigData.json";
const ROBOT_EXCEL: &str = "ExcelBinOutput/ActivityGachaRobotExcelConfigData.json";
const STAGE_EXCEL: &str = "ExcelBinOutput/ActivityGachaStageExcelConfigData.json";
const TARGET_OVERLAY: &str = "Server/ActivityGachaTarget.json";

/// Official `ActivityGachaTargetType`, what a target counts.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum GachaTargetType {
    #[serde(rename = "TARGET_TYPE_GATHER")]
    Gather,
    #[serde(rename = "TARGET_TYPE_ELEM")]
    Elem,
    #[serde(rename = "TARGET_TYPE_MONSTER")]
    Monster,
    #[default]
    #[serde(other)]
    Other,
}

/// Official `ActivityGachaRobot`.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum GachaRobotKind {
    #[serde(rename = "ROBOT_TYPE_NORMAL")]
    Normal,
    #[serde(rename = "ROBOT_TYPE_HIDDEN")]
    Hidden,
    #[default]
    #[serde(other)]
    Other,
}

/// Official `ActivityGachaRobotType`, the robot trait a target's `robot_num` picks.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum GachaRobotTrait {
    #[serde(rename = "ROBOT_TYPE_SHAPE")]
    Shape,
    #[serde(rename = "ROBOT_TYPE_COLOR")]
    Color,
    #[serde(rename = "ROBOT_TYPE_ACTION")]
    Action,
    #[default]
    #[serde(other)]
    Other,
}

/// `ActivityGachaBaseExcelConfigData`; scrambled names placed by value against 3.4's row.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GachaBaseRow {
    pub activity_id: u32,
    /// The widget that must sit in the quick-use slot for a target to count.
    pub material_id: ItemId,
    /// The `ACTIVITY_TRIGGER_UPDATE` key the first robot counts.
    pub task_content_id: u32,
    pub robot_limit: u32,
    #[serde(rename = "KLOCJLIDNGM")]
    pub elem_time: u32,
    #[serde(rename = "CFODDCCOLDE")]
    pub max_convert: u32,
    /// This and the next are 2 on the only row, so which key is which stays unrecovered.
    #[serde(rename = "FGCBNBHHNLE")]
    pub robot_guar_num: u32,
    #[serde(rename = "MLIEJDOHNDA")]
    pub robot_hidden_first_guar_num: u32,
    #[serde(rename = "KEILFAOGLGA")]
    pub robot_hidden_guar_num: u32,
    /// Percent of rolls that take the hidden robot.
    #[serde(rename = "DBEPDIOFMEB")]
    pub robot_hidden_guar_rate: u32,
}

impl Row for GachaBaseRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

/// `ActivityGachaRobotExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GachaRobotRow {
    pub robot_id: u32,
    #[serde(rename = "type")]
    pub kind: GachaRobotKind,
    pub shape_list: Vec<u32>,
    pub color_list: Vec<u32>,
    pub action_list: Vec<u32>,
    pub furniture_id: ItemId,
}

impl Row for GachaRobotRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.robot_id
    }
}

/// `ActivityGachaStageExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GachaStageRow {
    pub stage_id: u32,
    pub next_stage_id: u32,
    #[serde(rename = "type")]
    pub target_type: GachaTargetType,
    pub group_id_list: Vec<u32>,
    /// Each group's need, by index.
    pub group_num_list: Vec<u32>,
    /// Each group's `ACTIVITY_TRIGGER_UPDATE` key, read on a tech stage only.
    pub task_content_list: Vec<u32>,
    pub is_tech: bool,
    pub is_need_finish: bool,
}

impl Row for GachaStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.stage_id
    }
}

/// `Server/ActivityGachaTarget.json`: official 3.4's server-only `ActivityGachaTargetData`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GachaTargetRow {
    /// A gathered item, an element type or a monster id, by `target_type`.
    pub target_id: u32,
    pub id: u32,
    #[serde(rename = "type")]
    pub target_type: GachaTargetType,
    pub group_id_list: Vec<u32>,
    #[serde(rename = "robotType")]
    pub robot_trait: GachaRobotTrait,
    /// The trait value this target weighs for.
    pub robot_num: u32,
    pub weight: u32,
    /// Progress per counted action.
    pub scale: u32,
}

impl Row for GachaTargetRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.target_id
    }
}

/// Official `getTargetInfo`'s `TargetInfo`: where a target counts in a stage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GachaTargetInfo {
    pub group_id: u32,
    pub need: u32,
    /// The group's index in the stage, the sub stage it counts in.
    pub index: u32,
    pub group_count: u32,
    /// The group's task content on a tech stage, else 0.
    pub task_content: u32,
}

#[derive(Debug, Default)]
pub struct GachaActivityTables {
    pub bases: Table<GachaBaseRow>,
    pub robots: Table<GachaRobotRow>,
    pub stages: Table<GachaStageRow>,
    /// Empty when the pack has no `Server/ActivityGachaTarget.json`.
    pub targets: Table<GachaTargetRow>,
}

impl GachaActivityTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            bases: super::activity::table(pack, BASE_EXCEL, errors),
            robots: super::activity::table(pack, ROBOT_EXCEL, errors),
            stages: super::activity::table(pack, STAGE_EXCEL, errors),
            targets: super::activity::table(pack, TARGET_OVERLAY, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 4] {
        [
            self.bases.len(),
            self.robots.len(),
            self.stages.len(),
            self.targets.len(),
        ]
    }

    /// Official `getTargetInfo`: the stage's first group whose targets hold `target_id`.
    pub fn target_info(&self, stage_id: u32, target_id: u32) -> Option<GachaTargetInfo> {
        let stage = self.stages.get(stage_id)?;
        let target = self.targets.get(target_id)?;
        let index = stage
            .group_id_list
            .iter()
            .position(|group| target.group_id_list.contains(group))?;
        let need = *stage.group_num_list.get(index)?;
        let task_content = if stage.is_tech {
            *stage.task_content_list.get(index)?
        } else {
            0
        };

        Some(GachaTargetInfo {
            group_id: stage.group_id_list[index],
            need,
            index: u32::try_from(index).ok()?,
            group_count: u32::try_from(stage.group_id_list.len()).ok()?,
            task_content,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<R: Row + for<'de> Deserialize<'de>>(json: &str) -> Table<R> {
        Table::from_rows("test", serde_json::from_str(json).unwrap()).unwrap()
    }

    fn tables() -> GachaActivityTables {
        GachaActivityTables {
            bases: rows(
                r#"[{"CFODDCCOLDE": 4, "DBEPDIOFMEB": 5, "DBOIINPDDCN": 6, "FGCBNBHHNLE": 2,
                    "KEILFAOGLGA": 3, "KLOCJLIDNGM": 1, "MLIEJDOHNDA": 2, "activityId": 5080,
                    "exchangeTipsCond": 5080030, "materialId": 220052, "questList": [72694],
                    "reminderId": 167, "robotLimit": 20, "taskContentId": 401,
                    "watcherList": [1508011]}]"#,
            ),
            robots: rows(
                r#"[{"actionList": [1, 2, 3], "animatorID": 201, "colorList": [4],
                    "furnitureId": 364619, "materialId": 101876, "playInterval": 10,
                    "robotId": 10, "shapeList": [1], "type": "ROBOT_TYPE_HIDDEN"}]"#,
            ),
            stages: rows(
                r#"[{"condID": 5080001, "groupIdList": [101, 102, 103], "groupNumList": [3, 3, 6],
                    "isTech": true, "nextStageId": 2, "openQuestID": 7269401, "stageId": 1,
                    "taskContentList": [101, 102, 103], "type": "TARGET_TYPE_GATHER",
                    "watcherID": 1508001},
                   {"groupIdList": [110], "groupNumList": [5], "nextStageId": 5, "stageId": 4,
                    "type": "TARGET_TYPE_GATHER"}]"#,
            ),
            targets: rows(
                r#"[{"targetId": 101001, "id": 1101, "type": "TARGET_TYPE_GATHER",
                    "groupIdList": [101, 110], "robotType": "ROBOT_TYPE_SHAPE", "robotNum": 2,
                    "weight": 100, "scale": 1},
                   {"targetId": 100001, "id": 1301, "type": "TARGET_TYPE_GATHER",
                    "groupIdList": [103, 110], "robotType": "ROBOT_TYPE_SHAPE", "robotNum": 1,
                    "weight": 100, "scale": 1}]"#,
            ),
        }
    }

    #[test]
    fn the_gacha_activity_rows_read_their_7_2_and_server_shapes() {
        let tables = tables();

        let base = tables.bases.get(5080).unwrap();
        assert_eq!(base.material_id, ItemId(220_052));
        assert_eq!(base.task_content_id, 401);
        assert_eq!(base.robot_limit, 20);
        assert_eq!(base.elem_time, 1);
        assert_eq!(base.max_convert, 4);
        assert_eq!(base.robot_guar_num, 2);
        assert_eq!(base.robot_hidden_first_guar_num, 2);
        assert_eq!(base.robot_hidden_guar_num, 3);
        assert_eq!(base.robot_hidden_guar_rate, 5);
        let robot = tables.robots.get(10).unwrap();
        assert_eq!(robot.kind, GachaRobotKind::Hidden);
        assert_eq!(robot.action_list, [1, 2, 3]);
        assert_eq!(robot.furniture_id, ItemId(364_619));
        let stage = tables.stages.get(1).unwrap();
        assert_eq!(stage.target_type, GachaTargetType::Gather);
        assert!(stage.is_tech && !stage.is_need_finish);
        assert_eq!(stage.task_content_list, [101, 102, 103]);
        let target = tables.targets.get(101_001).unwrap();
        assert_eq!(target.robot_trait, GachaRobotTrait::Shape);
        assert_eq!((target.robot_num, target.weight, target.scale), (2, 100, 1));
    }

    #[test]
    fn a_target_is_found_in_the_first_stage_group_holding_it() {
        let tables = tables();

        let gathered = tables.target_info(1, 100_001);
        let later = tables.target_info(4, 101_001);

        let expected = GachaTargetInfo {
            group_id: 103,
            need: 6,
            index: 2,
            group_count: 3,
            task_content: 103,
        };
        assert_eq!(gathered, Some(expected));
        let untasked = GachaTargetInfo {
            group_id: 110,
            need: 5,
            index: 0,
            group_count: 1,
            task_content: 0,
        };
        assert_eq!(later, Some(untasked));
        assert_eq!(tables.target_info(2, 101_001), None);
        assert_eq!(tables.target_info(1, 999), None);
    }
}
