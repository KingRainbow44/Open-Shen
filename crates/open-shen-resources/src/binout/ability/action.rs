//! Typed ability actions and mixins for the kinds the server runs; every other kind keeps its name.

use std::sync::Arc;

use open_shen_types::{FightProp, ItemId};
use serde::Deserialize;
use serde_json::Value;
use tracing::debug;

use crate::binout::ability::attack::{
    AttackInfo, ClampDamageParams, ModifyDamageParams, attack_info, modify_damage,
};
use crate::binout::ability::dynamic::DynamicFloat;
use crate::binout::ability::predicate::{ActionTarget, ConfigPredicate};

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
    AttackByEnergy,
    AvatarSkillStart,
    ChangeGadgetState,
    DamageByAttackValue,
    DebugLog,
    DeductStamina,
    DropSubfield,
    EquipAffixStart,
    ExecuteGadgetLua,
    GenerateElemBall,
    GetFightProperty,
    GetTeamTotalMaxEnergyToOverrideMap,
    HealHp,
    KillSelf,
    LoseHp,
    ReduceHpDebts,
    ResetAbilitySpecial,
    ReviveAvatar,
    ReviveDeadAvatar,
    ReviveElemEnergy,
    ReviveStamina,
    ServerMonsterLog,
    SetCrashDamage,
    SetGlobalValueByTargetDistance,
    SetGlobalValueToOverrideMap,
    SetGlobalValueV2,
    SetOverrideMapValue,
    SetRandomOverrideMapValue,
    SetTeamFightPropertyToOverrideMapKey,
    TriggerAttackEvent,
    Other,
}

impl ActionKind {
    pub const COUNT: usize = Self::Other as usize + 1;

    pub const SERVER: [Self; 31] = [
        Self::AddHpDebts,
        Self::AttackByEnergy,
        Self::AvatarSkillStart,
        Self::ChangeGadgetState,
        Self::DamageByAttackValue,
        Self::DebugLog,
        Self::DeductStamina,
        Self::DropSubfield,
        Self::EquipAffixStart,
        Self::ExecuteGadgetLua,
        Self::GenerateElemBall,
        Self::GetFightProperty,
        Self::GetTeamTotalMaxEnergyToOverrideMap,
        Self::HealHp,
        Self::KillSelf,
        Self::LoseHp,
        Self::ReduceHpDebts,
        Self::ResetAbilitySpecial,
        Self::ReviveAvatar,
        Self::ReviveDeadAvatar,
        Self::ReviveElemEnergy,
        Self::ReviveStamina,
        Self::ServerMonsterLog,
        Self::SetCrashDamage,
        Self::SetGlobalValueByTargetDistance,
        Self::SetGlobalValueToOverrideMap,
        Self::SetGlobalValueV2,
        Self::SetOverrideMapValue,
        Self::SetRandomOverrideMapValue,
        Self::SetTeamFightPropertyToOverrideMapKey,
        Self::TriggerAttackEvent,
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
            Self::AttackByEnergy => "AttackByEnergy",
            Self::AvatarSkillStart => "AvatarSkillStart",
            Self::ChangeGadgetState => "ChangeGadgetState",
            Self::DamageByAttackValue => "DamageByAttackValue",
            Self::DebugLog => "DebugLog",
            Self::DeductStamina => "DeductStamina",
            Self::DropSubfield => "DropSubfield",
            Self::EquipAffixStart => "EquipAffixStart",
            Self::ExecuteGadgetLua => "ExecuteGadgetLua",
            Self::GenerateElemBall => "GenerateElemBall",
            Self::GetFightProperty => "GetFightProperty",
            Self::GetTeamTotalMaxEnergyToOverrideMap => "GetTeamTotalMaxEnergyToOverridemap",
            Self::HealHp => "HealHP",
            Self::KillSelf => "KillSelf",
            Self::LoseHp => "LoseHP",
            Self::ReduceHpDebts => "ReduceHPDebts",
            Self::ResetAbilitySpecial => "ResetAbilitySpecial",
            Self::ReviveAvatar => "ReviveAvatar",
            Self::ReviveDeadAvatar => "ReviveDeadAvatar",
            Self::ReviveElemEnergy => "ReviveElemEnergy",
            Self::ReviveStamina => "ReviveStamina",
            Self::ServerMonsterLog => "ServerMonsterLog",
            Self::SetCrashDamage => "SetCrashDamage",
            Self::SetGlobalValueByTargetDistance => "SetGlobalValueByTargetDistance",
            Self::SetGlobalValueToOverrideMap => "SetGlobalValueToOverrideMap",
            Self::SetGlobalValueV2 => "SetGlobalValueV2",
            Self::SetOverrideMapValue => "SetOverrideMapValue",
            Self::SetRandomOverrideMapValue => "SetRandomOverrideMapValue",
            Self::SetTeamFightPropertyToOverrideMapKey => "SetTeamFightPropertyToOverrideMapKey",
            Self::TriggerAttackEvent => "TriggerAttackEvent",
            Self::Other => "Other",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConfigAction {
    pub kind: ActionKind,
    pub type_name: ConfigTypeName,
    /// Official never reads it: an invoke runs on its head target.
    pub target: ActionTarget,
    pub predicates: Vec<ConfigPredicate>,
    pub params: ActionParams,
}

/// `Invalid` keeps a server kind whose fields did not parse, so its executor can refuse it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ActionParams {
    #[default]
    None,
    Invalid,
    /// `HealHP`, and `ReviveAvatar`, which derives from it.
    HealHp(Box<HealHpParams>),
    ReviveDead(Box<ReviveDeadParams>),
    LoseHp(Box<LoseHpParams>),
    SkillStart(SkillStartParams),
    /// `value` of `ReviveElemEnergy`, `ReviveStamina` and `DeductStamina`.
    Value(DynamicFloat),
    SetOverrideMapValue(Box<SetOverrideMapValueParams>),
    GadgetState(GadgetStateParams),
    GadgetLua(GadgetLuaParams),
    Subfield(SubfieldParams),
    HpDebts(HpDebtsParams),
    ElemBall(ElemBallParams),
    KillSelf(KillSelfParams),
    GlobalValueToOverrideMap(Box<GlobalValueToOverrideMapParams>),
    RandomOverrideMapValue(Box<RandomOverrideMapValueParams>),
    TargetDistance(TargetDistanceParams),
    TeamMaxEnergy(TeamMaxEnergyParams),
    TeamFightProperty(Box<TeamFightPropertyParams>),
    ResetAbilitySpecial(ResetAbilitySpecialParams),
    CrashDamage(CrashDamageParams),
    FightProperty(FightPropertyParams),
    GlobalValueV2(GlobalValueV2Params),
    AttackByEnergy(Box<AttackByEnergyParams>),
    AffixStart(AffixStartParams),
    /// `DamageByAttackValue` and `TriggerAttackEvent`: the attack a hit naming the site deals.
    Attack(Box<AttackInfo>),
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
    #[serde(alias = "AMAHJLOKEIE")]
    pub heal_tag: String,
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
            heal_tag: String::new(),
        }
    }
}

/// `ReviveDeadAvatar`; `skillID` and `cdRatio` wait for skill cooldowns and are not read.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReviveDeadParams {
    #[serde(flatten)]
    pub heal: HealHpParams,
    pub is_revive_other_player_avatar: bool,
    pub range: f32,
}

impl Default for ReviveDeadParams {
    fn default() -> Self {
        Self {
            heal: HealHpParams::default(),
            is_revive_other_player_avatar: false,
            range: 50.0,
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

/// `DropSubfield`; the name keys the entity's row in 017's `SubfieldDrops`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubfieldParams {
    pub subfield_name: String,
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

/// Unread: `hideEntity`, `doOffStage` (official), `configIdArray` (7.2 client), hidden `banDrop`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KillSelfParams {
    pub duration: f32,
    pub kill_self_type: KillSelfType,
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

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GlobalValueToOverrideMapParams {
    pub global_value_key: String,
    pub override_map_key: String,
    /// Reads the global value of the target's top owner instead of the target.
    pub is_from_owner: bool,
    pub ability_formula: AbilityFormula,
}

/// Official `AbilityFormula`, applied to a value before it is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum AbilityFormula {
    #[default]
    None,
    DummyThrowSpeed,
}

/// 7.2's `roundType` is not here: official `setRandomOverrideMapValueHandler` never reads it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RandomOverrideMapValueParams {
    pub override_map_key: String,
    pub value_range_min: f32,
    pub value_range_max: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TargetDistanceParams {
    pub key: String,
    #[serde(rename = "isXZ")]
    pub is_xz: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamMaxEnergyParams {
    pub override_map_key: String,
    pub team_type: TeamType,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum TeamType {
    /// The player's own avatars in the scene team.
    #[default]
    CurTeam,
    /// Every avatar in the scene team, co-op guests included.
    BigTeam,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamFightPropertyParams {
    pub override_map_key: String,
    pub fight_property: FightProp,
    #[serde(rename = "type")]
    pub pick: TeamPropPick,
    pub use_limit_range: bool,
    pub min_value: DynamicFloat,
    pub max_value: DynamicFloat,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum TeamPropPick {
    #[default]
    Max,
    Min,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ResetAbilitySpecialParams {
    pub key_name: String,
    pub value_name: String,
}

/// `SetCrashDamage`: `key` takes the damage, `key_0` to `key_2` the hit position.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct CrashDamageParams {
    pub key: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FightPropertyParams {
    pub fight_prop: FightProp,
    pub global_value_key: String,
    #[serde(rename = "fightPropSourceTarget")]
    pub source: FightPropSource,
}

/// Whose prop `GetFightProperty` reads, official `Self` when absent; written under the target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum FightPropSource {
    #[default]
    #[serde(rename = "Self")]
    Self_,
    Target,
    Caster,
    CasterOriginOwner,
    /// `OriginOwner`, `SelfAttackTarget`, `CurLocalAvatar`, `AllPlayerAvatars` in 7.2.
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GlobalValueV2Params {
    pub key: String,
    pub value: DynamicFloat,
    pub use_limit_range: bool,
    pub min_value: DynamicFloat,
    pub max_value: DynamicFloat,
    pub random_in_range: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AttackByEnergyParams {
    pub energy: DynamicFloat,
    pub over_damage_ratio: f32,
    #[serde(rename = "overDamageMaxHPRatio")]
    pub over_damage_max_hp_ratio: f32,
}

/// 3.4 spells the cooldown `CD`, 7.2 `cd`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AffixStartParams {
    #[serde(rename = "equipAffixDataID")]
    pub equip_affix_data_id: u32,
    #[serde(alias = "CD")]
    pub cd: DynamicFloat,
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
            ActionKind::HealHp | ActionKind::ReviveAvatar => {
                typed(object).map(|params| Self::HealHp(Box::new(params)))
            }
            ActionKind::ReviveDeadAvatar => {
                typed(object).map(|params| Self::ReviveDead(Box::new(params)))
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
            ActionKind::DropSubfield => typed(object).map(Self::Subfield),
            ActionKind::AddHpDebts | ActionKind::ReduceHpDebts => typed(object).map(Self::HpDebts),
            ActionKind::GenerateElemBall => typed(object).map(Self::ElemBall),
            ActionKind::KillSelf => typed(object).map(Self::KillSelf),
            ActionKind::SetGlobalValueToOverrideMap => {
                typed(object).map(|params| Self::GlobalValueToOverrideMap(Box::new(params)))
            }
            ActionKind::SetRandomOverrideMapValue => {
                typed(object).map(|params| Self::RandomOverrideMapValue(Box::new(params)))
            }
            ActionKind::SetGlobalValueByTargetDistance => typed(object).map(Self::TargetDistance),
            ActionKind::GetTeamTotalMaxEnergyToOverrideMap => {
                typed(object).map(Self::TeamMaxEnergy)
            }
            ActionKind::SetTeamFightPropertyToOverrideMapKey => {
                typed(object).map(|params| Self::TeamFightProperty(Box::new(params)))
            }
            ActionKind::ResetAbilitySpecial => typed(object).map(Self::ResetAbilitySpecial),
            ActionKind::SetCrashDamage => typed(object).map(Self::CrashDamage),
            ActionKind::GetFightProperty => typed(object).map(Self::FightProperty),
            ActionKind::SetGlobalValueV2 => typed(object).map(Self::GlobalValueV2),
            ActionKind::AttackByEnergy => {
                typed(object).map(|params| Self::AttackByEnergy(Box::new(params)))
            }
            ActionKind::EquipAffixStart => typed(object).map(Self::AffixStart),
            ActionKind::DamageByAttackValue | ActionKind::TriggerAttackEvent => {
                let nested = kind == ActionKind::TriggerAttackEvent;
                attack_info(object, nested).map(|info| Self::Attack(Box::new(info)))
            }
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
    AvatarCombat,
    AvatarSteerByCamera,
    ClampDamageReceived,
    CostStamina,
    Debug,
    ElementShield,
    EliteShield,
    GlobalMainShield,
    GlobalSubShield,
    LimitHpDebtsByTag,
    ModifyBeHitDamage,
    ModifyDamage,
    ModifyDamageCount,
    MonsterDefend,
    ReviveElemEnergy,
    ShieldBar,
    SwitchHealToHpDebts,
    Other,
}

impl MixinKind {
    pub const COUNT: usize = Self::Other as usize + 1;

    pub const SERVER: [Self; 17] = [
        Self::AvatarCombat,
        Self::AvatarSteerByCamera,
        Self::ClampDamageReceived,
        Self::CostStamina,
        Self::Debug,
        Self::ElementShield,
        Self::EliteShield,
        Self::GlobalMainShield,
        Self::GlobalSubShield,
        Self::LimitHpDebtsByTag,
        Self::ModifyBeHitDamage,
        Self::ModifyDamage,
        Self::ModifyDamageCount,
        Self::MonsterDefend,
        Self::ReviveElemEnergy,
        Self::ShieldBar,
        Self::SwitchHealToHpDebts,
    ];

    pub fn from_type(name: &str) -> Self {
        Self::SERVER
            .into_iter()
            .find(|kind| kind.type_name() == name)
            .unwrap_or(Self::Other)
    }

    pub const fn type_name(self) -> &'static str {
        match self {
            Self::AvatarCombat => "AvatarCombatMixin",
            Self::AvatarSteerByCamera => "AvatarSteerByCameraMixin",
            Self::ClampDamageReceived => "ClampDamageReceivedMixin",
            Self::CostStamina => "CostStaminaMixin",
            Self::Debug => "DebugMixin",
            Self::ElementShield => "ElementShieldMixin",
            Self::EliteShield => "EliteShieldMixin",
            Self::GlobalMainShield => "GlobalMainShieldMixin",
            Self::GlobalSubShield => "GlobalSubShieldMixin",
            Self::LimitHpDebtsByTag => "LimitHpDebtsByTagMixin",
            Self::ModifyBeHitDamage => "ModifyBeHitDamageMixin",
            Self::ModifyDamage => "ModifyDamageMixin",
            Self::ModifyDamageCount => "ModifyDamageCountMixin",
            Self::MonsterDefend => "MonsterDefendMixin",
            Self::ReviveElemEnergy => "ReviveElemEnergyMixin",
            Self::ShieldBar => "ShieldBarMixin",
            Self::SwitchHealToHpDebts => "SwitchHealToHPDebtsMixin",
            Self::Other => "Other",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConfigMixin {
    pub kind: MixinKind,
    pub type_name: ConfigTypeName,
    pub predicates: Vec<ConfigPredicate>,
    pub params: MixinParams,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum MixinParams {
    #[default]
    None,
    Invalid,
    CostStamina(CostStaminaParams),
    ReviveElemEnergy(ReviveElemEnergyParams),
    /// `EliteShieldMixin` and `GlobalMainShieldMixin`.
    Shield(Box<ShieldParams>),
    Steer(SteerParams),
    LimitHpDebts(LimitHpDebtsParams),
    SwitchHeal(SwitchHealParams),
    /// `ModifyDamageMixin` and `ModifyBeHitDamageMixin`.
    ModifyDamage(Box<ModifyDamageParams>),
    ClampDamage(ClampDamageParams),
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CostStaminaParams {
    pub cost_stamina_delta: DynamicFloat,
    pub cost_stamina_ratio: DynamicFloat,
}

/// `period` and `type` are not read: official adds once per client invoke.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReviveElemEnergyParams {
    pub base_energy: DynamicFloat,
    pub ratio: DynamicFloat,
}

impl Default for ReviveElemEnergyParams {
    fn default() -> Self {
        Self {
            base_energy: DynamicFloat::default(),
            ratio: DynamicFloat::Const(1.0),
        }
    }
}

/// The shield's start value: `shieldHPRatio` of a max HP, plus `shieldHP`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShieldParams {
    #[serde(rename = "shieldHP")]
    pub shield_hp: DynamicFloat,
    #[serde(rename = "shieldHPRatio")]
    pub shield_hp_ratio: DynamicFloat,
    pub infinite_shield: bool,
    pub cost_shield_ratio_name: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SteerParams {
    pub can_revive_stamina: bool,
}

/// 7.2 obfuscates both keys, so a 7.2 config reads `None` and an empty list.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LimitHpDebtsParams {
    pub max_hp_debt_ratio: Option<DynamicFloat>,
    pub hp_debt_tags: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct SwitchHealParams {
    pub ratio: DynamicFloat,
}

impl MixinParams {
    pub fn parse(kind: MixinKind, object: &Value) -> Self {
        let parsed = match kind {
            MixinKind::CostStamina => typed(object).map(Self::CostStamina),
            MixinKind::ReviveElemEnergy => typed(object).map(Self::ReviveElemEnergy),
            MixinKind::EliteShield | MixinKind::GlobalMainShield => {
                typed(object).map(|params| Self::Shield(Box::new(params)))
            }
            MixinKind::AvatarSteerByCamera => typed(object).map(Self::Steer),
            MixinKind::LimitHpDebtsByTag => typed(object).map(Self::LimitHpDebts),
            MixinKind::SwitchHealToHpDebts => typed(object).map(Self::SwitchHeal),
            MixinKind::ModifyDamage | MixinKind::ModifyBeHitDamage => {
                modify_damage(object).map(|params| Self::ModifyDamage(Box::new(params)))
            }
            MixinKind::ClampDamageReceived => typed(object).map(Self::ClampDamage),
            MixinKind::AvatarCombat
            | MixinKind::Debug
            | MixinKind::ElementShield
            | MixinKind::GlobalSubShield
            | MixinKind::ModifyDamageCount
            | MixinKind::MonsterDefend
            | MixinKind::ShieldBar
            | MixinKind::Other => return Self::None,
        };
        parsed.unwrap_or(Self::Invalid)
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
    fn drop_subfield_reads_its_7_2_subfield_name() {
        let params = ActionParams::parse(
            ActionKind::from_type("DropSubfield"),
            &object(
                r#"{ "$type": "DropSubfield", "DLFGAICLABA": true, "doOffStage": true,
                     "subfieldName": "ElementBall", "target": "Self" }"#,
            ),
        );
        let expected = SubfieldParams {
            subfield_name: "ElementBall".into(),
        };
        assert_eq!(params, ActionParams::Subfield(expected));
    }

    #[test]
    fn action_kind_from_type_round_trips_every_server_kind() {
        for kind in ActionKind::SERVER {
            assert_eq!(ActionKind::from_type(kind.type_name()), kind);
        }
        assert_eq!(ActionKind::SERVER.len() + 1, ActionKind::COUNT);
        for kind in MixinKind::SERVER {
            assert_eq!(MixinKind::from_type(kind.type_name()), kind);
        }
        assert_eq!(MixinKind::SERVER.len() + 1, MixinKind::COUNT);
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
        };
        assert_eq!(params, ActionParams::KillSelf(expected));
        assert_eq!(KillSelfType::Disappear.code(), 2);
        let plain = ActionParams::parse(ActionKind::KillSelf, &object("{}"));
        assert_eq!(plain, ActionParams::KillSelf(KillSelfParams::default()));
    }

    #[test]
    fn kill_self_reads_none_of_its_7_2_display_and_preload_fields() {
        let params = ActionParams::parse(
            ActionKind::KillSelf,
            &object(
                r#"{ "$type": "KillSelf", "configIdArray": [80001024, 70290001],
                     "hideEntity": true, "doOffStage": true, "duration": 0.5 }"#,
            ),
        );
        let expected = KillSelfParams {
            duration: 0.5,
            ..KillSelfParams::default()
        };
        assert_eq!(params, ActionParams::KillSelf(expected));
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
    fn the_value_actions_read_their_keys_and_ranges() {
        let parse = |name: &str, json: &str| {
            ActionParams::parse(ActionKind::from_type(name), &object(json))
        };

        let to_override = parse(
            "SetGlobalValueToOverrideMap",
            r#"{ "abilityName": "", "globalValueKey": "_Throw", "overrideMapKey": "Speed",
                 "isFromOwner": true, "abilityFormula": "DummyThrowSpeed" }"#,
        );
        let expected = GlobalValueToOverrideMapParams {
            global_value_key: "_Throw".to_owned(),
            override_map_key: "Speed".to_owned(),
            is_from_owner: true,
            ability_formula: AbilityFormula::DummyThrowSpeed,
        };
        assert_eq!(
            to_override,
            ActionParams::GlobalValueToOverrideMap(Box::new(expected))
        );
        let random = parse(
            "SetRandomOverrideMapValue",
            r#"{ "overrideMapKey": "Element", "roundType": "Ceil", "valueRangeMax": 5.0,
                 "valueRangeMin": 0.9 }"#,
        );
        let expected = RandomOverrideMapValueParams {
            override_map_key: "Element".to_owned(),
            value_range_min: 0.9,
            value_range_max: 5.0,
        };
        assert_eq!(
            random,
            ActionParams::RandomOverrideMapValue(Box::new(expected))
        );
        let distance = parse(
            "SetGlobalValueByTargetDistance",
            r#"{ "PHKMBDIIDLF": "", "key": "_Rush", "isXZ": true }"#,
        );
        let expected = TargetDistanceParams {
            key: "_Rush".to_owned(),
            is_xz: true,
        };
        assert_eq!(distance, ActionParams::TargetDistance(expected));
        let energy = parse(
            "GetTeamTotalMaxEnergyToOverridemap",
            r#"{ "overrideMapKey": "TeamEnergy", "teamType": "BigTeam" }"#,
        );
        let expected = TeamMaxEnergyParams {
            override_map_key: "TeamEnergy".to_owned(),
            team_type: TeamType::BigTeam,
        };
        assert_eq!(energy, ActionParams::TeamMaxEnergy(expected));
        let team = parse(
            "SetTeamFightPropertyToOverrideMapKey",
            r#"{ "fightProperty": "FIGHT_PROP_NONEXTRA_ELEMENT_MASTERY",
                 "overrideMapKey": "Team_Max_Mastery" }"#,
        );
        let ActionParams::TeamFightProperty(team) = team else {
            panic!("{team:?}");
        };
        assert_eq!(team.fight_property, FightProp::NonextraElementMastery);
        assert_eq!(team.pick, TeamPropPick::Max);
        assert!(!team.use_limit_range);
        let reset = parse(
            "ResetAbilitySpecial",
            r#"{ "keyName": "Out", "valueName": "Base" }"#,
        );
        let expected = ResetAbilitySpecialParams {
            key_name: "Out".to_owned(),
            value_name: "Base".to_owned(),
        };
        assert_eq!(reset, ActionParams::ResetAbilitySpecial(expected));
        let crash = parse("SetCrashDamage", r#"{ "key": "CrashDamageParam" }"#);
        let expected = CrashDamageParams {
            key: "CrashDamageParam".to_owned(),
        };
        assert_eq!(crash, ActionParams::CrashDamage(expected));
        let fight = parse(
            "GetFightProperty",
            r#"{ "fightProp": "FIGHT_PROP_MAX_HP", "globalValueKey": "_MaxHp",
                 "fightPropSourceTarget": "Caster" }"#,
        );
        let expected = FightPropertyParams {
            fight_prop: FightProp::MaxHp,
            global_value_key: "_MaxHp".to_owned(),
            source: FightPropSource::Caster,
        };
        assert_eq!(fight, ActionParams::FightProperty(expected));
        let other = parse(
            "GetFightProperty",
            r#"{ "fightProp": "FIGHT_PROP_MAX_HP", "fightPropSourceTarget": "SelfAttackTarget" }"#,
        );
        let ActionParams::FightProperty(other) = other else {
            panic!("{other:?}");
        };
        assert_eq!(other.source, FightPropSource::Other);
        for json in [
            r#"{ "fightProp": "FIGHT_PROP_MAX_HP" }"#,
            r#"{ "fightProp": "FIGHT_PROP_MAX_HP", "fightPropSourceTarget": "Self" }"#,
        ] {
            let ActionParams::FightProperty(own) = parse("GetFightProperty", json) else {
                panic!("{json}");
            };
            assert_eq!(own.source, FightPropSource::Self_);
        }
        let set = parse(
            "SetGlobalValueV2",
            r#"{ "key": "_Phase", "value": [1.0, "Step", "ADD"], "maxValue": 3.4,
                 "minValue": -0.4, "useLimitRange": true, "randomInRange": true }"#,
        );
        let ActionParams::GlobalValueV2(set) = set else {
            panic!("{set:?}");
        };
        assert_eq!(set.key, "_Phase");
        assert!(matches!(set.value, DynamicFloat::Expr(_)));
        assert!(set.use_limit_range && set.random_in_range);
        assert_eq!(set.min_value, DynamicFloat::Const(-0.4));
        assert_eq!(set.max_value, DynamicFloat::Const(3.4));
    }

    #[test]
    fn attack_by_energy_reads_its_energy_and_over_damage_ratios() {
        let params = ActionParams::parse(
            ActionKind::AttackByEnergy,
            &object(
                r#"{ "$type": "AttackByEnergy", "energy": 30.0, "overDamageMaxHPRatio": 0.17,
                     "overDamageRatio": 20.0, "target": "Target" }"#,
            ),
        );
        let expected = AttackByEnergyParams {
            energy: DynamicFloat::Const(30.0),
            over_damage_ratio: 20.0,
            over_damage_max_hp_ratio: 0.17,
        };
        assert_eq!(params, ActionParams::AttackByEnergy(Box::new(expected)));
    }

    #[test]
    fn equip_affix_start_reads_its_affix_and_cd() {
        let parse = |json| ActionParams::parse(ActionKind::EquipAffixStart, &object(json));
        let expected = |cd| {
            ActionParams::AffixStart(AffixStartParams {
                equip_affix_data_id: 115401,
                cd,
            })
        };

        let keyed = parse(r#"{ "cd": "CDTime", "equipAffixDataID": 115401 }"#);
        let official = parse(r#"{ "CD": 10.0, "equipAffixDataID": 115401 }"#);

        assert_eq!(keyed, expected(DynamicFloat::Key(key_hash("CDTime"))));
        assert_eq!(official, expected(DynamicFloat::Const(10.0)));
    }

    #[test]
    fn the_s1_mixins_read_their_params() {
        let parse = |json: &str| {
            let object = object(json);
            let kind = MixinKind::from_type(object["$type"].as_str().unwrap());
            MixinParams::parse(kind, &object)
        };

        let revive = parse(
            r#"{ "$type": "ReviveElemEnergyMixin", "baseEnergy": 1.0,
                                "period": 10.0, "ratio": "Barbara_Ratio" }"#,
        );
        let expected = ReviveElemEnergyParams {
            base_energy: DynamicFloat::Const(1.0),
            ratio: DynamicFloat::Key(key_hash("Barbara_Ratio")),
        };
        assert_eq!(revive, MixinParams::ReviveElemEnergy(expected));
        let bare = parse(r#"{ "$type": "ReviveElemEnergyMixin" }"#);
        assert_eq!(
            bare,
            MixinParams::ReviveElemEnergy(ReviveElemEnergyParams::default())
        );
        let shield = parse(
            r#"{ "$type": "EliteShieldMixin", "costShieldRatioName": "Cost", "shieldAngle": 360.0,
                 "shieldHP": "Shield_HP_Delta", "shieldHPRatio": 0.5, "infiniteShield": true }"#,
        );
        let expected = ShieldParams {
            shield_hp: DynamicFloat::Key(key_hash("Shield_HP_Delta")),
            shield_hp_ratio: DynamicFloat::Const(0.5),
            infinite_shield: true,
            cost_shield_ratio_name: "Cost".to_owned(),
        };
        assert_eq!(shield, MixinParams::Shield(Box::new(expected)));
        let main = parse(r#"{ "$type": "GlobalMainShieldMixin", "shieldOwner": "X" }"#);
        assert_eq!(main, MixinParams::Shield(Box::default()));
        let steer = parse(r#"{ "$type": "AvatarSteerByCameraMixin", "canReviveStamina": true }"#);
        assert_eq!(
            steer,
            MixinParams::Steer(SteerParams {
                can_revive_stamina: true
            })
        );
        let limit = parse(
            r#"{ "$type": "LimitHpDebtsByTagMixin", "GLMIOJMEJMA": ["Mark"],
                 "LEKFLPFPKLC": "Max_Ratio" }"#,
        );
        assert_eq!(
            limit,
            MixinParams::LimitHpDebts(LimitHpDebtsParams::default())
        );
        let named = parse(
            r#"{ "$type": "LimitHpDebtsByTagMixin", "hpDebtTags": ["Mark"], "maxHpDebtRatio": 0.5 }"#,
        );
        let expected = LimitHpDebtsParams {
            max_hp_debt_ratio: Some(DynamicFloat::Const(0.5)),
            hp_debt_tags: vec!["Mark".to_owned()],
        };
        assert_eq!(named, MixinParams::LimitHpDebts(expected));
        let switch = parse(
            r#"{ "$type": "SwitchHealToHPDebtsMixin", "CNJHPKGJDFF": 2.0,
                                "ratio": "Final" }"#,
        );
        let expected = SwitchHealParams {
            ratio: DynamicFloat::Key(key_hash("Final")),
        };
        assert_eq!(switch, MixinParams::SwitchHeal(expected));
        for name in [
            "AvatarCombatMixin",
            "DebugMixin",
            "ElementShieldMixin",
            "ShieldBarMixin",
        ] {
            assert_eq!(
                parse(&format!(r#"{{ "$type": "{name}" }}"#)),
                MixinParams::None
            );
        }
    }

    #[test]
    fn the_revive_kinds_read_heal_hp_fields() {
        let params = ActionParams::parse(
            ActionKind::ReviveDeadAvatar,
            &object(
                r#"{ "$type": "ReviveDeadAvatar", "cdRatio": 1, "doOffStage": false,
                     "amountByTargetMaxHPRatio": 0.5, "skillID": 10355, "range": 40,
                     "isReviveOtherPlayerAvatar": true }"#,
            ),
        );
        let ActionParams::ReviveDead(revive) = params else {
            panic!("{params:?}");
        };
        assert_eq!(
            revive.heal.amount_by_target_max_hp_ratio,
            DynamicFloat::Const(0.5)
        );
        assert_eq!(revive.heal.heal_ratio, 1.0);
        assert!(revive.is_revive_other_player_avatar);
        assert_eq!(revive.range, 40.0);
        let plain = ActionParams::parse(ActionKind::ReviveDeadAvatar, &object("{}"));
        let ActionParams::ReviveDead(plain) = plain else {
            panic!("{plain:?}");
        };
        assert!(!plain.is_revive_other_player_avatar);
        assert_eq!(plain.range, 50.0);
        let revive = ActionParams::parse(ActionKind::ReviveAvatar, &object("{}"));
        assert!(matches!(revive, ActionParams::HealHp(_)));
    }

    #[test]
    fn heal_hp_reads_its_7_2_heal_tag() {
        let named = r#"{ "$type": "HealHP", "healTag": "Clorinde_ElementalArt_Heal" }"#;
        let hidden = r#"{ "$type": "HealHP", "AMAHJLOKEIE": "Clorinde_ElementalArt_Heal" }"#;
        for json in [named, hidden] {
            let params = ActionParams::parse(ActionKind::HealHp, &object(json));
            let ActionParams::HealHp(heal) = params else {
                panic!("{params:?}");
            };
            assert_eq!(heal.heal_tag, "Clorinde_ElementalArt_Heal");
        }
    }
}
