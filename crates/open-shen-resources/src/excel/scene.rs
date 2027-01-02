use open_shen_types::{
    AvatarId, ElementType, GadgetId, GroupId, PointId, RewardId, SceneId, SceneType, TimeZone,
    UnixMillis,
};
use serde::{Deserialize, Deserializer};

use crate::table::Row;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SceneRow {
    pub id: SceneId,
    #[serde(rename = "type")]
    pub scene_type: SceneType,
    /// `SCENE_SUB_TYPE_PERSISTENT_DUNGEON` and the like. Empty on most rows.
    pub subtype: String,
    pub is_allow_map_mark_point: bool,
    /// Marks here are refused and cleared at login.
    pub is_delete_map_mark_point: bool,
    /// A `BinOutput/LevelEntity` config name. Empty on most rows.
    pub level_entity_config: String,
    /// Only these formal avatars take the field here. Empty on most rows.
    pub specified_avatar_list: Vec<AvatarId>,
    pub max_specified_avatar_num: u32,
    /// Set on only a few 7.2 rows.
    pub mp_type: SceneMpType,
    /// A trans point of the scene, where a lost avatar is put.
    pub safe_point: PointId,
}

impl SceneRow {
    /// A dungeon without the persistent subtype keeps its state on the instance.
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
    /// The statue's element on a level 1 area. `None` on the rest.
    pub element_type: ElementType,
    /// Team ability groups held in the area. Level 1 rows and a few level 2 rows carry them.
    pub team_ability_group_list: Vec<String>,
    #[serde(rename = "avatarAbilityList", alias = "JFJEALIKFLN")]
    pub avatar_ability_group_list: Vec<String>,
    /// The statue's `TOWER` point on a level 1 area. The statue heals at it.
    pub tower_point_id: PointId,
    /// On level 2 rows. Read for the bored play.
    pub terrain_type: AreaTerrainType,
}

/// A row without one reads `None`, as 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum AreaTerrainType {
    #[default]
    #[serde(skip)]
    None,
    #[serde(rename = "AREA_TERRAIN_CITY")]
    City,
    #[serde(rename = "AREA_TERRAIN_OUTDOOR")]
    Outdoor,
    #[serde(other)]
    Unknown,
}

/// `WorldExcelConfigData`: a world kind's main scene and the scenes it holds besides.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorldRow {
    pub id: u32,
    pub main_scene_id: SceneId,
    pub sub_scene_id_vec: Vec<SceneId>,
    /// `WORLD_PLAYER`, `WORLD_HOME` and the like.
    #[serde(rename = "type")]
    pub world_type: String,
}

/// `TransPointRewardConfigData`: what unlocking a waypoint grants, keyed by scene and point.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TransPointRewardRow {
    pub scene_id: SceneId,
    pub point_id: PointId,
    pub reward_id: RewardId,
    /// Agent pick: the 7.2 row's only other list. Empty in every row.
    #[serde(rename = "MNGLFLKHIDK")]
    pub group_id_vec: Vec<GroupId>,
    /// Level 1 areas of the scene. 7.2 names the column `groupIdVec`, 3.4 data says areas.
    #[serde(rename = "groupIdVec")]
    pub unlock_area_id_vec: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum WorldAreaType {
    /// No `areaType` on the row. The dump has no string for it.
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

/// As far as the server reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum SceneMpType {
    /// No `mpType` on the row.
    #[default]
    #[serde(skip)]
    Default,
    #[serde(rename = "SCENE_MP_SINGLE_PLAYER_SINGLE_MODE")]
    SinglePlayerSingleMode,
    #[serde(rename = "SCENE_MP_DEFAULT_SINGLE_CAN_UNLOCK_MP")]
    SingleUntilUnlocked,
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

/// Drops the `{}` entries the dump pads `cond` with.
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

/// One level tag series.
///
/// 7.2 obfuscates every key, located by shape.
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

/// `CityConfigData`: the level 1 areas of one city.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CityRow {
    pub city_id: u32,
    pub area_id_vec: Vec<u32>,
    /// Scrambled in 7.2.
    #[serde(alias = "CCOHMABLMMK")]
    pub city_name_text_map_hash: u32,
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

/// `MapLayerExcelConfigData`: one map layer, placed by the floor row its `floor_id` names.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct MapLayerRow {
    pub id: u32,
    #[serde(rename = "FIKANFFDGGJ")]
    pub floor_id: u32,
}

/// `MapLayerFloorExcelConfigData`: one floor of a map layer group.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct MapLayerFloorRow {
    pub id: u32,
    #[serde(rename = "KDDJALFKDCH")]
    pub group_id: u32,
}

/// `MapLayerGroupExcelConfigData`: one map layer group and the level 1 areas it covers.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct MapLayerGroupRow {
    pub id: u32,
    #[serde(rename = "LMOGFEEGKLA", alias = "mapFloorId")]
    pub default_floor_id: u32,
    #[serde(rename = "FGPPGFADOCH")]
    pub area_id_list: Vec<u32>,
}

/// `MapTagDataConfigData`: one entry of the world map's region switcher.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct MapTagRow {
    pub id: u32,
    /// 0 on an entry the client lists by its scene's lock instead.
    #[serde(rename = "cityID")]
    pub city_id: u32,
}

/// Rows without a `mapAreaState` start closed.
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
    /// The elements this row needs, each with its least count.
    ///
    /// Elements it leaves at 0 are out.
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

/// `HexenzirkelTopicExcelConfigData`: one Hexenzirkel member's topic.
///
/// 7.2 obfuscates the rest.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HexenzirkelTopicRow {
    pub avatar_id: AvatarId,
    /// The proud skill the member's own quest opens.
    pub skill_id: u32,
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
    /// Set: the area stays on `default_climate`. Unset, it forecasts from `templateName`.
    pub is_use_default: bool,
    pub priority: u32,
    /// `maxHeightStr`. Unset is no ceiling, an empty one reads as `f32::MAX`.
    #[serde(rename = "maxHeightStr", deserialize_with = "max_height")]
    pub max_height: Option<f32>,
    /// A `WeatherTemplateRow::template_name`. Read only without `is_use_default`.
    pub template_name: String,
}

/// `WeatherTemplateExcelConfigData`: the odds of each climate after `weather_type`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeatherTemplateRow {
    pub template_name: String,
    /// The climate rolled from, a `CLIMATE_*` name.
    pub weather_type: String,
    pub sunny_prob: f32,
    pub cloudy_prob: f32,
    pub rain_prob: f32,
    pub thunderstorm_prob: f32,
    pub snow_prob: f32,
    pub mist_prob: f32,
    pub desert_prob: f32,
}

impl WeatherTemplateRow {
    /// `CLIMATE_SUNNY` (1) to `CLIMATE_DESERT` (7).
    pub fn probs(&self) -> [f32; 7] {
        [
            self.sunny_prob,
            self.cloudy_prob,
            self.rain_prob,
            self.thunderstorm_prob,
            self.snow_prob,
            self.mist_prob,
            self.desert_prob,
        ]
    }
}

/// `"250"`.
///
/// An empty string is no ceiling, anything else not a number fails the load.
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

/// Keyed by world level, 1 to 9 in 7.2.
///
/// `monster_level` is the level monsters scale toward.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorldLevelRow {
    pub level: u32,
    pub monster_level: u32,
}

/// `RefreshPolicyExcelConfigData`: when a group with this `refresh_id` picks its suite again.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RefreshPolicyRow {
    pub id: u32,
    #[serde(rename = "type")]
    pub refresh_type: RefreshType,
    /// `"14400;360000"` sorted. Seconds, days for `DayBeginInterval`.
    #[serde(deserialize_with = "time_points")]
    pub time: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RefreshType {
    #[default]
    #[serde(skip)]
    None,
    #[serde(rename = "REFRESH_INTERVAL")]
    Interval,
    #[serde(rename = "REFRESH_DAILY")]
    Daily,
    #[serde(rename = "REFRESH_WEEKlY")]
    Weekly,
    #[serde(rename = "REFRESH_DAYBEGIN_INTERVAL")]
    DayBeginInterval,
    /// Newer than 3.4: whole days that turn at four in the morning.
    #[serde(rename = "REFRESH_DAY_FOUR_INTERVAL")]
    DayFourInterval,
    #[serde(other)]
    Unknown,
}

const DAY_SECS: i64 = 86_400;
const WEEK_SECS: i64 = 604_800;
const FOUR_SECS: i64 = 4 * 3_600;

/// `RefreshCycleExcelConfigData`: how often a player may use an animal's gift.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct RefreshCycleRow {
    pub id: u32,
    /// Seconds between two uses.
    pub cd: u32,
    /// Uses until `refresh_id`'s policy refreshes them.
    #[serde(rename = "DHGNIFCEIJC", alias = "MFHBMJDHLBO")]
    pub limit: u32,
    #[serde(rename = "AEFNNMOIGBN", alias = "KFIPCCBMNJP")]
    pub refresh_id: u32,
}

impl RefreshPolicyRow {
    /// The next refresh after `last_secs`, in unix seconds. `None` when it never comes.
    pub fn next_refresh(&self, last_secs: i64, zone: TimeZone) -> Option<i64> {
        let first = i64::from(*self.time.first()?);
        let last = UnixMillis(u64::try_from(last_secs).unwrap_or(0).saturating_mul(1000));
        let local = zone.to_local(last).div_euclid(1000);
        let day_begin = zone.local_day(last, 0) * DAY_SECS;
        let week_begin = zone.monday(last, 0) * DAY_SECS;
        let instant = |local_secs: i64| zone.from_local(local_secs * 1000).as_secs() as i64;

        match self.refresh_type {
            RefreshType::Interval => Some(last_secs + first),
            RefreshType::Daily => Some(instant(next_point(&self.time, local, day_begin, DAY_SECS))),
            RefreshType::Weekly => Some(instant(next_point(
                &self.time, local, week_begin, WEEK_SECS,
            ))),
            RefreshType::DayBeginInterval => Some(instant(day_begin + DAY_SECS * first)),
            RefreshType::DayFourInterval => {
                let day = zone.local_day(last, FOUR_SECS * 1000) + first;
                Some(instant(day * DAY_SECS + FOUR_SECS))
            }
            RefreshType::None | RefreshType::Unknown => None,
        }
    }

    /// The interval half of the next refresh, in seconds.
    pub fn refresh_interval(&self, last_secs: i64, zone: TimeZone) -> Option<u32> {
        let first = *self.time.first()?;
        let last = UnixMillis(u64::try_from(last_secs).unwrap_or(0).saturating_mul(1000));
        let local = zone.to_local(last).div_euclid(1000);
        let day_begin = zone.local_day(last, 0) * DAY_SECS;
        let week_begin = zone.monday(last, 0) * DAY_SECS;

        match self.refresh_type {
            RefreshType::Interval => Some(first),
            RefreshType::Daily => Some(point_gap(&self.time, local - day_begin, DAY_SECS)),
            RefreshType::Weekly => Some(point_gap(&self.time, local - week_begin, WEEK_SECS)),
            RefreshType::DayBeginInterval | RefreshType::DayFourInterval => {
                u32::try_from(i64::from(first) * DAY_SECS).ok()
            }
            RefreshType::None | RefreshType::Unknown => None,
        }
    }
}

/// From the point before the first one past `into` to it, wrapping round the period's ends.
fn point_gap(points: &[u32], into: i64, period: i64) -> u32 {
    let at = |index: usize| i64::from(points[index]);
    let next = points.partition_point(|point| i64::from(*point) <= into);
    let gap = if next == 0 || next == points.len() {
        at(0) - at(points.len() - 1) + period
    } else {
        at(next) - at(next - 1)
    };

    u32::try_from(gap).unwrap_or(0)
}

/// The first point past `last` in the period from `begin`, else the next period's first.
fn next_point(points: &[u32], last: i64, begin: i64, period: i64) -> i64 {
    let into = last - begin;
    match points
        .iter()
        .map(|point| i64::from(*point))
        .find(|point| *point > into)
    {
        Some(point) => begin + point,
        None => begin + period + i64::from(points[0]),
    }
}

/// An empty string is no point.
///
/// Anything else not a number fails the load.
fn time_points<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u32>, D::Error> {
    let text = String::deserialize(deserializer)?;
    let mut points = Vec::new();
    for point in text.split(';').filter(|point| !point.is_empty()) {
        let parsed = point
            .trim()
            .parse()
            .map_err(|error| serde::de::Error::custom(format!("time {text:?}: {error}")))?;
        points.push(parsed);
    }

    points.sort_unstable();

    Ok(points)
}

impl Row for SceneRow {
    type Key = SceneId;
    fn key(&self) -> SceneId {
        self.id
    }
}

impl Row for WorldRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for WorldAreaRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for TransPointRewardRow {
    type Key = (SceneId, PointId);
    fn key(&self) -> (SceneId, PointId) {
        (self.scene_id, self.point_id)
    }
}

impl Row for MapAreaRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for MapLayerRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for MapLayerFloorRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for MapLayerGroupRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for MapTagRow {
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

impl Row for CityRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.city_id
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

impl Row for RefreshCycleRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for RefreshPolicyRow {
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
    fn a_city_row_reads_its_areas_past_the_obfuscated_fields() {
        let rows: Vec<CityRow> = serde_json::from_str(
            r#"[{"adventurePointId": 98, "areaIdVec": [1, 2, 3, 4, 10, 77], "cityId": 1,
                 "openState": "OPEN_ADVENTURE_MANUAL_CITY_MENGDE", "KBHJDHJBDLB": 272562616,
                 "BDMHNKOAIPC": [201]}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].city_id, 1);
        assert_eq!(rows[0].area_id_vec, [1, 2, 3, 4, 10, 77]);
    }

    #[test]
    fn a_7_2_city_row_reads_its_name_from_the_scrambled_key() {
        let row: CityRow =
            serde_json::from_str(r#"{"CCOHMABLMMK": 3559383185, "cityId": 1}"#).unwrap();

        assert_eq!(row.city_name_text_map_hash, 3559383185);
    }

    #[test]
    fn a_world_area_row_reads_its_ability_group_lists() {
        let rows: Vec<WorldAreaRow> = serde_json::from_str(
            r#"[{"JFJEALIKFLN": ["DynamicAbility_IceCreature_V7_0_Avatar"], "areaID1": 55,
                 "areaType": "LEVEL_1", "id": 80100, "sceneID": 3,
                 "teamAbilityGroupList": ["DynamicAbility_IceCreature_V7_0_Team",
                                          "DynamicAbility_SnezhnayaTrain_V7_0_Team"]},
                {"areaID1": 55, "areaID2": 5501, "areaType": "LEVEL_2", "id": 80101}]"#,
        )
        .unwrap();

        assert_eq!(
            rows[0].team_ability_group_list,
            [
                "DynamicAbility_IceCreature_V7_0_Team",
                "DynamicAbility_SnezhnayaTrain_V7_0_Team"
            ]
        );
        assert_eq!(
            rows[0].avatar_ability_group_list,
            ["DynamicAbility_IceCreature_V7_0_Avatar"]
        );
        assert!(rows[1].team_ability_group_list.is_empty());
        assert!(rows[1].avatar_ability_group_list.is_empty());
    }

    #[test]
    fn a_world_area_row_reads_its_statue_point_and_terrain() {
        let rows: Vec<WorldAreaRow> = serde_json::from_str(
            r#"[{"areaID1": 1, "areaType": "LEVEL_1", "id": 1100, "sceneID": 3, "towerPointId": 7},
                {"areaID1": 1, "areaID2": 2, "id": 1102, "terrainType": "AREA_TERRAIN_CITY"},
                {"id": 1103, "terrainType": "AREA_TERRAIN_OUTDOOR"},
                {"id": 1104, "terrainType": "AREA_TERRAIN_SKY"}]"#,
        )
        .unwrap();
        let terrains = rows.iter().map(|row| row.terrain_type).collect::<Vec<_>>();

        assert_eq!(rows[0].tower_point_id, PointId(7));
        assert_eq!(rows[1].tower_point_id, PointId(0));
        assert_eq!(
            terrains,
            [
                AreaTerrainType::None,
                AreaTerrainType::City,
                AreaTerrainType::Outdoor,
                AreaTerrainType::Unknown
            ]
        );
    }

    #[test]
    fn a_world_row_reads_its_main_scene_and_sub_scenes() {
        let rows: Vec<WorldRow> = serde_json::from_str(
            r#"[{"id": 1, "mainSceneId": 3, "subSceneIdVec": [1004, 1008], "type": "WORLD_PLAYER"},
                {"id": 4, "mainSceneId": 47507, "type": "WORLD_BEYOND"}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].main_scene_id, SceneId(3));
        assert_eq!(rows[0].sub_scene_id_vec, [SceneId(1004), SceneId(1008)]);
        assert_eq!(rows[0].world_type, "WORLD_PLAYER");
        assert!(rows[1].sub_scene_id_vec.is_empty());
    }

    #[test]
    fn a_scene_row_reads_its_safe_point() {
        let rows: Vec<SceneRow> = serde_json::from_str(
            r#"[{"id": 3, "safePoint": 15, "type": "SCENE_WORLD"}, {"id": 4}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].safe_point, PointId(15));
        assert_eq!(rows[1].safe_point, PointId(0));
    }

    #[test]
    fn a_trans_point_reward_row_reads_its_reward_groups_and_unlock_areas() {
        let json = r#"{"MNGLFLKHIDK": [133003010], "groupIdVec": [16], "pointId": 241,
                       "rewardId": 220311, "sceneId": 3}"#;

        let row: TransPointRewardRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.key(), (SceneId(3), PointId(241)));
        assert_eq!(row.reward_id, RewardId(220311));
        assert_eq!(row.group_id_vec, [GroupId(133003010)]);
        assert_eq!(row.unlock_area_id_vec, [16]);
    }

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
    fn a_scene_row_reads_whether_it_deletes_map_marks() {
        let rows: Vec<SceneRow> = serde_json::from_str(
            r#"[{"id": 4, "type": "SCENE_WORLD", "isDeleteMapMarkPoint": true},
                {"id": 3, "type": "SCENE_WORLD"}]"#,
        )
        .unwrap();

        assert!(rows[0].is_delete_map_mark_point);
        assert!(!rows[1].is_delete_map_mark_point);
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
    fn a_scene_row_reads_its_mp_type_and_defaults_without_one() {
        let rows: Vec<SceneRow> = serde_json::from_str(
            r#"[{"id": 1068, "type": "SCENE_ROOM", "mpType": "SCENE_MP_SINGLE_PLAYER_SINGLE_MODE"},
                {"id": 103, "type": "SCENE_WORLD", "mpType": "SCENE_MP_DEFAULT_SINGLE_CAN_UNLOCK_MP"},
                {"id": 104, "type": "SCENE_WORLD", "mpType": "SCENE_MP_FROM_A_LATER_CLIENT"},
                {"id": 4, "type": "SCENE_WORLD"}]"#,
        )
        .unwrap();

        let types: Vec<SceneMpType> = rows.iter().map(|row| row.mp_type).collect();
        let expected = [
            SceneMpType::SinglePlayerSingleMode,
            SceneMpType::SingleUntilUnlocked,
            SceneMpType::Unknown,
            SceneMpType::Default,
        ];
        assert_eq!(types, expected);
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
    fn a_level_one_area_reads_its_statue_element() {
        let rows: Vec<WorldAreaRow> = serde_json::from_str(
            r#"[{"id": 2900, "sceneID": 3, "areaType": "LEVEL_1", "areaID1": 9, "elementType": "Rock"},
                {"id": 2901, "sceneID": 3, "areaType": "LEVEL_2", "areaID1": 9, "areaID2": 1}]"#,
        )
        .unwrap();

        let elements: Vec<ElementType> = rows.iter().map(|row| row.element_type).collect();
        assert_eq!(elements, [ElementType::Rock, ElementType::None]);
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

    fn policy(json: &str) -> RefreshPolicyRow {
        serde_json::from_str(json).unwrap()
    }

    fn shanghai() -> TimeZone {
        "Asia/Shanghai".parse().unwrap()
    }

    /// 2023-11-14 22:13:20 UTC, a Tuesday.
    const LAST: i64 = 1_700_000_000;
    const MIDNIGHT_UTC: i64 = 1_699_920_000;
    const MONDAY_UTC: i64 = 1_699_833_600;

    #[test]
    fn refresh_policy_rows_read_their_time_points_sorted() {
        let weekly = policy(r#"{"id": 800001, "time": "360000;14400", "type": "REFRESH_WEEKlY"}"#);
        let blank = policy(r#"{"id": 999999, "time": ""}"#);
        let four = policy(r#"{"id": 990110, "time": "1", "type": "REFRESH_DAY_FOUR_INTERVAL"}"#);

        assert_eq!(weekly.refresh_type, RefreshType::Weekly);
        assert_eq!(weekly.time, [14400, 360000]);
        assert_eq!(blank.refresh_type, RefreshType::None);
        assert!(blank.time.is_empty());

        assert_eq!(four.refresh_type, RefreshType::DayFourInterval);

        let error = serde_json::from_str::<RefreshPolicyRow>(r#"{"time": "soon"}"#).unwrap_err();
        assert!(error.to_string().contains("soon"), "{error}");
    }

    #[test]
    fn an_interval_policy_refreshes_its_period_after_the_last_refresh() {
        let row = policy(r#"{"id": 1001, "time": "43200", "type": "REFRESH_INTERVAL"}"#);
        assert_eq!(row.next_refresh(LAST, shanghai()), Some(LAST + 43_200));
    }

    #[test]
    fn a_daily_policy_refreshes_at_the_next_time_point_of_the_local_day() {
        let row = policy(r#"{"id": 1002, "time": "14400", "type": "REFRESH_DAILY"}"#);
        let early = policy(r#"{"id": 1, "time": "14400;86000", "type": "REFRESH_DAILY"}"#);

        assert_eq!(
            row.next_refresh(LAST, TimeZone::default()),
            Some(MIDNIGHT_UTC + DAY_SECS + 14_400)
        );
        assert_eq!(
            early.next_refresh(LAST, TimeZone::default()),
            Some(MIDNIGHT_UTC + 86_000)
        );
        assert_eq!(
            row.next_refresh(LAST, shanghai()),
            Some(MIDNIGHT_UTC + DAY_SECS - 28_800 + 14_400 + DAY_SECS)
        );
    }

    #[test]
    fn a_weekly_policy_counts_its_points_from_monday() {
        let row = policy(r#"{"id": 800001, "time": "14400;360000", "type": "REFRESH_WEEKlY"}"#);
        let after = policy(r#"{"id": 2, "time": "14400", "type": "REFRESH_WEEKlY"}"#);

        assert_eq!(
            row.next_refresh(LAST, TimeZone::default()),
            Some(MONDAY_UTC + 360_000)
        );
        assert_eq!(
            after.next_refresh(LAST, TimeZone::default()),
            Some(MONDAY_UTC + WEEK_SECS + 14_400)
        );
    }

    #[test]
    fn a_day_begin_interval_counts_whole_days_from_local_midnight() {
        let row = policy(r#"{"id": 800002, "time": "3", "type": "REFRESH_DAYBEGIN_INTERVAL"}"#);
        assert_eq!(
            row.next_refresh(LAST, TimeZone::default()),
            Some(MIDNIGHT_UTC + 3 * DAY_SECS)
        );
    }

    #[test]
    fn an_interval_or_day_begin_policy_refreshes_every_period() {
        let interval = policy(r#"{"id": 1001, "time": "43200", "type": "REFRESH_INTERVAL"}"#);
        let days = policy(r#"{"id": 800002, "time": "3", "type": "REFRESH_DAYBEGIN_INTERVAL"}"#);

        assert_eq!(interval.refresh_interval(LAST, shanghai()), Some(43_200));
        assert_eq!(
            days.refresh_interval(LAST, TimeZone::default()),
            Some(259_200)
        );
    }

    #[test]
    fn a_daily_or_weekly_interval_is_the_gap_between_the_points_around_the_next() {
        let daily = policy(r#"{"id": 1002, "time": "14400", "type": "REFRESH_DAILY"}"#);
        let early = policy(r#"{"id": 1, "time": "14400;86000", "type": "REFRESH_DAILY"}"#);
        let weekly = policy(r#"{"id": 800001, "time": "14400;360000", "type": "REFRESH_WEEKlY"}"#);
        let after = policy(r#"{"id": 2, "time": "14400", "type": "REFRESH_WEEKlY"}"#);
        let wrapped = policy(r#"{"id": 3, "time": "200000;360000", "type": "REFRESH_WEEKlY"}"#);

        let zone = TimeZone::default();
        assert_eq!(daily.refresh_interval(LAST, zone), Some(86_400));
        assert_eq!(early.refresh_interval(LAST, zone), Some(71_600));
        assert_eq!(weekly.refresh_interval(LAST, zone), Some(345_600));
        assert_eq!(after.refresh_interval(LAST, zone), Some(604_800));
        assert_eq!(wrapped.refresh_interval(LAST, zone), Some(444_800));
    }

    #[test]
    fn a_policy_without_a_known_type_or_points_never_refreshes() {
        let blank = policy(r#"{"id": 999999, "time": ""}"#);
        let empty = policy(r#"{"id": 3, "time": "", "type": "REFRESH_INTERVAL"}"#);
        let newer = policy(r#"{"id": 4, "time": "1", "type": "REFRESH_SOME_DAY"}"#);

        assert_eq!(blank.next_refresh(LAST, TimeZone::default()), None);
        assert_eq!(empty.next_refresh(LAST, TimeZone::default()), None);
        assert_eq!(newer.next_refresh(LAST, TimeZone::default()), None);
        assert_eq!(blank.refresh_interval(LAST, TimeZone::default()), None);
        assert_eq!(empty.refresh_interval(LAST, TimeZone::default()), None);
        assert_eq!(newer.refresh_interval(LAST, TimeZone::default()), None);
    }

    #[test]
    fn a_day_four_interval_counts_whole_days_that_turn_at_four() {
        let one = policy(r#"{"id": 990110, "time": "1", "type": "REFRESH_DAY_FOUR_INTERVAL"}"#);
        let two = policy(r#"{"id": 990120, "time": "2", "type": "REFRESH_DAY_FOUR_INTERVAL"}"#);
        let four = MIDNIGHT_UTC + FOUR_SECS;
        let zone = TimeZone::default();

        assert_eq!(one.next_refresh(LAST, zone), Some(four + DAY_SECS));
        assert_eq!(one.next_refresh(four - 1, zone), Some(four));
        assert_eq!(two.next_refresh(LAST, zone), Some(four + 2 * DAY_SECS));
        assert_eq!(two.refresh_interval(LAST, zone), Some(172_800));
    }

    #[test]
    fn a_map_layer_group_reads_its_default_floor() {
        const DEFAULT_FLOOR: u32 = 1001;

        for json in [
            r#"{"id": 10, "LMOGFEEGKLA": 1001, "FGPPGFADOCH": [55]}"#,
            r#"{"id": 10, "mapFloorId": 1001, "FGPPGFADOCH": [55]}"#,
        ] {
            let row: MapLayerGroupRow = serde_json::from_str(json).unwrap();
            assert_eq!(row.default_floor_id, DEFAULT_FLOOR);
        }
    }

    #[test]
    fn a_refresh_cycle_reads_its_limit_in_both_clients_names() {
        for json in [
            r#"{"AEFNNMOIGBN": 990110, "DHGNIFCEIJC": 10, "cd": 300, "id": 1002, "type": "DROP"}"#,
            r#"{"KFIPCCBMNJP": 990110, "MFHBMJDHLBO": 10, "cd": 300, "id": 1002, "type": "DROP"}"#,
        ] {
            let row: RefreshCycleRow = serde_json::from_str(json).unwrap();
            assert_eq!((row.cd, row.limit, row.refresh_id), (300, 10, 990110));
        }
    }
}
