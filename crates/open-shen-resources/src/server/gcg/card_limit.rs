use serde::Deserialize;

use crate::table::Row;

pub(crate) const CARD_LIMIT_OVERLAY: &str = "Server/Gcg/CardLimit.json";

/// 3.4's `GCGDeckCardExcelConfig::limit`, the most copies of a card a player may own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GcgCardLimitRow {
    pub card_id: u32,
    pub limit: u32,
}

impl Row for GcgCardLimitRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.card_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Table;

    #[test]
    fn card_limits_key_by_card_id() {
        let rows: Vec<GcgCardLimitRow> = serde_json::from_str(
            r#"[{"cardId": 1101, "limit": 1}, {"cardId": 311101, "limit": 2}]"#,
        )
        .unwrap();

        let table = Table::from_rows(CARD_LIMIT_OVERLAY, rows).unwrap();

        assert_eq!(table.get(311101).map(|row| row.limit), Some(2));
    }

    #[test]
    fn a_card_limit_with_an_unknown_key_is_refused() {
        let parsed = serde_json::from_str::<GcgCardLimitRow>(r#"{"cardId": 1, "max": 2}"#);

        assert!(parsed.is_err());
    }
}
