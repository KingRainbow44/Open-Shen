//! Official 3.4 `RewardExcelConfigMgr::getItemParamsByRewardIds` for one reward.

use std::collections::BTreeMap;

use open_shen_types::{ItemCount, ItemId, RewardId};

use crate::load::ResourcePack;

/// Official's -1 cases; nothing of the reward is granted.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RewardError {
    #[error("reward {0} has no row")]
    Unknown(RewardId),
    #[error("reward {reward}: item {item} passes the u32 range")]
    Overflow { reward: RewardId, item: ItemId },
}

/// The reward's items with equal ids merged, in item id order. Needs the Drop area.
pub fn items(pack: &ResourcePack, reward: RewardId) -> Result<Vec<ItemCount>, RewardError> {
    let row = pack
        .drops()
        .rewards
        .get(reward)
        .ok_or(RewardError::Unknown(reward))?;

    let mut merged: BTreeMap<ItemId, u32> = BTreeMap::new();
    for line in &row.reward_item_list {
        let count = merged.entry(line.item).or_default();
        *count = count.checked_add(line.count).ok_or(RewardError::Overflow {
            reward,
            item: line.item,
        })?;
    }

    Ok(merged
        .into_iter()
        .map(|(item, count)| ItemCount { item, count })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::DropTables;
    use crate::excel::reward::RewardRow;
    use crate::table::Table;

    fn line(item: u32, count: u32) -> ItemCount {
        ItemCount {
            item: ItemId(item),
            count,
        }
    }

    fn pack(rows: Vec<RewardRow>) -> ResourcePack {
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_drops(DropTables {
            rewards: Table::from_rows("rewards", rows).unwrap(),
            ..DropTables::default()
        });
        pack
    }

    #[test]
    fn a_reward_merges_equal_items_in_item_id_order() {
        let pack = pack(vec![RewardRow {
            reward_id: RewardId(100351),
            reward_item_list: vec![line(202, 500), line(102, 20), line(202, 25)],
        }]);

        let items = items(&pack, RewardId(100351)).unwrap();

        assert_eq!(items, [line(102, 20), line(202, 525)]);
    }

    #[test]
    fn an_unknown_reward_or_an_overflow_grants_nothing() {
        let pack = pack(vec![RewardRow {
            reward_id: RewardId(1),
            reward_item_list: vec![line(202, u32::MAX), line(202, 1)],
        }]);

        assert_eq!(
            items(&pack, RewardId(2)),
            Err(RewardError::Unknown(RewardId(2)))
        );
        assert_eq!(
            items(&pack, RewardId(1)),
            Err(RewardError::Overflow {
                reward: RewardId(1),
                item: ItemId(202)
            })
        );
    }
}
