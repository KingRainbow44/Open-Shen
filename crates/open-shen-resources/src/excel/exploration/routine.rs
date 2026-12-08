use open_shen_types::{GroupId, RewardId};
use serde::Deserialize;

use crate::table::Row;

/// `RoutineTypeExcelConfigData`.
///
/// Both counts read 5 in 7.2, so the key pair order is a guess.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoutineTypeRow {
    pub routine_type: RoutineType,
    #[serde(alias = "AGOEELJPFGM")]
    pub refresh_num: u32,
    #[serde(alias = "JBCBBJKPJNC")]
    pub reward_limit_num: u32,
    pub refresh_id: u32,
    /// Seconds a finished routine's group stays loaded.
    pub delay_unload_time: u32,
}

impl Row for RoutineTypeRow {
    type Key = RoutineType;

    fn key(&self) -> RoutineType {
        self.routine_type
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum RoutineType {
    #[default]
    #[serde(rename = "ROUTINE_TYPE_NONE")]
    None,
    #[serde(rename = "ROUTINE_SNOW_MOUNTAIN")]
    SnowMountain,
    #[serde(other)]
    Unknown,
}

impl RoutineType {
    /// The 3.4 value the client's messages carry.
    pub const fn code(self) -> Option<u32> {
        match self {
            Self::None => Some(0),
            Self::SnowMountain => Some(1),
            Self::Unknown => None,
        }
    }

    pub const fn from_code(code: u32) -> Self {
        match code {
            0 => Self::None,
            1 => Self::SnowMountain,
            _ => Self::Unknown,
        }
    }
}

/// `RoutineDetailExcelConfigData`.
///
/// Every 7.2 `condVec` is empty, so conds are not read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoutineDetailRow {
    pub routine_id: u32,
    pub routine_type: RoutineType,
    pub group_id: GroupId,
    pub tag: u32,
    pub is_backup: bool,
    pub reward_id: RewardId,
    pub finish_content: RoutineFinishContent,
}

impl Row for RoutineDetailRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.routine_id
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoutineFinishContent {
    pub finish_type: RoutineFinishType,
    pub progress: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RoutineFinishType {
    #[default]
    #[serde(rename = "ROUTINE_FINISH_NONE")]
    None,
    #[serde(rename = "ROUTINE_FINISH_KILL_MONSTER")]
    KillMonster,
    #[serde(rename = "ROUTINE_FINISH_GATHER")]
    Gather,
    #[serde(rename = "ROUTINE_CHALLENGE_FINISH")]
    ChallengeFinish,
    #[serde(other)]
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routine_rows_read_their_7_2_keys() {
        let kind: RoutineTypeRow = serde_json::from_str(
            r#"{"AGOEELJPFGM": 5, "JBCBBJKPJNC": 4, "delayUnloadTime": 60, "refreshId": 800001,
                "routineType": "ROUTINE_SNOW_MOUNTAIN"}"#,
        )
        .unwrap();
        let detail: RoutineDetailRow = serde_json::from_str(
            r#"{"actionVec": [{}, {}], "condVec": [{}, {}], "groupId": 133008632,
                "finishContent": {"finishType": "ROUTINE_FINISH_KILL_MONSTER", "progress": 4},
                "isBackup": true, "rewardId": 311001, "routineId": 10028,
                "routineType": "ROUTINE_SNOW_MOUNTAIN", "tag": 209}"#,
        )
        .unwrap();
        let challenge: RoutineFinishContent =
            serde_json::from_str(r#"{"finishType": "ROUTINE_CHALLENGE_FINISH", "progress": 1}"#)
                .unwrap();

        assert_eq!(kind.key(), RoutineType::SnowMountain);
        assert_eq!((kind.refresh_num, kind.reward_limit_num), (5, 4));
        assert_eq!((kind.refresh_id, kind.delay_unload_time), (800001, 60));
        assert_eq!(kind.routine_type.code(), Some(1));
        assert_eq!(RoutineType::from_code(1), RoutineType::SnowMountain);
        assert_eq!((detail.key(), detail.group_id), (10028, GroupId(133008632)));
        assert_eq!((detail.tag, detail.is_backup), (209, true));
        assert_eq!(detail.reward_id, RewardId(311001));
        assert_eq!(
            detail.finish_content.finish_type,
            RoutineFinishType::KillMonster
        );
        assert_eq!(detail.finish_content.progress, 4);
        assert_eq!(challenge.finish_type, RoutineFinishType::ChallengeFinish);
    }
}
