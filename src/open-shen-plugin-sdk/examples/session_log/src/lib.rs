//! Logs the gate's four session events, and lists what it logged with `sessions`.

use std::cell::RefCell;

use open_shen_plugin_sdk::prelude::*;

const EVENTS: [EventKind; 4] = [
    EventKind::SessionOpened,
    EventKind::SessionVersionDetected,
    EventKind::SessionLoggedIn,
    EventKind::SessionClosed,
];

thread_local! {
    static LOGGED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

struct SessionLog;

impl Plugin for SessionLog {
    fn init(cx: &Init) -> Result<(), String> {
        for kind in EVENTS {
            cx.listen(kind, Mode::Deferred)?;
        }
        cx.command(CommandSpec::new("sessions").summary("Lists the session events logged"))?;
        Ok(())
    }

    fn on_event(event: Event) {
        let line = match event {
            Event::SessionOpened(open) => format!("{} opened from {}", open.session, open.address),
            Event::SessionVersionDetected(detected) => {
                format!("{} runs {}", detected.session, detected.version)
            }
            Event::SessionLoggedIn(login) => format!("{} logged in as {}", login.session, login.uid),
            Event::SessionClosed(close) => match close.uid {
                Some(uid) => format!("{} closed for {uid}", close.session),
                None => format!("{} closed", close.session),
            },
            _ => return,
        };

        host::log(LogLevel::Info, &line);
        LOGGED.with_borrow_mut(|logged| logged.push(line));
    }

    fn on_command(_call: CommandCall) -> CommandReply {
        let logged = LOGGED.with_borrow(|logged| logged.join("\n"));
        CommandReply::line(&logged)
    }
}

export_plugin!(SessionLog);
