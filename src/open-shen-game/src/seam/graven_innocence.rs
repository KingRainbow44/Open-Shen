//! The Graven Innocence photo request (no 7.2 command id) and its bundle groups' refresh.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::graven_innocence::{RefreshPhotoGroups, finish_photo};
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{GravenInnocencePhotoFinishReq, GravenInnocencePhotoFinishRsp};
use open_shen_world_group::api::find_active_group;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::scene::scene_entity;
use tracing::debug;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(graven_innocence_photo_finish);
    r.on_intent(refresh_photo_groups);
}

/// Official `broadcastActiveGroupLuaEvent`: each of the bundle's groups active in its scene.
fn refresh_photo_groups(world: &mut World, intent: RefreshPhotoGroups) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.exploration().group_link_bundles.get(intent.bundle_id) else {
        return;
    };

    for &group_id in &row.group_list {
        let scene = super::quest::group_scene(world, group_id);
        let scene = scene.and_then(|scene_id| scene_entity(world, scene_id));
        let Some(group) = scene.and_then(|scene| find_active_group(world, scene, group_id)) else {
            continue;
        };
        let evt = ScriptEvent {
            uid: Some(intent.uid),
            ..ScriptEvent::default()
        };
        let target = GroupTarget::Group(group);
        raise(
            world,
            GroupEvent::new(EventType::GravenPhotoRefreshGroup, target, evt),
        );
    }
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
