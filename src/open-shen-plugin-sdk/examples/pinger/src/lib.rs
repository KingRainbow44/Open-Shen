//! Asks a ponger on any game for a pong, on `ping` or when posted one, and keeps its answer.

use std::cell::RefCell;

use open_shen_plugin_sdk::prelude::*;

/// Kept in the local store for whoever reads it after a posted ping.
const ANSWER_KEY: &str = "answer";
const DEFAULT_PONGER: &str = "ponger";
const PING: &str = "ping";

thread_local! {
    static PONGER: RefCell<String> = RefCell::new(DEFAULT_PONGER.to_string());
}

struct Pinger;

impl Plugin for Pinger {
    fn init(cx: &Init) -> Result<(), String> {
        if !cx.config().trim().is_empty() {
            PONGER.set(cx.config().trim().to_string());
        }
        cx.command(CommandSpec::new(PING).summary("Asks the ponger plugin for a pong"))?;
        Ok(())
    }

    fn on_message(message: Message) {
        spawn(async move {
            let answer = match ping(&message.payload).await {
                Ok(pong) => pong,
                Err(error) => format!("{error:?}").into_bytes(),
            };
            let _ = storage::local_set(ANSWER_KEY, Some(&answer));
        });
    }

    fn on_command(call: CommandCall) -> CommandReply {
        CommandReply::later(&call, async {
            match ping(b"").await {
                Ok(pong) => {
                    CommandOutput::plain(CommandStatus::Success, &String::from_utf8_lossy(&pong))
                }
                Err(error) => CommandOutput::plain(CommandStatus::Error, &format!("{error:?}")),
            }
        })
    }
}

async fn ping(payload: &[u8]) -> Result<Vec<u8>, HostError> {
    let ponger = PONGER.with_borrow(Clone::clone);

    later::request(&ponger, Target::Any(ServiceKind::Game), PING, payload, 0).await
}

export_plugin!(Pinger);
