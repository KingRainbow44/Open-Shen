use serde::Deserialize;

use crate::table::Row;

/// One kind of stuff a level bank keeps for a player.
///
/// `{"id": 1000902, "bankId": 10009, "stuff": "BallOPStuffOusia", "values": ["SGV_BallOP_Ousia"]}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LevelBankRow {
    pub id: u32,
    pub bank_id: u32,
    pub stuff: String,
    /// Absent keeps any number.
    #[serde(default)]
    pub max: Option<u32>,
    /// The team's server values its count adds to.
    pub values: Vec<String>,
    /// The team holds this ability while it has any.
    #[serde(default)]
    pub ability: Option<String>,
    /// Ability Lua calls that empty the whole bank.
    #[serde(default)]
    pub emptied_by: Vec<String>,
}

impl Row for LevelBankRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Table;

    fn rows(json: &str) -> Result<Vec<LevelBankRow>, serde_json::Error> {
        serde_json::from_str(json)
    }

    #[test]
    fn a_row_needs_only_its_bank_stuff_and_values() {
        let rows =
            rows(r#"[{"id": 1, "bankId": 10009, "stuff": "Ousia", "values": ["SGV_Ousia"]}]"#)
                .unwrap();

        let expected = LevelBankRow {
            id: 1,
            bank_id: 10009,
            stuff: "Ousia".to_owned(),
            values: vec!["SGV_Ousia".to_owned()],
            ..LevelBankRow::default()
        };
        assert_eq!(rows, [expected]);
    }

    #[test]
    fn a_misspelt_field_or_an_id_listed_twice_is_refused() {
        let typo = r#"[{"id": 1, "bankId": 1, "stuff": "A", "values": [], "limit": 2}]"#;
        assert!(rows(typo).is_err());

        let twice = r#"[{"id": 1, "bankId": 1, "stuff": "A", "values": []},
            {"id": 1, "bankId": 1, "stuff": "B", "values": []}]"#;
        let twice = rows(twice);
        assert!(Table::from_rows("Server/LevelBank.json", twice.unwrap()).is_err());
    }
}
