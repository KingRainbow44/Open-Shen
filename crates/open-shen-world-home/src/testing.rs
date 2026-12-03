//! Home tables, arrangements and a bare home world for unit tests; no copied game data.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_resources::{
    AbilityTables, AvatarTables, ConstValueRow, ConstValues, CustomConfigRow, CustomSlotRow,
    DefaultArrangement, DefaultBlock, DefaultDjinn, DefaultFurniture, DropTables, DungeonTables,
    FishpondConfig, FishpondPoint, FishtankConfig, GadgetConfigs, GadgetRow, GadgetTables,
    GatherBundlePoint, GatherBundleRow, GatherRow, HomeAnimalRow, HomeAreaComfortRow, HomeBgmRow,
    HomeCommonPos, HomeEventRow, HomeEventType, HomeFarmFieldRow, HomeFurnitureRow, HomeGather,
    HomeGroupConfig, HomeLeastShopRow, HomeLevelRow, HomeLimitShopRow, HomeModuleRow, HomeNpcRow,
    HomePlantRow, HomeServerGadgetRow, HomeTables, ItemTables, LimitShopCond, MonsterTables,
    MultiTable, NpcTables, RaiseFishRow, ResourcePack, SceneRow, SceneTables, Table, WeaponTables,
};
use open_shen_types::{
    AvatarId, GadgetId, GroupId, ItemCount, ItemId, MonsterId, NpcId, SceneId, SceneType, Uid,
    UnixMillis, Vec3,
};
use open_shen_world_scene::scene::SceneIndex;

use crate::arrangement::{
    BlockArrangement, CustomSuite, DotPattern, Furniture, FurnitureGroup, FurnitureSuite,
    PlacedAnimal, PlacedField, PlacedNpc, Pose, SceneArrangement,
};
use crate::module::ModuleState;

pub(crate) const OWNER: Uid = Uid(1);
pub(crate) const GUEST: Uid = Uid(2);
pub(crate) const EXTERIOR: SceneId = SceneId(2001);
pub(crate) const ROOM: SceneId = SceneId(2201);
pub(crate) const OTHER_ROOM: SceneId = SceneId(2202);
pub(crate) const SECOND_EXTERIOR: SceneId = SceneId(2002);
/// Opens `ROOM`.
pub(crate) const MAIN_HOUSE: ItemId = ItemId(3750102);
/// Opens `OTHER_ROOM`.
pub(crate) const OTHER_HOUSE: ItemId = ItemId(375103);
pub(crate) const FLOOR: ItemId = ItemId(360102);
pub(crate) const WALL: ItemId = ItemId(360202);
pub(crate) const DOOR: ItemId = ItemId(364302);
pub(crate) const STAIR: ItemId = ItemId(364402);
/// Comfort 100, cost 500, discount cost 300.
pub(crate) const TABLE: ItemId = ItemId(370101);
/// Comfort 200, cost 400, discount cost 400, arrange limit 2.
pub(crate) const CHAIR: ItemId = ItemId(370102);
pub(crate) const FISH: ItemId = ItemId(371101);
pub(crate) const LAVA_FISH: ItemId = ItemId(379041);
pub(crate) const POND: ItemId = ItemId(373601);
pub(crate) const LAVA_POND: ItemId = ItemId(373603);
pub(crate) const TANK: ItemId = ItemId(373602);
/// A tank with no `Fishtank.json` entry.
pub(crate) const BARE_TANK: ItemId = ItemId(373604);
pub(crate) const POND_CAPACITY: u32 = 2;
pub(crate) const TANK_CAPACITY: u32 = 3;
pub(crate) const TANK_WATER: f32 = 3.0;
pub(crate) const TANK_POSE: u32 = 201;
pub(crate) const FISH_MONSTER: MonsterId = MonsterId(28050101);
/// Two fishpond scene points of `EXTERIOR`, by local entity id.
pub(crate) const FISH_POINT: u32 = 2;
pub(crate) const OTHER_FISH_POINT: u32 = 5;
pub(crate) const POINT_CAPACITY: u32 = 3;
pub(crate) const CUSTOM_NODE: ItemId = ItemId(371201);
pub(crate) const CAT: ItemId = ItemId(369101);
pub(crate) const FIELD: ItemId = ItemId(372501);
/// A group furniture piece whose config puts group 420010001 in `EXTERIOR` with one `UNIT`.
/// The racing piece: `RACING_GROUP` in `EXTERIOR`, record type racing.
pub(crate) const GROUP_PIECE: ItemId = ItemId(376101);
pub(crate) const RACING_GROUP: GroupId = GroupId(420010001);
pub(crate) const UNIT: ItemId = ItemId(376102);
pub(crate) const GROUP_RADIUS: f32 = 10.0;
pub(crate) const GROUP_HEIGHT: f32 = 3.0;
/// A stake piece whose config puts `STAKE_GROUP` in `EXTERIOR`; its row's record type is stake.
pub(crate) const STAKE_PIECE: ItemId = ItemId(376161);
pub(crate) const STAKE_GROUP: GroupId = GroupId(420070001);
/// The balloon range's piece: `BALLOON_GROUP` in `EXTERIOR`, record type balloon.
pub(crate) const BALLOON_PIECE: ItemId = ItemId(376151);
pub(crate) const BALLOON_GROUP: GroupId = GroupId(420020001);
/// The seek piece: `SEEK_GROUP` in `EXTERIOR`, record type seek.
pub(crate) const SEEK_PIECE: ItemId = ItemId(376171);
pub(crate) const SEEK_GROUP: GroupId = GroupId(420080001);
/// `CONST_VALUE_HOME_FURNITURE_GROUP_RECORD_NUM_LIMIT` here; 20 in 7.2.
pub(crate) const RECORD_LIMIT: usize = 3;
pub(crate) const FRAME: ItemId = ItemId(373001);
/// Custom base furniture on `POT_GADGET`: slot `Base` takes a base, `Flower1` a flower.
pub(crate) const POT: ItemId = ItemId(373701);
pub(crate) const POT_GADGET: GadgetId = GadgetId(77215027);
/// The `Base` slot's default part, which uses no item.
pub(crate) const BASE_PLAIN: ItemId = ItemId(373702);
/// A custom gadget part whose own `Top` slot takes a flower.
pub(crate) const BASE_SHELF: ItemId = ItemId(373703);
pub(crate) const FLOWER: ItemId = ItemId(373801);
/// A pass part of the `Flower1` slot: owning one is enough.
pub(crate) const KEY_PART: ItemId = ItemId(10092);
pub(crate) const SEED: ItemId = ItemId(130001);
pub(crate) const SPROUT: GadgetId = GadgetId(77215019);
/// `SEED`'s tree crop: bundle `TREE_BUNDLE`, fruit points 0 and 2 of gather `TREE_GATHER`.
pub(crate) const TREE_GATHER: u32 = 7001;
pub(crate) const TREE_BUNDLE: u32 = 150001;
pub(crate) const TREE_BASE: GadgetId = GadgetId(77305001);
pub(crate) const FRUIT: GadgetId = GadgetId(77304001);
/// `SEED`'s single gadget crop.
pub(crate) const CROP_GATHER: u32 = 7002;
pub(crate) const CROP: GadgetId = GadgetId(77304002);
pub(crate) const SPROUT_SECS: u32 = 86_400;
pub(crate) const GROW_SECS: u32 = 252_000;
/// Special type `ChangeBgmFurniture`: a scene holding one may change its music.
pub(crate) const MUSIC_BOX: ItemId = ItemId(373336);
/// Special type `ServerGadget`, its row naming `SERVER_GADGET`, as 7.2's only row.
pub(crate) const SERVER_PIECE: ItemId = ItemId(371118);
pub(crate) const SERVER_GADGET: GadgetId = GadgetId(77309001);
/// Special type `ServerGadget` with no server gadget row.
pub(crate) const BARE_SERVER_PIECE: ItemId = ItemId(371119);
/// Unlocked for everyone by its row.
pub(crate) const DEFAULT_BGM: u32 = 105;
pub(crate) const LOCKED_BGM: u32 = 101;
/// Default unlocked, but its row allows it only in the exterior or only in a room.
pub(crate) const EXTERIOR_ONLY_BGM: u32 = 201;
pub(crate) const ROOM_ONLY_BGM: u32 = 202;
pub(crate) const COMPANION: AvatarId = AvatarId(10000047);
/// `COMPANION`'s furniture, special type `NPC`, which nobody owns as an item.
pub(crate) const COMPANION_FURNITURE: ItemId = ItemId(368101);
pub(crate) const SECOND_COMPANION: AvatarId = AvatarId(10000048);
/// Both companions have a summon row on this suite; `COMPANION` has one on the other too.
pub(crate) const SUMMON_SUITE: u32 = 31;
pub(crate) const OTHER_SUMMON_SUITE: u32 = 33;
pub(crate) const SUMMON_EVENT: u32 = 5;
pub(crate) const SECOND_SUMMON_EVENT: u32 = 7;
pub(crate) const OTHER_SUMMON_EVENT: u32 = 1011;
pub(crate) const SUMMON_SECS: u32 = 300;
/// A Monday 00:00 UTC.
pub(crate) const MONDAY: UnixMillis = UnixMillis(1_700_438_400_000);

fn level(level: u32, exp: u32, comfort_limit: u32, outdoor: u32) -> HomeLevelRow {
    HomeLevelRow {
        level,
        exp,
        comfort_point_limit: comfort_limit,
        deploy_npc_count: level,
        djinn_gadget_id: GadgetId(77015000 + level),
        limit_shop_goods_count: 3,
        outdoor_unlock_block_count: outdoor,
        ..HomeLevelRow::default()
    }
}

fn area(
    scene: SceneId,
    area_id: u32,
    max_comfort: u32,
    high_load_limit: u32,
) -> HomeAreaComfortRow {
    HomeAreaComfortRow {
        scene_id: scene,
        area_id,
        max_comfort,
        high_load_limit,
    }
}

/// A group piece keeping `record_type`'s record.
fn group_row(id: ItemId, record_type: &str) -> HomeFurnitureRow {
    HomeFurnitureRow {
        special_furniture_type: "GroupFurnitrue".to_owned(),
        group_record_type: record_type.to_owned(),
        ..furniture_row(id, 0, 0, 0, "")
    }
}

fn furniture_row(
    id: ItemId,
    comfort: u32,
    cost: u32,
    discount: u32,
    surface: &str,
) -> HomeFurnitureRow {
    HomeFurnitureRow {
        id,
        comfort,
        cost,
        discount_cost: discount,
        surface_type: surface.to_owned(),
        ..HomeFurnitureRow::default()
    }
}

fn goods(goods_id: u32, pool_id: u32, weight: u32, buy_limit: u32) -> HomeLimitShopRow {
    HomeLimitShopRow {
        goods_id,
        item_id: ItemId(goods_id * 10),
        pool_id,
        weight,
        buy_limit,
        cost_items: vec![ItemCount {
            item: ItemId(204),
            count: 100,
        }],
        cond: Vec::new(),
    }
}

fn default_piece(id: ItemId) -> DefaultFurniture {
    DefaultFurniture {
        furniture_id: id,
        parent_furniture_index: 1,
        ..DefaultFurniture::default()
    }
}

/// The main house is also a deployed piece of block 1, as in the 7.2 default saves.
fn exterior_save() -> DefaultArrangement {
    let block = |block_id: u32| DefaultBlock {
        block_id,
        weekend_djinn_info_list: vec![DefaultDjinn {
            pos: Vec3::new(block_id as f32, 0.0, 0.0),
            rot: Vec3::default(),
        }],
        ..DefaultBlock::default()
    };
    let mut first = block(1);
    first.deploy_furniture_list = vec![default_piece(MAIN_HOUSE)];
    DefaultArrangement {
        block_arrangement_info_list: vec![first, block(2)],
        born_pos: Vec3::new(798.0, 319.0, 108.0),
        is_set_born_pos: true,
        main_house: default_piece(MAIN_HOUSE),
        tmp_version: 2,
        ..DefaultArrangement::default()
    }
}

fn room_save() -> DefaultArrangement {
    DefaultArrangement {
        block_arrangement_info_list: vec![DefaultBlock {
            block_id: 1,
            persistent_furniture_list: vec![default_piece(FLOOR), default_piece(WALL)],
            ..DefaultBlock::default()
        }],
        is_set_born_pos: true,
        born_pos: Vec3::new(-12.0, 0.0, 11.0),
        door_list: vec![default_piece(DOOR)],
        stair_list: vec![default_piece(STAIR)],
        tmp_version: 1,
        ..DefaultArrangement::default()
    }
}

pub(crate) fn tables() -> HomeTables {
    let module = |id: u32, world_scene: SceneId| HomeModuleRow {
        id,
        world_scene_id: world_scene,
        default_room_scene_id: ROOM,
        optional_room_scene_id_vec: vec![ROOM, OTHER_ROOM],
        is_free: id == 1,
    };
    let mut quest_goods = goods(202, 2, 1, 1);
    quest_goods.cond = vec![LimitShopCond {
        condition: "HOMEWORLD_LIMIT_SHOP_COND_TYPE_QUEST_FINISH".to_owned(),
        condition_param: vec![7000],
    }];
    let plant = HomePlantRow {
        seed_id: SEED,
        field_id: FIELD,
        sprout_gadget_id: SPROUT,
        sprout_secs: SPROUT_SECS,
        grow_secs: GROW_SECS,
        gather_ids: vec![2023],
        home_gathers: vec![
            HomeGather {
                home_gather_id: TREE_GATHER,
                weight: 20,
                bundle_id: TREE_BUNDLE,
            },
            HomeGather {
                home_gather_id: CROP_GATHER,
                weight: 10,
                bundle_id: 0,
            },
        ],
    };

    HomeTables {
        modules: Table::from_rows(
            "modules",
            vec![module(1, EXTERIOR), module(2, SECOND_EXTERIOR)],
        )
        .unwrap(),
        levels: Table::from_rows(
            "levels",
            vec![
                level(1, 300, 1_000, 1),
                level(2, 600, 3_000, 2),
                level(3, 0, 999_999, 4),
            ],
        )
        .unwrap(),
        area_comforts: Table::from_rows(
            "areas",
            vec![
                area(EXTERIOR, 1, 1_000, 10_000),
                area(EXTERIOR, 2, 1_000, 10_000),
                area(SECOND_EXTERIOR, 1, 1_000, 10_000),
                area(SECOND_EXTERIOR, 2, 1_000, 10_000),
                area(ROOM, 1, 300, 1_100),
                area(OTHER_ROOM, 1, 300, 1_100),
            ],
        )
        .unwrap(),
        furniture: Table::from_rows(
            "furniture",
            vec![
                furniture_row(FLOOR, 10, 0, 0, "Floor"),
                furniture_row(WALL, 20, 0, 0, "Wall"),
                furniture_row(ItemId(360103), 10, 0, 0, "Floor"),
                furniture_row(DOOR, 50, 0, 0, "Door"),
                furniture_row(STAIR, 60, 0, 0, "Stair"),
                furniture_row(TABLE, 100, 500, 300, ""),
                HomeFurnitureRow {
                    arrange_limit: 2,
                    ..furniture_row(CHAIR, 200, 400, 400, "")
                },
                HomeFurnitureRow {
                    room_scene_id: ROOM,
                    ..furniture_row(MAIN_HOUSE, 0, 0, 0, "Apartment")
                },
                HomeFurnitureRow {
                    room_scene_id: OTHER_ROOM,
                    ..furniture_row(OTHER_HOUSE, 0, 0, 0, "Apartment")
                },
                HomeFurnitureRow {
                    special_furniture_type: "Fish".to_owned(),
                    ..furniture_row(FISH, 0, 0, 0, "")
                },
                HomeFurnitureRow {
                    special_furniture_type: "CustomNodeFurnitrue".to_owned(),
                    ..furniture_row(CUSTOM_NODE, 0, 0, 0, "")
                },
                special_row(LAVA_FISH, "LavaFish"),
                special_row(POND, "Fishpond"),
                special_row(LAVA_POND, "LavaFishpond"),
                special_row(TANK, "Fishtank"),
                special_row(BARE_TANK, "Fishtank"),
                furniture_row(CAT, 30, 0, 0, "Animal"),
                furniture_row(FIELD, 0, 0, 0, ""),
                furniture_row(ItemId(376102), 5, 0, 0, ""),
                group_row(GROUP_PIECE, "GROUP_RECORD_TYPE_RACING"),
                group_row(STAKE_PIECE, "GROUP_RECORD_TYPE_STAKE"),
                group_row(BALLOON_PIECE, "GROUP_RECORD_TYPE_BALLOON"),
                group_row(SEEK_PIECE, "GROUP_RECORD_TYPE_SEEK"),
                furniture_row(ItemId(360101), 0, 0, 0, ""),
                HomeFurnitureRow {
                    special_furniture_type: "NPC".to_owned(),
                    ..furniture_row(COMPANION_FURNITURE, 0, 0, 0, "")
                },
                HomeFurnitureRow {
                    special_furniture_type: "CoopPictureFrame".to_owned(),
                    ..furniture_row(FRAME, 0, 0, 0, "")
                },
                HomeFurnitureRow {
                    special_furniture_type: "CustomBaseFurnitrue".to_owned(),
                    furniture_gadget_ids: vec![POT_GADGET, GadgetId(0)],
                    ..furniture_row(POT, 30, 0, 0, "")
                },
                special_row(MUSIC_BOX, "ChangeBgmFurniture"),
                special_row(SERVER_PIECE, "ServerGadget"),
                special_row(BARE_SERVER_PIECE, "ServerGadget"),
            ],
        )
        .unwrap(),
        npcs: Table::from_rows(
            "npcs",
            vec![
                HomeNpcRow {
                    avatar_id: COMPANION,
                    furniture_id: COMPANION_FURNITURE,
                    npc_id: NpcId(9047),
                    ..HomeNpcRow::default()
                },
                HomeNpcRow {
                    avatar_id: SECOND_COMPANION,
                    furniture_id: ItemId(368102),
                    npc_id: NpcId(9048),
                    ..HomeNpcRow::default()
                },
            ],
        )
        .unwrap(),
        animals: Table::from_rows(
            "animals",
            vec![
                HomeAnimalRow {
                    furniture_id: CAT,
                    monster_id: MonsterId(28220502),
                },
                HomeAnimalRow {
                    furniture_id: FISH,
                    monster_id: FISH_MONSTER,
                },
            ],
        )
        .unwrap(),
        plants: Table::from_rows("plants", vec![plant]).unwrap(),
        farm_fields: Table::from_rows(
            "fields",
            vec![HomeFarmFieldRow {
                field_item_id: FIELD,
                field_gadget_id: GadgetId(77215014),
                slot_count: 4,
                slot_gadget_ids: vec![GadgetId(77215013); 4],
            }],
        )
        .unwrap(),
        limit_shop: Table::from_rows(
            "limit shop",
            vec![
                goods(101, 1, 1, 2),
                goods(102, 1, 1, 2),
                goods(103, 1, 1, 2),
                goods(201, 2, 1, 1),
                quest_goods,
            ],
        )
        .unwrap(),
        least_shop: MultiTable::from_rows(
            "least shop",
            vec![
                HomeLeastShopRow {
                    level: 1,
                    pool_id: 1,
                    count: 2,
                },
                HomeLeastShopRow {
                    level: 1,
                    pool_id: 2,
                    count: 1,
                },
            ],
        ),
        default_saves: HashMap::from([
            (EXTERIOR, exterior_save()),
            (SECOND_EXTERIOR, exterior_save()),
            (ROOM, room_save()),
            (OTHER_ROOM, room_save()),
        ]),
        custom_slots: custom_slots(),
        custom_configs: custom_configs(),
        furniture_groups: HashMap::from([
            (GROUP_PIECE, group_config()),
            (STAKE_PIECE, named_config(STAKE_GROUP)),
            (BALLOON_PIECE, named_config(BALLOON_GROUP)),
            (SEEK_PIECE, named_config(SEEK_GROUP)),
        ]),
        raise_fish: vec![
            raise_fish("Fishpond", "Fish"),
            raise_fish("Fishtank", "Fish"),
            raise_fish("LavaFishpond", "LavaFish"),
        ],
        fishponds: HashMap::from([
            (POND, capacity(POND_CAPACITY)),
            (LAVA_POND, capacity(POND_CAPACITY)),
        ]),
        fishtanks: HashMap::from([(TANK, tank())]),
        bgms: Table::from_rows("bgms", bgms()).unwrap(),
        events: Table::from_rows("events", events()).unwrap(),
        server_gadgets: Table::from_rows(
            "server gadgets",
            vec![HomeServerGadgetRow {
                furniture_id: SERVER_PIECE,
                server_gadget_id: SERVER_GADGET,
            }],
        )
        .unwrap(),
        ..HomeTables::default()
    }
}

/// Three summon rows and a reward row on the summon suite, which must never start.
fn events() -> Vec<HomeEventRow> {
    let summon = |event_id, avatar_id, suite_id| HomeEventRow {
        event_id,
        event_type: HomeEventType::Summon,
        avatar_id,
        suite_id,
        duration_secs: SUMMON_SECS,
        ..HomeEventRow::default()
    };
    let reward = HomeEventRow {
        event_id: 1,
        event_type: HomeEventType::Reward,
        avatar_id: COMPANION,
        suite_id: SUMMON_SUITE,
        order: 1,
        ..HomeEventRow::default()
    };

    vec![
        reward,
        summon(SUMMON_EVENT, COMPANION, SUMMON_SUITE),
        summon(SECOND_SUMMON_EVENT, SECOND_COMPANION, SUMMON_SUITE),
        summon(OTHER_SUMMON_EVENT, COMPANION, OTHER_SUMMON_SUITE),
    ]
}

fn bgms() -> Vec<HomeBgmRow> {
    let exterior_only = HomeBgmRow {
        is_room_scene_usable: false,
        ..bgm(EXTERIOR_ONLY_BGM, true)
    };
    let room_only = HomeBgmRow {
        is_world_scene_usable: false,
        ..bgm(ROOM_ONLY_BGM, true)
    };

    vec![
        bgm(DEFAULT_BGM, true),
        bgm(LOCKED_BGM, false),
        exterior_only,
        room_only,
    ]
}

fn bgm(bgm_id: u32, is_default_unlock: bool) -> HomeBgmRow {
    HomeBgmRow {
        bgm_id,
        is_default_unlock,
        is_room_scene_usable: true,
        is_world_scene_usable: true,
    }
}

fn special_row(id: ItemId, special: &str) -> HomeFurnitureRow {
    HomeFurnitureRow {
        special_furniture_type: special.to_owned(),
        ..furniture_row(id, 0, 0, 0, "")
    }
}

fn raise_fish(pond: &str, fish: &str) -> RaiseFishRow {
    RaiseFishRow {
        pond_type: pond.to_owned(),
        fish_types: vec![fish.to_owned()],
    }
}

fn capacity(max_fish_count: u32) -> FishpondConfig {
    FishpondConfig {
        max_fish_count,
        ..FishpondConfig::default()
    }
}

/// Three levels of one born point each, the lowest first.
pub(crate) fn tank() -> FishtankConfig {
    let point = |y, yaw| HomeCommonPos {
        position: Vec3::new(0.0, y, 1.5),
        rotation: Vec3::new(0.0, yaw, 0.0),
    };
    FishtankConfig {
        max_fish_count: TANK_CAPACITY,
        water_height: TANK_WATER,
        fish_scale: 0.8,
        initial_pose: TANK_POSE,
        fish_born_pos_map: BTreeMap::from([
            (1, vec![point(0.5, 0.0)]),
            (2, vec![point(1.25, 180.0)]),
            (3, vec![point(2.0, 0.0)]),
        ]),
    }
}

/// `EXTERIOR`'s two fishpond scene points.
fn fish_points() -> HashMap<(SceneId, u32), FishpondPoint> {
    let point = FishpondPoint {
        max_fish_count: POINT_CAPACITY,
        fish_born_pos_list: Vec::new(),
    };
    HashMap::from([
        ((EXTERIOR, FISH_POINT), point.clone()),
        ((EXTERIOR, OTHER_FISH_POINT), point),
    ])
}

fn group_config() -> HomeGroupConfig {
    HomeGroupConfig {
        radius: Some(GROUP_RADIUS),
        height: Some(GROUP_HEIGHT),
        scene_groups: BTreeMap::from([(EXTERIOR, RACING_GROUP)]),
        units: BTreeMap::from([(UNIT, 1001)]),
    }
}

/// A group piece that only names `group` in `EXTERIOR`.
fn named_config(group: GroupId) -> HomeGroupConfig {
    HomeGroupConfig {
        scene_groups: BTreeMap::from([(EXTERIOR, group)]),
        ..HomeGroupConfig::default()
    }
}

fn custom_slots() -> Table<CustomSlotRow> {
    let slot = |slot_id, optional: &[ItemId]| CustomSlotRow {
        slot_id,
        optional_parts: optional.iter().map(|part| part.0).collect(),
        ..CustomSlotRow::default()
    };
    let rows = vec![
        CustomSlotRow {
            default_parts: vec![BASE_PLAIN.0],
            is_necessary: true,
            ..slot(1000, &[BASE_PLAIN, BASE_SHELF])
        },
        CustomSlotRow {
            pass_parts: vec![KEY_PART.0],
            ..slot(1, &[FLOWER, KEY_PART])
        },
        slot(2, &[FLOWER]),
    ];
    Table::from_rows("custom slots", rows).unwrap()
}

fn custom_configs() -> Table<CustomConfigRow> {
    let config = |item: ItemId, gadget| CustomConfigRow {
        config_id: item.0,
        gadget_id: GadgetId(gadget),
        item_id: item,
    };
    let rows = vec![
        config(BASE_PLAIN, 77215028),
        config(BASE_SHELF, 70290175),
        config(FLOWER, 77215030),
        config(KEY_PART, 77215031),
    ];
    Table::from_rows("custom configs", rows).unwrap()
}

/// The pot and shelf custom gadgets with their slots, and plain gadgets for the other parts.
pub(crate) fn custom_gadgets() -> GadgetTables {
    let gadget = |id, kind: &str, json_name: &str| GadgetRow {
        id: GadgetId(id),
        gadget_type: kind.to_owned(),
        json_name: json_name.to_owned(),
        ..GadgetRow::default()
    };
    let rows = vec![
        gadget(POT_GADGET.0, "CustomGadget", "Pot"),
        gadget(70290175, "CustomGadget", "Shelf"),
        gadget(77215028, "Gadget", "Base"),
        gadget(77215030, "Gadget", "Flower"),
        gadget(77215031, "Gadget", "Key"),
    ];
    let configs = GadgetConfigs::default()
        .with_custom_slots("Pot", &[("Base", 1000), ("Flower1", 1)])
        .with_custom_slots("Shelf", &[("Top", 2)]);

    GadgetTables {
        gadgets: Table::from_rows("gadgets", rows).unwrap(),
        configs,
        ..GadgetTables::default()
    }
}

pub(crate) fn const_values() -> ConstValues {
    let row = |name: &str, values: &[&str]| ConstValueRow {
        name: name.to_owned(),
        value: values.iter().map(|value| (*value).to_owned()).collect(),
    };
    ConstValues::from_rows(
        "consts",
        vec![
            row("CONST_VALUE_HOME_CD_LIMIT", &["10", "10", "", "", "", ""]),
            row(
                "CONST_VALUE_CUSTOM_GADGET_PARTS_MAX_NUM",
                &["20", "", "", "", "", ""],
            ),
            row(
                "CONST_VALUE_HOME_FURNITURE_GROUP_RECORD_NUM_LIMIT",
                &["3", "", "", "", "", ""],
            ),
            row(
                "CONST_VALUE_HOME_WEEKEND_DJINN_PARAM",
                &["77015005", "360000", "14400", "446400", "", ""],
            ),
        ],
    )
    .unwrap()
}

pub(crate) fn scene_tables() -> SceneTables {
    let scene = |id, scene_type| SceneRow {
        id,
        scene_type,
        ..SceneRow::default()
    };
    let rows = vec![
        scene(EXTERIOR, SceneType::HomeWorld),
        scene(SECOND_EXTERIOR, SceneType::HomeWorld),
        scene(ROOM, SceneType::HomeRoom),
        scene(OTHER_ROOM, SceneType::HomeRoom),
    ];
    SceneTables {
        scenes: Table::from_rows("scenes", rows).unwrap(),
        fishpond_points: fish_points(),
        ..SceneTables::default()
    }
}

pub(crate) fn pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_home(tables());
    pack.set_scene(SceneTables {
        fishpond_points: fish_points(),
        ..SceneTables::default()
    });
    pack.set_item(ItemTables {
        const_values: const_values(),
        ..ItemTables::default()
    });
    pack.set_gadget(custom_gadgets());
    pack
}

/// A home world of `OWNER` with its root and this crate's resources; its scenes cannot spawn.
pub(crate) fn world() -> World {
    let mut world = World::new();
    world.insert_resource(WorldOwner {
        uid: OWNER,
        kind: WorldKind::Home,
    });
    world.insert_resource(GameData(Arc::new(pack())));
    world.insert_resource(WallClock::new(MONDAY));
    world.insert_resource(WorldRng::from_seed(7));
    world.init_resource::<Outbox>();
    world.init_resource::<SignalQueue>();
    world.init_resource::<Timers>();
    world.init_resource::<PlayerIndex>();
    world.init_resource::<GuidIndex>();
    world.init_resource::<SceneIndex>();
    crate::init_resources(&mut world);
    crate::root::spawn_root(&mut world, OWNER);
    world
}

/// The sprout, the tree, its fruit and the single crop of `SEED`, with their gather rows.
pub(crate) fn crop_gadgets() -> GadgetTables {
    let gadget = |id: GadgetId, kind: &str| GadgetRow {
        id,
        gadget_type: kind.to_owned(),
        ..GadgetRow::default()
    };
    let gather = |point_type, gadget_id, item| GatherRow {
        point_type,
        gadget_id,
        item_id: ItemId(item),
        is_forbid_guest: true,
        ..GatherRow::default()
    };
    let point = |point_type, offset_x| GatherBundlePoint {
        point_type,
        offset_x,
        ..GatherBundlePoint::default()
    };
    let gadgets = vec![
        gadget(SPROUT, "Gadget"),
        gadget(TREE_BASE, "Gadget"),
        gadget(FRUIT, "GatherObject"),
        gadget(CROP, "GatherObject"),
    ];
    let gathers = vec![
        gather(TREE_GATHER, FRUIT, 100_029),
        gather(CROP_GATHER, CROP, 100_012),
    ];
    let bundle = GatherBundleRow {
        id: TREE_BUNDLE,
        base_gadget_id: TREE_BASE,
        points: vec![
            point(TREE_GATHER, 0.0),
            point(0, 0.0),
            point(TREE_GATHER, 2.0),
        ],
    };

    GadgetTables {
        gadgets: Table::from_rows("gadgets", gadgets).unwrap(),
        gathers: Table::from_rows("gathers", gathers).unwrap(),
        gather_bundles: Table::from_rows("bundles", vec![bundle]).unwrap(),
        ..GadgetTables::default()
    }
}

/// A home world of `OWNER` built by the real plugins, so its scenes can spawn.
pub(crate) fn live_world() -> World {
    live_world_with(GadgetTables::default())
}

/// `live_world` with `gadgets` in its pack.
pub(crate) fn live_world_with(gadgets: GadgetTables) -> World {
    let mut pack = live_pack();
    pack.set_gadget(gadgets);
    live_world_from(pack)
}

/// The pack `live_world` runs on.
pub(crate) fn live_pack() -> ResourcePack {
    let mut pack = pack();
    pack.set_scene(scene_tables());
    pack.set_ability(AbilityTables::default());
    pack.set_avatar(AvatarTables::default());
    pack.set_weapon(WeaponTables::default());
    pack.set_gadget(GadgetTables::default());
    pack.set_monster(MonsterTables::default());
    pack.set_npc(NpcTables::default());
    pack.set_drops(DropTables::default());
    pack.set_dungeon(DungeonTables::default());
    pack
}

/// A home world of `OWNER` on `pack`, built by the real plugins.
pub(crate) fn live_world_from(pack: ResourcePack) -> World {
    let mut registrar = Registrar::new();
    registrar.add(crate::PLUGIN);
    let registry = Arc::new(registrar.finish().unwrap());
    let init = WorldInit {
        owner: OWNER,
        kind: WorldKind::Home,
        seed: 7,
        data: Arc::new(pack),
        now: MONDAY,
    };
    registry.new_world(&init, &|_| {}).world
}

/// Every block of every scene of `module`, as granted to an owner who entered them all.
pub(crate) fn every_block(module: &ModuleState) -> BTreeMap<SceneId, BTreeSet<u32>> {
    let blocks = |scene: &SceneArrangement| scene.blocks.keys().copied().collect();
    let scenes = module.scenes.iter();
    scenes.map(|(&id, scene)| (id, blocks(scene))).collect()
}

pub(crate) fn piece(id: ItemId, guid: u32) -> Furniture {
    Furniture {
        furniture_id: id,
        pose: Pose {
            pos: Vec3::new(1.0, 2.0, 3.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
        },
        parent: 1,
        guid,
        version: 2,
    }
}

/// Exterior block 1 with every kind of entry filled; the field, house and cat are also deployed.
pub(crate) fn sample() -> SceneArrangement {
    let block = BlockArrangement {
        block_id: 1,
        unlocked: true,
        persistent: vec![piece(FLOOR, 1)],
        deployed: vec![
            piece(TABLE, 2),
            piece(TABLE, 3),
            piece(FIELD, 7),
            piece(MAIN_HOUSE, 8),
            piece(CAT, 11),
        ],
        suites: vec![FurnitureSuite {
            suite_id: 1001,
            guid: 4,
            pos: Vec3::new(5.0, 0.0, 5.0),
            included: vec![0, 1],
            allow_summon: true,
        }],
        custom_suites: vec![CustomSuite {
            guid: 5,
            pos: Vec3::new(6.0, 0.0, 6.0),
            included: vec![1],
        }],
        groups: vec![FurnitureGroup {
            group_furniture_index: 0,
            virtual_furniture: vec![piece(ItemId(376102), 6)],
        }],
        npcs: vec![PlacedNpc {
            avatar_id: COMPANION,
            pose: Pose::default(),
            costume_id: 0,
        }],
        animals: vec![PlacedAnimal {
            furniture_id: CAT,
            pose: Pose::default(),
        }],
        fields: vec![PlacedField {
            guid: 7,
            furniture_id: FIELD,
            pose: Pose::default(),
            sub_fields: vec![Pose::default(); 4],
        }],
        weekend_djinn: vec![Pose {
            pos: Vec3::new(792.0, 316.0, 192.0),
            rot: Vec3::new(0.0, 176.0, 0.0),
        }],
        dot_patterns: vec![DotPattern {
            data: vec![1, 2, 3],
            width: 3,
            height: 1,
        }],
    };
    SceneArrangement {
        scene_id: EXTERIOR,
        blocks: BTreeMap::from([(1, block)]),
        born: Some(Pose {
            pos: Vec3::new(798.0, 319.0, 108.0),
            rot: Vec3::new(0.0, 188.0, 0.0),
        }),
        djinn_pos: Vec3::new(795.0, 319.0, 110.0),
        main_house: Some(piece(MAIN_HOUSE, 8)),
        doors: vec![piece(DOOR, 9)],
        stairs: vec![piece(STAIR, 10)],
        bgm_id: 3,
        tmp_version: 2,
        block_places: vec![Pose::default()],
    }
}

/// Delivers the pending signals and returns the `E` events among them; the rest are dropped.
pub(crate) fn drain_events<E: Event + Clone>(world: &mut World) -> Vec<E> {
    #[derive(Resource)]
    struct Seen<E: Send + Sync + 'static>(Vec<E>);

    fn record<E: Event + Clone>(world: &mut World, event: &E) {
        world.resource_mut::<Seen<E>>().0.push(event.clone());
    }

    let mut registrar = Registrar::new();
    registrar.add(Plugin {
        name: "test-events",
        api: PLUGIN_API,
        build: |r| r.on_event(record::<E>),
    });
    let registry = registrar.finish().unwrap();
    world.insert_resource(Seen::<E>(Vec::new()));
    let mut react = Schedule::default();
    settle(
        world,
        registry.routes(),
        &mut react,
        SettleLimits::default(),
    );
    world.remove_resource::<Seen<E>>().unwrap().0
}
