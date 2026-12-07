use open_shen_types::{GroupId, ItemCount, ItemId, MainQuestId, MonsterId, RewardId};
use serde::Deserialize;

use super::exploration::{EntranceCond, ReputationEntrance, entrance_conds};
use super::hunting::HuntingDifficulty;
use super::item_counts;
use crate::table::Row;

/// `TribalReputationExcelConfigData`: one Natlan tribe.
///
/// Post-3.4, its rules are recovered.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TribeRow {
    pub tribe_id: u32,
    pub city_id: u32,
    /// An `OpenStateType` name.
    ///
    /// No 7.2 id is known for the tribal ones.
    pub open_state: String,
    pub explore_area_vec: Vec<u32>,
    /// The item a reward grants to pay this tribe's exp.
    pub virtual_item_id: ItemId,
    /// A bounty win's reward, by difficulty (easy, medium, hard), as the 7.2 client reads it.
    #[serde(rename = "CADGKKNAGKF")]
    pub bounty_reward_ids: Vec<RewardId>,
    /// A donation's reward, as the 7.2 client reads it.
    #[serde(rename = "OAOIJDKDCHM")]
    pub donation_reward_id: RewardId,
}

impl Row for TribeRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.tribe_id
    }
}

/// `TribalReputationLevelExcelConfigData`: levels 0 to 4, the pack leaving out zero values.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TribeLevelRow {
    pub tribe_id: u32,
    pub level: u32,
    pub next_level_exp: u32,
    pub reward_id: RewardId,
}

impl Row for TribeLevelRow {
    type Key = (u32, u32);

    fn key(&self) -> (u32, u32) {
        (self.tribe_id, self.level)
    }
}

/// `TribalReputationExploreExcelConfigData`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TribeExploreRow {
    pub explore_id: u32,
    pub tribe_id: u32,
    /// The percent of the tribe's areas this reward needs.
    pub explore_progress: u32,
    pub reward_id: RewardId,
}

impl Row for TribeExploreRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.explore_id
    }
}

/// `TribalReputationQuestExcelConfigData`.
///
/// Rows have no id, so the parent quest keys them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TribeQuestRow {
    pub tribe_id: u32,
    pub parent_quest_id: MainQuestId,
    pub reward_id: RewardId,
}

impl Row for TribeQuestRow {
    type Key = MainQuestId;

    fn key(&self) -> MainQuestId {
        self.parent_quest_id
    }
}

/// `TribalReputationEntranceExcelConfigData`: a tribe's hunter, donation, explore and quest pages.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TribeEntranceRow {
    pub tribe_id: u32,
    #[serde(rename = "CLBLDHDHKDE")]
    pub entrance: ReputationEntrance,
    /// Padding dropped.
    ///
    /// Every cond must hold.
    #[serde(deserialize_with = "entrance_conds")]
    pub cond_vec: Vec<EntranceCond>,
}

impl Row for TribeEntranceRow {
    type Key = (u32, ReputationEntrance);

    fn key(&self) -> (u32, ReputationEntrance) {
        (self.tribe_id, self.entrance)
    }
}

/// `ReputationCityTotalRewardExcelConfigData`: a city reward for tribes at their max level.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CityTotalRewardRow {
    pub id: u32,
    pub city_id: u32,
    /// Tribes of the city at their max level the row needs.
    #[serde(rename = "LLJPGFLHBBJ")]
    pub finish_num: u32,
    pub reward_id: RewardId,
}

impl Row for CityTotalRewardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `HuntingV2RegionExcelConfigData`: one Natlan bounty board slot.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NatlanBountyRegionRow {
    pub id: u32,
    pub city_id: u32,
    /// `HuntingV2MonsterBundleExcelConfigData` ids.
    ///
    /// One on every 7.2 row.
    #[serde(rename = "GKBGLPFNIHO")]
    pub bundle_ids: Vec<u32>,
    /// The board's group, named by the difficulty pick.
    pub group_id: GroupId,
    /// x, y, z.
    pub center_pos_list: Vec<f32>,
}

impl Row for NatlanBountyRegionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `HuntingV2MonsterExcelConfigData`: a bundle's bounty at one difficulty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NatlanBountyMonsterRow {
    pub id: u32,
    #[serde(rename = "KDCPEOJMFPD")]
    pub bundle_id: u32,
    pub difficulty: HuntingDifficulty,
    pub level: u32,
    pub limit_time: u32,
    pub revise_level_id: u32,
    #[serde(rename = "DBHGLFOFDIE")]
    pub affixes: Vec<u32>,
}

impl Row for NatlanBountyMonsterRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `HuntingV2MonsterBundleExcelConfigData`: the monster a board slot hunts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NatlanBountyBundleRow {
    pub id: u32,
    pub monster_id: MonsterId,
    #[serde(rename = "DBHGLFOFDIE")]
    pub affixes: Vec<u32>,
}

impl Row for NatlanBountyBundleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ReputationDonationExcelConfigData`: one row a city's donation page may offer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DonationRow {
    #[serde(rename = "DNAFEFBFCHH")]
    pub id: u32,
    pub city_id: u32,
    #[serde(deserialize_with = "item_counts")]
    pub cost_item_list: Vec<ItemCount>,
}

impl Row for DonationRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tribe_rows_read_their_7_2_keys() {
        let tribe: TribeRow = serde_json::from_str(
            r#"{"cityId": 6, "exploreAreaVec": [46], "order": 2, "tribeId": 1,
                "openState": "OPEN_STATE_TRIBAL_REPUTATION_HOOKWALKER", "virtualItemId": 319}"#,
        )
        .unwrap();
        let first: TribeLevelRow =
            serde_json::from_str(r#"{"id": 1, "nextLevelExp": 500, "tribeId": 1}"#).unwrap();
        let last: TribeLevelRow =
            serde_json::from_str(r#"{"id": 30, "level": 4, "rewardId": 2060064, "tribeId": 6}"#)
                .unwrap();
        let explore: TribeExploreRow = serde_json::from_str(
            r#"{"exploreId": 1, "exploreProgress": 20, "rewardId": 2060101, "tribeId": 1}"#,
        )
        .unwrap();
        let quest: TribeQuestRow = serde_json::from_str(
            r#"{"order": 100, "parentQuestId": 15000, "rewardId": 2060108, "tribeId": 1}"#,
        )
        .unwrap();

        assert_eq!((tribe.key(), tribe.city_id), (1, 6));
        assert_eq!(tribe.explore_area_vec, [46]);
        assert_eq!(tribe.virtual_item_id, ItemId(319));
        assert_eq!(first.key(), (1, 0));
        assert_eq!(first.next_level_exp, 500);
        assert_eq!(last.key(), (6, 4));
        assert_eq!(
            (last.next_level_exp, last.reward_id),
            (0, RewardId(2060064))
        );
        assert_eq!((explore.key(), explore.explore_progress), (1, 20));
        assert_eq!(quest.key(), MainQuestId(15000));
        assert_eq!(quest.tribe_id, 1);
    }

    #[test]
    fn natlan_bounty_rows_read_their_obfuscated_7_2_keys() {
        use super::super::exploration::EntranceCondType;

        let hunter: TribeEntranceRow = serde_json::from_str(
            r#"{"CLBLDHDHKDE": "REPUTATION_ENTRANCE_HUNTER", "condNameVec": [913739503],
                "condVec": [{"param1": 1,
                "type": "REPUTATION_ENTRANCE_COND_TRIBAL_REPUTATION_LEVEL"}],
                "iconName": "UI_ReputationPic_Natlan_Hookwalker_1", "id": 1, "tribeId": 1}"#,
        )
        .unwrap();
        let donation: TribeEntranceRow = serde_json::from_str(
            r#"{"CLBLDHDHKDE": "REPUTATION_ENTRANCE_DONATION", "condVec": [{}], "id": 2,
                "tribeId": 1}"#,
        )
        .unwrap();
        let region: NatlanBountyRegionRow = serde_json::from_str(
            r#"{"FJEMPICPCKO": 100, "GKBGLPFNIHO": [10001], "centerPosList": [-2198.2, 250.0,
                7735.6], "centerRadius": 40, "cityId": 6, "groupId": 133503164, "id": 101}"#,
        )
        .unwrap();

        assert_eq!(hunter.key(), (1, ReputationEntrance::Hunter));

        let level = EntranceCond {
            kind: EntranceCondType::TribalReputationLevel,
            param1: 1,
        };

        assert_eq!(hunter.cond_vec, [level]);
        assert_eq!(donation.key(), (1, ReputationEntrance::Donation));
        assert!(donation.cond_vec.is_empty());

        assert_eq!((region.key(), region.city_id), (101, 6));
        assert_eq!(region.bundle_ids, [10001]);
    }

    #[test]
    fn natlan_bounty_monster_rows_read_their_obfuscated_7_2_keys() {
        let hard: NatlanBountyMonsterRow = serde_json::from_str(
            r#"{"DBHGLFOFDIE": [1123], "KDCPEOJMFPD": 10001,
                "difficulty": "HUNTING_DIFFICULTY_HARD", "id": 1003, "level": 1,
                "limitTime": 600, "reviseLevelId": 1005}"#,
        )
        .unwrap();
        let easy: NatlanBountyMonsterRow = serde_json::from_str(
            r#"{"DBHGLFOFDIE": [1121], "KDCPEOJMFPD": 10001, "id": 1001, "level": 1,
                "limitTime": 600, "reviseLevelId": 1003}"#,
        )
        .unwrap();
        let bundle: NatlanBountyBundleRow = serde_json::from_str(
            r#"{"DBHGLFOFDIE": [4072, 1139, 4012, 1115], "id": 10001,
                "monsterId": 21020801, "newsTextTextMapHash": 3055339234}"#,
        )
        .unwrap();
        let region: NatlanBountyRegionRow = serde_json::from_str(
            r#"{"GKBGLPFNIHO": [10001], "centerPosList": [-2198.2, 250.0, 7735.6],
                "cityId": 6, "groupId": 133503164, "id": 101}"#,
        )
        .unwrap();
        let tribe: TribeRow = serde_json::from_str(
            r#"{"CADGKKNAGKF": [2060104, 2060105, 2060106], "OAOIJDKDCHM": 2060107,
                "cityId": 6, "tribeId": 1, "virtualItemId": 319}"#,
        )
        .unwrap();

        assert_eq!(hard.key(), 1003);
        assert_eq!(
            (hard.bundle_id, hard.difficulty, hard.level, hard.limit_time),
            (10001, HuntingDifficulty::Hard, 1, 600)
        );
        assert_eq!(
            (hard.revise_level_id, hard.affixes.as_slice()),
            (1005, &[1123][..])
        );
        assert_eq!(easy.difficulty, HuntingDifficulty::Easy);
        assert_eq!(bundle.key(), 10001);
        assert_eq!(bundle.monster_id, MonsterId(21020801));
        assert_eq!(bundle.affixes, [4072, 1139, 4012, 1115]);
        assert_eq!(region.group_id, GroupId(133503164));
        assert_eq!(region.center_pos_list, [-2198.2, 250.0, 7735.6]);

        let rewards = [2060104, 2060105, 2060106].map(RewardId);
        assert_eq!(tribe.bounty_reward_ids, rewards);
        assert_eq!(tribe.donation_reward_id, RewardId(2060107));
    }

    #[test]
    fn donation_rows_read_their_obfuscated_7_2_keys() {
        let row: DonationRow = serde_json::from_str(
            r#"{"DNAFEFBFCHH": 1006, "HCGOAMBFGDM": 10, "cityId": 6,
                "costItemList": [{"count": 5, "id": 101250}]}"#,
        )
        .unwrap();

        assert_eq!((row.key(), row.city_id), (1006, 6));
        let cost = ItemCount { item: ItemId(101250), count: 5 };
        assert_eq!(row.cost_item_list, [cost]);
    }

    #[test]
    fn city_total_reward_rows_read_their_obfuscated_7_2_key() {
        let row: CityTotalRewardRow = serde_json::from_str(
            r#"{"KODFINONKBK": 33507, "LLJPGFLHBBJ": 6, "cityId": 6, "id": 6,
                "rewardId": 2060006}"#,
        )
        .unwrap();

        assert_eq!((row.key(), row.city_id, row.finish_num), (6, 6, 6));
        assert_eq!(row.reward_id, RewardId(2060006));
    }
}
