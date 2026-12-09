//! A finished call as the reply a frontend prints.

use open_shen_commands::render::plain;
use open_shen_commands::{Reply, Status, Text};

use crate::hook::Ran;

/// The call's lines, or its error; a call that printed nothing still says it ran.
pub(crate) fn reply(ran: &Ran) -> Reply {
    match ran {
        Ok(lines) if lines.is_empty() => Reply::success("The command ran."),
        Ok(lines) => Reply {
            status: Status::Success,
            lines: lines.iter().map(|line| Text::from(line.as_str())).collect(),
            breaks: Vec::new(),
        },
        Err(error) => Reply::error(error.to_string()),
    }
}

/// A reply's plain text as one message, `Error: ` left off, for `admin.run`'s error.
pub(crate) fn message(reply: &Reply) -> String {
    let lines = plain(reply).join("\n");

    match lines.strip_prefix("Error: ") {
        Some(message) => message.to_owned(),
        None => lines,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::admin::AdminError;
    use open_shen_types::Uid;

    use super::*;

    #[test]
    fn a_call_reads_as_its_lines_or_one_error() {
        let gave = Ok(vec!["gave 5 x 202 to 100000001".to_owned()]);
        let offline = Err(AdminError::PlayerOffline(Uid(100_000_001)));

        assert_eq!(plain(&reply(&gave)), ["gave 5 x 202 to 100000001"]);
        assert_eq!(reply(&gave).status, Status::Success);
        assert_eq!(
            plain(&reply(&offline)),
            ["Error: player 100000001 is offline"]
        );
    }

    #[test]
    fn a_call_that_printed_nothing_says_it_ran() {
        assert_eq!(plain(&reply(&Ok(Vec::new()))), ["The command ran."]);
    }

    #[test]
    fn an_error_reply_becomes_one_message_without_its_prefix() {
        let reply = Reply::error("Expected <quest> at the end of the line.")
            .line(Text::from("Usage: quest accept <player> <quest>"));

        assert_eq!(
            message(&reply),
            "Expected <quest> at the end of the line.\nUsage: quest accept <player> <quest>"
        );
    }
}
