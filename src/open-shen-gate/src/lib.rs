//! The gate: client KCP sessions, frame keys, version detection and the per-version codecs.

mod config;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "routing records the outbound metrics")
)]
mod metrics;
mod proto_ops;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "routing calls the encoders and key switch")
)]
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
use tokio::task::JoinSet;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

pub use config::{GateConfig, KcpSection, LimitsConfig, load_config, max_message_bytes};
pub use table::{SessionHandle, SessionTable};

use crate::metrics::Peaks;
use crate::session::{GateShared, SessionCore, SessionTask};
use crate::udp::UdpDriver;

/// Session tasks wait on it with an awaited send, so a full channel blocks only the sender.
const DRIVER_CAPACITY: usize = 8192;
const SESSION_DRAIN: Duration = Duration::from_secs(5);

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
}

/// Serves client sessions until `shutdown`, then closes them all and waits up to 5 s.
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
    let (accepted_sender, mut accepted) = mpsc::unbounded_channel();
    let kcp = KcpServer::new(
        config.kcp.to_kcp_config(config.max_sessions),
        Instant::now(),
        rand::make_rng(),
    );
    let udp = UdpDriver::new(socket, kcp, table.clone(), commands, accepted_sender);
    let udp = tokio::spawn(udp.run(shutdown.clone()));
    let shared = Arc::new(GateShared {
        max_message_bytes: max_message_bytes(&config.kcp),
        limits: config.limits,
        log_packets: config.log_packets,
        region: region.clone(),
        region_pad,
        server_public: keys.server_public(),
        driver,
        table,
        peaks: Peaks::default(),
    });
    // A thread, not a task: a blocked stdin read would hold up the runtime's exit.
    std::thread::spawn(|| proto_ops::read_commands(io::stdin().lock()));

    let mut sessions = JoinSet::new();
    loop {
        tokio::select! {
            () = shutdown.cancelled() => break,
            Some(session) = accepted.recv() => {
                let core = SessionCore::new(shared.clone(), session.handle);
                sessions.spawn(SessionTask::new(core, session.inbox).run(shutdown.clone()));
            }
            Some(_) = sessions.join_next(), if !sessions.is_empty() => {}
        }
    }
    if let Err(panic) = udp.await {
        error!("udp task ended abnormally: {panic}");
    }
    let drained = timeout(SESSION_DRAIN, async {
        while sessions.join_next().await.is_some() {}
    })
    .await;
    if drained.is_err() {
        warn!(
            "{} session tasks still running after 5 s, aborted",
            sessions.len()
        );
    }
    Ok(())
}
