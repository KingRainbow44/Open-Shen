//! Official `transferPlayerToDraftPos` and a gallery draft's exec, for feature-match's drafts.

use open_shen_ecs::prelude::*;
use open_shen_feature_match::draft::MoveToDraftPositions;
#[cfg(feature = "world-play")]
use open_shen_feature_match::draft::{DraftExec, RunDraftExec};
use open_shen_resources::DraftPosition;
use open_shen_types::{ConfigId, Uid, Vec3};
use open_shen_world_group::load::block_group_script;
#[cfg(feature = "world-play")]
use open_shen_world_play::{GalleryId, gallery};
use open_shen_world_scene::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer};
use open_shen_world_scene::movement::place_player;
use tracing::warn;

pub(super) fn register(r: &mut Registrar) {
    r.on_intent(move_to_draft_positions);
    #[cfg(feature = "world-play")]
    if r.has(open_shen_world_play::PLUGIN.name) {
        r.on_intent(run_draft_exec);
    }
}

/// A position that does not resolve, or a refused jump, leaves it to the next player.
fn move_to_draft_positions(world: &mut World, intent: MoveToDraftPositions) {
    let Some(host_scene) = scene_of(world, intent.host) else {
        warn!("{intent:?}: the host is in no scene");
        return;
    };

    let mut next = 0;
    for &uid in &intent.players {
        let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
            continue;
        };
        let Some((pos, rot)) = intent
            .positions
            .get(next)
            .and_then(|at| draft_point(world, at))
        else {
            warn!("{intent:?}: draft position {next} not found for {uid}");
            continue;
        };

        // Official locates before the jump; a player in another scene is placed on arrival.
        let here = scene_of(world, uid).is_some_and(|presence| presence.scene == host_scene.scene);
        if here {
            place_player(world, player, host_scene.scene, pos, rot);
        }

        let dest = TransferDest::Pos {
            scene_id: host_scene.scene_id,
            pos,
            rot: Some(rot),
        };
        match begin_transfer(world, player, dest, TransferReason::DraftTransfer) {
            Ok(_) => next += 1,
            Err(retcode) => warn!("{intent:?}: {uid} not moved: {retcode:?}"),
        }
    }
}

/// Official `onDraftProgressFinish`: a gallery draft starts the gallery for the host's scene.
#[cfg(feature = "world-play")]
fn run_draft_exec(world: &mut World, intent: RunDraftExec) {
    if intent.exec != DraftExec::Gallery {
        warn!("{intent:?}: no executor for this draft exec");
        return;
    }
    let Some(host_scene) = scene_of(world, intent.host) else {
        warn!("{intent:?}: the host is in no scene");
        return;
    };

    if let Err(error) = gallery::start(world, host_scene.scene, GalleryId(intent.param)) {
        warn!("{intent:?}: gallery not started: {error}");
    }
}

fn scene_of(world: &World, uid: Uid) -> Option<ScenePresence> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    world.get::<ScenePresence>(player).copied()
}

/// Official `findDraftPos`: a point of the group's script, found by group id alone.
fn draft_point(world: &mut World, position: &DraftPosition) -> Option<(Vec3, Vec3)> {
    let script = block_group_script(world, position.group_id)?;
    let config = ConfigId(position.config_id);
    let point = script
        .points
        .iter()
        .find(|point| point.config_id == config)?;
    Some((point.pos, point.rot))
}
