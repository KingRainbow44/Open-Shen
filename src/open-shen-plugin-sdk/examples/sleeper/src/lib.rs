//! Sleeps for seconds in `on-event`, far past any call deadline.

use std::time::Duration;

use open_shen_plugin_sdk::prelude::*;

const NAP: Duration = Duration::from_secs(3);

struct Sleeper;

impl Plugin for Sleeper {
    fn init(cx: &Init) -> Result<(), String> {
        cx.listen(EventKind::PlayerLoggedIn, Mode::Sync)?;
        Ok(())
    }

    fn on_event(_event: Event) {
        std::thread::sleep(NAP);
    }
}

export_plugin!(Sleeper);
