use open_shen_types::{AvatarId, ItemCount};
use serde::Deserialize;

use crate::excel::item_counts;
use crate::table::Row;

/// `Server/AvatarCardChange.json`, official 3.4 `AvatarCardChangeExcelConfig`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AvatarCardChangeRow {
    pub avatar_id: AvatarId,
    pub repeat_transfer_list: Vec<AvatarCardRepeat>,
}

/// The items a duplicate turns into while its repeat number is within `min..=max`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AvatarCardRepeat {
    pub repeat_count_min: u32,
    pub repeat_count_max: u32,
    #[serde(deserialize_with = "item_counts")]
    pub transfer_items: Vec<ItemCount>,
}

impl AvatarCardChangeRow {
    /// Official `findAvatarRepeatAward`: past the last range's max its items, else the first range.
    pub fn repeat_award(&self, repeat: u32) -> Option<&[ItemCount]> {
        let last = self.repeat_transfer_list.last()?;
        if repeat >= last.repeat_count_max {
            return Some(&last.transfer_items);
        }

        let mut ranges = self.repeat_transfer_list.iter();
        let range = ranges
            .find(|range| (range.repeat_count_min..=range.repeat_count_max).contains(&repeat))?;
        Some(&range.transfer_items)
    }
}

impl Row for AvatarCardChangeRow {
    type Key = AvatarId;

    fn key(&self) -> AvatarId {
        self.avatar_id
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::ItemId;

    use super::*;

    const AYAKA: &str = r#"{"avatarId": 10000002, "repeatTransferList": [
        {"repeatCountMin": 1, "repeatCountMax": 1,
         "transferItems": [{"itemId": 1102, "count": 1}, {"itemId": 221, "count": 10}]},
        {"repeatCountMin": 2, "repeatCountMax": 6,
         "transferItems": [{"itemId": 1102, "count": 1}, {"itemId": 221, "count": 10}]},
        {"repeatCountMin": 7, "repeatCountMax": 7,
         "transferItems": [{"itemId": 221, "count": 25}]}]}"#;

    fn items(award: Option<&[ItemCount]>) -> Vec<(u32, u32)> {
        let lines = award.unwrap_or_default().iter();
        lines.map(|line| (line.item.0, line.count)).collect()
    }

    #[test]
    fn a_card_change_row_reads_its_repeat_ranges_and_items() {
        let row: AvatarCardChangeRow = serde_json::from_str(AYAKA).unwrap();

        assert_eq!(row.avatar_id, AvatarId(10000002));
        assert_eq!(row.repeat_transfer_list.len(), 3);
        let first = &row.repeat_transfer_list[0].transfer_items[0];
        assert_eq!((first.item, first.count), (ItemId(1102), 1));
    }

    #[test]
    fn a_card_change_row_with_an_unknown_key_is_refused() {
        let unknown = r#"{"avatarId": 1, "repeatTransferList": [], "lastTalentItemCount": 6}"#;

        assert!(serde_json::from_str::<AvatarCardChangeRow>(unknown).is_err());
    }

    #[test]
    fn the_repeat_award_picks_the_range_holding_the_repeat() {
        let row: AvatarCardChangeRow = serde_json::from_str(AYAKA).unwrap();

        assert_eq!(items(row.repeat_award(1)), [(1102, 1), (221, 10)]);
        assert_eq!(items(row.repeat_award(6)), [(1102, 1), (221, 10)]);
        assert_eq!(items(row.repeat_award(7)), [(221, 25)]);
    }

    #[test]
    fn a_repeat_past_the_last_range_takes_the_last_items() {
        let row: AvatarCardChangeRow = serde_json::from_str(AYAKA).unwrap();

        assert_eq!(items(row.repeat_award(40)), [(221, 25)]);
    }

    #[test]
    fn a_repeat_no_range_holds_gets_nothing() {
        let row: AvatarCardChangeRow = serde_json::from_str(AYAKA).unwrap();
        let empty = AvatarCardChangeRow {
            repeat_transfer_list: Vec::new(),
            ..row.clone()
        };

        assert_eq!(row.repeat_award(0), None);
        assert_eq!(empty.repeat_award(1), None);
    }
}
