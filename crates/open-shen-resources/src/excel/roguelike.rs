//! The roguelike dungeon and rogue diary tables, and the activity's content stay.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use open_shen_types::ElementType;
use serde::Deserialize;

use crate::error::PackError;
use crate::pack::PackDir;
use crate::table::{Row, Table};

const STAGE_EXCEL: &str = "ExcelBinOutput/RogueStageExcelConfigData.json";
const RUNE_EXCEL: &str = "ExcelBinOutput/RoguelikeRuneExcelConfigData.json";
const ENTRY_EXCEL: &str = "ExcelBinOutput/NewActivityEntryConfigData.json";
const SHIKIGAMI_EXCEL: &str = "ExcelBinOutput/RoguelikeShikigamiExcelConfigData.json";
const DIARY_STAGE_EXCEL: &str = "ExcelBinOutput/RogueDiaryStageExcelConfigData.json";
const WEIGHT_OVERLAY: &str = "Server/RoguelikeDungeonWeight.json";
const CELL_EXCEL: &str = "ExcelBinOutput/RogueDungeonCellExcelConfigData.json";
const SEQUENCE_EXCEL: &str = "ExcelBinOutput/RogueSequenceExcelConfigData.json";
const CELL_WEIGHT_EXCEL: &str = "ExcelBinOutput/RogueCellWeightExcelConfigData.json";
const MONSTER_POOL_EXCEL: &str = "ExcelBinOutput/RogueMonsterPoolExcelConfigData.json";
const TOKEN_EXCEL: &str = "ExcelBinOutput/RogueTokenExcelConfigData.json";
const CARD_EXCEL: &str = "ExcelBinOutput/RoguelikeCardExcelConfigData.json";
const CURSE_EXCEL: &str = "ExcelBinOutput/RoguelikeCurseExcelConfigData.json";
const CURSE_POOL_EXCEL: &str = "ExcelBinOutput/RoguelikeCursePoolExcelConfigData.json";
const CARD_POOL_OVERLAY: &str = "Server/RoguelikeCardPool.json";
const GADGET_EXCEL: &str = "ExcelBinOutput/RogueGadgetExcelConfigData.json";
const GADGET_ROT_EXCEL: &str = "ExcelBinOutput/RogueGadgetRotConfigData.json";

/// A card depot's cards by type, each card with its draw weight.
pub type CardDepot = BTreeMap<RoguelikeCardType, BTreeMap<u32, u32>>;

/// `RogueStageExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueStageRow {
    pub stage_id: u32,
    pub max_level: u32,
    /// Official `max_coin`: the coin C a stage keeps across its runs.
    pub max_coin: u32,
    /// A `ReviseLevelGrowExcelConfigData` id, read at the activity's start world level.
    pub revise_level_id: u32,
    pub pre_quest_id: u32,
    /// Runes a won level of the stage unlocks.
    pub unlock_rune_list: Vec<u32>,
    /// A `RewardExcelConfigData` id, taken once the stage is passed.
    pub first_pass_reward_id: u32,
    /// Server-only: the draws without an SSR card after which the next one is SSR; 0 never.
    pub ssr_max_rand_count: u32,
}

impl Row for RogueStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.stage_id
    }
}

/// `RoguelikeRuneExcelConfigData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoguelikeRuneRow {
    pub id: u32,
    pub is_default_unlock: bool,
    /// Official `getRuneDefaultUseCount`: an equipped rune's uses per run.
    pub default_use_count: u32,
}

impl Row for RoguelikeRuneRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `NewActivityEntryConfigData`: an activity's content stay in days.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivityEntryRow {
    pub id: u32,
    pub duration: u32,
}

impl Row for ActivityEntryRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Official `RoguelikeShikigamiUnlockType`; a padding entry has no type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum ShikigamiUnlockType {
    #[serde(rename = "SHIKIGAMI_UNLOCK_ACTIVITY_DAY")]
    ActivityDay,
    #[serde(rename = "SHIKIGAMI_UNLOCK_ROGUELIKE_STAGE")]
    RoguelikeStage,
    /// `"<group>,<level>"`: another shikigami group at that level or above.
    #[serde(rename = "SHIKIGAMI_UNLOCK_SHIKIGAMI")]
    Shikigami,
    #[default]
    #[serde(other)]
    None,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ShikigamiUnlockCond {
    #[serde(rename = "type")]
    pub cond_type: ShikigamiUnlockType,
    pub param: String,
}

/// `RoguelikeShikigamiExcelConfigData`: one level of a shikigami group, level 0 its unlock.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoguelikeShikigamiRow {
    pub sequence_id: u32,
    pub group_id: u32,
    pub level: u32,
    pub cost_item_id: u32,
    pub cost_item_count: u32,
    pub unlock_cond: Vec<ShikigamiUnlockCond>,
}

impl Row for RoguelikeShikigamiRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.sequence_id
    }
}

/// `Server/RoguelikeDungeonWeight.json`: official 3.4's server-only `RoguelikeDungeonWeightData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoguelikeDungeonWeightRow {
    pub id: u32,
    pub stage: u32,
    pub level: u32,
    pub dungeon_id: u32,
    pub weight: u32,
    /// The card depots of the dungeon's rooms; 0 draws nothing there.
    pub normal_card_pool_id: u32,
    pub elite_card_pool_id: u32,
    pub elite_hard_card_pool_id: u32,
    pub shop_card_pool_id: u32,
    pub boss_card_pool_id: u32,
    /// A `RoguelikeCursePoolExcelConfigData` pool id.
    pub curse_pool_id: u32,
    /// Percent a store card's pick brings a curse.
    pub shop_curse_prob: u32,
    /// `[item id, count]` of one card refresh.
    pub refresh_card_cost: Vec<u32>,
}

impl Row for RoguelikeDungeonWeightRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Official `RogueCellType`; the code is the cell type a cell's events and records carry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
pub enum RogueCellType {
    #[serde(rename = "ROGUE_CELL_TYPE_INIT")]
    Init,
    #[serde(rename = "ROGUE_CELL_TYPE_STORE")]
    Store,
    #[serde(rename = "ROGUE_CELL_TYPE_ELITE")]
    Elite,
    #[serde(rename = "ROGUE_CELL_TYPE_NORMAL")]
    Normal,
    #[serde(rename = "ROGUE_CELL_TYPE_SPRING")]
    Spring,
    #[serde(rename = "ROGUE_CELL_TYPE_BOSS")]
    Boss,
    #[serde(rename = "ROGUE_CELL_TYPE_CHEST")]
    Chest,
    #[default]
    #[serde(other)]
    None,
}

impl RogueCellType {
    pub const ALL: [Self; 8] = [
        Self::None,
        Self::Init,
        Self::Store,
        Self::Elite,
        Self::Normal,
        Self::Spring,
        Self::Boss,
        Self::Chest,
    ];

    pub const fn code(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Init => 1,
            Self::Store => 2,
            Self::Elite => 3,
            Self::Normal => 4,
            Self::Spring => 5,
            Self::Boss => 6,
            Self::Chest => 7,
        }
    }

    pub fn from_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }
}

/// Official `RogueMonsterPoolDifficultyType`; a token row keys its coins by it too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
pub enum RogueMonsterDifficulty {
    #[serde(rename = "ROGUE_MONSTER_DIFFICULTY_ELITE_EASY")]
    EliteEasy,
    #[serde(rename = "ROGUE_MONSTER_DIFFICULTY_ELITE_HARD")]
    EliteHard,
    #[serde(rename = "ROGUE_MONSTER_DIFFICULTY_BOSS")]
    Boss,
    #[default]
    #[serde(other)]
    Normal,
}

impl RogueMonsterDifficulty {
    pub const fn code(self) -> u32 {
        match self {
            Self::Normal => 0,
            Self::EliteEasy => 1,
            Self::EliteHard => 2,
            Self::Boss => 3,
        }
    }
}

/// `RogueDungeonCellExcelConfigData`: one room of a roguelike dungeon, keyed by its config id.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueDungeonCellRow {
    pub id: u32,
    pub dungeon_id: u32,
    /// The room within its dungeon, as the sequences and adjacency lists name it.
    pub cell_id: u32,
    pub group_id: u32,
    pub adjacency_cell_list: Vec<u32>,
    /// A `RogueCellWeightExcelConfigData` id.
    pub weight_id: u32,
    /// Fixed before any sequence runs; `None` for a room the sequences fill.
    pub special_type: RogueCellType,
    /// The room the boss reachability walk starts from.
    pub is_init_cell: bool,
    /// `[x, y, z]`: where the room's operators stand and its doors are measured from.
    pub cell_center_pos: Vec<f32>,
    pub door_offset: f32,
    pub door_delta_y: f32,
    /// `[x, y]` on the dungeon's grid; it gives the side each adjacent room's door is on.
    pub map_coordinate: Vec<u32>,
}

impl Row for RogueDungeonCellRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Official `RogueCreateGadgetType`: what a room's gadget is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
pub enum RogueGadgetType {
    #[serde(rename = "ROGUE_GADGET_TYPE_DOOR")]
    Door,
    #[serde(rename = "ROGUE_GADGET_TYPE_NORMAL_OPERATOR")]
    NormalOperator,
    #[serde(rename = "ROGUE_GADGET_TYPE_ELITE_OPERATOR")]
    EliteOperator,
    #[serde(rename = "ROGUE_GADGET_TYPE_SPRING_OPERATOR_REVEAL")]
    SpringOperatorReveal,
    #[serde(rename = "ROGUE_GADGET_TYPE_SPRING_OPERATOR_REVIVE")]
    SpringOperatorRevive,
    #[serde(rename = "ROGUE_GADGET_TYPE_SPRING_OPERATOR_SWITCH")]
    SpringOperatorSwitch,
    #[serde(rename = "ROGUE_GADGET_TYPE_SPRING_STORE")]
    SpringStore,
    #[serde(rename = "ROGUE_GADGET_TYPE_BLAST")]
    Blast,
    #[serde(rename = "ROGUE_GADGET_TYPE_TRAP")]
    Trap,
    #[serde(rename = "ROGUE_GADGET_TYPE_BREAKAGES")]
    Breakages,
    #[serde(rename = "ROGUE_GADGET_TYPE_BALL")]
    Ball,
    #[serde(rename = "ROGUE_GADGET_TYPE_GUARD")]
    Guard,
    #[default]
    #[serde(other)]
    None,
}

/// Official `RogueGadgetStateType`: a room's wish for its gadget, which each gadget row maps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
pub enum RogueGadgetState {
    #[serde(rename = "ROGUE_GADGET_STATE_DOOR_OPEN")]
    DoorOpen,
    #[serde(rename = "ROGUE_GADGET_STATE_DOOR_CLOSE")]
    DoorClose,
    #[serde(rename = "ROGUE_GADGET_STATE_OPERATOR_DEFAULT")]
    OperatorDefault,
    #[serde(rename = "ROGUE_GADGET_STATE_OPERATOR_IN_CHALLENGE")]
    OperatorInChallenge,
    #[serde(rename = "ROGUE_GADGET_STATE_OPERATOR_FINISH_CHALLENGE")]
    OperatorFinishChallenge,
    #[serde(rename = "ROGUE_GADGET_STATE_OPERATOR_AFTER_USE")]
    OperatorAfterUse,
    #[serde(rename = "ROGUE_GADGET_STATE_OPERATOR_FORBID")]
    OperatorForbid,
    #[default]
    #[serde(other)]
    None,
}

/// One state of a gadget row; the 7.2 data leaves out a 0 value and pads with empty entries.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RogueGadgetStateValue {
    #[serde(rename = "LBJDHPLCFCC")]
    pub state: RogueGadgetState,
    #[serde(rename = "IKFAHDPIOJI")]
    pub value: u32,
}

/// `RogueGadgetExcelConfigData`, columns recovered against official 3.4's `RogueDungeonGadgetData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueGadgetRow {
    pub id: u32,
    pub gadget_id: u32,
    #[serde(rename = "KDCBIIFPCHE")]
    pub gadget_type: RogueGadgetType,
    #[serde(rename = "GCGKJOLLPGL")]
    pub states: Vec<RogueGadgetStateValue>,
}

impl Row for RogueGadgetRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

impl RogueGadgetRow {
    /// Official `findGadgetStateByStateType`: 0 for a state the row does not list.
    pub fn state(&self, state: RogueGadgetState) -> u32 {
        let mut states = self.states.iter();
        let found = states.find(|entry| entry.state == state);
        found.map_or(0, |entry| entry.value)
    }
}

/// Official `RogueGadgetDirType`: a room's side, as its doors face.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
pub enum RogueGadgetDir {
    #[default]
    #[serde(rename = "ROGUE_GADGET_ROT_UP")]
    Up,
    #[serde(rename = "ROGUE_GADGET_ROT_DOWN")]
    Down,
    #[serde(rename = "ROGUE_GADGET_ROT_LEFT")]
    Left,
    #[serde(rename = "ROGUE_GADGET_ROT_RIGHT")]
    Right,
}

impl RogueGadgetDir {
    /// Official's door loop order.
    pub const ALL: [Self; 4] = [Self::Up, Self::Down, Self::Left, Self::Right];
}

/// `RogueGadgetRotConfigData`, columns recovered against official 3.4's; an absent side is up.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RogueGadgetRotRow {
    pub id: u32,
    #[serde(rename = "GGCHKIIJBOB")]
    pub dir: RogueGadgetDir,
    /// The door's yaw in degrees.
    #[serde(rename = "ADECOJLFIIC")]
    pub rot: f32,
}

impl Row for RogueGadgetRotRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// One type of a sequence and how many of its rooms get it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RogueSequenceCell {
    #[serde(rename = "type")]
    pub cell_type: RogueCellType,
    /// `[low, high]`, both kept; any other length is a padding entry.
    #[serde(rename = "NGCBPNFENJJ")]
    pub range: Vec<u32>,
}

/// `RogueSequenceExcelConfigData`, columns recovered against official 3.4's `RogueSequenceData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueSequenceRow {
    pub id: u32,
    pub dungeon_id: u32,
    #[serde(rename = "LDDDHCCLGPH")]
    pub sequence_id: u32,
    /// The dungeon's cell ids the sequence draws from.
    #[serde(rename = "DMKJNMIAGIM")]
    pub cell_list: Vec<u32>,
    #[serde(rename = "DBOHHNAEDMH")]
    pub cells: Vec<RogueSequenceCell>,
}

impl Row for RogueSequenceRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `RogueCellWeightExcelConfigData`: a room's pick weight by the type a sequence gives.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RogueCellWeightRow {
    pub id: u32,
    // The column order is unrecovered; every 7.2 row repeats one value, so the pick is moot.
    #[serde(rename = "DEHIEOCGOIK")]
    pub spring: u32,
    #[serde(rename = "GMFBEHBOKMF")]
    pub store: u32,
    #[serde(rename = "PMCBNPCLELF")]
    pub elite: u32,
}

impl Row for RogueCellWeightRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

impl RogueCellWeightRow {
    /// Official `findCellWeightByDungeonIdAndCellId`: 0 for a type no sequence hands out.
    pub fn weight(&self, cell_type: RogueCellType) -> u32 {
        match cell_type {
            RogueCellType::Spring => self.spring,
            RogueCellType::Store => self.store,
            RogueCellType::Elite => self.elite,
            _ => 0,
        }
    }
}

/// `RogueMonsterPoolExcelConfigData`, the pool column recovered against official 3.4's.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueMonsterPoolRow {
    pub id: u32,
    pub dungeon_id: u32,
    pub difficulty: RogueMonsterDifficulty,
    /// Group monster pool ids, a cell's challenge picking one.
    #[serde(rename = "PGAMPCIOOBD")]
    pub pool_list: Vec<u32>,
}

impl Row for RogueMonsterPoolRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `RogueTokenExcelConfigData`: the coins a won challenge of a stage level pays.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueTokenRow {
    pub id: u32,
    pub stage_id: u32,
    pub level: u32,
    pub cell_type: RogueMonsterDifficulty,
    /// One fixed count or `[low, high]`, each; anything else pays none.
    pub coin_a_num: Vec<u32>,
    pub coin_b_num: Vec<u32>,
    pub coin_c_num: Vec<u32>,
}

impl Row for RogueTokenRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Official `RoguelikeCardType`; the excel spells it `TPYE`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum RoguelikeCardType {
    #[serde(rename = "ROGUELIKE_CARD_TPYE_SSR")]
    Ssr,
    #[serde(rename = "ROGUELIKE_CARD_TPYE_SR")]
    Sr,
    #[serde(rename = "ROGUELIKE_CARD_TPYE_R")]
    R,
    #[default]
    #[serde(other)]
    None,
}

impl RoguelikeCardType {
    pub const fn code(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Ssr => 1,
            Self::Sr => 2,
            Self::R => 3,
        }
    }

    fn from_name(name: &str) -> Self {
        match name {
            "ROGUELIKE_CARD_TPYE_SSR" => Self::Ssr,
            "ROGUELIKE_CARD_TPYE_SR" => Self::Sr,
            "ROGUELIKE_CARD_TPYE_R" => Self::R,
            _ => Self::None,
        }
    }
}

/// Official `RoguelikeEffectType`; the gadget, mist and talent kinds read as `Other`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RoguelikeEffectType {
    #[serde(rename = "ROGUELIKE_EFFECT_STATIC_COMBAT")]
    StaticCombat,
    #[serde(rename = "ROGUELIKE_EFFECT_DYNAMIC_COMBAT")]
    DynamicCombat,
    #[serde(rename = "ROGUELIKE_EFFECT_RANDOM_CLEAR_A_CURSE")]
    RandomClearACurse,
    #[serde(rename = "ROGUELIKE_EFFECT_CLEAR_ALL_CURSE")]
    ClearAllCurse,
    #[serde(rename = "ROGUELIKE_EFFECT_ADD_RUNE_MAX_COUNT")]
    AddRuneMaxCount,
    #[serde(rename = "ROGUELIKE_EFFECT_ADD_RUNE_USE_COUNT")]
    AddRuneUseCount,
    #[serde(rename = "ROGUELIKE_EFFECT_FILL_RUNE_USE_COUNT")]
    FillRuneUseCount,
    #[serde(rename = "ROGUELIKE_EFFECT_USE_RUNE_PROB_NOT_SUB")]
    UseRuneProbNotSub,
    #[serde(rename = "ROGUELIKE_EFFECT_CLEAR_MIST")]
    ClearMist,
    #[serde(rename = "ROGUELIKE_EFFECT_ADD_RESOURCE")]
    AddResource,
    #[serde(rename = "ROGUELIKE_EFFECT_ADD_CARD_TYPE_WEIGHT")]
    AddCardTypeWeight,
    #[serde(rename = "ROGUELIKE_EFFECT_ADD_CARD_TYPE_WEIGHT_ROOM_FIRST")]
    AddCardTypeWeightRoomFirst,
    #[serde(rename = "ROGUELIKE_EFFECT_SUB_REFRESH_CARD_COST")]
    SubRefreshCardCost,
    #[serde(rename = "ROGUELIKE_EFFECT_SUB_CURSE_PROB")]
    SubCurseProb,
    #[serde(rename = "ROGUELIKE_EFFECT_PROB_FREE_REFRESH_CARD")]
    ProbFreeRefreshCard,
    #[serde(rename = "ROGUELIKE_EFFECT_RANDOM_AVATAR_NOHEAL")]
    RandomAvatarNoheal,
    #[serde(rename = "ROGUELIKE_EFFECT_DISABLE_SPRING_CELL")]
    DisableSpringCell,
    #[default]
    #[serde(other)]
    Other,
}

/// Official `RoguelikeEffectExcelConfig`, shared by cards and curses.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoguelikeEffect {
    pub effect_type: RoguelikeEffectType,
    pub effect_key: String,
    pub effect_param: String,
    /// Added to a dynamic value before the client shows it.
    pub display_offset: i32,
}

impl RoguelikeEffect {
    /// Official `strToNum` over the whole param.
    pub fn number(&self) -> Option<u32> {
        self.effect_param.trim().parse().ok()
    }

    pub fn float(&self) -> Option<f32> {
        self.effect_param.trim().parse().ok()
    }

    /// Official `splitToList<unsigned int>`; `None` when any part does not parse.
    pub fn numbers(&self) -> Option<Vec<u32>> {
        let parts = self.effect_param.split(',');
        parts.map(|part| part.trim().parse().ok()).collect()
    }

    /// `"<card type>,<weight>"` of the card type weight kinds.
    pub fn card_type_weight(&self) -> Option<(RoguelikeCardType, u32)> {
        let (name, weight) = self.effect_param.split_once(',')?;
        let card_type = RoguelikeCardType::from_name(name.trim());
        let weight = weight.trim().parse().ok()?;
        (card_type != RoguelikeCardType::None).then_some((card_type, weight))
    }
}

/// `RoguelikeCardExcelConfigData`; the last four columns are official 3.4's server-only ones.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoguelikeCardRow {
    pub id: u32,
    #[serde(rename = "type")]
    pub card_type: RoguelikeCardType,
    /// A card listing runes joins a depot only when the run chose one of them.
    pub related_rune_list: Vec<u32>,
    /// A card listing elements joins a depot only when the team holds all of them.
    pub related_element_list: Vec<ElementType>,
    pub effect_config: RoguelikeEffect,
    pub is_clear_at_next_level: bool,
    /// Picks a run may make of the card; 0 reads as official's 1.
    pub stack_limit: u32,
    /// A picked card takes the other cards of its group out of the run's depots.
    pub exclusive_group_id: u32,
    /// A picked card adds `related_add_weight` to each card of its group.
    pub related_group_id: u32,
    pub related_add_weight: u32,
}

impl Row for RoguelikeCardRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

impl RoguelikeCardRow {
    pub fn stack_limit(&self) -> u32 {
        self.stack_limit.max(1)
    }

    /// Official's element pattern: one bit per listed element's code.
    pub fn element_mask(&self) -> u32 {
        let bits = self.related_element_list.iter();
        bits.fold(0, |mask, element| mask | 1 << element.code())
    }
}

/// `RoguelikeCurseExcelConfigData`, one row per curse group; `level` is its stack limit.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoguelikeCurseRow {
    pub group_id: u32,
    pub level: u32,
    pub effect_config: RoguelikeEffect,
    pub is_clear_at_next_level: bool,
}

impl Row for RoguelikeCurseRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.group_id
    }
}

/// `RoguelikeCursePoolExcelConfigData`; `weight` is official 3.4's server-only column.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoguelikeCursePoolRow {
    #[serde(rename = "LDDDHCCLGPH")]
    pub id: u32,
    pub pool_id: u32,
    pub group_id: u32,
    pub weight: u32,
}

impl Row for RoguelikeCursePoolRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `Server/RoguelikeCardPool.json`: official 3.4's server-only `RogueCardPoolData`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoguelikeCardPoolRow {
    pub id: u32,
    pub card_pool_id: u32,
    pub card_type: RoguelikeCardType,
    /// Percent of a draw the card type takes in this depot; every row of the type repeats it.
    pub prob: u32,
    pub card_id: u32,
    pub weight: u32,
}

impl Row for RoguelikeCardPoolRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// Official `mergeRoguelikeCardDepotMap`: a card already in the depot keeps its weight.
fn add_card(depot: &mut CardDepot, row: &RoguelikeCardPoolRow) {
    let cards = depot.entry(row.card_type).or_default();
    cards.entry(row.card_id).or_insert(row.weight);
}

/// `RogueDiaryStageExcelConfigData`: a diary stage's dungeons by difficulty.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RogueDiaryStageRow {
    pub id: u32,
    pub normal_dungeon_id_list: Vec<u32>,
    pub hard_dungeon_id_list: Vec<u32>,
    pub insane_dungeon_id_list: Vec<u32>,
    /// The most cards a team takes in.
    pub chosen_card_count: u32,
    /// The cards a draw offers.
    pub optional_card_count: u32,
    pub tired_type: RogueDiaryTiredType,
    pub tired_reserve_avatar_count: u32,
    /// Rounds a tired avatar sits out; 0 tires it for the rest of the run.
    pub tired_round_count: u32,
    /// `TrialAvatarExcelConfigData` ids.
    pub trial_avatar_list: Vec<u32>,
    /// Official 3.4's server column: the `Server/RogueDiaryCardPool.json` depot its draws use.
    pub card_depot_id: u32,
}

/// Official `RogueDiaryTiredType`: how a round's end tires the team.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RogueDiaryTiredType {
    #[serde(rename = "ROGUE_DIARY_TIRED_SELECT")]
    Select,
    #[serde(rename = "ROGUE_DIARY_TIRED_RANDOM")]
    Random,
    #[serde(rename = "ROGUE_DIARY_TIRED_ALL")]
    All,
    #[default]
    #[serde(other)]
    None,
}

impl Row for RogueDiaryStageRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

impl RogueDiaryStageRow {
    /// Official `tryGetRogueDiaryStageFirstDungeon`: difficulty 1 normal, 2 hard, 3 insane.
    pub fn first_dungeon(&self, difficulty: u32) -> Option<u32> {
        self.dungeons(difficulty).first().copied()
    }

    /// A difficulty's dungeons in play order, none for a difficulty outside 1 to 3.
    pub fn dungeons(&self, difficulty: u32) -> &[u32] {
        match difficulty {
            1 => &self.normal_dungeon_id_list,
            2 => &self.hard_dungeon_id_list,
            3 => &self.insane_dungeon_id_list,
            _ => &[],
        }
    }
}

#[derive(Debug, Default)]
pub struct RoguelikeTables {
    pub stages: Table<RogueStageRow>,
    pub runes: Table<RoguelikeRuneRow>,
    pub entries: Table<ActivityEntryRow>,
    pub shikigami: Table<RoguelikeShikigamiRow>,
    /// Empty when the pack has no `Server/RoguelikeDungeonWeight.json`.
    pub weights: Table<RoguelikeDungeonWeightRow>,
    pub diary_stages: Table<RogueDiaryStageRow>,
    pub cells: Table<RogueDungeonCellRow>,
    pub sequences: Table<RogueSequenceRow>,
    pub cell_weights: Table<RogueCellWeightRow>,
    pub monster_pools: Table<RogueMonsterPoolRow>,
    pub tokens: Table<RogueTokenRow>,
    pub cards: Table<RoguelikeCardRow>,
    pub curses: Table<RoguelikeCurseRow>,
    pub curse_pools: Table<RoguelikeCursePoolRow>,
    /// Empty when the pack has no `Server/RoguelikeCardPool.json`.
    pub card_pools: Table<RoguelikeCardPoolRow>,
    pub gadgets: Table<RogueGadgetRow>,
    pub gadget_rots: Table<RogueGadgetRotRow>,
}

impl RoguelikeTables {
    pub(crate) fn load(pack: &PackDir, errors: &mut Vec<PackError>) -> Self {
        Self {
            stages: super::activity::table(pack, STAGE_EXCEL, errors),
            runes: super::activity::table(pack, RUNE_EXCEL, errors),
            entries: super::activity::table(pack, ENTRY_EXCEL, errors),
            shikigami: super::activity::table(pack, SHIKIGAMI_EXCEL, errors),
            weights: super::activity::table(pack, WEIGHT_OVERLAY, errors),
            diary_stages: super::activity::table(pack, DIARY_STAGE_EXCEL, errors),
            cells: super::activity::table(pack, CELL_EXCEL, errors),
            sequences: super::activity::table(pack, SEQUENCE_EXCEL, errors),
            cell_weights: super::activity::table(pack, CELL_WEIGHT_EXCEL, errors),
            monster_pools: super::activity::table(pack, MONSTER_POOL_EXCEL, errors),
            tokens: super::activity::table(pack, TOKEN_EXCEL, errors),
            cards: super::activity::table(pack, CARD_EXCEL, errors),
            curses: super::activity::table(pack, CURSE_EXCEL, errors),
            curse_pools: super::activity::table(pack, CURSE_POOL_EXCEL, errors),
            card_pools: super::activity::table(pack, CARD_POOL_OVERLAY, errors),
            gadgets: super::activity::table(pack, GADGET_EXCEL, errors),
            gadget_rots: super::activity::table(pack, GADGET_ROT_EXCEL, errors),
        }
    }

    pub(crate) fn row_counts(&self) -> [usize; 17] {
        [
            self.stages.len(),
            self.runes.len(),
            self.entries.len(),
            self.shikigami.len(),
            self.weights.len(),
            self.diary_stages.len(),
            self.cells.len(),
            self.sequences.len(),
            self.cell_weights.len(),
            self.monster_pools.len(),
            self.tokens.len(),
            self.cards.len(),
            self.curses.len(),
            self.curse_pools.len(),
            self.card_pools.len(),
            self.gadgets.len(),
            self.gadget_rots.len(),
        ]
    }

    /// Official `findGadgetConfigByType`.
    pub fn gadget(&self, kind: RogueGadgetType) -> Option<&RogueGadgetRow> {
        self.gadgets.iter().find(|row| row.gadget_type == kind)
    }

    /// Official `findGadgetRotByDir`: 0 for a side with no row.
    pub fn gadget_rot(&self, dir: RogueGadgetDir) -> f32 {
        let mut rots = self.gadget_rots.iter();
        rots.find(|row| row.dir == dir).map_or(0.0, |row| row.rot)
    }

    /// Official `findCellAjdMap` for one room: the adjacent room on that side, by map coordinate.
    pub fn neighbour(&self, row: &RogueDungeonCellRow, dir: RogueGadgetDir) -> Option<u32> {
        let [x, y] = row.map_coordinate[..] else {
            return None;
        };
        let side = |adj: &RogueDungeonCellRow| {
            let [adj_x, adj_y] = adj.map_coordinate[..] else {
                return None;
            };
            match (adj_x.cmp(&x), adj_y.cmp(&y)) {
                (Ordering::Greater, Ordering::Equal) => Some(RogueGadgetDir::Right),
                (Ordering::Less, Ordering::Equal) => Some(RogueGadgetDir::Left),
                (Ordering::Equal, Ordering::Less) => Some(RogueGadgetDir::Up),
                (Ordering::Equal, Ordering::Greater) => Some(RogueGadgetDir::Down),
                _ => None,
            }
        };
        let mut adjacent = row.adjacency_cell_list.iter();
        let adj = adjacent.find(|&&adj_id| {
            let adj = self.cell(row.dungeon_id, adj_id);
            adj.and_then(side) == Some(dir)
        });
        adj.copied()
    }

    /// Official `findDungeonCellSet`: the dungeon's rooms in config id order.
    pub fn dungeon_cells(&self, dungeon_id: u32) -> impl Iterator<Item = &RogueDungeonCellRow> {
        let rows = self.cells.iter();
        rows.filter(move |row| row.dungeon_id == dungeon_id)
    }

    /// Official `findDungeonCellConfigByDungeonIdAndCellId`.
    pub fn cell(&self, dungeon_id: u32, cell_id: u32) -> Option<&RogueDungeonCellRow> {
        let mut rows = self.dungeon_cells(dungeon_id);
        rows.find(|row| row.cell_id == cell_id)
    }

    /// Official `findCellConfigByGroupId`.
    pub fn cell_of_group(&self, group_id: u32) -> Option<&RogueDungeonCellRow> {
        let mut rows = self.cells.iter();
        rows.find(|row| row.group_id == group_id)
    }

    /// Official `findDungeonSequenceVec`: the dungeon's sequences in sequence id order.
    pub fn dungeon_sequences(&self, dungeon_id: u32) -> Vec<&RogueSequenceRow> {
        let rows = self.sequences.iter();
        let mut sequences: Vec<_> = rows.filter(|row| row.dungeon_id == dungeon_id).collect();
        sequences.sort_by_key(|row| (row.sequence_id, row.id));
        sequences
    }

    /// Official `dungeon_monster_pool_map_`'s list for one difficulty, empty without a row.
    pub fn monster_pools(&self, dungeon_id: u32, difficulty: RogueMonsterDifficulty) -> &[u32] {
        let mut rows = self.monster_pools.iter();
        let row = rows.find(|row| row.dungeon_id == dungeon_id && row.difficulty == difficulty);
        row.map_or(&[], |row| row.pool_list.as_slice())
    }

    /// Official `findTokenConfigByStageIdAndLevel` for one challenge difficulty.
    pub fn token(
        &self,
        stage_id: u32,
        level: u32,
        difficulty: RogueMonsterDifficulty,
    ) -> Option<&RogueTokenRow> {
        let mut rows = self.tokens.iter();
        rows.find(|row| {
            row.stage_id == stage_id && row.level == level && row.cell_type == difficulty
        })
    }

    /// Official `getDefaultUnlockRuneVec`.
    pub fn default_runes(&self) -> Vec<u32> {
        let defaults = self.runes.iter().filter(|rune| rune.is_default_unlock);
        defaults.map(|rune| rune.id).collect()
    }

    /// Official `getActivityContentStayDayCount`, 0 for an activity without an entry row.
    pub fn content_days(&self, activity_id: u32) -> u32 {
        self.entries
            .get(activity_id)
            .map_or(0, |entry| entry.duration)
    }

    /// Official `randomDungeonIdByStageAndLevel`'s candidates: each weight row id and its weight.
    pub fn level_weights(&self, stage_id: u32, level: u32) -> Vec<(u32, u32)> {
        let rows = self.weights.iter();
        let of_level = rows.filter(|row| row.stage == stage_id && row.level == level);
        of_level.map(|row| (row.id, row.weight)).collect()
    }

    /// Official `getRoguelikeShikigamiGroupMaxLevel`, 0 for a group without rows.
    pub fn shikigami_max_level(&self, group_id: u32) -> u32 {
        let levels = self.shikigami.iter().filter(|row| row.group_id == group_id);
        levels.map(|row| row.level).max().unwrap_or(0)
    }

    pub fn shikigami_level(&self, group_id: u32, level: u32) -> Option<&RoguelikeShikigamiRow> {
        let mut rows = self.shikigami.iter();
        rows.find(|row| row.group_id == group_id && row.level == level)
    }

    /// Official `getCellCardDepotId`: an elite room's depot follows the difficulty it was fought.
    pub fn card_depot_id(
        &self,
        dungeon_id: u32,
        cell_type: RogueCellType,
        elite_hard: bool,
    ) -> u32 {
        let Some(row) = self.dungeon_weight(dungeon_id) else {
            return 0;
        };
        match cell_type {
            RogueCellType::Normal => row.normal_card_pool_id,
            RogueCellType::Elite if elite_hard => row.elite_hard_card_pool_id,
            RogueCellType::Elite => row.elite_card_pool_id,
            RogueCellType::Store => row.shop_card_pool_id,
            RogueCellType::Boss => row.boss_card_pool_id,
            _ => 0,
        }
    }

    /// Official `getRoguelikeDungeonCurseDataPair`: the curse pool and a store pick's curse odds.
    pub fn curse_pool(&self, dungeon_id: u32) -> Option<(u32, u32)> {
        let row = self.dungeon_weight(dungeon_id)?;
        (row.shop_curse_prob <= 100).then_some((row.curse_pool_id, row.shop_curse_prob))
    }

    /// Official `dungeon_refresh_cost_map`: the item and count one card refresh costs.
    pub fn refresh_cost(&self, dungeon_id: u32) -> Option<(u32, u32)> {
        match self.dungeon_weight(dungeon_id)?.refresh_card_cost[..] {
            [item_id, count, ..] => Some((item_id, count)),
            _ => None,
        }
    }

    fn dungeon_weight(&self, dungeon_id: u32) -> Option<&RoguelikeDungeonWeightRow> {
        let mut rows = self.weights.iter();
        rows.find(|row| row.dungeon_id == dungeon_id)
    }

    /// Official `depot_card_type_prob_map` of one depot.
    pub fn card_type_odds(&self, depot_id: u32) -> BTreeMap<RoguelikeCardType, u32> {
        let rows = self.card_pools.iter();
        let of_depot = rows.filter(|row| row.card_pool_id == depot_id);
        of_depot.map(|row| (row.card_type, row.prob)).collect()
    }

    /// Official `initRoguelikeCardData`'s depot: rune and element cards join only plain ones.
    pub fn depot_cards(&self, depot_id: u32, runes: &[u32], element_mask: u32) -> CardDepot {
        let rows: Vec<(&RoguelikeCardPoolRow, &RoguelikeCardRow)> = self
            .card_pools
            .iter()
            .filter(|row| row.card_pool_id == depot_id)
            .filter_map(|row| Some((row, self.cards.get(row.card_id)?)))
            .collect();
        let plain = |card: &RoguelikeCardRow| {
            card.related_rune_list.is_empty() && card.related_element_list.is_empty()
        };
        let mut depot = CardDepot::new();
        let plain_rows = rows.iter().filter(|(_, card)| plain(card));
        plain_rows.for_each(|(row, _)| add_card(&mut depot, row));
        if depot.is_empty() {
            return depot;
        }
        for rune in runes {
            let of_rune = rows
                .iter()
                .filter(|(_, card)| card.related_rune_list.contains(rune));
            of_rune.for_each(|(row, _)| add_card(&mut depot, row));
        }
        let of_team = rows.iter().filter(|(_, card)| {
            let mask = card.element_mask();
            card.related_rune_list.is_empty() && mask != 0 && element_mask & mask == mask
        });
        of_team.for_each(|(row, _)| add_card(&mut depot, row));

        depot
    }

    /// Official `curse_pool_weight_map` of one pool: each curse group and its weight.
    pub fn curse_weights(&self, pool_id: u32) -> Vec<(u32, u32)> {
        let rows = self.curse_pools.iter();
        let of_pool = rows.filter(|row| row.pool_id == pool_id);
        of_pool.map(|row| (row.group_id, row.weight)).collect()
    }

    /// Official `sgv_to_card_map`: the combat card raising `sgv_key`, 0 for none.
    pub fn card_of_sgv(&self, sgv_key: &str) -> u32 {
        let mut cards = self.cards.iter();
        let card = cards.find(|card| {
            let effect = &card.effect_config;
            let is_combat = matches!(
                effect.effect_type,
                RoguelikeEffectType::StaticCombat | RoguelikeEffectType::DynamicCombat
            );
            is_combat && effect.effect_key == sgv_key
        });
        card.map_or(0, |card| card.id)
    }

    /// Official `max_refresh_free_count`: the free refresh effect's second number, else 0.
    pub fn max_free_refreshes(&self) -> u32 {
        let cards = self.cards.iter().map(|card| &card.effect_config);
        let curses = self.curses.iter().map(|curse| &curse.effect_config);
        let mut effects = cards.chain(curses);
        let free =
            effects.find(|effect| effect.effect_type == RoguelikeEffectType::ProbFreeRefreshCard);
        let numbers = free.and_then(RoguelikeEffect::numbers).unwrap_or_default();
        numbers.get(1).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows<R: Row + for<'de> Deserialize<'de>>(json: &str) -> Table<R> {
        Table::from_rows("test", serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn the_default_runes_and_the_content_stay_read_their_7_2_shapes() {
        let tables = RoguelikeTables {
            stages: rows(
                r#"[{"stageId": 1, "maxLevel": 2, "openTime": 1, "reviseLevelId": 2003}]"#,
            ),
            runes: rows(
                r#"[{"abilityName": "Activity_RogueDungeon_Skill_Rune_Fire", "defaultUseCount": 3,
                    "elementType": 1, "id": 101, "isDefaultUnlock": true},
                    {"id": 105, "elementType": 2},
                    {"id": 102, "isDefaultUnlock": true}]"#,
            ),
            entries: rows(
                r#"[{"activityType": "NEW_ACTIVITY_ROGUELIKE_DUNGEON", "duration": 18, "id": 2008,
                    "sortPriority": 50}]"#,
            ),
            ..RoguelikeTables::default()
        };

        assert!(tables.stages.contains(1));
        assert_eq!(tables.default_runes(), [101, 102]);
        assert_eq!(tables.content_days(2008), 18);
        assert_eq!(tables.content_days(2013), 0);
    }

    #[test]
    fn a_stage_and_a_rune_read_their_7_2_run_columns() {
        let stages: Table<RogueStageRow> = rows(
            r#"[{"firstPassRewardId": 3025101, "maxCoin": 1800, "maxLevel": 2, "openTime": 1,
                "preQuestId": 202102, "reviseLevelId": 2003, "stageId": 1,
                "unlockRuneList": [110]}]"#,
        );
        let runes: Table<RoguelikeRuneRow> =
            rows(r#"[{"defaultUseCount": 3, "id": 101, "isDefaultUnlock": true}]"#);

        let stage = stages.get(1).unwrap();
        assert_eq!((stage.max_level, stage.max_coin), (2, 1800));
        assert_eq!((stage.revise_level_id, stage.pre_quest_id), (2003, 202102));
        assert_eq!(stage.unlock_rune_list, [110]);
        assert_eq!(stage.first_pass_reward_id, 3025101);
        assert_eq!(runes.get(101).unwrap().default_use_count, 3);
    }

    #[test]
    fn the_weights_list_a_stage_levels_rows_and_none_for_another_level() {
        let tables = RoguelikeTables {
            weights: rows(
                r#"[{"id": 1, "stage": 1, "level": 1, "dungeonId": 3017, "weight": 100},
                    {"id": 2, "stage": 1, "level": 2, "dungeonId": 3020, "weight": 100},
                    {"id": 11, "stage": 1, "level": 1, "dungeonId": 3021, "weight": 50}]"#,
            ),
            ..RoguelikeTables::default()
        };

        assert_eq!(tables.level_weights(1, 1), [(1, 100), (11, 50)]);
        assert_eq!(tables.level_weights(1, 2), [(2, 100)]);
        assert!(tables.level_weights(1, 3).is_empty());
        assert!(tables.level_weights(2, 1).is_empty());
    }

    #[test]
    fn a_shikigami_group_reads_its_levels_costs_and_unlock_conds() {
        let tables = RoguelikeTables {
            shikigami: rows(
                r#"[{"groupId": 1, "sequenceId": 1, "unlockCond": [{"param": "1",
                    "type": "SHIKIGAMI_UNLOCK_ACTIVITY_DAY"}, {"param": ""}]},
                    {"costItemCount": 400, "costItemId": 133, "groupId": 1, "level": 7,
                    "sequenceId": 8, "unlockCond": [{"param": "4",
                    "type": "SHIKIGAMI_UNLOCK_ACTIVITY_DAY"}, {"param": "1",
                    "type": "SHIKIGAMI_UNLOCK_ROGUELIKE_STAGE"}]},
                    {"costItemCount": 100, "costItemId": 133, "groupId": 1, "level": 1,
                    "sequenceId": 2, "unlockCond": [{"param": "2,3",
                    "type": "SHIKIGAMI_UNLOCK_SHIKIGAMI"}]}]"#,
            ),
            ..RoguelikeTables::default()
        };

        assert_eq!(tables.shikigami_max_level(1), 7);
        assert_eq!(tables.shikigami_max_level(2), 0);
        let level = tables.shikigami_level(1, 7).unwrap();
        assert_eq!((level.cost_item_id, level.cost_item_count), (133, 400));
        let types: Vec<_> = level
            .unlock_cond
            .iter()
            .map(|cond| cond.cond_type)
            .collect();
        let stage = ShikigamiUnlockType::RoguelikeStage;
        assert_eq!(types, [ShikigamiUnlockType::ActivityDay, stage]);
        let cond = &tables.shikigami_level(1, 1).unwrap().unlock_cond[0];
        assert_eq!(cond.cond_type, ShikigamiUnlockType::Shikigami);
        let padding = &tables.shikigami_level(1, 0).unwrap().unlock_cond[1];
        assert_eq!(padding.cond_type, ShikigamiUnlockType::None);
        assert!(tables.shikigami_level(1, 2).is_none());
    }

    #[test]
    fn the_room_gadget_tables_read_their_7_2_rows_and_recovered_columns() {
        let tables = RoguelikeTables {
            cells: rows(
                r#"[{"adjacencyCellList": [2, 3], "cellCenterPos": [0, 0, 80], "cellId": 1,
                    "doorDeltaY": 0.122, "doorOffset": 20, "dungeonId": 3017, "id": 1,
                    "mapCoordinate": [1, 1], "operatorDeltaY": 0.05},
                    {"cellId": 2, "dungeonId": 3017, "id": 2, "mapCoordinate": [2, 1]},
                    {"cellId": 3, "dungeonId": 3017, "id": 3, "mapCoordinate": [1, 0]}]"#,
            ),
            gadgets: rows(
                r#"[{"GCGKJOLLPGL": [{"IKFAHDPIOJI": 201,
                    "LBJDHPLCFCC": "ROGUE_GADGET_STATE_DOOR_OPEN"},
                    {"LBJDHPLCFCC": "ROGUE_GADGET_STATE_DOOR_CLOSE"}, {}, {}],
                    "KDCBIIFPCHE": "ROGUE_GADGET_TYPE_DOOR", "gadgetId": 70310125, "id": 1},
                    {"GCGKJOLLPGL": [], "KDCBIIFPCHE": "ROGUE_GADGET_TYPE_SPRING_OPERATOR_SWITCH",
                    "gadgetId": 70310124, "id": 5}]"#,
            ),
            gadget_rots: rows(
                r#"[{"ADECOJLFIIC": 90, "id": 1},
                    {"ADECOJLFIIC": 270, "GGCHKIIJBOB": "ROGUE_GADGET_ROT_DOWN", "id": 2},
                    {"GGCHKIIJBOB": "ROGUE_GADGET_ROT_LEFT", "id": 3}]"#,
            ),
            ..RoguelikeTables::default()
        };

        let first = tables.cell(3017, 1).unwrap();
        assert_eq!(first.cell_center_pos, [0.0, 0.0, 80.0]);
        assert_eq!((first.door_offset, first.door_delta_y), (20.0, 0.122));
        assert_eq!(first.map_coordinate, [1, 1]);
        assert_eq!(tables.neighbour(first, RogueGadgetDir::Right), Some(2));
        assert_eq!(tables.neighbour(first, RogueGadgetDir::Up), Some(3));
        assert_eq!(tables.neighbour(first, RogueGadgetDir::Left), None);
        let door = tables.gadget(RogueGadgetType::Door).unwrap();
        assert_eq!(door.gadget_id, 70310125);
        assert_eq!(door.state(RogueGadgetState::DoorOpen), 201);
        assert_eq!(door.state(RogueGadgetState::DoorClose), 0);
        assert_eq!(door.state(RogueGadgetState::OperatorForbid), 0);
        let switch = tables
            .gadget(RogueGadgetType::SpringOperatorSwitch)
            .unwrap();
        assert_eq!(switch.gadget_id, 70310124);
        assert!(tables.gadget(RogueGadgetType::Guard).is_none());
        assert_eq!(tables.gadget_rot(RogueGadgetDir::Up), 90.0);
        assert_eq!(tables.gadget_rot(RogueGadgetDir::Down), 270.0);
        assert_eq!(tables.gadget_rot(RogueGadgetDir::Left), 0.0);
        assert_eq!(tables.gadget_rot(RogueGadgetDir::Right), 0.0);
    }

    #[test]
    fn the_cell_tables_read_their_7_2_rows_and_recovered_columns() {
        let tables = RoguelikeTables {
            cells: rows(
                r#"[{"adjacencyCellList": [13, 2], "cellId": 1, "dungeonId": 3017,
                    "groupId": 247001022, "id": 1, "weightId": 1},
                    {"cellId": 12, "dungeonId": 3017, "groupId": 247001033, "id": 12,
                    "specialType": "ROGUE_CELL_TYPE_BOSS"},
                    {"cellId": 1, "dungeonId": 3020, "groupId": 247004020, "id": 14,
                    "isInitCell": true, "specialType": "ROGUE_CELL_TYPE_INIT"}]"#,
            ),
            sequences: rows(
                r#"[{"DBOHHNAEDMH": [{"NGCBPNFENJJ": [3, 4], "type": "ROGUE_CELL_TYPE_ELITE"},
                    {"NGCBPNFENJJ": []}], "DMKJNMIAGIM": [2, 3, 5], "LDDDHCCLGPH": 3,
                    "OKDMBBGOPOG": {}, "dungeonId": 3017, "id": 3},
                    {"DBOHHNAEDMH": [{"NGCBPNFENJJ": [2, 2], "type": "ROGUE_CELL_TYPE_SPRING"}],
                    "DMKJNMIAGIM": [3, 7, 11], "LDDDHCCLGPH": 1, "dungeonId": 3017, "id": 1}]"#,
            ),
            cell_weights: rows(
                r#"[{"DEHIEOCGOIK": 10, "GMFBEHBOKMF": 11, "PMCBNPCLELF": 12, "id": 1}]"#,
            ),
            monster_pools: rows(
                r#"[{"PGAMPCIOOBD": [23001, 23002], "dungeonId": 3017, "id": 1},
                    {"PGAMPCIOOBD": [23008], "difficulty": "ROGUE_MONSTER_DIFFICULTY_ELITE_EASY",
                    "dungeonId": 3017, "id": 2}]"#,
            ),
            tokens: rows(
                r#"[{"coinANum": [60, 80], "coinBNum": [60], "coinCNum": [40], "id": 1,
                    "level": 1, "stageId": 1},
                    {"cellType": "ROGUE_MONSTER_DIFFICULTY_BOSS", "coinANum": [150],
                    "id": 4, "level": 1, "stageId": 1}]"#,
            ),
            ..RoguelikeTables::default()
        };

        let first = tables.cell(3017, 1).unwrap();
        assert_eq!((first.group_id, first.weight_id), (247001022, 1));
        assert_eq!(first.adjacency_cell_list, [13, 2]);
        assert_eq!(first.special_type, RogueCellType::None);
        assert_eq!(tables.cell_of_group(247001033).unwrap().cell_id, 12);
        let init = tables.cell(3020, 1).unwrap();
        assert_eq!(
            (init.special_type, init.is_init_cell),
            (RogueCellType::Init, true)
        );
        assert!(!first.is_init_cell);
        assert_eq!(RogueCellType::Boss.code(), 6);
        assert_eq!(RogueCellType::from_code(5), Some(RogueCellType::Spring));

        let sequences = tables.dungeon_sequences(3017);
        let ids: Vec<u32> = sequences.iter().map(|row| row.sequence_id).collect();
        assert_eq!(ids, [1, 3]);
        let elite = &sequences[1].cells[0];
        assert_eq!(
            (elite.cell_type, elite.range.clone()),
            (RogueCellType::Elite, vec![3, 4])
        );
        assert_eq!(sequences[1].cell_list, [2, 3, 5]);
        let weight = tables.cell_weights.get(1).unwrap();
        assert_eq!(weight.weight(RogueCellType::Store), 11);
        assert_eq!(weight.weight(RogueCellType::Normal), 0);

        assert_eq!(
            tables.monster_pools(3017, RogueMonsterDifficulty::Normal),
            [23001, 23002]
        );
        assert_eq!(
            tables.monster_pools(3017, RogueMonsterDifficulty::EliteEasy),
            [23008]
        );
        assert!(
            tables
                .monster_pools(3017, RogueMonsterDifficulty::EliteHard)
                .is_empty()
        );
        let normal = tables.token(1, 1, RogueMonsterDifficulty::Normal).unwrap();
        assert_eq!(
            (normal.coin_a_num.clone(), normal.coin_c_num.clone()),
            (vec![60, 80], vec![40])
        );
        assert_eq!(
            tables.token(1, 1, RogueMonsterDifficulty::Boss).unwrap().id,
            4
        );
        assert!(tables.token(1, 2, RogueMonsterDifficulty::Normal).is_none());
    }

    fn card_tables() -> RoguelikeTables {
        RoguelikeTables {
            weights: rows(
                r#"[{"id": 1, "stage": 1, "level": 1, "dungeonId": 3017, "weight": 100,
                    "normalCardPoolId": 1, "eliteCardPoolId": 2, "eliteHardCardPoolId": 3,
                    "shopCardPoolId": 4, "bossCardPoolId": 5, "cursePoolId": 1,
                    "shopCurseProb": 20, "trapCurseProb": 25, "refreshCardCost": [132, 120]},
                    {"id": 2, "stage": 1, "level": 2, "dungeonId": 3020, "weight": 100}]"#,
            ),
            cards: rows(
                r#"[{"id": 1, "type": "ROGUELIKE_CARD_TPYE_SSR", "effectConfig": {"effectKey": "",
                    "effectParam": "4,1", "effectType": "ROGUELIKE_EFFECT_ADD_TALENT"}},
                    {"id": 2, "type": "ROGUELIKE_CARD_TPYE_SSR", "effectConfig": {
                    "effectKey": "SGV_ROGUE_ATTACKBYLEVELENTITY", "effectParam": "0",
                    "effectType": "ROGUELIKE_EFFECT_DYNAMIC_COMBAT"}, "relatedGroupId": 11,
                    "relatedAddWeight": 20},
                    {"id": 15, "type": "ROGUELIKE_CARD_TPYE_R", "stackLimit": 3, "effectConfig":
                    {"effectKey": "SGV_ROGUE_TRAPBLOCK", "effectParam": "2",
                    "effectType": "ROGUELIKE_EFFECT_DYNAMIC_COMBAT"}},
                    {"id": 23, "type": "ROGUELIKE_CARD_TPYE_SR", "relatedRuneList": [101, 102]},
                    {"id": 73, "type": "ROGUELIKE_CARD_TPYE_SR",
                    "relatedElementList": ["Ice", "Electric"]},
                    {"id": 74, "type": "ROGUELIKE_CARD_TPYE_SSR", "relatedElementList": ["Electric"]},
                    {"id": 90, "type": "ROGUELIKE_CARD_TPYE_R", "effectConfig": {
                    "effectParam": "50,3", "effectType": "ROGUELIKE_EFFECT_PROB_FREE_REFRESH_CARD"}}]"#,
            ),
            card_pools: rows(
                r#"[{"id": 1, "cardPoolId": 1, "cardType": "ROGUELIKE_CARD_TPYE_SSR", "prob": 6,
                    "cardId": 1, "weight": 30},
                    {"id": 2, "cardPoolId": 1, "cardType": "ROGUELIKE_CARD_TPYE_SSR", "prob": 6,
                    "cardId": 2, "weight": 20},
                    {"id": 3, "cardPoolId": 1, "cardType": "ROGUELIKE_CARD_TPYE_R", "prob": 74,
                    "cardId": 15, "weight": 10},
                    {"id": 4, "cardPoolId": 1, "cardType": "ROGUELIKE_CARD_TPYE_SR", "prob": 20,
                    "cardId": 23, "weight": 5},
                    {"id": 5, "cardPoolId": 1, "cardType": "ROGUELIKE_CARD_TPYE_SR", "prob": 20,
                    "cardId": 73, "weight": 7},
                    {"id": 6, "cardPoolId": 1, "cardType": "ROGUELIKE_CARD_TPYE_SSR", "prob": 6,
                    "cardId": 74, "weight": 9},
                    {"id": 7, "cardPoolId": 9, "cardType": "ROGUELIKE_CARD_TPYE_SR", "prob": 94,
                    "cardId": 23, "weight": 5}]"#,
            ),
            curse_pools: rows(
                r#"[{"LDDDHCCLGPH": 1, "groupId": 1, "poolId": 1, "weight": 10},
                    {"LDDDHCCLGPH": 2, "groupId": 2, "poolId": 1, "weight": 5},
                    {"LDDDHCCLGPH": 7, "groupId": 1, "poolId": 2}]"#,
            ),
            curses: rows(
                r#"[{"effectConfig": {"effectKey": "SGV_ROGUECURSE_MONSTERBUFF", "effectParam": "1",
                    "effectType": "ROGUELIKE_EFFECT_STATIC_COMBAT"}, "groupId": 3,
                    "isClearAtNextLevel": true, "level": 5}]"#,
            ),
            ..RoguelikeTables::default()
        }
    }

    #[test]
    fn a_dungeons_weight_row_names_its_room_depots_curse_pool_and_refresh_cost() {
        let tables = card_tables();

        assert_eq!(tables.card_depot_id(3017, RogueCellType::Normal, false), 1);
        assert_eq!(tables.card_depot_id(3017, RogueCellType::Elite, false), 2);
        assert_eq!(tables.card_depot_id(3017, RogueCellType::Elite, true), 3);
        assert_eq!(tables.card_depot_id(3017, RogueCellType::Store, false), 4);
        assert_eq!(tables.card_depot_id(3017, RogueCellType::Boss, false), 5);
        assert_eq!(tables.card_depot_id(3017, RogueCellType::Chest, false), 0);
        assert_eq!(tables.card_depot_id(3999, RogueCellType::Normal, false), 0);
        assert_eq!(tables.curse_pool(3017), Some((1, 20)));
        assert_eq!(tables.refresh_cost(3017), Some((132, 120)));
        assert_eq!(tables.refresh_cost(3020), None);
    }

    #[test]
    fn a_depot_takes_rune_and_element_cards_only_for_the_runs_runes_and_team() {
        let tables = card_tables();
        let ssr = RoguelikeCardType::Ssr;
        let sr = RoguelikeCardType::Sr;
        let electric = 1 << ElementType::Electric.code();
        let ice = 1 << ElementType::Ice.code();

        let plain = tables.depot_cards(1, &[], 0);
        let cards = |depot: &CardDepot, card_type| -> Vec<(u32, u32)> {
            let cards = depot.get(&card_type).into_iter().flatten();
            cards.map(|(&card, &weight)| (card, weight)).collect()
        };
        assert_eq!(cards(&plain, ssr), [(1, 30), (2, 20)]);
        assert_eq!(cards(&plain, sr), []);
        let picked = tables.depot_cards(1, &[102], electric);
        assert_eq!(cards(&picked, ssr), [(1, 30), (2, 20), (74, 9)]);
        assert_eq!(cards(&picked, sr), [(23, 5)]);
        let both = tables.depot_cards(1, &[], electric | ice);
        assert_eq!(cards(&both, sr), [(73, 7)]);
        assert!(tables.depot_cards(9, &[101], 0).is_empty());
        let odds: Vec<_> = tables.card_type_odds(1).into_iter().collect();
        assert_eq!(odds, [(ssr, 6), (sr, 20), (RoguelikeCardType::R, 74)]);
    }

    #[test]
    fn the_card_and_curse_tables_read_their_effects_limits_and_pools() {
        let tables = card_tables();

        assert_eq!(tables.cards.get(15).unwrap().stack_limit(), 3);
        assert_eq!(tables.cards.get(2).unwrap().stack_limit(), 1);
        let related = tables.cards.get(2).unwrap();
        assert_eq!(
            (related.related_group_id, related.related_add_weight),
            (11, 20)
        );
        let effect = &tables.cards.get(15).unwrap().effect_config;
        assert_eq!(effect.effect_type, RoguelikeEffectType::DynamicCombat);
        assert_eq!(effect.float(), Some(2.0));
        assert_eq!(
            tables.cards.get(1).unwrap().effect_config.effect_type,
            RoguelikeEffectType::Other
        );
        assert_eq!(tables.card_of_sgv("SGV_ROGUE_TRAPBLOCK"), 15);
        assert_eq!(tables.card_of_sgv("SGV_ROGUE_NONE"), 0);
        assert_eq!(tables.max_free_refreshes(), 3);
        assert_eq!(tables.curse_weights(1), [(1, 10), (2, 5)]);
        assert_eq!(tables.curse_weights(2), [(1, 0)]);
        let curse = tables.curses.get(3).unwrap();
        assert_eq!((curse.level, curse.is_clear_at_next_level), (5, true));
        let weight = RoguelikeEffect {
            effect_param: "ROGUELIKE_CARD_TPYE_SR,15".into(),
            ..RoguelikeEffect::default()
        };
        assert_eq!(weight.card_type_weight(), Some((RoguelikeCardType::Sr, 15)));
    }

    #[test]
    fn a_diary_stages_first_dungeon_is_the_head_of_its_difficultys_list() {
        let stages: Table<RogueDiaryStageRow> = rows(
            r#"[{"hardDungeonIdList": [7610, 7611], "id": 4, "insaneDungeonIdList": [7613],
                "normalDungeonIdList": [7607, 7608]},
                {"id": 5, "normalDungeonIdList": [7601]}]"#,
        );
        let stage = stages.get(4).unwrap();

        assert_eq!(stage.first_dungeon(1), Some(7607));
        assert_eq!(stage.first_dungeon(2), Some(7610));
        assert_eq!(stage.first_dungeon(3), Some(7613));
        assert_eq!(stage.first_dungeon(0), None);
        assert_eq!(stage.first_dungeon(4), None);
        assert_eq!(stages.get(5).unwrap().first_dungeon(2), None);
    }

    #[test]
    fn a_diary_stage_reads_its_card_counts_tiredness_trials_and_server_depot() {
        let stages: Table<RogueDiaryStageRow> = rows(
            r#"[{"cardDepotId": 604, "chosenCardCount": 3, "id": 4, "optionalCardCount": 5,
                "tiredReserveAvatarCount": 1, "tiredRoundCount": 2,
                "tiredType": "ROGUE_DIARY_TIRED_SELECT", "trialAvatarList": [6000, 6036]},
                {"id": 3, "tiredType": "ROGUE_DIARY_TIRED_ALL"}]"#,
        );
        let stage = stages.get(4).unwrap();

        assert_eq!((stage.chosen_card_count, stage.optional_card_count), (3, 5));
        assert_eq!(stage.tired_type, RogueDiaryTiredType::Select);
        assert_eq!(
            (stage.tired_reserve_avatar_count, stage.tired_round_count),
            (1, 2)
        );
        assert_eq!(stage.trial_avatar_list, [6000, 6036]);
        assert_eq!(stage.card_depot_id, 604);
        assert_eq!(stages.get(3).unwrap().tired_type, RogueDiaryTiredType::All);
        assert_eq!(stages.get(3).unwrap().card_depot_id, 0);
    }
}
