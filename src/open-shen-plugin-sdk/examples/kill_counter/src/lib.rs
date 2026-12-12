//! Counts monster kills per player and reports them with `kills`.

use std::cell::RefCell;
use std::collections::HashMap;

use open_shen_plugin_sdk::prelude::*;

/// A uid and its kill count, both little-endian `u32`.
const SNAPSHOT_ENTRY_BYTES: usize = 8;

thread_local! {
    static KILLS: RefCell<HashMap<u32, u32>> = RefCell::new(HashMap::new());
}

struct KillCounter;

impl Plugin for KillCounter {
    fn init(cx: &Init) -> Result<(), String> {
        cx.listen(EventKind::MonsterDied, Mode::Sync)?;
        cx.command(
            CommandSpec::new("kills")
                .summary("Shows how many monsters a player killed")
                .targets_player(),
        )?;
        Ok(())
    }

    fn on_event(event: Event) {
        let Event::MonsterDied(death) = event else {
            return;
        };
        let Some(killer) = death.killer else {
            return;
        };
        KILLS.with_borrow_mut(|kills| *kills.entry(killer).or_default() += 1);
    }

    fn on_command(call: CommandCall) -> CommandReply {
        let Some(uid) = call.target.or(call.caller) else {
            return CommandReply::error("Name a player.");
        };
        let count = KILLS.with_borrow(|kills| kills.get(&uid).copied().unwrap_or_default());
        CommandReply::line(&format!("{uid} killed {count} monsters."))
    }

    fn on_snapshot() -> Vec<u8> {
        KILLS.with_borrow(|kills| {
            kills
                .iter()
                .flat_map(|(uid, count)| [uid.to_le_bytes(), count.to_le_bytes()])
                .flatten()
                .collect()
        })
    }

    fn on_restore(state: Vec<u8>) {
        let restored = state
            .chunks_exact(SNAPSHOT_ENTRY_BYTES)
            .map(|entry| {
                let (uid, count) = entry.split_at(SNAPSHOT_ENTRY_BYTES / 2);
                (le_u32(uid), le_u32(count))
            })
            .collect();
        KILLS.set(restored);
    }
}

fn le_u32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes.try_into().expect("split into four-byte halves"))
}

export_plugin!(KillCounter);
