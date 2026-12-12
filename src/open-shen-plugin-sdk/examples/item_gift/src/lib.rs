//! Gives a gift on login through `run-op`, and sends one anywhere with the async `gift`.

use open_shen_plugin_sdk::commands::ArgValue;
use open_shen_plugin_sdk::prelude::*;

/// Mora.
const GIFT_ITEM: u32 = 202;
const GIFT_COUNT: u32 = 1000;

struct ItemGift;

impl Plugin for ItemGift {
    fn init(cx: &Init) -> Result<(), String> {
        cx.listen(EventKind::PlayerLoggedIn, Mode::Sync)?;
        cx.command(
            CommandSpec::new("gift")
                .summary("Sends another player the login gift")
                .targets_player()
                .arg("to", ArgKind::Player),
        )?;
        Ok(())
    }

    fn on_event(event: Event) {
        if let Event::PlayerLoggedIn(login) = event
            && let Err(error) = game::run_op(login.uid, &gift())
        {
            host::log(
                LogLevel::Warn,
                &format!("no gift for {}: {error:?}", login.uid),
            );
        }
    }

    fn on_command(call: CommandCall) -> CommandReply {
        let to = call.args.iter().find_map(|arg| match arg.value {
            ArgValue::Player(uid) => Some(uid),
            _ => None,
        });
        let Some(to) = to else {
            return CommandReply::error("Name who gets the gift.");
        };

        // The player may be in another world, so the op can answer through the router later.
        CommandReply::later(&call, async move {
            match later::run_op(to, &gift()).await {
                Ok(_) => {
                    CommandOutput::plain(CommandStatus::Success, &format!("Sent {to} the gift."))
                }
                Err(error) => CommandOutput::plain(
                    CommandStatus::Error,
                    &format!("No gift for {to}: {error:?}"),
                ),
            }
        })
    }
}

fn gift() -> AdminOp {
    AdminOp::grant_item(GIFT_ITEM, GIFT_COUNT)
}

export_plugin!(ItemGift);
