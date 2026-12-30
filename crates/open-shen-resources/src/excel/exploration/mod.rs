pub(crate) mod aranara;
pub(crate) mod group_link;
pub(crate) mod hunting;
pub(crate) mod intelligence;
pub(crate) mod region_search;
pub(crate) mod routine;
pub(crate) mod tribal;

use open_shen_types::{
    DropId, DungeonId, GadgetId, GroupId, ItemCount, ItemId, ItemLimitType, MainQuestId, MonsterId,
    QuestId, RewardId, SceneId,
};
use serde::{Deserialize, Deserializer};

use super::item_counts;
use super::watcher::TriggerConfig;
use crate::table::Row;

/// `BlossomRefreshExcelConfigData`: one kind of ley line blossom a city shows each day.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BlossomRefreshRow {
    pub id: u32,
    pub city_id: u32,
    pub refresh_type: BlossomRefreshType,
    pub refresh_count: u32,
    /// Seconds into the day of the `refreshTime` string, `"04:00:00"` reading 14400.
    #[serde(deserialize_with = "time_of_day")]
    pub refresh_time: u32,
    /// Padding dropped.
    #[serde(deserialize_with = "blossom_conds")]
    pub refresh_cond_vec: Vec<BlossomRefreshCond>,
    /// A `ReviseLevelGrowExcelConfigData` id.
    pub revise_level: u32,
    pub blossom_chest_id: u32,
    pub camp_update_need_count: u32,
    /// 0 for no cap.
    pub round_max_count: u32,
    /// By world level, the last entry for any level past it.
    pub drop_vec: Vec<BlossomDrop>,
    pub reward_type: BlossomRewardType,
    /// `NONE` when unset, which reads as `BLOSSOM_CHEST_DROP`.
    #[serde(deserialize_with = "item_limit_type")]
    pub item_limit_type: ItemLimitType,
}

impl Row for BlossomRefreshRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// The 3.4 `BlossomRefreshType` names.
///
/// `code` is the number `BlossomGroups` rows list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum BlossomRefreshType {
    #[default]
    #[serde(rename = "BLOSSOM_REFRESH_NONE")]
    None,
    #[serde(rename = "BLOSSOM_REFRESH_SCOIN")]
    Scoin,
    #[serde(rename = "BLOSSOM_REFRESH_WEAPON")]
    Weapon,
    #[serde(rename = "BLOSSOM_REFRESH_EXP")]
    Exp,
    #[serde(rename = "BLOSSOM_REFRESH_CRYSTAL")]
    Crystal,
    #[serde(rename = "BLOSSOM_REFRESH_INFUSED_CRYSTAL")]
    InfusedCrystal,
    #[serde(rename = "BLOSSOM_REFRESH_DRAGON_SPINE_A")]
    DragonSpineA,
    #[serde(rename = "BLOSSOM_REFRESH_DRAGON_SPINE_B")]
    DragonSpineB,
    #[serde(rename = "BLOSSOM_ISLAND_SENTRY_TOWER_A")]
    IslandSentryTowerA,
    #[serde(rename = "BLOSSOM_ISLAND_SENTRY_TOWER_B")]
    IslandSentryTowerB,
    #[serde(rename = "BLOSSOM_ISLAND_BOMB")]
    IslandBomb,
    #[serde(rename = "BLOSSOM_REFRESH_BLITZ_RUSH_A")]
    BlitzRushA,
    #[serde(rename = "BLOSSOM_REFRESH_BLITZ_RUSH_B")]
    BlitzRushB,
    #[serde(other)]
    Unknown,
}

impl BlossomRefreshType {
    /// `None` for a name 3.4 lacks, which no camp lists.
    pub const fn code(self) -> Option<u32> {
        let code = match self {
            Self::None => 0,
            Self::Scoin => 1,
            Self::Weapon => 2,
            Self::Exp => 3,
            Self::Crystal => 4,
            Self::InfusedCrystal => 5,
            Self::DragonSpineA => 6,
            Self::DragonSpineB => 7,
            Self::IslandSentryTowerA => 8,
            Self::IslandSentryTowerB => 9,
            Self::IslandBomb => 10,
            Self::BlitzRushA => 11,
            Self::BlitzRushB => 12,
            Self::Unknown => return None,
        };
        Some(code)
    }

    /// The table name.
    ///
    /// `None` for a name 3.4 lacks.
    pub const fn name(self) -> Option<&'static str> {
        let name = match self {
            Self::None => "BLOSSOM_REFRESH_NONE",
            Self::Scoin => "BLOSSOM_REFRESH_SCOIN",
            Self::Weapon => "BLOSSOM_REFRESH_WEAPON",
            Self::Exp => "BLOSSOM_REFRESH_EXP",
            Self::Crystal => "BLOSSOM_REFRESH_CRYSTAL",
            Self::InfusedCrystal => "BLOSSOM_REFRESH_INFUSED_CRYSTAL",
            Self::DragonSpineA => "BLOSSOM_REFRESH_DRAGON_SPINE_A",
            Self::DragonSpineB => "BLOSSOM_REFRESH_DRAGON_SPINE_B",
            Self::IslandSentryTowerA => "BLOSSOM_ISLAND_SENTRY_TOWER_A",
            Self::IslandSentryTowerB => "BLOSSOM_ISLAND_SENTRY_TOWER_B",
            Self::IslandBomb => "BLOSSOM_ISLAND_BOMB",
            Self::BlitzRushA => "BLOSSOM_REFRESH_BLITZ_RUSH_A",
            Self::BlitzRushB => "BLOSSOM_REFRESH_BLITZ_RUSH_B",
            Self::Unknown => return None,
        };
        Some(name)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BlossomRefreshCond {
    #[serde(rename = "type")]
    pub kind: BlossomRefreshCondType,
    pub param: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum BlossomRefreshCondType {
    #[default]
    #[serde(rename = "BLOSSOM_REFRESH_COND_NONE")]
    None,
    #[serde(rename = "BLOSSOM_REFRESH_COND_PLAYER_LEVEL_EQUAL_GREATER")]
    PlayerLevelEqualGreater,
    #[serde(rename = "BLOSSOM_REFRESH_COND_PLAYER_LEVEL_LESS_THAN")]
    PlayerLevelLessThan,
    #[serde(rename = "BLOSSOM_REFRESH_COND_OPEN_STATE")]
    OpenState,
    #[serde(rename = "BLOSSOM_REFRESH_COND_QUEST_FINISH")]
    QuestFinish,
    /// Pairs of activity and cond ids.
    #[serde(rename = "BLOSSOM_REFRESH_COND_ACTIVITY_COND")]
    ActivityCond,
    #[serde(rename = "BLOSSOM_REFRESH_COND_SCENE_TAG_ADDED")]
    SceneTagAdded,
    /// Not in 3.4: 7.2 sets it on every later city's daily blossoms.
    #[serde(rename = "BLOSSOM_REFRESH_COND_UNLOCK_ANY_AREA_IN_CITY")]
    UnlockAnyAreaInCity,
    #[serde(other)]
    Unknown,
}

fn blossom_conds<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<BlossomRefreshCond>, D::Error> {
    let conds = Vec::<BlossomRefreshCond>::deserialize(deserializer)?;
    Ok(conds
        .into_iter()
        .filter(|cond| cond.kind != BlossomRefreshCondType::None)
        .collect())
}

/// The codes of the names 7.2 rows carry.
fn item_limit_code(name: &str) -> Option<ItemLimitType> {
    let code = match name {
        "ITEM_LIMIT_NONE" => ItemLimitType::NONE,
        "ITEM_LIMIT_SNOW_MOUNTAIN_TREE_LEVEL" => ItemLimitType::SNOW_MOUNTAIN_TREE_LEVEL,
        "ITEM_LIMIT_BLOSSOM_CHEST_DROP" => ItemLimitType::BLOSSOM_CHEST_DROP,
        "ITEM_LIMIT_ACTIVITY_DRAGON_SPINE_DROP" => ItemLimitType::ACTIVITY_DRAGON_SPINE_DROP,
        "ITEM_LIMIT_ACTIVITY_SUMMER_TIME_REWARD" => ItemLimitType::ACTIVITY_SUMMER_TIME_REWARD,
        "ITEM_LIMIT_EXPLORATION_LINE_LEVEL_REWARD" => ItemLimitType::EXPLORATION_LINE_LEVEL_REWARD,
        "ITEM_LIMIT_ACTIVITY_MICHIAE_MATSURI" => ItemLimitType::ACTIVITY_MICHIAE_MATSURI,
        "ITEM_LIMIT_LUMEN_STONE_LEVEL" => ItemLimitType::LUMEN_STONE_LEVEL,
        "ITEM_LIMIT_OFFERING_PARI_LEVEL" => ItemLimitType::OFFERING_PARI_LEVEL,
        "ITEM_LIMIT_SILONG" => ItemLimitType::SILONG,
        "ITEM_LIMIT_FIRMAMENTMNEMO_OFFERING_REWARD" => {
            ItemLimitType::FIRMAMENTMNEMO_OFFERING_REWARD
        }
        "ITEM_LIMIT_ALTAR_OFFERING_REWARD" => ItemLimitType::ALTAR_OFFERING_REWARD,
        _ => return None,
    };

    Some(code)
}

/// Any name without a known code fails the row.
fn item_limit_type<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ItemLimitType, D::Error> {
    let name = String::deserialize(deserializer)?;
    item_limit_code(&name).ok_or_else(|| {
        let message = format!("item limit type {name:?} has no known 3.4 code");
        serde::de::Error::custom(message)
    })
}

fn offering_item_limit<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<ItemLimitType, D::Error> {
    let name = String::deserialize(deserializer)?;
    Ok(item_limit_code(&name).unwrap_or(ItemLimitType::NONE))
}

/// `"HH:MM:SS"` as seconds.
fn time_of_day<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let text = String::deserialize(deserializer)?;
    let mut parts = text.split(':').map(|part| part.trim().parse::<u32>());
    let seconds = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(Ok(hours)), Some(Ok(minutes)), Some(Ok(seconds)), None) => {
            hours * 3600 + minutes * 60 + seconds
        }
        _ => {
            let message = format!("time of day {text:?} is not HH:MM:SS");
            return Err(serde::de::Error::custom(message));
        }
    };

    Ok(seconds)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BlossomDrop {
    pub drop_id: DropId,
    pub preview_reward: RewardId,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum BlossomRewardType {
    /// A chest the players open.
    #[default]
    #[serde(rename = "BLOSSOM_REWARD_TYPE_DEFAULT")]
    Default,
    /// Straight into the bag of each player near the camp.
    #[serde(rename = "BLOSSOM_REWARD_TYPE_TO_BAG")]
    ToBag,
    #[serde(other)]
    Unknown,
}

/// `BlossomGroupsExcelConfigData`: one camp, the groups that make it and where it moves next.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BlossomCampRow {
    pub id: u32,
    pub city_id: u32,
    pub section_id: u32,
    /// `BlossomRefreshType::code` values.
    pub refresh_type_vec: Vec<u32>,
    pub new_group_vec: Vec<GroupId>,
    pub decorate_group_vec: Vec<GroupId>,
    pub next_camp_id_vec: Vec<u32>,
    pub is_safe: bool,
    pub is_initial_refresh: bool,
    pub finish_progress: u32,
    pub limit_level: u32,
    pub delay_unload_sec: u32,
}

impl Row for BlossomCampRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `BlossomOpenExcelConfigData`: the player level a city's blossoms need.
///
/// No row, no blossoms.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BlossomOpenRow {
    pub city_id: u32,
    pub open_level: u32,
}

impl Row for BlossomOpenRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.city_id
    }
}

/// `BlossomSectionOrderExcelConfigData`: the order a city's sections are walked in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BlossomSectionOrderRow {
    pub id: u32,
    pub city_id: u32,
    pub section_id: u32,
    pub order: u32,
}

impl Row for BlossomSectionOrderRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `BlossomChestExcelConfigData`.
///
/// 7.2 hides `resin` and `chestGadgetId` under obfuscated keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct BlossomChestRow {
    pub id: u32,
    /// Original Resin: absent on the free chests.
    #[serde(rename = "FLMNDHDGGPC")]
    pub resin: u32,
    /// 0 keeps the script's gadget.
    #[serde(rename = "KDINCOCNHKF", alias = "chestGadgetId")]
    pub chest_gadget_id: GadgetId,
    #[serde(rename = "refreshType")]
    pub refresh_type: BlossomRefreshType,
}

impl Row for BlossomChestRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `ReviseLevelGrowExcelConfigData`: a level bonus by world level, the last for any past it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ReviseLevelGrowRow {
    pub id: u32,
    pub grade: Vec<u32>,
}

impl Row for ReviseLevelGrowRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `CityLevelupConfigData`: what reaching `level` costs and pays.
///
/// Level 1 is the start.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CityLevelupRow {
    pub city_id: u32,
    pub level: u32,
    pub scene_id: SceneId,
    pub consume_item: CityLevelupCost,
    /// Padding dropped.
    #[serde(deserialize_with = "city_actions")]
    pub action_vec: Vec<CityLevelupAction>,
    #[serde(rename = "rewardID")]
    pub reward_id: RewardId,
}

impl Row for CityLevelupRow {
    type Key = (u32, u32);

    fn key(&self) -> (u32, u32) {
        (self.city_id, self.level)
    }
}

/// Oculi offered towards the level: crystals, in the data's terms.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CityLevelupCost {
    pub item_id: ItemId,
    pub item_num: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CityLevelupAction {
    #[serde(rename = "type")]
    pub kind: WorldAreaAction,
    pub param1_vec: Vec<u32>,
    pub param2_vec: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum WorldAreaAction {
    #[default]
    #[serde(rename = "WORLD_AREA_ACTION_NONE")]
    None,
    /// Stamina points, not the hundredths the stamina props hold.
    #[serde(rename = "WORLD_AREA_ACTION_IMPROVE_STAMINA")]
    ImproveStamina,
    #[serde(rename = "WORLD_AREA_ACTION_UNLOCK_FORCE")]
    UnlockForce,
    #[serde(rename = "WORLD_AREA_ACTION_UNLOCK_DUNGEON_ENTRANCE")]
    UnlockDungeonEntrance,
    /// `param1Vec` the old gadget, `param2Vec` the new one, in the city's scene.
    #[serde(rename = "WORLD_AREA_ACTION_ACTIVATE_ITEM")]
    ActivateItem,
    #[serde(rename = "WORLD_AREA_ACTION_UNLOCK_DYNAMIC_HARD")]
    UnlockDynamicHard,
    #[serde(rename = "WORLD_AREA_ACTION_UNLOCK_AIR_PORTAL")]
    UnlockAirPortal,
    #[serde(rename = "WORLD_AREA_ACTION_NOTIFY_GROUP")]
    NotifyGroup,
    #[serde(other)]
    Unknown,
}

fn city_actions<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<CityLevelupAction>, D::Error> {
    let actions = Vec::<CityLevelupAction>::deserialize(deserializer)?;
    Ok(actions
        .into_iter()
        .filter(|action| action.kind != WorldAreaAction::None)
        .collect())
}

/// `OfferingLevelUpExcelConfigData`.
///
/// The pack omits a zero `level`, so a starting row reads 0.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OfferingLevelRow {
    pub offering_id: u32,
    pub level: u32,
    #[serde(deserialize_with = "item_counts")]
    pub consume_item_config_vec: Vec<ItemCount>,
    /// Padding dropped.
    #[serde(deserialize_with = "offering_actions")]
    pub action_vec: Vec<OfferingAction>,
    pub reward_id: RewardId,
    pub is_auto_take_reward: bool,
    /// Post-3.4: the areas whose pooled explore percent gates this level.
    #[serde(rename = "FGPPGFADOCH")]
    pub explore_area_list: Vec<u32>,
    /// Empty on a level with no gate of its own.
    #[serde(rename = "LAEPNAIGBIH")]
    pub explore_percent_list: Vec<u32>,
}

impl Row for OfferingLevelRow {
    type Key = (u32, u32);

    fn key(&self) -> (u32, u32) {
        (self.offering_id, self.level)
    }
}

/// `MichiaeAntiErosionExcelConfigData`, by the Michiae offering's level.
///
/// Level 0 is a row.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MichiaeAntiErosionRow {
    pub foundation_level: u32,
    pub crystal_energy_max_limit: f32,
    /// What the offering takes off the area's `a1` to `a3`, in the same order.
    pub b1: f32,
    pub b2: f32,
    pub b3: f32,
}

impl Row for MichiaeAntiErosionRow {
    type Key = u32;
    const ZERO_KEY_VALID: bool = true;

    fn key(&self) -> u32 {
        self.foundation_level
    }
}

/// `DeathRegionLevelExcelConfigData`.
///
/// 7.2 scrambles its keys, read by 3.4's value shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct DeathRegionLevelRow {
    #[serde(rename = "deathZoneLevel", alias = "EKDJLHIJEKG")]
    pub death_zone_level: u32,
    #[serde(rename = "baseErosion", alias = "BHLAHIJIGCB")]
    pub base_erosion: f32,
    /// Negative on level 0, where the erosion wears off.
    #[serde(rename = "erosionRate", alias = "DCBAGHCIKPI")]
    pub erosion_rate: f32,
}

impl Row for DeathRegionLevelRow {
    type Key = u32;
    const ZERO_KEY_VALID: bool = true;

    fn key(&self) -> u32 {
        self.death_zone_level
    }
}

/// `MichiaeErosionAreaExcelConfigData`: the dark pressure levels, area 0 included.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MichiaeErosionAreaRow {
    pub area_id: u32,
    /// The base dark pressure, then the dark pressure and crystal timers' terms.
    pub a1: f32,
    pub a2: f32,
    pub a3: f32,
}

impl Row for MichiaeErosionAreaRow {
    type Key = u32;
    const ZERO_KEY_VALID: bool = true;

    fn key(&self) -> u32 {
        self.area_id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OfferingAction {
    pub action_type: OfferingActionType,
    /// `"133008191"` for a group, `"100003,1"` for a chain and its level.
    pub param: String,
}

/// The 3.4 action types, then the 7.2 ones its level and open state rows use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum OfferingActionType {
    #[default]
    #[serde(rename = "OFFERING_ACTION_NONE")]
    None,
    #[serde(rename = "OFFERING_ACTION_NOTIFY_GROUP")]
    NotifyGroup,
    #[serde(rename = "OFFERING_ACTION_OPEN_ROUTINE")]
    OpenRoutine,
    #[serde(rename = "OFFERING_ACTION_CLOSE_ROUTINE")]
    CloseRoutine,
    #[serde(rename = "OFFERING_ACTION_SET_GADGET_CHAIN_LEVEL")]
    SetGadgetChainLevel,
    #[serde(rename = "OFFERING_ACTION_SET_QUEST_GLOBAL_VAR")]
    SetQuestGlobalVar,
    #[serde(rename = "OFFERING_ACTION_GRANT_UNIQUE_ITEM")]
    GrantUniqueItem,
    #[serde(rename = "OFFERING_ACTION_IMPROVE_TPS_STAMINA")]
    ImproveTpsStamina,
    #[serde(rename = "OFFERING_ACTION_SET_OPEN_STATE")]
    SetOpenState,
    #[serde(rename = "OFFERING_ACTION_ADD_SCENE_TAG")]
    AddSceneTag,
    #[serde(rename = "OFFERING_ACTION_DEL_SCENE_TAG")]
    DelSceneTag,
    #[serde(rename = "OFFERING_ACTION_UNLOCK_POINT")]
    UnlockPoint,
    #[serde(rename = "OFFERING_ACTION_REFRESH_GROUP_SUITE")]
    RefreshGroupSuite,
    #[serde(rename = "OFFERING_ACTION_PLAY_CUTSCENE")]
    PlayCutscene,
    #[serde(other)]
    Unknown,
}

fn offering_actions<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<OfferingAction>, D::Error> {
    let actions = Vec::<OfferingAction>::deserialize(deserializer)?;
    Ok(actions
        .into_iter()
        .filter(|action| action.action_type != OfferingActionType::None)
        .collect())
}

/// `OfferingVersionExcelConfigData`: one version's level cap.
///
/// The highest cap of an offering wins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OfferingVersionRow {
    pub id: u32,
    pub offering_id: u32,
    pub level_limit: u32,
}

impl Row for OfferingVersionRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `OfferingPariExcelConfigData`: where an offering's pari search looks, and when it opens.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OfferingPariRow {
    pub offering_id: u32,
    pub finish_reward: RewardId,
    pub hint_gadget_id_list: Vec<GadgetId>,
    pub hint_group_id_list: Vec<GroupId>,
    pub hint_position_offset: f32,
    #[serde(rename = "hintRedius")]
    pub hint_radius: f32,
    /// Hint gadgets got before the search opens.
    pub open_hint_gadget_limit: u32,
}

impl Row for OfferingPariRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.offering_id
    }
}

/// `OfferingOpenStateConfigData`: who may offer, and how the level cap is read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OfferingOpenStateRow {
    pub offering_id: u32,
    /// An `OpenStateType` name.
    pub open_state: String,
    pub is_continuous_level_up: bool,
    pub is_allow_host_in_mp_mode: bool,
    pub activity_id: u32,
    pub max_level_limit_type: OfferingMaxLevelLimit,
    /// The level rewards' limit type. An unknown name reads as none.
    #[serde(deserialize_with = "offering_item_limit")]
    pub item_limit: ItemLimitType,
    /// Where the offering stands. An `UNLOCK_POINT` without a scene means this one.
    #[serde(rename = "sceneID")]
    pub scene_id: SceneId,
    /// Padding dropped.
    #[serde(deserialize_with = "offering_actions")]
    pub action_vec: Vec<OfferingAction>,
}

impl Row for OfferingOpenStateRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.offering_id
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum OfferingMaxLevelLimit {
    #[default]
    #[serde(rename = "OFFERING_MAX_LEVEL_LIMIT_NORMAL")]
    Normal,
    /// Capped by the Michiae Matsuri activity.
    #[serde(rename = "OFFERING_MAX_LEVEL_LIMIT_MICHIAE")]
    Michiae,
    #[serde(other)]
    Unknown,
}

/// `ExploreAreaTotalExpExcelConfigData`: the points that make a level 1 area 100%.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ExploreAreaTotalRow {
    #[serde(rename = "areaID")]
    pub area_id: u32,
    #[serde(rename = "totalExp")]
    pub total_exp: u32,
    /// The area's share of its city's reputation percent. 0 outside sectional cities.
    #[serde(rename = "reputationRatio")]
    pub reputation_ratio: f32,
}

impl Row for ExploreAreaTotalRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.area_id
    }
}

/// `ExploreExcelConfigData`: the explore points an item adds when obtained in a domain.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ExploreMaterialRow {
    #[serde(rename = "materialID")]
    pub material_id: ItemId,
    pub exp: u32,
}

impl Row for ExploreMaterialRow {
    type Key = ItemId;

    fn key(&self) -> ItemId {
        self.material_id
    }
}

/// `DungeonMapAreaExcelConfigData`: the level 1 area a domain's explore points count towards.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct DungeonMapAreaRow {
    #[serde(rename = "dungeonID")]
    pub dungeon_id: DungeonId,
    #[serde(rename = "areaID")]
    pub area_id: u32,
}

impl Row for DungeonMapAreaRow {
    type Key = DungeonId;

    fn key(&self) -> DungeonId {
        self.dungeon_id
    }
}

/// `ReputationCityExcelConfigData`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReputationCityRow {
    pub city_id: u32,
    /// The `OpenStateType` name, `OPEN_STATE_CITY_REPUATION_MENGDE` (sic).
    pub open_state: String,
    pub explore_area_vec: Vec<u32>,
    /// The item a reward grants to pay this city's reputation exp.
    pub virtual_item_id: ItemId,
}

impl Row for ReputationCityRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.city_id
    }
}

/// `ReputationLevelExcelConfigData`.
///
/// The last level of a city has no `nextLevelExp`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReputationLevelRow {
    pub city_id: u32,
    pub level: u32,
    pub next_level_exp: u32,
    pub reward_id: RewardId,
    pub request_group_id: u32,
    /// Packs built before the name map carry the 7.2 dump's scrambled keys. Both read 3.
    #[serde(alias = "LBPGCPBMBBK")]
    pub request_num: u32,
    #[serde(alias = "OOHICIKJAHN")]
    pub request_accept_num: u32,
}

impl Row for ReputationLevelRow {
    type Key = (u32, u32);

    fn key(&self) -> (u32, u32) {
        (self.city_id, self.level)
    }
}

/// `ReputationRequestExcelConfigData`: one bulletin board request.
///
/// A weight of 0 is never drawn.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReputationRequestRow {
    pub request_id: u32,
    pub group_id: u32,
    pub npc_id: u32,
    pub quest_id: QuestId,
    pub reward_id: RewardId,
    pub weight: u32,
}

impl Row for ReputationRequestRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.request_id
    }
}

/// `ReputationExploreExcelConfigData`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReputationExploreRow {
    pub explore_id: u32,
    pub city_id: u32,
    /// The city's explore percent this reward needs.
    pub explore_progress: u32,
    pub reward_id: RewardId,
}

impl Row for ReputationExploreRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.explore_id
    }
}

/// `ReputationQuestExcelConfigData`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReputationQuestRow {
    pub city_id: u32,
    pub parent_quest_id: MainQuestId,
    pub reward_id: RewardId,
}

impl Row for ReputationQuestRow {
    type Key = MainQuestId;

    fn key(&self) -> MainQuestId {
        self.parent_quest_id
    }
}

/// `InvestigationConfigData`: one handbook chapter.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InvestigationRow {
    pub id: u32,
    pub city_id: u32,
    pub unlock_level: u32,
    /// An `OpenStateType` name, or empty.
    pub unlock_open_state_type: String,
    pub reward_id: RewardId,
    pub is_reward_empty: bool,
    /// The chapters that open only once this one's reward is taken.
    pub next_investigation_id_list: Vec<u32>,
}

impl Row for InvestigationRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `InvestigationTargetConfigData`: one goal of a chapter, tracked as a watcher.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InvestigationTargetRow {
    pub id: u32,
    pub investigation_id: u32,
    /// The id the client names the target by. Not a quest the player takes.
    pub quest_id: QuestId,
    pub progress: u32,
    pub reward_id: RewardId,
    pub trigger_config: TriggerConfig,
    pub is_disuse: bool,
}

impl Row for InvestigationTargetRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `InvestigationMonsterConfigData`: one enemy of the handbook's enemy list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InvestigationMonsterRow {
    pub id: u32,
    pub city_id: u32,
    pub monster_id_list: Vec<MonsterId>,
    pub group_id_list: Vec<GroupId>,
    /// 0 when the enemy needs no quest.
    pub unlock_parent_quest_id: MainQuestId,
    pub unlock_wq_parent_quest_id_list: Vec<MainQuestId>,
    pub map_mark_create_type: MapMarkCreateType,
    pub map_mark_create_condition: MapMarkCreateCondition,
    pub monster_category: MonsterCategory,
}

impl Row for InvestigationMonsterRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// What `MONSTER_CATEGORY_DIE` watchers name by code.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum MonsterCategory {
    #[default]
    None,
    Common,
    Elite,
    Boss,
    #[serde(other)]
    Unknown,
}

impl MonsterCategory {
    /// 0 for none and for a name 3.4 lacks.
    pub fn code(self) -> u32 {
        match self {
            Self::Common => 1,
            Self::Elite => 2,
            Self::Boss => 3,
            Self::None | Self::Unknown => 0,
        }
    }
}

/// When the enemy list may put the enemy on the map.
///
/// `NerverCreate` (sic) never does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum MapMarkCreateType {
    #[serde(rename = "NerverCreate")]
    NeverCreate,
    /// The pack leaves this one out, so a row with no type is on the map once unlocked.
    #[default]
    AfterUnlock,
    ExtraConditions,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MapMarkCreateCondition {
    pub condition_type: MapMarkConditionType,
    pub condition_param: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum MapMarkConditionType {
    #[default]
    Invalid,
    #[serde(rename = "PlayerLevelGE")]
    PlayerLevelAtLeast,
    #[serde(other)]
    Unknown,
}

/// `ReputationEntranceExcelConfigData`: what opens one page of a city's reputation menu.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReputationEntranceRow {
    pub city_id: u32,
    pub entrance_id: ReputationEntrance,
    /// Padding dropped: every cond must hold.
    #[serde(deserialize_with = "entrance_conds")]
    pub cond_vec: Vec<EntranceCond>,
}

impl Row for ReputationEntranceRow {
    type Key = (u32, ReputationEntrance);

    fn key(&self) -> (u32, ReputationEntrance) {
        (self.city_id, self.entrance_id)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum ReputationEntrance {
    #[default]
    #[serde(rename = "REPUTATION_ENTRANCE_NONE")]
    None,
    #[serde(rename = "REPUTATION_ENTRANCE_HUNTER")]
    Hunter,
    #[serde(rename = "REPUTATION_ENTRANCE_REQUEST")]
    Request,
    #[serde(rename = "REPUTATION_ENTRANCE_EXPLORE")]
    Explore,
    #[serde(rename = "REPUTATION_ENTRANCE_QUEST")]
    Quest,
    /// Natlan's tribes only.
    #[serde(rename = "REPUTATION_ENTRANCE_DONATION")]
    Donation,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct EntranceCond {
    #[serde(rename = "type")]
    pub kind: EntranceCondType,
    pub param1: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum EntranceCondType {
    #[default]
    #[serde(rename = "REPUTATION_ENTRANCE_COND_NONE")]
    None,
    #[serde(rename = "REPUTATION_ENTRANCE_COND_QUEST")]
    Quest,
    #[serde(rename = "REPUTATION_ENTRANCE_COND_REPUTATION_LEVEL")]
    ReputationLevel,
    #[serde(rename = "REPUTATION_ENTRANCE_COND_PLAYER_LEVEL")]
    PlayerLevel,
    /// The tribe's own level, on Natlan's tribe entrances.
    #[serde(rename = "REPUTATION_ENTRANCE_COND_TRIBAL_REPUTATION_LEVEL")]
    TribalReputationLevel,
    #[serde(other)]
    Unknown,
}

pub(crate) fn entrance_conds<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<EntranceCond>, D::Error> {
    let conds = Vec::<EntranceCond>::deserialize(deserializer)?;
    Ok(conds
        .into_iter()
        .filter(|cond| cond.kind != EntranceCondType::None)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Table;

    #[test]
    fn a_blossom_refresh_row_reads_its_time_and_conds_without_padding() {
        let row: BlossomRefreshRow = serde_json::from_str(
            r#"{"blossomChestId": 1, "campUpdateNeedCount": 1, "cityId": 1,
                "dropVec": [{"dropId": 207000400, "previewReward": 4101}],
                "id": 1, "refreshCondVec": [{"param": [12],
                "type": "BLOSSOM_REFRESH_COND_PLAYER_LEVEL_EQUAL_GREATER"}, {}, {}],
                "refreshCount": 1, "refreshTime": "04:00:00",
                "refreshType": "BLOSSOM_REFRESH_SCOIN", "reviseLevel": 3}"#,
        )
        .unwrap();

        assert_eq!(row.refresh_time, 14_400);
        assert_eq!(row.refresh_type.code(), Some(1));
        assert_eq!(row.reward_type, BlossomRewardType::Default);

        let level = BlossomRefreshCond {
            kind: BlossomRefreshCondType::PlayerLevelEqualGreater,
            param: vec![12],
        };

        assert_eq!(row.refresh_cond_vec, [level]);
        assert_eq!(row.drop_vec[0].drop_id, DropId(207000400));
        assert_eq!(row.drop_vec[0].preview_reward, RewardId(4101));
    }

    #[test]
    fn every_blossom_refresh_name_reads_back_as_its_type() {
        let kinds = [
            BlossomRefreshType::None,
            BlossomRefreshType::Scoin,
            BlossomRefreshType::Weapon,
            BlossomRefreshType::Exp,
            BlossomRefreshType::Crystal,
            BlossomRefreshType::InfusedCrystal,
            BlossomRefreshType::DragonSpineA,
            BlossomRefreshType::DragonSpineB,
            BlossomRefreshType::IslandSentryTowerA,
            BlossomRefreshType::IslandSentryTowerB,
            BlossomRefreshType::IslandBomb,
            BlossomRefreshType::BlitzRushA,
            BlossomRefreshType::BlitzRushB,
        ];

        for kind in kinds {
            let name = kind.name().unwrap();
            let read: BlossomRefreshType = serde_json::from_str(&format!("\"{name}\"")).unwrap();
            assert_eq!(read, kind, "{name}");
        }

        assert_eq!(BlossomRefreshType::Unknown.name(), None);
    }

    #[test]
    fn a_blossom_refresh_row_reads_its_item_limit_name_as_the_3_4_code() {
        let read = |json: &str| serde_json::from_str::<BlossomRefreshRow>(json);

        let dragon_spine = read(r#"{"itemLimitType": "ITEM_LIMIT_ACTIVITY_DRAGON_SPINE_DROP"}"#);
        let summer = read(r#"{"itemLimitType": "ITEM_LIMIT_ACTIVITY_SUMMER_TIME_REWARD"}"#);

        assert_eq!(
            dragon_spine.unwrap().item_limit_type,
            ItemLimitType::ACTIVITY_DRAGON_SPINE_DROP
        );
        assert_eq!(
            summer.unwrap().item_limit_type,
            ItemLimitType::ACTIVITY_SUMMER_TIME_REWARD
        );
        assert_eq!(read("{}").unwrap().item_limit_type, ItemLimitType::NONE);
        assert!(read(r#"{"itemLimitType": "ITEM_LIMIT_NEVER_NAMED"}"#).is_err());
    }

    #[test]
    fn a_refresh_time_that_is_not_a_time_of_day_fails_the_row() {
        let row = serde_json::from_str::<BlossomRefreshRow>(r#"{"refreshTime": "04:00"}"#);

        assert!(row.is_err());
    }

    #[test]
    fn the_island_blossom_types_keep_their_3_4_codes() {
        let read = |name: &str| serde_json::from_str::<BlossomRefreshType>(name).unwrap();

        assert_eq!(read(r#""BLOSSOM_ISLAND_BOMB""#).code(), Some(10));
        assert_eq!(read(r#""BLOSSOM_REFRESH_FROM_8_0""#).code(), None);
    }

    #[test]
    fn a_blossom_chest_row_reads_resin_and_the_chest_gadget_at_its_7_2_keys() {
        let row: BlossomChestRow = serde_json::from_str(
            r#"{"FLMNDHDGGPC": 20, "KDINCOCNHKF": 70210109, "OGBBGBPONGK": 1, "id": 1,
                "refreshType": "BLOSSOM_REFRESH_SCOIN"}"#,
        )
        .unwrap();

        assert_eq!(row.resin, 20);
        assert_eq!(row.chest_gadget_id, GadgetId(70210109));
        assert_eq!(row.refresh_type, BlossomRefreshType::Scoin);
    }

    #[test]
    fn a_city_levelup_row_reads_its_7_2_keys_without_action_padding() {
        let row: CityLevelupRow = serde_json::from_str(
            r#"{"actionVec": [{"param1Vec": [7], "type": "WORLD_AREA_ACTION_IMPROVE_STAMINA"},
                {"param1Vec": [1], "type": "WORLD_AREA_ACTION_UNLOCK_FORCE"},
                {"param1Vec": [70220012], "param2Vec": [70220011],
                 "type": "WORLD_AREA_ACTION_ACTIVATE_ITEM"}, {}, {}],
                "cityId": 1, "consumeItem": {"itemId": 107001, "itemNum": 1}, "level": 2,
                "rewardID": 210312, "sceneId": 3}"#,
        )
        .unwrap();
        let start: CityLevelupRow = serde_json::from_str(
            r#"{"actionVec": [{}, {}], "cityId": 3, "consumeItem": {}, "level": 1, "sceneId": 3}"#,
        )
        .unwrap();

        assert_eq!(row.key(), (1, 2));
        assert_eq!(row.scene_id, SceneId(3));
        assert_eq!(row.consume_item.item_id, ItemId(107001));
        assert_eq!(row.consume_item.item_num, 1);
        assert_eq!(row.reward_id, RewardId(210312));

        let kinds: Vec<_> = row.action_vec.iter().map(|action| action.kind).collect();
        assert_eq!(
            kinds,
            [
                WorldAreaAction::ImproveStamina,
                WorldAreaAction::UnlockForce,
                WorldAreaAction::ActivateItem
            ]
        );
        assert_eq!(row.action_vec[2].param2_vec, [70220011]);
        assert!(start.action_vec.is_empty());
        assert_eq!(start.consume_item.item_num, 0);
        assert_eq!(start.reward_id, RewardId(0));
    }

    #[test]
    fn an_offering_level_row_without_a_level_reads_level_zero() {
        let first: OfferingLevelRow = serde_json::from_str(
            r#"{"actionVec": [{}, {}], "consumeItemConfigVec": [{}, {}], "offeringId": 2,
                "rewardId": 311201}"#,
        )
        .unwrap();
        let row: OfferingLevelRow = serde_json::from_str(
            r#"{"actionVec": [{"actionType": "OFFERING_ACTION_SET_GADGET_CHAIN_LEVEL",
                "param": "100003,2"}, {"actionType": "OFFERING_ACTION_GRANT_UNIQUE_ITEM",
                "param": "220123"}, {"actionType": "OFFERING_ACTION_LATER"}],
                "consumeItemConfigVec": [{"count": 8, "id": 107016}, {"count": 1, "id": 101644}],
                "isAutoTakeReward": true, "level": 2, "offeringId": 3, "rewardId": 312002}"#,
        )
        .unwrap();

        assert_eq!(first.key(), (2, 0));
        assert!(first.consume_item_config_vec.is_empty() && first.action_vec.is_empty());

        assert_eq!(row.key(), (3, 2));
        assert!(row.is_auto_take_reward);

        let cost =
            [(107016, 8), (101644, 1)].map(|(id, count)| ItemCount { item: ItemId(id), count });
        assert_eq!(row.consume_item_config_vec, cost);
        assert_eq!(
            row.action_vec[0].action_type,
            OfferingActionType::SetGadgetChainLevel
        );
        assert_eq!(row.action_vec[0].param, "100003,2");
        assert_eq!(
            row.action_vec[1].action_type,
            OfferingActionType::GrantUniqueItem
        );
        assert_eq!(row.action_vec[1].param, "220123");
        assert_eq!(row.action_vec[2].action_type, OfferingActionType::Unknown);
    }

    #[test]
    fn an_offering_level_row_reads_its_explore_gate() {
        let row: OfferingLevelRow = serde_json::from_str(
            r#"{"FGPPGFADOCH": [76, 900], "LAEPNAIGBIH": [30], "level": 2, "offeringId": 17}"#,
        )
        .unwrap();

        assert_eq!(row.explore_area_list, [76, 900]);
        assert_eq!(row.explore_percent_list, [30]);
    }

    #[test]
    fn an_offering_open_state_row_reads_its_item_limit_name_as_the_7_2_code() {
        let read = |json: &str| serde_json::from_str::<OfferingOpenStateRow>(json).unwrap();
        let limit = |name: &str| read(&format!(r#"{{"itemLimit": "{name}"}}"#)).item_limit;

        assert_eq!(
            limit("ITEM_LIMIT_SNOW_MOUNTAIN_TREE_LEVEL"),
            ItemLimitType::SNOW_MOUNTAIN_TREE_LEVEL
        );
        assert_eq!(
            limit("ITEM_LIMIT_EXPLORATION_LINE_LEVEL_REWARD"),
            ItemLimitType::EXPLORATION_LINE_LEVEL_REWARD
        );
        assert_eq!(
            limit("ITEM_LIMIT_ACTIVITY_MICHIAE_MATSURI"),
            ItemLimitType::ACTIVITY_MICHIAE_MATSURI
        );
        assert_eq!(
            limit("ITEM_LIMIT_LUMEN_STONE_LEVEL"),
            ItemLimitType::LUMEN_STONE_LEVEL
        );
        assert_eq!(limit("ITEM_LIMIT_SILONG"), ItemLimitType(4400));
        assert_eq!(limit("ITEM_LIMIT_OFFERING_PARI_LEVEL"), ItemLimitType(3602));
        assert_eq!(
            limit("ITEM_LIMIT_FIRMAMENTMNEMO_OFFERING_REWARD"),
            ItemLimitType(6506)
        );
        assert_eq!(
            limit("ITEM_LIMIT_ALTAR_OFFERING_REWARD"),
            ItemLimitType(7012)
        );
        assert_eq!(limit("ITEM_LIMIT_NEVER_NAMED"), ItemLimitType::NONE);
        assert_eq!(read("{}").item_limit, ItemLimitType::NONE);
    }

    #[test]
    fn an_offering_pari_row_reads_its_7_2_keys_and_the_radius_typo() {
        let row: OfferingPariRow = serde_json::from_str(
            r#"{"finishReward": 313007, "hintGadgetIdList": [70500000, 70350496],
                "hintGroupIdList": [133316044, 133316047], "hintPositionOffset": 50.0,
                "hintRedius": 80.0, "offeringId": 6, "openHintGadgetLimit": 30,
                "totalRewardPreviewID": 33394}"#,
        )
        .unwrap();

        assert_eq!(row.key(), 6);
        assert_eq!(row.finish_reward, RewardId(313007));
        assert_eq!(
            row.hint_gadget_id_list,
            [GadgetId(70500000), GadgetId(70350496)]
        );
        assert_eq!(
            row.hint_group_id_list,
            [GroupId(133316044), GroupId(133316047)]
        );
        assert_eq!((row.hint_position_offset, row.hint_radius), (50.0, 80.0));
        assert_eq!(row.open_hint_gadget_limit, 30);
    }

    #[test]
    fn offering_version_and_open_state_rows_read_their_7_2_keys() {
        let version: OfferingVersionRow =
            serde_json::from_str(r#"{"id": 2, "levelLimit": 30, "offeringId": 2}"#).unwrap();
        let open: OfferingOpenStateRow = serde_json::from_str(
            r#"{"activityId": 2011, "isAllowHostInMpMode": true,
                "itemLimit": "ITEM_LIMIT_ACTIVITY_MICHIAE_MATSURI",
                "maxLevelLimitType": "OFFERING_MAX_LEVEL_LIMIT_MICHIAE", "offeringId": 4,
                "openState": "OPEN_STATE_MICHIAE_CASKET"}"#,
        )
        .unwrap();
        let tree: OfferingOpenStateRow = serde_json::from_str(
            r#"{"isContinuousLevelUp": true, "offeringId": 2,
                "maxLevelLimitType": "OFFERING_MAX_LEVEL_LIMIT_NORMAL",
                "openState": "OPEN_STATE_ORAIONOKAMI"}"#,
        )
        .unwrap();
        let shrine: OfferingOpenStateRow = serde_json::from_str(
            r#"{"actionVec": [{"actionType": "OFFERING_ACTION_SET_OPEN_STATE", "param": "6013,1"},
                {"actionType": "OFFERING_ACTION_UNLOCK_POINT", "param": "1708"}, {}],
                "offeringId": 10, "openState": "OPEN_STATE_NORDKALAI_OFFERING_01",
                "sceneID": 3, "scenePointID": 1708}"#,
        )
        .unwrap();

        assert_eq!((version.key(), version.offering_id), (2, 2));
        assert_eq!(version.level_limit, 30);
        assert_eq!(open.key(), 4);
        assert_eq!(open.open_state, "OPEN_STATE_MICHIAE_CASKET");
        assert!(open.is_allow_host_in_mp_mode && !open.is_continuous_level_up);
        assert_eq!(open.activity_id, 2011);
        assert_eq!(open.max_level_limit_type, OfferingMaxLevelLimit::Michiae);

        assert!(tree.is_continuous_level_up);
        assert_eq!(tree.max_level_limit_type, OfferingMaxLevelLimit::Normal);
        assert!(tree.action_vec.is_empty());

        assert_eq!(shrine.scene_id, SceneId(3));

        let kinds: Vec<_> = shrine
            .action_vec
            .iter()
            .map(|action| action.action_type)
            .collect();
        assert_eq!(
            kinds,
            [
                OfferingActionType::SetOpenState,
                OfferingActionType::UnlockPoint
            ]
        );
        assert_eq!(shrine.action_vec[0].param, "6013,1");
    }

    #[test]
    fn an_explore_total_reads_its_reputation_ratio() {
        let total: ExploreAreaTotalRow =
            serde_json::from_str(r#"{"areaID": 11, "reputationRatio": 0.23, "totalExp": 333}"#)
                .unwrap();
        let plain: ExploreAreaTotalRow =
            serde_json::from_str(r#"{"areaID": 1, "totalExp": 273}"#).unwrap();

        assert_eq!((total.area_id, total.total_exp), (11, 333));
        assert_eq!(total.reputation_ratio, 0.23);
        assert_eq!(plain.reputation_ratio, 0.0);
    }

    #[test]
    fn a_reputation_level_without_next_level_exp_reads_zero() {
        let level: ReputationLevelRow = serde_json::from_str(
            r#"{"ICGHNGNGAFL": 1686377411, "LBPGCPBMBBK": 3, "OOHICIKJAHN": 3, "cityId": 1,
                "id": 1, "level": 1, "levelNameTextMapHash": 1735528344, "nextLevelExp": 400,
                "requestGroupId": 5, "rewardId": 2010001}"#,
        )
        .unwrap();
        let last: ReputationLevelRow = serde_json::from_str(
            r#"{"cityId": 1, "id": 8, "level": 8, "requestGroupId": 1, "rewardId": 2010008}"#,
        )
        .unwrap();

        assert_eq!(level.key(), (1, 1));
        assert_eq!(level.next_level_exp, 400);
        assert_eq!(level.reward_id, RewardId(2010001));
        assert_eq!(last.next_level_exp, 0);

        let requests = (
            level.request_group_id,
            level.request_num,
            level.request_accept_num,
        );
        assert_eq!(requests, (5, 3, 3));
    }

    #[test]
    fn a_reputation_level_reads_its_request_counts_by_their_names() {
        let level: ReputationLevelRow = serde_json::from_str(
            r#"{"cityId": 1, "level": 1, "requestAcceptNum": 2, "requestGroupId": 5,
                "requestNum": 4}"#,
        )
        .unwrap();
        let request: ReputationRequestRow = serde_json::from_str(
            r#"{"groupId": 1, "npcId": 1521, "questId": 7070101, "requestId": 1001,
                "rewardId": 2010110, "weight": 20}"#,
        )
        .unwrap();

        assert_eq!((level.request_num, level.request_accept_num), (4, 2));
        assert_eq!(
            (request.key(), request.group_id, request.npc_id),
            (1001, 1, 1521)
        );
        assert_eq!(request.quest_id, QuestId(7070101));
        assert_eq!((request.reward_id, request.weight), (RewardId(2010110), 20));
    }

    #[test]
    fn reputation_city_explore_quest_and_entrance_rows_read_their_7_2_keys() {
        let city: ReputationCityRow = serde_json::from_str(
            r#"{"cityId": 2, "exploreAreaVec": [5, 6, 7, 8, 9],
                "openState": "OPEN_STATE_CITY_REPUATION_LIYUE", "virtualItemId": 317}"#,
        )
        .unwrap();
        let explore: ReputationExploreRow = serde_json::from_str(
            r#"{"cityId": 2, "exploreId": 5, "exploreProgress": 40, "rewardId": 2020032}"#,
        )
        .unwrap();
        let quest: ReputationQuestRow = serde_json::from_str(
            r#"{"cityId": 1, "order": 101, "parentQuestId": 311, "rewardId": 2010041}"#,
        )
        .unwrap();
        let entrance: ReputationEntranceRow = serde_json::from_str(
            r#"{"cityId": 1, "condNameVec": [3583607555, 1141556912],
                "condVec": [{"param1": 2, "type": "REPUTATION_ENTRANCE_COND_REPUTATION_LEVEL"},
                {"param1": 39604, "type": "REPUTATION_ENTRANCE_COND_QUEST"}],
                "entranceId": "REPUTATION_ENTRANCE_REQUEST", "order": 2}"#,
        )
        .unwrap();
        let open: ReputationEntranceRow = serde_json::from_str(
            r#"{"cityId": 1, "condVec": [{}, {}], "entranceId": "REPUTATION_ENTRANCE_EXPLORE"}"#,
        )
        .unwrap();

        assert_eq!(city.open_state, "OPEN_STATE_CITY_REPUATION_LIYUE");
        assert_eq!(city.explore_area_vec, [5, 6, 7, 8, 9]);
        assert_eq!((explore.key(), explore.city_id), (5, 2));
        assert_eq!(explore.explore_progress, 40);
        assert_eq!(quest.key(), MainQuestId(311));
        assert_eq!(quest.reward_id, RewardId(2010041));
        assert_eq!(city.virtual_item_id, ItemId(317));
        assert_eq!(entrance.key(), (1, ReputationEntrance::Request));

        let quest_cond = EntranceCond { kind: EntranceCondType::Quest, param1: 39604 };
        assert_eq!(entrance.cond_vec[1], quest_cond);
        assert_eq!(open.key(), (1, ReputationEntrance::Explore));
        assert!(open.cond_vec.is_empty());
    }

    #[test]
    fn investigation_rows_read_their_7_2_keys() {
        let chapter: InvestigationRow = serde_json::from_str(
            r#"{"cityId": 1, "id": 10001, "rewardId": 450001, "titleTextMapHash": 185388407,
                "unlockLevel": 1, "unlockOpenStateType": "OPEN_ADVENTURE_MANUAL_CITY_MENGDE"}"#,
        )
        .unwrap();
        let target: InvestigationTargetRow = serde_json::from_str(
            r#"{"guide": {"param": [""]}, "id": 60004, "investigationId": 10001, "progress": 1,
                "questId": 6000004, "rewardId": 450104, "sortOrder": 1,
                "triggerConfig": {"paramList": ["1", "2", ""], "triggerType": "TRIGGER_CITY_LEVEL_UP"}}"#,
        )
        .unwrap();
        let monster: InvestigationMonsterRow = serde_json::from_str(
            r#"{"cityId": 1, "groupIdList": [133001313], "id": 6, "monsterIdList": [20040101],
                "mapMarkCreateType": "ExtraConditions", "monsterCategory": "Boss",
                "mapMarkCreateCondition": {"conditionParam": 20, "conditionType": "PlayerLevelGE"},
                "unlockParentQuestId": 396, "unlockWqParentQuestIdList": [70141],
                "BNEGFOBJHDD": [1335.34, 302.68, -1864.05]}"#,
        )
        .unwrap();

        assert_eq!(
            (chapter.id, chapter.city_id, chapter.unlock_level),
            (10001, 1, 1)
        );
        assert_eq!(
            chapter.unlock_open_state_type,
            "OPEN_ADVENTURE_MANUAL_CITY_MENGDE"
        );
        assert_eq!(chapter.reward_id, RewardId(450001));
        assert_eq!((target.id, target.investigation_id), (60004, 10001));
        assert_eq!((target.quest_id, target.progress), (QuestId(6000004), 1));
        assert_eq!(&*target.trigger_config.params[1], "2");
        assert!(!target.is_disuse);
        assert!(!chapter.is_reward_empty);

        assert_eq!(monster.monster_id_list, [MonsterId(20040101)]);
        assert_eq!(monster.group_id_list, [GroupId(133001313)]);
        assert_eq!(monster.unlock_parent_quest_id, MainQuestId(396));
        assert_eq!(monster.unlock_wq_parent_quest_id_list, [MainQuestId(70141)]);
        assert_eq!(
            monster.map_mark_create_type,
            MapMarkCreateType::ExtraConditions
        );

        let condition = MapMarkCreateCondition {
            condition_type: MapMarkConditionType::PlayerLevelAtLeast,
            condition_param: 20,
        };

        assert_eq!(monster.map_mark_create_condition, condition);
        assert_eq!(monster.monster_category, MonsterCategory::Boss);
        assert_eq!(monster.monster_category.code(), 3);
    }

    #[test]
    fn a_monster_row_without_a_map_mark_create_type_reads_after_unlock() {
        let andrius: InvestigationMonsterRow = serde_json::from_str(
            r#"{"cityId": 1, "groupIdList": [133002259], "id": 9, "mapMarkCreateCondition": {},
                "monsterCategory": "Boss", "monsterIdList": [29020102], "unlockParentQuestId": 454}"#,
        )
        .unwrap();

        assert_eq!(andrius.map_mark_create_type, MapMarkCreateType::AfterUnlock);
    }

    #[test]
    fn michiae_level_0_rows_without_their_key_are_kept() {
        let anti: Vec<MichiaeAntiErosionRow> = serde_json::from_str(
            r#"[{"crystalEnergyMaxLimit": 300},
                {"b1": 6, "crystalEnergyMaxLimit": 320, "foundationLevel": 1}]"#,
        )
        .unwrap();
        let areas: Vec<MichiaeErosionAreaRow> =
            serde_json::from_str(r#"[{}, {"a1": 15, "areaId": 1}]"#).unwrap();

        let anti = Table::from_rows("anti", anti).unwrap();
        let areas = Table::from_rows("areas", areas).unwrap();

        assert_eq!(anti.get(0).unwrap().crystal_energy_max_limit, 300.0);
        assert_eq!(anti.get(1).unwrap().crystal_energy_max_limit, 320.0);

        assert!(areas.contains(0) && areas.contains(1));
    }

    #[test]
    fn michiae_rows_read_their_area_and_ward_terms() {
        let anti: Vec<MichiaeAntiErosionRow> = serde_json::from_str(
            r#"[{"b1": 6, "b2": 0.6, "b3": 0.6, "crystalEnergyMaxLimit": 300,
                "foundationLevel": 1}]"#,
        )
        .unwrap();
        let areas: Vec<MichiaeErosionAreaRow> =
            serde_json::from_str(r#"[{"a1": 15, "a2": 1.5, "a3": 1.5, "areaId": 1}]"#).unwrap();

        let (ward, area) = (&anti[0], &areas[0]);
        assert_eq!((ward.b1, ward.b2, ward.b3), (6.0, 0.6, 0.6));
        assert_eq!((area.a1, area.a2, area.a3), (15.0, 1.5, 1.5));
    }

    #[test]
    fn death_region_levels_read_the_scrambled_7_2_keys_level_0_included() {
        let rows: Vec<DeathRegionLevelRow> = serde_json::from_str(
            r#"[{"DCBAGHCIKPI": -30.0}, {"BHLAHIJIGCB": 20.0, "EKDJLHIJEKG": 1},
                {"BHLAHIJIGCB": 40.0, "DCBAGHCIKPI": 1.0, "EKDJLHIJEKG": 3}]"#,
        )
        .unwrap();

        let levels = Table::from_rows("levels", rows).unwrap();

        let read = |level| {
            levels
                .get(level)
                .map(|row| (row.base_erosion, row.erosion_rate))
        };

        assert_eq!(read(0), Some((0.0, -30.0)));
        assert_eq!(read(1), Some((20.0, 0.0)));
        assert_eq!(read(3), Some((40.0, 1.0)));
    }
}
