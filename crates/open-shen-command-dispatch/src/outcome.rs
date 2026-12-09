//! A finished call as the reply a frontend prints.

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

#[cfg(test)]
mod tests {
    use open_shen_commands::render::plain;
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
            ["Error: Player 100000001 is offline. This command needs an online player."]
        );
    }

    #[test]
    fn a_call_that_printed_nothing_says_it_ran() {
        assert_eq!(plain(&reply(&Ok(Vec::new()))), ["The command ran."]);
    }
}
