//! Fishponds, fishpond scene points and their fish (official `HomeFishFarmingComp`).

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    FishtankFishInfo, HomeFishFarmingInfo, HomeFishFarmingInfoNotify,
    HomeScenePointFishFarmingInfo, HomeScenePointFishFarmingInfoNotify, MonsterBornType,
    SceneEntityInfo, VisionType, scene_entity_info, scene_monster_info,
};
use open_shen_resources::{FishtankConfig, HomeCommonPos, HomeTables, RaiseFishRow, ResourcePack};
use open_shen_types::{ItemId, MonsterId, Retcode, SceneId, Uid};
use open_shen_world_gadget::{Monster, MonsterKind, MonsterSpawn, child_pose, spawn_monster};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{VisionContext, despawn_entities};
use open_shen_world_scene::ids::sort_by_entity_id;
use tracing::debug;

use crate::arrangement::{Furniture, Pose};
use crate::module::{HomeModules, ModuleState, current_module};
use crate::root::home_root;
use crate::scenes::live_scene;
use crate::spawn::{HomeSpawned, SpawnSource};
use crate::visitors::{HomeRole, role};

/// The special furniture type official 3.4 lets into a fishpond scene point.
const POINT_FISH_TYPE: &str = "Fish";
const TANK_TYPE: &str = "Fishtank";

/// A pond piece's fish; they stay while its guid holds the same furniture.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pond {
    pub scene_id: SceneId,
    pub furniture_id: ItemId,
    pub fish: Vec<ItemId>,
}

/// Each module's ponds by guid and scene point fish, saved in `world-home/fish`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeFish {
    pub ponds: BTreeMap<u32, BTreeMap<u32, Pond>>,
    /// By scene and local entity id.
    pub points: BTreeMap<u32, BTreeMap<(SceneId, u32), Vec<ItemId>>>,
}

/// A checked `HomeUpdateFishFarmingInfoReq`; `needed` is what the owner must hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FishPlan {
    module_id: u32,
    guid: u32,
    ponds: BTreeMap<u32, Pond>,
    pub needed: BTreeMap<ItemId, u32>,
}

/// A checked `HomeUpdateScenePointFishFarmingInfoReq`; `needed` is what the owner must hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointFishPlan {
    module_id: u32,
    point: (SceneId, u32),
    fish: Vec<ItemId>,
    pub needed: BTreeMap<ItemId, u32>,
}

/// Official `MonsterFishtankFishComp` on a tank's fish, with the pose it is created in.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct TankFish {
    pub distance_from_water: f32,
    pub scale: f32,
    pub initial_rotation_y: f32,
    pub pose_id: u32,
}

/// The pond a spawned fish swims in, so one pond's fish refresh alone.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FishPond {
    Furniture(u32),
    ScenePoint(u32),
}

/// Official `HomeModuleFishFarmingData::fromData` for every scene of `module`.
pub(crate) fn sync_ponds(
    tables: &HomeTables,
    module: &ModuleState,
    stored: &BTreeMap<u32, Pond>,
) -> BTreeMap<u32, Pond> {
    let mut ponds = BTreeMap::new();
    for (&scene_id, scene) in &module.scenes {
        let deployed = scene.blocks.values().flat_map(|block| &block.deployed);
        for piece in deployed.filter(|piece| raise_row(tables, piece.furniture_id).is_some()) {
            let kept = stored
                .get(&piece.guid)
                .filter(|pond| pond.furniture_id == piece.furniture_id);
            let pond = Pond {
                scene_id,
                furniture_id: piece.furniture_id,
                fish: kept.map(|pond| pond.fish.clone()).unwrap_or_default(),
            };
            ponds.insert(piece.guid, pond);
        }
    }

    ponds
}

/// Official `onHomeUpdateFishFarmingInfoReq` up to the owner's fish counts, which the seam checks.
pub fn check_update(
    world: &World,
    uid: Uid,
    info: &HomeFishFarmingInfo,
) -> Result<FishPlan, Retcode> {
    if role(world, uid) != HomeRole::Owner || home_root(world).is_none() {
        return Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD);
    }
    let (module_id, mut ponds) = current_ponds(world).ok_or(Retcode::FAIL)?;
    let guid = info.fishpond_guid;
    let pond = ponds
        .get_mut(&guid)
        .ok_or(Retcode::HOME_FURNITURE_GUID_ERROR)?;

    let data = world.resource::<GameData>().0.clone();
    let tables = data.home();
    let row = raise_row(tables, pond.furniture_id).ok_or(Retcode::FAIL)?;
    let capacity = capacity(tables, pond.furniture_id).ok_or(Retcode::FAIL)?;
    let fish: Vec<ItemId> = info.fish_id_list.iter().copied().map(ItemId).collect();
    if fish.len() > capacity as usize {
        return Err(Retcode::HOME_FISH_FARMING_LIMIT);
    }
    let takes = |id: &ItemId| {
        row.fish_types
            .iter()
            .any(|kind| kind == special_type(tables, *id))
    };
    if !fish.iter().all(takes) {
        return Err(Retcode::HOME_INVALID_CLIENT_PARAM);
    }
    pond.fish = fish;

    let points = current_points(world);
    let needed = count_fish(&ponds, &points);

    Ok(FishPlan {
        module_id,
        guid,
        ponds,
        needed,
    })
}

/// Stores the ponds, then official `refreshHomeFishMonster` for the updated one.
pub fn apply_update(world: &mut World, plan: FishPlan) {
    let scene_id = plan.ponds.get(&plan.guid).map(|pond| pond.scene_id);
    store(world, plan.module_id, plan.ponds);
    if let Some(scene_id) = scene_id {
        refresh_fish(world, scene_id, FishPond::Furniture(plan.guid));
    }
}

/// Official `onHomeUpdateScenePointFishFarmingInfoReq` up to the owner's fish counts.
pub fn check_point_update(
    world: &World,
    player: Entity,
    uid: Uid,
    info: &HomeScenePointFishFarmingInfo,
) -> Result<PointFishPlan, Retcode> {
    if role(world, uid) != HomeRole::Owner || home_root(world).is_none() {
        return Err(Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD);
    }
    let presence = world
        .get::<ScenePresence>(player)
        .ok_or(Retcode::CUR_SCENE_IS_NULL)?;
    let scene_id = SceneId(info.scene_id);
    if presence.scene_id != scene_id {
        return Err(Retcode::FAIL);
    }

    let data = world.resource::<GameData>().0.clone();
    let point = (scene_id, info.local_entity_id);
    let config = data
        .scene()
        .fishpond_points
        .get(&point)
        .ok_or(Retcode::FAIL)?;
    let fish: Vec<ItemId> = info.fish_id_list.iter().copied().map(ItemId).collect();
    if fish.len() > config.max_fish_count as usize {
        return Err(Retcode::FAIL);
    }
    let tables = data.home();
    if fish
        .iter()
        .any(|id| special_type(tables, *id) != POINT_FISH_TYPE)
    {
        return Err(Retcode::HOME_INVALID_CLIENT_PARAM);
    }

    let (module_id, ponds) = current_ponds(world).ok_or(Retcode::FAIL)?;
    let mut points = current_points(world);
    points.insert(point, fish.clone());
    let needed = count_fish(&ponds, &points);

    Ok(PointFishPlan {
        module_id,
        point,
        fish,
        needed,
    })
}

/// Stores the point's fish, then official `refreshHomeScenePointFishMonster` for it.
pub fn apply_point_update(world: &mut World, plan: PointFishPlan) {
    let Some(root) = home_root(world) else {
        return;
    };
    let (scene_id, local_id) = plan.point;
    if let Some(mut fish) = world.get_mut::<HomeFish>(root) {
        let points = fish.points.entry(plan.module_id).or_default();
        points.insert(plan.point, plan.fish);
    }

    refresh_fish(world, scene_id, FishPond::ScenePoint(local_id));
}

/// Official `fillScenePointFishFarmingData`: every scene point of the current module.
pub fn point_info_notify(world: &World) -> HomeScenePointFishFarmingInfoNotify {
    let points = current_points(world);
    let list = points.iter().map(
        |(&(scene_id, local_id), fish)| HomeScenePointFishFarmingInfo {
            scene_id: scene_id.0,
            local_entity_id: local_id,
            fish_id_list: fish.iter().map(|id| id.0).collect(),
            ..HomeScenePointFishFarmingInfo::default()
        },
    );
    HomeScenePointFishFarmingInfoNotify {
        fish_farming_info_list: list.collect(),
        ..HomeScenePointFishFarmingInfoNotify::default()
    }
}

/// Official `fillCurFishFarmingData`: every pond of the current module.
pub fn info_notify(world: &World) -> HomeFishFarmingInfoNotify {
    let ponds = current_ponds(world)
        .map(|(_, ponds)| ponds)
        .unwrap_or_default();
    let list = ponds.iter().map(|(&guid, pond)| HomeFishFarmingInfo {
        fishpond_guid: guid,
        fish_id_list: pond.fish.iter().map(|id| id.0).collect(),
        ..HomeFishFarmingInfo::default()
    });

    HomeFishFarmingInfoNotify {
        fish_farming_info_list: list.collect(),
        ..HomeFishFarmingInfoNotify::default()
    }
}

/// Official `onUpdateArrangementInfo`: the ponds follow the layout, the owner hears of them.
pub(crate) fn on_arranged(world: &mut World) {
    let Some((module_id, ponds)) = current_ponds(world) else {
        return;
    };
    store(world, module_id, ponds);

    let owner = world.resource::<WorldOwner>().uid;
    if world.resource::<PlayerIndex>().get(owner).is_some() {
        let notify = info_notify(world);
        send(world, Recipient::Player(owner), notify);
    }
}

/// Official `fillAllHomeFishMonsterInfo` for one live scene: its ponds' fish, then its points'.
pub(crate) fn spawn_scene_fish(world: &mut World, scene: Entity, scene_id: SceneId) {
    let ponds = current_ponds(world)
        .map(|(_, ponds)| ponds)
        .unwrap_or_default();
    for (guid, pond) in ponds.iter().filter(|(_, pond)| pond.scene_id == scene_id) {
        spawn_pond_fish(
            world,
            scene,
            scene_id,
            FishPond::Furniture(*guid),
            &pond.fish,
        );
    }

    let points = current_points(world);
    for ((_, local_id), fish) in points.iter().filter(|((scene, _), _)| *scene == scene_id) {
        spawn_pond_fish(
            world,
            scene,
            scene_id,
            FishPond::ScenePoint(*local_id),
            fish,
        );
    }
}

/// Official `randomSelect`: all in order when `count` covers them, else a sample in list order.
pub(crate) fn pick_born<T: Copy>(rng: &mut WorldRng, list: &[T], count: usize) -> Vec<T> {
    if count >= list.len() {
        return list.to_vec();
    }
    if count == 1 {
        let index = rng.below(list.len() as u32) as usize;
        return vec![list[index]];
    }

    let mut picked = Vec::with_capacity(count);
    for (index, point) in list.iter().enumerate() {
        let wanted = count - picked.len();
        if wanted == 0 {
            break;
        }
        if (rng.below((list.len() - index) as u32) as usize) < wanted {
            picked.push(*point);
        }
    }

    picked
}

/// Official `fillHomeFishtankMonsterInfo`: a point of each sampled level, flipped under the water.
pub(crate) fn pick_tank_born(
    rng: &mut WorldRng,
    tank: &FishtankConfig,
    count: usize,
) -> Option<Vec<HomeCommonPos>> {
    if count > tank.max_fish_count as usize {
        return None;
    }
    let levels: Vec<u32> = tank.fish_born_pos_map.keys().copied().collect();
    let picked = pick_born(rng, &levels, count);
    if picked.is_empty() {
        return None;
    }

    let mut born = Vec::with_capacity(picked.len());
    for level in picked {
        let [mut point] = pick_born(rng, &tank.fish_born_pos_map[&level], 1)[..] else {
            return None;
        };
        point.position.y = tank.water_height - point.position.y;
        born.push(point);
    }

    Some(born)
}

/// Official `createFishWithRelativeBornPos` for a fish placed at `pose` from tank point `born`.
pub(crate) fn tank_fish(tank: &FishtankConfig, born: &HomeCommonPos, pose: Pose) -> TankFish {
    TankFish {
        distance_from_water: tank.water_height - born.position.y,
        scale: tank.fish_scale,
        initial_rotation_y: pose.rot.y,
        pose_id: tank.initial_pose,
    }
}

/// Official `fillFishAnimalInfo`: fish `i` on `born[i]`, turned by `parent`, if it has an animal row.
pub(crate) fn place_fish(
    tables: &HomeTables,
    fish: &[ItemId],
    parent: Pose,
    born: &[HomeCommonPos],
) -> Vec<(MonsterId, Pose, HomeCommonPos)> {
    let mut placed = Vec::new();
    for (id, point) in fish.iter().zip(born) {
        let Some(row) = tables.animals.get(*id) else {
            debug!("home fish {id} has no animal row, not spawned");
            continue;
        };
        let (pos, rot) = child_pose(parent.pos, parent.rot, point.position, point.rotation);
        placed.push((row.monster_id, Pose { pos, rot }, *point));
    }

    placed
}

/// The current module's ponds, the stored fish synced to its layout.
fn current_ponds(world: &World) -> Option<(u32, BTreeMap<u32, Pond>)> {
    let root = home_root(world)?;
    let modules = world.get::<HomeModules>(root)?;
    let module = modules.modules.get(&modules.current?)?;
    let empty = BTreeMap::new();
    let stored = world
        .get::<HomeFish>(root)
        .and_then(|fish| fish.ponds.get(&module.module_id))
        .unwrap_or(&empty);
    let tables = world.resource::<GameData>().0.home();

    Some((module.module_id, sync_ponds(tables, module, stored)))
}

fn current_points(world: &World) -> BTreeMap<(SceneId, u32), Vec<ItemId>> {
    let Some(root) = home_root(world) else {
        return BTreeMap::new();
    };
    let module_id = world
        .get::<HomeModules>(root)
        .and_then(|modules| modules.current);
    let fish = world.get::<HomeFish>(root);
    let points = module_id.and_then(|module_id| fish?.points.get(&module_id));

    points.cloned().unwrap_or_default()
}

fn count_fish(
    ponds: &BTreeMap<u32, Pond>,
    points: &BTreeMap<(SceneId, u32), Vec<ItemId>>,
) -> BTreeMap<ItemId, u32> {
    let mut needed = BTreeMap::new();
    let pond_fish = ponds.values().flat_map(|pond| &pond.fish);
    for id in pond_fish.chain(points.values().flatten()) {
        *needed.entry(*id).or_default() += 1;
    }
    needed
}

/// Official `clearHomeFishMonster` then the pond's spawn, in its scene while that is live.
fn refresh_fish(world: &mut World, scene_id: SceneId, pond: FishPond) {
    let Some(scene) = live_scene(world, scene_id) else {
        return;
    };
    let mut spawned = world.query::<(Entity, &HomeSpawned, &FishPond)>();
    let mut old: Vec<Entity> = spawned
        .iter(world)
        .filter(|(_, spawned, swims_in)| spawned.scene_id == scene_id && **swims_in == pond)
        .map(|(entity, _, _)| entity)
        .collect();
    sort_by_entity_id(world, &mut old);
    let vision = VisionContext {
        kind: VisionType::MISS,
        param: 0,
    };
    despawn_entities(world, &old, vision);

    let fish = match pond {
        FishPond::Furniture(guid) => current_ponds(world)
            .and_then(|(_, mut ponds)| ponds.remove(&guid))
            .map(|pond| pond.fish),
        FishPond::ScenePoint(local_id) => current_points(world).remove(&(scene_id, local_id)),
    };
    spawn_pond_fish(world, scene, scene_id, pond, &fish.unwrap_or_default());
}

/// Official `fillHomeFishMonsterInfo` and `fillHomeScenePointFishMonsterInfo`, then each spawn.
fn spawn_pond_fish(
    world: &mut World,
    scene: Entity,
    scene_id: SceneId,
    pond: FishPond,
    fish: &[ItemId],
) {
    let data = world.resource::<GameData>().0.clone();
    let Some((parent, born, tank)) = pond_born(world, &data, scene_id, pond, fish.len()) else {
        return;
    };

    for (monster_id, pose, point) in place_fish(data.home(), fish, parent, &born) {
        let source = HomeSpawned {
            scene_id,
            source: SpawnSource::Fish,
        };
        let entity = world.spawn((source, pond)).id();
        if let Some(tank) = tank {
            world
                .entity_mut(entity)
                .insert(tank_fish(tank, &point, pose));
        }
        let spawn = MonsterSpawn {
            entity: Some(entity),
            scene,
            monster_id,
            pos: pose.pos,
            rot: pose.rot,
            level: 1,
            born: MonsterBornType::DEFAULT,
            script: None,
            affixes: &[],
            is_elite: false,
        };
        if let Err(error) = spawn_monster(world, spawn) {
            debug!("home fish monster {monster_id} not spawned: {error}");
            world.despawn(entity);
        }
    }
}

/// The pond's pose, picked born points and tank config; a scene point's pose is zero.
fn pond_born<'d>(
    world: &mut World,
    data: &'d ResourcePack,
    scene_id: SceneId,
    pond: FishPond,
    count: usize,
) -> Option<(Pose, Vec<HomeCommonPos>, Option<&'d FishtankConfig>)> {
    let (parent, list) = match pond {
        FishPond::Furniture(guid) => {
            let piece = pond_piece(world, scene_id, guid)?;
            let home = data.home();
            if special_type(home, piece.furniture_id) == TANK_TYPE {
                let tank = home.fishtanks.get(&piece.furniture_id)?;
                let mut rng = world.resource_mut::<WorldRng>();
                let born = pick_tank_born(&mut rng, tank, count)?;
                return Some((piece.pose, born, Some(tank)));
            }
            let config = home.fishponds.get(&piece.furniture_id)?;
            (piece.pose, &config.fish_born_pos_list)
        }
        FishPond::ScenePoint(local_id) => {
            let config = data.scene().fishpond_points.get(&(scene_id, local_id))?;
            (Pose::default(), &config.fish_born_pos_list)
        }
    };
    let born = pick_born(&mut world.resource_mut::<WorldRng>(), list, count);

    Some((parent, born, None))
}

/// `InfoHooks::entity`: a tank fish's pose and, on an ordinary monster, its `fishtank_fish_info`.
pub(crate) fn tank_fish_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(fish) = world.get::<TankFish>(entity) else {
        return;
    };
    let Some(scene_entity_info::Entity::Monster(monster)) = &mut info.entity else {
        return;
    };

    monster.pose_id = fish.pose_id;
    monster.init_pose_id = fish.pose_id;

    let kind = world.get::<Monster>(entity).map(|monster| monster.kind);
    if kind == Some(MonsterKind::Ordinary) {
        let tank = FishtankFishInfo {
            fish_distance_from_water: fish.distance_from_water,
            fish_scale: fish.scale,
            initial_rotation_y: fish.initial_rotation_y,
            ..FishtankFishInfo::default()
        };
        monster.content = Some(scene_monster_info::Content::FishtankFishInfo(tank));
    }
}

/// The deployed piece `guid` of the current module's `scene_id`.
fn pond_piece(world: &World, scene_id: SceneId, guid: u32) -> Option<Furniture> {
    let scene = current_module(world)?.scenes.get(&scene_id)?;
    let mut deployed = scene.blocks.values().flat_map(|block| &block.deployed);
    deployed.find(|piece| piece.guid == guid).copied()
}

fn store(world: &mut World, module_id: u32, ponds: BTreeMap<u32, Pond>) {
    let Some(root) = home_root(world) else {
        return;
    };
    if let Some(mut fish) = world.get_mut::<HomeFish>(root) {
        fish.ponds.insert(module_id, ponds);
    }
}

/// A tank's capacity is in `Fishtank.json`, every other pond's in `Fishpond.json`, as official.
fn capacity(tables: &HomeTables, id: ItemId) -> Option<u32> {
    if special_type(tables, id) == TANK_TYPE {
        return tables.fishtanks.get(&id).map(|tank| tank.max_fish_count);
    }

    tables.fishponds.get(&id).map(|pond| pond.max_fish_count)
}

fn special_type(tables: &HomeTables, id: ItemId) -> &str {
    let row = tables.furniture.get(id);
    row.map_or("", |row| row.special_furniture_type.as_str())
}

/// The 7.2 table names the pond types; official 3.4 knew only `Fishpond` and `Fishtank`.
fn raise_row(tables: &HomeTables, id: ItemId) -> Option<&RaiseFishRow> {
    let special = special_type(tables, id);
    tables
        .raise_fish
        .iter()
        .find(|row| row.pond_type == special)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arrangement::Furniture;
    use crate::module::choose_first_module;
    use open_shen_types::Vec3;
    use open_shen_world_scene::kind::SceneKind;

    use crate::testing::{
        BARE_TANK, EXTERIOR, FISH, FISH_MONSTER, FISH_POINT, GUEST, LAVA_FISH, LAVA_POND,
        OTHER_FISH_POINT, OWNER, POINT_CAPACITY, POND, POND_CAPACITY, ROOM, TABLE, TANK,
        TANK_CAPACITY, TANK_POSE, TANK_WATER, piece, tables, tank, world,
    };

    fn module_with(pieces: &[(SceneId, Furniture)]) -> ModuleState {
        let mut module = ModuleState::new(&tables(), 1, 1).unwrap();
        for (scene, piece) in pieces {
            let arrangement = module.scenes.get_mut(scene).unwrap();
            let block = arrangement.blocks.values_mut().next().unwrap();
            block.deployed.push(*piece);
        }
        module
    }

    fn pond(scene_id: SceneId, furniture_id: ItemId, fish: &[ItemId]) -> Pond {
        Pond {
            scene_id,
            furniture_id,
            fish: fish.to_vec(),
        }
    }

    /// A home on module 1 with `pieces` deployed and `ponds` stored for it.
    fn pond_world(pieces: &[(SceneId, Furniture)], ponds: BTreeMap<u32, Pond>) -> World {
        let mut world = world();
        choose_first_module(&mut world, 1).unwrap();
        let root = home_root(&world).unwrap();
        let mut modules = world.get_mut::<HomeModules>(root).unwrap();
        *modules.modules.get_mut(&1).unwrap() = module_with(pieces);
        let fish = HomeFish {
            ponds: BTreeMap::from([(1, ponds)]),
            ..HomeFish::default()
        };
        world.entity_mut(root).insert(fish);
        world
    }

    /// `pond_world` with `OWNER` spawned in `scene_id` and `points` stored for module 1.
    fn point_world(
        scene_id: SceneId,
        ponds: BTreeMap<u32, Pond>,
        points: BTreeMap<(SceneId, u32), Vec<ItemId>>,
    ) -> (World, Entity) {
        let mut world = pond_world(&[(EXTERIOR, piece(POND, 30))], ponds);
        let root = home_root(&world).unwrap();
        let mut fish = world.get_mut::<HomeFish>(root).unwrap();
        fish.points.insert(1, points);
        let player = spawn_player(&mut world, OWNER).unwrap();
        let presence = ScenePresence {
            scene: Entity::PLACEHOLDER,
            scene_id,
            kind: SceneKind::HomeWorld,
        };
        world.entity_mut(player).insert(presence);
        (world, player)
    }

    fn point_info(local_id: u32, fish: &[ItemId]) -> HomeScenePointFishFarmingInfo {
        HomeScenePointFishFarmingInfo {
            scene_id: EXTERIOR.0,
            local_entity_id: local_id,
            fish_id_list: fish.iter().map(|id| id.0).collect(),
            ..HomeScenePointFishFarmingInfo::default()
        }
    }

    fn born(x: f32, yaw: f32) -> HomeCommonPos {
        HomeCommonPos {
            position: Vec3::new(x, 0.0, 0.0),
            rotation: Vec3::new(0.0, yaw, 0.0),
        }
    }

    fn near(got: Vec3, want: Vec3) -> bool {
        (got.x - want.x).abs() < 1e-4
            && (got.y - want.y).abs() < 1e-4
            && (got.z - want.z).abs() < 1e-4
    }

    fn info(guid: u32, fish: &[ItemId]) -> HomeFishFarmingInfo {
        HomeFishFarmingInfo {
            fishpond_guid: guid,
            fish_id_list: fish.iter().map(|id| id.0).collect(),
            ..HomeFishFarmingInfo::default()
        }
    }

    #[test]
    fn every_pond_type_piece_of_the_module_is_a_pond_and_new_ones_start_empty() {
        let module = module_with(&[
            (EXTERIOR, piece(POND, 30)),
            (EXTERIOR, piece(TABLE, 31)),
            (ROOM, piece(TANK, 32)),
        ]);

        let ponds = sync_ponds(&tables(), &module, &BTreeMap::new());

        let expected =
            BTreeMap::from([(30, pond(EXTERIOR, POND, &[])), (32, pond(ROOM, TANK, &[]))]);
        assert_eq!(ponds, expected);
    }

    #[test]
    fn a_pond_keeps_its_fish_a_swapped_piece_empties_and_a_removed_one_goes() {
        let module = module_with(&[
            (EXTERIOR, piece(POND, 30)),
            (EXTERIOR, piece(LAVA_POND, 31)),
        ]);
        let stored = BTreeMap::from([
            (30, pond(EXTERIOR, POND, &[FISH])),
            (31, pond(EXTERIOR, POND, &[FISH])),
            (33, pond(EXTERIOR, POND, &[FISH])),
        ]);

        let ponds = sync_ponds(&tables(), &module, &stored);

        let expected = BTreeMap::from([
            (30, pond(EXTERIOR, POND, &[FISH])),
            (31, pond(EXTERIOR, LAVA_POND, &[])),
        ]);
        assert_eq!(ponds, expected);
    }

    #[test]
    fn the_owner_may_fill_a_pond_and_needs_the_fish_of_every_other_pond_too() {
        let ponds = BTreeMap::from([(31, pond(EXTERIOR, POND, &[FISH]))]);
        let world = pond_world(
            &[(EXTERIOR, piece(POND, 30)), (EXTERIOR, piece(POND, 31))],
            ponds,
        );

        let plan = check_update(&world, OWNER, &info(30, &[FISH, FISH])).unwrap();

        assert_eq!(plan.needed, BTreeMap::from([(FISH, 3)]));
    }

    #[test]
    fn a_fish_update_is_refused_in_official_order() {
        let pieces = [
            (EXTERIOR, piece(POND, 30)),
            (EXTERIOR, piece(TABLE, 31)),
            (ROOM, piece(BARE_TANK, 32)),
            (EXTERIOR, piece(LAVA_POND, 33)),
        ];
        let world = pond_world(&pieces, BTreeMap::new());
        let too_many = vec![FISH; POND_CAPACITY as usize + 1];
        let code = |uid, info: HomeFishFarmingInfo| check_update(&world, uid, &info).unwrap_err();

        assert_eq!(
            code(GUEST, info(30, &[FISH])),
            Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD
        );
        assert_eq!(
            code(OWNER, info(31, &[FISH])),
            Retcode::HOME_FURNITURE_GUID_ERROR
        );
        assert_eq!(code(OWNER, info(32, &[FISH])), Retcode::FAIL);
        assert_eq!(
            code(OWNER, info(30, &too_many)),
            Retcode::HOME_FISH_FARMING_LIMIT
        );
        assert_eq!(
            code(OWNER, info(33, &[FISH])),
            Retcode::HOME_INVALID_CLIENT_PARAM
        );
        assert!(check_update(&world, OWNER, &info(33, &[LAVA_FISH])).is_ok());
    }

    #[test]
    fn a_tank_holds_fish_up_to_its_own_capacity() {
        let world = pond_world(&[(ROOM, piece(TANK, 32))], BTreeMap::new());
        let full = vec![FISH; TANK_CAPACITY as usize];
        let too_many = vec![FISH; TANK_CAPACITY as usize + 1];

        let plan = check_update(&world, OWNER, &info(32, &full)).unwrap();
        let refused = check_update(&world, OWNER, &info(32, &too_many)).unwrap_err();

        assert_eq!(plan.needed, BTreeMap::from([(FISH, TANK_CAPACITY)]));
        assert_eq!(refused, Retcode::HOME_FISH_FARMING_LIMIT);
    }

    #[test]
    fn an_applied_update_fills_the_pond_and_the_notify_lists_every_pond() {
        let world_pieces = [(EXTERIOR, piece(POND, 30)), (ROOM, piece(TANK, 32))];
        let mut world = pond_world(&world_pieces, BTreeMap::new());
        let plan = check_update(&world, OWNER, &info(30, &[FISH])).unwrap();

        apply_update(&mut world, plan);

        let notify = info_notify(&world);
        assert_eq!(
            notify.fish_farming_info_list,
            [info(30, &[FISH]), info(32, &[])]
        );
    }

    #[test]
    fn a_new_layout_drops_a_removed_ponds_fish_and_tells_the_owner() {
        let ponds = BTreeMap::from([(31, pond(EXTERIOR, POND, &[FISH]))]);
        let mut world = pond_world(&[(EXTERIOR, piece(POND, 30))], ponds);
        spawn_player(&mut world, OWNER).unwrap();
        world.resource_mut::<Outbox>().take();

        on_arranged(&mut world);

        let root = home_root(&world).unwrap();
        let stored = &world.get::<HomeFish>(root).unwrap().ponds[&1];
        assert_eq!(*stored, BTreeMap::from([(30, pond(EXTERIOR, POND, &[]))]));
        let sent = world.resource_mut::<Outbox>().take();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].to, Recipient::Player(OWNER));
        assert!(HomeFishFarmingInfoNotify::try_from(sent[0].packet.clone()).is_ok());
    }

    #[test]
    fn born_points_are_all_kept_in_order_when_the_pond_has_no_more() {
        let list = [born(1.0, 0.0), born(2.0, 0.0), born(3.0, 0.0)];
        let mut rng = WorldRng::from_seed(1);

        assert_eq!(pick_born(&mut rng, &list, 3), list);
        assert_eq!(pick_born(&mut rng, &list, 5), list);
        assert!(pick_born(&mut rng, &list, 0).is_empty());
    }

    #[test]
    fn born_points_are_a_sample_in_list_order_when_the_pond_has_more() {
        let list: Vec<HomeCommonPos> = (0..10).map(|x| born(x as f32, 0.0)).collect();
        let mut rng = WorldRng::from_seed(1);

        let picked = pick_born(&mut rng, &list, 4);
        let one = pick_born(&mut rng, &list, 1);

        assert_eq!(picked.len(), 4);
        let xs: Vec<f32> = picked.iter().map(|point| point.position.x).collect();
        assert!(xs.windows(2).all(|pair| pair[0] < pair[1]), "{xs:?}");
        assert_eq!(one.len(), 1);
        assert!(list.contains(&one[0]));
    }

    #[test]
    fn each_fish_lands_on_its_born_point_turned_by_the_ponds_pose() {
        let parent = piece(POND, 30).pose;

        let placed = place_fish(&tables(), &[FISH], parent, &[born(1.0, 30.0)]);

        assert_eq!(placed.len(), 1);
        let (monster_id, pose, _) = placed[0];
        assert_eq!(monster_id, FISH_MONSTER);
        assert!(near(pose.pos, Vec3::new(1.0, 2.0, 2.0)), "{:?}", pose.pos);
        assert!(near(pose.rot, Vec3::new(0.0, 120.0, 0.0)), "{:?}", pose.rot);
    }

    #[test]
    fn a_fish_without_an_animal_row_is_left_out_and_keeps_its_point() {
        let parent = Pose::default();
        let points = [born(1.0, 0.0), born(2.0, 0.0), born(3.0, 0.0)];

        let placed = place_fish(&tables(), &[TABLE, FISH], parent, &points);

        assert_eq!(placed.len(), 1);
        assert!(near(placed[0].1.pos, Vec3::new(2.0, 0.0, 0.0)));
    }

    #[test]
    fn a_full_tank_takes_every_level_in_order_each_point_flipped_under_the_water() {
        let mut rng = WorldRng::from_seed(1);

        let born = pick_tank_born(&mut rng, &tank(), TANK_CAPACITY as usize).unwrap();

        let heights: Vec<f32> = born.iter().map(|point| point.position.y).collect();
        assert_eq!(
            heights,
            [TANK_WATER - 0.5, TANK_WATER - 1.25, TANK_WATER - 2.0]
        );
        assert_eq!(born[1].rotation.y, 180.0);
        assert_eq!(born[1].position.z, 1.5);
    }

    #[test]
    fn a_tank_fish_takes_a_distinct_sampled_level_each() {
        let mut rng = WorldRng::from_seed(1);

        let born = pick_tank_born(&mut rng, &tank(), 2).unwrap();

        assert_eq!(born.len(), 2);
        assert!(born[0].position.y > born[1].position.y, "{born:?}");
    }

    #[test]
    fn a_tank_over_its_capacity_or_without_born_points_places_no_fish() {
        let mut rng = WorldRng::from_seed(1);
        let mut bare = tank();
        bare.fish_born_pos_map.clear();
        let mut empty_level = tank();
        empty_level.fish_born_pos_map.insert(1, Vec::new());

        let full = TANK_CAPACITY as usize;
        assert_eq!(pick_tank_born(&mut rng, &tank(), full + 1), None);
        assert_eq!(pick_tank_born(&mut rng, &bare, 1), None);
        assert_eq!(pick_tank_born(&mut rng, &tank(), 0), None);
        assert_eq!(pick_tank_born(&mut rng, &empty_level, full), None);
    }

    #[test]
    fn a_tank_fish_carries_its_unflipped_height_the_tank_scale_and_its_yaw() {
        let born = HomeCommonPos {
            position: Vec3::new(0.0, TANK_WATER - 0.5, 1.5),
            rotation: Vec3::default(),
        };
        let pose = Pose {
            pos: Vec3::new(1.0, 4.5, 2.0),
            rot: Vec3::new(0.0, 270.0, 0.0),
        };

        let fish = tank_fish(&tank(), &born, pose);

        let want = TankFish {
            distance_from_water: 0.5,
            scale: 0.8,
            initial_rotation_y: 270.0,
            pose_id: TANK_POSE,
        };
        assert_eq!(fish, want);
    }

    #[test]
    fn a_scene_point_update_is_refused_in_official_order() {
        let (mut world, player) = point_world(EXTERIOR, BTreeMap::new(), BTreeMap::new());
        let too_many = vec![FISH; POINT_CAPACITY as usize + 1];
        let code = |world: &World, uid, info: HomeScenePointFishFarmingInfo| {
            check_point_update(world, player, uid, &info).unwrap_err()
        };

        assert_eq!(
            code(&world, GUEST, point_info(FISH_POINT, &[FISH])),
            Retcode::HOME_PLAYER_NOT_IN_SELF_HOME_WORLD
        );
        assert_eq!(code(&world, OWNER, point_info(9, &[FISH])), Retcode::FAIL);
        assert_eq!(
            code(&world, OWNER, point_info(FISH_POINT, &too_many)),
            Retcode::FAIL
        );
        assert_eq!(
            code(&world, OWNER, point_info(FISH_POINT, &[LAVA_FISH])),
            Retcode::HOME_INVALID_CLIENT_PARAM
        );
        assert!(
            check_point_update(&world, player, OWNER, &point_info(FISH_POINT, &[FISH])).is_ok()
        );
        let room = ScenePresence {
            scene: Entity::PLACEHOLDER,
            scene_id: ROOM,
            kind: SceneKind::HomeRoom,
        };
        world.entity_mut(player).insert(room);
        assert_eq!(
            code(&world, OWNER, point_info(FISH_POINT, &[FISH])),
            Retcode::FAIL
        );
        world.entity_mut(player).remove::<ScenePresence>();
        assert_eq!(
            code(&world, OWNER, point_info(FISH_POINT, &[FISH])),
            Retcode::CUR_SCENE_IS_NULL
        );
    }

    #[test]
    fn a_scene_point_update_needs_the_fish_of_every_pond_and_other_point() {
        let ponds = BTreeMap::from([(30, pond(EXTERIOR, POND, &[FISH]))]);
        let points = BTreeMap::from([
            ((EXTERIOR, FISH_POINT), vec![FISH, FISH, FISH]),
            ((EXTERIOR, OTHER_FISH_POINT), vec![FISH]),
        ]);
        let (world, player) = point_world(EXTERIOR, ponds, points);

        let plan = check_point_update(
            &world,
            player,
            OWNER,
            &point_info(FISH_POINT, &[FISH, FISH]),
        )
        .unwrap();

        assert_eq!(plan.needed, BTreeMap::from([(FISH, 4)]));
    }

    #[test]
    fn an_applied_scene_point_update_is_stored_and_notified() {
        let (mut world, player) = point_world(EXTERIOR, BTreeMap::new(), BTreeMap::new());
        let info = point_info(FISH_POINT, &[FISH]);
        let plan = check_point_update(&world, player, OWNER, &info).unwrap();

        apply_point_update(&mut world, plan);

        let root = home_root(&world).unwrap();
        let stored = &world.get::<HomeFish>(root).unwrap().points[&1];
        assert_eq!(stored[&(EXTERIOR, FISH_POINT)], [FISH]);
        assert_eq!(point_info_notify(&world).fish_farming_info_list, [info]);
    }

    #[test]
    fn the_pond_check_counts_the_scene_point_fish() {
        let points = BTreeMap::from([((EXTERIOR, FISH_POINT), vec![FISH])]);
        let (world, _) = point_world(EXTERIOR, BTreeMap::new(), points);

        let plan = check_update(&world, OWNER, &info(30, &[FISH])).unwrap();

        assert_eq!(plan.needed, BTreeMap::from([(FISH, 2)]));
    }
}
