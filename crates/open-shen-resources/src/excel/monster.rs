use std::collections::{BTreeMap, HashMap};

use open_shen_types::{DropId, FightProp, GadgetId, ItemCount, ItemId, ItemLimitType, MonsterId};
use serde::{Deserialize, Deserializer};

use crate::error::PackError;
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
    /// A `FeatureTagGroupExcelConfigData` group; 0 is none.
    #[serde(rename = "featureTagGroupID")]
    pub feature_tag_group_id: u32,
    pub describe_id: u32,
    pub is_invisible_reset: bool,
    /// `VISION_LEVEL_SUPER` and the like; empty when absent.
    pub vision_level: String,
    /// `BOSS` or `ELITE`; empty when absent.
    pub security_level: String,
    /// `EntityMultiPlayerRow` id, official's only co-op table; 0 when co-op does not scale it.
    #[serde(rename = "mpPropID")]
    pub mp_prop_id: u32,
    pub critical: f32,
    pub anti_critical: f32,
    pub critical_hurt: f32,
    pub fire_sub_hurt: f32,
    pub fire_add_hurt: f32,
    pub grass_sub_hurt: f32,
    pub grass_add_hurt: f32,
    pub water_sub_hurt: f32,
    pub water_add_hurt: f32,
    pub elec_sub_hurt: f32,
    pub elec_add_hurt: f32,
    pub wind_sub_hurt: f32,
    pub wind_add_hurt: f32,
    pub ice_sub_hurt: f32,
    pub ice_add_hurt: f32,
    pub rock_sub_hurt: f32,
    pub rock_add_hurt: f32,
    pub element_mastery: f32,
    pub physical_sub_hurt: f32,
    pub physical_add_hurt: f32,
    /// Climate names split by `,`, Chinese in 7.2 (`雨,雷雨,雪`); empty excludes none.
    pub exclude_weathers: String,
    /// Official `server_script`, run from `Scripts/Monster/<name>.lua`; 11 rows in 7.2.
    pub server_script: String,
}

impl MonsterRow {
    /// Official `loadAllMonsterScript` trims the name, so a blank one is no controller at all.
    pub fn controller(&self) -> Option<&str> {
        let name = self.server_script.trim();
        (!name.is_empty()).then_some(name)
    }

    /// Official `MonsterExcelConfigMgr`'s base prop map minus the curved bases, zeros kept.
    pub fn flat_props(&self) -> Vec<(FightProp, f32)> {
        vec![
            (FightProp::Critical, self.critical),
            (FightProp::AntiCritical, self.anti_critical),
            (FightProp::CriticalHurt, self.critical_hurt),
            (FightProp::FireSubHurt, self.fire_sub_hurt),
            (FightProp::FireAddHurt, self.fire_add_hurt),
            (FightProp::GrassSubHurt, self.grass_sub_hurt),
            (FightProp::GrassAddHurt, self.grass_add_hurt),
            (FightProp::WaterSubHurt, self.water_sub_hurt),
            (FightProp::WaterAddHurt, self.water_add_hurt),
            (FightProp::ElecSubHurt, self.elec_sub_hurt),
            (FightProp::ElecAddHurt, self.elec_add_hurt),
            (FightProp::WindSubHurt, self.wind_sub_hurt),
            (FightProp::WindAddHurt, self.wind_add_hurt),
            (FightProp::IceSubHurt, self.ice_sub_hurt),
            (FightProp::IceAddHurt, self.ice_add_hurt),
            (FightProp::RockSubHurt, self.rock_sub_hurt),
            (FightProp::RockAddHurt, self.rock_add_hurt),
            (FightProp::ElementMastery, self.element_mastery),
            (FightProp::PhysicalSubHurt, self.physical_sub_hurt),
            (FightProp::PhysicalAddHurt, self.physical_add_hurt),
        ]
    }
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

/// Keyed by lab: a describe's `special_name_lab_id` names every row a spawn picks from.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct MonsterSpecialNameRow {
    #[serde(rename = "specialNameID")]
    pub special_name_id: u32,
    #[serde(rename = "specialNameLabID")]
    pub special_name_lab_id: u32,
}

/// Its id is a monster id: an animal is its own describe entry.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AnimalDescribeRow {
    pub id: u32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MonsterAffixRow {
    pub id: u32,
    pub ability_name: Vec<String>,
    /// Its abilities come before the config's, as official `getAllPreDynamicConfigAbilities`.
    pub pre_add: bool,
}

/// Keyed by `id`; each `propValueVec` holds one value per extra player.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct EntityMultiPlayerRow {
    pub id: u32,
    #[serde(rename = "propPerVec")]
    pub prop_per: Vec<MultiPlayerProp>,
}

/// `{"propType": "FIGHT_PROP_HP_MP_PERCENT", "propValueVec": [0.5, 1.0, 1.5]}`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct MultiPlayerProp {
    #[serde(rename = "propType")]
    pub prop_type: FightProp,
    #[serde(rename = "propValueVec")]
    pub prop_value: Vec<f32>,
}

/// `{"id": 101, "monsterRarity": "MONSTER_RARITY_SMALL_MONSTER", "tagStr": "史莱姆"}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MonsterRelationshipRow {
    pub tag_str: String,
    pub monster_rarity: String,
}

/// Official `drop_tag_item_limit_type_map_`: each monster drop tag's limit type, by its rarity.
#[derive(Debug, Default, PartialEq)]
pub struct MonsterDropTagLimits(HashMap<String, ItemLimitType>);

impl MonsterDropTagLimits {
    /// Official `rewriteMonsterRelationshpExcelConfig`: a tag given two limit types fails.
    pub fn from_rows(path: &str, rows: Vec<MonsterRelationshipRow>) -> Result<Self, PackError> {
        let mut limits = HashMap::new();
        for (row, relationship) in rows.into_iter().enumerate() {
            let limit = rarity_limit(&relationship.monster_rarity);
            let held = *limits.entry(relationship.tag_str.clone()).or_insert(limit);
            if held != limit {
                return Err(PackError::Invalid {
                    path: path.to_owned(),
                    row,
                    message: format!("drop tag {} has two rarities", relationship.tag_str),
                });
            }
        }

        Ok(Self(limits))
    }

    /// Official `getItemLimitTypeByMonsterDropTag`; an unknown tag is none.
    pub fn get(&self, drop_tag: &str) -> ItemLimitType {
        self.0.get(drop_tag).copied().unwrap_or(ItemLimitType::NONE)
    }
}

fn rarity_limit(rarity: &str) -> ItemLimitType {
    match rarity {
        "MONSTER_RARITY_SMALL_MONSTER" => ItemLimitType::SMALL_MONSTER_DIE,
        "MONSTER_RARITY_ELITE_MONSTER" => ItemLimitType::ELITE_MONSTER_DIE,
        "MONSTER_RARITY_BOSS_MONSTER" => ItemLimitType::BOSS_MONSTER_DIE,
        "MONSTER_RARITY_BIG_BOSS_MONSTER" => ItemLimitType::BIG_BOSS_MONSTER_DIE,
        "MONSTER_RARITY_SMALL_ENV_ANIMAL" => ItemLimitType::SMALL_ENV_ANIMAL_DIE,
        _ => ItemLimitType::NONE,
    }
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
    /// As `MonsterRow::exclude_weathers`.
    pub exclude_weathers: String,
}

/// One `envType`'s animals; official keys it by the type, so the first row of a type wins.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EnvAnimalWeightRow {
    /// `ENVIRONMENT_GRASS` and the like, a scene environment zone's `envType`.
    pub env_type: String,
    #[serde(rename = "weightVec")]
    pub weights: Vec<EnvAnimalWeight>,
}

/// Padding slots come with no id and weight 0.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EnvAnimalWeight {
    pub animal_id: u32,
    pub entity_type: AnimalEntity,
    pub weight: u32,
    /// From hour to hour (`{"18": 24}`); empty is any hour.
    #[serde(rename = "aliveHourMap")]
    pub alive_hours: BTreeMap<u32, u32>,
}

/// `CaptureExcelConfigData`; 7.2 obfuscates both lists, AstaPS-Resource's copy names them.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct CaptureRow {
    #[serde(rename = "monsterID")]
    pub monster_id: MonsterId,
    #[serde(rename = "captureTagConfig", alias = "OHMCGGDDLFI")]
    pub tags: Vec<CaptureTag>,
}

/// Padding slots come as `{}`, capture type 0; a tag without a drop or trifle item reads 0.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct CaptureTag {
    #[serde(rename = "captureType", alias = "EHFBCOGJBMG")]
    pub capture_type: u32,
    #[serde(rename = "dropID")]
    pub drop_id: DropId,
    #[serde(rename = "itemID")]
    pub item_id: ItemId,
}

/// `CaptureTagsExcelConfigData`: the limit type a capture tag's drop and trifle land under.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct CaptureTagsRow {
    #[serde(rename = "JKLFKOPINOA")]
    pub id: u32,
    #[serde(rename = "itemLimitType", deserialize_with = "capture_limit")]
    pub item_limit_type: ItemLimitType,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum AnimalEntity {
    Monster,
    Gadget,
    #[default]
    #[serde(other)]
    Unknown,
}

/// The 3.4 codes of the names the 7.2 rows carry; any other name fails the row.
fn capture_limit<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ItemLimitType, D::Error> {
    let name = String::deserialize(deserializer)?;
    match name.as_str() {
        "ITEM_LIMIT_NONE" => Ok(ItemLimitType::NONE),
        "ITEM_LIMIT_CAPTURE_REWARD" => Ok(ItemLimitType::CAPTURE_REWARD),
        "ITEM_LIMIT_CAPTURE_NONE_DROP" => Ok(ItemLimitType::CAPTURE_NONE_DROP),
        _ => {
            let message = format!("item limit type {name:?} has no known 3.4 code");
            Err(serde::de::Error::custom(message))
        }
    }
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

impl Row for CaptureRow {
    type Key = MonsterId;
    fn key(&self) -> MonsterId {
        self.monster_id
    }
}

impl Row for CaptureTagsRow {
    type Key = u32;
    fn key(&self) -> u32 {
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

impl Row for MonsterSpecialNameRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.special_name_lab_id
    }
}

impl Row for AnimalDescribeRow {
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

impl Row for EntityMultiPlayerRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_env_animal_weight_row_reads_its_hours_and_pads_with_empty_slots() {
        let rows: Vec<EnvAnimalWeightRow> = serde_json::from_str(
            r#"[{"envType": "ENVIRONMENT_GRASS", "weightVec": [
                {"aliveHourMap": {"0": 6, "18": 24}, "animalId": 70590008,
                 "entityType": "Gadget", "weight": 200},
                {"aliveHourMap": {}, "animalId": 28010201, "entityType": "Monster", "weight": 100},
                {"aliveHourMap": {}}]}]"#,
        )
        .unwrap();
        let [row] = rows.as_slice() else {
            panic!("one row");
        };

        assert_eq!(row.env_type, "ENVIRONMENT_GRASS");
        let firefly = &row.weights[0];
        assert_eq!(firefly.alive_hours, BTreeMap::from([(0, 6), (18, 24)]));
        assert_eq!(
            (firefly.entity_type, firefly.weight),
            (AnimalEntity::Gadget, 200)
        );
        assert_eq!(row.weights[1].entity_type, AnimalEntity::Monster);
        let padding = &row.weights[2];
        assert_eq!((padding.animal_id, padding.weight), (0, 0));
        assert_eq!(padding.entity_type, AnimalEntity::Unknown);
    }

    #[test]
    fn a_capture_row_reads_the_obfuscated_and_the_named_spelling() {
        let rows: Vec<CaptureRow> = serde_json::from_str(
            r#"[{"OHMCGGDDLFI": [{"EHFBCOGJBMG": 1001, "dropID": 21330001}, {}],
                 "monsterID": 28030301},
                {"captureTagConfig": [{"captureType": 1003, "itemID": 2800}],
                 "monsterID": 28010101}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].key(), MonsterId(28030301));
        let types = |row: &CaptureRow| -> Vec<u32> {
            row.tags.iter().map(|tag| tag.capture_type).collect()
        };
        assert_eq!(types(&rows[0]), [1001, 0]);
        assert_eq!(types(&rows[1]), [1003]);
        assert_eq!(rows[0].tags[0].drop_id, DropId(21330001));
        assert_eq!(rows[1].tags[0].item_id, ItemId(2800));
        assert_eq!(rows[0].tags[1].drop_id, DropId(0));
    }

    #[test]
    fn a_capture_tags_row_reads_its_obfuscated_id_and_named_limit_type() {
        let rows: Vec<CaptureTagsRow> = serde_json::from_str(
            r#"[{"HCDEBIEEKLN": "CAPTURE_CODEX_SHOW_TYPE_CAPTURE_ANIMAL", "JKLFKOPINOA": 1001,
                 "itemLimitType": "ITEM_LIMIT_CAPTURE_REWARD"},
                {"JKLFKOPINOA": 1002, "itemLimitType": "ITEM_LIMIT_CAPTURE_NONE_DROP"},
                {"JKLFKOPINOA": 1003}]"#,
        )
        .unwrap();

        let read = |row: &CaptureTagsRow| (row.key(), row.item_limit_type);
        assert_eq!(read(&rows[0]), (1001, ItemLimitType::CAPTURE_REWARD));
        assert_eq!(read(&rows[1]), (1002, ItemLimitType(2303)));
        assert_eq!(read(&rows[2]), (1003, ItemLimitType::NONE));
        let unknown = r#"[{"JKLFKOPINOA": 1, "itemLimitType": "ITEM_LIMIT_NEVER_NAMED"}]"#;
        assert!(serde_json::from_str::<Vec<CaptureTagsRow>>(unknown).is_err());
    }

    #[test]
    fn exclude_weathers_stay_the_raw_list() {
        let rows: Vec<EnvAnimalGatherRow> = serde_json::from_str(
            r#"[{"animalId": 70590006, "entityType": "Gadget", "excludeWeathers": "雨,雷雨,雪"},
                {"animalId": 28010101, "entityType": "Monster"}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].exclude_weathers, "雨,雷雨,雪");
        assert_eq!(rows[1].exclude_weathers, "");
    }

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
    fn a_monster_controller_is_its_trimmed_server_script_and_a_blank_one_is_none() {
        let rows: Vec<MonsterRow> = serde_json::from_str(
            r#"[{"id": 28050201, "serverScript": " Test_Mole_MoraDrop "},
                {"id": 28050202, "serverScript": "  "},
                {"id": 21010101}]"#,
        )
        .unwrap();
        let controllers: Vec<Option<&str>> = rows.iter().map(MonsterRow::controller).collect();
        assert_eq!(controllers, [Some("Test_Mole_MoraDrop"), None, None]);
    }

    #[test]
    fn a_monster_row_reads_its_mp_prop_and_flat_props_in_official_order() {
        let rows: Vec<MonsterRow> = serde_json::from_str(
            r#"[{"id": 21010101, "mpPropID": 1, "critical": 0.05, "elecSubHurt": 0.1,
                 "fireSubHurt": 0.1, "grassSubHurt": 0.1, "iceSubHurt": 0.1,
                 "physicalSubHurt": 0.1, "rockSubHurt": 0.1, "waterSubHurt": 0.1,
                 "windSubHurt": 0.2, "fireAddHurt": 0.3}]"#,
        )
        .unwrap();
        let hili = &rows[0];
        assert_eq!(hili.mp_prop_id, 1);
        let props = hili.flat_props();
        let order: Vec<FightProp> = props.iter().map(|(prop, _)| *prop).collect();
        assert_eq!(
            order,
            [
                FightProp::Critical,
                FightProp::AntiCritical,
                FightProp::CriticalHurt,
                FightProp::FireSubHurt,
                FightProp::FireAddHurt,
                FightProp::GrassSubHurt,
                FightProp::GrassAddHurt,
                FightProp::WaterSubHurt,
                FightProp::WaterAddHurt,
                FightProp::ElecSubHurt,
                FightProp::ElecAddHurt,
                FightProp::WindSubHurt,
                FightProp::WindAddHurt,
                FightProp::IceSubHurt,
                FightProp::IceAddHurt,
                FightProp::RockSubHurt,
                FightProp::RockAddHurt,
                FightProp::ElementMastery,
                FightProp::PhysicalSubHurt,
                FightProp::PhysicalAddHurt,
            ]
        );
        let value = |prop| props.iter().find(|(p, _)| *p == prop).unwrap().1;
        assert_eq!(value(FightProp::Critical), 0.05);
        assert_eq!(value(FightProp::WindSubHurt), 0.2);
        assert_eq!(value(FightProp::FireAddHurt), 0.3);
        assert_eq!(value(FightProp::AntiCritical), 0.0);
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
        let multi: Vec<EntityMultiPlayerRow> = serde_json::from_str(
            r#"[{"FKOIGMICJFG": [1.25], "elementShieldPerVec": [1.5], "endureNumVec": [2],
                 "id": 106, "propPerVec": [
                 {"propType": "FIGHT_PROP_HP_MP_PERCENT", "propValueVec": [0.7, 1.35]}]}]"#,
        )
        .unwrap();
        assert_eq!(multi[0].key(), 106);
        assert_eq!(multi[0].prop_per[0].prop_type, FightProp::HpMpPercent);
        assert_eq!(multi[0].prop_per[0].prop_value, [0.7, 1.35]);
    }

    #[test]
    fn each_rarity_gives_its_drop_tag_its_die_limit_type_and_an_unknown_tag_none() {
        let row = |tag: &str, rarity: &str| MonsterRelationshipRow {
            tag_str: tag.to_owned(),
            monster_rarity: rarity.to_owned(),
        };
        let rows = vec![
            row("small", "MONSTER_RARITY_SMALL_MONSTER"),
            row("elite", "MONSTER_RARITY_ELITE_MONSTER"),
            row("boss", "MONSTER_RARITY_BOSS_MONSTER"),
            row("big boss", "MONSTER_RARITY_BIG_BOSS_MONSTER"),
            row("animal", "MONSTER_RARITY_SMALL_ENV_ANIMAL"),
            row("animal", "MONSTER_RARITY_SMALL_ENV_ANIMAL"),
            row("other", "MONSTER_RARITY_NONE"),
        ];

        let limits = MonsterDropTagLimits::from_rows("relationships", rows).unwrap();

        assert_eq!(limits.get("small"), ItemLimitType::SMALL_MONSTER_DIE);
        assert_eq!(limits.get("elite"), ItemLimitType::ELITE_MONSTER_DIE);
        assert_eq!(limits.get("boss"), ItemLimitType::BOSS_MONSTER_DIE);
        assert_eq!(limits.get("big boss"), ItemLimitType::BIG_BOSS_MONSTER_DIE);
        assert_eq!(limits.get("animal"), ItemLimitType::SMALL_ENV_ANIMAL_DIE);
        assert_eq!(limits.get("other"), ItemLimitType::NONE);
        assert_eq!(limits.get("unlisted"), ItemLimitType::NONE);
    }

    #[test]
    fn a_drop_tag_given_two_rarities_fails_naming_the_row() {
        let rows: Vec<MonsterRelationshipRow> = serde_json::from_str(
            r#"[{"id": 101, "monsterRarity": "MONSTER_RARITY_SMALL_MONSTER", "tagStr": "slime"},
                {"id": 102, "monsterRarity": "MONSTER_RARITY_ELITE_MONSTER", "tagStr": "slime"}]"#,
        )
        .unwrap();

        let error = MonsterDropTagLimits::from_rows("relationships", rows).unwrap_err();

        assert!(
            matches!(error, PackError::Invalid { row: 1, .. }),
            "{error}"
        );
    }
}
