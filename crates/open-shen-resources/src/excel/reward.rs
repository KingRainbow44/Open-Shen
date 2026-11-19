use open_shen_types::{ItemCount, ItemId, RewardId};
use serde::Deserialize;

use crate::table::Row;

/// `RewardExcelConfigData`, with official `rewriteConfig`'s exp and currency columns as items.
#[derive(Debug, Default, Deserialize)]
#[serde(from = "RawRewardRow")]
pub struct RewardRow {
    pub reward_id: RewardId,
    pub reward_item_list: Vec<ItemCount>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct RawRewardRow {
    reward_id: RewardId,
    reward_item_list: Vec<RewardItem>,
    avatar_exp: u32,
    player_exp: u32,
    fetter_exp: u32,
    resin: u32,
    hcoin: u32,
    scoin: u32,
}

impl From<RawRewardRow> for RewardRow {
    fn from(raw: RawRewardRow) -> Self {
        let columns = [
            (101, raw.avatar_exp),
            (102, raw.player_exp),
            (105, raw.fetter_exp),
            (106, raw.resin),
            (201, raw.hcoin),
            (202, raw.scoin),
        ];
        let virtual_items =
            columns
                .into_iter()
                .filter(|&(_, count)| count != 0)
                .map(|(item, count)| ItemCount {
                    item: ItemId(item),
                    count,
                });
        let listed = raw
            .reward_item_list
            .into_iter()
            .filter(|entry| entry.item_id.0 != 0)
            .map(|entry| ItemCount {
                item: entry.item_id,
                count: entry.item_count,
            });
        let reward_item_list = virtual_items.chain(listed).collect();

        Self {
            reward_id: raw.reward_id,
            reward_item_list,
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn line(item: u32, count: u32) -> ItemCount {
        ItemCount {
            item: ItemId(item),
            count,
        }
    }

    #[test]
    fn a_reward_row_drops_its_padding() {
        let json = r#"{"rewardId": 10000,
            "rewardItemList": [{"itemCount": 1, "itemId": 100001}, {}, {}]}"#;

        let row: RewardRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.reward_id, RewardId(10000));
        assert_eq!(row.reward_item_list, [line(100001, 1)]);
    }

    #[test]
    fn a_reward_row_s_currency_and_exp_columns_become_items_ahead_of_its_list() {
        let json = r#"{"rewardId": 100467, "playerExp": 125, "scoin": 2500, "hcoin": 60,
            "rewardItemList": [{"itemCount": 5, "itemId": 100011}, {}]}"#;

        let row: RewardRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            row.reward_item_list,
            [
                line(102, 125),
                line(201, 60),
                line(202, 2500),
                line(100011, 5)
            ]
        );
    }
}
