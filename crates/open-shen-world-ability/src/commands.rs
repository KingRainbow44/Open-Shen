//! World-ability's admin command: `train call`.

use open_shen_commands::{Args, Failure, Reply, TargetRule, command, literal, player, text};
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

    Ok(Reply::success(text!(
        "Called the train of player {uid:player}.",
        uid
    )))
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::{SignalQueue, spawn_player};
    use open_shen_types::Uid;

    use super::*;

    #[test]
    fn calling_the_train_styles_the_uid_as_a_player() {
        let mut world = World::new();
        world.init_resource::<SignalQueue>();
        let player = spawn_player(&mut world, Uid(100_000_001)).unwrap();

        let called = call(&mut world, player, &Args::default()).unwrap();

        assert_eq!(
            called.lines[0].to_plain(),
            "Called the train of player 100000001."
        );
        assert_eq!(
            called.lines[0],
            text!(
                "Called the train of player {uid:player}.",
                uid = 100_000_001
            )
        );
    }
}
