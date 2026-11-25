use open_shen_types::RewardId;
use serde::Deserialize;

use crate::table::Row;

/// `MailExcelConfigData`: the template's reward; the client renders its text.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MailRow {
    pub id: u32,
    /// 0 on the templates that carry nothing.
    pub reward_id: RewardId,
}

impl Row for MailRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}
