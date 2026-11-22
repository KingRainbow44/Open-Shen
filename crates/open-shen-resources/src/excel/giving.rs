use open_shen_types::{ItemCount, ItemId};
use serde::Deserialize;

use crate::excel::item_counts;
use crate::table::{Row, Table};

/// `GivingExcelConfigData`: the fields official `PlayerGivingComp` reads.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GivingRow {
    pub id: u32,
    pub giving_method: GivingMethod,
    pub giving_type: GivingType,
    #[serde(deserialize_with = "item_counts")]
    pub exact_items: Vec<ItemCount>,
    pub giving_group_ids: Vec<u32>,
    pub giving_group_count: u32,
    pub is_remove_item: bool,
    pub is_repeatable: bool,
    /// 3.4's `isReset`: AstaPS-Resource names the other scrambled key `isMpEnable`.
    #[serde(rename = "LNHJCHKAFID")]
    pub is_reset: bool,
    pub is_take_back: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum GivingMethod {
    #[default]
    #[serde(rename = "GIVING_METHOD_NONE")]
    None,
    #[serde(rename = "GIVING_METHOD_EXACT")]
    Exact,
    #[serde(rename = "GIVING_METHOD_GROUP")]
    Group,
    #[serde(rename = "GIVING_METHOD_VAGUE_GROUP")]
    VagueGroup,
    /// 7.2's `GIVING_METHOD_FAST` and anything else 3.4 lacks.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum GivingType {
    #[default]
    #[serde(rename = "GIVING_TYPE_QUEST")]
    Quest,
    #[serde(rename = "GIVING_TYPE_GADGET")]
    Gadget,
}

/// `GivingGroupExcelConfigData`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GivingGroupRow {
    pub id: u32,
    pub item_ids: Vec<ItemId>,
}

impl Row for GivingRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for GivingGroupRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// The two giving tables, read together by every offer check.
#[derive(Debug, Default)]
pub struct GivingTables {
    pub givings: Table<GivingRow>,
    pub groups: Table<GivingGroupRow>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_giving_row_reads_its_method_items_and_the_scrambled_reset_flag() {
        let json = r#"{"id": 2401301, "givingMethod": "GIVING_METHOD_VAGUE_GROUP",
            "givingType": "GIVING_TYPE_QUEST", "exactItems": [{"count": 5, "id": 100001}, {}, {}],
            "givingGroupCount": 1, "givingGroupIds": [240130101, 240130102],
            "isRemoveItem": true, "isRepeatable": true,
            "LNHJCHKAFID": true, "PHEBMEIHLID": true, "tab": "TAB_MATERIAL"}"#;

        let row: GivingRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.giving_method, GivingMethod::VagueGroup);
        assert_eq!(row.giving_type, GivingType::Quest);
        assert_eq!(
            row.exact_items,
            [ItemCount {
                item: ItemId(100001),
                count: 5
            }]
        );
        assert_eq!(row.giving_group_ids, [240130101, 240130102]);
        assert!(row.is_remove_item && row.is_repeatable && row.is_reset);
    }

    #[test]
    fn a_method_3_4_lacks_reads_as_unknown_and_a_gadget_row_its_take_back() {
        let row: GivingRow = serde_json::from_str(
            r#"{"id": 1, "givingMethod": "GIVING_METHOD_FAST",
            "givingType": "GIVING_TYPE_GADGET", "isTakeBack": true}"#,
        )
        .unwrap();

        assert_eq!(row.giving_method, GivingMethod::Unknown);
        assert_eq!(row.giving_type, GivingType::Gadget);
        assert!(!row.is_reset && row.is_take_back);
    }
}
