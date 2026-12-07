use open_shen_types::{DropId, GroupId};
use serde::Deserialize;

use crate::table::Row;

/// `GroupLinksBundleExcelConfigData`.
///
/// `isDefaultActivate` is server-only, absent on every 7.2 row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GroupLinksBundleRow {
    pub id: u32,
    pub group_list: Vec<GroupId>,
    pub hint_group: GroupId,
    pub hint_radius: u32,
    pub revise_level: u32,
    /// A `GroupLinksBundleRewardExcelConfigData` row, not a reward row.
    pub reward_id: u32,
    pub reward_type: GroupLinkRewardType,
    /// From `Server/GroupLinksBundleDefault.json`, false without a row there.
    pub is_default_activate: bool,
    pub is_default_show_mark: bool,
}

impl Row for GroupLinksBundleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum GroupLinkRewardType {
    #[default]
    #[serde(rename = "NONE")]
    None,
    #[serde(rename = "FINISH")]
    Finish,
    #[serde(other)]
    Unknown,
}

/// `GroupLinksBundleRewardExcelConfigData`.
///
/// `dropID` is server-only, on 6 of the 43 7.2 rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct GroupLinksBundleRewardRow {
    #[serde(rename = "rewardId")]
    pub reward_id: u32,
    #[serde(rename = "dropID")]
    pub drop_id: DropId,
}

impl Row for GroupLinksBundleRewardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.reward_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_7_2_bundle_row_reads_its_groups_hint_and_finish_reward() {
        let row: GroupLinksBundleRow = serde_json::from_str(
            r#"{"groupList": [133104297, 133104295], "guestShow": true, "hintGroup": 133104295,
                "hintRadius": 70, "id": 20070102, "isDefaultShowMark": true, "reviseLevel": 20,
                "rewardId": 200702, "rewardType": "FINISH", "uiRadius": 70}"#,
        )
        .unwrap();

        assert_eq!(row.key(), 20070102);
        assert_eq!(row.group_list, [GroupId(133104297), GroupId(133104295)]);
        assert_eq!((row.hint_group, row.hint_radius), (GroupId(133104295), 70));
        assert_eq!((row.revise_level, row.reward_id), (20, 200702));
        assert_eq!(row.reward_type, GroupLinkRewardType::Finish);
        assert!(row.is_default_show_mark);
        assert!(!row.is_default_activate);
    }

    #[test]
    fn a_bare_bundle_row_has_no_reward_and_no_mark() {
        let row: GroupLinksBundleRow =
            serde_json::from_str(r#"{"groupList": [133002075], "id": 20160101}"#).unwrap();

        assert_eq!(row.reward_type, GroupLinkRewardType::None);
        assert_eq!((row.reward_id, row.revise_level), (0, 0));
        assert!(!row.is_default_show_mark);
    }

    #[test]
    fn a_reward_row_reads_its_drop_and_0_without_one() {
        let paid: GroupLinksBundleRewardRow =
            serde_json::from_str(r#"{"dropID": 21600002, "rewardId": 200719}"#).unwrap();
        let unpaid: GroupLinksBundleRewardRow =
            serde_json::from_str(r#"{"rewardId": 200701, "rewardPreviewID": 32401}"#).unwrap();

        assert_eq!((paid.key(), paid.drop_id), (200719, DropId(21600002)));
        assert_eq!(unpaid.drop_id, DropId(0));
    }
}
