//! The Stellar Reunion tables 3.4 reads, which the 7.2 client still ships, and V2's.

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
const V2_GIFT_WATCHER_EXCEL: &str = "ExcelBinOutput/ReunionV2WPWatcherExcelConfigData.json";
const V2_GIFT_REWARD_EXCEL: &str = "ExcelBinOutput/ReunionV2WPRewardExcelConfigData.json";
const V2_AREA_EXCEL: &str = "ExcelBinOutput/ReunionV2AreaExcelConfigData.json";
const V2_QUEST_EXCEL: &str = "ExcelBinOutput/ReunionV2QuestExcelConfigData.json";
const V2_ROLE_EXCEL: &str = "ExcelBinOutput/ReunionV2RoleExcelConfigData.json";
const V2_BEYOND_EXCEL: &str = "ExcelBinOutput/ReunionV2BeyondExcelConfigData.json";

/// `ReunionScheduleExcelConfigData`.
///
/// It activates only while exactly one row exists.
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
    /// Days after the activation day. 0 is claimable at once.
    pub reward_unlock_day: u32,
    /// `"10,61"`: levels 10 to 60. Several ranges are `;` separated, empty matches any level.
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
    /// 7.2 obfuscates the column.
    #[serde(alias = "FCCFLHEPDOE")]
    pub daily_num: u32,
}

impl Row for ReunionPrivilegeRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ReunionV2ScheduleExcelConfigData`.
///
/// Only the group columns are read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReunionV2ScheduleRow {
    pub id: u32,
    /// Agent reading: the same scrambled key as the V2 watcher rows' group.
    #[serde(rename = "EHALPDHMKBF")]
    pub watcher_group_id: u32,
    /// Agent reading: the same scrambled key as the gift task rows' group.
    #[serde(rename = "MJIIOCBMNCH")]
    pub gift_watcher_group_id: u32,
    /// Agent reading: the same scrambled key as the gift breakpoint rows' group.
    #[serde(rename = "PMKOMMIJFBD")]
    pub gift_reward_group_id: u32,
    /// Agent reading: the V2 area rows the page lists. The locale task's 18 is 3 x 6 goals.
    #[serde(rename = "FPPOPKMBDGK")]
    pub area_ids: Vec<u32>,
}

impl Row for ReunionV2ScheduleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// The 7.2 locale, quest, avatar and Beyond goals.
///
/// No level range or score, unlike the 3.4 rows.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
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

/// A Reunion Gifts task: `score` EXP per `progress`, at most `max_count` times.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReunionV2GiftWatcherRow {
    pub id: u32,
    #[serde(rename = "MJIIOCBMNCH")]
    pub watcher_group_id: u32,
    /// The Fandom wiki's EXP per completion: 40 per 100 resin, 60 for the quests.
    #[serde(rename = "BPCMOBOHJFH")]
    pub score: u32,
    /// The wiki's resin "Max 1400" is 14 of 100. The locales' 0/18 is 18.
    #[serde(rename = "JNGEIPJHNGD")]
    pub max_count: u32,
    pub trigger_config: TriggerConfig,
    pub progress: u32,
}

impl Row for ReunionV2GiftWatcherRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// A Reunion Gifts breakpoint: `reward_id` once the gift tasks' EXP reaches `score`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReunionV2GiftRewardRow {
    pub id: u32,
    #[serde(rename = "PMKOMMIJFBD")]
    pub reward_group_id: u32,
    pub score: u32,
    pub reward_id: RewardId,
}

impl Row for ReunionV2GiftRewardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// A V2 page entry (locale, quest chapter or Beyond) and the V2 watchers it shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReunionV2PageRow {
    pub id: u32,
    pub watcher_list: Vec<u32>,
}

impl Row for ReunionV2PageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// A character the V2 page features.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReunionV2RoleRow {
    pub id: u32,
    pub avatar_id: u32,
}

impl Row for ReunionV2RoleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Every table is optional.
///
/// A pack without them never activates a reunion.
#[derive(Debug, Default)]
pub struct ReunionTables {
    pub schedules: Table<ReunionScheduleRow>,
    pub sign_ins: Table<ReunionSignInRow>,
    pub missions: Table<ReunionMissionRow>,
    pub watchers: Table<ReunionWatcherRow>,
    pub privileges: Table<ReunionPrivilegeRow>,
    pub v2_schedules: Table<ReunionV2ScheduleRow>,
    pub v2_watchers: Table<ReunionV2WatcherRow>,
    pub v2_gift_watchers: Table<ReunionV2GiftWatcherRow>,
    pub v2_gift_rewards: Table<ReunionV2GiftRewardRow>,
    pub v2_areas: Table<ReunionV2PageRow>,
    pub v2_quests: Table<ReunionV2PageRow>,
    pub v2_roles: Table<ReunionV2RoleRow>,
    pub v2_beyond: Table<ReunionV2PageRow>,
}

impl ReunionTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            schedules: super::table(pack, SCHEDULE_EXCEL, errors),
            sign_ins: super::table(pack, SIGN_IN_EXCEL, errors),
            missions: super::table(pack, MISSION_EXCEL, errors),
            watchers: super::table(pack, WATCHER_EXCEL, errors),
            privileges: super::table(pack, PRIVILEGE_EXCEL, errors),
            v2_schedules: super::table(pack, V2_SCHEDULE_EXCEL, errors),
            v2_watchers: super::table(pack, V2_WATCHER_EXCEL, errors),
            v2_gift_watchers: super::table(pack, V2_GIFT_WATCHER_EXCEL, errors),
            v2_gift_rewards: super::table(pack, V2_GIFT_REWARD_EXCEL, errors),
            v2_areas: super::table(pack, V2_AREA_EXCEL, errors),
            v2_quests: super::table(pack, V2_QUEST_EXCEL, errors),
            v2_roles: super::table(pack, V2_ROLE_EXCEL, errors),
            v2_beyond: super::table(pack, V2_BEYOND_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 13] {
        [
            self.schedules.len(),
            self.sign_ins.len(),
            self.missions.len(),
            self.watchers.len(),
            self.privileges.len(),
            self.v2_schedules.len(),
            self.v2_watchers.len(),
            self.v2_gift_watchers.len(),
            self.v2_gift_rewards.len(),
            self.v2_areas.len(),
            self.v2_quests.len(),
            self.v2_roles.len(),
            self.v2_beyond.len(),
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
    fn a_7_3_privilege_row_reads_its_plain_daily_count() {
        let json = r#"{"dailyNum": 3, "id": 1, "totalNum": 21}"#;

        let row: ReunionPrivilegeRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.total_num, row.daily_num), (21, 3));
    }

    #[test]
    fn a_7_2_v2_schedule_row_reads_its_watcher_group() {
        let json = r#"{"BNOIICKBNLJ": 2, "EHALPDHMKBF": 10002, "FPPOPKMBDGK": [15, 16, 17],
            "JFOMMAOCHDP": 10, "MJIIOCBMNCH": 10001, "OEMFLJFGMHL": true, "id": 1}"#;

        let row: ReunionV2ScheduleRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.watcher_group_id), (1, 10002));
    }

    #[test]
    fn a_7_2_v2_schedule_row_reads_its_gift_groups() {
        let json = r#"{"EHALPDHMKBF": 10002, "MJIIOCBMNCH": 10001, "PMKOMMIJFBD": 10003,
            "id": 1}"#;

        let row: ReunionV2ScheduleRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.gift_watcher_group_id, row.gift_reward_group_id),
            (10001, 10003)
        );
    }

    #[test]
    fn a_7_2_v2_schedule_row_reads_its_locales() {
        let json = r#"{"EHALPDHMKBF": 10002, "FPPOPKMBDGK": [15, 16, 17], "id": 1}"#;

        let row: ReunionV2ScheduleRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.area_ids, vec![15, 16, 17]);
    }

    #[test]
    fn a_7_2_gift_watcher_row_reads_its_group_score_and_count() {
        let json = r#"{"BPCMOBOHJFH": 40, "HPKNBOCCGPO": "REUNION_V2_WP_JUMP_TYPE_HANDBOOK",
            "JNGEIPJHNGD": 14, "KHLMPGFEEBO": 2566639381, "MJIIOCBMNCH": 10001,
            "NNDGJGOHNFF": true, "descTextMapHash": 3629419500, "id": 53101, "progress": 100,
            "triggerConfig": {"paramList": ["", "", ""], "triggerType": "TRIGGER_CONSUME_RESIN"}}"#;

        let row: ReunionV2GiftWatcherRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.watcher_group_id), (53101, 10001));
        assert_eq!((row.score, row.max_count, row.progress), (40, 14, 100));
    }

    #[test]
    fn a_7_2_gift_reward_row_reads_its_group() {
        let json = r#"{"PMKOMMIJFBD": 10001, "id": 4, "rewardId": 3006555, "score": 1000}"#;

        let row: ReunionV2GiftRewardRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.reward_group_id, row.score), (10001, 1000));
        assert_eq!(row.reward_id, RewardId(3_006_555));
    }

    #[test]
    fn a_7_2_v2_area_row_reads_its_watchers() {
        let json = r#"{"APHOKBMHACL": 6, "id": 15, "markID": 1030, "priority": 15,
            "watcherList": [53214, 53215]}"#;

        let row: ReunionV2PageRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.watcher_list), (15, vec![53214, 53215]));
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
