//! World-ability's admin command: `train call`.

use open_shen_commands::{Args, Failure, Reply, TargetRule, command, literal, player};
use open_shen_ecs::plugin::Registrar;
use open_shen_ecs::prelude::{Entity, World, WorldCommand, WorldExec, emit, target_uid};

use crate::PlayerTrainCalled;

pub fn commands() -> Vec<WorldCommand> {
    vec![train()]
}

pub(crate) fn register(registrar: &mut Registrar) {
    for command in commands() {
        registrar.command(command);
    }
}

fn train() -> WorldCommand {
    let call: WorldExec = call;

    command("train", "command.train")
        .summary("Call a player's Snezhnaya train to where they stand.")
        .target(TargetRule::Online)
        .then(literal("call").then(player().runs(call)))
}

/// The 7.2 call trigger gadget's `CallPlayerSnezhnayaTrain`, for a player with no gadget near.
fn call(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let uid = target_uid(world, player)?;
    emit(world, PlayerTrainCalled { uid, state: None });

    Ok(Reply::success(format!("Called the train of player {uid}.")))
}
