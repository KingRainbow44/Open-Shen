use open_shen_types::{GroupId, RewardId};
use serde::Deserialize;

use crate::excel::quest::LogicType;
use crate::table::Row;

/// `RegionSearchExcelConfigData`, one region search play.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RegionSearchRow {
    pub id: u32,
    pub search_group_id: u32,
    /// A `ReviseLevelGrowExcelConfigData` id, read at the owner's world level.
    pub revise_level: u32,
    /// On the players near a started search's region; empty for none.
    pub ability_group: String,
}

impl Row for RegionSearchRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `RegionSearchCondExcelConfigData`, one search of a play's search group.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RegionSearchCondRow {
    pub id: u32,
    pub group_id: u32,
    pub region_list: Vec<u32>,
    pub cond: Vec<RegionSearchCond>,
    pub logic_type: LogicType,
    pub reward_id: RewardId,
    pub total_progress: u32,
}

impl Row for RegionSearchCondRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RegionSearchCond {
    #[serde(rename = "type")]
    pub cond_type: RegionSearchCondType,
    pub param: Vec<u32>,
}

/// Official `RegionSearchCondType`; a slot with no type, or another one, always holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RegionSearchCondType {
    #[default]
    #[serde(rename = "REGION_SEARCH_COND_NONE")]
    None,
    /// The activity, then its cond.
    #[serde(rename = "REGION_SEARCH_COND_ACTIVITY_COND")]
    ActivityCond,
    /// A search of the same play.
    #[serde(rename = "REGION_SEARCH_COND_FINISH_SEARCH")]
    FinishSearch,
    #[serde(other)]
    Other,
}

/// `RegionSearchRegionExcelConfigData`, a region's fixed and redrawn groups.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RegionSearchRegionRow {
    pub id: u32,
    pub oneoff_group_list: Vec<GroupId>,
    pub recycle_group_list: Vec<GroupId>,
    pub recycle_group_num: u32,
    pub recycle_type: RegionSearchRecycleType,
    /// The recycle progress that redraws the groups under `RECYCLE_PROGRESS`.
    pub recycle_param: u32,
    /// x, y, z; official refuses a center of fewer than three.
    pub region_center: Vec<f32>,
    pub region_radius: f32,
}

impl Row for RegionSearchRegionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RegionSearchRecycleType {
    #[default]
    #[serde(rename = "REGION_SEARCH_RECYCLE_NONE")]
    None,
    #[serde(rename = "REGION_SEARCH_RECYCLE_PROGRESS")]
    Progress,
    #[serde(other)]
    Other,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_region_search_row_reads_its_search_group() {
        let row: RegionSearchRow = serde_json::from_str(
            r#"{"abilityGroup": "AbilityGroup_Activity_Endora", "id": 1001, "reviseLevel": 10,
                "searchGroupId": 100101, "searchType": "REGION_SEARCH_TYPE_ACTIVITY"}"#,
        )
        .unwrap();

        assert_eq!(
            (row.id, row.search_group_id, row.revise_level),
            (1001, 100101, 10)
        );
        assert_eq!(row.ability_group, "AbilityGroup_Activity_Endora");
    }

    #[test]
    fn a_region_search_cond_row_reads_its_group_and_regions() {
        let row: RegionSearchCondRow = serde_json::from_str(
            r#"{"cond": [{"param": [5020, 5020004], "type": "REGION_SEARCH_COND_ACTIVITY_COND"},
                         {"param": [10010101, 0], "type": "REGION_SEARCH_COND_FINISH_SEARCH"},
                         {"param": [0, 0]}],
                "groupId": 100101, "id": 10010102, "logicType": "LOGIC_AND",
                "regionList": [3002001], "rewardId": 3010102, "totalProgress": 15}"#,
        )
        .unwrap();

        assert_eq!((row.id, row.group_id), (10010102, 100101));
        assert_eq!(row.region_list, [3002001]);
        assert_eq!(
            (row.logic_type, row.reward_id, row.total_progress),
            (LogicType::And, RewardId(3010102), 15)
        );
        let types: Vec<_> = row.cond.iter().map(|cond| cond.cond_type).collect();
        use RegionSearchCondType as T;
        assert_eq!(types, [T::ActivityCond, T::FinishSearch, T::None]);
        assert_eq!(row.cond[0].param, [5020, 5020004]);
    }

    #[test]
    fn a_region_row_reads_its_groups_and_recycle_rule() {
        let row: RegionSearchRegionRow = serde_json::from_str(
            r#"{"id": 3102001, "oneoffGroupList": [133102111, 133102113], "oneoffGroupNum": 2,
                "recycleGroupList": [133102107, 133102096], "recycleGroupNum": 1,
                "recycleParam": 8, "recycleType": "REGION_SEARCH_RECYCLE_PROGRESS",
                "regionCenter": [1756.8, 183.8, 21.8], "regionRadius": 180.0}"#,
        )
        .unwrap();

        assert_eq!(
            row.oneoff_group_list,
            [GroupId(133102111), GroupId(133102113)]
        );
        assert_eq!(row.recycle_group_list.len(), 2);
        assert_eq!((row.recycle_group_num, row.recycle_param), (1, 8));
        assert_eq!(row.recycle_type, RegionSearchRecycleType::Progress);
        assert_eq!(row.region_center, [1756.8, 183.8, 21.8]);
        assert_eq!(row.region_radius, 180.0);
    }
}
