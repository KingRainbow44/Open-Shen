use open_shen_types::{GroupId, ItemId, MainQuestId, MonsterId, QuestId, RewardId};
use serde::{Deserialize, Deserializer};

use super::watcher::TriggerConfig;
use crate::table::Row;

/// `ExploreAreaTotalExpExcelConfigData`: the points that make a level 1 area 100%.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ExploreAreaTotalRow {
    #[serde(rename = "areaID")]
    pub area_id: u32,
    #[serde(rename = "totalExp")]
    pub total_exp: u32,
    /// The area's share of its city's reputation percent; 0 outside sectional cities.
    #[serde(rename = "reputationRatio")]
    pub reputation_ratio: f32,
}

impl Row for ExploreAreaTotalRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.area_id
    }
}

/// `ReputationCityExcelConfigData`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReputationCityRow {
    pub city_id: u32,
    /// The official `OpenStateType` name, `OPEN_STATE_CITY_REPUATION_MENGDE` (sic).
    pub open_state: String,
    pub explore_area_vec: Vec<u32>,
    /// The item a reward grants to pay this city's reputation exp.
    pub virtual_item_id: ItemId,
}

impl Row for ReputationCityRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.city_id
    }
}

/// `ReputationLevelExcelConfigData`; the last level of a city has no `nextLevelExp`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReputationLevelRow {
    pub city_id: u32,
    pub level: u32,
    pub next_level_exp: u32,
    pub reward_id: RewardId,
}

impl Row for ReputationLevelRow {
    type Key = (u32, u32);

    fn key(&self) -> (u32, u32) {
        (self.city_id, self.level)
    }
}

/// `ReputationExploreExcelConfigData`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReputationExploreRow {
    pub explore_id: u32,
    pub city_id: u32,
    /// The city's explore percent this reward needs.
    pub explore_progress: u32,
    pub reward_id: RewardId,
}

impl Row for ReputationExploreRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.explore_id
    }
}

/// `ReputationQuestExcelConfigData`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReputationQuestRow {
    pub city_id: u32,
    pub parent_quest_id: MainQuestId,
    pub reward_id: RewardId,
}

impl Row for ReputationQuestRow {
    type Key = MainQuestId;

    fn key(&self) -> MainQuestId {
        self.parent_quest_id
    }
}

/// `InvestigationConfigData`: one handbook chapter.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InvestigationRow {
    pub id: u32,
    pub city_id: u32,
    pub unlock_level: u32,
    /// An official `OpenStateType` name, or empty.
    pub unlock_open_state_type: String,
    pub reward_id: RewardId,
    pub is_reward_empty: bool,
    /// The chapters that open only once this one's reward is taken.
    pub next_investigation_id_list: Vec<u32>,
}

impl Row for InvestigationRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `InvestigationTargetConfigData`: one goal of a chapter, tracked as a watcher.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InvestigationTargetRow {
    pub id: u32,
    pub investigation_id: u32,
    /// The id the client names the target by; not a quest the player takes.
    pub quest_id: QuestId,
    pub progress: u32,
    pub reward_id: RewardId,
    pub trigger_config: TriggerConfig,
    pub is_disuse: bool,
}

impl Row for InvestigationTargetRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `InvestigationMonsterConfigData`: one enemy of the handbook's enemy list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InvestigationMonsterRow {
    pub id: u32,
    pub city_id: u32,
    pub monster_id_list: Vec<MonsterId>,
    pub group_id_list: Vec<GroupId>,
    /// 0 when the enemy needs no quest.
    pub unlock_parent_quest_id: MainQuestId,
    pub unlock_wq_parent_quest_id_list: Vec<MainQuestId>,
    pub map_mark_create_type: MapMarkCreateType,
    pub map_mark_create_condition: MapMarkCreateCondition,
}

impl Row for InvestigationMonsterRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// When the enemy list may put the enemy on the map; `NerverCreate` (sic) never does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum MapMarkCreateType {
    #[serde(rename = "NerverCreate")]
    NeverCreate,
    /// The pack leaves this one out, so a row with no type is on the map once unlocked.
    #[default]
    AfterUnlock,
    ExtraConditions,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MapMarkCreateCondition {
    pub condition_type: MapMarkConditionType,
    pub condition_param: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum MapMarkConditionType {
    #[default]
    Invalid,
    #[serde(rename = "PlayerLevelGE")]
    PlayerLevelAtLeast,
    #[serde(other)]
    Unknown,
}

/// `ReputationEntranceExcelConfigData`: what opens one page of a city's reputation menu.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReputationEntranceRow {
    pub city_id: u32,
    pub entrance_id: ReputationEntrance,
    /// Padding dropped; every cond must hold.
    #[serde(deserialize_with = "entrance_conds")]
    pub cond_vec: Vec<EntranceCond>,
}

impl Row for ReputationEntranceRow {
    type Key = (u32, ReputationEntrance);

    fn key(&self) -> (u32, ReputationEntrance) {
        (self.city_id, self.entrance_id)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum ReputationEntrance {
    #[default]
    #[serde(rename = "REPUTATION_ENTRANCE_NONE")]
    None,
    #[serde(rename = "REPUTATION_ENTRANCE_HUNTER")]
    Hunter,
    #[serde(rename = "REPUTATION_ENTRANCE_REQUEST")]
    Request,
    #[serde(rename = "REPUTATION_ENTRANCE_EXPLORE")]
    Explore,
    #[serde(rename = "REPUTATION_ENTRANCE_QUEST")]
    Quest,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct EntranceCond {
    #[serde(rename = "type")]
    pub kind: EntranceCondType,
    pub param1: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum EntranceCondType {
    #[default]
    #[serde(rename = "REPUTATION_ENTRANCE_COND_NONE")]
    None,
    #[serde(rename = "REPUTATION_ENTRANCE_COND_QUEST")]
    Quest,
    #[serde(rename = "REPUTATION_ENTRANCE_COND_REPUTATION_LEVEL")]
    ReputationLevel,
    #[serde(rename = "REPUTATION_ENTRANCE_COND_PLAYER_LEVEL")]
    PlayerLevel,
    #[serde(other)]
    Unknown,
}

fn entrance_conds<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<EntranceCond>, D::Error> {
    let conds = Vec::<EntranceCond>::deserialize(deserializer)?;
    Ok(conds
        .into_iter()
        .filter(|cond| cond.kind != EntranceCondType::None)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_explore_total_reads_its_reputation_ratio() {
        let total: ExploreAreaTotalRow =
            serde_json::from_str(r#"{"areaID": 11, "reputationRatio": 0.23, "totalExp": 333}"#)
                .unwrap();
        let plain: ExploreAreaTotalRow =
            serde_json::from_str(r#"{"areaID": 1, "totalExp": 273}"#).unwrap();

        assert_eq!((total.area_id, total.total_exp), (11, 333));
        assert_eq!(total.reputation_ratio, 0.23);
        assert_eq!(plain.reputation_ratio, 0.0);
    }

    #[test]
    fn a_reputation_level_without_next_level_exp_reads_zero() {
        let level: ReputationLevelRow = serde_json::from_str(
            r#"{"ICGHNGNGAFL": 1686377411, "LBPGCPBMBBK": 3, "OOHICIKJAHN": 3, "cityId": 1,
                "id": 1, "level": 1, "levelNameTextMapHash": 1735528344, "nextLevelExp": 400,
                "requestGroupId": 5, "rewardId": 2010001}"#,
        )
        .unwrap();
        let last: ReputationLevelRow = serde_json::from_str(
            r#"{"cityId": 1, "id": 8, "level": 8, "requestGroupId": 1, "rewardId": 2010008}"#,
        )
        .unwrap();

        assert_eq!(level.key(), (1, 1));
        assert_eq!(level.next_level_exp, 400);
        assert_eq!(level.reward_id, RewardId(2010001));
        assert_eq!(last.next_level_exp, 0);
    }

    #[test]
    fn reputation_city_explore_quest_and_entrance_rows_read_their_7_2_keys() {
        let city: ReputationCityRow = serde_json::from_str(
            r#"{"cityId": 2, "exploreAreaVec": [5, 6, 7, 8, 9],
                "openState": "OPEN_STATE_CITY_REPUATION_LIYUE", "virtualItemId": 317}"#,
        )
        .unwrap();
        let explore: ReputationExploreRow = serde_json::from_str(
            r#"{"cityId": 2, "exploreId": 5, "exploreProgress": 40, "rewardId": 2020032}"#,
        )
        .unwrap();
        let quest: ReputationQuestRow = serde_json::from_str(
            r#"{"cityId": 1, "order": 101, "parentQuestId": 311, "rewardId": 2010041}"#,
        )
        .unwrap();
        let entrance: ReputationEntranceRow = serde_json::from_str(
            r#"{"cityId": 1, "condNameVec": [3583607555, 1141556912],
                "condVec": [{"param1": 2, "type": "REPUTATION_ENTRANCE_COND_REPUTATION_LEVEL"},
                {"param1": 39604, "type": "REPUTATION_ENTRANCE_COND_QUEST"}],
                "entranceId": "REPUTATION_ENTRANCE_REQUEST", "order": 2}"#,
        )
        .unwrap();
        let open: ReputationEntranceRow = serde_json::from_str(
            r#"{"cityId": 1, "condVec": [{}, {}], "entranceId": "REPUTATION_ENTRANCE_EXPLORE"}"#,
        )
        .unwrap();

        assert_eq!(city.open_state, "OPEN_STATE_CITY_REPUATION_LIYUE");
        assert_eq!(city.explore_area_vec, [5, 6, 7, 8, 9]);
        assert_eq!((explore.key(), explore.city_id), (5, 2));
        assert_eq!(explore.explore_progress, 40);
        assert_eq!(quest.key(), MainQuestId(311));
        assert_eq!(quest.reward_id, RewardId(2010041));
        assert_eq!(city.virtual_item_id, ItemId(317));
        assert_eq!(entrance.key(), (1, ReputationEntrance::Request));
        let quest_cond = EntranceCond {
            kind: EntranceCondType::Quest,
            param1: 39604,
        };
        assert_eq!(entrance.cond_vec[1], quest_cond);
        assert_eq!(open.key(), (1, ReputationEntrance::Explore));
        assert!(open.cond_vec.is_empty());
    }

    #[test]
    fn investigation_rows_read_their_7_2_keys() {
        let chapter: InvestigationRow = serde_json::from_str(
            r#"{"cityId": 1, "id": 10001, "rewardId": 450001, "titleTextMapHash": 185388407,
                "unlockLevel": 1, "unlockOpenStateType": "OPEN_ADVENTURE_MANUAL_CITY_MENGDE"}"#,
        )
        .unwrap();
        let target: InvestigationTargetRow = serde_json::from_str(
            r#"{"guide": {"param": [""]}, "id": 60004, "investigationId": 10001, "progress": 1,
                "questId": 6000004, "rewardId": 450104, "sortOrder": 1,
                "triggerConfig": {"paramList": ["1", "2", ""], "triggerType": "TRIGGER_CITY_LEVEL_UP"}}"#,
        )
        .unwrap();
        let monster: InvestigationMonsterRow = serde_json::from_str(
            r#"{"cityId": 1, "groupIdList": [133001313], "id": 6, "monsterIdList": [20040101],
                "mapMarkCreateType": "ExtraConditions", "monsterCategory": "Boss",
                "mapMarkCreateCondition": {"conditionParam": 20, "conditionType": "PlayerLevelGE"},
                "unlockParentQuestId": 396, "unlockWqParentQuestIdList": [70141],
                "BNEGFOBJHDD": [1335.34, 302.68, -1864.05]}"#,
        )
        .unwrap();

        assert_eq!(
            (chapter.id, chapter.city_id, chapter.unlock_level),
            (10001, 1, 1)
        );
        assert_eq!(
            chapter.unlock_open_state_type,
            "OPEN_ADVENTURE_MANUAL_CITY_MENGDE"
        );
        assert_eq!(chapter.reward_id, RewardId(450001));
        assert_eq!((target.id, target.investigation_id), (60004, 10001));
        assert_eq!((target.quest_id, target.progress), (QuestId(6000004), 1));
        assert_eq!(&*target.trigger_config.params[1], "2");
        assert!(!target.is_disuse);
        assert!(!chapter.is_reward_empty);
        assert_eq!(monster.monster_id_list, [MonsterId(20040101)]);
        assert_eq!(monster.group_id_list, [GroupId(133001313)]);
        assert_eq!(monster.unlock_parent_quest_id, MainQuestId(396));
        assert_eq!(monster.unlock_wq_parent_quest_id_list, [MainQuestId(70141)]);
        assert_eq!(
            monster.map_mark_create_type,
            MapMarkCreateType::ExtraConditions
        );
        let condition = MapMarkCreateCondition {
            condition_type: MapMarkConditionType::PlayerLevelAtLeast,
            condition_param: 20,
        };
        assert_eq!(monster.map_mark_create_condition, condition);
    }

    #[test]
    fn a_monster_row_without_a_map_mark_create_type_reads_after_unlock() {
        let andrius: InvestigationMonsterRow = serde_json::from_str(
            r#"{"cityId": 1, "groupIdList": [133002259], "id": 9, "mapMarkCreateCondition": {},
                "monsterCategory": "Boss", "monsterIdList": [29020102], "unlockParentQuestId": 454}"#,
        )
        .unwrap();

        assert_eq!(andrius.map_mark_create_type, MapMarkCreateType::AfterUnlock);
    }
}
