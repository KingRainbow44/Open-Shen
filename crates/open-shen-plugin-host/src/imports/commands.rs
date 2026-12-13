//! The `commands` imports: the plugin's commands, registered in `init`, and its replies to them.

use crate::instance::state::InstanceState;
use crate::wit::commands::{self, CommandOutput, CommandSpec};
use crate::wit::types::HostError;

/// Commands one plugin may register.
const MAX_COMMANDS: usize = 64;
const COMMAND_REGISTER: &str = "command.register";

impl commands::Host for InstanceState {
    fn register(&mut self, spec: CommandSpec) -> Result<(), HostError> {
        self.registering()?;
        self.require(COMMAND_REGISTER)?;
        let mut registrations = self.code().registrations_mut();
        if registrations.commands().len() >= MAX_COMMANDS {
            return Err(HostError::LimitReached("commands".into()));
        }
        registrations.register_command(spec);

        Ok(())
    }

    fn reply(&mut self, call_id: u64, output: CommandOutput) -> Result<(), HostError> {
        self.mutate()?;
        self.plugin().answer(call_id, output)
    }
}
