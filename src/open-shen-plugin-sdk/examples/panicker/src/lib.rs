//! Panics in every event, packet hook, check and restore it gets, which traps the instance.

use open_shen_plugin_sdk::prelude::*;

struct Panicker;

impl Plugin for Panicker {
    fn init(cx: &Init) -> Result<(), String> {
        // Each refused for a role or grant it lacks, so it loads on the game and the gate alike.
        let _ = cx.listen(EventKind::PlayerLoggedIn, Mode::Sync);
        let _ = cx.packet("ping_req", Direction::ToServer);
        let _ = cx.check(CheckKind::SessionToken);
        Ok(())
    }

    fn on_event(_event: Event) {
        panic!("panicker always panics");
    }

    fn on_packet(
        _direction: Direction,
        _target: PacketTarget,
        _kind: u16,
        _body: Vec<u8>,
    ) -> PacketAction {
        panic!("panicker always panics");
    }

    fn on_check(_check: Check) -> Verdict {
        panic!("panicker always panics");
    }

    fn on_restore(_state: Vec<u8>) {
        panic!("panicker always panics");
    }
}

export_plugin!(Panicker);
