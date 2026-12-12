//! The gate: client KCP sessions, frame keys, version detection and the per-version codecs.

mod config;
mod metrics;
#[cfg(feature = "plugins")]
mod plugin;
mod proto_ops;
mod routing;
mod session;
mod throttle;
mod udp;

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use open_shen_crypto::{CryptoError, Ec2b, RsaKeys, SeedRules, XorPad};
use open_shen_kcp::KcpServer;
use open_shen_transport::catalogue::{node, sdk};
use open_shen_transport::proto::Endpoint;
use open_shen_transport::tunnel::{TunnelConnector, TunnelDialConfig};
use open_shen_transport::{
    Broker, BrokerError, Delivery, Load, LoadReport, Presence, Region, Scope, ServerState,
};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, watch};
use tokio::task::{JoinError, JoinHandle, JoinSet};
use tokio::time::{self, timeout_at};
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

pub use config::{
    GateConfig, KcpSection, LimitsConfig, load_config, max_inbound_bytes, max_message_bytes,
};
pub use session::table::{SessionHandle, SessionTable};

use crate::metrics::Peaks;
use crate::routing::router::Router;
use crate::routing::{Routing, RoutingDeps, kick, report, token};
use crate::session::{DriverCmd, GateShared, SessionCore, SessionTask};
use crate::udp::{NewSession, UdpDriver};

/// Session tasks wait on it with an awaited send, so a full channel blocks only the sender.
const DRIVER_CAPACITY: usize = 8192;
pub(crate) const SESSION_DRAIN: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum GateError {
    #[error("binding {addr}: {source}")]
    Bind {
        addr: SocketAddr,
        #[source]
        source: io::Error,
    },
    #[error("socket: {0}")]
    Socket(#[from] io::Error),
    #[error("keys: {0}")]
    Crypto(#[from] CryptoError),
    #[error("udp task died: {0}")]
    UdpTask(#[source] JoinError),
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
}

/// Serves client sessions until `shutdown`.
///
/// Each session is then closed with `ServerShutdown` within 5 s.
pub async fn run(
    config: GateConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), GateError> {
    let stop_ping = shutdown.child_token();
    let ping = broker.serve_ping(stop_ping.clone()).await?;
    let served = listen_and_serve(config, broker, shutdown).await;
    stop_ping.cancel();

    if let Err(error) = ping.await {
        error!("gate ping task failed: {error}");
    }

    served
}

async fn listen_and_serve(
    config: GateConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), GateError> {
    let keys = RsaKeys::load(&config.keys_dir)?;
    let Scope::Region(region) = broker.identity().scope.clone() else {
        unreachable!("the bootstrap gives a gate its region's scope");
    };
    let region_pad = Ec2b::for_region(region.as_str()).derive_pad();
    let (socket, bound) = bind_udp(&config).await?;

    let table = Arc::new(SessionTable::default());
    let (driver, commands) = mpsc::channel(DRIVER_CAPACITY);
    let (accepted_sender, accepted) = mpsc::unbounded_channel();
    let (udp, stop_udp) = spawn_udp(
        &config,
        socket,
        table.clone(),
        commands,
        accepted_sender,
        shutdown.clone(),
    );

    let shared = gate_shared(&config, region.clone(), region_pad, &keys, driver.clone());

    // A thread: a blocked read stalls exit. Run in the background on a tty, SIGTTIN stops the gate.
    if config.stdin_commands {
        std::thread::spawn(|| proto_ops::read_commands(io::stdin().lock()));
    }

    let (connector, tunnel_events) =
        TunnelConnector::new(broker.clone(), TunnelDialConfig::default());
    let deps = routing_deps(&config, broker.clone(), connector, keys);
    #[cfg(feature = "plugins")]
    if let Some(plugins) = &deps.plugins {
        plugins.connect(&broker).await?;
    }

    let changes = broker
        .subscribe(&broker.topic(&node::SERVER_CHANGED), Delivery::Fanout)
        .await?;
    let account_changes = broker
        .subscribe(&broker.topic(&sdk::ACCOUNT_CHANGED), Delivery::Fanout)
        .await?;
    let proto_service = proto_ops::ProtoService::serve(&broker).await?;

    let stop = CancellationToken::new();
    let mut background = JoinSet::new();
    background.spawn(proto_service.run(stop.clone()));

    let router = Router::new(deps.clone(), table.clone(), driver.clone());
    background.spawn(router.run(tunnel_events, stop.clone()));

    let node_downs = kick::watch_node_downs(
        changes,
        deps.clone(),
        table.clone(),
        driver.clone(),
        stop.clone(),
    );
    background.spawn(node_downs);

    let account_kicks =
        kick::watch_account_changes(account_changes, table.clone(), driver, stop.clone());
    background.spawn(account_kicks);

    let load = spawn_load_reporting(&mut background, &config, table.load(), &shutdown, &stop);
    let presence = start_presence(
        &mut background,
        &config,
        broker,
        region,
        bound,
        load,
        &shutdown,
    );

    let served = serve(
        shared,
        deps.clone(),
        accepted,
        udp,
        stop_udp,
        shutdown,
        report::drain(deps, presence),
    )
    .await;
    stop.cancel();
    background.abort_all();
    while background.join_next().await.is_some() {}

    served
}

/// Binds the gate's UDP socket and logs the address clients are told to use.
async fn bind_udp(config: &GateConfig) -> Result<(UdpSocket, SocketAddr), GateError> {
    let socket = UdpSocket::bind(config.listen)
        .await
        .map_err(|source| GateError::Bind { addr: config.listen, source })?;
    let bound = socket.local_addr()?;
    info!(
        "gate listening on {bound}, advertised as {}",
        config.kcp_endpoint(bound)
    );

    Ok((socket, bound))
}

fn gate_shared(
    config: &GateConfig,
    region: Region,
    region_pad: XorPad,
    keys: &RsaKeys,
    driver: mpsc::Sender<DriverCmd>,
) -> Arc<GateShared> {
    Arc::new(GateShared {
        max_inbound_bytes: max_inbound_bytes(&config.kcp),
        max_message_bytes: max_message_bytes(&config.kcp),
        limits: config.limits.clone(),
        log_packets: config.log_packets,
        region,
        region_pad,
        server_public: keys.server_public(),
        driver,
        peaks: Peaks::default(),
    })
}

/// Spawns the load and encode drop reporters, returning the load report presence sends.
fn spawn_load_reporting(
    background: &mut JoinSet<()>,
    config: &GateConfig,
    sessions: watch::Receiver<usize>,
    shutdown: &CancellationToken,
    stop: &CancellationToken,
) -> watch::Receiver<LoadReport> {
    let max = u32::try_from(config.max_sessions).unwrap_or(u32::MAX);
    let (load_sender, load) = watch::channel(LoadReport {
        load: Load { current: 0, max },
        state: ServerState::Live,
    });
    background.spawn(report::follow_load(
        sessions,
        max,
        shutdown.clone(),
        load_sender,
        stop.clone(),
    ));
    background.spawn(report::report_encode_drops(stop.clone()));

    load
}

/// Registers the gate's KCP endpoint with node, and spawns the task that logs its events.
fn start_presence(
    background: &mut JoinSet<()>,
    config: &GateConfig,
    broker: Broker,
    region: Region,
    bound: SocketAddr,
    load: watch::Receiver<LoadReport>,
    shutdown: &CancellationToken,
) -> Presence {
    let kcp = Endpoint {
        name: "kcp".into(),
        address: config.kcp_endpoint(bound),
        ..Endpoint::default()
    };
    let (presence, presence_events) = Presence::start(
        broker,
        region,
        vec![kcp],
        Vec::new(),
        load,
        config.heartbeat_interval,
    );
    background.spawn(report::watch_presence(presence_events, shutdown.clone()));

    presence
}

/// Spawns the UDP driver, which stops on `shutdown` or the returned token.
fn spawn_udp(
    config: &GateConfig,
    socket: UdpSocket,
    table: Arc<SessionTable>,
    commands: mpsc::Receiver<DriverCmd>,
    accepted_sender: mpsc::UnboundedSender<NewSession>,
    shutdown: CancellationToken,
) -> (JoinHandle<()>, CancellationToken) {
    let kcp = KcpServer::new(
        config.kcp.to_kcp_config(config.max_sessions),
        Instant::now(),
        rand::make_rng(),
    );
    let udp = UdpDriver::new(socket, kcp, table, commands, accepted_sender);
    let stop_udp = CancellationToken::new();
    let udp = tokio::spawn(udp.run(shutdown, stop_udp.clone()));

    (udp, stop_udp)
}

fn routing_deps(
    config: &GateConfig,
    broker: Broker,
    connector: TunnelConnector,
    keys: RsaKeys,
) -> Arc<RoutingDeps> {
    let seed_rules = if config.strict_seed_exchange {
        SeedRules::Strict
    } else {
        SeedRules::Official
    };
    let sdk_retry_window = token::sdk_retry_window(
        Duration::from_millis(config.limits.token_deadline_ms),
        Duration::from_millis(config.kcp.idle_timeout_ms),
    );
    let login_deadline = Duration::from_millis(config.limits.login_deadline_ms);
    #[cfg(feature = "plugins")]
    let plugins = plugin::GatePlugins::load(&config.plugins, broker.identity());
    #[cfg(not(feature = "plugins"))]
    if !config.plugins.enabled.is_empty() {
        warn!("[plugins] enabled lists plugins, but this build has no plugin support");
    }

    let deps = RoutingDeps::new(
        broker,
        connector,
        keys,
        seed_rules,
        sdk_retry_window,
        login_deadline,
        config.zero_fresh_transfer_fields,
    );
    #[cfg(feature = "plugins")]
    let deps = deps.with_plugins(plugins);

    Arc::new(deps)
}

/// Spawns a task per accepted session until `shutdown`.
///
/// Then drains them, runs `before_stop` and stops udp.
async fn serve(
    shared: Arc<GateShared>,
    deps: Arc<RoutingDeps>,
    mut accepted: mpsc::UnboundedReceiver<NewSession>,
    mut udp: JoinHandle<()>,
    stop_udp: CancellationToken,
    shutdown: CancellationToken,
    before_stop: impl Future<Output = ()>,
) -> Result<(), GateError> {
    let mut sessions = JoinSet::new();
    let spawn = |sessions: &mut JoinSet<()>, session: NewSession| {
        let core = SessionCore::new(shared.clone(), session.handle);
        let routing = Routing::new(deps.clone());
        let task = SessionTask::new(core, session.inbox, routing);
        sessions.spawn(task.run(shutdown.clone()));
    };

    loop {
        tokio::select! {
            biased;
            () = shutdown.cancelled() => break,
            ended = &mut udp => {
                let error = ended.expect_err("the udp task runs until `stop_udp`");
                return Err(GateError::UdpTask(error));
            }
            Some(session) = accepted.recv() => spawn(&mut sessions, session),
            Some(ended) = sessions.join_next(), if !sessions.is_empty() => session_ended(ended),
        }
    }

    let deadline = time::Instant::now() + SESSION_DRAIN;
    accepted.close();
    while let Some(session) = accepted.recv().await {
        spawn(&mut sessions, session);
    }

    let drained = timeout_at(deadline, async {
        while let Some(ended) = sessions.join_next().await {
            session_ended(ended);
        }
    })
    .await;
    if drained.is_err() {
        warn!(
            "{} session tasks still running after 5 s, aborted",
            sessions.len()
        );
    }

    if timeout_at(deadline, before_stop).await.is_err() {
        warn!("drain work still running after 5 s, abandoned");
    }

    stop_udp.cancel();
    udp.await.map_err(GateError::UdpTask)
}

/// A panicked session already left the table through its lease.
///
/// Only the log is left to do.
fn session_ended(ended: Result<(), JoinError>) {
    if let Err(error) = ended {
        error!("session task ended abnormally: {error}");
    }
}

#[cfg(test)]
mod tests {
    use open_shen_kcp::Conv;
    use open_shen_types::CloseReason;
    use tokio::sync::oneshot;
    use tokio::time::timeout;

    use open_shen_transport::InProcessBus;

    use super::*;
    use crate::routing::testing::deps;
    use crate::session::DriverCmd;
    use crate::session::testing::shared;

    #[tokio::test(start_paused = true)]
    async fn a_dying_udp_task_ends_run_with_an_error() {
        let (shared, _commands) = shared(LimitsConfig::default());
        let (_sender, accepted) = mpsc::unbounded_channel();
        let udp = tokio::spawn(async { panic!("socket bug") });
        let stop = CancellationToken::new();
        let bus = InProcessBus::new();
        let serving = serve(
            shared,
            deps(&bus).0,
            accepted,
            udp,
            stop,
            CancellationToken::new(),
            std::future::ready(()),
        );
        let result = timeout(Duration::from_secs(60), serving).await;
        assert!(matches!(result, Ok(Err(GateError::UdpTask(_)))));
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_closes_each_session_before_the_udp_task_stops() {
        let (shared, mut commands) = shared(LimitsConfig::default());
        let (sender, accepted) = mpsc::unbounded_channel();
        let (inbox, receiver) = mpsc::channel(8);
        let peer = SocketAddr::from(([127, 0, 0, 1], 5000));
        let table = Arc::new(SessionTable::default());
        let handle = table.insert(Conv::new(5).unwrap(), peer, inbox);
        sender.send(NewSession { handle, inbox: receiver }).unwrap();

        let stop = CancellationToken::new();
        let (seen_sender, seen) = oneshot::channel();
        let udp = tokio::spawn({
            let stop = stop.clone();
            async move {
                stop.cancelled().await;
                let _ = seen_sender.send(commands.try_recv().ok());
            }
        });

        let shutdown = CancellationToken::new();
        let bus = InProcessBus::new();
        let serving = tokio::spawn(serve(
            shared.clone(),
            deps(&bus).0,
            accepted,
            udp,
            stop,
            shutdown.clone(),
            std::future::ready(()),
        ));

        tokio::task::yield_now().await;
        shutdown.cancel();
        serving.await.unwrap().unwrap();

        let Some(DriverCmd::Close { conv, reason }) = seen.await.unwrap() else {
            panic!("the udp task stopped before the session closed");
        };

        assert_eq!((conv.get(), reason), (5, CloseReason::ServerShutdown));
        assert!(table.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_udp_panic_during_the_drain_ends_run_with_an_error() {
        let (shared, _commands) = shared(LimitsConfig::default());
        let (_sender, accepted) = mpsc::unbounded_channel();
        let stop = CancellationToken::new();
        let udp = tokio::spawn({
            let stop = stop.clone();
            async move {
                stop.cancelled().await;
                panic!("socket bug while draining");
            }
        });
        let shutdown = CancellationToken::new();
        shutdown.cancel();
        let bus = InProcessBus::new();
        let result = serve(
            shared,
            deps(&bus).0,
            accepted,
            udp,
            stop,
            shutdown,
            std::future::ready(()),
        )
        .await;
        assert!(matches!(result, Err(GateError::UdpTask(_))));
    }

    #[tokio::test(start_paused = true)]
    async fn the_drain_hook_runs_after_the_sessions_and_before_the_udp_stop() {
        let (shared, _commands) = shared(LimitsConfig::default());
        let (sender, accepted) = mpsc::unbounded_channel();
        let table = Arc::new(SessionTable::default());
        let peer = SocketAddr::from(([127, 0, 0, 1], 5000));
        let (inbox, receiver) = mpsc::channel(8);
        let handle = table.insert(Conv::new(5).unwrap(), peer, inbox);
        sender.send(NewSession { handle, inbox: receiver }).unwrap();

        let (hook_sender, mut hook_ran) = oneshot::channel();
        let hook = {
            let table = table.clone();
            async move {
                let _ = hook_sender.send(table.is_empty());
            }
        };

        let stop = CancellationToken::new();
        let (seen_sender, seen) = oneshot::channel();
        let udp = tokio::spawn({
            let stop = stop.clone();
            async move {
                stop.cancelled().await;
                let _ = seen_sender.send(hook_ran.try_recv());
            }
        });

        let shutdown = CancellationToken::new();
        let bus = InProcessBus::new();
        let deps = deps(&bus).0;
        let serving = tokio::spawn(serve(
            shared,
            deps,
            accepted,
            udp,
            stop,
            shutdown.clone(),
            hook,
        ));

        tokio::task::yield_now().await;
        shutdown.cancel();
        serving.await.unwrap().unwrap();

        assert_eq!(seen.await.unwrap(), Ok(true));
    }
}
