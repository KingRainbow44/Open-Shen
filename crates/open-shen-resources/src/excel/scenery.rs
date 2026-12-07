use serde::Deserialize;

use crate::table::Row;

/// `QuestSubSceneryExcelConfigData`: the ids alone.
///
/// The group and suite column is unread.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct SubSceneryRow {
    #[serde(rename = "AMHLEGAFDCP")]
    pub id: u32,
    /// A `QuestPrimarySceneryExcelConfigData` id, which shares the column's scrambled name.
    #[serde(rename = "GFMKJMLACIH")]
    pub primary: u32,
}

impl Row for SubSceneryRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sub_scenery_reads_its_scrambled_id_and_primary() {
        let json = r#"{"AMHLEGAFDCP": 10100102, "CEMALOFMIDG": "198",
            "GEIMCIKDPBJ": "133107292,1;133107304,1", "GFMKJMLACIH": 101001}"#;

        let row: SubSceneryRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.primary), (10100102, 101001));
    }
}
