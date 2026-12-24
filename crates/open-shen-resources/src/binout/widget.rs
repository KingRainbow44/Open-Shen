use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;

use open_shen_types::{ConfigId, GadgetId, GroupId, ItemId, SceneId};
use serde::Deserialize;

use crate::error::PackError;
use crate::excel::fireworks::{FireworksLaunchParam, FireworksLaunchRow, FireworksRow};
use crate::excel::widget_seeker::{SeekerTarget, WidgetSeekerRow};
use crate::json::read_json;
use crate::pack::PackDir;

pub(crate) const WIDGET_NEW: &str = "BinOutput/WidgetNew/ConfigWidgetNew.json";
pub(crate) const WIDGET_LEGACY: &str = "BinOutput/Widget/ConfigWidget.json";
pub(crate) const WIDGET_CAMERA_SCAN: &str = "ExcelBinOutput/WidgetCameraScanExcelConfigData.json";
const FIREWORKS_EXCEL: &str = "ExcelBinOutput/FireworksExcelConfigData.json";
const FIREWORKS_LAUNCH_EXCEL: &str = "ExcelBinOutput/FireworksLaunchExcelConfigData.json";
const WIDGET_ACTIVE_EXCEL: &str = "ExcelBinOutput/WidgetActiveExcelConfigData.json";
const WIDGET_SEEKER_EXCEL: &str = "ExcelBinOutput/WidgetNewSeekerExcelConfigData.json";

/// `ActionPanel` is the quick-use slot, `FlyAttach` the avatar one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum WidgetOccupyTag {
    ActionPanel,
    FlyAttach,
    #[serde(other)]
    Unknown,
}

/// An `Activity` widget is usable only where its active row says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum WidgetBusinessType {
    #[default]
    Resident,
    Activity,
    #[serde(other)]
    Unknown,
}

/// How a treasure compass looks around, by the level of its region's offering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SeekerSearch {
    /// The nearest target in reach.
    SingleSearch,
    /// Every target in reach.
    RangeSearch,
    /// Every target of the area.
    GlobalSearch,
    #[default]
    #[serde(other)]
    Unknown,
}

/// What a treasure compass finds in one area from an offering level on.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SeekerLevelRow {
    pub area_id: u32,
    pub offering_id: u32,
    pub level: u32,
    pub search_type: SeekerSearch,
    /// `WidgetSeekerRow` ids.
    #[serde(rename = "GHFGMPOCJDI")]
    pub seekers: Vec<u32>,
}

/// The lunch box's heal lists.
///
/// Both merge into its heal set.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HealMaterials {
    pub notice_add_hp_materials: Vec<ItemId>,
    pub other_add_hp_materials: Vec<ItemId>,
}

/// One `widgetConfigMap` entry and the fields its kinds read.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WidgetRow {
    #[serde(skip)]
    pub material: ItemId,
    /// A config class name, or the 7.2 client's obfuscated one until the name map names it.
    #[serde(rename = "$type")]
    pub type_name: String,
    pub business_type: WidgetBusinessType,
    /// The same material's `$type` in the older, named `ConfigWidget.json`.
    #[serde(skip)]
    pub legacy_type: Option<String>,
    pub cd_group: u32,
    #[serde(rename = "coolDown")]
    pub cool_down_s: u32,
    pub tags: Vec<WidgetOccupyTag>,
    pub is_consume_material: bool,
    pub gadget_id: GadgetId,
    #[serde(rename = "lastingTime")]
    pub lasting_time_s: u32,
    pub max_count_in_scene: u32,
    pub max_count_by_player: u32,
    /// The bonfire's and miracle ring's: a fight this close takes them away.
    pub combat_destroy_distance: f32,
    /// The miracle ring's gadget.
    pub create_gadget_id: GadgetId,
    pub invalid_scene_ids: Vec<SceneId>,
    pub ability_group_name: String,
    /// What an attach ability group widget's quick use toggles.
    pub ability_group_name_second: String,
    #[serde(rename = "isUpdateCDAfterAbilityTrigger")]
    pub is_update_cd_after_ability_trigger: bool,
    pub is_skip_take_off_ability_group_when_change_avatar: bool,
    pub shared_cd_group: u32,
    pub is_team: bool,
    pub buff_id: u32,
    pub hint_radius: u32,
    /// One-off gather point detectors sharing one clear each other's hints.
    pub hint_group: u32,
    /// The treasure map detector's reach past a region's radius.
    pub radius_succ: u32,
    /// The treasure map detector's reach to a spot.
    pub detect_range: u32,
    /// How long the treasure map detector's play team entity lives after a find.
    #[serde(rename = "gadgetDuration")]
    pub gadget_duration_s: u32,
    pub gather_point_type: u32,
    /// In Remote mesh cells around the avatar's cell.
    pub grid_search_range: u32,
    pub nearby_radius: u32,
    #[serde(rename = "cameraID")]
    pub camera_id: u32,
    pub max_points: u32,
    pub recharge_points: u32,
    pub shield_max: u32,
    pub gadget_chain_id: u32,
    #[serde(rename = "levelSGVKey")]
    pub level_sgv_key: String,
    /// The light stone's quick use cooldown group, by its gadget chain level.
    pub level_cd_group_id_array: Vec<u32>,
    /// The light stone's energy cap, by its gadget chain level.
    pub level_energy_limit_array: Vec<u32>,
    pub quick_use_open_level: u32,
    pub sky_crystal_detector_open_level: u32,
    /// Absent from every 7.2 row: reads 1 then.
    pub quick_use_cost_energy: Option<u32>,
    /// The crystal toy's quick use spends this much of `meter_type`.
    pub energy_cost: f32,
    /// A `RegionalPlayVarType` name, kept raw so an unknown one still loads.
    pub meter_type: String,
    pub revive_materials: Vec<ItemId>,
    pub capture_tag_array: Vec<u32>,
    /// The quick hit tree's reach from the avatar, widened by `hitRadiusTolerance`.
    pub hit_radius: f32,
    pub hit_radius_tolerance: f32,
    /// Most trees one `WidgetQuickHitTreeReq` may name.
    pub hit_num_limit: u32,
    /// A capture widget's catch unlocks its Archive entry.
    pub is_enter_codex: bool,
    pub heal_materials: HealMaterials,
    #[serde(rename = "BEKOAALPLDB")]
    pub seeker_levels: Vec<SeekerLevelRow>,
    #[serde(rename = "HGAOBPNDMLE")]
    pub seeker_single_reach: u32,
    #[serde(rename = "PGIMIDAHHHL")]
    pub seeker_range_reach: u32,
    #[serde(rename = "BJGOLGOIDPJ")]
    pub seeker_range_marks: u32,
    #[serde(rename = "BGODBLEGPDJ")]
    pub seeker_area_marks: u32,
}

/// One `cdGroupConfigMap` entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CdGroupRow {
    #[serde(rename = "coolDownSuccess")]
    pub success_s: f32,
    #[serde(rename = "coolDownFail")]
    pub fail_s: f32,
    pub is_under_time_scale: bool,
}

/// One `gadgetConfigMap` entry: caps and where the gadget may stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WidgetGadgetRow {
    pub max_count_by_player: u32,
    pub max_count_in_scene: u32,
    pub is_distance_destroy: bool,
    pub distance_destroy_distance: f32,
    pub is_combat_destroy: bool,
    pub combat_destroy_distance: f32,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct WidgetNewFile {
    widget_config_map: BTreeMap<u32, WidgetRow>,
    cd_group_config_map: BTreeMap<u32, CdGroupRow>,
    gadget_config_map: BTreeMap<u32, WidgetGadgetRow>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct LegacyFile {
    widgets: BTreeMap<u32, LegacyRow>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct LegacyRow {
    #[serde(rename = "$type")]
    type_name: String,
}

/// One `WidgetCameraScanExcelConfigData` row.
///
/// 7.2's `gadgetIdList` has no 3.4 field, so is unread.
#[derive(Default, Deserialize)]
#[serde(default)]
struct CameraScanRow {
    id: u32,
    #[serde(rename = "cameraID")]
    camera_id: u32,
    #[serde(rename = "configID")]
    config_id: u32,
}

/// `{"materialID": 220049, "KGFAOCOEDMO": true, "KHCJDCKBJAD": [7], "FNIHLIGOIIP": ""}`.
#[derive(Default, Deserialize)]
#[serde(default)]
struct WidgetActiveRow {
    #[serde(rename = "materialID")]
    material: ItemId,
    #[serde(rename = "KGFAOCOEDMO")]
    is_guest_can_activate: bool,
    #[serde(rename = "NAHGKIAMFIP")]
    galleries: Vec<u32>,
    /// `"133302068,68001;133315035,35002"`: group and region config pairs.
    #[serde(rename = "FNIHLIGOIIP")]
    regions: String,
    #[serde(rename = "KHCJDCKBJAD")]
    scenes: Vec<SceneId>,
    #[serde(rename = "GHJKMJNFPMO")]
    cities: Vec<u32>,
}

/// The widget's active row and the sets built from it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WidgetActive {
    /// Active in another player's scene too.
    pub guest_can_activate: bool,
    pub galleries: BTreeSet<u32>,
    pub regions: BTreeSet<(GroupId, ConfigId)>,
    pub scenes: BTreeSet<SceneId>,
    pub cities: BTreeSet<u32>,
}

impl WidgetActive {
    /// A region entry that is not two numbers fails the load.
    fn from_row(row: WidgetActiveRow) -> Result<Self, String> {
        let mut regions = BTreeSet::new();
        for pair in row.regions.split(';').filter(|pair| !pair.is_empty()) {
            let numbers: Result<Vec<u32>, _> = pair.split(',').map(str::parse).collect();
            let Ok([group, config]) = numbers.as_deref() else {
                return Err(format!("region {pair:?} is not a group and a config id"));
            };
            regions.insert((GroupId(*group), ConfigId(*config)));
        }

        Ok(Self {
            guest_can_activate: row.is_guest_can_activate,
            galleries: row.galleries.into_iter().collect(),
            regions,
            scenes: row.scenes.into_iter().collect(),
            cities: row.cities.into_iter().collect(),
        })
    }
}

/// `ConfigWidgetNew.json` by material, each row carrying its legacy `$type` when it has one.
#[derive(Clone, Debug, Default)]
pub struct WidgetTables {
    pub widgets: BTreeMap<ItemId, WidgetRow>,
    pub cd_groups: BTreeMap<u32, CdGroupRow>,
    pub gadgets: BTreeMap<GadgetId, WidgetGadgetRow>,
    /// (`cameraID`, entity config id) to the scan id.
    pub camera_scans: BTreeMap<(u32, u32), u32>,
    pub fireworks: BTreeMap<ItemId, FireworksRow>,
    pub fireworks_launch: Vec<FireworksLaunchRow>,
    pub actives: BTreeMap<ItemId, WidgetActive>,
    pub seekers: BTreeMap<u32, WidgetSeekerRow>,
}

/// The gadgets one seeker row stands for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeekerGadgets<'a> {
    pub row: &'a WidgetSeekerRow,
    pub gadgets: &'a [GadgetId],
    /// Marked only while its group has yet to spawn it.
    pub hidden: bool,
}

impl WidgetTables {
    /// Any of the files may be absent.
    ///
    /// A pack with none loads empty.
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let new = optional::<WidgetNewFile>(pack, WIDGET_NEW);
        let legacy = optional::<LegacyFile>(pack, WIDGET_LEGACY);
        let scans = optional::<Vec<CameraScanRow>>(pack, WIDGET_CAMERA_SCAN);
        let fireworks = optional::<Vec<FireworksRow>>(pack, FIREWORKS_EXCEL);
        let launch = optional::<Vec<FireworksLaunchRow>>(pack, FIREWORKS_LAUNCH_EXCEL);
        let actives = optional::<Vec<WidgetActiveRow>>(pack, WIDGET_ACTIVE_EXCEL)
            .and_then(|rows| actives(WIDGET_ACTIVE_EXCEL, rows));
        let seekers = optional::<Vec<WidgetSeekerRow>>(pack, WIDGET_SEEKER_EXCEL);

        match (new, legacy, scans, fireworks, launch, actives, seekers) {
            (
                Ok(new),
                Ok(legacy),
                Ok(scans),
                Ok(fireworks),
                Ok(launch),
                Ok(actives),
                Ok(seekers),
            ) => {
                let by_material = fireworks.into_iter().map(|row| (row.material, row));
                let mut tables = Self::from_files(new, legacy, scans);
                tables.fireworks = by_material.collect();
                tables.fireworks_launch = launch;
                tables.actives = actives;
                tables.seekers = seekers.into_iter().map(|row| (row.id, row)).collect();

                Ok(tables)
            }
            (new, legacy, scans, fireworks, launch, actives, seekers) => {
                let errors = [
                    new.err(),
                    legacy.err(),
                    scans.err(),
                    fireworks.err(),
                    launch.err(),
                    actives.err(),
                    seekers.err(),
                ];
                Err(errors.into_iter().flatten().collect())
            }
        }
    }

    fn from_files(new: WidgetNewFile, legacy: LegacyFile, scans: Vec<CameraScanRow>) -> Self {
        let mut widgets = BTreeMap::new();
        for (material, mut row) in new.widget_config_map {
            row.material = ItemId(material);
            row.legacy_type = legacy
                .widgets
                .get(&material)
                .map(|old| old.type_name.clone());
            widgets.insert(row.material, row);
        }

        // A repeated pair keeps its first row.
        let mut camera_scans = BTreeMap::new();
        for scan in scans {
            camera_scans
                .entry((scan.camera_id, scan.config_id))
                .or_insert(scan.id);
        }

        Self {
            widgets,
            cd_groups: new.cd_group_config_map,
            gadgets: new
                .gadget_config_map
                .into_iter()
                .map(|(gadget, row)| (GadgetId(gadget), row))
                .collect(),
            camera_scans,
            ..Self::default()
        }
    }

    pub fn widget(&self, material: ItemId) -> Option<&WidgetRow> {
        self.widgets.get(&material)
    }

    /// The widget's active row, if any.
    pub fn active(&self, material: ItemId) -> Option<&WidgetActive> {
        self.actives.get(&material)
    }

    pub fn cd_group(&self, group: u32) -> Option<&CdGroupRow> {
        self.cd_groups.get(&group)
    }

    pub fn gadget(&self, gadget: GadgetId) -> Option<&WidgetGadgetRow> {
        self.gadgets.get(&gadget)
    }

    /// The config id is the target's avatar, monster or gadget id.
    pub fn camera_scan(&self, camera: u32, config_id: u32) -> Option<u32> {
        self.camera_scans.get(&(camera, config_id)).copied()
    }

    pub fn fireworks(&self, material: ItemId) -> Option<&FireworksRow> {
        self.fireworks.get(&material)
    }

    pub fn fireworks_launch(&self, kind: FireworksLaunchParam) -> Option<&FireworksLaunchRow> {
        let mut rows = self.fireworks_launch.iter();
        rows.find(|row| row.launch_param_type == kind)
    }

    pub fn seeker_gadgets(&self, seeker: u32) -> Option<SeekerGadgets<'_>> {
        let row = self.seekers.get(&seeker)?;
        let hidden = row.target_type == SeekerTarget::VirtualMark;
        let listing = if hidden && row.gadget_id_list.is_empty() {
            self.seekers.get(&seeker.checked_sub(1)?)?
        } else {
            row
        };

        Some(SeekerGadgets { row, gadgets: &listing.gadget_id_list, hidden })
    }

    /// Every gadget any treasure compass marks.
    pub fn sought_gadgets(&self) -> BTreeSet<GadgetId> {
        let rows = self.seekers.values();
        rows.flat_map(|row| row.gadget_id_list.iter().copied())
            .collect()
    }

    /// Every revive material listed by any row.
    pub fn lunch_box_revive(&self) -> BTreeSet<ItemId> {
        let rows = self.widgets.values();
        rows.flat_map(|row| row.revive_materials.iter().copied())
            .collect()
    }

    /// Both heal lists of every row.
    pub fn lunch_box_heal(&self) -> BTreeSet<ItemId> {
        let mut heal = BTreeSet::new();
        for row in self.widgets.values() {
            heal.extend(row.heal_materials.notice_add_hp_materials.iter().copied());
            heal.extend(row.heal_materials.other_add_hp_materials.iter().copied());
        }

        heal
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![self.widgets.len(), self.cd_groups.len()]
    }
}

impl FromIterator<WidgetRow> for WidgetTables {
    fn from_iter<I: IntoIterator<Item = WidgetRow>>(rows: I) -> Self {
        let widgets = rows.into_iter().map(|row| (row.material, row)).collect();
        Self { widgets, ..Self::default() }
    }
}

/// Keyed by material, the first row of one kept.
fn actives(
    path: &str,
    rows: Vec<WidgetActiveRow>,
) -> Result<BTreeMap<ItemId, WidgetActive>, PackError> {
    let mut actives = BTreeMap::new();
    for (row, active) in rows.into_iter().enumerate() {
        let material = active.material;
        let parsed = WidgetActive::from_row(active).map_err(|message| PackError::Invalid {
            path: path.to_owned(),
            row,
            message,
        })?;
        actives.entry(material).or_insert(parsed);
    }

    Ok(actives)
}

fn optional<T: Default + serde::de::DeserializeOwned>(
    pack: &PackDir,
    relative: &str,
) -> Result<T, PackError> {
    match read_json(pack, relative) {
        Err(PackError::Io { ref source, .. }) if source.kind() == ErrorKind::NotFound => {
            Ok(T::default())
        }
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_compass_row_reads_its_levels_and_reaches() {
        let new = r#"{"widgetConfigMap": {"220123": {"$type": "GJFBJPLDEEE",
            "BEKOAALPLDB": [{"GHFGMPOCJDI": [1, 2, 3, 4], "areaId": 70, "level": 3,
                "offeringId": 10, "searchType": "RANGE_SEARCH"}],
            "BGODBLEGPDJ": 50, "BJGOLGOIDPJ": 10, "HGAOBPNDMLE": 200, "PGIMIDAHHHL": 260}}}"#;
        let tables = tables(new, "{}");
        let row = tables.widget(ItemId(220123)).unwrap();

        let level = SeekerLevelRow {
            area_id: 70,
            offering_id: 10,
            level: 3,
            search_type: SeekerSearch::RangeSearch,
            seekers: vec![1, 2, 3, 4],
        };
        assert_eq!(row.seeker_levels, [level]);
        assert_eq!(
            (row.seeker_single_reach, row.seeker_range_reach),
            (200, 260)
        );
        assert_eq!((row.seeker_range_marks, row.seeker_area_marks), (10, 50));
    }

    #[test]
    fn a_hidden_seeker_row_stands_for_the_gadgets_of_the_row_before_it() {
        let row = |id, target_type, gadgets: &[u32]| {
            let gadget_id_list = gadgets.iter().copied().map(GadgetId).collect();
            let row = WidgetSeekerRow {
                id,
                target_type,
                gadget_id_list,
                ..WidgetSeekerRow::default()
            };
            (id, row)
        };
        let seekers = BTreeMap::from([
            row(2, SeekerTarget::ExplicitMark, &[70211012]),
            row(3, SeekerTarget::VirtualMark, &[]),
        ]);
        let tables = WidgetTables { seekers, ..WidgetTables::default() };

        let chests = tables.seeker_gadgets(3).unwrap();

        assert_eq!(
            (chests.gadgets, chests.hidden),
            (&[GadgetId(70211012)][..], true)
        );
        assert!(!tables.seeker_gadgets(2).unwrap().hidden);
        assert!(tables.seeker_gadgets(1).is_none());
    }

    fn tables(new: &str, legacy: &str) -> WidgetTables {
        WidgetTables::from_files(
            serde_json::from_str(new).unwrap(),
            serde_json::from_str(legacy).unwrap(),
            Vec::new(),
        )
    }

    #[test]
    fn a_bonfire_row_reads_its_combat_destroy_distance() {
        let tables = tables(
            r#"{ "widgetConfigMap": { "220006": { "$type": "MFHKLODLEDM", "cdGroup": 11,
                "combatDestroyDistance": 40.0, "gadgetId": 70500003, "lastingTime": 300 } } }"#,
            r#"{ "widgets": {} }"#,
        );

        let bonfire = tables.widget(ItemId(220006)).unwrap();

        assert_eq!(bonfire.combat_destroy_distance, 40.0);
        assert_eq!(bonfire.lasting_time_s, 300);
    }

    #[test]
    fn a_capture_widget_reads_its_capture_tags() {
        let tables = tables(
            r#"{ "widgetConfigMap": { "220043": { "$type": "BJDIOFNCDCA", "cdGroup": 22,
                "captureTagArray": [1001, 1002, 1003], "isEnterCodex": true,
                "tags": ["ActionPanel"] } } }"#,
            r#"{ "widgets": {} }"#,
        );

        let net = tables.widget(ItemId(220043)).unwrap();

        assert_eq!(net.capture_tag_array, [1001, 1002, 1003]);
        assert!(net.is_enter_codex);
    }

    #[test]
    fn a_widget_row_reads_its_group_tags_and_kind_fields() {
        let tables = tables(
            r#"{ "widgetConfigMap": {
                "220017": { "$type": "HNCFFPEJDPL", "cdGroup": 7, "gadgetId": 70500014,
                    "isConsumeMaterial": true, "lastingTime": 6, "maxCountByPlayer": 1,
                    "maxCountInScene": 5, "tags": ["ActionPanel"] },
                "220014": { "$type": "DBDDDDGMNND", "cdGroup": 3, "isTeam": true,
                    "tags": ["FlyAttach", "SomethingNew"] } },
              "cdGroupConfigMap": { "7": { "coolDownSuccess": 120.0 },
                "1": { "coolDownFail": 5.0, "coolDownSuccess": 300.0, "isUnderTimeScale": true } },
              "gadgetConfigMap": {} }"#,
            r#"{ "widgets": {
                "220017": { "$type": "ConfigWidgetGadgetBuilder", "coolDown": 120 } } }"#,
        );

        let builder = tables.widget(ItemId(220017)).unwrap();
        assert_eq!(builder.material, ItemId(220017));
        assert_eq!(builder.type_name, "HNCFFPEJDPL");
        assert_eq!(
            builder.legacy_type.as_deref(),
            Some("ConfigWidgetGadgetBuilder")
        );
        assert_eq!(
            (builder.cd_group, builder.gadget_id),
            (7, GadgetId(70500014))
        );
        assert!(builder.is_consume_material);
        assert_eq!(builder.tags, [WidgetOccupyTag::ActionPanel]);
        assert_eq!(builder.lasting_time_s, 6);
        assert_eq!(
            (builder.max_count_in_scene, builder.max_count_by_player),
            (5, 1)
        );

        let attach = tables.widget(ItemId(220014)).unwrap();
        assert_eq!(attach.legacy_type, None);
        assert!(attach.is_team && !builder.is_team);
        assert_eq!(
            attach.tags,
            [WidgetOccupyTag::FlyAttach, WidgetOccupyTag::Unknown]
        );

        let group = tables.cd_group(1).unwrap();
        assert_eq!((group.success_s, group.fail_s), (300.0, 5.0));
        assert!(group.is_under_time_scale);

        assert_eq!(tables.cd_group(7).unwrap().fail_s, 0.0);
        assert_eq!(tables.row_counts(), [2, 2]);
    }

    #[test]
    fn a_widget_gadget_row_reads_its_caps_and_distances() {
        let tables = tables(
            r#"{ "gadgetConfigMap": { "70500025": { "combatDestroyDistance": 40.0,
                "distanceDestroyDistance": 80.0, "isCombatDestroy": true,
                "isDistanceDestroy": true, "maxCountByPlayer": 1, "maxCountInScene": 1,
                "radius": 0.5 } } }"#,
            "{}",
        );

        let pot = tables.gadget(GadgetId(70500025)).unwrap();

        let expected = WidgetGadgetRow {
            max_count_by_player: 1,
            max_count_in_scene: 1,
            is_distance_destroy: true,
            distance_destroy_distance: 80.0,
            is_combat_destroy: true,
            combat_destroy_distance: 40.0,
        };

        assert_eq!(*pot, expected);
        assert_eq!(tables.gadget(GadgetId(70500014)), None);
    }

    #[test]
    fn a_widget_row_reads_its_detector_and_camera_fields() {
        let tables = tables(
            r#"{ "widgetConfigMap": {
                "220002": { "$type": "MDFBMCJMCFI", "cdGroup": 1, "gatherPointType": 4002,
                    "gridSearchRange": 999, "hintGroup": 3, "hintRadius": 160,
                    "nearbyRadius": 80 },
                "220036": { "$type": "DDECJCBIBNB", "cameraID": 1, "cdGroup": 6 } } }"#,
            "{}",
        );

        let detector = tables.widget(ItemId(220002)).unwrap();
        let camera = tables.widget(ItemId(220036)).unwrap();

        let searched = (
            detector.gather_point_type,
            detector.grid_search_range,
            detector.nearby_radius,
        );
        assert_eq!(searched, (4002, 999, 80));
        assert_eq!((detector.hint_group, detector.hint_radius), (3, 160));
        assert_eq!(camera.camera_id, 1);
    }

    #[test]
    fn a_treasure_map_detector_row_reads_its_reach_and_gadget_duration() {
        let tables = tables(
            r#"{ "widgetConfigMap": {
                "220013": { "$type": "ConfigWidgetToyTreasureMapDetector", "cdGroup": 5,
                    "detectRange": 90, "gadgetDuration": 1800, "gadgetId": 70500013,
                    "radiusSucc": 20 } } }"#,
            "{}",
        );

        let detector = tables.widget(ItemId(220013)).unwrap();

        assert_eq!((detector.radius_succ, detector.detect_range), (20, 90));
        assert_eq!(detector.gadget_id, GadgetId(70500013));
        assert_eq!(detector.gadget_duration_s, 1800);
    }

    #[test]
    fn camera_scans_key_the_scan_id_by_camera_and_config() {
        let scans = serde_json::from_str(
            r#"[ { "action": "WIDGET_CAMERA_ACTION_NOTIFY_SERVER", "cameraID": 1,
                    "configID": 70330092, "id": 1 },
                 { "cameraID": 2, "gadgetIdList": [73055004], "id": 2 },
                 { "cameraID": 1, "configID": 70330092, "id": 3 } ]"#,
        )
        .unwrap();

        let tables =
            WidgetTables::from_files(WidgetNewFile::default(), LegacyFile::default(), scans);

        assert_eq!(tables.camera_scan(1, 70330092), Some(1));
        assert_eq!(tables.camera_scan(2, 0), Some(2));
        assert_eq!(tables.camera_scan(2, 73055004), None);
    }

    #[test]
    fn a_weather_wizard_row_reads_its_shield_max_and_chain_value() {
        let tables = tables(
            r#"{ "widgetConfigMap": { "220072": { "$type": "GDHOBMCFAHB", "cdGroup": 19,
                "gadgetChainId": 100005, "levelSGVKey": "SGV_Weather_Wizard_Chain_Level",
                "shieldMax": 3, "tags": ["FlyAttach"] } } }"#,
            "{}",
        );

        let wizard = tables.widget(ItemId(220072)).unwrap();

        assert_eq!(wizard.shield_max, 3);
        assert_eq!(wizard.gadget_chain_id, 100005);
        assert_eq!(wizard.level_sgv_key, "SGV_Weather_Wizard_Chain_Level");
    }

    #[test]
    fn a_widget_row_reads_its_light_stone_fields() {
        let tables = tables(
            r#"{ "widgetConfigMap": { "220048": { "$type": "PJONBJIKAPC", "cdGroup": 25,
                "gadgetChainId": 100003, "gatherPointType": 4012, "hintRadius": 80,
                "levelCdGroupIdArray": [25, 25, 27], "levelEnergyLimitArray": [1, 3, 4],
                "quickUseOpenLevel": 2, "skyCrystalDetectorOpenLevel": 8 } } }"#,
            "{}",
        );

        let stone = tables.widget(ItemId(220048)).unwrap();

        assert_eq!(stone.level_cd_group_id_array, [25, 25, 27]);
        assert_eq!(stone.level_energy_limit_array, [1, 3, 4]);

        let levels = (
            stone.quick_use_open_level,
            stone.sky_crystal_detector_open_level,
        );
        assert_eq!(levels, (2, 8));
        assert_eq!(stone.quick_use_cost_energy, None);
    }

    #[test]
    fn a_widget_row_reads_its_crystal_toy_fields() {
        let tables = tables(
            r#"{ "widgetConfigMap": { "220049": { "$type": "ConfigWidgetToyCrystal",
                "cdGroup": 24, "energyCost": 6.0,
                "meterType": "MichiaeMatsuriCrystalEnergy" } } }"#,
            "{}",
        );

        let crystal = tables.widget(ItemId(220049)).unwrap();

        assert_eq!(crystal.energy_cost, 6.0);
        assert_eq!(crystal.meter_type, "MichiaeMatsuriCrystalEnergy");
    }

    #[test]
    fn an_attach_ability_group_row_reads_its_second_group_and_shared_group() {
        let tables = tables(
            r#"{ "widgetConfigMap": {
                "220029": { "$type": "LAGGOAJNAML", "abilityGroupName": "",
                    "abilityGroupNameSecond": "ActivityAbility_LudiHarpastum_BombTypeA",
                    "cdGroup": 18, "isUpdateCDAfterAbilityTrigger": true },
                "220043": { "$type": "BJDIOFNCDCA", "cdGroup": 22, "sharedCdGroup": 23,
                    "isSkipTakeOffAbilityGroupWhenChangeAvatar": true } } }"#,
            "{}",
        );

        let bomb = tables.widget(ItemId(220029)).unwrap();
        let net = tables.widget(ItemId(220043)).unwrap();

        assert_eq!(
            bomb.ability_group_name_second,
            "ActivityAbility_LudiHarpastum_BombTypeA"
        );
        assert!(bomb.is_update_cd_after_ability_trigger);
        assert_eq!((bomb.shared_cd_group, net.shared_cd_group), (0, 23));
        assert!(net.is_skip_take_off_ability_group_when_change_avatar);
    }

    #[test]
    fn the_lunch_box_sets_merge_every_row_that_lists_them() {
        let tables = tables(
            r#"{ "widgetConfigMap": { "220008": { "$type": "OPDOKGCHLGG", "cdGroup": 14,
                "reviveMaterials": [108004, 108005],
                "healMaterials": { "BIOHLCCKPCM": ["Recovery"],
                    "noticeAddHpMaterials": [108011], "otherAddHpMaterials": [108012] } } } }"#,
            "{}",
        );

        assert_eq!(
            tables.lunch_box_revive(),
            BTreeSet::from([ItemId(108004), ItemId(108005)])
        );
        assert_eq!(
            tables.lunch_box_heal(),
            BTreeSet::from([ItemId(108011), ItemId(108012)])
        );
    }

    #[test]
    fn empty_files_load_no_widgets() {
        let tables = tables("{}", "{}");

        assert!(tables.widgets.is_empty() && tables.cd_groups.is_empty());
    }

    fn parse_actives(json: &str) -> Result<BTreeMap<ItemId, WidgetActive>, PackError> {
        actives("actives", serde_json::from_str(json).unwrap())
    }

    #[test]
    fn an_active_row_reads_its_obfuscated_lists_and_region_pairs() {
        let actives = parse_actives(
            r#"[{"FNIHLIGOIIP": "133315035,35001;133302068,68002", "GHJKMJNFPMO": [4],
                 "KGFAOCOEDMO": true, "KHCJDCKBJAD": [7], "NAHGKIAMFIP": [28019, 28023],
                 "materialID": 220063},
                {"FNIHLIGOIIP": "", "materialID": 220073}]"#,
        )
        .unwrap();

        let camera = &actives[&ItemId(220063)];
        assert!(camera.guest_can_activate);
        assert_eq!(camera.galleries, BTreeSet::from([28019, 28023]));

        let regions = [
            (GroupId(133302068), ConfigId(68002)),
            (GroupId(133315035), ConfigId(35001)),
        ];
        assert_eq!(camera.regions, BTreeSet::from(regions));
        assert_eq!(camera.scenes, BTreeSet::from([SceneId(7)]));
        assert_eq!(camera.cities, BTreeSet::from([4]));
        assert_eq!(actives[&ItemId(220073)], WidgetActive::default());
    }

    #[test]
    fn an_active_region_entry_not_of_two_numbers_fails_naming_its_row() {
        for regions in ["133315035", "133315035,35001,1", "133315035,x"] {
            let json = format!(r#"[{{"materialID": 1}}, {{"FNIHLIGOIIP": "{regions}"}}]"#);

            let error = parse_actives(&json).unwrap_err();

            assert!(
                matches!(error, PackError::Invalid { row: 1, .. }),
                "{regions}: {error}"
            );
        }
    }

    #[test]
    fn a_row_reads_its_business_type_and_none_is_resident() {
        let tables = tables(
            r#"{ "widgetConfigMap": { "220049": { "businessType": "Activity", "cdGroup": 24 },
                "220006": { "cdGroup": 11 } } }"#,
            r#"{ "widgets": {} }"#,
        );

        let business = |id| tables.widget(ItemId(id)).unwrap().business_type;

        assert_eq!(business(220049), WidgetBusinessType::Activity);
        assert_eq!(business(220006), WidgetBusinessType::Resident);
    }

    #[test]
    fn an_unknown_business_type_loads_as_unknown() {
        let tables = tables(
            r#"{ "widgetConfigMap": { "220049": { "businessType": "Festival", "cdGroup": 24 } } }"#,
            r#"{ "widgets": {} }"#,
        );

        let business = tables.widget(ItemId(220049)).unwrap().business_type;

        assert_eq!(business, WidgetBusinessType::Unknown);
    }
}
