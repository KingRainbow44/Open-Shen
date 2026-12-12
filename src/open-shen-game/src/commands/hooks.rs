//! What the dispatcher needs from the game: the handlers, the env, the audit tracker.

use std::time::Duration;

use open_shen_command_dispatch::{Attempt, BoxFuture, Call, Hooks, Prepared, Ran};
use open_shen_commands::{Lookup, Origin, Reply};
use open_shen_i18n::Locale;
use open_shen_resources::Lang;
use open_shen_transport::admin::AdminError;
use open_shen_types::Uid;
use tokio::task::JoinError;
use tracing::warn;

use super::handler::{self, Handler, LocalRun};
use super::lookup::PackLookup;
use crate::admin::serve::origin_of;
use crate::runtime::RuntimeEnv;

pub(crate) struct GameHooks {
    env: RuntimeEnv,
    /// `[game.console] language`, for a line that names none.
    lang: Lang,
    reply_timeout: Duration,
}

impl GameHooks {
    pub(crate) fn new(env: RuntimeEnv, lang: Lang, reply_timeout: Duration) -> Self {
        Self { env, lang, reply_timeout }
    }

    fn lang_of(&self, language: Option<&str>) -> Lang {
        language.and_then(lang_of).unwrap_or(self.lang)
    }
}

impl Hooks for GameHooks {
    type Handler = Handler;
    type Local = LocalRun;

    fn prepare(&self, call: &Call<'_, Handler>) -> Result<Prepared<LocalRun>, Reply> {
        handler::prepare(call, self.env.commands.get().tree_hash(call.command))
    }

    /// Off the async threads, since a quest report walks every main quest.
    fn run_local(&self, local: LocalRun) -> BoxFuture<Ran> {
        let env = self.env.clone();

        Box::pin(async move {
            let ran = tokio::task::spawn_blocking(move || local.run(&env));
            match ran.await {
                Ok(Ok(reply)) => Ok(reply),
                Ok(Err(error)) => Err(AdminError::BadArgument(error)),
                Err(error) => Err(stopped(&error)),
            }
        })
    }

    fn track(&self, call: BoxFuture<Ran>) -> BoxFuture<Ran> {
        let run = self.env.audits.spawn(call);
        let reply_timeout = self.reply_timeout;

        Box::pin(async move {
            match tokio::time::timeout(reply_timeout, run).await {
                Ok(Ok(ran)) => ran,
                Ok(Err(error)) => Err(stopped(&error)),
                Err(_) => Err(AdminError::Timeout("command".to_owned())),
            }
        })
    }

    fn remote(&self, tree_hash: Option<u64>) -> Handler {
        Handler::Remote(tree_hash)
    }

    fn locale(&self, language: Option<&str>) -> Locale {
        Locale::from(self.lang_of(language))
    }

    /// Names in the console's language when the pack has none in the line's.
    fn lookup(&self, language: Option<&str>) -> Box<dyn Lookup + '_> {
        let names = self.env.data.names();
        let lang = language.and_then(lang_of).filter(|lang| names.has(*lang));
        let lookup = PackLookup::new(&self.env.data, lang.unwrap_or(self.lang));

        Box::new(lookup.with_groups(self.env.preset.group_index()))
    }

    fn origin(&self, uid: Uid) -> BoxFuture<Option<Origin>> {
        let env = self.env.clone();

        Box::pin(async move { origin_of(&env, uid).await.ok() })
    }

    fn same_world(&self, uid: Uid, other: Uid) -> bool {
        let locator = &self.env.login.locator;
        let (Some(world), Some(other)) = (locator.world_of(uid), locator.world_of(other)) else {
            return false;
        };

        world.id() == other.id()
    }

    #[cfg(feature = "plugins")]
    fn admit(&self, attempt: Attempt, call: BoxFuture<Ran>) -> BoxFuture<Ran> {
        let Some(plugins) = self.env.plugins.clone() else {
            return call;
        };
        let locale = self.locale(attempt.language.as_deref());

        crate::plugin::admit(plugins, locale, attempt, call)
    }

    #[cfg(not(feature = "plugins"))]
    fn admit(&self, _: Attempt, call: BoxFuture<Ran>) -> BoxFuture<Ran> {
        call
    }
}

/// A panicked command's dump goes to the log, never into the reply.
fn stopped(error: &JoinError) -> AdminError {
    warn!(%error, "command task failed");

    AdminError::Internal("the command stopped before it answered".to_owned())
}

/// The language a dispatcher line names by its `Lang::suffix` or BCP 47 tag.
pub(super) fn lang_of(code: &str) -> Option<Lang> {
    let suffix = Lang::ALL
        .into_iter()
        .find(|lang| lang.suffix().eq_ignore_ascii_case(code));

    suffix.or_else(|| Locale::from_tag(code).map(Lang::from))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_names_its_language_by_text_map_code_or_bcp_47_tag() {
        assert_eq!(lang_of("chs"), Some(Lang::Chs));
        assert_eq!(lang_of("ja-JP"), Some(Lang::Jp));
        assert_eq!(lang_of("zh_tw"), Some(Lang::Cht));
        assert_eq!(lang_of("Klingon"), None);
    }
}
