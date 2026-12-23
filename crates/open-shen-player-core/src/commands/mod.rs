//! Player-core's admin commands, run on the target's world.

mod artifact;
mod avatar;
mod moderation;
mod progress;

use open_shen_ecs::plugin::Registrar;
use open_shen_ecs::prelude::WorldCommand;

/// In name order.
pub fn commands() -> Vec<WorldCommand> {
    vec![
        artifact::artifact(),
        avatar::avatar(),
        moderation::chatban(),
        progress::daily(),
        progress::lockpoint(),
        progress::openstate(),
        moderation::relog(),
        avatar::talent(),
    ]
}

pub(crate) fn register(registrar: &mut Registrar) {
    for command in commands() {
        registrar.command(command);
    }
}
