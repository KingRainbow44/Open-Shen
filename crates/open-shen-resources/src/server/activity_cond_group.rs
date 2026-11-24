use serde::Deserialize;

use crate::table::Row;

/// Official `NewActivityCondGroupExcelConfig`: the conds an activity's `condGroupId` stands for.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActivityCondGroupRow {
    pub cond_group_id: u32,
    pub cond_ids: Vec<u32>,
}

impl Row for ActivityCondGroupRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.cond_group_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_reads_its_group_and_cond_ids() {
        let json = r#"{"condGroupId": 504901, "condIds": [50490401, 50490402]}"#;

        let row: ActivityCondGroupRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.key(), 504_901);
        assert_eq!(row.cond_ids, [50_490_401, 50_490_402]);
    }

    #[test]
    fn a_misspelt_field_is_refused() {
        let json = r#"{"condGroupId": 504901, "condId": [50490401]}"#;

        assert!(serde_json::from_str::<ActivityCondGroupRow>(json).is_err());
    }
}
