use serde::Deserialize;

use crate::table::Row;

pub(crate) const CARD_PREVIEW_OVERLAY: &str = "Server/Gcg/CardPreview.json";

/// A card whose official 3.4 `GCGCardExcelConfig::is_need_preview` is set; others have none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GcgCardPreviewRow {
    pub card_id: u32,
}

impl Row for GcgCardPreviewRow {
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
    fn card_previews_key_by_card_id() {
        let rows: Vec<GcgCardPreviewRow> =
            serde_json::from_str(r#"[{"cardId": 211011}, {"cardId": 114031}]"#).unwrap();

        let table = Table::from_rows(CARD_PREVIEW_OVERLAY, rows).unwrap();

        assert!(table.get(114031).is_some());
        assert!(table.get(311101).is_none());
    }

    #[test]
    fn a_card_preview_with_an_unknown_key_is_refused() {
        let parsed = serde_json::from_str::<GcgCardPreviewRow>(r#"{"cardId": 1, "preview": true}"#);

        assert!(parsed.is_err());
    }
}
