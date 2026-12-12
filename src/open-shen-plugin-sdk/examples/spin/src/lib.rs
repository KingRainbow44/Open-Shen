//! Never returns from an event, a packet hook or a check, for the host's call deadline.

use open_shen_plugin_sdk::prelude::*;

struct Spin;

impl Plugin for Spin {
    fn init(cx: &Init) -> Result<(), String> {
        cx.listen(EventKind::PlayerLoggedIn, Mode::Sync)?;
        Ok(())
    }

    fn on_event(_event: Event) {
        spin();
    }

    fn on_packet(
        _direction: Direction,
        _target: PacketTarget,
        _kind: u16,
        _body: Vec<u8>,
    ) -> PacketAction {
        spin();
    }

    fn on_check(_check: Check) -> Verdict {
        spin();
    }
}

fn spin() -> ! {
    loop {
        std::hint::spin_loop();
    }
}

export_plugin!(Spin);
