//! Invoke sites: every action and mixin of an ability config by the local id the client sends.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Map, Value};

use crate::binout::ability::LocalId;
use crate::binout::ability::action::{
    ActionKind, ActionParams, ConfigAction, ConfigMixin, MixinKind, MixinParams, TypeName,
};

/// Official `ConfigAbilityImpl::iterateAbilitySubActions` order; the index is the config id.
const ABILITY_LISTS: [&str; 13] = [
    "onAdded",
    "onRemoved",
    "onAbilityStart",
    "onKill",
    "onFieldEnter",
    "onFieldExit",
    "onAttach",
    "onDetach",
    "onAvatarIn",
    "onAvatarOut",
    "onTriggerAvatarRay",
    "onVehicleIn",
    "onVehicleOut",
];

/// Official `iterateModifierSubActions` order, then 7.2's `onBeingHealed` last as AstaPS has it.
const MODIFIER_LISTS: [&str; 18] = [
    "onAdded",
    "onRemoved",
    "onBeingHit",
    "onAttackLanded",
    "onHittingOther",
    "onThinkInterval",
    "onKill",
    "onCrash",
    "onAvatarIn",
    "onAvatarOut",
    "onReconnect",
    "onChangeAuthority",
    "onVehicleIn",
    "onVehicleOut",
    "onZoneEnter",
    "onZoneExit",
    "onHeal",
    "onBeingHealed",
];

/// Nested action lists of the 3.4 action classes, in the order their `foreachMember` visits them.
const ACTION_NESTING: &[(&str, &[&str])] = &[
    ("Predicated", &["successActions", "failActions"]),
    ("CreateMovingPlatform", &["failActions"]),
    (
        "TryTriggerTrampolineJump",
        &["failActions", "successActions"],
    ),
    ("Randomed", &["successActions", "failActions"]),
    ("Repeated", &["actions"]),
    ("DummyAction", &["actionList"]),
    ("DoActionsLocal", &["actionList"]),
    ("RandomActionGroup", &["actionQueue"]),
];

/// The same for the 3.4 mixin classes.
const MIXIN_NESTING: &[(&str, &[&str])] = &[
    ("DoActionByEventMixin", &["actions"]),
    (
        "ButtonHoldChargeMixin",
        &[
            "onBeginUncharged",
            "onReleaseUncharged",
            "onBeginCharged",
            "onReleaseCharged",
            "onBeginSecondCharged",
            "onReleaseSecondCharged",
            "onCancelCharged",
        ],
    ),
    ("ShieldBarMixin", &["onShieldBroken"]),
    (
        "ElementShieldMixin",
        &["onShieldBroken", "onShieldSuccess", "onShieldFailed"],
    ),
    ("EliteShieldMixin", &["onShieldBroken"]),
    ("WindZoneMixin", &["onThinkInterval"]),
    ("CollisionMixin", &["onCollision"]),
    ("VelocityDetectMixin", &["onPoseedge", "onNegedge"]),
    ("WeightDetectRegionMixin", &["onWeightChanged"]),
    (
        "OnAvatarUseSkillMixin",
        &[
            "onTriggerNormalAttack",
            "onTriggerSkill",
            "onTriggerUltimateSkill",
        ],
    ),
    ("CostStaminaMixin", &["onStaminaEmpty"]),
    ("MonsterDefendMixin", &["onDefendSucceded"]),
    (
        "BeingHitMixin",
        &["toAttacker", "toAttackerOwner", "toAttackerOriginOwner"],
    ),
    ("AttackHittingSceneMixin", &["onHittingScene"]),
    (
        "ModifyDamageCountMixin",
        &["successActions", "maxCountActions"],
    ),
    ("ClusterTriggerMixin", &["actionQueue"]),
    ("DoReviveMixin", &["onKillActions", "onReviveActions"]),
    (
        "FireworksLauncherMixin",
        &["onEvtStartCountDown", "onAllBulletsFired"],
    ),
    ("StageReadyMixin", &["onStageReady"]),
    ("DoActionByStateIDMixin", &["enterActions", "exitActions"]),
    ("DoActionByPoseIDMixin", &["enterActions", "exitActions"]),
    ("GlobalMainShieldMixin", &["onShieldBroken"]),
    ("DoActionByTeamStatusMixin", &["actions"]),
    ("DoTileActionManagerMixin", &["actions"]),
    ("MonsterReadyMixin", &["onMonsterReady"]),
    ("DoActionByKillingMixin", &["onKill"]),
    ("PlayerUidNotifyMixin", &["actions"]),
    ("AttachToPlayStageMixin", &["actions"]),
    ("ElementBatchPredicated", &["successActions", "failActions"]),
    ("DummyMixin", &["actionList"]),
    ("UrgentHotFixMixin", &["actionList"]),
    ("TDPlayMixin", &["onFireActions"]),
    ("TDPlayMixinV2", &["onFireActions"]),
    (
        "AttachToWidgetStateMixin",
        &["onActive", "onDisable", "onRemoved"],
    ),
    ("WidgetMpSupportMixin", &["succActions", "failActions"]),
    (
        "ElectricCoreMoveMixin",
        &[
            "onCoreEnter",
            "onInterrupted",
            "onStartSuccess",
            "onStartFailed",
        ],
    ),
    ("DoActionByEntityKillMixin", &["actionQueue"]),
    ("AvatarCombatMixin", &["onEnterCombat", "onExitCombat"]),
    ("EntityDisplacementMixin", &["actionList"]),
    ("OnLevelTagChangeMixin", &["actions"]),
    ("MonsterLaunchMixin", &["onMotionChange"]),
    ("MonsterLandMixin", &["onMotionChange"]),
    ("GrapplingHookMoveMixin", &["onArrived"]),
    ("AvatarStrafeFuelMixin", &["onEmptied"]),
    ("AvatarStrafeMixin", &["onExitStrafeStates"]),
    ("CountCheckEventMixin", &["actionQueue"]),
    ("OnParentAbilityStartMixin", &["actionList"]),
    ("UIInteractMixin", &["actionList"]),
    ("ShootFromCameraMixin", &["actionList"]),
    (
        "CheckGrapplingHookMixin",
        &["onEnterHookArea", "onExitHookArea"],
    ),
    ("ThrowGrapplingHookMixin", &["onHookReached"]),
    ("AvatarCountsMixin", &["actionList"]),
    ("MultiAvatarCountsMixin", &["actionList"]),
    ("DamageStatisticsMixin", &["onExitActions"]),
    ("DeathZoneMixin", &["disactiveHaloTrigger"]),
    (
        "TumbleweedMoveMixin",
        &["onDirectionChanged", "onStartMove", "onStopMove"],
    ),
    ("ListenWindZoneMixin", &["onWindZone"]),
    ("ListenFallOnGroundMixin", &["onGround"]),
    ("ThinkIntervalMixin", &["onThinkInterval"]),
    ("LaserMixin", &["onLaserHit", "onLaserLeave"]),
    ("ActivityBreakoutBossMixin", &["onHit"]),
    (
        "EraseBrickActivityMixin",
        &["onStaminaBroken", "stateSwitchActionArray"],
    ),
    ("EraseBrickActivitySubMixin", &["actions"]),
    ("AttackChainMixin", &["actionQueue"]),
    (
        "DoActionByAimMixin",
        &[
            "actionQueue",
            "onLeaveScopeActionQueue",
            "onRemoveActionQueue",
        ],
    ),
    ("AttackChainReceiverMixin", &["actionQueue"]),
    ("HittingOtherMixin", &["onHittingOther"]),
];

#[derive(Clone, Debug, PartialEq)]
pub enum Site {
    Action(ConfigAction),
    Mixin(ConfigMixin),
}

/// Keyed by the packed `AbilityCommonLocalID`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sites(HashMap<i32, Site>);

impl Sites {
    pub fn get(&self, local_id: i32) -> Option<&Site> {
        self.0.get(&local_id)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = (i32, &Site)> {
        self.0.iter().map(|(id, site)| (*id, site))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl FromIterator<(LocalId, Site)> for Sites {
    fn from_iter<I: IntoIterator<Item = (LocalId, Site)>>(sites: I) -> Self {
        Self(
            sites
                .into_iter()
                .map(|(id, site)| (id.encode(), site))
                .collect(),
        )
    }
}

/// One `Arc<str>` per distinct `$type` across a load.
#[derive(Default)]
pub(crate) struct TypeNames(HashMap<String, TypeName>);

impl TypeNames {
    fn get(&mut self, name: &str) -> TypeName {
        if let Some(interned) = self.0.get(name) {
            return interned.clone();
        }
        let interned = TypeName(Arc::from(name));
        self.0.insert(name.to_owned(), interned.clone());
        interned
    }
}

/// Official `ConfigAbilityImpl::onLoaded`; `modifiers` in name byte order, as their local ids.
pub(crate) fn number_sites<'a>(
    ability: &Map<String, Value>,
    modifiers: impl IntoIterator<Item = &'a Map<String, Value>>,
    names: &mut TypeNames,
) -> Sites {
    let mut numbering = Numbering {
        sites: HashMap::new(),
        names,
    };

    for (config, key) in (0u8..).zip(ABILITY_LISTS) {
        let mut action = 0;
        numbering.actions(list_of(ability, key), &mut action, &|action| {
            LocalId::AbilityAction { config, action }
        });
    }

    for (mixin, (value, object)) in (0u8..).zip(objects(list_of(ability, "abilityMixins"))) {
        numbering.mixin(value, object, &|config, action| LocalId::AbilityMixin {
            mixin,
            config,
            action,
        });
    }

    let mut mixin = 0u8;
    for (modifier, lists) in (0u8..).zip(modifiers) {
        for (config, key) in (0u8..).zip(MODIFIER_LISTS) {
            let mut action = 0;
            numbering.actions(list_of(lists, key), &mut action, &|action| {
                LocalId::ModifierAction {
                    modifier,
                    config,
                    action,
                }
            });
        }
        for (value, object) in objects(list_of(lists, "modifierMixins")) {
            let this = mixin;
            numbering.mixin(value, object, &|config, action| LocalId::ModifierMixin {
                modifier,
                mixin: this,
                config,
                action: action as u16,
            });
            mixin = mixin.wrapping_add(1);
        }
    }

    Sites(numbering.sites)
}

struct Numbering<'n> {
    sites: HashMap<i32, Site>,
    names: &'n mut TypeNames,
}

impl Numbering<'_> {
    /// One counter for the list and every list nested in it, as official `iterateSubActions`.
    fn actions(&mut self, list: &[Value], counter: &mut u32, id: &dyn Fn(u32) -> LocalId) {
        for (value, object) in objects(list) {
            *counter += 1;
            let type_name = type_of(object);
            let kind = ActionKind::from_type(type_name);
            let action = ConfigAction {
                kind,
                type_name: self.names.get(type_name),
                params: ActionParams::parse(kind, value),
            };
            self.sites
                .insert(id(*counter).encode(), Site::Action(action));

            for nested in nested_lists(object, ACTION_NESTING) {
                self.actions(nested, counter, id);
            }
        }
    }

    /// The mixin sits at config 0, action 0; its lists take the next config ids.
    fn mixin(
        &mut self,
        value: &Value,
        object: &Map<String, Value>,
        id: &dyn Fn(u8, u32) -> LocalId,
    ) {
        let type_name = type_of(object);
        let kind = MixinKind::from_type(type_name);
        let mixin = ConfigMixin {
            kind,
            type_name: self.names.get(type_name),
            params: MixinParams::parse(kind, value),
        };
        self.sites.insert(id(0, 0).encode(), Site::Mixin(mixin));

        let mut counter = 0;
        for (config, nested) in (0u8..).zip(nested_lists(object, MIXIN_NESTING)) {
            self.actions(nested, &mut counter, &|action| id(config, action));
        }
    }
}

fn list_of<'v>(object: &'v Map<String, Value>, key: &str) -> &'v [Value] {
    object
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn objects(list: &[Value]) -> impl Iterator<Item = (&Value, &Map<String, Value>)> {
    list.iter()
        .filter_map(|value| Some((value, value.as_object()?)))
}

fn type_of(object: &Map<String, Value>) -> &str {
    object.get("$type").and_then(Value::as_str).unwrap_or("")
}

/// The 3.4 field order where the type has one, then every other action list in key order.
fn nested_lists<'v>(
    object: &'v Map<String, Value>,
    table: &[(&str, &'static [&'static str])],
) -> Vec<&'v [Value]> {
    let known: &[&str] = table
        .iter()
        .find(|(name, _)| *name == type_of(object))
        .map_or(&[], |(_, keys)| keys);

    let mut lists = Vec::new();
    for key in known {
        push_lists(object.get(*key), &mut lists);
    }
    for (key, value) in object {
        if !known.contains(&key.as_str()) && is_action_lists(key, value) {
            push_lists(Some(value), &mut lists);
        }
    }
    lists
}

/// A list of lists is several lists in order, as official `getAllSubActions` flattens it.
fn push_lists<'v>(value: Option<&'v Value>, lists: &mut Vec<&'v [Value]>) {
    let Some(items) = value.and_then(Value::as_array) else {
        return;
    };
    if items.iter().all(Value::is_array) {
        lists.extend(items.iter().filter_map(Value::as_array).map(Vec::as_slice));
    } else {
        lists.push(items);
    }
}

/// Predicate lists hold `By*` kinds or sit under a `predicate` key, obfuscated or not.
fn is_action_lists(key: &str, value: &Value) -> bool {
    if key.to_ascii_lowercase().contains("predicate") {
        return false;
    }
    let Some(items) = value.as_array().filter(|items| !items.is_empty()) else {
        return false;
    };
    let first = match items.first() {
        Some(Value::Array(inner)) => inner.first(),
        first => first,
    };
    match first.and_then(Value::as_object) {
        Some(object) => object.contains_key("$type") && !type_of(object).starts_with("By"),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn sites(json: &str) -> Sites {
        let ability: Map<String, Value> = serde_json::from_str(json).unwrap();
        let modifiers: BTreeMap<String, Map<String, Value>> = ability
            .get("modifiers")
            .map(|modifiers| serde_json::from_value(modifiers.clone()).unwrap())
            .unwrap_or_default();
        number_sites(&ability, modifiers.values(), &mut TypeNames::default())
    }

    fn type_at(sites: &Sites, id: LocalId) -> &str {
        match sites.get(id.encode()) {
            Some(Site::Action(action)) => &action.type_name.0,
            Some(Site::Mixin(mixin)) => &mixin.type_name.0,
            None => panic!("no site at {id:?}"),
        }
    }

    fn action(config: u8, action: u32) -> LocalId {
        LocalId::AbilityAction { config, action }
    }

    #[test]
    fn ability_actions_number_per_list_then_depth_first() {
        let sites = sites(
            r#"{ "onAdded": [
                    { "$type": "A" },
                    { "$type": "Predicated", "predicates": [{ "$type": "ByAny" }],
                      "failActions": [{ "$type": "C" }], "successActions": [{ "$type": "B" }] },
                    { "$type": "D" }
                ],
                "onRemoved": [{ "$type": "E" }],
                "onKill": [{ "$type": "HealHP", "amount": 3 }] }"#,
        );

        let names: Vec<&str> = (1..=5).map(|id| type_at(&sites, action(0, id))).collect();
        assert_eq!(names, ["A", "Predicated", "B", "C", "D"]);
        assert_eq!(type_at(&sites, action(1, 1)), "E");
        let Some(Site::Action(heal)) = sites.get(action(3, 1).encode()) else {
            panic!("no HealHP site");
        };
        assert_eq!(heal.kind, ActionKind::HealHp);
        assert!(matches!(heal.params, ActionParams::HealHp(_)));
        assert_eq!(sites.len(), 7);
    }

    #[test]
    fn a_mixin_is_a_site_and_numbers_its_lists_with_one_counter() {
        let sites = sites(
            r#"{ "abilityMixins": [
                    { "$type": "ElementShieldMixin",
                      "onShieldSuccess": [{ "$type": "B" }], "onShieldBroken": [{ "$type": "A" }] },
                    { "$type": "CostStaminaMixin", "costStaminaDelta": 2 }
                ] }"#,
        );

        let mixin = |mixin, config, action| LocalId::AbilityMixin {
            mixin,
            config,
            action,
        };
        assert_eq!(type_at(&sites, mixin(0, 0, 0)), "ElementShieldMixin");
        assert_eq!(type_at(&sites, mixin(0, 0, 1)), "A");
        assert_eq!(type_at(&sites, mixin(0, 1, 2)), "B");
        let Some(Site::Mixin(cost)) = sites.get(mixin(1, 0, 0).encode()) else {
            panic!("no CostStaminaMixin site");
        };
        assert_eq!(cost.kind, MixinKind::CostStamina);
    }

    #[test]
    fn modifier_mixins_count_on_across_modifiers() {
        let sites = sites(
            r#"{ "modifiers": {
                    "B": { "modifierMixins": [{ "$type": "Y" }], "onThinkInterval": [{ "$type": "Z" }],
                           "onBeingHealed": [{ "$type": "H" }] },
                    "A": { "modifierMixins": [{ "$type": "X" }] }
                } }"#,
        );

        let modifier_mixin = |modifier, mixin| LocalId::ModifierMixin {
            modifier,
            mixin,
            config: 0,
            action: 0,
        };
        assert_eq!(type_at(&sites, modifier_mixin(0, 0)), "X");
        assert_eq!(type_at(&sites, modifier_mixin(1, 1)), "Y");
        let modifier_action = |config, action| LocalId::ModifierAction {
            modifier: 1,
            config,
            action,
        };
        assert_eq!(type_at(&sites, modifier_action(5, 1)), "Z");
        assert_eq!(type_at(&sites, modifier_action(17, 1)), "H");
    }

    #[test]
    fn a_3_4_type_takes_its_field_order() {
        let sites = sites(
            r#"{ "onAdded": [{ "$type": "TryTriggerTrampolineJump",
                    "successActions": [{ "$type": "S" }], "failActions": [{ "$type": "F" }] }] }"#,
        );
        assert_eq!(type_at(&sites, action(0, 2)), "F");
        assert_eq!(type_at(&sites, action(0, 3)), "S");
    }

    #[test]
    fn an_unknown_type_numbers_its_action_lists_in_key_order_without_predicates() {
        let sites = sites(
            r#"{ "onAdded": [{ "$type": "NewAction",
                    "zeta": [{ "$type": "Z" }],
                    "targetPredicates": [{ "$type": "X" }],
                    "OBFUSCATEDX": [{ "$type": "ByTargetIsSelf" }],
                    "alpha": [[{ "$type": "A1" }], [{ "$type": "A2" }]] }] }"#,
        );
        let names: Vec<&str> = (1..=4).map(|id| type_at(&sites, action(0, id))).collect();
        assert_eq!(names, ["NewAction", "A1", "A2", "Z"]);
        assert_eq!(sites.len(), 4);
    }

    #[test]
    fn a_non_object_entry_is_skipped_without_a_number() {
        let sites = sites(r#"{ "onAdded": [null, { "$type": "A" }] }"#);
        assert_eq!(type_at(&sites, action(0, 1)), "A");
        assert_eq!(sites.len(), 1);
    }
}
