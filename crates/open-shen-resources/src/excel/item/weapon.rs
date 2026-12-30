use open_shen_types::{FightProp, GadgetId, ItemCount, ItemId, WeaponType};
use serde::Deserialize;

use crate::excel::avatar::{AddProp, AvatarCurveRow};
use crate::excel::item::DestroyRule;
use crate::excel::item_counts;
use crate::table::Row;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeaponRow {
    pub id: ItemId,
    pub gadget_id: GadgetId,
    pub weapon_type: WeaponType,
    /// Star rarity, 1 to 5.
    pub rank_level: u32,
    pub weapon_base_exp: u32,
    pub weapon_promote_id: u32,
    pub weapon_prop: Vec<WeaponProp>,
    /// The client's sprite name.
    pub icon: String,
    /// 0 slots kept, as the dump has them.
    pub skill_affix: Vec<u32>,
    /// Mora per refinement step, indexed by the current refinement.
    pub awaken_costs: Vec<u32>,
    pub awaken_material: ItemId,
    pub initial_lock_state: u32,
    /// Non-zero on weapons that can't be fed to another. Absent means 0.
    pub enhance_rule: u32,
    pub destroy_rule: DestroyRule,
    /// Pairs with `destroy_return_material_count` by position.
    pub destroy_return_material: Vec<ItemId>,
    pub destroy_return_material_count: Vec<u32>,
    /// The most the player may ever obtain. 0 caps nothing.
    pub global_item_limit: u32,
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
    /// What reaching this promote level costs, Mora apart.
    #[serde(deserialize_with = "item_counts")]
    pub cost_items: Vec<ItemCount>,
    pub coin_cost: u32,
    pub unlock_max_level: u32,
    pub required_player_level: u32,
}

/// `WeaponLevelExcelConfigData`: the exp from `level` to the next, indexed by star rarity less one.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeaponLevelRow {
    pub level: u32,
    pub required_exps: Vec<u32>,
}

/// `TpsWeaponExcelConfigData`: a gun or grenade of the shooter, an `ITEM_TPS_WEAPON`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TpsWeaponRow {
    pub id: ItemId,
    pub gadget_id: GadgetId,
    /// `EquipAffixExcelConfigData` ids, whose open configs give the wearer the gun's abilities.
    #[serde(alias = "HIIAGBDHCBL")]
    pub skill_affix: Vec<u32>,
    /// 1 for a gun, 2 for a grenade, as `CONST_VALUE_TPS_SLOT_WEAR_NUM_LIMIT` counts them.
    #[serde(alias = "AOILANBHPNI", alias = "OOMOPAHLJAJ")]
    pub slot: u32,
    /// Assumed: does the shooter take it in hand as it is gained?
    #[serde(alias = "NLCAPMKMKBF", alias = "PPOMGMKBKLM")]
    pub is_worn_on_gain: bool,
}

/// `TpsWeaponAccessoryExcelConfigData`: a part unlocked for one of the shooter's guns.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TpsAccessoryRow {
    pub id: u32,
    #[serde(alias = "BACGDPKFAJO", alias = "BDFONNIAPNL")]
    pub weapon_id: ItemId,
    /// The one item that unlocks it.
    #[serde(alias = "AHKKBDMFJCL", alias = "PGBPCKKBEFL")]
    pub unlock_material: ItemId,
    /// `EquipAffixExcelConfigData` ids, as a gun's.
    #[serde(alias = "DDBOMAHFJNA", alias = "HIIAGBDHCBL")]
    pub skill_affix: Vec<u32>,
}

/// `TpsAmmunitionExcelConfigData`: a kind of ammunition and the most a player holds of it.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TpsAmmunitionRow {
    pub id: u32,
    pub max_count: u32,
}

/// `WeaponQuestSnezhnayaEnhanceExcelConfigData`: the Exaiphanes Blade after `count` enhancements.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SnezhnayaEnhanceRow {
    #[serde(alias = "PJNCMDNGOFM", alias = "AJGHMMNOJAP")]
    pub count: u32,
    pub level: u32,
    #[serde(alias = "GOHOHGIPKIM", alias = "ALAGMNCJHFP")]
    pub promote_level: u32,
    /// 0 to 4, shown as rank 1 to 5.
    #[serde(alias = "NAHPCMCHBEJ", alias = "BPIOHILEGCM")]
    pub refinement: u32,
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

impl Row for WeaponLevelRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.level
    }
}

impl Row for TpsWeaponRow {
    type Key = ItemId;
    fn key(&self) -> ItemId {
        self.id
    }
}

impl Row for TpsAccessoryRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for SnezhnayaEnhanceRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.count
    }
}

impl Row for TpsAmmunitionRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_weapon_promote_row_reads_its_cost_cap_and_player_level() {
        let rows: Vec<WeaponPromoteRow> = serde_json::from_str(
            r#"[{"weaponPromoteId": 11501, "unlockMaxLevel": 20, "costItems": [{}, {}, {}]},
                {"weaponPromoteId": 11501, "promoteLevel": 1, "coinCost": 10000,
                 "costItems": [{"count": 5, "id": 114001}, {"count": 3, "id": 112011}, {}],
                 "requiredPlayerLevel": 15, "unlockMaxLevel": 40}]"#,
        )
        .unwrap();
        assert!(rows[0].cost_items.is_empty());
        assert_eq!((rows[0].coin_cost, rows[0].unlock_max_level), (0, 20));

        let cost = vec![
            ItemCount { item: ItemId(114001), count: 5 },
            ItemCount { item: ItemId(112011), count: 3 },
        ];
        assert_eq!(rows[1].cost_items, cost);
        assert_eq!(rows[1].coin_cost, 10000);
        assert_eq!(rows[1].unlock_max_level, 40);
        assert_eq!(rows[1].required_player_level, 15);
    }

    #[test]
    fn a_weapon_row_reads_its_enhance_rule_and_absent_means_0() {
        let rows: Vec<WeaponRow> =
            serde_json::from_str(r#"[{"id": 11413, "enhanceRule": 1}, {"id": 11101}]"#).unwrap();
        assert_eq!((rows[0].enhance_rule, rows[1].enhance_rule), (1, 0));
    }

    #[test]
    fn a_weapon_row_reads_its_global_item_limit_and_absent_means_0() {
        let rows: Vec<WeaponRow> =
            serde_json::from_str(r#"[{"id": 11521, "globalItemLimit": 1}, {"id": 11101}]"#)
                .unwrap();
        assert_eq!(
            (rows[0].global_item_limit, rows[1].global_item_limit),
            (1, 0)
        );
    }

    #[test]
    fn an_enhance_row_reads_the_7_2_and_the_7_3_keys() {
        let rows: Vec<SnezhnayaEnhanceRow> = serde_json::from_str(
            r#"[{"level": 1},
                {"level": 80, "PJNCMDNGOFM": 4, "GOHOHGIPKIM": 5, "NAHPCMCHBEJ": 2},
                {"level": 80, "AJGHMMNOJAP": 4, "ALAGMNCJHFP": 5, "BPIOHILEGCM": 2}]"#,
        )
        .unwrap();
        assert_eq!((rows[0].count, rows[0].level), (0, 1));
        for row in &rows[1..] {
            assert_eq!((row.count, row.promote_level, row.refinement), (4, 5, 2));
        }
    }

    #[test]
    fn a_weapon_level_row_reads_the_exp_of_each_rarity() {
        let rows: Vec<WeaponLevelRow> =
            serde_json::from_str(r#"[{"level": 1, "requiredExps": [125, 175, 275, 400, 600]}]"#)
                .unwrap();
        assert_eq!(rows[0].key(), 1);
        assert_eq!(rows[0].required_exps, [125, 175, 275, 400, 600]);
    }

    #[test]
    fn the_shooter_rows_read_a_gun_s_gadget_and_affix_and_an_ammunition_s_most() {
        let guns: Vec<TpsWeaponRow> = serde_json::from_str(
            r#"[{"id": 224001, "gadgetId": 50016001, "skillAffix": [224001]}]"#,
        )
        .unwrap();
        assert_eq!(guns[0].key(), ItemId(224001));
        assert_eq!(guns[0].gadget_id, GadgetId(50016001));
        assert_eq!(guns[0].skill_affix, [224001]);

        let ammunition: Vec<TpsAmmunitionRow> =
            serde_json::from_str(r#"[{"id": 1002, "maxCount": 90}]"#).unwrap();
        assert_eq!((ammunition[0].key(), ammunition[0].max_count), (1002, 90));
    }

    #[test]
    fn the_shooter_rows_read_a_gun_s_slot_and_an_accessory_s_gun_and_material() {
        let guns: Vec<TpsWeaponRow> = serde_json::from_str(
            r#"[{"id": 224003, "AOILANBHPNI": 1, "NLCAPMKMKBF": true},
                {"id": 224008, "AOILANBHPNI": 2}]"#,
        )
        .unwrap();
        assert_eq!((guns[0].slot, guns[0].is_worn_on_gain), (1, true));
        assert_eq!((guns[1].slot, guns[1].is_worn_on_gain), (2, false));

        let accessories: Vec<TpsAccessoryRow> = serde_json::from_str(
            r#"[{"id": 224505, "BACGDPKFAJO": 224001, "AHKKBDMFJCL": 223111,
                 "DDBOMAHFJNA": [224011]}]"#,
        )
        .unwrap();
        let barrel = &accessories[0];
        assert_eq!(barrel.key(), 224505);
        assert_eq!(barrel.weapon_id, ItemId(224001));
        assert_eq!(barrel.unlock_material, ItemId(223111));
        assert_eq!(barrel.skill_affix, [224011]);
    }

    #[test]
    fn the_shooter_rows_of_a_7_2_pack_read_as_those_of_7_3() {
        let guns: Vec<TpsWeaponRow> = serde_json::from_str(
            r#"[{"id": 224004, "HIIAGBDHCBL": [224004], "HPGKENIDBJF": 5, "OOMOPAHLJAJ": 2,
                 "PPOMGMKBKLM": true}]"#,
        )
        .unwrap();
        assert_eq!((guns[0].slot, guns[0].is_worn_on_gain), (2, true));
        assert_eq!(guns[0].skill_affix, [224004]);

        let accessories: Vec<TpsAccessoryRow> = serde_json::from_str(
            r#"[{"id": 224505, "BDFONNIAPNL": 224001, "HIIAGBDHCBL": [224011],
                 "PGBPCKKBEFL": 223111}]"#,
        )
        .unwrap();
        let barrel = &accessories[0];
        assert_eq!(
            (barrel.weapon_id, barrel.unlock_material),
            (ItemId(224001), ItemId(223111))
        );
        assert_eq!(barrel.skill_affix, [224011]);
    }
}
