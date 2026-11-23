use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;

use open_shen_types::{GadgetId, ItemId, SceneId};
use serde::Deserialize;

use crate::error::PackError;
use crate::json::read_json;
use crate::pack::PackDir;

pub(crate) const WIDGET_NEW: &str = "BinOutput/WidgetNew/ConfigWidgetNew.json";
pub(crate) const WIDGET_LEGACY: &str = "BinOutput/Widget/ConfigWidget.json";

/// Official `WidgetOccupyTag`: `ActionPanel` is the quick-use slot, `FlyAttach` the avatar one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum WidgetOccupyTag {
    ActionPanel,
    FlyAttach,
    #[serde(other)]
    Unknown,
}

/// The lunch box's heal lists; official merges both into its heal set.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HealMaterials {
    pub notice_add_hp_materials: Vec<ItemId>,
    pub other_add_hp_materials: Vec<ItemId>,
}

/// One `widgetConfigMap` entry, official `ConfigBaseWidgetToy` and the fields its kinds read.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WidgetRow {
    #[serde(skip)]
    pub material: ItemId,
    /// A config class name, or the 7.2 client's obfuscated one until 018's map names it.
    #[serde(rename = "$type")]
    pub type_name: String,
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
    pub invalid_scene_ids: Vec<SceneId>,
    pub ability_group_name: String,
    pub is_team: bool,
    pub buff_id: u32,
    pub hint_radius: u32,
    pub max_points: u32,
    pub recharge_points: u32,
    pub shield_max: u32,
    pub revive_materials: Vec<ItemId>,
    pub capture_tag_array: Vec<u32>,
    pub heal_materials: HealMaterials,
}

/// One `cdGroupConfigMap` entry, official `ConfigWidgetCdGroup`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CdGroupRow {
    #[serde(rename = "coolDownSuccess")]
    pub success_s: f32,
    #[serde(rename = "coolDownFail")]
    pub fail_s: f32,
    pub is_under_time_scale: bool,
}

/// One `gadgetConfigMap` entry, official `ConfigWidgetGadget`: caps and where the gadget may stand.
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

/// `ConfigWidgetNew.json` by material, each row carrying its legacy `$type` when it has one.
#[derive(Clone, Debug, Default)]
pub struct WidgetTables {
    pub widgets: BTreeMap<ItemId, WidgetRow>,
    pub cd_groups: BTreeMap<u32, CdGroupRow>,
    pub gadgets: BTreeMap<GadgetId, WidgetGadgetRow>,
}

impl WidgetTables {
    /// Either file may be absent; a pack with neither loads empty.
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let new = optional::<WidgetNewFile>(pack, WIDGET_NEW);
        let legacy = optional::<LegacyFile>(pack, WIDGET_LEGACY);
        match (new, legacy) {
            (Ok(new), Ok(legacy)) => Ok(Self::from_files(new, legacy)),
            (new, legacy) => Err([new.err(), legacy.err()].into_iter().flatten().collect()),
        }
    }

    fn from_files(new: WidgetNewFile, legacy: LegacyFile) -> Self {
        let mut widgets = BTreeMap::new();
        for (material, mut row) in new.widget_config_map {
            row.material = ItemId(material);
            row.legacy_type = legacy
                .widgets
                .get(&material)
                .map(|old| old.type_name.clone());
            widgets.insert(row.material, row);
        }

        Self {
            widgets,
            cd_groups: new.cd_group_config_map,
            gadgets: new
                .gadget_config_map
                .into_iter()
                .map(|(gadget, row)| (GadgetId(gadget), row))
                .collect(),
        }
    }

    pub fn widget(&self, material: ItemId) -> Option<&WidgetRow> {
        self.widgets.get(&material)
    }

    pub fn cd_group(&self, group: u32) -> Option<&CdGroupRow> {
        self.cd_groups.get(&group)
    }

    pub fn gadget(&self, gadget: GadgetId) -> Option<&WidgetGadgetRow> {
        self.gadgets.get(&gadget)
    }

    /// Official `lunch_box_revive_material_set`, from every row that lists revive materials.
    pub fn lunch_box_revive(&self) -> BTreeSet<ItemId> {
        let rows = self.widgets.values();
        rows.flat_map(|row| row.revive_materials.iter().copied())
            .collect()
    }

    /// Official `lunch_box_heal_material_set`: both heal lists of every row.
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
        Self {
            widgets,
            cd_groups: BTreeMap::new(),
            gadgets: BTreeMap::new(),
        }
    }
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

    fn tables(new: &str, legacy: &str) -> WidgetTables {
        WidgetTables::from_files(
            serde_json::from_str(new).unwrap(),
            serde_json::from_str(legacy).unwrap(),
        )
    }

    #[test]
    fn a_capture_widget_reads_its_capture_tags() {
        let tables = tables(
            r#"{ "widgetConfigMap": { "220043": { "$type": "BJDIOFNCDCA", "cdGroup": 22,
                "captureTagArray": [1001, 1002, 1003], "tags": ["ActionPanel"] } } }"#,
            r#"{ "widgets": {} }"#,
        );

        let net = tables.widget(ItemId(220043)).unwrap();

        assert_eq!(net.capture_tag_array, [1001, 1002, 1003]);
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
    fn a_weather_wizard_row_reads_its_shield_max() {
        let tables = tables(
            r#"{ "widgetConfigMap": { "220072": { "$type": "GDHOBMCFAHB", "cdGroup": 19,
                "shieldMax": 3, "tags": ["FlyAttach"] } } }"#,
            "{}",
        );

        assert_eq!(tables.widget(ItemId(220072)).unwrap().shield_max, 3);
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
}
