//! The `world-home/*` save parts, all on the home root.

use open_shen_common::proto::{CountBin, VecBin};
use open_shen_ecs::prelude::*;
use open_shen_proto::game::{HomeGroupPlayerInfo, ProfilePicture};
use open_shen_protobuf::Message;
use open_shen_resources::{HomeTables, ResourcePack};
use open_shen_types::{AvatarId, GroupId, ItemId, SceneId, UnixMillis, Vec3};
use open_shen_world_gadget::custom_tree::TreeNode;

use crate::arrangement::{
    BlockArrangement, CustomSuite, DotPattern, Furniture, FurnitureGroup, FurnitureSuite,
    PlacedAnimal, PlacedField, PlacedNpc, Pose, SceneArrangement,
};
use crate::fish::{HomeFish, Pond};
use crate::frames::{CustomFurniture, HomeCustomFurniture, HomePictureFrames};
use crate::module::{HomeModules, ModuleState};
use crate::plant::{Field, HomeFields, SubField, sown_gathers};
use crate::proto::home_group_record_bin::Detail;
use crate::proto::{
    HomeAnimalBin, HomeBalloonRecordBin, HomeBalloonRunBin, HomeBasicCompBin, HomeBlockBin,
    HomeCustomFurnitureBin, HomeCustomFurnitureCompBin, HomeCustomNodeBin, HomeCustomSuiteBin,
    HomeDjinnSpotBin, HomeDotPatternBin, HomeFieldBin, HomeFishCompBin, HomeFurnitureBin,
    HomeFurnitureGroupBin, HomeGroupPlayerBin, HomeGroupRecordBin, HomeGroupRecordCompBin,
    HomeLimitedShopCompBin, HomeModuleBin, HomeNpcBin, HomePictureFrameBin,
    HomePictureFrameCompBin, HomePlantCompBin, HomePlantFieldBin, HomePlantSubFieldBin,
    HomePondBin, HomePoseBin, HomeRacingRecordBin, HomeRacingRunBin, HomeSceneArrangementBin,
    HomeSceneCompBin, HomeScenePointFishBin, HomeSeekRecordBin, HomeSeekRoundBin, HomeSeekScoreBin,
    HomeShopPoolRecordBin, HomeStakePlayBin, HomeStakeRecordBin, HomeSuiteBin,
};
use crate::records::{
    BalloonRecord, GroupRecord, HomeGroupRecords, RacingRecord, SeekRound, SeekScore, StakePlay,
};
use crate::root::{HomeClock, HomeLevel, HomeOwnerCard};
use crate::shop::{DjinnSpot, HomeLimitedShop};

pub const BASIC: PersistEntry = PersistEntry {
    tag: "world-home/basic",
    scope: PersistScope::Home,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| {
        changed_on_root::<HomeLevel>(cx)
            || changed_on_root::<HomeOwnerCard>(cx)
            || changed_on_root::<HomeClock>(cx)
    },
    save: save_basic,
    load: load_basic,
};

pub const SCENE: PersistEntry = PersistEntry {
    tag: "world-home/scene",
    scope: PersistScope::Home,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<HomeModules>(cx),
    save: save_scene,
    load: load_scene,
};

pub const PLANT: PersistEntry = PersistEntry {
    tag: "world-home/plant",
    scope: PersistScope::Home,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<HomeFields>(cx),
    save: save_plant,
    load: load_plant,
};

pub const LIMITED_SHOP: PersistEntry = PersistEntry {
    tag: "world-home/limited-shop",
    scope: PersistScope::Home,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<HomeLimitedShop>(cx),
    save: save_shop,
    load: load_shop,
};

pub const PICTURE_FRAME: PersistEntry = PersistEntry {
    tag: "world-home/picture-frame",
    scope: PersistScope::Home,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<HomePictureFrames>(cx),
    save: save_frames,
    load: load_frames,
};

pub const FISH: PersistEntry = PersistEntry {
    tag: "world-home/fish",
    scope: PersistScope::Home,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<HomeFish>(cx),
    save: save_fish,
    load: load_fish,
};

pub const CUSTOM_FURNITURE: PersistEntry = PersistEntry {
    tag: "world-home/custom-furniture",
    scope: PersistScope::Home,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<HomeCustomFurniture>(cx),
    save: save_custom,
    load: load_custom,
};

pub const GROUP_RECORD: PersistEntry = PersistEntry {
    tag: "world-home/group-record",
    scope: PersistScope::Home,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<HomeGroupRecords>(cx),
    save: save_records,
    load: load_records,
};

pub const ENTRIES: [PersistEntry; 8] = [
    BASIC,
    SCENE,
    PLANT,
    FISH,
    LIMITED_SHOP,
    PICTURE_FRAME,
    CUSTOM_FURNITURE,
    GROUP_RECORD,
];

fn save_basic(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let root = cx.root();
    let level = root.get::<HomeLevel>().copied().unwrap_or_default();
    let card = root.get::<HomeOwnerCard>().cloned().unwrap_or_default();
    let clock = root.get::<HomeClock>().copied().unwrap_or_default();
    HomeBasicCompBin {
        level: level.level,
        exp: level.exp,
        home_time_ms: root.get::<PausableClock>().map_or(0, PausableClock::now_ms),
        total_home_time: clock.total_home_time_s,
        owner_nickname: card.nickname,
        enter_option: card.enter_option,
        ..HomeBasicCompBin::default()
    }
    .encode(out);
    Ok(())
}

fn load_basic(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let bin = HomeBasicCompBin::decode(bytes)?;
    let now = cx.world().resource::<WallClock>().now();
    let level = HomeLevel {
        level: bin.level.max(1),
        exp: bin.exp,
    };
    let card = HomeOwnerCard {
        nickname: bin.owner_nickname,
        enter_option: bin.enter_option,
    };
    let clock = HomeClock {
        total_home_time_s: bin.total_home_time,
    };
    let game = PausableClock::new(bin.home_time_ms, now);
    cx.world()
        .entity_mut(root)
        .insert((level, card, clock, game));
    Ok(())
}

fn save_scene(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let modules = cx.root().get::<HomeModules>().cloned().unwrap_or_default();
    modules_to_bin(&modules).encode(out);
    Ok(())
}

fn load_scene(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let data = cx.world().resource::<GameData>().0.clone();

    let mut modules = modules_from_bin(HomeSceneCompBin::decode(bytes)?);
    drop_unmatched_groups(data.home(), &mut modules);

    cx.world().entity_mut(root).insert(modules);
    Ok(())
}

/// A save from before 7.2's virtual pieces were read holds unit-less groups no save passes.
fn drop_unmatched_groups(tables: &HomeTables, modules: &mut HomeModules) {
    let scenes = modules
        .modules
        .values_mut()
        .flat_map(|module| module.scenes.values_mut());
    for block in scenes.flat_map(|scene| scene.blocks.values_mut()) {
        block.drop_unmatched_groups(tables);
    }
}

fn save_plant(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let fields = cx.root().get::<HomeFields>().cloned().unwrap_or_default();
    let fields = fields
        .0
        .iter()
        .map(|(&(module_id, scene, guid), field)| HomePlantFieldBin {
            module_id,
            scene_id: scene.0,
            guid,
            furniture_id: field.furniture_id.0,
            subs: field
                .subs
                .iter()
                .map(|sub| HomePlantSubFieldBin {
                    seed_id: sub.seed.map_or(0, |seed| seed.0),
                    planted_at_ms: sub.planted_at.map_or(0, |at| at.0),
                    home_gather_id: sub.home_gather_id,
                    gathers_left: sub.gathers_left.iter().copied().collect(),
                    ..HomePlantSubFieldBin::default()
                })
                .collect(),
            ..HomePlantFieldBin::default()
        })
        .collect();
    HomePlantCompBin {
        fields,
        ..HomePlantCompBin::default()
    }
    .encode(out);
    Ok(())
}

fn load_plant(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let bin = HomePlantCompBin::decode(bytes)?;
    let data = cx.world().resource::<GameData>().0.clone();
    let fields = bin
        .fields
        .into_iter()
        .map(|field| {
            let subs = field
                .subs
                .into_iter()
                .map(|sub| SubField {
                    seed: (sub.seed_id != 0).then_some(ItemId(sub.seed_id)),
                    planted_at: (sub.planted_at_ms != 0).then_some(UnixMillis(sub.planted_at_ms)),
                    home_gather_id: sub.home_gather_id,
                    gathers_left: sub.gathers_left.into_iter().collect(),
                })
                .map(|sub| refill(&data, sub))
                .collect();
            let key = (field.module_id, SceneId(field.scene_id), field.guid);
            let value = Field {
                furniture_id: ItemId(field.furniture_id),
                subs,
            };
            (key, value)
        })
        .collect();
    cx.world().entity_mut(root).insert(HomeFields(fields));
    Ok(())
}

/// A save from before `gathers_left` lists none; the crop starts whole again.
fn refill(data: &ResourcePack, mut sub: SubField) -> SubField {
    let Some(seed) = sub.seed.filter(|_| sub.gathers_left.is_empty()) else {
        return sub;
    };
    if let Some(row) = data.home().plants.get(seed) {
        sub.gathers_left = sown_gathers(data, row, sub.home_gather_id);
    }
    sub
}

fn save_shop(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let shop = cx
        .root()
        .get::<HomeLimitedShop>()
        .cloned()
        .unwrap_or_default();
    HomeLimitedShopCompBin {
        last_refresh_ms: shop.last_refresh.0,
        goods: shop
            .goods
            .iter()
            .map(|(&key, &value)| CountBin {
                key,
                value,
                ..CountBin::default()
            })
            .collect(),
        pool_records: shop
            .pool_record
            .iter()
            .map(|(&pool_id, goods)| HomeShopPoolRecordBin {
                pool_id,
                goods: goods.iter().copied().collect(),
                ..HomeShopPoolRecordBin::default()
            })
            .collect(),
        djinn: shop
            .djinn
            .iter()
            .map(|(&module_id, spot)| HomeDjinnSpotBin {
                module_id,
                scene_id: spot.scene_id.0,
                block_id: spot.block,
                index: spot.index,
                ..HomeDjinnSpotBin::default()
            })
            .collect(),
        ..HomeLimitedShopCompBin::default()
    }
    .encode(out);
    Ok(())
}

fn load_shop(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let bin = HomeLimitedShopCompBin::decode(bytes)?;
    let shop = HomeLimitedShop {
        last_refresh: UnixMillis(bin.last_refresh_ms),
        goods: bin
            .goods
            .iter()
            .map(|count| (count.key, count.value))
            .collect(),
        pool_record: bin
            .pool_records
            .into_iter()
            .map(|record| (record.pool_id, record.goods.into_iter().collect()))
            .collect(),
        djinn: bin
            .djinn
            .iter()
            .map(|spot| {
                let value = DjinnSpot {
                    scene_id: SceneId(spot.scene_id),
                    block: spot.block_id,
                    index: spot.index,
                };
                (spot.module_id, value)
            })
            .collect(),
    };
    cx.world().entity_mut(root).insert(shop);
    Ok(())
}

fn save_frames(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let frames = cx
        .root()
        .get::<HomePictureFrames>()
        .cloned()
        .unwrap_or_default();
    let frames = frames
        .0
        .iter()
        .map(
            |(&(module_id, scene, guid), &picture_id)| HomePictureFrameBin {
                module_id,
                scene_id: scene.0,
                guid,
                picture_id,
                ..HomePictureFrameBin::default()
            },
        )
        .collect();
    HomePictureFrameCompBin {
        frames,
        ..HomePictureFrameCompBin::default()
    }
    .encode(out);
    Ok(())
}

fn load_frames(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let bin = HomePictureFrameCompBin::decode(bytes)?;
    let frames = bin
        .frames
        .iter()
        .map(|frame| {
            let key = (frame.module_id, SceneId(frame.scene_id), frame.guid);
            (key, frame.picture_id)
        })
        .collect();
    cx.world()
        .entity_mut(root)
        .insert(HomePictureFrames(frames));
    Ok(())
}

fn save_fish(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let fish = cx.root().get::<HomeFish>().cloned().unwrap_or_default();
    let mut ponds = Vec::new();
    for (&module_id, module) in &fish.ponds {
        for (&guid, pond) in module {
            ponds.push(HomePondBin {
                module_id,
                scene_id: pond.scene_id.0,
                guid,
                furniture_id: pond.furniture_id.0,
                fish_ids: pond.fish.iter().map(|id| id.0).collect(),
                ..HomePondBin::default()
            });
        }
    }

    let mut points = Vec::new();
    for (&module_id, module) in &fish.points {
        for (&(scene_id, local_entity_id), fish) in module {
            points.push(HomeScenePointFishBin {
                module_id,
                scene_id: scene_id.0,
                local_entity_id,
                fish_ids: fish.iter().map(|id| id.0).collect(),
                ..HomeScenePointFishBin::default()
            });
        }
    }

    HomeFishCompBin {
        ponds,
        points,
        ..HomeFishCompBin::default()
    }
    .encode(out);

    Ok(())
}

fn load_fish(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let bin = HomeFishCompBin::decode(bytes)?;
    let mut fish = HomeFish::default();
    for pond in bin.ponds {
        let loaded = Pond {
            scene_id: SceneId(pond.scene_id),
            furniture_id: ItemId(pond.furniture_id),
            fish: pond.fish_ids.into_iter().map(ItemId).collect(),
        };
        let module = fish.ponds.entry(pond.module_id).or_default();
        module.insert(pond.guid, loaded);
    }
    for point in bin.points {
        let key = (SceneId(point.scene_id), point.local_entity_id);
        let module = fish.points.entry(point.module_id).or_default();
        module.insert(key, point.fish_ids.into_iter().map(ItemId).collect());
    }

    cx.world().entity_mut(root).insert(fish);

    Ok(())
}

fn save_custom(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let custom = cx
        .root()
        .get::<HomeCustomFurniture>()
        .cloned()
        .unwrap_or_default();
    let pieces = custom
        .0
        .iter()
        .map(|(&(module_id, guid), piece)| HomeCustomFurnitureBin {
            module_id,
            scene_id: piece.scene_id.0,
            guid,
            furniture_id: piece.furniture_id.0,
            nodes: piece.nodes.iter().map(node_to_bin).collect(),
            ..HomeCustomFurnitureBin::default()
        })
        .collect();
    HomeCustomFurnitureCompBin {
        pieces,
        ..HomeCustomFurnitureCompBin::default()
    }
    .encode(out);
    Ok(())
}

/// Parts stay empty here; `restore_home` rechecks each tree against the pack.
fn load_custom(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let bin = HomeCustomFurnitureCompBin::decode(bytes)?;
    let pieces = bin
        .pieces
        .into_iter()
        .map(|piece| {
            let custom = CustomFurniture {
                scene_id: SceneId(piece.scene_id),
                furniture_id: ItemId(piece.furniture_id),
                nodes: piece.nodes.into_iter().map(node_from_bin).collect(),
                ..CustomFurniture::default()
            };
            ((piece.module_id, piece.guid), custom)
        })
        .collect();
    cx.world()
        .entity_mut(root)
        .insert(HomeCustomFurniture(pieces));

    Ok(())
}

fn node_to_bin(node: &TreeNode) -> HomeCustomNodeBin {
    HomeCustomNodeBin {
        parent_index: node.parent_index,
        config_id: node.config_id,
        slot_identifier: node.slot.clone(),
        ..HomeCustomNodeBin::default()
    }
}

fn node_from_bin(node: HomeCustomNodeBin) -> TreeNode {
    TreeNode {
        parent_index: node.parent_index,
        config_id: node.config_id,
        slot: node.slot_identifier,
    }
}

fn modules_to_bin(modules: &HomeModules) -> HomeSceneCompBin {
    let modules_bin = modules
        .modules
        .values()
        .map(|module| HomeModuleBin {
            module_id: module.module_id,
            room_scene_id: module.room_scene.0,
            exterior_scene_id: module.exterior.0,
            scenes: module.scenes.values().map(scene_to_bin).collect(),
            ..HomeModuleBin::default()
        })
        .collect();
    HomeSceneCompBin {
        cur_module_id: modules.current.unwrap_or(0),
        modules: modules_bin,
        ..HomeSceneCompBin::default()
    }
}

fn modules_from_bin(bin: HomeSceneCompBin) -> HomeModules {
    let mut modules = HomeModules {
        current: (bin.cur_module_id != 0).then_some(bin.cur_module_id),
        ..HomeModules::default()
    };
    for module in bin.modules {
        let scenes = module
            .scenes
            .into_iter()
            .map(scene_from_bin)
            .map(|scene| (scene.scene_id, scene))
            .collect();
        let state = ModuleState {
            module_id: module.module_id,
            exterior: SceneId(module.exterior_scene_id),
            room_scene: SceneId(module.room_scene_id),
            scenes,
        };
        modules.modules.insert(module.module_id, state);
    }
    modules
}

fn scene_to_bin(scene: &SceneArrangement) -> HomeSceneArrangementBin {
    let born = scene.born.unwrap_or_default();
    HomeSceneArrangementBin {
        scene_id: scene.scene_id.0,
        blocks: scene.blocks.values().map(block_to_bin).collect(),
        is_set_born_pos: scene.born.is_some(),
        born_pos: Some(born.pos.into()),
        born_rot: Some(born.rot.into()),
        djinn_pos: Some(scene.djinn_pos.into()),
        main_house: scene.main_house.as_ref().map(furniture_to_bin),
        doors: scene.doors.iter().map(furniture_to_bin).collect(),
        stairs: scene.stairs.iter().map(furniture_to_bin).collect(),
        bgm_id: scene.bgm_id,
        tmp_version: scene.tmp_version,
        block_places: scene.block_places.iter().map(pose_to_bin).collect(),
        ..HomeSceneArrangementBin::default()
    }
}

fn scene_from_bin(bin: HomeSceneArrangementBin) -> SceneArrangement {
    let born = bin.is_set_born_pos.then(|| Pose {
        pos: vec3(bin.born_pos),
        rot: vec3(bin.born_rot),
    });
    SceneArrangement {
        scene_id: SceneId(bin.scene_id),
        blocks: bin
            .blocks
            .into_iter()
            .map(block_from_bin)
            .map(|block| (block.block_id, block))
            .collect(),
        born,
        djinn_pos: vec3(bin.djinn_pos),
        main_house: bin.main_house.map(furniture_from_bin),
        doors: bin.doors.into_iter().map(furniture_from_bin).collect(),
        stairs: bin.stairs.into_iter().map(furniture_from_bin).collect(),
        bgm_id: bin.bgm_id,
        tmp_version: bin.tmp_version,
        block_places: bin.block_places.into_iter().map(pose_from_bin).collect(),
    }
}

fn block_to_bin(block: &BlockArrangement) -> HomeBlockBin {
    HomeBlockBin {
        block_id: block.block_id,
        is_unlocked: block.unlocked,
        persistent: block.persistent.iter().map(furniture_to_bin).collect(),
        deployed: block.deployed.iter().map(furniture_to_bin).collect(),
        suites: block
            .suites
            .iter()
            .map(|suite| HomeSuiteBin {
                suite_id: suite.suite_id,
                guid: suite.guid,
                pos: Some(suite.pos.into()),
                included_furniture_index: suite.included.clone(),
                is_allow_summon: suite.allow_summon,
                ..HomeSuiteBin::default()
            })
            .collect(),
        custom_suites: block
            .custom_suites
            .iter()
            .map(|suite| HomeCustomSuiteBin {
                guid: suite.guid,
                pos: Some(suite.pos.into()),
                included_furniture_index: suite.included.clone(),
                ..HomeCustomSuiteBin::default()
            })
            .collect(),
        groups: block
            .groups
            .iter()
            .map(|group| HomeFurnitureGroupBin {
                group_furniture_index: group.group_furniture_index,
                virtual_furniture: group
                    .virtual_furniture
                    .iter()
                    .map(furniture_to_bin)
                    .collect(),
                ..HomeFurnitureGroupBin::default()
            })
            .collect(),
        npcs: block
            .npcs
            .iter()
            .map(|npc| HomeNpcBin {
                avatar_id: npc.avatar_id.0,
                pos: Some(npc.pose.pos.into()),
                rot: Some(npc.pose.rot.into()),
                costume_id: npc.costume_id,
                ..HomeNpcBin::default()
            })
            .collect(),
        animals: block
            .animals
            .iter()
            .map(|animal| HomeAnimalBin {
                furniture_id: animal.furniture_id.0,
                pos: Some(animal.pose.pos.into()),
                rot: Some(animal.pose.rot.into()),
                ..HomeAnimalBin::default()
            })
            .collect(),
        fields: block
            .fields
            .iter()
            .map(|field| HomeFieldBin {
                guid: field.guid,
                furniture_id: field.furniture_id.0,
                pos: Some(field.pose.pos.into()),
                rot: Some(field.pose.rot.into()),
                sub_fields: field.sub_fields.iter().map(pose_to_bin).collect(),
                ..HomeFieldBin::default()
            })
            .collect(),
        weekend_djinn: block.weekend_djinn.iter().map(pose_to_bin).collect(),
        dot_patterns: block
            .dot_patterns
            .iter()
            .map(|pattern| HomeDotPatternBin {
                data: pattern.data.clone(),
                width: pattern.width,
                height: pattern.height,
                ..HomeDotPatternBin::default()
            })
            .collect(),
        ..HomeBlockBin::default()
    }
}

fn block_from_bin(bin: HomeBlockBin) -> BlockArrangement {
    BlockArrangement {
        block_id: bin.block_id,
        unlocked: bin.is_unlocked,
        persistent: bin.persistent.into_iter().map(furniture_from_bin).collect(),
        deployed: bin.deployed.into_iter().map(furniture_from_bin).collect(),
        suites: bin
            .suites
            .into_iter()
            .map(|suite| FurnitureSuite {
                suite_id: suite.suite_id,
                guid: suite.guid,
                pos: vec3(suite.pos),
                included: suite.included_furniture_index,
                allow_summon: suite.is_allow_summon,
            })
            .collect(),
        custom_suites: bin
            .custom_suites
            .into_iter()
            .map(|suite| CustomSuite {
                guid: suite.guid,
                pos: vec3(suite.pos),
                included: suite.included_furniture_index,
            })
            .collect(),
        groups: bin
            .groups
            .into_iter()
            .map(|group| FurnitureGroup {
                group_furniture_index: group.group_furniture_index,
                virtual_furniture: group
                    .virtual_furniture
                    .into_iter()
                    .map(furniture_from_bin)
                    .collect(),
            })
            .collect(),
        npcs: bin
            .npcs
            .into_iter()
            .map(|npc| PlacedNpc {
                avatar_id: AvatarId(npc.avatar_id),
                pose: pose(npc.pos, npc.rot),
                costume_id: npc.costume_id,
            })
            .collect(),
        animals: bin
            .animals
            .into_iter()
            .map(|animal| PlacedAnimal {
                furniture_id: ItemId(animal.furniture_id),
                pose: pose(animal.pos, animal.rot),
            })
            .collect(),
        fields: bin
            .fields
            .into_iter()
            .map(|field| PlacedField {
                guid: field.guid,
                furniture_id: ItemId(field.furniture_id),
                pose: pose(field.pos, field.rot),
                sub_fields: field.sub_fields.into_iter().map(pose_from_bin).collect(),
            })
            .collect(),
        weekend_djinn: bin.weekend_djinn.into_iter().map(pose_from_bin).collect(),
        dot_patterns: bin
            .dot_patterns
            .into_iter()
            .map(|pattern| DotPattern {
                data: pattern.data,
                width: pattern.width,
                height: pattern.height,
            })
            .collect(),
    }
}

fn furniture_to_bin(furniture: &Furniture) -> HomeFurnitureBin {
    HomeFurnitureBin {
        furniture_id: furniture.furniture_id.0,
        pos: Some(furniture.pose.pos.into()),
        rot: Some(furniture.pose.rot.into()),
        parent_furniture_index: furniture.parent,
        guid: furniture.guid,
        version: furniture.version,
        ..HomeFurnitureBin::default()
    }
}

fn furniture_from_bin(bin: HomeFurnitureBin) -> Furniture {
    Furniture {
        furniture_id: ItemId(bin.furniture_id),
        pose: pose(bin.pos, bin.rot),
        parent: bin.parent_furniture_index,
        guid: bin.guid,
        version: bin.version,
    }
}

fn pose_to_bin(pose: &Pose) -> HomePoseBin {
    HomePoseBin {
        pos: Some(pose.pos.into()),
        rot: Some(pose.rot.into()),
        ..HomePoseBin::default()
    }
}

fn pose_from_bin(bin: HomePoseBin) -> Pose {
    pose(bin.pos, bin.rot)
}

fn pose(pos: Option<VecBin>, rot: Option<VecBin>) -> Pose {
    Pose {
        pos: vec3(pos),
        rot: vec3(rot),
    }
}

fn vec3(bin: Option<VecBin>) -> Vec3 {
    bin.map(Vec3::from).unwrap_or_default()
}

fn save_records(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let records = cx
        .root()
        .get::<HomeGroupRecords>()
        .cloned()
        .unwrap_or_default();
    let records = records
        .0
        .iter()
        .map(|(group, record)| HomeGroupRecordBin {
            group_id: group.0,
            detail: Some(record_to_bin(record)),
            ..HomeGroupRecordBin::default()
        })
        .collect();
    HomeGroupRecordCompBin {
        records,
        ..HomeGroupRecordCompBin::default()
    }
    .encode(out);
    Ok(())
}

/// A record saved without its kind is dropped.
fn load_records(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let bin = HomeGroupRecordCompBin::decode(bytes)?;
    let records = bin
        .records
        .into_iter()
        .filter_map(|record| Some((GroupId(record.group_id), record_from_bin(record.detail?))))
        .collect();
    cx.world()
        .entity_mut(root)
        .insert(HomeGroupRecords(records));
    Ok(())
}

fn record_to_bin(record: &GroupRecord) -> Detail {
    match record {
        GroupRecord::Racing(runs) => Detail::Racing(HomeRacingRecordBin {
            runs: runs.iter().map(racing_run_to_bin).collect(),
            ..HomeRacingRecordBin::default()
        }),
        GroupRecord::Balloon(runs) => Detail::Balloon(HomeBalloonRecordBin {
            runs: runs.iter().map(balloon_run_to_bin).collect(),
            ..HomeBalloonRecordBin::default()
        }),
        GroupRecord::Stake(plays) => Detail::Stake(HomeStakeRecordBin {
            plays: plays.iter().map(stake_play_to_bin).collect(),
            ..HomeStakeRecordBin::default()
        }),
        GroupRecord::Seek(rounds) => Detail::Seek(HomeSeekRecordBin {
            rounds: rounds.iter().map(seek_round_to_bin).collect(),
            ..HomeSeekRecordBin::default()
        }),
    }
}

fn record_from_bin(detail: Detail) -> GroupRecord {
    match detail {
        Detail::Racing(racing) => {
            GroupRecord::Racing(racing.runs.into_iter().map(racing_run_from_bin).collect())
        }
        Detail::Balloon(balloon) => {
            GroupRecord::Balloon(balloon.runs.into_iter().map(balloon_run_from_bin).collect())
        }
        Detail::Stake(stake) => {
            GroupRecord::Stake(stake.plays.into_iter().map(stake_play_from_bin).collect())
        }
        Detail::Seek(seek) => {
            GroupRecord::Seek(seek.rounds.into_iter().map(seek_round_from_bin).collect())
        }
    }
}

fn racing_run_to_bin(run: &RacingRecord) -> HomeRacingRunBin {
    HomeRacingRunBin {
        player: Some(player_to_bin(&run.player)),
        timestamp_s: run.timestamp_s,
        use_time_s: run.use_time_s,
        ..HomeRacingRunBin::default()
    }
}

fn racing_run_from_bin(bin: HomeRacingRunBin) -> RacingRecord {
    RacingRecord {
        player: player_from_bin(bin.player.unwrap_or_default()),
        timestamp_s: bin.timestamp_s,
        use_time_s: bin.use_time_s,
    }
}

fn balloon_run_to_bin(run: &BalloonRecord) -> HomeBalloonRunBin {
    HomeBalloonRunBin {
        player: Some(player_to_bin(&run.player)),
        score: run.score,
        timestamp_s: run.timestamp_s,
        hit_count: run.hit_count,
        ..HomeBalloonRunBin::default()
    }
}

fn balloon_run_from_bin(bin: HomeBalloonRunBin) -> BalloonRecord {
    BalloonRecord {
        player: player_from_bin(bin.player.unwrap_or_default()),
        score: bin.score,
        timestamp_s: bin.timestamp_s,
        hit_count: bin.hit_count,
    }
}

fn seek_round_to_bin(round: &SeekRound) -> HomeSeekRoundBin {
    let score = |score: &SeekScore| HomeSeekScoreBin {
        player: Some(player_to_bin(&score.player)),
        score: score.score,
        ..HomeSeekScoreBin::default()
    };
    HomeSeekRoundBin {
        timestamp_s: round.timestamp_s,
        scores: round.scores.iter().map(score).collect(),
        ..HomeSeekRoundBin::default()
    }
}

fn seek_round_from_bin(bin: HomeSeekRoundBin) -> SeekRound {
    let score = |score: HomeSeekScoreBin| SeekScore {
        player: player_from_bin(score.player.unwrap_or_default()),
        score: score.score,
    };
    SeekRound {
        timestamp_s: bin.timestamp_s,
        scores: bin.scores.into_iter().map(score).collect(),
    }
}

fn stake_play_to_bin(play: &StakePlay) -> HomeStakePlayBin {
    HomeStakePlayBin {
        timestamp_s: play.timestamp_s,
        players: play.players.iter().map(player_to_bin).collect(),
        ..HomeStakePlayBin::default()
    }
}

fn stake_play_from_bin(bin: HomeStakePlayBin) -> StakePlay {
    StakePlay {
        timestamp_s: bin.timestamp_s,
        players: bin.players.into_iter().map(player_from_bin).collect(),
    }
}

fn player_to_bin(player: &HomeGroupPlayerInfo) -> HomeGroupPlayerBin {
    let picture = player.profile_picture.clone().unwrap_or_default();
    HomeGroupPlayerBin {
        uid: player.uid,
        nickname: player.nickname.clone(),
        player_level: player.player_level,
        avatar_id: picture.avatar_id,
        costume_id: picture.costume_id,
        picture_id: picture.picture_id,
        frame_id: picture.frame_id,
        online_id: player.online_id.clone(),
        psn_id: player.psn_id.clone(),
        ..HomeGroupPlayerBin::default()
    }
}

fn player_from_bin(bin: HomeGroupPlayerBin) -> HomeGroupPlayerInfo {
    let picture = ProfilePicture {
        avatar_id: bin.avatar_id,
        costume_id: bin.costume_id,
        picture_id: bin.picture_id,
        frame_id: bin.frame_id,
        ..ProfilePicture::default()
    };
    HomeGroupPlayerInfo {
        uid: bin.uid,
        nickname: bin.nickname,
        player_level: bin.player_level,
        profile_picture: Some(picture),
        online_id: bin.online_id,
        psn_id: bin.psn_id,
        ..HomeGroupPlayerInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    use open_shen_ecs::persist::{mark_dirty, restore_into, snapshot};

    use super::*;
    use crate::module::{choose_first_module, current_module};
    use crate::root::home_root;
    use crate::testing::{EXTERIOR, MAIN_HOUSE, ROOM, SEED, TREE_GATHER, sample, world};

    fn registry() -> Registry {
        let mut registrar = Registrar::new();
        registrar.add(Plugin {
            name: "world-home",
            api: 1,
            build: |r| ENTRIES.into_iter().for_each(|entry| r.persist(entry)),
        });
        registrar.finish().unwrap()
    }

    #[test]
    fn schema_matches_the_lock_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/schema.lock");
        open_shen_protobuf_compiler::lock::check(&path, crate::proto::SCHEMA_LOCK);
    }

    #[test]
    fn a_first_visit_creates_the_default_arrangement() {
        let mut world = world();
        let registry = registry();
        let root = home_root(&world).unwrap();
        restore_into(
            &mut world,
            registry.persist(),
            root,
            PersistScope::Home,
            &SaveEnvelope::default(),
        )
        .unwrap();

        choose_first_module(&mut world, 1).unwrap();

        let module = current_module(&world).unwrap();
        assert_eq!(
            module.scenes.keys().copied().collect::<Vec<_>>(),
            [EXTERIOR, ROOM]
        );
        let exterior = &module.scenes[&EXTERIOR];
        assert_eq!(exterior.main_house.unwrap().furniture_id, MAIN_HOUSE);
    }

    #[test]
    fn an_old_save_without_gathers_left_refills_them() {
        let sown = HomePlantSubFieldBin {
            seed_id: SEED.0,
            planted_at_ms: 5_000,
            home_gather_id: TREE_GATHER,
            ..HomePlantSubFieldBin::default()
        };
        let field = HomePlantFieldBin {
            module_id: 1,
            scene_id: EXTERIOR.0,
            guid: 7,
            furniture_id: 372501,
            subs: vec![sown, HomePlantSubFieldBin::default()],
            ..HomePlantFieldBin::default()
        };
        let mut data = Vec::new();
        HomePlantCompBin {
            fields: vec![field],
            ..HomePlantCompBin::default()
        }
        .encode(&mut data);
        let blob = StoredBlob {
            schema: PLANT.schema,
            data: data.into(),
        };
        let envelope = SaveEnvelope {
            components: BTreeMap::from([(PLANT.tag.to_owned(), blob)]),
        };
        let mut world = world();
        let mut pack = crate::testing::pack();
        pack.set_gadget(crate::testing::crop_gadgets());
        world.insert_resource(GameData(std::sync::Arc::new(pack)));
        let root = home_root(&world).unwrap();

        restore_into(
            &mut world,
            registry().persist(),
            root,
            PersistScope::Home,
            &envelope,
        )
        .unwrap();

        let subs = &world.get::<HomeFields>(root).unwrap().0[&(1, EXTERIOR, 7)].subs;
        assert_eq!(subs[0].gathers_left, BTreeSet::from([0, 2]));
        assert!(subs[1].gathers_left.is_empty());
    }

    #[test]
    fn a_stored_group_without_its_configs_units_is_dropped_with_its_piece() {
        use crate::testing::{GROUP_PIECE, TABLE, piece};

        let block = BlockArrangement {
            block_id: 1,
            deployed: vec![piece(TABLE, 2), piece(GROUP_PIECE, 50)],
            groups: vec![FurnitureGroup {
                group_furniture_index: 1,
                virtual_furniture: Vec::new(),
            }],
            ..BlockArrangement::default()
        };
        let scene = SceneArrangement {
            scene_id: EXTERIOR,
            blocks: BTreeMap::from([(1, block)]),
            ..SceneArrangement::default()
        };
        let module = ModuleState {
            module_id: 1,
            exterior: EXTERIOR,
            room_scene: ROOM,
            scenes: BTreeMap::from([(EXTERIOR, scene)]),
        };
        let stored = HomeModules {
            current: Some(1),
            modules: BTreeMap::from([(1, module)]),
        };
        let mut data = Vec::new();
        modules_to_bin(&stored).encode(&mut data);
        let blob = StoredBlob {
            schema: SCENE.schema,
            data: data.into(),
        };
        let envelope = SaveEnvelope {
            components: BTreeMap::from([(SCENE.tag.to_owned(), blob)]),
        };
        let mut world = world();
        let root = home_root(&world).unwrap();

        restore_into(
            &mut world,
            registry().persist(),
            root,
            PersistScope::Home,
            &envelope,
        )
        .unwrap();

        let modules = world.get::<HomeModules>(root).unwrap();
        let block = &modules.modules[&1].scenes[&EXTERIOR].blocks[&1];
        assert_eq!(block.deployed, [piece(TABLE, 2)]);
        assert!(block.groups.is_empty());
    }

    #[test]
    fn every_home_tag_round_trips() {
        let mut world = world();
        let registry = registry();
        let root = home_root(&world).unwrap();
        restore_into(
            &mut world,
            registry.persist(),
            root,
            PersistScope::Home,
            &SaveEnvelope::default(),
        )
        .unwrap();
        choose_first_module(&mut world, 1).unwrap();
        let mut exterior = sample();
        exterior.scene_id = EXTERIOR;
        exterior.born = Some(Pose::default());
        exterior.main_house = Some(crate::testing::piece(MAIN_HOUSE, 99));
        let mut entity = world.entity_mut(root);
        entity
            .get_mut::<HomeModules>()
            .unwrap()
            .modules
            .get_mut(&1)
            .unwrap()
            .scenes
            .insert(EXTERIOR, exterior);
        *entity.get_mut::<HomeLevel>().unwrap() = HomeLevel { level: 3, exp: 40 };
        entity.get_mut::<HomeOwnerCard>().unwrap().nickname = "Traveler".to_owned();
        entity.get_mut::<HomeClock>().unwrap().total_home_time_s = 77;
        let sub = SubField {
            seed: Some(SEED),
            planted_at: Some(UnixMillis(5_000)),
            home_gather_id: 7001,
            gathers_left: BTreeSet::from([2]),
        };
        let field = Field {
            furniture_id: ItemId(372501),
            subs: vec![sub, SubField::default()],
        };
        entity.insert(HomeFields(BTreeMap::from([((1, EXTERIOR, 7), field)])));
        let shop = HomeLimitedShop {
            last_refresh: UnixMillis(9_000),
            goods: BTreeMap::from([(101, 1), (201, 0)]),
            pool_record: BTreeMap::from([(1, BTreeSet::from([101, 102]))]),
            djinn: BTreeMap::from([(
                1,
                DjinnSpot {
                    scene_id: EXTERIOR,
                    block: 2,
                    index: 0,
                },
            )]),
        };
        entity.insert(shop);
        entity.insert(HomePictureFrames(BTreeMap::from([((1, EXTERIOR, 10), 3)])));
        let pot = CustomFurniture {
            scene_id: EXTERIOR,
            furniture_id: ItemId(373701),
            nodes: vec![TreeNode {
                parent_index: -1,
                config_id: 373702,
                slot: "Base".to_owned(),
            }],
            ..CustomFurniture::default()
        };
        entity.insert(HomeCustomFurniture(BTreeMap::from([((1, 20), pot)])));
        let pond = Pond {
            scene_id: EXTERIOR,
            furniture_id: ItemId(373601),
            fish: vec![ItemId(379001), ItemId(379001)],
        };
        let player = HomeGroupPlayerInfo {
            uid: 2,
            nickname: "Guest".to_owned(),
            player_level: 40,
            profile_picture: Some(ProfilePicture {
                avatar_id: 10000007,
                costume_id: 3,
                picture_id: 4,
                frame_id: 5,
                ..ProfilePicture::default()
            }),
            online_id: "online".to_owned(),
            psn_id: "psn".to_owned(),
            ..HomeGroupPlayerInfo::default()
        };
        let play = StakePlay {
            timestamp_s: 1_700_000_000,
            players: vec![player],
        };
        let racing = RacingRecord {
            player: play.players[0].clone(),
            timestamp_s: 1_700_000_001,
            use_time_s: 40,
        };
        let balloon = BalloonRecord {
            player: play.players[0].clone(),
            score: 80,
            timestamp_s: 1_700_000_002,
            hit_count: 2,
        };
        let seek = SeekRound {
            timestamp_s: 1_700_000_003,
            scores: vec![SeekScore {
                player: play.players[0].clone(),
                score: 3,
            }],
        };
        entity.insert(HomeGroupRecords(BTreeMap::from([
            (GroupId(420010001), GroupRecord::Racing(vec![racing])),
            (GroupId(420020001), GroupRecord::Balloon(vec![balloon])),
            (GroupId(420070001), GroupRecord::Stake([play].into())),
            (GroupId(420080001), GroupRecord::Seek([seek].into())),
        ])));
        entity.insert(HomeFish {
            ponds: BTreeMap::from([(1, BTreeMap::from([(30, pond)]))]),
            points: BTreeMap::from([(
                1,
                BTreeMap::from([((SceneId(2005), 2), vec![ItemId(379001)])]),
            )]),
        });
        mark_dirty(&mut world, root);
        let saved = snapshot(&mut world, registry.persist(), root)
            .unwrap()
            .envelope;

        let mut loaded = crate::testing::world();
        let loaded_root = home_root(&loaded).unwrap();
        restore_into(
            &mut loaded,
            registry.persist(),
            loaded_root,
            PersistScope::Home,
            &saved,
        )
        .unwrap();

        let before = world.entity(root);
        let after = loaded.entity(loaded_root);
        assert_eq!(after.get::<HomeModules>(), before.get::<HomeModules>());
        assert_eq!(after.get::<HomeLevel>(), before.get::<HomeLevel>());
        assert_eq!(after.get::<HomeOwnerCard>(), before.get::<HomeOwnerCard>());
        assert_eq!(after.get::<HomeClock>(), before.get::<HomeClock>());
        assert_eq!(after.get::<HomeFields>(), before.get::<HomeFields>());
        assert_eq!(
            after.get::<HomeLimitedShop>(),
            before.get::<HomeLimitedShop>()
        );
        assert_eq!(
            after.get::<HomePictureFrames>(),
            before.get::<HomePictureFrames>()
        );
        assert_eq!(
            after.get::<HomeCustomFurniture>(),
            before.get::<HomeCustomFurniture>()
        );
        assert_eq!(after.get::<HomeFish>(), before.get::<HomeFish>());
        assert_eq!(
            after.get::<HomeGroupRecords>(),
            before.get::<HomeGroupRecords>()
        );
    }
}
