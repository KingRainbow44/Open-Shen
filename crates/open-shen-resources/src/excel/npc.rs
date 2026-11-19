use open_shen_types::NpcId;
use serde::Deserialize;

use crate::table::Row;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NpcRow {
    pub id: NpcId,
}

impl Row for NpcRow {
    type Key = NpcId;
    fn key(&self) -> NpcId {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_npc_row_is_keyed_by_its_id() {
        let rows: Vec<NpcRow> = serde_json::from_str(
            r#"[{"campID": 2001, "id": 1, "jsonName": "StandOnly", "uniqueBodyId": 1}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].key(), NpcId(1));
    }
}
