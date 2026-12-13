//! What the dispatcher needs from the game: the handlers, the env, the audit tracker.

use std::sync::Arc;
use std::time::Duration;

use open_shen_command_dispatch::{Attempt, BoxFuture, Call, Hooks, Prepared, Ran};
use open_shen_commands::{Lookup, Origin, Reply};
use open_shen_i18n::Locale;
use open_shen_resources::Lang;
use open_shen_transport::OperatorKey;
use open_shen_transport::admin::{AdminError, Caller};
use open_shen_types::Uid;
use tokio::task::JoinError;
use tracing::warn;

use super::handler::{self, Handler, LocalRun};
use crate::admin::serve::origin_of;
use crate::commands::lookup::PackLookup;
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

    fn operator(&self, caller: &Caller) -> Option<Arc<OperatorKey>> {
        let Caller::Player(uid) = caller else {
            return None;
        };

        self.env.login.locator.get(*uid)?.operator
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
    use open_shen_transport::{OperatorTokenKind, ServerId};
    use open_shen_types::{AccountId, PermissionSet, UnixMillis};

    use super::*;
    use crate::login::{LoginEpoch, OnlineEntry};
    use crate::runtime::testing::{big, empty_registry, env};

    #[test]
    fn a_line_names_its_language_by_text_map_code_or_bcp_47_tag() {
        assert_eq!(lang_of("chs"), Some(Lang::Chs));
        assert_eq!(lang_of("ja-JP"), Some(Lang::Jp));
        assert_eq!(lang_of("zh_tw"), Some(Lang::Cht));
        assert_eq!(lang_of("Klingon"), None);
    }

    #[tokio::test]
    async fn only_a_player_caller_signs_with_its_logins_operator_key() {
        let (env, uid) = (env(empty_registry()), Uid(100_000_001));
        let key = OperatorKey::from_token(AccountId(1), OperatorTokenKind::Combo, "token");
        let key = Arc::new(key);
        let entry = OnlineEntry {
            world: env.directory.get_or_start(big(uid.0), &env),
            session: None,
            epoch: LoginEpoch::new(1).unwrap(),
            account: AccountId(1),
            permissions: PermissionSet::empty(),
            created_at: UnixMillis(0),
            account_updated_at: Default::default(),
            operator: Some(key.clone()),
        };
        env.login.locator.insert(uid, entry);
        let hooks = GameHooks::new(env, Lang::En, Duration::from_secs(1));

        let signed = hooks.operator(&Caller::Player(uid)).unwrap();
        assert!(Arc::ptr_eq(&signed, &key));
        let console = Caller::Console { server: ServerId::new(1).unwrap() };
        assert!(hooks.operator(&console).is_none());
        assert!(hooks.operator(&Caller::Token("admin".to_owned())).is_none());
    }
}
