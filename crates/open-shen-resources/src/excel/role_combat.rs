use serde::Deserialize;

use crate::excel::tower::{LocalTime, local_time};
use crate::table::Row;

/// One Imaginarium Theater season.
///
/// 7.2 keeps its end time and difficulties obfuscated.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleCombatScheduleRow {
    pub schedule_id: u32,
    #[serde(rename = "beginTimeStr", deserialize_with = "local_time")]
    pub begin_time: LocalTime,
    #[serde(rename = "LDIDGKJFPFA", deserialize_with = "local_time")]
    pub end_time: LocalTime,
    #[serde(rename = "OAAHLKHCGIO")]
    pub difficulty_ids: Vec<u32>,
    pub avatar_config_id: u32,
}

impl Row for RoleCombatScheduleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.schedule_id
    }
}

/// A season's cast config.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleCombatAvatarConfigRow {
    pub avatar_config_id: u32,
    /// The guests' `TrialAvatarExcelConfigData` ids, one per guest avatar.
    #[serde(rename = "ENHOLEPEJOE")]
    pub trial_ids: Vec<u32>,
}

impl Row for RoleCombatAvatarConfigRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.avatar_config_id
    }
}

/// A Theater act's level.
///
/// 7.2 keeps its three target id lists obfuscated.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RoleCombatLevelRow {
    pub id: u32,
    /// Mostly `TIME` and `KILL_MONSTER` targets.
    #[serde(rename = "PBGOACNMCHD")]
    pub first_target_ids: Vec<u32>,
    /// Mostly `DIE` and reaction targets.
    #[serde(rename = "KFCPHNCBOJD")]
    pub second_target_ids: Vec<u32>,
    /// Mostly reaction targets.
    #[serde(rename = "BLAFCNLKNJI")]
    pub third_target_ids: Vec<u32>,
}

impl RoleCombatLevelRow {
    /// Every list in order.
    ///
    /// Which one the client shows where is not recovered.
    pub fn target_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.first_target_ids
            .iter()
            .chain(&self.second_target_ids)
            .chain(&self.third_target_ids)
            .copied()
    }
}

impl Row for RoleCombatLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// One act target: `type` names it, `descParamList` holds its params as text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RoleCombatExtraLevelTargetRow {
    pub id: u32,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(rename = "descParamList")]
    pub params: Vec<String>,
    /// The coin shown beside the target.
    ///
    /// Absent on the rows that show a text instead.
    #[serde(rename = "IIMMOBMABBK")]
    pub coin: u32,
}

impl Row for RoleCombatExtraLevelTargetRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}
