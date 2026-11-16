use open_shen_types::{FightProp, ItemId};
use serde::Deserialize;

use crate::excel::avatar::{AddProp, AvatarCurveRow};
use crate::table::Row;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeaponRow {
    pub id: ItemId,
    pub weapon_promote_id: u32,
    pub weapon_prop: Vec<WeaponProp>,
}

/// `{"propType": "FIGHT_PROP_BASE_ATTACK", "initValue": 23.245, "type": "GROW_CURVE_ATTACK_101"}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeaponProp {
    pub prop_type: FightProp,
    pub init_value: f32,
    #[serde(rename = "type")]
    pub grow_curve: String,
}

/// `WeaponCurveExcelConfigData` has the avatar curve shape.
pub type WeaponCurveRow = AvatarCurveRow;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeaponPromoteRow {
    pub weapon_promote_id: u32,
    pub promote_level: u32,
    pub add_props: Vec<AddProp>,
}

impl Row for WeaponRow {
    type Key = ItemId;
    fn key(&self) -> ItemId {
        self.id
    }
}

impl Row for WeaponPromoteRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.weapon_promote_id
    }
}
