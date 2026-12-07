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
    pub level: u32,
    /// A `ReviseLevelGrowExcelConfigData` id.
    pub revise_level_id: u32,
    pub affix: Vec<u32>,
    /// Suites its final group adds, through `GetHuntingMonsterExtraSuiteIndexVec`.
    pub suite_id: Vec<u32>,
    pub initial_pose: u32,
    /// A `BinOutput/LevelDesign/Routes` route the client walks the bounty along.
    ///
    /// 0 for none.
    pub route_id: u32,
    /// Two empty slots on every 7.2 row.
    pub refresh_cond: Vec<HuntingRefreshCond>,
    /// Put on every avatar of the hunter and the world's guests during the chase.
    pub ability_group: String,
    /// Blank on every 7.2 row, the 3.4 key.
    pub hunting_finish_type: HuntingFinishType,
    /// Its `HuntingClueMonster` group spawns beside the bounty.
    ///
    /// Blank in 7.2, the 3.4 key.
    pub associated_monster_group_id: u32,
}

/// One refresh cond.
///
/// The key names are 3.4's, 7.2 has only empty slots.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HuntingRefreshCond {
    pub cond_type: HuntingRefreshCondType,
    /// `[from, to)` game hours for a time cond, the climate type for a weather cond.
    pub param: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum HuntingRefreshCondType {
    #[default]
    #[serde(rename = "HUNTING_REFRESH_COND_NONE")]
    None,
    #[serde(rename = "HUNTING_REFRESH_COND_TIME")]
    Time,
    #[serde(rename = "HUNTING_REFRESH_COND_WEATHER")]
    Weather,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum HuntingFinishType {
    #[default]
    #[serde(rename = "HUNTING_FINISH_TYPE_NONE")]
    None,
    /// The whole final group's monsters dead.
    #[serde(rename = "HUNTING_FINISH_TYPE_ALL")]
    All,
    #[serde(rename = "HUNTING_FINISH_TYPE_TARGET_MONSTER")]
    TargetMonster,
    #[serde(other)]
    Unknown,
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
    /// Loaded in place of a replaced clue group.
    pub safe_clue_group: Vec<GroupId>,
    /// Loaded in place of a replaced final group.
    ///
    /// Some have no `HuntingGroupInfo` row.
    pub safe_destination_group: Vec<GroupId>,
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

/// `HuntingClueMonsterExcelConfigData`: one monster a clue monster group may spawn.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HuntingClueMonsterRow {
    pub config_id: u32,
    /// A clue group's `refIndex` entry.
    pub monster_group_id: u32,
    pub monster_id: MonsterId,
    pub level: u32,
    pub revise_level_id: u32,
    /// The one of its group the chase follows.
    ///
    /// It always spawns.
    pub is_clue_monster: bool,
}

impl Row for HuntingClueMonsterRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.config_id
    }
}

/// `HuntingClueGatherExcelConfigData`: one gather a clue gather group may spawn.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HuntingClueGatherRow {
    pub config_id: u32,
    /// A clue group's `refIndex` entry.
    pub gather_group_id: u32,
    /// A `GatherExcelConfigData` `pointType`.
    pub gather_id: u32,
    pub is_clue_gather: bool,
}

impl Row for HuntingClueGatherRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.config_id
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
                "refreshCond": [{}, {}], "searchPointNum": 3, "createPosType": "HUNTING_POS_GROUND",
                "abilityGroup": "AbilityGroup_Reputation_Hunting_BowVulnerable"}"#,
        )
        .unwrap();
        let region: HuntingRegionRow = serde_json::from_str(
            r#"{"centerPosList": [2775.1, 281.8, -1555.9], "centerRadius": 100,
                "clueGroup": [133003618], "destinationGroup": [133003613], "id": 101,
                "certainFinalMonsterId": [35011], "safeClueGroup": [133003618, 133003162],
                "safeDestinationGroup": [133003615]}"#,
        )
        .unwrap();
        let group: HuntingGroupRow = serde_json::from_str(
            r#"{"groupId": 133003613, "pointType": "HUNTING_CLUE_FINAL",
                "posType": "HUNTING_POS_GROUND", "refIndex": [], "regionId": 101}"#,
        )
        .unwrap();
        let interact: HuntingGroupRow =
            serde_json::from_str(r#"{"groupId": 1, "refIndex": [1001, 1002]}"#).unwrap();
        let bounty: HuntingMonsterRow = serde_json::from_str(
            r#"{"affix": [6120, 4056], "configId": 35003, "initialPose": 4, "level": 1,
                "monsterId": 22110301, "reviseLevelId": 1005, "routeId": 321300027,
                "suiteId": [2]}"#,
        )
        .unwrap();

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
        assert_eq!(monster.refresh_cond, vec![HuntingRefreshCond::default(); 2]);
        assert_eq!(
            monster.ability_group,
            "AbilityGroup_Reputation_Hunting_BowVulnerable"
        );
        assert_eq!(monster.hunting_finish_type, HuntingFinishType::None);
        assert_eq!(region.center_radius, 100);
        assert_eq!(region.destination_group, [GroupId(133003613)]);
        assert_eq!(region.certain_final_monster_id, [35011]);
        assert_eq!(
            region.safe_clue_group,
            [GroupId(133003618), GroupId(133003162)]
        );
        assert_eq!(region.safe_destination_group, [GroupId(133003615)]);
        assert_eq!(group.point_type, HuntingPointType::Final);
        assert_eq!(interact.point_type, HuntingPointType::Interact);
        assert_eq!(interact.ref_index, [1001, 1002]);
        assert_eq!((bounty.level, bounty.revise_level_id), (1, 1005));
        assert_eq!(bounty.affix, [6120, 4056]);
        assert_eq!(
            (bounty.suite_id.as_slice(), bounty.initial_pose),
            (&[2][..], 4)
        );
        assert_eq!(bounty.route_id, 321300027);
    }

    #[test]
    fn the_3_4_only_hunting_columns_read_their_3_4_keys() {
        let monster: HuntingMonsterRow = serde_json::from_str(
            r#"{"configId": 33009, "huntingFinishType": "HUNTING_FINISH_TYPE_ALL",
                "associatedMonsterGroupId": 1004, "refreshCond": [{"condType":
                "HUNTING_REFRESH_COND_TIME", "param": [6, 18]}, {"condType":
                "HUNTING_REFRESH_COND_WEATHER", "param": [2]}]}"#,
        )
        .unwrap();

        let time = HuntingRefreshCond {
            cond_type: HuntingRefreshCondType::Time,
            param: vec![6, 18],
        };

        let weather = HuntingRefreshCond {
            cond_type: HuntingRefreshCondType::Weather,
            param: vec![2],
        };

        assert_eq!(monster.hunting_finish_type, HuntingFinishType::All);
        assert_eq!(monster.associated_monster_group_id, 1004);
        assert_eq!(monster.refresh_cond, [time, weather]);
    }

    #[test]
    fn hunting_clue_rows_read_their_7_2_keys() {
        let clue: HuntingClueMonsterRow = serde_json::from_str(
            r#"{"configId": 10002, "groupType": "HUNTING_GROUP_TYPE_CLUE", "isClueMonster": true,
                "level": 1, "monsterGroupId": 1001, "monsterId": 21010201, "reviseLevelId": 1000}"#,
        )
        .unwrap();
        let plain: HuntingClueMonsterRow =
            serde_json::from_str(r#"{"configId": 10000, "monsterGroupId": 1001}"#).unwrap();
        let gather: HuntingClueGatherRow = serde_json::from_str(
            r#"{"configId": 10000, "gatherGroupId": 2001, "gatherId": 9130, "isClueGather": true}"#,
        )
        .unwrap();

        assert_eq!((clue.key(), clue.monster_group_id), (10002, 1001));
        assert_eq!(clue.monster_id, MonsterId(21010201));
        assert_eq!((clue.level, clue.revise_level_id), (1, 1000));
        assert!(clue.is_clue_monster && !plain.is_clue_monster);

        assert_eq!((gather.key(), gather.gather_group_id), (10000, 2001));
        assert_eq!(gather.gather_id, 9130);
        assert!(gather.is_clue_gather);
    }
}
