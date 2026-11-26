//! Attack configs a hit names, and the damage mixins and hit predicates the recompute reads.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::binout::ability::action::CampTargetType;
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
    pub bullet_wane: Option<BulletWane>,
}

/// Official `ConfigBulletWane`'s damage half; 7.2 hides the damage keys among `unnamed`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(from = "Map<String, Value>")]
pub struct BulletWane {
    pub wane_delay: f32,
    /// `damageWaneInterval`, `damageWaneRatio` and `damageWaneMinRatio`, when any is named.
    pub damage: Option<DamageWane>,
    /// Every float under an unnamed key; any of them may be a damage field.
    pub unnamed: Vec<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DamageWane {
    pub interval: f32,
    pub ratio: f32,
    pub min_ratio: f32,
}

impl From<Map<String, Value>> for BulletWane {
    fn from(object: Map<String, Value>) -> Self {
        let float = |key: &str| object.get(key).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let named = DAMAGE_WANE_KEYS.iter().any(|key| object.contains_key(*key));
        let damage = named.then(|| DamageWane {
            interval: float(DAMAGE_WANE_KEYS[0]),
            ratio: float(DAMAGE_WANE_KEYS[1]),
            min_ratio: float(DAMAGE_WANE_KEYS[2]),
        });
        let unnamed = object
            .iter()
            .filter(|(key, _)| is_unnamed(key))
            .filter_map(|(_, value)| value.as_f64())
            .map(|value| value as f32)
            .collect();

        Self {
            wane_delay: float("waneDelay"),
            damage,
            unnamed,
        }
    }
}

const DAMAGE_WANE_KEYS: [&str; 3] = [
    "damageWaneInterval",
    "damageWaneRatio",
    "damageWaneMinRatio",
];

impl BulletWane {
    /// Official `getDamagePercentageWaneRatio`; None while 7.2's hidden keys leave it open.
    pub fn damage_ratio(&self, bullet_fly_time_ms: u32) -> Option<f32> {
        let fly_s = (f64::from(bullet_fly_time_ms as i32) / 1000.0) as f32;
        let elapsed = (fly_s - self.wane_delay).max(0.0);
        if let Some(damage) = self.damage {
            return Some(damage.ratio_after(elapsed));
        }

        // Any unnamed float may be the interval or the min ratio; 1 only if no choice changes it.
        let stepped = |interval: f32| interval > f32::EPSILON && (elapsed / interval) as i32 != 0;
        let open = self
            .unnamed
            .iter()
            .any(|&value| stepped(value) || value > 1.0);
        (!open).then_some(1.0)
    }
}

impl DamageWane {
    fn ratio_after(self, elapsed_s: f32) -> f32 {
        if self.interval <= f32::EPSILON {
            return 1.0;
        }

        let steps = (elapsed_s / self.interval) as i32;
        self.min_ratio.max(1.0 - steps as f32 * self.ratio)
    }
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

/// `attackTargetMapEvent.attackInfoMap` by official `TargetType` code; unknown names are left out.
pub(crate) fn attack_target_map(object: &Value) -> BTreeMap<u32, AttackInfo> {
    let entries = object
        .get("attackTargetMapEvent")
        .and_then(|event| event.get("attackInfoMap"))
        .and_then(Value::as_object);
    let mut infos = BTreeMap::new();
    for (name, info) in entries.into_iter().flatten() {
        let target = CampTargetType::deserialize(Value::String(name.clone()));
        let (Ok(target), Ok(info)) = (target, AttackInfo::deserialize(info)) else {
            continue;
        };
        infos.insert(target as u32, info);
    }

    infos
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
    fn a_named_bullet_wane_steps_as_official() {
        let wane: BulletWane = serde_json::from_value(object(
            r#"{ "waneDelay": 0.5, "damageWaneInterval": 0.1, "damageWaneRatio": 0.1,
                 "damageWaneMinRatio": 0.3, "hitLevelWaneMin": "Mute" }"#,
        ))
        .unwrap();
        let flat = BulletWane {
            damage: Some(DamageWane {
                interval: 0.0,
                ..wane.damage.unwrap()
            }),
            ..wane.clone()
        };

        assert_eq!(wane.wane_delay, 0.5);
        assert!(wane.unnamed.is_empty());
        assert_eq!(wane.damage_ratio(500), Some(1.0));
        assert_eq!(wane.damage_ratio(560), Some(1.0));
        assert_eq!(wane.damage_ratio(750), Some(0.8));
        assert_eq!(wane.damage_ratio(2000), Some(0.3));
        assert_eq!(flat.damage_ratio(2000), Some(1.0));
    }

    #[test]
    fn an_unnamed_bullet_wane_is_one_only_before_any_candidate_step() {
        let wane: BulletWane = serde_json::from_value(object(
            r#"{ "BHJLGEGPPOG": 0.05, "CEPBCHBAGKA": 0.1, "KIHIAPGFJOO": 0.05,
                 "LGKOBLJOIDA": 0.1, "MNGLPGMHFJE": 0.1, "NEJGAEOJPEF": 0.1,
                 "PLEHJGPCBKK": 0.1, "hitLevelWaneMin": "Mute", "waneDelay": 0.7 }"#,
        ))
        .unwrap();
        let above_one = BulletWane {
            unnamed: vec![0.1, 1.5],
            ..wane.clone()
        };

        assert_eq!(wane.damage, None);
        assert_eq!(wane.unnamed.len(), 7);
        assert_eq!(wane.damage_ratio(0), Some(1.0));
        assert_eq!(wane.damage_ratio(740), Some(1.0));
        assert_eq!(wane.damage_ratio(760), None);
        assert_eq!(above_one.damage_ratio(0), None);
    }

    #[test]
    fn trigger_attack_target_map_event_reads_its_attack_by_target_type() {
        let event = object(
            r#"{ "$type": "TriggerAttackTargetMapEvent", "attackTargetMapEvent": {
                 "attackInfoMap": {
                   "Alliance": { "attackTag": "Sucrose_WindBlackHole",
                     "canBeModifiedBy": "OriginOwner" },
                   "Enemy": { "attackProperty": { "damagePercentage": "Hole_Damage" },
                     "attackTag": "Elemental_Art" },
                   "ODDBALL": { "attackTag": "Unknown" } } } }"#,
        );

        let map = attack_target_map(&event);

        let tags: Vec<(u32, &str)> = map
            .iter()
            .map(|(code, info)| (*code, info.attack_tag.as_str()))
            .collect();
        assert_eq!(tags, [(1, "Sucrose_WindBlackHole"), (2, "Elemental_Art")]);
        assert_eq!(
            map[&2].attack_property.damage_percentage,
            DynamicFloat::Key(key_hash("Hole_Damage"))
        );
        assert!(attack_target_map(&object(r#"{ "$type": "x" }"#)).is_empty());
    }

    #[test]
    fn unnamed_keys_are_eleven_letters_from_a_to_p() {
        assert!(is_unnamed("DIEKDGNBHLH"));
        assert!(!is_unnamed("attackTags"));
        assert!(!is_unnamed("DIEKDGNBHLZ"));
        assert!(!is_unnamed("DIEKDGNBHL"));
    }
}
