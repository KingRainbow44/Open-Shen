use open_shen_types::{AvatarId, ElementType, GadgetId, GroupId, SceneId, SceneType};
use serde::{Deserialize, Deserializer};

use crate::table::Row;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SceneRow {
    pub id: SceneId,
    #[serde(rename = "type")]
    pub scene_type: SceneType,
    /// `SCENE_SUB_TYPE_PERSISTENT_DUNGEON` and the like; empty on most rows.
    pub subtype: String,
    pub is_allow_map_mark_point: bool,
}

impl SceneRow {
    /// A dungeon without the persistent subtype; official keeps its state on the instance.
    pub fn is_transient_dungeon(&self) -> bool {
        self.scene_type == SceneType::Dungeon && self.subtype != "SCENE_SUB_TYPE_PERSISTENT_DUNGEON"
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorldAreaRow {
    pub id: u32,
    #[serde(rename = "sceneID")]
    pub scene_id: SceneId,
    pub area_type: WorldAreaType,
    #[serde(rename = "areaID1")]
    pub area_id1: u32,
    #[serde(rename = "areaID2")]
    pub area_id2: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum WorldAreaType {
    /// No `areaType` on the row; the dump has no string for it.
    #[default]
    #[serde(skip)]
    None,
    #[serde(rename = "LEVEL_1")]
    Level1,
    #[serde(rename = "LEVEL_2")]
    Level2,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SceneTagRow {
    pub id: u32,
    pub scene_id: SceneId,
    pub is_default_valid: bool,
    pub is_skip_loading: bool,
    #[serde(deserialize_with = "scene_tag_conds")]
    pub cond: Vec<SceneTagCond>,
}

/// `{"condType": "SCENE_TAG_COND_TYPE_QUEST_FINISH", "param1": 4007}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SceneTagCond {
    pub cond_type: String,
    pub param1: u32,
    pub param2: u32,
}

/// The dump pads `cond` with `{}`; those are dropped here.
fn scene_tag_conds<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<SceneTagCond>, D::Error> {
    let mut conds = Vec::<SceneTagCond>::deserialize(deserializer)?;
    conds.retain(|cond| !cond.cond_type.is_empty());
    Ok(conds)
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LevelTagRow {
    pub id: u32,
    pub scene_id: SceneId,
    pub add_scene_tag_id_list: Vec<u32>,
    pub remove_scene_tag_id_list: Vec<u32>,
    pub load_dynamic_group_list: Vec<GroupId>,
    pub level_tag_name: String,
}

/// One level tag series; 7.2 obfuscates every key, located by shape (017).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LevelTagGroupsRow {
    #[serde(alias = "ID")]
    pub id: u32,
    /// One tag of each subgroup is active at a time.
    #[serde(alias = "GNJAIJCHFDP")]
    pub level_tag_group_list: Vec<LevelTagGroup>,
    /// The `i`th entry starts subgroup `i`.
    #[serde(alias = "DDHPDJNLNJC")]
    pub initial_level_tag_id_list: Vec<u32>,
    #[serde(rename = "changeCd", alias = "ADBJBMOGBHJ")]
    pub change_cd_s: u32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LevelTagGroup {
    #[serde(alias = "AFGLIONNJNN")]
    pub level_tag_id_list: Vec<u32>,
}

/// `TriggerExcelConfigData`: the id a quest `TRIGGER_FIRE` content names a group trigger by.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TriggerRow {
    pub id: u32,
    pub scene_id: SceneId,
    pub group_id: GroupId,
    /// The group script's trigger `name`, such as `ENTER_REGION_546`.
    pub trigger_name: String,
}

/// `MapAreaConfigData`: one fog area of the map.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MapAreaRow {
    pub id: u32,
    #[serde(rename = "sceneID")]
    pub scene_id: SceneId,
    pub map_area_state: MapAreaState,
}

/// Rows without a `mapAreaState` start closed, as official `initMapAreaInfoOnLogin` reads them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum MapAreaState {
    #[default]
    #[serde(skip)]
    None,
    MistOpen,
    #[serde(other)]
    Unknown,
}

/// `TeamResonanceExcelConfigData`: one level of a resonance group.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamResonanceRow {
    pub team_resonance_id: u32,
    pub team_resonance_group_id: u32,
    pub level: u32,
    pub fire_avatar_count: u32,
    pub water_avatar_count: u32,
    pub wind_avatar_count: u32,
    pub electric_avatar_count: u32,
    pub grass_avatar_count: u32,
    pub ice_avatar_count: u32,
    pub rock_avatar_count: u32,
    pub cond: TeamResonanceCond,
    pub open_config: String,
    pub param_list: Vec<f32>,
    /// Not in 7.2, so 0 there.
    pub min_total_promote_level: u32,
}

impl TeamResonanceRow {
    /// The elements this row needs, each with its least count; elements it leaves at 0 are out.
    pub fn min_counts(&self) -> Vec<(ElementType, u32)> {
        let counts = [
            (ElementType::Fire, self.fire_avatar_count),
            (ElementType::Water, self.water_avatar_count),
            (ElementType::Grass, self.grass_avatar_count),
            (ElementType::Electric, self.electric_avatar_count),
            (ElementType::Ice, self.ice_avatar_count),
            (ElementType::Wind, self.wind_avatar_count),
            (ElementType::Rock, self.rock_avatar_count),
        ];
        counts.into_iter().filter(|(_, count)| *count > 0).collect()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum TeamResonanceCond {
    #[default]
    #[serde(skip)]
    None,
    #[serde(rename = "TEAM_RESONANCE_COND_ALL_DIFFERENT")]
    AllDifferent,
    #[serde(other)]
    Unknown,
}

/// `HexenzirkelTopicExcelConfigData`: one Hexenzirkel member's topic; 7.2 obfuscates the rest.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HexenzirkelTopicRow {
    pub avatar_id: AvatarId,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeatherRow {
    #[serde(rename = "areaID")]
    pub area_id: u32,
    pub weather_area_id: u32,
    #[serde(rename = "sceneID")]
    pub scene_id: SceneId,
    #[serde(rename = "gadgetID")]
    pub gadget_id: GadgetId,
    /// `CLIMATE_SUNNY` and the like, the proto `ClimateType` names.
    pub default_climate: String,
    pub is_default_valid: bool,
    /// Set: the area stays on `default_climate`; unset, official forecasts from `templateName`.
    pub is_use_default: bool,
    pub priority: u32,
    /// `maxHeightStr`; unset is no ceiling, as official reads an empty one as `f32::MAX`.
    #[serde(rename = "maxHeightStr", deserialize_with = "max_height")]
    pub max_height: Option<f32>,
}

/// `"250"`; an empty string is no ceiling, anything else not a number fails the load.
fn max_height<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<f32>, D::Error> {
    let text = String::deserialize(deserializer)?;
    if text.is_empty() {
        return Ok(None);
    }
    let height = text
        .parse()
        .map_err(|error| serde::de::Error::custom(format!("maxHeightStr {text:?}: {error}")))?;
    Ok(Some(height))
}

/// Keyed by world level, 1 to 9 in 7.2; `monster_level` is the level monsters scale toward.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorldLevelRow {
    pub level: u32,
    pub monster_level: u32,
}

impl Row for SceneRow {
    type Key = SceneId;
    fn key(&self) -> SceneId {
        self.id
    }
}

impl Row for WorldAreaRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for MapAreaRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for TeamResonanceRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.team_resonance_id
    }
}

impl Row for HexenzirkelTopicRow {
    type Key = AvatarId;
    fn key(&self) -> AvatarId {
        self.avatar_id
    }
}

impl Row for SceneTagRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for LevelTagRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for LevelTagGroupsRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for TriggerRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for WeatherRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.area_id
    }
}

impl Row for WorldLevelRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scene_row_reads_its_type_and_subtype() {
        let rows: Vec<SceneRow> = serde_json::from_str(
            r#"[{"id": 3, "type": "SCENE_WORLD"},
                {"id": 1001, "type": "SCENE_DUNGEON",
                 "subtype": "SCENE_SUB_TYPE_PERSISTENT_DUNGEON"},
                {"id": 7, "type": "SCENE_HALL_WORLD"}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].scene_type, SceneType::World);
        assert!(rows[0].subtype.is_empty());
        assert_eq!(rows[1].scene_type, SceneType::Dungeon);
        assert_eq!(rows[1].subtype, "SCENE_SUB_TYPE_PERSISTENT_DUNGEON");
        assert_eq!(rows[2].scene_type, SceneType::Unknown);
    }

    #[test]
    fn only_a_dungeon_without_the_persistent_subtype_is_transient() {
        let rows: Vec<SceneRow> = serde_json::from_str(
            r#"[{"id": 3, "type": "SCENE_WORLD"},
                {"id": 1001, "type": "SCENE_DUNGEON",
                 "subtype": "SCENE_SUB_TYPE_PERSISTENT_DUNGEON"},
                {"id": 20154, "type": "SCENE_DUNGEON"}]"#,
        )
        .unwrap();

        let transient: Vec<bool> = rows.iter().map(SceneRow::is_transient_dungeon).collect();
        assert_eq!(transient, [false, false, true]);
    }

    #[test]
    fn a_map_area_row_without_a_state_reads_none() {
        let rows: Vec<MapAreaRow> = serde_json::from_str(
            r#"[{"areaID1": [18], "id": 1, "mapAreaState": "MistOpen", "sceneID": 3,
                 "scenePointID": 382},
                {"id": 4, "sceneID": 3, "type": "MAP_AREA_SCENE"}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].map_area_state, MapAreaState::MistOpen);
        assert_eq!(rows[0].scene_id, SceneId(3));
        assert_eq!(rows[1].map_area_state, MapAreaState::None);
    }

    #[test]
    fn a_scene_row_reads_whether_it_allows_map_marks() {
        let rows: Vec<SceneRow> = serde_json::from_str(
            r#"[{"id": 3, "type": "SCENE_WORLD", "isAllowMapMarkPoint": true},
                {"id": 1001, "type": "SCENE_DUNGEON"}]"#,
        )
        .unwrap();

        assert!(rows[0].is_allow_map_mark_point);
        assert!(!rows[1].is_allow_map_mark_point);
    }

    #[test]
    fn a_team_resonance_row_lists_only_the_elements_it_counts() {
        let rows: Vec<TeamResonanceRow> = serde_json::from_str(
            r#"[{"fireAvatarCount": 2, "level": 1, "openConfig": "TeamResonance_Fire_Lv2",
                 "paramList": [0.25, 0.0], "teamResonanceGroupId": 101, "teamResonanceId": 10101},
                {"cond": "TEAM_RESONANCE_COND_ALL_DIFFERENT", "level": 1,
                 "openConfig": "TeamResonance_AllDifferent", "teamResonanceGroupId": 108,
                 "teamResonanceId": 10801}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].key(), 10101);
        assert_eq!(rows[0].min_counts(), [(ElementType::Fire, 2)]);
        assert_eq!(rows[0].param_list, [0.25, 0.0]);
        assert_eq!(rows[0].cond, TeamResonanceCond::None);
        assert_eq!(rows[0].min_total_promote_level, 0);
        assert!(rows[1].min_counts().is_empty());
        assert_eq!(rows[1].cond, TeamResonanceCond::AllDifferent);
    }

    #[test]
    fn a_world_area_row_reads_the_upper_case_id_columns() {
        let row: WorldAreaRow = serde_json::from_str(
            r#"{"id": 1101, "sceneID": 3, "areaType": "LEVEL_2", "areaID1": 1, "areaID2": 1}"#,
        )
        .unwrap();

        assert_eq!(row.scene_id, SceneId(3));
        assert_eq!(row.area_type, WorldAreaType::Level2);
        assert_eq!((row.area_id1, row.area_id2), (1, 1));
    }

    #[test]
    fn scene_tag_conds_drop_the_padding_entries() {
        let rows: Vec<SceneTagRow> = serde_json::from_str(
            r#"[{"id": 101, "sceneId": 3, "cond": [
                   {"condType": "SCENE_TAG_COND_TYPE_SPECIFIC_ACTIVITY_OPEN", "param1": 1001}, {}]},
                {"id": 102, "sceneId": 3, "isDefaultValid": true, "cond": [{}, {}]}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].cond.len(), 1);
        assert_eq!(rows[0].cond[0].param1, 1001);
        assert!(rows[1].is_default_valid);
        assert!(rows[1].cond.is_empty());
    }

    #[test]
    fn a_world_level_row_is_keyed_by_level() {
        let rows: Vec<WorldLevelRow> = serde_json::from_str(
            r#"[{"level": 1, "monsterLevel": 26},
                {"JFLEBOPMNOO": -10, "level": 9, "monsterLevel": 100}]"#,
        )
        .unwrap();
        assert_eq!((rows[0].key(), rows[0].monster_level), (1, 26));
        assert_eq!((rows[1].key(), rows[1].monster_level), (9, 100));
    }

    #[test]
    fn a_weather_row_reads_the_upper_case_id_columns() {
        let row: WeatherRow = serde_json::from_str(
            r#"{"areaID": 1, "weatherAreaId": 1, "sceneID": 3, "gadgetID": 70020001,
                "defaultClimate": "CLIMATE_SUNNY", "isDefaultValid": true, "priority": 100}"#,
        )
        .unwrap();

        assert_eq!(row.key(), 1);
        assert_eq!(row.scene_id, SceneId(3));
        assert_eq!(row.gadget_id, GadgetId(70020001));
        assert_eq!(row.default_climate, "CLIMATE_SUNNY");
        assert_eq!(row.priority, 100);
        assert!(!row.is_use_default);
        let fixed: WeatherRow =
            serde_json::from_str(r#"{"areaID": 2, "isUseDefault": true}"#).unwrap();
        assert!(fixed.is_use_default);
        assert_eq!(fixed.max_height, None);
    }

    #[test]
    fn a_weather_row_reads_its_max_height_string_as_a_number() {
        let row = |json| serde_json::from_str::<WeatherRow>(json);

        let capped = row(r#"{"areaID": 2007, "maxHeightStr": "250"}"#).unwrap();
        assert_eq!(capped.max_height, Some(250.0));
        assert_eq!(row(r#"{"maxHeightStr": ""}"#).unwrap().max_height, None);
        let error = row(r#"{"maxHeightStr": "high"}"#).unwrap_err();
        assert!(error.to_string().contains("high"), "{error}");
    }
}
