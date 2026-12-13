//! Server-wide stock ops: the online count and the announcement banner.

#[cfg(feature = "feature-gacha")]
pub(crate) mod gacha;
pub(crate) mod permission;
#[cfg(feature = "plugins")]
pub(crate) mod plugin;
pub(crate) mod proto;
pub(crate) mod time;

use open_shen_commands::{ArgType, Args, CommandDef, Failure, arg, command};
use open_shen_transport::admin::{AdminOp, AnnounceOp, OnlineCountOp, admin_op};

use super::line::handler::Handler;
use super::stock_op;

const MAX_ANNOUNCE_SECONDS: i64 = 3600;
const MAX_ANNOUNCE_CHARS: usize = 500;

pub(super) fn list() -> CommandDef<Handler> {
    command("list", "command.list")
        .alias("online")
        .summary("Count the players online on each game.")
        .runs(Handler::Op(list_op))
}

pub(super) fn announce() -> CommandDef<Handler> {
    command("announce", "command.announce")
        .summary("Show a banner to every online player for some seconds.")
        .then(
            arg("seconds", ArgType::duration(1, MAX_ANNOUNCE_SECONDS)).then(
                arg("text", ArgType::greedy(MAX_ANNOUNCE_CHARS)).runs(Handler::Op(announce_op)),
            ),
        )
}

fn list_op(_: &Args) -> Result<AdminOp, Failure> {
    Ok(stock_op(
        admin_op::Op::OnlineCount(OnlineCountOp::default()),
    ))
}

fn announce_op(args: &Args) -> Result<AdminOp, Failure> {
    Ok(stock_op(admin_op::Op::Announce(AnnounceOp {
        text: args.str("text")?.to_owned(),
        seconds: args.u32("seconds")?,
        ..AnnounceOp::default()
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::testing::{op, refused};

    #[test]
    fn list_takes_nothing() {
        let count = admin_op::Op::OnlineCount(OnlineCountOp::default());

        assert_eq!(op(list(), "online"), count);
        assert!(refused(list(), "list @s").starts_with("Error: "));
    }

    #[test]
    fn announce_joins_its_text_and_bounds_the_seconds_and_length() {
        let shown = AnnounceOp {
            text: "Maintenance in 5 minutes".to_owned(),
            seconds: 30,
            ..AnnounceOp::default()
        };
        let long = "a".repeat(MAX_ANNOUNCE_CHARS + 1);

        assert_eq!(
            op(announce(), "announce 30 Maintenance  in 5 minutes"),
            admin_op::Op::Announce(shown)
        );
        for line in [
            "announce 0 hi",
            "announce 3601 hi",
            "announce 1h1s hi",
            "announce 30",
        ] {
            assert!(refused(announce(), line).starts_with("Error: "), "{line}");
        }
        let admin_op::Op::Announce(minute) = op(announce(), "announce 1m hi") else {
            panic!("announce builds an announcement");
        };
        assert_eq!(minute.seconds, 60);
        assert!(refused(announce(), &format!("announce 30 {long}")).starts_with("Error: "));
    }
}
