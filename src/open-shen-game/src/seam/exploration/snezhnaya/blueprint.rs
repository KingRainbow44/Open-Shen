//! Blueprints a player copies off an ice creature nearby, theirs until they walk off from it.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::ice_creature::build::Blueprint;
use open_shen_types::GadgetId;
use open_shen_world_ability::exec::lua::UnscriptedLuaCall;
use open_shen_world_ability::grant::group::teams_of;
use open_shen_world_ability::values::set_server_global_value;
use open_shen_world_gadget::gadget::Gadget;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::ids::entity_by_id;
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::world::WorldState;
use tracing::{debug, warn};

/// What each 7.3 prototype calls on its group as a player copies it.
const UNLOCK: &str = "SLC_IceCreature_UnlockTemp";

/// The gadget id's low and high 16 bits, as a float can't hold it whole.
const TEAM_KEYS: [&str; 2] = [
    "SGV_TemporaryIceCreature_Unlock_ID_0",
    "SGV_TemporaryIceCreature_Unlock_ID_1",
];

/// Inferred, as no 7.3 table names the distance.
const REACH_M: f32 = 100.0;

const SWEEP: Duration = Duration::from_secs(5);

/// On the player, runtime only: the timer that watches how far they went.
#[derive(Component, Clone, Copy, Debug)]
struct SweepTimer(TimerId);

pub(super) fn register(r: &mut Registrar) {
    r.on_event(copied);
    r.on_event(scene_left);
}

/// Only the world's owner builds, so the copy is theirs.
fn copied(world: &mut World, event: &UnscriptedLuaCall) {
    let UnscriptedLuaCall(call) = event;
    if call.function != UNLOCK {
        return;
    }

    let owner = world.resource::<WorldState>().owner;
    if call.uid.is_some_and(|uid| uid != owner) {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };
    let prototype = entity_by_id(world, call.scene, call.source_id);
    let Some(blueprint) = prototype.and_then(|prototype| blueprint_of(world, player, prototype))
    else {
        return debug!("{owner}: {UNLOCK} names no ice creature prototype");
    };

    show(world, player, blueprint.gadget);
    world.entity_mut(player).insert(blueprint);
    watch(world, player);
}

fn blueprint_of(world: &World, player: Entity, prototype: Entity) -> Option<Blueprint> {
    let id = world.get::<Gadget>(prototype)?.gadget_id;
    let data = &world.resource::<GameData>().0;
    let tables = &data.gadget().ice_creatures;
    // Some creatures of the world offer their own blueprint, with no prototype.
    let gadget = tables
        .prototypes
        .get(id)
        .map(|row| row.gadget_id)
        .or_else(|| tables.creature_of(id).map(|_| id))?;

    Some(Blueprint {
        gadget,
        scene: world.get::<ScenePresence>(player)?.scene_id,
        pos: world.get::<Transform>(prototype)?.pos,
    })
}

/// Gadget 0 shows that none is held.
fn show(world: &mut World, player: Entity, gadget: GadgetId) {
    let halves = [gadget.0 & 0xFFFF, gadget.0 >> 16];
    for team in teams_of(world, player) {
        for (key, half) in TEAM_KEYS.into_iter().zip(halves) {
            set_server_global_value(world, team, key, half as f32);
        }
    }
}

fn watch(world: &mut World, player: Entity) {
    if world.get::<SweepTimer>(player).is_some() {
        return;
    }

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: SWEEP,
        repeat: Repeat::Every(SWEEP),
        owner: player,
        callback: sweep,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(id) => {
            world.entity_mut(player).insert(SweepTimer(id));
        }
        Err(error) => warn!("ice creature blueprint not watched: {error}"),
    }
}

fn sweep(world: &mut World, fired: Fired) {
    let player = fired.owner;
    let Some(blueprint) = world.get::<Blueprint>(player).copied() else {
        return;
    };

    let at = current_avatar(world, player).and_then(|avatar| world.get::<Transform>(avatar));
    if at.is_some_and(|at| at.pos.distance(blueprint.pos) > REACH_M) {
        drop_blueprint(world, player);
    }
}

fn scene_left(world: &mut World, event: &LeftScene) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        drop_blueprint(world, player);
    }
}

fn drop_blueprint(world: &mut World, player: Entity) {
    if world.entity_mut(player).take::<Blueprint>().is_none() {
        return;
    }
    if let Some(timer) = world.entity_mut(player).take::<SweepTimer>() {
        cancel(world, timer.0);
    }
    show(world, player, GadgetId(0));
}
