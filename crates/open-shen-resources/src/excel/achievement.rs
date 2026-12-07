use open_shen_types::{ConfigId, GroupId, ItemId, MainQuestId, RewardId, SceneId};
use serde::Deserialize;

use super::watcher::TriggerConfig;
use crate::table::Row;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AchievementRow {
    pub id: u32,
    /// 0 for the 7.2 rows that omit it, which is a real goal.
    pub goal_id: u32,
    pub trigger_config: TriggerConfig,
    pub progress: u32,
    pub finish_reward_id: RewardId,
    pub is_disuse: bool,
    pub is_delete_watcher_after_finish: bool,
    /// The previous stage of a chain.
    ///
    /// 0 for a first stage or a lone achievement.
    pub pre_stage_achievement_id: u32,
}

impl Row for AchievementRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AchievementGoalRow {
    pub id: u32,
    /// 0 for a goal with no reward.
    pub finish_reward_id: RewardId,
}

impl Row for AchievementGoalRow {
    type Key = u32;
    /// The 7.2 table's first row omits `id`: it is goal 0, which achievements name.
    const ZERO_KEY_VALID: bool = true;

    fn key(&self) -> u32 {
        self.id
    }
}

/// A row without `countType` reads as `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
pub enum AnimalCodexCountType {
    #[default]
    #[serde(rename = "CODEX_COUNT_TYPE_NONE")]
    None,
    #[serde(rename = "CODEX_COUNT_TYPE_KILL")]
    Kill,
    #[serde(rename = "CODEX_COUNT_TYPE_FISH")]
    Fish,
    #[serde(rename = "CODEX_COUNT_TYPE_CAPTURE")]
    Capture,
    #[serde(other)]
    Unknown,
}

impl AnimalCodexCountType {
    /// The value `UNLOCK_SPECIFIC_ANIMAL_CODEX` params name.
    ///
    /// `Unknown` is 0.
    pub const fn code(self) -> u32 {
        match self {
            Self::None | Self::Unknown => 0,
            Self::Kill => 1,
            Self::Fish => 2,
            Self::Capture => 3,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AnimalCodexRow {
    pub id: u32,
    /// The monsters' `describeId`.
    ///
    /// A seen animal looks it up by creature describe id instead.
    pub describe_id: u32,
    pub count_type: AnimalCodexCountType,
    pub is_seen_active: bool,
    pub is_disuse: bool,
}

impl Row for AnimalCodexRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeaponCodexRow {
    pub id: u32,
    pub weapon_id: ItemId,
    pub is_disuse: bool,
}

impl Row for WeaponCodexRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MaterialCodexRow {
    pub id: u32,
    pub material_id: ItemId,
    pub is_disuse: bool,
}

impl Row for MaterialCodexRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuestCodexRow {
    pub id: u32,
    pub parent_quest_id: MainQuestId,
    pub is_disuse: bool,
}

impl Row for QuestCodexRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ViewCodexRow {
    pub id: u32,
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    pub is_disuse: bool,
}

impl Row for ViewCodexRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PushTipsCodexRow {
    pub id: u32,
    pub push_tip_id: u32,
    pub is_disuse: bool,
}

impl Row for PushTipsCodexRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BooksCodexRow {
    pub id: u32,
    pub is_disuse: bool,
}

impl Row for BooksCodexRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// One artifact set at one rank.
///
/// Its per-slot artifact ids are not read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReliquaryCodexRow {
    pub id: u32,
    /// An artifact row's `setId`.
    pub suit_id: u32,
    /// An artifact row's `rankLevel`.
    pub level: u32,
    pub is_disuse: bool,
}

impl Row for ReliquaryCodexRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Table;
    use crate::{TypeName, WatcherTriggerType};

    #[test]
    fn an_achievement_row_reads_its_watcher_and_flags() {
        let json = r#"{"finishRewardId": 800001, "goalId": 1, "id": 80001,
            "isDeleteWatcherAfterFinish": true, "orderId": 1, "preStageAchievementId": 80000,
            "progress": 1,
            "triggerConfig": {"paramList": ["70510009", "", "", ""],
            "triggerType": "TRIGGER_GADGET_INTERACTABLE"}}"#;

        let row: AchievementRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.goal_id, row.progress), (80001, 1, 1));
        assert_eq!(row.finish_reward_id, RewardId(800_001));
        assert_eq!(
            row.trigger_config.trigger,
            TypeName::Known(WatcherTriggerType::GadgetInteractable)
        );
        assert!(row.is_delete_watcher_after_finish);
        assert!(!row.is_disuse);
        assert_eq!(row.pre_stage_achievement_id, 80000);
    }

    #[test]
    fn a_goal_row_without_an_id_loads_as_goal_0() {
        let rows: Vec<AchievementGoalRow> =
            serde_json::from_str(r#"[{"orderId": 1}, {"finishRewardId": 890073, "id": 74}]"#)
                .unwrap();

        let table = Table::from_rows("AchievementGoalExcelConfigData.json", rows).unwrap();

        assert_eq!(table.len(), 2);
        assert_eq!(table.get(0).unwrap().finish_reward_id, RewardId(0));
        assert_eq!(table.get(74).unwrap().finish_reward_id, RewardId(890_073));
    }

    #[test]
    fn count_types_read_their_official_codes() {
        let json = r#"["CODEX_COUNT_TYPE_KILL", "CODEX_COUNT_TYPE_FISH",
            "CODEX_COUNT_TYPE_CAPTURE", "CODEX_COUNT_TYPE_FROM_8_0"]"#;

        let kinds: Vec<AnimalCodexCountType> = serde_json::from_str(json).unwrap();

        let codes: Vec<u32> = kinds.iter().map(|kind| kind.code()).collect();
        assert_eq!(codes, [1, 2, 3, 0]);
        assert_eq!(AnimalCodexCountType::default().code(), 0);
    }

    #[test]
    fn books_and_reliquary_codex_rows_read_their_keys() {
        let book = r#"{"id": 50030009, "isDisuse": true, "materialId": 101557,
            "sortOrder": 4079}"#;
        let set = r#"{"capId": 60130, "cupId": 60110, "flowerId": 60140, "id": 30106001,
            "leatherId": 60120, "level": 1, "sandId": 60150, "sortOrder": 1, "suitId": 10010}"#;

        let book: BooksCodexRow = serde_json::from_str(book).unwrap();
        let set: ReliquaryCodexRow = serde_json::from_str(set).unwrap();

        assert_eq!((book.id, book.is_disuse), (50_030_009, true));
        assert_eq!((set.id, set.suit_id, set.level), (30_106_001, 10_010, 1));
        assert!(!set.is_disuse);
    }

    #[test]
    fn a_view_codex_row_keys_its_viewpoint_by_scene_group_and_config() {
        let json = r#"{"cityId": 1, "configId": 635001, "groupId": 133003635,
            "id": 70100001, "sceneId": 3, "sortOrder": 2}"#;

        let row: ViewCodexRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.scene_id, SceneId(3));
        assert_eq!(row.group_id, GroupId(133_003_635));
        assert_eq!(row.config_id, ConfigId(635_001));
    }
}
