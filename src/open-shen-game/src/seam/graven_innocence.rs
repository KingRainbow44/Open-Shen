//! The Graven Innocence photo request; 7.2 has no command id for it.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::graven_innocence::finish_photo;
use open_shen_proto::game::{GravenInnocencePhotoFinishReq, GravenInnocencePhotoFinishRsp};
use open_shen_world_scene::enter::ScenePresence;
use tracing::debug;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(graven_innocence_photo_finish);
}

fn graven_innocence_photo_finish(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GravenInnocencePhotoFinishReq,
) -> GravenInnocencePhotoFinishRsp {
    let scene = world.get::<ScenePresence>(ctx.player);
    let scene = scene.map(|presence| presence.scene_id);
    let finished = finish_photo(world, ctx.player, scene, req.object_id, req.param);
    if let Err(retcode) = finished {
        debug!(
            "{} cannot finish photo {}: {retcode:?}",
            ctx.uid, req.object_id
        );
    }

    GravenInnocencePhotoFinishRsp {
        retcode: finished.err().unwrap_or_default().0,
        object_id: req.object_id,
        param: req.param,
        ..GravenInnocencePhotoFinishRsp::default()
    }
}
