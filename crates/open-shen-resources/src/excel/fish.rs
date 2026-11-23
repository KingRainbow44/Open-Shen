use std::collections::BTreeMap;

use open_shen_types::{DropId, ItemId, MonsterId, RewardId};
use serde::Deserialize;

use crate::table::Row;

/// Official `FishStockType`; ordered as official, `Any` and `Day` sort before `Night`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum FishStockType {
    #[default]
    #[serde(rename = "FISH_STOCK_TYPE_NONE")]
    #[serde(other)]
    None,
    #[serde(rename = "FISH_STOCK_TYPE_ANY")]
    Any,
    #[serde(rename = "FISH_STOCK_TYPE_DAY")]
    Day,
    #[serde(rename = "FISH_STOCK_TYPE_NIGHT")]
    Night,
}

impl FishStockType {
    /// Official 3.4 values, as a fish pool's save part stores them.
    pub const fn code(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Any => 1,
            Self::Day => 2,
            Self::Night => 3,
        }
    }

    pub const fn from_code(code: u32) -> Self {
        match code {
            1 => Self::Any,
            2 => Self::Day,
            3 => Self::Night,
            _ => Self::None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FishStockLimit {
    pub stock_type: FishStockType,
    pub min_num: u32,
    pub max_num: u32,
}

/// `FishPoolExcelConfigData`, keyed by the group script's `fishing_id`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FishPoolRow {
    pub id: u32,
    pub ability_group: String,
    pub team_ability_group: String,
    pub max_num: u32,
    pub stock_limit_list: Vec<FishStockLimit>,
    pub stock_list: Vec<u32>,
    /// Stock id to the fish of that stock the pool always holds.
    pub stock_guarantee: BTreeMap<u32, u32>,
    /// 0 is unlimited.
    pub daily_limit_num: u32,
    pub drop_id_list: Vec<DropId>,
    pub exclude_fish: Vec<u32>,
    pub city_id: u32,
}

impl Row for FishPoolRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `FishExcelConfigData`; official `dropIdList` is server-only, absent from every 7.2 row.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FishRow {
    pub id: u32,
    pub monster_id: MonsterId,
    pub item_id: ItemId,
    pub init_pose: u32,
    pub attract_range: f32,
    pub flee_range: f32,
    pub bite_timeout: u32,
    pub reward_id: RewardId,
    pub drop_id_list: Vec<DropId>,
    pub compound_id: u32,
    pub fish_cate_id: u32,
}

impl FishRow {
    /// Official `FishExcelConfigMgr::isFurnitureFish`.
    pub fn is_furniture(&self) -> bool {
        self.fish_cate_id != 0
    }
}

impl Row for FishRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `FishStockExcelConfigData`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FishStockRow {
    pub id: u32,
    #[serde(rename = "type")]
    pub stock_type: FishStockType,
    /// Fish id to its draw weight.
    pub fish_weight: BTreeMap<u32, u32>,
}

impl Row for FishStockRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// An entry of a bait's `featureList`; the 7.2 rows pad the list with empty entries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FishBaitFeature {
    pub feature_tag: u32,
    pub weight: f32,
    pub bonus_range: f32,
}

/// `FishBaitExcelConfigData`, keyed by the bait's material id.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FishBaitRow {
    pub id: u32,
    pub feature_list: Vec<FishBaitFeature>,
    /// Empty takes any pool.
    pub pool_id_list: Vec<u32>,
}

impl FishBaitRow {
    /// Official `findFishBaitFeature`: the least positive weight, else a zero-weight feature.
    pub fn feature_for(&self, fish_tags: &[u32]) -> Option<FishBaitFeature> {
        let matching = self
            .feature_list
            .iter()
            .filter(|feature| fish_tags.contains(&feature.feature_tag));
        let mut weighted: Option<FishBaitFeature> = None;
        let mut attract_only: Option<FishBaitFeature> = None;
        for feature in matching {
            if feature.weight > 0.0 {
                if weighted.is_none_or(|best| feature.weight < best.weight) {
                    weighted = Some(*feature);
                }
            } else if attract_only.is_none() {
                attract_only = Some(*feature);
            }
        }

        weighted.or(attract_only)
    }
}

impl Row for FishBaitRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_7_2_pool_row_reads_its_stocks_guarantee_limit_and_city() {
        let row: FishPoolRow = serde_json::from_str(
            r#"{"abilityGroup": "Avatar_Fishing", "cityId": 2, "dailyLimitNum": 50,
                "dropIdList": [21600001], "excludeFish": [1019], "id": 10006, "maxNum": 5,
                "poolNameTextMapHash": 2305443361, "stockGuarantee": {"1000043": 2},
                "stockLimitList": [{"maxNum": 7, "minNum": 5, "stockType": "FISH_STOCK_TYPE_DAY"},
                                   {"stockType": "FISH_STOCK_TYPE_NIGHT"}],
                "stockList": [1000041, 1000042], "teamAbilityGroup": "Avatar_Fishing_OnTeam"}"#,
        )
        .unwrap();

        assert_eq!(row.key(), 10006);
        assert_eq!(
            (row.ability_group.as_str(), row.team_ability_group.as_str()),
            ("Avatar_Fishing", "Avatar_Fishing_OnTeam")
        );
        assert_eq!((row.max_num, row.daily_limit_num, row.city_id), (5, 50, 2));
        assert_eq!(row.stock_list, [1000041, 1000042]);
        assert_eq!(row.stock_guarantee, BTreeMap::from([(1000043, 2)]));
        assert_eq!(row.drop_id_list, [DropId(21600001)]);
        assert_eq!(row.exclude_fish, [1019]);
        let day = FishStockLimit {
            stock_type: FishStockType::Day,
            min_num: 5,
            max_num: 7,
        };
        let night = FishStockLimit {
            stock_type: FishStockType::Night,
            ..FishStockLimit::default()
        };
        assert_eq!(row.stock_limit_list, [day, night]);
    }

    #[test]
    fn a_7_2_fish_row_reads_its_monster_ranges_reward_and_furniture_kind() {
        let row: FishRow = serde_json::from_str(
            r#"{"attractRange": 2.4, "biteTimeout": 5, "bonusWidth": 36, "compoundId": 1013,
                "fishCateId": 4, "fleeRange": 1.0, "hp": 40, "id": 1, "initPose": 1,
                "itemId": 131000, "monsterId": 28040201, "rewardId": 242001, "skillId": [2010]}"#,
        )
        .unwrap();

        assert_eq!(row.key(), 1);
        assert_eq!(row.monster_id, MonsterId(28040201));
        assert_eq!((row.attract_range, row.flee_range), (2.4, 1.0));
        assert_eq!((row.bite_timeout, row.init_pose), (5, 1));
        assert_eq!(row.reward_id, RewardId(242001));
        assert_eq!((row.compound_id, row.item_id), (1013, ItemId(131000)));
        assert!(row.is_furniture());
        assert!(row.drop_id_list.is_empty());
    }

    #[test]
    fn a_stock_row_reads_its_type_and_fish_weights() {
        let row: FishStockRow = serde_json::from_str(
            r#"{"fishWeight": {"1": 50, "2": 80}, "id": 1, "type": "FISH_STOCK_TYPE_DAY"}"#,
        )
        .unwrap();

        assert_eq!(row.key(), 1);
        assert_eq!(row.stock_type, FishStockType::Day);
        assert_eq!(row.fish_weight, BTreeMap::from([(1, 50), (2, 80)]));
    }

    #[test]
    fn stock_type_codes_round_trip_and_an_unknown_code_is_none() {
        for stock_type in [FishStockType::Any, FishStockType::Day, FishStockType::Night] {
            assert_eq!(FishStockType::from_code(stock_type.code()), stock_type);
        }
        assert_eq!(FishStockType::from_code(9), FishStockType::None);
    }

    fn bait(features: &[(u32, f32)]) -> FishBaitRow {
        let feature_list = features
            .iter()
            .map(|&(feature_tag, weight)| FishBaitFeature {
                feature_tag,
                weight,
                bonus_range: 1.0,
            })
            .collect();
        FishBaitRow {
            id: 111023,
            feature_list,
            pool_id_list: Vec::new(),
        }
    }

    #[test]
    fn a_bait_feature_takes_the_least_positive_weight_of_the_fish_tags() {
        let row = bait(&[(9201, 2.0), (9202, 0.5), (9203, 0.1), (9200, 0.0)]);

        let picked = row.feature_for(&[9200, 9201, 9202]).unwrap();
        assert_eq!((picked.feature_tag, picked.weight), (9202, 0.5));
    }

    #[test]
    fn a_zero_weight_feature_only_attracts_when_nothing_weighted_matches() {
        let row = bait(&[(9201, 1.0), (9200, 0.0), (0, 0.0)]);

        assert_eq!(row.feature_for(&[9200]).unwrap().feature_tag, 9200);
        assert_eq!(row.feature_for(&[9300]), None);
    }

    #[test]
    fn a_7_2_bait_row_reads_its_features_and_padding() {
        let row: FishBaitRow = serde_json::from_str(
            r#"{"featureList": [{"bonusRange": 1.0, "featureTag": 9201, "weight": 1.0},
                                {"bonusRange": 1.0, "featureTag": 9200}, {}, {}],
                "id": 111023, "sort": 2, "poolIdList": [20001]}"#,
        )
        .unwrap();

        assert_eq!(row.key(), 111023);
        assert_eq!(row.feature_list.len(), 4);
        assert_eq!(row.pool_id_list, [20001]);
        assert_eq!(row.feature_for(&[9201]).unwrap().weight, 1.0);
        assert_eq!(row.feature_for(&[9200]).unwrap().bonus_range, 1.0);
    }
}
