//! The trial avatar activity's schedules and the trial dungeon of each index.

use open_shen_types::{DungeonId, RewardId};
use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const SCHEDULE_EXCEL: &str = "ExcelBinOutput/TrialAvatarActivityExcelConfigData.json";
const DATA_EXCEL: &str = "ExcelBinOutput/TrialAvatarActivityDataExcelConfigData.json";

/// `TrialAvatarActivityExcelConfigData`, one per schedule; 7.2 spells its keys in PascalCase.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct TrialAvatarActivityRow {
    pub schedule_id: u32,
    /// `TrialAvatarActivityDataExcelConfigData` indexes, 0 padding the unused places.
    pub avatar_index_id_list: Vec<u32>,
    /// The reward of the index at the same place.
    pub reward_id_list: Vec<RewardId>,
}

impl Row for TrialAvatarActivityRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.schedule_id
    }
}

/// `TrialAvatarActivityDataExcelConfigData`, one trial dungeon and the team it lends.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrialAvatarActivityDataRow {
    pub trial_avatar_index_id: u32,
    pub dungeon_id: DungeonId,
    /// The `TrialAvatarExcelConfigData` id the dungeon opens on.
    pub trial_avatar_id: u32,
    /// `"1022,1123,1076,1032"`: `TrialAvatarExcelConfigData` ids.
    pub battle_avatars_list: String,
}

impl Row for TrialAvatarActivityDataRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.trial_avatar_index_id
    }
}

impl TrialAvatarActivityDataRow {
    /// The lent trial ids in row order; `None` when one does not parse.
    pub fn battle_avatars(&self) -> Option<Vec<u32>> {
        let ids = self.battle_avatars_list.split(',');
        ids.map(|id| id.trim().parse().ok()).collect()
    }
}

#[derive(Debug, Default)]
pub struct TrialAvatarActivityTables {
    pub schedules: Table<TrialAvatarActivityRow>,
    pub trials: Table<TrialAvatarActivityDataRow>,
}

impl TrialAvatarActivityTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            schedules: super::activity::table(pack, SCHEDULE_EXCEL, errors),
            trials: super::activity::table(pack, DATA_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 2] {
        [self.schedules.len(), self.trials.len()]
    }

    /// Official `schedule_trial_reward_map`: the reward at the index's first nonzero place.
    pub fn reward(&self, schedule_id: u32, index: u32) -> Option<RewardId> {
        if index == 0 {
            return None;
        }
        let schedule = self.schedules.get(schedule_id)?;
        let place = schedule
            .avatar_index_id_list
            .iter()
            .position(|&id| id == index)?;

        schedule.reward_id_list.get(place).copied()
    }

    /// Official `dungeon_to_trial_map`: the index whose trial runs in `dungeon`.
    pub fn index_of_dungeon(&self, dungeon: DungeonId) -> Option<u32> {
        let mut trials = self.trials.iter();
        let trial = trials.find(|row| row.dungeon_id == dungeon)?;

        Some(trial.trial_avatar_index_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables() -> TrialAvatarActivityTables {
        let schedule = r#"{"AvatarIndexIdList": [4, 5, 4, 6, 0], "RewardIdList": [480001,
            480002, 480009, 0, 0], "ScheduleId": 5002002}"#;
        let schedule: TrialAvatarActivityRow = serde_json::from_str(schedule).unwrap();
        let trial = |index, dungeon| TrialAvatarActivityDataRow {
            trial_avatar_index_id: index,
            dungeon_id: DungeonId(dungeon),
            ..TrialAvatarActivityDataRow::default()
        };
        let trials = vec![trial(4, 6004), trial(5, 6005)];

        TrialAvatarActivityTables {
            schedules: Table::from_rows("schedules", vec![schedule]).unwrap(),
            trials: Table::from_rows("trials", trials).unwrap(),
        }
    }

    #[test]
    fn the_trial_avatar_tables_map_rewards_and_dungeons_to_indexes() {
        let tables = tables();

        assert_eq!(tables.reward(5_002_002, 4), Some(RewardId(480_001)));
        assert_eq!(tables.reward(5_002_002, 5), Some(RewardId(480_002)));
        assert_eq!(tables.reward(5_002_002, 6), Some(RewardId(0)));
        assert_eq!(tables.reward(5_002_002, 0), None);
        assert_eq!(tables.reward(5_002_002, 7), None);
        assert_eq!(tables.reward(5_002_001, 4), None);
        assert_eq!(tables.index_of_dungeon(DungeonId(6005)), Some(5));
        assert_eq!(tables.index_of_dungeon(DungeonId(6006)), None);
    }

    #[test]
    fn a_trial_row_reads_its_dungeon_and_battle_avatars() {
        let json = r#"{"KFCPCGALFHD": 1002202, "battleAvatarsList": "1022,1123,1076,1032",
            "dungeonId": 6131, "firstPassReward": 480001, "id": 51001, "trialAvatarId": 1022,
            "trialAvatarIndexId": 1}"#;

        let row: TrialAvatarActivityDataRow = serde_json::from_str(json).unwrap();
        let broken = TrialAvatarActivityDataRow {
            battle_avatars_list: "1022,x".to_owned(),
            ..row.clone()
        };

        assert_eq!(
            (row.key(), row.dungeon_id, row.trial_avatar_id),
            (1, DungeonId(6131), 1022)
        );
        assert_eq!(row.battle_avatars(), Some(vec![1022, 1123, 1076, 1032]));
        assert_eq!(broken.battle_avatars(), None);
    }
}
