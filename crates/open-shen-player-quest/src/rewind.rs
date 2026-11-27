//! What a rollback restores from the share config: the rewind quest vars and the avatar point.

use open_shen_ecs::prelude::*;
use open_shen_player_core::intent::{TransferDest, TransferPlayer, TransferReason};
use open_shen_types::{MainQuestId, QuestId, SceneId, SceneType, Vec3};
use tracing::debug;

use crate::notify::uid;
use crate::ops::RewindMove;
use crate::reads::WorldReads;
use crate::scripts::{AvatarScript, QuestScripts};
use crate::tables;
use crate::trigger::quest_var_changed;
use crate::vars::{VarOp, VarWrite, quest_var, write_quest_vars};

/// Official `is_move_pos_on_login_` with its scene and pose; runtime only, as official.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct PendingRewindMove {
    pub scene_id: SceneId,
    pub pos: Vec3,
    pub rot: Vec3,
}

/// Official `rollbackQuestVar`: an empty list writes nothing but still reruns the var refresh.
pub(crate) fn restore_vars(world: &mut World, player: Entity, main: MainQuestId, to: QuestId) {
    let scripts = world
        .get_resource::<QuestScripts>()
        .cloned()
        .unwrap_or_default();
    let rewind = scripts.rewind_vars(main, to);
    if rewind.is_empty() {
        quest_var_changed(world, player, main);
        return;
    }

    let writes: Vec<VarWrite> = rewind
        .iter()
        .enumerate()
        .map(|(index, &value)| VarWrite {
            index,
            value: kept_or(world, player, main, index, value),
            op: VarOp::Set,
        })
        .collect();
    if let Err(retcode) = write_quest_vars(world, player, main, &writes) {
        debug!("quest {to}: rewind vars {rewind:?} not written: {retcode:?}");
    }
}

/// A negative rewind value keeps the var as it stands.
fn kept_or(world: &World, player: Entity, main: MainQuestId, index: usize, value: i32) -> i32 {
    if value >= 0 {
        return value;
    }
    quest_var(world, player, main, index).unwrap_or(value)
}

/// Official `movePosAfterRollbackQuest`.
pub(crate) fn move_player(
    world: &mut World,
    player: Entity,
    main: MainQuestId,
    to: QuestId,
    mode: RewindMove,
) {
    let Some(scripts) = world.get_resource::<QuestScripts>().cloned() else {
        return;
    };
    let Some(avatar) = scripts.rewind_avatar(main, to) else {
        return;
    };
    let Some(placed) = avatar.point.placed else {
        return;
    };
    let Some(scene_id) = destination(world, player, avatar) else {
        let (scene, dungeon) = (avatar.point.scene_id, avatar.offline_dungeon_id);
        debug!("quest {to}: rewind point in scene {scene} unsupported, offline dungeon {dungeon}");
        return;
    };

    match mode {
        RewindMove::Instant => {
            let Some(uid) = uid(world, player) else {
                return;
            };
            let dest = TransferDest::Position {
                scene_id,
                pos: placed.pos,
                rot: placed.rot,
            };
            let reason = TransferReason::Quest;
            request(world, TransferPlayer { uid, dest, reason });
        }
        RewindMove::Deferred => {
            if world.get::<PendingRewindMove>(player).is_some() {
                debug!("quest {to}: a rewind move is already pending, kept");
                return;
            }
            let pending = PendingRewindMove {
                scene_id,
                pos: placed.pos,
                rot: placed.rot,
            };
            world.entity_mut(player).insert(pending);
        }
    }
}

/// Official `isPlayerScene`'s scene, else the current one inside the point's offline dungeon.
fn destination(world: &World, player: Entity, avatar: &AvatarScript) -> Option<SceneId> {
    let scene_id = avatar.point.scene_id;
    let scene_type = tables(world)
        .scene()
        .scenes
        .get(scene_id)
        .map(|row| row.scene_type);
    if matches!(scene_type, Some(SceneType::World | SceneType::Room)) {
        return Some(scene_id);
    }

    let reads = WorldReads::of(world);
    let dungeon = avatar.offline_dungeon_id;
    if dungeon.0 == 0 || (reads.cur_dungeon)(world, player) != Some(dungeon) {
        return None;
    }
    (reads.location)(world, player).map(|(current, _)| current)
}

/// The seam's login entry takes the move once; official clears the flag as it reads it.
pub fn take_rewind_move(world: &mut World, player: Entity) -> Option<PendingRewindMove> {
    world.entity_mut(player).take::<PendingRewindMove>()
}
