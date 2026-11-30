use open_shen_types::{RewardId, TimeZone, UnixMillis};
use serde::Deserialize;

use crate::excel::tower::{LocalTime, local_time};
use crate::table::{Row, Table};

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

/// `BirthdayMailExcelConfigData`: the birthday mail and its reward from `effective_date` on.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BirthdayMailRow {
    pub id: u32,
    pub mail_id: u32,
    pub reward_id: RewardId,
    #[serde(deserialize_with = "local_time")]
    pub effective_date: LocalTime,
}

impl Row for BirthdayMailRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// Official `findEffectiveBirthdayMailConfig`: the latest row in effect at `now`.
pub fn effective_birthday_mail(
    rows: &Table<BirthdayMailRow>,
    now: UnixMillis,
    zone: TimeZone,
) -> Option<&BirthdayMailRow> {
    rows.iter()
        .filter(|row| row.effective_date.in_zone(zone) <= now)
        .max_by_key(|row| row.effective_date)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn birthday_rows() -> Table<BirthdayMailRow> {
        let json = r#"[
            {"id": 1, "mailId": 9, "rewardId": 240002, "effectiveDate": "2020-06-01 03:59:59"},
            {"id": 3, "mailId": 82, "rewardId": 240006, "effectiveDate": "2022-09-28 00:00:00"},
            {"id": 2, "mailId": 35, "rewardId": 240005, "effectiveDate": "2021-09-28 03:59:59"}
        ]"#;
        let rows: Vec<BirthdayMailRow> = serde_json::from_str(json).unwrap();
        Table::from_rows("BirthdayMailExcelConfigData.json", rows).unwrap()
    }

    #[test]
    fn the_latest_birthday_mail_in_effect_is_picked_and_none_before_the_first() {
        let rows = birthday_rows();
        let zone: TimeZone = "Asia/Shanghai".parse().unwrap();
        let at = |text: &str| LocalTime::parse(text).unwrap().in_zone(zone);

        let mail = |text| effective_birthday_mail(&rows, at(text), zone).map(|row| row.mail_id);

        assert_eq!(mail("2020-06-01 03:59:58"), None);
        assert_eq!(mail("2020-06-01 03:59:59"), Some(9));
        assert_eq!(mail("2022-09-27 23:59:59"), Some(35));
        assert_eq!(mail("2026-11-30 12:00:00"), Some(82));
    }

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
