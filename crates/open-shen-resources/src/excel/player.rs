use open_shen_types::{AvatarId, ItemCount, ItemId, MainQuestId, RewardId};
use serde::{Deserialize, Deserializer};

use crate::excel::item_counts;
use crate::table::Row;

/// `exp` is what level `level` needs to reach the next; the last level carries none.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlayerLevelRow {
    pub level: u32,
    pub exp: u32,
    pub reward_id: RewardId,
    pub unlock_world_level: u32,
    pub expedition_limit_add: u32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OpenStateRow {
    pub id: u32,
    pub default_state: bool,
    pub allow_client_open: bool,
    #[serde(deserialize_with = "open_state_conds")]
    pub cond: Vec<OpenStateCond>,
}

/// `{"condType": "OPEN_STATE_COND_QUEST", "param": 2010001}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OpenStateCond {
    pub cond_type: OpenStateCondType,
    pub param: u32,
    pub param2: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum OpenStateCondType {
    #[default]
    #[serde(rename = "OPEN_STATE_COND_NONE")]
    None,
    #[serde(rename = "OPEN_STATE_COND_PLAYER_LEVEL")]
    PlayerLevel,
    #[serde(rename = "OPEN_STATE_COND_QUEST")]
    Quest,
    #[serde(rename = "OPEN_STATE_COND_PARENT_QUEST")]
    ParentQuest,
    #[serde(rename = "OPEN_STATE_OFFERING_LEVEL")]
    OfferingLevel,
    #[serde(rename = "OPEN_STATE_CITY_REPUTATION_LEVEL")]
    CityReputationLevel,
    #[serde(rename = "OPEN_STATE_COND_GCG_LEVEL")]
    GcgLevel,
    #[serde(rename = "OPEN_STATE_TRIBAL_REPUTATION_FINISH_NUM")]
    TribalReputationFinishNum,
    #[serde(rename = "OPEN_STATE_COND_PLAYER_BEYOND_LEVEL")]
    PlayerBeyondLevel,
    #[serde(other)]
    Unknown,
}

/// The dump pads `cond` to ten entries with `{}`; those are dropped here.
fn open_state_conds<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<OpenStateCond>, D::Error> {
    let mut conds = Vec::<OpenStateCond>::deserialize(deserializer)?;
    conds.retain(|cond| cond.cond_type != OpenStateCondType::None);
    Ok(conds)
}

/// `PlayerLevelLockExcelConfigData`; the first row, world level 0, is the cap before any unlock.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LevelLockRow {
    pub world_level: u32,
    pub player_level_upper_limit: u32,
    pub unlock_player_level: u32,
    pub unlock_main_quest_id: MainQuestId,
}

/// `unlock_param` is what `unlock_type` names: an avatar, costume, item or main quest id.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProfilePictureRow {
    pub id: u32,
    /// The 7.2 dump scrambles the key; its values name themselves.
    #[serde(alias = "FBFBNKHLFAO")]
    pub unlock_type: ProfilePictureUnlockType,
    pub unlock_param: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ProfilePictureUnlockType {
    #[default]
    None,
    #[serde(rename = "PROFILE_PICTURE_UNLOCK_BY_DEFAULT")]
    ByDefault,
    #[serde(rename = "PROFILE_PICTURE_UNLOCK_BY_AVATAR")]
    ByAvatar,
    #[serde(rename = "PROFILE_PICTURE_UNLOCK_BY_COSTUME")]
    ByCostume,
    #[serde(rename = "PROFILE_PICTURE_UNLOCK_BY_ITEM")]
    ByItem,
    #[serde(rename = "PROFILE_PICTURE_UNLOCK_BY_PARENT_QUEST")]
    ByParentQuest,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OverflowTransformRow {
    pub transform_id: ItemId,
    pub transform_base_count: u32,
    #[serde(deserialize_with = "item_counts")]
    pub transform_results: Vec<ItemCount>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarHeroEntityRow {
    pub avatar_id: AvatarId,
}

impl Row for PlayerLevelRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.level
    }
}

impl Row for OpenStateRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for LevelLockRow {
    type Key = u32;
    const ZERO_KEY_VALID: bool = true;
    fn key(&self) -> u32 {
        self.world_level
    }
}

impl Row for ProfilePictureRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for OverflowTransformRow {
    type Key = ItemId;
    fn key(&self) -> ItemId {
        self.transform_id
    }
}

impl Row for AvatarHeroEntityRow {
    type Key = AvatarId;
    fn key(&self) -> AvatarId {
        self.avatar_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Table;

    #[test]
    fn open_state_conds_drop_the_padding_entries_and_keep_the_rest_in_order() {
        let row: OpenStateRow = serde_json::from_str(
            r#"{"id": 1102, "allowClientOpen": true, "cond": [
                {"condType": "OPEN_STATE_COND_PLAYER_LEVEL", "param": 20}, {},
                {"condType": "OPEN_STATE_COND_QUEST", "param": 35602, "param2": 1}, {}, {}]}"#,
        )
        .unwrap();

        assert!(row.allow_client_open);
        assert!(!row.default_state);
        let conds: Vec<_> = row
            .cond
            .iter()
            .map(|cond| (cond.cond_type, cond.param, cond.param2))
            .collect();
        assert_eq!(
            conds,
            [
                (OpenStateCondType::PlayerLevel, 20, 0),
                (OpenStateCondType::Quest, 35602, 1),
            ]
        );
    }

    #[test]
    fn an_open_state_row_with_only_padding_has_no_conds() {
        let row: OpenStateRow =
            serde_json::from_str(r#"{"id": 3, "defaultState": true, "cond": [{}, {}, {}]}"#)
                .unwrap();

        assert!(row.default_state);
        assert!(row.cond.is_empty());
    }

    #[test]
    fn an_unknown_open_state_cond_type_is_kept_as_unknown() {
        let row: OpenStateRow = serde_json::from_str(
            r#"{"id": 9, "cond": [{"condType": "OPEN_STATE_COND_FROM_A_LATER_CLIENT"}]}"#,
        )
        .unwrap();

        assert_eq!(row.cond[0].cond_type, OpenStateCondType::Unknown);
    }

    #[test]
    fn overflow_transform_results_drop_the_empty_entries() {
        let row: OverflowTransformRow = serde_json::from_str(
            r#"{"transformBaseCount": 1, "transformId": 102,
                "transformResults": [{"count": 10, "id": 202}, {}, {}]}"#,
        )
        .unwrap();

        assert_eq!(row.transform_id, ItemId(102));
        assert_eq!(row.transform_base_count, 1);
        assert_eq!(
            row.transform_results,
            [ItemCount {
                item: ItemId(202),
                count: 10
            }]
        );
    }

    #[test]
    fn a_7_2_profile_picture_row_reads_its_obfuscated_unlock_type() {
        let row: ProfilePictureRow = serde_json::from_str(
            r#"{"FBFBNKHLFAO": "PROFILE_PICTURE_UNLOCK_BY_AVATAR", "GEMAPGHIKKG": 10000005,
                "iconPath": "UI_AvatarIcon_PlayerBoy_Circle", "id": 1, "priority": 1,
                "unlockParam": 10000005}"#,
        )
        .unwrap();
        let named: ProfilePictureRow = serde_json::from_str(
            r#"{"id": 900003, "unlockType": "PROFILE_PICTURE_UNLOCK_BY_DEFAULT"}"#,
        )
        .unwrap();

        assert_eq!(
            (row.id, row.unlock_type, row.unlock_param),
            (1, ProfilePictureUnlockType::ByAvatar, 10000005)
        );
        assert_eq!(named.unlock_type, ProfilePictureUnlockType::ByDefault);
    }

    #[test]
    fn the_level_lock_row_of_world_level_zero_is_kept() {
        let rows: Vec<LevelLockRow> = serde_json::from_str(
            r#"[{"playerLevelUpperLimit": 20},
                {"playerLevelUpperLimit": 25, "unlockPlayerLevel": 20, "worldLevel": 1}]"#,
        )
        .unwrap();

        let table = Table::from_rows("test", rows).unwrap();

        assert_eq!(table.get(0).unwrap().player_level_upper_limit, 20);
        assert_eq!(table.get(1).unwrap().unlock_player_level, 20);
    }
}
