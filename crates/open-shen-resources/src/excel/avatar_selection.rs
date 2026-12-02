//! `NewActivityAvatarSelectionExcelConfigData`, the character an activity lets a player pick.

use open_shen_types::{ItemId, RewardId};
use serde::Deserialize;

use crate::table::Row;

/// One row per activity schedule; official reads it in `BaseActivity::selectAvatarCard`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarSelectionRow {
    pub schedule_id: u32,
    pub cond_id: u32,
    /// Activity watchers, each finished or taken before a pick.
    pub watcher_id_list: Vec<u32>,
    pub avatar_reward_list: Vec<RewardId>,
    pub is_not_consume_item: bool,
    pub cost_item_id_list: Vec<ItemId>,
    pub cost_item_num_list: Vec<u32>,
}

impl AvatarSelectionRow {
    /// 7.2 rows lack `isNotConsumeItem`; official 3.4 sets it on exactly the rows with no cost.
    pub fn is_free(&self) -> bool {
        let unpriced = self.cost_item_id_list.is_empty() && self.cost_item_num_list.is_empty();
        self.is_not_consume_item || unpriced
    }
}

impl Row for AvatarSelectionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.schedule_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(json: &str) -> AvatarSelectionRow {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_selection_reads_its_rewards_cost_and_watchers() {
        let json = r#"{"avatarRewardList": [3025001], "condId": 2008009,
            "costItemIdList": [134], "costItemNumList": [1000], "descTextMapHash": 1,
            "scheduleId": 2008001, "watcherIdList": [2008018], "trialAvatarIdList": [6046]}"#;

        let selection = row(json);

        assert_eq!(selection.key(), 2_008_001);
        assert_eq!(selection.cond_id, 2_008_009);
        assert_eq!(selection.watcher_id_list, [2_008_018]);
        assert_eq!(selection.avatar_reward_list, [RewardId(3_025_001)]);
        assert_eq!(selection.cost_item_id_list, [ItemId(134)]);
        assert_eq!(selection.cost_item_num_list, [1000]);
        assert!(!selection.is_free());
    }

    #[test]
    fn a_selection_without_a_cost_or_marked_free_consumes_nothing() {
        let unpriced = row(r#"{"avatarRewardList": [3042001], "scheduleId": 2012001}"#);
        let marked = row(r#"{"costItemIdList": [134], "costItemNumList": [1],
            "isNotConsumeItem": true, "scheduleId": 1}"#);
        let half_priced = row(r#"{"costItemNumList": [1], "scheduleId": 2}"#);

        assert!(unpriced.is_free());
        assert!(marked.is_free());
        assert!(!half_priced.is_free());
    }
}
