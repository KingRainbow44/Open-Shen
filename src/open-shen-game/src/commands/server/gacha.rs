//! `gacha reload`: the pack's gacha tables read again on every game of the region.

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
    let answers = crate::seam::gacha::reload_region(env);
    let (mut rows, mut reloaded) = (0, 0);
    for (game, answer) in &answers {
        match answer {
            Ok(read) => {
                rows = rows.max(*read);
                reloaded += 1;
            }
            Err(error) => warn!(
                "gacha reload kept the old tables on game {}: {error}",
                game.get()
            ),
        }
    }

    let games = answers.len();
    if reloaded < games {
        return Err(Failure::refused(failed(locale, reloaded, games)));
    }

    Ok(Reply::success(reloaded_on(locale, rows, games)))
}

fn reloaded_on(locale: Locale, rows: usize, games: usize) -> String {
    let args = [("rows", rows.into()), ("games", games.into())];

    locale.format("command-gacha-reloaded", &args)
}

fn failed(locale: Locale, reloaded: usize, games: usize) -> String {
    let args = [("reloaded", reloaded.into()), ("games", games.into())];

    locale.format("command-gacha-reload-failed", &args)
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
            reloaded_on(Locale::EnUs, 1, 2),
            "Reloaded 1 gacha banner row on 2 game servers."
        );
        assert_eq!(
            failed(Locale::EnUs, 1, 2),
            "1 of 2 game servers confirmed the gacha reload. \
             The server log names the others and the reason."
        );
        assert_eq!(
            tree.summary_in(Locale::EnUs),
            "Read the pack's gacha tables again on every game server of the region."
        );
        for locale in Locale::ALL {
            for text in [reloaded_on(locale, 1, 2), failed(locale, 1, 2)] {
                assert!(!text.starts_with("command-gacha"), "{locale:?}");
                assert!(!text.contains('{'), "{locale:?}: {text}");
            }
            assert_eq!(
                tree.summary_in(locale),
                locale.text("command-gacha-summary")
            );
        }
    }
}
