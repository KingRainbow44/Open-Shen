//! 039's climate meter onto 054's props, 042's team buffs and the area play notify.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::{prop, set_prop};
use open_shen_player_core::scene_progress::is_point_unlocked;
use open_shen_player_quest::{QuestTrigger, trigger};
use open_shen_types::{PointId, SceneId};
use open_shen_world_combat::{BuffId, TeamBuffs, add_team_buff, del_team_buff_id};
use open_shen_world_scene::area_play::{
    notify_area_play, on_climate_area_changed, on_climate_type_changed,
};
use open_shen_world_scene::climate::{ClimateMeter, TransCandidate, rates, trans_target};
use open_shen_world_scene::config::WorldSceneConfig;
use open_shen_world_scene::enter::{TransferDest, begin_transfer};
use open_shen_world_scene::events::{
    ClimateAreaChanged, ClimateChanged, ClimateMeterFull, ClimateTypeChanged, EnteredScene,
};
use open_shen_world_scene::location::PlayerLocation;
use tracing::warn;

use crate::login::burst::RANK_SCENE;

pub(super) fn register(r: &mut Registrar) {
    r.on_player(PlayerPhase::Spawned, restore_meter);
    r.on_event(climate_changed);
    r.on_event(climate_buffs_on_entered_scene);
    r.on_event(climate_meter_full);
    r.on_event(area_play_on_climate_area);
    r.on_event(area_play_on_climate_type);
    r.login_notify(RANK_SCENE, notify_area_play);
}

fn area_play_on_climate_area(world: &mut World, event: &ClimateAreaChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    on_climate_area_changed(world, player, event.area_type);
}

fn area_play_on_climate_type(world: &mut World, event: &ClimateTypeChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    on_climate_type_changed(world, player, event.climate_type);
}

/// `ClimateAreaChanged` follows `ClimateChanged`, so `CUR_CLIMATE` reads the new area props.
pub(super) fn register_quest(r: &mut Registrar) {
    r.on_event(climate_area_changed);
}

fn climate_area_changed(world: &mut World, event: &ClimateAreaChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    trigger(world, player, QuestTrigger::ClimateArea);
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

/// Official `checkTransferPlayerOnTransClimateFull`: off to the area's best trans point.
fn climate_meter_full(world: &mut World, event: &ClimateMeterFull) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(pos) = world.get::<PlayerLocation>(player).map(|at| at.pos) else {
        return;
    };

    let candidates = trans_candidates(world, player, event.scene_id, event.area_id);
    let Some(point_id) = trans_target(&candidates, pos) else {
        return warn!(
            "climate area {} of scene {} has no trans point",
            event.area_id, event.scene_id.0
        );
    };
    let dest = TransferDest::Point {
        scene_id: event.scene_id,
        point_id,
    };
    if let Err(retcode) = begin_transfer(world, player, dest, event.reason) {
        warn!(
            "trans climate move of {} to point {} refused: {retcode:?}",
            event.uid, point_id.0
        );
    }
}

/// The area's trans points in file order; a point with no config is skipped, as official.
fn trans_candidates(
    world: &World,
    player: Entity,
    scene: SceneId,
    area: u32,
) -> Vec<TransCandidate> {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.scene();
    let shape = tables
        .climate_areas
        .get(&scene)
        .and_then(|file| file.shapes.get(&area));
    let Some(shape) = shape else {
        return Vec::new();
    };
    let points = tables.points.get(&scene);
    let owner = super::scene::owner_or(world, player);

    let mut candidates = Vec::new();
    for &id in &shape.trans_points {
        let point = PointId(id);
        let Some(config) = points.and_then(|points| points.get(point)) else {
            warn!("trans point {id} of scene {} has no config", scene.0);
            continue;
        };
        candidates.push(TransCandidate {
            point,
            pos: config.pos,
            unlocked: is_point_unlocked(world, owner, scene, point),
        });
    }

    candidates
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
    let buffs = meter.server_buffs(rates(world));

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
