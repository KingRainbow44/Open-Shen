//! With world-play and feature-activity, the buoyant combat gallery start and its settle stop.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivitySettled;
use open_shen_feature_activity::buoyant_combat::{
    check_gallery, difficulty_levels, level_galleries,
};
use open_shen_feature_activity::dungeon_context::opening_of_type;
use open_shen_proto::game::{StartBuoyantCombatGalleryReq, StartBuoyantCombatGalleryRsp};
use open_shen_resources::NewActivityType;
use open_shen_types::Retcode;
use open_shen_world_play::gallery::{find, start_for, stop};
use open_shen_world_play::{GalleryId, StopReason};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::world::WorldState;
use tracing::debug;

use super::arena_challenge::in_own_single_world;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(start_buoyant_combat_gallery);
    r.on_event(activity_settled);
}

/// Official `onStartBuoyantCombatGalleryReq`; the 7.2 client has no command id for it.
fn start_buoyant_combat_gallery(
    world: &mut World,
    ctx: &HandlerCtx,
    req: StartBuoyantCombatGalleryReq,
) -> StartBuoyantCombatGalleryRsp {
    let echoed = opening_of_type(world, ctx.player, NewActivityType::BuoyantCombat).is_some();
    let started = start(world, ctx, req.gallery_id, req.gallery_level);
    if let Err(retcode) = started {
        debug!(
            "{} cannot start buoyant combat gallery {}: {retcode:?}",
            ctx.uid, req.gallery_id
        );
    }

    StartBuoyantCombatGalleryRsp {
        retcode: started.err().unwrap_or(Retcode::SUCC).0,
        gallery_id: if echoed { req.gallery_id } else { 0 },
        gallery_level: if echoed { req.gallery_level } else { 0 },
        ..StartBuoyantCombatGalleryRsp::default()
    }
}

/// Official `startBuoyantCombatGallery`; the level is checked before the start, not after it.
fn start(world: &mut World, ctx: &HandlerCtx, gallery_id: u32, level: u32) -> Result<(), Retcode> {
    check_gallery(world, ctx.player, gallery_id)?;
    let mode = world.resource::<WorldState>().mode;
    in_own_single_world(*world.resource::<WorldOwner>(), mode, ctx.uid)?;
    let scene = world
        .get::<ScenePresence>(ctx.player)
        .map(|presence| presence.scene);
    let scene = scene.ok_or(Retcode::FAIL)?;
    let levels = difficulty_levels(world, gallery_id);
    if usize::try_from(level).map_or(true, |level| level >= levels) {
        return Err(Retcode::FAIL);
    }

    let started = start_for(world, scene, GalleryId(gallery_id), vec![ctx.uid]);
    started.map(drop).map_err(|error| {
        debug!("buoyant combat gallery {gallery_id} not started: {error}");
        Retcode::FAIL
    })
}

/// Official `onSettle`'s `stopAllBuoyantCombatGallery`; any other activity lists no gallery.
fn activity_settled(world: &mut World, event: &ActivitySettled) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(scene) = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene)
    else {
        return;
    };

    for gallery_id in level_galleries(world, event.activity_id) {
        if let Some(gallery) = find(world, scene, GalleryId(gallery_id)) {
            stop(world, gallery, StopReason::None, true);
        }
    }
}
