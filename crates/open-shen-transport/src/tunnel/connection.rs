use std::collections::HashSet;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::BytesMut;
use metrics::{counter, gauge};
use open_shen_proto::MessageKind;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::sync::mpsc;
use tokio::time::{Instant, MissedTickBehavior, interval_at};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::identity::Identity;
use crate::tunnel::frame::{self, Frame};
use crate::tunnel::{
    CloseReason, LostReason, Outbound, ProtocolError, Role, SessionId, Tunnel, TunnelError,
    TunnelEvent, TunnelRx, TunnelTx, TxInner,
};

pub(crate) const DEFAULT_MAX_QUEUED_BYTES: usize = 32 * 1024 * 1024;
const PING_INTERVAL: Duration = Duration::from_secs(5);
const PING_TIMEOUT: Duration = Duration::from_secs(15);
const LIVENESS_CHECK: Duration = Duration::from_secs(1);
const STALL: Duration = Duration::from_secs(3);
/// Stalls forgiven per silence; past it a dead peer is lost however often we stall.
const MAX_FORGIVEN: Duration = PING_TIMEOUT.saturating_mul(2);
const EVENT_CAPACITY: usize = 4096;
const WRITE_CHUNK: usize = 64 * 1024;
/// `Hello` and `HelloOk` are tens of bytes; an unauthenticated dialer gets no 8 MiB buffer.
const HANDSHAKE_MAX_FRAME: u32 = 1024;

pub(crate) struct FrameReader<R> {
    io: R,
    buf: BytesMut,
    role: Role,
    max_frame: u32,
}

impl<R: AsyncRead + Unpin> FrameReader<R> {
    /// Cancel-safe, since a partial frame stays buffered; `None` at EOF between frames.
    pub(crate) async fn next(&mut self) -> Result<Option<Frame>, TunnelError> {
        loop {
            if let Some(frame) = frame::decode(&mut self.buf, self.max_frame)? {
                return Ok(Some(frame));
            }
            let read = self.io.read_buf(&mut self.buf).await?;
            if read == 0 {
                if self.buf.is_empty() {
                    return Ok(None);
                }
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
            }
            let role = self.role.label();
            counter!("tunnel_bytes_received_total", "role" => role).increment(read as u64);
        }
    }
}

/// A stream before `HelloOk`; bytes read ahead of the handshake stay buffered for the tunnel.
pub(crate) struct Handshake<S> {
    reader: FrameReader<ReadHalf<S>>,
    writer: WriteHalf<S>,
}

impl<S: AsyncRead + AsyncWrite + Send + 'static> Handshake<S> {
    pub(crate) fn new(stream: S, role: Role) -> Self {
        let (read, writer) = tokio::io::split(stream);
        let reader = FrameReader {
            io: read,
            buf: BytesMut::with_capacity(WRITE_CHUNK),
            role,
            max_frame: HANDSHAKE_MAX_FRAME,
        };
        Self { reader, writer }
    }

    pub(crate) async fn read(&mut self) -> Result<Option<Frame>, TunnelError> {
        self.reader.next().await
    }

    pub(crate) async fn write(&mut self, frame: &Frame) -> io::Result<()> {
        let mut out = Vec::new();
        frame.to_wire().encode(&mut out);
        self.writer.write_all(&out).await?;
        self.writer.flush().await
    }

    pub(crate) fn into_tunnel(mut self, peer: Identity, max_queued_bytes: usize) -> Tunnel {
        self.reader.max_frame = frame::MAX_FRAME;
        let role = self.reader.role;
        let (queue, outbound) = mpsc::unbounded_channel();
        let (events, rx) = mpsc::channel(EVENT_CAPACITY);
        let inner = Arc::new(TxInner {
            peer: peer.clone(),
            role,
            queue,
            queued_bytes: AtomicUsize::new(0),
            max_queued_bytes,
            closing: AtomicBool::new(false),
            lost: Mutex::new(None),
            sessions: Mutex::new(HashSet::new()),
            stop: CancellationToken::new(),
        });
        tokio::spawn(run(
            self.reader,
            self.writer,
            inner.clone(),
            outbound,
            events,
        ));
        Tunnel {
            peer,
            tx: TunnelTx { inner },
            rx: TunnelRx(rx),
        }
    }
}

fn peer_name(peer: &Identity) -> String {
    format!("{} {}", peer.kind.label(), peer.id.get())
}

async fn run<S: AsyncRead + AsyncWrite>(
    reader: FrameReader<ReadHalf<S>>,
    writer: WriteHalf<S>,
    inner: Arc<TxInner>,
    outbound: mpsc::UnboundedReceiver<Outbound>,
    events: mpsc::Sender<TunnelEvent>,
) {
    let role = inner.role.label();
    gauge!("tunnels_open", "role" => role).increment(1.0);
    info!("tunnel to {} open", peer_name(&inner.peer));
    let reason = tokio::select! {
        reason = read_loop(reader, &inner, &events) => reason,
        reason = write_loop(writer, &inner, outbound) => reason,
        // `lose` already stored the reason that cancelled us.
        () = inner.stop.cancelled() => LostReason::LocalClose,
        // Pings never touch `events`, so an idle tunnel would outlive its dropped `TunnelRx`.
        () = events.closed() => LostReason::LocalClose,
    };
    let reason = inner.lose(reason);
    gauge!("tunnels_open", "role" => role).decrement(1.0);
    counter!("tunnel_lost_total", "role" => role, "reason" => reason.label()).increment(1);
    info!("tunnel to {} lost: {reason:?}", peer_name(&inner.peer));
    let _ = events.send(TunnelEvent::Lost(reason)).await;
}

async fn read_loop<R: AsyncRead + Unpin>(
    mut reader: FrameReader<R>,
    inner: &TxInner,
    events: &mpsc::Sender<TunnelEvent>,
) -> LostReason {
    let mut go_away = false;
    let mut silence = Silence::new(Instant::now());
    let mut check = interval_at(Instant::now() + LIVENESS_CHECK, LIVENESS_CHECK);
    check.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        let read = tokio::select! {
            biased;
            read = reader.next() => read,
            _ = check.tick() => {
                if silence.timed_out(Instant::now()) {
                    return LostReason::PingTimeout;
                }
                continue;
            }
        };
        silence.heard(Instant::now());

        let frame = match read {
            Ok(Some(frame)) => frame,
            Ok(None) if go_away => return LostReason::PeerClosed,
            Ok(None) => return LostReason::Io,
            Err(TunnelError::Protocol(error)) => {
                warn!("tunnel from {}: {error}", peer_name(&inner.peer));
                return LostReason::Protocol;
            }
            Err(error) => {
                debug!("tunnel read from {}: {error}", peer_name(&inner.peer));
                return LostReason::Io;
            }
        };
        go_away |= matches!(frame, Frame::GoAway(_));
        let event = match inner.receive(frame) {
            Ok(Some(event)) => event,
            Ok(None) => continue,
            Err(error) => {
                warn!("tunnel from {}: {error}", peer_name(&inner.peer));
                return LostReason::Protocol;
            }
        };
        if events.send(event).await.is_err() {
            return LostReason::LocalClose;
        }
    }
}

/// The peer's silence, less any stall of this process: the all-in-one's peer stalls with it.
struct Silence {
    heard: Instant,
    checked: Instant,
    forgiven: Duration,
}

impl Silence {
    fn new(now: Instant) -> Self {
        Self {
            heard: now,
            checked: now,
            forgiven: Duration::ZERO,
        }
    }

    fn heard(&mut self, now: Instant) {
        self.heard = now;
        self.forgiven = Duration::ZERO;
    }

    /// Called every `LIVENESS_CHECK`; a check later than `STALL` is our stall, not silence.
    fn timed_out(&mut self, now: Instant) -> bool {
        let gap = now.saturating_duration_since(self.checked);
        self.checked = now;

        let silent = now.saturating_duration_since(self.heard);
        if gap > STALL {
            self.forgiven = (self.forgiven + (gap - LIVENESS_CHECK))
                .min(silent)
                .min(MAX_FORGIVEN);
        }

        silent.saturating_sub(self.forgiven) >= PING_TIMEOUT
    }
}

async fn write_loop<W: AsyncWrite + Unpin>(
    mut writer: W,
    inner: &TxInner,
    mut outbound: mpsc::UnboundedReceiver<Outbound>,
) -> LostReason {
    let mut ping = interval_at(Instant::now() + PING_INTERVAL, PING_INTERVAL);
    ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut nonce = 0u64;
    let mut out = Vec::with_capacity(WRITE_CHUNK);
    loop {
        let mut next = tokio::select! {
            next = outbound.recv() => next,
            _ = ping.tick() => {
                nonce = nonce.wrapping_add(1);
                let frames = vec![Frame::Ping(nonce).to_wire()];
                Some(Outbound::Batch { frames, bytes: 0 })
            }
        };
        let mut written = 0;
        let mut closing = false;
        while let Some(item) = next.take() {
            match item {
                Outbound::Close => closing = true,
                Outbound::Batch { frames, bytes } => {
                    for frame in &frames {
                        frame.encode(&mut out);
                    }
                    written += bytes;
                }
            }
            if closing {
                break;
            }
            if out.len() >= WRITE_CHUNK {
                if let Err(error) = write_out(&mut writer, &mut out, inner.role).await {
                    debug!("tunnel write to {}: {error}", peer_name(&inner.peer));
                    return LostReason::Io;
                }
                inner.written(std::mem::take(&mut written));
            }
            next = outbound.try_recv().ok();
        }
        let flushed = match write_out(&mut writer, &mut out, inner.role).await {
            Ok(()) => writer.flush().await,
            Err(error) => Err(error),
        };
        if let Err(error) = flushed {
            debug!("tunnel write to {}: {error}", peer_name(&inner.peer));
            return LostReason::Io;
        }
        inner.written(written);
        if closing {
            let _ = writer.shutdown().await;
            return LostReason::LocalClose;
        }
    }
}

async fn write_out<W: AsyncWrite + Unpin>(
    writer: &mut W,
    out: &mut Vec<u8>,
    role: Role,
) -> io::Result<()> {
    if out.is_empty() {
        return Ok(());
    }
    writer.write_all(out).await?;
    counter!("tunnel_bytes_sent_total", "role" => role.label()).increment(out.len() as u64);
    out.clear();
    Ok(())
}

fn known_kind(kind: u16, role: Role) -> Option<MessageKind> {
    static UNKNOWN: AtomicU32 = AtomicU32::new(0);
    let known = MessageKind::from_u16(kind);
    if known.is_none() {
        counter!("tunnel_unknown_kind_total", "role" => role.label()).increment(1);
        let count = UNKNOWN.fetch_add(1, Ordering::Relaxed) + 1;
        if count == 1 || count.is_power_of_two() {
            warn!("dropped a tunnel frame of unknown message kind {kind} ({count} so far)");
        }
    }
    known
}

fn debug_unopened(session: SessionId) {
    static UNOPENED: AtomicU32 = AtomicU32::new(0);
    let count = UNOPENED.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        debug!("dropped data for unopened session {session:?} ({count} so far)");
    }
}

impl TxInner {
    /// Turns one received frame into the event the consumer sees, if any.
    fn receive(&self, frame: Frame) -> Result<Option<TunnelEvent>, ProtocolError> {
        let frame_type = frame.frame_type();
        if !frame_type.sent_by(self.role.peer()) {
            return Err(ProtocolError::WrongDirection(frame_type));
        }
        let event = match frame {
            Frame::Hello(_) | Frame::HelloOk(_) | Frame::Pong(_) => None,
            Frame::Ping(nonce) => {
                let _ = self.push(Frame::Pong(nonce).to_wire());
                None
            }
            Frame::Data {
                session,
                kind,
                client_seq,
                flags,
                body,
                sent_ms,
                rtt_ms,
            } => {
                let Some(kind) = known_kind(kind, self.role) else {
                    return Ok(None);
                };
                if !self.sessions().contains(&session) {
                    debug_unopened(session);
                    return Ok(None);
                }
                Some(TunnelEvent::Frame {
                    session,
                    kind,
                    client_seq,
                    flags,
                    body,
                    sent_ms,
                    rtt_ms,
                })
            }
            Frame::DataFanout {
                sessions,
                kind,
                flags,
                body,
            } => {
                let Some(kind) = known_kind(kind, self.role) else {
                    return Ok(None);
                };
                let sessions = self.open_only(sessions);
                (!sessions.is_empty()).then_some(TunnelEvent::Fanout {
                    sessions,
                    kind,
                    flags,
                    body,
                })
            }
            Frame::SessionOpen {
                session,
                open,
                trace,
            } => {
                if !self.sessions().insert(session) {
                    return Err(ProtocolError::DuplicateOpen(session));
                }
                Some(TunnelEvent::Opened {
                    session,
                    open,
                    trace,
                })
            }
            Frame::SessionClose { session, close } => {
                let reason = CloseReason::from_code(close.reason)
                    .ok_or(ProtocolError::UnknownCloseReason(close.reason))?;
                let was_open = self.sessions().remove(&session);
                was_open.then_some(TunnelEvent::Closed { session, reason })
            }
            Frame::SessionTransfer { session, transfer } => {
                let was_open = self.sessions().remove(&session);
                was_open.then_some(TunnelEvent::Transfer { session, transfer })
            }
            Frame::GoAway(_) => Some(TunnelEvent::GoAway),
        };
        Ok(event)
    }

    fn open_only(&self, sessions: Arc<[SessionId]>) -> Arc<[SessionId]> {
        let open = self.sessions();
        let Some(unopened) = sessions.iter().find(|session| !open.contains(session)) else {
            return sessions;
        };
        debug_unopened(*unopened);
        let kept = sessions.iter().filter(|session| open.contains(session));
        kept.copied().collect()
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use tokio::io::DuplexStream;

    use super::*;
    use crate::identity::{Region, Scope, ServerId, ServiceKind};

    pub(crate) fn identity(kind: ServiceKind, id: u32) -> Identity {
        let scope = Scope::Region(Region::new("dev").unwrap());
        Identity::new(scope, kind, ServerId::new(id).unwrap()).unwrap()
    }

    fn peer_of(role: Role) -> Identity {
        match role {
            Role::Gate => identity(ServiceKind::Game, 1),
            Role::Game => identity(ServiceKind::Gate, 2),
        }
    }

    /// A gate tunnel and a game tunnel over one duplex stream.
    pub(crate) fn pair(max_queued_bytes: usize) -> (Tunnel, Tunnel) {
        let (gate_io, game_io) = tokio::io::duplex(256 * 1024);
        let gate =
            Handshake::new(gate_io, Role::Gate).into_tunnel(peer_of(Role::Gate), max_queued_bytes);
        let game =
            Handshake::new(game_io, Role::Game).into_tunnel(peer_of(Role::Game), max_queued_bytes);
        (gate, game)
    }

    /// A tunnel for `role` and the raw stream of its peer, which a test drives frame by frame.
    pub(crate) fn raw_peer(
        role: Role,
        buffer: usize,
        max_queued_bytes: usize,
    ) -> (Tunnel, Handshake<DuplexStream>) {
        let (local, remote) = tokio::io::duplex(buffer);
        let tunnel = Handshake::new(local, role).into_tunnel(peer_of(role), max_queued_bytes);
        (tunnel, Handshake::new(remote, role.peer()))
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use open_shen_proto::MessageKind;

    use super::testing::{pair, raw_peer};
    use super::*;
    use crate::proto::{TunnelSessionOpen, TunnelSessionTransfer};
    use crate::tunnel::frame::FrameFlags;
    use crate::tunnel::{ClientSeq, LostReason, OutFrame, OutboundBatch, SessionId, TunnelEvent};

    fn session(value: u32) -> SessionId {
        SessionId::new(value).unwrap()
    }

    fn known_kind() -> MessageKind {
        MessageKind::ALL[0]
    }

    fn unknown_kind() -> u16 {
        (1..=u16::MAX)
            .find(|value| MessageKind::from_u16(*value).is_none())
            .unwrap()
    }

    fn out(seq: u32) -> OutFrame {
        OutFrame {
            kind: known_kind(),
            client_seq: ClientSeq(seq),
            body: Bytes::from(seq.to_be_bytes().to_vec()),
            sent_ms: None,
            rtt_ms: None,
        }
    }

    fn open(tunnel: &Tunnel, sessions: &[u32]) {
        let mut batch = OutboundBatch::default();
        for id in sessions {
            batch.session_open(session(*id), &TunnelSessionOpen::default(), None);
        }
        tunnel.tx.send(batch).unwrap();
    }

    fn open_frame(id: u32) -> Frame {
        Frame::SessionOpen {
            session: session(id),
            open: TunnelSessionOpen::default(),
            trace: None,
        }
    }

    fn data_frame(id: u32, kind: u16, seq: u32) -> Frame {
        Frame::Data {
            session: session(id),
            kind,
            client_seq: ClientSeq(seq),
            flags: FrameFlags::default(),
            body: Bytes::new(),
            sent_ms: None,
            rtt_ms: None,
        }
    }

    async fn expect_opened(tunnel: &mut Tunnel, id: u32) {
        match tunnel.rx.recv().await {
            Some(TunnelEvent::Opened {
                session: opened, ..
            }) => assert_eq!(opened, session(id)),
            _ => panic!("expected Opened for session {id}"),
        }
    }

    async fn expect_frame(tunnel: &mut Tunnel) -> (SessionId, ClientSeq) {
        match tunnel.rx.recv().await {
            Some(TunnelEvent::Frame {
                session,
                client_seq,
                ..
            }) => (session, client_seq),
            _ => panic!("expected a Frame event"),
        }
    }

    async fn expect_lost(tunnel: &mut Tunnel) -> LostReason {
        loop {
            match tunnel.rx.recv().await {
                Some(TunnelEvent::Lost(reason)) => return reason,
                Some(_) => continue,
                None => panic!("rx ended without Lost"),
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn frames_arrive_in_write_order() {
        let (gate, mut game) = pair(DEFAULT_MAX_QUEUED_BYTES);
        open(&gate, &[1]);
        expect_opened(&mut game, 1).await;
        for start in [0, 10, 20] {
            let frames: Vec<OutFrame> = (start..start + 10).map(out).collect();
            let mut batch = OutboundBatch::default();
            batch.frames(session(1), &frames);
            gate.tx.send(batch).unwrap();
        }
        for seq in 0..30 {
            assert_eq!(expect_frame(&mut game).await, (session(1), ClientSeq(seq)));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn one_batch_is_never_interleaved_with_another() {
        const BATCHES: u32 = 20;
        const PER_BATCH: u32 = 50;
        let (mut gate, mut game) = pair(DEFAULT_MAX_QUEUED_BYTES);
        open(&gate, &[1, 2]);
        expect_opened(&mut game, 1).await;
        expect_opened(&mut game, 2).await;
        let senders = [1, 2].map(|id| {
            let tx = game.tx.clone();
            tokio::spawn(async move {
                for batch_index in 0..BATCHES {
                    let base = batch_index * PER_BATCH;
                    let frames: Vec<OutFrame> = (base..base + PER_BATCH).map(out).collect();
                    let mut batch = OutboundBatch::default();
                    batch.frames(session(id), &frames);
                    tx.send(batch).unwrap();
                    tokio::task::yield_now().await;
                }
            })
        });
        for sender in senders {
            sender.await.unwrap();
        }
        for _ in 0..2 * BATCHES {
            let (first_session, first) = expect_frame(&mut gate).await;
            assert_eq!(first.0 % PER_BATCH, 0);
            for offset in 1..PER_BATCH {
                let next = expect_frame(&mut gate).await;
                assert_eq!(next, (first_session, ClientSeq(first.0 + offset)));
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn silence_for_fifteen_seconds_loses_the_tunnel_with_ping_timeout() {
        let (mut tunnel, _peer) = raw_peer(Role::Game, 256 * 1024, DEFAULT_MAX_QUEUED_BYTES);
        let started = tokio::time::Instant::now();
        assert_eq!(expect_lost(&mut tunnel).await, LostReason::PingTimeout);
        assert!(started.elapsed() >= Duration::from_secs(15));
        assert!(tunnel.tx.is_closed());
    }

    #[tokio::test(start_paused = true)]
    async fn pings_keep_an_idle_tunnel_alive() {
        let (mut gate, mut game) = pair(DEFAULT_MAX_QUEUED_BYTES);
        let idle = Duration::from_secs(60);
        assert!(tokio::time::timeout(idle, gate.rx.recv()).await.is_err());
        assert!(tokio::time::timeout(idle, game.rx.recv()).await.is_err());
        assert!(!gate.tx.is_closed() && !game.tx.is_closed());
    }

    #[tokio::test(start_paused = true)]
    async fn a_stall_of_the_whole_process_past_the_ping_timeout_keeps_both_ends() {
        let (mut gate, mut game) = pair(DEFAULT_MAX_QUEUED_BYTES);
        tokio::time::sleep(Duration::from_secs(1)).await;

        tokio::time::advance(Duration::from_secs(21)).await;

        let idle = Duration::from_secs(60);
        assert!(tokio::time::timeout(idle, gate.rx.recv()).await.is_err());
        assert!(tokio::time::timeout(idle, game.rx.recv()).await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_peer_still_silent_after_a_local_stall_is_lost_with_ping_timeout() {
        let (mut tunnel, _peer) = raw_peer(Role::Game, 256 * 1024, DEFAULT_MAX_QUEUED_BYTES);
        tokio::time::sleep(Duration::from_secs(1)).await;
        tokio::time::advance(Duration::from_secs(21)).await;
        let resumed = tokio::time::Instant::now();

        let lost = tokio::time::timeout(Duration::from_secs(15), expect_lost(&mut tunnel)).await;

        assert_eq!(lost, Ok(LostReason::PingTimeout));
        let waited = resumed.elapsed();
        assert!((Duration::from_secs(12)..=Duration::from_secs(14)).contains(&waited));
    }

    #[tokio::test(start_paused = true)]
    async fn repeated_local_stalls_forgive_at_most_twice_the_ping_timeout() {
        let (mut tunnel, _peer) = raw_peer(Role::Game, 256 * 1024, DEFAULT_MAX_QUEUED_BYTES);
        tokio::time::sleep(Duration::from_secs(1)).await;
        for _ in 0..9 {
            tokio::time::advance(Duration::from_secs(5)).await;
        }

        let lost = tokio::time::timeout(Duration::from_secs(1), expect_lost(&mut tunnel)).await;

        assert_eq!(lost, Ok(LostReason::PingTimeout));
    }

    #[tokio::test(start_paused = true)]
    async fn data_for_an_unopened_session_is_dropped() {
        let (mut game, mut gate) = raw_peer(Role::Game, 256 * 1024, DEFAULT_MAX_QUEUED_BYTES);
        let kind = known_kind().to_u16();
        gate.write(&data_frame(5, kind, 1)).await.unwrap();
        gate.write(&open_frame(6)).await.unwrap();
        gate.write(&data_frame(6, kind, 2)).await.unwrap();
        expect_opened(&mut game, 6).await;
        assert_eq!(expect_frame(&mut game).await, (session(6), ClientSeq(2)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_frame_with_an_unknown_message_kind_is_dropped_and_the_tunnel_stays_open() {
        let (mut game, mut gate) = raw_peer(Role::Game, 256 * 1024, DEFAULT_MAX_QUEUED_BYTES);
        gate.write(&open_frame(1)).await.unwrap();
        gate.write(&data_frame(1, unknown_kind(), 1)).await.unwrap();
        gate.write(&data_frame(1, known_kind().to_u16(), 2))
            .await
            .unwrap();
        expect_opened(&mut game, 1).await;
        assert_eq!(expect_frame(&mut game).await, (session(1), ClientSeq(2)));
        assert!(!game.tx.is_closed());
    }

    #[tokio::test(start_paused = true)]
    async fn second_open_for_one_session_is_a_protocol_error() {
        let (mut game, mut gate) = raw_peer(Role::Game, 256 * 1024, DEFAULT_MAX_QUEUED_BYTES);
        gate.write(&open_frame(1)).await.unwrap();
        gate.write(&open_frame(1)).await.unwrap();
        expect_opened(&mut game, 1).await;
        assert_eq!(expect_lost(&mut game).await, LostReason::Protocol);
    }

    #[tokio::test(start_paused = true)]
    async fn out_of_direction_frame_loses_the_tunnel_with_protocol() {
        let (mut game, mut gate) = raw_peer(Role::Game, 256 * 1024, DEFAULT_MAX_QUEUED_BYTES);
        let transfer = Frame::SessionTransfer {
            session: session(1),
            transfer: TunnelSessionTransfer::default(),
        };
        gate.write(&transfer).await.unwrap();
        assert_eq!(expect_lost(&mut game).await, LostReason::Protocol);
    }

    #[tokio::test(start_paused = true)]
    async fn dropping_every_handle_of_one_end_loses_the_tunnel_at_the_other() {
        let (gate, mut game) = pair(DEFAULT_MAX_QUEUED_BYTES);
        drop(gate);
        let lost = tokio::time::timeout(PING_TIMEOUT, expect_lost(&mut game)).await;
        assert_eq!(
            lost.expect("the dropped end kept the tunnel up"),
            LostReason::Io
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_clean_eof_after_go_away_is_peer_closed() {
        let (mut gate, mut game) = pair(DEFAULT_MAX_QUEUED_BYTES);
        game.tx.go_away().unwrap();
        game.tx.close();
        assert!(matches!(gate.rx.recv().await, Some(TunnelEvent::GoAway)));
        assert_eq!(expect_lost(&mut gate).await, LostReason::PeerClosed);
        assert_eq!(expect_lost(&mut game).await, LostReason::LocalClose);
    }

    #[tokio::test]
    async fn a_handshake_frame_over_the_hello_limit_is_a_protocol_error() {
        let (mut dialer, listener) = tokio::io::duplex(64);
        dialer.write_all(&4096u32.to_be_bytes()).await.unwrap();
        drop(dialer);
        let mut handshake = Handshake::new(listener, Role::Game);
        let error = handshake.read().await.unwrap_err();
        assert!(matches!(
            error,
            TunnelError::Protocol(ProtocolError::Length(4096))
        ));
    }
}
