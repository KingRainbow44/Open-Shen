use open_shen_types::{ItemLimitType, RewardId};
use serde::Deserialize;

use crate::server::drop::{DropCountLimits, limit};
use crate::table::Row;

/// `Server/RewardOutputControl.json`: official 3.4 `RewardExcelConfig`'s server-only columns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "RawRewardControlRow")]
pub struct RewardControlRow {
    pub reward_id: RewardId,
    /// Official `item_limit_type`, the limit type a grant must pass; `NONE` takes any.
    pub source_type: ItemLimitType,
    pub count_limits: DropCountLimits,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
struct RawRewardControlRow {
    reward_id: RewardId,
    source_type: ItemLimitType,
    everyday_limit: u32,
    history_limit: u32,
    activity_limit: u32,
}

impl From<RawRewardControlRow> for RewardControlRow {
    fn from(raw: RawRewardControlRow) -> Self {
        Self {
            reward_id: raw.reward_id,
            source_type: raw.source_type,
            count_limits: DropCountLimits {
                everyday: limit(raw.everyday_limit),
                history: limit(raw.history_limit),
                activity: limit(raw.activity_limit),
            },
        }
    }
}

impl Row for RewardControlRow {
    type Key = RewardId;
    fn key(&self) -> RewardId {
        self.reward_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reward_control_row_reads_its_source_type_and_counts_and_0_as_none() {
        let json = r#"{"rewardId": 100351, "sourceType": 3, "everydayLimit": 0,
            "historyLimit": 1, "activityLimit": 0}"#;

        let row: RewardControlRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.reward_id, RewardId(100351));
        assert_eq!(row.source_type, ItemLimitType(3));
        let limits = DropCountLimits {
            everyday: None,
            history: Some(1),
            activity: None,
        };
        assert_eq!(row.count_limits, limits);
    }
}
