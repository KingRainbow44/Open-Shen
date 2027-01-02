use std::collections::BTreeMap;
use std::io::ErrorKind;

use open_shen_types::{MainQuestId, QuestId, RewardId};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use tracing::warn;

use crate::error::PackError;
use crate::excel::item::{ConstValueRow, ConstValues};
use crate::excel::tower::{LocalTime, local_time};
use crate::json::{Presence, read_json, read_rows};
use crate::pack::{Depth, PackDir, join};
use crate::server::gcg::ai::{
    CARD_AI_OVERLAY, CHARACTER_AI_OVERLAY, DECK_AI_OVERLAY, GcgCardAiRow, GcgCharacterAiRow,
    GcgDeckAiRow, GcgPveRuleRow, GcgRuleAiRow, GcgSkillAiRow, PVE_RULE_OVERLAY, RULE_AI_OVERLAY,
    SKILL_AI_OVERLAY,
};
use crate::server::gcg::card_limit::{CARD_LIMIT_OVERLAY, GcgCardLimitRow};
use crate::server::gcg::card_preview::{CARD_PREVIEW_OVERLAY, GcgCardPreviewRow};
use crate::server::gcg::match_name::{GcgMatchNameRow, MATCH_NAME_OVERLAY};
use crate::server::gcg::pick_draft::{GcgPickDraftRow, PICK_DRAFT_OVERLAY};
use crate::table::{Row, Table};

const CHAR_EXCEL: &str = "ExcelBinOutput/GCGCharExcelConfigData.json";
const CARD_EXCEL: &str = "ExcelBinOutput/GCGCardExcelConfigData.json";
const CHOOSE_EXCEL: &str = "ExcelBinOutput/GCGChooseExcelConfigData.json";
const SKILL_EXCEL: &str = "ExcelBinOutput/GCGSkillExcelConfigData.json";
const DECK_EXCEL: &str = "ExcelBinOutput/GCGDeckExcelConfigData.json";
const RULE_EXCEL: &str = "ExcelBinOutput/GCGRuleExcelConfigData.json";
const REACTION_EXCEL: &str = "ExcelBinOutput/GCGElementReactionExcelConfigData.json";
const GAME_EXCEL: &str = "ExcelBinOutput/GCGGameExcelConfigData.json";
const GAME_GROUP_EXCEL: &str = "ExcelBinOutput/GCGGameGroupExcelConfigData.json";
const COST_EXCEL: &str = "ExcelBinOutput/GCGCostExcelConfigData.json";
const CARD_FACE_EXCEL: &str = "ExcelBinOutput/GCGCardFaceExcelConfigData.json";
const DECK_BACK_EXCEL: &str = "ExcelBinOutput/GCGDeckBackExcelConfigData.json";
const DECK_FIELD_EXCEL: &str = "ExcelBinOutput/GCGDeckFieldExcelConfigData.json";
const DECK_STORAGE_EXCEL: &str = "ExcelBinOutput/GCGDeckStorageExcelConfigData.json";
const GAME_REWARD_EXCEL: &str = "ExcelBinOutput/GCGGameRewardExcelConfigData.json";
const CHALLENGE_EXCEL: &str = "ExcelBinOutput/GCGChallengeExcelConfigData.json";
const WORLD_LEVEL_EXCEL: &str = "ExcelBinOutput/GCGWorldLevelExcelConfigData.json";
const BOSS_LEVEL_EXCEL: &str = "ExcelBinOutput/GCGBossLevelExcelConfigData.json";
const CHARACTER_LEVEL_EXCEL: &str = "ExcelBinOutput/GCGCharacterLevelExcelConfigData.json";
const QUEST_LEVEL_EXCEL: &str = "ExcelBinOutput/GCGQuestLevelExcelConfigData.json";
const OTHER_LEVEL_EXCEL: &str = "ExcelBinOutput/GcgOtherLevelExcelConfigData.json";
const LEVEL_EXCEL: &str = "ExcelBinOutput/GCGLevelExcelConfigData.json";
const LEVEL_LOCK_EXCEL: &str = "ExcelBinOutput/GCGLevelLockExcelConfigData.json";
const PROFICIENCY_REWARD_EXCEL: &str = "ExcelBinOutput/GCGProficiencyRewardExcelConfigData.json";
const MATCH_EXCEL: &str = "ExcelBinOutput/GCGMatchExcelConfigData.json";
const ARENA_SCHEDULE_EXCEL: &str = "ExcelBinOutput/GCGArenaScheduleExcelConfigData.json";
const ARENA_VALUE_EXCEL: &str = "ExcelBinOutput/GCGArenaValueExcelConfigData.json";
const PVE_CHALLENGE_EXCEL: &str = "ExcelBinOutput/ActivityGCGPVEExcelConfigData.json";
const PVE_AFFIX_EXCEL: &str = "ExcelBinOutput/ActivityGCGPVEAffixExcelConfigData.json";
const PVE_INFINITE_EXCEL: &str = "ExcelBinOutput/ActivityGCGPVEInfiniteLevelExcelConfigData.json";
const PVE_INFINITE_SCORE_EXCEL: &str =
    "ExcelBinOutput/ActivityGCGPVEInfiniteMonsterScoreExcelConfigData.json";
const PVE_PUZZLE_EXCEL: &str = "ExcelBinOutput/ActivityGCGPVEPuzzleLevelExcelConfigData.json";
const PVE_REWARD_EXCEL: &str = "ExcelBinOutput/ActivityGCGPVERewardConfigData.json";
const PVE_INFINITE_REWARD_EXCEL: &str =
    "ExcelBinOutput/ActivityGCGPVEInfiniteRewardExcelConfigData.json";
const PVE_PUZZLE_REWARD_EXCEL: &str =
    "ExcelBinOutput/ActivityGCGPVEPuzzleRewardExcelConfigData.json";
const PICK_GROUP_EXCEL: &str = "ExcelBinOutput/GCGPickGroupExcelConfigData.json";
const DECK_CARD_EXCEL: &str = "ExcelBinOutput/GCGDeckCardExcelConfigData.json";
const PICK_STAGE_EXCEL: &str = "ExcelBinOutput/ActivityJourneyGCGPickStageExcelConfigData.json";
const FESTIVAL_EXCEL: &str = "ExcelBinOutput/ActivityGCGFestivalExcelConfigData.json";
const WEEK_LEVEL_EXCEL: &str = "ExcelBinOutput/GCGWeekLevelExcelConfigData.json";
const WEEK_REFRESH_EXCEL: &str = "ExcelBinOutput/GCGWeekRefreshExcelConfigData.json";
const SCENE_DISTRIBUTION_EXCEL: &str = "ExcelBinOutput/GCGSceneDistributionExcelConfigData.json";
const SCENE_POINT_EXCEL: &str = "ExcelBinOutput/GCGScenePointExcelConfigData.json";
const SCENE_CONST_NPC_EXCEL: &str = "ExcelBinOutput/GCGSceneConstNpcExcelConfigData.json";
const CONST_VALUE_EXCEL: &str = "ExcelBinOutput/ConstValueExcelConfigData.json";
const SKILL_SCRIPT_DIR: &str = "Server/Gcg/Skill";
const AI_TREE_DIR: &str = "Server/Gcg/Ai";
const DECLARED_VALUE_DIR: &str = "BinOutput/GCG/Gcg_DeclaredValueSet";

const DECK_SIZE: &str = "CONST_VALUE_GCG_DECK_LIMIT_SIZE";
const CHARACTER_COUNT: &str = "CONST_VALUE_GCG_CHAR_LIMIT_SIZE";
const COPY_LIMIT: &str = "CONST_VALUE_GCG_CARD_LIMIT";
const ROUND_LIMIT: &str = "CONST_VALUE_GCG_ROUND_LIMIT";

/// `GCGCostExcelConfigData` types.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum GcgCostType {
    #[serde(rename = "GCG_COST_DICE_CRYO")]
    DiceCryo,
    #[serde(rename = "GCG_COST_DICE_HYDRO")]
    DiceHydro,
    #[serde(rename = "GCG_COST_DICE_PYRO")]
    DicePyro,
    #[serde(rename = "GCG_COST_DICE_ELECTRO")]
    DiceElectro,
    #[serde(rename = "GCG_COST_DICE_ANEMO")]
    DiceAnemo,
    #[serde(rename = "GCG_COST_DICE_GEO")]
    DiceGeo,
    #[serde(rename = "GCG_COST_DICE_DENDRO")]
    DiceDendro,
    #[serde(rename = "GCG_COST_DICE_SAME")]
    DiceSame,
    #[serde(rename = "GCG_COST_DICE_VOID")]
    DiceVoid,
    #[serde(rename = "GCG_COST_ENERGY")]
    Energy,
    #[serde(rename = "GCG_COST_LEGEND")]
    Legend,
    /// Mavuika's Fighting Spirit.
    #[serde(rename = "GCG_COST_SPECIAL_ENERGY")]
    SpecialEnergy,
    /// Skirk's Serpent's Subtlety.
    #[serde(rename = "GCG_COST_SKIRK_SPECIAL_ENERGY")]
    SkirkSpecialEnergy,
    #[default]
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgCost {
    pub cost_type: GcgCostType,
    pub count: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum GcgCardType {
    #[serde(rename = "GCG_CARD_CHARACTER")]
    Character,
    #[serde(rename = "GCG_CARD_EVENT")]
    Event,
    #[serde(rename = "GCG_CARD_MODIFY")]
    Modify,
    #[serde(rename = "GCG_CARD_ASSIST")]
    Assist,
    #[serde(rename = "GCG_CARD_SUMMON")]
    Summon,
    #[serde(rename = "GCG_CARD_STATE")]
    State,
    #[serde(rename = "GCG_CARD_ONSTAGE")]
    OnStage,
    #[serde(rename = "GCG_CARD_ATTACHMENT")]
    Attachment,
    #[default]
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum GcgSkillTag {
    #[default]
    #[serde(rename = "GCG_SKILL_TAG_NONE")]
    None,
    #[serde(rename = "GCG_SKILL_TAG_A")]
    Normal,
    #[serde(rename = "GCG_SKILL_TAG_E")]
    Elemental,
    #[serde(rename = "GCG_SKILL_TAG_Q")]
    Burst,
    #[serde(rename = "GCG_SKILL_TAG_PASSIVE")]
    Passive,
    #[serde(rename = "GCG_SKILL_TAG_VEHICLE")]
    Vehicle,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum GcgElement {
    #[serde(rename = "GCG_ELEMENT_CRYO")]
    Cryo,
    #[serde(rename = "GCG_ELEMENT_HYDRO")]
    Hydro,
    #[serde(rename = "GCG_ELEMENT_PYRO")]
    Pyro,
    #[serde(rename = "GCG_ELEMENT_ELECTRO")]
    Electro,
    #[serde(rename = "GCG_ELEMENT_ANEMO")]
    Anemo,
    #[serde(rename = "GCG_ELEMENT_GEO")]
    Geo,
    #[serde(rename = "GCG_ELEMENT_DENDRO")]
    Dendro,
    #[default]
    #[serde(other)]
    Unknown,
}

/// One `Gcg_DeclaredValueSet` entry.
///
/// Numeric kinds, 7.2's scrambled names too, keep their number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "$type")]
pub enum GcgDeclaredValue {
    #[serde(rename = "GCGDeclaredValueDamage", alias = "BFOANHFKJJE")]
    Damage {
        #[serde(default)]
        value: i32,
    },
    #[serde(rename = "GCGDeclaredValueEffectAmount", alias = "LLKJNJCJEOJ")]
    EffectAmount {
        #[serde(default)]
        value: i32,
    },
    #[serde(rename = "GCGDeclaredValueHealAmount")]
    HealAmount {
        #[serde(default)]
        value: i32,
    },
    #[serde(rename = "GCGDeclaredValueIndirectDamage", alias = "LLMGIPEGLEJ")]
    IndirectDamage {
        #[serde(default)]
        value: i32,
    },
    /// Elements, tokens and card lists.
    #[serde(other)]
    Other,
}

impl GcgDeclaredValue {
    pub fn number(self) -> Option<i32> {
        match self {
            Self::Damage { value }
            | Self::EffectAmount { value }
            | Self::HealAmount { value }
            | Self::IndirectDamage { value } => Some(value),
            Self::Other => None,
        }
    }
}

/// A `Gcg_DeclaredValueSet/<skillJson>.json` file, by signed key hash.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct GcgDeclaredValueFile {
    declared_value_map: BTreeMap<i32, GcgDeclaredValue>,
}

/// `costList` with its `{}` padding dropped.
fn costs<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<GcgCost>, D::Error> {
    let costs = Vec::<GcgCost>::deserialize(deserializer)?;
    Ok(costs.into_iter().filter(|cost| cost.count > 0).collect())
}

/// A `GCG_TAG_*` list with its `GCG_TAG_NONE` padding dropped.
fn tags<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    let tags = Vec::<String>::deserialize(deserializer)?;
    Ok(tags
        .into_iter()
        .filter(|tag| tag != "GCG_TAG_NONE")
        .collect())
}

fn skill_tags<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<GcgSkillTag>, D::Error> {
    let tags = Vec::<GcgSkillTag>::deserialize(deserializer)?;
    Ok(tags
        .into_iter()
        .filter(|tag| *tag != GcgSkillTag::None)
        .collect())
}

fn nonzero<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u32>, D::Error> {
    let values = Vec::<u32>::deserialize(deserializer)?;
    Ok(values.into_iter().filter(|value| *value != 0).collect())
}

/// One `persistEffectConstraintSkillIdList` entry: a token the card starts with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct GcgRowToken {
    /// A `GCG_TOKEN_*` name.
    #[serde(rename = "DJCBNABBOBN")]
    pub token: String,
    pub value: i32,
}

fn row_tokens<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<GcgRowToken>, D::Error> {
    let tokens = Vec::<GcgRowToken>::deserialize(deserializer)?;
    Ok(tokens
        .into_iter()
        .filter(|token| !token.token.is_empty())
        .collect())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgCharRow {
    pub id: u32,
    pub hp: u32,
    pub max_energy: u32,
    pub skill_list: Vec<u32>,
    #[serde(deserialize_with = "tags")]
    pub tag_list: Vec<String>,
    #[serde(
        rename = "persistEffectConstraintSkillIdList",
        deserialize_with = "row_tokens"
    )]
    pub tokens: Vec<GcgRowToken>,
    pub is_remove_after_die: bool,
}

impl Row for GcgCharRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgCardRow {
    pub id: u32,
    pub card_type: GcgCardType,
    #[serde(deserialize_with = "costs")]
    pub cost_list: Vec<GcgCost>,
    pub skill_list: Vec<u32>,
    #[serde(deserialize_with = "tags")]
    pub tag_list: Vec<String>,
    #[serde(deserialize_with = "nonzero")]
    pub choose_target_list: Vec<u32>,
    pub is_can_obtain: bool,
    /// The `GCG_TOKEN_*` name of the token its card shows. Empty when unset.
    pub token_to_show: String,
    #[serde(
        rename = "persistEffectConstraintSkillIdList",
        deserialize_with = "row_tokens"
    )]
    pub tokens: Vec<GcgRowToken>,
}

impl Row for GcgCardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `GCGChooseExcelConfigData` `targetCamp`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum GcgChooseCamp {
    #[serde(rename = "FRIENDLY")]
    Friendly,
    #[serde(rename = "ENEMY")]
    Enemy,
    #[default]
    #[serde(other)]
    Unknown,
}

/// `GCGChooseExcelConfigData` `condList[].type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GcgChooseCondType {
    Card,
    Onstage,
    HasModifyState,
    NotHasModifyState,
    HasModifyStateWithTag,
    NotHasModifyStateWithTag,
    SameWeaponTypeWith,
    SameWeaponTypeCharCount,
    AliveCharCount,
    IsAliveCharacter,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct GcgChooseCond {
    #[serde(rename = "type")]
    pub kind: Option<GcgChooseCondType>,
    pub value: u32,
}

/// `GCGChooseExcelConfigData` `sortList[].type`.
///
/// 7.2 names 3.4's `HP_0` `HP`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GcgChooseSortType {
    CharacterOrder,
    Hp,
    HasTag,
    CreateOrder,
    TokenToShow,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct GcgChooseSort {
    #[serde(rename = "type")]
    pub kind: Option<GcgChooseSortType>,
    pub larger: bool,
    pub tag: String,
}

/// What one `chooseTargetList` entry of a card may pick.
///
/// Empty `{}` padding is dropped.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgChooseRow {
    pub id: u32,
    pub target_camp: GcgChooseCamp,
    pub card_type: GcgCardType,
    #[serde(deserialize_with = "tags")]
    pub tag_list: Vec<String>,
    #[serde(deserialize_with = "choose_conds")]
    pub cond_list: Vec<GcgChooseCond>,
    #[serde(deserialize_with = "choose_sorts")]
    pub sort_list: Vec<GcgChooseSort>,
}

impl Row for GcgChooseRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

fn choose_conds<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<GcgChooseCond>, D::Error> {
    let conds = Vec::<GcgChooseCond>::deserialize(deserializer)?;
    Ok(conds
        .into_iter()
        .filter(|cond| cond.kind.is_some())
        .collect())
}

fn choose_sorts<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<GcgChooseSort>, D::Error> {
    let sorts = Vec::<GcgChooseSort>::deserialize(deserializer)?;
    Ok(sorts
        .into_iter()
        .filter(|sort| sort.kind.is_some())
        .collect())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgSkillRow {
    pub id: u32,
    #[serde(deserialize_with = "costs")]
    pub cost_list: Vec<GcgCost>,
    pub energy_recharge: u32,
    #[serde(deserialize_with = "skill_tags")]
    pub skill_tag_list: Vec<GcgSkillTag>,
    /// The server-only config name, as `Effect_Damage_Physic_2` or `Char_Skill_11012`.
    pub skill_json: String,
    #[serde(deserialize_with = "nonzero")]
    pub choose_target_list: Vec<u32>,
    /// Never used directly, as a prepared skill.
    pub not_active: bool,
}

impl Row for GcgSkillRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// An NPC deck.
///
/// 7.2 boss decks hold one to four characters and often no cards.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgDeckRow {
    pub id: u32,
    pub character_list: Vec<u32>,
    pub card_list: Vec<u32>,
    /// The 7.2 export's `initHpList`: the deck's reserve lineup, in entry order.
    #[serde(rename = "initHpList")]
    pub reserve: Vec<GcgDeckReserveRow>,
}

/// A reserve entry.
///
/// An empty one (`{}`) is padding.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgDeckReserveRow {
    pub id: u32,
    pub cond_count: u32,
}

impl Row for GcgDeckRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// 7.2's scrambled keys, located by value.
///
/// `turnTime` is named by the 7.2 client.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgRuleRow {
    pub id: u32,
    pub draw_card_num: u32,
    pub element_reaction_list: Vec<u32>,
    pub init_time_out: u32,
    pub disconnect_time_out: u32,
    /// The first side's opening hand. 5 on every 7.2 row, as is the second side's.
    #[serde(alias = "AGHKEPGNNDE")]
    pub first_draw_num: u32,
    #[serde(alias = "NMIOMMNKBEF")]
    pub second_draw_num: u32,
    #[serde(alias = "GGMHGAOOLCH")]
    pub hand_card_limit: u32,
    /// Not `PPHOAOPGFGF`, the other 25: that is the client's `clientProgressBarTailScaleTime`.
    #[serde(alias = "PNKOHBGIJPM")]
    pub turn_time: u32,
    #[serde(alias = "FENBFAOFJHF")]
    pub start_bonus_time: u32,
    #[serde(alias = "EEHLFDDJNBH")]
    pub roll_bonus_time: u32,
    #[serde(alias = "CNPONNEIBDM")]
    pub round_time: u32,
}

impl Row for GcgRuleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// The two elements are unordered: either one on the target reacts with the other incoming.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgReactionRow {
    pub id: u32,
    pub element_type1: GcgElement,
    pub element_type2: GcgElement,
    pub skill_id: u32,
}

impl Row for GcgReactionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgGameRow {
    pub id: u32,
    pub rule_id: u32,
    /// The player's fixed deck, 0 when the player brings their own.
    pub card_group_id: u32,
    pub enemy_card_group_id: u32,
    /// `AI`, `PVE` or `PVE_ABC`. Empty on player against player games.
    pub game_type: String,
    pub init_hand: GcgInitHand,
    /// The Heated Battle Mode rule set a festival match plays (7.2 only).
    pub mode_type: GcgFestivalMode,
    /// No reroll after the roll: 7.2 sets it on festival, journey AI and puzzle games.
    pub is_ignore_dice_phase: bool,
    /// Set with `is_ignore_redraw` on every row. Which scrambled key is which is unrecovered.
    #[serde(alias = "CMPDMHLLKPF")]
    pub is_ignore_deck_shuffle: bool,
    #[serde(alias = "PPJGIDMKFIE")]
    pub is_ignore_redraw: bool,
    /// The player's opening character, counted from 1.
    ///
    /// 0 lets the player choose.
    pub init_onstage_character_index: u32,
    /// The player's Support Zone at the start.
    pub init_card_list: Vec<u32>,
    /// The enemy's Support Zone at the start.
    pub init_enemy_card_list: Vec<u32>,
    /// The Talents the enemy's characters start with.
    ///
    /// Our pack's own column, official has none.
    pub init_enemy_talent_list: Vec<GcgStartingTalentRow>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgStartingTalentRow {
    /// Counted from 1.
    pub character_index: u32,
    pub card_id: u32,
}

impl Row for GcgGameRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgCostRow {
    pub keyword_id: u32,
    #[serde(rename = "type")]
    pub cost_type: GcgCostType,
}

impl Row for GcgCostRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.keyword_id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgCardFaceRow {
    pub id: u32,
    pub card_id: u32,
    pub card_face_type: String,
    pub item_id: u32,
}

impl Row for GcgCardFaceRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// A card back, or with the same columns a table field.
///
/// The default one has no id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgDeckCosmeticRow {
    pub id: u32,
    pub item_id: u32,
    pub order: u32,
}

impl Row for GcgDeckCosmeticRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgDeckStorageRow {
    pub id: u32,
    /// Empty on the slots that start unlocked.
    pub unlock_cond: String,
    pub unlock_param: u32,
}

impl Row for GcgDeckStorageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// One `condList` entry. `GCG_LEVEL` or `FINISH_LEVEL_CHALLENGE`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgLevelCond {
    #[serde(rename = "type")]
    pub cond_type: String,
    pub param_list: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgChallengeReward {
    pub challenge_id: u32,
    pub reward_id: RewardId,
}

fn level_conds<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<GcgLevelCond>, D::Error> {
    let conds = Vec::<GcgLevelCond>::deserialize(deserializer)?;
    Ok(conds
        .into_iter()
        .filter(|cond| !cond.cond_type.is_empty())
        .collect())
}

fn challenge_rewards<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<GcgChallengeReward>, D::Error> {
    let rewards = Vec::<GcgChallengeReward>::deserialize(deserializer)?;
    Ok(rewards
        .into_iter()
        .filter(|reward| reward.challenge_id != 0)
        .collect())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgGameRewardRow {
    pub level_id: u32,
    /// `PVE_MONSTER` or empty.
    pub level_type: String,
    #[serde(deserialize_with = "level_conds")]
    pub cond_list: Vec<GcgLevelCond>,
    #[serde(deserialize_with = "challenge_rewards")]
    pub challenge_reward_list: Vec<GcgChallengeReward>,
    pub group_id: u32,
}

impl Row for GcgGameRewardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level_id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgChallengeRow {
    pub id: u32,
    /// `GCG_CHALLENGE_ROUND_NUM` and the other `GCGChallengeType` names.
    #[serde(rename = "type")]
    pub challenge_type: String,
    pub param_list: Vec<String>,
    pub progress: u32,
    pub is_achieve_fail: bool,
}

impl Row for GcgChallengeRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgWorldLevelRow {
    pub id: u32,
    pub level_id: u32,
    pub npc_id: u32,
    pub talk_id: u32,
    pub unlock_cond: String,
    pub unlock_param: u32,
}

impl Row for GcgWorldLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgBossLevelRow {
    pub id: u32,
    pub normal_level_id: u32,
    pub hard_level_id: u32,
    pub monster_id: u32,
    pub unlock_cond: String,
    pub unlock_param: u32,
}

impl Row for GcgBossLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// One `normalLevelList` entry: the level and the Invokation level that opens it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgGatedLevel {
    pub gcg_level: u32,
    pub level_id: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgCharacterLevelRow {
    pub id: u32,
    pub avatar_id: u32,
    pub npc_id: u32,
    pub normal_level_id: u32,
    pub hard_level_id: u32,
    pub normal_level_list: Vec<GcgGatedLevel>,
    pub is_need_unlock: bool,
    pub cost_item_id: u32,
    pub cost_count: u32,
    /// Absent on 3.4 to 4.0 and 7.2 rows alike, so no character waits or is ever busy.
    pub pre_quest_id: QuestId,
    pub cond_quest_list: Vec<QuestId>,
}

impl Row for GcgCharacterLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgQuestLevelRow {
    pub level_id: u32,
    pub quest_id: u32,
}

impl Row for GcgQuestLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level_id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgOtherLevelRow {
    pub level_id: u32,
    pub talk_id: Vec<u32>,
}

impl Row for GcgOtherLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level_id
    }
}

/// Keyed by Invokation level.
///
/// The top level has no `exp`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgLevelRow {
    pub level: u32,
    pub exp: u32,
    pub reward_id: RewardId,
}

impl Row for GcgLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level
    }
}

/// Keyed by the level it holds: no level past it until its main quest is finished.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgLevelLockRow {
    pub unlock_level: u32,
    pub unlock_main_quest_id: MainQuestId,
}

impl Row for GcgLevelLockRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.unlock_level
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgProficiencyReward {
    pub proficiency: u32,
    pub reward_id: RewardId,
}

fn proficiency_rewards<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<GcgProficiencyReward>, D::Error> {
    let rewards = Vec::<GcgProficiencyReward>::deserialize(deserializer)?;
    Ok(rewards
        .into_iter()
        .filter(|reward| reward.proficiency != 0)
        .collect())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgProficiencyRewardRow {
    pub card_id: u32,
    #[serde(deserialize_with = "proficiency_rewards")]
    pub proficiency_reward_list: Vec<GcgProficiencyReward>,
}

impl Row for GcgProficiencyRewardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.card_id
    }
}

/// The 7.2 rows carry only the id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgMatchRow {
    pub id: u32,
    /// The game a lone player's AI fallback plays. Server data, 0 without it.
    pub ai_game_id: u32,
    /// 3.4's AI seat pictures, misspelt as there. Server data, empty without it.
    pub ai_profile_pictrue_list: Vec<u32>,
}

impl Row for GcgMatchRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// One arena schedule.
///
/// Both times are the region's wall clock, `end_time` its last second.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GcgArenaScheduleRow {
    pub schedule_id: u32,
    #[serde(deserialize_with = "local_time")]
    pub start_time: LocalTime,
    #[serde(deserialize_with = "local_time")]
    pub end_time: LocalTime,
}

impl Row for GcgArenaScheduleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.schedule_id
    }
}

/// The arena's one value row.
///
/// Its other three numbers are unnamed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GcgArenaValueRow {
    pub id: u32,
    #[serde(default)]
    pub match_id: u32,
    /// Read by the 7.2 settle page as the hearts a run has.
    #[serde(alias = "IJIPPEKAPHJ")]
    pub fail_limit: u32,
    /// Read by the 7.2 settle page as the count it shows the wins against.
    #[serde(alias = "MGDDHIIPHBD")]
    pub win_limit: u32,
}

impl Row for GcgArenaValueRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivityGCGPVEExcelConfigData`: one PvE activity challenge of three levels (7.2 only).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GcgPveChallengeRow {
    pub id: u32,
    pub schedule_id: u32,
    pub level_list: Vec<GcgPveLevel>,
    /// The challenge affixes, then the skill affixes. The start picks one of each or 0.
    #[serde(rename = "DBHGLFOFDIE")]
    pub affix_lists: Vec<Vec<u32>>,
}

impl Row for GcgPveChallengeRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `GCGInitHand`: who takes a duel's first turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum GcgInitHand {
    /// The first seat: the player against the AI.
    #[serde(rename = "SELF")]
    First,
    #[serde(rename = "OPPONENT")]
    Second,
    #[default]
    #[serde(rename = "RANDOM", other)]
    Random,
}

/// `GCGFestivalModeType`, Heated Battle Mode's rule sets (7.2 only).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum GcgFestivalMode {
    #[default]
    #[serde(rename = "GCG_FESTIVAL_MODE_TYPE_NONE")]
    None,
    /// Omnipotent Guide.
    #[serde(rename = "GCG_FESTIVAL_MODE_TYPE_PAIMON")]
    Paimon,
    /// The Profound Purpose of Practice.
    #[serde(rename = "GCG_FESTIVAL_MODE_TYPE_COST_REDUCTION")]
    CostReduction,
    /// Reinforcements.
    #[serde(rename = "GCG_FESTIVAL_MODE_TYPE_FAST")]
    Fast,
    /// Tactical Formation.
    #[serde(rename = "GCG_FESTIVAL_MODE_TYPE_PICK")]
    Pick,
    /// Sprinting Stratagems.
    #[serde(rename = "GCG_FESTIVAL_MODE_TYPE_RUSH_PICK")]
    RushPick,
    /// Automatic Artistry.
    #[serde(rename = "GCG_FESTIVAL_MODE_TYPE_ABC")]
    Abc,
    #[serde(other)]
    Unknown,
}

impl GcgFestivalMode {
    /// The rule sets Open Shen runs.
    ///
    /// Multi refuses a game of any other, matching its match.
    pub const fn is_built(self) -> bool {
        matches!(
            self,
            Self::Paimon
                | Self::CostReduction
                | Self::Fast
                | Self::Pick
                | Self::RushPick
                | Self::Abc
        )
    }

    /// The modes whose players draft their characters before the duel.
    pub const fn is_pick(self) -> bool {
        matches!(self, Self::Pick | Self::RushPick)
    }

    /// `GCGFestivalModeType`'s number, as invites and watcher params name a mode. 0 for none.
    pub const fn number(self) -> u32 {
        match self {
            Self::None | Self::Unknown => 0,
            Self::Paimon => 1,
            Self::CostReduction => 2,
            Self::Fast => 3,
            Self::Pick => 4,
            Self::RushPick => 5,
            Self::Abc => 6,
        }
    }
}

/// `ActivityGCGFestivalExcelConfigData`: the rule set of one Heated Battle Mode schedule.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgFestivalRow {
    /// The activity schedule id the 7.2 client looks the row up by.
    pub id: u32,
    /// What the 7.2 festival page sends as `PlayerStartMatchReq.match_id`.
    pub match_id: u32,
    pub mode_type: GcgFestivalMode,
    /// The schedule's day, counted from 1, the mode opens on.
    pub open_day: u32,
    pub close_day: u32,
}

impl Row for GcgFestivalRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// A PvE challenge's level.
///
/// `id` is a game id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GcgPveLevel {
    pub id: u32,
    #[serde(default)]
    pub base_score: u32,
}

/// `ActivityGCGPVEAffixExcelConfigData`: what a chosen PvE affix adds to a win's score (7.2 only).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GcgPveAffixRow {
    pub id: u32,
    /// `GCG_AFFIX_CHALLENGE` (`param` a `GCGChallengeExcelConfigData` id) or `GCG_AFFIX_SKILL`.
    #[serde(rename = "type")]
    pub affix_type: String,
    pub param: u32,
    #[serde(default)]
    pub score: u32,
}

impl Row for GcgPveAffixRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// An Endless Swarm or puzzle stage of the 7.2 card game PvE activities, keyed by stage id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GcgPveStageRow {
    pub id: u32,
    pub schedule_id: u32,
    /// A `GCGGameExcelConfigData` id.
    #[serde(rename = "FJDFELKKGJG")]
    pub game_id: u32,
    /// An Endless Swarm stage's round count, 3 to 5. Puzzle rows have none.
    #[serde(rename = "MIAEMIBMCNM", default)]
    pub rounds: u32,
}

impl Row for GcgPveStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivityGCGPVEInfiniteMonsterScoreExcelConfigData`: what defeating one enemy card scores.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GcgPveInfiniteScoreRow {
    pub id: u32,
    #[serde(rename = "FJDFELKKGJG")]
    pub game_id: u32,
    pub card_id: u32,
    pub score: u32,
}

impl Row for GcgPveInfiniteScoreRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// A reward watcher of a card game PvE challenge or stage.
///
/// The activity row lists only the last's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GcgPveRewardRow {
    pub id: u32,
    /// A challenge id of `GCG_PVE`, else a stage id of its own kind.
    pub challenge_id: u32,
    pub watcher_id: u32,
}

impl Row for GcgPveRewardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `GCGGameGroupExcelConfigData`: a group of tutorial levels, in the order they are played.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgGameGroupRow {
    pub id: u32,
    pub level_list: Vec<u32>,
}

impl Row for GcgGameGroupRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `GCGPickGroupExcelConfigData`: a pick draft candidate, a character and its cards (7.2 only).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GcgPickGroupRow {
    pub id: u32,
    pub character_id: u32,
    /// The action cards the character brings, four on most 7.2 rows and ten on some.
    #[serde(rename = "ILKELMDBGIO")]
    pub cards: Vec<u32>,
    #[serde(rename = "HCGOAMBFGDM")]
    pub weight: u32,
}

impl Row for GcgPickGroupRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `GCGDeckCardExcelConfigData`: a talent card's character, 0 on every other card.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgDeckCardRow {
    pub id: u32,
    pub related_character_id: u32,
}

impl Row for GcgDeckCardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ActivityJourneyGCGPickStageExcelConfigData`: a journey pick stage's levels (7.2 only).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GcgPickStageRow {
    pub id: u32,
    pub normal_level_id: u32,
    pub hard_level_id: u32,
    /// The stage's eight pick group ids. Its three other lists are not read.
    #[serde(rename = "DKJKEBIACBM")]
    pub candidates: Vec<u32>,
}

impl Row for GcgPickStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Anything but a character guest is a normal guest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum GcgWeekNpcType {
    #[serde(rename = "WEEK_NPC_NORMAL")]
    Normal,
    #[serde(rename = "WEEK_NPC_CHARACTER")]
    Character,
    #[default]
    #[serde(other)]
    None,
}

/// One `levelCondList` entry: the guest's level from that Invokation level on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgWeekLevelCond {
    pub gcg_level: u32,
    pub level_id: u32,
}

/// A weekly guest, keyed by the id the week challenge packets carry as `npc_id`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgWeekLevelRow {
    pub id: u32,
    pub npc_type: GcgWeekNpcType,
    pub level_cond_list: Vec<GcgWeekLevelCond>,
    pub cond_quest_list: Vec<QuestId>,
    pub open_quest_id: QuestId,
    pub open_gcg_level: u32,
    pub is_use_stand_scene_point: bool,
}

impl GcgWeekLevelRow {
    /// The level of the highest cond `gcg_level` reaches, else 0.
    pub fn level_at(&self, gcg_level: u32) -> u32 {
        self.level_cond_list
            .iter()
            .filter(|cond| cond.level_id != 0 && cond.gcg_level <= gcg_level)
            .max_by_key(|cond| cond.gcg_level)
            .map_or(0, |cond| cond.level_id)
    }
}

impl Row for GcgWeekLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// One weighted plan: how many of each refresh day's guests are characters.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgWeekNpcRefresh {
    #[serde(alias = "CHJLNJAMCJA")]
    pub character_npc_refresh_list: Vec<u32>,
    pub weight: u32,
}

/// Scrambled on 7.2, located by value.
///
/// `gcgLevel` equals `dailyRefreshCount` on both 7.2 rows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgWeekRefreshRow {
    #[serde(alias = "CIEAGKLCHJK")]
    pub gcg_level: u32,
    #[serde(alias = "OMAPHBJEPNL")]
    pub refresh_days: u32,
    #[serde(alias = "PPECGHPKAPM")]
    pub daily_refresh_count: u32,
    #[serde(alias = "FMNCGBOGHPH")]
    pub npc_refresh_list: Vec<GcgWeekNpcRefresh>,
}

impl Row for GcgWeekRefreshRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.gcg_level
    }
}

/// One tavern seating.
///
/// Which point list is the basic one is a candidate, located by value.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgSceneDistributionRow {
    pub id: u32,
    #[serde(alias = "ANAMDHGNCEJ")]
    pub basic_scene_point_list: Vec<u32>,
    #[serde(alias = "PHMANODCJEL")]
    pub extra_scene_point_list: Vec<u32>,
    #[serde(alias = "JAIEDJNADAA")]
    pub cat_suite_index: u32,
    /// Where an invited tavern character sits.
    #[serde(alias = "DIIMJDJDOEJ")]
    pub invite_scene_point: u32,
}

impl Row for GcgSceneDistributionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum GcgPointMotionType {
    #[default]
    #[serde(rename = "POINT_MOTION_NONE")]
    None,
    #[serde(rename = "POINT_MOTION_SIT")]
    Sit,
    #[serde(rename = "POINT_MOTION_STAND")]
    Stand,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgScenePointRow {
    pub id: u32,
    pub motion_type: GcgPointMotionType,
}

impl Row for GcgScenePointRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// A tavern regular with a fixed level.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GcgSceneConstNpcRow {
    pub id: u32,
    pub npc_id: u32,
    pub level_id: u32,
    pub pre_quest_id: QuestId,
    pub cond_quest_list: Vec<QuestId>,
}

impl Row for GcgSceneConstNpcRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// The `CONST_VALUE_GCG_*` limits a duel's decks and length follow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GcgLimits {
    pub deck_size: u32,
    pub character_count: u32,
    pub copy_limit: u32,
    pub round_limit: u32,
}

impl GcgLimits {
    pub fn from_const_values(values: &ConstValues) -> Result<Self, String> {
        let read = |name: &str| values.u32(name).ok_or_else(|| format!("{name} is missing"));

        Ok(Self {
            deck_size: read(DECK_SIZE)?,
            character_count: read(CHARACTER_COUNT)?,
            copy_limit: read(COPY_LIMIT)?,
            round_limit: read(ROUND_LIMIT)?,
        })
    }
}

/// The card game's tables, `Area::Gcg`.
#[derive(Debug, Default)]
pub struct GcgTables {
    pub characters: Table<GcgCharRow>,
    pub cards: Table<GcgCardRow>,
    /// The optional `GCGChooseExcelConfigData`. Only the NPC's card targets read it.
    pub chooses: Table<GcgChooseRow>,
    pub skills: Table<GcgSkillRow>,
    pub decks: Table<GcgDeckRow>,
    pub rules: Table<GcgRuleRow>,
    pub reactions: Table<GcgReactionRow>,
    pub games: Table<GcgGameRow>,
    /// The optional `GCGGameGroupExcelConfigData`: the tutorial level groups.
    pub game_groups: Table<GcgGameGroupRow>,
    /// Keyed by keyword id.
    pub costs: Table<GcgCostRow>,
    pub card_faces: Table<GcgCardFaceRow>,
    pub card_backs: Table<GcgDeckCosmeticRow>,
    pub fields: Table<GcgDeckCosmeticRow>,
    pub deck_storages: Table<GcgDeckStorageRow>,
    /// Keyed by level id, which is also a game id.
    pub game_rewards: Table<GcgGameRewardRow>,
    pub challenges: Table<GcgChallengeRow>,
    pub world_levels: Table<GcgWorldLevelRow>,
    pub boss_levels: Table<GcgBossLevelRow>,
    pub character_levels: Table<GcgCharacterLevelRow>,
    pub quest_levels: Table<GcgQuestLevelRow>,
    pub other_levels: Table<GcgOtherLevelRow>,
    pub levels: Table<GcgLevelRow>,
    pub level_locks: Table<GcgLevelLockRow>,
    /// Keyed by character card id.
    pub proficiency_rewards: Table<GcgProficiencyRewardRow>,
    pub matches: Table<GcgMatchRow>,
    /// The optional `Server/Gcg/MatchName.json`, every match's AI seat names. Empty without it.
    pub match_names: Vec<GcgMatchNameRow>,
    pub arena_schedules: Table<GcgArenaScheduleRow>,
    pub arena_values: Table<GcgArenaValueRow>,
    pub pve_challenges: Table<GcgPveChallengeRow>,
    pub pve_affixes: Table<GcgPveAffixRow>,
    /// `ActivityGCGPVEInfiniteLevelExcelConfigData`, the Endless Swarm stages.
    pub pve_infinite_stages: Table<GcgPveStageRow>,
    pub pve_infinite_scores: Table<GcgPveInfiniteScoreRow>,
    /// `ActivityGCGPVEPuzzleLevelExcelConfigData`.
    pub pve_puzzle_stages: Table<GcgPveStageRow>,
    /// `ActivityGCGPVERewardConfigData`.
    pub pve_rewards: Table<GcgPveRewardRow>,
    pub pve_infinite_rewards: Table<GcgPveRewardRow>,
    pub pve_puzzle_rewards: Table<GcgPveRewardRow>,
    pub pick_groups: Table<GcgPickGroupRow>,
    pub pick_stages: Table<GcgPickStageRow>,
    /// The optional `GCGDeckCardExcelConfigData`. Only a pick draft's random cards read it.
    pub deck_cards: Table<GcgDeckCardRow>,
    /// Keyed by activity schedule id.
    pub festivals: Table<GcgFestivalRow>,
    pub week_levels: Table<GcgWeekLevelRow>,
    /// Keyed by the lowest Invokation level each applies from.
    pub week_refreshes: Table<GcgWeekRefreshRow>,
    pub scene_distributions: Table<GcgSceneDistributionRow>,
    pub scene_points: Table<GcgScenePointRow>,
    pub scene_const_npcs: Table<GcgSceneConstNpcRow>,
    pub limits: GcgLimits,
    /// The optional `Server/Gcg/CardLimit.json`. A card without a row has no copy limit.
    pub card_limits: Table<GcgCardLimitRow>,
    /// The optional `Server/Gcg/CardPreview.json`. A card without a row is never previewed.
    pub card_previews: Table<GcgCardPreviewRow>,
    /// The optional `Server/GCGPickDraft.json`. A journey stage without a row has no draft.
    pub pick_drafts: Table<GcgPickDraftRow>,
    /// The optional `Server/Gcg/DeckAi.json`. A deck without a row plays the default AI tree.
    pub deck_ais: Table<GcgDeckAiRow>,
    /// The optional `Server/Gcg/CardAi.json`.
    pub card_ais: Table<GcgCardAiRow>,
    /// The optional `Server/Gcg/RuleAi.json`.
    pub rule_ais: Table<GcgRuleAiRow>,
    /// The optional `Server/Gcg/SkillAi.json`. A skill without a row is never held back.
    pub skill_ais: Table<GcgSkillAiRow>,
    /// The optional `Server/Gcg/CharacterAi.json`.
    pub character_ais: Table<GcgCharacterAiRow>,
    /// The optional `Server/Gcg/PveRule.json`, by enemy deck.
    pub pve_rules: Table<GcgPveRuleRow>,
    /// Raw `Server/Gcg/Ai/<name>.xml` behaviour trees by file stem. Empty without the folder.
    pub ai_trees: BTreeMap<String, Box<[u8]>>,
    /// Raw `Server/Gcg/Skill/<skillJson>.json` files by `skillJson`. Empty without the folder.
    pub scripts: BTreeMap<String, Box<[u8]>>,
    /// `BinOutput/GCG/Gcg_DeclaredValueSet` by `skillJson`. Empty without the folder.
    pub declared_values: BTreeMap<String, BTreeMap<i32, GcgDeclaredValue>>,
}

impl GcgTables {
    pub fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut load = GcgLoad { pack, errors: Vec::new() };
        let mut tables = Self {
            characters: load.table(CHAR_EXCEL),
            cards: load.table(CARD_EXCEL),
            chooses: load.optional_table(CHOOSE_EXCEL),
            skills: load.table(SKILL_EXCEL),
            decks: load.table(DECK_EXCEL),
            rules: load.table(RULE_EXCEL),
            reactions: load.table(REACTION_EXCEL),
            games: load.table(GAME_EXCEL),
            game_groups: load.optional_table(GAME_GROUP_EXCEL),
            costs: load.table(COST_EXCEL),
            card_faces: load.table(CARD_FACE_EXCEL),
            card_backs: load.table(DECK_BACK_EXCEL),
            fields: load.table(DECK_FIELD_EXCEL),
            deck_storages: load.table(DECK_STORAGE_EXCEL),
            game_rewards: load.table(GAME_REWARD_EXCEL),
            challenges: load.table(CHALLENGE_EXCEL),
            world_levels: load.table(WORLD_LEVEL_EXCEL),
            boss_levels: load.table(BOSS_LEVEL_EXCEL),
            character_levels: load.table(CHARACTER_LEVEL_EXCEL),
            quest_levels: load.table(QUEST_LEVEL_EXCEL),
            other_levels: load.table(OTHER_LEVEL_EXCEL),
            levels: load.table(LEVEL_EXCEL),
            level_locks: load.table(LEVEL_LOCK_EXCEL),
            proficiency_rewards: load.table(PROFICIENCY_REWARD_EXCEL),
            matches: load.table(MATCH_EXCEL),
            match_names: load.optional_rows(MATCH_NAME_OVERLAY),
            arena_schedules: load.optional_table(ARENA_SCHEDULE_EXCEL),
            arena_values: load.optional_table(ARENA_VALUE_EXCEL),
            pve_challenges: load.optional_table(PVE_CHALLENGE_EXCEL),
            pve_affixes: load.optional_table(PVE_AFFIX_EXCEL),
            pve_infinite_stages: load.optional_table(PVE_INFINITE_EXCEL),
            pve_infinite_scores: load.optional_table(PVE_INFINITE_SCORE_EXCEL),
            pve_puzzle_stages: load.optional_table(PVE_PUZZLE_EXCEL),
            pve_rewards: load.optional_table(PVE_REWARD_EXCEL),
            pve_infinite_rewards: load.optional_table(PVE_INFINITE_REWARD_EXCEL),
            pve_puzzle_rewards: load.optional_table(PVE_PUZZLE_REWARD_EXCEL),
            pick_groups: load.optional_table(PICK_GROUP_EXCEL),
            pick_stages: load.optional_table(PICK_STAGE_EXCEL),
            deck_cards: load.optional_table(DECK_CARD_EXCEL),
            festivals: load.optional_table(FESTIVAL_EXCEL),
            week_levels: load.table(WEEK_LEVEL_EXCEL),
            week_refreshes: load.table(WEEK_REFRESH_EXCEL),
            scene_distributions: load.table(SCENE_DISTRIBUTION_EXCEL),
            scene_points: load.table(SCENE_POINT_EXCEL),
            scene_const_npcs: load.table(SCENE_CONST_NPC_EXCEL),
            limits: limits(pack, &mut load.errors),
            card_limits: load.optional_table(CARD_LIMIT_OVERLAY),
            card_previews: load.optional_table(CARD_PREVIEW_OVERLAY),
            pick_drafts: pick_drafts(&mut load),
            deck_ais: load.optional_table(DECK_AI_OVERLAY),
            card_ais: load.optional_table(CARD_AI_OVERLAY),
            rule_ais: load.optional_table(RULE_AI_OVERLAY),
            skill_ais: load.optional_table(SKILL_AI_OVERLAY),
            character_ais: load.optional_table(CHARACTER_AI_OVERLAY),
            pve_rules: load.optional_table(PVE_RULE_OVERLAY),
            ai_trees: raw_files(pack, AI_TREE_DIR, ".xml", &mut load.errors).unwrap_or_default(),
            scripts: scripts(pack, &mut load.errors),
            declared_values: declared_values(pack, &mut load.errors),
        };

        let matches = std::mem::take(&mut tables.matches);
        let festivals = tables.festivals.iter().map(|row| row.match_id);
        let arena = tables.arena_values.iter().map(|row| row.match_id);
        tables.matches = with_named_matches(matches, festivals.chain(arena));

        if load.errors.is_empty() {
            Ok(tables)
        } else {
            Err(load.errors)
        }
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.characters.len(),
            self.cards.len(),
            self.skills.len(),
            self.decks.len(),
            self.rules.len(),
            self.reactions.len(),
            self.games.len(),
            self.game_groups.len(),
            self.costs.len(),
            self.card_faces.len(),
            self.card_backs.len(),
            self.fields.len(),
            self.deck_storages.len(),
            self.game_rewards.len(),
            self.challenges.len(),
            self.world_levels.len(),
            self.boss_levels.len(),
            self.character_levels.len(),
            self.quest_levels.len(),
            self.other_levels.len(),
            self.levels.len(),
            self.level_locks.len(),
            self.proficiency_rewards.len(),
            self.matches.len(),
            self.arena_schedules.len(),
            self.arena_values.len(),
            self.pve_challenges.len(),
            self.pve_affixes.len(),
            self.pve_infinite_stages.len(),
            self.pve_infinite_scores.len(),
            self.pve_puzzle_stages.len(),
            self.pve_rewards.len(),
            self.pve_infinite_rewards.len(),
            self.pve_puzzle_rewards.len(),
            self.pick_groups.len(),
            self.pick_stages.len(),
            self.festivals.len(),
            self.week_levels.len(),
            self.week_refreshes.len(),
            self.scene_distributions.len(),
            self.scene_points.len(),
            self.scene_const_npcs.len(),
            self.scripts.len(),
            self.declared_values.len(),
        ]
    }

    /// Every level id the level family tables name, each of which must be a game id.
    pub fn level_ids(&self) -> Vec<u32> {
        let mut ids = Vec::new();
        ids.extend(self.world_levels.iter().map(|row| row.level_id));
        for row in self.boss_levels.iter() {
            ids.extend([row.normal_level_id, row.hard_level_id]);
        }

        for row in self.character_levels.iter() {
            ids.extend([row.normal_level_id, row.hard_level_id]);
            ids.extend(row.normal_level_list.iter().map(|gated| gated.level_id));
        }

        ids.extend(self.quest_levels.iter().map(|row| row.level_id));
        ids.extend(self.other_levels.iter().map(|row| row.level_id));
        ids.retain(|id| *id != 0);
        ids.sort_unstable();
        ids.dedup();

        ids
    }

    /// The row with the highest `gcgLevel` up to `level`.
    pub fn week_refresh(&self, level: u32) -> Option<&GcgWeekRefreshRow> {
        self.week_refreshes
            .iter()
            .rev()
            .find(|row| row.gcg_level <= level)
    }
}

struct GcgLoad<'a> {
    pack: &'a PackDir,
    errors: Vec<PackError>,
}

impl GcgLoad<'_> {
    fn table<R: Row + DeserializeOwned>(&mut self, path: &str) -> Table<R> {
        self.read(path, Presence::Required)
    }

    fn optional_table<R: Row + DeserializeOwned>(&mut self, path: &str) -> Table<R> {
        self.read(path, Presence::Optional)
    }

    fn optional_rows<R: DeserializeOwned>(&mut self, path: &str) -> Vec<R> {
        read_rows(self.pack, path, Presence::Optional).unwrap_or_else(|error| {
            self.errors.push(error);
            Vec::new()
        })
    }

    fn read<R: Row + DeserializeOwned>(&mut self, path: &str, presence: Presence) -> Table<R> {
        let rows = read_rows(self.pack, path, presence);
        let table = rows.and_then(|rows| Table::from_rows(path, rows));

        table.unwrap_or_else(|error| {
            self.errors.push(error);
            Table::default()
        })
    }
}

/// Agent pick: a festival or arena match the 7.2 table lacks reads as an id-only row, as 101 is.
fn with_named_matches(
    matches: Table<GcgMatchRow>,
    named: impl IntoIterator<Item = u32>,
) -> Table<GcgMatchRow> {
    let mut rows: Vec<GcgMatchRow> = matches.iter().cloned().collect();
    for id in named {
        let listed = rows.iter().any(|row| row.id == id);
        if id != 0 && !listed {
            rows.push(GcgMatchRow { id, ..GcgMatchRow::default() });
        }
    }

    Table::from_rows(MATCH_EXCEL, rows).expect("each named match is added once")
}

/// A draft whose rounds cannot finish fails the load, as the player would be left on its page.
fn pick_drafts(load: &mut GcgLoad<'_>) -> Table<GcgPickDraftRow> {
    let drafts: Table<GcgPickDraftRow> = load.optional_table(PICK_DRAFT_OVERLAY);
    for (row, draft) in drafts.iter().enumerate() {
        if let Err(message) = draft.check() {
            load.errors.push(PackError::Invalid {
                path: PICK_DRAFT_OVERLAY.to_owned(),
                row,
                message,
            });
        }
    }

    drafts
}

fn limits(pack: &PackDir, errors: &mut Vec<PackError>) -> GcgLimits {
    let values = read_rows::<ConstValueRow>(pack, CONST_VALUE_EXCEL, Presence::Required)
        .and_then(|rows| ConstValues::from_rows(CONST_VALUE_EXCEL, rows));
    let limits = values.and_then(|values| {
        GcgLimits::from_const_values(&values).map_err(|message| PackError::Invalid {
            path: CONST_VALUE_EXCEL.to_owned(),
            row: 0,
            message,
        })
    });

    limits.unwrap_or_else(|error| {
        errors.push(error);
        GcgLimits::default()
    })
}

fn scripts(pack: &PackDir, errors: &mut Vec<PackError>) -> BTreeMap<String, Box<[u8]>> {
    raw_files(pack, SKILL_SCRIPT_DIR, ".json", errors).unwrap_or_else(|| {
        warn!("the pack has no {SKILL_SCRIPT_DIR}/; no card game skill is scripted");
        BTreeMap::new()
    })
}

/// Each `<dir>/*<extension>` file by stem.
///
/// `None` when the pack lacks the folder.
fn raw_files(
    pack: &PackDir,
    dir: &str,
    extension: &str,
    errors: &mut Vec<PackError>,
) -> Option<BTreeMap<String, Box<[u8]>>> {
    let names = match pack.list(dir, extension, Depth::Top) {
        Ok(names) => names,
        Err(PackError::Io { path, source })
            if path == dir && source.kind() == ErrorKind::NotFound =>
        {
            return None;
        }
        Err(error) => {
            errors.push(error);
            return Some(BTreeMap::new());
        }
    };

    let mut files = BTreeMap::new();
    let read = pack.side_by_side(&names, |name| pack.read(&join(dir, name)));
    for (name, read) in names.iter().zip(read) {
        let stem = name.trim_end_matches(extension).to_owned();
        match read {
            Ok(bytes) => {
                files.insert(stem, bytes.into_boxed_slice());
            }
            Err(error) => errors.push(error),
        }
    }

    Some(files)
}

fn declared_values(
    pack: &PackDir,
    errors: &mut Vec<PackError>,
) -> BTreeMap<String, BTreeMap<i32, GcgDeclaredValue>> {
    let names = match pack.list(DECLARED_VALUE_DIR, ".json", Depth::Top) {
        Ok(names) => names,
        Err(PackError::Io { path, source })
            if path == DECLARED_VALUE_DIR && source.kind() == ErrorKind::NotFound =>
        {
            warn!("the pack has no {DECLARED_VALUE_DIR}/; every declared card game value reads 0");
            return BTreeMap::new();
        }
        Err(error) => {
            errors.push(error);
            return BTreeMap::new();
        }
    };

    let mut sets = BTreeMap::new();
    let read = pack.side_by_side(&names, |name| {
        read_json::<GcgDeclaredValueFile>(pack, &join(DECLARED_VALUE_DIR, name))
    });
    for (name, read) in names.iter().zip(read) {
        let stem = name.trim_end_matches(".json").to_owned();
        match read {
            Ok(file) => {
                sets.insert(stem, file.declared_value_map);
            }
            Err(error) => errors.push(error),
        }
    }

    sets
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::path::PathBuf;

    use super::*;
    use crate::config::ResourcesConfig;

    #[test]
    fn arena_rows_read_the_schedule_times_and_the_limits_through_their_7_2_names() {
        let schedule = r#"{"MBKBNADHJGO": 3543847719, "endTime": "2023-06-01 03:59:59",
            "scheduleId": 6, "startTime": "2023-05-16 04:00:00"}"#;
        let value = r#"{"EHGMBJCIEGB": 10, "EIHHBDKJPEG": 9, "IHFMIPFKADO": 120,
            "IJIPPEKAPHJ": 3, "MAIHDBNKEGP": ["UI_GCG_ARENA_HONEOR_COUNT1"], "MGDDHIIPHBD": 5,
            "id": 1, "matchId": 201}"#;

        let schedule: GcgArenaScheduleRow = serde_json::from_str(schedule).unwrap();
        let value: GcgArenaValueRow = serde_json::from_str(value).unwrap();

        assert_eq!(schedule.schedule_id, 6);
        assert_eq!(
            schedule.start_time,
            LocalTime::parse("2023-05-16 04:00:00").unwrap()
        );
        assert_eq!(
            schedule.end_time,
            LocalTime::parse("2023-06-01 03:59:59").unwrap()
        );
        assert_eq!(
            (value.match_id, value.fail_limit, value.win_limit),
            (201, 3, 5)
        );
    }

    #[test]
    fn a_pve_challenge_row_reads_its_levels_and_its_obfuscated_affix_lists() {
        let json = r#"{"DBHGLFOFDIE": [[101, 102, 103], [100121, 100122, 100123]],
            "DOICHHPEMIP": "UI_Gcg_CardFace_Char_Enemy_BruteRockShield", "id": 1001,
            "levelList": [{"baseScore": 1000, "id": 60111, "type": "GCG_PVE_TYPE_SIMPLE"},
                {"baseScore": 2000, "id": 60112, "type": "GCG_PVE_TYPE_NORMAL"}],
            "nameTextMapHash": 3180630703, "scheduleId": 5143001}"#;

        let row: GcgPveChallengeRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.id, 1001);
        assert_eq!(row.schedule_id, 5_143_001);

        let levels: Vec<(u32, u32)> = row
            .level_list
            .iter()
            .map(|level| (level.id, level.base_score))
            .collect();
        assert_eq!(levels, [(60111, 1000), (60112, 2000)]);
        assert_eq!(
            row.affix_lists,
            [vec![101, 102, 103], vec![100_121, 100_122, 100_123]]
        );
    }

    #[test]
    fn a_festival_row_reads_its_match_mode_and_open_day() {
        let json = r#"{"closeDay": 10, "descTextMapHash": 1164777999, "id": 5119001,
            "matchId": 101, "modeType": "GCG_FESTIVAL_MODE_TYPE_PAIMON",
            "nameTextMapHash": 3904265874, "openDay": 1}"#;

        let row: GcgFestivalRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.match_id), (5_119_001, 101));
        assert_eq!(row.mode_type, GcgFestivalMode::Paimon);
        assert_eq!((row.open_day, row.close_day), (1, 10));
    }

    #[test]
    fn a_festival_or_arena_match_id_the_match_table_lacks_reads_as_an_id_only_row() {
        let match_row = |id, ai_game_id| GcgMatchRow { id, ai_game_id, ..GcgMatchRow::default() };
        let matches = vec![match_row(1, 0), match_row(101, 7)];
        let matches = Table::from_rows("matches", matches).unwrap();

        let matches = with_named_matches(matches, [101, 103, 109, 109, 0, 201]);

        let rows: Vec<GcgMatchRow> = matches.iter().cloned().collect();
        let expected = [
            match_row(1, 0),
            match_row(101, 7),
            match_row(103, 0),
            match_row(109, 0),
            match_row(201, 0),
        ];
        assert_eq!(rows, expected);
    }

    #[test]
    fn a_festival_game_row_reads_its_mode_and_whether_it_skips_the_reroll() {
        let json = r#"{"id": 21, "isIgnoreDicePhase": true, "loadingSituationConfigId": 44,
            "modeType": "GCG_FESTIVAL_MODE_TYPE_PAIMON", "oppoPlayerNameTextMapHash": 1914266557,
            "ruleId": 1}"#;
        let plain = r#"{"id": 9, "oppoPlayerNameTextMapHash": 255702933, "ruleId": 2}"#;

        let festival: GcgGameRow = serde_json::from_str(json).unwrap();
        let plain: GcgGameRow = serde_json::from_str(plain).unwrap();

        assert_eq!(festival.mode_type, GcgFestivalMode::Paimon);
        assert!(festival.is_ignore_dice_phase);

        assert_eq!(plain.mode_type, GcgFestivalMode::None);
        assert!(!plain.is_ignore_dice_phase);
    }

    #[test]
    fn a_guide_game_row_reads_its_skipped_shuffle_and_redraw() {
        let json = r#"{"CMPDMHLLKPF": true, "PPJGIDMKFIE": true, "cardGroupId": 30001,
            "enemyCardGroupId": 30101, "gameType": "PVE", "guideName": "Tutorial_1_1",
            "id": 30101, "initHand": "SELF", "ruleId": 2}"#;
        let plain = r#"{"id": 9, "oppoPlayerNameTextMapHash": 255702933, "ruleId": 2}"#;

        let guide: GcgGameRow = serde_json::from_str(json).unwrap();
        let plain: GcgGameRow = serde_json::from_str(plain).unwrap();

        assert!(guide.is_ignore_deck_shuffle);
        assert!(guide.is_ignore_redraw);
        assert!(!plain.is_ignore_deck_shuffle);
        assert!(!plain.is_ignore_redraw);
    }

    #[test]
    fn a_festival_mode_a_later_pack_adds_reads_as_unknown() {
        let json = r#"{"id": 27, "modeType": "GCG_FESTIVAL_MODE_TYPE_NEXT", "ruleId": 1}"#;

        let row: GcgGameRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.mode_type, GcgFestivalMode::Unknown);
    }

    #[test]
    fn a_pve_stage_row_reads_its_game_through_its_7_2_name() {
        let infinite = r#"{"ADGBPOINAEG": [4207470, 218500744, 743166853], "FJDFELKKGJG": 60221,
            "MIAEMIBMCNM": 4, "id": 1001, "nameTextMapHash": 4073748993, "scheduleId": 5148001}"#;
        let puzzle = r#"{"FJDFELKKGJG": 60311, "PKLBKIDOIFD": [3306, 3203, 3502, 3407],
            "id": 1002, "scheduleId": 5152001, "tabNameTextMapHash": 1922354118}"#;
        let renamed = r#"{"AAAAAAAAAAA": 60311, "id": 1002, "scheduleId": 5152001}"#;

        let infinite: GcgPveStageRow = serde_json::from_str(infinite).unwrap();
        let puzzle: GcgPveStageRow = serde_json::from_str(puzzle).unwrap();
        let renamed = serde_json::from_str::<GcgPveStageRow>(renamed);

        assert_eq!(
            (infinite.id, infinite.schedule_id, infinite.game_id),
            (1001, 5_148_001, 60221)
        );
        assert_eq!((infinite.rounds, puzzle.rounds), (4, 0));
        assert_eq!(
            (puzzle.id, puzzle.schedule_id, puzzle.game_id),
            (1002, 5_152_001, 60311)
        );

        assert!(renamed.is_err(), "{renamed:?}");
    }

    #[test]
    fn an_infinite_score_row_reads_its_game_card_and_score() {
        let json = r#"{"FJDFELKKGJG": 60201, "cardId": 3302, "id": 1, "score": 800}"#;

        let row: GcgPveInfiniteScoreRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.id, row.game_id, row.card_id, row.score),
            (1, 60201, 3302, 800)
        );
    }

    #[test]
    fn a_pve_reward_row_reads_its_challenge_and_watcher() {
        let json = r#"{"challengeId": 1101, "id": 121, "watcherId": 15148181}"#;

        let row: GcgPveRewardRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.id, row.challenge_id, row.watcher_id),
            (121, 1101, 15_148_181)
        );
    }

    #[test]
    fn a_pve_affix_row_reads_its_type_param_and_score() {
        let json = r#"{"descTextMapHash": 958734136, "id": 101, "param": 16, "score": 500,
            "type": "GCG_AFFIX_CHALLENGE"}"#;

        let row: GcgPveAffixRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.id, 101);
        assert_eq!(row.affix_type, "GCG_AFFIX_CHALLENGE");
        assert_eq!((row.param, row.score), (16, 500));
    }

    #[test]
    fn a_pick_group_row_reads_its_cards_and_weight_through_their_7_2_names() {
        let json = r#"{"HCGOAMBFGDM": 100, "ILKELMDBGIO": [211011, 211011, 312011, 311204],
            "characterId": 1101, "id": 101101}"#;

        let row: GcgPickGroupRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.character_id, row.weight), (101_101, 1101, 100));
        assert_eq!(row.cards, [211_011, 211_011, 312_011, 311_204]);
    }

    #[test]
    fn a_pick_stage_row_reads_its_levels_and_candidates_through_their_7_2_names() {
        let json = r#"{"DKJKEBIACBM": [111503, 111504], "GFNDGBDMBHP": [101304],
            "hardLevelId": 50312, "id": 1001, "normalLevelId": 50311}"#;

        let row: GcgPickStageRow = serde_json::from_str(json).unwrap();

        assert_eq!(
            (row.id, row.normal_level_id, row.hard_level_id),
            (1001, 50311, 50312)
        );
        assert_eq!(row.candidates, [111_503, 111_504]);
    }

    #[test]
    fn a_pve_challenge_row_without_its_affix_key_fails_to_load() {
        let renamed = r#"{"AAAAAAAAAAA": [[101], [100121]], "id": 1001,
            "levelList": [{"baseScore": 1000, "id": 60111}], "scheduleId": 5143001}"#;

        let row = serde_json::from_str::<GcgPveChallengeRow>(renamed);

        assert!(row.is_err(), "{row:?}");
    }

    #[test]
    fn an_arena_value_row_without_its_limit_keys_fails_to_load() {
        let renamed = r#"{"id": 1, "matchId": 201, "AAAAAAAAAAA": 3, "BBBBBBBBBBB": 5}"#;

        let value = serde_json::from_str::<GcgArenaValueRow>(renamed);

        assert!(value.is_err(), "{value:?}");
    }

    #[test]
    fn character_and_card_rows_read_their_starting_tokens_without_padding() {
        let character = r#"{"id": 7101, "persistEffectConstraintSkillIdList": [
            {"DJCBNABBOBN": "GCG_TOKEN_ABC_ATK_BASE", "value": 4},
            {"DJCBNABBOBN": "GCG_TOKEN_ATK_ELEMENT", "value": 2}]}"#;
        let card = r#"{"id": 150, "persistEffectConstraintSkillIdList": [
            {"DJCBNABBOBN": "GCG_TOKEN_ABC_ATK_DOWN", "value": 1},
            {"DJCBNABBOBN": "GCG_TOKEN_ABC_ATK_BASE"}, {}, {}]}"#;

        let character: GcgCharRow = serde_json::from_str(character).unwrap();
        let card: GcgCardRow = serde_json::from_str(card).unwrap();

        let token = |token: &str, value| GcgRowToken { token: token.to_owned(), value };
        assert_eq!(
            character.tokens,
            [
                token("GCG_TOKEN_ABC_ATK_BASE", 4),
                token("GCG_TOKEN_ATK_ELEMENT", 2)
            ]
        );
        assert_eq!(
            card.tokens,
            [
                token("GCG_TOKEN_ABC_ATK_DOWN", 1),
                token("GCG_TOKEN_ABC_ATK_BASE", 0)
            ]
        );
    }

    #[test]
    fn character_rows_drop_their_tag_padding() {
        let json = r#"{"EKFBGKBAOGG": ["GCG_TAG_NONE"], "cardType": "GCG_CARD_CHARACTER", "hp": 10,
            "id": 1101, "maxEnergy": 3, "skillList": [11011, 11012, 11013, 11014],
            "tagList": ["GCG_TAG_ELEMENT_CRYO", "GCG_TAG_WEAPON_BOW", "GCG_TAG_NONE"]}"#;

        let row: GcgCharRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.hp, row.max_energy), (1101, 10, 3));
        assert_eq!(row.skill_list, [11011, 11012, 11013, 11014]);
        assert_eq!(row.tag_list, ["GCG_TAG_ELEMENT_CRYO", "GCG_TAG_WEAPON_BOW"]);
    }

    #[test]
    fn character_rows_read_whether_they_leave_the_zone_once_defeated() {
        let flagged = r#"{"id": 3001, "isRemoveAfterDie": true}"#;

        let flagged: GcgCharRow = serde_json::from_str(flagged).unwrap();
        let unflagged: GcgCharRow = serde_json::from_str(r#"{"id": 1101}"#).unwrap();

        assert!(flagged.is_remove_after_die);
        assert!(!unflagged.is_remove_after_die);
    }

    #[test]
    fn skill_rows_read_costs_tags_and_the_script_name_without_padding() {
        let json = r#"{"chooseTargetList": [0, 0], "costList": [{"costType": "GCG_COST_DICE_CRYO",
            "count": 3}, {"costType": "GCG_COST_ENERGY", "count": 3}], "id": 11014,
            "skillJson": "Char_Skill_11014", "skillTagList": ["GCG_SKILL_TAG_Q",
            "GCG_SKILL_TAG_NONE"]}"#;
        let basic = r#"{"costList": [{"costType": "GCG_COST_DICE_VOID", "count": 2}, {}],
            "energyRecharge": 1, "id": 11011, "skillJson": "Effect_Damage_Physic_2",
            "skillTagList": ["GCG_SKILL_TAG_A", "GCG_SKILL_TAG_NONE"]}"#;
        let odd = r#"{"costList": [{"costType": "GCG_COST_ABC_CHARGE_UP", "count": 1}],
            "id": 9, "skillTagList": ["GCG_SKILL_TAG_ABC_CHARGE_UP"]}"#;

        let burst: GcgSkillRow = serde_json::from_str(json).unwrap();
        let basic: GcgSkillRow = serde_json::from_str(basic).unwrap();
        let odd: GcgSkillRow = serde_json::from_str(odd).unwrap();

        assert_eq!(
            burst.cost_list,
            [
                GcgCost { cost_type: GcgCostType::DiceCryo, count: 3 },
                GcgCost { cost_type: GcgCostType::Energy, count: 3 }
            ]
        );
        assert_eq!(burst.skill_tag_list, [GcgSkillTag::Burst]);
        assert_eq!(burst.energy_recharge, 0);
        assert!(burst.choose_target_list.is_empty());

        assert_eq!(basic.cost_list.len(), 1);
        assert_eq!(basic.energy_recharge, 1);
        assert_eq!(basic.skill_json, "Effect_Damage_Physic_2");
        assert_eq!(odd.cost_list[0].cost_type, GcgCostType::Unknown);
        assert_eq!(odd.skill_tag_list, [GcgSkillTag::Unknown]);
    }

    #[test]
    fn a_fighting_spirit_cost_reads_as_special_energy() {
        let json = r#"{"costList": [{"costType": "GCG_COST_DICE_PYRO", "count": 4},
            {"costType": "GCG_COST_SPECIAL_ENERGY", "count": 3}], "id": 13153}"#;

        let row: GcgSkillRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.cost_list[1].cost_type, GcgCostType::SpecialEnergy);
        assert_eq!(row.cost_list[1].count, 3);
    }

    #[test]
    fn a_serpents_subtlety_cost_reads_as_skirk_special_energy() {
        let json = r#"{"costList": [{"costType": "GCG_COST_DICE_CRYO", "count": 3},
            {"costType": "GCG_COST_SKIRK_SPECIAL_ENERGY", "count": 2}], "id": 11163}"#;

        let row: GcgSkillRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.cost_list[1].cost_type, GcgCostType::SkirkSpecialEnergy);
        assert_eq!(row.cost_list[1].count, 2);
    }

    #[test]
    fn choose_rows_drop_their_padding_and_read_a_missing_value_as_zero() {
        let json = r#"{"aiCondList": [{}], "cardType": "GCG_CARD_CHARACTER",
            "condList": [{"type": "IS_ALIVE_CHARACTER"}, {"type": "CARD", "value": 1101},
            {"type": "SOMETHING_NEWER", "value": 2}, {}], "id": 11101,
            "sortList": [{"larger": true, "type": "CHARACTER_ORDER"}, {"type": "HP"},
            {"type": "HAS_TAG", "tag": "GCG_TAG_ELEMENT_CRYO"}, {}],
            "tagList": ["GCG_TAG_WEAPON_CATALYST", "GCG_TAG_NONE"], "targetCamp": "FRIENDLY",
            "EDHHGFAGEEC": 1}"#;

        let row: GcgChooseRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.target_camp, GcgChooseCamp::Friendly);
        assert_eq!(row.card_type, GcgCardType::Character);
        assert_eq!(row.tag_list, ["GCG_TAG_WEAPON_CATALYST"]);

        let conds: Vec<_> = row.cond_list.iter().map(|c| (c.kind, c.value)).collect();
        assert_eq!(
            conds,
            [
                (Some(GcgChooseCondType::IsAliveCharacter), 0),
                (Some(GcgChooseCondType::Card), 1101),
                (Some(GcgChooseCondType::Unknown), 2),
            ]
        );

        let sorts: Vec<_> = row.sort_list.iter().map(|s| (s.kind, s.larger)).collect();
        assert_eq!(
            sorts,
            [
                (Some(GcgChooseSortType::CharacterOrder), true),
                (Some(GcgChooseSortType::Hp), false),
                (Some(GcgChooseSortType::HasTag), false),
            ]
        );
        assert_eq!(row.sort_list[2].tag, "GCG_TAG_ELEMENT_CRYO");
    }

    #[test]
    fn card_rows_read_type_costs_and_targets() {
        let json = r#"{"cardType": "GCG_CARD_MODIFY", "chooseTargetList": [111, 0],
            "costList": [{"costType": "GCG_COST_DICE_SAME", "count": 2}, {}], "id": 311101,
            "isCanObtain": true, "skillList": [3110001], "tagList": ["GCG_TAG_WEAPON",
            "GCG_TAG_WEAPON_CATALYST", "GCG_TAG_NONE"], "NAKPOMIPLBH": 3917581988}"#;

        let row: GcgCardRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.card_type, GcgCardType::Modify);
        assert_eq!(row.cost_list[0].cost_type, GcgCostType::DiceSame);
        assert_eq!(row.choose_target_list, [111]);
        assert_eq!(row.skill_list, [3110001]);
        assert_eq!(row.tag_list, ["GCG_TAG_WEAPON", "GCG_TAG_WEAPON_CATALYST"]);
        assert!(row.is_can_obtain);
        assert!(row.token_to_show.is_empty());
    }

    #[test]
    fn a_summon_card_row_reads_the_name_of_its_shown_token() {
        let json = r#"{"cardType": "GCG_CARD_SUMMON", "id": 112011,
            "tokenToShow": "GCG_TOKEN_LIFE"}"#;

        let row: GcgCardRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.token_to_show, "GCG_TOKEN_LIFE");
    }

    #[test]
    fn the_rule_row_reads_its_turn_time_and_bonus_pools_from_the_7_2_keys() {
        let rule: GcgRuleRow = serde_json::from_str(
            r#"{"CNPONNEIBDM": 60, "EEHLFDDJNBH": 40, "FENBFAOFJHF": 45, "id": 1,
                "PNKOHBGIJPM": 25, "PPHOAOPGFGF": 26}"#,
        )
        .unwrap();
        assert_eq!(rule.turn_time, 25);
        assert_eq!(
            (rule.start_bonus_time, rule.roll_bonus_time, rule.round_time),
            (45, 40, 60)
        );
    }

    #[test]
    fn rule_reaction_deck_and_game_rows_read_their_named_fields() {
        let rule: GcgRuleRow = serde_json::from_str(
            r#"{"AGHKEPGNNDE": 5, "drawCardNum": 2, "elementReactionList": [101, 102],
                "GGMHGAOOLCH": 10, "id": 2, "initTimeOut": 100, "NMIOMMNKBEF": 4}"#,
        )
        .unwrap();
        let reaction: GcgReactionRow = serde_json::from_str(
            r#"{"elementType1": "GCG_ELEMENT_CRYO", "elementType2": "GCG_ELEMENT_PYRO",
                "id": 101, "skillId": 101}"#,
        )
        .unwrap();
        let deck: GcgDeckRow = serde_json::from_str(
            r#"{"cardList": [311302, 311302], "characterList": [1301, 1303, 1203], "id": 1,
                "initHpList": [{"condCount": 3, "id": 3201}, {}]}"#,
        )
        .unwrap();
        let game: GcgGameRow = serde_json::from_str(
            r#"{"enemyCardGroupId": 12305, "gameType": "AI", "id": 1255, "initHand": "SELF",
                "ruleId": 2}"#,
        )
        .unwrap();

        assert_eq!(rule.draw_card_num, 2);
        assert_eq!(rule.element_reaction_list, [101, 102]);
        assert_eq!(rule.init_time_out, 100);
        assert_eq!(
            (
                rule.first_draw_num,
                rule.second_draw_num,
                rule.hand_card_limit
            ),
            (5, 4, 10)
        );
        assert_eq!(
            (reaction.element_type1, reaction.element_type2),
            (GcgElement::Cryo, GcgElement::Pyro)
        );
        assert_eq!(reaction.skill_id, 101);
        assert_eq!(deck.character_list, [1301, 1303, 1203]);
        assert_eq!(deck.card_list, [311302, 311302]);

        let reserve: Vec<(u32, u32)> = deck
            .reserve
            .iter()
            .map(|row| (row.id, row.cond_count))
            .collect();
        assert_eq!(reserve, [(3201, 3), (0, 0)]);
        assert_eq!((game.rule_id, game.enemy_card_group_id), (2, 12305));
        assert_eq!(game.card_group_id, 0);
        assert_eq!(game.game_type, "AI");
        assert_eq!(game.init_hand, GcgInitHand::First);
    }

    #[test]
    fn a_game_without_init_hand_is_random_and_opponent_is_the_second_seat() {
        let game = |json| serde_json::from_str::<GcgGameRow>(json).unwrap().init_hand;

        assert_eq!(game(r#"{"id": 1}"#), GcgInitHand::Random);
        assert_eq!(
            game(r#"{"id": 1, "initHand": "OPPONENT"}"#),
            GcgInitHand::Second
        );
    }

    #[test]
    fn an_unknown_init_hand_reads_as_random() {
        let game: GcgGameRow = serde_json::from_str(r#"{"id": 1, "initHand": "BOTH"}"#).unwrap();

        assert_eq!(game.init_hand, GcgInitHand::Random);
    }

    #[test]
    fn a_match_row_reads_its_ai_game_and_none_without_one() {
        let row = |json| serde_json::from_str::<GcgMatchRow>(json).unwrap();

        assert_eq!(row(r#"{"id": 1, "aiGameId": 10}"#).ai_game_id, 10);
        assert_eq!(row(r#"{"id": 101}"#).ai_game_id, 0);
    }

    #[test]
    fn a_match_row_reads_its_ai_pictures_and_none_without_them() {
        let row = |json| serde_json::from_str::<GcgMatchRow>(json).unwrap();

        let listed = row(r#"{"id": 1, "aiProfilePictrueList": [10000002, 10000003]}"#);
        assert_eq!(listed.ai_profile_pictrue_list, [10000002, 10000003]);
        assert!(row(r#"{"id": 104}"#).ai_profile_pictrue_list.is_empty());
    }

    #[test]
    fn a_deck_card_row_reads_its_talent_character() {
        let card: GcgDeckCardRow =
            serde_json::from_str(r#"{"id": 211011, "relatedCharacterId": 1101, "itemID": 1}"#)
                .unwrap();

        assert_eq!(card.related_character_id, 1101);
    }

    #[test]
    fn a_character_level_row_reads_its_pre_quest_and_cond_quests() {
        let character: GcgCharacterLevelRow = serde_json::from_str(
            r#"{"id": 8, "preQuestId": 7052605, "condQuestList": [7066501, 7066502]}"#,
        )
        .unwrap();

        assert_eq!(character.pre_quest_id, QuestId(7_052_605));
        assert_eq!(
            character.cond_quest_list,
            [QuestId(7_066_501), QuestId(7_066_502)]
        );
    }

    #[test]
    fn level_and_reward_rows_drop_their_padding() {
        let reward: GcgGameRewardRow = serde_json::from_str(
            r#"{"challengeRewardList": [{"challengeId": 1, "rewardId": 4210001}, {}, {}],
                "condList": [{"type": "GCG_LEVEL", "paramList": [3, 0]}, {"paramList": [0, 0]}],
                "levelId": 11001, "levelType": "PVE_MONSTER"}"#,
        )
        .unwrap();
        let character: GcgCharacterLevelRow = serde_json::from_str(
            r#"{"avatarId": 10000015, "hardLevelId": 110304, "id": 8, "normalLevelId": 110301,
                "normalLevelList": [{"gcgLevel": 1, "levelId": 110301}, {"gcgLevel": 3,
                "levelId": 110302}], "npcId": 9511, "isNeedUnlock": true}"#,
        )
        .unwrap();
        let proficiency: GcgProficiencyRewardRow = serde_json::from_str(
            r#"{"cardId": 1104, "proficiencyRewardList": [{"proficiency": 10,
                "rewardId": 4202003}, {}]}"#,
        )
        .unwrap();
        let level: GcgLevelRow =
            serde_json::from_str(r#"{"exp": 1300, "level": 4, "rewardId": 4201004}"#).unwrap();
        let lock: GcgLevelLockRow = serde_json::from_str(
            r#"{"levelId": 20001, "questDescTextMapHash": 2354423586, "unlockLevel": 2,
                "unlockMainQuestId": 70666}"#,
        )
        .unwrap();

        assert_eq!(reward.cond_list.len(), 1);
        assert_eq!(reward.cond_list[0].param_list, [3, 0]);
        assert_eq!(
            reward.challenge_reward_list,
            [GcgChallengeReward { challenge_id: 1, reward_id: RewardId(4210001) }]
        );
        assert_eq!(character.normal_level_list[1].level_id, 110302);
        assert_eq!(character.normal_level_list[1].gcg_level, 3);
        assert!(character.is_need_unlock);

        assert_eq!(proficiency.proficiency_reward_list.len(), 1);
        assert_eq!((level.exp, level.reward_id), (1300, RewardId(4201004)));
        assert_eq!(lock.key(), 2);
        assert_eq!(lock.unlock_main_quest_id, MainQuestId(70666));
    }

    #[test]
    fn week_refresh_and_scene_rows_read_their_scrambled_keys() {
        let refresh: GcgWeekRefreshRow = serde_json::from_str(
            r#"{"CIEAGKLCHJK": 1, "FMNCGBOGHPH": [{"CHJLNJAMCJA": [1, 0, 0, 0], "weight": 20},
                {"CHJLNJAMCJA": []}], "OMAPHBJEPNL": 4, "PPECGHPKAPM": 2}"#,
        )
        .unwrap();
        let seating: GcgSceneDistributionRow = serde_json::from_str(
            r#"{"ANAMDHGNCEJ": [101, 102, 201, 203], "DIIMJDJDOEJ": 4, "JAIEDJNADAA": 1,
                "PHMANODCJEL": [301, 303, 1, 3], "id": 1}"#,
        )
        .unwrap();
        let point: GcgScenePointRow = serde_json::from_str(
            r#"{"id": 2, "motionType": "POINT_MOTION_STAND", "pos": [18.15, 0.0, 20.6],
                "rot": -89.3, "supportTypeList": ["SUPPORT_CALL", "SUPPORT_NONE"]}"#,
        )
        .unwrap();
        let regular: GcgSceneConstNpcRow =
            serde_json::from_str(r#"{"id": 1, "levelId": 40001, "npcId": 1707}"#).unwrap();

        assert_eq!(
            (
                refresh.gcg_level,
                refresh.refresh_days,
                refresh.daily_refresh_count
            ),
            (1, 4, 2)
        );

        let plans = &refresh.npc_refresh_list;
        assert_eq!(plans[0].character_npc_refresh_list, [1, 0, 0, 0]);
        assert_eq!((plans[0].weight, plans[1].weight), (20, 0));
        assert_eq!(seating.basic_scene_point_list, [101, 102, 201, 203]);
        assert_eq!(seating.extra_scene_point_list, [301, 303, 1, 3]);
        assert_eq!(
            (seating.cat_suite_index, seating.invite_scene_point),
            (1, 4)
        );
        assert_eq!(point.motion_type, GcgPointMotionType::Stand);
        assert_eq!((regular.npc_id, regular.level_id), (1707, 40001));
    }

    #[test]
    fn a_week_guest_takes_the_level_of_the_highest_cond_reached() {
        let guest: GcgWeekLevelRow = serde_json::from_str(
            r#"{"iconName": "UI_AvatarIcon_Ganyu", "id": 201, "levelCondList": [{"gcgLevel": 1,
                "levelId": 2011}, {"gcgLevel": 3, "levelId": 2012}, {"gcgLevel": 5,
                "levelId": 2013}, {}], "npcId": 9510, "npcType": "WEEK_NPC_CHARACTER",
                "openGcgLevel": 3, "isUseStandScenePoint": true}"#,
        )
        .unwrap();

        assert_eq!(guest.npc_type, GcgWeekNpcType::Character);
        assert_eq!(guest.open_gcg_level, 3);
        assert!(guest.is_use_stand_scene_point);
        assert_eq!(guest.level_at(0), 0);
        assert_eq!(guest.level_at(1), 2011);
        assert_eq!(guest.level_at(4), 2012);
        assert_eq!(guest.level_at(10), 2013);
    }

    #[test]
    fn the_week_refresh_row_is_the_highest_at_or_below_the_level() {
        let row = |gcg_level| GcgWeekRefreshRow { gcg_level, ..GcgWeekRefreshRow::default() };
        let tables = GcgTables {
            week_refreshes: Table::from_rows("week", vec![row(4), row(1)]).unwrap(),
            ..GcgTables::default()
        };

        let row_at = |level| tables.week_refresh(level).map(|row| row.gcg_level);

        assert_eq!(row_at(0), None);
        assert_eq!(row_at(1), Some(1));
        assert_eq!(row_at(3), Some(1));
        assert_eq!(row_at(4), Some(4));
        assert_eq!(row_at(12), Some(4));
    }

    #[test]
    fn limits_read_the_four_gcg_constants() {
        let rows: Vec<ConstValueRow> = serde_json::from_str(
            r#"[{"name": "CONST_VALUE_GCG_DECK_LIMIT_SIZE", "value": ["30", ""]},
                {"name": "CONST_VALUE_GCG_CHAR_LIMIT_SIZE", "value": ["3"]},
                {"name": "CONST_VALUE_GCG_CARD_LIMIT", "value": ["2"]},
                {"name": "CONST_VALUE_GCG_ROUND_LIMIT", "value": ["15"]}]"#,
        )
        .unwrap();
        let values = ConstValues::from_rows("const", rows).unwrap();

        let limits = GcgLimits::from_const_values(&values).unwrap();

        assert_eq!(
            limits,
            GcgLimits {
                deck_size: 30,
                character_count: 3,
                copy_limit: 2,
                round_limit: 15
            }
        );

        let empty = ConstValues::from_rows("const", Vec::new()).unwrap();
        assert!(GcgLimits::from_const_values(&empty).is_err());
    }

    #[test]
    fn declared_values_keep_the_numeric_kinds_by_signed_key() {
        let json = r#"{"declaredValueMap": {
            "-2060930438": {"$type": "GCGDeclaredValueDamage", "value": 3},
            "476224977": {"$type": "GCGDeclaredValueElement", "type": "Element",
                "value": "GCG_ELEMENT_CRYO"},
            "12": {"$type": "GCGDeclaredValueEffectAmount", "type": "EffectNum"},
            "13": {"$type": "GLNALENCACK", "type": "TokenValue", "value": "GCG_TOKEN_COUNTER"},
            "21": {"$type": "BFOANHFKJJE", "value": 2},
            "22": {"$type": "LLKJNJCJEOJ", "damageRatio": "EffectNum", "value": 4},
            "23": {"$type": "LLMGIPEGLEJ", "damageRatio": "IndirectDamage", "value": 1},
            "24": {"$type": "JOCDHBEMLFP", "damageRatio": "Element", "ratio": "GCG_ELEMENT_PYRO"}
        }, "name": "Char_Skill_11012"}"#;

        let file: GcgDeclaredValueFile = serde_json::from_str(json).unwrap();

        let numbers: Vec<(i32, Option<i32>)> = file
            .declared_value_map
            .iter()
            .map(|(key, value)| (*key, value.number()))
            .collect();
        assert_eq!(
            numbers,
            [
                (-2_060_930_438, Some(3)),
                (12, Some(0)),
                (13, None),
                (21, Some(2)),
                (22, Some(4)),
                (23, Some(1)),
                (24, None),
                (476_224_977, None)
            ]
        );
    }

    fn test_pack() -> Option<PackDir> {
        let path = PathBuf::from(env::var_os("OPEN_SHEN_TEST_PACK")?);

        Some(PackDir::open(&ResourcesConfig { path }).unwrap())
    }

    #[test]
    fn every_level_id_on_the_test_pack_is_a_game_id() {
        let Some(pack) = test_pack() else {
            return;
        };

        let tables = GcgTables::load(&pack).unwrap();

        let level_ids = tables.level_ids();
        assert!(level_ids.len() > 600);

        let missing: Vec<u32> = level_ids
            .into_iter()
            .filter(|id| !tables.games.contains(*id))
            .collect();
        assert!(missing.is_empty(), "{missing:?}");
        assert!(
            tables
                .game_rewards
                .iter()
                .all(|row| tables.games.contains(row.level_id))
        );
    }

    #[test]
    fn each_7_2_festival_mode_but_automatic_artistry_is_played_by_exactly_one_game() {
        let Some(pack) = test_pack() else {
            return;
        };

        let tables = GcgTables::load(&pack).unwrap();

        assert!(tables.festivals.len() > 30);

        let played = tables
            .festivals
            .iter()
            .filter(|row| row.mode_type != GcgFestivalMode::Abc);
        for festival in played {
            let games: Vec<u32> = tables
                .games
                .iter()
                .filter(|game| game.mode_type == festival.mode_type)
                .map(|game| game.id)
                .collect();
            assert_eq!(games.len(), 1, "{:?}: {games:?}", festival.mode_type);
        }

        let guide = tables.games.get(21).unwrap();
        assert_eq!(guide.mode_type, GcgFestivalMode::Paimon);
        assert!(guide.is_ignore_dice_phase);
    }

    #[test]
    fn the_test_pack_loads_the_7_2_card_game_rows() {
        let Some(pack) = test_pack() else {
            return;
        };

        let tables = GcgTables::load(&pack).unwrap();

        let ganyu = tables.characters.get(1101).unwrap();
        assert_eq!((ganyu.hp, ganyu.max_energy), (12, 3));
        assert_eq!(
            tables.skills.get(11011).unwrap().skill_json,
            "Effect_Damage_Physic_2"
        );
        assert_eq!(tables.reactions.get(101).unwrap().skill_id, 101);

        let rule = tables.rules.get(2).unwrap();
        assert_eq!(rule.draw_card_num, 2);
        assert_eq!(
            (
                rule.first_draw_num,
                rule.second_draw_num,
                rule.hand_card_limit
            ),
            (5, 5, 10)
        );
        assert_eq!(
            tables.limits,
            GcgLimits {
                deck_size: 30,
                character_count: 3,
                copy_limit: 2,
                round_limit: 15
            }
        );
        assert_eq!(tables.decks.get(1).unwrap().card_list.len(), 30);

        let ganyu_skill = &tables.declared_values["Char_Skill_11012"];
        assert_eq!(ganyu_skill[&-2_060_930_438].number(), Some(1));

        let scrambled = |name: &str, key: i32| tables.declared_values[name][&key].number();
        assert_eq!(scrambled("Char_Skill_13022_Ex_1", -2_060_930_438), Some(2));
        assert_eq!(scrambled("Char_Skill_11115", -1_197_212_178), Some(1));
        assert_eq!(scrambled("Char_Skill_23027", -1_131_128_448), Some(1));

        assert!(tables.declared_values.len() > 900);
    }

    #[test]
    fn the_test_pack_reads_the_week_and_tavern_rows() {
        let Some(pack) = test_pack() else {
            return;
        };

        let tables = GcgTables::load(&pack).unwrap();

        let early = tables.week_refresh(1).unwrap();
        assert_eq!((early.refresh_days, early.daily_refresh_count), (4, 1));
        assert_eq!(
            early.npc_refresh_list[0].character_npc_refresh_list.len(),
            4
        );
        assert_eq!(tables.week_refresh(10).unwrap().refresh_days, 1);
        assert_eq!(tables.week_levels.get(201).unwrap().level_at(3), 2012);

        let seating = tables.scene_distributions.get(1).unwrap();
        assert_eq!(
            (seating.cat_suite_index, seating.invite_scene_point),
            (1, 4)
        );

        let invite = tables.scene_points.get(seating.invite_scene_point).unwrap();
        assert_eq!(invite.motion_type, GcgPointMotionType::Sit);
        assert_eq!(tables.scene_const_npcs.get(1).unwrap().level_id, 40001);
    }

    #[test]
    fn every_7_2_pick_group_brings_a_character_card_and_its_cards_with_a_weight() {
        let Some(pack) = test_pack() else {
            return;
        };

        let tables = GcgTables::load(&pack).unwrap();

        assert_eq!(tables.pick_groups.len(), 682);
        for group in tables.pick_groups.iter() {
            assert!(
                tables.characters.contains(group.character_id),
                "{}",
                group.id
            );
            assert!(matches!(group.cards.len(), 4 | 10), "{}", group.id);
            assert!(group.weight >= 100, "{}", group.id);
            assert!(group.cards.iter().all(|card| tables.cards.contains(*card)));
        }
    }

    #[test]
    fn the_7_2_tutorial_group_lists_its_four_known_levels_in_play_order() {
        let Some(pack) = test_pack() else {
            return;
        };

        let tables = GcgTables::load(&pack).unwrap();

        let group = tables.game_groups.get(1).unwrap();
        assert_eq!(group.level_list, [30101, 30102, 30104, 30105]);
        assert!(
            group
                .level_list
                .iter()
                .all(|level| tables.games.contains(*level))
        );
    }

    #[test]
    fn every_7_2_journey_pick_stage_offers_eight_known_pick_groups() {
        let Some(pack) = test_pack() else {
            return;
        };

        let tables = GcgTables::load(&pack).unwrap();

        assert_eq!(tables.pick_stages.len(), 4);
        for stage in tables.pick_stages.iter() {
            assert_eq!(stage.candidates.len(), 8, "{}", stage.id);
            let known = |id: &u32| tables.pick_groups.contains(*id);
            assert!(stage.candidates.iter().all(known), "{}", stage.id);
            assert!(tables.games.contains(stage.normal_level_id), "{}", stage.id);
        }
    }
}
