//! The gate to game tunnel: one multiplexed stream per gate and game pair.

mod connection;
mod connector;
mod endpoint;
mod frame;
mod ids;
mod listener;
mod tls;

use std::collections::HashSet;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use bytes::Bytes;
use open_shen_proto::{MessageKind, Packet};
use open_shen_protobuf::DecodeError;
use open_shen_types::UnixMillis;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::address::identity::Identity;
use crate::error::BrokerError;
use crate::proto::{
    TunnelGoAway, TunnelOpenRefusal, TunnelSessionClose, TunnelSessionOpen, TunnelSessionTransfer,
    tunnel_go_away,
};
use crate::tunnel::frame::{Target, WireFrame};
use crate::wire::envelope::TraceId;

pub use connector::{TunnelConnector, TunnelDialConfig};
pub use endpoint::TunnelEndpoint;
pub use frame::{FrameFlags, FrameType, MAX_FRAME};
pub use ids::{ClientSeq, CloseReason, SessionId, SessionKey};
pub use listener::{DEFAULT_MAX_HANDSHAKES, TunnelListenConfig, TunnelListener};
pub use tls::TunnelIdentity;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Gate,
    Game,
}

impl Role {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Gate => "gate",
            Self::Game => "game",
        }
    }

    pub(crate) const fn peer(self) -> Self {
        match self {
            Self::Gate => Self::Game,
            Self::Game => Self::Gate,
        }
    }
}

pub struct Tunnel {
    pub peer: Identity,
    pub tx: TunnelTx,
    pub rx: TunnelRx,
}

/// The receiving half of a tunnel, ending after `TunnelEvent::Lost`.
///
/// Dropping it closes the tunnel.
pub struct TunnelRx(mpsc::Receiver<TunnelEvent>);

impl TunnelRx {
    pub async fn recv(&mut self) -> Option<TunnelEvent> {
        self.0.recv().await
    }
}

#[derive(Clone)]
pub struct TunnelTx {
    inner: Arc<TxInner>,
}

pub(crate) enum Outbound {
    Batch {
        frames: Vec<WireFrame>,
        bytes: usize,
    },
    Close,
}

pub(crate) struct TxInner {
    peer: Identity,
    role: Role,
    queue: mpsc::UnboundedSender<Outbound>,
    queued_bytes: AtomicUsize,
    max_queued_bytes: usize,
    closing: AtomicBool,
    lost: Mutex<Option<LostReason>>,
    /// Sessions the gate opened and neither end has closed yet.
    sessions: Mutex<HashSet<SessionId>>,
    stop: CancellationToken,
}

impl TxInner {
    fn sessions(&self) -> MutexGuard<'_, HashSet<SessionId>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records why the tunnel was lost, the first reason winning.
    ///
    /// Stops the connection task.
    pub(crate) fn lose(&self, reason: LostReason) -> LostReason {
        let mut lost = self.lost.lock().unwrap_or_else(PoisonError::into_inner);
        let reason = *lost.get_or_insert(reason);
        self.stop.cancel();

        reason
    }

    fn is_closed(&self) -> bool {
        self.closing.load(Ordering::Acquire) || self.stop.is_cancelled()
    }

    fn enqueue(&self, frames: Vec<WireFrame>, bytes: usize) -> Result<(), TunnelError> {
        if self.is_closed() {
            return Err(TunnelError::Closed);
        }

        let queued = self.queued_bytes.fetch_add(bytes, Ordering::AcqRel) + bytes;
        if queued > self.max_queued_bytes {
            self.lose(LostReason::Stalled);
            return Err(TunnelError::Stalled);
        }

        self.queue_counted(frames, bytes)
    }

    /// Skips the budget, for the pongs the reader owes the peer.
    pub(crate) fn push(&self, frame: WireFrame) -> Result<(), TunnelError> {
        let bytes = frame.len();
        self.queued_bytes.fetch_add(bytes, Ordering::AcqRel);

        self.queue_counted(vec![frame], bytes)
    }

    fn queue_counted(&self, frames: Vec<WireFrame>, bytes: usize) -> Result<(), TunnelError> {
        let batch = Outbound::Batch { frames, bytes };
        self.queue.send(batch).map_err(|_| TunnelError::Closed)
    }

    fn track_sessions(&self, frames: &[WireFrame]) {
        let mut sessions = self.sessions();
        for frame in frames {
            let Target::One(session) = frame.target else {
                continue;
            };

            match frame.frame_type {
                FrameType::SessionOpen => {
                    sessions.insert(session);
                }
                FrameType::SessionClose | FrameType::SessionTransfer => {
                    sessions.remove(&session);
                }
                _ => {}
            }
        }
    }

    /// The writer calls this once the bytes are on the wire.
    pub(crate) fn written(&self, bytes: usize) {
        self.queued_bytes.fetch_sub(bytes, Ordering::AcqRel);
    }
}

impl TunnelTx {
    pub fn peer(&self) -> &Identity {
        &self.inner.peer
    }

    /// Queues a batch without awaiting.
    ///
    /// Fails with Stalled once the queued bytes pass the budget.
    pub fn send(&self, mut batch: OutboundBatch) -> Result<(), TunnelError> {
        let inner = &self.inner;
        let misdirected = batch
            .frames
            .iter()
            .find(|frame| !frame.frame_type.sent_by(inner.role));
        if let Some(frame) = misdirected {
            return Err(TunnelError::WrongDirection(frame.frame_type));
        }

        if inner.role == Role::Game {
            mark_batch_ends(&mut batch.frames);
        }

        inner.track_sessions(&batch.frames);

        inner.enqueue(batch.frames, batch.bytes)
    }

    pub fn go_away(&self) -> Result<(), TunnelError> {
        let go_away = TunnelGoAway {
            reason: tunnel_go_away::Reason::SHUTDOWN,
            ..TunnelGoAway::default()
        };
        let frame = WireFrame::go_away(&go_away);
        let bytes = frame.len();

        self.inner.enqueue(vec![frame], bytes)
    }

    /// Writes what is already queued, then ends the stream.
    pub fn close(&self) {
        if !self.inner.closing.swap(true, Ordering::AcqRel) {
            let _ = self.inner.queue.send(Outbound::Close);
        }
    }

    pub fn is_closed(&self) -> bool {
        self.inner.is_closed()
    }

    pub(crate) fn lose(&self, reason: LostReason) {
        self.inner.lose(reason);
    }

    pub(crate) fn same_tunnel(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

/// Marks the last `Data` or `DataFanout` frame of each session in the batch.
fn mark_batch_ends(frames: &mut [WireFrame]) {
    let mut seen = HashSet::new();
    for frame in frames.iter_mut().rev() {
        if !matches!(frame.frame_type, FrameType::Data | FrameType::DataFanout) {
            continue;
        }

        let mut last_for_some = false;
        for session in frame.target.sessions() {
            last_for_some |= seen.insert(*session);
        }

        if last_for_some {
            frame.mark_batch_end();
        }
    }
}

/// One client message, already base-encoded.
///
/// `body` is shared between receivers.
#[derive(Clone, Debug)]
pub struct OutFrame {
    pub kind: MessageKind,
    pub client_seq: ClientSeq,
    pub body: Bytes,
    /// The client head's `sent_ms`. Gate to game only, and a fan-out never carries it.
    pub sent_ms: Option<UnixMillis>,
    /// The session's KCP round trip. Gate to game only, and a fan-out never carries it.
    pub rtt_ms: Option<u32>,
}

impl OutFrame {
    pub fn encode(packet: &Packet, client_seq: ClientSeq) -> Self {
        let mut body = Vec::new();
        packet.encode_base(&mut body);

        Self {
            kind: packet.kind(),
            client_seq,
            body: body.into(),
            sent_ms: None,
            rtt_ms: None,
        }
    }

    /// Whether `frames` (one receiver) or `fanout` (two or more) stays within `MAX_FRAME`.
    pub fn fits(&self, receivers: usize) -> bool {
        let sent_ms = self.sent_ms.map_or(0, |_| frame::STAMP_LEN);
        let rtt = self.rtt_ms.map_or(0, |_| frame::RTT_LEN);
        let len = frame::data_frame_len(self.body.len(), receivers, sent_ms + rtt);

        len <= MAX_FRAME as usize
    }
}

#[derive(Default)]
pub struct OutboundBatch {
    frames: Vec<WireFrame>,
    bytes: usize,
}

impl OutboundBatch {
    fn push(&mut self, frame: WireFrame) {
        self.bytes += frame.len();
        self.frames.push(frame);
    }

    pub fn frames(&mut self, session: SessionId, frames: &[OutFrame]) {
        for frame in frames {
            let kind = frame.kind.to_u16();
            let mut data = WireFrame::data(
                session,
                kind,
                frame.client_seq,
                frame.sent_ms,
                frame.body.clone(),
            );

            data.rtt_ms = frame.rtt_ms;
            self.push(data);
        }
    }

    /// Sends nothing for an empty `sessions`.
    ///
    /// Splits past the 65535 targets one frame holds.
    pub fn fanout(&mut self, sessions: &[SessionId], frame: &OutFrame) {
        for targets in sessions.chunks(frame::MAX_FANOUT) {
            let kind = frame.kind.to_u16();
            self.push(WireFrame::fanout(targets.into(), kind, frame.body.clone()));
        }
    }

    pub fn session_open(
        &mut self,
        session: SessionId,
        open: &TunnelSessionOpen,
        trace: Option<TraceId>,
    ) {
        self.push(WireFrame::session_open(session, open, trace));
    }

    pub fn session_close(&mut self, session: SessionId, reason: CloseReason) {
        let close = TunnelSessionClose {
            reason: reason.code(),
            ..TunnelSessionClose::default()
        };
        self.push(WireFrame::session_close(session, &close));
    }

    pub fn session_transfer(&mut self, session: SessionId, transfer: &TunnelSessionTransfer) {
        self.push(WireFrame::session_transfer(session, transfer));
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }
}

#[derive(Debug)]
pub enum TunnelEvent {
    /// A session the gate opened, seen on the game side.
    Opened {
        session: SessionId,
        open: TunnelSessionOpen,
        /// The gate session's trace, from the `TRACE_ID` header flag.
        trace: Option<TraceId>,
    },
    Frame {
        session: SessionId,
        kind: MessageKind,
        client_seq: ClientSeq,
        flags: FrameFlags,
        body: Bytes,
        /// Game side: the client head's `sent_ms`, when the gate had one.
        sent_ms: Option<UnixMillis>,
        /// Game side: the gate's KCP round trip, on the packets it is stamped on.
        rtt_ms: Option<u32>,
    },
    /// A frame fanned out to several sessions, seen on the gate side.
    Fanout {
        sessions: Arc<[SessionId]>,
        kind: MessageKind,
        flags: FrameFlags,
        body: Bytes,
    },
    Closed {
        session: SessionId,
        reason: CloseReason,
    },
    /// A session transfer notice, seen on the gate side.
    Transfer {
        session: SessionId,
        transfer: TunnelSessionTransfer,
    },
    GoAway,
    Lost(LostReason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LostReason {
    PeerClosed, // EOF after GoAway, or a clean close
    Io,         // read or write error, or EOF without GoAway
    PingTimeout,
    Stalled, // outbound byte budget exceeded
    Protocol,
    Replaced, // game side: a newer tunnel from the same gate id
    LocalClose,
}

impl LostReason {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::PeerClosed => "peer_closed",
            Self::Io => "io",
            Self::PingTimeout => "ping_timeout",
            Self::Stalled => "stalled",
            Self::Protocol => "protocol",
            Self::Replaced => "replaced",
            Self::LocalClose => "local_close",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum TunnelError {
    #[error("negotiate: {0}")]
    Negotiate(#[from] BrokerError),
    #[error("game refused the tunnel: {0:?}")]
    Refused(TunnelOpenRefusal),
    #[error("bad endpoint {0:?}")]
    BadEndpoint(String),
    #[error("dial {endpoint}: {source}")]
    Dial {
        endpoint: String,
        #[source]
        source: io::Error,
    },
    #[error("handshake timed out")]
    HandshakeTimeout,
    #[error("tls: {0}")]
    Tls(#[from] rustls::Error),
    #[error("tunnel.open returned no usable certificate fingerprint for a tcp endpoint")]
    BadPin,
    #[error("certificate generation: {0}")]
    Certificate(#[from] rcgen::Error),
    #[error("in backoff until {until:?}")]
    Backoff { until: Instant },
    #[error("game is draining")]
    Draining,
    #[error("tunnel stalled")]
    Stalled,
    #[error("tunnel closed")]
    Closed,
    #[error("{0:?} frame sent from the wrong end")]
    WrongDirection(FrameType),
    #[error("protocol: {0}")]
    Protocol(#[from] ProtocolError),
    #[error("io: {0}")]
    Io(#[from] io::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("frame length {0} out of bounds")]
    Length(u32),
    #[error("unknown frame type {0}")]
    UnknownType(u8),
    #[error("unknown flags {0:#04x}")]
    UnknownFlags(u8),
    #[error("session id 0 on a session frame")]
    ZeroSession,
    #[error("fan-out with no targets")]
    EmptyFanout,
    #[error("session {0:?} opened twice")]
    DuplicateOpen(SessionId),
    #[error("{0:?} frame received from the wrong end")]
    WrongDirection(FrameType),
    #[error("unknown close reason {0}")]
    UnknownCloseReason(u32),
    #[error("control body: {0}")]
    Body(#[from] DecodeError),
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;

    use super::connection::testing::{pair, raw_peer};
    use super::*;

    fn session(value: u32) -> SessionId {
        SessionId::new(value).unwrap()
    }

    fn out(seq: u32) -> OutFrame {
        OutFrame {
            kind: MessageKind::ALL[0],
            client_seq: ClientSeq(seq),
            body: Bytes::from(vec![0; 64]),
            sent_ms: None,
            rtt_ms: None,
        }
    }

    fn batch_ends(batch: &OutboundBatch) -> Vec<bool> {
        let flags = batch.frames.iter().map(|frame| frame.flags.is_batch_end());
        flags.collect()
    }

    #[test]
    fn batch_end_is_set_on_the_last_data_frame_of_each_session() {
        let mut batch = OutboundBatch::default();
        batch.frames(session(1), &[out(1), out(2)]);
        batch.fanout(&[session(1), session(2)], &out(3));
        batch.frames(session(2), &[out(4)]);
        batch.fanout(&[session(2), session(3)], &out(5));
        batch.session_close(session(3), CloseReason::ServerKick);
        mark_batch_ends(&mut batch.frames);
        assert_eq!(batch_ends(&batch), [false, false, true, false, true, false]);
    }

    fn sized(len: usize) -> OutFrame {
        OutFrame {
            kind: MessageKind::ALL[0],
            client_seq: ClientSeq::NONE,
            body: Bytes::from(vec![0; len]),
            sent_ms: None,
            rtt_ms: None,
        }
    }

    /// `frame_len` as the codec writes it: everything after the 4-byte prefix.
    fn frame_lens(batch: &OutboundBatch) -> Vec<usize> {
        batch.frames.iter().map(|frame| frame.len() - 4).collect()
    }

    #[test]
    fn a_body_fits_up_to_the_frame_cap_less_its_header() {
        let largest = sized(MAX_FRAME as usize - 12);
        assert!(largest.fits(1));
        assert!(!sized(MAX_FRAME as usize - 11).fits(1));
        let mut batch = OutboundBatch::default();
        batch.frames(session(1), std::slice::from_ref(&largest));
        assert_eq!(frame_lens(&batch), [MAX_FRAME as usize]);
    }

    #[test]
    fn a_body_with_sent_ms_fits_less_its_eight_bytes() {
        let with_sent_ms = |len| OutFrame { sent_ms: Some(UnixMillis(1)), ..sized(len) };
        let largest = with_sent_ms(MAX_FRAME as usize - 12 - 8);
        assert!(largest.fits(1));
        assert!(!with_sent_ms(largest.body.len() + 1).fits(1));

        let mut batch = OutboundBatch::default();
        batch.frames(session(1), std::slice::from_ref(&largest));
        assert_eq!(frame_lens(&batch), [MAX_FRAME as usize]);
    }

    #[test]
    fn a_body_with_sent_ms_and_rtt_fits_less_their_twelve_bytes() {
        let stamped = |len| OutFrame {
            sent_ms: Some(UnixMillis(1)),
            rtt_ms: Some(87),
            ..sized(len)
        };

        let largest = stamped(MAX_FRAME as usize - 12 - 8 - 4);
        assert!(largest.fits(1));
        assert!(!stamped(largest.body.len() + 1).fits(1));

        let mut batch = OutboundBatch::default();
        batch.frames(session(1), std::slice::from_ref(&largest));
        assert_eq!(frame_lens(&batch), [MAX_FRAME as usize]);
    }

    #[test]
    fn a_fanout_body_fits_less_its_session_list() {
        let three = [session(1), session(2), session(3)];
        let largest = sized(MAX_FRAME as usize - 12 - 2 - 4 * 3);
        assert!(largest.fits(3));
        assert!(!sized(largest.body.len() + 1).fits(3));
        let mut batch = OutboundBatch::default();
        batch.fanout(&three, &largest);
        assert_eq!(frame_lens(&batch), [MAX_FRAME as usize]);

        let most = MAX_FRAME as usize - 12 - 2 - 4 * usize::from(u16::MAX);
        assert!(sized(most).fits(70_000));
        assert!(!sized(most + 1).fits(70_000));
    }

    #[tokio::test(start_paused = true)]
    async fn received_frames_expose_batch_end() {
        let (mut gate, mut game) = pair(1 << 20);
        let mut open = OutboundBatch::default();
        open.session_open(session(1), &TunnelSessionOpen::default(), None);
        gate.tx.send(open).unwrap();
        assert!(matches!(
            game.rx.recv().await,
            Some(TunnelEvent::Opened { .. })
        ));
        let mut batch = OutboundBatch::default();
        batch.frames(session(1), &[out(1), out(2)]);
        game.tx.send(batch).unwrap();
        let mut seen = Vec::new();
        for _ in 0..2 {
            match gate.rx.recv().await {
                Some(TunnelEvent::Frame { flags, .. }) => seen.push(flags.is_batch_end()),
                _ => panic!("expected a Frame event"),
            }
        }

        assert_eq!(seen, [false, true]);
    }

    #[tokio::test(start_paused = true)]
    async fn received_frames_carry_the_gates_sent_ms() {
        let (gate, mut game) = pair(1 << 20);

        let mut batch = OutboundBatch::default();
        batch.session_open(session(1), &TunnelSessionOpen::default(), None);
        let stamped = OutFrame {
            sent_ms: Some(UnixMillis(1_795_046_400_123)),
            ..out(1)
        };

        batch.frames(session(1), &[stamped, out(2)]);
        gate.tx.send(batch).unwrap();
        assert!(matches!(
            game.rx.recv().await,
            Some(TunnelEvent::Opened { .. })
        ));

        let mut seen = Vec::new();
        for _ in 0..2 {
            match game.rx.recv().await {
                Some(TunnelEvent::Frame { sent_ms, flags, .. }) => {
                    assert_eq!(flags, FrameFlags::default());
                    seen.push(sent_ms);
                }
                _ => panic!("expected a Frame event"),
            }
        }

        assert_eq!(seen, [Some(UnixMillis(1_795_046_400_123)), None]);
    }

    #[tokio::test(start_paused = true)]
    async fn received_frames_carry_the_gates_rtt() {
        let (gate, mut game) = pair(1 << 20);

        let mut batch = OutboundBatch::default();
        batch.session_open(session(1), &TunnelSessionOpen::default(), None);
        let stamped = OutFrame { rtt_ms: Some(87), ..out(1) };
        batch.frames(session(1), &[stamped, out(2)]);
        gate.tx.send(batch).unwrap();
        assert!(matches!(
            game.rx.recv().await,
            Some(TunnelEvent::Opened { .. })
        ));

        let mut seen = Vec::new();
        for _ in 0..2 {
            match game.rx.recv().await {
                Some(TunnelEvent::Frame { rtt_ms, flags, .. }) => {
                    assert_eq!(flags, FrameFlags::default());
                    seen.push(rtt_ms);
                }
                _ => panic!("expected a Frame event"),
            }
        }

        assert_eq!(seen, [Some(87), None]);
    }

    #[tokio::test(start_paused = true)]
    async fn received_session_opens_carry_the_gates_trace() {
        let (gate, mut game) = pair(1 << 20);

        let mut batch = OutboundBatch::default();
        let open = TunnelSessionOpen::default();
        batch.session_open(session(1), &open, TraceId::new(0x0A0B_0C0D));
        batch.session_open(session(2), &open, None);
        gate.tx.send(batch).unwrap();

        let mut seen = Vec::new();
        for _ in 0..2 {
            match game.rx.recv().await {
                Some(TunnelEvent::Opened { trace, .. }) => seen.push(trace),
                _ => panic!("expected an Opened event"),
            }
        }

        assert_eq!(seen, [TraceId::new(0x0A0B_0C0D), None]);
    }

    #[tokio::test(start_paused = true)]
    async fn gate_role_cannot_send_session_transfer() {
        let (gate, _game) = pair(1 << 20);
        let mut batch = OutboundBatch::default();
        batch.session_transfer(session(1), &TunnelSessionTransfer::default());
        let sent = gate.tx.send(batch);
        assert!(matches!(
            sent,
            Err(TunnelError::WrongDirection(FrameType::SessionTransfer))
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn game_role_cannot_send_session_open() {
        let (_gate, game) = pair(1 << 20);
        let mut batch = OutboundBatch::default();
        batch.session_open(session(1), &TunnelSessionOpen::default(), None);
        let sent = game.tx.send(batch);
        assert!(matches!(
            sent,
            Err(TunnelError::WrongDirection(FrameType::SessionOpen))
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn send_past_the_byte_budget_fails_with_stalled_and_loses_the_tunnel() {
        let (mut game, _gate) = raw_peer(Role::Game, 64, 1024);
        let batch = || {
            let mut batch = OutboundBatch::default();
            batch.frames(session(1), &(0..8).map(out).collect::<Vec<_>>());

            batch
        };

        game.tx.send(batch()).unwrap();
        assert!(matches!(game.tx.send(batch()), Err(TunnelError::Stalled)));
        assert!(game.tx.is_closed());
        loop {
            match game.rx.recv().await {
                Some(TunnelEvent::Lost(reason)) => break assert_eq!(reason, LostReason::Stalled),
                Some(_) => continue,
                None => panic!("rx ended without Lost"),
            }
        }
    }
}
