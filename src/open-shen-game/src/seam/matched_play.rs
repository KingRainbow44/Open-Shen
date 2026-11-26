//! Official `onHostUnitMatchSucc` and `onGeneralMatchSucc`, for feature-match's matched plays.

use open_shen_ecs::prelude::*;
use open_shen_feature_match::join::StartMatchedPlay;
use tracing::warn;

pub(super) fn register(r: &mut Registrar) {
    r.on_intent(start_matched_play);
}

/// Official only logs a play that is not open, and no mp play, scene play or activity opens here.
fn start_matched_play(_world: &mut World, intent: StartMatchedPlay) {
    warn!("{intent:?}: no open play to start");
}
