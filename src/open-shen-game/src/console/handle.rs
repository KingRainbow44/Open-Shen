use std::sync::{Arc, OnceLock, PoisonError, RwLock};
use std::time::Duration;

use open_shen_resources::Lang;
use open_shen_transport::Context;
use open_shen_transport::admin::{AdminError, AdminOutcome, AdminRequest, AdminRouter, Caller};
use open_shen_transport::catalogue::node;
use open_shen_transport::proto::{AuditEntry, ListCommandsReq};
use open_shen_types::{PermissionSet, Uid, UnixMillis};
use tracing::warn;

use super::args::Names;
use super::frontend::{LineInput, LineResult, render, run_line};
use super::remote::RemoteCommands;
use crate::runtime::RuntimeEnv;

/// The game's console, for the stdin reader; it answers once the game is serving.
#[derive(Clone, Default)]
pub struct ConsoleHandle(Arc<OnceLock<Arc<Console>>>);

/// One line from any frontend; chat passes its player's own set, language and target.
pub struct LineCall<'a> {
    pub caller: Caller,
    pub permissions: &'a PermissionSet,
    pub remembered: Option<Uid>,
    /// `None` reads names in `[game.console] language`.
    pub lang: Option<Lang>,
    pub line: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetChange {
    Keep,
    Set(Uid),
    Clear,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Executed {
    pub lines: Vec<String>,
    pub target: TargetChange,
}

pub(crate) struct Console {
    pub env: RuntimeEnv,
    router: AdminRouter,
    remote: RwLock<Arc<RemoteCommands>>,
    lang: Lang,
    reply_timeout: Duration,
}

impl ConsoleHandle {
    pub(crate) fn attach(&self, console: Arc<Console>) {
        if self.0.set(console).is_err() {
            warn!("the console was attached twice; the first game keeps it");
        }
    }

    /// A stdin line: the operator holds every node and reads names in the config language.
    pub async fn run_operator_line(&self, line: &str, remembered: Option<Uid>) -> Executed {
        let Some(console) = self.0.get() else {
            return Executed::lines(vec!["error: the game is still starting".to_owned()]);
        };
        let caller = Caller::Console {
            server: console.env.broker.identity().id,
        };
        let all = PermissionSet::all();
        let call = LineCall {
            caller,
            permissions: &all,
            remembered,
            lang: None,
            line,
        };

        console.execute(call).await
    }
}

impl Executed {
    fn lines(lines: Vec<String>) -> Self {
        Self {
            lines,
            target: TargetChange::Keep,
        }
    }
}

impl Console {
    pub(crate) fn new(env: RuntimeEnv, lang: Lang, reply_timeout: Duration) -> Self {
        Self {
            router: AdminRouter::new(env.broker.clone()),
            env,
            remote: RwLock::default(),
            lang,
            reply_timeout,
        }
    }

    /// The one path every frontend awaits: parse, check, route, render.
    pub(crate) async fn execute(&self, call: LineCall<'_>) -> Executed {
        let (outcome, target) = self.outcome(call).await;
        let lines = render(outcome.map(|lines| AdminOutcome { lines }));

        Executed { lines, target }
    }

    /// The structured answer `admin.run` replies with; `execute` renders it.
    pub(crate) async fn outcome(
        &self,
        call: LineCall<'_>,
    ) -> (Result<Vec<String>, AdminError>, TargetChange) {
        let mut result = self.run_line(&call);
        if matches!(result, LineResult::Unknown(_)) {
            self.refresh().await;
            result = self.run_line(&call);
        }

        match result {
            LineResult::Route(request) => (self.route(request).await, TargetChange::Keep),
            LineResult::Reply(lines) => (Ok(lines), TargetChange::Keep),
            LineResult::Invalid { error, usage } => {
                let error = match usage {
                    Some(usage) => format!("{error}; usage: {usage}"),
                    None => error,
                };
                (Err(AdminError::BadArgument(error)), TargetChange::Keep)
            }
            LineResult::SetTarget(Some(uid)) => (
                Ok(vec![format!("target set to {uid}")]),
                TargetChange::Set(uid),
            ),
            LineResult::SetTarget(None) => {
                (Ok(vec!["target cleared".to_owned()]), TargetChange::Clear)
            }
            LineResult::Denied {
                command,
                target,
                node,
            } => {
                let refused = AdminError::PermissionDenied(node.as_str().to_owned());
                self.audit_refusal(&call.caller, &command, target, &refused)
                    .await;
                (Err(refused), TargetChange::Keep)
            }
            LineResult::Unknown(name) => {
                let unknown = AdminError::UnknownCommand(format!("{name}; type help"));
                (Err(unknown), TargetChange::Keep)
            }
        }
    }

    /// Replaces the region's command table; a failed fetch keeps the previous one.
    pub(crate) async fn refresh(&self) {
        let broker = &self.env.broker;
        let route = broker.route(&node::COMMANDS_LIST);
        let (request, context) = (ListCommandsReq::default(), Context::new_trace());
        let table = match broker.request(&route, &request, &context).await {
            Ok(listing) => RemoteCommands::from_listing(listing),
            Err(error) => {
                warn!("node's command table not refreshed: {error}");
                return;
            }
        };
        match table {
            Ok(table) => {
                *self.remote.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(table)
            }
            Err(retcode) => warn!("node refused the command table with {}", retcode.0),
        }
    }

    fn run_line(&self, call: &LineCall<'_>) -> LineResult {
        let remote = self
            .remote
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let input = LineInput {
            caller: call.caller.clone(),
            permissions: call.permissions,
            remembered: call.remembered,
            names: Names {
                index: self.env.data.names(),
                lang: call.lang.unwrap_or(self.lang),
            },
            remote: &remote,
            line: call.line,
        };

        run_line(&self.env.commands, input)
    }

    async fn route(&self, request: AdminRequest) -> Result<Vec<String>, AdminError> {
        let ran = tokio::time::timeout(self.reply_timeout, self.router.run(request)).await;
        match ran {
            Ok(outcome) => outcome.map(|outcome| outcome.lines),
            Err(_) => Err(AdminError::Timeout("the command")),
        }
    }

    /// A refusal never reaches the router, so the frontend writes its row.
    async fn audit_refusal(
        &self,
        caller: &Caller,
        command: &str,
        target: Option<Uid>,
        refused: &AdminError,
    ) {
        let entry = AuditEntry {
            at_ms: UnixMillis::now().0,
            caller: caller.to_string(),
            op: command.to_owned(),
            region: self.env.broker.scope().as_str().to_owned(),
            target_uid: target.map_or(0, |uid| uid.0),
            outcome: refused.to_string(),
            ..AuditEntry::default()
        };
        self.router.audit(entry).await;
    }
}
