//! The gate: client KCP sessions, frame keys, version detection and the per-version codecs.

mod config;
mod metrics;
mod proto_ops;
mod session;
mod table;
mod throttle;
mod udp;

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use open_shen_crypto::{CryptoError, Ec2b, RsaKeys};
use open_shen_kcp::KcpServer;
use open_shen_transport::{Broker, Scope};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::task::{JoinError, JoinHandle, JoinSet};
use tokio::time::{self, timeout_at};
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

pub use config::{GateConfig, KcpSection, LimitsConfig, load_config, max_message_bytes};
pub use table::{SessionHandle, SessionTable};

use crate::metrics::Peaks;
use crate::session::{GateShared, SessionCore, SessionTask};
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
}

/// Serves client sessions until `shutdown`, then closes each with `ServerShutdown` within 5 s.
pub async fn run(
    config: GateConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), GateError> {
    let keys = RsaKeys::load(&config.keys_dir)?;
    let Scope::Region(region) = &broker.identity().scope else {
        unreachable!("the bootstrap gives a gate its region's scope");
    };
    let region_pad = Ec2b::for_region(region.as_str()).derive_pad();
    let socket = UdpSocket::bind(config.listen)
        .await
        .map_err(|source| GateError::Bind {
            addr: config.listen,
            source,
        })?;
    let bound = socket.local_addr()?;
    info!(
        "gate listening on {bound}, advertised as {}",
        config.kcp_endpoint(bound)
    );

    let table = Arc::new(SessionTable::default());
    let (driver, commands) = mpsc::channel(DRIVER_CAPACITY);
    let (accepted_sender, accepted) = mpsc::unbounded_channel();
    let kcp = KcpServer::new(
        config.kcp.to_kcp_config(config.max_sessions),
        Instant::now(),
        rand::make_rng(),
    );
    let udp = UdpDriver::new(socket, kcp, table.clone(), commands, accepted_sender);
    let stop_udp = CancellationToken::new();
    let udp = tokio::spawn(udp.run(shutdown.clone(), stop_udp.clone()));
    let shared = Arc::new(GateShared {
        max_message_bytes: max_message_bytes(&config.kcp),
        limits: config.limits,
        log_packets: config.log_packets,
        region: region.clone(),
        region_pad,
        server_public: keys.server_public(),
        driver,
        peaks: Peaks::default(),
    });
    // A thread: a blocked read stalls exit. Run in the background on a tty, SIGTTIN stops the gate.
    std::thread::spawn(|| proto_ops::read_commands(io::stdin().lock()));

    serve(
        shared,
        accepted,
        udp,
        stop_udp,
        shutdown,
        std::future::ready(()),
    )
    .await
}

/// Until `shutdown`, spawns a task per session; then drains them, runs `before_stop`, stops udp.
async fn serve(
    shared: Arc<GateShared>,
    mut accepted: mpsc::UnboundedReceiver<NewSession>,
    mut udp: JoinHandle<()>,
    stop_udp: CancellationToken,
    shutdown: CancellationToken,
    before_stop: impl Future<Output = ()>,
) -> Result<(), GateError> {
    let mut sessions = JoinSet::new();
    let spawn = |sessions: &mut JoinSet<()>, session: NewSession| {
        let core = SessionCore::new(shared.clone(), session.handle);
        sessions.spawn(SessionTask::new(core, session.inbox).run(shutdown.clone()));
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

/// A panicked session already left the table through its lease; only the log is left to do.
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

    use super::*;
    use crate::session::DriverCmd;
    use crate::session::testing::shared;

    #[tokio::test(start_paused = true)]
    async fn a_dying_udp_task_ends_run_with_an_error() {
        let (shared, _commands) = shared(LimitsConfig::default());
        let (_sender, accepted) = mpsc::unbounded_channel();
        let udp = tokio::spawn(async { panic!("socket bug") });
        let stop = CancellationToken::new();
        let serving = serve(
            shared,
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
        sender
            .send(NewSession {
                handle,
                inbox: receiver,
            })
            .unwrap();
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
        let serving = tokio::spawn(serve(
            shared.clone(),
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
        let result = serve(
            shared,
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
        sender
            .send(NewSession {
                handle,
                inbox: receiver,
            })
            .unwrap();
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
        let serving = tokio::spawn(serve(shared, accepted, udp, stop, shutdown.clone(), hook));
        tokio::task::yield_now().await;
        shutdown.cancel();
        serving.await.unwrap().unwrap();
        assert_eq!(seen.await.unwrap(), Ok(true));
    }
}
