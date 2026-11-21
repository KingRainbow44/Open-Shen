use open_shen_types::{ConfigId, GroupId, SceneId};
use serde::Deserialize;

use crate::table::Row;

/// `GalleryExcelConfigData`: one gallery's type, scene, control group, timings and revive point.
///
/// Read by name only: 7.2's `isEnableMpPrepare` holds 3.4's `isPermitInputInPrepare`, and the
/// real mp prepare switch and `galleryMpType` are among the scrambled fields.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GalleryRow {
    pub id: u32,
    /// `GALLERY_TYPE_GENERAL` and the other official names; 237 in 7.2.
    #[serde(rename = "type")]
    pub gallery_type: String,
    /// 0 on the four 7.2 rows that start in any scene.
    pub scene_id: SceneId,
    pub control_group_id: GroupId,
    pub can_interrupt_by_client: bool,
    /// 0 runs until Lua or the client stops it.
    #[serde(rename = "duration")]
    pub duration_secs: u32,
    pub is_enable_single_prepare: bool,
    #[serde(rename = "singlePrepareTime")]
    pub single_prepare_secs: u32,
    pub revive_point_group_id: GroupId,
    pub revive_point_config_id: ConfigId,
    /// Kind-specific; a luminance stone challenge's is `["7:100,9:100", "8:500", "300", ""]`.
    pub param: Vec<String>,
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
            "duration": 150, "EBMLBCOOLME": "SINGLE", "id": 1001, "isEnableMpPrepare": true,
            "param": ["70350172:0", "3", "", ""],
            "isEnableSinglePrepare": true, "revivePointConfigId": 795002,
            "revivePointGroupId": 133003795, "sceneId": 3, "singlePrepareTime": 10,
            "type": "GALLERY_TYPE_BALLOON"}"#;

        let row: GalleryRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.id, 1001);
        assert_eq!(row.gallery_type, "GALLERY_TYPE_BALLOON");
        assert_eq!(row.scene_id, SceneId(3));
        assert_eq!(row.control_group_id, GroupId(133003788));
        assert!(row.can_interrupt_by_client);
        assert_eq!(row.duration_secs, 150);
        assert!(row.is_enable_single_prepare);
        assert_eq!(row.single_prepare_secs, 10);
        assert_eq!(row.revive_point_group_id, GroupId(133003795));
        assert_eq!(row.revive_point_config_id, ConfigId(795002));
        assert_eq!(row.param, ["70350172:0", "3", "", ""]);
    }

    #[test]
    fn a_row_without_a_scene_reads_scene_zero() {
        let json = r#"{"id": 7, "type": "GALLERY_TYPE_GENERAL"}"#;

        let row: GalleryRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.scene_id, SceneId(0));
        assert_eq!(row.duration_secs, 0);
    }
}
