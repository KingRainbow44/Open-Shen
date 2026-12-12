//! Answers every request with `pong` and its payload, and keeps who sent the last message.

use open_shen_plugin_sdk::prelude::*;

const PONG: &[u8] = b"pong";
/// `<plugin> <service> <server id> <channel>`, kept in the local store.
const LAST_KEY: &str = "last";

struct Ponger;

impl Plugin for Ponger {
    fn on_message(message: Message) {
        let sender = &message.sender;
        let last = format!(
            "{} {:?} {} {}",
            sender.plugin, sender.service, sender.server_id, message.channel
        );
        let _ = storage::local_set(LAST_KEY, Some(last.as_bytes()));
    }

    fn on_request(message: Message) -> Result<Vec<u8>, String> {
        Ok([PONG, &message.payload].concat())
    }
}

export_plugin!(Ponger);
