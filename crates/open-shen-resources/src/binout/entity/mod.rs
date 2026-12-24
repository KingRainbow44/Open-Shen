pub(crate) mod gadget;
pub(crate) mod level;

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::binout::ability::attack::{AttackInfo, attack_info};

/// The part of an avatar, monster or gadget config the world crates share.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConfigEntity {
    pub abilities: Vec<EntityAbility>,
    pub combat: ConfigCombat,
    /// A gadget pattern's `ConfigGadgetDamageByAttackValue`s, by trigger action index.
    #[serde(rename = "gadget", deserialize_with = "damage_actions")]
    pub damage_actions: Vec<Option<AttackInfo>>,
    #[serde(rename = "move")]
    pub movement: ConfigMove,
    pub entity_tags: ConfigEntityTags,
    /// A monster's `aibeta`. A config without one reads 0.
    #[serde(rename = "aibeta")]
    pub ai: ConfigAiBeta,
    pub common: ConfigCommon,
    pub global_value: ConfigGlobalValue,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConfigGlobalValue {
    /// The `SGV_` values a gadget or monster starts with.
    pub init_server_global_values: BTreeMap<String, f32>,
}

/// The `common` flags handed to a monster's or gadget's authority.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConfigCommon {
    /// Spelled as the config spells it.
    pub is_force_refresh_authotiry_to_host: bool,
    pub is_refresh_auth_when_auth_out_sight: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ConfigAiBeta {
    /// Above 0 is a creature that ignores alerts.
    pub friendliness: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EntityAbility {
    /// 7.2's level entity configs hide the key.
    #[serde(alias = "FNKFMMKPGBP")]
    pub ability_name: String,
    /// Empty is `"Default"`.
    pub ability_override: String,
    /// Left off a light config monster.
    pub light_weight_remove: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConfigEntityTags {
    pub init_tags: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ConfigCombat {
    pub property: CombatProperty,
    pub summon: ConfigSummon,
    /// Attack events by anim event id. One whose attack fails to parse is left out.
    #[serde(rename = "animEvents", deserialize_with = "anim_events")]
    pub anim_events: HashMap<String, AttackInfo>,
}

fn anim_events<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<HashMap<String, AttackInfo>, D::Error> {
    let events = Value::deserialize(deserializer)?;
    let events = events.as_object().into_iter().flatten();

    Ok(events
        .filter_map(|(name, event)| Some((name.clone(), attack_info(event, false)?)))
        .collect())
}

/// A bullet's triggers, a collided gadget's collisions.
fn damage_actions<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<Option<AttackInfo>>, D::Error> {
    let pattern = Value::deserialize(deserializer)?;
    let list = match pattern.get("$type").and_then(Value::as_str) {
        Some("ConfigBulletPattern" | "ConfigMultiBulletPattern") => "triggerActions",
        Some("ConfigGadgetCollidedPattern") => "collisionActions",
        _ => return Ok(Vec::new()),
    };
    let actions = pattern.get(list).and_then(Value::as_array);

    Ok(actions.into_iter().flatten().map(damage_action).collect())
}

fn damage_action(action: &Value) -> Option<AttackInfo> {
    let kind = action.get("$type").and_then(Value::as_str);
    if kind != Some("ConfigGadgetDamageByAttackValue") {
        return None;
    }

    attack_info(action, false)
}

/// A monster's summon slots.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConfigSummon {
    pub summon_tags: Vec<SummonTag>,
}

/// At most `max_num` living summons of `summon_tag` at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SummonTag {
    pub summon_tag: u32,
    pub max_num: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CombatProperty {
    #[serde(rename = "isLockHP")]
    pub is_lock_hp: bool,
    pub is_invincible: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ConfigMove {
    /// `ConfigRigidbodyMove` and the like. Empty without a `move` block.
    #[serde(rename = "$type")]
    pub kind: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DynamicFloat;

    fn names(config: &ConfigEntity) -> Vec<&str> {
        config
            .abilities
            .iter()
            .map(|ability| ability.ability_name.as_str())
            .collect()
    }

    #[test]
    fn an_avatar_config_lists_its_abilities_in_file_order() {
        let config: ConfigEntity = serde_json::from_str(
            r#"{ "abilities": [
                { "abilityID": "Cam", "abilityName": "Avatar_Player_CamCtrl", "abilityOverride": "" },
                { "abilityID": "Bomber", "abilityName": "Avatar_Player_FlyingBomber" }
            ], "combat": { "property": {} }, "BCJBHDPIFHG": 1 }"#,
        )
        .unwrap();
        assert_eq!(
            names(&config),
            ["Avatar_Player_CamCtrl", "Avatar_Player_FlyingBomber"]
        );
        assert_eq!(config.abilities[1].ability_override, "");
    }

    #[test]
    fn a_monster_config_keeps_the_ability_override() {
        let config: ConfigEntity = serde_json::from_str(
            r#"{ "abilities": [
                { "abilityID": "Alert", "abilityName": "Thoarder_Alert", "abilityOverride": "Elite",
                  "lightWeightRemove": true }
            ], "aibeta": {} }"#,
        )
        .unwrap();
        assert_eq!(names(&config), ["Thoarder_Alert"]);
        assert_eq!(config.abilities[0].ability_override, "Elite");
    }

    #[test]
    fn a_monster_config_reads_its_hp_guards_and_light_weight_entries() {
        let config: ConfigEntity = serde_json::from_str(
            r#"{ "abilities": [
                { "abilityName": "Hili_None_Alert", "lightWeightRemove": true },
                { "abilityName": "Hili_None_SteerAttack" }
            ], "combat": { "property": { "isLockHP": true, "weight": 75.0 } },
               "move": { "$type": "ConfigAnimatorMove", "BJCIADIOLGA": true } }"#,
        )
        .unwrap();
        let flags: Vec<bool> = config
            .abilities
            .iter()
            .map(|ability| ability.light_weight_remove)
            .collect();
        assert_eq!(flags, [true, false]);

        assert!(config.combat.property.is_lock_hp);
        assert!(!config.combat.property.is_invincible);
        assert_eq!(config.movement.kind, "ConfigAnimatorMove");
    }

    #[test]
    fn a_monster_config_reads_its_ai_friendliness_and_one_without_reads_zero() {
        let friendly: ConfigEntity = serde_json::from_str(
            r#"{ "aibeta": { "decisionArchetype": "Animal", "enable": true, "friendliness": 1 } }"#,
        )
        .unwrap();
        let hostile: ConfigEntity =
            serde_json::from_str(r#"{ "aibeta": { "enable": true } }"#).unwrap();
        let bare: ConfigEntity = serde_json::from_str(r#"{ "abilities": [] }"#).unwrap();
        assert_eq!(friendly.ai.friendliness, 1);
        assert_eq!(hostile.ai.friendliness, 0);
        assert_eq!(bare.ai.friendliness, 0);
    }

    #[test]
    fn a_monster_config_reads_its_summon_tags_and_one_without_has_none() {
        let config: ConfigEntity = serde_json::from_str(
            r#"{ "combat": { "summon": { "summonTags": [
                { "IMIOBNELAMK": true, "copyOwnerThreatList": true, "maxNum": 3,
                  "name": "Magbeast_Gecko_Summon", "summonTag": 26302103 },
                { "summonTag": 7 }
            ] } } }"#,
        )
        .unwrap();
        let bare: ConfigEntity = serde_json::from_str(r#"{ "combat": {} }"#).unwrap();

        let tags = [
            SummonTag { summon_tag: 26302103, max_num: 3 },
            SummonTag { summon_tag: 7, max_num: 0 },
        ];
        assert_eq!(config.combat.summon.summon_tags, tags);
        assert!(bare.combat.summon.summon_tags.is_empty());
    }

    #[test]
    fn a_gadget_config_reads_its_initial_entity_tags_in_file_order() {
        let config: ConfigEntity = serde_json::from_str(
            r#"{ "entityTags": { "initTags": ["Is_Fish", "CannonTarget"] }, "hasModel": true }"#,
        )
        .unwrap();
        assert_eq!(config.entity_tags.init_tags, ["Is_Fish", "CannonTarget"]);
    }

    #[test]
    fn a_gadget_config_reads_the_server_values_it_starts_with() {
        let config: ConfigEntity = serde_json::from_str(
            r#"{ "globalValue": { "initServerGlobalValues": { "SGV_CabinIndex": 1.0 },
                 "serverGlobalValues": ["SGV_CabinIndex"] } }"#,
        )
        .unwrap();

        let values = &config.global_value.init_server_global_values;
        assert_eq!(values["SGV_CabinIndex"], 1.0);
    }

    #[test]
    fn anim_events_and_gadget_damage_actions_read_their_attack_info() {
        let avatar: ConfigEntity = serde_json::from_str(
            r#"{ "combat": { "animEvents": {
                "ATK01": { "attackInfo": { "attackProperty": { "damagePercentage": 0.28 },
                  "attackTag": "NormalAttack_01" }, "attackPattern": {} },
                "ATK02": { "attackInfo": { "canBeModifiedBy": "Nobody" } } } } }"#,
        )
        .unwrap();
        let bullet: ConfigEntity = serde_json::from_str(
            r#"{ "gadget": { "$type": "ConfigMultiBulletPattern", "triggerActions": [
                { "$type": "ConfigGadgetDoAttackEvent", "attackEvent": "Explode" },
                { "$type": "ConfigGadgetDamageByAttackValue",
                  "attackInfo": { "attackTag": "Lazer" } } ] } }"#,
        )
        .unwrap();
        let collided: ConfigEntity = serde_json::from_str(
            r#"{ "gadget": { "$type": "ConfigGadgetCollidedPattern",
                 "triggerActions": [ { "$type": "ConfigGadgetDamageByAttackValue" } ],
                 "collisionActions": [ { "$type": "ConfigGadgetDamageByAttackValue",
                   "attackInfo": { "attackTag": "Hit" } } ] } }"#,
        )
        .unwrap();
        let other: ConfigEntity = serde_json::from_str(
            r#"{ "gadget": { "$type": "ConfigCrystalPattern", "triggerActions": [
                { "$type": "ConfigGadgetDamageByAttackValue" } ] } }"#,
        )
        .unwrap();

        let atk01 = &avatar.combat.anim_events["ATK01"];
        assert_eq!(
            atk01.attack_property.damage_percentage,
            DynamicFloat::Const(0.28)
        );
        assert_eq!(atk01.attack_tag, "NormalAttack_01");

        assert!(!avatar.combat.anim_events.contains_key("ATK02"));

        let tags = |config: &ConfigEntity| -> Vec<Option<String>> {
            let tag = |action: &Option<AttackInfo>| action.as_ref().map(|i| i.attack_tag.clone());
            config.damage_actions.iter().map(tag).collect()
        };

        assert_eq!(tags(&bullet), [None, Some("Lazer".to_owned())]);
        assert_eq!(tags(&collided), [Some("Hit".to_owned())]);

        assert!(other.damage_actions.is_empty());
        assert!(avatar.damage_actions.is_empty());
    }

    #[test]
    fn a_config_reads_its_authority_flags_and_one_without_reads_false() {
        let forced: ConfigEntity = serde_json::from_str(
            r#"{ "common": { "affectedByWorld": true, "isForceRefreshAuthotiryToHost": true } }"#,
        )
        .unwrap();
        let closest: ConfigEntity =
            serde_json::from_str(r#"{ "common": { "isRefreshAuthWhenAuthOutSight": true } }"#)
                .unwrap();
        let bare: ConfigEntity = serde_json::from_str(r#"{ "common": {} }"#).unwrap();
        assert!(forced.common.is_force_refresh_authotiry_to_host);
        assert!(!forced.common.is_refresh_auth_when_auth_out_sight);
        assert!(closest.common.is_refresh_auth_when_auth_out_sight);
        assert_eq!(bare.common, ConfigCommon::default());
    }

    #[test]
    fn a_gadget_config_without_abilities_has_none() {
        let config: ConfigEntity =
            serde_json::from_str(r#"{ "common": {}, "hasModel": true }"#).unwrap();
        assert!(config.abilities.is_empty());
    }
}
