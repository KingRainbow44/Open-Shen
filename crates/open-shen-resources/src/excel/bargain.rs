use open_shen_types::ItemId;
use serde::Deserialize;

use crate::table::Row;

/// `BargainExcelConfigData`: the fields the bargain play reads.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BargainRow {
    pub id: u32,
    pub item_id: ItemId,
    /// Two entries: the expected price is drawn between them.
    pub expected_value: Vec<u32>,
    /// Two entries: the starting mood is drawn between them.
    pub random_mood: Vec<u32>,
    pub space: u32,
    pub mood_low_limit: i32,
    /// 3.4's `singleFailMoodDeduction`.
    ///
    /// 7.2's other scrambled key equals it on every row.
    #[serde(rename = "CGPPAACMLLK")]
    pub single_fail_mood_deduction: u32,
    pub delete_item: bool,
}

impl Row for BargainRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bargain_row_reads_its_ranges_and_the_scrambled_deduction() {
        let json = r#"{"id": 1, "itemId": 100496, "expectedValue": [15000, 20000],
            "randomMood": [85, 95], "space": 6000, "moodLowLimit": 1, "deleteItem": true,
            "CGPPAACMLLK": 30, "GNCHFFNAKOO": 30, "questId": 1013}"#;

        let row: BargainRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.item_id, ItemId(100496));
        assert_eq!(
            (row.expected_value, row.random_mood),
            (vec![15000, 20000], vec![85, 95])
        );
        assert_eq!((row.space, row.mood_low_limit), (6000, 1));
        assert_eq!(row.single_fail_mood_deduction, 30);
        assert!(row.delete_item);
    }
}
