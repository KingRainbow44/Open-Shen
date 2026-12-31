//! Typed ability actions and mixins. A kind the server does not run keeps its name.

use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_types::{FightProp, GadgetId, ItemId, MonsterId, QuestId, SkillDepotId};
use serde::Deserialize;
use serde::de::Deserializer;
use serde_json::Value;
use tracing::debug;

use crate::binout::ability::attack::{
    AttackInfo, ClampDamageParams, ModifyDamageParams, attack_info, attack_target_map,
    modify_damage,
};
use crate::binout::ability::dynamic::DynamicFloat;
use crate::binout::ability::predicate::{ActionTarget, ConfigPredicate};
use crate::binout::ability::{AbilityState, ability_states};

/// Interned `$type`, kept for logs and for kinds the enums do not name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConfigTypeName(pub Arc<str>);

impl std::fmt::Display for ConfigTypeName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// One variant per action kind the server runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActionKind {
    AddClimateMeter,
    AddHpDebts,
    AddRegionalPlayVarValue,
    AddServerBuff,
    AttachAbilityStateResistance,
    AttackByEnergy,
    AvatarShareCdSkillStart,
    AvatarSkillStart,
    CallPlayerSnezhnayaTrain,
    CaptureAnimalByAvatar,
    ChangeAvatarByQuest,
    ChangeEnviroWeather,
    ChangeGadgetState,
    ChangeMagnetPower,
    ChangePhlogiston,
    ChangeTag,
    ClearShareCd,
    CopyGlobalValue,
    CreateGadget,
    CreateMovingPlatform,
    DamageByAttackValue,
    DebugLog,
    DeductStamina,
    DropSubfield,
    EquipAffixStart,
    ExecuteGadgetLua,
    ForceCancelAbsorbThrow,
    ForceCancelAbsorbThrowGadget,
    ForceCancelTeamAbsorbThrow,
    GadgetReborn,
    GenerateElemBall,
    GetFightProperty,
    GetTeamTotalMaxEnergyToOverrideMap,
    HealHp,
    KillSelf,
    KillServerGadget,
    KillTrueIceGadget,
    LevelBankAddStuff,
    LevelBankClearZone,
    LevelBankRemoveStuff,
    LoseHp,
    ManipulateDiveStamina,
    ModifyAvatarSkillCd,
    ReduceHpDebts,
    RefreshCycleDropSubfield,
    RemoveServerBuff,
    RequestEscoffierFood,
    ResetAbilitySpecial,
    ResetClimateMeter,
    ReviveAvatar,
    ReviveDeadAvatar,
    ReviveElemEnergy,
    ReviveStamina,
    ServerLuaCall,
    ServerLuaTriggerEvent,
    ServerMonsterLog,
    SetCrashDamage,
    SetCrystalShieldHpToOverrideMap,
    SetGlobalValueByTargetDistance,
    SetGlobalValueToOverrideMap,
    SetGlobalValueV2,
    SetLunarisLevel,
    SetOvergrowDamgeToGlobalValue,
    SetOverrideMapValue,
    SetRandomOverrideMapValue,
    SetRegionalPlayVarValue,
    SetSystemValueToOverrideMap,
    SetTeamFightPropertyToOverrideMapKey,
    SpectacleBuildRecreateGadget,
    Summon,
    SwitchTrialPlayerElement,
    TriggerAttackEvent,
    TriggerAttackTargetMapEvent,
    TriggerCreateGadgetToEquipPart,
    TriggerDropEquipParts,
    TriggerSingleMagnet,
    TriggerThrowEquipPart,
    UseItem,
    Other,
}

impl ActionKind {
    pub const COUNT: usize = Self::Other as usize + 1;

    pub const SERVER: [Self; 78] = [
        Self::AddClimateMeter,
        Self::AddHpDebts,
        Self::AddRegionalPlayVarValue,
        Self::AddServerBuff,
        Self::AttachAbilityStateResistance,
        Self::AttackByEnergy,
        Self::AvatarShareCdSkillStart,
        Self::AvatarSkillStart,
        Self::CallPlayerSnezhnayaTrain,
        Self::CaptureAnimalByAvatar,
        Self::ChangeAvatarByQuest,
        Self::ChangeEnviroWeather,
        Self::ChangeGadgetState,
        Self::ChangeMagnetPower,
        Self::ChangePhlogiston,
        Self::ChangeTag,
        Self::ClearShareCd,
        Self::CopyGlobalValue,
        Self::CreateGadget,
        Self::CreateMovingPlatform,
        Self::DamageByAttackValue,
        Self::DebugLog,
        Self::DeductStamina,
        Self::DropSubfield,
        Self::EquipAffixStart,
        Self::ExecuteGadgetLua,
        Self::ForceCancelAbsorbThrow,
        Self::ForceCancelAbsorbThrowGadget,
        Self::ForceCancelTeamAbsorbThrow,
        Self::GadgetReborn,
        Self::GenerateElemBall,
        Self::GetFightProperty,
        Self::GetTeamTotalMaxEnergyToOverrideMap,
        Self::HealHp,
        Self::KillSelf,
        Self::KillServerGadget,
        Self::KillTrueIceGadget,
        Self::LevelBankAddStuff,
        Self::LevelBankClearZone,
        Self::LevelBankRemoveStuff,
        Self::LoseHp,
        Self::ManipulateDiveStamina,
        Self::ModifyAvatarSkillCd,
        Self::ReduceHpDebts,
        Self::RefreshCycleDropSubfield,
        Self::RemoveServerBuff,
        Self::RequestEscoffierFood,
        Self::ResetAbilitySpecial,
        Self::ResetClimateMeter,
        Self::ReviveAvatar,
        Self::ReviveDeadAvatar,
        Self::ReviveElemEnergy,
        Self::ReviveStamina,
        Self::ServerLuaCall,
        Self::ServerLuaTriggerEvent,
        Self::ServerMonsterLog,
        Self::SetCrashDamage,
        Self::SetCrystalShieldHpToOverrideMap,
        Self::SetGlobalValueByTargetDistance,
        Self::SetGlobalValueToOverrideMap,
        Self::SetGlobalValueV2,
        Self::SetLunarisLevel,
        Self::SetOvergrowDamgeToGlobalValue,
        Self::SetOverrideMapValue,
        Self::SetRandomOverrideMapValue,
        Self::SetRegionalPlayVarValue,
        Self::SetSystemValueToOverrideMap,
        Self::SetTeamFightPropertyToOverrideMapKey,
        Self::SpectacleBuildRecreateGadget,
        Self::Summon,
        Self::SwitchTrialPlayerElement,
        Self::TriggerAttackEvent,
        Self::TriggerAttackTargetMapEvent,
        Self::TriggerCreateGadgetToEquipPart,
        Self::TriggerDropEquipParts,
        Self::TriggerSingleMagnet,
        Self::TriggerThrowEquipPart,
        Self::UseItem,
    ];

    pub fn from_type(name: &str) -> Self {
        Self::SERVER
            .into_iter()
            .find(|kind| kind.type_name() == name)
            .unwrap_or(Self::Other)
    }

    pub const fn type_name(self) -> &'static str {
        match self {
            Self::AddClimateMeter => "AddClimateMeter",
            Self::AddHpDebts => "AddHPDebts",
            Self::AddRegionalPlayVarValue => "AddRegionalPlayVarValue",
            Self::AddServerBuff => "AddServerBuff",
            Self::AttachAbilityStateResistance => "AttachAbilityStateResistance",
            Self::AttackByEnergy => "AttackByEnergy",
            Self::AvatarShareCdSkillStart => "AvatarShareCDSkillStart",
            Self::AvatarSkillStart => "AvatarSkillStart",
            Self::CallPlayerSnezhnayaTrain => "CallPlayerSnezhnayaTrain",
            Self::CaptureAnimalByAvatar => "CaptureAnimalByAvatar",
            Self::ChangeAvatarByQuest => "ChangeAvatarByQuest",
            Self::ChangeEnviroWeather => "ChangeEnviroWeather",
            Self::ChangeGadgetState => "ChangeGadgetState",
            Self::ChangeMagnetPower => "ChangeMagnetPower",
            Self::ChangePhlogiston => "ChangePhlogiston",
            Self::ChangeTag => "ChangeTag",
            Self::ClearShareCd => "ClearShareCD",
            Self::CopyGlobalValue => "CopyGlobalValue",
            Self::CreateGadget => "CreateGadget",
            Self::CreateMovingPlatform => "CreateMovingPlatform",
            Self::DamageByAttackValue => "DamageByAttackValue",
            Self::DebugLog => "DebugLog",
            Self::DeductStamina => "DeductStamina",
            Self::DropSubfield => "DropSubfield",
            Self::EquipAffixStart => "EquipAffixStart",
            Self::ExecuteGadgetLua => "ExecuteGadgetLua",
            Self::ForceCancelAbsorbThrow => "ForceCancelAbsorbThrow",
            Self::ForceCancelAbsorbThrowGadget => "ForceCancelAbsorbThrowGadget",
            Self::ForceCancelTeamAbsorbThrow => "ForceCancelTeamAbsorbThrow",
            Self::GadgetReborn => "GadgetReborn",
            Self::GenerateElemBall => "GenerateElemBall",
            Self::GetFightProperty => "GetFightProperty",
            Self::GetTeamTotalMaxEnergyToOverrideMap => "GetTeamTotalMaxEnergyToOverridemap",
            Self::HealHp => "HealHP",
            Self::KillSelf => "KillSelf",
            Self::KillServerGadget => "KillServerGadget",
            Self::KillTrueIceGadget => "KillTrueIceGadget",
            Self::LevelBankAddStuff => "LevelBankAddStuff",
            Self::LevelBankClearZone => "LevelBankClearZone",
            Self::LevelBankRemoveStuff => "LevelBankRemoveStuff",
            Self::LoseHp => "LoseHP",
            Self::ManipulateDiveStamina => "ManipulateDiveStamina",
            Self::ModifyAvatarSkillCd => "ModifyAvatarSkillCD",
            Self::ReduceHpDebts => "ReduceHPDebts",
            Self::RefreshCycleDropSubfield => "RefreshCycleDropSubfield",
            Self::RemoveServerBuff => "RemoveServerBuff",
            Self::RequestEscoffierFood => "RequestEscoffierFood",
            Self::ResetAbilitySpecial => "ResetAbilitySpecial",
            Self::ResetClimateMeter => "ResetClimateMeter",
            Self::ReviveAvatar => "ReviveAvatar",
            Self::ReviveDeadAvatar => "ReviveDeadAvatar",
            Self::ReviveElemEnergy => "ReviveElemEnergy",
            Self::ReviveStamina => "ReviveStamina",
            Self::ServerLuaCall => "ServerLuaCall",
            Self::ServerLuaTriggerEvent => "ServerLuaTriggerEvent",
            Self::ServerMonsterLog => "ServerMonsterLog",
            Self::SetCrashDamage => "SetCrashDamage",
            Self::SetCrystalShieldHpToOverrideMap => "SetCrystalShieldHpToOverrideMap",
            Self::SetGlobalValueByTargetDistance => "SetGlobalValueByTargetDistance",
            Self::SetGlobalValueToOverrideMap => "SetGlobalValueToOverrideMap",
            Self::SetGlobalValueV2 => "SetGlobalValueV2",
            Self::SetLunarisLevel => "SetLunarisLevel",
            Self::SetOvergrowDamgeToGlobalValue => "SetOvergrowDamgeToGlobalValue",
            Self::SetOverrideMapValue => "SetOverrideMapValue",
            Self::SetRandomOverrideMapValue => "SetRandomOverrideMapValue",
            Self::SetRegionalPlayVarValue => "SetRegionalPlayVarValue",
            Self::SetSystemValueToOverrideMap => "SetSystemValueToOverrideMap",
            Self::SetTeamFightPropertyToOverrideMapKey => "SetTeamFightPropertyToOverrideMapKey",
            Self::SpectacleBuildRecreateGadget => "SpectacleBuildRecreateGadget",
            Self::Summon => "Summon",
            Self::SwitchTrialPlayerElement => "SwitchTrialPlayerElement",
            Self::TriggerAttackEvent => "TriggerAttackEvent",
            Self::TriggerAttackTargetMapEvent => "TriggerAttackTargetMapEvent",
            Self::TriggerCreateGadgetToEquipPart => "TriggerCreateGadgetToEquipPart",
            Self::TriggerDropEquipParts => "TriggerDropEquipParts",
            Self::TriggerSingleMagnet => "TriggerSingleMagnet",
            Self::TriggerThrowEquipPart => "TriggerThrowEquipPart",
            Self::UseItem => "UseItem",
            Self::Other => "Other",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConfigAction {
    pub kind: ActionKind,
    pub type_name: ConfigTypeName,
    /// Never read: an invoke runs on its head target.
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
    CycleSubfield(CycleSubfieldParams),
    HpDebts(HpDebtsParams),
    ElemBall(ElemBallParams),
    GadgetReborn(GadgetRebornParams),
    KillSelf(KillSelfParams),
    GlobalValueToOverrideMap(Box<GlobalValueToOverrideMapParams>),
    RandomOverrideMapValue(Box<RandomOverrideMapValueParams>),
    TargetDistance(TargetDistanceParams),
    TeamMaxEnergy(TeamMaxEnergyParams),
    TeamFightProperty(Box<TeamFightPropertyParams>),
    ResetAbilitySpecial(ResetAbilitySpecialParams),
    SystemValue(Box<SystemValueParams>),
    CrystalShieldHp(CrystalShieldHpParams),
    OvergrowDamage(OvergrowDamageParams),
    CrashDamage(CrashDamageParams),
    FightProperty(FightPropertyParams),
    GlobalValueV2(GlobalValueV2Params),
    AttackByEnergy(Box<AttackByEnergyParams>),
    AffixStart(AffixStartParams),
    /// `DamageByAttackValue` and `TriggerAttackEvent`: the attack a hit naming the site deals.
    Attack(Box<AttackInfo>),
    /// `TriggerAttackTargetMapEvent`: the attack per `TargetType` code of the hit.
    AttackTargetMap(Box<BTreeMap<u32, AttackInfo>>),
    /// `AddServerBuff` and `RemoveServerBuff`.
    ServerBuff(ServerBuffParams),
    ShareCdSkillStart(ShareCdSkillStartParams),
    ClearShareCd(ClearShareCdParams),
    CopyGlobalValue(Box<CopyGlobalValueParams>),
    ModifySkillCd(Box<ModifySkillCdParams>),
    Tag(ChangeTagParams),
    /// `ServerLuaCall` and `ServerLuaTriggerEvent`.
    Lua(Box<LuaCallParams>),
    /// `CreateGadget` and `CreateMovingPlatform`.
    CreateGadget(Box<CreateGadgetParams>),
    Summon(Box<SummonParams>),
    KillServerGadget(KillServerGadgetParams),
    KillTrueIceGadget(KillTrueIceGadgetParams),
    DropEquipParts(DropEquipPartsParams),
    /// `TriggerThrowEquipPart` and `TriggerCreateGadgetToEquipPart`.
    EquipPart(EquipPartParams),
    UseItem(UseItemParams),
    ClimateMeter(ClimateMeterParams),
    ChangePhlogiston(ChangePhlogistonActionParams),
    LevelBank(LevelBankParams),
    EnviroWeather(EnviroWeatherParams),
    StateResistance(StateResistanceParams),
    /// `AddRegionalPlayVarValue` and `SetRegionalPlayVarValue`.
    RegionalPlayVar(RegionalPlayVarParams),
    CaptureTags(CaptureTagsParams),
    MagnetPower(MagnetPowerParams),
    /// The three `ForceCancel..AbsorbThrow..` actions.
    Carry(CarryParams),
    LunarisLevel(LunarisLevelParams),
    AvatarByQuest(AvatarByQuestParams),
    DiveStamina(DiveStaminaParams),
    TrialElement(TrialElementParams),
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

/// `ReviveDeadAvatar`.
///
/// `skillID` and `cdRatio` wait for skill cooldowns and are not read.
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
    /// 7.2's scrambled key, 1 on every site but the two of Skirk's free `ElementalBurst_Special`.
    #[serde(alias = "NKOFINBNOOK")]
    pub cost_energy_ratio: DynamicFloat,
}

impl Default for SkillStartParams {
    fn default() -> Self {
        Self {
            skill_id: 0,
            cd_ratio: DynamicFloat::Const(1.0),
            cost_stamina_ratio: DynamicFloat::Const(1.0),
            cost_energy_ratio: DynamicFloat::Const(1.0),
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

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GadgetStateParams {
    pub state: u32,
    /// The states `from_states_mode` is about, no limit when empty.
    pub from_states: Vec<u32>,
    #[serde(rename = "HNKGPPNPIBK", alias = "EAKPMPCKEAG")]
    pub from_states_mode: StateListMode,
}

impl GadgetStateParams {
    pub fn starts_from(&self, state: u32) -> bool {
        let listed = self.from_states.contains(&state);

        self.from_states.is_empty()
            || match self.from_states_mode {
                StateListMode::None => true,
                StateListMode::WhiteList => listed,
                StateListMode::BlackList => !listed,
            }
    }
}

/// How `ChangeGadgetState` reads its `fromStates`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum StateListMode {
    /// The list doesn't count.
    #[default]
    None,
    WhiteList,
    BlackList,
}

/// `ExecuteGadgetLua`.
///
/// The modifier owner is the third param, never `param3`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct GadgetLuaParams {
    pub param1: i32,
    pub param2: i32,
}

/// `DropSubfield`.
///
/// The name keys the entity's row in `SubfieldDrops`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubfieldParams {
    pub subfield_name: String,
}

/// `RefreshCycleDropSubfield`: a use of the cycle, with a drop when it names a subfield.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CycleSubfieldParams {
    #[serde(rename = "BMCPBBHFGIO", alias = "JDBHPGGNOJO")]
    pub cycle_id: u32,
    pub subfield_name: String,
}

/// `AddHPDebts` and `ReduceHPDebts`.
///
/// 7.2 still obfuscates `hpDebtTag`, so it reads empty there.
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

/// Unread: `hideEntity`, `doOffStage`, `banExp`, `configIdArray` (7.2 client).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KillSelfParams {
    pub duration: f32,
    /// Defaults to `Normal`: the enum's `None` is for deaths that are no kill-self.
    #[serde(default = "normal")]
    pub kill_self_type: KillSelfType,
    #[serde(alias = "FEFHBHCKEPE")]
    pub ban_drop: bool,
    /// 7.2's `KKIEMHEJMHG`, meaning unknown, sits where 3.4 set `banDrop`: read as a drop ban too.
    #[serde(rename = "KKIEMHEJMHG")]
    pub creature_ban_drop: bool,
    #[serde(rename = "banHPPercentageDrop", alias = "IEBEJGAKPIA")]
    pub ban_hp_percentage_drop: bool,
}

const fn normal() -> KillSelfType {
    KillSelfType::Normal
}

/// The code is `ANY_MONSTER_DIE`'s `param2`.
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

/// Applied to a value before it is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum AbilityFormula {
    #[default]
    None,
    DummyThrowSpeed,
}

/// 7.2's `roundType` is not here: it is never read.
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

/// `level` is 7.2's: at or above 0 it is the level, below it the handler derives one as 3.4 did.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct SystemValueParams {
    pub key: String,
    #[serde(rename = "type")]
    pub value_type: SystemValueType,
    #[serde(alias = "KKFCNNHEPEL")]
    pub level: DynamicFloat,
}

impl Default for SystemValueParams {
    fn default() -> Self {
        Self {
            key: String::new(),
            value_type: SystemValueType::None,
            level: DynamicFloat::Const(-1.0),
        }
    }
}

/// Which `ElementCoeffExcelConfigData` column the value takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum SystemValueType {
    #[default]
    None,
    ElementLevelCo,
    PlayerElementLevelCo,
    PlayerShieldLevelCo,
    PlayerElementLevelCoWithMastery,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CrystalShieldHpParams {
    pub override_map_key: String,
}

/// `SetOvergrowDamgeToGlobalValue`: which Bloom family reaction the core's damage is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OvergrowDamageParams {
    pub reaction_trigger_type: OvergrowTrigger,
}

/// None for Bloom, `Fire` Burgeon, `Electric` Hyperbloom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum OvergrowTrigger {
    #[default]
    None,
    Fire,
    Electric,
    MushroomVariation,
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

/// Whose prop `GetFightProperty` reads, `Self` when absent.
///
/// Written under the target.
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

/// `AddServerBuff` and `RemoveServerBuff`.
///
/// A `time` of 0 takes the buff row's own.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerBuffParams {
    #[serde(rename = "sBuffId")]
    pub buff_id: u32,
    #[serde(rename = "time")]
    pub time_s: f32,
    pub is_team_buff: bool,
}

/// `shareCDType` is the index into the skill's share cooldown row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ShareCdSkillStartParams {
    #[serde(rename = "skillID")]
    pub skill_id: u32,
    #[serde(rename = "shareCDType")]
    pub share_cd_type: u32,
}

/// `ClearShareCD`, post-3.4.
///
/// 7.2 scrambles the key, the skill row's `shareCDID`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ClearShareCdParams {
    #[serde(rename = "shareCDID", alias = "MGHCOOIHKFA")]
    pub share_cd_id: u32,
}

/// 7.2 builds `ElementAbility_*` keys with it.
pub const REACTION_DAMAGE_SUFFIX: &str = "_BaseReactionDamage";

/// `CopyGlobalValue`: the value under `src_key` on `src_target` into `dst_key` on the target.
#[derive(Clone, Debug, PartialEq)]
pub struct CopyGlobalValueParams {
    pub src_target: ActionTarget,
    pub src_key: String,
    pub dst_key: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct CopyGlobalValueRaw {
    src_target: Option<String>,
    src_key: String,
    dst_key: String,
}

impl From<CopyGlobalValueRaw> for CopyGlobalValueParams {
    fn from(raw: CopyGlobalValueRaw) -> Self {
        let src_target = raw
            .src_target
            .map_or(ActionTarget::Caster, |name| ActionTarget::from_name(&name));

        Self {
            src_target,
            src_key: raw.src_key,
            dst_key: raw.dst_key,
        }
    }
}

/// `ModifyAvatarSkillCD`.
///
/// 7.2's `LJGDCEHKPDC` and `NHNGMHMKHFE` have no recovered meaning.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModifySkillCdParams {
    #[serde(rename = "skillID")]
    pub skill_id: u32,
    pub skill_slot: Vec<u32>,
    pub cd_delta: DynamicFloat,
    pub cd_ratio: DynamicFloat,
}

/// 7.2's extra flag `LKDEJCOIJIA` is not read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChangeTagParams {
    pub tag: String,
    pub is_add: bool,
}

/// `ServerLuaCall` names its function, `ServerLuaTriggerEvent` its event source.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LuaCallParams {
    pub func_name: String,
    pub source_name: String,
    pub lua_call_type: LuaCallType,
    pub is_target: bool,
    #[serde(rename = "NAKCPKGMJHJ", alias = "OODOCFMJLJK")]
    pub player_from: LuaCallPlayer,
    /// The groups `SpecificGroup` calls.
    pub call_param_list: Vec<u32>,
    pub param_num: u32,
    pub param1: DynamicFloat,
    pub param2: DynamicFloat,
    pub param3: DynamicFloat,
    /// Named params, in place of the three.
    #[serde(rename = "GOEAHHDNNGF", alias = "MFBMMDJOKAL")]
    pub param_table: BTreeMap<String, DynamicFloat>,
}

/// Whose player a Lua call is for, inferred from the sites that set it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum LuaCallPlayer {
    FromSource,
    FromTarget,
    #[default]
    #[serde(other)]
    Sender,
}

/// `Other` holds 7.2's additions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum LuaCallType {
    #[default]
    Gadget,
    /// The data spells it `OwnerGadegt`.
    #[serde(rename = "OwnerGadegt", alias = "OwnerGadget")]
    OwnerGadget,
    FromGroup,
    OwnerFromGroup,
    SpecificGroup,
    CurScenePlay,
    CurChallengeGroup,
    CurGalleryControlGroup,
    CurRogueBossGroup,
    AbilityGroupSourceGroup,
    /// `callParamList` names a level bank, which no client table ties to a group.
    LevelBankZoneContainsGroup,
    #[serde(other)]
    Other,
}

/// `CreateGadget` and `CreateMovingPlatform`.
///
/// The born position is the invoke payload's.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CreateGadgetParams {
    #[serde(rename = "gadgetID")]
    pub gadget_id: GadgetId,
    #[serde(rename = "campID")]
    pub camp_id: u32,
    pub camp_target_type: CampTargetType,
    pub by_server: bool,
    pub owner_is_target: bool,
    pub life_by_owner_is_alive: bool,
    #[serde(rename = "lifeByOwnerV2")]
    pub life_by_owner_v2: bool,
    pub sight_group_with_owner: bool,
    pub enable_rotation_offset: bool,
    /// The `SGV_` values the gadget starts with, over its config's.
    #[serde(rename = "PFNAPOHLIJJ")]
    pub start_values: BTreeMap<String, DynamicFloat>,
}

/// The camp a created gadget takes against its owner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum CampTargetType {
    #[default]
    None,
    Alliance,
    Enemy,
    #[serde(rename = "Self")]
    Self_,
    SelfCamp,
    All,
    AllExceptSelf,
    AllianceIncludeSelf,
}

/// 7.2 hides `hasDrop` and `isElite`: both read false.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SummonParams {
    #[serde(rename = "monsterID")]
    pub monster_id: MonsterId,
    pub summon_tag: u32,
    pub born_slot_index: u32,
    pub sight_group_with_owner: bool,
    /// 7.2's key follows 3.4's `aliveByOwner`. `ODMJLJOHHCN` is set even where that is false.
    #[serde(alias = "PJEGBFJJDOB")]
    pub alive_by_owner: bool,
    pub has_drop: bool,
    pub is_elite: bool,
    #[serde(alias = "PGPKECLLGBH", deserialize_with = "level_delta")]
    pub level_delta: i32,
    #[serde(alias = "DBHGLFOFDIE", deserialize_with = "affix_ids")]
    pub affix_list: Vec<u32>,
    /// The `SGV_` values the summon starts with, over its config's.
    #[serde(rename = "PFNAPOHLIJJ")]
    pub start_values: BTreeMap<String, DynamicFloat>,
}

/// A `%key` or any non-number reads 0, as no ability value resolves it here.
fn level_delta<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i32, D::Error> {
    let value = Value::deserialize(deserializer)?;

    Ok(match DynamicFloat::deserialize(&value) {
        Ok(DynamicFloat::Const(delta)) => delta as i32,
        _ => {
            debug!("Summon levelDelta {value} read as 0");
            0
        }
    })
}

/// Null and negative entries are dropped, so one bad id cannot invalidate the whole action.
fn affix_ids<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u32>, D::Error> {
    let value = Vec::<Value>::deserialize(deserializer)?;
    let ids = value.iter().filter_map(|id| id.as_u64()?.try_into().ok());

    Ok(ids.collect())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct KillTrueIceGadgetParams {
    /// Does melting it give its material back?
    #[serde(rename = "FFHMALAGOJK")]
    pub is_refund_material: bool,
}

impl Default for KillTrueIceGadgetParams {
    fn default() -> Self {
        Self { is_refund_material: true }
    }
}

/// Unread: `HIJIGMFBEEJ`, a bool Nod-Krai's magnet objects set (7.3 client).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct GadgetRebornParams {
    /// Seconds until the object is back.
    #[serde(rename = "EGLJJILAGAC")]
    pub delay: DynamicFloat,
}

/// `gadgetInfo.configID`, the gadget id of the target's sub creatures to kill.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KillServerGadgetParams {
    pub gadget_id: GadgetId,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct KillServerGadgetRaw {
    #[serde(rename = "gadgetInfo")]
    gadget_info: GadgetInfo,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct GadgetInfo {
    #[serde(rename = "configID")]
    config_id: GadgetId,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DropEquipPartsParams {
    pub drop_all: bool,
    pub equip_parts: Vec<String>,
}

/// `gadgetID` is 0 on `TriggerThrowEquipPart`, whose born position is the payload's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EquipPartParams {
    pub equip_part: String,
    #[serde(rename = "gadgetID")]
    pub gadget_id: GadgetId,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UseItemParams {
    pub item_id: ItemId,
    pub item_num: u32,
}

/// 7.2's `CaptureAnimalByAvatar`: the capture tags, the key its target predicate also lists.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CaptureTagsParams {
    #[serde(rename = "IICNFAPHEGO")]
    pub capture_tags: Vec<u32>,
}

/// `varType` names a `RegionalPlayVarType`.
///
/// The set's `varValue` or the add's `addValue`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RegionalPlayVarParams {
    pub var_type: String,
    #[serde(alias = "addValue")]
    pub var_value: f32,
}

/// `AddClimateMeter`.
///
/// `climateType` names a `JsonClimateType`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClimateMeterParams {
    pub climate_type: String,
    pub value: DynamicFloat,
}

impl Default for ClimateMeterParams {
    fn default() -> Self {
        Self {
            climate_type: "Normal".to_owned(),
            value: DynamicFloat::default(),
        }
    }
}

/// `ChangeEnviroWeather`: a height area id, 0 for the entity's own, and a climate code.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EnviroWeatherParams {
    pub area_id: u32,
    pub climate_type: u32,
    #[serde(rename = "transDuration")]
    pub trans_duration_s: f32,
}

/// `AttachAbilityStateResistance`: `durationRatio` is the share of a listed state's duration cut.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StateResistanceParams {
    #[serde(rename = "resistanceListID")]
    pub resistance_list_id: u32,
    #[serde(deserialize_with = "ability_states")]
    pub resistance_buff_debuffs: Vec<AbilityState>,
    pub duration_ratio: f32,
}

impl Default for StateResistanceParams {
    fn default() -> Self {
        Self {
            resistance_list_id: 0,
            resistance_buff_debuffs: Vec::new(),
            duration_ratio: 1.0,
        }
    }
}

/// `ChangeAvatarByQuest`: puts the team's avatar at `position` in front while a quest runs.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct AvatarByQuestParams {
    /// Counted from 1, as the quest lent the team.
    #[serde(rename = "COEMMGHLPOJ", alias = "ALINAKKJIKE")]
    pub position: u32,
    /// One of them running is enough, a main quest's id here matches none.
    #[serde(rename = "PMDKEOOMOMM", alias = "FCDPLPHIHAA")]
    pub quest_ids: Vec<QuestId>,
}

/// `SwitchTrialPlayerElement`: the depot a lent Traveler changes to.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct TrialElementParams {
    #[serde(rename = "GPJHPMLGPGC")]
    pub depot: SkillDepotId,
}

/// `ManipulateDiveStamina`, in points of the dive meter.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct DiveStaminaParams {
    pub value: DynamicFloat,
    /// Does the avatar get the points? Otherwise, we take them.
    #[serde(rename = "FPIAPKAHNLB", alias = "JOOFJCEHFFC")]
    pub gives: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ValueParams {
    value: DynamicFloat,
}

impl ActionParams {
    /// A server kind whose fields fail to parse is `Invalid`.
    ///
    /// Every other kind is `None`.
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
            ActionKind::RefreshCycleDropSubfield => typed(object).map(Self::CycleSubfield),
            ActionKind::AddHpDebts | ActionKind::ReduceHpDebts => typed(object).map(Self::HpDebts),
            ActionKind::GadgetReborn => typed(object).map(Self::GadgetReborn),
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
            ActionKind::SetSystemValueToOverrideMap => {
                typed(object).map(|params| Self::SystemValue(Box::new(params)))
            }
            ActionKind::SetCrystalShieldHpToOverrideMap => typed(object).map(Self::CrystalShieldHp),
            ActionKind::SetOvergrowDamgeToGlobalValue => typed(object).map(Self::OvergrowDamage),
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
            ActionKind::TriggerAttackTargetMapEvent => {
                Some(Self::AttackTargetMap(Box::new(attack_target_map(object))))
            }
            ActionKind::AddServerBuff | ActionKind::RemoveServerBuff => {
                typed(object).map(Self::ServerBuff)
            }
            ActionKind::AvatarShareCdSkillStart => typed(object).map(Self::ShareCdSkillStart),
            ActionKind::ClearShareCd => typed(object).map(Self::ClearShareCd),
            ActionKind::CopyGlobalValue => typed(object).map(|raw: CopyGlobalValueRaw| {
                Self::CopyGlobalValue(Box::new(CopyGlobalValueParams::from(raw)))
            }),
            ActionKind::ModifyAvatarSkillCd => {
                typed(object).map(|params| Self::ModifySkillCd(Box::new(params)))
            }
            ActionKind::ChangeTag => typed(object).map(Self::Tag),
            ActionKind::ServerLuaCall | ActionKind::ServerLuaTriggerEvent => {
                typed(object).map(|params| Self::Lua(Box::new(params)))
            }
            ActionKind::CreateGadget | ActionKind::CreateMovingPlatform => {
                typed(object).map(|params| Self::CreateGadget(Box::new(params)))
            }
            ActionKind::Summon => typed(object).map(|params| Self::Summon(Box::new(params))),
            ActionKind::KillTrueIceGadget => typed(object).map(Self::KillTrueIceGadget),
            ActionKind::KillServerGadget => typed(object).map(|raw: KillServerGadgetRaw| {
                Self::KillServerGadget(KillServerGadgetParams {
                    gadget_id: raw.gadget_info.config_id,
                })
            }),
            ActionKind::TriggerDropEquipParts => typed(object).map(Self::DropEquipParts),
            ActionKind::TriggerThrowEquipPart | ActionKind::TriggerCreateGadgetToEquipPart => {
                typed(object).map(Self::EquipPart)
            }
            ActionKind::UseItem => typed(object).map(Self::UseItem),
            ActionKind::AddClimateMeter => typed(object).map(Self::ClimateMeter),
            ActionKind::ChangePhlogiston => typed(object).map(Self::ChangePhlogiston),
            ActionKind::LevelBankAddStuff
            | ActionKind::LevelBankClearZone
            | ActionKind::LevelBankRemoveStuff
            | ActionKind::SpectacleBuildRecreateGadget => typed(object).map(Self::LevelBank),
            ActionKind::ChangeEnviroWeather => typed(object).map(Self::EnviroWeather),
            ActionKind::AttachAbilityStateResistance => typed(object).map(Self::StateResistance),
            ActionKind::AddRegionalPlayVarValue | ActionKind::SetRegionalPlayVarValue => {
                typed(object).map(Self::RegionalPlayVar)
            }
            ActionKind::CaptureAnimalByAvatar => typed(object).map(Self::CaptureTags),
            ActionKind::ChangeMagnetPower => typed(object).map(Self::MagnetPower),
            ActionKind::ForceCancelAbsorbThrow
            | ActionKind::ForceCancelAbsorbThrowGadget
            | ActionKind::ForceCancelTeamAbsorbThrow => typed(object).map(Self::Carry),
            ActionKind::SetLunarisLevel => typed(object).map(Self::LunarisLevel),
            ActionKind::ChangeAvatarByQuest => typed(object).map(Self::AvatarByQuest),
            ActionKind::ManipulateDiveStamina => typed(object).map(Self::DiveStamina),
            ActionKind::SwitchTrialPlayerElement => typed(object).map(Self::TrialElement),
            ActionKind::DebugLog
            | ActionKind::ServerMonsterLog
            | ActionKind::RequestEscoffierFood
            | ActionKind::CallPlayerSnezhnayaTrain
            | ActionKind::ResetClimateMeter
            | ActionKind::TriggerSingleMagnet
            | ActionKind::Other => {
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
    AbsorbThrow,
    AbsorbThrowGadget,
    AreaLevelOverride,
    AvatarCombat,
    AvatarSteerByCamera,
    ChangePhlogiston,
    ChangeSnezhnayaFrigidVar,
    ClampDamageReceived,
    CostStamina,
    DamseletteMoonPhaseArea,
    Debug,
    DrawPlaySync,
    ElementShield,
    EliteShield,
    FieldEntityCountChange,
    GlobalMainShield,
    GlobalSubShield,
    HumanDragonCollabPickPhlogistonBall,
    LimitHpDebtsByTag,
    LunarisLinkManager,
    MixedMagnet,
    ModifyBeHitDamage,
    ModifyDamage,
    ModifyDamageCount,
    ModifySkillCdByModifierCount,
    MonsterDefend,
    MoveState,
    OperateEntity,
    PartMove,
    PluginMoveAbsorberGadget,
    ResistClimate,
    ResistSnezhnayaFrigid,
    ReviveElemEnergy,
    ScenePropSync,
    ServerCreateGadgetOnKill,
    ServerFinishWatcher,
    ServerUpdateGlobalValue,
    ShieldBar,
    SingleMagnet,
    SnezhnayaFrigid,
    SwitchHealToHpDebts,
    VoxelRockIceExcavation,
    WindSeedSpawner,
    Other,
}

impl MixinKind {
    pub const COUNT: usize = Self::Other as usize + 1;

    pub const SERVER: [Self; 43] = [
        Self::AbsorbThrow,
        Self::AbsorbThrowGadget,
        Self::AreaLevelOverride,
        Self::AvatarCombat,
        Self::AvatarSteerByCamera,
        Self::ChangePhlogiston,
        Self::ChangeSnezhnayaFrigidVar,
        Self::ClampDamageReceived,
        Self::CostStamina,
        Self::DamseletteMoonPhaseArea,
        Self::Debug,
        Self::DrawPlaySync,
        Self::ElementShield,
        Self::EliteShield,
        Self::FieldEntityCountChange,
        Self::GlobalMainShield,
        Self::GlobalSubShield,
        Self::HumanDragonCollabPickPhlogistonBall,
        Self::LimitHpDebtsByTag,
        Self::LunarisLinkManager,
        Self::MixedMagnet,
        Self::ModifyBeHitDamage,
        Self::ModifyDamage,
        Self::ModifyDamageCount,
        Self::ModifySkillCdByModifierCount,
        Self::MonsterDefend,
        Self::MoveState,
        Self::OperateEntity,
        Self::PartMove,
        Self::PluginMoveAbsorberGadget,
        Self::ResistClimate,
        Self::ResistSnezhnayaFrigid,
        Self::ReviveElemEnergy,
        Self::ScenePropSync,
        Self::ServerCreateGadgetOnKill,
        Self::ServerFinishWatcher,
        Self::ServerUpdateGlobalValue,
        Self::ShieldBar,
        Self::SingleMagnet,
        Self::SnezhnayaFrigid,
        Self::SwitchHealToHpDebts,
        Self::VoxelRockIceExcavation,
        Self::WindSeedSpawner,
    ];

    pub fn from_type(name: &str) -> Self {
        Self::SERVER
            .into_iter()
            .find(|kind| kind.type_name() == name)
            .unwrap_or(Self::Other)
    }

    pub const fn type_name(self) -> &'static str {
        match self {
            Self::AbsorbThrow => "AbsorbThrowMixin",
            Self::AbsorbThrowGadget => "AbsorbThrowGadgetMixin",
            Self::AreaLevelOverride => "AreaLevelOverrideMixin",
            Self::AvatarCombat => "AvatarCombatMixin",
            Self::AvatarSteerByCamera => "AvatarSteerByCameraMixin",
            Self::ChangePhlogiston => "ChangePhlogistonMixin",
            Self::ChangeSnezhnayaFrigidVar => "ChangeSnezhnayaFrigidVarMixin",
            Self::ClampDamageReceived => "ClampDamageReceivedMixin",
            Self::CostStamina => "CostStaminaMixin",
            Self::DamseletteMoonPhaseArea => "DamseletteMoonPhaseAreaMixin",
            Self::Debug => "DebugMixin",
            Self::DrawPlaySync => "DrawPlaySyncMixin",
            Self::ElementShield => "ElementShieldMixin",
            Self::EliteShield => "EliteShieldMixin",
            Self::FieldEntityCountChange => "FieldEntityCountChangeMixin",
            Self::GlobalMainShield => "GlobalMainShieldMixin",
            Self::GlobalSubShield => "GlobalSubShieldMixin",
            Self::HumanDragonCollabPickPhlogistonBall => "HumanDragonCollabPickPhlogistonBallMixin",
            Self::LimitHpDebtsByTag => "LimitHpDebtsByTagMixin",
            Self::LunarisLinkManager => "LunarisLinkManagerMixin",
            Self::MixedMagnet => "MixedMagnetMixin",
            Self::ModifyBeHitDamage => "ModifyBeHitDamageMixin",
            Self::ModifyDamage => "ModifyDamageMixin",
            Self::ModifyDamageCount => "ModifyDamageCountMixin",
            Self::ModifySkillCdByModifierCount => "ModifySkillCDByModifierCountMixin",
            Self::MonsterDefend => "MonsterDefendMixin",
            Self::MoveState => "MoveStateMixin",
            Self::OperateEntity => "OperateEntityMixin",
            Self::PartMove => "PartMoveMixin",
            Self::PluginMoveAbsorberGadget => "PluginMoveAbsorberGadgetMixin",
            Self::ResistClimate => "ResistClimateMixin",
            Self::ResistSnezhnayaFrigid => "ResistSnezhnayaFrigidMixin",
            Self::ReviveElemEnergy => "ReviveElemEnergyMixin",
            Self::ScenePropSync => "ScenePropSyncMixin",
            Self::ServerCreateGadgetOnKill => "ServerCreateGadgetOnKillMixin",
            Self::ServerFinishWatcher => "ServerFinishWatcherMixin",
            Self::ServerUpdateGlobalValue => "ServerUpdateGlobalValueMixin",
            Self::ShieldBar => "ShieldBarMixin",
            Self::SingleMagnet => "SingleMagnetMixin",
            Self::SnezhnayaFrigid => "SnezhnayaFrigidMixin",
            Self::SwitchHealToHpDebts => "SwitchHealToHPDebtsMixin",
            Self::VoxelRockIceExcavation => "VoxelRockIceExcavationMixin",
            Self::WindSeedSpawner => "WindSeedSpawnerMixin",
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
    ElementShield(ElementShieldParams),
    /// `EliteShieldMixin` and `GlobalMainShieldMixin`.
    Shield(Box<ShieldParams>),
    Steer(SteerParams),
    LimitHpDebts(LimitHpDebtsParams),
    SwitchHeal(SwitchHealParams),
    /// `ModifyDamageMixin` and `ModifyBeHitDamageMixin`.
    ModifyDamage(Box<ModifyDamageParams>),
    ClampDamage(ClampDamageParams),
    CreateGadgetOnKill(CreateGadgetOnKillParams),
    FinishWatcher(FinishWatcherParams),
    ResistClimate(ResistClimateParams),
    ModifySkillCdByModifierCount(ModifySkillCdByModifierCountParams),
    ChangeFrigid(ChangeFrigidParams),
    ChangePhlogiston(ChangePhlogistonParams),
    ResistFrigid(ResistFrigidParams),
    AreaLevelOverride(AreaLevelOverrideParams),
    PickPhlogistonBall(PickPhlogistonBallParams),
    Carry(CarryParams),
    /// `SingleMagnetMixin` and `PluginMoveAbsorberGadgetMixin`.
    HoldSlot(HoldSlotParams),
    UpdatedValue(UpdatedValueParams),
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CostStaminaParams {
    pub cost_stamina_delta: DynamicFloat,
    pub cost_stamina_ratio: DynamicFloat,
}

/// `period` and `type` are not read: energy is added once per client invoke.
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

/// `ElementShieldMixin`'s damage side: a hit inside `shieldAngle` does no HP damage.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ElementShieldParams {
    pub shield_angle: DynamicFloat,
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
    /// A hit whose force angle is at most this one is absorbed.
    pub shield_angle: DynamicFloat,
    /// The `ConfigGlobalCombat.eliteShield` ratios entry.
    pub shield_type: String,
    pub amount_by_get_damage: DynamicFloat,
    /// `GlobalMainShieldMixin`: the modifier name of the sub shields whose hits it takes.
    pub child_shield_modifier_name: String,
    #[serde(rename = "healLimitedByCasterMaxHPRatio")]
    pub heal_limited_by_caster_max_hp_ratio: DynamicFloat,
    /// `GlobalMainShieldMixin` only.
    #[serde(rename = "healLimitedByLocalCreatureMaxHPRatio")]
    pub heal_limited_by_local_creature_max_hp_ratio: DynamicFloat,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SteerParams {
    pub can_revive_stamina: bool,
}

/// A 7.2 config the pack leaves unrenamed reads `None` and an empty list.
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

/// `ServerCreateGadgetOnKillMixin`: under `randomCreate` one gadget of the list, else every one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CreateGadgetOnKillParams {
    #[serde(rename = "gadgetIDList")]
    pub gadget_ids: Vec<GadgetId>,
    #[serde(rename = "campID")]
    pub camp_id: u32,
    pub camp_target_type: CampTargetType,
    pub random_create: bool,
}

/// `ServerFinishWatcherMixin`.
///
/// 7.2's `predicatesForeach` is not read, 3.4 has no such field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FinishWatcherParams {
    pub watcher_id: u32,
}

/// `modifierName` and `targetType` are not read: the invoke ignores both.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModifySkillCdByModifierCountParams {
    #[serde(rename = "skillID")]
    pub skill_id: u32,
    pub cd_delta: DynamicFloat,
}

/// `ResistClimateMixin`: one entry of the climate resist list.
///
/// `type` is the avatar stage.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ResistClimateParams {
    pub climate_types: Vec<String>,
    pub source: ClimateSourceType,
    pub trend: ClimateTrendType,
    pub ratio: DynamicFloat,
    #[serde(rename = "type")]
    pub stage: AvatarStageType,
}

/// `ChangeSnezhnayaFrigidVarMixin`.
///
/// The send interval only steers the client.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChangeFrigidParams {
    pub speed: DynamicFloat,
    #[serde(alias = "MEMACNMBBDG")]
    pub cost_type: FrigidCostType,
    pub priority: FrigidPriority,
}

/// The 7.0 client's `Level_0` to `Level_6`.
///
/// A site that names none is `Level_0`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum FrigidPriority {
    #[default]
    #[serde(rename = "Level_0")]
    Level0,
    #[serde(rename = "Level_1")]
    Level1,
    #[serde(rename = "Level_2")]
    Level2,
    #[serde(rename = "Level_3")]
    Level3,
    #[serde(rename = "Level_4")]
    Level4,
    #[serde(rename = "Level_5")]
    Level5,
    #[serde(rename = "Level_6")]
    Level6,
}

/// Frigid's `Cost` moves the bar (energy first) and its other types the energy.
///
/// Every Phlogiston type moves the bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum FrigidCostType {
    #[default]
    Cost,
    Add,
    Set,
}

/// The 7.2 client ticks every `interval` seconds and spends `interval * speed` under `Cost`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChangePhlogistonParams {
    pub speed: DynamicFloat,
    #[serde(alias = "MEMACNMBBDG")]
    pub cost_type: FrigidCostType,
    #[serde(alias = "NCLCCLKGFMH")]
    pub interval: f32,
    pub target_type: PhlogistonTarget,
}

impl Default for ChangePhlogistonParams {
    /// The 7.2 client's constructor sets the interval to 0.3 s.
    fn default() -> Self {
        Self {
            speed: DynamicFloat::default(),
            cost_type: FrigidCostType::Cost,
            interval: 0.3,
            target_type: PhlogistonTarget::Auto,
        }
    }
}

/// `HumanDragonCollabPickPhlogistonBallMixin`.
///
/// No default, so a renamed key fails the parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct PickPhlogistonBallParams {
    #[serde(rename = "PHPBJNLNFGJ")]
    pub ball_gadget: GadgetId,
}

/// The three `LevelBank` actions and `SpectacleBuildRecreateGadget`.
///
/// `LevelBankClearZone` names no stuff.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LevelBankParams {
    #[serde(rename = "PIFPKDPGOFG", alias = "BGIFLPDKEDC")]
    pub bank_id: u32,
    #[serde(rename = "OFKHPDDFDBC")]
    pub stuff: String,
    pub count: DynamicFloat,
    /// In seconds, -1 for good.
    pub duration: DynamicFloat,
}

/// The 7.2 `ChangePhlogiston` action: one `value` off the bar under `Cost`, onto it under `Add`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChangePhlogistonActionParams {
    pub value: DynamicFloat,
    #[serde(alias = "MEMACNMBBDG")]
    pub cost_type: FrigidCostType,
    pub target_type: PhlogistonTarget,
}

/// `ChangeMagnetPower`: one `value` off or onto the charge of Nod-Krai's magnet skill.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct MagnetPowerParams {
    pub value: DynamicFloat,
    #[serde(rename = "MEMACNMBBDG")]
    pub cost_type: FrigidCostType,
}

/// What a team carries: `"LunarisThrow"` for a moon plant, empty for a magnet object.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CarryParams {
    #[serde(rename = "IMMAELEKFMN", alias = "KOOJPMMLGNF")]
    pub tag: String,
}

/// Which hold of its gadget a magnet or a moon plant's stand is, from 1.
///
/// No default, so a renamed key fails the parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct HoldSlotParams {
    pub id: u32,
}

/// `ServerUpdateGlobalValueMixin`: the value its holder takes from a server update.
///
/// No default, so a renamed key fails the parse.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct UpdatedValueParams {
    pub key: String,
}

/// -1 drained, 0 plain, 1 lit.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct LunarisLevelParams {
    #[serde(rename = "IINIHLBKECH", alias = "EFJJHAAPEPH")]
    pub level: DynamicFloat,
}

/// The 7.2 client's `Auto`, `Self`, `Team` and `Vehicle`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum PhlogistonTarget {
    #[default]
    Auto,
    #[serde(rename = "Self")]
    Own,
    Team,
    Vehicle,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ResistFrigidParams {
    pub ratio: DynamicFloat,
}

/// 7.2 only: the area level its holder's scene reads while it is held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct AreaLevelOverrideParams {
    /// The world level the 7.2 client adjusts by while this is its last world level entry.
    #[serde(rename = "KKFOFBIAFKN")]
    pub world_level: u32,
    #[serde(rename = "DIBHNMPHEKA")]
    pub level: u32,
    /// The 7.2 client lists the override in its level manager only when this is set.
    #[serde(rename = "IAMCMEKCMII")]
    pub listed: bool,
    /// The 7.2 client lists `world_level` in its world module only when this is set.
    #[serde(rename = "JJGNJAJMCOL")]
    pub sets_world_level: bool,
}

/// What moved the meter, the area's climate or an ability.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ClimateSourceType {
    None,
    Climate,
    Other,
    #[default]
    All,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ClimateTrendType {
    None,
    Rise,
    Fade,
    #[default]
    All,
}

/// Which avatars of the team a resist counts for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum AvatarStageType {
    #[default]
    Both,
    Current,
    OffStage,
}

impl MixinParams {
    pub fn parse(kind: MixinKind, object: &Value) -> Self {
        let parsed = match kind {
            MixinKind::CostStamina => typed(object).map(Self::CostStamina),
            MixinKind::ReviveElemEnergy => typed(object).map(Self::ReviveElemEnergy),
            MixinKind::ElementShield => typed(object).map(Self::ElementShield),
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
            MixinKind::ServerCreateGadgetOnKill => typed(object).map(Self::CreateGadgetOnKill),
            MixinKind::ServerFinishWatcher => typed(object).map(Self::FinishWatcher),
            MixinKind::ServerUpdateGlobalValue => typed(object).map(Self::UpdatedValue),
            MixinKind::ResistClimate => typed(object).map(Self::ResistClimate),
            MixinKind::ChangeSnezhnayaFrigidVar => typed(object).map(Self::ChangeFrigid),
            MixinKind::ChangePhlogiston => typed(object).map(Self::ChangePhlogiston),
            MixinKind::ResistSnezhnayaFrigid => typed(object).map(Self::ResistFrigid),
            MixinKind::AreaLevelOverride => typed(object).map(Self::AreaLevelOverride),
            MixinKind::HumanDragonCollabPickPhlogistonBall => {
                typed(object).map(Self::PickPhlogistonBall)
            }
            MixinKind::ModifySkillCdByModifierCount => {
                typed(object).map(Self::ModifySkillCdByModifierCount)
            }
            MixinKind::AbsorbThrow => typed(object).map(Self::Carry),
            MixinKind::PluginMoveAbsorberGadget | MixinKind::SingleMagnet => {
                typed(object).map(Self::HoldSlot)
            }
            MixinKind::AbsorbThrowGadget
            | MixinKind::AvatarCombat
            | MixinKind::DamseletteMoonPhaseArea
            | MixinKind::Debug
            | MixinKind::DrawPlaySync
            | MixinKind::FieldEntityCountChange
            | MixinKind::GlobalSubShield
            | MixinKind::LunarisLinkManager
            | MixinKind::MixedMagnet
            | MixinKind::ModifyDamageCount
            | MixinKind::MonsterDefend
            | MixinKind::MoveState
            | MixinKind::OperateEntity
            | MixinKind::PartMove
            | MixinKind::ScenePropSync
            | MixinKind::ShieldBar
            | MixinKind::SnezhnayaFrigid
            | MixinKind::VoxelRockIceExcavation
            | MixinKind::WindSeedSpawner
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
    fn a_quest_avatar_change_reads_its_position_and_quests_in_both_clients_names() {
        let expected = ActionParams::AvatarByQuest(AvatarByQuestParams {
            position: 4,
            quest_ids: vec![QuestId(601618)],
        });

        for json in [
            r#"{ "$type": "ChangeAvatarByQuest", "COEMMGHLPOJ": 4, "PMDKEOOMOMM": [601618] }"#,
            r#"{ "$type": "ChangeAvatarByQuest", "ALINAKKJIKE": 4, "FCDPLPHIHAA": [601618] }"#,
        ] {
            let params = ActionParams::parse(ActionKind::ChangeAvatarByQuest, &object(json));
            assert_eq!(params, expected);
        }
    }

    #[test]
    fn a_lent_travelers_element_switch_reads_its_depot() {
        let json = r#"{ "$type": "SwitchTrialPlayerElement", "GPJHPMLGPGC": 502 }"#;
        let params = ActionParams::parse(ActionKind::SwitchTrialPlayerElement, &object(json));

        let expected = TrialElementParams { depot: SkillDepotId(502) };
        assert_eq!(params, ActionParams::TrialElement(expected));
    }

    #[test]
    fn a_refresh_cycle_drop_reads_its_cycle_in_both_clients_names() {
        let expected = ActionParams::CycleSubfield(CycleSubfieldParams {
            cycle_id: 1002,
            subfield_name: "WolverineDrop_01".into(),
        });

        for key in ["BMCPBBHFGIO", "JDBHPGGNOJO"] {
            let json = format!(r#"{{ "{key}": 1002, "subfieldName": "WolverineDrop_01" }}"#);
            let params = ActionParams::parse(ActionKind::RefreshCycleDropSubfield, &object(&json));
            assert_eq!(params, expected);
        }
    }

    #[test]
    fn a_dive_stamina_change_reads_its_points_and_direction_in_both_clients_names() {
        let expected = ActionParams::DiveStamina(DiveStaminaParams {
            value: DynamicFloat::Const(75.0),
            gives: true,
        });

        for json in [
            r#"{ "$type": "ManipulateDiveStamina", "FPIAPKAHNLB": true, "value": 75.0 }"#,
            r#"{ "$type": "ManipulateDiveStamina", "JOOFJCEHFFC": true, "value": 75.0 }"#,
        ] {
            let params = ActionParams::parse(ActionKind::ManipulateDiveStamina, &object(json));
            assert_eq!(params, expected);
        }
    }

    #[test]
    fn element_shield_mixin_reads_its_shield_angle() {
        let json = r#"{ "$type": "ElementShieldMixin", "elementType": "Fire",
                        "shieldAngle": 360.0, "shieldHPRatio": 1.0 }"#;

        let parsed = MixinParams::parse(MixinKind::ElementShield, &object(json));

        let expected = ElementShieldParams { shield_angle: DynamicFloat::Const(360.0) };
        assert_eq!(parsed, MixinParams::ElementShield(expected));
    }

    #[test]
    fn copy_global_value_reads_its_keys_and_defaults_its_source_to_the_caster() {
        let parse = |json: &str| ActionParams::parse(ActionKind::CopyGlobalValue, &object(json));

        let applier = parse(
            r#"{ "dstKey": "ElementAbility_Electric_BaseReactionDamage",
                 "srcKey": "ElementAbility_Electric_BaseReactionDamage", "srcTarget": "Applier" }"#,
        );
        let expected = CopyGlobalValueParams {
            src_target: ActionTarget::Applier,
            src_key: "ElementAbility_Electric_BaseReactionDamage".to_owned(),
            dst_key: "ElementAbility_Electric_BaseReactionDamage".to_owned(),
        };

        assert_eq!(applier, ActionParams::CopyGlobalValue(Box::new(expected)));

        let ActionParams::CopyGlobalValue(plain) = parse(r#"{ "srcKey": "_A", "dstKey": "_B" }"#)
        else {
            panic!("copy without a source target");
        };

        assert_eq!(plain.src_target, ActionTarget::Caster);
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
        let expected = GadgetLuaParams { param1: 201, param2: -3 };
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
        let expected = SubfieldParams { subfield_name: "ElementBall".into() };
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
    fn a_rebirth_reads_its_delay_as_a_number_or_a_value_s_name() {
        let named = r#"{ "EGLJJILAGAC": "SGV_GadgetRebornCtrl_Delay" }"#;
        let number = r#"{ "EGLJJILAGAC": 1.5, "HIJIGMFBEEJ": true }"#;

        let delay = |json| match ActionParams::parse(ActionKind::GadgetReborn, &object(json)) {
            ActionParams::GadgetReborn(params) => params.delay,
            other => panic!("not a rebirth: {other:?}"),
        };

        assert!(matches!(delay(named), DynamicFloat::Key(_)));
        assert_eq!(delay(number), DynamicFloat::Const(1.5));
    }

    #[test]
    fn melting_true_ice_refunds_unless_its_config_says_no() {
        for (json, is_refund_material) in [("{}", true), (r#"{ "FFHMALAGOJK": false }"#, false)] {
            let params = ActionParams::parse(ActionKind::KillTrueIceGadget, &object(json));

            let expected = KillTrueIceGadgetParams { is_refund_material };
            assert_eq!(params, ActionParams::KillTrueIceGadget(expected));
        }
    }

    #[test]
    fn kill_self_reads_its_delay_type_and_drop_bans() {
        let params = ActionParams::parse(
            ActionKind::KillSelf,
            &object(
                r#"{ "$type": "KillSelf", "duration": 1.5, "killSelfType": "Disappear",
                     "FEFHBHCKEPE": true, "HGOINIMHFCJ": true, "KKIEMHEJMHG": true,
                     "banHPPercentageDrop": true }"#,
            ),
        );
        let expected = KillSelfParams {
            duration: 1.5,
            kill_self_type: KillSelfType::Disappear,
            ban_drop: true,
            creature_ban_drop: true,
            ban_hp_percentage_drop: true,
        };
        assert_eq!(params, ActionParams::KillSelf(expected));
        assert_eq!(KillSelfType::Disappear.code(), 2);
    }

    #[test]
    fn kill_self_reads_the_7_2_creature_kill_bool_apart_from_ban_drop() {
        let params = ActionParams::parse(
            ActionKind::KillSelf,
            &object(r#"{ "KKIEMHEJMHG": true, "PAMDEOCFNAE": true, "IEBEJGAKPIA": true }"#),
        );
        let expected = KillSelfParams {
            kill_self_type: KillSelfType::Normal,
            creature_ban_drop: true,
            ban_hp_percentage_drop: true,
            ..KillSelfParams::default()
        };
        assert_eq!(params, ActionParams::KillSelf(expected));
    }

    #[test]
    fn a_kill_self_without_a_type_is_normal_and_an_explicit_none_stays_none() {
        let plain = ActionParams::parse(ActionKind::KillSelf, &object("{}"));
        let normal = KillSelfParams {
            kill_self_type: KillSelfType::Normal,
            ..KillSelfParams::default()
        };

        assert_eq!(plain, ActionParams::KillSelf(normal));

        let none = ActionParams::parse(
            ActionKind::KillSelf,
            &object(r#"{ "killSelfType": "None" }"#),
        );
        assert_eq!(none, ActionParams::KillSelf(KillSelfParams::default()));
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
            kill_self_type: KillSelfType::Normal,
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
        assert_eq!(start.cost_energy_ratio, DynamicFloat::Const(1.0));
    }

    #[test]
    fn skill_start_reads_the_scrambled_energy_ratio() {
        let params = ActionParams::parse(
            ActionKind::AvatarSkillStart,
            &object(r#"{ "skillID": 11145, "NKOFINBNOOK": 0.0 }"#),
        );
        let ActionParams::SkillStart(start) = params else {
            panic!("{params:?}");
        };
        assert_eq!(start.cost_energy_ratio, DynamicFloat::Const(0.0));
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
    fn the_system_value_actions_read_their_keys() {
        let parse = |name: &str, json: &str| {
            ActionParams::parse(ActionKind::from_type(name), &object(json))
        };

        let level_co = parse(
            "SetSystemValueToOverrideMap",
            r#"{ "KKFCNNHEPEL": 30.0, "doOffStage": true, "key": "DamageSystemValue",
                 "type": "ElementLevelCo" }"#,
        );
        let expected = SystemValueParams {
            key: "DamageSystemValue".to_owned(),
            value_type: SystemValueType::ElementLevelCo,
            level: DynamicFloat::Const(30.0),
        };

        assert_eq!(level_co, ActionParams::SystemValue(Box::new(expected)));

        let derived = parse(
            "SetSystemValueToOverrideMap",
            r#"{ "key": "Shield", "type": "PlayerShieldLevelCo" }"#,
        );
        let ActionParams::SystemValue(derived) = derived else {
            panic!("{derived:?}");
        };

        assert_eq!(derived.level, DynamicFloat::Const(-1.0));

        let crystal = parse(
            "SetCrystalShieldHpToOverrideMap",
            r#"{ "overrideMapKey": "Player_Fire_Shield_Level_Ratio" }"#,
        );
        let expected = CrystalShieldHpParams {
            override_map_key: "Player_Fire_Shield_Level_Ratio".to_owned(),
        };

        assert_eq!(crystal, ActionParams::CrystalShieldHp(expected));
    }

    #[test]
    fn the_overgrow_damage_action_reads_its_trigger_and_none_when_absent() {
        let parse = |json: &str| {
            let kind = ActionKind::from_type("SetOvergrowDamgeToGlobalValue");
            ActionParams::parse(kind, &object(json))
        };

        let params = |trigger| {
            ActionParams::OvergrowDamage(OvergrowDamageParams { reaction_trigger_type: trigger })
        };

        assert_eq!(parse("{}"), params(OvergrowTrigger::None));
        assert_eq!(
            parse(r#"{ "reactionTriggerType": "Electric" }"#),
            params(OvergrowTrigger::Electric)
        );
        assert_eq!(
            parse(r#"{ "reactionTriggerType": "MushroomVariation" }"#),
            params(OvergrowTrigger::MushroomVariation)
        );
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
        let expected = TargetDistanceParams { key: "_Rush".to_owned(), is_xz: true };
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
        let expected = CrashDamageParams { key: "CrashDamageParam".to_owned() };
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
        let expected =
            |cd| ActionParams::AffixStart(AffixStartParams { equip_affix_data_id: 115401, cd });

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
                 "shieldHP": "Shield_HP_Delta", "shieldHPRatio": 0.5, "infiniteShield": true,
                 "shieldType": "Avatar_Rock", "amountByGetDamage": 0.1,
                 "childShieldModifierName": "Child", "healLimitedByCasterMaxHPRatio": 0.2,
                 "healLimitedByLocalCreatureMaxHPRatio": "Limit" }"#,
        );
        let expected = ShieldParams {
            shield_hp: DynamicFloat::Key(key_hash("Shield_HP_Delta")),
            shield_hp_ratio: DynamicFloat::Const(0.5),
            infinite_shield: true,
            cost_shield_ratio_name: "Cost".to_owned(),
            shield_angle: DynamicFloat::Const(360.0),
            shield_type: "Avatar_Rock".to_owned(),
            amount_by_get_damage: DynamicFloat::Const(0.1),
            child_shield_modifier_name: "Child".to_owned(),
            heal_limited_by_caster_max_hp_ratio: DynamicFloat::Const(0.2),
            heal_limited_by_local_creature_max_hp_ratio: DynamicFloat::Key(key_hash("Limit")),
        };

        assert_eq!(shield, MixinParams::Shield(Box::new(expected)));

        let main = parse(r#"{ "$type": "GlobalMainShieldMixin", "shieldOwner": "X" }"#);
        assert_eq!(main, MixinParams::Shield(Box::default()));

        let steer = parse(r#"{ "$type": "AvatarSteerByCameraMixin", "canReviveStamina": true }"#);
        assert_eq!(
            steer,
            MixinParams::Steer(SteerParams { can_revive_stamina: true })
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
        let expected = SwitchHealParams { ratio: DynamicFloat::Key(key_hash("Final")) };
        assert_eq!(switch, MixinParams::SwitchHeal(expected));
        for name in ["AvatarCombatMixin", "DebugMixin", "ShieldBarMixin"] {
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

    #[test]
    fn the_buff_share_cd_and_tag_actions_read_their_fields() {
        let parse = |name: &str, json: &str| {
            ActionParams::parse(ActionKind::from_type(name), &object(json))
        };

        let add = parse("AddServerBuff", r#"{ "sBuffId": 500101, "time": 1.5 }"#);
        let remove = parse(
            "RemoveServerBuff",
            r#"{ "isTeamBuff": true, "sBuffId": 500101, "target": "CurTeamAvatars" }"#,
        );
        let share = parse(
            "AvatarShareCDSkillStart",
            r#"{ "skillID": 20046, "shareCDType": 1 }"#,
        );
        let tag = parse(
            "ChangeTag",
            r#"{ "tag": "DarkNode", "isAdd": true, "LKDEJCOIJIA": true }"#,
        );
        let untag = parse("ChangeTag", r#"{ "tag": "DarkNode" }"#);

        let expected = ServerBuffParams { buff_id: 500101, time_s: 1.5, is_team_buff: false };
        assert_eq!(add, ActionParams::ServerBuff(expected));

        let expected = ServerBuffParams { buff_id: 500101, time_s: 0.0, is_team_buff: true };
        assert_eq!(remove, ActionParams::ServerBuff(expected));

        let expected = ShareCdSkillStartParams { skill_id: 20046, share_cd_type: 1 };
        assert_eq!(share, ActionParams::ShareCdSkillStart(expected));

        let expected =
            |is_add| ActionParams::Tag(ChangeTagParams { tag: "DarkNode".to_owned(), is_add });
        assert_eq!(tag, expected(true));
        assert_eq!(untag, expected(false));
    }

    #[test]
    fn modify_skill_cd_by_modifier_count_reads_its_skill_and_delta() {
        let object = object(
            r#"{ "$type": "ModifySkillCDByModifierCountMixin", "cdDelta": "cdDelta",
                 "modifierName": "Hurricane_Counter", "skillID": 10251, "targetType": "Self" }"#,
        );
        let kind = MixinKind::from_type(object["$type"].as_str().unwrap());

        let expected = ModifySkillCdByModifierCountParams {
            skill_id: 10251,
            cd_delta: DynamicFloat::Key(key_hash("cdDelta")),
        };

        assert_eq!(kind, MixinKind::ModifySkillCdByModifierCount);
        assert_eq!(
            MixinParams::parse(kind, &object),
            MixinParams::ModifySkillCdByModifierCount(expected)
        );
    }

    #[test]
    fn the_skill_cd_actions_read_their_fields_and_the_scrambled_share_cd_id() {
        let parse = |json: &str| {
            let object = object(json);
            let kind = ActionKind::from_type(object["$type"].as_str().unwrap());

            (kind, ActionParams::parse(kind, &object))
        };

        let clear = parse(r#"{ "$type": "ClearShareCD", "MGHCOOIHKFA": 20081 }"#);
        let modify = parse(
            r#"{ "$type": "ModifyAvatarSkillCD", "skillID": 10263, "skillSlot": [5],
                 "cdDelta": -1.5, "cdRatio": "CDRatio", "doOffStage": true,
                 "LJGDCEHKPDC": 6.0, "NHNGMHMKHFE": true }"#,
        );
        let bare = parse(r#"{ "$type": "ModifyAvatarSkillCD" }"#);

        let expected = ClearShareCdParams { share_cd_id: 20081 };
        assert_eq!(
            clear,
            (
                ActionKind::ClearShareCd,
                ActionParams::ClearShareCd(expected)
            )
        );

        let expected = ModifySkillCdParams {
            skill_id: 10263,
            skill_slot: vec![5],
            cd_delta: DynamicFloat::Const(-1.5),
            cd_ratio: DynamicFloat::Key(key_hash("CDRatio")),
        };

        let expected = ActionParams::ModifySkillCd(Box::new(expected));
        assert_eq!(modify, (ActionKind::ModifyAvatarSkillCd, expected));

        let expected = ActionParams::ModifySkillCd(Box::default());
        assert_eq!(bare, (ActionKind::ModifyAvatarSkillCd, expected));
    }

    #[test]
    fn the_item_and_cook_actions_read_their_fields() {
        let parse = |json: &str| {
            let object = object(json);
            let kind = ActionKind::from_type(object["$type"].as_str().unwrap());

            (kind, ActionParams::parse(kind, &object))
        };

        let use_item = parse(r#"{ "$type": "UseItem", "itemId": 100084, "itemNum": 1 }"#);
        let cook = parse(r#"{ "$type": "RequestEscoffierFood" }"#);

        let expected = UseItemParams { item_id: ItemId(100084), item_num: 1 };
        assert_eq!(
            use_item,
            (ActionKind::UseItem, ActionParams::UseItem(expected))
        );
        assert_eq!(cook, (ActionKind::RequestEscoffierFood, ActionParams::None));
    }

    #[test]
    fn the_regional_play_var_actions_read_their_var_and_value() {
        let parse = |json: &str| {
            let object = object(json);
            let kind = ActionKind::from_type(object["$type"].as_str().unwrap());

            (kind, ActionParams::parse(kind, &object))
        };

        let add = parse(
            r#"{ "$type": "AddRegionalPlayVarValue", "addValue": -1.0,
                 "target": "CurLocalAvatar", "varType": "LightStoneEnergy" }"#,
        );
        let set = parse(
            r#"{ "$type": "SetRegionalPlayVarValue", "varType": "LightStoneEnergy",
                 "varValue": 2.0 }"#,
        );

        let params = |var_value| {
            ActionParams::RegionalPlayVar(RegionalPlayVarParams {
                var_type: "LightStoneEnergy".to_owned(),
                var_value,
            })
        };

        assert_eq!(add, (ActionKind::AddRegionalPlayVarValue, params(-1.0)));
        assert_eq!(set, (ActionKind::SetRegionalPlayVarValue, params(2.0)));
    }

    #[test]
    fn the_train_call_action_is_a_server_kind_with_no_fields() {
        let object = object(r#"{ "$type": "CallPlayerSnezhnayaTrain" }"#);
        let kind = ActionKind::from_type("CallPlayerSnezhnayaTrain");

        assert_eq!(kind, ActionKind::CallPlayerSnezhnayaTrain);
        assert_eq!(ActionParams::parse(kind, &object), ActionParams::None);
    }

    #[test]
    fn the_avatar_capture_action_reads_its_capture_tags() {
        let linnea = object(
            r#"{ "$type": "CaptureAnimalByAvatar", "FMNOKOFIMDL": true,
                 "IICNFAPHEGO": [1001, 1002, 1003], "LMHFDLFCFKG": true,
                 "doOffStage": true, "target": "Other" }"#,
        );
        let bare = object(r#"{ "$type": "CaptureAnimalByAvatar" }"#);
        let kind = ActionKind::from_type("CaptureAnimalByAvatar");

        let tags = |capture_tags| ActionParams::CaptureTags(CaptureTagsParams { capture_tags });

        assert_eq!(kind, ActionKind::CaptureAnimalByAvatar);
        assert_eq!(
            ActionParams::parse(kind, &linnea),
            tags(vec![1001, 1002, 1003])
        );
        assert_eq!(ActionParams::parse(kind, &bare), tags(Vec::new()));
    }

    #[test]
    fn the_state_resistance_action_reads_its_list_states_and_ratio() {
        let parse = |json: &str| {
            let object = object(json);
            let kind = ActionKind::from_type(object["$type"].as_str().unwrap());

            (kind, ActionParams::parse(kind, &object))
        };

        let listed = parse(
            r#"{ "$type": "AttachAbilityStateResistance", "resistanceListID": 14002,
                 "resistanceBuffDebuffs": ["ElementFrozen", "Struggle"], "durationRatio": 0.4,
                 "canBeHandledOnRecover": true, "doOffStage": true }"#,
        );
        let bare =
            parse(r#"{ "$type": "AttachAbilityStateResistance", "resistanceListID": 11002 }"#);

        let expected = StateResistanceParams {
            resistance_list_id: 14002,
            resistance_buff_debuffs: vec![AbilityState::ElementFrozen, AbilityState::Struggle],
            duration_ratio: 0.4,
        };

        assert_eq!(
            listed,
            (
                ActionKind::AttachAbilityStateResistance,
                ActionParams::StateResistance(expected)
            )
        );

        let immune = StateResistanceParams {
            resistance_list_id: 11002,
            resistance_buff_debuffs: Vec::new(),
            duration_ratio: 1.0,
        };

        assert_eq!(bare.1, ActionParams::StateResistance(immune));
    }

    #[test]
    fn the_climate_actions_read_their_type_value_area_and_duration() {
        let parse = |json: &str| {
            let object = object(json);
            let kind = ActionKind::from_type(object["$type"].as_str().unwrap());

            (kind, ActionParams::parse(kind, &object))
        };

        let add = parse(r#"{ "$type": "AddClimateMeter", "climateType": "Cold", "value": -5.0 }"#);
        let untyped = parse(r#"{ "$type": "AddClimateMeter", "value": 2.5 }"#);
        let reset = parse(r#"{ "$type": "ResetClimateMeter" }"#);
        let weather = parse(
            r#"{ "$type": "ChangeEnviroWeather", "areaId": 2164, "climateType": 3,
                 "transDuration": 2.0 }"#,
        );

        let cold = ClimateMeterParams {
            climate_type: "Cold".to_owned(),
            value: DynamicFloat::Const(-5.0),
        };

        let normal = ClimateMeterParams {
            climate_type: "Normal".to_owned(),
            value: DynamicFloat::Const(2.5),
        };

        let rain = EnviroWeatherParams {
            area_id: 2164,
            climate_type: 3,
            trans_duration_s: 2.0,
        };

        assert_eq!(
            add,
            (
                ActionKind::AddClimateMeter,
                ActionParams::ClimateMeter(cold)
            )
        );
        assert_eq!(untyped.1, ActionParams::ClimateMeter(normal));
        assert_eq!(reset, (ActionKind::ResetClimateMeter, ActionParams::None));
        assert_eq!(
            weather,
            (
                ActionKind::ChangeEnviroWeather,
                ActionParams::EnviroWeather(rain)
            )
        );
    }

    #[test]
    fn the_lua_actions_read_their_call_type_and_params() {
        let parse = |name: &str, json: &str| {
            let params = ActionParams::parse(ActionKind::from_type(name), &object(json));
            let ActionParams::Lua(params) = params else {
                panic!("{params:?}");
            };

            *params
        };

        let call = parse(
            "ServerLuaCall",
            r#"{ "funcName": "EnableIntee", "luaCallType": "SpecificGroup", "isTarget": true,
                 "callParamList": [247501001], "paramNum": 2, "param1": 1.5,
                 "param2": "Count", "param3": 0.0 }"#,
        );
        let bare = parse("ServerLuaCall", r#"{ "funcName": "Go" }"#);
        let owner = parse("ServerLuaCall", r#"{ "luaCallType": "OwnerGadegt" }"#);
        let source_group = parse(
            "ServerLuaCall",
            r#"{ "luaCallType": "AbilityGroupSourceGroup" }"#,
        );
        let bank = parse(
            "ServerLuaCall",
            r#"{ "luaCallType": "LevelBankZoneContainsGroup" }"#,
        );
        let hidden = parse("ServerLuaCall", r#"{ "luaCallType": "MCNKKJDALNG" }"#);
        let event = parse(
            "ServerLuaTriggerEvent",
            r#"{ "luaCallType": "FromGroup", "sourceName": "loose", "param1": 2.0 }"#,
        );

        let expected = LuaCallParams {
            func_name: "EnableIntee".to_owned(),
            lua_call_type: LuaCallType::SpecificGroup,
            is_target: true,
            call_param_list: vec![247501001],
            param_num: 2,
            param1: DynamicFloat::Const(1.5),
            param2: DynamicFloat::Key(key_hash("Count")),
            param3: DynamicFloat::Const(0.0),
            ..LuaCallParams::default()
        };

        assert_eq!(call, expected);
        assert_eq!(bare.lua_call_type, LuaCallType::Gadget);
        assert_eq!(bare.param_num, 0);
        assert_eq!(owner.lua_call_type, LuaCallType::OwnerGadget);
        assert_eq!(
            source_group.lua_call_type,
            LuaCallType::AbilityGroupSourceGroup
        );
        assert_eq!(bank.lua_call_type, LuaCallType::LevelBankZoneContainsGroup);
        assert_eq!(hidden.lua_call_type, LuaCallType::Other);
        assert_eq!(event.source_name, "loose");
        assert_eq!(call.player_from, LuaCallPlayer::Sender);
        assert_eq!(event.lua_call_type, LuaCallType::FromGroup);
        assert_eq!(event.param1, DynamicFloat::Const(2.0));
    }

    #[test]
    fn a_lua_call_reads_its_table_of_named_params_under_either_versions_key() {
        let expected = BTreeMap::from([
            ("CreateType".to_owned(), DynamicFloat::Const(7.0)),
            ("posX".to_owned(), DynamicFloat::Key(key_hash("Pos_0"))),
        ]);

        for key in ["GOEAHHDNNGF", "MFBMMDJOKAL"] {
            let json = format!(r#"{{ "{key}": {{ "posX": "Pos_0", "CreateType": 7.0 }} }}"#);
            let kind = ActionKind::from_type("ServerLuaCall");
            let ActionParams::Lua(call) = ActionParams::parse(kind, &object(&json)) else {
                panic!("{key} does not parse");
            };

            assert_eq!(call.param_table, expected, "{key}");
        }
    }

    #[test]
    fn a_lua_call_reads_whose_player_it_is_for_under_either_versions_key() {
        for key in ["NAKCPKGMJHJ", "OODOCFMJLJK"] {
            let json = format!(r#"{{ "funcName": "Go", "{key}": "FromTarget" }}"#);
            let kind = ActionKind::from_type("ServerLuaCall");
            let ActionParams::Lua(params) = ActionParams::parse(kind, &object(&json)) else {
                panic!("{key} does not parse");
            };

            assert_eq!(params.player_from, LuaCallPlayer::FromTarget);
        }
    }

    #[test]
    fn a_state_change_reads_its_state_list_by_the_mode_beside_it() {
        // The states it starts from, of 0 and 202. 7.2 spells the mode's key another way.
        let cases = [
            (
                r#""HNKGPPNPIBK": "WhiteList", "fromStates": [0]"#,
                [true, false],
            ),
            (
                r#""EAKPMPCKEAG": "WhiteList", "fromStates": [0]"#,
                [true, false],
            ),
            (
                r#""HNKGPPNPIBK": "BlackList", "fromStates": [0]"#,
                [false, true],
            ),
            (r#""fromStates": [0]"#, [true, true]),
            (r#""HNKGPPNPIBK": "WhiteList""#, [true, true]),
        ];

        for (fields, starts) in cases {
            let json = format!(r#"{{ {fields}, "state": 201 }}"#);
            let change = ActionParams::parse(ActionKind::ChangeGadgetState, &object(&json));
            let ActionParams::GadgetState(params) = change else {
                panic!("not a state change: {change:?}");
            };

            assert_eq!(params.state, 201, "{fields}");
            assert_eq!(
                [0, 202].map(|state| params.starts_from(state)),
                starts,
                "{fields}"
            );
        }
    }

    #[test]
    fn a_7_2_summon_reads_its_alive_by_owner_key() {
        let parse = |json: &str| {
            let summon = ActionParams::parse(ActionKind::Summon, &object(json));
            let ActionParams::Summon(params) = summon else {
                panic!("not a summon: {summon:?}");
            };

            params
        };

        let alive = parse(
            r#"{ "monsterID": 26060301, "summonTag": 26060301, "ODMJLJOHHCN": true,
                 "PJEGBFJJDOB": true, "sightGroupWithOwner": true }"#,
        );
        let fail_branch = parse(
            r#"{ "monsterID": 26060301, "summonTag": 26060301, "ODMJLJOHHCN": true,
                 "sightGroupWithOwner": true }"#,
        );

        assert!(alive.alive_by_owner);
        assert!(!fail_branch.alive_by_owner);
        assert!(!alive.has_drop);
    }

    #[test]
    fn a_7_2_summon_reads_its_affix_list_and_level_delta_keys() {
        let summon = ActionParams::parse(
            ActionKind::Summon,
            &object(
                r#"{ "monsterID": 30011292, "summonTag": 30011292, "PJEGBFJJDOB": true,
                     "DBHGLFOFDIE": [62405, 62432], "PGPKECLLGBH": 2 }"#,
            ),
        );
        let ActionParams::Summon(params) = summon else {
            panic!("not a summon: {summon:?}");
        };

        assert_eq!(params.affix_list, [62405, 62432]);
        assert_eq!(params.level_delta, 2);
    }

    #[test]
    fn a_summon_level_delta_that_is_not_an_integer_stays_a_summon() {
        let parse = |delta: &str| {
            let json = format!(r#"{{ "monsterID": 30011292, "PGPKECLLGBH": {delta} }}"#);
            let summon = ActionParams::parse(ActionKind::Summon, &object(&json));
            let ActionParams::Summon(params) = summon else {
                panic!("not a summon: {summon:?}");
            };

            params.level_delta
        };

        assert_eq!(parse(r#""%SummonLevel""#), 0);
        assert_eq!(parse(r#""3""#), 3);
        assert_eq!(parse("2.5"), 2);
        assert_eq!(parse("-4"), -4);
        assert_eq!(parse("null"), 0);
        assert_eq!(parse("true"), 0);
    }

    #[test]
    fn a_summon_affix_list_skips_null_and_negative_entries() {
        let summon = ActionParams::parse(
            ActionKind::Summon,
            &object(r#"{ "monsterID": 30011292, "DBHGLFOFDIE": [62405, null, -1, 62432] }"#),
        );
        let ActionParams::Summon(params) = summon else {
            panic!("not a summon: {summon:?}");
        };

        assert_eq!(params.affix_list, [62405, 62432]);
    }

    #[test]
    fn the_gadget_and_equip_part_actions_read_their_fields() {
        let parse = |name: &str, json: &str| {
            ActionParams::parse(ActionKind::from_type(name), &object(json))
        };

        let gadget = parse(
            "CreateGadget",
            r#"{ "PFNAPOHLIJJ": { "SGV_Door": 31.0, "SGV_Size": "SGV_Own" },
                 "gadgetID": 42115003, "campID": 1001, "campTargetType": "Enemy",
                 "byServer": true, "ownerIsTarget": true, "lifeByOwnerIsAlive": true,
                 "lifeByOwnerV2": true, "sightGroupWithOwner": true,
                 "born": { "$type": "ConfigBornBySelf" }, "ADADIMJGCNE": true }"#,
        );
        let platform = parse(
            "CreateMovingPlatform",
            r#"{ "gadgetID": 42005015, "campTargetType": "Self", "enableRotationOffset": true }"#,
        );
        let summon = parse(
            "Summon",
            r#"{ "monsterID": 24811102, "summonTag": 24811102, "bornSlotIndex": 2,
                 "sightGroupWithOwner": true, "PJEGBFJJDOB": true, "faceToTarget": "Self",
                 "PFNAPOHLIJJ": { "SGV_Shadow": 1.0 } }"#,
        );
        let kill = parse(
            "KillServerGadget",
            r#"{ "gadgetInfo": { "configID": 73141009, "topLimit": 1 } }"#,
        );
        let drop = parse(
            "TriggerDropEquipParts",
            r#"{ "dropAll": true, "equipParts": ["equip01"] }"#,
        );
        let throw = parse(
            "TriggerThrowEquipPart",
            r#"{ "born": { "$type": "ConfigBornBySelf" }, "equipPart": "equip03" }"#,
        );
        let swap = parse(
            "TriggerCreateGadgetToEquipPart",
            r#"{ "equipPart": "equip02", "gadgetID": 50008006 }"#,
        );

        let expected = CreateGadgetParams {
            gadget_id: GadgetId(42115003),
            camp_id: 1001,
            camp_target_type: CampTargetType::Enemy,
            by_server: true,
            owner_is_target: true,
            life_by_owner_is_alive: true,
            life_by_owner_v2: true,
            sight_group_with_owner: true,
            enable_rotation_offset: false,
            start_values: [
                ("SGV_Door".to_owned(), DynamicFloat::Const(31.0)),
                (
                    "SGV_Size".to_owned(),
                    DynamicFloat::Key(key_hash("SGV_Own")),
                ),
            ]
            .into(),
        };

        assert_eq!(gadget, ActionParams::CreateGadget(Box::new(expected)));

        let expected = CreateGadgetParams {
            gadget_id: GadgetId(42005015),
            camp_target_type: CampTargetType::Self_,
            enable_rotation_offset: true,
            ..CreateGadgetParams::default()
        };

        assert_eq!(platform, ActionParams::CreateGadget(Box::new(expected)));

        let expected = SummonParams {
            monster_id: MonsterId(24811102),
            summon_tag: 24811102,
            born_slot_index: 2,
            sight_group_with_owner: true,
            alive_by_owner: true,
            start_values: [("SGV_Shadow".to_owned(), DynamicFloat::Const(1.0))].into(),
            ..SummonParams::default()
        };

        assert_eq!(summon, ActionParams::Summon(Box::new(expected)));

        let expected = KillServerGadgetParams { gadget_id: GadgetId(73141009) };
        assert_eq!(kill, ActionParams::KillServerGadget(expected));

        let expected = DropEquipPartsParams {
            drop_all: true,
            equip_parts: vec!["equip01".to_owned()],
        };

        assert_eq!(drop, ActionParams::DropEquipParts(expected));

        let expected = EquipPartParams {
            equip_part: "equip03".to_owned(),
            gadget_id: GadgetId(0),
        };

        assert_eq!(throw, ActionParams::EquipPart(expected));

        let expected = EquipPartParams {
            equip_part: "equip02".to_owned(),
            gadget_id: GadgetId(50008006),
        };

        assert_eq!(swap, ActionParams::EquipPart(expected));
    }

    #[test]
    fn the_gadget_mixins_read_their_fields() {
        let parse = |json: &str| {
            let object = object(json);
            let kind = MixinKind::from_type(object["$type"].as_str().unwrap());

            (kind, MixinParams::parse(kind, &object))
        };

        let on_kill = parse(
            r#"{ "$type": "ServerCreateGadgetOnKillMixin", "campID": 4001,
                 "campTargetType": "Alliance", "gadgetIDList": [42005027, 42005028],
                 "randomCreate": true }"#,
        );

        let expected = CreateGadgetOnKillParams {
            gadget_ids: vec![GadgetId(42005027), GadgetId(42005028)],
            camp_id: 4001,
            camp_target_type: CampTargetType::Alliance,
            random_create: true,
        };

        assert_eq!(
            on_kill,
            (
                MixinKind::ServerCreateGadgetOnKill,
                MixinParams::CreateGadgetOnKill(expected)
            )
        );

        let finish = parse(
            r#"{ "$type": "ServerFinishWatcherMixin", "watcherId": 82274,
                 "predicatesForeach": [{ "$type": "MAIFOIJIGLM", "DLGKMPJGJDN": 82273 }] }"#,
        );
        let expected = FinishWatcherParams { watcher_id: 82274 };
        assert_eq!(
            finish,
            (
                MixinKind::ServerFinishWatcher,
                MixinParams::FinishWatcher(expected)
            )
        );
        for (name, kind) in [
            (
                "FieldEntityCountChangeMixin",
                MixinKind::FieldEntityCountChange,
            ),
            ("ScenePropSyncMixin", MixinKind::ScenePropSync),
            ("MoveStateMixin", MixinKind::MoveState),
            ("OperateEntityMixin", MixinKind::OperateEntity),
            ("PartMoveMixin", MixinKind::PartMove),
            ("WindSeedSpawnerMixin", MixinKind::WindSeedSpawner),
        ] {
            let parsed = parse(&format!(r#"{{ "$type": "{name}", "tileName": "X" }}"#));
            assert_eq!(parsed, (kind, MixinParams::None));
        }

        let updated = parse(
            r#"{ "$type": "ServerUpdateGlobalValueMixin", "key": "_CHECK_FIRE_BULLET",
                 "maxValue": 2.0, "minValue": 0.0, "useLimitRange": true }"#,
        );
        let expected = UpdatedValueParams { key: "_CHECK_FIRE_BULLET".to_owned() };
        let kind = MixinKind::ServerUpdateGlobalValue;
        assert_eq!(updated, (kind, MixinParams::UpdatedValue(expected)));

        let ball = parse(
            r#"{ "$type": "HumanDragonCollabPickPhlogistonBallMixin", "PHPBJNLNFGJ": 70331081,
                 "attachPoint": "ElementAbsorb" }"#,
        );
        let unnamed = parse(r#"{ "$type": "HumanDragonCollabPickPhlogistonBallMixin" }"#);

        let expected = PickPhlogistonBallParams { ball_gadget: GadgetId(70331081) };
        let kind = MixinKind::HumanDragonCollabPickPhlogistonBall;
        assert_eq!(ball, (kind, MixinParams::PickPhlogistonBall(expected)));
        assert_eq!(unnamed, (kind, MixinParams::Invalid));
    }

    #[test]
    fn the_frigid_mixins_read_their_speed_cost_type_priority_and_ratio() {
        let parse = |json: &str| {
            let object = object(json);
            let kind = MixinKind::from_type(object["$type"].as_str().unwrap());

            (kind, MixinParams::parse(kind, &object))
        };

        let cost = parse(
            r#"{ "$type": "ChangeSnezhnayaFrigidVarMixin", "NCLCCLKGFMH": 1.0, "speed": 3.0,
                 "priority": "Level_1" }"#,
        );
        let set = parse(
            r#"{ "$type": "ChangeSnezhnayaFrigidVarMixin", "DIGOOGMLKFG": true,
                 "MEMACNMBBDG": "Set", "priority": "Level_5", "speed": "GV_CurElectric" }"#,
        );
        let resist = parse(r#"{ "$type": "ResistSnezhnayaFrigidMixin", "ratio": -999.0 }"#);
        let frigid = parse(r#"{ "$type": "SnezhnayaFrigidMixin" }"#);

        let cost_params = ChangeFrigidParams {
            speed: DynamicFloat::Const(3.0),
            cost_type: FrigidCostType::Cost,
            priority: FrigidPriority::Level1,
        };

        assert_eq!(
            cost,
            (
                MixinKind::ChangeSnezhnayaFrigidVar,
                MixinParams::ChangeFrigid(cost_params)
            )
        );

        let set_params = ChangeFrigidParams {
            speed: DynamicFloat::Key(key_hash("GV_CurElectric")),
            cost_type: FrigidCostType::Set,
            priority: FrigidPriority::Level5,
        };

        assert_eq!(set.1, MixinParams::ChangeFrigid(set_params));

        let unranked = parse(r#"{ "$type": "ChangeSnezhnayaFrigidVarMixin", "speed": 1.0 }"#);
        let MixinParams::ChangeFrigid(unranked) = unranked.1 else {
            panic!("{unranked:?}");
        };

        assert_eq!(unranked.priority, FrigidPriority::Level0);

        let resist_params = ResistFrigidParams { ratio: DynamicFloat::Const(-999.0) };
        assert_eq!(
            resist,
            (
                MixinKind::ResistSnezhnayaFrigid,
                MixinParams::ResistFrigid(resist_params)
            )
        );
        assert_eq!(frigid, (MixinKind::SnezhnayaFrigid, MixinParams::None));
    }

    #[test]
    fn nod_krais_holds_read_their_id_and_their_tag() {
        let parse = |json: &str| {
            let object = object(json);

            MixinParams::parse(
                MixinKind::from_type(object["$type"].as_str().unwrap()),
                &object,
            )
        };

        let magnet = parse(
            r#"{ "$type": "SingleMagnetMixin", "GDHGCIALKJE": "SGV_NK_SingleMag_OccupyTarget_",
                 "id": 2 }"#,
        );
        let stand = parse(
            r#"{ "$type": "PluginMoveAbsorberGadgetMixin", "GDHGCIALKJE": "SGV_Occupy_Target",
                 "id": 1 }"#,
        );
        let nameless = parse(r#"{ "$type": "SingleMagnetMixin" }"#);
        assert_eq!(magnet, MixinParams::HoldSlot(HoldSlotParams { id: 2 }));
        assert_eq!(stand, MixinParams::HoldSlot(HoldSlotParams { id: 1 }));
        assert_eq!(nameless, MixinParams::Invalid);

        let skill = parse(r#"{ "$type": "AbsorbThrowMixin", "CNJFGJPKOOI": 0.0 }"#);
        let moon = parse(r#"{ "$type": "AbsorbThrowMixin", "IMMAELEKFMN": "LunarisThrow" }"#);
        assert_eq!(skill, MixinParams::Carry(CarryParams::default()));
        let tag = "LunarisThrow".to_owned();
        assert_eq!(moon, MixinParams::Carry(CarryParams { tag }));
    }

    #[test]
    fn nod_krais_actions_read_their_amounts_and_their_tag() {
        let parse = |json: &str| {
            let object = object(json);

            ActionParams::parse(
                ActionKind::from_type(object["$type"].as_str().unwrap()),
                &object,
            )
        };

        let spent = parse(
            r#"{ "$type": "ChangeMagnetPower", "FKALNNBHEHM": true, "MEMACNMBBDG": "Set",
                 "value": 0.0 }"#,
        );
        let drained = parse(r#"{ "$type": "SetLunarisLevel", "IINIHLBKECH": -1.0 }"#);
        let dropped =
            parse(r#"{ "$type": "ForceCancelTeamAbsorbThrow", "IMMAELEKFMN": "LunarisThrow" }"#);

        let power = MagnetPowerParams {
            value: DynamicFloat::Const(0.0),
            cost_type: FrigidCostType::Set,
        };
        assert_eq!(spent, ActionParams::MagnetPower(power));
        let level = DynamicFloat::Const(-1.0);
        assert_eq!(
            drained,
            ActionParams::LunarisLevel(LunarisLevelParams { level })
        );
        let tag = "LunarisThrow".to_owned();
        assert_eq!(dropped, ActionParams::Carry(CarryParams { tag }));
    }

    #[test]
    fn the_change_phlogiston_mixin_reads_its_speed_cost_type_interval_and_target() {
        let parse = |json: &str| {
            let object = object(json);
            let kind = MixinKind::from_type(object["$type"].as_str().unwrap());

            (kind, MixinParams::parse(kind, &object))
        };

        let team = parse(
            r#"{ "$type": "ChangePhlogistonMixin", "targetType": "Team",
                 "speed": ["PhlogistonCost_Water", "NyxCost_Normal", "MUL"] }"#,
        );
        let ticked =
            parse(r#"{ "$type": "ChangePhlogistonMixin", "NCLCCLKGFMH": 0.1, "speed": 9.0 }"#);
        let added =
            parse(r#"{ "$type": "ChangePhlogistonMixin", "MEMACNMBBDG": "Add", "speed": 30.0 }"#);

        let MixinParams::ChangePhlogiston(team) = team.1 else {
            panic!("{team:?}");
        };

        assert_eq!(team.target_type, PhlogistonTarget::Team);
        assert_eq!(team.cost_type, FrigidCostType::Cost);
        assert_eq!(team.interval, 0.3);

        let expected = ChangePhlogistonParams {
            speed: DynamicFloat::Const(9.0),
            cost_type: FrigidCostType::Cost,
            interval: 0.1,
            target_type: PhlogistonTarget::Auto,
        };

        assert_eq!(
            ticked,
            (
                MixinKind::ChangePhlogiston,
                MixinParams::ChangePhlogiston(expected)
            )
        );

        let MixinParams::ChangePhlogiston(added) = added.1 else {
            panic!("{added:?}");
        };

        assert_eq!(added.cost_type, FrigidCostType::Add);
    }

    #[test]
    fn the_change_phlogiston_action_reads_its_value_cost_type_and_target() {
        let parse = |json: &str| {
            let object = object(json);
            let kind = ActionKind::from_type(object["$type"].as_str().unwrap());

            (kind, ActionParams::parse(kind, &object))
        };

        let spent = parse(
            r#"{ "$type": "ChangePhlogiston", "doOffStage": true, "targetType": "Team",
                 "value": ["CostPhlogistonSpeed_SprintBS", 0.2, "MUL"] }"#,
        );
        let added =
            parse(r#"{ "$type": "ChangePhlogiston", "MEMACNMBBDG": "Add", "value": 16.0 }"#);

        let ActionParams::ChangePhlogiston(spent) = spent.1 else {
            panic!("{spent:?}");
        };

        assert_eq!(spent.cost_type, FrigidCostType::Cost);
        assert_eq!(spent.target_type, PhlogistonTarget::Team);

        let expected = ChangePhlogistonActionParams {
            value: DynamicFloat::Const(16.0),
            cost_type: FrigidCostType::Add,
            target_type: PhlogistonTarget::Auto,
        };

        assert_eq!(
            added,
            (
                ActionKind::ChangePhlogiston,
                ActionParams::ChangePhlogiston(expected)
            )
        );
    }

    #[test]
    fn the_area_level_override_mixin_reads_its_7_2_levels_and_flags() {
        let object = object(
            r#"{ "$type": "AreaLevelOverrideMixin", "DIBHNMPHEKA": 20, "IAMCMEKCMII": true,
                 "JJGNJAJMCOL": true, "KKFOFBIAFKN": 3 }"#,
        );
        let kind = MixinKind::from_type(object["$type"].as_str().unwrap());
        let unlisted = self::object(r#"{ "$type": "AreaLevelOverrideMixin", "DIBHNMPHEKA": 7 }"#);

        let listed = AreaLevelOverrideParams {
            world_level: 3,
            level: 20,
            listed: true,
            sets_world_level: true,
        };

        assert_eq!(kind, MixinKind::AreaLevelOverride);
        assert_eq!(
            MixinParams::parse(kind, &object),
            MixinParams::AreaLevelOverride(listed)
        );

        let unlisted_params =
            AreaLevelOverrideParams { level: 7, ..AreaLevelOverrideParams::default() };
        assert_eq!(
            MixinParams::parse(kind, &unlisted),
            MixinParams::AreaLevelOverride(unlisted_params)
        );
    }

    #[test]
    fn the_resist_climate_mixin_reads_its_filters_with_the_data_defaults() {
        let parse = |json: &str| {
            let object = object(json);
            let kind = MixinKind::from_type(object["$type"].as_str().unwrap());

            (kind, MixinParams::parse(kind, &object))
        };

        let resist = parse(
            r#"{ "$type": "ResistClimateMixin", "climateTypes": ["Cold"], "source": "Climate",
                 "ratio": "ResistClimateRatio", "trend": "Rise", "type": "Current" }"#,
        );
        let bare = parse(r#"{ "$type": "ResistClimateMixin", "ratio": -0.5 }"#);
        let expected = ResistClimateParams {
            climate_types: vec!["Cold".to_owned()],
            source: ClimateSourceType::Climate,
            trend: ClimateTrendType::Rise,
            ratio: DynamicFloat::Key(key_hash("ResistClimateRatio")),
            stage: AvatarStageType::Current,
        };

        let defaults = ResistClimateParams {
            ratio: DynamicFloat::Const(-0.5),
            ..ResistClimateParams::default()
        };

        assert_eq!(
            resist,
            (
                MixinKind::ResistClimate,
                MixinParams::ResistClimate(expected)
            )
        );
        assert_eq!(bare.1, MixinParams::ResistClimate(defaults.clone()));
        assert_eq!(
            (defaults.source, defaults.trend, defaults.stage),
            (
                ClimateSourceType::All,
                ClimateTrendType::All,
                AvatarStageType::Both
            )
        );
    }
}
