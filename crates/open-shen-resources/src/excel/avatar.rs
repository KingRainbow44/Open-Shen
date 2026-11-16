use open_shen_types::{AvatarId, FightProp, ItemId, SkillDepotId, SkillId, WeaponType};
use serde::Deserialize;

use crate::index::PathHash;
use crate::table::Row;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarRow {
    pub id: AvatarId,
    pub skill_depot_id: SkillDepotId,
    pub weapon_type: WeaponType,
    pub initial_weapon: ItemId,
    pub hp_base: f32,
    pub attack_base: f32,
    pub defense_base: f32,
    pub critical: f32,
    pub critical_hurt: f32,
    pub prop_grow_curves: Vec<PropGrowCurve>,
    pub avatar_promote_id: u32,
    pub combat_config_hash: PathHash,
}

/// `{"type": "FIGHT_PROP_BASE_HP", "growCurve": "GROW_CURVE_HP_S5"}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PropGrowCurve {
    #[serde(rename = "type")]
    pub prop_type: FightProp,
    pub grow_curve: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarSkillDepotRow {
    pub id: SkillDepotId,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarSkillRow {
    pub id: SkillId,
}

/// One level of every grow curve.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarCurveRow {
    pub level: u32,
    pub curve_infos: Vec<CurveInfo>,
}

/// `{"type": "GROW_CURVE_HP_S5", "arith": "ARITH_MULTI", "value": 8.739}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CurveInfo {
    #[serde(rename = "type")]
    pub grow_curve: String,
    pub value: f32,
}

impl AvatarCurveRow {
    pub fn value(&self, grow_curve: &str) -> Option<f32> {
        self.curve_infos
            .iter()
            .find(|info| info.grow_curve == grow_curve)
            .map(|info| info.value)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarPromoteRow {
    pub avatar_promote_id: u32,
    pub promote_level: u32,
    pub add_props: Vec<AddProp>,
}

/// `{"propType": "FIGHT_PROP_BASE_HP", "value": 858.255}`; the value is omitted when zero.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AddProp {
    pub prop_type: FightProp,
    pub value: f32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarCostumeRow {
    pub skin_id: u32,
}

impl Row for AvatarRow {
    type Key = AvatarId;
    fn key(&self) -> AvatarId {
        self.id
    }
}

impl Row for AvatarSkillDepotRow {
    type Key = SkillDepotId;
    fn key(&self) -> SkillDepotId {
        self.id
    }
}

impl Row for AvatarSkillRow {
    type Key = SkillId;
    fn key(&self) -> SkillId {
        self.id
    }
}

impl Row for AvatarCurveRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.level
    }
}

impl Row for AvatarPromoteRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.avatar_promote_id
    }
}

impl Row for AvatarCostumeRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.skin_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_with_omitted_fields_takes_their_defaults() {
        let row: AvatarRow = serde_json::from_str(
            r#"{"id": 10000901, "hpBase": 1000.5, "weaponType": "WEAPON_POLE",
                "combatConfigHash": 17000000000000000001, "KADLDGKLEPC": 7134088186114699260}"#,
        )
        .unwrap();

        assert_eq!(row.id, AvatarId(10000901));
        assert_eq!(row.hp_base, 1000.5);
        assert_eq!(row.weapon_type, WeaponType::Pole);
        assert_eq!(row.combat_config_hash, PathHash(17_000_000_000_000_000_001));
        assert_eq!(row.defense_base, 0.0);
        assert_eq!(row.skill_depot_id, SkillDepotId(0));
        assert!(row.prop_grow_curves.is_empty());

        let promote: AvatarPromoteRow = serde_json::from_str(
            r#"{"avatarPromoteId": 2, "addProps": [{"propType": "FIGHT_PROP_BASE_HP"}]}"#,
        )
        .unwrap();
        assert_eq!(promote.promote_level, 0);
        assert_eq!(promote.add_props[0].value, 0.0);
    }

    #[test]
    fn an_unknown_enum_string_deserializes_to_unknown() {
        let row: AvatarRow = serde_json::from_str(
            r#"{"id": 1, "weaponType": "WEAPON_FROM_A_LATER_CLIENT",
                "propGrowCurves": [{"type": "FIGHT_PROP_NEW", "growCurve": "GROW_CURVE_HP_S5"}]}"#,
        )
        .unwrap();

        assert_eq!(row.weapon_type, WeaponType::Unknown);
        assert_eq!(row.prop_grow_curves[0].prop_type, FightProp::Unknown);
    }
}
