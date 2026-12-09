//! `Dispatcher`: one typed line in, one reply out, every frontend alike.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use open_shen_commands::reader::{self, quote};
use open_shen_commands::render::{message, plain};
use open_shen_commands::{
    ArgValue, Args, CommandRegistry, CommandTree, Context, Dispatch, Found, HelpLayout,
    LineOutcome, Lookup, OnlinePlayer, Parsed, PlayerSpec, Players, RAW_WORDS, Reply, RunId,
    Status, Suggestions, TargetSource,
};
use open_shen_transport::admin::{
    AdminError, AdminRequest, AdminRouter, Caller, CommandLine, flag_node,
};
use open_shen_transport::catalogue::node;
use open_shen_transport::proto::ListCommandsReq;
use open_shen_transport::{Broker, Context as TraceContext};
use open_shen_types::{PermissionNode, PermissionSet, Uid};
use tokio::time::Instant;
use tracing::warn;

use crate::audit::Row;
use crate::expand::{Aim, Many, aim, anchor, refused};
use crate::fan_out::{fan_out, fold};
use crate::hook::{AccountCall, BoxFuture, Call, Hooks, Prepared, Ran};
use crate::online::{OnlineTable, Snapshot, Watched};
use crate::outcome::reply;
use crate::remote::legacy_trees;

/// Any player can chat an unknown name, so those fetch node's table at most this often.
const UNKNOWN_REFRESH_GAP: Duration = Duration::from_secs(5);

pub struct Dispatcher<K: Hooks> {
    hooks: K,
    router: AdminRouter,
    broker: Broker,
    registry: RwLock<CommandRegistry<K::Handler>>,
    unknown_refresh: RefreshGate,
    online: OnlineTable,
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
    /// A client language code such as `EN`; `None` reads names in the process default.
    pub language: Option<&'a str>,
    pub help: HelpLayout,
    pub text: &'a str,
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

/// A line aimed at `@a` or `@w`, with what a run for each of its players needs.
struct Expand<H> {
    tree: CommandTree<H>,
    run: RunId,
    many: Many,
    args: Args,
    form: Form,
}

struct Run<L> {
    kind: RunKind<L>,
    row: Row,
}

enum RunKind<L> {
    Route(AdminRequest),
    Local(L),
    Account(AccountCall),
}

impl Executed {
    /// The reply as plain lines, as a terminal without color or a chat prints it.
    pub fn lines(&self) -> Vec<String> {
        plain(&self.reply)
    }

    pub fn answered(reply: Reply) -> Self {
        Self { reply, error: None, target: TargetChange::Keep }
    }

    pub fn failed(reply: Reply, error: AdminError) -> Self {
        Self {
            reply,
            error: Some(error),
            target: TargetChange::Keep,
        }
    }

    fn ran(ran: Ran) -> Self {
        Self {
            reply: reply(&ran),
            error: ran.err(),
            target: TargetChange::Keep,
        }
    }

    fn invalid(reply: Reply) -> Self {
        let error = AdminError::BadArgument(message(&reply));
        Self::failed(reply, error)
    }

    fn target(target: Option<PlayerSpec>) -> Self {
        let (reply, target) = match target {
            Some(spec) => (
                Reply::success(format!("Commands now aim at {spec}.")),
                TargetChange::Set(spec),
            ),
            None => (
                Reply::success("Commands no longer aim at a remembered player."),
                TargetChange::Clear,
            ),
        };

        Self { reply, error: None, target }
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
            unknown_refresh: RefreshGate::default(),
            online: OnlineTable::default(),
        }
    }

    pub fn hooks(&self) -> &K {
        &self.hooks
    }

    /// Reads this process's commands and the other games' from node, under the registry's lock.
    pub fn registry<T>(&self, read: impl FnOnce(&CommandRegistry<K::Handler>) -> T) -> T {
        read(&self.registry.read().unwrap_or_else(PoisonError::into_inner))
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
                .map_or("ok".to_owned(), ToString::to_string);
            self.router
                .audit(row.entry(self.region(), &line.caller, outcome))
                .await;
        }

        executed
    }

    /// The reply, and whether a row was written for it.
    async fn audited(&self, line: &Line<'_>) -> (Executed, bool) {
        let mut planned = self.plan_online(line).await;
        if matches!(planned, Planned::Step(Step::Unknown(_))) && self.unknown_refresh.claim() {
            self.refresh().await;
            planned = self.plan_online(line).await;
        }

        let step = match planned {
            Planned::Step(step) => step,
            Planned::Expand(expand) => self.expand(expand, line).await,
        };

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
                (Executed::ran(ran), true)
            }
            Step::Fan(runs) => {
                let ran = fan_out(runs, |run| self.hooks.track(self.call(run, line))).await;
                (fold(ran), true)
            }
        }
    }

    /// What the line's caller may type at `cursor`, a byte offset into its text.
    pub async fn suggest(&self, line: &Line<'_>, cursor: usize) -> Suggestions {
        let players = self.online_now().await;

        self.suggest_with(line, cursor, &*players)
    }

    /// `plan`, again on a fresh online table when the line named a player the old one may lack.
    async fn plan_online(&self, line: &Line<'_>) -> Planned<K::Handler, K::Local> {
        let snapshot = self.online.current();
        {
            let watched = Watched::new(&snapshot);
            let planned = self.plan(line, &watched);
            if !watched.stale(planned.failed()) {
                return planned;
            }
        }

        let snapshot = match self.fetch_online().await {
            Ok(fresh) => fresh,
            // Kept as fresh, so a node outage costs one failed fetch per gap, not one per line.
            Err(error) => {
                warn!("node's online table not refreshed: {error}");
                self.online.store(snapshot.players().to_vec())
            }
        };

        self.plan(line, &*snapshot)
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
        if !snapshot.old() {
            return snapshot;
        }

        match self.fetch_online().await {
            Ok(fresh) => fresh,
            Err(error) => {
                warn!("node's online table not refreshed: {error}");
                self.online.store(snapshot.players().to_vec())
            }
        }
    }

    /// The online players whose nickname starts with `prefix`, in any case.
    pub async fn online(&self, prefix: &str) -> Vec<OnlinePlayer> {
        self.online_now().await.online(prefix)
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

        let remote = self.hooks.remote();
        let mut registry = self
            .registry
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let trees = match legacy_trees(listing, &local_names(&registry)) {
            Ok(trees) => trees,
            Err(retcode) => {
                warn!("node refused the command table with {}", retcode.0);
                return;
            }
        };

        let rejected = registry.replace_remote(trees, |_| remote.clone());
        for rejected in rejected {
            warn!("node's command table: {rejected}");
        }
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
        let cx = context(line, lookup.as_ref(), players);
        let registry = self.registry.read().unwrap_or_else(PoisonError::into_inner);

        registry.suggest(line.text, cursor, &cx)
    }

    /// Everything up to the first await, under the registry's lock.
    fn plan(&self, line: &Line<'_>, players: &dyn Players) -> Planned<K::Handler, K::Local> {
        let lookup = self.hooks.lookup(line.language);
        let cx = context(line, lookup.as_ref(), players);

        let registry = self.registry.read().unwrap_or_else(PoisonError::into_inner);
        match registry.run_line(line.text, &cx) {
            LineOutcome::Run(dispatch) => self.prepare(line, &cx, dispatch),
            LineOutcome::Reply(reply) => Step::Done(Executed::answered(reply)).into(),
            LineOutcome::SetTarget(target) => Step::Done(Executed::target(target)).into(),
            LineOutcome::Denied(denied) => {
                let reply = denied.reply();
                let step = match registry.find(&denied.command) {
                    Some(Found::Command(tree)) => refusal(tree, line, &cx, denied.node, reply),
                    _ => Step::Done(Executed::invalid(reply)),
                };
                step.into()
            }
            LineOutcome::Invalid(reply) => invalid(&registry, line, &cx, reply).into(),
        }
    }

    /// Aims the parsed line, checks what aiming adds, and asks the handler what to run.
    fn prepare(
        &self,
        line: &Line<'_>,
        cx: &Context<'_>,
        dispatch: Dispatch<'_, K::Handler>,
    ) -> Planned<K::Handler, K::Local> {
        let tree = dispatch.command;
        let Aimed { aim, args, form } = match aimed(tree, &dispatch.parsed, line, cx.caller) {
            Ok(aimed) => aimed,
            Err(reply) => return Step::Done(Executed::invalid(reply)).into(),
        };

        let target = match aim {
            Aim::Many(many) => {
                let run = dispatch.parsed.run;
                let tree = tree.clone();
                return Planned::Expand(Expand { tree, run, many, args, form });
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
                cx.caller,
                line.permissions,
            )
        {
            let row = LineRow {
                command: tree.name(),
                target,
                canonical: &canonical,
            };
            return row.step(line, node).into();
        }

        let handler = dispatch.handler;
        let step = match self.prepared(tree.name(), handler, line, &args, target, &canonical) {
            Ok(run) => Step::Run(run),
            Err(step) => step,
        };
        step.into()
    }

    /// The run of a line aimed at `target`, or the step that answers it instead.
    fn prepared(
        &self,
        command: &str,
        handler: &K::Handler,
        line: &Line<'_>,
        args: &Args,
        target: Option<Uid>,
        canonical: &str,
    ) -> Result<Run<K::Local>, Step<K::Local>> {
        let row = LineRow { command, target, canonical };
        let call = Call {
            command,
            handler,
            args,
            target,
            language: line.language,
        };
        let kind = match self.hooks.prepare(&call) {
            Ok(Prepared::Route(op)) => {
                if let Some(node) = op.op.as_ref().and_then(flag_node)
                    && let Some(node) = denied_flag(node, line.permissions)
                {
                    return Err(row.step(line, node));
                }

                RunKind::Route(AdminRequest {
                    caller: line.caller.clone(),
                    region: None,
                    target,
                    server: None,
                    op,
                    line: Some(row.line(line)),
                    language: line.language.map(str::to_owned),
                })
            }
            Ok(Prepared::Local(local)) => RunKind::Local(local),
            Ok(Prepared::Account(account)) => RunKind::Account(account),
            Err(reply) => return Err(Step::Done(Executed::invalid(reply))),
        };

        Ok(Run { kind, row: row.row(line) })
    }

    /// Asks who `@a` or `@w` means, then checks and prepares a run for each of them.
    async fn expand(&self, expand: Expand<K::Handler>, line: &Line<'_>) -> Step<K::Local> {
        let uids = match self.members(expand.many, line).await {
            Ok(uids) if uids.is_empty() => {
                let nobody = Reply::new(Status::Info, "No player is online.");
                return Step::Done(Executed::answered(nobody));
            }
            Ok(uids) => uids,
            Err(error) => return Step::Done(Executed::ran(Err(error))),
        };

        let Expand { tree, run, many, args, form } = expand;
        let caller = caller_of(&line.caller);
        if let Some(node) = refused(&tree, many.spec(), &uids, caller, line.permissions) {
            let canonical = form.line(&tree, Some(many.spec()));
            let row = LineRow {
                command: tree.name(),
                target: None,
                canonical: &canonical,
            };
            return row.step(line, node);
        }

        let mut runs = Vec::with_capacity(uids.len());
        for uid in uids {
            let canonical = form.line(&tree, Some(PlayerSpec::Uid(uid)));
            let handler = tree.run(run);
            match self.prepared(tree.name(), handler, line, &args, Some(uid), &canonical) {
                Ok(prepared) => runs.push((uid, prepared)),
                Err(step) => return step,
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
                let online = self.fetch_online().await?;
                Ok(online.players().iter().map(|player| player.uid).collect())
            }
            Many::World => {
                let Some(anchor) = anchor(caller_of(&line.caller), line.remembered) else {
                    return Err(AdminError::BadArgument(
                        "Only a player has a world for @w. Remember one with target first."
                            .to_owned(),
                    ));
                };
                self.router.world_members(&line.caller, anchor).await
            }
        }
    }

    /// The call a run makes, for `Hooks::track` to wait on.
    fn call(&self, run: Run<K::Local>, line: &Line<'_>) -> BoxFuture<Ran> {
        let router = self.router.clone();
        match run.kind {
            RunKind::Route(request) => {
                Box::pin(async move { router.run(request).await.map(|outcome| outcome.lines) })
            }
            RunKind::Local(local) => {
                let local = self.hooks.run_local(local);
                let (region, caller) = (self.region().to_owned(), line.caller.clone());
                Box::pin(async move {
                    let ran = local.await;
                    let outcome = match &ran {
                        Ok(_) => "ok".to_owned(),
                        Err(error) => error.to_string(),
                    };
                    router.audit(run.row.entry(&region, &caller, outcome)).await;

                    ran
                })
            }
            RunKind::Account(account) => {
                let (caller, held) = (line.caller.clone(), line.permissions.clone());
                let typed = run.row.line;
                Box::pin(async move { account_call(router, caller, held, account, typed).await })
            }
        }
    }

    fn region(&self) -> &str {
        self.broker.scope().as_str()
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

/// A parsed line with its target, and the args and canonical form its handler goes by.
struct Aimed {
    aim: Aim,
    args: Args,
    form: Form,
}

/// What a line's canonical form is built from: its parse, or a legacy line's words.
enum Form {
    Tree(Parsed),
    Legacy(Vec<String>),
}

impl Form {
    /// The canonical line with `target` in its slot, as an audit row shows it.
    fn line<H>(&self, tree: &CommandTree<H>, target: Option<PlayerSpec>) -> String {
        match self {
            Self::Tree(parsed) => {
                let mut parsed = parsed.clone();
                parsed.target = target;
                parsed.canonical_line_with_target(tree)
            }
            Self::Legacy(words) => legacy_line(tree, target, words),
        }
    }
}

fn aimed<H>(
    tree: &CommandTree<H>,
    parsed: &Parsed,
    line: &Line<'_>,
    caller: open_shen_commands::Caller,
) -> Result<Aimed, Reply> {
    let mut words: Vec<String> = parsed.args.strs(RAW_WORDS).map_or_else(
        |_| Vec::new(),
        |words| words.into_iter().map(str::to_owned).collect(),
    );
    let aim = aim(
        tree.target(),
        parsed.target,
        &mut words,
        line.remembered,
        caller,
    )?;

    // A legacy line has no player slot, so `aim` took its target out of the words.
    let legacy = parsed.target.is_none() && (aim != Aim::Nobody || parsed.args.has(RAW_WORDS));
    let (args, form) = match legacy {
        true => (legacy_args(&words), Form::Legacy(words)),
        false => (parsed.args.clone(), Form::Tree(parsed.clone())),
    };

    Ok(Aimed { aim, args, form })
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

    fn step<L>(&self, line: &Line<'_>, node: PermissionNode) -> Step<L> {
        let reply = Reply::error(format!(
            "You do not have the permission {}, which this command needs.",
            node.as_str()
        ));

        self.refused(line, node, reply)
    }

    fn refused<L>(&self, line: &Line<'_>, node: PermissionNode, reply: Reply) -> Step<L> {
        let refused = AdminError::PermissionDenied(node.as_str().to_owned());

        Step::Refused(Executed::failed(reply, refused), self.row(line))
    }
}

/// Audited with the target and canonical line a holder of every node would have run.
fn refusal<H, L>(
    tree: &CommandTree<H>,
    line: &Line<'_>,
    cx: &Context<'_>,
    node: PermissionNode,
    reply: Reply,
) -> Step<L> {
    let all = PermissionSet::all();
    let full = Context {
        caller: cx.caller,
        permissions: &all,
        target: cx.target,
        lookup: cx.lookup,
        players: cx.players,
        help: cx.help,
    };
    let parsed = tree.parse(line.text, &full).ok();
    let aimed = parsed.and_then(|parsed| aimed(tree, &parsed, line, cx.caller).ok());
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
    row.refused(line, node, reply)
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
        None => Step::Unknown(Executed::failed(reply, AdminError::UnknownCommand(name))),
        // The registry answers a command the caller holds no node of as unknown.
        Some(Found::Command(tree)) if !help && !tree.allows_any(line.permissions) => {
            match tree.permission() {
                Some(node) => refusal(tree, line, cx, node.clone(), reply),
                None => Step::Done(Executed::invalid(reply)),
            }
        }
        Some(_) => Step::Done(Executed::invalid(reply)),
    }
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
) -> Ran {
    match call {
        AccountCall::Set(request) => {
            let account = router
                .set_permissions(&caller, &held, request, Some(line))
                .await?;
            let (id, set) = (account.account_id, account.permissions);
            let mut lines = vec![format!("Account {id} now holds {set}.")];
            if let Ok(stored) = PermissionSet::parse(&set) {
                lines.extend(stored.exact_command_warnings());
            }

            Ok(lines)
        }
        AccountCall::Replace(request) => {
            let changed = router
                .replace_permissions(&caller, &held, request, Some(line))
                .await?;
            Ok(vec![format!(
                "Replaced the permission set on {changed} accounts."
            )])
        }
    }
}

/// Every name and alias of this game's own commands and the builtins, lowercased.
fn local_names<H>(registry: &CommandRegistry<H>) -> HashSet<String> {
    let commands = registry
        .commands()
        .iter()
        .map(|tree| (tree.name(), tree.aliases()));
    let builtins = registry
        .builtins()
        .iter()
        .map(|tree| (tree.name(), tree.aliases()));
    let names = commands
        .chain(builtins)
        .flat_map(|(name, aliases)| std::iter::once(name).chain(aliases.iter().map(AsRef::as_ref)));

    names.map(str::to_ascii_lowercase).collect()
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
    }
}

fn caller_of(caller: &Caller) -> open_shen_commands::Caller {
    match caller {
        Caller::Player(uid) => open_shen_commands::Caller::Player(*uid),
        Caller::Console { .. } | Caller::Token(_) => open_shen_commands::Caller::Operator,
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

fn legacy_args(words: &[String]) -> Args {
    let words = words
        .iter()
        .map(|word| ArgValue::Word(word.as_str().into()))
        .collect();

    [(RAW_WORDS, ArgValue::List(words))].into_iter().collect()
}

/// `give @100000001 202 10`: the name, the target, then the words as the handler gets them.
fn legacy_line<H>(tree: &CommandTree<H>, target: Option<PlayerSpec>, words: &[String]) -> String {
    let target = target.map(|target| target.to_string());
    let words = words.iter().map(|word| quote(word, false));

    std::iter::once(tree.name().to_owned())
        .chain(target)
        .chain(words)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{
        ArgType, Candidate, LookupCx, LookupKey, OnlinePlayer, Resolved, TargetRule, arg, command,
        legacy, player,
    };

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

    #[test]
    fn a_legacy_line_reads_back_with_its_target_first_and_its_words_quoted() {
        let registry =
            CommandRegistry::new(vec![legacy("mail", "command.mail", TargetRule::Player, ())])
                .unwrap();
        let words = ["hi there".to_owned(), "202".to_owned()];

        let target = Some(PlayerSpec::Uid(Uid(100_000_002)));

        let line = legacy_line(&registry.commands()[0], target, &words);

        assert_eq!(line, r#"mail @100000002 "hi there" 202"#);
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

    #[test]
    fn legacy_args_hand_the_words_over_in_order() {
        let words = ["a".to_owned(), "b c".to_owned()];

        assert_eq!(legacy_args(&words).strs(RAW_WORDS), Ok(vec!["a", "b c"]));
    }
}
