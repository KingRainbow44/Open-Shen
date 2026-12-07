//! The treasure map tables: the activity row, its spot regions, bonus spots and their solutions.

use open_shen_types::{GadgetId, GroupId, QuestId, Vec3};
use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const MAP_EXCEL: &str = "ExcelBinOutput/TreasureMapExcelConfigData.json";
const REGION_EXCEL: &str = "ExcelBinOutput/TreasureMapRegionExcelConfigData.json";
const BONUS_REGION_EXCEL: &str = "ExcelBinOutput/TreasureMapBonusRegionExcelConfigData.json";
const SOLUTION_EXCEL: &str = "ExcelBinOutput/BonusTreasureSolutionExcelConfigData.json";

/// `TreasureMapExcelConfigData`, one row per activity.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TreasureMapRow {
    pub activity_id: u32,
    /// A `ReviseLevelGrowExcelConfigData` id.
    pub spot_revise_level_id: u32,
    pub unit_token_drop_id: u32,
    /// The treasure hunt ends at the begin of day `treasure_days + 1`.
    pub treasure_days: u32,
    pub preview_reward_id: u32,
    pub guide_child_quest_id: QuestId,
    pub reward_worktop_gadget_id: GadgetId,
    pub bonus_challenge_index: u32,
}

impl Row for TreasureMapRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

/// `TreasureMapRegionExcelConfigData`.
///
/// Tier `i` is `spot_num_list[i]` spots of `token_num_list[i]`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TreasureMapRegionRow {
    pub id: u32,
    pub group_list: Vec<GroupId>,
    pub spot_num_list: Vec<u32>,
    pub token_num_list: Vec<u32>,
    pub misc_drop_id: u32,
    /// Per tier, out of 10000.
    pub misc_drop_prob_list: Vec<u32>,
    pub unlock_day: u32,
    pub token_num: u32,
    pub region_center: Vec<f32>,
    pub region_radius: u32,
    pub revise_level: u32,
    /// The bonus whose fragments finishing this region grants, 0 for none.
    pub fragment_bonus_id: u32,
}

impl TreasureMapRegionRow {
    pub fn center(&self) -> Vec3 {
        let axis = |index: usize| self.region_center.get(index).copied().unwrap_or_default();
        Vec3::new(axis(0), axis(1), axis(2))
    }
}

impl Row for TreasureMapRegionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `TreasureMapBonusRegionExcelConfigData`, one bonus spot group.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TreasureMapBonusRegionRow {
    pub id: u32,
    pub group_id: GroupId,
    /// Scrambled in 7.2.
    ///
    /// The hk4e-sources 3.4 rows give bonus 2 region 4, as the 7.2 key does.
    #[serde(alias = "IKHNNPEBIFM")]
    pub unlock_region_id: u32,
    pub reward_id: u32,
    pub fragment_num: u32,
}

impl Row for TreasureMapBonusRegionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `BonusTreasureSolutionExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BonusTreasureSolutionRow {
    pub id: u32,
    /// Scrambled in 7.2.
    ///
    /// AstaPS-Resource names it `solution`, with the same values.
    #[serde(alias = "KCPNPIAELAH")]
    pub solution: Vec<u32>,
}

impl Row for BonusTreasureSolutionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Debug, Default)]
pub struct TreasureMapTables {
    pub maps: Table<TreasureMapRow>,
    pub regions: Table<TreasureMapRegionRow>,
    pub bonus_regions: Table<TreasureMapBonusRegionRow>,
    pub bonus_solutions: Table<BonusTreasureSolutionRow>,
}

impl TreasureMapTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            maps: super::activity::table(pack, MAP_EXCEL, errors),
            regions: super::activity::table(pack, REGION_EXCEL, errors),
            bonus_regions: super::activity::table(pack, BONUS_REGION_EXCEL, errors),
            bonus_solutions: super::activity::table(pack, SOLUTION_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 4] {
        [
            self.maps.len(),
            self.regions.len(),
            self.bonus_regions.len(),
            self.bonus_solutions.len(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bonus_solution_reads_the_scrambled_solution_key() {
        let json = r#"{"KCPNPIAELAH": [1, 0, 0, 1, 1, 0, 1, 0, 1], "id": 1,
            "showImageHash": 9059363806081133466}"#;

        let row: BonusTreasureSolutionRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.id, 1);
        assert_eq!(row.solution, [1, 0, 0, 1, 1, 0, 1, 0, 1]);
    }

    #[test]
    fn a_region_row_reads_its_groups_tiers_and_misc_drop() {
        let json = r#"{"backupGroupList": [133220219], "groupList": [133220219, 133220220],
            "id": 1, "miscDropId": 200020004, "miscDropProbList": [250, 2500, 7250],
            "spotNumList": [3, 5, 8], "tokenNum": 60, "tokenNumList": [20, 8, 4],
            "regionCenter": [-2739.7, 218.7, -4457.4], "regionRadius": 80, "reviseLevel": 1,
            "unlockDay": 2, "fragmentBonusId": 1}"#;

        let row: TreasureMapRegionRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.group_list, [GroupId(133220219), GroupId(133220220)]);
        assert_eq!(row.spot_num_list, [3, 5, 8]);
        assert_eq!(row.token_num_list, [20, 8, 4]);
        assert_eq!(row.misc_drop_id, 200020004);
        assert_eq!(row.misc_drop_prob_list, [250, 2500, 7250]);
        assert_eq!(row.center(), Vec3::new(-2739.7, 218.7, -4457.4));
        assert_eq!(
            (row.token_num, row.region_radius, row.revise_level),
            (60, 80, 1)
        );
        assert_eq!((row.unlock_day, row.fragment_bonus_id), (2, 1));
    }

    #[test]
    fn a_bonus_region_reads_the_scrambled_unlock_region() {
        let json = r#"{"fragmentNum": 8, "groupId": 133212197, "id": 2,
            "rewardId": 200020102, "IKHNNPEBIFM": 4}"#;

        let row: TreasureMapBonusRegionRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.group_id, GroupId(133212197));
        assert_eq!(
            (row.unlock_region_id, row.reward_id, row.fragment_num),
            (4, 200020102, 8)
        );
    }

    #[test]
    fn a_map_row_is_keyed_by_its_activity() {
        let json = r#"{"activityId": 5011, "id": 1, "spotReviseLevelId": 8,
            "unitTokenDropId": 200020003, "treasureDays": 10, "previewRewardId": 30500,
            "guideChildQuestId": 7065201, "rewardWorktopGadgetId": 70220042,
            "bonusChallengeIndex": 233}"#;

        let row: TreasureMapRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.key(), 5011);
        assert_eq!(
            (row.spot_revise_level_id, row.unit_token_drop_id),
            (8, 200020003)
        );
        assert_eq!((row.treasure_days, row.preview_reward_id), (10, 30500));
        assert_eq!(row.guide_child_quest_id, QuestId(7065201));
        assert_eq!(
            (row.reward_worktop_gadget_id, row.bonus_challenge_index),
            (GadgetId(70220042), 233)
        );
    }
}
