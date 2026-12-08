//! Fleur Fair: the open section, dungeon end and win, music game start and minigame replays.

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldOwner;
use open_shen_feature_activity::activities::fleur_fair::{
    DungeonFinish, dungeon_finished, dungeon_won, latest_dungeon_section, replay_point,
};
use open_shen_feature_activity::dungeon_context::opening_of_type;
use open_shen_proto::game::{
    FleurFairMusicGameStartReq, FleurFairMusicGameStartRsp, FleurFairReplayMiniGameReq,
    FleurFairReplayMiniGameRsp,
};
use open_shen_resources::NewActivityType;
use open_shen_types::{Retcode, Uid};
use open_shen_world_group::load::block_group_script;
use open_shen_world_play::multistage::fleur_fair::FleurFairReads;
use open_shen_world_play::{
    FleurFairDungeonFinished, FleurFairDungeonWon, Gallery, SceneGalleries,
};
use open_shen_world_scene::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer};
use tracing::debug;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(FleurFairReads { section });
    });

    r.on_event(on_finished);
    r.on_event(on_won);
    r.on_request(start_music_game);
    r.on_request(replay_minigame);
}

fn section(world: &World, uid: Uid) -> Option<(u32, u32)> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    let (activity, _) = opening_of_type(world, player, NewActivityType::FleurFair)?;

    Some((activity.0, latest_dungeon_section(world, player)))
}

fn on_finished(world: &mut World, event: &FleurFairDungeonFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let finish = DungeonFinish {
        success: event.success,
        gallery_cost_s: event.gallery_cost_s,
        boss_cost_s: event.boss_cost_s,
        min_energy: event.min_energy,
        gallery_ids: event.gallery_ids.clone(),
        uid_values: event.uid_values.clone(),
        buff_num: event.buff_num,
    };
    dungeon_finished(world, player, &finish);
}

fn on_won(world: &mut World, event: &FleurFairDungeonWon) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    dungeon_won(world, player, event.reward_id);
}

/// Starts a music game unless the activity is closed or a gallery is already running.
///
/// The 7.2 client has no command id for the request.
fn start_music_game(
    world: &mut World,
    ctx: &HandlerCtx,
    req: FleurFairMusicGameStartReq,
) -> FleurFairMusicGameStartRsp {
    let retcode = if opening_of_type(world, ctx.player, NewActivityType::FleurFair).is_none() {
        Retcode::ACTIVITY_CLOSE
    } else if any_gallery_started(world, ctx.player) {
        Retcode::ANY_GALLERY_STARTED
    } else {
        return FleurFairMusicGameStartRsp {
            music_basic_id: req.music_basic_id,
            ..FleurFairMusicGameStartRsp::default()
        };
    };
    debug!("{} cannot start a music game: {retcode:?}", ctx.uid);

    FleurFairMusicGameStartRsp {
        retcode: retcode.0,
        ..FleurFairMusicGameStartRsp::default()
    }
}

/// Whether any gallery in the player's current scene is running.
fn any_gallery_started(world: &World, player: Entity) -> bool {
    let Some(presence) = world.get::<ScenePresence>(player) else {
        return false;
    };

    let galleries = world.get::<SceneGalleries>(presence.scene);
    let galleries = galleries.into_iter().flat_map(|held| held.0.values());
    let mut started = galleries.filter_map(|gallery| world.get::<Gallery>(*gallery));

    started.any(|gallery| gallery.stage.is_running())
}

/// Replays a minigame from its gallery's revive point.
///
/// The 7.2 client has no command id for the request.
fn replay_minigame(
    world: &mut World,
    ctx: &HandlerCtx,
    req: FleurFairReplayMiniGameReq,
) -> FleurFairReplayMiniGameRsp {
    let replayed = replay(world, ctx, req.minigame_id);
    if let Err(retcode) = replayed {
        debug!(
            "{} cannot replay minigame {}: {retcode:?}",
            ctx.uid, req.minigame_id
        );
    }

    FleurFairReplayMiniGameRsp {
        minigame_id: req.minigame_id,
        retcode: replayed.err().unwrap_or(Retcode::SUCC).0,
        ..FleurFairReplayMiniGameRsp::default()
    }
}

/// Only the scene's owner jumps back to the gallery's revive point, in the same scene.
fn replay(world: &mut World, ctx: &HandlerCtx, minigame_id: u32) -> Result<(), Retcode> {
    let (group, config) = replay_point(world, ctx.player, minigame_id)?;
    let presence = world.get::<ScenePresence>(ctx.player).copied();
    let presence = presence.ok_or(Retcode::FAIL)?;
    if world.resource::<WorldOwner>().uid != ctx.uid {
        return Err(Retcode::FLEUR_FAIR_ONLY_OWNER_CAN_RESTART_MINIGAM);
    }

    let script = block_group_script(world, group).ok_or(Retcode::FAIL)?;
    let point = script.points.iter().find(|point| point.config_id == config);
    let point = point.ok_or(Retcode::FAIL)?;
    let dest = TransferDest::Pos {
        scene_id: presence.scene_id,
        pos: point.pos,
        rot: Some(point.rot),
    };

    begin_transfer(world, ctx.player, dest, TransferReason::Gallery)?;

    Ok(())
}
