//! Panics in `on-event`, which traps the instance.

use open_shen_plugin_sdk::prelude::*;

struct Panicker;

impl Plugin for Panicker {
    fn init(cx: &Init) -> Result<(), String> {
        cx.listen(EventKind::PlayerLoggedIn, Mode::Sync)?;
        Ok(())
    }

    fn on_event(_event: Event) {
        panic!("panicker always panics");
    }
}

export_plugin!(Panicker);
