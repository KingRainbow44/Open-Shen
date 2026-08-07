//! Comfort per block, scene and module, as official `onDataChanged` and `getComfortValue`.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{HomeComfortInfoNotify, HomeModuleComfortInfo};
use open_shen_resources::HomeTables;
use open_shen_types::ItemId;

use crate::arrangement::{BlockArrangement, SceneArrangement};
use crate::module::{HomeModules, ModuleState};
use crate::root::{HomeLevel, home_root};

/// Each block's capped comfort, locked ones included, and the scene total.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SceneComfort {
    pub blocks: BTreeMap<u32, u32>,
    pub total: u32,
}

/// The module total and the parts `HomeModuleComfortInfo` reports.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModuleComfortInfo {
    pub module_id: u32,
    /// The exterior's blocks in block order.
    pub exterior_blocks: Vec<u32>,
    pub room: u32,
    pub total: u32,
}

/// Persistent and deployed pieces, capped at the block's `maxComfort` when it has a row.
pub fn block_comfort(
    tables: &HomeTables,
    scene: &SceneArrangement,
    block: &BlockArrangement,
) -> u32 {
    let sum = block
        .persistent
        .iter()
        .chain(&block.deployed)
        .map(|piece| piece_comfort(tables, piece.furniture_id))
        .fold(0u32, u32::saturating_add);
    match tables.area_comforts.get((scene.scene_id, block.block_id)) {
        Some(area) => sum.min(area.max_comfort),
        None => sum,
    }
}

/// Each distinct door and stair id once, plus every unlocked block's capped comfort.
pub fn scene_comfort(tables: &HomeTables, scene: &SceneArrangement) -> SceneComfort {
    let blocks: BTreeMap<u32, u32> = scene
        .blocks
        .values()
        .map(|block| (block.block_id, block_comfort(tables, scene, block)))
        .collect();
    let doors: BTreeSet<ItemId> = scene.doors.iter().map(|door| door.furniture_id).collect();
    let stairs: BTreeSet<ItemId> = scene
        .stairs
        .iter()
        .map(|stair| stair.furniture_id)
        .collect();

    let mut total = doors
        .into_iter()
        .chain(stairs)
        .map(|id| piece_comfort(tables, id))
        .fold(0u32, u32::saturating_add);
    for block in scene.blocks.values().filter(|block| block.unlocked) {
        total = total.saturating_add(blocks[&block.block_id]);
    }

    SceneComfort { blocks, total }
}

/// The exterior plus the current room, capped at the home level's `comfortPointLimit`.
pub fn module_comfort(
    tables: &HomeTables,
    module: &ModuleState,
    home_level: u32,
) -> ModuleComfortInfo {
    let exterior = module
        .scenes
        .get(&module.exterior)
        .map(|scene| scene_comfort(tables, scene))
        .unwrap_or_default();
    let room = module
        .scenes
        .get(&module.room_scene)
        .map(|scene| scene_comfort(tables, scene))
        .unwrap_or_default();
    let limit = tables
        .levels
        .get(home_level)
        .map_or(u32::MAX, |row| row.comfort_point_limit);

    ModuleComfortInfo {
        module_id: module.module_id,
        exterior_blocks: exterior.blocks.values().copied().collect(),
        room: room.total,
        total: exterior.total.saturating_add(room.total).min(limit),
    }
}

/// Official `notifyHomeComfortInfo`: every module of the home, sent by the seam on entry.
pub fn info_notify(world: &World) -> HomeComfortInfoNotify {
    let Some(root) = home_root(world) else {
        return HomeComfortInfoNotify::default();
    };
    let Some(modules) = world.get::<HomeModules>(root) else {
        return HomeComfortInfoNotify::default();
    };
    let data = world.resource::<GameData>().0.clone();
    let level = world.get::<HomeLevel>(root).map_or(1, |level| level.level);

    HomeComfortInfoNotify {
        module_info_list: modules
            .modules
            .values()
            .map(|module| module_info(module_comfort(data.home(), module, level)))
            .collect(),
        ..HomeComfortInfoNotify::default()
    }
}

fn module_info(comfort: ModuleComfortInfo) -> HomeModuleComfortInfo {
    HomeModuleComfortInfo {
        world_scene_block_comfort_value_list: comfort.exterior_blocks,
        room_scene_comfort_value: comfort.room,
        module_id: comfort.module_id,
        ..HomeModuleComfortInfo::default()
    }
}

fn piece_comfort(tables: &HomeTables, id: ItemId) -> u32 {
    tables.furniture.get(id).map_or(0, |row| row.comfort)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::HomeSceneArrangementInfo;

    use super::*;
    use crate::arrangement::Furniture;
    use crate::testing::{CHAIR, DOOR, EXTERIOR, ROOM, STAIR, TABLE, piece, sample, tables};

    fn deployed(scene: &mut SceneArrangement, pieces: &[Furniture]) {
        scene.blocks.get_mut(&1).unwrap().deployed = pieces.to_vec();
    }

    fn module(exterior: SceneArrangement, room: SceneArrangement) -> ModuleState {
        ModuleState {
            module_id: 1,
            exterior: EXTERIOR,
            room_scene: ROOM,
            scenes: BTreeMap::from([(EXTERIOR, exterior), (ROOM, room)]),
        }
    }

    fn room() -> SceneArrangement {
        let mut room = sample();
        room.scene_id = ROOM;
        room.main_house = None;
        room
    }

    #[test]
    fn block_comfort_is_capped_at_the_area_max() {
        let tables = tables();
        let mut scene = room();
        deployed(&mut scene, &[piece(CHAIR, 2), piece(CHAIR, 3)]);

        let block = &scene.blocks[&1];

        assert_eq!(block_comfort(&tables, &scene, block), 300);
    }

    #[test]
    fn a_door_id_counts_once_per_scene() {
        let tables = tables();
        let mut scene = room();
        deployed(&mut scene, &[]);
        scene.doors = vec![piece(DOOR, 20), piece(DOOR, 21)];
        scene.stairs = vec![piece(STAIR, 22), piece(STAIR, 23)];

        let comfort = scene_comfort(&tables, &scene);

        assert_eq!(comfort.total, 50 + 60 + 10);
    }

    #[test]
    fn a_locked_block_adds_no_comfort() {
        let tables = tables();
        let mut scene = sample();
        scene.doors.clear();
        scene.stairs.clear();
        scene.blocks.get_mut(&1).unwrap().unlocked = false;

        let comfort = scene_comfort(&tables, &scene);

        assert_eq!(comfort.total, 0);
        assert_eq!(comfort.blocks[&1], 10 + 100 + 100 + 30);
    }

    #[test]
    fn module_comfort_is_capped_by_the_home_level() {
        let tables = tables();
        let mut exterior = sample();
        exterior.doors.clear();
        exterior.stairs.clear();
        deployed(&mut exterior, &[piece(CHAIR, 2); 5]);
        let mut room = room();
        deployed(&mut room, &[piece(TABLE, 2)]);
        let module = module(exterior, room);

        let level_one = module_comfort(&tables, &module, 1);
        let level_three = module_comfort(&tables, &module, 3);

        assert_eq!(level_three.exterior_blocks, [1_000]);
        assert_eq!(level_three.room, 50 + 60 + 110);
        assert_eq!(level_three.total, 1_000 + 220);
        assert_eq!(level_one.total, 1_000);
    }

    #[test]
    fn client_comfort_values_are_ignored() {
        let tables = tables();
        let arrangement = sample();
        let mut info: HomeSceneArrangementInfo = arrangement.to_client(&SceneComfort::default());
        info.comfort_value = 99_999;
        info.block_arrangement_info_list[0].comfort_value = 99_999;

        let read = SceneArrangement::from_client(&info);

        assert_eq!(
            scene_comfort(&tables, &read),
            scene_comfort(&tables, &arrangement)
        );
    }

    #[test]
    fn the_comfort_notify_lists_each_module_with_its_blocks_and_room() {
        let mut world = crate::testing::world();
        crate::module::choose_first_module(&mut world, 1).unwrap();

        let notify = info_notify(&world);

        let info = &notify.module_info_list[0];
        assert_eq!(notify.module_info_list.len(), 1);
        assert_eq!(info.module_id, 1);
        assert_eq!(info.world_scene_block_comfort_value_list, [0, 0]);
        assert_eq!(info.room_scene_comfort_value, 10 + 20 + 50 + 60);
    }
}
