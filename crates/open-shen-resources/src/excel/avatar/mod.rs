pub(crate) mod rename;
pub(crate) mod training;

use open_shen_types::{
    AvatarId, DropId, ElementType, FightProp, ItemCount, ItemId, QuestId, RewardId, SkillDepotId,
    SkillId, WeaponType,
};
use serde::{Deserialize, Deserializer};

use crate::excel::item_counts;
use crate::index::PathHash;
use crate::table::Row;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarRow {
    pub id: AvatarId,
    pub quality_type: QualityType,
    pub skill_depot_id: SkillDepotId,
    pub cand_skill_depot_ids: Vec<SkillDepotId>,
    pub weapon_type: WeaponType,
    pub initial_weapon: ItemId,
    pub hp_base: f32,
    pub attack_base: f32,
    pub defense_base: f32,
    pub critical: f32,
    pub critical_hurt: f32,
    pub charge_efficiency: f32,
    pub prop_grow_curves: Vec<PropGrowCurve>,
    pub avatar_promote_id: u32,
    /// Promote levels whose rewards are `avatar_promote_reward_id_list`, by position.
    pub avatar_promote_reward_level_list: Vec<u32>,
    pub avatar_promote_reward_id_list: Vec<RewardId>,
    pub combat_config_hash: PathHash,
    pub prefab_path_hash: PathHash,
    pub prefab_path_remote_hash: PathHash,
    pub controller_path_hash: PathHash,
    pub controller_path_remote_hash: PathHash,
    /// Stamina points regained per second. Every 7.2 row says 25.
    pub stamina_recover_speed: f32,
    /// A `FeatureTagGroupExcelConfigData` group. 0 is none.
    #[serde(rename = "featureTagGroupID")]
    pub feature_tag_group_id: u32,
    pub avatar_identity_type: AvatarIdentityType,
    pub use_type: AvatarUseType,
    /// The client's sprite name, such as `UI_AvatarIcon_Albedo`.
    pub icon_name: String,
}

impl AvatarRow {
    /// Shipped roster only: variants like 10000904 borrow another avatar's feature tag.
    pub fn is_playable(&self) -> bool {
        self.use_type == AvatarUseType::Formal && self.feature_tag_group_id == self.id.0
    }
}

/// Test, abandoned and blank rows all read as `Other`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum AvatarUseType {
    #[serde(rename = "AVATAR_FORMAL")]
    Formal,
    #[default]
    #[serde(other)]
    Other,
}

/// The data leaves `MASTER`, the enum's 0, out, so the two travelers carry no value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum AvatarIdentityType {
    #[default]
    #[serde(rename = "AVATAR_IDENTITY_MASTER")]
    Master,
    #[serde(rename = "AVATAR_IDENTITY_NORMAL")]
    Normal,
    #[serde(other)]
    Unknown,
}

/// `QUALITY_ORANGE` and `QUALITY_ORANGE_SP` are five-star.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum QualityType {
    #[default]
    #[serde(rename = "QUALITY_NONE")]
    None,
    #[serde(rename = "QUALITY_WHITE")]
    White,
    #[serde(rename = "QUALITY_GREEN")]
    Green,
    #[serde(rename = "QUALITY_BLUE")]
    Blue,
    #[serde(rename = "QUALITY_PURPLE")]
    Purple,
    #[serde(rename = "QUALITY_ORANGE")]
    Orange,
    #[serde(rename = "QUALITY_ORANGE_SP")]
    OrangeSp,
    #[serde(other)]
    Unknown,
}

impl QualityType {
    /// An unknown name reads as `QUALITY_NONE`.
    pub const fn code(self) -> u32 {
        match self {
            Self::None | Self::Unknown => 0,
            Self::White => 1,
            Self::Green => 2,
            Self::Blue => 3,
            Self::Purple => 4,
            Self::Orange => 5,
            Self::OrangeSp => 105,
        }
    }
}

/// `{"type": "FIGHT_PROP_BASE_HP", "growCurve": "GROW_CURVE_HP_S5"}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PropGrowCurve {
    #[serde(rename = "type")]
    pub prop_type: FightProp,
    pub grow_curve: String,
}

/// Id lists keep the dump's 0 slots: a slot's position is its meaning.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarSkillDepotRow {
    pub id: SkillDepotId,
    pub skills: Vec<SkillId>,
    pub sub_skills: Vec<SkillId>,
    pub energy_skill: SkillId,
    pub talents: Vec<u32>,
    #[serde(deserialize_with = "proud_skill_opens")]
    pub inherent_proud_skill_opens: Vec<InherentProudSkillOpen>,
    /// 7.2 and 7.3 scramble the key. Located by its values.
    #[serde(alias = "LHFOOPMJHBN", deserialize_with = "special_proud_skill_opens")]
    pub special_proud_skill_opens: Vec<SpecialProudSkillOpen>,
    #[serde(deserialize_with = "non_empty_names")]
    pub extra_abilities: Vec<String>,
    pub leader_talent: u32,
    pub skill_depot_ability_group: String,
}

/// The energy skill sits at slot 5 and sub skills at slot 0.
const ENERGY_SKILL_SLOT: u32 = 5;
const SUB_SKILL_SLOT: u32 = 0;

impl AvatarSkillDepotRow {
    /// Each skill and its slot, `skills[i]` at `i + 1`. Zeros skipped.
    pub fn skill_slots(&self) -> Vec<(SkillId, u32)> {
        let energy = [(self.energy_skill, ENERGY_SKILL_SLOT)];
        let skills = (1..).zip(&self.skills).map(|(slot, skill)| (*skill, slot));
        let subs = self.sub_skills.iter().map(|skill| (*skill, SUB_SKILL_SLOT));

        energy
            .into_iter()
            .chain(skills)
            .chain(subs)
            .filter(|(skill, _)| skill.0 != 0)
            .collect()
    }

    /// Whether a special proud skill opens once `quest` is finished.
    pub fn waits_on(&self, quest: QuestId) -> bool {
        self.special_proud_skill_opens
            .iter()
            .any(|open| open.quest_ids.contains(&quest))
    }
}

/// `{"proudSkillGroupId": 222, "needAvatarPromoteLevel": 4}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InherentProudSkillOpen {
    pub proud_skill_group_id: u32,
    pub need_avatar_promote_level: u32,
}

/// Drops the `{}` entries the dump pads `inherentProudSkillOpens` with, up to five.
fn proud_skill_opens<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<InherentProudSkillOpen>, D::Error> {
    let mut opens = Vec::<InherentProudSkillOpen>::deserialize(deserializer)?;
    opens.retain(|open| open.proud_skill_group_id != 0);

    Ok(opens)
}

/// `{"proudSkillGroupId": 8651, "IPCOMNMKAGB": [7469504]}`, opened by finished quests.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SpecialProudSkillOpen {
    pub proud_skill_group_id: u32,
    /// The first key is 7.2's, the second 7.3's.
    #[serde(alias = "HGNPCIHMABD", alias = "IPCOMNMKAGB")]
    pub quest_ids: Vec<QuestId>,
}

/// Drops the `{}` padding, and any entry whose quests the pack doesn't name.
fn special_proud_skill_opens<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<SpecialProudSkillOpen>, D::Error> {
    let mut opens = Vec::<SpecialProudSkillOpen>::deserialize(deserializer)?;
    opens.retain(|open| open.proud_skill_group_id != 0 && !open.quest_ids.is_empty());

    Ok(opens)
}

fn non_empty_names<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    let mut names = Vec::<String>::deserialize(deserializer)?;
    names.retain(|name| !name.is_empty());

    Ok(names)
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarSkillRow {
    pub id: SkillId,
    pub proud_skill_group_id: u32,
    pub ability_name: String,
    pub cost_elem_type: ElementType,
    pub cost_elem_val: f32,
    pub max_charge_num: u32,
    pub cost_stamina: f32,
    #[serde(rename = "cdTime")]
    pub cd_time_s: f32,
    #[serde(rename = "ignoreCDMinusRatio")]
    pub ignore_cd_minus_ratio: bool,
    /// Skills sharing a non-zero slot take one `ModifyAvatarSkillCD` together.
    pub cd_slot: u32,
    /// A `ShareCDExcelConfigData` id. 7.2 scrambles the key, located by its values.
    #[serde(rename = "shareCDID", alias = "MGHCOOIHKFA")]
    pub share_cd_id: u32,
    /// 7.2 scrambles the three special energy keys. Matched by value.
    #[serde(alias = "DLHLHKFPKDI")]
    pub special_energy_cost_type: SpecialEnergyType,
    /// The gauge's size: 200 for Mavuika, 100 for Skirk.
    #[serde(alias = "GCDLBAKIMND")]
    pub special_energy_cost_max: f32,
    /// What the burst needs to start: 100 for Mavuika, 50 for Skirk.
    #[serde(alias = "KMGPLDMAFNC")]
    pub special_energy_cost_start: f32,
    /// A saved cooldown is restored only on these skills.
    pub need_store: bool,
}

/// A burst that fills its own gauge instead of the element's energy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum SpecialEnergyType {
    #[default]
    #[serde(rename = "SPECIAL_ENERGY_NONE")]
    None,
    #[serde(rename = "SPECIAL_ENERGY_MAVUIKA")]
    Mavuika,
    #[serde(rename = "SPECIAL_ENERGY_SKIRK")]
    Skirk,
    #[serde(other)]
    Unknown,
}

/// One level of every grow curve.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarCurveRow {
    pub level: u32,
    pub curve_infos: Vec<CurveInfo>,
}

/// `{"type": "GROW_CURVE_HP_S5", "arith": "ARITH_MULTI", "value": 8.739}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CurveInfo {
    #[serde(rename = "type")]
    pub grow_curve: String,
    pub value: f32,
}

impl AvatarCurveRow {
    pub fn value(&self, grow_curve: &str) -> Option<f32> {
        self.curve_infos
            .iter()
            .find(|info| info.grow_curve == grow_curve)
            .map(|info| info.value)
    }
}

/// The exp to go from `level` to the next one.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarLevelRow {
    pub level: u32,
    pub exp: u32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarPromoteRow {
    pub avatar_promote_id: u32,
    pub promote_level: u32,
    pub add_props: Vec<AddProp>,
    /// What reaching this promote level costs, Mora apart.
    #[serde(deserialize_with = "item_counts")]
    pub cost_items: Vec<ItemCount>,
    pub scoin_cost: u32,
    pub unlock_max_level: u32,
    pub required_player_level: u32,
}

/// `{"propType": "FIGHT_PROP_BASE_HP", "value": 858.255}`.
///
/// The value is omitted when zero.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AddProp {
    pub prop_type: FightProp,
    pub value: f32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarCostumeRow {
    pub skin_id: u32,
    pub character_id: AvatarId,
    pub item_id: ItemId,
    pub is_default: bool,
    /// Owned by every player from login.
    pub is_default_unlock: bool,
}

/// A permanent prop an item adds to the player's own avatar.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AvatarExtraPropRow {
    pub id: u32,
    #[serde(
        rename = "extraProps",
        alias = "ELFNAOBKMPA",
        deserialize_with = "extra_props"
    )]
    pub extra_props: Vec<ExtraProp>,
    /// Uses past this many add nothing.
    #[serde(rename = "maxCount", alias = "OJLPEBLFIHA")]
    pub max_count: u32,
}

/// `{"propType": "FIGHT_PROP_BASE_ATTACK", "propValue": 3}`, added once per use.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExtraProp {
    pub prop_type: FightProp,
    pub prop_value: f32,
}

/// The dump pads the list with `{}` entries.
fn extra_props<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<ExtraProp>, D::Error> {
    let mut props = Vec::<ExtraProp>::deserialize(deserializer)?;
    props.retain(|prop| prop.prop_type != FightProp::None);

    Ok(props)
}

/// The outfit a trial of `avatar_id` wears when its row names none.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarReplaceCostumeRow {
    pub avatar_id: AvatarId,
    pub replace_costume_id: u32,
}

/// A wind glider the player can own and every avatar can wear.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AvatarFlycloakRow {
    /// Packs built before the name map carry the 7.2 dump's scrambled key.
    #[serde(rename = "flycloakId", alias = "FLEHHGDBLBH")]
    pub flycloak_id: u32,
}

/// A 7.2 extra level step past 90, keyed by `fromLevel`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarExtraLevelRow {
    pub from_level: u32,
    pub to_level: u32,
    #[serde(deserialize_with = "item_counts")]
    pub cost_items: Vec<ItemCount>,
}

/// A 7.2 trace effect.
///
/// Its id is the `itemId` that unlocks it.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarTraceEffectRow {
    pub item_id: ItemId,
    pub avatar_id: AvatarId,
}

/// A 7.2 weapon skin, keyed by `weaponSkinId`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarWeaponSkinRow {
    /// Packs built before the name map carry the 7.2 dump's scrambled key.
    #[serde(alias = "FBONEHOCBGM")]
    pub weapon_skin_id: u32,
    pub item_id: ItemId,
    pub weapon_type: WeaponType,
}

/// A trial avatar: the client's columns, then the server-only 3.4 loadout ones the pack seeds.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrialAvatarRow {
    pub trial_avatar_id: u32,
    /// `[avatar_id, level]`.
    pub trial_avatar_param_list: Vec<u32>,
    pub is_dynamic_level: bool,
    /// 0 wears the default outfit.
    pub specified_costume_id: u32,
    /// 0 for the avatar row's depot, the avatar id for the traveler's current one, 2 to 8 for the n-th.
    pub trial_skill_depot_id: u32,
    /// `[weapon_id, level]`. Empty on a row the seed never reached, which takes the template.
    pub trial_weapon_param_list: Vec<u32>,
    pub trial_reliquary_list: Vec<u32>,
    /// 1-based positions in the depot's `talents`.
    pub trial_talent_list: Vec<u32>,
    /// 1-based positions in the depot's `inherentProudSkillOpens`.
    pub trial_inherent_proud_skill_list: Vec<u32>,
    pub trial_avatar_skill_level: u32,
    pub is_trial_reliquary_list_use_template: bool,
    pub is_trial_talent_list_use_template: bool,
    pub is_trial_inherent_proud_skill_list_use_template: bool,
    pub is_trial_avatar_skill_level_use_template: bool,
}

impl TrialAvatarRow {
    pub fn avatar_id(&self) -> AvatarId {
        AvatarId(self.trial_avatar_param_list.first().copied().unwrap_or(0))
    }

    pub fn level(&self) -> u32 {
        self.trial_avatar_param_list.get(1).copied().unwrap_or(0)
    }

    /// `None` before the server columns are seeded.
    pub fn weapon(&self) -> Option<(ItemId, u32)> {
        match self.trial_weapon_param_list[..] {
            [weapon_id, level, ..] => Some((ItemId(weapon_id), level)),
            _ => None,
        }
    }
}

/// The loadout of trial avatars from `trial_avatar_level` up to the next template's level.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct TrialAvatarTemplateRow {
    pub trial_avatar_level: u32,
    pub trial_avatar_skill_level: u32,
    pub trial_reliquary_list: Vec<u32>,
    /// 1-based positions in the depot's `talents`.
    pub trial_talent_list: Vec<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct TrialReliquaryRow {
    pub id: u32,
    pub reliquary_id: ItemId,
    pub level: u32,
    pub main_prop_id: u32,
    pub append_prop_list: Vec<u32>,
}

/// One level of a proud skill group, keyed by `proudSkillId`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProudSkillRow {
    pub proud_skill_id: u32,
    pub proud_skill_group_id: u32,
    pub level: u32,
    pub break_level: u32,
    #[serde(deserialize_with = "item_counts")]
    pub cost_items: Vec<ItemCount>,
    pub coin_cost: u32,
    pub open_config: String,
    #[serde(deserialize_with = "add_props")]
    pub add_props: Vec<AddProp>,
    pub param_list: Vec<f32>,
    /// `PROUD_EFFECT_COOK_PERFECT_MULTI_OUTPUT` and the like. Empty on most rows.
    pub life_effect_type: String,
    pub life_effect_params: Vec<String>,
    /// 1 core, 2 inherent, 3 active. 7.2 adds 4 and 5.
    pub proud_skill_type: u32,
    /// 7.2 writes it as 1. A bool reads too.
    #[serde(deserialize_with = "int_flag")]
    pub effective_for_team: bool,
}

/// No 7.2 row has it.
const PROUD_SKILL_CORE: u32 = 1;
/// The rows `specialProudSkillOpens` names, and no others.
const PROUD_SKILL_SPECIAL: u32 = 5;

impl ProudSkillRow {
    /// It also reaches the owner's other scene team avatars.
    pub fn is_team_talent(&self) -> bool {
        self.proud_skill_type == PROUD_SKILL_CORE || self.effective_for_team
    }

    /// A quest opened it, and the client keeps it in a list of its own.
    pub fn is_special(&self) -> bool {
        self.proud_skill_type == PROUD_SKILL_SPECIAL
    }
}

fn int_flag<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Flag {
        Int(u32),
        Bool(bool),
    }

    Ok(match Flag::deserialize(deserializer)? {
        Flag::Int(value) => value != 0,
        Flag::Bool(value) => value,
    })
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AvatarTalentRow {
    pub talent_id: u32,
    pub main_cost_item_id: ItemId,
    pub main_cost_item_count: u32,
    pub prev_talent: u32,
    pub open_config: String,
    #[serde(deserialize_with = "add_props")]
    pub add_props: Vec<AddProp>,
    pub param_list: Vec<f32>,
}

/// `AvatarFettersLevelExcelConfigData`: the exp that fills one friendship level.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FetterLevelRow {
    pub fetter_level: u32,
    pub need_exp: u32,
}

/// `FetterCharacterCardExcelConfigData`: the reward, a name card, at one friendship level.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FetterCardRow {
    pub avatar_id: AvatarId,
    pub fetter_level: u32,
    pub reward_id: RewardId,
}

/// A `FetterInfoExcelConfigData` profile entry or a `FettersExcelConfigData` voice line.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FetterRow {
    pub fetter_id: u32,
    pub avatar_id: AvatarId,
    #[serde(deserialize_with = "fetter_conds")]
    pub open_conds: Vec<FetterCond>,
    #[serde(deserialize_with = "fetter_conds")]
    pub finish_conds: Vec<FetterCond>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FetterCond {
    pub cond_type: FetterCondType,
    pub param_list: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum FetterCondType {
    #[default]
    #[serde(rename = "FETTER_COND_NONE")]
    None,
    #[serde(rename = "FETTER_COND_AVATAR_PROMOTE_LEVEL")]
    AvatarPromoteLevel,
    #[serde(rename = "FETTER_COND_AVATAR_LEVEL")]
    AvatarLevel,
    #[serde(rename = "FETTER_COND_FETTER_LEVEL")]
    FetterLevel,
    #[serde(rename = "FETTER_COND_FINISH_QUEST")]
    FinishQuest,
    #[serde(rename = "FETTER_COND_FINISH_PARENT_QUEST")]
    FinishParentQuest,
    #[serde(rename = "FETTER_COND_PLAYER_BIRTHDAY")]
    PlayerBirthday,
    #[serde(rename = "FETTER_COND_UNLOCK_TRANS_POINT")]
    UnlockTransPoint,
    #[serde(rename = "FETTER_COND_NOT_OPEN")]
    NotOpen,
    /// 7.2 only: the pose's own `fetterId`, owned once its item is gained.
    #[serde(rename = "FETTER_COND_UNLOCK_PHOTOGRAPH_POSE")]
    UnlockPhotographPose,
    #[serde(other)]
    Unknown,
}

/// `ExpeditionDataExcelConfigData`: one expedition and its reward drop per duration.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExpeditionRow {
    pub id: u32,
    pub city_id: u32,
    pub open_condition_vec: Vec<ExpeditionOpenCond>,
    #[serde(deserialize_with = "time_rewards")]
    pub time_reward_vec: Vec<ExpeditionTimeReward>,
}

/// A condition whose `para` is 0, padding included, is skipped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ExpeditionOpenCond {
    #[serde(rename = "type")]
    pub cond_type: ExpeditionOpenCondType,
    pub para: u32,
    pub para2: u32,
}

/// The 7.2 data leaves the level type out, as it is the enum's 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ExpeditionOpenCondType {
    /// `para` is the player level.
    #[default]
    #[serde(rename = "EXP_OPEN_COND_LEVEL")]
    Level,
    /// `para` is the point, `para2` its scene.
    #[serde(rename = "EXP_OPEN_COND_POINT")]
    Point,
    /// `para` is a quest that must be finished.
    #[serde(rename = "EXP_OPEN_COND_QUEST")]
    Quest,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExpeditionTimeReward {
    pub htime: u32,
    pub reward_drop_id: DropId,
}

fn fetter_conds<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<FetterCond>, D::Error> {
    let mut conds = Vec::<FetterCond>::deserialize(deserializer)?;
    conds.retain(|cond| cond.cond_type != FetterCondType::None);

    Ok(conds)
}

fn time_rewards<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<ExpeditionTimeReward>, D::Error> {
    let mut rewards = Vec::<ExpeditionTimeReward>::deserialize(deserializer)?;
    rewards.retain(|reward| reward.htime != 0);

    Ok(rewards)
}

/// An `addProps` column with its `{}` padding dropped.
pub(crate) fn add_props<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<AddProp>, D::Error> {
    let mut props = Vec::<AddProp>::deserialize(deserializer)?;
    props.retain(|prop| prop.prop_type != FightProp::None);

    Ok(props)
}

impl Row for AvatarRow {
    type Key = AvatarId;
    fn key(&self) -> AvatarId {
        self.id
    }
}

impl Row for AvatarSkillDepotRow {
    type Key = SkillDepotId;
    fn key(&self) -> SkillDepotId {
        self.id
    }
}

impl Row for AvatarSkillRow {
    type Key = SkillId;
    fn key(&self) -> SkillId {
        self.id
    }
}

impl Row for AvatarCurveRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.level
    }
}

impl Row for AvatarLevelRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.level
    }
}

impl Row for AvatarPromoteRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.avatar_promote_id
    }
}

impl Row for AvatarExtraPropRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for AvatarReplaceCostumeRow {
    type Key = AvatarId;
    fn key(&self) -> AvatarId {
        self.avatar_id
    }
}

impl Row for AvatarCostumeRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.skin_id
    }
}

impl Row for AvatarFlycloakRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.flycloak_id
    }
}

impl Row for AvatarExtraLevelRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.from_level
    }
}

impl Row for AvatarWeaponSkinRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.weapon_skin_id
    }
}

impl Row for AvatarTraceEffectRow {
    type Key = ItemId;
    fn key(&self) -> ItemId {
        self.item_id
    }
}

impl Row for TrialAvatarRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.trial_avatar_id
    }
}

impl Row for TrialAvatarTemplateRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.trial_avatar_level
    }
}

impl Row for TrialReliquaryRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for ProudSkillRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.proud_skill_id
    }
}

impl Row for FetterLevelRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.fetter_level
    }
}

impl Row for FetterCardRow {
    type Key = AvatarId;
    fn key(&self) -> AvatarId {
        self.avatar_id
    }
}

/// Keyed by avatar, for a `MultiTable` of each avatar's entries.
impl Row for FetterRow {
    type Key = AvatarId;
    fn key(&self) -> AvatarId {
        self.avatar_id
    }
}

impl Row for ExpeditionRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for AvatarTalentRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.talent_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quality_reads_its_code() {
        let qualities = [
            QualityType::None,
            QualityType::White,
            QualityType::Green,
            QualityType::Blue,
            QualityType::Purple,
            QualityType::Orange,
            QualityType::OrangeSp,
            QualityType::Unknown,
        ];

        assert_eq!(qualities.map(QualityType::code), [0, 1, 2, 3, 4, 5, 105, 0]);
    }

    #[test]
    fn a_row_with_omitted_fields_takes_their_defaults() {
        let row: AvatarRow = serde_json::from_str(
            r#"{"id": 10000901, "hpBase": 1000.5, "weaponType": "WEAPON_POLE",
                "combatConfigHash": 17000000000000000001, "KADLDGKLEPC": 7134088186114699260}"#,
        )
        .unwrap();

        assert_eq!(row.id, AvatarId(10000901));
        assert_eq!(row.hp_base, 1000.5);
        assert_eq!(row.weapon_type, WeaponType::Pole);
        assert_eq!(row.combat_config_hash, PathHash(17_000_000_000_000_000_001));
        assert_eq!(row.defense_base, 0.0);
        assert_eq!(row.stamina_recover_speed, 0.0);

        let row: AvatarRow =
            serde_json::from_str(r#"{"id": 10000002, "staminaRecoverSpeed": 25.0}"#).unwrap();
        assert_eq!(row.stamina_recover_speed, 25.0);
        assert_eq!(row.skill_depot_id, SkillDepotId(0));
        assert!(row.prop_grow_curves.is_empty());

        let promote: AvatarPromoteRow = serde_json::from_str(
            r#"{"avatarPromoteId": 2, "addProps": [{"propType": "FIGHT_PROP_BASE_HP"}]}"#,
        )
        .unwrap();
        assert_eq!(promote.promote_level, 0);
        assert_eq!(promote.add_props[0].value, 0.0);
        assert!(promote.cost_items.is_empty());
    }

    #[test]
    fn a_promote_row_reads_its_cost_and_level_caps_and_drops_padding() {
        let promote: AvatarPromoteRow = serde_json::from_str(
            r#"{"avatarPromoteId": 2, "promoteLevel": 1, "requiredPlayerLevel": 15,
                "scoinCost": 20000, "unlockMaxLevel": 40,
                "costItems": [{"count": 1, "id": 104161}, {}, {"count": 3, "id": 101202}]}"#,
        )
        .unwrap();

        let costs: Vec<(u32, u32)> = promote
            .cost_items
            .iter()
            .map(|cost| (cost.item.0, cost.count))
            .collect();
        assert_eq!(costs, [(104161, 1), (101202, 3)]);
        assert_eq!(promote.scoin_cost, 20000);
        assert_eq!(promote.unlock_max_level, 40);
        assert_eq!(promote.required_player_level, 15);
    }

    #[test]
    fn an_unknown_enum_string_deserializes_to_unknown() {
        let row: AvatarRow = serde_json::from_str(
            r#"{"id": 1, "weaponType": "WEAPON_FROM_A_LATER_CLIENT",
                "qualityType": "QUALITY_RAINBOW",
                "propGrowCurves": [{"type": "FIGHT_PROP_NEW", "growCurve": "GROW_CURVE_HP_S5"}]}"#,
        )
        .unwrap();
        let skill: AvatarSkillRow =
            serde_json::from_str(r#"{"id": 1, "costElemType": "Plasma"}"#).unwrap();

        assert_eq!(row.weapon_type, WeaponType::Unknown);
        assert_eq!(row.quality_type, QualityType::Unknown);
        assert_eq!(row.prop_grow_curves[0].prop_type, FightProp::Unknown);
        assert_eq!(skill.cost_elem_type, ElementType::Unknown);
    }

    #[test]
    fn a_skill_row_reads_its_stamina_cost() {
        let skill: AvatarSkillRow =
            serde_json::from_str(r#"{"id": 10111, "costStamina": 10.0}"#).unwrap();
        assert_eq!(skill.cost_stamina, 10.0);
    }

    #[test]
    fn a_skill_row_reads_its_cooldown_columns_and_the_scrambled_share_cd_id() {
        let skill: AvatarSkillRow = serde_json::from_str(
            r#"{"id": 10263, "cdTime": 10.0, "ignoreCDMinusRatio": true, "cdSlot": 2,
                "maxChargeNum": 2, "MGHCOOIHKFA": 20050}"#,
        )
        .unwrap();
        let plain: AvatarSkillRow = serde_json::from_str(r#"{"id": 10032}"#).unwrap();

        assert_eq!(skill.cd_time_s, 10.0);
        assert!(skill.ignore_cd_minus_ratio);
        assert_eq!((skill.cd_slot, skill.max_charge_num), (2, 2));
        assert_eq!(skill.share_cd_id, 20050);
        assert_eq!((plain.cd_time_s, plain.share_cd_id), (0.0, 0));
        assert!(!plain.ignore_cd_minus_ratio);
    }

    #[test]
    fn depot_skill_slots_follow_the_init_order() {
        let row: AvatarSkillDepotRow = serde_json::from_str(
            r#"{"id": 10501, "skills": [30501, 30502, 0, 30506], "energySkill": 30505,
                "subSkills": [30503, 0, 30504]}"#,
        )
        .unwrap();
        let bare: AvatarSkillDepotRow = serde_json::from_str(r#"{"id": 1}"#).unwrap();

        let slots: Vec<(u32, u32)> = row
            .skill_slots()
            .into_iter()
            .map(|(skill, slot)| (skill.0, slot))
            .collect();
        assert_eq!(
            slots,
            [
                (30505, 5),
                (30501, 1),
                (30502, 2),
                (30506, 4),
                (30503, 0),
                (30504, 0)
            ]
        );

        assert!(bare.skill_slots().is_empty());
    }

    #[test]
    fn a_skill_row_reads_the_scrambled_special_energy_keys() {
        let skill: AvatarSkillRow = serde_json::from_str(
            r#"{"id": 11145, "DLHLHKFPKDI": "SPECIAL_ENERGY_SKIRK", "GCDLBAKIMND": 100.0,
                "KMGPLDMAFNC": 50.0, "costElemType": "Ice"}"#,
        )
        .unwrap();
        let named: AvatarSkillRow = serde_json::from_str(
            r#"{"id": 11065, "specialEnergyCostType": "SPECIAL_ENERGY_MAVUIKA",
                "specialEnergyCostMax": 200, "specialEnergyCostStart": 100}"#,
        )
        .unwrap();
        let plain: AvatarSkillRow = serde_json::from_str(r#"{"id": 10075}"#).unwrap();

        assert_eq!(skill.special_energy_cost_type, SpecialEnergyType::Skirk);
        assert_eq!(
            (
                skill.special_energy_cost_max,
                skill.special_energy_cost_start
            ),
            (100.0, 50.0)
        );
        assert_eq!(named.special_energy_cost_type, SpecialEnergyType::Mavuika);
        assert_eq!(
            (
                named.special_energy_cost_max,
                named.special_energy_cost_start
            ),
            (200.0, 100.0)
        );
        assert_eq!(plain.special_energy_cost_type, SpecialEnergyType::None);
    }

    #[test]
    fn a_skill_depot_keeps_its_zero_skill_slots_and_drops_padding() {
        let row: AvatarSkillDepotRow = serde_json::from_str(
            r#"{"id": 9901, "skills": [990101, 0, 0, 990104], "energySkill": 990105,
                "talents": [0, 0, 0, 0, 0, 0], "extraAbilities": ["", "Fixture_Ability", ""],
                "inherentProudSkillOpens": [{"needAvatarPromoteLevel": 1, "proudSkillGroupId": 9921},
                                            {"proudSkillGroupId": 9923}, {}, {}, {}],
                "LHFOOPMJHBN": [{"HAMCONMOAJK": "SPECIAL_PROUD_SKILL_OPEN_CONDITION_TYPE_QUEST_FINISH",
                                 "IPCOMNMKAGB": [990201], "proudSkillGroupId": 9951}, {}]}"#,
        )
        .unwrap();

        assert_eq!(
            row.skills,
            [SkillId(990101), SkillId(0), SkillId(0), SkillId(990104)]
        );
        assert_eq!(row.talents, [0; 6]);
        assert!(row.sub_skills.is_empty());
        assert_eq!(row.extra_abilities, ["Fixture_Ability"]);

        let opens: Vec<(u32, u32)> = row
            .inherent_proud_skill_opens
            .iter()
            .map(|open| (open.proud_skill_group_id, open.need_avatar_promote_level))
            .collect();
        assert_eq!(opens, [(9921, 1), (9923, 0)]);
        let [special] = &row.special_proud_skill_opens[..] else {
            panic!("{:?}", row.special_proud_skill_opens);
        };
        assert_eq!(special.proud_skill_group_id, 9951);
        assert_eq!(special.quest_ids, [QuestId(990201)]);
        assert_eq!(row.leader_talent, 0);
    }

    #[test]
    fn a_proud_skill_drops_its_padding_costs_and_props() {
        let row: ProudSkillRow = serde_json::from_str(
            r#"{"proudSkillId": 99202, "proudSkillGroupId": 992, "level": 2, "breakLevel": 1,
                "coinCost": 1000, "costItems": [{"id": 104301, "count": 2}, {}, {}, {}],
                "addProps": [{"propType": "FIGHT_PROP_ATTACK_PERCENT", "value": 0.1}, {}],
                "paramList": [1.5, 0.0], "openConfig": "Fixture_SkillUpgrade"}"#,
        )
        .unwrap();

        assert_eq!(
            row.cost_items,
            [ItemCount { item: ItemId(104301), count: 2 }]
        );
        assert_eq!(row.add_props.len(), 1);
        assert_eq!(row.add_props[0].prop_type, FightProp::AttackPercent);
        assert_eq!(row.param_list, [1.5, 0.0]);
    }

    #[test]
    fn a_proud_skill_is_a_team_talent_by_its_flag_or_the_core_type() {
        let rows: Vec<ProudSkillRow> = serde_json::from_str(
            r#"[{"proudSkillId": 262301, "proudSkillType": 2, "effectiveForTeam": 1},
                {"proudSkillId": 262101, "proudSkillType": 2},
                {"proudSkillId": 1, "proudSkillType": 1}]"#,
        )
        .unwrap();

        let team: Vec<bool> = rows.iter().map(ProudSkillRow::is_team_talent).collect();
        assert_eq!(team, [true, false, true]);
        assert_eq!(rows[0].proud_skill_type, 2);
    }

    #[test]
    fn a_team_flag_reads_as_a_bool_too() {
        let rows: Vec<ProudSkillRow> = serde_json::from_str(
            r#"[{"proudSkillId": 262301, "effectiveForTeam": true},
                {"proudSkillId": 262101, "effectiveForTeam": false}]"#,
        )
        .unwrap();

        let team: Vec<bool> = rows.iter().map(|row| row.effective_for_team).collect();
        assert_eq!(team, [true, false]);
    }

    #[test]
    fn a_skill_row_reads_whether_its_cooldown_is_restored() {
        let stored: AvatarSkillRow =
            serde_json::from_str(r#"{"id": 10355, "needStore": true}"#).unwrap();
        let plain: AvatarSkillRow = serde_json::from_str(r#"{"id": 10352}"#).unwrap();

        assert!(stored.need_store);
        assert!(!plain.need_store);
    }

    #[test]
    fn a_weapon_skin_row_reads_its_id_under_the_name_or_the_scrambled_key() {
        let rows: Vec<AvatarWeaponSkinRow> = serde_json::from_str(
            r#"[{"weaponSkinId": 310001, "itemId": 341101, "weaponType": "WEAPON_SWORD_ONE_HAND",
                 "NJOCABMDBMO": 1001},
                {"FBONEHOCBGM": 350001, "itemId": 341501, "weaponType": "WEAPON_BOW"}]"#,
        )
        .unwrap();

        let read: Vec<_> = rows
            .iter()
            .map(|row| (row.weapon_skin_id, row.item_id, row.weapon_type))
            .collect();
        assert_eq!(
            read,
            [
                (310001, ItemId(341101), WeaponType::SwordOneHand),
                (350001, ItemId(341501), WeaponType::Bow),
            ]
        );
    }

    #[test]
    fn a_flycloak_row_takes_its_id_from_the_key_the_7_2_client_tables_it_by() {
        let scrambled: AvatarFlycloakRow =
            serde_json::from_str(r#"{"FLEHHGDBLBH": 140001, "FBBOPPGICOK": 999999}"#).unwrap();
        let named: AvatarFlycloakRow = serde_json::from_str(r#"{"flycloakId": 140002}"#).unwrap();

        assert_eq!(scrambled.flycloak_id, 140001);
        assert_eq!(named.flycloak_id, 140002);
    }

    #[test]
    fn an_extra_prop_row_reads_its_props_and_cap_under_the_scrambled_keys() {
        let row: AvatarExtraPropRow = serde_json::from_str(
            r#"{"ELFNAOBKMPA": [{"propType": "FIGHT_PROP_BASE_ATTACK", "propValue": 3}, {}, {}],
                "OJLPEBLFIHA": 1, "id": 1001}"#,
        )
        .unwrap();

        assert_eq!((row.id, row.max_count), (1001, 1));
        let props: Vec<_> = row
            .extra_props
            .iter()
            .map(|prop| (prop.prop_type, prop.prop_value))
            .collect();
        assert_eq!(props, [(FightProp::BaseAttack, 3.0)]);
    }

    #[test]
    fn a_trial_row_reads_its_avatar_and_level_from_the_param_list() {
        let row: TrialAvatarRow = serde_json::from_str(
            r#"{"isDynamicLevel": true, "trialAvatarId": 1, "specifiedCostumeId": 201601,
                "trialAvatarParamList": [10000021, 5], "LPGHPBEMBKH": true}"#,
        )
        .unwrap();

        assert_eq!(row.trial_avatar_id, 1);
        assert_eq!(row.avatar_id(), AvatarId(10000021));
        assert_eq!(row.level(), 5);
        assert!(row.is_dynamic_level);
        assert_eq!(row.specified_costume_id, 201601);
        assert_eq!(row.trial_skill_depot_id, 0);

        let short: TrialAvatarRow = serde_json::from_str(r#"{"trialAvatarId": 2}"#).unwrap();
        assert_eq!((short.avatar_id(), short.level()), (AvatarId(0), 0));
    }

    #[test]
    fn trial_template_and_reliquary_rows_read_their_pascal_case_keys() {
        let template: TrialAvatarTemplateRow = serde_json::from_str(
            r#"{"TrialAvatarLevel": 10, "TrialAvatarSkillLevel": 1,
                "TrialReliquaryList": [11, 12, 13, 14, 15], "TrialTalentList": [1]}"#,
        )
        .unwrap();
        let relic: TrialReliquaryRow = serde_json::from_str(
            r#"{"AppendPropList": [501021], "Id": 1, "Level": 1, "MainPropId": 12001,
                "ReliquaryId": 20002}"#,
        )
        .unwrap();

        assert_eq!(template.trial_avatar_level, 10);
        assert_eq!(template.trial_avatar_skill_level, 1);
        assert_eq!(template.trial_reliquary_list, [11, 12, 13, 14, 15]);
        assert_eq!(template.trial_talent_list, [1]);
        assert_eq!(relic.reliquary_id, ItemId(20002));
        assert_eq!((relic.id, relic.level, relic.main_prop_id), (1, 1, 12001));
        assert_eq!(relic.append_prop_list, [501021]);
    }

    #[test]
    fn an_avatar_without_an_identity_type_is_a_master_as_the_travelers_are() {
        let traveler: AvatarRow = serde_json::from_str(r#"{"id": 10000005}"#).unwrap();
        let normal: AvatarRow = serde_json::from_str(
            r#"{"id": 10000002, "avatarIdentityType": "AVATAR_IDENTITY_NORMAL"}"#,
        )
        .unwrap();

        assert_eq!(traveler.avatar_identity_type, AvatarIdentityType::Master);
        assert_eq!(normal.avatar_identity_type, AvatarIdentityType::Normal);
    }

    #[test]
    fn only_a_formal_row_owning_its_feature_tag_is_playable() {
        let row = |json: &str| {
            serde_json::from_str::<AvatarRow>(json)
                .unwrap()
                .is_playable()
        };

        assert!(row(
            r#"{"id": 10000002, "useType": "AVATAR_FORMAL", "featureTagGroupID": 10000002}"#
        ));
        assert!(!row(
            r#"{"id": 10000904, "useType": "AVATAR_FORMAL", "featureTagGroupID": 10000023}"#
        ));
        assert!(!row(r#"{"id": 10000001, "featureTagGroupID": 10000001}"#));
        assert!(!row(
            r#"{"id": 11000013, "useType": "AVATAR_SYNC_TEST", "featureTagGroupID": 11000013}"#
        ));
    }

    #[test]
    fn a_fetter_row_drops_its_padding_conds() {
        let row: FetterRow = serde_json::from_str(
            r#"{"avatarId": 10000005, "fetterId": 1002,
                "openConds": [{"condType": "FETTER_COND_UNLOCK_TRANS_POINT", "paramList": [3, 10]},
                              {}, {}, {}],
                "finishConds": [{"condType": "FETTER_COND_NOT_OPEN"}, {}]}"#,
        )
        .unwrap();

        assert_eq!((row.avatar_id, row.fetter_id), (AvatarId(10000005), 1002));

        let open = FetterCond {
            cond_type: FetterCondType::UnlockTransPoint,
            param_list: vec![3, 10],
        };

        assert_eq!(row.open_conds, [open]);
        assert_eq!(row.finish_conds.len(), 1);
        assert_eq!(row.finish_conds[0].cond_type, FetterCondType::NotOpen);

        let story: FetterRow =
            serde_json::from_str(r#"{"avatarId": 1, "fetterId": 2, "openConds": [{}]}"#).unwrap();
        assert!(story.open_conds.is_empty());

        let pose: FetterRow = serde_json::from_str(
            r#"{"avatarId": 10000021, "fetterId": 10304, "openConds":
                [{"condType": "FETTER_COND_UNLOCK_PHOTOGRAPH_POSE", "paramList": [10304]}]}"#,
        )
        .unwrap();
        assert_eq!(
            pose.open_conds[0].cond_type,
            FetterCondType::UnlockPhotographPose
        );
    }

    #[test]
    fn an_expedition_row_reads_its_untyped_level_cond_and_drops_padding_rewards() {
        let row: ExpeditionRow = serde_json::from_str(
            r#"{"cityId": 1, "id": 101,
                "openConditionVec": [{"para": 14},
                                     {"para": 7, "para2": 3, "type": "EXP_OPEN_COND_POINT"}, {}],
                "timeRewardVec": [{"htime": 4, "rewardDropId": 205010100, "rewardPreview": 1011},
                                  {}]}"#,
        )
        .unwrap();

        let conds: Vec<_> = row
            .open_condition_vec
            .iter()
            .map(|cond| (cond.cond_type, cond.para, cond.para2))
            .collect();
        assert_eq!(
            conds,
            [
                (ExpeditionOpenCondType::Level, 14, 0),
                (ExpeditionOpenCondType::Point, 7, 3),
                (ExpeditionOpenCondType::Level, 0, 0),
            ]
        );

        let reward = ExpeditionTimeReward { htime: 4, reward_drop_id: DropId(205010100) };
        assert_eq!(row.time_reward_vec, [reward]);
        assert_eq!(row.city_id, 1);
    }
}
