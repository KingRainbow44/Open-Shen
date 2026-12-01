//! The echo shell activity's world hooks: the shell gadget, chests and passes in its dungeons.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::echo_shell::{
    check_shell_interact, interact_shell, on_chest_opened, on_dungeon_finished,
};
use open_shen_proto::game::Retcode;
use open_shen_resources::EchoShellType;
use open_shen_types::DungeonId;
use open_shen_world_dungeon::{DungeonOutcome, DungeonScene, DungeonSettled, dungeon_of};
use open_shen_world_gadget::chest::ChestOpened;
use open_shen_world_gadget::echo_shell::{EchoShell, ShellAct};
use open_shen_world_gadget::interact::{self, InteractEffect, InteractOp, InteractPlan};
use open_shen_world_group::group::FromGroup;

pub(super) fn register(r: &mut Registrar) {
    if r.has(open_shen_world_gadget::PLUGIN.name) {
        r.on_event(chest_opened);
    }
    if r.has(open_shen_world_dungeon::PLUGIN.name) {
        r.on_event(dungeon_settled);
    }
}

/// Official `EchoShellComp`: the activity check on both ops, then the group, row and `addVoice`.
pub(super) fn interact(
    world: &mut World,
    player: Entity,
    mut plan: InteractPlan,
) -> Result<(), Retcode> {
    check_shell_interact(world, player).map_err(|code| Retcode(code.0))?;
    if plan.op == InteractOp::Start {
        return Ok(());
    }
    if world.get::<FromGroup>(plan.gadget).is_none() {
        return Err(Retcode::FAIL);
    }

    let voice_id = world
        .get::<EchoShell>(plan.gadget)
        .map_or(0, |shell| shell.voice_id);
    let dungeon = current_dungeon(world, player);
    let shell = interact_shell(world, player, voice_id, dungeon).map_err(|code| Retcode(code.0))?;
    let shell_act = match shell.shell_type {
        EchoShellType::NormalEcho => ShellAct::Picked,
        shell_type => ShellAct::Played {
            shell_type: shell_type.code(),
            reminder: shell.reminder,
        },
    };
    plan.effect = InteractEffect::EchoShell(shell_act);
    interact::apply(world, plan);

    Ok(())
}

/// Official `ChestOpenEvent` reaches the scene's own player, with the opener's dungeon.
fn chest_opened(world: &mut World, event: &ChestOpened) {
    let players = world.resource::<PlayerIndex>();
    let (Some(opener), Some(owner)) = (
        players.get(event.uid),
        players.get(world.resource::<WorldOwner>().uid),
    ) else {
        return;
    };
    if let Some(dungeon) = current_dungeon(world, opener) {
        on_chest_opened(world, owner, dungeon);
    }
}

/// Official `FinishDungeonEvent` of a win, to each player the dungeon settles.
fn dungeon_settled(world: &mut World, event: &DungeonSettled) {
    if event.result.outcome != DungeonOutcome::Success {
        return;
    }

    for settle in &event.players {
        if let Some(player) = world.resource::<PlayerIndex>().get(settle.uid) {
            on_dungeon_finished(world, player, event.dungeon_id);
        }
    }
}

fn current_dungeon(world: &World, player: Entity) -> Option<DungeonId> {
    let scene = dungeon_of(world, player)?;
    world
        .get::<DungeonScene>(scene)
        .map(|dungeon| dungeon.def.id)
}
