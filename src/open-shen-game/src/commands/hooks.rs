//! What the dispatcher needs from the game: the old parsers, the env, the audit tracker.

use std::time::Duration;

use open_shen_command_dispatch::{BoxFuture, Call, Hooks, Prepared, Ran};
use open_shen_commands::{Lookup, Players, Reply};
use open_shen_resources::Lang;
use open_shen_transport::admin::AdminError;

use super::args::Names;
use super::handler::{self, Handler, LocalRun};
use super::stand_in::{LocalPlayers, NoNames};
use crate::runtime::RuntimeEnv;

pub(crate) struct GameHooks {
    env: RuntimeEnv,
    /// `[game.console] language`, for a line that names none.
    lang: Lang,
    reply_timeout: Duration,
    players: LocalPlayers,
}

impl GameHooks {
    pub(crate) fn new(env: RuntimeEnv, lang: Lang, reply_timeout: Duration) -> Self {
        let players = LocalPlayers(env.login.clone());

        Self { env, lang, reply_timeout, players }
    }
}

impl Hooks for GameHooks {
    type Handler = Handler;
    type Local = LocalRun;

    fn prepare(&self, call: &Call<'_, Handler>) -> Result<Prepared<LocalRun>, Reply> {
        let lang = call.language.and_then(lang_of).unwrap_or(self.lang);
        let names = Names {
            index: self.env.data.names(),
            lang,
            quests: self.env.data.quest(),
        };

        handler::prepare(&self.env.commands, call, &names)
    }

    /// Off the async threads, since a quest report walks every main quest.
    fn run_local(&self, local: LocalRun) -> BoxFuture<Ran> {
        let env = self.env.clone();

        Box::pin(async move {
            let ran = tokio::task::spawn_blocking(move || (local.exec)(&env, &local.words));
            match ran.await {
                Ok(Ok(lines)) => Ok(lines),
                Ok(Err(error)) => Err(AdminError::BadArgument(error)),
                Err(error) => Err(AdminError::Internal(format!("the command task: {error}"))),
            }
        })
    }

    fn track(&self, call: BoxFuture<Ran>) -> BoxFuture<Ran> {
        let run = self.env.audits.spawn(call);
        let reply_timeout = self.reply_timeout;

        Box::pin(async move {
            match tokio::time::timeout(reply_timeout, run).await {
                Ok(Ok(ran)) => ran,
                Ok(Err(error)) => Err(AdminError::Internal(format!("the command task: {error}"))),
                Err(_) => Err(AdminError::Timeout("the command".to_owned())),
            }
        })
    }

    fn remote(&self) -> Handler {
        Handler::Remote
    }

    fn lookup(&self, _: Option<&str>) -> Box<dyn Lookup + '_> {
        Box::new(NoNames)
    }

    fn players(&self) -> &dyn Players {
        &self.players
    }
}

/// The language a dispatcher line names by its code, `Lang::suffix`.
fn lang_of(code: &str) -> Option<Lang> {
    Lang::ALL
        .into_iter()
        .find(|lang| lang.suffix().eq_ignore_ascii_case(code))
}
