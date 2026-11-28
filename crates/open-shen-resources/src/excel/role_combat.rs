use serde::Deserialize;

use crate::excel::tower::{LocalTime, local_time};
use crate::table::Row;

/// One Imaginarium Theater season; 7.2 keeps its end time and difficulties obfuscated.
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
