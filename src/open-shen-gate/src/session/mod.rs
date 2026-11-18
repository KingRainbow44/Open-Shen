//! One task per client session: frames, keys, version detection, limits and the encoders.

pub(crate) mod cipher;
pub(crate) mod detect;
pub(crate) mod frame;
pub(crate) mod inbound;
pub(crate) mod limits;
pub(crate) mod outbound;

use std::sync::Arc;
use std::time::{Duration, Instant};

use open_shen_crypto::XorPad;
use open_shen_kcp::{CloseCause, Conv};
use open_shen_proto::Packet;
use open_shen_transport::Region;
use open_shen_transport::tunnel::FrameFlags;
use open_shen_types::{ClientSeq, CloseReason};
use tokio::sync::mpsc;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, Span, debug, field, info_span, trace, warn};

use crate::config::LimitsConfig;
use crate::metrics::Peaks;
use crate::session::cipher::Cipher;
use crate::session::inbound::{InboundAction, process_inbound};
use crate::session::limits::RateWindow;
use crate::table::SessionLease;
use crate::throttle::Throttle;

pub(crate) enum SessionInput {
    /// One KCP message, still XORed.
    Client(Vec<u8>),
    /// KCP closed this conv.
    Transport(CloseCause),
    /// Routing's account ban or delete before the session reached a game.
    #[cfg_attr(not(test), expect(dead_code, reason = "routing sends through it"))]
    Kick(CloseReason),
}

#[derive(Debug)]
pub(crate) enum DriverCmd {
    #[cfg_attr(not(test), expect(dead_code, reason = "routing sends through it"))]
    Send {
        conv: Conv,
        message: Vec<u8>,
        flush: Flush,
    },
    Close {
        conv: Conv,
        reason: CloseReason,
    },
    /// Closes once every queued segment is acked, or at `deadline`.
    #[cfg_attr(not(test), expect(dead_code, reason = "routing sends through it"))]
    CloseAfterFlush {
        conv: Conv,
        reason: CloseReason,
        deadline: Instant,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flush {
    Now,
    #[cfg_attr(not(test), expect(dead_code, reason = "routing sends through it"))]
    NextTick,
}

impl Flush {
    /// The last frame of a tunnel batch goes out at once; the 10 ms update sends the rest.
    #[cfg_attr(not(test), expect(dead_code, reason = "routing sends through it"))]
    pub fn after(flags: FrameFlags) -> Self {
        if flags.is_batch_end() {
            Self::Now
        } else {
            Self::NextTick
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum SessionError {
    #[error("udp task is gone")]
    DriverGone,
    #[error("session has no version yet")]
    #[cfg_attr(not(test), expect(dead_code, reason = "routing sends through it"))]
    NoVersion,
}

/// What every session of one gate reads.
pub(crate) struct GateShared {
    pub limits: LimitsConfig,
    pub max_message_bytes: usize,
    pub log_packets: bool,
    pub region: Region,
    pub region_pad: XorPad,
    pub server_public: rsa::PublicKey,
    pub driver: mpsc::Sender<DriverCmd>,
    pub peaks: Peaks,
}

/// One session's own state, shared by the inbound pipeline and the encoders.
pub(crate) struct SessionCore {
    pub shared: Arc<GateShared>,
    pub handle: SessionLease,
    pub cipher: Cipher,
    rate: RateWindow,
    bad_frames: u32,
    /// Written by `Outbound`, sent by `flush_queued` once the handler that wrote it returns.
    queued: Vec<DriverCmd>,
}

impl SessionCore {
    pub fn new(shared: Arc<GateShared>, handle: SessionLease) -> Self {
        let cipher = Cipher::new(shared.region_pad.clone());
        let rate = RateWindow::new(Duration::from_millis(shared.limits.window_ms));
        Self {
            shared,
            handle,
            cipher,
            rate,
            bad_frames: 0,
            queued: Vec::new(),
        }
    }

    /// Sends what `Outbound` queued, in order; a full driver channel blocks only this session.
    pub async fn flush_queued(&mut self) -> Result<(), SessionError> {
        for command in std::mem::take(&mut self.queued) {
            self.shared
                .driver
                .send(command)
                .await
                .map_err(|_| SessionError::DriverGone)?;
        }
        Ok(())
    }
}

/// The per-session loop: client input in KCP order, handled to completion before the next.
pub(crate) struct SessionTask {
    core: SessionCore,
    inbox: mpsc::Receiver<SessionInput>,
}

impl SessionTask {
    pub fn new(core: SessionCore, inbox: mpsc::Receiver<SessionInput>) -> Self {
        Self { core, inbox }
    }

    /// Ends on a close from either side or `shutdown`; dropping the lease leaves the table.
    pub async fn run(mut self, shutdown: CancellationToken) {
        let handle = self.core.handle.clone();
        let span = info_span!(
            "session",
            id = handle.id.get(),
            conv = handle.conv.get(),
            version = field::Empty
        );
        async move {
            let ending = self.serve(&shutdown).await;
            match ending {
                Ending::Close(reason) => {
                    debug!("closing: {reason:?}");
                    let close = DriverCmd::Close {
                        conv: handle.conv,
                        reason,
                    };
                    if self.core.shared.driver.send(close).await.is_err() {
                        debug!("udp task is gone, the close goes with it");
                    }
                }
                Ending::Transport(cause) => debug!("closed by KCP: {cause:?}"),
                Ending::Gone => debug!("closed by KCP with a full inbox"),
                Ending::DriverGone => debug!("udp task is gone"),
            }
        }
        .instrument(span)
        .await;
    }

    async fn serve(&mut self, shutdown: &CancellationToken) -> Ending {
        let token_deadline = Duration::from_millis(self.core.shared.limits.token_deadline_ms);
        let token_deadline = sleep(token_deadline);
        tokio::pin!(token_deadline);
        loop {
            let undetected = self.core.handle.version.get().is_none();
            tokio::select! {
                biased;
                () = shutdown.cancelled() => return Ending::Close(CloseReason::ServerShutdown),
                () = &mut token_deadline, if undetected => {
                    static NO_TOKEN: Throttle = Throttle::new();
                    if let Some(count) = NO_TOKEN.hit() {
                        warn!("no GetPlayerTokenReq before the deadline ({count} so far)");
                    }
                    return Ending::Close(CloseReason::LoginUnfinished);
                }
                input = self.inbox.recv() => match input {
                    Some(SessionInput::Client(message)) => {
                        let closing = self.on_client(message, undetected);
                        if self.core.flush_queued().await.is_err() {
                            return Ending::DriverGone;
                        }
                        if let Some(reason) = closing {
                            return Ending::Close(reason);
                        }
                    }
                    Some(SessionInput::Transport(cause)) => return Ending::Transport(cause),
                    Some(SessionInput::Kick(reason)) => return Ending::Close(reason),
                    None => return Ending::Gone,
                },
                () = self.core.handle.gone.cancelled() => return Ending::Gone,
            }
        }
    }

    fn on_client(&mut self, message: Vec<u8>, undetected: bool) -> Option<CloseReason> {
        for action in process_inbound(&mut self.core, message, Instant::now()) {
            match action {
                InboundAction::Forward(packet, client_seq) => self.hand_off(packet, client_seq),
                InboundAction::Close(reason) => return Some(reason),
                InboundAction::Drop(reason) => trace!("frame dropped: {}", reason.label()),
            }
        }
        if undetected && let Some(version) = self.core.handle.version.get() {
            Span::current().record("version", field::debug(version));
        }
        None
    }

    /// Where routing takes each decoded packet, replying through `Outbound`; nothing does yet.
    fn hand_off(&mut self, packet: Packet, client_seq: ClientSeq) {
        debug!(
            "no routing for {:?} (client seq {}), dropped",
            packet.kind(),
            client_seq.0
        );
    }
}

/// Why a session task stopped; only a `Close` still needs KCP told.
enum Ending {
    Close(CloseReason),
    Transport(CloseCause),
    /// KCP closed the conv but the inbox was too full to carry the cause.
    Gone,
    DriverGone,
}

#[cfg(test)]
mod tests {
    use open_shen_types::CloseReason;

    use open_shen_proto::Version;

    use super::*;
    use crate::session::frame::write_frame;
    use crate::session::testing::{core, core_on, region_pad, shared};
    use crate::table::SessionTable;

    #[tokio::test(start_paused = true)]
    async fn a_session_without_a_token_request_closes_at_the_deadline() {
        let (shared, mut commands) = shared(LimitsConfig::default());
        let table = Arc::new(SessionTable::default());
        let core = core_on(&table, &shared);
        let (id, conv) = (core.handle.id, core.handle.conv);
        let (_inbox, receiver) = mpsc::channel(8);
        let task = tokio::spawn(SessionTask::new(core, receiver).run(CancellationToken::new()));
        tokio::time::advance(Duration::from_millis(29_000)).await;
        assert!(commands.try_recv().is_err());
        task.await.unwrap();
        let Ok(DriverCmd::Close {
            conv: closed,
            reason,
        }) = commands.try_recv()
        else {
            panic!("no close");
        };
        assert_eq!((closed, reason), (conv, CloseReason::LoginUnfinished));
        assert!(table.get(id).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_detected_session_outlives_the_token_deadline() {
        let (shared, mut commands) = shared(LimitsConfig::default());
        let table = Arc::new(SessionTable::default());
        let core = core_on(&table, &shared);
        let id = core.handle.id;
        let (inbox, receiver) = mpsc::channel(8);
        let task = tokio::spawn(SessionTask::new(core, receiver).run(CancellationToken::new()));
        let mut body = Vec::new();
        let request = Packet::GetPlayerTokenReq(Box::default());
        let cmd_id = Version::V72.encode(&request, &mut body).unwrap();
        let mut frame = Vec::new();
        write_frame(cmd_id, &[], &body, &mut frame);
        region_pad().apply(&mut frame);
        inbox.send(SessionInput::Client(frame)).await.unwrap();
        sleep(Duration::from_millis(60_000)).await;
        assert!(!task.is_finished());
        assert!(commands.try_recv().is_err());
        assert_eq!(table.get(id).unwrap().version.get(), Some(&Version::V72));
    }

    #[tokio::test]
    async fn a_kick_closes_the_session_with_its_reason() {
        let (shared, mut commands) = shared(LimitsConfig::default());
        let core = core(&shared);
        let (inbox, receiver) = mpsc::channel(8);
        let task = tokio::spawn(SessionTask::new(core, receiver).run(CancellationToken::new()));
        inbox
            .send(SessionInput::Kick(CloseReason::AccountTypeBlockLogin))
            .await
            .unwrap();
        task.await.unwrap();
        let Ok(DriverCmd::Close { reason, .. }) = commands.try_recv() else {
            panic!("no close");
        };
        assert_eq!(reason, CloseReason::AccountTypeBlockLogin);
    }

    #[tokio::test]
    async fn shutdown_closes_the_session_with_server_shutdown() {
        let (shared, mut commands) = shared(LimitsConfig::default());
        let table = Arc::new(SessionTable::default());
        let core = core_on(&table, &shared);
        let (id, conv) = (core.handle.id, core.handle.conv);
        let (_inbox, receiver) = mpsc::channel(8);
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(SessionTask::new(core, receiver).run(shutdown.clone()));
        shutdown.cancel();
        task.await.unwrap();
        let Ok(DriverCmd::Close {
            conv: closed,
            reason,
        }) = commands.try_recv()
        else {
            panic!("no close");
        };
        assert_eq!((closed, reason), (conv, CloseReason::ServerShutdown));
        assert!(table.get(id).is_none());
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use std::net::SocketAddr;
    use std::path::Path;

    use open_shen_crypto::RsaKeys;
    use open_shen_kcp::Conv;

    use super::*;
    use crate::table::SessionTable;

    pub const KEYS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../resources/keys");
    pub const REGION: &str = "dev";

    pub fn keys() -> RsaKeys {
        RsaKeys::load(Path::new(KEYS_DIR)).expect("the committed keys load")
    }

    pub fn region_pad() -> XorPad {
        XorPad::from_bytes(std::array::from_fn(|index| {
            (index as u8).wrapping_mul(13) ^ 0x5a
        }))
    }

    pub fn shared(limits: LimitsConfig) -> (Arc<GateShared>, mpsc::Receiver<DriverCmd>) {
        let (driver, commands) = mpsc::channel(64);
        let shared = GateShared {
            limits,
            max_message_bytes: 297_840,
            log_packets: true,
            region: Region::new(REGION).unwrap(),
            region_pad: region_pad(),
            server_public: keys().server_public(),
            driver,
            peaks: Peaks::default(),
        };
        (Arc::new(shared), commands)
    }

    pub fn core(shared: &Arc<GateShared>) -> SessionCore {
        core_on(&Arc::new(SessionTable::default()), shared)
    }

    pub fn core_on(table: &Arc<SessionTable>, shared: &Arc<GateShared>) -> SessionCore {
        let peer = SocketAddr::from(([127, 0, 0, 1], 5000));
        let handle = table.insert(Conv::new(77).unwrap(), peer, mpsc::channel(8).0);
        SessionCore::new(shared.clone(), handle)
    }
}
