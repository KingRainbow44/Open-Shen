use open_shen_types::{GroupId, MonsterId, RewardId};
use serde::Deserialize;

use crate::table::Row;

/// `HuntingRefreshExcelConfigData`: one bounty slot a city may draw for a difficulty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HuntingRefreshRow {
    pub id: u32,
    pub city_id: u32,
    pub region_id: u32,
    pub difficulty: HuntingDifficulty,
    pub finish_reward_id: RewardId,
}

impl Row for HuntingRefreshRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// The pack leaves out the easy one, the enum's zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum HuntingDifficulty {
    #[default]
    #[serde(rename = "HUNTING_DIFFICULTY_EASY")]
    Easy,
    #[serde(rename = "HUNTING_DIFFICULTY_MEDIUM")]
    Medium,
    #[serde(rename = "HUNTING_DIFFICULTY_HARD")]
    Hard,
    #[serde(other)]
    Unknown,
}

impl HuntingDifficulty {
    pub const ALL: [Self; 3] = [Self::Easy, Self::Medium, Self::Hard];

    /// The 3.4 value, which also indexes `CONST_VALUE_HUNTING_REVISE_LEVEL`.
    pub const fn code(self) -> Option<u32> {
        match self {
            Self::Easy => Some(0),
            Self::Medium => Some(1),
            Self::Hard => Some(2),
            Self::Unknown => None,
        }
    }
}

/// `HuntingMonsterExcelConfigData`: one bounty target, keyed by `configId`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HuntingMonsterRow {
    pub config_id: u32,
    pub monster_id: MonsterId,
    pub city_list: Vec<u32>,
    pub difficulty: HuntingDifficulty,
    /// Seconds from entering the region to the bounty failing.
    pub limit_time: u32,
    pub search_point_num: u32,
    pub create_pos_type: HuntingPosType,
}

impl Row for HuntingMonsterRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.config_id
    }
}

/// `HuntingRegionExcelConfigData`: where a bounty's clues and final fight may load.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HuntingRegionRow {
    pub id: u32,
    /// x, y, z.
    pub center_pos_list: Vec<f32>,
    pub center_radius: u32,
    pub clue_group: Vec<GroupId>,
    pub destination_group: Vec<GroupId>,
    /// Bounty config ids a region always draws from, any difficulty mixed.
    pub certain_final_monster_id: Vec<u32>,
}

impl Row for HuntingRegionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `HuntingGroupInfoExcelConfigData`: what one clue or final group of a region is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HuntingGroupRow {
    pub group_id: GroupId,
    pub region_id: u32,
    pub point_type: HuntingPointType,
    pub pos_type: HuntingPosType,
    /// Clue monster or gather groups the group may spawn, one drawn per load.
    pub ref_index: Vec<u32>,
}

impl Row for HuntingGroupRow {
    type Key = GroupId;

    fn key(&self) -> GroupId {
        self.group_id
    }
}

/// The pack leaves out the interact clue, the enum's zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum HuntingPointType {
    #[default]
    #[serde(rename = "HUNTING_CLUE_ITERACT")]
    Interact,
    #[serde(rename = "HUNTING_CLUE_MONSTER")]
    Monster,
    #[serde(rename = "HUNTING_CLUE_GATHER")]
    Gather,
    #[serde(rename = "HUNTING_CLUE_FINAL")]
    Final,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum HuntingPosType {
    #[default]
    #[serde(rename = "HUNTING_POS_NONE")]
    None,
    #[serde(rename = "HUNTING_POS_GROUND")]
    Ground,
    #[serde(rename = "HUNTING_POS_SHOAL_WATER")]
    ShoalWater,
    #[serde(rename = "HUNTING_POS_SNOW_MOUNTAIN")]
    SnowMountain,
    #[serde(other)]
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hunting_rows_read_their_7_2_keys() {
        let refresh: HuntingRefreshRow = serde_json::from_str(
            r#"{"cityId": 5, "difficulty": "HUNTING_DIFFICULTY_HARD", "finishRewardId": 2050103,
                "id": 78, "regionId": 506}"#,
        )
        .unwrap();
        let easy: HuntingRefreshRow = serde_json::from_str(r#"{"id": 1}"#).unwrap();
        let monster: HuntingMonsterRow = serde_json::from_str(
            r#"{"cityList": [1, 2], "configId": 10001, "limitTime": 600, "monsterId": 20020101,
                "refreshCond": [{}, {}], "searchPointNum": 3, "createPosType": "HUNTING_POS_GROUND"}"#,
        )
        .unwrap();
        let region: HuntingRegionRow = serde_json::from_str(
            r#"{"centerPosList": [2775.1, 281.8, -1555.9], "centerRadius": 100,
                "clueGroup": [133003618], "destinationGroup": [133003613], "id": 101,
                "certainFinalMonsterId": [35011]}"#,
        )
        .unwrap();
        let group: HuntingGroupRow = serde_json::from_str(
            r#"{"groupId": 133003613, "pointType": "HUNTING_CLUE_FINAL",
                "posType": "HUNTING_POS_GROUND", "refIndex": [], "regionId": 101}"#,
        )
        .unwrap();
        let interact: HuntingGroupRow =
            serde_json::from_str(r#"{"groupId": 1, "refIndex": [1001, 1002]}"#).unwrap();

        assert_eq!(
            (refresh.key(), refresh.city_id, refresh.region_id),
            (78, 5, 506)
        );
        assert_eq!(refresh.difficulty, HuntingDifficulty::Hard);
        assert_eq!(refresh.finish_reward_id, RewardId(2050103));
        assert_eq!(easy.difficulty.code(), Some(0));
        assert_eq!(
            (monster.key(), monster.monster_id),
            (10001, MonsterId(20020101))
        );
        assert_eq!(monster.city_list, [1, 2]);
        assert_eq!((monster.limit_time, monster.search_point_num), (600, 3));
        assert_eq!(monster.difficulty, HuntingDifficulty::Easy);
        assert_eq!(monster.create_pos_type, HuntingPosType::Ground);
        assert_eq!(region.center_radius, 100);
        assert_eq!(region.destination_group, [GroupId(133003613)]);
        assert_eq!(region.certain_final_monster_id, [35011]);
        assert_eq!(group.point_type, HuntingPointType::Final);
        assert_eq!(interact.point_type, HuntingPointType::Interact);
        assert_eq!(interact.ref_index, [1001, 1002]);
    }
}
