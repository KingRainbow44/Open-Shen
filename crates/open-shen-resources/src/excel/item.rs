use std::collections::BTreeMap;

use open_shen_types::{FightProp, GadgetId, ItemId, ItemType};
use serde::Deserialize;

use crate::error::PackError;
use crate::table::Row;

/// `MaterialExcelConfigData`, which also holds the virtual items (`ITEM_VIRTUAL`).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MaterialRow {
    pub id: ItemId,
    pub item_type: ItemType,
    /// 0 on the few 7.2 rows that omit it.
    pub stack_limit: u32,
    pub use_on_gain: bool,
    /// The drop's model; 0 means the default material gadget.
    pub gadget_id: GadgetId,
    pub is_split_drop: bool,
    pub material_type: MaterialType,
    /// The 3.4 name: no 7.2 key carries it, so only `Server/DropMaterial`'s `autoPick` sets it.
    pub auto_enter_bag: bool,
}

/// `materialType`; only the kinds official drops as a fake trifle are told apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum MaterialType {
    #[serde(rename = "MATERIAL_FAKE_ABSORBATE")]
    FakeAbsorbate,
    #[serde(rename = "MATERIAL_WOOD")]
    Wood,
    #[default]
    #[serde(other)]
    Other,
}

/// `ReliquaryExcelConfigData`: the depots a new artifact rolls its main and sub stats from.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReliquaryRow {
    pub id: ItemId,
    pub main_prop_depot_id: u32,
    pub append_prop_depot_id: u32,
    /// The sub stats it is created with; absent means none.
    pub append_prop_num: u32,
    pub gadget_id: GadgetId,
}

/// `HomeWorldFurnitureExcelConfigData`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FurnitureRow {
    pub id: ItemId,
    pub stack_limit: u32,
    pub special_furniture_type: SpecialFurnitureType,
}

/// `specialFurnitureType`; only the virtual kind is read, which official keeps out of the bag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum SpecialFurnitureType {
    /// The dump's own spelling.
    #[serde(rename = "VirtualFurnitrue")]
    Virtual,
    #[default]
    #[serde(other)]
    Other,
}

/// `ReliquaryMainPropExcelConfigData`; `weight` comes from the server overlay, 0 without a row.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReliquaryMainPropRow {
    pub id: u32,
    pub prop_depot_id: u32,
    pub prop_type: FightProp,
    #[serde(skip)]
    pub weight: u32,
}

/// `ReliquaryAffixExcelConfigData`; a `group_id` is one sub stat, its rows the roll values.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReliquaryAffixRow {
    pub id: u32,
    pub depot_id: u32,
    pub group_id: u32,
    pub prop_type: FightProp,
    /// This and `upgrade_weight` come from the server overlay, 0 without a row.
    #[serde(skip)]
    pub weight: u32,
    #[serde(skip)]
    pub upgrade_weight: u32,
}

impl Row for MaterialRow {
    type Key = ItemId;
    fn key(&self) -> ItemId {
        self.id
    }
}

impl Row for ReliquaryRow {
    type Key = ItemId;
    fn key(&self) -> ItemId {
        self.id
    }
}

impl Row for FurnitureRow {
    type Key = ItemId;
    fn key(&self) -> ItemId {
        self.id
    }
}

impl Row for ReliquaryMainPropRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for ReliquaryAffixRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// One `ConstValueExcelConfigData` row: a name and six string slots, unused ones `""`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConstValueRow {
    pub name: String,
    pub value: Vec<String>,
}

/// The client's named constants, looked up by name.
#[derive(Debug, Default)]
pub struct ConstValues {
    by_name: BTreeMap<String, Vec<String>>,
}

/// Slot 0 the minimum sample window in ms, slots 1 to 5 the limits of move types 0 to 4.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpeedLimits {
    pub min_window_ms: u32,
    pub limits: [f32; 5],
}

const MOVE_SPEED_CHECK_PARAM: &str = "CONST_VALUE_MOVE_SPEED_CHECK_PARAM";

impl ConstValues {
    pub fn from_rows(path: &str, rows: Vec<ConstValueRow>) -> Result<Self, PackError> {
        let mut by_name = BTreeMap::new();
        for (row, ConstValueRow { name, value }) in rows.into_iter().enumerate() {
            if by_name.contains_key(&name) {
                return Err(PackError::DuplicateKey {
                    path: path.to_owned(),
                    row,
                    key: name,
                });
            }
            by_name.insert(name, value);
        }
        Ok(Self { by_name })
    }

    pub fn get(&self, name: &str) -> Option<&[String]> {
        self.by_name.get(name).map(Vec::as_slice)
    }

    /// First slot parsed; `None` when missing or not a number.
    pub fn u32(&self, name: &str) -> Option<u32> {
        self.u32_at(name, 0)
    }

    /// Slot `slot` parsed; `None` when missing or not a number.
    pub fn u32_at(&self, name: &str, slot: usize) -> Option<u32> {
        self.get(name)?.get(slot)?.parse().ok()
    }

    /// `CONST_VALUE_MOVE_SPEED_CHECK_PARAM`; `None` unless all six slots parse.
    pub fn speed_limits(&self) -> Option<SpeedLimits> {
        let slots = self.get(MOVE_SPEED_CHECK_PARAM)?;
        let mut limits = [0.0; 5];
        for (limit, slot) in limits.iter_mut().zip(slots.get(1..6)?) {
            *limit = slot.parse().ok()?;
        }
        Some(SpeedLimits {
            min_window_ms: self.u32(MOVE_SPEED_CHECK_PARAM)?,
            limits,
        })
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: &str = r#"[
        {"name": "CONST_VALUE_GAME_TIME_PER_DAY", "value": ["24", "", "", "", "", ""]},
        {"name": "CONST_VALUE_INIT_GAME_TIME", "value": ["7.31", "", "", "", "", ""]},
        {"name": "CONST_VALUE_MOVE_SPEED_CHECK_PARAM",
         "value": ["1000", "40", "40", "40", "40", "40"]},
        {"name": "CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM",
         "value": ["3", "0.5", "3:133002259", "", "", ""]}
    ]"#;

    fn values(json: &str) -> ConstValues {
        ConstValues::from_rows(
            "ConstValueExcelConfigData.json",
            serde_json::from_str(json).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn const_values_look_up_by_name_and_parse_the_first_slot() {
        let values = values(ROWS);

        assert_eq!(values.u32("CONST_VALUE_GAME_TIME_PER_DAY"), Some(24));
        assert_eq!(values.get("CONST_VALUE_INIT_GAME_TIME").unwrap()[0], "7.31");
        assert_eq!(values.u32("CONST_VALUE_INIT_GAME_TIME"), None);
        assert_eq!(values.u32("CONST_VALUE_ABSENT"), None);
    }

    #[test]
    fn const_values_parse_a_later_slot() {
        let values = values(ROWS);
        let weekly = "CONST_VALUE_WEEKLY_BOSS_RESIN_DISCOUNT_PARAM";

        assert_eq!(values.u32_at(weekly, 0), Some(3));
        assert_eq!(values.get(weekly).unwrap()[2], "3:133002259");
        assert_eq!(values.u32_at(weekly, 2), None);
        assert_eq!(values.u32_at(weekly, 3), None);
        assert_eq!(values.u32_at(weekly, 6), None);
        assert_eq!(values.u32_at(MOVE_SPEED_CHECK_PARAM, 5), Some(40));
    }

    #[test]
    fn speed_limits_read_the_window_then_five_limits() {
        let limits = values(ROWS).speed_limits();

        assert_eq!(
            limits,
            Some(SpeedLimits {
                min_window_ms: 1000,
                limits: [40.0; 5],
            })
        );
    }

    #[test]
    fn speed_limits_need_all_six_slots() {
        let short = r#"[{"name": "CONST_VALUE_MOVE_SPEED_CHECK_PARAM",
                         "value": ["1000", "40", "40", "40", "40", ""]}]"#;

        assert_eq!(values(short).speed_limits(), None);
        assert_eq!(values("[]").speed_limits(), None);
    }

    #[test]
    fn a_material_row_reads_its_type_stack_limit_and_use_on_gain() {
        let rows: Vec<MaterialRow> = serde_json::from_str(
            r#"[{"id": 104013, "itemType": "ITEM_MATERIAL", "stackLimit": 99999,
                 "materialType": "MATERIAL_WEAPON_EXP_STONE", "gadgetId": 70600033},
                {"id": 202, "itemType": "ITEM_VIRTUAL"},
                {"id": 1101, "itemType": "ITEM_MATERIAL", "stackLimit": 1, "useOnGain": true},
                {"id": 7, "itemType": "ITEM_FROM_A_LATER_CLIENT"}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].key(), ItemId(104013));
        assert_eq!(rows[0].item_type, ItemType::Material);
        assert_eq!((rows[0].stack_limit, rows[0].use_on_gain), (99999, false));
        assert_eq!(
            (rows[1].item_type, rows[1].stack_limit),
            (ItemType::Virtual, 0)
        );
        assert!(rows[2].use_on_gain);
        assert_eq!(rows[3].item_type, ItemType::Unknown);
    }

    #[test]
    fn a_material_row_reads_its_drop_gadget_split_flag_and_material_type() {
        let rows: Vec<MaterialRow> = serde_json::from_str(
            r#"[{"id": 101001, "itemType": "ITEM_MATERIAL", "materialType": "MATERIAL_EXCHANGE",
                 "gadgetId": 70560002, "isSplitDrop": true},
                {"id": 145, "itemType": "ITEM_VIRTUAL", "materialType": "MATERIAL_FAKE_ABSORBATE",
                 "gadgetId": 70590029},
                {"id": 101301, "itemType": "ITEM_MATERIAL", "materialType": "MATERIAL_WOOD"},
                {"id": 131, "itemType": "ITEM_VIRTUAL"}]"#,
        )
        .unwrap();
        let read = |row: &MaterialRow| (row.gadget_id, row.is_split_drop, row.material_type);
        assert_eq!(
            read(&rows[0]),
            (GadgetId(70560002), true, MaterialType::Other)
        );
        assert_eq!(
            read(&rows[1]),
            (GadgetId(70590029), false, MaterialType::FakeAbsorbate)
        );
        assert_eq!(read(&rows[2]), (GadgetId(0), false, MaterialType::Wood));
        assert_eq!(read(&rows[3]), (GadgetId(0), false, MaterialType::Other));
        assert!(rows.iter().all(|row| !row.auto_enter_bag));
    }

    #[test]
    fn a_material_row_reads_auto_enter_bag_under_its_3_4_name() {
        let rows: Vec<MaterialRow> =
            serde_json::from_str(r#"[{"id": 221001, "autoEnterBag": true}]"#).unwrap();
        assert!(rows[0].auto_enter_bag);
    }

    #[test]
    fn reliquary_rows_read_their_depots_and_sub_stat_count() {
        let rows: Vec<ReliquaryRow> = serde_json::from_str(
            r#"[{"id": 81544, "mainPropDepotId": 4000, "appendPropDepotId": 501,
                 "appendPropNum": 4, "rankLevel": 5, "equipType": "EQUIP_BRACER",
                 "gadgetId": 70600043},
                {"id": 20002, "mainPropDepotId": 2000, "appendPropDepotId": 101}]"#,
        )
        .unwrap();
        let read = |row: &ReliquaryRow| {
            (
                row.id,
                row.main_prop_depot_id,
                row.append_prop_depot_id,
                row.append_prop_num,
            )
        };
        assert_eq!(read(&rows[0]), (ItemId(81544), 4000, 501, 4));
        assert_eq!(read(&rows[1]), (ItemId(20002), 2000, 101, 0));
        assert_eq!(rows[0].gadget_id, GadgetId(70600043));
        assert_eq!(rows[1].gadget_id, GadgetId(0));
    }

    #[test]
    fn main_prop_and_affix_rows_read_their_depot_and_prop_with_no_weight() {
        let main: Vec<ReliquaryMainPropRow> = serde_json::from_str(
            r#"[{"id": 10002, "propDepotId": 1000, "propType": "FIGHT_PROP_HP_PERCENT",
                 "affixName": "Reliquary_Main_Affix_STRONG", "weight": 1334}]"#,
        )
        .unwrap();
        let main = &main[0];
        assert_eq!(
            (main.key(), main.prop_depot_id, main.prop_type, main.weight),
            (10002, 1000, FightProp::HpPercent, 0)
        );
        let affix: Vec<ReliquaryAffixRow> = serde_json::from_str(
            r#"[{"id": 501024, "depotId": 501, "groupId": 2, "propType": "FIGHT_PROP_HP",
                 "propValue": 298.75}]"#,
        )
        .unwrap();
        let affix = &affix[0];
        assert_eq!(
            (affix.key(), affix.depot_id, affix.group_id, affix.prop_type),
            (501024, 501, 2, FightProp::Hp)
        );
        assert_eq!((affix.weight, affix.upgrade_weight), (0, 0));
    }

    #[test]
    fn a_furniture_row_reads_its_stack_limit() {
        let rows: Vec<FurnitureRow> = serde_json::from_str(
            r#"[{"id": 369101, "itemType": "ITEM_FURNITURE", "stackLimit": 9999, "comfort": 100}]"#,
        )
        .unwrap();
        assert_eq!((rows[0].id, rows[0].stack_limit), (ItemId(369101), 9999));
        assert_eq!(rows[0].special_furniture_type, SpecialFurnitureType::Other);
    }

    #[test]
    fn a_furniture_row_reads_the_virtual_kind_and_folds_the_others() {
        let rows: Vec<FurnitureRow> = serde_json::from_str(
            r#"[{"id": 376102, "specialFurnitureType": "VirtualFurnitrue"},
                {"id": 363101, "specialFurnitureType": "NPC"}]"#,
        )
        .unwrap();
        let kinds: Vec<_> = rows.iter().map(|row| row.special_furniture_type).collect();
        assert_eq!(
            kinds,
            [SpecialFurnitureType::Virtual, SpecialFurnitureType::Other]
        );
    }

    #[test]
    fn a_duplicate_const_name_names_file_and_row() {
        let rows = r#"[{"name": "A", "value": ["1"]}, {"name": "A", "value": ["2"]}]"#;

        let error = ConstValues::from_rows(
            "ConstValueExcelConfigData.json",
            serde_json::from_str(rows).unwrap(),
        )
        .unwrap_err();

        assert_eq!(
            error.to_string(),
            "ConstValueExcelConfigData.json: row 1: duplicate key A"
        );
    }
}
