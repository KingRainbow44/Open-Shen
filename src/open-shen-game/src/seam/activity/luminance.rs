//! With world-play and feature-activity, the luminance stone final gallery's best score.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activities::luminance::{
    FinalGallerySettle, final_gallery_settled,
};
use open_shen_world_play::{GallerySettled, SettleDetail, StopReason};

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_event(on_gallery_settled);
}

/// Reports a settled luminance stone gallery to each player it settles.
fn on_gallery_settled(world: &mut World, event: &GallerySettled) {
    let SettleDetail::LuminanceStone(info) = &event.result.detail else {
        return;
    };

    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let settle = FinalGallerySettle {
        gallery_id: event.gallery_id.0,
        final_score: info.final_score,
        interrupted: event.result.reason == StopReason::ClientInterrupt,
        in_own_world: world.resource::<WorldOwner>().uid == event.uid,
    };

    final_gallery_settled(world, player, &settle);
}
