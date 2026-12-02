//! Official `onHostUnitMatchSucc` and `onGeneralMatchSucc`, for feature-match's matched plays.

use open_shen_ecs::prelude::*;
use open_shen_feature_match::join::StartMatchedPlay;
#[cfg(feature = "world-play")]
use open_shen_feature_match::match_state::MatchTarget;
use open_shen_feature_match::mp_play::JumpMpPlay;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
use open_shen_types::Uid;
use tracing::warn;

pub(super) fn register(r: &mut Registrar) {
    r.on_intent(start_matched_play);
    r.on_intent(jump_mp_play);
}

/// Official `BaseMpPlay::jumpMpPlay`; no mp play runs here.
fn jump_mp_play(_: &mut World, intent: JumpMpPlay) {
    warn!("{intent:?}: mp plays are not built");
}

/// An mp play ends in the host's scene play battle, a hide and seek match in its play.
#[cfg(feature = "world-play")]
fn start_matched_play(world: &mut World, intent: StartMatchedPlay) {
    match intent.target {
        MatchTarget::MpPlay(play_id) => {
            super::scene_play::on_match_succ(world, intent.host, play_id)
        }
        MatchTarget::General { match_id, param } => start_general(world, &intent, match_id, param),
        _ => warn!("{intent:?}: no open play to start"),
    }
}

/// Official `onGeneralMatchSucc`'s hide and seek case: the drawn param is the map.
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
fn start_general(world: &mut World, intent: &StartMatchedPlay, match_id: u32, map_id: u32) {
    let data = world.resource::<GameData>().0.clone();
    let row = data.dungeon().matches.get(match_id);
    if !row.is_some_and(|row| row.match_sub_type == super::hide_and_seek::HIDE_MATCH_SUB_TYPE) {
        warn!("{intent:?}: no open play to start");
        return;
    }
    let Some(host) = world.resource::<PlayerIndex>().get(intent.host) else {
        warn!("{intent:?}: the host is not in this world");
        return;
    };
    let team: Vec<(Uid, u32)> = intent
        .players
        .iter()
        .map(|player| (player.uid, player.hide_and_seek_hider_count))
        .collect();

    let started =
        super::hide_and_seek::start_hide_and_seek_by_match(world, host, match_id, map_id, &team);
    if let Err(retcode) = started {
        warn!("{intent:?}: hide and seek by match refused: {retcode:?}");
    }
}

/// Every general match but hide and seek starts an activity play no kind here opens.
#[cfg(all(feature = "world-play", not(feature = "feature-activity")))]
fn start_general(_: &mut World, intent: &StartMatchedPlay, _: u32, _: u32) {
    warn!("{intent:?}: no open play to start");
}

/// Official only logs a play that is not open, and no play opens without world-play.
#[cfg(not(feature = "world-play"))]
fn start_matched_play(_: &mut World, intent: StartMatchedPlay) {
    warn!("{intent:?}: no open play to start");
}
