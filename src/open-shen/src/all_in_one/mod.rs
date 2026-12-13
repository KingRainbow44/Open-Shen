//! The `open-shen` binary: every server whose section is present, in one process.

mod edge;
mod stages;

use std::future::poll_fn;
use std::path::{Path, PathBuf};
use std::pin::{Pin, pin};
use std::process::ExitCode;
use std::time::Duration;

use metrics::NoopRecorder;
use open_shen_admin::{AdminConfig, TokenAuth};
use open_shen_bootstrap::{
    CommonConfig, ConfigDoc, ConfigError, Exit, LogGuard, LoggingConfig, RunMode, ServerArgs,
    ShutdownSignal, block_on_and_stop, init_logging, install_metrics, log_config, parse_args, ping,
    shutdown_when_exits,
};
use open_shen_dbgate::DbgateConfig;
use open_shen_dispatch::DispatchConfig;
use open_shen_game::frontend::console::serve_with_stdin;
use open_shen_game::{GameBuilder, GameConfig};
use open_shen_gate::GateConfig;
use open_shen_multi::MultiConfig;
use open_shen_node::NodeConfig;
use open_shen_sdk::SdkConfig;
use open_shen_transport::{
    Broker, BrokerConfig, Identity, InProcessBus, Incarnation, Region, ServiceKind,
};
use percent_encoding::percent_decode_str;
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, error, info, info_span, warn};

use edge::serve_sdk_with_dispatch;
pub use stages::{BoxError, RunOutcome, ShutdownBudget, Stage, StageRunner};

const USAGE: &str = "usage: open-shen [--config <path>] [--watch-pid <pid>] [--help] [--version]";
const PROCESS: &str = "all-in-one";
/// Every stage gets this for its pings before the next one starts, `World` included.
const READY_TIMEOUT: Duration = Duration::from_secs(5);
const PING_RETRY: Duration = Duration::from_millis(100);
/// Room in `World` for the game's world stops before its save drain and `presence.stop` after.
const WORLD_STOP_MARGIN: Duration = Duration::from_secs(10);
/// Relative to the working directory, as every role's default SQLite file is.
const DATA_DIR: &str = "data";
const MEM_TUNNEL: &str = "mem";
const IN_PROCESS: &str = "in_process";
const BROKER_BACKENDS: [&str; 2] = ["broker.hub", "broker.nats"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlannedServer {
    pub kind: ServiceKind,
    pub stage: Stage,
}

/// What this build can start, in start order.
///
/// Each server's section is named after its kind.
const STARTABLE: [PlannedServer; 8] = [
    planned(ServiceKind::Node, Stage::Registry),
    planned(ServiceKind::Dbgate, Stage::Storage),
    planned(ServiceKind::Multi, Stage::Services),
    planned(ServiceKind::Admin, Stage::Services),
    planned(ServiceKind::Game, Stage::World),
    planned(ServiceKind::Gate, Stage::Edge),
    planned(ServiceKind::Sdk, Stage::Edge),
    planned(ServiceKind::Dispatch, Stage::Edge),
];

const LOGIN_NEEDS: [ServiceKind; 6] = [
    ServiceKind::Sdk,
    ServiceKind::Dispatch,
    ServiceKind::Gate,
    ServiceKind::Node,
    ServiceKind::Dbgate,
    ServiceKind::Game,
];

const fn planned(kind: ServiceKind, stage: Stage) -> PlannedServer {
    PlannedServer { kind, stage }
}

enum ServerConfig {
    Node(NodeConfig),
    Dbgate(DbgateConfig),
    Multi(Box<MultiConfig>),
    Admin(AdminConfig),
    Game(Box<GameConfig>),
    Gate(Box<GateConfig>),
    Sdk(Box<SdkConfig>),
    Dispatch(Box<DispatchConfig>),
    /// Dispatch served on sdk's listener, under its own identity.
    SdkWithDispatch(Box<SdkConfig>, Identity, Box<DispatchConfig>),
}

struct LoadedServer {
    stage: Stage,
    identity: Identity,
    config: ServerConfig,
}

/// What a server silent past `READY_TIMEOUT` does to the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Silence {
    StopStart,
    /// The game answers once its pack is loaded. Until it announces, node grants no login.
    KeepStarting,
}

/// Why the stages stopped starting.
///
/// The server's own failure was logged as it ended.
#[derive(Debug, PartialEq, Eq)]
enum StartError {
    Silent(ServiceKind),
    Ended { kind: ServiceKind, error: String },
}

type ServerFuture = Pin<Box<dyn Future<Output = Result<(), BoxError>> + Send>>;

/// A server about to spawn.
///
/// Its `identity`'s ping gates the next stage.
struct Starting {
    stage: Stage,
    identity: Identity,
    run: Box<dyn FnOnce(CancellationToken) -> ServerFuture + Send>,
}

pub fn main() -> ExitCode {
    #[cfg(feature = "game")]
    {
        use open_shen_game::report::{quest, watcher};
        let mut args = std::env::args_os().skip(1);
        match args.next() {
            Some(first) if first == quest::SUBCOMMAND => return quest::run(args),
            Some(first) if first == watcher::SUBCOMMAND => return watcher::run(args),
            _ => {}
        }
    }

    let exit = match parse_args(std::env::args_os().skip(1)) {
        Err(error) => {
            eprintln!("{error}\n{USAGE}");
            Exit::BadConfig
        }
        Ok(ServerArgs { mode, config, watch_pid }) => match mode {
            RunMode::Help => {
                println!("{USAGE}");
                Exit::Clean
            }
            RunMode::Version => {
                println!("open-shen {}", env!("CARGO_PKG_VERSION"));
                Exit::Clean
            }
            RunMode::Health => {
                eprintln!("--health: no other process can reach the all-in-one's broker");
                Exit::BadConfig
            }
            RunMode::Serve => match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => block_on_and_stop(runtime, start(config.as_deref(), watch_pid)),
                Err(error) => {
                    eprintln!("tokio runtime: {error}");
                    Exit::Failed
                }
            },
        },
    };

    ExitCode::from(exit as u8)
}

async fn start(explicit: Option<&Path>, watch_pid: Option<u32>) -> Exit {
    // Step 1: Load the config and start logging.
    let mut doc = match ConfigDoc::load(explicit) {
        Ok(doc) => doc,
        Err(error) => {
            eprintln!("config: {error}");
            return Exit::BadConfig;
        }
    };

    let _logging = match start_logging(&mut doc) {
        Ok(guard) => guard,
        Err(exit) => return exit,
    };

    // Step 2: Plan the servers and prepare their database folders.
    log_config(&doc);
    #[cfg(feature = "plugins")]
    admit_plugins(&mut doc);
    let (common, servers) = match configure(&mut doc) {
        Ok(configured) => configured,
        Err(error) => {
            error!("config: {error}");
            return Exit::BadConfig;
        }
    };

    if let Err(exit) = create_sqlite_folders(&servers) {
        return exit;
    }

    // Step 3: Install the metrics exporter and the signal handlers.
    let exporter = match install_metrics(&common.metrics, PROCESS, &common.server) {
        Ok(exporter) => exporter,
        Err(error) => {
            error!("{error}");
            return Exit::Failed;
        }
    };

    let signal = match ShutdownSignal::install() {
        Ok(signal) => signal,
        Err(error) => {
            error!("signal handlers: {error}");
            return Exit::Failed;
        }
    };

    if let Some(pid) = watch_pid
        && let Err(error) = shutdown_when_exits(pid)
    {
        error!("--watch-pid {pid}: {error}");
        return Exit::Failed;
    }

    let shutdown = signal.token();
    let metrics = exporter.map(|exporter| {
        tokio::spawn(async move {
            if let Err(error) = exporter.await {
                error!("metrics exporter stopped: {error:?}");
            }
        })
    });

    // Step 4: Run the servers until they stop.
    let budget = shutdown_budget(&common, &servers);
    run_servers(servers, &common, &shutdown, budget, metrics).await
}

/// Once for the whole process, before any role reads `[plugins]` or the console reads stdin.
#[cfg(feature = "plugins")]
fn admit_plugins(doc: &mut ConfigDoc) {
    let kinds: Vec<ServiceKind> = STARTABLE
        .iter()
        .map(|server| server.kind)
        .filter(|kind| doc.has(kind.label()))
        .collect();

    open_shen_plugin_host::admit(doc, &kinds);
}

fn start_logging(doc: &mut ConfigDoc) -> Result<LogGuard, Exit> {
    let logging = match doc.section_or_default::<LoggingConfig>("logging") {
        Ok(logging) => logging,
        Err(error) => {
            eprintln!("config: {error}");
            return Err(Exit::BadConfig);
        }
    };

    init_logging(&logging).map_err(|error| {
        eprintln!("logging: {error}");
        Exit::BadConfig
    })
}

fn create_sqlite_folders(servers: &[LoadedServer]) -> Result<(), Exit> {
    for server in servers {
        let Some(folder) = database_url(&server.config).and_then(sqlite_folder) else {
            continue;
        };

        if let Err(error) = std::fs::create_dir_all(&folder) {
            error!("creating {}: {error}", folder.display());
            return Err(Exit::Failed);
        }
    }

    Ok(())
}

async fn run_servers(
    servers: Vec<LoadedServer>,
    common: &CommonConfig,
    shutdown: &CancellationToken,
    budget: ShutdownBudget,
    metrics: Option<tokio::task::JoinHandle<()>>,
) -> Exit {
    let bus = InProcessBus::new();
    let mut runner = StageRunner::new();

    let servers = servers
        .into_iter()
        .map(|server| starting(server, &bus, &common.broker))
        .collect();

    let started = start_stages(&mut runner, &bus, &common.broker, servers, shutdown).await;
    let teardown = shutdown.child_token();
    if started.is_err() {
        teardown.cancel();
    }

    let outcome = runner.wait(teardown, budget).await;
    if let Some(metrics) = metrics {
        metrics.abort();
    }

    match outcome {
        RunOutcome::Clean if started.is_ok() => Exit::Clean,
        _ => Exit::Failed,
    }
}

/// Forced settings, defaults and every planned server's `load_config`, before anything starts.
fn configure(doc: &mut ConfigDoc) -> Result<(CommonConfig, Vec<LoadedServer>), ConfigError> {
    force_settings(doc)?;
    let common = CommonConfig::from_doc(doc)?;
    let Some(region) = common.server.region.clone() else {
        return Err(ConfigError::Invalid {
            path: "server".into(),
            key: "region",
            detail: "required by the all-in-one".into(),
        });
    };

    if common.server.shutdown_timeout_ms == 0 {
        return Err(ConfigError::Invalid {
            path: "server".into(),
            key: "shutdown_timeout_ms",
            detail: "0 would abort every stage at once".into(),
        });
    }

    default_databases(doc, &region)?;
    default_sdk_pack(doc)?;
    let planned = plan_servers(doc);
    if planned.is_empty() {
        let sections: Vec<&str> = STARTABLE.iter().map(|server| server.kind.label()).collect();
        return Err(ConfigError::MissingSection(sections.join("] or [")));
    }

    let mut servers = Vec::new();
    for PlannedServer { kind, stage } in planned {
        servers.push(LoadedServer {
            stage,
            identity: common.identity(kind)?,
            config: load(doc, kind)?,
        });
    }

    merge_dispatch_into_sdk(&mut servers);
    leave_stdin_to_the_console(&mut servers);
    one_udp_shard_unless_set(&mut servers);
    let budget = shutdown_budget(&common, &servers);
    if !budget.world_reserve.is_zero() && budget.total <= budget.world_reserve {
        return Err(ConfigError::Invalid {
            path: "server".into(),
            key: "shutdown_timeout_ms",
            detail: format!(
                "must be above the game's save drain and world stop margin, {} ms",
                budget.world_reserve.as_millis()
            ),
        });
    }

    Ok((common, servers))
}

/// The game's save drain is kept out of the stages that stop before it.
fn shutdown_budget(common: &CommonConfig, servers: &[LoadedServer]) -> ShutdownBudget {
    let world_reserve = servers
        .iter()
        .find_map(|server| match &server.config {
            ServerConfig::Game(game) => {
                Some(game.game.login_save.save_drain_timeout() + WORLD_STOP_MARGIN)
            }
            _ => None,
        })
        .unwrap_or_default();
    ShutdownBudget {
        total: Duration::from_millis(common.server.shutdown_timeout_ms),
        world_reserve,
    }
}

/// Servers whose section is present, in start order.
///
/// Warns when a login needs a missing one.
pub fn plan_servers(doc: &ConfigDoc) -> Vec<PlannedServer> {
    let planned: Vec<PlannedServer> = STARTABLE
        .into_iter()
        .filter(|server| doc.has(server.kind.label()))
        .collect();
    let missing: Vec<&str> = LOGIN_NEEDS
        .into_iter()
        .filter(|kind| !planned.iter().any(|server| server.kind == *kind))
        .map(ServiceKind::label)
        .collect();
    if !missing.is_empty() {
        warn!("no {} running: a client cannot log in", missing.join(", "));
    }

    planned
}

/// Dispatch shares sdk's listener when both run: the patched client knows one origin.
fn merge_dispatch_into_sdk(servers: &mut Vec<LoadedServer>) {
    let at = |kind| {
        servers
            .iter()
            .position(|server| server.identity.kind == kind)
    };

    let (Some(sdk_at), Some(dispatch_at)) = (at(ServiceKind::Sdk), at(ServiceKind::Dispatch))
    else {
        return;
    };

    let dispatch = servers.remove(dispatch_at);
    let sdk = servers.remove(sdk_at);
    let (ServerConfig::Sdk(sdk_config), ServerConfig::Dispatch(dispatch_config)) =
        (sdk.config, dispatch.config)
    else {
        unreachable!("found by their kinds");
    };

    let merged = ServerConfig::SdkWithDispatch(sdk_config, dispatch.identity, dispatch_config);
    let server = LoadedServer {
        stage: sdk.stage,
        identity: sdk.identity,
        config: merged,
    };

    servers.insert(sdk_at, server);
}

/// Two stdin readers split the typed keys, so the gate's is off while the game console reads.
fn leave_stdin_to_the_console(servers: &mut [LoadedServer]) {
    let console_reads = servers.iter().any(
        |server| matches!(&server.config, ServerConfig::Game(game) if game.game.console.stdin),
    );

    for server in servers {
        if let ServerConfig::Gate(gate) = &mut server.config {
            gate.stdin_commands = !console_reads;
        }
    }
}

/// One player at home needs no more cores than one udp driver; a set `udp_shards` still wins.
fn one_udp_shard_unless_set(servers: &mut [LoadedServer]) {
    for server in servers {
        if let ServerConfig::Gate(gate) = &mut server.config {
            gate.udp_shards.get_or_insert(1);
        }
    }
}

/// The in-process broker for everyone and the in-memory game tunnel, whatever the file says.
fn force_settings(doc: &mut ConfigDoc) -> Result<(), ConfigError> {
    let kind = doc.set("broker.kind", IN_PROCESS)?;
    let mut overridden = kind.is_some_and(|kind| kind.as_str() != Some(IN_PROCESS));
    for backend in BROKER_BACKENDS {
        overridden |= doc.remove(backend)?.is_some();
    }

    if overridden {
        warn!(
            "broker.kind and its hub or nats table are ignored: the all-in-one runs every server \
             on its in-process broker"
        );
    }

    if doc.has("sdk") && doc.has("dispatch") && doc.has("sdk.http.listen") {
        let sdk: toml::Value = doc.section("sdk.http.listen")?;
        if !doc.has("dispatch.http.listen") {
            doc.set("dispatch.http.listen", sdk.clone())?;
        }

        let dispatch: toml::Value = doc.section("dispatch.http.listen")?;
        if dispatch != sdk {
            warn!(
                "dispatch.http.listen is ignored: the all-in-one serves dispatch on sdk's listener"
            );
        }
    }

    if doc.has("game") {
        let listen = doc.set("game.tunnel.listen", MEM_TUNNEL)?;
        let advertise = doc.remove("game.tunnel.advertise")?;
        if listen.is_some_and(|listen| listen.as_str() != Some(MEM_TUNNEL)) || advertise.is_some() {
            warn!(
                "game.tunnel.listen and advertise are ignored: the all-in-one serves tunnels in memory"
            );
        }
    }

    Ok(())
}

/// `sqlite://data/region-<name>.db` and `sqlite://data/accounts.db` when a file names none.
fn default_databases(doc: &mut ConfigDoc, region: &Region) -> Result<(), ConfigError> {
    if doc.has("dbgate") && !doc.has("dbgate.database.url") {
        let url = format!("sqlite://{DATA_DIR}/region-{}.db", region.as_str());
        doc.set("dbgate.database.url", url)?;
    }

    if doc.has("sdk") && !doc.has("sdk.database.url") {
        doc.set(
            "sdk.database.url",
            format!("sqlite://{DATA_DIR}/accounts.db"),
        )?;
    }

    Ok(())
}

/// `[sdk] pack_path` from `[resources] path`, else the mall lists no crystal or Welkin product.
fn default_sdk_pack(doc: &mut ConfigDoc) -> Result<(), ConfigError> {
    if !doc.has("sdk") || doc.has("sdk.pack_path") || !doc.has("resources.path") {
        return Ok(());
    }

    let path: toml::Value = doc.section("resources.path")?;
    doc.set("sdk.pack_path", path)?;

    Ok(())
}

fn database_url(config: &ServerConfig) -> Option<&str> {
    match config {
        ServerConfig::Dbgate(dbgate) => Some(&dbgate.database.url),
        ServerConfig::Sdk(sdk) | ServerConfig::SdkWithDispatch(sdk, ..) => Some(&sdk.database.url),
        _ => None,
    }
}

/// SQLite creates a missing file but not its folder, so a fresh checkout would fail to start.
fn sqlite_folder(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("sqlite:")?;
    let rest = rest.strip_prefix("//").unwrap_or(rest);
    let (file, query) = rest.split_once('?').unwrap_or((rest, ""));
    if file == ":memory:" || query.split('&').any(|pair| pair == "mode=memory") {
        return None;
    }

    // sqlx percent-decodes the file name, so `%20` is a space on disk.
    let file = percent_decode_str(file).decode_utf8().ok()?;
    let folder = Path::new(&*file).parent()?;

    (!folder.as_os_str().is_empty()).then(|| folder.to_path_buf())
}

fn load(doc: &ConfigDoc, kind: ServiceKind) -> Result<ServerConfig, ConfigError> {
    Ok(match kind {
        ServiceKind::Node => ServerConfig::Node(open_shen_node::load_config(doc)?),
        ServiceKind::Dbgate => ServerConfig::Dbgate(open_shen_dbgate::load_config(doc)?),
        ServiceKind::Multi => ServerConfig::Multi(Box::new(load_multi(doc)?)),
        ServiceKind::Admin => ServerConfig::Admin(load_admin(doc)?),
        ServiceKind::Game => ServerConfig::Game(Box::new(open_shen_game::load_config(doc)?)),
        ServiceKind::Gate => ServerConfig::Gate(Box::new(open_shen_gate::load_config(doc)?)),
        ServiceKind::Sdk => ServerConfig::Sdk(Box::new(open_shen_sdk::load_config(doc)?)),
        ServiceKind::Dispatch => {
            ServerConfig::Dispatch(Box::new(open_shen_dispatch::load_config(doc)?))
        }
    })
}

/// Multi's own `run` refuses an empty list, but only after node and dbgate have started.
fn load_multi(doc: &ConfigDoc) -> Result<MultiConfig, ConfigError> {
    let config = open_shen_multi::load_config(doc)?;
    if config.services.is_empty() {
        return Err(ConfigError::Invalid {
            path: "multi".into(),
            key: "services",
            detail: "lists no service".into(),
        });
    }

    Ok(config)
}

/// Admin's own `run` refuses its tokens, but only after node and dbgate have started.
fn load_admin(doc: &ConfigDoc) -> Result<AdminConfig, ConfigError> {
    let config = open_shen_admin::load_config(doc)?;
    let tokens = TokenAuth::from_config(&config.tokens, |name| std::env::var(name).ok());
    if let Err(error) = tokens {
        return Err(ConfigError::Invalid {
            path: "admin".into(),
            key: "tokens",
            detail: error.to_string(),
        });
    }

    Ok(config)
}

/// Starts each stage once the one before answers its pings.
///
/// A signal starts no further stage.
async fn start_stages(
    runner: &mut StageRunner,
    bus: &InProcessBus,
    broker: &BrokerConfig,
    servers: Vec<Starting>,
    shutdown: &CancellationToken,
) -> Result<(), StartError> {
    let mut servers = servers.into_iter().peekable();
    while let Some(first) = servers.next() {
        let stage = first.stage;
        let mut group = vec![first];
        while let Some(next) = servers.next_if(|server| server.stage == stage) {
            group.push(next);
        }

        let identities: Vec<Identity> =
            group.iter().map(|server| server.identity.clone()).collect();
        for server in group {
            let (kind, id) = (server.identity.kind, server.identity.id.get());
            info!("{} {id} starting", kind.label());
            runner.spawn(stage, kind, server.run);
        }

        for identity in identities {
            let answered = tokio::select! {
                () = shutdown.cancelled() => return Ok(()),
                (kind, error) = runner.first_failure() => {
                    return Err(StartError::Ended { kind, error });
                }
                answered = answers_ping(bus, broker, &identity, READY_TIMEOUT) => answered,
            };

            if answered {
                continue;
            }

            let label = identity.kind.label();
            match on_silence(stage) {
                Silence::KeepStarting => warn!(
                    "{label} did not answer its ping within {READY_TIMEOUT:?}, starting the next \
                     stage; logins are refused until it has loaded"
                ),
                Silence::StopStart => {
                    error!("{label} did not answer its ping within {READY_TIMEOUT:?}");
                    return Err(StartError::Silent(identity.kind));
                }
            }
        }
    }

    Ok(())
}

/// Gives the server its own broker on `bus` and runs it inside its span.
fn starting(server: LoadedServer, bus: &InProcessBus, config: &BrokerConfig) -> Starting {
    let LoadedServer { stage, identity, config: server } = server;
    let (kind, id) = (identity.kind, identity.id.get());
    let broker = Broker::in_process(bus, identity.clone(), config);
    let dispatch_broker = match &server {
        ServerConfig::SdkWithDispatch(_, dispatch, _) => {
            Some(Broker::in_process(bus, dispatch.clone(), config))
        }
        _ => None,
    };

    let span = info_span!("server", kind = kind.label(), id);
    let run = move |token| -> ServerFuture {
        let run = async move {
            let result = match (server, dispatch_broker) {
                (ServerConfig::SdkWithDispatch(sdk, _, dispatch), Some(dispatch_broker)) => {
                    let sdk_broker = broker.clone();
                    serve_sdk_with_dispatch(*sdk, sdk_broker, *dispatch, dispatch_broker, token)
                        .await
                }
                (server, _) => run(server, broker.clone(), token).await,
            };
            if let Err(error) = broker.close().await {
                warn!("broker close: {error}");
            }
            result
        };
        Box::pin(run.instrument(span))
    };

    Starting { stage, identity, run: Box::new(run) }
}

async fn run(
    config: ServerConfig,
    broker: Broker,
    token: CancellationToken,
) -> Result<(), BoxError> {
    match config {
        ServerConfig::Node(config) => open_shen_node::run(config, broker, token).await?,
        ServerConfig::Dbgate(config) => open_shen_dbgate::run(config, broker, token).await?,
        ServerConfig::Multi(config) => open_shen_multi::run(*config, broker, token).await?,
        ServerConfig::Admin(config) => open_shen_admin::run(config, broker, token).await?,
        ServerConfig::Game(config) => {
            let game = GameBuilder::stock()
                .plugins(&config.plugins, broker.identity())
                .build()?;
            serve_with_stdin(game, *config, broker, token).await?;
        }
        ServerConfig::Gate(config) => open_shen_gate::run(*config, broker, token).await?,
        ServerConfig::Sdk(config) => open_shen_sdk::run(*config, broker, token).await?,
        ServerConfig::Dispatch(config) => open_shen_dispatch::run(*config, broker, token).await?,
        ServerConfig::SdkWithDispatch(..) => unreachable!("`starting` serves it"),
    }
    Ok(())
}

fn on_silence(stage: Stage) -> Silence {
    match stage {
        Stage::World => Silence::KeepStarting,
        Stage::Registry | Stage::Storage | Stage::Services | Stage::Edge => Silence::StopStart,
    }
}

/// Sdk and dispatch have no ping, so they count as ready at once.
async fn answers_ping(
    bus: &InProcessBus,
    config: &BrokerConfig,
    target: &Identity,
    timeout: Duration,
) -> bool {
    if target.kind.is_global() {
        return true;
    }

    let prober = Identity {
        incarnation: Incarnation::random(),
        ..target.clone()
    };

    let prober = Broker::in_process(bus, prober, config);
    let deadline = Instant::now() + timeout;
    let answered = loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break false;
        }
        if unrecorded(ping(&prober, target, left)).await.is_ok() {
            break true;
        }
        sleep(PING_RETRY.min(left)).await;
    };

    if let Err(error) = prober.close().await {
        warn!("broker close: {error}");
    }

    answered
}

/// Polled under a no-op recorder, so a starting server's unanswered pings stay off `/metrics`.
async fn unrecorded<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    poll_fn(|cx| metrics::with_local_recorder(&NoopRecorder, || future.as_mut().poll(cx))).await
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use metrics::{Counter, Gauge, Histogram, Key, KeyName, Metadata, SharedString, Unit};

    use open_shen_transport::{BackendConfig, Scope, ServerId};

    use super::*;

    const EXAMPLE: &str = include_str!("../../../../resources/open-shen.example.toml");

    type Started = Arc<Mutex<Vec<(ServiceKind, Instant)>>>;

    #[derive(Clone, Copy)]
    enum Fake {
        AnswersAfter(Duration),
        Silent,
        Fails,
    }

    /// Counts every metric handle a request asks for.
    #[derive(Default)]
    struct Registrations(AtomicUsize);

    impl Registrations {
        fn count(&self) -> usize {
            self.0.load(Ordering::Relaxed)
        }

        fn seen(&self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    impl metrics::Recorder for Registrations {
        fn describe_counter(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}
        fn describe_gauge(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}
        fn describe_histogram(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}

        fn register_counter(&self, _: &Key, _: &Metadata<'_>) -> Counter {
            self.seen();
            Counter::noop()
        }

        fn register_gauge(&self, _: &Key, _: &Metadata<'_>) -> Gauge {
            self.seen();
            Gauge::noop()
        }

        fn register_histogram(&self, _: &Key, _: &Metadata<'_>) -> Histogram {
            self.seen();
            Histogram::noop()
        }
    }

    /// Polls `future` with `recorder` installed, as the process recorder would see it.
    async fn recorded<F: Future>(recorder: &Registrations, future: F) -> F::Output {
        let mut future = pin!(future);
        poll_fn(|cx| metrics::with_local_recorder(recorder, || future.as_mut().poll(cx))).await
    }

    fn doc(text: &str) -> ConfigDoc {
        ConfigDoc::from_parts(text, Vec::new()).unwrap()
    }

    fn in_process() -> BrokerConfig {
        toml::from_str("kind = \"in_process\"").unwrap()
    }

    fn identity(kind: ServiceKind) -> Identity {
        let scope = match kind.is_global() {
            true => Scope::Global,
            false => Scope::Region(Region::new("dev").unwrap()),
        };
        Identity::new(scope, kind, ServerId::new(1).unwrap()).unwrap()
    }

    /// Records when it starts, then pings, stays silent or fails as told.
    fn fake(
        bus: &InProcessBus,
        started: &Started,
        stage: Stage,
        kind: ServiceKind,
        fake: Fake,
    ) -> Starting {
        let identity = identity(kind);
        let broker = Broker::in_process(bus, identity.clone(), &in_process());
        let started = started.clone();
        let run = move |token: CancellationToken| -> ServerFuture {
            Box::pin(async move {
                started.lock().unwrap().push((kind, Instant::now()));
                match fake {
                    Fake::AnswersAfter(delay) => {
                        sleep(delay).await;
                        let ping = broker.serve_ping(token.clone()).await?;
                        token.cancelled().await;
                        ping.await?;
                    }
                    Fake::Silent => token.cancelled().await,
                    Fake::Fails => return Err("store unreachable".into()),
                }

                Ok(())
            })
        };

        Starting { stage, identity, run: Box::new(run) }
    }

    /// Every start since `from`, as offsets, in start order.
    fn starts(started: &Started, from: Instant) -> Vec<(ServiceKind, Duration)> {
        let started = started.lock().unwrap();
        started
            .iter()
            .map(|(kind, at)| (*kind, *at - from))
            .collect()
    }

    async fn stop(runner: StageRunner) {
        let stopped = CancellationToken::new();
        stopped.cancel();
        let budget = ShutdownBudget {
            total: Duration::from_secs(1),
            world_reserve: Duration::ZERO,
        };

        runner.wait(stopped, budget).await;
    }

    #[tokio::test(start_paused = true)]
    async fn stages_start_in_order_each_once_the_last_answers_its_ping() {
        let (bus, started) = (InProcessBus::new(), Started::default());
        let servers = vec![
            fake(
                &bus,
                &started,
                Stage::Registry,
                ServiceKind::Node,
                Fake::AnswersAfter(Duration::from_secs(1)),
            ),
            fake(
                &bus,
                &started,
                Stage::Storage,
                ServiceKind::Dbgate,
                Fake::AnswersAfter(Duration::from_secs(2)),
            ),
            fake(
                &bus,
                &started,
                Stage::World,
                ServiceKind::Game,
                Fake::AnswersAfter(Duration::ZERO),
            ),
            fake(
                &bus,
                &started,
                Stage::Edge,
                ServiceKind::Gate,
                Fake::AnswersAfter(Duration::ZERO),
            ),
        ];
        let (mut runner, from) = (StageRunner::new(), Instant::now());

        let ready = start_stages(
            &mut runner,
            &bus,
            &in_process(),
            servers,
            &CancellationToken::new(),
        )
        .await;

        assert_eq!(ready, Ok(()));
        let starts = starts(&started, from);
        let kinds: Vec<ServiceKind> = starts.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(
            kinds,
            [
                ServiceKind::Node,
                ServiceKind::Dbgate,
                ServiceKind::Game,
                ServiceKind::Gate
            ]
        );
        assert!(starts[1].1 >= Duration::from_secs(1), "{starts:?}");
        assert!(starts[2].1 >= Duration::from_secs(3), "{starts:?}");
        stop(runner).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_silent_past_the_deadline_stops_the_start() {
        let (bus, started) = (InProcessBus::new(), Started::default());
        let servers = vec![
            fake(
                &bus,
                &started,
                Stage::Registry,
                ServiceKind::Node,
                Fake::Silent,
            ),
            fake(
                &bus,
                &started,
                Stage::World,
                ServiceKind::Game,
                Fake::AnswersAfter(Duration::ZERO),
            ),
        ];
        let (mut runner, from) = (StageRunner::new(), Instant::now());

        let ready = start_stages(
            &mut runner,
            &bus,
            &in_process(),
            servers,
            &CancellationToken::new(),
        )
        .await;

        assert_eq!(ready, Err(StartError::Silent(ServiceKind::Node)));
        assert!(from.elapsed() >= READY_TIMEOUT);
        assert_eq!(
            starts(&started, from),
            [(ServiceKind::Node, Duration::ZERO)]
        );
        stop(runner).await;
    }

    #[test]
    fn only_the_world_stage_keeps_starting_past_a_silent_ping() {
        let stages = [
            (Stage::Registry, Silence::StopStart),
            (Stage::Storage, Silence::StopStart),
            (Stage::Services, Silence::StopStart),
            (Stage::World, Silence::KeepStarting),
            (Stage::Edge, Silence::StopStart),
        ];
        for (stage, silence) in stages {
            assert_eq!(on_silence(stage), silence, "{stage:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_game_still_loading_past_the_wait_lets_the_edge_stage_start() {
        let (bus, started) = (InProcessBus::new(), Started::default());
        let servers = vec![
            fake(
                &bus,
                &started,
                Stage::World,
                ServiceKind::Game,
                Fake::AnswersAfter(Duration::from_secs(30)),
            ),
            fake(
                &bus,
                &started,
                Stage::Edge,
                ServiceKind::Gate,
                Fake::AnswersAfter(Duration::ZERO),
            ),
        ];
        let (mut runner, from) = (StageRunner::new(), Instant::now());

        let ready = start_stages(
            &mut runner,
            &bus,
            &in_process(),
            servers,
            &CancellationToken::new(),
        )
        .await;

        assert_eq!(ready, Ok(()));
        let starts = starts(&started, from);
        assert_eq!(starts[1].0, ServiceKind::Gate);
        assert!(starts[1].1 >= READY_TIMEOUT, "{starts:?}");
        assert!(starts[1].1 < Duration::from_secs(6), "{starts:?}");
        stop(runner).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_that_ends_while_its_stage_starts_stops_the_start_at_once() {
        let (bus, started) = (InProcessBus::new(), Started::default());
        let servers = vec![
            fake(
                &bus,
                &started,
                Stage::Storage,
                ServiceKind::Dbgate,
                Fake::Fails,
            ),
            fake(
                &bus,
                &started,
                Stage::World,
                ServiceKind::Game,
                Fake::AnswersAfter(Duration::ZERO),
            ),
        ];
        let (mut runner, from) = (StageRunner::new(), Instant::now());

        let ready = start_stages(
            &mut runner,
            &bus,
            &in_process(),
            servers,
            &CancellationToken::new(),
        )
        .await;

        let ended = StartError::Ended {
            kind: ServiceKind::Dbgate,
            error: "store unreachable".into(),
        };

        assert_eq!(ready, Err(ended));
        assert!(from.elapsed() < READY_TIMEOUT);
        assert_eq!(
            starts(&started, from),
            [(ServiceKind::Dbgate, Duration::ZERO)]
        );
        stop(runner).await;
    }

    #[tokio::test(start_paused = true)]
    async fn unanswered_start_pings_record_no_metrics() {
        let bus = InProcessBus::new();
        let (silent, seen) = (identity(ServiceKind::Node), Registrations::default());
        let prober = Broker::in_process(&bus, identity(ServiceKind::Gate), &in_process());
        let plain = ping(&prober, &silent, Duration::from_secs(1));
        assert!(recorded(&seen, plain).await.is_err());
        let before = seen.count();
        assert!(before > 0, "a plain ping is recorded");

        let config = in_process();
        let probe = answers_ping(&bus, &config, &silent, READY_TIMEOUT);
        let answered = recorded(&seen, probe).await;

        assert!(!answered);
        assert_eq!(seen.count(), before);
    }

    #[tokio::test(start_paused = true)]
    async fn a_shutdown_during_the_start_starts_no_later_stage() {
        let (bus, started) = (InProcessBus::new(), Started::default());
        let servers = vec![
            fake(
                &bus,
                &started,
                Stage::Registry,
                ServiceKind::Node,
                Fake::Silent,
            ),
            fake(
                &bus,
                &started,
                Stage::World,
                ServiceKind::Game,
                Fake::AnswersAfter(Duration::ZERO),
            ),
        ];
        let (mut runner, from, shutdown) =
            (StageRunner::new(), Instant::now(), CancellationToken::new());
        let signal = shutdown.clone();
        tokio::spawn(async move {
            sleep(Duration::from_secs(1)).await;
            signal.cancel();
        });

        let ready = start_stages(&mut runner, &bus, &in_process(), servers, &shutdown).await;

        assert_eq!(ready, Ok(()));
        assert!(from.elapsed() < READY_TIMEOUT);
        assert_eq!(
            starts(&started, from),
            [(ServiceKind::Node, Duration::ZERO)]
        );
        stop(runner).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_global_server_counts_as_ready_without_a_ping() {
        let (bus, started) = (InProcessBus::new(), Started::default());
        let servers = vec![
            fake(
                &bus,
                &started,
                Stage::Storage,
                ServiceKind::Sdk,
                Fake::Silent,
            ),
            fake(
                &bus,
                &started,
                Stage::World,
                ServiceKind::Game,
                Fake::AnswersAfter(Duration::ZERO),
            ),
        ];
        let (mut runner, from) = (StageRunner::new(), Instant::now());

        let ready = start_stages(
            &mut runner,
            &bus,
            &in_process(),
            servers,
            &CancellationToken::new(),
        )
        .await;

        assert_eq!(ready, Ok(()));
        let starts = starts(&started, from);
        assert_eq!(
            starts,
            [
                (ServiceKind::Sdk, Duration::ZERO),
                (ServiceKind::Game, Duration::ZERO)
            ]
        );
        stop(runner).await;
    }

    fn kinds(doc: &ConfigDoc) -> Vec<ServiceKind> {
        plan_servers(doc).iter().map(|server| server.kind).collect()
    }

    #[test]
    fn plan_servers_starts_only_servers_whose_section_is_present() {
        let some = doc("[gate]\n[node]\n[game.tunnel]\nlisten = \"mem\"\n[multi]\n");
        assert_eq!(
            kinds(&some),
            [
                ServiceKind::Node,
                ServiceKind::Multi,
                ServiceKind::Game,
                ServiceKind::Gate
            ]
        );
        assert!(kinds(&doc("[server]\nregion = \"dev\"\n")).is_empty());
        let stages: Vec<Stage> = plan_servers(&some)
            .iter()
            .map(|server| server.stage)
            .collect();
        assert_eq!(stages[1], Stage::Services);
        assert!(stages.is_sorted(), "{stages:?}");
    }

    #[test]
    fn plan_servers_starts_admin_in_services_only_when_its_section_is_present() {
        let with = plan_servers(&doc("[node]\n[multi]\n[admin]\n"));
        let admin = planned(ServiceKind::Admin, Stage::Services);
        assert_eq!(with.iter().filter(|server| **server == admin).count(), 1);
        assert!(with.is_sorted_by_key(|server| server.stage), "{with:?}");
        assert!(!kinds(&doc("[node]\n[multi]\n")).contains(&ServiceKind::Admin));
    }

    #[test]
    fn a_non_loopback_admin_listen_without_tls_is_bad_config() {
        let text = "[server]\nregion = \"dev\"\n[admin]\nlisten = \"0.0.0.0:22400\"\n";
        let error = configure(&mut doc(text)).err().expect("tokens in clear");
        assert!(
            matches!(&error, ConfigError::Invalid { path, key, .. }
                if path == "admin" && *key == "listen"),
            "{error}"
        );
        let loopback = format!(
            "[server]\nregion = \"dev\"\n[admin]\nlisten = \"127.0.0.1:22400\"\n{}",
            admin_token("ops")
        );
        configure(&mut doc(&loopback)).unwrap();
    }

    fn admin_token(name: &str) -> String {
        let token = name.repeat(32);
        format!("[[admin.tokens]]\nname = \"{name}\"\ntoken = \"{token}\"\npermissions = \"*\"\n")
    }

    #[test]
    fn admin_tokens_that_its_run_would_refuse_are_bad_config() {
        let base = "[server]\nregion = \"dev\"\n[admin]\nlisten = \"127.0.0.1:22400\"\n";
        let entry = "[[admin.tokens]]\nname = \"ops\"\npermissions = \"*\"\n";
        let unset = format!("{entry}token_env = \"OPEN_SHEN_TEST_UNSET_TOKEN\"\n");
        let short = format!("{entry}token = \"short\"\n");
        let twice = format!("{}{}", admin_token("ops"), admin_token("ops"));
        for tokens in ["", &unset, &short, &twice] {
            let error = configure(&mut doc(&format!("{base}{tokens}")))
                .err()
                .expect(tokens);
            assert!(
                matches!(&error, ConfigError::Invalid { path, key, .. }
                    if path == "admin" && *key == "tokens"),
                "{error}"
            );
        }
    }

    #[test]
    fn the_example_admin_section_loads_once_uncommented() {
        let block: String = EXAMPLE
            .lines()
            .skip_while(|line| *line != "# [admin]")
            .take_while(|line| line.starts_with("# "))
            .map(|line| format!("{}\n", &line[2..]))
            .collect();
        let token = format!("token = \"{}\"", "t".repeat(32));
        let fixed = block.replace("token_env = \"OPEN_SHEN_ADMIN_TOKEN\"", &token);
        assert_ne!(fixed, block, "the example reads the CLI's variable");
        let text = format!("[server]\nregion = \"dev\"\n{fixed}");
        let (_, servers) = configure(&mut doc(&text)).unwrap();
        let ServerConfig::Admin(admin) = &servers[0].config else {
            panic!("admin planned alone");
        };

        assert!(admin.listen.ip().is_loopback() && admin.tls.is_none());
        assert_eq!(admin.tokens.len(), 1);
    }

    #[test]
    fn all_in_one_forces_the_in_process_broker_and_the_mem_tunnel() {
        let mut forced = doc(
            "[broker]\nkind = \"hub\"\n[broker.hub]\naddress = \"tcp:127.0.0.1:4222\"\n\
             [game.tunnel]\nlisten = \"tcp:0.0.0.0:22301\"\nadvertise = \"tcp:game:22301\"\n",
        );
        force_settings(&mut forced).unwrap();
        let common = CommonConfig::from_doc(&forced).unwrap();
        assert!(matches!(common.broker.backend, BackendConfig::InProcess));
        let tunnel: toml::Table = forced.section("game.tunnel").unwrap();
        assert_eq!(tunnel["listen"].as_str(), Some("mem"));
        assert!(!forced.has("game.tunnel.advertise"));

        let mut bare = doc("");
        force_settings(&mut bare).unwrap();
        assert!(bare.has("broker") && !bare.has("game"));
    }

    #[test]
    fn forcing_the_broker_keeps_its_tunables_and_drops_the_hub() {
        let mut forced = doc("[broker]\nkind = \"hub\"\nrequest_timeout_ms = 1234\n\
             [broker.hub]\naddress = \"tcp:127.0.0.1:4222\"\n[broker.nats]\nurl = \"x\"\n");
        force_settings(&mut forced).unwrap();
        let common = CommonConfig::from_doc(&forced).unwrap();
        assert_eq!(common.broker.request_timeout_ms, 1234);
        assert!(!forced.has("broker.hub") && !forced.has("broker.nats"));
    }

    #[test]
    fn sdk_without_a_database_gets_the_accounts_file() {
        let region = Region::new("dev").unwrap();
        let mut defaulted = doc("[sdk]\n");
        default_databases(&mut defaulted, &region).unwrap();
        let url: String = defaulted.section("sdk.database.url").unwrap();
        assert_eq!(url, "sqlite://data/accounts.db");
        let mut named = doc("[sdk.database]\nurl = \"sqlite::memory:\"\n");
        default_databases(&mut named, &region).unwrap();
        let url: String = named.section("sdk.database.url").unwrap();
        assert_eq!(url, "sqlite::memory:");
    }

    #[test]
    fn sdk_without_a_pack_path_gets_the_resources_pack() {
        let mut defaulted = doc("[sdk]\n[resources]\npath = \"/pack\"\n");
        default_sdk_pack(&mut defaulted).unwrap();
        let path: String = defaulted.section("sdk.pack_path").unwrap();
        assert_eq!(path, "/pack");

        let text = "[sdk]\npack_path = \"own\"\n[resources]\npath = \"/pack\"\n";
        let mut named = doc(text);
        default_sdk_pack(&mut named).unwrap();
        let path: String = named.section("sdk.pack_path").unwrap();
        assert_eq!(path, "own");

        let mut no_sdk = doc("[resources]\npath = \"/pack\"\n");
        default_sdk_pack(&mut no_sdk).unwrap();
        assert!(!no_sdk.has("sdk"));
        let mut no_pack = doc("[sdk]\n");
        default_sdk_pack(&mut no_pack).unwrap();
        assert!(!no_pack.has("sdk.pack_path"));
    }

    #[test]
    fn dbgate_without_a_database_gets_its_regions_sqlite_file() {
        let region = Region::new("dev").unwrap();
        let mut defaulted = doc("[dbgate]\n");
        default_databases(&mut defaulted, &region).unwrap();
        let database: toml::Table = defaulted.section("dbgate.database").unwrap();
        assert_eq!(
            database["url"].as_str(),
            Some("sqlite://data/region-dev.db")
        );

        let mut named = doc("[dbgate.database]\nurl = \"sqlite::memory:\"\n");
        default_databases(&mut named, &region).unwrap();
        let database: toml::Table = named.section("dbgate.database").unwrap();
        assert_eq!(database["url"].as_str(), Some("sqlite::memory:"));
        let mut absent = doc("");
        default_databases(&mut absent, &region).unwrap();
        assert!(!absent.has("dbgate"));
    }

    #[test]
    fn a_sqlite_file_url_names_its_folder_and_nothing_else_does() {
        let folders = [
            ("sqlite://data/region-dev.db?mode=rwc", "data"),
            ("sqlite:data/region-dev.db", "data"),
            ("sqlite:///var/lib/a.db", "/var/lib"),
            ("sqlite://my%20data/a.db", "my data"),
        ];
        for (url, folder) in folders {
            assert_eq!(sqlite_folder(url), Some(PathBuf::from(folder)), "{url}");
        }

        let none = [
            "sqlite::memory:",
            "sqlite://:memory:",
            "sqlite://data/a.db?mode=memory",
            "sqlite://a.db",
            "postgres://db/region",
        ];
        for url in none {
            assert_eq!(sqlite_folder(url), None, "{url}");
        }
    }

    #[test]
    fn a_file_naming_no_startable_server_is_bad_config() {
        let mut empty = doc("[server]\nregion = \"dev\"\n");
        let error = configure(&mut empty).err().expect("nothing to start");
        assert!(matches!(&error, ConfigError::MissingSection(_)), "{error}");
        assert!(error.to_string().contains("[node]"), "{error}");
    }

    #[test]
    fn a_zero_shutdown_timeout_is_bad_config() {
        let mut zero = doc("[server]\nregion = \"dev\"\nshutdown_timeout_ms = 0\n[node]\n");
        let error = configure(&mut zero).err().expect("0 aborts every stage");
        assert!(
            matches!(&error, ConfigError::Invalid { key, .. } if *key == "shutdown_timeout_ms"),
            "{error}"
        );
    }

    #[test]
    fn a_multi_section_listing_no_service_is_bad_config() {
        let text = "[server]\nregion = \"dev\"\n[node]\n[resources]\npath = \"pack\"\n[multi]\n";
        let mut bare = doc(text);
        let error = configure(&mut bare).err().expect("multi would end at once");
        assert!(
            matches!(&error, ConfigError::Invalid { path, key, .. }
                if path == "multi" && *key == "services"),
            "{error}"
        );
    }

    #[test]
    fn the_example_config_loads_with_every_servers_load_config() {
        let keys = concat!(env!("CARGO_MANIFEST_DIR"), "/../../resources/keys");
        let env = [("OPEN_SHEN__CRYPTO__KEYS_DIR".to_owned(), keys.to_owned())];
        let mut example = ConfigDoc::from_parts(EXAMPLE, env).unwrap();
        let (_, servers) = configure(&mut example).unwrap();
        let started: Vec<ServiceKind> = servers.iter().map(|server| server.identity.kind).collect();
        let every: Vec<ServiceKind> = STARTABLE
            .iter()
            .map(|server| server.kind)
            .filter(|kind| *kind != ServiceKind::Admin)
            .collect();
        assert_eq!(
            started,
            every[..every.len() - 1],
            "dispatch rides on sdk, admin commented"
        );
        let edge = &servers.last().unwrap().config;
        assert!(matches!(edge, ServerConfig::SdkWithDispatch(..)));
    }

    fn gate_reads_stdin(console_stdin: &str) -> bool {
        let keys = concat!(env!("CARGO_MANIFEST_DIR"), "/../../resources/keys");
        let env = [
            ("OPEN_SHEN__CRYPTO__KEYS_DIR".to_owned(), keys.to_owned()),
            (
                "OPEN_SHEN__GAME__CONSOLE__STDIN".to_owned(),
                console_stdin.to_owned(),
            ),
        ];
        let mut example = ConfigDoc::from_parts(EXAMPLE, env).unwrap();
        let (_, servers) = configure(&mut example).unwrap();
        servers
            .iter()
            .find_map(|server| match &server.config {
                ServerConfig::Gate(gate) => Some(gate.stdin_commands),
                _ => None,
            })
            .unwrap()
    }

    fn gate_udp_shards(env: &[(&str, &str)]) -> Option<u32> {
        let keys = concat!(env!("CARGO_MANIFEST_DIR"), "/../../resources/keys");
        let mut vars = vec![("OPEN_SHEN__CRYPTO__KEYS_DIR".to_owned(), keys.to_owned())];
        vars.extend(
            env.iter()
                .map(|(key, value)| (key.to_string(), value.to_string())),
        );
        let mut example = ConfigDoc::from_parts(EXAMPLE, vars).unwrap();
        let (_, servers) = configure(&mut example).unwrap();
        servers
            .iter()
            .find_map(|server| match &server.config {
                ServerConfig::Gate(gate) => Some(gate.udp_shards),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn the_gate_runs_one_udp_shard_unless_the_config_sets_more() {
        assert_eq!(gate_udp_shards(&[]), Some(1));
        if cfg!(target_os = "linux") {
            let four = [("OPEN_SHEN__GATE__UDP_SHARDS", "4")];
            assert_eq!(gate_udp_shards(&four), Some(4));
        }
    }

    #[test]
    fn the_gate_reads_stdin_only_while_the_game_console_does_not() {
        assert!(!gate_reads_stdin("true"));
        assert!(gate_reads_stdin("false"));
    }

    #[test]
    fn the_shutdown_budget_keeps_the_games_save_drain_for_world() {
        let keys = concat!(env!("CARGO_MANIFEST_DIR"), "/../../resources/keys");
        let env = [
            ("OPEN_SHEN__CRYPTO__KEYS_DIR".to_owned(), keys.to_owned()),
            (
                "OPEN_SHEN__GAME__LOGIN_SAVE__SAVE_DRAIN_TIMEOUT_MS".to_owned(),
                "45000".to_owned(),
            ),
        ];
        let mut example = ConfigDoc::from_parts(EXAMPLE, env).unwrap();
        let (common, servers) = configure(&mut example).unwrap();
        let budget = ShutdownBudget {
            total: Duration::from_secs(90),
            world_reserve: Duration::from_secs(55),
        };

        assert_eq!(shutdown_budget(&common, &servers), budget);

        let mut gameless = doc("[server]\nregion = \"dev\"\n[node]\n");
        let (common, servers) = configure(&mut gameless).unwrap();
        assert_eq!(
            shutdown_budget(&common, &servers).world_reserve,
            Duration::ZERO
        );
    }

    #[test]
    fn a_shutdown_timeout_within_the_games_save_drain_is_bad_config() {
        let keys = concat!(env!("CARGO_MANIFEST_DIR"), "/../../resources/keys");
        let budget = |shutdown_ms: &str| {
            let env = [
                ("OPEN_SHEN__CRYPTO__KEYS_DIR".to_owned(), keys.to_owned()),
                (
                    "OPEN_SHEN__GAME__LOGIN_SAVE__SAVE_DRAIN_TIMEOUT_MS".to_owned(),
                    "45000".to_owned(),
                ),
                (
                    "OPEN_SHEN__SERVER__SHUTDOWN_TIMEOUT_MS".to_owned(),
                    shutdown_ms.to_owned(),
                ),
            ];
            let mut example = ConfigDoc::from_parts(EXAMPLE, env).unwrap();

            configure(&mut example).map(|_| ())
        };

        let error = budget("55000").expect_err("no room above the save drain");
        assert!(
            matches!(&error, ConfigError::Invalid { key, .. } if *key == "shutdown_timeout_ms"),
            "{error}"
        );
        budget("55001").unwrap();

        let mut gameless = doc("[server]\nregion = \"dev\"\nshutdown_timeout_ms = 1\n[node]\n");
        configure(&mut gameless).unwrap();
    }

    #[test]
    fn dispatch_takes_sdks_listener_when_both_run() {
        let both = "[sdk.http]\nlisten = \"0.0.0.0:8080\"\n[dispatch]\n";
        let mut merged = doc(both);
        force_settings(&mut merged).unwrap();
        let listen: String = merged.section("dispatch.http.listen").unwrap();
        assert_eq!(listen, "0.0.0.0:8080");

        let mut own = doc(
            "[sdk.http]\nlisten = \"0.0.0.0:8080\"\n[dispatch.http]\nlisten = \"0.0.0.0:8081\"\n",
        );
        force_settings(&mut own).unwrap();
        let listen: String = own.section("dispatch.http.listen").unwrap();
        assert_eq!(listen, "0.0.0.0:8081");
        let mut alone = doc("[dispatch]\n");
        force_settings(&mut alone).unwrap();
        assert!(!alone.has("dispatch.http"));
    }
}
