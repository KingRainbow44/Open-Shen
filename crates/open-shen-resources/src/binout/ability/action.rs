//! Typed ability actions and mixins for the kinds the server runs; every other kind keeps its name.

use std::sync::Arc;

use open_shen_types::ItemId;
use serde::Deserialize;
use serde_json::Value;
use tracing::debug;

use crate::binout::ability::dynamic::DynamicFloat;

/// Interned `$type`, kept for logs and for kinds the enums do not name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConfigTypeName(pub Arc<str>);

impl std::fmt::Display for ConfigTypeName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// One variant per action kind the server runs, as official `AbilityConfigImplMgr::init` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActionKind {
    AddHpDebts,
    AvatarSkillStart,
    ChangeGadgetState,
    DebugLog,
    DeductStamina,
    ExecuteGadgetLua,
    GenerateElemBall,
    HealHp,
    KillSelf,
    LoseHp,
    ReduceHpDebts,
    ReviveAvatar,
    ReviveDeadAvatar,
    ReviveElemEnergy,
    ReviveStamina,
    ServerMonsterLog,
    SetOverrideMapValue,
    Other,
}

impl ActionKind {
    pub const COUNT: usize = Self::Other as usize + 1;

    pub const SERVER: [Self; 17] = [
        Self::AddHpDebts,
        Self::AvatarSkillStart,
        Self::ChangeGadgetState,
        Self::DebugLog,
        Self::DeductStamina,
        Self::ExecuteGadgetLua,
        Self::GenerateElemBall,
        Self::HealHp,
        Self::KillSelf,
        Self::LoseHp,
        Self::ReduceHpDebts,
        Self::ReviveAvatar,
        Self::ReviveDeadAvatar,
        Self::ReviveElemEnergy,
        Self::ReviveStamina,
        Self::ServerMonsterLog,
        Self::SetOverrideMapValue,
    ];

    pub fn from_type(name: &str) -> Self {
        Self::SERVER
            .into_iter()
            .find(|kind| kind.type_name() == name)
            .unwrap_or(Self::Other)
    }

    pub const fn type_name(self) -> &'static str {
        match self {
            Self::AddHpDebts => "AddHPDebts",
            Self::AvatarSkillStart => "AvatarSkillStart",
            Self::ChangeGadgetState => "ChangeGadgetState",
            Self::DebugLog => "DebugLog",
            Self::DeductStamina => "DeductStamina",
            Self::ExecuteGadgetLua => "ExecuteGadgetLua",
            Self::GenerateElemBall => "GenerateElemBall",
            Self::HealHp => "HealHP",
            Self::KillSelf => "KillSelf",
            Self::LoseHp => "LoseHP",
            Self::ReduceHpDebts => "ReduceHPDebts",
            Self::ReviveAvatar => "ReviveAvatar",
            Self::ReviveDeadAvatar => "ReviveDeadAvatar",
            Self::ReviveElemEnergy => "ReviveElemEnergy",
            Self::ReviveStamina => "ReviveStamina",
            Self::ServerMonsterLog => "ServerMonsterLog",
            Self::SetOverrideMapValue => "SetOverrideMapValue",
            Self::Other => "Other",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConfigAction {
    pub kind: ActionKind,
    pub type_name: ConfigTypeName,
    pub params: ActionParams,
}

/// `Invalid` keeps a server kind whose fields did not parse, so its executor can refuse it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ActionParams {
    #[default]
    None,
    Invalid,
    /// `HealHP`, and the revive kinds that derive from it.
    HealHp(Box<HealHpParams>),
    LoseHp(Box<LoseHpParams>),
    SkillStart(SkillStartParams),
    /// `value` of `ReviveElemEnergy`, `ReviveStamina` and `DeductStamina`.
    Value(DynamicFloat),
    SetOverrideMapValue(Box<SetOverrideMapValueParams>),
    GadgetState(GadgetStateParams),
    GadgetLua(GadgetLuaParams),
    HpDebts(HpDebtsParams),
    ElemBall(ElemBallParams),
    KillSelf(KillSelfParams),
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HealHpParams {
    pub amount: DynamicFloat,
    #[serde(rename = "amountByCasterMaxHPRatio")]
    pub amount_by_caster_max_hp_ratio: DynamicFloat,
    #[serde(rename = "amountByTargetMaxHPRatio")]
    pub amount_by_target_max_hp_ratio: DynamicFloat,
    #[serde(rename = "amountByTargetCurrentHPRatio")]
    pub amount_by_target_current_hp_ratio: DynamicFloat,
    pub amount_by_caster_attack_ratio: DynamicFloat,
    pub mute_heal_effect: bool,
    pub heal_ratio: f32,
    pub ignore_ability_property: bool,
}

impl Default for HealHpParams {
    fn default() -> Self {
        Self {
            amount: DynamicFloat::default(),
            amount_by_caster_max_hp_ratio: DynamicFloat::default(),
            amount_by_target_max_hp_ratio: DynamicFloat::default(),
            amount_by_target_current_hp_ratio: DynamicFloat::default(),
            amount_by_caster_attack_ratio: DynamicFloat::default(),
            mute_heal_effect: false,
            heal_ratio: 1.0,
            ignore_ability_property: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LoseHpParams {
    pub amount: DynamicFloat,
    #[serde(rename = "amountByCasterMaxHPRatio")]
    pub amount_by_caster_max_hp_ratio: DynamicFloat,
    #[serde(rename = "amountByTargetMaxHPRatio")]
    pub amount_by_target_max_hp_ratio: DynamicFloat,
    #[serde(rename = "amountByTargetCurrentHPRatio")]
    pub amount_by_target_current_hp_ratio: DynamicFloat,
    pub amount_by_caster_attack_ratio: DynamicFloat,
    #[serde(rename = "limboByTargetMaxHPRatio")]
    pub limbo_by_target_max_hp_ratio: DynamicFloat,
    pub lethal: bool,
    pub enable_invincible: bool,
    #[serde(rename = "enableLockHP")]
    pub enable_lock_hp: bool,
}

impl Default for LoseHpParams {
    fn default() -> Self {
        Self {
            amount: DynamicFloat::default(),
            amount_by_caster_max_hp_ratio: DynamicFloat::default(),
            amount_by_target_max_hp_ratio: DynamicFloat::default(),
            amount_by_target_current_hp_ratio: DynamicFloat::default(),
            amount_by_caster_attack_ratio: DynamicFloat::default(),
            limbo_by_target_max_hp_ratio: DynamicFloat::default(),
            lethal: true,
            enable_invincible: false,
            enable_lock_hp: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SkillStartParams {
    #[serde(rename = "skillID")]
    pub skill_id: u32,
    pub cd_ratio: DynamicFloat,
    pub cost_stamina_ratio: DynamicFloat,
}

impl Default for SkillStartParams {
    fn default() -> Self {
        Self {
            skill_id: 0,
            cd_ratio: DynamicFloat::Const(1.0),
            cost_stamina_ratio: DynamicFloat::Const(1.0),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SetOverrideMapValueParams {
    pub override_map_key: String,
    pub value: DynamicFloat,
    pub use_limit_range: bool,
    pub min_value: DynamicFloat,
    pub max_value: DynamicFloat,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct GadgetStateParams {
    pub state: u32,
}

/// `ExecuteGadgetLua`; official passes the modifier owner as the third, never `param3`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct GadgetLuaParams {
    pub param1: i32,
    pub param2: i32,
}

/// `AddHPDebts` and `ReduceHPDebts`; 7.2 still obfuscates `hpDebtTag`, so it reads empty there.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HpDebtsParams {
    pub value: DynamicFloat,
    pub hp_debt_tag: String,
}

/// `GenerateElemBall`: `baseEnergy * ratio` worth of material `configID` balls.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ElemBallParams {
    #[serde(rename = "configID")]
    pub config_id: ItemId,
    pub base_energy: f32,
    pub ratio: DynamicFloat,
    pub drop_type: DropElemBallType,
}

impl Default for ElemBallParams {
    fn default() -> Self {
        Self {
            config_id: ItemId(0),
            base_energy: 10.0,
            ratio: DynamicFloat::Const(1.0),
            drop_type: DropElemBallType::LevelControl,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum DropElemBallType {
    /// Skipped where the scene's level entity config turns element balls off.
    #[default]
    LevelControl,
    BigWorldOnly,
    ForceDrop,
}

/// 7.2 obfuscates `banDrop`; its `hideEntity` and `doOffStage` are not in 3.4 and not read.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KillSelfParams {
    pub duration: f32,
    pub kill_self_type: KillSelfType,
    /// 7.2 only, meaning unrecovered; read as the gadget or monster ids it may kill.
    pub config_id_array: Vec<u32>,
}

/// Official `KillSelfType`; the code is `ANY_MONSTER_DIE`'s `param2`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum KillSelfType {
    #[default]
    None,
    Normal,
    Disappear,
}

impl KillSelfType {
    pub const fn code(self) -> u32 {
        self as u32
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ValueParams {
    value: DynamicFloat,
}

impl ActionParams {
    /// A server kind whose fields fail to parse is `Invalid`; every other kind is `None`.
    pub fn parse(kind: ActionKind, object: &Value) -> Self {
        let parsed = match kind {
            ActionKind::HealHp | ActionKind::ReviveAvatar | ActionKind::ReviveDeadAvatar => {
                typed(object).map(|params| Self::HealHp(Box::new(params)))
            }
            ActionKind::LoseHp => typed(object).map(|params| Self::LoseHp(Box::new(params))),
            ActionKind::AvatarSkillStart => typed(object).map(Self::SkillStart),
            ActionKind::ReviveElemEnergy
            | ActionKind::ReviveStamina
            | ActionKind::DeductStamina => {
                typed(object).map(|params: ValueParams| Self::Value(params.value))
            }
            ActionKind::SetOverrideMapValue => {
                typed(object).map(|params| Self::SetOverrideMapValue(Box::new(params)))
            }
            ActionKind::ChangeGadgetState => typed(object).map(Self::GadgetState),
            ActionKind::ExecuteGadgetLua => typed(object).map(Self::GadgetLua),
            ActionKind::AddHpDebts | ActionKind::ReduceHpDebts => typed(object).map(Self::HpDebts),
            ActionKind::GenerateElemBall => typed(object).map(Self::ElemBall),
            ActionKind::KillSelf => typed(object).map(Self::KillSelf),
            ActionKind::DebugLog | ActionKind::ServerMonsterLog | ActionKind::Other => {
                return Self::None;
            }
        };
        parsed.unwrap_or(Self::Invalid)
    }
}

fn typed<T: serde::de::DeserializeOwned>(object: &Value) -> Option<T> {
    match T::deserialize(object) {
        Ok(params) => Some(params),
        Err(error) => {
            debug!("ability config {}: {error}", object["$type"]);
            None
        }
    }
}

/// One variant per mixin kind the server runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MixinKind {
    CostStamina,
    Other,
}

impl MixinKind {
    pub const COUNT: usize = Self::Other as usize + 1;

    pub fn from_type(name: &str) -> Self {
        match name {
            "CostStaminaMixin" => Self::CostStamina,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConfigMixin {
    pub kind: MixinKind,
    pub type_name: ConfigTypeName,
    pub params: MixinParams,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum MixinParams {
    #[default]
    None,
    Invalid,
    CostStamina(CostStaminaParams),
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CostStaminaParams {
    pub cost_stamina_delta: DynamicFloat,
    pub cost_stamina_ratio: DynamicFloat,
}

impl MixinParams {
    pub fn parse(kind: MixinKind, object: &Value) -> Self {
        match kind {
            MixinKind::CostStamina => typed(object).map_or(Self::Invalid, Self::CostStamina),
            MixinKind::Other => Self::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::binout::ability::key_hash;

    fn object(json: &str) -> Value {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn an_unknown_type_loads_as_other() {
        assert_eq!(ActionKind::from_type("ApplyModifier"), ActionKind::Other);
        assert_eq!(
            MixinKind::from_type("AttachToStateIDMixin"),
            MixinKind::Other
        );
        let params = ActionParams::parse(ActionKind::Other, &object(r#"{ "$type": "X" }"#));
        assert_eq!(params, ActionParams::None);
    }

    #[test]
    fn execute_gadget_lua_reads_its_two_params_and_defaults_the_absent_ones() {
        let kind = ActionKind::from_type("ExecuteGadgetLua");
        let full = r#"{ "$type": "ExecuteGadgetLua", "param1": 201, "param2": -3, "param3": 9 }"#;
        let expected = GadgetLuaParams {
            param1: 201,
            param2: -3,
        };
        assert_eq!(
            ActionParams::parse(kind, &object(full)),
            ActionParams::GadgetLua(expected)
        );
        let bare = ActionParams::parse(kind, &object(r#"{ "$type": "ExecuteGadgetLua" }"#));
        assert_eq!(bare, ActionParams::GadgetLua(GadgetLuaParams::default()));
    }

    #[test]
    fn action_kind_from_type_round_trips_every_server_kind() {
        for kind in ActionKind::SERVER {
            assert_eq!(ActionKind::from_type(kind.type_name()), kind);
        }
        assert_eq!(ActionKind::SERVER.len() + 1, ActionKind::COUNT);
        assert_eq!(
            MixinKind::from_type("CostStaminaMixin"),
            MixinKind::CostStamina
        );
    }

    #[test]
    fn heal_hp_params_accept_number_string_and_list() {
        let params = ActionParams::parse(
            ActionKind::HealHp,
            &object(
                r#"{ "$type": "HealHP", "amount": "Heal", "amountByTargetMaxHPRatio": 0.1,
                     "amountByCasterAttackRatio": [0.5, "Ratio", "MUL"],
                     "ignoreAbilityProperty": true }"#,
            ),
        );
        let ActionParams::HealHp(heal) = params else {
            panic!("{params:?}");
        };
        assert_eq!(heal.amount, DynamicFloat::Key(key_hash("Heal")));
        assert_eq!(heal.amount_by_target_max_hp_ratio, DynamicFloat::Const(0.1));
        assert!(matches!(
            heal.amount_by_caster_attack_ratio,
            DynamicFloat::Expr(_)
        ));
        assert!(heal.ignore_ability_property);
        assert_eq!(heal.heal_ratio, 1.0);
    }

    #[test]
    fn lose_hp_is_lethal_unless_it_says_otherwise() {
        let lethal = ActionParams::parse(
            ActionKind::LoseHp,
            &object(r#"{ "amount": 5, "amountByCasterAttackRatio": 0.5 }"#),
        );
        let ActionParams::LoseHp(lethal) = lethal else {
            panic!("{lethal:?}");
        };
        assert!(lethal.lethal);
        assert_eq!(
            lethal.amount_by_caster_attack_ratio,
            DynamicFloat::Const(0.5)
        );
        let spared = ActionParams::parse(ActionKind::LoseHp, &object(r#"{ "lethal": false }"#));
        assert!(matches!(spared, ActionParams::LoseHp(params) if !params.lethal));
    }

    #[test]
    fn kill_self_reads_its_delay_and_type() {
        let params = ActionParams::parse(
            ActionKind::KillSelf,
            &object(
                r#"{ "$type": "KillSelf", "duration": 1.5, "killSelfType": "Disappear",
                     "KKIEMHEJMHG": true }"#,
            ),
        );
        let expected = KillSelfParams {
            duration: 1.5,
            kill_self_type: KillSelfType::Disappear,
            ..KillSelfParams::default()
        };
        assert_eq!(params, ActionParams::KillSelf(expected));
        assert_eq!(KillSelfType::Disappear.code(), 2);
        let plain = ActionParams::parse(ActionKind::KillSelf, &object("{}"));
        assert_eq!(plain, ActionParams::KillSelf(KillSelfParams::default()));
    }

    #[test]
    fn kill_self_reads_its_config_id_array() {
        let params = ActionParams::parse(
            ActionKind::KillSelf,
            &object(
                r#"{ "$type": "KillSelf", "configIdArray": [80001024, 70290001],
                     "hideEntity": true, "doOffStage": true }"#,
            ),
        );
        let ActionParams::KillSelf(params) = params else {
            panic!("{params:?}");
        };
        assert_eq!(params.config_id_array, [80001024, 70290001]);
    }

    #[test]
    fn skill_start_ratios_default_to_one() {
        let params = ActionParams::parse(
            ActionKind::AvatarSkillStart,
            &object(r#"{ "skillID": 10024, "NKOFINBNOOK": 1.0 }"#),
        );
        let ActionParams::SkillStart(start) = params else {
            panic!("{params:?}");
        };
        assert_eq!(start.skill_id, 10024);
        assert_eq!(start.cost_stamina_ratio, DynamicFloat::Const(1.0));
    }

    #[test]
    fn generate_elem_ball_reads_its_material_energy_and_drop_type() {
        let params = ActionParams::parse(
            ActionKind::GenerateElemBall,
            &object(
                r#"{ "$type": "GenerateElemBall", "baseEnergy": 2.0, "configID": 2024,
                     "dropType": "ForceDrop", "ratio": 4.0, "born": {} }"#,
            ),
        );
        let ActionParams::ElemBall(ball) = params else {
            panic!("{params:?}");
        };
        assert_eq!(ball.config_id, ItemId(2024));
        assert_eq!(ball.base_energy, 2.0);
        assert_eq!(ball.ratio, DynamicFloat::Const(4.0));
        assert_eq!(ball.drop_type, DropElemBallType::ForceDrop);

        let plain = ActionParams::parse(ActionKind::GenerateElemBall, &object("{}"));
        let ActionParams::ElemBall(plain) = plain else {
            panic!("{plain:?}");
        };
        assert_eq!(plain.base_energy, 10.0);
        assert_eq!(plain.ratio, DynamicFloat::Const(1.0));
        assert_eq!(plain.drop_type, DropElemBallType::LevelControl);
    }

    #[test]
    fn a_server_kind_with_a_bad_field_is_invalid() {
        let params = ActionParams::parse(ActionKind::ReviveStamina, &object(r#"{ "value": {} }"#));
        assert_eq!(params, ActionParams::Invalid);
        let mixin = MixinParams::parse(
            MixinKind::CostStamina,
            &object(r#"{ "costStaminaDelta": [1, {}] }"#),
        );
        assert_eq!(mixin, MixinParams::Invalid);
    }

    #[test]
    fn the_revive_kinds_read_heal_hp_fields() {
        let params = ActionParams::parse(
            ActionKind::ReviveDeadAvatar,
            &object(
                r#"{ "$type": "ReviveDeadAvatar", "cdRatio": 1, "doOffStage": false,
                     "amountByTargetMaxHPRatio": 0.5, "skillID": 10355, "range": 40 }"#,
            ),
        );
        let ActionParams::HealHp(heal) = params else {
            panic!("{params:?}");
        };
        assert_eq!(heal.amount_by_target_max_hp_ratio, DynamicFloat::Const(0.5));
        assert_eq!(heal.heal_ratio, 1.0);
        assert_eq!(
            ActionKind::from_type("ReviveAvatar"),
            ActionKind::ReviveAvatar
        );
    }
}
