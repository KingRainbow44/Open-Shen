//! Official `onHostUnitMatchSucc` and `onGeneralMatchSucc`, for feature-match's matched plays.

use open_shen_ecs::prelude::*;
use open_shen_feature_match::join::StartMatchedPlay;
#[cfg(feature = "world-play")]
use open_shen_feature_match::match_state::MatchTarget;
use open_shen_feature_match::mp_play::JumpMpPlay;
use tracing::warn;

pub(super) fn register(r: &mut Registrar) {
    r.on_intent(start_matched_play);
    r.on_intent(jump_mp_play);
}

/// Official `BaseMpPlay::jumpMpPlay`; no mp play runs here.
fn jump_mp_play(_: &mut World, intent: JumpMpPlay) {
    warn!("{intent:?}: mp plays are not built");
}

/// An mp play match ends in the host's scene play battle; nothing else opens a play here.
#[cfg(feature = "world-play")]
fn start_matched_play(world: &mut World, intent: StartMatchedPlay) {
    if let MatchTarget::MpPlay(play_id) = intent.target {
        super::scene_play::on_match_succ(world, intent.host, play_id);
        return;
    }

    warn!("{intent:?}: no open play to start");
}

/// Official only logs a play that is not open, and no play opens without world-play.
#[cfg(not(feature = "world-play"))]
fn start_matched_play(_: &mut World, intent: StartMatchedPlay) {
    warn!("{intent:?}: no open play to start");
}
