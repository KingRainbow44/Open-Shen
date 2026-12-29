//! The owner's vehicles leave with the save, back with the scene.

use std::collections::BTreeMap;

use open_shen_common::proto::VecBin;
use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::{GadgetId, SceneId, Uid, Vec3};
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::info::ServerEntity;
use open_shen_world_scene::scene::SceneRoot;
use tracing::debug;

use crate::gadget::Gadget;
use crate::proto::{OwnerVehiclesCompBin, SceneVehiclePartBin, SceneVehiclesPartBin};
use crate::vehicle::{LeavesUnridden, QuestVehicle, Vehicle, VehicleSpawn, create_player_vehicle};

pub const OWNER_VEHICLES: PersistEntry = PersistEntry {
    tag: "world-gadget/vehicles",
    scope: PersistScope::WorldOwner,
    schema: SchemaVersion(1),
    steps: &[],
    changed: vehicles_changed,
    save,
    load,
};

/// On the world owner: the saved vehicles of each scene not spawned since the load.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct SavedVehicles(pub BTreeMap<SceneId, Vec<SavedVehicle>>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedVehicle {
    pub gadget_id: GadgetId,
    pub pos: Vec3,
    pub rot: Vec3,
}

/// A scene spawning with its owner in the world gets them back.
pub(crate) fn restore_on_spawned(world: &mut World, scene: Entity, kind: ServerEntity) {
    if kind != ServerEntity::Scene {
        return;
    }

    let Some(root) = world.get::<SceneRoot>(scene).copied() else {
        return;
    };

    let Some(owner) = world.resource::<PlayerIndex>().get(root.owner) else {
        return;
    };

    let Some(vehicles) = take_saved(world, owner, root.id) else {
        return;
    };

    for saved in vehicles {
        let spawn = VehicleSpawn {
            scene,
            owner: root.owner,
            gadget_id: saved.gadget_id,
            pos: saved.pos,
            rot: saved.rot,
        };
        if let Err(error) = create_player_vehicle(world, spawn) {
            debug!(
                "{} gets no vehicle {} back in {}: {error}",
                root.owner, saved.gadget_id, root.id
            );
        }
    }
}

/// Untouched when `scene_id` has nothing saved, so the save part stays clean.
fn take_saved(world: &mut World, owner: Entity, scene_id: SceneId) -> Option<Vec<SavedVehicle>> {
    let mut saved = world.get_mut::<SavedVehicles>(owner)?;
    if !saved.0.contains_key(&scene_id) {
        return None;
    }

    saved.0.remove(&scene_id)
}

/// Untouched unless an entry goes, so the save part stays clean.
pub(crate) fn forget_saved(world: &mut World, owner: Uid, scene_id: SceneId, gadget_id: GadgetId) {
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };

    let held = world
        .get::<SavedVehicles>(player)
        .and_then(|saved| saved.0.get(&scene_id))
        .is_some_and(|vehicles| vehicles.iter().any(|saved| saved.gadget_id == gadget_id));
    if !held {
        return;
    }

    let Some(mut saved) = world.get_mut::<SavedVehicles>(player) else {
        return;
    };

    let vehicles = saved.0.entry(scene_id).or_default();
    vehicles.retain(|saved| saved.gadget_id != gadget_id);
    if vehicles.is_empty() {
        saved.0.remove(&scene_id);
    }
}

/// The owner's vehicles in player scenes.
fn live_vehicles(world: &World, owner: Uid) -> Vec<(SceneId, Entity)> {
    let Some(mut vehicles) = world.try_query::<(Entity, &Vehicle, &InScene)>() else {
        return Vec::new();
    };

    let mut live: Vec<(SceneId, Entity)> = vehicles
        .iter(world)
        .filter(|(_, vehicle, _)| vehicle.owner == Some(owner))
        .filter(|(entity, _, _)| {
            world.get::<QuestVehicle>(*entity).is_none()
                && world.get::<LeavesUnridden>(*entity).is_none()
        })
        .filter_map(|(entity, _, in_scene)| {
            let root = world.get::<SceneRoot>(in_scene.scene)?;
            root.kind.is_player_scene().then_some((root.id, entity))
        })
        .collect();

    live.sort();

    live
}

fn root_vehicles(cx: &SaveCx) -> Vec<(SceneId, Entity)> {
    cx.root()
        .get::<PlayerUid>()
        .map(|uid| live_vehicles(cx.world(), uid.0))
        .unwrap_or_default()
}

/// Both are asked on every call, so the vehicle list is recorded for the next one.
fn vehicles_changed(cx: &DirtyCx) -> bool {
    let vehicles: Vec<Entity> = root_vehicles(cx.save_cx())
        .into_iter()
        .map(|(_, vehicle)| vehicle)
        .collect();
    let moved = changed_on_entities::<Transform>(cx, &vehicles);
    let restored = changed_on_root::<SavedVehicles>(cx);

    moved | restored
}

/// The live vehicles of each spawned scene, the saved ones of every other.
fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let mut scenes = cx
        .root()
        .get::<SavedVehicles>()
        .cloned()
        .unwrap_or_default()
        .0;
    for (scene_id, vehicle) in root_vehicles(cx) {
        if let Some(saved) = saved_vehicle(cx.world(), vehicle) {
            scenes.entry(scene_id).or_default().push(saved);
        }
    }

    for vehicles in scenes.values_mut() {
        vehicles.sort_by_key(|saved| saved.gadget_id);
    }

    to_bin(&scenes).encode(out);

    Ok(())
}

fn saved_vehicle(world: &World, vehicle: Entity) -> Option<SavedVehicle> {
    let gadget_id = world.get::<Gadget>(vehicle)?.gadget_id;
    let at = world.get::<Transform>(vehicle)?;

    Some(SavedVehicle { gadget_id, pos: at.pos, rot: at.rot })
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let saved = from_bin(OwnerVehiclesCompBin::decode(bytes)?);
    let root = cx.root();
    cx.world().entity_mut(root).insert(saved);

    Ok(())
}

fn to_bin(scenes: &BTreeMap<SceneId, Vec<SavedVehicle>>) -> OwnerVehiclesCompBin {
    let vehicle_bin = |saved: &SavedVehicle| SceneVehiclePartBin {
        config_id: saved.gadget_id.0,
        cur_pos: Some(VecBin::from(saved.pos)),
        cur_rot: Some(VecBin::from(saved.rot)),
        ..SceneVehiclePartBin::default()
    };
    let scene_bin = |vehicles: &Vec<SavedVehicle>| SceneVehiclesPartBin {
        vehicle_list: vehicles.iter().map(vehicle_bin).collect(),
        ..SceneVehiclesPartBin::default()
    };

    OwnerVehiclesCompBin {
        scenes: scenes
            .iter()
            .filter(|(_, vehicles)| !vehicles.is_empty())
            .map(|(scene_id, vehicles)| (scene_id.0, scene_bin(vehicles)))
            .collect(),
        ..OwnerVehiclesCompBin::default()
    }
}

fn from_bin(bin: OwnerVehiclesCompBin) -> SavedVehicles {
    let vehicle = |part: SceneVehiclePartBin| SavedVehicle {
        gadget_id: GadgetId(part.config_id),
        pos: part.cur_pos.map(Vec3::from).unwrap_or_default(),
        rot: part.cur_rot.map(Vec3::from).unwrap_or_default(),
    };
    let scenes = bin
        .scenes
        .into_iter()
        .map(|(scene_id, part)| {
            let vehicles = part.vehicle_list.into_iter().map(vehicle).collect();
            (SceneId(scene_id), vehicles)
        })
        .collect();

    SavedVehicles(scenes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{BIG_WORLD, GUEST, Harness, OWNER, SKIFF};
    use crate::vehicle::{DRIVER_SEAT, clear_owned_vehicles, enter};

    const SUMMONED_AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const SAILED_TO: Vec3 = Vec3::new(180.0, 1.0, 160.0);
    const SAILED_ROT: Vec3 = Vec3::new(0.0, 245.0, 0.0);

    fn summon(harness: &mut Harness, scene: Entity, owner: Uid) -> Entity {
        let spawn = VehicleSpawn {
            scene,
            owner,
            gadget_id: SKIFF,
            pos: SUMMONED_AT,
            rot: Vec3::ZERO,
        };
        create_player_vehicle(&mut harness.world, spawn).unwrap()
    }

    fn sail(harness: &mut Harness, vehicle: Entity) {
        let mut transform = harness.world.get_mut::<Transform>(vehicle).unwrap();
        transform.pos = SAILED_TO;
        transform.rot = SAILED_ROT;
    }

    fn sailed_skiff() -> SavedVehicle {
        SavedVehicle { gadget_id: SKIFF, pos: SAILED_TO, rot: SAILED_ROT }
    }

    fn vehicles(harness: &mut Harness) -> Vec<(Entity, Vehicle)> {
        let mut query = harness.world.query::<(Entity, &Vehicle)>();
        query
            .iter(&harness.world)
            .map(|(entity, vehicle)| (entity, vehicle.clone()))
            .collect()
    }

    /// The owner's save after summoning a skiff and sailing it, a periodic save between.
    fn saved_after_sailing() -> SaveEnvelope {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let skiff = summon(&mut harness, scene, OWNER);
        harness.snapshot(OWNER);
        sail(&mut harness, skiff);

        harness.log_out_saved(OWNER)
    }

    #[test]
    fn the_owners_vehicle_comes_back_where_it_was_left_when_its_scene_spawns() {
        let envelope = saved_after_sailing();
        let mut harness = Harness::new(&[]);
        harness.restore_owner(&envelope);

        let scene = harness.big_world();

        let restored = vehicles(&mut harness);
        assert_eq!(restored.len(), 1);
        let (skiff, vehicle) = &restored[0];
        assert_eq!(vehicle.owner, Some(OWNER));
        assert_eq!(harness.world.get::<InScene>(*skiff).unwrap().scene, scene);
        let at = harness.world.get::<Transform>(*skiff).unwrap();
        assert_eq!((at.pos, at.rot), (SAILED_TO, SAILED_ROT));
        let owner = harness.player(OWNER);
        let left = harness.world.get::<SavedVehicles>(owner).unwrap();
        assert!(left.0.is_empty());
    }

    #[test]
    fn a_saved_vehicle_stays_in_the_save_until_its_scene_spawns() {
        let envelope = saved_after_sailing();
        let mut harness = Harness::new(&[]);
        harness.restore_owner(&envelope);

        let again = harness.log_out_saved(OWNER);
        let mut reloaded = Harness::new(&[]);
        reloaded.restore_owner(&again);

        let owner = reloaded.player(OWNER);
        let saved = reloaded.world.get::<SavedVehicles>(owner).unwrap();
        assert_eq!(saved.0, BTreeMap::from([(BIG_WORLD, vec![sailed_skiff()])]));
    }

    #[test]
    fn a_quest_vehicle_stays_out_of_the_owners_save() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let skiff = summon(&mut harness, scene, OWNER);
        harness.world.entity_mut(skiff).insert(QuestVehicle);

        let envelope = harness.log_out_saved(OWNER);
        let mut reloaded = Harness::new(&[]);
        reloaded.restore_owner(&envelope);

        let owner = reloaded.player(OWNER);
        let saved = reloaded.world.get::<SavedVehicles>(owner);
        assert!(saved.is_none_or(|saved| saved.0.is_empty()));
    }

    #[test]
    fn a_ridden_vehicle_that_leaves_unridden_stays_out_of_the_owners_save() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, SUMMONED_AT);
        let mount = summon(&mut harness, scene, OWNER);
        harness.world.entity_mut(mount).insert(LeavesUnridden);
        let owner = harness.player(OWNER);
        enter(&mut harness.world, mount, owner, DRIVER_SEAT).unwrap();

        let envelope = harness.log_out_saved(OWNER);
        let mut reloaded = Harness::new(&[]);
        reloaded.restore_owner(&envelope);

        let owner = reloaded.player(OWNER);
        let saved = reloaded.world.get::<SavedVehicles>(owner);
        assert!(saved.is_none_or(|saved| saved.0.is_empty()));
    }

    #[test]
    fn clearing_forgets_the_owners_saved_vehicles_of_that_gadget() {
        let envelope = saved_after_sailing();
        let mut harness = Harness::new(&[]);
        harness.restore_owner(&envelope);

        clear_owned_vehicles(&mut harness.world, OWNER, BIG_WORLD, SKIFF);

        let owner = harness.player(OWNER);
        let saved = harness.world.get::<SavedVehicles>(owner).unwrap();
        assert!(saved.0.is_empty());
    }

    #[test]
    fn a_guests_vehicle_stays_out_of_the_owners_save() {
        let mut harness = Harness::new(&[]);
        harness.add_guest();
        let scene = harness.big_world();
        summon(&mut harness, scene, GUEST);
        let skiff = summon(&mut harness, scene, OWNER);
        sail(&mut harness, skiff);

        let envelope = harness.log_out_saved(OWNER);
        let mut reloaded = Harness::new(&[]);
        reloaded.restore_owner(&envelope);

        let owner = reloaded.player(OWNER);
        let saved = reloaded.world.get::<SavedVehicles>(owner).unwrap();
        assert_eq!(saved.0, BTreeMap::from([(BIG_WORLD, vec![sailed_skiff()])]));
    }
}
