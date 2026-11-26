//! Official `onDungeonInterruptChallengeReq`: the client's quit button on a running challenge.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{DungeonInterruptChallengeReq, DungeonInterruptChallengeRsp};
use open_shen_types::{GroupId, Retcode};
use open_shen_world_scene::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer};
use open_shen_world_scene::location::PlayerLocation;
use tracing::debug;

use crate::api::find_active_group;
use crate::challenge::{
    ChallengeId, ChallengeIndex, ChallengeResult, FinishReason, FinishStat, challenge_row, finish,
    slots,
};
use crate::group::Group;

/// Official `InterruptButtonType` by its excel name; empty is `INTERRUPT_BUTTON_TYPE_NONE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    None,
    Host,
    Other,
}

impl Button {
    fn from_name(name: &str) -> Self {
        match name {
            "" => Self::None,
            "INTERRUPT_BUTTON_TYPE_HOST" => Self::Host,
            _ => Self::Other,
        }
    }

    /// Official: no button refuses everyone, a host button everyone outside their own world.
    fn allows(self, in_own_world: bool) -> bool {
        match self {
            Self::None => false,
            Self::Host => in_own_world,
            Self::Other => true,
        }
    }
}

/// Answers every refusal with official's -1, and echoes the request's ids on success.
pub(crate) fn on_interrupt(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonInterruptChallengeReq,
) -> DungeonInterruptChallengeRsp {
    let retcode = interrupt(world, ctx, &req);
    if !retcode.is_success() {
        return DungeonInterruptChallengeRsp {
            retcode: retcode.0,
            ..DungeonInterruptChallengeRsp::default()
        };
    }

    DungeonInterruptChallengeRsp {
        retcode: retcode.0,
        challenge_id: req.challenge_id,
        group_id: req.group_id,
        challenge_index: req.challenge_index,
        ..DungeonInterruptChallengeRsp::default()
    }
}

/// The button comes from the request's id, the trans back from the running challenge's own row.
fn interrupt(world: &mut World, ctx: &HandlerCtx, req: &DungeonInterruptChallengeReq) -> Retcode {
    let (uid, id) = (ctx.uid, req.challenge_id);
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = challenge_row(&data, ChallengeId(id)) else {
        debug!("{uid}: interrupt of unknown challenge {id}");
        return Retcode::FAIL;
    };
    let in_own_world = world.resource::<WorldOwner>().uid == uid;
    if !Button::from_name(&row.interrupt_button_type).allows(in_own_world) {
        debug!("{uid}: challenge {id} has no interrupt button for it");
        return Retcode::FAIL;
    }

    let Some(presence) = world.get::<ScenePresence>(ctx.player).copied() else {
        return Retcode::FAIL;
    };
    let Some(group) = find_active_group(world, presence.scene, GroupId(req.group_id)) else {
        return Retcode::FAIL;
    };
    let index = ChallengeIndex(req.challenge_index);
    let Some(running) = slots(world, group)
        .and_then(|slots| slots.get(index))
        .filter(|challenge| challenge.start_ms.is_some())
        .map(|challenge| challenge.id)
    else {
        return Retcode::FAIL;
    };

    let (result, reason, stat) = (
        ChallengeResult::Fail,
        FinishReason::None,
        FinishStat::ClientInterrupt,
    );
    if finish(world, group, index, result, reason, stat).is_err() {
        return Retcode::FAIL;
    }
    if challenge_row(&data, running).is_some_and(|row| row.is_trans_back_when_interrupt) {
        trans_back(world, ctx.player, group);
    }

    Retcode::SUCC
}

/// Official `transPlayerToChallengeBeginPos`: to the group's block entry, facing as before.
fn trans_back(world: &mut World, player: Entity, group: Entity) {
    let Some(held) = world.get::<Group>(group) else {
        return;
    };
    let rot = world
        .get::<PlayerLocation>(player)
        .map(|location| location.last_valid_rot);
    let dest = TransferDest::Pos {
        scene_id: held.scene_id,
        pos: held.entry.pos,
        rot,
    };

    let reason = TransferReason::ChallengeInterruptBack;
    if let Err(retcode) = begin_transfer(world, player, dest, reason) {
        debug!("no trans back to the challenge of group {group}: {retcode:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_lets_through_everyone_but_a_host_button_only_the_world_owner() {
        let none = Button::from_name("");
        let host = Button::from_name("INTERRUPT_BUTTON_TYPE_HOST");
        let all = Button::from_name("INTERRUPT_BUTTON_TYPE_ALL");

        assert_eq!(
            [none, host, all],
            [Button::None, Button::Host, Button::Other]
        );
        assert!(!none.allows(true) && !none.allows(false));
        assert!(host.allows(true) && !host.allows(false));
        assert!(all.allows(true) && all.allows(false));
    }
}
