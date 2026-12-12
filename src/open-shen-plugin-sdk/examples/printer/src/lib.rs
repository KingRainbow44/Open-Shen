//! Prints on login to stdout and stderr, then greets with its own line.

use open_shen_plugin_sdk::prelude::*;

struct Printer;

impl Plugin for Printer {
    fn init(cx: &Init) -> Result<(), String> {
        cx.listen(EventKind::PlayerLoggedIn, Mode::Sync)?;
        Ok(())
    }

    fn on_event(event: Event) {
        let Event::PlayerLoggedIn(login) = event else {
            return;
        };

        println!("printer saw {} log in", login.uid);
        eprintln!("printer wrote to stderr too");
        if let Err(error) = game::send_system_message(login.uid, "Printed.") {
            host::log(LogLevel::Warn, &format!("no line for {}: {error:?}", login.uid));
        }
    }
}

export_plugin!(Printer);
