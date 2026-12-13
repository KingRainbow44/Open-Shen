//! `Dispatcher`: one typed line in, one reply out, every frontend alike.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use open_shen_commands::reader;
use open_shen_commands::render::{message, plain};
use open_shen_commands::{
    Args, CommandRegistry, CommandTree, Context, Dispatch, Found, HelpLayout, LineOutcome, Lookup,
    OnlinePlayer, Origin, PlayerSpec, Players, Reply, RunId, Status, Suggestions, TargetSource,
    Text, Unresolved, denied,
};
use open_shen_i18n::Locale;
use open_shen_transport::admin::{
    AdminError, AdminRequest, AdminRouter, Caller, CommandLine, ProtoOp, audit_outcome, flag_node,
};
use open_shen_transport::catalogue::node;
use open_shen_transport::proto::ListCommandsReq;
use open_shen_transport::{Broker, Context as TraceContext};
use open_shen_types::{PermissionNode, PermissionSet, Uid};
use tokio::sync::Mutex as AsyncMutex;
use tokio::time::Instant;
use tracing::warn;

use crate::aim::form::{Aimed, Form, aimed};
use crate::aim::online::{OnlineTable, Snapshot, Watched};
use crate::aim::{Aim, Many, anchor, refused};
use crate::audit::Row;
use crate::fan_out::{fan_out, fold};
use crate::hook::{AccountCall, Attempt, BoxFuture, Call, Hooks, Prepared, Ran};
use crate::outcome::reply;
use crate::remote::install;

/// Any player can chat an unknown name, so those fetch node's table at most this often.
const UNKNOWN_REFRESH_GAP: Duration = Duration::from_secs(5);

pub struct Dispatcher<K: Hooks> {
    hooks: K,
    router: AdminRouter,
    broker: Broker,
    registry: RwLock<CommandRegistry<K::Handler>>,
    /// The nodes of other games' trees we read as raw words, so their own games check them.
    lenient: RwLock<Vec<PermissionNode>>,
    /// Per command name, how many refreshes warned about it.
    warned: Mutex<HashMap<String, u32>>,
    unknown_refresh: RefreshGate,
    online: OnlineTable,
    /// Held across a fetch of `online`, so overlapping lines share one.
    fetching: AsyncMutex<()>,
}

/// When an unknown name last fetched node's table.
#[derive(Default)]
struct RefreshGate(Mutex<Option<Instant>>);

/// One line from any frontend.
pub struct Line<'a> {
    pub caller: Caller,
    /// The console operator passes `PermissionSet::all()`.
    pub permissions: &'a PermissionSet,
    pub remembered: Option<PlayerSpec>,
    pub remembers: Remembers,
    /// A client language code such as `EN`; `None` reads names in the process default.
    pub language: Option<&'a str>,
    pub help: HelpLayout,
    pub text: &'a str,
}

/// Whether the frontend keeps what a `target` line sets for its later lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remembers {
    Target,
    /// The frontend keeps no target of its own; `remembered` may still carry one per line.
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetChange {
    Keep,
    Set(PlayerSpec),
    Clear,
}

#[derive(Debug, PartialEq)]
pub struct Executed {
    pub reply: Reply,
    /// Why the line failed, as the code `admin.run` answers with; `None` when it ran.
    pub error: Option<AdminError>,
    pub target: TargetChange,
    /// Did the line leave its target out and reach a reply about the remembered one?
    pub remembered: bool,
}

enum Step<L> {
    Done(Executed),
    /// Names no command this game knows, so node's table may be stale.
    Unknown(Executed),
    Refused(Executed, Row),
    Run(Run<L>),
    /// One run per player, lowest uid first.
    Fan(Vec<(Uid, Run<L>)>),
}

/// A planned line: ready to settle, or aimed at players only an await can name.
enum Planned<H, L> {
    Step(Step<L>),
    Expand(Expand<H>),
}

/// A planned line, and whether it fell back on the remembered target.
struct Plan<H, L> {
    planned: Planned<H, L>,
    remembered: bool,
}

/// A line aimed at `@a` or `@w`, with what a run for each of its players needs.
struct Expand<H> {
    tree: CommandTree<H>,
    run: RunId,
    many: Many,
    /// Still holding `~`, resolved against `origin` once the grants pass.
    args: Args,
    form: Form,
    origin: Option<Origin>,
}

struct Run<L> {
    kind: RunKind<L>,
    row: Row,
}

enum RunKind<L> {
    Route(Box<AdminRequest>),
    Local(L),
    Account(AccountCall),
    Proto(ProtoOp),
}

impl Executed {
    /// The reply as plain lines, as a terminal without color or a chat prints it.
    pub fn lines(&self) -> Vec<String> {
        plain(&self.reply)
    }

    pub fn answered(reply: Reply) -> Self {
        Self {
            reply,
            error: None,
            target: TargetChange::Keep,
            remembered: false,
        }
    }

    pub fn failed(reply: Reply, error: AdminError) -> Self {
        Self {
            reply,
            error: Some(error),
            target: TargetChange::Keep,
            remembered: false,
        }
    }

    fn ran(ran: Ran, locale: Locale) -> Self {
        Self {
            reply: reply(&ran, locale),
            error: ran.err(),
            target: TargetChange::Keep,
            remembered: false,
        }
    }

    fn invalid(reply: Reply) -> Self {
        let error = AdminError::BadArgument(message(&reply));
        Self::failed(reply, error)
    }

    fn target(target: Option<PlayerSpec>, locale: Locale) -> Self {
        const PLAYER_MARK: char = '\u{e000}';

        let (reply, target) = match target {
            Some(spec) => {
                // A private-use mark stands in for the player, so it keeps its color.
                let player = [("player", PLAYER_MARK.to_string().into())];
                let template = locale
                    .format("commands-target-set", &player)
                    .replace('{', "{{")
                    .replace('}', "}}")
                    .replace(PLAYER_MARK, "{player:player}");
                let set = Text::template(&template, &[("player", &spec)]);
                (Reply::success(set), TargetChange::Set(spec))
            }
            None => (
                Reply::success(locale.text("commands-target-cleared")),
                TargetChange::Clear,
            ),
        };

        Self { reply, error: None, target, remembered: false }
    }
}

impl<H, L> Planned<H, L> {
    /// Whether the line was answered with an error before anything ran.
    fn failed(&self) -> bool {
        match self {
            Self::Step(Step::Done(executed) | Step::Unknown(executed)) => executed.error.is_some(),
            _ => false,
        }
    }
}

impl<H, L> From<Step<L>> for Planned<H, L> {
    fn from(step: Step<L>) -> Self {
        Self::Step(step)
    }
}

impl<K: Hooks> Dispatcher<K> {
    pub fn new(registry: CommandRegistry<K::Handler>, hooks: K, broker: Broker) -> Self {
        Self {
            hooks,
            router: AdminRouter::new(broker.clone()),
            broker,
            registry: RwLock::new(registry),
            lenient: RwLock::default(),
            warned: Mutex::default(),
            unknown_refresh: RefreshGate::default(),
            online: OnlineTable::default(),
            fetching: AsyncMutex::new(()),
        }
    }

    pub fn hooks(&self) -> &K {
        &self.hooks
    }

    /// Reads this process's commands and the other games' from node, under the registry's lock.
    pub fn registry<T>(&self, read: impl FnOnce(&CommandRegistry<K::Handler>) -> T) -> T {
        read(&self.registry.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Swaps in this process's rebuilt commands. The other games' are gone until `refresh`.
    pub fn replace_local(&self, registry: CommandRegistry<K::Handler>) {
        *self
            .registry
            .write()
            .unwrap_or_else(PoisonError::into_inner) = registry;
    }

    /// Parses, checks, routes or runs the line, and writes the rows the router does not.
    pub async fn execute(&self, line: Line<'_>) -> Executed {
        self.audited(&line).await.0
    }

    /// `execute` for `admin.run`, where a line that ran nothing gets a row too.
    pub async fn execute_audited(&self, line: Line<'_>) -> Executed {
        let (executed, audited) = self.audited(&line).await;
        if !audited {
            let name = command_words(line.text).into_iter().next();
            let target = match line.remembered {
                Some(PlayerSpec::Uid(uid)) => Some(uid),
                _ => None,
            };
            let row = Row {
                command: format!("run {}", name.unwrap_or_default()),
                target,
                line: CommandLine {
                    typed: line.text.to_owned(),
                    canonical: String::new(),
                },
            };

            let outcome = executed
                .error
                .as_ref()
                .map_or_else(|| audit_outcome(&executed.reply), ToString::to_string);
            self.router
                .audit(row.entry(self.region(), &line.caller, outcome))
                .await;
        }

        executed
    }

    /// The reply, and whether a row was written for it.
    async fn audited(&self, line: &Line<'_>) -> (Executed, bool) {
        let origin = match reads_origin(line) {
            Some(uid) => self.hooks.origin(uid).await,
            None => None,
        };

        let mut plan = self.plan_online(line, origin.as_ref()).await;
        let unknown = matches!(plan.planned, Planned::Step(Step::Unknown(_)));
        if unknown && self.unknown_refresh.claim() {
            self.refresh().await;
            plan = self.plan_online(line, origin.as_ref()).await;
        }

        let Plan { planned, remembered } = plan;
        let step = match planned {
            Planned::Step(step) => step,
            Planned::Expand(expand) => self.expand(expand, line).await,
        };

        let (mut executed, audited) = self.settle(step, line).await;
        executed.remembered = remembered;

        (executed, audited)
    }

    /// Runs or answers the step, and says whether a row was written for it.
    async fn settle(&self, step: Step<K::Local>, line: &Line<'_>) -> (Executed, bool) {
        match step {
            Step::Done(executed) | Step::Unknown(executed) => (executed, false),
            Step::Refused(executed, row) => {
                let outcome = executed.error.as_ref().map(ToString::to_string);
                let entry = row.entry(self.region(), &line.caller, outcome.unwrap_or_default());
                self.router.audit(entry).await;

                (executed, true)
            }
            Step::Run(run) => {
                let ran = self.hooks.track(self.call(run, line)).await;
                (Executed::ran(ran, self.locale(line)), true)
            }
            Step::Fan(runs) => {
                let launch = |run| self.hooks.track(self.call(run, line));
                let ran = fan_out(runs, launch).await;
                (fold(ran, self.locale(line)), true)
            }
        }
    }

    /// What the line's caller may type at `cursor`, a byte offset into its text.
    pub async fn suggest(&self, line: &Line<'_>, cursor: usize) -> Suggestions {
        let players = self.online_now().await;

        self.suggest_with(line, cursor, &*players)
    }

    /// `plan`, again on a fresh online table when the line named a player the old one may lack.
    async fn plan_online(
        &self,
        line: &Line<'_>,
        origin: Option<&Origin>,
    ) -> Plan<K::Handler, K::Local> {
        let snapshot = self.online.current();
        {
            let watched = Watched::new(&snapshot);
            let plan = self.plan(line, &watched, origin);
            // A remembered target stands in for a player the stale table lacks.
            let matters = plan.planned.failed() || line.remembered.is_some();
            if !watched.stale(matters) {
                return plan;
            }
        }

        let snapshot = self.fresh_online(&snapshot).await;

        self.plan(line, &*snapshot, origin)
    }

    /// A table newer than `seen`, one fetch however many lines ask for it at once.
    async fn fresh_online(&self, seen: &Arc<Snapshot>) -> Arc<Snapshot> {
        let _fetching = self.fetching.lock().await;
        let current = self.online.current();
        if !Arc::ptr_eq(&current, seen) {
            return current;
        }

        match self.fetch_online().await {
            Ok(fresh) => fresh,
            // Kept as fresh, so a node outage costs one failed fetch per gap, not one per line.
            Err(error) => {
                warn!("node's online table not refreshed: {error}");
                self.online.store(seen.players().to_vec())
            }
        }
    }

    async fn fetch_online(&self) -> Result<Arc<Snapshot>, AdminError> {
        let listed = self.router.list_online(None, "").await?;
        let players = listed.into_iter().map(|player| OnlinePlayer {
            uid: Uid(player.uid),
            nickname: player.nickname.into(),
        });

        Ok(self.online.store(players.collect()))
    }

    /// Node's online table, fetched again once it is old.
    async fn online_now(&self) -> Arc<Snapshot> {
        let snapshot = self.online.current();
        match snapshot.old() {
            true => self.fresh_online(&snapshot).await,
            false => snapshot,
        }
    }

    /// The online players whose nickname starts with `prefix`, in any case.
    pub async fn online(&self, prefix: &str) -> Vec<OnlinePlayer> {
        self.online_now().await.online(prefix)
    }

    /// `online` on the table as last fetched, never fetching; nobody before the first fetch.
    pub fn online_cached(&self, prefix: &str) -> Vec<OnlinePlayer> {
        self.online.current().online(prefix)
    }

    /// Replaces the other games' commands, keeping the previous ones on a failed fetch.
    pub async fn refresh(&self) {
        let route = self.broker.route(&node::COMMANDS_LIST);
        let (request, context) = (ListCommandsReq::default(), TraceContext::new_trace());
        let listing = match self.broker.request(&route, &request, &context).await {
            Ok(listing) => listing,
            Err(error) => {
                warn!("node's command table not refreshed: {error}");
                return;
            }
        };

        let mut registry = self
            .registry
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let installed = match install(&mut registry, listing, |hash| self.hooks.remote(hash)) {
            Ok(installed) => installed,
            Err(retcode) => {
                warn!("node refused the command table with {}", retcode.0);
                return;
            }
        };

        *self.lenient.write().unwrap_or_else(PoisonError::into_inner) = installed.lenient;
        drop(registry);
        for (name, message) in installed.warnings {
            self.warn_throttled(name, &message);
        }
    }

    /// Every refresh reads the table again, so each command warns on powers of two.
    fn warn_throttled(&self, name: String, message: &str) {
        let mut warned = self.warned.lock().unwrap_or_else(PoisonError::into_inner);
        let count = warned.entry(name).or_default();
        *count += 1;
        if *count == 1 || count.is_power_of_two() {
            warn!("{message} ({count} refreshes so far)");
        }
    }

    fn held<'a>(&self, held: &'a PermissionSet) -> Cow<'a, PermissionSet> {
        widened(
            held,
            &self.lenient.read().unwrap_or_else(PoisonError::into_inner),
        )
    }

    /// Who `player` arguments resolve against now, for a frontend that completes without waiting.
    pub async fn players(&self) -> Box<dyn Players + Send + Sync> {
        Box::new(Snapshot::clone(&*self.online_now().await))
    }

    /// `suggest` over players gathered beforehand, for a frontend that cannot await.
    pub fn suggest_with(
        &self,
        line: &Line<'_>,
        cursor: usize,
        players: &dyn Players,
    ) -> Suggestions {
        let lookup = self.hooks.lookup(line.language);
        let held = self.held(line.permissions);
        let cx = Context {
            permissions: &held,
            locale: self.hooks.locale(line.language),
            ..context(line, lookup.as_ref(), players)
        };
        let registry = self.registry.read().unwrap_or_else(PoisonError::into_inner);

        registry.suggest(line.text, cursor, &cx)
    }

    /// Everything up to the first await, under the registry's lock; `~` reads `origin`.
    fn plan(
        &self,
        line: &Line<'_>,
        players: &dyn Players,
        origin: Option<&Origin>,
    ) -> Plan<K::Handler, K::Local> {
        let lookup = self.hooks.lookup(line.language);
        let held = self.held(line.permissions);
        let cx = Context {
            permissions: &held,
            locale: self.hooks.locale(line.language),
            ..context(line, lookup.as_ref(), players)
        };

        let registry = self.registry.read().unwrap_or_else(PoisonError::into_inner);
        let planned = match registry.run_line(line.text, &cx) {
            LineOutcome::Run(dispatch) => {
                match aimed(dispatch.command, &dispatch.parsed, line, cx.caller) {
                    Ok(aimed) => {
                        let remembered = aimed.remembered;
                        let planned = self.prepare(line, &cx, dispatch, aimed, origin);
                        return Plan { planned, remembered };
                    }
                    Err(reply) => Step::Done(Executed::invalid(reply)).into(),
                }
            }
            LineOutcome::Reply(reply) => Step::Done(Executed::answered(reply)).into(),
            LineOutcome::SetTarget(target) => {
                Step::Done(set_target(target, line.remembers, cx.caller, cx.locale)).into()
            }
            LineOutcome::Denied(denied) => {
                let reply = denied.reply();
                match registry.find(&denied.command) {
                    Some(Found::Command(tree)) => {
                        let missing = denied.node.as_str();
                        let (step, remembered) = refusal(tree, line, &cx, missing, reply);
                        return Plan { planned: step.into(), remembered };
                    }
                    _ => Step::Done(Executed::invalid(reply)).into(),
                }
            }
            LineOutcome::Invalid(reply) => invalid(&registry, line, &cx, reply).into(),
        };

        Plan { planned, remembered: false }
    }

    /// Checks what aiming the parsed line adds, and asks the handler what to run.
    fn prepare(
        &self,
        line: &Line<'_>,
        cx: &Context<'_>,
        dispatch: Dispatch<'_, K::Handler>,
        aimed: Aimed,
        origin: Option<&Origin>,
    ) -> Planned<K::Handler, K::Local> {
        let tree = dispatch.command;
        let Aimed { aim, args, form, .. } = aimed;

        let target = match aim {
            Aim::Many(many) => {
                let run = dispatch.parsed.run;
                let tree = tree.clone();
                let origin = origin.copied();
                return Planned::Expand(Expand { tree, run, many, args, form, origin });
            }
            Aim::One(uid) => Some(uid),
            Aim::Nobody => None,
        };

        let canonical = form.line(tree, aim.spec());
        if let Some(uid) = target
            && let Some(node) = refused(
                tree,
                PlayerSpec::Uid(uid),
                &[uid],
                &args.destinations(),
                cx.caller,
                line.permissions,
            )
        {
            let row = LineRow {
                command: tree.name(),
                target,
                canonical: &canonical,
            };
            return row.step(line, node, cx.locale).into();
        }

        let online = |uid| cx.players.known(uid);
        let args = match self.resolved(args, cx.caller, online, target.as_slice(), origin) {
            Ok(args) => args,
            Err(step) => return (*step).into(),
        };
        let raw = form.raw();
        let call = Call {
            command: tree.name(),
            handler: dispatch.handler,
            args: &args,
            canonical: form.words(),
            raw: &raw,
            target,
            language: line.language,
        };
        let step = match self.prepared(&call, line, &canonical) {
            Ok(run) => Step::Run(run),
            Err(step) => *step,
        };
        step.into()
    }

    /// Every `~` made absolute once the grants passed, so no op leaves this game holding one.
    ///
    /// `~` may only move a player in the caller's own world, whose scene ids it reads.
    fn resolved(
        &self,
        mut args: Args,
        caller: open_shen_commands::Caller,
        online: impl Fn(Uid) -> bool,
        targets: &[Uid],
        origin: Option<&Origin>,
    ) -> Result<Args, Box<Step<K::Local>>> {
        let in_world = |uid| {
            caller
                .uid()
                .is_some_and(|me| self.hooks.same_world(me, uid))
        };
        let outside = match args.holds_relative() {
            true => outside_world(caller.uid(), targets, in_world, online),
            false => None,
        };
        let resolved = match outside {
            Some(unresolved) => Err(unresolved),
            None => args.resolve_positions(caller, origin),
        };

        match resolved {
            Ok(()) => Ok(args),
            Err(unresolved) => {
                let reply = Reply::error(unresolved.message(args.locale()));
                Err(Box::new(Step::Done(Executed::invalid(reply))))
            }
        }
    }

    /// The run of a line aimed at `target`, or the step that answers it instead.
    fn prepared(
        &self,
        call: &Call<'_, K::Handler>,
        line: &Line<'_>,
        canonical: &str,
    ) -> Result<Run<K::Local>, Box<Step<K::Local>>> {
        let target = call.target;
        let row = LineRow { command: call.command, target, canonical };
        let kind = match self.hooks.prepare(call) {
            Ok(Prepared::Route(op)) => {
                if let Some(node) = op.op.as_ref().and_then(flag_node)
                    && let Some(node) = denied_flag(node, line.permissions)
                {
                    return Err(Box::new(row.step(line, node, self.locale(line))));
                }

                RunKind::Route(Box::new(AdminRequest {
                    caller: line.caller.clone(),
                    region: None,
                    target,
                    server: None,
                    op,
                    line: Some(row.line(line)),
                    language: line.language.map(str::to_owned),
                    grants: Some(line.permissions.clone()),
                }))
            }
            Ok(Prepared::Local(local)) => RunKind::Local(local),
            Ok(Prepared::Account(account)) => RunKind::Account(account),
            Ok(Prepared::Proto(op)) => RunKind::Proto(op),
            Err(reply) => return Err(Box::new(Step::Done(Executed::invalid(reply)))),
        };

        Ok(Run { kind, row: row.row(line) })
    }

    /// Asks who `@a` or `@w` means, then checks and prepares a run for each of them.
    async fn expand(&self, expand: Expand<K::Handler>, line: &Line<'_>) -> Step<K::Local> {
        let uids = match self.members(expand.many, line).await {
            Ok(uids) if uids.is_empty() => {
                let nobody = self.locale(line).text("commands-nobody-online");
                return Step::Done(Executed::answered(Reply::new(Status::Info, nobody)));
            }
            Ok(uids) => uids,
            Err(error) => return Step::Done(Executed::ran(Err(error), self.locale(line))),
        };

        let Expand { tree, run, many, args, form, origin } = expand;
        let caller = caller_of(&line.caller);
        let named = args.destinations();
        if let Some(node) = refused(&tree, many.spec(), &uids, &named, caller, line.permissions) {
            let canonical = form.line(&tree, Some(many.spec()));
            let row = LineRow {
                command: tree.name(),
                target: None,
                canonical: &canonical,
            };
            return row.step(line, node, self.locale(line));
        }

        // `@a` and `@w` list only online players.
        let args = match self.resolved(args, caller, |_| true, &uids, origin.as_ref()) {
            Ok(args) => args,
            Err(step) => return *step,
        };
        let raw = form.raw();
        let mut runs = Vec::with_capacity(uids.len());
        for uid in uids {
            let canonical = form.line(&tree, Some(PlayerSpec::Uid(uid)));
            let call = Call {
                command: tree.name(),
                handler: tree.run(run),
                args: &args,
                canonical: form.words(),
                raw: &raw,
                target: Some(uid),
                language: line.language,
            };
            match self.prepared(&call, line, &canonical) {
                Ok(prepared) => runs.push((uid, prepared)),
                Err(step) => return *step,
            }
        }

        match runs.len() {
            1 => Step::Run(runs.remove(0).1),
            _ => Step::Fan(runs),
        }
    }

    /// The uids `many` means now, lowest first.
    async fn members(&self, many: Many, line: &Line<'_>) -> Result<Vec<Uid>, AdminError> {
        match many {
            Many::All => {
                let _fetching = self.fetching.lock().await;
                let online = self.fetch_online().await?;
                Ok(online.players().iter().map(|player| player.uid).collect())
            }
            Many::World => {
                let Some(anchor) = anchor(caller_of(&line.caller), line.remembered) else {
                    let refused = self.locale(line).text(no_world(line.remembers));
                    return Err(AdminError::BadArgument(refused));
                };
                self.router.world_members(&line.caller, anchor).await
            }
        }
    }

    /// The call a run makes once `Hooks::admit` lets it, for `Hooks::track` to wait on.
    fn call(&self, run: Run<K::Local>, line: &Line<'_>) -> BoxFuture<Ran> {
        let attempt = Attempt {
            caller: line.caller.clone(),
            target: run.row.target,
            line: run.row.line.typed.clone(),
            language: line.language.map(str::to_owned),
        };

        self.hooks.admit(attempt, self.unadmitted(run, line))
    }

    fn unadmitted(&self, run: Run<K::Local>, line: &Line<'_>) -> BoxFuture<Ran> {
        let router = self.router.clone();
        match run.kind {
            RunKind::Route(request) => {
                Box::pin(async move { router.run(*request).await.map(|outcome| outcome.reply()) })
            }
            RunKind::Local(local) => {
                let local = self.hooks.run_local(local);
                let (region, caller) = (self.region().to_owned(), line.caller.clone());
                Box::pin(async move {
                    let ran = local.await;
                    let outcome = match &ran {
                        Ok(reply) => audit_outcome(reply),
                        Err(error) => error.to_string(),
                    };
                    router.audit(run.row.entry(&region, &caller, outcome)).await;

                    ran
                })
            }
            RunKind::Account(account) => {
                let router = match self.hooks.operator(&line.caller) {
                    Some(key) => router.signed_by(key),
                    None => router,
                };
                let (caller, held) = (line.caller.clone(), line.permissions.clone());
                let (typed, locale) = (run.row.line, self.locale(line));
                Box::pin(
                    async move { account_call(router, caller, held, account, typed, locale).await },
                )
            }
            RunKind::Proto(op) => {
                let (caller, typed) = (line.caller.clone(), run.row.line);
                Box::pin(async move {
                    let sent = router.proto_op(&caller, None, op, Some(typed)).await;
                    sent.map(|outcome| outcome.reply())
                })
            }
        }
    }

    fn region(&self) -> &str {
        self.broker.scope().as_str()
    }

    fn locale(&self, line: &Line<'_>) -> Locale {
        self.hooks.locale(line.language)
    }
}

impl RefreshGate {
    /// Whether a fetch may go now, at most once per `UNKNOWN_REFRESH_GAP`.
    fn claim(&self) -> bool {
        let now = Instant::now();
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if last.is_some_and(|at| now - at < UNKNOWN_REFRESH_GAP) {
            return false;
        }

        *last = Some(now);

        true
    }
}

/// What the audit row of a refused or locally run line names.
struct LineRow<'a> {
    command: &'a str,
    target: Option<Uid>,
    canonical: &'a str,
}

impl LineRow<'_> {
    fn line(&self, line: &Line<'_>) -> CommandLine {
        CommandLine {
            typed: line.text.to_owned(),
            canonical: self.canonical.to_owned(),
        }
    }

    fn row(&self, line: &Line<'_>) -> Row {
        Row {
            command: self.command.to_owned(),
            target: self.target,
            line: self.line(line),
        }
    }

    fn step<L>(&self, line: &Line<'_>, node: PermissionNode, locale: Locale) -> Step<L> {
        let reply = denied(&node, locale);

        self.refused(line, node.as_str(), reply)
    }

    fn refused<L>(&self, line: &Line<'_>, missing: &str, reply: Reply) -> Step<L> {
        let refused = AdminError::PermissionDenied(missing.to_owned());

        Step::Refused(Executed::failed(reply, refused), self.row(line))
    }
}

/// Audited with the target and canonical line a holder of every node would have run.
fn refusal<H, L>(
    tree: &CommandTree<H>,
    line: &Line<'_>,
    cx: &Context<'_>,
    missing: &str,
    reply: Reply,
) -> (Step<L>, bool) {
    let all = PermissionSet::all();
    let full = Context {
        caller: cx.caller,
        permissions: &all,
        target: cx.target,
        lookup: cx.lookup,
        players: cx.players,
        help: cx.help,
        locale: cx.locale,
    };
    let parsed = tree.parse(line.text, &full).ok();
    let aimed = parsed.and_then(|parsed| aimed(tree, &parsed, line, cx.caller).ok());
    let remembered = aimed.as_ref().is_some_and(|aimed| aimed.remembered);
    let (target, canonical) = aimed.map_or((None, String::new()), |aimed| {
        let target = match aimed.aim {
            Aim::One(uid) => Some(uid),
            Aim::Nobody | Aim::Many(_) => None,
        };
        (target, aimed.form.line(tree, aimed.aim.spec()))
    });

    let row = LineRow {
        command: tree.name(),
        target,
        canonical: &canonical,
    };

    (row.refused(line, missing, reply), remembered)
}

/// A line no command parsed: unknown, refused as unknown, or wrong.
fn invalid<H, L>(
    registry: &CommandRegistry<H>,
    line: &Line<'_>,
    cx: &Context<'_>,
    reply: Reply,
) -> Step<L> {
    let Some((name, help)) = named_command(registry, line.text) else {
        return Step::Done(Executed::invalid(reply));
    };

    match registry.find(&name) {
        None => {
            let unknown = cx
                .locale
                .format("commands-no-command", &[("name", name.as_str().into())]);
            Step::Unknown(Executed::failed(reply, AdminError::UnknownCommand(unknown)))
        }
        // The registry answers a command the caller holds no node of as unknown.
        Some(Found::Command(tree)) if !help && !tree.allows_any(line.permissions) => {
            match tree.permission() {
                // No aim line: it would show the command exists.
                Some(node) => refusal(tree, line, cx, &missing(tree, node, line.text), reply).0,
                None => Step::Done(Executed::invalid(reply)),
            }
        }
        Some(_) => Step::Done(Executed::invalid(reply)),
    }
}

/// What a caller holding none of `tree`'s nodes lacks: `node`, or what the typed branch grants.
fn missing<H>(tree: &CommandTree<H>, node: &PermissionNode, line: &str) -> String {
    if tree.names_own_node() {
        return node.as_str().to_owned();
    }

    let root = CommandTree::<H>::ROOT;
    let words = command_words(line);
    let branch = words.get(1).and_then(|word| {
        tree.children(root)
            .find(|(_, child)| child.kind.matches_literal(word))
    });
    let grants = tree.grants_through(branch.map_or(root, |(id, _)| id));
    let grants: Vec<&str> = grants.iter().map(PermissionNode::as_str).collect();

    grants.join(" or ")
}

/// A flag's node is known only once the handler built its op: `quest accept --force`.
fn denied_flag(node: &str, held: &PermissionSet) -> Option<PermissionNode> {
    let node = PermissionNode::parse(node).expect("flag nodes are valid nodes");

    (!held.allows(&node)).then_some(node)
}

async fn account_call(
    router: AdminRouter,
    caller: Caller,
    held: PermissionSet,
    call: AccountCall,
    line: CommandLine,
    locale: Locale,
) -> Ran {
    match call {
        AccountCall::Set(request) => {
            let account = router
                .set_permissions(&caller, &held, request, Some(line))
                .await?;
            let (id, set) = (account.account_id, account.permissions);
            let holds = [("id", id.to_string().into()), ("set", set.as_str().into())];
            let mut reply = Reply::success(locale.format("commands-account-set", &holds));
            if let Ok(stored) = PermissionSet::parse(&set) {
                for (node, grant) in stored.exact_command_gaps() {
                    let gap = [
                        ("node", node.to_string().into()),
                        ("grant", grant.to_string().into()),
                    ];
                    reply = reply.line(locale.format("commands-account-gap", &gap));
                }
            }

            Ok(reply)
        }
        AccountCall::Replace(request) => {
            let changed = router
                .replace_permissions(&caller, &held, request, Some(line))
                .await?;
            let changed = [("count", changed.into())];

            Ok(Reply::success(
                locale.format("commands-account-replaced", &changed),
            ))
        }
    }
}

/// `held`, plus each lenient node it holds one under, so the tree's own game judges those.
fn widened<'a>(held: &'a PermissionSet, lenient: &[PermissionNode]) -> Cow<'a, PermissionSet> {
    let mut widened = Cow::Borrowed(held);
    for node in lenient {
        if !held.allows(node) && held.allows_under(node) {
            // A full set stays as it is, so the line fails closed.
            let _ = widened.to_mut().insert(node.clone());
        }
    }

    widened
}

fn context<'a>(
    line: &'a Line<'_>,
    lookup: &'a dyn Lookup,
    players: &'a dyn Players,
) -> Context<'a> {
    Context {
        caller: caller_of(&line.caller),
        permissions: line.permissions,
        target: line
            .remembered
            .map_or(TargetSource::None, TargetSource::Remembered),
        lookup,
        players,
        help: line.help,
        // Only the hooks know the process's own, so `plan` and `suggest_with` set it.
        locale: Locale::default(),
    }
}

/// A `target` line's answer, refused where nothing would keep it.
fn set_target(
    target: Option<PlayerSpec>,
    remembers: Remembers,
    caller: open_shen_commands::Caller,
    locale: Locale,
) -> Executed {
    let refused = |id: &str| Executed::invalid(Reply::error(locale.text(id)));
    match target {
        _ if remembers == Remembers::Nothing => refused("commands-no-memory"),
        Some(PlayerSpec::World) if caller.uid().is_none() => refused(no_world(Remembers::Target)),
        target => Executed::target(target, locale),
    }
}

/// The message id refusing `@w` to an operator.
fn no_world(remembers: Remembers) -> &'static str {
    match remembers {
        Remembers::Target => "commands-no-world",
        Remembers::Nothing => "commands-no-world-typed",
    }
}

/// Why `~` can't move the first of `targets` outside the caller's world.
///
/// An operator has no world; their `~` is refused for having no position instead.
fn outside_world(
    caller: Option<Uid>,
    targets: &[Uid],
    in_world: impl Fn(Uid) -> bool,
    online: impl Fn(Uid) -> bool,
) -> Option<Unresolved> {
    let caller = caller?;
    let uid = targets
        .iter()
        .copied()
        .find(|uid| *uid != caller && !in_world(*uid))?;

    match online(uid) {
        true => Some(Unresolved::OtherWorld { uid }),
        false => Some(Unresolved::Offline { uid }),
    }
}

/// Whose position `~` reads: a player whose line holds an unquoted word starting with `~`.
fn reads_origin(line: &Line<'_>) -> Option<Uid> {
    let Caller::Player(uid) = line.caller else {
        return None;
    };

    let words = reader::read(line.text).unwrap_or_default();
    words
        .iter()
        .any(|word| !word.quoted && word.text.starts_with('~'))
        .then_some(uid)
}

fn caller_of(caller: &Caller) -> open_shen_commands::Caller {
    match caller {
        Caller::Player(uid) => open_shen_commands::Caller::Player(*uid),
        Caller::Console { .. } | Caller::Token(_) | Caller::Plugin(_) => {
            open_shen_commands::Caller::Operator
        }
    }
}

/// The command a line names, and whether `help` asks about it rather than running it.
fn named_command<H>(registry: &CommandRegistry<H>, line: &str) -> Option<(String, bool)> {
    let mut words = command_words(line).into_iter();
    let first = words.next()?;

    match registry.find(&first) {
        Some(Found::Builtin(tree)) if tree.name() == "help" => Some((words.next()?, true)),
        _ => Some((first, false)),
    }
}

/// The words with a leading `/` or `!` dropped, as the line path reads them.
fn command_words(line: &str) -> Vec<String> {
    let Ok(words) = reader::read(line) else {
        return Vec::new();
    };

    let mut words: Vec<String> = words.into_iter().map(|word| word.text).collect();
    match words
        .first()
        .and_then(|first| first.strip_prefix(['/', '!']))
    {
        Some("") => {
            words.remove(0);
        }
        Some(name) => words[0] = name.to_owned(),
        None => {}
    }

    words
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{
        ArgType, Candidate, LookupCx, LookupKey, OnlinePlayer, RAW_WORDS, Resolved, TargetRule,
        arg, command, literal, player,
    };
    use open_shen_transport::proto::{CommandInfo, ListCommandsRsp, RegisteredCommand};

    use super::*;

    const LUMINE: Uid = Uid(100_000_002);

    struct Mora;

    impl Lookup for Mora {
        fn resolve(&self, _: LookupKey, _: &str, _: &LookupCx<'_>) -> Resolved {
            Resolved::One(202)
        }

        fn suggest(&self, _: LookupKey, _: &str, _: &LookupCx<'_>) -> Vec<Candidate> {
            vec![Candidate { id: 202, name: "Mora".into(), detail: "".into() }]
        }
    }

    struct Lumine;

    impl Players for Lumine {
        fn online(&self, _: &str) -> Vec<OnlinePlayer> {
            vec![OnlinePlayer { uid: LUMINE, nickname: "Lumine".into() }]
        }

        fn known(&self, uid: Uid) -> bool {
            uid == LUMINE
        }
    }

    fn give() -> CommandRegistry<()> {
        let give = command("give", "command.give")
            .target(TargetRule::Player)
            .then(player().then(arg("item", ArgType::lookup(LookupKey::Item)).runs(())));

        CommandRegistry::new(vec![give]).unwrap()
    }

    fn labels_after_give(remembered: Option<PlayerSpec>) -> Vec<String> {
        let all = PermissionSet::all();
        let line = Line {
            caller: Caller::Player(Uid(100_000_001)),
            permissions: &all,
            remembered,
            remembers: Remembers::Target,
            language: None,
            help: HelpLayout::Terminal,
            text: "give ",
        };

        let found = give().suggest(line.text, line.text.len(), &context(&line, &Mora, &Lumine));

        found.items.into_iter().map(|item| item.label).collect()
    }

    #[tokio::test(start_paused = true)]
    async fn unknown_names_fetch_the_command_table_at_most_once_per_gap() {
        let gate = RefreshGate::default();

        let first = gate.claim();
        let soon = gate.claim();
        tokio::time::advance(UNKNOWN_REFRESH_GAP - Duration::from_millis(1)).await;
        let early = gate.claim();
        tokio::time::advance(Duration::from_millis(1)).await;
        let after = gate.claim();

        assert_eq!([first, soon, early, after], [true, false, false, true]);
    }

    /// `proto`, whose branches all take a `grant`, and `quest`, whose literals imply theirs.
    fn granted_and_implied() -> CommandRegistry<()> {
        let branch = |word: &str, grant: &str| {
            let version = arg("version", ArgType::word("<version>")).runs(());
            literal(word).grant(grant).then(version)
        };
        let proto = command("proto", "admin.proto")
            .then(branch("remap", "admin.proto.remap"))
            .then(branch("clear", "admin.proto.remap"))
            .then(branch("load", "admin.proto.schema"));
        let quest = command("quest", "command.quest")
            .then(literal("accept").then(arg("quest", ArgType::int(1, 99_999)).runs(())));

        CommandRegistry::new(vec![proto, quest]).unwrap()
    }

    /// The error a caller holding only `command.give` is refused `text` with.
    fn refused_with(text: &str) -> Option<AdminError> {
        let held = PermissionSet::parse("command.give").unwrap();
        let line = snow_line(&held, text);
        let cx = context(&line, &Mora, &Lumine);
        let registry = granted_and_implied();

        match invalid::<(), ()>(&registry, &line, &cx, Reply::error("Unknown.")) {
            Step::Refused(executed, _) => executed.error,
            _ => None,
        }
    }

    #[test]
    fn a_caller_holding_no_node_of_a_granted_command_is_refused_the_nodes_its_line_needs() {
        let denied = |node: &str| Some(AdminError::PermissionDenied(node.to_owned()));
        let either = denied("admin.proto.remap or admin.proto.schema");

        assert_eq!(refused_with("proto clear v72"), denied("admin.proto.remap"));
        assert_eq!(refused_with("proto LOAD v72"), denied("admin.proto.schema"));
        assert_eq!(refused_with("proto"), either);
        assert_eq!(refused_with("proto bogus v72"), either);
        assert_eq!(refused_with("quest accept 351"), denied("command.quest"));
    }

    #[test]
    fn the_command_name_skips_a_leading_slash_or_bang() {
        let registry = CommandRegistry::<()>::new(Vec::new()).unwrap();

        for (line, name) in [
            ("give 202", Some(("give", false))),
            ("/give 202", Some(("give", false))),
            ("! give 202", Some(("give", false))),
            ("help snow", Some(("snow", true))),
            ("/? snow", Some(("snow", true))),
            ("help", None),
            ("  ", None),
            (r#"give "202"#, None),
        ] {
            let named = named_command(&registry, line);
            let named = named.as_ref().map(|(name, help)| (name.as_str(), *help));
            assert_eq!(named, name, "{line}");
        }
    }

    /// `snow <player> <item> <depth>` as another game lists it, with the hash 42.
    fn remote_snow() -> CommandRegistry<Option<u64>> {
        let snow = command("snow", "command.snow")
            .target(TargetRule::Online)
            .then(
                player().then(
                    arg("flake", ArgType::lookup(LookupKey::Item))
                        .then(arg("depth", ArgType::int(0, 100)).runs(())),
                ),
            );
        let flat = CommandRegistry::new(vec![snow]).unwrap().commands()[0].flatten();
        let info = CommandInfo::default().with_tree(&flat);
        let row = RegisteredCommand {
            info: Some(CommandInfo { tree_hash: 42, ..info }),
            ..RegisteredCommand::default()
        };
        let listing = ListCommandsRsp { commands: vec![row], ..ListCommandsRsp::default() };
        let mut registry = CommandRegistry::new(Vec::new()).unwrap();
        install(&mut registry, listing, |hash| hash).unwrap();

        registry
    }

    /// `snow` as a game of another build lists it with the hash 42, its tree unreadable here.
    fn unread_snow(tree_hash: u64) -> (CommandRegistry<Option<u64>>, Vec<PermissionNode>) {
        let snow = command("snow", "command.snow")
            .target(TargetRule::Online)
            .then(player().then(arg("depth", ArgType::int(0, 100)).runs(())));
        let flat = CommandRegistry::new(vec![snow]).unwrap().commands()[0].flatten();
        let mut info = CommandInfo {
            tree_hash,
            ..CommandInfo::default().with_tree(&flat)
        };
        info.tree[1].kind = None;
        let row = RegisteredCommand { info: Some(info), ..RegisteredCommand::default() };
        let listing = ListCommandsRsp { commands: vec![row], ..ListCommandsRsp::default() };
        let mut registry = CommandRegistry::new(Vec::new()).unwrap();
        let installed = install(&mut registry, listing, |hash| hash).unwrap();

        (registry, installed.lenient)
    }

    fn snow_line<'a>(all: &'a PermissionSet, text: &'a str) -> Line<'a> {
        Line {
            caller: Caller::Player(Uid(100_000_001)),
            permissions: all,
            remembered: None,
            remembers: Remembers::Target,
            language: None,
            help: HelpLayout::Terminal,
            text,
        }
    }

    #[test]
    fn a_typed_remote_line_carries_its_raw_and_canonical_words_and_the_hash_its_game_sent() {
        let registry = remote_snow();
        let all = PermissionSet::all();
        let line = snow_line(&all, "snow Lumine Mora 30");
        let cx = context(&line, &Mora, &Lumine);

        let LineOutcome::Run(dispatch) = registry.run_line(line.text, &cx) else {
            panic!("the line does not run");
        };
        let Ok(aimed) = aimed(dispatch.command, &dispatch.parsed, &line, cx.caller) else {
            panic!("the line aims at nobody");
        };

        assert_eq!(*dispatch.handler, Some(42));
        assert_eq!(aimed.aim, Aim::One(LUMINE));
        assert_eq!(*aimed.form.raw(), ["Mora", "30"]);
        assert_eq!(aimed.form.words(), ["202", "30"]);
    }

    #[test]
    fn a_tree_read_as_raw_words_routes_them_as_typed_without_the_target() {
        let (registry, _) = unread_snow(42);
        let all = PermissionSet::all();
        let line = snow_line(&all, r#"snow "x=5" @100000002 a"b" d\"e"#);
        let cx = context(&line, &Mora, &Lumine);

        let LineOutcome::Run(dispatch) = registry.run_line(line.text, &cx) else {
            panic!("the line does not run");
        };
        let Ok(aimed) = aimed(dispatch.command, &dispatch.parsed, &line, cx.caller) else {
            panic!("the line aims at nobody");
        };

        assert_eq!(*dispatch.handler, Some(42));
        assert_eq!(aimed.aim, Aim::One(LUMINE));
        assert_eq!(*aimed.form.raw(), [r#""x=5""#, r#""ab""#, r#"d\"e"#]);
        assert_eq!(aimed.args.strs(RAW_WORDS), Ok(vec!["x=5", "ab", r#"d"e"#]));
    }

    #[test]
    fn a_tree_read_as_raw_words_lets_a_holder_of_a_node_under_its_own_through() {
        let (registry, lenient) = unread_snow(42);
        let (treeless, none) = unread_snow(0);
        let runs = |registry: &CommandRegistry<Option<u64>>, lenient: &[PermissionNode], held| {
            let held = PermissionSet::parse(held).unwrap();
            let held = widened(&held, lenient);
            let line = snow_line(&held, "snow @100000002 30");
            let cx = context(&line, &Mora, &Lumine);
            matches!(registry.run_line(line.text, &cx), LineOutcome::Run(_))
        };

        assert!(none.is_empty());
        for held in ["command.snow", "command.snow.*", "command.snow.fall"] {
            assert!(runs(&registry, &lenient, held), "{held}");
        }
        for held in [
            "command.give",
            "command.snow.fall,-command.snow",
            "command.snowy",
        ] {
            assert!(!runs(&registry, &lenient, held), "{held}");
        }
        assert!(!runs(&treeless, &none, "command.snow.fall"));
    }

    #[test]
    fn a_remote_tree_completes_its_arguments_here() {
        let registry = remote_snow();
        let all = PermissionSet::all();
        let line = snow_line(&all, "snow Lumine ");

        let found = registry.suggest(line.text, line.text.len(), &context(&line, &Mora, &Lumine));

        let labels: Vec<String> = found.items.into_iter().map(|item| item.label).collect();
        assert!(labels.contains(&"Mora".to_owned()), "{labels:?}");
    }

    #[test]
    fn a_refusal_says_whether_the_line_left_its_target_out_for_the_remembered_one() {
        let registry = give();
        let held = PermissionSet::parse("command.give.others").unwrap();
        let node = PermissionNode::parse("command.give").unwrap();
        let refused_on_memory = |text| {
            let line = Line {
                caller: Caller::Player(Uid(100_000_001)),
                permissions: &held,
                remembered: Some(PlayerSpec::Uid(LUMINE)),
                remembers: Remembers::Target,
                language: None,
                help: HelpLayout::Terminal,
                text,
            };
            let cx = context(&line, &Mora, &Lumine);
            let tree = &registry.commands()[0];

            refusal::<_, ()>(tree, &line, &cx, node.as_str(), Reply::error("Denied.")).1
        };

        assert!(refused_on_memory("give mora"));
        assert!(!refused_on_memory("give @100000002 mora"));
    }

    #[test]
    fn a_target_line_is_refused_where_the_frontend_remembers_nothing() {
        let operator = open_shen_commands::Caller::Operator;
        let refused = |target| set_target(target, Remembers::Nothing, operator, Locale::EnUs);

        for target in [Some(PlayerSpec::Uid(LUMINE)), Some(PlayerSpec::World), None] {
            let refused = refused(target);

            assert_eq!(
                plain(&refused.reply),
                ["Error: Nothing here remembers a target. Add @<uid> to each line instead."]
            );
            assert_eq!(refused.target, TargetChange::Keep);
        }
        assert_eq!(
            set_target(None, Remembers::Target, operator, Locale::EnUs).target,
            TargetChange::Clear
        );
    }

    #[test]
    fn at_w_without_a_world_is_not_told_to_remember_one_where_nothing_does() {
        assert_eq!(
            Locale::EnUs.text(no_world(Remembers::Target)),
            "An operator has no world for @w. Remember a player with target, then @w means theirs."
        );
        assert_eq!(
            Locale::EnUs.text(no_world(Remembers::Nothing)),
            "An operator has no world for @w. Add @<uid> to the line instead."
        );
    }

    #[test]
    fn a_tilde_moves_only_the_caller_or_a_player_in_their_world() {
        let (me, beside, away) = (Uid(100_000_001), Uid(100_000_002), Uid(100_000_003));
        let gone = Uid(100_000_004);
        let in_world = |uid: Uid| uid == beside;
        let online = |uid: Uid| uid != gone;
        let outside = |caller, targets: &[Uid]| outside_world(caller, targets, in_world, online);

        assert_eq!(outside(Some(me), &[me]), None);
        assert_eq!(outside(Some(me), &[beside]), None);
        assert_eq!(
            outside(Some(me), &[beside, away]),
            Some(Unresolved::OtherWorld { uid: away })
        );
        assert_eq!(outside(None, &[away]), None);
    }

    #[test]
    fn a_tilde_for_an_offline_player_says_they_are_offline() {
        let (me, gone) = (Uid(100_000_001), Uid(100_000_004));

        let refused = outside_world(Some(me), &[gone], |_| false, |uid| uid != gone);

        assert_eq!(refused, Some(Unresolved::Offline { uid: gone }));
    }

    #[test]
    fn only_a_players_line_with_an_unquoted_tilde_word_reads_their_position() {
        let all = PermissionSet::all();
        let token = Line {
            caller: Caller::Token("ops".to_owned()),
            ..snow_line(&all, "tp @s ~ ~10 ~")
        };

        assert_eq!(
            reads_origin(&snow_line(&all, "tp @s ~ ~10 ~")),
            Some(Uid(100_000_001))
        );
        assert_eq!(reads_origin(&snow_line(&all, "tp @s 1 \"~5\" 3")), None);
        assert_eq!(reads_origin(&snow_line(&all, "tp @s 1 2 3")), None);
        assert_eq!(reads_origin(&token), None);
    }

    #[test]
    fn a_remembered_target_lets_completion_offer_the_slot_after_the_player() {
        let unaimed = labels_after_give(None);
        let aimed = labels_after_give(Some(PlayerSpec::Uid(LUMINE)));

        assert!(
            unaimed.iter().any(|label| label.contains("Lumine")),
            "{unaimed:?}"
        );
        assert!(
            !unaimed.iter().any(|label| label.contains("Mora")),
            "{unaimed:?}"
        );
        assert!(
            aimed.iter().any(|label| label.contains("Mora")),
            "{aimed:?}"
        );
    }
}
