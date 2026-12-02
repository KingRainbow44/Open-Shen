//! With world-play and feature-activity, a settled ranked match level to its play level watchers.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::play_level::ranked_match_settled;
use open_shen_world_play::GallerySettled;

pub(super) fn register(r: &mut Registrar) {
    r.on_event(on_gallery_settled);
}

/// Like an official 3.4 activity's `onGallerySettleEvent`, for each settled player.
fn on_gallery_settled(world: &mut World, event: &GallerySettled) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let result = &event.result;
    let elapsed_secs = u32::try_from(result.duration.as_secs()).unwrap_or(u32::MAX);
    let gallery_id = event.gallery_id.0;
    ranked_match_settled(
        world,
        player,
        gallery_id,
        result.success,
        result.score,
        elapsed_secs,
    );
}
