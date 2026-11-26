//! The winter camp tables: its explore, battle and race stages.

use open_shen_types::GroupId;
use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const EXPLORE_EXCEL: &str = "ExcelBinOutput/WinterCampExploreExcelConfigData.json";
const BATTLE_EXCEL: &str = "ExcelBinOutput/WinterCampBattleExcelConfigData.json";
const RACE_EXCEL: &str = "ExcelBinOutput/WinterCampRaceExcelConfigData.json";

/// `WinterCampExploreExcelConfigData`, one explore stage: its snow drift group and drops.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WinterCampExploreRow {
    pub id: u32,
    #[serde(rename = "groupID")]
    pub group_id: GroupId,
    #[serde(rename = "groupLinkID")]
    pub group_link_id: u32,
    pub open_day: u32,
    pub priority: u32,
    pub drop_groups: Vec<WinterCampDropGroup>,
}

impl Row for WinterCampExploreRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WinterCampDropGroup {
    pub drop_id: Vec<u32>,
}

/// `WinterCampBattleExcelConfigData`, one battle stage.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WinterCampBattleRow {
    pub id: u32,
    #[serde(rename = "groupLinkID")]
    pub group_link_id: u32,
    pub open_day: u32,
    pub priority: u32,
    /// The challenge index in the bundle's group whose success finishes the stage.
    pub challenge_index: u32,
}

impl Row for WinterCampBattleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `WinterCampRaceExcelConfigData`, one race: its triathlon gallery and bundle.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WinterCampRaceRow {
    pub id: u32,
    pub gallery_id: u32,
    #[serde(rename = "groupLinkID")]
    pub group_link_id: u32,
    pub open_day: u32,
}

impl Row for WinterCampRaceRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct WinterCampTables {
    pub explores: Table<WinterCampExploreRow>,
    pub battles: Table<WinterCampBattleRow>,
    pub races: Table<WinterCampRaceRow>,
}

impl WinterCampTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            explores: super::activity::table(pack, EXPLORE_EXCEL, errors),
            battles: super::activity::table(pack, BATTLE_EXCEL, errors),
            races: super::activity::table(pack, RACE_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 3] {
        [self.explores.len(), self.battles.len(), self.races.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_explore_row_reads_its_upper_case_id_keys_and_drop_groups() {
        let json = r#"{"dropGroups": [{"dropId": [21801001, 21801011]}, {"dropId": [21801021]}],
            "groupID": 133001061, "groupLinkID": 20090102, "id": 1, "openDay": 1,
            "priority": 1, "rewardID": 3029101}"#;

        let row: WinterCampExploreRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.group_id, row.group_link_id),
            (GroupId(133001061), 20090102)
        );
        assert_eq!((row.open_day, row.priority), (1, 1));
        assert_eq!(row.drop_groups.len(), 2);
        assert_eq!(row.drop_groups[0].drop_id, [21801001, 21801011]);
    }

    #[test]
    fn a_battle_row_reads_its_bundle_and_challenge_index() {
        let json = r#"{"challengeIndex": 1, "groupLinkID": 20090201, "id": 3, "openDay": 2,
            "priority": 3, "rewardID": 3029201}"#;

        let row: WinterCampBattleRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.group_link_id), (3, 20090201));
        assert_eq!((row.open_day, row.priority, row.challenge_index), (2, 3, 1));
    }

    #[test]
    fn a_race_row_reads_its_gallery_bundle_and_day() {
        let json = r#"{"galleryId": 13002, "goldFactor": 700, "groupLinkID": 20090301, "id": 1,
            "itemTips": [5, 6, 7, 4], "limitedGoldFactor": 900, "openDay": 1,
            "scoreList": [10000, 20000, 30000], "timeFactor": 220}"#;

        let row: WinterCampRaceRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.gallery_id), (1, 13002));
        assert_eq!((row.group_link_id, row.open_day), (20090301, 1));
    }
}
