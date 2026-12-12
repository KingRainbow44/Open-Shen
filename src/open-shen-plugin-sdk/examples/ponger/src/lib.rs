//! Answers every request with `pong` and its payload, and keeps who sent the last message.

use open_shen_plugin_sdk::prelude::*;

const PONG: &[u8] = b"pong";
/// `<plugin> <service> <server id> <channel>`, kept in the local store.
const LAST_KEY: &str = "last";
/// `<service> <server id> <state>` of the last server change, when the grant allows it.
const CHANGED_KEY: &str = "changed";

struct Ponger;

impl Plugin for Ponger {
    fn init(cx: &Init) -> Result<(), String> {
        // Only granted in the test that asks for it.
        let _ = cx.listen(EventKind::NodeServerChanged, Mode::Deferred);
        Ok(())
    }

    fn on_event(event: Event) {
        let Event::NodeServerChanged(change) = event else {
            return;
        };

        let changed = format!(
            "{:?} {} {:?}",
            change.server.kind, change.server.server_id, change.state
        );
        let _ = storage::local_set(CHANGED_KEY, Some(changed.as_bytes()));
    }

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
