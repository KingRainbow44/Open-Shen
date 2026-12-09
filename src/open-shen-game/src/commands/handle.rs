use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock, Weak};
use std::time::Duration;

use open_shen_resources::Lang;
use open_shen_transport::Context;
use open_shen_transport::admin::{AdminError, AdminOutcome, AdminRequest, AdminRouter, Caller};
use open_shen_transport::catalogue::node;
use open_shen_transport::proto::{AuditEntry, ListCommandsReq};
use open_shen_types::{PermissionSet, Uid, UnixMillis};
use tokio::time::Instant;
use tracing::warn;

use super::args::Names;
use super::line::{LineInput, LineResult, render, run_line};
use super::remote::RemoteCommands;
use super::{AccountCall, LocalExec};
use crate::runtime::RuntimeEnv;

/// Any player can chat an unknown name, so those fetch node's table at most this often.
const UNKNOWN_REFRESH_GAP: Duration = Duration::from_secs(5);

/// The console for stdin and worlds.
///
/// Weak, because `Console` holds the env that holds this.
#[derive(Clone, Default)]
pub struct ConsoleHandle(Arc<OnceLock<Weak<Console>>>);

/// One line from any frontend.
///
/// Chat passes its player's own set, language and target.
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
    unknown_refresh: Mutex<Option<Instant>>,
}

impl ConsoleHandle {
    pub(crate) fn attach(&self, console: &Arc<Console>) {
        if self.0.set(Arc::downgrade(console)).is_err() {
            warn!("the console was attached twice; the first game keeps it");
        }
    }

    /// `None` before `run` serves and once it has returned.
    pub(crate) fn get(&self) -> Option<Arc<Console>> {
        self.0.get().and_then(Weak::upgrade)
    }

    /// A stdin line: the operator holds every node and reads names in the config language.
    pub async fn run_operator_line(&self, line: &str, remembered: Option<Uid>) -> Executed {
        let Some(console) = self.get() else {
            return Executed::lines(vec!["error: the game is not serving".to_owned()]);
        };

        let caller = Caller::Console { server: console.env.broker.identity().id };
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
        Self { lines, target: TargetChange::Keep }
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
            unknown_refresh: Mutex::default(),
        }
    }

    /// The one path every frontend awaits: parse, check, route, render.
    pub(crate) async fn execute(&self, call: LineCall<'_>) -> Executed {
        let (outcome, target) = self.outcome(call).await;
        let lines = render(outcome.map(|lines| AdminOutcome { lines }));

        Executed { lines, target }
    }

    /// The structured answer `admin.run` replies with, which `execute` renders.
    pub(crate) async fn outcome(
        &self,
        call: LineCall<'_>,
    ) -> (Result<Vec<String>, AdminError>, TargetChange) {
        let mut result = self.run_line(&call);
        if matches!(result, LineResult::Unknown(_)) && self.claim_unknown_refresh() {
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
            LineResult::Denied { command, target, node } => {
                let refused = AdminError::PermissionDenied(node.as_str().to_owned());
                self.audit_refusal(&call.caller, &command, target, &refused)
                    .await;
                (Err(refused), TargetChange::Keep)
            }
            LineResult::Unknown(name) => {
                let unknown = AdminError::UnknownCommand(format!("{name}; type help"));
                (Err(unknown), TargetChange::Keep)
            }
            LineResult::Local { command, exec, args } => {
                let ran = self.local(&call.caller, command, exec, args).await;
                (ran, TargetChange::Keep)
            }
            LineResult::Account(account) => {
                let changed = self.account(&call.caller, call.permissions, account).await;
                (changed, TargetChange::Keep)
            }
        }
    }

    /// Replaces the region's command table, keeping the previous one on a failed fetch.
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

    fn claim_unknown_refresh(&self) -> bool {
        let now = Instant::now();
        let mut last = self
            .unknown_refresh
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if last.is_some_and(|at| now - at < UNKNOWN_REFRESH_GAP) {
            return false;
        }

        *last = Some(now);

        true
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
                quests: self.env.data.quest(),
            },
            remote: &remote,
            line: call.line,
        };

        run_line(&self.env.commands, input)
    }

    async fn route(&self, request: AdminRequest) -> Result<Vec<String>, AdminError> {
        let router = self.router.clone();
        let run = async move { router.run(request).await.map(|outcome| outcome.lines) };

        self.tracked(run).await
    }

    /// Runs a local command off the async threads, since a quest report walks every main quest.
    async fn local(
        &self,
        caller: &Caller,
        command: &'static str,
        exec: LocalExec,
        args: Vec<String>,
    ) -> Result<Vec<String>, AdminError> {
        let (env, router) = (self.env.clone(), self.router.clone());
        let region = self.env.broker.scope().as_str().to_owned();
        let caller = caller.clone();

        self.tracked(async move {
            let ran = tokio::task::spawn_blocking(move || exec(&env, &args)).await;
            let ran = match ran {
                Ok(Ok(lines)) => Ok(lines),
                Ok(Err(error)) => Err(AdminError::BadArgument(error)),
                Err(error) => Err(AdminError::Internal(format!("the command task: {error}"))),
            };

            let outcome = match &ran {
                Ok(_) => "ok".to_owned(),
                Err(error) => error.to_string(),
            };
            router
                .audit(audit_entry(&region, &caller, command, None, outcome))
                .await;

            ran
        })
        .await
    }

    /// Runs an account call, which the router audits.
    ///
    /// `held` keeps a caller from granting a node it lacks.
    async fn account(
        &self,
        caller: &Caller,
        held: &PermissionSet,
        call: AccountCall,
    ) -> Result<Vec<String>, AdminError> {
        let (router, caller, held) = (self.router.clone(), caller.clone(), held.clone());

        self.tracked(async move {
            match call {
                AccountCall::Set(request) => {
                    let account = router.set_permissions(&caller, &held, request).await?;
                    let (id, set) = (account.account_id, account.permissions);
                    let mut lines = vec![format!("account {id} now holds {set}")];
                    if let Ok(stored) = PermissionSet::parse(&set) {
                        lines.extend(stored.exact_command_warnings());
                    }

                    Ok(lines)
                }
                AccountCall::Replace(request) => {
                    let changed = router.replace_permissions(&caller, &held, request).await?;
                    Ok(vec![format!("replaced the set on {changed} accounts")])
                }
            }
        })
        .await
    }

    /// On the audit tracker, so a late call still writes its row, at shutdown too.
    async fn tracked<F>(&self, call: F) -> Result<Vec<String>, AdminError>
    where
        F: Future<Output = Result<Vec<String>, AdminError>> + Send + 'static,
    {
        let run = self.env.audits.spawn(call);

        match tokio::time::timeout(self.reply_timeout, run).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(error)) => Err(AdminError::Internal(format!("the command task: {error}"))),
            Err(_) => Err(AdminError::Timeout("the command".to_owned())),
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
        let region = self.env.broker.scope().as_str();
        let entry = audit_entry(region, caller, command, target, refused.to_string());
        self.router.audit(entry).await;
    }
}

fn audit_entry(
    region: &str,
    caller: &Caller,
    command: &str,
    target: Option<Uid>,
    outcome: String,
) -> AuditEntry {
    AuditEntry {
        at_ms: UnixMillis::now().0,
        caller: caller.to_string(),
        op: command.to_owned(),
        region: region.to_owned(),
        target_uid: target.map_or(0, |uid| uid.0),
        outcome,
        ..AuditEntry::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::admin::{AdminOp, GrantItemsOp, admin_op};
    use open_shen_transport::catalogue::sdk;
    use open_shen_transport::proto::{
        AccountInfo, AppendAuditRsp, CommandInfo, CommandTargetRule, GetAccountRsp,
        ListCommandsRsp, LocatePlayersRsp, RegisteredCommand, SetPermissionsRsp,
    };
    use open_shen_transport::{
        Broker, BrokerConfig, Delivery, Identity, InProcessBus, QueueGroup, Region, Scope,
        ServiceKind,
    };

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::runtime::RuntimeConfig;
    use crate::runtime::testing::{GAME, empty_registry, env, env_on, game_broker, within};

    fn broker(bus: &InProcessBus, scope: Scope, kind: ServiceKind) -> Broker {
        let identity = Identity::new(scope, kind, GAME).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();

        Broker::in_process(bus, identity, &config)
    }

    fn give() -> AdminRequest {
        AdminRequest {
            caller: Caller::Console { server: GAME },
            region: None,
            target: Some(Uid(100_000_001)),
            server: None,
            op: AdminOp {
                op: Some(admin_op::Op::GrantItems(GrantItemsOp::default())),
                ..AdminOp::default()
            },
            line: None,
        }
    }

    #[tokio::test]
    async fn a_command_past_the_reply_deadline_still_writes_its_audit_row() {
        let (bus, game) = game_broker();
        let node = broker(
            &bus,
            Scope::Region(Region::new("dev").unwrap()),
            ServiceKind::Node,
        );
        let locate = node.route(&node::PLAYER_LOCATE);
        let group = |kind| Delivery::Queue(QueueGroup::service(kind));
        let mut locates = node.serve(&locate, group(ServiceKind::Node)).await.unwrap();
        let sdk_broker = broker(&bus, Scope::Global, ServiceKind::Sdk);
        let append = sdk_broker.route(&sdk::AUDIT_APPEND);
        let mut audits = sdk_broker
            .serve(&append, group(ServiceKind::Sdk))
            .await
            .unwrap();
        let login_save = LoginSaveConfig::default();
        let (env, _saves) = env_on(empty_registry(), RuntimeConfig::default(), game, login_save);
        let console = Console::new(env, Lang::En, Duration::from_millis(50));

        let routed = console.route(give()).await;

        assert_eq!(routed, Err(AdminError::Timeout("the command".to_owned())));
        assert_eq!(console.env.audits.len(), 1, "the drain holds it");
        let asked = within(locates.next()).await.unwrap();
        let _ = asked.reply(&LocatePlayersRsp::default()).await;
        let audit = within(audits.next()).await.unwrap();
        let entry = audit.message.entry.clone().unwrap();
        assert_eq!(
            (entry.op.as_str(), entry.target_uid),
            ("grant_items", 100_000_001)
        );
    }

    #[tokio::test]
    async fn a_refusal_writes_one_audit_row() {
        let (bus, game) = game_broker();
        let sdk_broker = broker(&bus, Scope::Global, ServiceKind::Sdk);
        let append = sdk_broker.route(&sdk::AUDIT_APPEND);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Sdk));
        let mut audits = sdk_broker.serve(&append, group).await.unwrap();
        let login_save = LoginSaveConfig::default();
        let (env, _saves) = env_on(empty_registry(), RuntimeConfig::default(), game, login_save);
        let console = Arc::new(Console::new(env, Lang::En, Duration::from_secs(10)));

        let refused = tokio::spawn({
            let console = console.clone();
            async move {
                let none = PermissionSet::default();
                let call = LineCall {
                    caller: Caller::Player(Uid(100_000_001)),
                    permissions: &none,
                    remembered: None,
                    lang: None,
                    line: "give 202 1",
                };
                console.execute(call).await
            }
        });

        let audit = within(audits.next()).await.unwrap();
        let entry = audit.message.entry.clone().unwrap();
        audit.reply(&AppendAuditRsp::default()).await.unwrap();

        let executed = within(refused).await.unwrap();
        assert_eq!(executed.lines, ["error: no permission: command.give"]);
        assert_eq!((entry.op.as_str(), entry.target_uid), ("give", 100_000_001));
        let second = tokio::time::timeout(Duration::from_millis(50), audits.next()).await;
        assert!(second.is_err(), "one row only");
    }

    /// `line` from `caller` holding `held`, on its own task so the test can answer the broker.
    fn spawn_line(
        console: &Arc<Console>,
        caller: Caller,
        held: &str,
        line: &'static str,
    ) -> tokio::task::JoinHandle<Executed> {
        let (console, held) = (console.clone(), PermissionSet::parse(held).unwrap());
        tokio::spawn(async move {
            let call = LineCall {
                caller,
                permissions: &held,
                remembered: None,
                lang: None,
                line,
            };
            console.execute(call).await
        })
    }

    #[tokio::test]
    async fn a_local_run_writes_one_audit_row() {
        let (bus, game) = game_broker();
        let sdk_broker = broker(&bus, Scope::Global, ServiceKind::Sdk);
        let append = sdk_broker.route(&sdk::AUDIT_APPEND);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Sdk));
        let mut audits = sdk_broker.serve(&append, group).await.unwrap();
        let login_save = LoginSaveConfig::default();
        let (env, _saves) = env_on(empty_registry(), RuntimeConfig::default(), game, login_save);
        let console = Arc::new(Console::new(env, Lang::En, Duration::from_secs(10)));
        let operator = Caller::Console { server: GAME };

        let ran = spawn_line(&console, operator, "*", "quest-report --live");
        let audit = within(audits.next()).await.unwrap();
        let entry = audit.message.entry.clone().unwrap();
        audit.reply(&AppendAuditRsp::default()).await.unwrap();

        let executed = within(ran).await.unwrap();
        assert!(
            executed.lines[0].starts_with("pack 7.2.0: 0 main quests"),
            "{:?}",
            executed.lines
        );
        assert_eq!(
            (entry.op.as_str(), entry.target_uid, entry.outcome.as_str()),
            ("quest-report", 0, "ok")
        );
        let second = tokio::time::timeout(Duration::from_millis(50), audits.next()).await;
        assert!(second.is_err(), "one row only");
    }

    #[tokio::test]
    async fn an_account_call_passes_the_callers_own_set_as_held() {
        let (bus, game) = game_broker();
        let sdk_broker = broker(&bus, Scope::Global, ServiceKind::Sdk);
        let group = || Delivery::Queue(QueueGroup::service(ServiceKind::Sdk));
        let get = sdk_broker.route(&sdk::ACCOUNT_GET);
        let mut gets = sdk_broker.serve(&get, group()).await.unwrap();
        let set = sdk_broker.route(&sdk::ACCOUNT_SET_PERMISSIONS);
        let mut sets = sdk_broker.serve(&set, group()).await.unwrap();
        let append = sdk_broker.route(&sdk::AUDIT_APPEND);
        let mut audits = sdk_broker.serve(&append, group()).await.unwrap();
        let login_save = LoginSaveConfig::default();
        let (env, _saves) = env_on(empty_registry(), RuntimeConfig::default(), game, login_save);
        let console = Arc::new(Console::new(env, Lang::En, Duration::from_secs(10)));
        let account = |permissions: &str| AccountInfo {
            account_id: 7,
            permissions: permissions.to_owned(),
            ..AccountInfo::default()
        };

        let player = Caller::Player(Uid(100_000_001));
        let held = "admin.account.permissions,command.give";

        let refused = spawn_line(&console, player, held, "permission set 7 command.*");
        let asked = within(gets.next()).await.unwrap();
        let current = GetAccountRsp {
            account: Some(account("")),
            ..GetAccountRsp::default()
        };

        asked.reply(&current).await.unwrap();
        let audit = within(audits.next()).await.unwrap();
        audit.reply(&AppendAuditRsp::default()).await.unwrap();
        let refused = within(refused).await.unwrap();

        let operator = Caller::Console { server: GAME };
        let granted = spawn_line(&console, operator, "*", "permission set 7 command.*");
        let asked = within(gets.next()).await.unwrap();
        asked.reply(&current).await.unwrap();
        let written = within(sets.next()).await.unwrap();
        let rsp = SetPermissionsRsp {
            account: Some(account(&written.message.permissions)),
            ..SetPermissionsRsp::default()
        };

        written.reply(&rsp).await.unwrap();
        let audit = within(audits.next()).await.unwrap();
        audit.reply(&AppendAuditRsp::default()).await.unwrap();
        let granted = within(granted).await.unwrap();

        assert_eq!(refused.lines, ["error: no permission: command.*"]);
        assert_eq!(granted.lines, ["account 7 now holds command.*"]);
    }

    fn listing(names: &[&str]) -> ListCommandsRsp {
        let commands = names
            .iter()
            .map(|&name| RegisteredCommand {
                info: Some(CommandInfo {
                    name: name.to_owned(),
                    node: format!("command.{name}"),
                    target: CommandTargetRule::ONLINE,
                    ..CommandInfo::default()
                }),
                server_ids: vec![GAME.get()],
                ..RegisteredCommand::default()
            })
            .collect();
        ListCommandsRsp { commands, ..ListCommandsRsp::default() }
    }

    #[tokio::test]
    async fn a_refresh_replaces_the_table() {
        let (bus, game) = game_broker();
        let node = broker(
            &bus,
            Scope::Region(Region::new("dev").unwrap()),
            ServiceKind::Node,
        );
        let list = node.route(&node::COMMANDS_LIST);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let mut lists = node.serve(&list, group).await.unwrap();
        let login_save = LoginSaveConfig::default();
        let (env, _saves) = env_on(empty_registry(), RuntimeConfig::default(), game, login_save);
        let console = Arc::new(Console::new(env, Lang::En, Duration::from_secs(10)));
        let table = |console: &Console, name: &str| {
            let remote = console.remote.read().unwrap().clone();
            remote.get(name).is_some()
        };

        for names in [&["rain", "snow"][..], &["hail"][..]] {
            let refresh = tokio::spawn({
                let console = console.clone();
                async move { console.refresh().await }
            });
            let asked = within(lists.next()).await.unwrap();
            asked.reply(&listing(names)).await.unwrap();
            within(refresh).await.unwrap();
        }

        assert!(table(&console, "hail"));
        assert!(!table(&console, "rain"));
        assert!(!table(&console, "snow"));
    }

    #[tokio::test(start_paused = true)]
    async fn unknown_names_fetch_the_command_table_at_most_once_per_gap() {
        let console = Console::new(env(empty_registry()), Lang::En, Duration::from_secs(10));

        let first = console.claim_unknown_refresh();
        let soon = console.claim_unknown_refresh();
        tokio::time::advance(UNKNOWN_REFRESH_GAP - Duration::from_millis(1)).await;
        let early = console.claim_unknown_refresh();
        tokio::time::advance(Duration::from_millis(1)).await;
        let after = console.claim_unknown_refresh();

        assert_eq!([first, soon, early, after], [true, false, false, true]);
    }
}
