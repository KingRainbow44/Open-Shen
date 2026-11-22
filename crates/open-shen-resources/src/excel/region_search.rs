use serde::Deserialize;

use crate::table::Row;

/// `RegionSearchExcelConfigData`, one region search play.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RegionSearchRow {
    pub id: u32,
    pub search_group_id: u32,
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
}

impl Row for RegionSearchCondRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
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

        assert_eq!((row.id, row.search_group_id), (1001, 100101));
    }

    #[test]
    fn a_region_search_cond_row_reads_its_group_and_regions() {
        let row: RegionSearchCondRow = serde_json::from_str(
            r#"{"cond": [{"param": [5020, 5020002], "type": "REGION_SEARCH_COND_ACTIVITY_COND"}],
                "groupId": 100101, "id": 10010101, "logicType": "LOGIC_AND",
                "regionList": [3102001], "rewardId": 3010101, "totalProgress": 15}"#,
        )
        .unwrap();

        assert_eq!((row.id, row.group_id), (10010101, 100101));
        assert_eq!(row.region_list, [3102001]);
    }
}
