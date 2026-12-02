//! Official `onHostUnitMatchSucc` and `onGeneralMatchSucc`, for feature-match's matched plays.

use open_shen_ecs::prelude::*;
use open_shen_feature_match::join::StartMatchedPlay;
#[cfg(feature = "world-play")]
use open_shen_feature_match::match_state::MatchTarget;
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
use open_shen_feature_match::request::{ActivityMatch, ActivityMatchCheck, ActivityMatchResult};
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
use open_shen_types::{Retcode, Uid};
use tracing::warn;

/// Official `MATCH_SUB_TYPE_BOUNCE_CONJURING`.
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
const BOUNCE_CONJURING_MATCH_SUB_TYPE: &str = "MATCH_SUB_TYPE_BOUNCE_CONJURING";
/// Official `MATCH_SUB_TYPE_CHAR_AMUSEMENT`.
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
const CHAR_AMUSEMENT_MATCH_SUB_TYPE: &str = "MATCH_SUB_TYPE_CHAR_AMUSEMENT";

pub(super) fn register(r: &mut Registrar) {
    r.on_intent(start_matched_play);
}

/// With world-play and feature-activity, the activities answer their general match starts.
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
pub(super) fn register_activity(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(ActivityMatchCheck {
            check: Some(check_general_match),
        });
    });
}

/// Official `checkGeneralMatch`'s switch on the row's `matchSubType`; any other sub type is closed.
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
pub(super) fn check_general_match(
    world: &World,
    player: Entity,
    sub_type: &str,
    params: &[u32],
) -> ActivityMatchResult {
    let unlimited = || ActivityMatch {
        params: params.to_vec(),
        limited: false,
    };
    match sub_type {
        super::hide_and_seek::HIDE_MATCH_SUB_TYPE => {
            super::hide_and_seek::check_general_match(world, player, params)
        }
        BOUNCE_CONJURING_MATCH_SUB_TYPE => {
            open_shen_feature_activity::bounce_conjuring::check_match(world, player, params)?;
            Ok(unlimited())
        }
        CHAR_AMUSEMENT_MATCH_SUB_TYPE => {
            super::char_amusement::check_general_match(world, player, params)?;
            Ok(unlimited())
        }
        _ => Err(Retcode::ACTIVITY_CLOSE),
    }
}

/// An mp play runs its own battle, then the host's scene play of the id gets its match battle.
#[cfg(feature = "world-play")]
fn start_matched_play(world: &mut World, intent: StartMatchedPlay) {
    match intent.target {
        MatchTarget::MpPlay(play_id) => {
            super::mp_play_battle::on_match_succ(world, intent.host, play_id);
            super::scene_play::on_match_succ(world, intent.host, play_id);
        }
        MatchTarget::General { match_id, param } => start_general(world, &intent, match_id, param),
        _ => warn!("{intent:?}: no open play to start"),
    }
}

/// Official `onGeneralMatchSucc`: the drawn param is the hide and seek map or the stage.
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
fn start_general(world: &mut World, intent: &StartMatchedPlay, match_id: u32, param: u32) {
    let data = world.resource::<GameData>().0.clone();
    let row = data.dungeon().matches.get(match_id);
    match row.map(|row| row.match_sub_type.as_str()) {
        Some(super::hide_and_seek::HIDE_MATCH_SUB_TYPE) => {
            start_hide_and_seek(world, intent, match_id, param);
        }
        Some(CHAR_AMUSEMENT_MATCH_SUB_TYPE) => {
            let team = intent.players.iter().map(|player| player.uid).collect();
            let started =
                super::char_amusement::start_by_match(world, intent.host, match_id, param, team);
            if let Err(retcode) = started {
                warn!("{intent:?}: char amusement by match refused: {retcode:?}");
            }
        }
        // Official's default case: the team, now in the host's world, starts a run as ever.
        Some(BOUNCE_CONJURING_MATCH_SUB_TYPE) => {}
        _ => warn!("{intent:?}: no open play to start"),
    }
}

/// Official `onGeneralMatchSucc`'s hide and seek case.
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
fn start_hide_and_seek(world: &mut World, intent: &StartMatchedPlay, match_id: u32, map_id: u32) {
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

/// Without feature-activity no activity opens, so no general match has a play to start.
#[cfg(all(feature = "world-play", not(feature = "feature-activity")))]
fn start_general(_: &mut World, intent: &StartMatchedPlay, _: u32, _: u32) {
    warn!("{intent:?}: no open play to start");
}

/// Official only logs a play that is not open, and no play opens without world-play.
#[cfg(not(feature = "world-play"))]
fn start_matched_play(_: &mut World, intent: StartMatchedPlay) {
    warn!("{intent:?}: no open play to start");
}
