use open_shen_types::{ItemCount, ItemId, RewardId};
use serde::{Deserialize, Deserializer};

use crate::table::Row;

/// `RewardExcelConfigData`; `hcoin`, `scoin` and `playerExp` are not read, as official's grant.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RewardRow {
    pub reward_id: RewardId,
    #[serde(deserialize_with = "reward_items")]
    pub reward_item_list: Vec<ItemCount>,
}

impl Row for RewardRow {
    type Key = RewardId;
    fn key(&self) -> RewardId {
        self.reward_id
    }
}

/// `{"itemId": 202, "itemCount": 10}`, padded with `{}` in the dump.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct RewardItem {
    item_id: ItemId,
    item_count: u32,
}

fn reward_items<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<ItemCount>, D::Error> {
    let entries = Vec::<RewardItem>::deserialize(deserializer)?;
    Ok(entries
        .into_iter()
        .filter(|entry| entry.item_id.0 != 0)
        .map(|entry| ItemCount {
            item: entry.item_id,
            count: entry.item_count,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reward_row_drops_its_padding() {
        let json = r#"{"rewardId": 10000, "hcoin": 60,
            "rewardItemList": [{"itemCount": 1, "itemId": 100001}, {}, {}]}"#;

        let row: RewardRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.reward_id, RewardId(10000));
        assert_eq!(
            row.reward_item_list,
            [ItemCount {
                item: ItemId(100001),
                count: 1
            }]
        );
    }
}
