//! With world-play and feature-activity, the electrohercules battle difficulty pick.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::electrohercules::{check_stage, gallery_settled, level_of};
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{
    ElectroherculesBattleSelectDifficultyReq, ElectroherculesBattleSelectDifficultyRsp,
};
use open_shen_types::Retcode;
use open_shen_world_group::consts::EventType;
use open_shen_world_play::gallery::electrohercules::init_detail;
use open_shen_world_play::gallery::{prepare_for, raise_on_control_group};
use open_shen_world_play::{GalleryId, GallerySettled, SettleDetail};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::scene::players_in_scene;
use open_shen_world_scene::world::WorldState;
use tracing::debug;

use super::arena_challenge::in_own_single_world;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(select_difficulty);
    r.on_event(on_gallery_settled);
}

/// Official `onElectroherculesBattleSelectDifficultyReq`; the 7.2 client has no command id for it.
fn select_difficulty(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ElectroherculesBattleSelectDifficultyReq,
) -> ElectroherculesBattleSelectDifficultyRsp {
    let prepared = prepare(world, ctx, req.stage_id, req.difficulty);
    if let Err(retcode) = prepared {
        debug!(
            "{} cannot pick difficulty {} of stage {}: {retcode:?}",
            ctx.uid, req.difficulty, req.stage_id
        );
    }

    ElectroherculesBattleSelectDifficultyRsp {
        retcode: prepared.err().unwrap_or(Retcode::SUCC).0,
        gallery_id: prepared.unwrap_or(0),
        difficulty: req.difficulty,
        stage_id: req.stage_id,
        ..ElectroherculesBattleSelectDifficultyRsp::default()
    }
}

/// Official `selectGalleryDifficulty`: the control group's Lua starts the prepared gallery.
fn prepare(
    world: &mut World,
    ctx: &HandlerCtx,
    stage_id: u32,
    difficulty: u32,
) -> Result<u32, Retcode> {
    check_stage(world, ctx.player, stage_id)?;
    let mode = world.resource::<WorldState>().mode;
    in_own_single_world(*world.resource::<WorldOwner>(), mode, ctx.uid)?;
    let level = level_of(world, stage_id, difficulty)?;
    let gallery_id = level.gallery_id;
    let scene = world
        .get::<ScenePresence>(ctx.player)
        .map(|presence| presence.scene);
    let scene = scene.ok_or(Retcode::FAIL)?;

    let players = players_in_scene(world, scene);
    let gallery = prepare_for(world, scene, GalleryId(gallery_id), players).map_err(|error| {
        debug!("electrohercules gallery {gallery_id} not prepared: {error}");
        Retcode::FAIL
    })?;
    init_detail(world, gallery, stage_id, level.level_id, difficulty)?;
    let evt = ScriptEvent {
        param1: gallery_id.into(),
        param2: difficulty.into(),
        uid: Some(ctx.uid),
        ..ScriptEvent::default()
    };
    raise_on_control_group(world, gallery, EventType::SelectDifficulty, evt);

    Ok(gallery_id)
}

/// Official raises the settle on the gallery's owner, whose activity runs its own checks.
fn on_gallery_settled(world: &mut World, event: &GallerySettled) {
    let SettleDetail::Electrohercules(settle) = event.result.detail else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let mode = world.resource::<WorldState>().mode;
    let world_check = in_own_single_world(*world.resource::<WorldOwner>(), mode, event.uid);
    let (stage, level, time) = (settle.stage_id, settle.level_id, settle.finish_time);
    gallery_settled(world, player, stage, level, time, world_check);
}
