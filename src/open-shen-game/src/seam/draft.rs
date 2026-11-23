//! Official `transferPlayerToDraftPos`: feature-match's draft moves, into the host's scene.

use open_shen_ecs::prelude::*;
use open_shen_feature_match::draft::MoveToDraftPositions;
use open_shen_resources::DraftPosition;
use open_shen_types::{ConfigId, Vec3};
use open_shen_world_group::load::block_group_script;
use open_shen_world_scene::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer};
use tracing::warn;

pub(super) fn register(r: &mut Registrar) {
    r.on_intent(move_to_draft_positions);
}

/// A position that does not resolve, or a refused jump, leaves it to the next player.
fn move_to_draft_positions(world: &mut World, intent: MoveToDraftPositions) {
    let host = world.resource::<PlayerIndex>().get(intent.host);
    let presence = host.and_then(|host| world.get::<ScenePresence>(host));
    let Some(scene_id) = presence.map(|presence| presence.scene_id) else {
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
        let dest = TransferDest::Pos {
            scene_id,
            pos,
            rot: Some(rot),
        };
        match begin_transfer(world, player, dest, TransferReason::DraftTransfer) {
            Ok(_) => next += 1,
            Err(retcode) => warn!("{intent:?}: {uid} not moved: {retcode:?}"),
        }
    }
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
