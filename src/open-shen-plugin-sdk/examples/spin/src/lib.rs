//! Never returns from `on-event`, for the host's call deadline.

use open_shen_plugin_sdk::prelude::*;

struct Spin;

impl Plugin for Spin {
    fn init(cx: &Init) -> Result<(), String> {
        cx.listen(EventKind::PlayerLoggedIn, Mode::Sync)?;
        Ok(())
    }

    fn on_event(_event: Event) {
        loop {
            std::hint::spin_loop();
        }
    }
}

export_plugin!(Spin);
