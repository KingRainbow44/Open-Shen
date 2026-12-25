//! The assumed post-3.4 vehicle and train exec intents, run on world-gadget's gadgets.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_quest::exec::state::ExecState;
use open_shen_player_quest::intent::{
    Boarding, ClearVehicle, ExitVehicle, ScenePoint, ShowTrainFigure, SpawnVehicle,
};
use open_shen_types::Vec3;
use open_shen_world_gadget::snezhnaya_train::figures::{TrainFigures, show_figure};
use open_shen_world_gadget::vehicle::{
    DRIVER_SEAT, QuestVehicle, clear_owned_vehicles, enter, exit, riding,
};
use open_shen_world_gadget::{Gadget, VehicleSpawn, create_player_vehicle};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::scene::{dummy_point, scene_entity};
use open_shen_world_scene::team::current_avatar;
use tracing::{debug, warn};

use super::exec::own_world;

const VEHICLE_CONFIG: &str = "CONST_VALUE_VEHICLE_CONFIG";

/// Inferred: slot 0 of the vehicle config holds the enter distance.
const ENTER_SLOT: usize = 0;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_intent(spawn_vehicle);
    r.on_intent(exit_vehicle);
    r.on_intent(clear_vehicle);
    r.on_intent(show_train_figure);
    r.init_world(|world, _| {
        world.insert_resource(TrainFigures(|world, player| {
            let state = world.get::<ExecState>(player);
            state.map_or_else(BTreeSet::new, |state| state.train_figures.clone())
        }));
    });
}

/// The player's own train, whoever's world they called it in.
fn show_train_figure(world: &mut World, intent: ShowTrainFigure) {
    if let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) {
        show_figure(world, player, intent.figure, intent.is_shown);
    }
}

/// Boarding needs the player within the enter distance.
///
/// The vehicle stands, unsaved, either way.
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
    world.entity_mut(vehicle).insert(QuestVehicle);

    if intent.boarding == Boarding::Empty {
        return;
    }

    seat_if_near(world, &intent, player, vehicle, pos);
}

/// Seats the player in the driver seat when they stand in the scene within the enter distance.
fn seat_if_near(
    world: &mut World,
    intent: &SpawnVehicle,
    player: Entity,
    vehicle: Entity,
    pos: Vec3,
) {
    let here = world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| presence.scene_id == intent.scene_id);
    if !here {
        debug!("{intent:?}: the player stands in another scene, so stays on foot");
        return;
    }

    if !in_reach(world, player, pos) {
        debug!("{intent:?}: the player stands past the enter distance, so stays on foot");
        return;
    }

    if let Err(retcode) = enter(world, vehicle, player, DRIVER_SEAT) {
        warn!("{intent:?}: the player is not seated: {retcode:?}");
    }
}

fn in_reach(world: &World, player: Entity, vehicle_pos: Vec3) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let max_m = data.item().const_values.u32_at(VEHICLE_CONFIG, ENTER_SLOT);
    let avatar_pos = current_avatar(world, player)
        .and_then(|avatar| world.get::<Transform>(avatar))
        .map(|at| at.pos);

    avatar_pos.is_some_and(|avatar_pos| within_enter_distance(avatar_pos, vehicle_pos, max_m))
}

/// The enter distance check, in 3D.
///
/// A pack without the const skips it.
fn within_enter_distance(avatar_pos: Vec3, vehicle_pos: Vec3, max_m: Option<u32>) -> bool {
    max_m.is_none_or(|max_m| avatar_pos.distance(vehicle_pos) <= max_m as f32)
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
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }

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

/// A scene not loaded still loses the saved vehicles of the gadget.
fn clear_vehicle(world: &mut World, intent: ClearVehicle) {
    if !own_world(world, intent.uid) {
        debug!("{intent:?} outside the player's own world, ignored");
        return;
    }
    clear_owned_vehicles(world, intent.uid, intent.scene_id, intent.gadget_id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_driver_past_the_enter_distance_is_not_seated() {
        let vehicle = Vec3::new(734.5, 268.5, 13724.5);
        let at = |metres: f32| Vec3::new(vehicle.x + metres, vehicle.y, vehicle.z);

        assert!(within_enter_distance(at(29.0), vehicle, Some(30)));
        assert!(!within_enter_distance(at(31.0), vehicle, Some(30)));
        assert!(within_enter_distance(at(500.0), vehicle, None));
    }
}
