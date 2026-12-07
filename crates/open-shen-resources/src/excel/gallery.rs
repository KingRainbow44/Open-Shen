use open_shen_types::{ConfigId, GroupId, ItemId, SceneId};
use serde::Deserialize;

use crate::table::Row;

/// `GalleryExcelConfigData`, named fields only.
///
/// The scrambled ones are skipped.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GalleryRow {
    pub id: u32,
    /// `GALLERY_TYPE_GENERAL` and the other gallery type names.
    #[serde(rename = "type")]
    pub gallery_type: String,
    /// 0 on four 7.2 rows, three of them home galleries.
    ///
    /// There is no wildcard scene.
    pub scene_id: SceneId,
    pub control_group_id: GroupId,
    /// Registered as dynamic groups on a world scene while the gallery runs.
    pub group_id: Vec<GroupId>,
    pub is_disable_group_default_revise_level: bool,
    /// A home gallery's group piece, whose group config names the gallery's group per scene.
    pub group_furniture_id: ItemId,
    pub can_interrupt_by_client: bool,
    /// 0 runs until Lua or the client stops it.
    #[serde(rename = "duration")]
    pub duration_secs: u32,
    pub is_enable_single_prepare: bool,
    #[serde(rename = "singlePrepareTime")]
    pub single_prepare_secs: u32,
    /// 3.4's co-op prepare flag: its rows match this column, not the input-in-prepare one.
    pub is_enable_mp_prepare: bool,
    #[serde(rename = "mpPrepareTime")]
    pub mp_prepare_secs: u32,
    pub revive_point_group_id: GroupId,
    pub revive_point_config_id: ConfigId,
    /// Kind-specific.
    ///
    /// A luminance stone challenge's is `["7:100,9:100", "8:500", "300", ""]`.
    pub param: Vec<String>,
    /// Ability group names: the first two go on at the start, all four come off at the stop.
    pub ability_group_list: Vec<String>,
    pub team_ability_group_list: Vec<String>,
    pub selectable_ability_groups: Vec<String>,
    pub selectable_team_ability_group_list: Vec<String>,
}

impl Row for GalleryRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gallery_row_reads_its_named_fields_and_skips_the_scrambled_ones() {
        let json = r#"{"canInterruptByClient": true, "controlGroupId": 133003788,
            "duration": 150, "EBMLBCOOLME": "SINGLE", "groupId": [133003788], "id": 1001,
            "isDisableGroupDefaultReviseLevel": true, "isEnableMpPrepare": true,
            "param": ["70350172:0", "3", "", ""],
            "isEnableSinglePrepare": true, "revivePointConfigId": 795002,
            "revivePointGroupId": 133003795, "sceneId": 3, "singlePrepareTime": 10,
            "type": "GALLERY_TYPE_BALLOON"}"#;

        let row: GalleryRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.id, 1001);
        assert_eq!(row.gallery_type, "GALLERY_TYPE_BALLOON");
        assert_eq!(row.scene_id, SceneId(3));
        assert_eq!(row.control_group_id, GroupId(133003788));
        assert_eq!(row.group_id, [GroupId(133003788)]);
        assert!(row.is_disable_group_default_revise_level);
        assert!(row.can_interrupt_by_client);
        assert_eq!(row.duration_secs, 150);
        assert!(row.is_enable_single_prepare);
        assert_eq!(row.single_prepare_secs, 10);
        assert_eq!(row.revive_point_group_id, GroupId(133003795));
        assert_eq!(row.revive_point_config_id, ConfigId(795002));
        assert_eq!(row.param, ["70350172:0", "3", "", ""]);
    }

    #[test]
    fn a_gallery_row_reads_its_co_op_prepare() {
        let json = r#"{"id": 6002, "isEnableMpPrepare": true, "mpPrepareTime": 5,
            "type": "GALLERY_TYPE_BULLET_GAME"}"#;

        let row: GalleryRow = serde_json::from_str(json).unwrap();

        assert!(row.is_enable_mp_prepare);
        assert_eq!(row.mp_prepare_secs, 5);
    }

    #[test]
    fn a_home_gallery_row_reads_its_group_furniture_id() {
        let json = r#"{"groupFurnitureId": 376101, "id": 410001,
            "type": "GALLERY_TYPE_HOME_RACING"}"#;

        let row: GalleryRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.group_furniture_id, ItemId(376101));
    }

    #[test]
    fn a_row_without_a_scene_reads_scene_zero() {
        let json = r#"{"id": 7, "type": "GALLERY_TYPE_GENERAL"}"#;

        let row: GalleryRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.scene_id, SceneId(0));
        assert_eq!(row.duration_secs, 0);
        assert!(row.ability_group_list.is_empty());
    }

    #[test]
    fn a_gallery_row_reads_its_four_ability_group_lists() {
        let json = r#"{"id": 31001, "type": "GALLERY_TYPE_MIST_TRIAL",
            "abilityGroupList": ["ActivityAbility_WindFlora_BalloonShoot"],
            "teamAbilityGroupList": ["ActivityAbility_MistTrialV3_Level_1"],
            "selectableAbilityGroups": ["ActivityAbility_SuperTrial_RandomRoomRevive"],
            "selectableTeamAbilityGroupList": ["ActivityAbility_SuperTrial_RandomRoomRevive_V3"]}"#;

        let row: GalleryRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            row.ability_group_list,
            ["ActivityAbility_WindFlora_BalloonShoot"]
        );
        assert_eq!(
            row.team_ability_group_list,
            ["ActivityAbility_MistTrialV3_Level_1"]
        );
        assert_eq!(
            row.selectable_ability_groups,
            ["ActivityAbility_SuperTrial_RandomRoomRevive"]
        );
        assert_eq!(
            row.selectable_team_ability_group_list,
            ["ActivityAbility_SuperTrial_RandomRoomRevive_V3"]
        );
    }
}
