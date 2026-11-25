//! Attack configs a hit names, and the damage mixins and hit predicates the recompute reads.

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::binout::ability::dynamic::DynamicFloat;

/// Official `ConfigAttackInfo`: what a hit's site deals.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AttackInfo {
    pub attack_property: AttackProperty,
    pub attack_tag: String,
    pub attenuation_group: String,
    pub can_hit_head: bool,
    pub can_be_modified_by: ModifiedBy,
    pub bullet_wane: Option<Value>,
}

/// Official `ConfigAttackProperty`; every 3.4 field is named in 7.2, so its unnamed keys are new.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AttackProperty {
    pub damage_percentage: DynamicFloat,
    pub damage_percentage_ratio: DynamicFloat,
    pub damage_extra: DynamicFloat,
    pub bonus_critical: DynamicFloat,
    pub bonus_critical_hurt: DynamicFloat,
    pub true_damage: bool,
    pub ignore_attacker_property: bool,
    pub ignore_level_diff: bool,
    pub ignore_modify_damage: bool,
    pub attack_type: String,
}

impl Default for AttackProperty {
    fn default() -> Self {
        Self {
            damage_percentage: DynamicFloat::default(),
            damage_percentage_ratio: DynamicFloat::default(),
            damage_extra: DynamicFloat::default(),
            bonus_critical: DynamicFloat::default(),
            bonus_critical_hurt: DynamicFloat::default(),
            true_damage: false,
            ignore_attacker_property: false,
            ignore_level_diff: false,
            ignore_modify_damage: false,
            attack_type: "Default".to_owned(),
        }
    }
}

/// Official `canBeModifiedBy`: whose `onHittingOther` mixins run before the attacker's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ModifiedBy {
    #[default]
    None,
    Owner,
    OriginOwner,
}

/// `attackInfo` of `DamageByAttackValue`, under `attackEvent` for `TriggerAttackEvent`.
pub(crate) fn attack_info(object: &Value, nested: bool) -> Option<AttackInfo> {
    let holder = if nested {
        object.get("attackEvent")?
    } else {
        object
    };
    match holder.get("attackInfo") {
        Some(info) => AttackInfo::deserialize(info).ok(),
        None => Some(AttackInfo::default()),
    }
}

/// `ModifyDamageMixin` and `ModifyBeHitDamageMixin`; a set float changes the attack.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModifyDamageParams {
    pub anim_event_names: Vec<String>,
    pub attack_tags: Vec<String>,
    pub attack_type: String,
    pub ignore_event_info: bool,
    pub damage_percentage: Option<DynamicFloat>,
    pub damage_percentage_ratio: Option<DynamicFloat>,
    pub damage_extra: Option<DynamicFloat>,
    pub bonus_critical: Option<DynamicFloat>,
    pub bonus_critical_hurt: Option<DynamicFloat>,
    pub defense_ignore_ratio: Option<DynamicFloat>,
    pub defense_ignore_delta: Option<DynamicFloat>,
    pub true_damage: bool,
    /// An unnamed key may be a renamed 3.4 field and the `actor*` deltas are not modelled.
    #[serde(skip)]
    pub unread: bool,
}

impl Default for ModifyDamageParams {
    fn default() -> Self {
        Self {
            anim_event_names: Vec::new(),
            attack_tags: Vec::new(),
            attack_type: "None".to_owned(),
            ignore_event_info: false,
            damage_percentage: None,
            damage_percentage_ratio: None,
            damage_extra: None,
            bonus_critical: None,
            bonus_critical_hurt: None,
            defense_ignore_ratio: None,
            defense_ignore_delta: None,
            true_damage: false,
            unread: false,
        }
    }
}

/// `ClampDamageReceivedMixin`: the received damage held between `minValue` and `maxValue`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClampDamageParams {
    pub clamp_type: DamageClampType,
    pub min_value: DynamicFloat,
    pub max_value: DynamicFloat,
}

/// Official `DamageClampType`: a ratio of max HP, of current HP, or the damage itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum DamageClampType {
    #[default]
    #[serde(rename = "HPMaxPercent")]
    HpMaxPercent,
    #[serde(rename = "HPCurPercent")]
    HpCurPercent,
    DamageConstant,
}

pub(crate) fn modify_damage(object: &Value) -> Option<ModifyDamageParams> {
    let mut params = ModifyDamageParams::deserialize(object).ok()?;
    params.unread = object.as_object().is_some_and(has_unread_key);
    Some(params)
}

/// The client's obfuscated field names: eleven letters from `A` to `P`.
pub fn is_unnamed(name: &str) -> bool {
    name.len() == 11 && name.bytes().all(|byte| (b'A'..=b'P').contains(&byte))
}

/// 3.4's `elementTypeModifier`, which official parses and never applies to a hit.
const ELEMENT_TYPE_MODIFIER: &str = "BHKOMONNCEE";

/// 3.4 names the deltas `Actor_FireSubHurtDelta`, 7.2 `actorElementReactionCriticalDelta`.
fn has_unread_key(object: &Map<String, Value>) -> bool {
    object.keys().any(|key| {
        (is_unnamed(key) && key != ELEMENT_TYPE_MODIFIER)
            || key.to_ascii_lowercase().starts_with("actor")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::binout::ability::key_hash;

    fn object(json: &str) -> Value {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn the_attack_actions_read_their_attack_info() {
        let trigger = object(
            r#"{ "$type": "TriggerAttackEvent", "attackEvent": { "attackInfo": {
                 "attackProperty": { "DIEKDGNBHLH": 0.0, "damagePercentage": "Skill_Dmg",
                   "damagePercentageRatio": 0.5, "attackType": "Melee", "trueDamage": true },
                 "attackTag": "Elemental_Art", "attenuationGroup": "Ayaka",
                 "canBeModifiedBy": "OriginOwner", "canHitHead": true } } }"#,
        );

        let info = attack_info(&trigger, true).unwrap();

        let property = &info.attack_property;
        assert_eq!(
            property.damage_percentage,
            DynamicFloat::Key(key_hash("Skill_Dmg"))
        );
        assert_eq!(property.damage_percentage_ratio, DynamicFloat::Const(0.5));
        assert_eq!(property.attack_type, "Melee");
        assert!(property.true_damage && !property.ignore_level_diff);
        assert_eq!(info.attack_tag, "Elemental_Art");
        assert_eq!(info.attenuation_group, "Ayaka");
        assert_eq!(info.can_be_modified_by, ModifiedBy::OriginOwner);
        assert!(info.can_hit_head);

        let plain = attack_info(&object(r#"{ "attackInfo": {} }"#), false).unwrap();
        assert_eq!(plain.attack_property.attack_type, "Default");
        assert_eq!(plain.can_be_modified_by, ModifiedBy::None);
    }

    #[test]
    fn damage_mixins_read_their_fields_and_mark_unread_keys() {
        let named = modify_damage(&object(
            r#"{ "$type": "ModifyDamageMixin", "attackTags": ["Normal"],
                 "damagePercentageRatio": 0.3, "ignoreEventInfo": true, "predicates": [] }"#,
        ))
        .unwrap();
        assert_eq!(named.attack_tags, ["Normal"]);
        assert_eq!(
            named.damage_percentage_ratio,
            Some(DynamicFloat::Const(0.3))
        );
        assert_eq!(named.damage_extra, None);
        assert_eq!(named.attack_type, "None");
        assert!(named.ignore_event_info && !named.unread);

        let unnamed = modify_damage(&object(
            r#"{ "$type": "ModifyDamageMixin", "damagePercentageRatio": 0.3, "IMINCOHKHLH": 1 }"#,
        ))
        .unwrap();
        assert!(unnamed.unread);
        let delta = modify_damage(&object(
            r#"{ "$type": "ModifyBeHitDamageMixin", "actorElementReactionCriticalDelta": 0.2 }"#,
        ))
        .unwrap();
        assert!(delta.unread);

        let clamp = ClampDamageParams::deserialize(&object(
            r#"{ "$type": "ClampDamageReceivedMixin", "maxValue": 0.2, "minValue": 0.0 }"#,
        ))
        .unwrap();
        assert_eq!(clamp.clamp_type, DamageClampType::HpMaxPercent);
        assert_eq!(clamp.max_value, DynamicFloat::Const(0.2));
    }

    #[test]
    fn the_element_type_modifier_alone_leaves_a_damage_mixin_read() {
        let tower = modify_damage(&object(
            r#"{ "$type": "ModifyDamageMixin", "BHKOMONNCEE": { "elementType": "Fire" },
                 "attackTags": ["TDV4_Shooter_Attack"], "damagePercentageRatio": 0.0 }"#,
        ))
        .unwrap();
        let other = modify_damage(&object(
            r#"{ "$type": "ModifyDamageMixin", "BHKOMONNCEE": { "elementType": "Fire" },
                 "IMINCOHKHLH": 1 }"#,
        ))
        .unwrap();

        assert!(!tower.unread);
        assert!(other.unread);
    }

    #[test]
    fn unnamed_keys_are_eleven_letters_from_a_to_p() {
        assert!(is_unnamed("DIEKDGNBHLH"));
        assert!(!is_unnamed("attackTags"));
        assert!(!is_unnamed("DIEKDGNBHLZ"));
        assert!(!is_unnamed("DIEKDGNBHL"));
    }
}
