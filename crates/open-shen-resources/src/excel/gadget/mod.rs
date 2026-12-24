pub(crate) mod fish;
pub(crate) mod ice_creature;
pub(crate) mod snezhnaya_train;

use open_shen_types::{DropId, GadgetId, GroupId, ItemCount, ItemId, Vec3};
use serde::{Deserialize, Deserializer};

use crate::excel::item_counts;
use crate::table::Row;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GadgetRow {
    pub id: GadgetId,
    /// The entity type name, `Chest` or `GatherObject`. Empty on many 7.2 rows.
    #[serde(rename = "type")]
    pub gadget_type: String,
    /// `VISION_LEVEL_SUPER` and the like. Empty when absent.
    pub vision_level: String,
    /// The `BinOutput/Gadget` config name. Empty when absent.
    pub json_name: String,
    pub has_move: bool,
    /// 0 for none.
    pub chain_id: u32,
}

/// A base of 0 gets no prop.
///
/// Each curve is a `GadgetCurveExcelConfigData` type name.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GadgetPropRow {
    pub id: GadgetId,
    pub hp: f32,
    pub hp_curve: String,
    pub attack: f32,
    pub attack_curve: String,
    pub defense: f32,
    pub defense_curve: String,
}

/// One level of every gadget grow curve.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GadgetCurveRow {
    pub level: u32,
    pub curve_infos: Vec<GadgetCurveInfo>,
}

/// `{"type": "GROW_CURVE_HP", "arith": "ARITH_MULTI", "value": 5.367859}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GadgetCurveInfo {
    #[serde(rename = "type")]
    pub grow_curve: String,
    pub arith: String,
    pub value: f32,
}

impl GadgetCurveRow {
    pub fn info(&self, grow_curve: &str) -> Option<&GadgetCurveInfo> {
        self.curve_infos
            .iter()
            .find(|info| info.grow_curve == grow_curve)
    }
}

/// A gadget chain row.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GadgetChainRow {
    pub chain_id: u32,
    pub init_level: u32,
    pub max_level: u32,
    pub is_allow_lua_revise: bool,
    /// The team buff each level grants, level 1 first.
    pub buff_list: Vec<u32>,
}

/// Keyed by `pointType`, the key a gather lookup uses.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GatherRow {
    pub point_type: u32,
    pub gadget_id: GadgetId,
    pub item_id: ItemId,
    #[serde(rename = "extraItemIdVec")]
    pub extra_item_ids: Vec<ItemId>,
    /// Replaced by `saveType` through `CONST_VALUE_GATHER_SAVETYPE_TO_GATHERID`.
    pub refresh_id: u32,
    pub is_forbid_guest: bool,
    pub init_disable_interact: bool,
    /// `POINT_AIR` for fruit hanging off its tree. Empty when absent.
    pub point_location: String,
    /// The multiplayer gather area, 0 for most rows.
    pub area_id: u32,
    pub save_type: GatherSaveType,
}

/// The gather save type, with its values. Most 7.2 rows leave it off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum GatherSaveType {
    #[serde(rename = "GATHER_SAVE_TYPE_LOW")]
    Low = 1,
    #[serde(rename = "GATHER_SAVE_TYPE_MID")]
    Mid = 2,
    #[serde(rename = "GATHER_SAVE_TYPE_HIGH")]
    High = 3,
    #[serde(rename = "GATHER_SAVE_TYPE_OWN")]
    Own = 4,
    #[default]
    #[serde(rename = "GATHER_SAVE_TYPE_NONE", other)]
    None = 0,
}

impl GatherSaveType {
    /// An unknown value reads as `None`.
    pub const fn from_value(value: u32) -> Self {
        match value {
            1 => Self::Low,
            2 => Self::Mid,
            3 => Self::High,
            4 => Self::Own,
            _ => Self::None,
        }
    }
}

/// `GatherBundleExcelConfigData`: a base gadget and the gather points hanging off it.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GatherBundleRow {
    pub id: u32,
    pub base_gadget_id: GadgetId,
    /// Padding `{}` kept: a point's index is its place in this list, type 0 for none.
    pub points: Vec<GatherBundlePoint>,
}

/// Offset and rotation relative to the bundle's base.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GatherBundlePoint {
    pub point_type: u32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub offset_z: f32,
    pub rot_x: f32,
    pub rot_y: f32,
    pub rot_z: f32,
}

impl GatherBundlePoint {
    pub fn offset(&self) -> Vec3 {
        Vec3::new(self.offset_x, self.offset_y, self.offset_z)
    }

    pub fn rot(&self) -> Vec3 {
        Vec3::new(self.rot_x, self.rot_y, self.rot_z)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GadgetInteractRow {
    pub interact_id: u32,
    #[serde(deserialize_with = "interact_actions")]
    pub action_list: Vec<InteractAction>,
    #[serde(deserialize_with = "interact_conds")]
    pub cond_list: Vec<InteractCond>,
    #[serde(deserialize_with = "item_counts")]
    pub cost_items: Vec<ItemCount>,
    pub is_mp_mode_interact: bool,
    pub is_guest_interact: bool,
}

/// `{"actionType": "INTERACT_ACTION_STATE", "param": [201, 0]}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InteractAction {
    pub action_type: String,
    pub param: Vec<i64>,
}

/// `{"condType": "INTERACT_COND_PLAYER_LEVEL_GREATER_EQUAL_THAN", "param": ["30", ""]}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InteractCond {
    pub cond_type: String,
    pub param: Vec<String>,
}

/// Drops the `{"param": [0, 0]}` entries the dump pads `actionList` with.
fn interact_actions<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<InteractAction>, D::Error> {
    let mut actions = Vec::<InteractAction>::deserialize(deserializer)?;
    actions.retain(|action| !action.action_type.is_empty());

    Ok(actions)
}

fn interact_conds<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<InteractCond>, D::Error> {
    let mut conds = Vec::<InteractCond>::deserialize(deserializer)?;
    conds.retain(|cond| !cond.cond_type.is_empty());

    Ok(conds)
}

/// The 7.2 client's `TreeType` names.
///
/// A tree type code is its place here plus one.
pub const TREE_TYPES: [&str; 34] = [
    "TREE_TYPE_BIRCH",
    "TREE_TYPE_MAPLE",
    "TREE_TYPE_PINE",
    "TREE_TYPE_POPULUS_EUPHRATICA",
    "TREE_TYPE_BAMBOO",
    "TREE_TYPE_ENERGY_WOOD",
    "TREE_TYPE_CYPRESS",
    "TREE_TYPE_FIRTREE",
    "TREE_TYPE_CERASUS",
    "TREE_TYPE_ACER",
    "TREE_TYPE_CRYPTOMERIA",
    "TREE_TYPE_OTOGI",
    "TREE_TYPE_FICUS",
    "TREE_TYPE_MELIA",
    "TREE_TYPE_MARATTIA",
    "TREE_TYPE_TAMARIX",
    "TREE_TYPE_SYLVESTRIS",
    "TREE_TYPE_PLATANUS_ACERIFOLIA",
    "TREE_TYPE_TILIA_CORDATA",
    "TREE_TYPE_FRAXINUS_EXCELSIOR",
    "TREE_TYPE_CUPRESSUS_SEMPERVIRENS",
    "TREE_TYPE_COTINUS",
    "TREE_TYPE_QUERCUS",
    "TREE_TYPE_DELICIOSA",
    "TREE_TYPE_COUROUPITA",
    "TREE_TYPE_BACTRIS",
    "TREE_TYPE_YINLENGSHANSHU",
    "TREE_TYPE_ZHENSHU",
    "TREE_TYPE_XIALISHU",
    "TREE_TYPE_KAISHU",
    "TREE_TYPE_XUEYANG",
    "TREE_TYPE_BAIHUA",
    "TREE_TYPE_QINGJU",
    "TREE_TYPE_LUOYESONG",
];

/// `TreeDropExcelConfigData`, keyed by tree type code.
///
/// 3.4's `talentExtraDropId` is gone in 7.2.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TreeDropRow {
    /// 0 for a name outside `TREE_TYPES`, which the table drops.
    #[serde(deserialize_with = "tree_type_code")]
    pub tree_type: u32,
    pub drop_id: DropId,
}

fn tree_type_code<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let name = String::deserialize(deserializer)?;
    let index = TREE_TYPES.iter().position(|known| *known == name);

    Ok(index.map_or(0, |index| index as u32 + 1))
}

/// `DeshretObeliskArgumentExcelConfigData`: the chests an obelisk marks, by group and gadget id.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeshretObeliskRow {
    pub argument_id: u32,
    pub group_id_list: Vec<GroupId>,
    pub gadget_id_list: Vec<GadgetId>,
}

impl Row for DeshretObeliskRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.argument_id
    }
}

/// `TrueIceResourceExcelConfigData`: a gadget of True Ice, which Snezhnaya's ice creature skill melts.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrueIceRow {
    pub gadget_id: GadgetId,
    /// The ice creature material melting it gives back.
    #[serde(rename = "KCOAKCNMIPD")]
    pub material: u32,
}

impl Row for TrueIceRow {
    type Key = GadgetId;
    fn key(&self) -> GadgetId {
        self.gadget_id
    }
}

/// `VehicleExcelConfigData`: the feature tag group a vehicle gadget carries. 0 is none.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VehicleRow {
    pub id: GadgetId,
    #[serde(rename = "featureTagGroupID")]
    pub feature_tag_group_id: u32,
}

impl Row for VehicleRow {
    type Key = GadgetId;
    fn key(&self) -> GadgetId {
        self.id
    }
}

impl Row for GadgetRow {
    type Key = GadgetId;
    fn key(&self) -> GadgetId {
        self.id
    }
}

impl Row for GadgetPropRow {
    type Key = GadgetId;
    fn key(&self) -> GadgetId {
        self.id
    }
}

impl Row for GadgetCurveRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.level
    }
}

impl Row for GadgetChainRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.chain_id
    }
}

impl Row for GatherRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.point_type
    }
}

impl Row for GatherBundleRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for TreeDropRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.tree_type
    }
}

impl Row for GadgetInteractRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.interact_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vehicle_row_reads_its_gadget_and_tag_group_and_a_bare_one_none() {
        let rows: Vec<VehicleRow> = serde_json::from_str(
            r#"[{"PLEKNGHGHKF": true, "featureTagGroupID": 30000011, "id": 45003011},
                {"id": 45001001}]"#,
        )
        .unwrap();

        let read: Vec<(GadgetId, u32)> = rows
            .iter()
            .map(|row| (row.key(), row.feature_tag_group_id))
            .collect();
        assert_eq!(
            read,
            [(GadgetId(45003011), 30000011), (GadgetId(45001001), 0)]
        );
    }

    #[test]
    fn a_tree_drop_row_is_keyed_by_its_tree_type_code() {
        let rows: Vec<TreeDropRow> = serde_json::from_str(
            r#"[{"dropId": 21300001, "treeType": "TREE_TYPE_BIRCH"},
                {"dropId": 21300034, "treeType": "TREE_TYPE_LUOYESONG"},
                {"dropId": 21300099, "treeType": "TREE_TYPE_UNKNOWN"}]"#,
        )
        .unwrap();

        let keys: Vec<(u32, DropId)> = rows.iter().map(|row| (row.key(), row.drop_id)).collect();
        assert_eq!(
            keys,
            [
                (1, DropId(21300001)),
                (34, DropId(21300034)),
                (0, DropId(21300099))
            ]
        );
    }

    #[test]
    fn a_gadget_row_reads_its_type_and_vision_level() {
        let rows: Vec<GadgetRow> = serde_json::from_str(
            r#"[{"id": 70210101, "type": "Chest", "visionLevel": "VISION_LEVEL_LITTLE_REMOTE",
                 "jsonName": "SceneObj_Chest_Default_Lv1", "campID": 9999},
                {"chainId": 100002, "id": 70290001}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].id, GadgetId(70210101));
        assert_eq!((rows[0].chain_id, rows[1].chain_id), (0, 100002));
        assert_eq!(rows[0].gadget_type, "Chest");
        assert_eq!(rows[0].vision_level, "VISION_LEVEL_LITTLE_REMOTE");
        assert_eq!(rows[0].json_name, "SceneObj_Chest_Default_Lv1");
        assert_eq!(
            (rows[1].gadget_type.as_str(), rows[1].vision_level.as_str()),
            ("", "")
        );
        assert_eq!(rows[1].json_name, "");
    }

    #[test]
    fn a_gadget_prop_row_reads_its_bases_and_curves() {
        let rows: Vec<GadgetPropRow> = serde_json::from_str(
            r#"[{"attack": 12.56, "attackCurve": "GROW_CURVE_ATTACK", "defense": 500.0,
                 "defenseCurve": "GROW_CURVE_DEFENSE", "hp": 1358.4,
                 "hpCurve": "GROW_CURVE_HP", "id": 70220001}]"#,
        )
        .unwrap();
        let row = &rows[0];
        assert_eq!(row.key(), GadgetId(70220001));
        assert_eq!((row.hp, row.hp_curve.as_str()), (1358.4, "GROW_CURVE_HP"));
        assert_eq!(
            (row.attack, row.attack_curve.as_str()),
            (12.56, "GROW_CURVE_ATTACK")
        );
        assert_eq!(
            (row.defense, row.defense_curve.as_str()),
            (500.0, "GROW_CURVE_DEFENSE")
        );
    }

    #[test]
    fn a_gadget_curve_row_finds_a_curve_by_its_type() {
        let rows: Vec<GadgetCurveRow> = serde_json::from_str(
            r#"[{"curveInfos": [{"arith": "ARITH_MULTI", "type": "GROW_CURVE_HP", "value": 5.367859},
                                {"arith": "ARITH_ADD", "type": "GROW_CURVE_ATTACK", "value": 2.0}],
                 "level": 1}]"#,
        )
        .unwrap();
        let row = &rows[0];
        assert_eq!(row.key(), 1);

        let hp = row.info("GROW_CURVE_HP").unwrap();
        assert_eq!((hp.arith.as_str(), hp.value), ("ARITH_MULTI", 5.367859));
        assert_eq!(row.info("GROW_CURVE_ATTACK").unwrap().arith, "ARITH_ADD");
        assert!(row.info("GROW_CURVE_DEFENSE").is_none());
    }

    #[test]
    fn a_gadget_chain_row_reads_its_levels_buffs_and_lua_revise_flag() {
        let rows: Vec<GadgetChainRow> = serde_json::from_str(
            r#"[{"chainId": 100001, "initLevel": 2, "maxLevel": 5},
                {"buffList": [500301], "chainId": 100004, "isAllowLuaRevise": true,
                 "maxLevel": 5}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].key(), 100001);
        assert_eq!((rows[0].init_level, rows[0].max_level), (2, 5));
        assert!(!rows[0].is_allow_lua_revise);
        assert_eq!((rows[1].key(), rows[1].init_level), (100004, 0));
        assert!(rows[1].is_allow_lua_revise);
        assert!(rows[0].buff_list.is_empty());
        assert_eq!(rows[1].buff_list, [500301]);
    }

    #[test]
    fn a_gather_row_is_keyed_by_point_type() {
        let rows: Vec<GatherRow> = serde_json::from_str(
            r#"[{"areaId": 998, "gadgetId": 70520001, "initDisableInteract": true,
                 "itemId": 101001, "pointType": 1001, "refreshId": 999930,
                 "saveType": "GATHER_SAVE_TYPE_LOW"},
                {"gadgetId": 70540001, "itemId": 100055, "pointType": 2001, "isForbidGuest": true,
                 "pointLocation": "POINT_AIR"}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].key(), 1001);
        assert_eq!(rows[0].gadget_id, GadgetId(70520001));
        assert_eq!(rows[0].item_id, ItemId(101001));
        assert_eq!(rows[0].refresh_id, 999930);
        assert!(rows[0].init_disable_interact && !rows[0].is_forbid_guest);
        assert!(rows[1].is_forbid_guest && !rows[1].init_disable_interact);
        assert_eq!(rows[1].refresh_id, 0);
        assert_eq!(rows[0].point_location, "");
        assert_eq!(rows[1].point_location, "POINT_AIR");
        assert_eq!((rows[0].area_id, rows[1].area_id), (998, 0));
    }

    #[test]
    fn a_gather_row_reads_its_extra_items_and_none_when_absent() {
        let rows: Vec<GatherRow> = serde_json::from_str(
            r#"[{"extraItemIdVec": [101713], "gadgetId": 70590057, "itemId": 107016,
                 "pointType": 4012},
                {"gadgetId": 70520001, "itemId": 101001, "pointType": 1001}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].extra_item_ids, [ItemId(101713)]);
        assert!(rows[1].extra_item_ids.is_empty());
    }

    #[test]
    fn save_types_round_trip_through_their_values() {
        let all = [
            GatherSaveType::None,
            GatherSaveType::Low,
            GatherSaveType::Mid,
            GatherSaveType::High,
            GatherSaveType::Own,
        ];
        let values = all.map(|save_type| save_type as u32);

        assert_eq!(values, [0, 1, 2, 3, 4]);
        assert_eq!(values.map(GatherSaveType::from_value), all);
        assert_eq!(GatherSaveType::from_value(5), GatherSaveType::None);
    }

    #[test]
    fn a_gather_row_reads_its_save_type_and_none_when_absent_or_unknown() {
        let rows: Vec<GatherRow> = serde_json::from_str(
            r#"[{"pointType": 1, "saveType": "GATHER_SAVE_TYPE_OWN"}, {"pointType": 2},
                {"pointType": 3, "saveType": "GATHER_SAVE_TYPE_LATER"}]"#,
        )
        .unwrap();

        let types: Vec<GatherSaveType> = rows.iter().map(|row| row.save_type).collect();
        assert_eq!(
            types,
            [
                GatherSaveType::Own,
                GatherSaveType::None,
                GatherSaveType::None
            ]
        );
    }

    #[test]
    fn a_gather_bundle_row_keeps_its_padding_points() {
        let row: GatherBundleRow = serde_json::from_str(
            r#"{"baseGadgetId": 77305001, "id": 150001, "points": [
                {"pointID": 70500000, "pointType": 7001},
                {"offsetX": 0.5, "offsetY": -1.0, "offsetZ": 2.0, "pointID": 70500000,
                 "pointType": 7001, "rotX": 16.0, "rotY": -16.0, "rotZ": 19.0}, {}, {}]}"#,
        )
        .unwrap();

        assert_eq!(
            (row.key(), row.base_gadget_id),
            (150001, GadgetId(77305001))
        );

        let types: Vec<u32> = row.points.iter().map(|point| point.point_type).collect();
        assert_eq!(types, [7001, 7001, 0, 0]);
        assert_eq!(row.points[1].offset(), Vec3::new(0.5, -1.0, 2.0));
        assert_eq!(row.points[1].rot(), Vec3::new(16.0, -16.0, 19.0));
        assert_eq!(row.points[0].offset(), Vec3::ZERO);
    }

    #[test]
    fn an_interact_row_drops_the_padding_of_its_lists() {
        let rows: Vec<GadgetInteractRow> = serde_json::from_str(
            r#"[{"actionList": [{"actionType": "INTERACT_ACTION_STATE", "param": [201, 0]},
                                {"param": [0, 0]}],
                 "actionType": "INTERACT_ACTION_STATE",
                 "condList": [{"param": ["", ""]},
                              {"condType": "INTERACT_COND_WIDGET_ON", "param": ["1", ""]}],
                 "costItems": [{"count": 1, "id": 100001}, {}, {}],
                 "interactId": 1, "isMpModeInteract": true, "param1": 201}]"#,
        )
        .unwrap();
        let row = &rows[0];
        assert_eq!(row.key(), 1);
        assert_eq!(row.action_list.len(), 1);
        assert_eq!(row.action_list[0].action_type, "INTERACT_ACTION_STATE");
        assert_eq!(row.action_list[0].param, [201, 0]);
        assert_eq!(row.cond_list.len(), 1);
        assert_eq!(row.cond_list[0].cond_type, "INTERACT_COND_WIDGET_ON");

        let cost = ItemCount { item: ItemId(100001), count: 1 };
        assert_eq!(row.cost_items, [cost]);
        assert!(row.is_mp_mode_interact && !row.is_guest_interact);
    }
}
