//! The Stellar Reunion tables official 3.4 reads, which the 7.2 client still ships, and V2's.

use open_shen_types::RewardId;
use serde::Deserialize;

use crate::error::PackError;
use crate::excel::watcher::TriggerConfig;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const SCHEDULE_EXCEL: &str = "ExcelBinOutput/ReunionScheduleExcelConfigData.json";
const SIGN_IN_EXCEL: &str = "ExcelBinOutput/ReunionSignInExcelConfigData.json";
const MISSION_EXCEL: &str = "ExcelBinOutput/ReunionMissionExcelConfigData.json";
const WATCHER_EXCEL: &str = "ExcelBinOutput/ReunionWatcherExcelConfigData.json";
const PRIVILEGE_EXCEL: &str = "ExcelBinOutput/ReunionPrivilegeExcelConfigData.json";
const V2_SCHEDULE_EXCEL: &str = "ExcelBinOutput/ReunionV2ScheduleExcelConfigData.json";
const V2_WATCHER_EXCEL: &str = "ExcelBinOutput/ReunionV2WatcherExcelConfigData.json";

/// `ReunionScheduleExcelConfigData`; official activates only while exactly one row exists.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReunionScheduleRow {
    pub id: u32,
    pub activate_level: u32,
    pub first_gift_reward_id: u32,
    /// The `ReunionSignInExcelConfigData` group.
    pub daily_sign_in_id: u32,
    pub reunion_mission_id: u32,
    pub reunion_privilege_id: u32,
}

impl Row for ReunionScheduleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// One day of a sign-in group, keyed by group and 1-based day.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReunionSignInRow {
    pub id: u32,
    pub day_index: u32,
    pub reward_id: Vec<RewardId>,
}

impl Row for ReunionSignInRow {
    type Key = (u32, u32);

    fn key(&self) -> (u32, u32) {
        (self.id, self.day_index)
    }
}

/// The score breakpoints: index `i` pays `finish_reward_id_list[i]` at `target_score_list[i]`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReunionMissionRow {
    pub id: u32,
    pub watcher_group_id: u32,
    pub target_score_list: Vec<u32>,
    pub finish_reward_id_list: Vec<RewardId>,
}

impl Row for ReunionMissionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReunionWatcherRow {
    pub id: u32,
    pub watcher_group_id: u32,
    pub trigger_config: TriggerConfig,
    pub progress: u32,
    pub reward_id: RewardId,
    pub score: u32,
    /// Days after the activation day; 0 is claimable at once.
    pub reward_unlock_day: u32,
    /// `"10,61"`: levels 10 to 60; several ranges are `;` separated, empty matches any level.
    pub activate_level_range: String,
    pub is_disuse: bool,
}

impl Row for ReunionWatcherRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// One privilege kind: `REUNION_PRIVILEGE_TYPE_DUNGEON` or `_BLOSSOM` and its `;` sub types.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReunionPrivilegeKindRow {
    #[serde(rename = "type")]
    pub kind: String,
    pub sub_type: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReunionPrivilegeRow {
    pub id: u32,
    pub privilege_type: Vec<ReunionPrivilegeKindRow>,
    pub total_num: u32,
    /// Official `daily_num`; 7.2 obfuscates the column.
    #[serde(rename = "FCCFLHEPDOE")]
    pub daily_num: u32,
}

impl Row for ReunionPrivilegeRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ReunionV2ScheduleExcelConfigData`; only the watcher group column is read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReunionV2ScheduleRow {
    pub id: u32,
    /// Agent reading: the same scrambled key as the V2 watcher rows' group.
    #[serde(rename = "EHALPDHMKBF")]
    pub watcher_group_id: u32,
}

impl Row for ReunionV2ScheduleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// The 7.2 locale, quest, avatar and Beyond goals; no level range or score, unlike the 3.4 rows.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct ReunionV2WatcherRow {
    pub id: u32,
    /// Agent reading: 10001 or 10002 on every row, and the V2 schedule names one of them.
    #[serde(rename = "EHALPDHMKBF")]
    pub watcher_group_id: u32,
    /// `REUNION_V2_WATCHER_TYPE_AREA`, `_QUEST`, `_AVATAR` or `_BEYOND`: the page tab.
    #[serde(rename = "MMOJIPMIFBJ")]
    pub watcher_type: String,
    pub desc_text_map_hash: u32,
    pub trigger_config: TriggerConfig,
    pub progress: u32,
    pub reward_id: RewardId,
}

impl Row for ReunionV2WatcherRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Every table is optional; a pack without them never activates a reunion.
#[derive(Debug, Default)]
pub struct ReunionTables {
    pub schedules: Table<ReunionScheduleRow>,
    pub sign_ins: Table<ReunionSignInRow>,
    pub missions: Table<ReunionMissionRow>,
    pub watchers: Table<ReunionWatcherRow>,
    pub privileges: Table<ReunionPrivilegeRow>,
    pub v2_schedules: Table<ReunionV2ScheduleRow>,
    pub v2_watchers: Table<ReunionV2WatcherRow>,
}

impl ReunionTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            schedules: super::activity::table(pack, SCHEDULE_EXCEL, errors),
            sign_ins: super::activity::table(pack, SIGN_IN_EXCEL, errors),
            missions: super::activity::table(pack, MISSION_EXCEL, errors),
            watchers: super::activity::table(pack, WATCHER_EXCEL, errors),
            privileges: super::activity::table(pack, PRIVILEGE_EXCEL, errors),
            v2_schedules: super::activity::table(pack, V2_SCHEDULE_EXCEL, errors),
            v2_watchers: super::activity::table(pack, V2_WATCHER_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 7] {
        [
            self.schedules.len(),
            self.sign_ins.len(),
            self.missions.len(),
            self.watchers.len(),
            self.privileges.len(),
            self.v2_schedules.len(),
            self.v2_watchers.len(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_7_2_privilege_row_reads_its_obfuscated_daily_count() {
        let json = r#"{"FCCFLHEPDOE": 3, "id": 1, "privilegeType": [
            {"subType": "DUNGEON_DAILY_FIGHT", "type": "REUNION_PRIVILEGE_TYPE_DUNGEON"},
            {"subType": "BLOSSOM_REFRESH_SCOIN;BLOSSOM_REFRESH_EXP",
             "type": "REUNION_PRIVILEGE_TYPE_BLOSSOM"}], "totalNum": 21}"#;

        let row: ReunionPrivilegeRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.total_num, row.daily_num), (21, 3));
        assert_eq!(row.privilege_type[1].kind, "REUNION_PRIVILEGE_TYPE_BLOSSOM");
    }

    #[test]
    fn a_7_2_v2_schedule_row_reads_its_watcher_group() {
        let json = r#"{"BNOIICKBNLJ": 2, "EHALPDHMKBF": 10002, "FPPOPKMBDGK": [15, 16, 17],
            "JFOMMAOCHDP": 10, "MJIIOCBMNCH": 10001, "OEMFLJFGMHL": true, "id": 1}"#;

        let row: ReunionV2ScheduleRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.watcher_group_id), (1, 10002));
    }

    #[test]
    fn a_7_2_v2_watcher_row_reads_its_group_trigger_and_reward() {
        let json = r#"{"EHALPDHMKBF": 10002, "MMOJIPMIFBJ": "REUNION_V2_WATCHER_TYPE_AREA",
            "descTextMapHash": 905644890, "id": 53047, "progress": 1, "rewardId": 3006526,
            "triggerConfig": {"paramList": ["3", "33,34,35", "10"],
            "triggerType": "TRIGGER_LEVEL1_AREA_EXPLORE_PERCENT"}}"#;

        let row: ReunionV2WatcherRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.id, row.watcher_group_id, row.progress),
            (53047, 10002, 1)
        );
        assert_eq!(row.watcher_type, "REUNION_V2_WATCHER_TYPE_AREA");
        assert_eq!(row.reward_id, RewardId(3_006_526));
        assert_eq!(&*row.trigger_config.params[1], "33,34,35");
    }

    #[test]
    fn a_v2_watcher_row_with_an_unknown_column_is_refused() {
        let json = r#"{"id": 53047, "progress": 1, "NEWCOLUMNXX": 1}"#;

        assert!(serde_json::from_str::<ReunionV2WatcherRow>(json).is_err());
    }

    #[test]
    fn a_7_2_watcher_row_reads_its_group_score_and_unlock_day() {
        let json = r#"{"activateLevelRange": "50,61", "id": 52186, "progress": 720,
            "rewardId": 3006441, "rewardUnlockDay": 3, "score": 40,
            "triggerConfig": {"paramList": ["106", ""], "triggerType": "TRIGGER_COST_MATERIAL"},
            "watcherGroupId": 1005}"#;

        let row: ReunionWatcherRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.watcher_group_id, 1005);
        assert_eq!((row.score, row.reward_unlock_day), (40, 3));
        assert_eq!(row.reward_id, RewardId(3_006_441));
        assert_eq!(row.activate_level_range, "50,61");
    }
}
