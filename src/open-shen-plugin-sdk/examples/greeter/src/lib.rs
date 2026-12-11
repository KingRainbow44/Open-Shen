//! Greets players on login and answers `motd`.

use open_shen_plugin_sdk::prelude::*;

struct Greeter;

impl Plugin for Greeter {
    fn init(cx: &Init) -> Result<(), String> {
        cx.listen(EventKind::PlayerLoggedIn, Mode::Sync)?;
        cx.command(CommandSpec::new("motd").summary("Shows the message of the day"))?;
        Ok(())
    }

    fn on_event(event: Event) {
        if let Event::PlayerLoggedIn(login) = event
            && let Err(error) = game::send_system_message(login.uid, "Welcome back.")
        {
            host::log(
                LogLevel::Warn,
                &format!("no welcome for {}: {error:?}", login.uid),
            );
        }
    }

    fn on_command(_call: CommandCall) -> CommandReply {
        CommandReply::line("Today: double drops in every domain.")
    }
}

export_plugin!(Greeter);
