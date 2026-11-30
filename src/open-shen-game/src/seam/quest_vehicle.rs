//! The assumed post-3.4 vehicle exec intents, run on world-gadget's player vehicles.

use open_shen_ecs::prelude::*;
use open_shen_player_quest::intent::{
    Boarding, ClearVehicle, ExitVehicle, ScenePoint, SpawnVehicle,
};
use open_shen_types::Vec3;
use open_shen_world_gadget::vehicle::{clear_owned_vehicles, enter, exit, riding};
use open_shen_world_gadget::{Gadget, VehicleSpawn, create_player_vehicle};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::scene::{dummy_point, scene_entity};
use tracing::{debug, warn};

use super::quest_exec::own_world;

pub(super) fn register(r: &mut Registrar) {
    r.on_intent(spawn_vehicle);
    r.on_intent(exit_vehicle);
    r.on_intent(clear_vehicle);
}

/// Boarding needs the player standing in the vehicle's scene; the vehicle stands either way.
fn spawn_vehicle(world: &mut World, intent: SpawnVehicle) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };
    let Some(scene) = scene_entity(world, intent.scene_id) else {
        debug!("{intent:?} with its scene not loaded, ignored");
        return;
    };
    let Some((pos, rot)) = pose(world, &intent) else {
        warn!("{intent:?} names no dummy point of its scene, ignored");
        return;
    };

    let spawn = VehicleSpawn {
        scene,
        owner: intent.uid,
        gadget_id: intent.gadget_id,
        pos,
        rot,
    };
    let vehicle = match create_player_vehicle(world, spawn) {
        Ok(vehicle) => vehicle,
        Err(error) => {
            warn!("{intent:?} refused: {error}");
            return;
        }
    };
    if intent.boarding == Boarding::Empty {
        return;
    }

    let here = world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| presence.scene_id == intent.scene_id);
    if !here {
        debug!("{intent:?}: the player stands in another scene, so stays on foot");
        return;
    }
    if let Err(retcode) = enter(world, vehicle, player, 0) {
        warn!("{intent:?}: the player is not seated: {retcode:?}");
    }
}

fn pose(world: &World, intent: &SpawnVehicle) -> Option<(Vec3, Vec3)> {
    match &intent.point {
        ScenePoint::Named(name) => {
            let point = dummy_point(world, intent.scene_id, name)?;
            Some((point.pos, point.rot))
        }
        ScenePoint::Placed { pos, rot } => Some((*pos, rot.unwrap_or_default())),
    }
}

fn exit_vehicle(world: &mut World, intent: ExitVehicle) {
    let Some((vehicle, _)) = riding(world, intent.uid) else {
        return;
    };
    let ridden = world.get::<Gadget>(vehicle).map(|gadget| gadget.gadget_id);
    if intent
        .gadget_id
        .is_some_and(|wanted| ridden != Some(wanted))
    {
        debug!("{intent:?}: the player rides another vehicle, kept");
        return;
    }
    if let Err(retcode) = exit(world, vehicle, intent.uid) {
        warn!("{intent:?} refused: {retcode:?}");
    }
}

fn clear_vehicle(world: &mut World, intent: ClearVehicle) {
    let Some(scene) = scene_entity(world, intent.scene_id) else {
        debug!("{intent:?} with its scene not loaded, nothing to clear");
        return;
    };
    clear_owned_vehicles(world, scene, intent.uid, intent.gadget_id);
}
