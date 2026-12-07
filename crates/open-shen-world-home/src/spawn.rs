//! Entities an arrangement implies in a live scene: companions, animals, spirits and groups.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{GadgetBornType, MonsterBornType, VisionType};
use open_shen_types::{BlockId, GadgetId, MainQuestId, SceneId, Vec3};
use open_shen_world_gadget::{
    GadgetSpawn, Interactable, MonsterSpawn, NpcSpawn, spawn_gadget, spawn_monster, spawn_npc,
};
use open_shen_world_scene::entity::{VisionContext, despawn_entities};
use open_shen_world_scene::ids::sort_by_entity_id;
use tracing::debug;

use crate::arrangement::{Pose, SceneArrangement};
use crate::module::current_module;
use crate::root::{HomeLevel, home_root};
use crate::scenes::live_scene;

const SERVER_GADGET: &str = "ServerGadget";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnSource {
    Companion,
    Animal,
    Fish,
    Djinn,
    ServerGadget,
}

/// Every entity `respawn` made, so the next respawn of the scene despawns them first.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeSpawned {
    pub scene_id: SceneId,
    pub source: SpawnSource,
}

/// Despawns the scene's `HomeSpawned`, then spawns from its arrangement; diffing is not worth it.
pub fn respawn(world: &mut World, scene_id: SceneId) {
    let Some(scene) = live_scene(world, scene_id) else {
        return;
    };
    despawn_home_spawned(world, scene_id);
    crate::groups::reload(world, scene_id);
    let Some(arrangement) = current_module(world).and_then(|module| module.scenes.get(&scene_id))
    else {
        return;
    };
    let arrangement = arrangement.clone();

    spawn_companions(world, scene, &arrangement);
    spawn_animals(world, scene, &arrangement);
    crate::fish::spawn_scene_fish(world, scene, scene_id);
    spawn_djinn(world, scene, &arrangement);
    crate::crops::refresh_crops(world, scene_id, crate::crops::Refresh::All);
    crate::crops::reschedule(world);
    spawn_server_gadgets(world, scene, &arrangement);
}

fn despawn_home_spawned(world: &mut World, scene_id: SceneId) {
    let mut spawned = world.query::<(Entity, &HomeSpawned)>();
    let mut entities: Vec<Entity> = spawned
        .iter(world)
        .filter(|(_, spawned)| spawned.scene_id == scene_id)
        .map(|(entity, _)| entity)
        .collect();
    sort_by_entity_id(world, &mut entities);
    let vision = VisionContext {
        kind: VisionType::MISS,
        param: 0,
    };
    despawn_entities(world, &entities, vision);
}

fn spawn_companions(world: &mut World, scene: Entity, arrangement: &SceneArrangement) {
    let data = world.resource::<GameData>().0.clone();
    for (block, npc) in arrangement
        .blocks
        .values()
        .flat_map(|block| block.npcs.iter().map(move |npc| (block.block_id, npc)))
    {
        let Some(row) = data.home().npcs.get(npc.avatar_id) else {
            continue;
        };
        let entity = marker(world, arrangement.scene_id, SpawnSource::Companion);
        let spawn = NpcSpawn {
            entity: Some(entity),
            scene,
            npc_id: row.npc_id,
            pos: npc.pose.pos,
            rot: npc.pose.rot,
            block_id: BlockId(block),
            parent_quest: MainQuestId(0),
        };
        if let Err(error) = spawn_npc(world, spawn) {
            debug!("home companion {} not spawned: {error}", npc.avatar_id);
            world.despawn(entity);
        }
    }
}

fn spawn_animals(world: &mut World, scene: Entity, arrangement: &SceneArrangement) {
    let data = world.resource::<GameData>().0.clone();
    for animal in arrangement.blocks.values().flat_map(|block| &block.animals) {
        let Some(row) = data.home().animals.get(animal.furniture_id) else {
            continue;
        };

        let entity = marker(world, arrangement.scene_id, SpawnSource::Animal);
        let spawn = MonsterSpawn {
            entity: Some(entity),
            scene,
            monster_id: row.monster_id,
            pos: animal.pose.pos,
            rot: animal.pose.rot,
            level: 1,
            born: MonsterBornType::DEFAULT,
            script: None,
            affixes: &[],
            is_elite: false,
        };

        if let Err(error) = spawn_monster(world, spawn) {
            debug!("home animal {} not spawned: {error}", animal.furniture_id);
            world.despawn(entity);
        }
    }
}

/// The owner's home level row's `djinnGadgetId` at the arrangement's `djinn_pos`.
fn spawn_djinn(world: &mut World, scene: Entity, arrangement: &SceneArrangement) {
    let Some(root) = home_root(world) else {
        return;
    };
    let level = world.get::<HomeLevel>(root).map_or(1, |level| level.level);
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.home().levels.get(level) else {
        return;
    };
    let pose = Pose {
        pos: arrangement.djinn_pos,
        rot: Vec3::default(),
    };
    spawn_one_gadget(
        world,
        scene,
        arrangement.scene_id,
        row.djinn_gadget_id,
        pose,
        SpawnSource::Djinn,
    );
}

/// Official `fillServerGadgetInfo` and `refreshAllServerGadget`: a `ServerGadget` piece's gadget.
fn spawn_server_gadgets(world: &mut World, scene: Entity, arrangement: &SceneArrangement) {
    let data = world.resource::<GameData>().0.clone();
    let home = data.home();
    let pieces = arrangement
        .blocks
        .values()
        .flat_map(|block| &block.deployed);
    for piece in pieces {
        let furniture = home.furniture.get(piece.furniture_id);
        if !furniture.is_some_and(|row| row.special_furniture_type == SERVER_GADGET) {
            continue;
        }
        let gadget = home.server_gadgets.get(piece.furniture_id);
        let Some(gadget) = gadget
            .map(|row| row.server_gadget_id)
            .filter(|id| id.0 != 0)
        else {
            continue;
        };
        let (scene_id, source) = (arrangement.scene_id, SpawnSource::ServerGadget);
        spawn_one_gadget(world, scene, scene_id, gadget, piece.pose, source);
    }
}

fn spawn_one_gadget(
    world: &mut World,
    scene: Entity,
    scene_id: SceneId,
    gadget_id: GadgetId,
    pose: Pose,
    source: SpawnSource,
) {
    let entity = marker(world, scene_id, source);
    let spawn = GadgetSpawn {
        entity: Some(entity),
        scene,
        gadget_id,
        pos: pose.pos,
        rot: pose.rot,
        born: GadgetBornType::NONE,
        state: 0,
        interact: Interactable::Enabled,
        owner: None,
        script: None,
        level: 1,
    };
    if let Err(error) = spawn_gadget(world, spawn) {
        debug!("home gadget {gadget_id} not spawned: {error}");
        world.despawn(entity);
    }
}

fn marker(world: &mut World, scene_id: SceneId, source: SpawnSource) -> Entity {
    world.spawn(HomeSpawned { scene_id, source }).id()
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{GadgetRow, GadgetTables, Table};
    use open_shen_types::ItemId;
    use open_shen_world_gadget::Gadget;
    use open_shen_world_scene::entity::Transform;

    use super::*;
    use crate::arrangement::Furniture;
    use crate::module::{HomeModules, choose_first_module};
    use crate::testing::{
        BARE_SERVER_PIECE, EXTERIOR, SERVER_GADGET, SERVER_PIECE, live_world_with,
    };

    const POS: Vec3 = Vec3::new(10.0, 2.0, -4.0);
    const ROT: Vec3 = Vec3::new(0.0, 90.0, 0.0);

    fn deployed(furniture_id: ItemId, guid: u32) -> Furniture {
        Furniture {
            furniture_id,
            pose: Pose { pos: POS, rot: ROT },
            guid,
            ..Furniture::default()
        }
    }

    fn server_world(pieces: Vec<Furniture>) -> World {
        let row = GadgetRow {
            id: SERVER_GADGET,
            gadget_type: "Gadget".to_owned(),
            ..GadgetRow::default()
        };
        let gadgets = GadgetTables {
            gadgets: Table::from_rows("gadgets", vec![row]).unwrap(),
            ..GadgetTables::default()
        };
        let mut world = live_world_with(gadgets);
        choose_first_module(&mut world, 1).unwrap();
        let root = home_root(&world).unwrap();
        let mut modules = world.get_mut::<HomeModules>(root).unwrap();
        let module = modules.modules.get_mut(&1).unwrap();
        let exterior = module.scenes.get_mut(&EXTERIOR).unwrap();
        exterior.blocks.get_mut(&1).unwrap().deployed = pieces;
        world
    }

    fn server_gadgets(world: &mut World) -> Vec<(GadgetId, Vec3, Vec3)> {
        let mut query = world.query::<(&Gadget, &Transform, &HomeSpawned)>();
        let spawned = query.iter(world);
        let servers = spawned.filter(|(_, _, spawned)| spawned.source == SpawnSource::ServerGadget);
        servers
            .map(|(gadget, transform, _)| (gadget.gadget_id, transform.pos, transform.rot))
            .collect()
    }

    #[test]
    fn a_server_gadget_piece_spawns_its_rows_gadget_at_its_pose() {
        let mut world = server_world(vec![deployed(SERVER_PIECE, 7)]);

        respawn(&mut world, EXTERIOR);

        assert_eq!(server_gadgets(&mut world), [(SERVER_GADGET, POS, ROT)]);
    }

    #[test]
    fn a_respawn_replaces_the_server_gadgets_and_a_piece_without_a_row_spawns_none() {
        let mut world = server_world(vec![
            deployed(SERVER_PIECE, 7),
            deployed(BARE_SERVER_PIECE, 8),
        ]);

        respawn(&mut world, EXTERIOR);
        respawn(&mut world, EXTERIOR);

        assert_eq!(server_gadgets(&mut world).len(), 1);
    }
}
