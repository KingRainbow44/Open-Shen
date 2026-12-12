//! One task per client session: frames, keys, version detection, limits and the encoders.

pub(crate) mod chunk;
pub(crate) mod cipher;
pub(crate) mod cmd_frequency;
pub(crate) mod detect;
pub(crate) mod frame;
pub(crate) mod inbound;
pub(crate) mod limits;
pub(crate) mod outbound;
pub(crate) mod table;

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::{Duration, Instant};

use open_shen_crypto::XorPad;
use open_shen_kcp::{CloseCause, Conv};
use open_shen_proto::Packet;
use open_shen_transport::Region;
use open_shen_transport::tunnel::FrameFlags;
use open_shen_types::{ClientSeq, CloseReason};
use tokio::sync::mpsc;
use tokio::time::{self as time, sleep, sleep_until};
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, Span, debug, field, info_span, trace, warn};

use crate::config::LimitsConfig;
use crate::metrics::Peaks;
use crate::routing::{Routing, TunnelInput, refuse};
use crate::session::cipher::{Cipher, OutboundKey};
use crate::session::cmd_frequency::CmdWindows;
use crate::session::inbound::{ClientHead, InboundAction, process_inbound};
use crate::session::limits::RateWindow;
use crate::session::outbound::Outbound;
use crate::session::table::SessionLease;
use crate::throttle::Throttle;

pub(crate) enum SessionInput {
    /// One KCP message, still XORed.
    Client(Vec<u8>),
    /// KCP closed this conv.
    Transport(CloseCause),
    /// Its game's tunnel traffic, from the router.
    Tunnel(TunnelInput),
    /// Node declared the session's game down.
    Kick(CloseReason),
    /// sdk banned or deleted the session's account.
    AccountKick,
}

#[derive(Debug)]
pub(crate) enum DriverCmd {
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
    CloseAfterFlush {
        conv: Conv,
        reason: CloseReason,
        deadline: Instant,
    },
}

impl DriverCmd {
    pub fn conv(&self) -> Conv {
        match self {
            Self::Send { conv, .. }
            | Self::Close { conv, .. }
            | Self::CloseAfterFlush { conv, .. } => *conv,
        }
    }
}

/// One command channel per udp shard, indexed by the shard that owns the conv.
#[derive(Clone)]
pub(crate) struct Drivers {
    senders: Arc<[mpsc::Sender<DriverCmd>]>,
    shards: NonZeroU32,
}

impl Drivers {
    pub fn new(senders: Vec<mpsc::Sender<DriverCmd>>) -> Self {
        let shards = u32::try_from(senders.len())
            .ok()
            .and_then(NonZeroU32::new)
            .expect("one sender per udp shard, at least one");

        Self { senders: senders.into(), shards }
    }

    pub fn for_conv(&self, conv: Conv) -> &mpsc::Sender<DriverCmd> {
        &self.senders[conv.shard(self.shards) as usize]
    }
}

impl From<mpsc::Sender<DriverCmd>> for Drivers {
    fn from(sender: mpsc::Sender<DriverCmd>) -> Self {
        Self::new(vec![sender])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flush {
    Now,
    NextTick,
}

impl Flush {
    /// The last frame of a tunnel batch goes out at once.
    ///
    /// The 10 ms update sends the rest.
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
    NoVersion,
}

/// What every session of one gate reads.
pub(crate) struct GateShared {
    pub limits: LimitsConfig,
    pub max_inbound_bytes: usize,
    pub max_message_bytes: usize,
    pub log_packets: bool,
    pub region: Region,
    pub region_pad: XorPad,
    pub server_public: rsa::PublicKey,
    pub driver: Drivers,
    pub peaks: Peaks,
}

/// One session's own state, shared by the inbound pipeline and the encoders.
pub(crate) struct SessionCore {
    pub shared: Arc<GateShared>,
    pub handle: SessionLease,
    pub cipher: Cipher,
    rate: RateWindow,
    cmd_rate: CmdWindows,
    bad_frames: u32,
    /// Written by `Outbound`, sent by `flush_queued` once the handler that wrote it returns.
    queued: Vec<DriverCmd>,
    /// The reason of the first `close_after_flush`.
    closing: Option<CloseReason>,
    /// Head seq of the last frame with no request to echo. 0 before the first.
    pushed_seq: u32,
}

impl SessionCore {
    pub fn new(shared: Arc<GateShared>, handle: SessionLease) -> Self {
        let cipher = Cipher::new(shared.region_pad.clone());
        let window = Duration::from_millis(shared.limits.window_ms);
        let rate = RateWindow::new(window, shared.limits.packets_per_window);
        let cmd_rate = CmdWindows::new(&shared.limits);

        Self {
            shared,
            handle,
            cipher,
            rate,
            cmd_rate,
            bad_frames: 0,
            queued: Vec::new(),
            closing: None,
            pushed_seq: 0,
        }
    }

    /// Sends what `Outbound` queued, in order.
    ///
    /// A full driver channel blocks only this session.
    pub async fn flush_queued(&mut self) -> Result<(), SessionError> {
        for command in std::mem::take(&mut self.queued) {
            self.shared
                .driver
                .for_conv(command.conv())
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
    routing: Routing,
}

impl SessionTask {
    pub fn new(core: SessionCore, inbox: mpsc::Receiver<SessionInput>, routing: Routing) -> Self {
        #[cfg(feature = "plugins")]
        routing.raise_opened(&core.handle);

        Self { core, inbox, routing }
    }

    /// Ends on a close from either side or `shutdown`.
    ///
    /// Dropping the lease leaves the table.
    pub async fn run(mut self, shutdown: CancellationToken) {
        let handle = self.core.handle.clone();
        let span = info_span!(
            "session",
            id = handle.id.get(),
            conv = handle.conv.get(),
            trace = self.routing.context().trace.map(field::display),
            version = field::Empty,
            uid = field::Empty
        );

        async move {
            let ending = self.serve(&shutdown).await;
            match ending {
                Ending::Close(reason) => self.close(reason).await,
                Ending::Transport(cause) => debug!("closed by KCP: {cause:?}"),
                Ending::Gone => debug!("closed by KCP with a full inbox"),
                Ending::DriverGone => debug!("udp task is gone"),
            }
            self.on_closed(&ending).await;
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
            let routing_deadline = self.routing.deadline();
            let ending = tokio::select! {
                biased;
                () = shutdown.cancelled() => Some(Ending::Close(CloseReason::ServerShutdown)),
                input = self.inbox.recv() => match input {
                    Some(SessionInput::Client(message)) => {
                        self.on_client(message, undetected).map(Ending::Close)
                    }
                    Some(SessionInput::Tunnel(input)) => {
                        let mut out = Outbound::new(&mut self.core);
                        self.routing.on_tunnel(input, &mut out).map(Ending::Close)
                    }
                    Some(SessionInput::Transport(cause)) => Some(Ending::Transport(cause)),
                    Some(SessionInput::Kick(reason)) => Some(Ending::Close(reason)),
                    Some(SessionInput::AccountKick) => {
                        self.routing.on_account_kick().map(Ending::Close)
                    }
                    None => Some(Ending::Gone),
                },
                step = self.routing.next_step() => {
                    let mut out = Outbound::new(&mut self.core);
                    self.routing.on_step(step, &mut out).map(Ending::Close)
                }
                () = sleep_until(routing_deadline.unwrap_or_else(time::Instant::now)),
                    if routing_deadline.is_some() =>
                {
                    self.routing.on_deadline().map(Ending::Close)
                }
                () = &mut token_deadline, if undetected => {
                    static NO_TOKEN: Throttle = Throttle::new();
                    if let Some(count) = NO_TOKEN.hit() {
                        warn!("no GetPlayerTokenReq before the deadline ({count} so far)");
                    }
                    Some(Ending::Close(CloseReason::LoginUnfinished))
                }
                () = self.core.handle.gone.cancelled() => Some(Ending::Gone),
            };

            if self.core.flush_queued().await.is_err() {
                return Ending::DriverGone;
            }

            if let Some(ending) = ending {
                return ending;
            }
        }
    }

    /// The first close wins: a queued `close_after_flush` keeps its reason and its deadline.
    async fn close(&mut self, reason: CloseReason) {
        if let Some(first) = self.core.closing {
            debug!("already closing with {first:?}, {reason:?} dropped");
            return;
        }

        debug!("closing: {reason:?}");
        let conv = self.core.handle.conv;
        let close = DriverCmd::Close { conv, reason };
        if self
            .core
            .shared
            .driver
            .for_conv(conv)
            .send(close)
            .await
            .is_err()
        {
            debug!("udp task is gone, the close goes with it");
        }
    }

    /// Routing's close work runs before the lease drops, so the game hears of it first.
    async fn on_closed(&mut self, ending: &Ending) {
        let reason = match ending {
            Ending::Close(reason) => *reason,
            Ending::Transport(cause) => refuse::client_close_reason(*cause),
            Ending::Gone => CloseReason::WaitSndMax,
            Ending::DriverGone => CloseReason::ServerShutdown,
        };
        let reason = self.core.closing.unwrap_or(reason);
        self.routing.on_closed(&self.core.handle, reason).await;
    }

    fn on_client(&mut self, message: Vec<u8>, undetected: bool) -> Option<CloseReason> {
        for action in process_inbound(&mut self.core, message, Instant::now()) {
            match action {
                InboundAction::Forward(packet, head) => {
                    if let Some(reason) = self.hand_off(packet, head) {
                        return Some(reason);
                    }
                }
                InboundAction::Reply(packet) => self.reply(&packet),
                InboundAction::Close(reason) => return Some(reason),
                InboundAction::Drop(reason) => trace!("frame dropped: {}", reason.label()),
            }
        }

        if undetected && let Some(&version) = self.core.handle.version.get() {
            Span::current().record("version", field::debug(version));
            #[cfg(feature = "plugins")]
            self.routing
                .raise_version_detected(&self.core.handle, version);
        }

        None
    }

    fn reply(&mut self, packet: &Packet) {
        let mut out = Outbound::new(&mut self.core);
        if let Err(error) = out.send(packet, ClientSeq::NONE, Flush::Now, OutboundKey::Current) {
            debug!("gate reply not sent: {error}");
        }
    }

    fn hand_off(&mut self, packet: Packet, head: ClientHead) -> Option<CloseReason> {
        let mut out = Outbound::new(&mut self.core);
        self.routing.on_client_packet(packet, head, &mut out)
    }
}

/// Why a session task stopped.
///
/// Only a `Close` still needs KCP told.
enum Ending {
    Close(CloseReason),
    Transport(CloseCause),
    /// KCP closed the conv but the inbox was too full to carry the cause.
    Gone,
    DriverGone,
}

#[cfg(test)]
mod tests {
    use open_shen_proto::{CmdId, Version};
    use open_shen_types::{ClientSeq, CloseReason};

    use super::*;
    use crate::routing::testing::idle_routing;
    use crate::session::frame::write_frame;
    use crate::session::table::SessionTable;
    use crate::session::testing::{core, core_on, region_pad, shared};

    fn token_request_frame() -> Vec<u8> {
        let mut body = Vec::new();
        let request = Packet::GetPlayerTokenReq(Box::default());
        let cmd_id = Version::V72.encode(&request, &mut body).unwrap();
        let mut frame = Vec::new();
        write_frame(cmd_id, &[], &body, &mut frame);
        region_pad().apply(&mut frame);
        frame
    }

    /// The empty token request is refused and nothing closes the session yet.
    fn assert_refused_and_open(commands: &mut mpsc::Receiver<DriverCmd>) {
        let mut sends = 0;
        while let Ok(command) = commands.try_recv() {
            match command {
                DriverCmd::Send { .. } => sends += 1,
                close => panic!("{close:?}"),
            }
        }
        assert!(sends > 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_without_a_token_request_closes_at_the_deadline() {
        let (shared, mut commands) = shared(LimitsConfig::default());
        let table = Arc::new(SessionTable::default());
        let core = core_on(&table, &shared);
        let (id, conv) = (core.handle.id, core.handle.conv);
        let (_inbox, receiver) = mpsc::channel(8);
        let task = tokio::spawn(
            SessionTask::new(core, receiver, idle_routing()).run(CancellationToken::new()),
        );
        tokio::time::advance(Duration::from_millis(29_000)).await;
        assert!(commands.try_recv().is_err());
        task.await.unwrap();
        let Ok(DriverCmd::Close { conv: closed, reason }) = commands.try_recv() else {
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
        let task = tokio::spawn(
            SessionTask::new(core, receiver, idle_routing()).run(CancellationToken::new()),
        );
        sleep(Duration::from_millis(10_000)).await;
        inbox
            .send(SessionInput::Client(token_request_frame()))
            .await
            .unwrap();
        sleep(Duration::from_millis(25_000)).await;
        assert!(!task.is_finished());
        assert_refused_and_open(&mut commands);
        assert_eq!(table.get(id).unwrap().version.get(), Some(&Version::V72));

        task.await.unwrap();
        let Ok(DriverCmd::Close { reason, .. }) = commands.try_recv() else {
            panic!("no close at the login deadline");
        };
        assert_eq!(reason, CloseReason::LoginUnfinished);
    }

    #[tokio::test(start_paused = true)]
    async fn a_token_request_ready_with_the_deadline_is_handled_first() {
        let (shared, mut commands) = shared(LimitsConfig::default());
        let table = Arc::new(SessionTable::default());
        let mut core = core_on(&table, &shared);

        let (id, conv) = (core.handle.id, core.handle.conv);
        let filler = || DriverCmd::Send { conv, message: Vec::new(), flush: Flush::Now };
        while shared.driver.for_conv(conv).try_send(filler()).is_ok() {}
        core.queued.push(filler());

        let (inbox, receiver) = mpsc::channel(8);
        let task = tokio::spawn(
            SessionTask::new(core, receiver, idle_routing()).run(CancellationToken::new()),
        );

        inbox.send(SessionInput::Client(vec![0; 4])).await.unwrap();
        tokio::task::yield_now().await;
        inbox
            .send(SessionInput::Client(token_request_frame()))
            .await
            .unwrap();

        tokio::time::advance(Duration::from_millis(30_000)).await;
        while commands.try_recv().is_ok() {}
        for _ in 0..4 {
            tokio::task::yield_now().await;
        }

        assert!(!task.is_finished());
        assert_refused_and_open(&mut commands);
        assert_eq!(table.get(id).unwrap().version.get(), Some(&Version::V72));
    }

    #[tokio::test]
    async fn a_kick_after_a_queued_close_after_flush_keeps_the_first_reason() {
        let (shared, mut commands) = shared(LimitsConfig::default());
        let mut core = core(&shared);
        let deadline = Instant::now() + Duration::from_secs(5);
        Outbound::new(&mut core).close_after_flush(CloseReason::LoginUnfinished, deadline);
        let (inbox, receiver) = mpsc::channel(8);
        let task = tokio::spawn(
            SessionTask::new(core, receiver, idle_routing()).run(CancellationToken::new()),
        );
        inbox
            .send(SessionInput::Kick(CloseReason::ServerKick))
            .await
            .unwrap();
        task.await.unwrap();
        let Ok(DriverCmd::CloseAfterFlush { reason, .. }) = commands.try_recv() else {
            panic!("the queued close after flush never reached the driver");
        };
        assert_eq!(reason, CloseReason::LoginUnfinished);
        assert!(commands.try_recv().is_err());
    }

    #[tokio::test]
    async fn frames_queued_before_shutdown_reach_the_driver_before_the_close() {
        let (shared, mut commands) = shared(LimitsConfig::default());
        let mut core = core(&shared);
        core.handle.version.set(Version::V72).unwrap();
        Outbound::new(&mut core)
            .send_encoded(CmdId(9), &[1], ClientSeq(1), Flush::Now)
            .unwrap();
        let (_inbox, receiver) = mpsc::channel(8);
        let shutdown = CancellationToken::new();
        shutdown.cancel();
        SessionTask::new(core, receiver, idle_routing())
            .run(shutdown)
            .await;
        assert!(matches!(commands.try_recv(), Ok(DriverCmd::Send { .. })));
        let Ok(DriverCmd::Close { reason, .. }) = commands.try_recv() else {
            panic!("no close after the frame");
        };
        assert_eq!(reason, CloseReason::ServerShutdown);
    }

    #[tokio::test]
    async fn a_kick_closes_the_session_with_its_reason() {
        let (shared, mut commands) = shared(LimitsConfig::default());
        let core = core(&shared);
        let (inbox, receiver) = mpsc::channel(8);
        let task = tokio::spawn(
            SessionTask::new(core, receiver, idle_routing()).run(CancellationToken::new()),
        );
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
        let task =
            tokio::spawn(SessionTask::new(core, receiver, idle_routing()).run(shutdown.clone()));
        shutdown.cancel();
        task.await.unwrap();
        let Ok(DriverCmd::Close { conv: closed, reason }) = commands.try_recv() else {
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
    use crate::session::table::SessionTable;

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
            max_inbound_bytes: 300_032,
            max_message_bytes: 297_840,
            log_packets: true,
            region: Region::new(REGION).unwrap(),
            region_pad: region_pad(),
            server_public: keys().server_public(),
            driver: driver.into(),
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
