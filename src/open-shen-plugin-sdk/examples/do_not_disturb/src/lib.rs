//! Keeps private chat lines from reaching the uids in its config, one per line.

use std::sync::OnceLock;

use open_shen_plugin_sdk::prelude::*;

static QUIET: OnceLock<Vec<u32>> = OnceLock::new();

struct DoNotDisturb;

impl Plugin for DoNotDisturb {
    fn init(cx: &Init) -> Result<(), String> {
        let uids = cx.config().lines().filter_map(|line| line.trim().parse().ok());
        let _ = QUIET.set(uids.collect());
        cx.packet("private_chat_notify", Direction::ToClient)?;
        Ok(())
    }

    fn on_packet(
        _direction: Direction,
        target: PacketTarget,
        _kind: u16,
        _body: Vec<u8>,
    ) -> PacketAction {
        let receivers = match target {
            PacketTarget::Player(uid) => vec![uid],
            PacketTarget::Players(uids) => uids,
            PacketTarget::Session(_) => return PacketAction::Pass,
        };

        let quiet = QUIET.get().map_or(&[][..], Vec::as_slice);
        let excluded: Vec<u32> = receivers
            .into_iter()
            .filter(|uid| quiet.contains(uid))
            .collect();

        match excluded.is_empty() {
            true => PacketAction::Pass,
            false => PacketAction::Exclude(excluded),
        }
    }
}

export_plugin!(DoNotDisturb);
