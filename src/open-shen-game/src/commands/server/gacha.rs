//! `gacha reload`: the pack's gacha tables read again into every world on this game.

use open_shen_commands::{Args, CommandDef, Failure, Reply, command, literal};
use open_shen_i18n::Locale;
use tracing::warn;

use crate::commands::line::handler::Handler;
use crate::runtime::RuntimeEnv;

pub(crate) fn gacha() -> CommandDef<Handler> {
    command("gacha", "command.gacha")
        .summary("command-gacha-summary")
        .then(literal("reload").runs(Handler::Local(reload)))
}

fn reload(env: &RuntimeEnv, args: Args) -> Result<Reply, Failure> {
    let locale = args.locale();
    let (rows, worlds) = crate::seam::gacha::reload(env).map_err(|error| {
        warn!("gacha reload kept the old tables: {error}");
        Failure::refused(locale.text("command-gacha-reload-failed"))
    })?;

    Ok(Reply::success(reloaded(locale, rows, worlds)))
}

fn reloaded(locale: Locale, rows: usize, worlds: usize) -> String {
    let args = [("rows", rows.into()), ("worlds", worlds.into())];

    locale.format("command-gacha-reloaded", &args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::line::registry::CommandRegistry;
    use crate::commands::testing::{Ran, refused, run};

    #[test]
    fn gacha_takes_only_reload() {
        assert!(matches!(run(gacha(), "gacha RELOAD"), Ran::Local(_)));
        assert!(refused(gacha(), "gacha").starts_with("Error: "));
        assert!(refused(gacha(), "gacha reload now").starts_with("Error: "));
    }

    #[test]
    fn the_reload_reply_and_summary_come_from_the_locale_files() {
        let registry = CommandRegistry::new(vec![gacha()]).unwrap();
        let tree = &registry.trees().commands()[0];

        assert_eq!(
            reloaded(Locale::EnUs, 1, 2),
            "Reloaded 1 gacha banner row into 2 worlds."
        );
        assert_eq!(
            tree.summary_in(Locale::EnUs),
            "Read the pack's gacha tables again and swap them into every world on this game."
        );
        for locale in Locale::ALL {
            assert!(
                !reloaded(locale, 1, 2).starts_with("command-gacha"),
                "{locale:?}"
            );
            assert_eq!(
                tree.summary_in(locale),
                locale.text("command-gacha-summary")
            );
        }
        assert_ne!(
            Locale::EnUs.text("command-gacha-reload-failed"),
            "command-gacha-reload-failed"
        );
    }
}
