//! 039's climate meter onto 054's props and 042's team buffs, official `PlayerBasicComp`'s sends.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::{prop, set_prop};
use open_shen_world_combat::{BuffId, TeamBuffs, add_team_buff, del_team_buff_id};
use open_shen_world_scene::climate::{ClimateMeter, rates};
use open_shen_world_scene::config::WorldSceneConfig;
use open_shen_world_scene::events::{ClimateChanged, EnteredScene};
use tracing::warn;

pub(super) fn register(r: &mut Registrar) {
    r.on_player(PlayerPhase::Spawned, restore_meter);
    r.on_event(climate_changed);
    r.on_event(climate_buffs_on_entered_scene);
}

fn enabled(world: &World) -> bool {
    world.resource::<WorldSceneConfig>().climate_meter
}

/// The four props carry the meter across logins.
fn restore_meter(world: &mut World, player: Entity) {
    if !enabled(world) {
        return;
    }

    let code = |climate_prop| u32::try_from(prop(world, player, climate_prop)).unwrap_or(0);
    let meter = ClimateMeter::restored(
        code(PlayerProp::CurClimateType),
        prop(world, player, PlayerProp::CurClimateMeter),
        code(PlayerProp::CurClimateAreaId),
        code(PlayerProp::CurClimateAreaClimateType),
    );
    world.entity_mut(player).insert(meter);
}

fn climate_changed(world: &mut World, event: &ClimateChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(meter) = world.get::<ClimateMeter>(player).cloned() else {
        return;
    };

    set_prop(
        world,
        player,
        PlayerProp::CurClimateMeter,
        meter.meter_prop(),
    );
    set_prop(
        world,
        player,
        PlayerProp::CurClimateType,
        meter.climate_type.into(),
    );
    set_prop(
        world,
        player,
        PlayerProp::CurClimateAreaId,
        meter.area_id.into(),
    );
    let area_type = meter.area_type.into();
    set_prop(
        world,
        player,
        PlayerProp::CurClimateAreaClimateType,
        area_type,
    );

    refresh_buffs(world, player, &meter);
}

/// Official `onPostEnterSceneEvent`.
fn climate_buffs_on_entered_scene(world: &mut World, event: &EnteredScene) {
    if !enabled(world) {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(meter) = world.get::<ClimateMeter>(player).cloned() else {
        return;
    };

    refresh_buffs(world, player, &meter);
}

/// Official `refreshCurrentClimateServerBuffs`: drop the held deleted ones, add the missing ones.
fn refresh_buffs(world: &mut World, player: Entity, meter: &ClimateMeter) {
    let buffs = meter.server_buffs(rates());

    for id in buffs.del {
        if holds(world, player, id) {
            del_team_buff_id(world, player, BuffId(id));
        }
    }
    for id in buffs.add {
        if holds(world, player, id) {
            continue;
        }
        if let Err(error) = add_team_buff(world, player, BuffId(id), 0) {
            warn!("climate team buff {id} not added: {error}");
        }
    }
}

fn holds(world: &World, player: Entity, id: u32) -> bool {
    let team = world.get::<TeamBuffs>(player);
    team.is_some_and(|team| team.iter().any(|buff| buff.id == BuffId(id)))
}
