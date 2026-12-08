//! With world-play and feature-activity, a coin collect gallery reads each player's skill choice.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activities::coin_collect::{
    CoinCollectPlace, SkillChoice, check_choose, choose_skill, chosen_skill,
};
use open_shen_proto::game::{CoinCollectChooseSkillReq, CoinCollectChooseSkillRsp};
use open_shen_types::{Retcode, Uid};
use open_shen_world_play::gallery::kinds::coin_collect::CoinCollectChoice;
use open_shen_world_play::{Gallery, GalleryKind, SceneGalleries};
use open_shen_world_scene::enter::ScenePresence;
use tracing::debug;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(CoinCollectChoice(choice));
    });
    r.on_request(choose_coin_collect_skill);
}

fn choice(world: &World, uid: Uid, level_id: u32) -> Option<u32> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    chosen_skill(world, player, level_id)
}

/// Records the player's skill choice for a level.
///
/// The 7.2 client has no command id for it.
fn choose_coin_collect_skill(
    world: &mut World,
    ctx: &HandlerCtx,
    req: CoinCollectChooseSkillReq,
) -> CoinCollectChooseSkillRsp {
    let place = place_of(world, ctx);
    if let Err(retcode) = check_choose(world, ctx.player, place) {
        debug!(
            "{} cannot choose a coin collect skill: {retcode:?}",
            ctx.uid
        );
        return CoinCollectChooseSkillRsp {
            retcode: retcode.0,
            ..CoinCollectChooseSkillRsp::default()
        };
    }

    let choice = SkillChoice {
        level_id: req.level_id,
        skill_no: req.choose_skill_no,
    };

    let chosen = choose_skill(world, ctx.player, choice);
    if let Err(retcode) = chosen {
        debug!("{} cannot choose {choice:?}: {retcode:?}", ctx.uid);
    }

    CoinCollectChooseSkillRsp {
        retcode: chosen.err().unwrap_or(Retcode::SUCC).0,
        level_id: req.level_id,
        choose_skill_no: req.choose_skill_no,
        ..CoinCollectChooseSkillRsp::default()
    }
}

/// Playing when a running coin collect gallery of the scene holds the player.
fn place_of(world: &World, ctx: &HandlerCtx) -> CoinCollectPlace {
    let Some(presence) = world.get::<ScenePresence>(ctx.player) else {
        return CoinCollectPlace::NotInScene;
    };

    let galleries = world.get::<SceneGalleries>(presence.scene);
    let galleries = galleries.into_iter().flat_map(|held| held.0.values());
    let playing = galleries.filter_map(|gallery| world.get::<Gallery>(*gallery));
    let mut playing = playing.filter(|gallery| gallery.kind == GalleryKind::CoinCollect);
    if playing.any(|gallery| gallery.stage.is_running() && gallery.players.contains(&ctx.uid)) {
        return CoinCollectPlace::Playing;
    }

    CoinCollectPlace::Free
}
