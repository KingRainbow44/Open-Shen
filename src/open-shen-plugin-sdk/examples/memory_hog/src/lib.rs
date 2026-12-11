//! Allocates in `on-event` until the host's memory cap stops it.

use std::hint::black_box;

use open_shen_plugin_sdk::prelude::*;

const CHUNK_BYTES: usize = 1 << 20;

struct MemoryHog;

impl Plugin for MemoryHog {
    fn init(cx: &Init) -> Result<(), String> {
        cx.listen(EventKind::PlayerLoggedIn, Mode::Sync)?;
        Ok(())
    }

    fn on_event(_event: Event) {
        let mut hoard = Vec::new();
        loop {
            hoard.push(black_box(vec![1u8; CHUNK_BYTES]));
        }
    }
}

export_plugin!(MemoryHog);
