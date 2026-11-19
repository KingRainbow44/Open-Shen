use open_shen_types::{DropId, FightProp, GadgetId, ItemCount, MonsterId};
use serde::{Deserialize, Deserializer};

use crate::excel::avatar::{AvatarCurveRow, PropGrowCurve};
use crate::excel::item_counts;
use crate::index::PathHash;
use crate::table::Row;

/// Id lists keep the dump's 0 slots, as `equips` and `affix` come.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MonsterRow {
    pub id: MonsterId,
    /// `MONSTER_ORDINARY`, `MONSTER_BOSS` and the like.
    #[serde(rename = "type")]
    pub monster_type: String,
    pub monster_name: String,
    pub hp_base: f32,
    pub attack_base: f32,
    pub defense_base: f32,
    pub prop_grow_curves: Vec<PropGrowCurve>,
    /// Weapon gadgets, `[50004025, 0]`.
    pub equips: Vec<GadgetId>,
    pub affix: Vec<u32>,
    /// 0 when the row drops nothing on a kill.
    pub kill_drop_id: DropId,
    #[serde(deserialize_with = "hp_drops")]
    pub hp_drops: Vec<HpDrop>,
    pub combat_config_hash: PathHash,
    pub describe_id: u32,
    pub is_invisible_reset: bool,
    /// `VISION_LEVEL_SUPER` and the like; empty when absent.
    pub vision_level: String,
}

/// `{"dropId": 22010010, "hpPercent": 60.0}`, padded with `{}` in the dump.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HpDrop {
    pub drop_id: DropId,
    pub hp_percent: f32,
}

/// Keyed by level, like the avatar curves.
pub type MonsterCurveRow = AvatarCurveRow;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MonsterDescribeRow {
    pub id: u32,
    #[serde(rename = "titleID")]
    pub title_id: u32,
    #[serde(rename = "specialNameLabID")]
    pub special_name_lab_id: u32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MonsterAffixRow {
    pub id: u32,
    pub ability_name: Vec<String>,
}

/// Keyed by `Id`; each `PropValue` list holds one value per extra player.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct MonsterMultiPlayerRow {
    pub id: u32,
    pub prop_per: Vec<MultiPlayerProp>,
}

/// `{"PropType": "FIGHT_PROP_HP_MP_PERCENT", "PropValue": [0.5, 1.0, 1.5]}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct MultiPlayerProp {
    pub prop_type: FightProp,
    pub prop_value: Vec<f32>,
}

/// Keyed by entity type and id, as official `findEnvAnimalGatherConfig` looks it up.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EnvAnimalGatherRow {
    /// A monster id for `Monster` rows, a gadget id for `Gadget` rows.
    pub animal_id: u32,
    pub entity_type: AnimalEntity,
    #[serde(rename = "gatherItemList", deserialize_with = "item_counts")]
    pub gather_items: Vec<ItemCount>,
    /// 0 lives forever.
    #[serde(rename = "aliveTime")]
    pub alive_time_s: u32,
    #[serde(rename = "escapeRadius")]
    pub escape_radius_m: u32,
    #[serde(rename = "escapeTime")]
    pub escape_time_s: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum AnimalEntity {
    Monster,
    Gadget,
    #[default]
    #[serde(other)]
    Unknown,
}

fn hp_drops<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<HpDrop>, D::Error> {
    let mut drops = Vec::<HpDrop>::deserialize(deserializer)?;
    drops.retain(|drop| drop.drop_id.0 != 0);
    Ok(drops)
}

impl Row for MonsterRow {
    type Key = MonsterId;
    fn key(&self) -> MonsterId {
        self.id
    }
}

impl Row for EnvAnimalGatherRow {
    type Key = (AnimalEntity, u32);
    fn key(&self) -> (AnimalEntity, u32) {
        (self.entity_type, self.animal_id)
    }
}

impl Row for MonsterDescribeRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for MonsterAffixRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for MonsterMultiPlayerRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_monster_row_reads_its_type_equips_and_drops_without_padding() {
        let rows: Vec<MonsterRow> = serde_json::from_str(
            r#"[{"id": 21010101, "type": "MONSTER_ORDINARY", "monsterName": "Hili_None_01",
                 "hpBase": 13.584, "attackBase": 22.608, "defenseBase": 500.0,
                 "propGrowCurves": [{"growCurve": "GROW_CURVE_HP", "type": "FIGHT_PROP_BASE_HP"}],
                 "equips": [50004025, 0], "affix": [9009], "killDropId": 22010010,
                 "hpDrops": [{"dropId": 22010010, "hpPercent": 60.0}, {}, {}],
                 "combatConfigHash": 4026676864005180208, "describeId": 10101,
                 "isInvisibleReset": true, "visionLevel": "VISION_LEVEL_REMOTE",
                 "campID": 4001, "LMBGFNCNHDD": [0, 0]},
                {"id": 20010101, "hpDrops": [{}, {}, {}]}]"#,
        )
        .unwrap();
        let hili = &rows[0];
        assert_eq!(hili.key(), MonsterId(21010101));
        assert_eq!(hili.monster_type, "MONSTER_ORDINARY");
        assert_eq!(hili.monster_name, "Hili_None_01");
        assert_eq!(hili.defense_base, 500.0);
        assert_eq!(hili.prop_grow_curves[0].prop_type, FightProp::BaseHp);
        assert_eq!(hili.equips, [GadgetId(50004025), GadgetId(0)]);
        assert_eq!(hili.affix, [9009]);
        assert_eq!(hili.kill_drop_id, DropId(22010010));
        let drop = HpDrop {
            drop_id: DropId(22010010),
            hp_percent: 60.0,
        };
        assert_eq!(hili.hp_drops, [drop]);
        assert_eq!(hili.combat_config_hash, PathHash(4_026_676_864_005_180_208));
        assert_eq!(hili.describe_id, 10101);
        assert!(hili.is_invisible_reset);
        assert_eq!(hili.vision_level, "VISION_LEVEL_REMOTE");
        assert!(rows[1].hp_drops.is_empty());
        assert_eq!(rows[1].kill_drop_id, DropId(0));
        assert!(rows[1].vision_level.is_empty());
    }

    #[test]
    fn an_env_animal_gather_row_is_keyed_by_entity_type_and_id_without_padding() {
        let rows: Vec<EnvAnimalGatherRow> = serde_json::from_str(
            r#"[{"animalId": 28010201, "areaId": 999, "entityType": "Monster",
                 "gatherItemList": [{"count": 1, "id": 100083}, {}, {}]},
                {"aliveTime": 60, "animalId": 70590006, "entityType": "Gadget",
                 "escapeRadius": 4, "escapeTime": 1, "gatherItemList": [{}, {}, {}]},
                {"animalId": 1, "entityType": "Avatar"}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].key(), (AnimalEntity::Monster, 28010201));
        let tail = ItemCount {
            item: open_shen_types::ItemId(100083),
            count: 1,
        };
        assert_eq!(rows[0].gather_items, [tail]);
        assert_eq!(rows[1].key(), (AnimalEntity::Gadget, 70590006));
        assert!(rows[1].gather_items.is_empty());
        let butterfly = &rows[1];
        assert_eq!(
            (
                butterfly.alive_time_s,
                butterfly.escape_radius_m,
                butterfly.escape_time_s
            ),
            (60, 4, 1)
        );
        assert_eq!((rows[0].alive_time_s, rows[0].escape_time_s), (0, 0));
        assert_eq!(rows[2].entity_type, AnimalEntity::Unknown);
    }

    #[test]
    fn describe_affix_and_multi_player_rows_read_their_renamed_keys() {
        let describe: Vec<MonsterDescribeRow> = serde_json::from_str(
            r#"[{"icon": "UI_MonsterIcon_Slime_Grass_02", "id": 101, "nameTextMapHash": 1,
                 "specialNameLabID": 1001, "titleID": 1002}]"#,
        )
        .unwrap();
        assert_eq!(
            (
                describe[0].id,
                describe[0].title_id,
                describe[0].special_name_lab_id
            ),
            (101, 1002, 1001)
        );
        let affix: Vec<MonsterAffixRow> = serde_json::from_str(
            r#"[{"abilityName": ["MonsterAffix_Bash"], "affix": "x", "id": 1001}]"#,
        )
        .unwrap();
        assert_eq!(affix[0].key(), 1001);
        assert_eq!(affix[0].ability_name, ["MonsterAffix_Bash"]);
        let multi: Vec<MonsterMultiPlayerRow> = serde_json::from_str(
            r#"[{"ElementShield": [1.5], "EndureNum": [2], "Id": 1,
                 "PropPer": [{"PropType": "FIGHT_PROP_HP_MP_PERCENT", "PropValue": [0.5, 1.0]}]}]"#,
        )
        .unwrap();
        assert_eq!(multi[0].key(), 1);
        assert_eq!(multi[0].prop_per[0].prop_type, FightProp::HpMpPercent);
        assert_eq!(multi[0].prop_per[0].prop_value, [0.5, 1.0]);
    }
}
