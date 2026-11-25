use open_shen_types::RewardId;
use serde::Deserialize;

use crate::table::Row;

/// `MailExcelConfigData`: the template's reward, lifetime and star; the client renders its text.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MailRow {
    pub id: u32,
    /// 0 on the templates that carry nothing.
    pub reward_id: RewardId,
    pub expire_days: u32,
    #[serde(alias = "OAOJAGPMNPM")]
    pub is_star: bool,
}

impl Row for MailRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scrambled_star_flag_reads_as_is_star() {
        let named: MailRow =
            serde_json::from_str(r#"{"id": 9, "expireDays": 365, "isStar": true}"#).unwrap();
        let scrambled: MailRow =
            serde_json::from_str(r#"{"id": 9, "expireDays": 365, "OAOJAGPMNPM": true}"#).unwrap();

        assert_eq!((named.expire_days, named.is_star), (365, true));
        assert!(scrambled.is_star);
    }
}
