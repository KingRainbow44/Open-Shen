//! `gacha reload`: the pack's gacha tables read again into every world on this game.

use open_shen_commands::{Args, CommandDef, Failure, Reply, Text, command, literal};
use tracing::warn;

use super::handler::Handler;
use crate::runtime::RuntimeEnv;

pub(crate) fn gacha() -> CommandDef<Handler> {
    command("gacha", "command.gacha")
        .summary("Read the pack's gacha tables again and swap them into every world on this game.")
        .then(literal("reload").runs(Handler::Local(reload)))
}

fn reload(env: &RuntimeEnv, _: Args) -> Result<Reply, Failure> {
    let (rows, worlds) = crate::seam::gacha::reload(env).map_err(|error| {
        warn!("gacha reload kept the old tables: {error}");
        Failure::refused(
            "The gacha tables stay as they were, since the pack's gacha tables did not load. The \
             server log has the details.",
        )
    })?;

    let reloaded = Text::new()
        .plain("Reloaded ")
        .counted(rows as i64, "gacha banner row", "gacha banner rows")
        .plain(" into ")
        .counted(worlds as i64, "world", "worlds")
        .plain(".");

    Ok(Reply::success(reloaded))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::testing::{Ran, refused, run};

    #[test]
    fn gacha_takes_only_reload() {
        assert!(matches!(run(gacha(), "gacha RELOAD"), Ran::Local(_)));
        assert!(refused(gacha(), "gacha").starts_with("Error: "));
        assert!(refused(gacha(), "gacha reload now").starts_with("Error: "));
    }
}
