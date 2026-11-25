use open_shen_types::{DropId, GroupId, QuestId, RewardId};
use serde::Deserialize;

use crate::server::daily_attendance::DailyAttendanceConfig;
use crate::server::daily_task_finish_exec::DailyTaskFinishExecRow;
use crate::server::daily_task_pool::DailyTaskPoolRow;
use crate::table::{Row, Table};

/// `DailyTaskExcelConfigData`: what official `PlayerDailyTaskComp` reads that 7.2 still ships.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DailyTaskRow {
    pub id: u32,
    pub city_id: u32,
    pub pool_id: u32,
    #[serde(rename = "type")]
    pub task_type: DailyTaskType,
    pub quest_id: QuestId,
    pub new_group_vec: Vec<GroupId>,
    pub finish_type: DailyFinishType,
    pub finish_param1: u32,
    pub finish_param2: u32,
    /// 0 on a quest task, which official's load raises to 1.
    pub finish_progress: u32,
    pub task_reward_id: u32,
}

impl DailyTaskRow {
    /// Official `rewriteDailyTaskExcelConfig`: a quest task finishes on one notify.
    pub fn finish_progress(&self) -> u32 {
        match self.task_type {
            DailyTaskType::Quest => self.finish_progress.max(1),
            DailyTaskType::Scene => self.finish_progress,
        }
    }
}

/// An absent `type` is 3.4's `DAILY_TASK_QUEST`, the enum's 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum DailyTaskType {
    #[default]
    #[serde(rename = "DAILY_TASK_QUEST")]
    Quest,
    #[serde(rename = "DAILY_TASK_SCENE")]
    Scene,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum DailyFinishType {
    #[default]
    #[serde(rename = "DAILY_FINISH_NONE")]
    None,
    #[serde(rename = "DAILY_FINISH_MONSTER_ID_NUM")]
    MonsterIdNum,
    #[serde(rename = "DAILY_FINISH_GADGET_ID_NUM")]
    GadgetIdNum,
    #[serde(rename = "DAILY_FINISH_MONSTER_CONFIG_NUM")]
    MonsterConfigNum,
    #[serde(rename = "DAILY_FINISH_GADGET_CONFIG_NUM")]
    GadgetConfigNum,
    #[serde(rename = "DAILY_FINISH_MONSTER_NUM")]
    MonsterNum,
    #[serde(rename = "DAILY_FINISH_CHEST_CONFIG")]
    ChestConfig,
    #[serde(rename = "DAILY_FINISH_GATHER")]
    Gather,
    #[serde(rename = "DAILY_FINISH_CHALLENGE")]
    Challenge,
}

/// `DailyTaskLevelExcelConfigData`; 7.2 leaves `groupReviseLevel` off the lowest band.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DailyTaskLevelRow {
    #[serde(rename = "ID")]
    pub id: u32,
    pub min_player_level: u32,
    pub max_player_level: u32,
    pub group_revise_level: u32,
    pub score_drop_id: DropId,
    pub score_preview_reward_id: RewardId,
}

/// `DailyTaskRewardExcelConfigData`: one drop per five player levels.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DailyTaskRewardRow {
    #[serde(rename = "ID")]
    pub id: u32,
    pub drop_vec: Vec<DailyTaskDrop>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DailyTaskDrop {
    pub drop_id: DropId,
    pub preview_reward_id: RewardId,
}

/// `CityTaskOpenExcelConfigData`: a city's commissions open once `quest_id` is finished.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CityTaskOpenRow {
    pub city_id: u32,
    pub quest_id: QuestId,
    /// 3.4's `backupVec`, the only list 7.2's scrambled keys leave.
    #[serde(rename = "MHICGGPGPLA")]
    pub backup_vec: Vec<u32>,
}

impl Row for DailyTaskRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for DailyTaskLevelRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for DailyTaskRewardRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for CityTaskOpenRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.city_id
    }
}

#[derive(Debug, Default)]
pub struct DailyTaskTables {
    pub tasks: Table<DailyTaskRow>,
    pub levels: Table<DailyTaskLevelRow>,
    pub rewards: Table<DailyTaskRewardRow>,
    /// In file order, which official's city checks walk.
    pub cities: Vec<CityTaskOpenRow>,
    pub attendance: DailyAttendanceConfig,
    /// The optional `Server/DailyTaskPool.json`; empty, the common pool issues nothing.
    pub pool: Table<DailyTaskPoolRow>,
    /// The optional `Server/DailyTaskFinishExec.json`; a task without a row has neither.
    pub finish_execs: Table<DailyTaskFinishExecRow>,
}

impl DailyTaskTables {
    /// Official `findTaskReward`: the drop of the player's five-level band, the last past the end.
    pub fn task_reward(&self, task: u32, level: u32) -> Option<DailyTaskDrop> {
        let row = self.tasks.get(task)?;
        self.reward_drop(row.task_reward_id, level)
    }

    /// `task_reward`'s band walk over one `DailyTaskRewardExcelConfigData` row.
    pub fn reward_drop(&self, reward: u32, level: u32) -> Option<DailyTaskDrop> {
        let drops = &self.rewards.get(reward)?.drop_vec;
        let band = (level.max(1) - 1) / 5;
        drops.get(band as usize).or(drops.last()).copied()
    }

    /// Official `findScoreConfig`: the first band holding the level, else the last row.
    pub fn score_level(&self, level: u32) -> Option<&DailyTaskLevelRow> {
        let mut rows: Vec<&DailyTaskLevelRow> = self.levels.iter().collect();
        rows.sort_by_key(|row| row.min_player_level);
        let first = rows.first()?;
        if level < first.min_player_level {
            return None;
        }
        let band = rows
            .iter()
            .find(|row| (row.min_player_level..=row.max_player_level).contains(&level));
        band.or(rows.last()).copied()
    }

    /// Official `findGroupReviseLevel`, the same band walk as `score_level`; 0 below the first.
    pub fn group_revise_level(&self, level: u32) -> u32 {
        self.score_level(level)
            .map_or(0, |row| row.group_revise_level)
    }

    pub fn city(&self, city: u32) -> Option<&CityTaskOpenRow> {
        self.cities.iter().find(|row| row.city_id == city)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables() -> DailyTaskTables {
        let task = DailyTaskRow {
            id: 10100,
            task_reward_id: 2,
            ..DailyTaskRow::default()
        };
        let drop = |id| DailyTaskDrop {
            drop_id: DropId(id),
            preview_reward_id: RewardId(id + 1),
        };
        let reward = DailyTaskRewardRow {
            id: 2,
            drop_vec: vec![drop(10), drop(20), drop(30)],
        };
        let level = |id, min, max| DailyTaskLevelRow {
            id,
            min_player_level: min,
            max_player_level: max,
            score_drop_id: DropId(id * 100),
            group_revise_level: id,
            ..DailyTaskLevelRow::default()
        };
        DailyTaskTables {
            tasks: Table::from_rows("tasks", vec![task]).unwrap(),
            levels: Table::from_rows("levels", vec![level(2, 6, 10), level(1, 1, 5)]).unwrap(),
            rewards: Table::from_rows("rewards", vec![reward]).unwrap(),
            cities: Vec::new(),
            ..DailyTaskTables::default()
        }
    }

    #[test]
    fn a_daily_task_row_reads_the_7_2_scene_shape() {
        let json = r#"{"centerPosition": "Event_10100V2", "cityId": 1, "enterDistance": 40,
            "finishProgress": 8, "finishType": "DAILY_FINISH_MONSTER_NUM", "id": 10100,
            "newGroupVec": [133003474], "oldGroupVec": [133003170], "poolId": 1001,
            "taskRewardId": 2, "type": "DAILY_TASK_SCENE"}"#;

        let row: DailyTaskRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.task_type, DailyTaskType::Scene);
        assert_eq!(row.finish_type, DailyFinishType::MonsterNum);
        assert_eq!(row.new_group_vec, [GroupId(133003474)]);
        assert_eq!((row.pool_id, row.finish_progress()), (1001, 8));
    }

    #[test]
    fn a_daily_task_row_without_a_type_is_a_quest_task_finished_by_one() {
        let row: DailyTaskRow =
            serde_json::from_str(r#"{"id": 2, "questId": 7300101, "cityId": 3}"#).unwrap();

        assert_eq!(row.task_type, DailyTaskType::Quest);
        assert_eq!(row.quest_id, QuestId(7300101));
        assert_eq!(row.finish_progress(), 1);
    }

    #[test]
    fn a_city_row_reads_the_scrambled_backup_list() {
        let json = r#"{"cityId": 1, "questId": 2003202, "MHICGGPGPLA": [10100, 10201]}"#;

        let row: CityTaskOpenRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.backup_vec, [10100, 10201]);
        assert_eq!(row.quest_id, QuestId(2003202));
    }

    #[test]
    fn the_task_reward_takes_the_five_level_band_and_the_last_past_the_end() {
        let tables = tables();

        assert_eq!(tables.task_reward(10100, 0).unwrap().drop_id, DropId(10));
        assert_eq!(tables.task_reward(10100, 5).unwrap().drop_id, DropId(10));
        assert_eq!(tables.task_reward(10100, 6).unwrap().drop_id, DropId(20));
        assert_eq!(tables.task_reward(10100, 60).unwrap().drop_id, DropId(30));
        assert!(tables.task_reward(1, 1).is_none());
    }

    #[test]
    fn a_level_row_reads_the_group_revise_level() {
        let json = r#"{"ID": 2, "groupReviseLevel": 4, "maxPlayerLevel": 10, "minPlayerLevel": 6,
            "scoreDropId": 203000200, "scorePreviewRewardId": 2002}"#;

        let row: DailyTaskLevelRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.group_revise_level, 4);
    }

    #[test]
    fn the_group_revise_level_is_the_holding_band_s_or_the_last_row_s() {
        let tables = tables();

        assert_eq!(tables.group_revise_level(0), 0);
        assert_eq!(tables.group_revise_level(3), 1);
        assert_eq!(tables.group_revise_level(10), 2);
        assert_eq!(tables.group_revise_level(40), 2);
    }

    #[test]
    fn the_score_level_is_the_holding_band_or_the_last_row() {
        let tables = tables();

        assert_eq!(tables.score_level(3).unwrap().id, 1);
        assert_eq!(tables.score_level(10).unwrap().id, 2);
        assert_eq!(tables.score_level(40).unwrap().id, 2);
        assert!(tables.score_level(0).is_none());
    }
}
