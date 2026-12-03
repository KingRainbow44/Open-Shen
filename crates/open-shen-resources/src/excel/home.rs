use std::collections::{BTreeMap, HashMap};

use open_shen_types::{
    AvatarId, GadgetId, ItemCount, ItemId, MonsterId, NpcId, RewardId, SceneId, Vec3,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};

use super::item_counts;
use crate::error::PackError;
use crate::json::{Presence, read_dir, read_json, read_rows};
use crate::pack::PackDir;
use crate::server::home_auto_gen::{HomeBlockCenter, read_block_centers};
use crate::server::home_group::{HomeGroupConfig, read_home_groups};
use crate::server::home_wood::{WOOD_OVERLAY, apply_wood_server_rows};
use crate::table::{MultiTable, Row, Table};

const MODULE_EXCEL: &str = "ExcelBinOutput/HomeworldModuleExcelConfigData.json";
const LEVEL_EXCEL: &str = "ExcelBinOutput/HomeworldLevelExcelConfigData.json";
const AREA_COMFORT_EXCEL: &str = "ExcelBinOutput/HomeWorldAreaComfortExcelConfigData.json";
const FURNITURE_EXCEL: &str = "ExcelBinOutput/HomeWorldFurnitureExcelConfigData.json";
const NPC_EXCEL: &str = "ExcelBinOutput/HomeWorldNPCExcelConfigData.json";
const ANIMAL_EXCEL: &str = "ExcelBinOutput/HomeworldAnimalExcelConfigData.json";
const PLANT_EXCEL: &str = "ExcelBinOutput/HomeWorldPlantExcelConfigData.json";
const FARM_FIELD_EXCEL: &str = "ExcelBinOutput/HomeWorldFarmFieldExcelConfigData.json";
const COMFORT_LEVEL_EXCEL: &str = "ExcelBinOutput/HomeWorldComfortLevelExcelConfigData.json";
const FURNITURE_TYPE_EXCEL: &str = "ExcelBinOutput/HomeWorldFurnitureTypeExcelConfigData.json";
const FURNITURE_MAKE_EXCEL: &str = "ExcelBinOutput/FurnitureMakeExcelConfigData.json";
const EVENT_EXCEL: &str = "ExcelBinOutput/HomeWorldEventExcelConfigData.json";
const WOOD_EXCEL: &str = "ExcelBinOutput/HomeWorldWoodExcelConfigData.json";
const BLUEPRINT_SLOT_EXCEL: &str = "ExcelBinOutput/HomeWorldBlueprintSlotExcelConfigData.json";
const LIMIT_SHOP_EXCEL: &str = "ExcelBinOutput/HomeWorldLimitShopExcelConfigData.json";
const CUSTOM_SLOT_EXCEL: &str = "ExcelBinOutput/CusmtomGadgetSlotExcelConfigData.json";
const CUSTOM_CONFIG_EXCEL: &str = "ExcelBinOutput/CusmtomGadgetConfigIdExcelConfigData.json";
/// Absent from the 7.2 dump; packs carry it recovered, else 030's config fallback applies.
const LEAST_SHOP_EXCEL: &str = "ExcelBinOutput/HomeWorldLeastShopExcelConfigData.json";
const DEFAULT_SAVE_DIR: &str = "BinOutput/HomeworldDefaultSave";
const RAISE_FISH_EXCEL: &str = "ExcelBinOutput/HomeWorldRaiseFishExcelConfigData.json";
const EXTRA_FURNITURE_EXCEL: &str = "ExcelBinOutput/HomeWorldExtraFurnitureExcelConfigData.json";
const BGM_EXCEL: &str = "ExcelBinOutput/HomeWorldBgmExcelConfigData.json";
const SERVER_GADGET_EXCEL: &str = "ExcelBinOutput/HomeWorldServerGadgetExcelConfigData.json";
const SUITE_EXCEL: &str = "ExcelBinOutput/FurnitureSuiteExcelConfigData.json";
/// Official `home_furniture/Fishpond/Fishpond.json`; packs before format 2.11 lack it.
const FISHPOND_FILE: &str = "BinOutput/HomeFurniture/Fishpond/Fishpond.json";
/// Official `home_furniture/Fishtank/Fishtank.json`; the 7.2 dump's copy does not decode.
const FISHTANK_FILE: &str = "BinOutput/HomeFurniture/Fishtank/Fishtank.json";

/// `HomeworldModuleExcelConfigData`: one realm layout, its exterior and the rooms it offers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HomeModuleRow {
    pub id: u32,
    pub world_scene_id: SceneId,
    pub default_room_scene_id: SceneId,
    pub optional_room_scene_id_vec: Vec<SceneId>,
    pub is_free: bool,
}

impl Row for HomeModuleRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.id
    }
}

/// `HomeworldLevelExcelConfigData`: the trust rank; the last level has no `exp`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HomeLevelRow {
    pub level: u32,
    /// Exp to reach the next level.
    pub exp: u32,
    pub comfort_point_limit: u32,
    /// Official `deploy_npc_count`: companions per module.
    pub deploy_npc_count: u32,
    pub djinn_gadget_id: GadgetId,
    pub limit_shop_goods_count: u32,
    /// Exterior blocks `1..=count` are unlocked.
    pub outdoor_unlock_block_count: u32,
    pub reward_id: RewardId,
    /// Free realms the owner may hold at this level.
    pub free_unlock_module_count: u32,
    pub home_coin_store_limit: u32,
    pub home_fetter_exp_store_limit: u32,
    /// `None` when the pack names neither key, so 030's configured fallback applies.
    #[serde(alias = "EMPOBPPEDJI")]
    pub furniture_make_slot_count: Option<u32>,
}

impl Row for HomeLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level
    }
}

/// `HomeWorldAreaComfortExcelConfigData`: one block of a home scene, by scene and area id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HomeAreaComfortRow {
    #[serde(rename = "sceneID")]
    pub scene_id: SceneId,
    #[serde(rename = "areaID")]
    pub area_id: u32,
    #[serde(rename = "maxComfort")]
    pub max_comfort: u32,
    /// 16000 on exterior rows; the 7.2 key `highLoadLimit` holds the 10000 low (warning) limit.
    #[serde(rename = "JABJNJJJIGA")]
    pub high_load_limit: u32,
}

impl Row for HomeAreaComfortRow {
    type Key = (SceneId, u32);

    fn key(&self) -> (SceneId, u32) {
        (self.scene_id, self.area_id)
    }
}

/// `HomeWorldFurnitureExcelConfigData`, the fields a home arrangement reads.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HomeFurnitureRow {
    pub id: ItemId,
    pub comfort: u32,
    pub cost: u32,
    /// The load cost of every copy after the first in one block.
    pub discount_cost: u32,
    /// `"Animal"`, `"Apartment"` and the rest; empty on most rows.
    pub surface_type: String,
    /// `"CoopPictureFrame"`, `"FarmField"` and the rest; empty on most rows.
    pub special_furniture_type: String,
    /// The interior a main house piece opens; 0 on every other row.
    #[serde(rename = "roomSceneID")]
    pub room_scene_id: SceneId,
    /// Copies the module's two live scenes may hold; 0 is no limit.
    pub arrange_limit: u32,
    /// `HomeWorldFurnitureTypeExcelConfigData` type ids.
    #[serde(rename = "furnType")]
    pub furn_types: Vec<u32>,
    /// Official `getFurnitureGadgetId` reads the first; 7.2 pads with zeros.
    #[serde(rename = "furnitureGadgetID")]
    pub furniture_gadget_ids: Vec<GadgetId>,
    /// A `GroupFurnitrue` piece's group config file name, `HomeworldGroup_0001`.
    pub json_name: String,
    /// `"GROUP_RECORD_TYPE_BALLOON"` and the rest; empty on most rows.
    pub group_record_type: String,
}

impl Row for HomeFurnitureRow {
    type Key = ItemId;

    fn key(&self) -> ItemId {
        self.id
    }
}

/// `HomeWorldNPCExcelConfigData`: a companion, by avatar.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HomeNpcRow {
    #[serde(rename = "avatarID")]
    pub avatar_id: AvatarId,
    #[serde(rename = "furnitureID")]
    pub furniture_id: ItemId,
    #[serde(rename = "npcID")]
    pub npc_id: NpcId,
    #[serde(rename = "talkIDs")]
    pub talk_ids: Vec<u32>,
}

impl Row for HomeNpcRow {
    type Key = AvatarId;

    fn key(&self) -> AvatarId {
        self.avatar_id
    }
}

/// `HomeworldAnimalExcelConfigData`, the two named fields of a mostly obfuscated row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HomeAnimalRow {
    #[serde(rename = "furnitureID")]
    pub furniture_id: ItemId,
    #[serde(rename = "monsterID")]
    pub monster_id: MonsterId,
}

impl Row for HomeAnimalRow {
    type Key = ItemId;

    fn key(&self) -> ItemId {
        self.furniture_id
    }
}

/// `HomeWorldBgmExcelConfigData`; the usable flags keep their obfuscated 7.2 keys.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HomeBgmRow {
    #[serde(rename = "bgmID")]
    pub bgm_id: u32,
    #[serde(rename = "isDefaultUnlock")]
    pub is_default_unlock: bool,
    #[serde(rename = "HLMIJBGKOCO")]
    pub is_room_scene_usable: bool,
    #[serde(rename = "NKMBDGCHEMA")]
    pub is_world_scene_usable: bool,
}

impl Row for HomeBgmRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.bgm_id
    }
}

/// `HomeWorldServerGadgetExcelConfigData`; 7.2 scrambles both keys, read by 3.4's value shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HomeServerGadgetRow {
    #[serde(rename = "furnitureId", alias = "IBKGOOODANA")]
    pub furniture_id: ItemId,
    /// 0 spawns nothing, as official.
    #[serde(rename = "serverGadgetId", alias = "CKJMMBEPNHC")]
    pub server_gadget_id: GadgetId,
}

impl Row for HomeServerGadgetRow {
    type Key = ItemId;

    fn key(&self) -> ItemId {
        self.furniture_id
    }
}

/// `FurnitureSuiteExcelConfigData`, by id only: official reads nothing else on the server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct FurnitureSuiteRow {
    #[serde(rename = "suiteID")]
    pub suite_id: u32,
}

impl Row for FurnitureSuiteRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.suite_id
    }
}

/// Official `FurnitureTransferConfig`: where a teleport point sends, from the piece's pose.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TransferOffset {
    pub pos: Vec3,
    /// Degrees about y, composed after the piece's rotation.
    pub yaw: f32,
}

/// `HomeWorldExtraFurnitureExcelConfigData`; every dump names `extraData` `ICAAMNNDCNM`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ExtraFurnitureRow {
    #[serde(rename = "furnitureID")]
    furniture_id: ItemId,
    #[serde(rename = "ICAAMNNDCNM")]
    extra_data: Vec<String>,
}

/// `HomeWorldPlantExcelConfigData`: a seed, by seed item.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HomePlantRow {
    #[serde(rename = "seedID")]
    pub seed_id: ItemId,
    /// The field furniture this seed grows in.
    #[serde(rename = "fieldID")]
    pub field_id: ItemId,
    #[serde(rename = "sproutGadgetID")]
    pub sprout_gadget_id: GadgetId,
    #[serde(rename = "sproutTime")]
    pub sprout_secs: u32,
    /// From sowing to ripe.
    #[serde(rename = "time")]
    pub grow_secs: u32,
    /// Gather ids of the ripe crop, one gadget each.
    #[serde(rename = "gatherIdVec")]
    pub gather_ids: Vec<u32>,
    /// Padding dropped.
    #[serde(rename = "configHomeGather", deserialize_with = "home_gathers")]
    pub home_gathers: Vec<HomeGather>,
}

impl Row for HomePlantRow {
    type Key = ItemId;

    fn key(&self) -> ItemId {
        self.seed_id
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HomeGather {
    #[serde(rename = "homeGatherID")]
    pub home_gather_id: u32,
    pub weight: u32,
    /// `GatherBundleExcelConfigData` id of a tree crop; 0 for a single gadget.
    #[serde(rename = "bundleID")]
    pub bundle_id: u32,
}

fn home_gathers<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<HomeGather>, D::Error> {
    let entries = Vec::<HomeGather>::deserialize(deserializer)?;
    Ok(entries
        .into_iter()
        .filter(|entry| entry.home_gather_id != 0)
        .collect())
}

/// `HomeWorldFarmFieldExcelConfigData`: a field furniture and its sub field slots.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HomeFarmFieldRow {
    #[serde(rename = "fieldItemID")]
    pub field_item_id: ItemId,
    #[serde(rename = "fieldGadgetID")]
    pub field_gadget_id: GadgetId,
    #[serde(rename = "fieldSlotNum")]
    pub slot_count: u32,
    #[serde(rename = "fieldSlotGadgetID")]
    pub slot_gadget_ids: Vec<GadgetId>,
}

impl Row for HomeFarmFieldRow {
    type Key = ItemId;

    fn key(&self) -> ItemId {
        self.field_item_id
    }
}

/// `HomeWorldComfortLevelExcelConfigData`: the realm currency and companionship rates per level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HomeComfortLevelRow {
    #[serde(rename = "levelID")]
    pub level_id: u32,
    /// The comfort a module needs for this level; absent, so 0, on level 1.
    pub comfort: u32,
    pub home_coin_produce_rate: u32,
    pub companionship_exp_produce_rate: u32,
}

impl Row for HomeComfortLevelRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level_id
    }
}

/// `HomeWorldFurnitureTypeExcelConfigData`: a furniture type and its category.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HomeFurnitureTypeRow {
    #[serde(rename = "typeID")]
    pub type_id: u32,
    #[serde(rename = "typeCategoryID")]
    pub type_category_id: u32,
}

impl Row for HomeFurnitureTypeRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.type_id
    }
}

/// `FurnitureMakeExcelConfigData`: one furniture formula, by config id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct FurnitureMakeRow {
    #[serde(rename = "configID")]
    pub config_id: u32,
    #[serde(rename = "furnitureItemID")]
    pub furniture_item_id: ItemId,
    pub count: u32,
    /// Trust rank exp of the first make only.
    pub exp: u32,
    #[serde(rename = "makeTime")]
    pub make_secs: u32,
    #[serde(rename = "materialItems", deserialize_with = "item_counts")]
    pub material_items: Vec<ItemCount>,
    #[serde(rename = "maxAccelerateTime")]
    pub max_accelerate_secs: u32,
    #[serde(rename = "quickFetchMaterialNum")]
    pub quick_fetch_material_num: u32,
}

impl Row for FurnitureMakeRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.config_id
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum HomeEventType {
    #[default]
    #[serde(rename = "HOME_AVATAR_REWARD_EVENT")]
    Reward,
    #[serde(rename = "HOME_AVATAR_SUMMON_EVENT")]
    Summon,
    #[serde(other)]
    Other,
}

/// `HomeWorldEventExcelConfigData`: a companion's reward or summon event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HomeEventRow {
    #[serde(rename = "eventID")]
    pub event_id: u32,
    #[serde(rename = "eventType")]
    pub event_type: HomeEventType,
    #[serde(rename = "avatarID")]
    pub avatar_id: AvatarId,
    #[serde(rename = "furnitureSuitID")]
    pub suite_id: u32,
    pub order: u32,
    #[serde(rename = "rewardID")]
    pub reward_id: RewardId,
    #[serde(rename = "lasttime")]
    pub duration_secs: u32,
}

impl Row for HomeEventRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.event_id
    }
}

/// One `materialList` triple: `cost` of `item` buys `gain` of the wood.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WoodMaterial {
    pub item: ItemId,
    pub cost: u32,
    pub gain: u32,
}

/// `HomeWorldWoodExcelConfigData`; every wood's count refreshes weekly, as official.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HomeWoodRow {
    pub wood_id: ItemId,
    #[serde(deserialize_with = "wood_materials")]
    pub material_list: Vec<WoodMaterial>,
    /// Server-only, from `Server/HomeWorldWood.json` or the seed; 7.2 rows carry none.
    #[serde(skip)]
    pub exchange_limit: u32,
}

impl Row for HomeWoodRow {
    type Key = ItemId;

    fn key(&self) -> ItemId {
        self.wood_id
    }
}

pub(crate) fn wood_materials<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<WoodMaterial>, D::Error> {
    let triples = Vec::<[u32; 3]>::deserialize(deserializer)?;
    Ok(triples
        .into_iter()
        .map(|[item, cost, gain]| WoodMaterial {
            item: ItemId(item),
            cost,
            gain,
        })
        .collect())
}

/// `HomeWorldBlueprintSlotExcelConfigData`: one blueprint slot; 7.2 rows carry only the id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HomeBlueprintSlotRow {
    pub slot_id: u32,
}

impl Row for HomeBlueprintSlotRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.slot_id
    }
}

/// `CusmtomGadgetSlotExcelConfigData` (sic): the parts one slot of a custom gadget takes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CustomSlotRow {
    #[serde(rename = "slotID")]
    pub slot_id: u32,
    /// Official `optional_parts_id_list`, every row; 7.2 names it `passPartIdList`.
    #[serde(rename = "passPartIdList")]
    pub optional_parts: Vec<u32>,
    /// Official `pass_part_id_list`, 18 activity rows; 7.2 names it `optionalPartsIdList`.
    #[serde(rename = "optionalPartsIdList")]
    pub pass_parts: Vec<u32>,
    #[serde(rename = "defaultPartsIdList")]
    pub default_parts: Vec<u32>,
    pub is_necessary: bool,
    /// The part a new custom gadget starts with in this slot, 0 for none.
    pub init_parts_id: u32,
}

impl Row for CustomSlotRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.slot_id
    }
}

/// `CusmtomGadgetConfigIdExcelConfigData` (sic): a part's gadget and the item it uses up.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CustomConfigRow {
    pub config_id: u32,
    pub gadget_id: GadgetId,
    pub item_id: ItemId,
}

impl Row for CustomConfigRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.config_id
    }
}

/// `HomeWorldLimitShopExcelConfigData`: one goods of the weekend merchant.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HomeLimitShopRow {
    #[serde(rename = "goodsId")]
    pub goods_id: u32,
    #[serde(rename = "itemID")]
    pub item_id: ItemId,
    #[serde(rename = "poolID")]
    pub pool_id: u32,
    pub weight: u32,
    #[serde(rename = "buyLimit")]
    pub buy_limit: u32,
    #[serde(rename = "costItems", deserialize_with = "item_counts")]
    pub cost_items: Vec<ItemCount>,
    /// Padding dropped.
    #[serde(deserialize_with = "limit_shop_conds")]
    pub cond: Vec<LimitShopCond>,
}

impl Row for HomeLimitShopRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.goods_id
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LimitShopCond {
    /// `HOMEWORLD_LIMIT_SHOP_COND_TYPE_QUEST_FINISH`, the only 7.2 kind.
    pub condition: String,
    pub condition_param: Vec<u32>,
}

fn limit_shop_conds<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<LimitShopCond>, D::Error> {
    let entries = Vec::<LimitShopCond>::deserialize(deserializer)?;
    Ok(entries
        .into_iter()
        .filter(|entry| !entry.condition.is_empty())
        .collect())
}

/// `HomeWorldLeastShopExcelConfigData`: goods per pool at one trust rank level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HomeLeastShopRow {
    pub level: u32,
    #[serde(rename = "poolID")]
    pub pool_id: u32,
    pub count: u32,
}

impl Row for HomeLeastShopRow {
    type Key = u32;

    fn key(&self) -> u32 {
        self.level
    }
}

/// `HomeWorldRaiseFishExcelConfigData` (post-3.4): the fish special types a pond special type takes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RaiseFishRow {
    #[serde(rename = "HKBEDFHPPID")]
    pub pond_type: String,
    #[serde(rename = "BHGPIELAGNI")]
    pub fish_types: Vec<String>,
}

/// Official `ConfigHomeFishpond`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FishpondConfig {
    pub max_fish_count: u32,
    pub fish_born_pos_list: Vec<HomeCommonPos>,
}

/// Official `ConfigHomeCommonPos`: a fish born point, relative to its pond.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct HomeCommonPos {
    /// The 7.2 `Fishpond.json` names it `eulerAngles`, the scene point files `position`.
    #[serde(alias = "eulerAngles")]
    pub position: Vec3,
    pub rotation: Vec3,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct FishpondFile {
    fishpond_map: HashMap<u32, FishpondConfig>,
}

/// Official `ConfigHomeFishtank`; `fishMinHeightLimit` is the client's alone.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FishtankConfig {
    pub max_fish_count: u32,
    pub water_height: f32,
    pub fish_scale: f32,
    pub initial_pose: u32,
    /// Born points by level; each fish takes one level and one point of it.
    pub fish_born_pos_map: BTreeMap<u32, Vec<HomeCommonPos>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct FishtankFile {
    fishtank_map: HashMap<u32, FishtankConfig>,
}

/// One `scene<id>_home_config.json` of `BinOutput/HomeworldDefaultSave`, client field names.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DefaultArrangement {
    pub block_arrangement_info_list: Vec<DefaultBlock>,
    pub born_pos: Vec3,
    pub born_rot: Vec3,
    pub is_set_born_pos: bool,
    pub djinn_pos: Vec3,
    /// `{}` in a room, read as furniture 0.
    pub main_house: DefaultFurniture,
    pub door_list: Vec<DefaultFurniture>,
    pub stair_list: Vec<DefaultFurniture>,
    pub tmp_version: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DefaultBlock {
    pub block_id: u32,
    pub persistent_furniture_list: Vec<DefaultFurniture>,
    /// The client's spelling.
    #[serde(rename = "deployFurniureList")]
    pub deploy_furniture_list: Vec<DefaultFurniture>,
    pub weekend_djinn_info_list: Vec<DefaultDjinn>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DefaultFurniture {
    pub furniture_id: ItemId,
    pub parent_furniture_index: i32,
    pub spawn_pos: Vec3,
    pub spawn_rot: Vec3,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct DefaultDjinn {
    pub pos: Vec3,
    pub rot: Vec3,
}

/// The home area (plans 052 and 075); every file is optional, so a pack without homes loads.
#[derive(Debug, Default)]
pub struct HomeTables {
    pub modules: Table<HomeModuleRow>,
    pub levels: Table<HomeLevelRow>,
    pub area_comforts: Table<HomeAreaComfortRow>,
    pub furniture: Table<HomeFurnitureRow>,
    pub npcs: Table<HomeNpcRow>,
    pub animals: Table<HomeAnimalRow>,
    pub plants: Table<HomePlantRow>,
    pub farm_fields: Table<HomeFarmFieldRow>,
    pub comfort_levels: Table<HomeComfortLevelRow>,
    pub furniture_types: Table<HomeFurnitureTypeRow>,
    pub furniture_makes: Table<FurnitureMakeRow>,
    pub events: Table<HomeEventRow>,
    pub woods: Table<HomeWoodRow>,
    pub blueprint_slots: Table<HomeBlueprintSlotRow>,
    pub limit_shop: Table<HomeLimitShopRow>,
    /// Keyed by level, rows in file order; empty when the pack lacks the recovered table.
    pub least_shop: MultiTable<HomeLeastShopRow>,
    pub default_saves: HashMap<SceneId, DefaultArrangement>,
    pub custom_slots: Table<CustomSlotRow>,
    pub custom_configs: Table<CustomConfigRow>,
    /// By group furniture id; empty when the pack has no `Server/HomeworldGroup/`.
    pub furniture_groups: HashMap<ItemId, HomeGroupConfig>,
    /// By scene then block; empty when the pack has no `Server/HomeworldSceneAutoGen/`.
    pub block_centers: HashMap<SceneId, BTreeMap<u32, HomeBlockCenter>>,
    pub raise_fish: Vec<RaiseFishRow>,
    pub fishponds: HashMap<ItemId, FishpondConfig>,
    /// By tank furniture id; empty when the pack has no `Fishtank.json`.
    pub fishtanks: HashMap<ItemId, FishtankConfig>,
    /// By `TeleportPoint` furniture id.
    pub transfer_offsets: HashMap<ItemId, TransferOffset>,
    pub bgms: Table<HomeBgmRow>,
    /// By the `ServerGadget` piece's furniture id.
    pub server_gadgets: Table<HomeServerGadgetRow>,
    pub suites: Table<FurnitureSuiteRow>,
}

impl HomeTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut errors = Vec::new();
        let least_shop = rows(pack, LEAST_SHOP_EXCEL, &mut errors);
        let furniture = table(pack, FURNITURE_EXCEL, &mut errors);
        let furniture_groups = read_home_groups(pack, &furniture).unwrap_or_else(|found| {
            errors.extend(found);
            HashMap::new()
        });
        let block_centers = read_block_centers(pack).unwrap_or_else(|found| {
            errors.extend(found);
            HashMap::new()
        });
        let extra_furniture = rows(pack, EXTRA_FURNITURE_EXCEL, &mut errors);
        let transfer_offsets = transfer_offsets(extra_furniture, &furniture);

        let tables = Self {
            modules: table(pack, MODULE_EXCEL, &mut errors),
            levels: table(pack, LEVEL_EXCEL, &mut errors),
            area_comforts: table(pack, AREA_COMFORT_EXCEL, &mut errors),
            furniture,
            npcs: table(pack, NPC_EXCEL, &mut errors),
            animals: table(pack, ANIMAL_EXCEL, &mut errors),
            plants: table(pack, PLANT_EXCEL, &mut errors),
            farm_fields: table(pack, FARM_FIELD_EXCEL, &mut errors),
            comfort_levels: table(pack, COMFORT_LEVEL_EXCEL, &mut errors),
            furniture_types: table(pack, FURNITURE_TYPE_EXCEL, &mut errors),
            furniture_makes: table(pack, FURNITURE_MAKE_EXCEL, &mut errors),
            events: table(pack, EVENT_EXCEL, &mut errors),
            woods: woods(pack, &mut errors),
            blueprint_slots: table(pack, BLUEPRINT_SLOT_EXCEL, &mut errors),
            limit_shop: table(pack, LIMIT_SHOP_EXCEL, &mut errors),
            least_shop: MultiTable::from_rows(LEAST_SHOP_EXCEL, least_shop),
            default_saves: default_saves(pack, &mut errors),
            custom_slots: table(pack, CUSTOM_SLOT_EXCEL, &mut errors),
            custom_configs: table(pack, CUSTOM_CONFIG_EXCEL, &mut errors),
            furniture_groups,
            block_centers,
            raise_fish: rows(pack, RAISE_FISH_EXCEL, &mut errors),
            fishponds: fishponds(pack, &mut errors),
            fishtanks: fishtanks(pack, &mut errors),
            transfer_offsets,
            bgms: table(pack, BGM_EXCEL, &mut errors),
            server_gadgets: table(pack, SERVER_GADGET_EXCEL, &mut errors),
            suites: table(pack, SUITE_EXCEL, &mut errors),
        };
        if errors.is_empty() {
            Ok(tables)
        } else {
            Err(errors)
        }
    }

    pub(crate) fn row_counts(&self) -> Vec<usize> {
        vec![
            self.modules.len(),
            self.levels.len(),
            self.area_comforts.len(),
            self.furniture.len(),
            self.npcs.len(),
            self.animals.len(),
            self.plants.len(),
            self.farm_fields.len(),
            self.comfort_levels.len(),
            self.furniture_types.len(),
            self.furniture_makes.len(),
            self.events.len(),
            self.woods.len(),
            self.blueprint_slots.len(),
            self.limit_shop.len(),
            self.least_shop.len(),
            self.default_saves.len(),
            self.custom_slots.len(),
            self.custom_configs.len(),
            self.furniture_groups.len(),
            self.block_centers.len(),
            self.raise_fish.len(),
            self.fishponds.len(),
            self.fishtanks.len(),
            self.transfer_offsets.len(),
            self.bgms.len(),
            self.server_gadgets.len(),
            self.suites.len(),
        ]
    }

    /// Official `getMaxHomeLevel`: the highest level row.
    pub fn max_level(&self) -> u32 {
        self.levels.iter().map(|row| row.level).max().unwrap_or(1)
    }
}

fn rows<R: DeserializeOwned>(pack: &PackDir, path: &str, errors: &mut Vec<PackError>) -> Vec<R> {
    read_rows(pack, path, Presence::Optional).unwrap_or_else(|error| {
        errors.push(error);
        Vec::new()
    })
}

fn table<R: Row + DeserializeOwned>(
    pack: &PackDir,
    path: &str,
    errors: &mut Vec<PackError>,
) -> Table<R> {
    let rows = rows(pack, path, errors);
    Table::from_rows(path, rows).unwrap_or_else(|error| {
        errors.push(error);
        Table::default()
    })
}

fn woods(pack: &PackDir, errors: &mut Vec<PackError>) -> Table<HomeWoodRow> {
    let mut woods = rows(pack, WOOD_EXCEL, errors);
    let server = rows(pack, WOOD_OVERLAY, errors);
    if let Err(error) = apply_wood_server_rows(WOOD_OVERLAY, &mut woods, server) {
        errors.push(error);
    }
    Table::from_rows(WOOD_EXCEL, woods).unwrap_or_else(|error| {
        errors.push(error);
        Table::default()
    })
}

/// By the scene id in `scene<id>_home_config.json`; a file not named so is an error.
fn default_saves(
    pack: &PackDir,
    errors: &mut Vec<PackError>,
) -> HashMap<SceneId, DefaultArrangement> {
    if !pack.exists(DEFAULT_SAVE_DIR) {
        return HashMap::new();
    }
    let files = match read_dir::<DefaultArrangement>(pack, DEFAULT_SAVE_DIR) {
        Ok(files) => files,
        Err(dir_errors) => {
            errors.extend(dir_errors);
            return HashMap::new();
        }
    };

    let mut saves = HashMap::with_capacity(files.len());
    for (name, arrangement) in files {
        match scene_of_default_save(&name) {
            Some(scene) => {
                saves.insert(scene, arrangement);
            }
            None => errors.push(PackError::Invalid {
                path: format!("{DEFAULT_SAVE_DIR}/{name}"),
                row: 0,
                message: "not named scene<id>_home_config.json".to_owned(),
            }),
        }
    }
    saves
}

fn fishponds(pack: &PackDir, errors: &mut Vec<PackError>) -> HashMap<ItemId, FishpondConfig> {
    if !pack.exists(FISHPOND_FILE) {
        return HashMap::new();
    }
    match read_json(pack, FISHPOND_FILE) {
        Ok(file) => fishponds_by_id(file),
        Err(error) => {
            errors.push(error);
            HashMap::new()
        }
    }
}

fn fishponds_by_id(file: FishpondFile) -> HashMap<ItemId, FishpondConfig> {
    let ponds = file.fishpond_map.into_iter();
    ponds.map(|(id, config)| (ItemId(id), config)).collect()
}

fn fishtanks(pack: &PackDir, errors: &mut Vec<PackError>) -> HashMap<ItemId, FishtankConfig> {
    if !pack.exists(FISHTANK_FILE) {
        return HashMap::new();
    }
    match read_json(pack, FISHTANK_FILE) {
        Ok(file) => fishtanks_by_id(file),
        Err(error) => {
            errors.push(error);
            HashMap::new()
        }
    }
}

fn fishtanks_by_id(file: FishtankFile) -> HashMap<ItemId, FishtankConfig> {
    let tanks = file.fishtank_map.into_iter();
    tanks.map(|(id, config)| (ItemId(id), config)).collect()
}

/// Official `rewriteExtraExcelConfig`: a `TeleportPoint` row's offset then its yaw.
fn transfer_offsets(
    rows: Vec<ExtraFurnitureRow>,
    furniture: &Table<HomeFurnitureRow>,
) -> HashMap<ItemId, TransferOffset> {
    let teleport = |id| {
        let row = furniture.get(id);
        row.is_some_and(|row| row.special_furniture_type == "TeleportPoint")
    };
    let offset = |data: &[String]| {
        let numbers: Option<Vec<f32>> = data.get(..4)?.iter().map(|n| n.parse().ok()).collect();
        let [x, y, z, yaw] = numbers?[..] else {
            return None;
        };
        Some(TransferOffset {
            pos: Vec3::new(x, y, z),
            yaw,
        })
    };

    rows.into_iter()
        .filter(|row| teleport(row.furniture_id))
        .filter_map(|row| Some((row.furniture_id, offset(&row.extra_data)?)))
        .collect()
}

fn scene_of_default_save(name: &str) -> Option<SceneId> {
    let id = name
        .strip_prefix("scene")?
        .strip_suffix("_home_config.json")?;
    id.parse().ok().map(SceneId)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_teleport_point_reads_its_offset_and_other_or_short_rows_none() {
        let rows: Vec<ExtraFurnitureRow> = serde_json::from_str(
            r#"[{"ICAAMNNDCNM": ["0", "0.5", "2", "45", ""], "furnitureID": 373501},
                {"ICAAMNNDCNM": ["1", "2", "3"], "furnitureID": 373502},
                {"ICAAMNNDCNM": ["1", "x", "3", "4"], "furnitureID": 373503},
                {"ICAAMNNDCNM": ["1", "2", "3", "4"], "furnitureID": 370101}]"#,
        )
        .unwrap();
        let row = |id: u32, special: &str| HomeFurnitureRow {
            id: ItemId(id),
            special_furniture_type: special.to_owned(),
            ..HomeFurnitureRow::default()
        };
        let furniture = Table::from_rows(
            "furniture",
            vec![
                row(373501, "TeleportPoint"),
                row(373502, "TeleportPoint"),
                row(373503, "TeleportPoint"),
                row(370101, ""),
            ],
        )
        .unwrap();

        let offsets = transfer_offsets(rows, &furniture);

        let offset = TransferOffset {
            pos: Vec3::new(0.0, 0.5, 2.0),
            yaw: 45.0,
        };
        assert_eq!(offsets, HashMap::from([(ItemId(373501), offset)]));
    }

    #[test]
    fn a_server_gadget_row_reads_its_7_2_keys_by_3_4_s_value_shape() {
        let rows: Vec<HomeServerGadgetRow> =
            serde_json::from_str(r#"[{"CKJMMBEPNHC": 77309001, "IBKGOOODANA": 371118}]"#).unwrap();

        assert_eq!(rows[0].furniture_id, ItemId(371118));
        assert_eq!(rows[0].server_gadget_id, GadgetId(77309001));
    }

    #[test]
    fn a_suite_row_reads_its_id() {
        let rows: Vec<FurnitureSuiteRow> = serde_json::from_str(
            r#"[{"furnType": [771, 0], "jsonName": "Home_Suite_Camp_01", "suiteID": 1}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].suite_id, 1);
    }

    #[test]
    fn a_bgm_row_reads_its_id_and_a_missing_default_unlock_as_locked() {
        let rows: Vec<HomeBgmRow> = serde_json::from_str(
            r#"[{"HLMIJBGKOCO": true, "bgmID": 101, "cityId": 1},
                {"bgmID": 105, "isDefaultUnlock": true, "NKMBDGCHEMA": true}]"#,
        )
        .unwrap();

        let read: Vec<_> = rows
            .iter()
            .map(|row| (row.bgm_id, row.is_default_unlock))
            .collect();
        assert_eq!(read, [(101, false), (105, true)]);
    }

    #[test]
    fn a_bgm_row_reads_its_room_and_exterior_usable_flags_from_their_7_2_keys() {
        let rows: Vec<HomeBgmRow> = serde_json::from_str(
            r#"[{"bgmID": 101, "HLMIJBGKOCO": true},
                {"bgmID": 102, "NKMBDGCHEMA": true}]"#,
        )
        .unwrap();

        let read: Vec<_> = rows
            .iter()
            .map(|row| (row.is_room_scene_usable, row.is_world_scene_usable))
            .collect();
        assert_eq!(read, [(true, false), (false, true)]);
    }

    #[test]
    fn a_custom_slot_row_reads_the_part_lists_7_2_names_the_other_way_round() {
        let rows: Vec<CustomSlotRow> = serde_json::from_str(
            r#"[{"defaultPartsIdList": [373701], "initPartsId": 373702, "isNecessary": true,
                 "passPartIdList": [373701, 373702], "slotID": 1000},
                {"optionalPartsIdList": [10092], "passPartIdList": [10092, 10093], "slotID": 41}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].slot_id, 1000);
        assert_eq!(rows[0].optional_parts, [373701, 373702]);
        assert_eq!(rows[0].default_parts, [373701]);
        assert!(rows[0].is_necessary && rows[0].pass_parts.is_empty());
        assert_eq!(
            (
                rows[1].optional_parts.as_slice(),
                rows[1].pass_parts.as_slice()
            ),
            ([10092, 10093].as_slice(), [10092].as_slice())
        );
        assert!(!rows[1].is_necessary);
    }

    #[test]
    fn a_furniture_row_reads_its_gadget_ids_and_a_config_row_its_gadget_and_item() {
        let furniture: Vec<HomeFurnitureRow> = serde_json::from_str(
            r#"[{"furnitureGadgetID": [77215027, 0, 0], "id": 373701,
                 "specialFurnitureType": "CustomBaseFurnitrue"}]"#,
        )
        .unwrap();
        let configs: Vec<CustomConfigRow> = serde_json::from_str(
            r#"[{"configId": 373801, "gadgetId": 77215030, "itemId": 373801,
                 "optionNameTextMapHash": 1}]"#,
        )
        .unwrap();
        assert_eq!(
            furniture[0].furniture_gadget_ids,
            [GadgetId(77215027), GadgetId(0), GadgetId(0)]
        );
        assert_eq!(
            (
                configs[0].config_id,
                configs[0].gadget_id,
                configs[0].item_id
            ),
            (373801, GadgetId(77215030), ItemId(373801))
        );
    }

    #[test]
    fn a_group_furniture_row_reads_its_record_type() {
        let rows: Vec<HomeFurnitureRow> = serde_json::from_str(
            r#"[{"groupRecordType": "GROUP_RECORD_TYPE_BALLOON", "id": 376151,
                 "jsonName": "HomeworldGroup_0006", "specialFurnitureType": "GroupFurnitrue"}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].group_record_type, "GROUP_RECORD_TYPE_BALLOON");
    }

    #[test]
    fn a_level_row_reads_its_limits_and_the_last_level_has_no_exp() {
        let rows: Vec<HomeLevelRow> = serde_json::from_str(
            r#"[{"comfortPointLimit": 999999999, "deployNpcCount": 1, "djinnGadgetId": 77015001,
                 "exp": 300, "level": 1, "limitShopGoodsCount": 6, "outdoorUnlockBlockCount": 1},
                {"JODBMKDIFIF": 14400, "deployNpcCount": 8, "level": 10}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].exp, 300);
        assert_eq!(rows[0].deploy_npc_count, 1);
        assert_eq!(rows[0].djinn_gadget_id, GadgetId(77015001));
        assert_eq!(rows[0].outdoor_unlock_block_count, 1);
        assert_eq!((rows[1].level, rows[1].exp), (10, 0));
    }

    #[test]
    fn a_level_row_reads_its_reward_store_limits_and_the_obfuscated_slot_count() {
        let rows: Vec<HomeLevelRow> = serde_json::from_str(
            r#"[{"EMPOBPPEDJI": 3, "freeUnlockModuleCount": 1, "homeCoinStoreLimit": 300, "homeFetterExpStoreLimit": 50,
                 "level": 1, "rewardId": 4100001},
                {"furnitureMakeSlotCount": 15, "level": 10},
                {"level": 2}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].reward_id, RewardId(4100001));
        assert_eq!(rows[0].free_unlock_module_count, 1);
        assert_eq!(rows[0].home_coin_store_limit, 300);
        assert_eq!(rows[0].home_fetter_exp_store_limit, 50);
        assert_eq!(rows[0].furniture_make_slot_count, Some(3));
        assert_eq!(rows[1].furniture_make_slot_count, Some(15));
        assert_eq!(rows[2].furniture_make_slot_count, None);
    }

    #[test]
    fn a_furniture_make_row_reads_its_times_and_drops_material_padding() {
        let row: FurnitureMakeRow = serde_json::from_str(
            r#"{"configID": 38, "count": 1, "exp": 60, "furnitureItemID": 360101,
                "makeTime": 50400, "materialItems": [{"count": 8, "id": 101307}, {}, {}],
                "maxAccelerateTime": 14400, "quickFetchMaterialNum": 1}"#,
        )
        .unwrap();

        assert_eq!(row.config_id, 38);
        assert_eq!(row.furniture_item_id, ItemId(360101));
        assert_eq!((row.make_secs, row.max_accelerate_secs), (50400, 14400));
        assert_eq!(
            row.material_items,
            [ItemCount {
                item: ItemId(101307),
                count: 8
            }]
        );
    }

    #[test]
    fn an_event_row_reads_its_kind_and_a_comfort_level_its_rates() {
        let events: Vec<HomeEventRow> = serde_json::from_str(
            r#"[{"avatarID": 10000003, "eventID": 1, "eventType": "HOME_AVATAR_REWARD_EVENT",
                 "furnitureSuitID": 31, "order": 1, "rewardID": 990002, "talkID": 6900312},
                {"eventID": 2, "eventType": "HOME_AVATAR_SUMMON_EVENT", "lasttime": 300}]"#,
        )
        .unwrap();
        let level: HomeComfortLevelRow = serde_json::from_str(
            r#"{"comfort": 20000, "companionshipExpProduceRate": 5, "homeCoinProduceRate": 30,
                "levelID": 10}"#,
        )
        .unwrap();

        assert_eq!(events[0].event_type, HomeEventType::Reward);
        assert_eq!((events[0].suite_id, events[0].order), (31, 1));
        assert_eq!(events[0].reward_id, RewardId(990002));
        assert_eq!(events[1].event_type, HomeEventType::Summon);
        assert_eq!(events[1].duration_secs, 300);
        assert_eq!((level.level_id, level.comfort), (10, 20000));
        assert_eq!(
            (
                level.home_coin_produce_rate,
                level.companionship_exp_produce_rate
            ),
            (30, 5)
        );
    }

    #[test]
    fn a_wood_row_reads_its_triples_as_item_cost_and_gain() {
        let row: HomeWoodRow = serde_json::from_str(
            r#"{"materialList": [[101001, 3, 1], [101002, 2, 1]], "priorityLevel": 10,
                "woodId": 101301}"#,
        )
        .unwrap();

        assert_eq!(row.wood_id, ItemId(101301));
        assert_eq!(
            row.material_list[0],
            WoodMaterial {
                item: ItemId(101001),
                cost: 3,
                gain: 1
            }
        );
    }

    #[test]
    fn a_furniture_row_reads_its_room_scene_and_arrange_limit() {
        let rows: Vec<HomeFurnitureRow> = serde_json::from_str(
            r#"[{"furnType": [9002, 9001], "id": 375101, "roomSceneID": 2201,
                 "specialFurnitureType": "Apartment"},
                {"arrangeLimit": 1, "id": 360904}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].room_scene_id, SceneId(2201));
        assert_eq!(rows[0].furn_types, [9002, 9001]);
        assert_eq!(rows[0].arrange_limit, 0);
        assert_eq!(rows[1].arrange_limit, 1);
    }

    #[test]
    fn an_area_row_caps_its_load_at_the_7_2_high_limit_not_the_field_named_high() {
        let row: HomeAreaComfortRow = serde_json::from_str(
            r#"{"BADLOFIAFHC": 15000, "JABJNJJJIGA": 16000, "areaID": 1,
                "highLoadLimit": 10000, "maxComfort": 999999999, "sceneID": 2001}"#,
        )
        .unwrap();

        assert_eq!((row.scene_id, row.area_id), (SceneId(2001), 1));
        assert_eq!(row.high_load_limit, 16000);
    }

    #[test]
    fn a_plant_row_drops_its_gather_padding() {
        let row: HomePlantRow = serde_json::from_str(
            r#"{"configHomeGather": [{"bundleID": 150001, "dropID": 21310001,
                "homeGatherID": 7001, "weight": 20}, {}, {}], "fieldID": 372502,
                "gatherIdVec": [2023], "seedID": 130001,
                "sproutGadgetID": 77215019, "sproutTime": 86400, "time": 252000}"#,
        )
        .unwrap();

        assert_eq!(row.seed_id, ItemId(130001));
        assert_eq!(row.field_id, ItemId(372502));
        assert_eq!((row.sprout_secs, row.grow_secs), (86400, 252000));
        assert_eq!(row.gather_ids, [2023]);
        assert_eq!(
            row.home_gathers,
            [HomeGather {
                home_gather_id: 7001,
                weight: 20,
                bundle_id: 150001,
            }]
        );
    }

    #[test]
    fn a_limit_shop_row_reads_its_costs_and_quest_conds_without_padding() {
        let rows: Vec<HomeLimitShopRow> = serde_json::from_str(
            r#"[{"buyLimit": 1, "cond": [{}], "costItems": [{"count": 100, "id": 204}, {}, {}],
                 "goodsId": 214101, "itemID": 369101, "poolID": 1, "weight": 1},
                {"buyLimit": 2, "cond": [{"condition": "HOMEWORLD_LIMIT_SHOP_COND_TYPE_QUEST_FINISH",
                 "conditionParam": [201310]}], "goodsId": 214102, "poolID": 2, "weight": 3}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].goods_id, 214101);
        assert_eq!(rows[0].item_id, ItemId(369101));
        assert_eq!(
            rows[0].cost_items,
            [ItemCount {
                item: ItemId(204),
                count: 100
            }]
        );
        assert!(rows[0].cond.is_empty());
        assert_eq!(rows[1].cond[0].condition_param, [201310]);
    }

    #[test]
    fn a_default_save_reads_the_client_spelling_and_an_empty_main_house() {
        let save: DefaultArrangement = serde_json::from_str(
            r#"{"blockArrangementInfoList": [{"blockId": 1, "deployFurniureList": [
                 {"furnitureId": 3750102, "parentFurnitureIndex": 0,
                  "spawnPos": {"x": 800.5, "y": 318.0, "z": 124.0}, "spawnRot": {"y": 188.0}}],
                 "weekendDjinnInfoList": [{"pos": {"x": 792.0}, "rot": {"y": 176.0}}]}],
                "bornPos": {"x": -12.0, "z": 11.0}, "isSetBornPos": true, "mainHouse": {},
                "doorList": [{"furnitureId": 364302, "parentFurnitureIndex": 1}],
                "tmpVersion": 1}"#,
        )
        .unwrap();

        let block = &save.block_arrangement_info_list[0];
        assert_eq!(block.deploy_furniture_list[0].furniture_id, ItemId(3750102));
        assert_eq!(
            block.deploy_furniture_list[0].spawn_rot,
            Vec3::new(0.0, 188.0, 0.0)
        );
        assert_eq!(block.weekend_djinn_info_list[0].pos.x, 792.0);
        assert_eq!(save.main_house.furniture_id, ItemId(0));
        assert_eq!(save.door_list[0].furniture_id, ItemId(364302));
        assert!(save.is_set_born_pos);
    }

    #[test]
    fn the_fishpond_file_reads_born_points_under_either_position_name() {
        let file: FishpondFile = serde_json::from_str(
            r#"{"fishpondMap": {"373601": {"fishBornPosList": [
                 {"eulerAngles": {"x": -0.5, "z": -1.0}, "rotation": {"y": 300.0}},
                 {"position": {"x": 2.0}}]}}}"#,
        )
        .unwrap();

        let ponds = fishponds_by_id(file);

        let born = &ponds[&ItemId(373601)].fish_born_pos_list;
        assert_eq!(born[0].position, Vec3::new(-0.5, 0.0, -1.0));
        assert_eq!(born[0].rotation, Vec3::new(0.0, 300.0, 0.0));
        assert_eq!(born[1].position, Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(born.len(), 2);
    }

    #[test]
    fn the_fishpond_file_reads_each_ponds_capacity_by_furniture_id() {
        let file: FishpondFile = serde_json::from_str(
            r#"{"fishpondMap": {"373601": {"maxFishCount": 5, "fishBornPosList": [
                 {"eulerAngles": {"x": -0.5, "z": -1.0}, "rotation": {"y": 300.0}}]},
                "373603": {"maxFishCount": 3}}}"#,
        )
        .unwrap();

        let ponds = fishponds_by_id(file);

        assert_eq!(ponds[&ItemId(373601)].max_fish_count, 5);
        assert_eq!(ponds[&ItemId(373603)].max_fish_count, 3);
        assert_eq!(ponds.len(), 2);
    }

    #[test]
    fn the_fishtank_file_reads_each_tanks_config_and_born_map_by_furniture_id() {
        let file: FishtankFile = serde_json::from_str(
            r#"{"fishtankMap": {"373602": {"maxFishCount": 3, "waterHeight": 3.2,
                 "fishScale": 0.8, "initialPose": 201, "fishBornPosMap": {"1": [
                 {"position": {"y": 0.7, "z": 1.5}, "rotation": {}}]}},
                "373604": {"maxFishCount": 4}}}"#,
        )
        .unwrap();

        let tanks = fishtanks_by_id(file);

        let tank = &tanks[&ItemId(373602)];
        assert_eq!(tank.max_fish_count, 3);
        assert_eq!(tank.water_height, 3.2);
        assert_eq!(tank.fish_scale, 0.8);
        assert_eq!(tank.initial_pose, 201);
        assert_eq!(
            tank.fish_born_pos_map[&1][0].position,
            Vec3::new(0.0, 0.7, 1.5)
        );
        assert!(tanks[&ItemId(373604)].fish_born_pos_map.is_empty());
        assert_eq!(tanks.len(), 2);
    }

    #[test]
    fn a_raise_fish_row_reads_its_pond_type_and_fish_types() {
        let rows: Vec<RaiseFishRow> = serde_json::from_str(
            r#"[{"BHGPIELAGNI": ["LavaFish"], "HKBEDFHPPID": "LavaFishpond"}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].pond_type, "LavaFishpond");
        assert_eq!(rows[0].fish_types, ["LavaFish"]);
    }

    #[test]
    fn a_default_save_file_name_names_its_scene() {
        assert_eq!(
            scene_of_default_save("scene2201_home_config.json"),
            Some(SceneId(2201))
        );
        assert_eq!(scene_of_default_save("scene2201.json"), None);
    }
}
