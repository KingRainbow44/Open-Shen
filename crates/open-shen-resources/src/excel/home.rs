use std::collections::HashMap;

use open_shen_types::{AvatarId, GadgetId, ItemCount, ItemId, MonsterId, NpcId, SceneId, Vec3};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};

use super::item_counts;
use crate::error::PackError;
use crate::json::{Presence, read_dir, read_rows};
use crate::pack::PackDir;
use crate::table::{MultiTable, Row, Table};

const MODULE_EXCEL: &str = "ExcelBinOutput/HomeworldModuleExcelConfigData.json";
const LEVEL_EXCEL: &str = "ExcelBinOutput/HomeworldLevelExcelConfigData.json";
const AREA_COMFORT_EXCEL: &str = "ExcelBinOutput/HomeWorldAreaComfortExcelConfigData.json";
const FURNITURE_EXCEL: &str = "ExcelBinOutput/HomeWorldFurnitureExcelConfigData.json";
const NPC_EXCEL: &str = "ExcelBinOutput/HomeWorldNPCExcelConfigData.json";
const ANIMAL_EXCEL: &str = "ExcelBinOutput/HomeworldAnimalExcelConfigData.json";
const PLANT_EXCEL: &str = "ExcelBinOutput/HomeWorldPlantExcelConfigData.json";
const FARM_FIELD_EXCEL: &str = "ExcelBinOutput/HomeWorldFarmFieldExcelConfigData.json";
const LIMIT_SHOP_EXCEL: &str = "ExcelBinOutput/HomeWorldLimitShopExcelConfigData.json";
/// Absent from the 7.2 dump; packs carry it recovered, else 030's config fallback applies.
const LEAST_SHOP_EXCEL: &str = "ExcelBinOutput/HomeWorldLeastShopExcelConfigData.json";
const DEFAULT_SAVE_DIR: &str = "BinOutput/HomeworldDefaultSave";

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
    #[serde(rename = "highLoadLimit")]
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
    pub limit_shop: Table<HomeLimitShopRow>,
    /// Keyed by level, rows in file order; empty when the pack lacks the recovered table.
    pub least_shop: MultiTable<HomeLeastShopRow>,
    pub default_saves: HashMap<SceneId, DefaultArrangement>,
}

impl HomeTables {
    pub(crate) fn load(pack: &PackDir) -> Result<Self, Vec<PackError>> {
        let mut errors = Vec::new();
        let least_shop = rows(pack, LEAST_SHOP_EXCEL, &mut errors);
        let tables = Self {
            modules: table(pack, MODULE_EXCEL, &mut errors),
            levels: table(pack, LEVEL_EXCEL, &mut errors),
            area_comforts: table(pack, AREA_COMFORT_EXCEL, &mut errors),
            furniture: table(pack, FURNITURE_EXCEL, &mut errors),
            npcs: table(pack, NPC_EXCEL, &mut errors),
            animals: table(pack, ANIMAL_EXCEL, &mut errors),
            plants: table(pack, PLANT_EXCEL, &mut errors),
            farm_fields: table(pack, FARM_FIELD_EXCEL, &mut errors),
            limit_shop: table(pack, LIMIT_SHOP_EXCEL, &mut errors),
            least_shop: MultiTable::from_rows(LEAST_SHOP_EXCEL, least_shop),
            default_saves: default_saves(pack, &mut errors),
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
            self.limit_shop.len(),
            self.least_shop.len(),
            self.default_saves.len(),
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
    fn a_furniture_row_reads_its_room_scene_and_arrange_limit() {
        let rows: Vec<HomeFurnitureRow> = serde_json::from_str(
            r#"[{"id": 375101, "roomSceneID": 2201, "specialFurnitureType": "Apartment"},
                {"arrangeLimit": 1, "id": 360904}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].room_scene_id, SceneId(2201));
        assert_eq!(rows[0].arrange_limit, 0);
        assert_eq!(rows[1].arrange_limit, 1);
    }

    #[test]
    fn a_plant_row_drops_its_gather_padding() {
        let row: HomePlantRow = serde_json::from_str(
            r#"{"configHomeGather": [{"dropID": 21310001, "homeGatherID": 7001, "weight": 20},
                {}, {}], "fieldID": 372502, "gatherIdVec": [2023], "seedID": 130001,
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
                weight: 20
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
    fn a_default_save_file_name_names_its_scene() {
        assert_eq!(
            scene_of_default_save("scene2201_home_config.json"),
            Some(SceneId(2201))
        );
        assert_eq!(scene_of_default_save("scene2201.json"), None);
    }
}
