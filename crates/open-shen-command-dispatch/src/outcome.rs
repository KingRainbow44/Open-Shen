//! A finished call as the reply a frontend prints.

use open_shen_commands::{Reply, Status};

use crate::hook::Ran;

/// The call's reply, or its error; a call that printed nothing still says how it went.
pub(crate) fn reply(ran: &Ran) -> Reply {
    match ran {
        Ok(reply) if reply.lines.is_empty() => {
            let said = match reply.status {
                Status::Error => "The command failed.",
                _ => "The command ran.",
            };
            Reply::new(reply.status, said)
        }
        Ok(reply) => reply.clone(),
        Err(error) => Reply::error(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_commands::Text;
    use open_shen_commands::render::plain;
    use open_shen_transport::admin::AdminError;
    use open_shen_types::Uid;

    use super::*;

    #[test]
    fn a_call_reads_as_its_lines_or_one_error() {
        let gave = Ok(Reply::success(Text::from("gave 5 x 202 to 100000001")));
        let warned = Ok(Reply::warning("It is already raining."));
        let offline = Err(AdminError::PlayerOffline(Uid(100_000_001)));

        assert_eq!(plain(&reply(&gave)), ["gave 5 x 202 to 100000001"]);
        assert_eq!(reply(&gave).status, Status::Success);
        assert_eq!(reply(&warned).status, Status::Warning);
        assert_eq!(
            plain(&reply(&offline)),
            ["Error: Player 100000001 is offline. This command needs an online player."]
        );
    }

    #[test]
    fn a_call_that_printed_nothing_says_it_ran_or_failed() {
        let silent = Reply {
            status: Status::Success,
            lines: Vec::new(),
            breaks: Vec::new(),
        };

        let failed = Reply { status: Status::Error, ..silent.clone() };

        assert_eq!(plain(&reply(&Ok(silent))), ["The command ran."]);
        assert_eq!(plain(&reply(&Ok(failed))), ["Error: The command failed."]);
    }
}
