//! The Graven Innocence excels the camp, race, photo and carve stages read.

use serde::Deserialize;

use crate::table::Row;

/// `GravenInnocenceCampStageExcelConfigData`: a stage's camp levels, played in list order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GravenInnocenceCampStageRow {
    pub id: u32,
    pub level_id_list: Vec<u32>,
    pub open_day: u32,
}

/// `GravenInnocenceCampLevelExcelConfigData`.
///
/// The bundle's one group holds the challenge.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GravenInnocenceCampLevelRow {
    pub id: u32,
    pub challenge_index: u32,
    #[serde(rename = "groupLinkID")]
    pub group_link_id: u32,
}

/// `GravenInnocenceRaceLevelExcelConfigData`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GravenInnocenceRaceLevelRow {
    pub id: u32,
    pub gallery_id: u32,
    #[serde(rename = "groupLinkID")]
    pub group_link_id: u32,
    pub open_day: u32,
}

/// `GravenInnocencePhotoStageExcelConfigData`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GravenInnocencePhotoStageRow {
    pub id: u32,
    pub object_id_list: Vec<u32>,
    pub object_limit_num: u32,
    pub open_day: u32,
}

/// `GravenInnocenceExcelConfigData`.
///
/// `photoGroupVarName` is a 3.4 server column.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GravenInnocenceRow {
    pub activity_id: u32,
    pub photo_succ_reminder_id: u32,
    pub photo_fail_reminder_id: u32,
    /// The hint group's variable set once its monsters are cleared.
    ///
    /// Empty without the column.
    pub photo_group_var_name: String,
}

impl Row for GravenInnocenceRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

/// `GravenInnocenceObjectDataExcelConfigData`: a photo object and the bundle holding it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GravenInnocencePhotoObjectRow {
    pub id: u32,
    /// 0 for none.
    #[serde(rename = "groupBundleID")]
    pub group_bundle_id: u32,
}

/// `GravenInnocenceCarveStageExcelConfigData`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GravenInnocenceCarveStageRow {
    pub id: u32,
    pub open_day: u32,
}

macro_rules! keyed_by_id {
    ($($row:ty),*) => {$(
        impl Row for $row {
            type Key = u32;

            fn key(&self) -> u32 {
                self.id
            }
        }
    )*};
}

keyed_by_id!(
    GravenInnocenceCampStageRow,
    GravenInnocenceCampLevelRow,
    GravenInnocenceRaceLevelRow,
    GravenInnocencePhotoStageRow,
    GravenInnocencePhotoObjectRow,
    GravenInnocenceCarveStageRow
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_graven_innocence_rows_read_their_7_2_shapes() {
        let camp_stage = r#"{"id": 1, "levelIdList": [1, 2, 3, 4, 5], "openDay": 1,
            "titleTextMapHash": 186113478}"#;
        let camp_level =
            r#"{"challengeIndex": 99, "groupLinkID": 20150101, "id": 1, "watcherID": 12015101}"#;
        let race = r#"{"galleryId": 24001, "goldFactor": 40, "groupLinkID": 20150121, "id": 1,
            "openDay": 1, "scoreList": [1000, 2000, 3000], "timeFactor": 20}"#;
        let photo = r#"{"id": 1, "objectIdList": [22, 23], "objectLimitNum": 4, "openDay": 1,
            "preQuestID": [], "watcherList": [12015401]}"#;
        let carve = r#"{"carveAddCount": 1, "id": 2, "openDay": 3, "watcherId": 12015001}"#;
        let overall = r#"{"activityId": 2015, "photoFailReminderId": 600141,
            "photoSuccReminderId": 600140, "storyOpenDay": 8}"#;
        let object = r#"{"groupBundleID": 20150132, "id": 1, "watcher": 12015404}"#;
        let loose = r#"{"id": 3, "watcher": 12015404}"#;

        let camp_stage: GravenInnocenceCampStageRow = serde_json::from_str(camp_stage).unwrap();
        let camp_level: GravenInnocenceCampLevelRow = serde_json::from_str(camp_level).unwrap();
        let race: GravenInnocenceRaceLevelRow = serde_json::from_str(race).unwrap();
        let photo: GravenInnocencePhotoStageRow = serde_json::from_str(photo).unwrap();
        let carve: GravenInnocenceCarveStageRow = serde_json::from_str(carve).unwrap();
        let overall: GravenInnocenceRow = serde_json::from_str(overall).unwrap();
        let object: GravenInnocencePhotoObjectRow = serde_json::from_str(object).unwrap();
        let loose: GravenInnocencePhotoObjectRow = serde_json::from_str(loose).unwrap();

        assert_eq!(
            (camp_stage.level_id_list, camp_stage.open_day),
            (vec![1, 2, 3, 4, 5], 1)
        );
        assert_eq!(
            (camp_level.challenge_index, camp_level.group_link_id),
            (99, 20_150_101)
        );
        assert_eq!(
            (race.gallery_id, race.group_link_id, race.open_day),
            (24_001, 20_150_121, 1)
        );
        assert_eq!(
            (photo.object_id_list, photo.object_limit_num),
            (vec![22, 23], 4)
        );
        assert_eq!((carve.id, carve.open_day), (2, 3));
        assert_eq!(
            (
                overall.activity_id,
                overall.photo_succ_reminder_id,
                overall.photo_fail_reminder_id,
                overall.photo_group_var_name.as_str()
            ),
            (2015, 600_140, 600_141, "")
        );
        assert_eq!((object.id, object.group_bundle_id), (1, 20_150_132));
        assert_eq!(loose.group_bundle_id, 0);
    }
}
