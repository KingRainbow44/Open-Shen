mod clock;
pub(crate) mod control;

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use open_shen_types::CloseReason;
use rand::RngExt;
use rand::rngs::StdRng;
use tracing::{debug, debug_span};

use crate::config::KcpConfig;
use crate::error::{KcpError, Rejection};
use crate::frame::handshake::{HANDSHAKE_LEN, Handshake};
use crate::frame::segment::{self, HeaderForm};
use crate::server::control::Control;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Conv(NonZeroU32);

impl Conv {
    pub const fn new(raw: u32) -> Option<Self> {
        match NonZeroU32::new(raw) {
            Some(conv) => Some(Self(conv)),
            None => None,
        }
    }

    pub const fn get(self) -> u32 {
        self.0.get()
    }

    /// Which of `shards` drivers owns this conv.
    pub const fn shard(self, shards: NonZeroU32) -> u32 {
        self.get() % shards.get()
    }
}

/// The convs one of `count` drivers hands out and owns: those whose `shard` is `index`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConvShard {
    index: u32,
    count: NonZeroU32,
}

impl ConvShard {
    pub const SOLE: Self = Self { index: 0, count: NonZeroU32::MIN };

    /// None unless `index < count`.
    pub const fn new(index: u32, count: NonZeroU32) -> Option<Self> {
        if index < count.get() {
            Some(Self { index, count })
        } else {
            None
        }
    }

    pub const fn index(self) -> u32 {
        self.index
    }

    pub const fn count(self) -> NonZeroU32 {
        self.count
    }

    pub const fn owns(self, conv: Conv) -> bool {
        conv.shard(self.count) == self.index
    }

    /// Moves a random word onto this shard.
    ///
    /// None for 0 and for a word past the last full stride below `u32::MAX`.
    fn place(self, random: u32) -> Option<Conv> {
        let stride = random - random % self.count;
        Conv::new(stride.checked_add(self.index)?)
    }
}

/// Never 0 once established: a zero connect token is replaced by a random one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token(u32);

impl Token {
    pub const fn new(raw: u32) -> Option<Self> {
        match raw {
            0 => None,
            _ => Some(Self(raw)),
        }
    }

    pub const fn get(self) -> u32 {
        self.0
    }
}

#[derive(Debug)]
pub struct Transmit {
    pub to: SocketAddr,
    pub payload: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum KcpEvent {
    Connected { conv: Conv, peer: SocketAddr },
    Message { conv: Conv, message: Vec<u8> },
    Closed { conv: Conv, cause: CloseCause },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseCause {
    Peer { code: u32 }, // the client's disconnect frame; `CloseReason::from_code` reads it
    Idle,
    DeadLink, // the peer talks, but left a segment unacked for `idle_timeout`
    WaitSndMax,
    Evicted, // a pending session closed for a new connect, `evict_oldest_pending` on
    Local(CloseReason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accepting {
    Yes,
    No, // while the gate drains
}

#[derive(Clone, Debug)]
pub struct SessionStats {
    pub peer: SocketAddr,
    pub token: Token,
    pub form: Option<HeaderForm>,
    pub wait_snd: usize,
    pub srtt: Duration,
    pub last_input: Instant,
}

pub struct KcpServer {
    config: KcpConfig,
    epoch: Instant,
    rng: StdRng,
    sessions: HashMap<Conv, Session>,
    /// Sessions that have not sent a segment yet, by the address their connect came from.
    pending: HashMap<SocketAddr, Conv>,
    connect_buckets: HashMap<IpAddr, ConnectBucket>,
    events: VecDeque<KcpEvent>,
    transmits: VecDeque<Transmit>,
    accepting: Accepting,
    /// None when the interval overflows `Instant`, which turns the check off.
    next_wait_snd_check: Option<Instant>,
    rejections: [u64; Rejection::ALL.len()],
    retransmits: u64,
}

struct Session {
    control: Control,
    peer: SocketAddr,
    token: Token,
    pending_from: Option<SocketAddr>,
    last_input: Instant,
    linger: Option<Linger>,
}

#[derive(Clone, Copy)]
struct Linger {
    reason: CloseReason,
    deadline: Instant,
}

struct ConnectBucket {
    window_start: Instant,
    count: u32,
}

const CONNECT_WINDOW: Duration = Duration::from_secs(1);

impl KcpServer {
    pub fn new(config: KcpConfig, now: Instant, rng: StdRng) -> Self {
        Self {
            next_wait_snd_check: now.checked_add(config.wait_snd_check_interval),
            config,
            epoch: now,
            rng,
            sessions: HashMap::new(),
            pending: HashMap::new(),
            connect_buckets: HashMap::new(),
            events: VecDeque::new(),
            transmits: VecDeque::new(),
            accepting: Accepting::Yes,
            rejections: [0; Rejection::ALL.len()],
            retransmits: 0,
        }
    }

    pub fn handle_datagram(&mut self, now: Instant, from: SocketAddr, datagram: &[u8]) {
        if let Err(rejection) = self.route(now, from, datagram) {
            let count = &mut self.rejections[rejection as usize];
            *count += 1;
            if *count == 1 || count.is_power_of_two() {
                debug!("dropped a datagram from {from}: {rejection:?} ({count} so far)");
            }
        }
    }

    /// Queues the message.
    ///
    /// Nothing reaches the wire before the next `update` or `flush`.
    pub fn send(&mut self, conv: Conv, message: &[u8]) -> Result<(), KcpError> {
        let session = self
            .sessions
            .get_mut(&conv)
            .ok_or(KcpError::UnknownConv(conv))?;
        session.control.send(message)
    }

    pub fn flush(&mut self, conv: Conv) -> Result<(), KcpError> {
        let session = self
            .sessions
            .get_mut(&conv)
            .ok_or(KcpError::UnknownConv(conv))?;
        session
            .control
            .flush(&mut transmit_to(&mut self.transmits, session.peer));
        self.retransmits += session.control.take_retransmits();

        Ok(())
    }

    pub fn close(&mut self, conv: Conv, reason: CloseReason) {
        self.remove(conv, CloseCause::Local(reason));
    }

    /// Closes once every queued segment is acked or `deadline` passes.
    ///
    /// No `Message` until then.
    pub fn close_after_flush(&mut self, conv: Conv, reason: CloseReason, deadline: Instant) {
        if let Some(session) = self.sessions.get_mut(&conv) {
            session.linger = Some(Linger { reason, deadline });
        }
    }

    pub fn update(&mut self, now: Instant) {
        let check_wait_snd = self.next_wait_snd_check.is_some_and(|at| now >= at);
        if check_wait_snd {
            self.next_wait_snd_check = now.checked_add(self.config.wait_snd_check_interval);
        }

        self.connect_buckets
            .retain(|_, bucket| now - bucket.window_start < CONNECT_WINDOW);

        let now_ms = clock::millis_since(self.epoch, now);
        let mut closing = Vec::new();
        for (&conv, session) in &mut self.sessions {
            let mut out = transmit_to(&mut self.transmits, session.peer);
            session.control.update(now_ms, &mut out);
            self.retransmits += session.control.take_retransmits();
            if let Some(cause) = session.close_cause(now, check_wait_snd, &self.config) {
                closing.push((conv, cause));
            }
        }

        for (conv, cause) in closing {
            self.remove(conv, cause);
        }
    }

    pub fn set_accepting(&mut self, accepting: Accepting) {
        self.accepting = accepting;
    }

    pub fn poll_event(&mut self) -> Option<KcpEvent> {
        self.events.pop_front()
    }

    pub fn poll_transmit(&mut self) -> Option<Transmit> {
        self.transmits.pop_front()
    }

    pub fn stats(&self, conv: Conv) -> Option<SessionStats> {
        let session = self.sessions.get(&conv)?;
        Some(SessionStats {
            peer: session.peer,
            token: session.token,
            form: session.control.form(),
            wait_snd: session.control.wait_snd(),
            srtt: session.control.srtt(),
            last_input: session.last_input,
        })
    }

    pub fn rejections(&self) -> [(Rejection, u64); Rejection::ALL.len()] {
        Rejection::ALL.map(|rejection| (rejection, self.rejections[rejection as usize]))
    }

    /// Every session's resent segments since the server started.
    pub fn retransmits(&self) -> u64 {
        self.retransmits
    }

    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// Would a connect from `from` be dropped for room? A pending peer's retry never is.
    pub fn is_full_for(&self, from: SocketAddr) -> bool {
        let sessions_full = self.sessions.len() >= self.config.max_sessions;
        let pending_full = self
            .config
            .max_pending_sessions
            .is_some_and(|max| self.pending.len() >= max);

        (sessions_full || pending_full)
            && !self.pending.contains_key(&from)
            && self.oldest_evictable_pending().is_none()
    }

    fn route(&mut self, now: Instant, from: SocketAddr, datagram: &[u8]) -> Result<(), Rejection> {
        if let Ok(frame) = datagram.try_into() {
            return match Handshake::decode(frame) {
                Some(Handshake::Connect { token, data }) => {
                    self.connect(now, from, token, data);
                    Ok(())
                }
                Some(Handshake::Disconnect { conv, token, code }) => {
                    self.peer_disconnect(from, conv, token, code);
                    Ok(())
                }
                Some(Handshake::Establish { .. }) | None => Err(Rejection::UnknownHandshake),
            };
        }

        if datagram.len() < HeaderForm::Plain.header_len() {
            return Err(Rejection::TooShort);
        }

        self.input(now, from, datagram)
    }

    /// Unanswered when refused, so a scanner learns nothing.
    fn connect(&mut self, now: Instant, from: SocketAddr, token: u32, data: u32) {
        let sessions_full = self.sessions.len() >= self.config.max_sessions;
        if self.accepting == Accepting::No
            || (sessions_full && self.oldest_evictable_pending().is_none())
            || !self.take_connect_budget(now, from.ip())
        {
            return;
        }

        // The client retries its connect when the establish is lost.
        if let Some(&conv) = self.pending.get(&from) {
            let token = self.sessions[&conv].token;
            self.queue_frame(from, Handshake::Establish { conv, token, data });
            return;
        }

        let pending_full = self
            .config
            .max_pending_sessions
            .is_some_and(|max| self.pending.len() >= max);
        if sessions_full || pending_full {
            let Some(oldest) = self.oldest_evictable_pending() else {
                return;
            };
            self.remove(oldest, CloseCause::Evicted);
        }

        let conv = self.random_conv();
        let token = Token::new(token).unwrap_or_else(|| self.random_token());
        let session = Session {
            control: Control::new(conv.get(), token.get(), &self.config),
            peer: from,
            token,
            pending_from: Some(from),
            last_input: now,
            linger: None,
        };

        self.sessions.insert(conv, session);
        self.pending.insert(from, conv);
        self.queue_frame(from, Handshake::Establish { conv, token, data });
        debug_span!("session", conv = conv.get()).in_scope(|| debug!("connected from {from}"));
        self.events
            .push_back(KcpEvent::Connected { conv, peer: from });
    }

    /// None with `evict_oldest_pending` off.
    ///
    /// A lingering session keeps its own close reason.
    fn oldest_evictable_pending(&self) -> Option<Conv> {
        if !self.config.evict_oldest_pending {
            return None;
        }
        // O(n) in the pending count; a pending session's `last_input` is its connect time.
        let evictable = self
            .pending
            .values()
            .filter(|&conv| self.sessions[conv].linger.is_none());

        evictable
            .min_by_key(|&conv| (self.sessions[conv].last_input, *conv))
            .copied()
    }

    fn take_connect_budget(&mut self, now: Instant, ip: IpAddr) -> bool {
        let bucket = self
            .connect_buckets
            .entry(ip)
            .or_insert(ConnectBucket { window_start: now, count: 0 });
        if now - bucket.window_start >= CONNECT_WINDOW {
            *bucket = ConnectBucket { window_start: now, count: 0 };
        }

        if bucket.count >= self.config.connects_per_second_per_ip {
            return false;
        }

        bucket.count += 1;

        true
    }

    fn random_conv(&mut self) -> Conv {
        loop {
            if let Some(conv) = self.config.conv_shard.place(self.rng.random())
                && !self.sessions.contains_key(&conv)
            {
                return conv;
            }
        }
    }

    fn random_token(&mut self) -> Token {
        loop {
            if let Some(token) = Token::new(self.rng.random()) {
                return token;
            }
        }
    }

    /// Needs the right conv and token.
    ///
    /// The source address only counts with `pin_peer_address`.
    fn peer_disconnect(&mut self, from: SocketAddr, conv: u32, token: u32, code: u32) {
        let Some(conv) = Conv::new(conv) else {
            return;
        };

        let Some(session) = self.sessions.get(&conv) else {
            return;
        };

        if session.token.get() != token || (self.config.pin_peer_address && session.peer != from) {
            return;
        }

        self.remove(conv, CloseCause::Peer { code });
    }

    fn input(&mut self, now: Instant, from: SocketAddr, datagram: &[u8]) -> Result<(), Rejection> {
        let conv = segment::conv_of(datagram)
            .and_then(Conv::new)
            .ok_or(Rejection::UnknownConv)?;
        let session = self.sessions.get_mut(&conv).ok_or(Rejection::UnknownConv)?;
        if self.config.pin_peer_address && session.peer != from {
            return Err(Rejection::PeerMismatch);
        }

        let undecided = session.control.form().is_none();
        session.control.input(datagram)?;
        if let (true, Some(form)) = (undecided, session.control.form()) {
            debug_span!("session", conv = conv.get()).in_scope(|| debug!("form: {form:?}"));
        }

        // The peer address follows the client only once its segments were accepted.
        session.peer = from;
        session.last_input = now;
        if let Some(pending_from) = session.pending_from.take() {
            self.pending.remove(&pending_from);
        }

        let flagged = [
            (
                Rejection::CheckCode,
                session.control.take_check_code_mismatches(),
            ),
            (
                Rejection::OutsideWindow,
                session.control.take_outside_window(),
            ),
            (Rejection::PushTooLong, session.control.take_push_too_long()),
        ];
        for (rejection, segments) in flagged {
            count_segments(&mut self.rejections, rejection, segments, from);
        }

        // Drained before the flush so the acks advertise the freed window.
        while let Some(message) = session.control.recv() {
            if session.linger.is_none() {
                self.events.push_back(KcpEvent::Message { conv, message });
            }
        }

        // Acks leave now, not on the next tick: the 7.x client shows its ping from them.
        let mut out = transmit_to(&mut self.transmits, from);
        session
            .control
            .update(clock::millis_since(self.epoch, now), &mut out);
        session.control.flush(&mut out);
        self.retransmits += session.control.take_retransmits();

        Ok(())
    }

    fn queue_frame(&mut self, to: SocketAddr, frame: Handshake) {
        let payload = frame.encode().to_vec();
        self.transmits.push_back(Transmit { to, payload });
    }

    fn remove(&mut self, conv: Conv, cause: CloseCause) {
        let Some(mut session) = self.sessions.remove(&conv) else {
            return;
        };

        if let Some(pending_from) = session.pending_from {
            self.pending.remove(&pending_from);
        }

        if let Some(reason) = cause.disconnect_reason() {
            session
                .control
                .flush(&mut transmit_to(&mut self.transmits, session.peer));
            let (conv, token, code) = (conv.get(), session.token.get(), reason.code());
            self.queue_frame(session.peer, Handshake::Disconnect { conv, token, code });
        }

        debug_span!("session", conv = conv.get()).in_scope(|| debug!("closed: {cause:?}"));
        self.events.push_back(KcpEvent::Closed { conv, cause });
    }
}

impl Session {
    fn close_cause(
        &mut self,
        now: Instant,
        check_wait_snd: bool,
        config: &KcpConfig,
    ) -> Option<CloseCause> {
        if let Some(linger) = self.linger
            && (self.control.wait_snd() == 0 || now >= linger.deadline)
        {
            return Some(CloseCause::Local(linger.reason));
        }

        if now - self.last_input >= config.idle_timeout {
            return Some(CloseCause::Idle);
        }

        if self.control.unacked_for() >= config.idle_timeout {
            return Some(CloseCause::DeadLink);
        }

        if check_wait_snd && self.control.wait_snd() > config.wait_snd_max {
            return Some(CloseCause::WaitSndMax);
        }

        None
    }
}

impl CloseCause {
    /// The code sent in our disconnect frame.
    ///
    /// None when the client closed first.
    fn disconnect_reason(self) -> Option<CloseReason> {
        match self {
            Self::Peer { .. } => None,
            Self::Idle | Self::DeadLink | Self::Evicted => Some(CloseReason::Timeout),
            Self::WaitSndMax => Some(CloseReason::WaitSndMax),
            Self::Local(reason) => Some(reason),
        }
    }
}

/// Counts flagged segments of an accepted datagram, logging at each power of two.
fn count_segments(
    rejections: &mut [u64; Rejection::ALL.len()],
    rejection: Rejection,
    segments: u64,
    from: SocketAddr,
) {
    let count = &mut rejections[rejection as usize];
    let previous = *count;
    *count += segments;
    if previous.checked_ilog2() != count.checked_ilog2() {
        debug!("flagged a segment from {from}: {rejection:?} ({count} so far)");
    }
}

/// The conv a segment or disconnect frame names, for routing it to the driver that owns it.
///
/// None for a connect, which any driver may take, and for what `handle_datagram` drops unread.
pub fn datagram_conv(datagram: &[u8]) -> Option<Conv> {
    let conv = match <&[u8; HANDSHAKE_LEN]>::try_from(datagram) {
        Ok(frame) => match Handshake::decode(frame)? {
            Handshake::Disconnect { conv, .. } => conv,
            Handshake::Connect { .. } | Handshake::Establish { .. } => return None,
        },
        Err(_) if datagram.len() < HeaderForm::Plain.header_len() => return None,
        Err(_) => segment::conv_of(datagram)?,
    };

    Conv::new(conv)
}

fn transmit_to(transmits: &mut VecDeque<Transmit>, to: SocketAddr) -> impl FnMut(&[u8]) + '_ {
    move |payload| {
        transmits.push_back(Transmit { to, payload: payload.to_vec() });
    }
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;

    use std::net::Ipv4Addr;

    use super::*;
    use crate::frame::handshake::CONNECT_DATA;
    use crate::frame::segment::{Command, SegmentHeader};

    const A: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)), 5000);
    const B: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2)), 6000);
    const C: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 3)), 7000);

    struct Harness {
        server: KcpServer,
        epoch: Instant,
    }

    impl Harness {
        fn new() -> Self {
            Self::with(KcpConfig::default())
        }

        fn with(config: KcpConfig) -> Self {
            let epoch = Instant::now();
            let server = KcpServer::new(config, epoch, StdRng::seed_from_u64(7));

            Self { server, epoch }
        }

        fn at(&self, ms: u64) -> Instant {
            self.epoch + Duration::from_millis(ms)
        }

        fn send_connect(&mut self, ms: u64, from: SocketAddr, token: u32, data: u32) {
            let frame = Handshake::Connect { token, data }.encode();
            self.server.handle_datagram(self.at(ms), from, &frame);
        }

        fn connect(&mut self, from: SocketAddr) -> (Conv, Token) {
            self.send_connect(0, from, 0, CONNECT_DATA);
            let transmit = self.server.poll_transmit().expect("an establish");
            assert_eq!(transmit.to, from);
            match frame(&transmit) {
                Some(Handshake::Establish { conv, token, .. }) => (conv, token),
                other => panic!("expected an establish, got {other:?}"),
            }
        }

        fn connected_client(&mut self, from: SocketAddr) -> (Conv, Control) {
            let (conv, token) = self.connect(from);
            (conv, client(conv.get(), token.get()))
        }

        fn deliver(&mut self, ms: u64, from: SocketAddr, datagrams: &[Vec<u8>]) {
            for datagram in datagrams {
                self.server.handle_datagram(self.at(ms), from, datagram);
            }
        }

        fn update(&mut self, ms: u64) {
            self.server.update(self.at(ms));
        }

        fn events(&mut self) -> Vec<KcpEvent> {
            std::iter::from_fn(|| self.server.poll_event()).collect()
        }

        fn transmits(&mut self) -> Vec<Transmit> {
            std::iter::from_fn(|| self.server.poll_transmit()).collect()
        }

        fn rejected(&self, rejection: Rejection) -> u64 {
            let counts = self.server.rejections();
            counts
                .into_iter()
                .find(|(kind, _)| *kind == rejection)
                .unwrap()
                .1
        }
    }

    fn frame(transmit: &Transmit) -> Option<Handshake> {
        Handshake::decode(transmit.payload.as_slice().try_into().ok()?)
    }

    fn client(conv: u32, token: u32) -> Control {
        let mut client = Control::new(conv, token, &KcpConfig::default());
        client.update(0, &mut |_| {});

        client
    }

    fn flushed(control: &mut Control) -> Vec<Vec<u8>> {
        let mut datagrams = Vec::new();
        control.flush(&mut |datagram| datagrams.push(datagram.to_vec()));

        datagrams
    }

    fn sent(client: &mut Control, message: &[u8]) -> Vec<Vec<u8>> {
        client.send(message).unwrap();
        flushed(client)
    }

    fn segments(transmits: &[Transmit]) -> Vec<Vec<u8>> {
        let segments = transmits
            .iter()
            .filter(|transmit| frame(transmit).is_none());
        segments.map(|transmit| transmit.payload.clone()).collect()
    }

    fn disconnect_code(transmits: &[Transmit]) -> Option<u32> {
        match frame(transmits.last()?)? {
            Handshake::Disconnect { code, .. } => Some(code),
            _ => None,
        }
    }

    fn closed(conv: Conv, cause: CloseCause) -> KcpEvent {
        KcpEvent::Closed { conv, cause }
    }

    #[test]
    fn a_placed_conv_belongs_to_its_shard_and_no_other() {
        let mut rng = StdRng::seed_from_u64(3);
        for count in 1..=8 {
            let count = NonZeroU32::new(count).unwrap();
            for index in 0..count.get() {
                let shard = ConvShard::new(index, count).unwrap();
                for random in [1, u32::MAX, u32::MAX - 1, rng.random(), rng.random()] {
                    let Some(conv) = shard.place(random) else {
                        continue;
                    };
                    assert_eq!(conv.shard(count), index);
                    let owners = (0..count.get())
                        .filter(|&other| ConvShard::new(other, count).unwrap().owns(conv));
                    assert_eq!(owners.collect::<Vec<_>>(), [index]);
                }
            }
        }
    }

    #[test]
    fn a_shard_index_past_its_count_is_refused() {
        let four = NonZeroU32::new(4).unwrap();
        assert!(ConvShard::new(3, four).is_some());
        assert!(ConvShard::new(4, four).is_none());
    }

    #[test]
    fn the_sole_shard_keeps_every_random_conv_as_is() {
        assert_eq!(ConvShard::SOLE.place(0x1234_5678), Conv::new(0x1234_5678));
        assert_eq!(ConvShard::SOLE.place(u32::MAX), Conv::new(u32::MAX));
        assert_eq!(ConvShard::SOLE.place(0), None);
    }

    #[test]
    fn a_sharded_server_hands_out_only_convs_its_shard_owns() {
        let shard = ConvShard::new(2, NonZeroU32::new(5).unwrap()).unwrap();
        let mut harness = Harness::with(KcpConfig { conv_shard: shard, ..KcpConfig::default() });
        for port in 0..40 {
            let peer = SocketAddr::new(A.ip(), 1000 + port);
            let (conv, _) = harness.connect(peer);
            assert!(shard.owns(conv), "conv {} is not shard 2's", conv.get());
        }
    }

    #[test]
    fn datagram_conv_reads_segments_and_disconnects_but_not_connects() {
        let mut harness = Harness::new();
        let (conv, token) = harness.connect(A);
        let mut client = client(conv.get(), token.get());
        for segment in sent(&mut client, b"hello") {
            assert_eq!(datagram_conv(&segment), Some(conv));
        }

        let disconnect = Handshake::Disconnect { conv: conv.get(), token: token.get(), code: 1 };
        assert_eq!(datagram_conv(&disconnect.encode()), Some(conv));
        let connect = Handshake::Connect { token: 0, data: CONNECT_DATA };
        assert_eq!(datagram_conv(&connect.encode()), None);
        assert_eq!(datagram_conv(&[0; 4]), None);
    }

    #[test]
    fn connect_is_answered_with_an_establish_echoing_data() {
        let mut harness = Harness::new();
        harness.send_connect(0, A, 0, 42);
        let transmit = harness.server.poll_transmit().unwrap();
        assert_eq!(transmit.to, A);
        let Some(Handshake::Establish { conv, token, data }) = frame(&transmit) else {
            panic!("not an establish");
        };

        assert_eq!(data, 42);
        assert_ne!(token.get(), 0);
        assert_eq!(harness.events(), [KcpEvent::Connected { conv, peer: A }]);
        assert_eq!(harness.server.len(), 1);
    }

    #[test]
    fn nonzero_connect_token_is_reused() {
        let mut harness = Harness::new();
        harness.send_connect(0, A, 0xabcd, CONNECT_DATA);
        let transmit = harness.server.poll_transmit().unwrap();
        let Some(Handshake::Establish { token, .. }) = frame(&transmit) else {
            panic!("not an establish");
        };

        assert_eq!(token.get(), 0xabcd);
    }

    #[test]
    fn repeated_connect_from_a_pending_peer_gets_the_same_conv() {
        let mut harness = Harness::new();
        let first = harness.connect(A);
        assert_eq!(harness.connect(A), first);
        assert_eq!(harness.events().len(), 1);
        assert_eq!(harness.server.len(), 1);
    }

    #[test]
    fn segment_from_a_new_address_moves_the_session_there() {
        let mut harness = Harness::new();
        let (conv, mut client) = harness.connected_client(A);
        harness.deliver(10, B, &sent(&mut client, b"moved"));
        assert!(harness.transmits().iter().all(|transmit| transmit.to == B));
        assert_eq!(harness.server.stats(conv).unwrap().peer, B);
        let message = KcpEvent::Message { conv, message: b"moved".to_vec() };
        assert_eq!(harness.events()[1..], [message]);
    }

    #[test]
    fn rejected_segment_from_a_new_address_does_not_move_the_session() {
        let mut harness = Harness::new();
        let (conv, token) = harness.connect(A);
        let mut forger = client(conv.get(), token.get() ^ 1);
        harness.deliver(10, B, &sent(&mut forger, b"forged"));
        assert_eq!(harness.rejected(Rejection::TokenMismatch), 1);
        assert_eq!(harness.server.stats(conv).unwrap().peer, A);
        assert!(harness.transmits().is_empty());
    }

    #[test]
    fn pinned_peer_address_rejects_a_segment_from_another_address() {
        let config = KcpConfig { pin_peer_address: true, ..KcpConfig::default() };
        let mut harness = Harness::with(config);
        let (conv, mut client) = harness.connected_client(A);
        harness.deliver(10, B, &sent(&mut client, b"pinned"));
        assert_eq!(harness.rejected(Rejection::PeerMismatch), 1);
        assert_eq!(harness.server.stats(conv).unwrap().peer, A);
        assert_eq!(harness.events().len(), 1);
    }

    #[test]
    fn pinned_peer_address_ignores_a_disconnect_from_another_address() {
        let config = KcpConfig { pin_peer_address: true, ..KcpConfig::default() };
        let mut harness = Harness::with(config);
        let (conv, token) = harness.connect(A);
        let frame = Handshake::Disconnect { conv: conv.get(), token: token.get(), code: 3 };
        harness.deliver(10, B, &[frame.encode().to_vec()]);
        assert_eq!(harness.server.len(), 1);
        harness.deliver(20, A, &[frame.encode().to_vec()]);
        assert_eq!(
            harness.events()[1..],
            [closed(conv, CloseCause::Peer { code: 3 })]
        );
    }

    #[test]
    fn unknown_conv_is_rejected_without_a_reply() {
        let mut harness = Harness::new();
        let mut stranger = client(0x1234, 0x5678);
        harness.deliver(0, A, &sent(&mut stranger, b"hello?"));
        assert_eq!(harness.rejected(Rejection::UnknownConv), 1);
        assert!(harness.transmits().is_empty());
        assert!(harness.events().is_empty());
    }

    #[test]
    fn datagrams_shorter_than_a_segment_are_rejected() {
        let mut harness = Harness::new();
        for length in [0, 19, 21, 27] {
            harness.deliver(0, A, &[vec![0; length]]);
        }

        harness.deliver(0, A, &[vec![0; 20]]);
        assert_eq!(harness.rejected(Rejection::TooShort), 4);
        assert_eq!(harness.rejected(Rejection::UnknownHandshake), 1);
    }

    #[test]
    fn client_disconnect_closes_with_its_code() {
        let mut harness = Harness::new();
        let (conv, token) = harness.connect(A);
        let code = CloseReason::ClientClose.code();
        let frame = Handshake::Disconnect { conv: conv.get(), token: token.get(), code };
        harness.deliver(10, A, &[frame.encode().to_vec()]);
        assert_eq!(
            harness.events()[1..],
            [closed(conv, CloseCause::Peer { code })]
        );
        assert!(harness.server.is_empty());
        assert!(harness.transmits().is_empty());
    }

    #[test]
    fn disconnect_with_a_wrong_token_is_ignored() {
        let mut harness = Harness::new();
        let (conv, token) = harness.connect(A);
        let frame = Handshake::Disconnect { conv: conv.get(), token: token.get() ^ 1, code: 1 };
        harness.deliver(10, A, &[frame.encode().to_vec()]);
        assert_eq!(harness.events().len(), 1);
        assert_eq!(harness.server.len(), 1);
    }

    #[test]
    fn disconnect_from_another_address_closes_the_session() {
        let mut harness = Harness::new();
        let (conv, token) = harness.connect(A);
        let frame = Handshake::Disconnect { conv: conv.get(), token: token.get(), code: 3 };
        harness.deliver(10, B, &[frame.encode().to_vec()]);
        assert_eq!(
            harness.events()[1..],
            [closed(conv, CloseCause::Peer { code: 3 })]
        );
    }

    #[test]
    fn idle_session_closes_after_the_timeout_and_sends_disconnect() {
        let mut harness = Harness::new();
        let (conv, _) = harness.connect(A);
        harness.update(29_990);
        assert_eq!(harness.events().len(), 1);
        harness.update(30_000);
        assert_eq!(harness.events(), [closed(conv, CloseCause::Idle)]);
        let transmits = harness.transmits();
        assert_eq!(transmits.last().unwrap().to, A);
        assert_eq!(
            disconnect_code(&transmits),
            Some(CloseReason::Timeout.code())
        );
    }

    /// Updates every 10 ms up to `until_ms`, returning the segments sent.
    fn run(harness: &mut Harness, from_ms: u64, until_ms: u64) -> Vec<Vec<u8>> {
        for ms in (from_ms..=until_ms).step_by(10) {
            harness.update(ms);
        }

        segments(&harness.transmits())
    }

    /// One message out and its ack back, so the session knows its round trip. Ends at `rtt_ms`.
    fn measure_round_trip(harness: &mut Harness, conv: Conv, client: &mut Control, rtt_ms: u64) {
        harness.server.send(conv, b"ping").unwrap();
        for push in run(harness, 0, 0) {
            client.input(&push).unwrap();
        }
        harness.server.update(harness.at(rtt_ms));
        harness.deliver(rtt_ms, A, &flushed(client));
        harness.transmits();
        harness.events();
        client.recv().unwrap();

        let srtt = harness.server.stats(conv).unwrap().srtt;
        assert_eq!(srtt, Duration::from_millis(rtt_ms));
    }

    #[test]
    fn every_resend_of_an_unacked_segment_counts_as_a_retransmit() {
        let mut harness = Harness::new();
        let (conv, _) = harness.connect(A);
        harness.server.send(conv, b"unacked").unwrap();
        let pushes = run(&mut harness, 10, 2_000);

        assert!(pushes.len() > 2);
        assert_eq!(harness.server.retransmits(), pushes.len() as u64 - 1);
    }

    #[test]
    fn a_client_that_freezes_for_29_seconds_plays_on_at_any_round_trip() {
        for rtt_ms in [3, 50, 200] {
            let mut harness = Harness::new();
            let (conv, mut client) = harness.connected_client(A);
            measure_round_trip(&mut harness, conv, &mut client, rtt_ms);

            harness.server.send(conv, b"unacked").unwrap();
            let missed = run(&mut harness, rtt_ms + 10, rtt_ms + 29_000);
            assert!(harness.events().is_empty(), "closed at {rtt_ms} ms");
            for datagram in &missed {
                client.input(datagram).unwrap();
            }
            harness.deliver(rtt_ms + 29_000, A, &flushed(&mut client));
            run(&mut harness, rtt_ms + 29_010, rtt_ms + 40_000);

            assert_eq!(client.recv(), Some(b"unacked".to_vec()));
            assert!(harness.events().is_empty(), "closed at {rtt_ms} ms");
            assert_eq!(harness.server.stats(conv).unwrap().wait_snd, 0);
        }
    }

    /// 20 transmits and those of the 1 s grace after it, the limit on a silent peer before.
    #[test]
    fn a_full_window_to_a_silent_client_costs_no_more_than_24_transmits_each() {
        let mut harness = Harness::new();
        let (conv, mut client) = harness.connected_client(A);
        measure_round_trip(&mut harness, conv, &mut client, 3);
        let window = usize::from(KcpConfig::default().send_window);
        let message = vec![7; 1100];
        for _ in 0..2 * window {
            harness.server.send(conv, &message).unwrap();
        }

        let datagrams = run(&mut harness, 13, 30_013);

        let bytes: usize = datagrams.iter().map(Vec::len).sum();
        let segment = HeaderForm::Checked.header_len() + message.len();
        assert!(bytes <= 24 * window * segment, "{bytes} bytes");
    }

    #[test]
    fn a_silent_client_is_closed_after_the_idle_timeout_at_any_round_trip() {
        for rtt_ms in [3, 50, 200] {
            let mut harness = Harness::new();
            let (conv, mut client) = harness.connected_client(A);
            measure_round_trip(&mut harness, conv, &mut client, rtt_ms);
            harness.server.send(conv, b"unacked").unwrap();

            run(&mut harness, rtt_ms + 10, rtt_ms + 29_990);
            assert!(harness.events().is_empty(), "closed at {rtt_ms} ms");
            harness.update(rtt_ms + 30_000);

            assert_eq!(harness.events(), [closed(conv, CloseCause::Idle)]);
            assert!(harness.server.is_empty());
        }
    }

    #[test]
    fn a_client_that_talks_but_never_acks_is_closed_after_the_idle_timeout() {
        let mut harness = Harness::new();
        let (conv, mut client) = harness.connected_client(A);
        harness.server.send(conv, b"unacked").unwrap();
        harness.update(10);
        harness.events();

        for ms in (1_000..30_000).step_by(1_000) {
            harness.deliver(ms, A, &sent(&mut client, b"hello"));
            harness.update(ms);
        }
        let talked = harness.events();
        harness.update(30_009);
        let early = harness.events();
        harness.update(30_010);

        assert_eq!(talked.len(), 29);
        assert!(early.is_empty());
        assert_eq!(harness.events(), [closed(conv, CloseCause::DeadLink)]);
        assert_eq!(
            disconnect_code(&harness.transmits()),
            Some(CloseReason::Timeout.code())
        );
    }

    #[test]
    fn ack_for_an_input_segment_is_transmitted_before_handle_datagram_returns() {
        let mut harness = Harness::new();
        let (_, mut client) = harness.connected_client(A);
        client.send(b"ping").unwrap();
        harness.deliver(10, A, &flushed(&mut client));
        let acks = segments(&harness.transmits());
        assert_eq!(acks.len(), 1);
        for ack in &acks {
            client.input(ack).unwrap();
        }

        assert_eq!(client.wait_snd(), 0);
    }

    #[test]
    fn close_after_flush_waits_until_every_segment_is_acked() {
        let mut harness = Harness::new();
        let (conv, mut client) = harness.connected_client(A);
        harness.server.send(conv, b"kicked").unwrap();
        let reason = CloseReason::ServerKick;
        harness
            .server
            .close_after_flush(conv, reason, harness.at(5000));
        harness.update(10);
        let pushes = segments(&harness.transmits());
        assert_eq!(harness.events().len(), 1);
        for push in &pushes {
            client.input(push).unwrap();
        }

        harness.deliver(20, A, &sent(&mut client, b"too late"));
        harness.update(30);
        assert_eq!(harness.events(), [closed(conv, CloseCause::Local(reason))]);
        assert_eq!(disconnect_code(&harness.transmits()), Some(reason.code()));
        assert_eq!(client.recv(), Some(b"kicked".to_vec()));
    }

    #[test]
    fn close_after_flush_closes_at_the_deadline_without_acks() {
        let mut harness = Harness::new();
        let (conv, _) = harness.connect(A);
        harness.server.send(conv, b"kicked").unwrap();
        let reason = CloseReason::ServerKick;
        harness
            .server
            .close_after_flush(conv, reason, harness.at(5000));
        for ms in (10..5000).step_by(10) {
            harness.update(ms);
        }

        assert_eq!(harness.events().len(), 1);
        harness.update(5000);
        assert_eq!(harness.events(), [closed(conv, CloseCause::Local(reason))]);
        assert_eq!(disconnect_code(&harness.transmits()), Some(reason.code()));
    }

    #[test]
    fn wait_snd_over_the_limit_closes_with_wait_snd_max() {
        let config = KcpConfig { wait_snd_max: 3, ..KcpConfig::default() };
        let mut harness = Harness::with(config);
        let (conv, _) = harness.connect(A);
        for _ in 0..4 {
            harness.server.send(conv, b"backlog").unwrap();
        }

        harness.update(990);
        assert_eq!(harness.events().len(), 1);
        harness.update(1000);
        assert_eq!(harness.events(), [closed(conv, CloseCause::WaitSndMax)]);
        let code = CloseReason::WaitSndMax.code();
        assert_eq!(disconnect_code(&harness.transmits()), Some(code));
    }

    #[test]
    fn out_of_range_config_values_do_not_panic() {
        let config = KcpConfig {
            mtu: usize::MAX,
            wait_snd_check_interval: Duration::MAX,
            ..KcpConfig::default()
        };

        let mut harness = Harness::with(config);
        let (conv, _) = harness.connect(A);
        harness.server.send(conv, b"still here").unwrap();
        harness.update(10);
        assert_eq!(segments(&harness.transmits()).len(), 1);
        assert_eq!(harness.server.len(), 1);
    }

    #[test]
    fn close_sends_disconnect_with_the_reason_code() {
        let mut harness = Harness::new();
        let (conv, token) = harness.connect(A);
        harness.server.close(conv, CloseReason::ServerKick);
        let transmits = harness.transmits();
        let disconnect = Handshake::Disconnect { conv: conv.get(), token: token.get(), code: 5 };
        assert_eq!(transmits.last().unwrap().to, A);
        assert_eq!(frame(transmits.last().unwrap()), Some(disconnect));
        let cause = CloseCause::Local(CloseReason::ServerKick);
        assert_eq!(harness.events()[1..], [closed(conv, cause)]);
    }

    #[test]
    fn no_event_follows_close() {
        let mut harness = Harness::new();
        let (conv, mut client) = harness.connected_client(A);
        harness.server.close(conv, CloseReason::ServerShutdown);
        assert_eq!(harness.events().len(), 2);
        harness.deliver(10, A, &sent(&mut client, b"anyone?"));
        harness.update(30_000);
        assert!(harness.events().is_empty());
        assert_eq!(harness.rejected(Rejection::UnknownConv), 1);
        assert_eq!(
            harness.server.send(conv, b"x"),
            Err(KcpError::UnknownConv(conv))
        );
    }

    #[test]
    fn full_table_drops_connects_silently() {
        let config = KcpConfig { max_sessions: 1, ..KcpConfig::default() };
        let mut harness = Harness::with(config);
        harness.connect(A);
        harness.send_connect(0, B, 0, CONNECT_DATA);
        assert!(harness.transmits().is_empty());
        assert_eq!(harness.events().len(), 1);
    }

    #[test]
    fn a_full_table_is_full_for_new_peers_but_not_for_a_pending_ones_retry() {
        let mut harness = pending_capped_at_one();
        assert!(!harness.server.is_full_for(A));
        harness.connect(A);
        assert!(harness.server.is_full_for(B));
        assert!(!harness.server.is_full_for(A));

        let config = KcpConfig { max_sessions: 1, ..KcpConfig::default() };
        let mut harness = Harness::with(config);
        harness.connect(A);
        assert!(harness.server.is_full_for(B));
    }

    #[test]
    fn an_evictable_pending_session_leaves_room() {
        let mut harness = Harness::with(KcpConfig {
            max_pending_sessions: Some(1),
            evict_oldest_pending: true,
            ..KcpConfig::default()
        });
        harness.connect(A);
        assert!(!harness.server.is_full_for(B));
    }

    #[test]
    fn connect_budget_per_ip_drops_the_excess() {
        let config = KcpConfig {
            connects_per_second_per_ip: 2,
            ..KcpConfig::default()
        };

        let mut harness = Harness::with(config);
        for port in 1..=3 {
            harness.send_connect(0, SocketAddr::new(A.ip(), port), 0, CONNECT_DATA);
        }

        harness.send_connect(0, B, 0, CONNECT_DATA);
        assert_eq!(harness.transmits().len(), 3);
        harness.send_connect(1000, SocketAddr::new(A.ip(), 4), 0, CONNECT_DATA);
        assert_eq!(harness.transmits().len(), 1);
    }

    #[test]
    fn not_accepting_drops_connects() {
        let mut harness = Harness::new();
        harness.server.set_accepting(Accepting::No);
        harness.send_connect(0, A, 0, CONNECT_DATA);
        assert!(harness.transmits().is_empty());
        harness.server.set_accepting(Accepting::Yes);
        harness.connect(A);
    }

    #[test]
    fn acks_advertise_the_window_after_the_messages_are_drained() {
        let config = KcpConfig { receive_window: 8, ..KcpConfig::default() };
        let mut harness = Harness::with(config);
        let (_, mut client) = harness.connected_client(A);
        for index in 0..8u8 {
            client.send(&[index; 20]).unwrap();
        }

        harness.deliver(10, A, &flushed(&mut client));

        let mut windows = Vec::new();
        for datagram in segments(&harness.transmits()) {
            let mut rest = datagram.as_slice();
            while !rest.is_empty() {
                let (decoded, tail) = segment::decode(rest, HeaderForm::Checked).unwrap();
                windows.push(decoded.header.wnd);
                rest = tail;
            }
        }

        assert!(windows.len() >= 8, "{windows:?}");
        assert!(windows.iter().all(|wnd| *wnd == 8), "{windows:?}");
    }

    #[test]
    fn messages_of_one_conv_are_emitted_in_order() {
        let mut harness = Harness::new();
        let (conv, mut client) = harness.connected_client(A);
        let messages: Vec<_> = (0..5u8).map(|index| vec![index; 700]).collect();
        for message in &messages {
            client.send(message).unwrap();
        }

        let mut datagrams = flushed(&mut client);
        datagrams.reverse();
        harness.deliver(10, A, &datagrams);
        let expected = messages
            .into_iter()
            .map(|message| KcpEvent::Message { conv, message });
        assert_eq!(harness.events()[1..], expected.collect::<Vec<_>>());
    }

    #[test]
    fn wrong_check_code_drops_the_push_unacked_until_its_resend_arrives() {
        let mut harness = Harness::new();
        let (conv, mut client) = harness.connected_client(A);
        let datagrams = sent(&mut client, b"hello");
        let mut corrupted = datagrams.clone();
        corrupted[0][28] ^= 0xff;
        harness.deliver(10, A, &corrupted);
        assert_eq!(harness.rejected(Rejection::CheckCode), 1);
        assert!(segments(&harness.transmits()).is_empty());
        assert_eq!(harness.events().len(), 1);
        let mut resent = Vec::new();
        client.update(200, &mut |datagram| resent.push(datagram.to_vec()));
        assert_eq!(resent[0][28..], datagrams[0][28..]);
        assert_ne!(resent, datagrams);
        harness.deliver(200, A, &resent);
        let message = KcpEvent::Message { conv, message: b"hello".to_vec() };
        assert_eq!(harness.events(), [message]);
        assert_eq!(segments(&harness.transmits()).len(), 1);
    }

    #[test]
    fn datagram_whose_pushes_all_fail_their_check_still_moves_the_peer_and_refreshes_last_input() {
        let mut harness = Harness::new();
        let (conv, mut client) = harness.connected_client(A);
        let mut corrupted = sent(&mut client, b"hello");
        corrupted[0][28] ^= 0xff;
        harness.deliver(10, B, &corrupted);
        assert_eq!(harness.rejected(Rejection::CheckCode), 1);
        let stats = harness.server.stats(conv).unwrap();
        assert_eq!((stats.peer, stats.last_input), (B, harness.at(10)));
    }

    #[test]
    fn push_outside_the_receive_window_counts_as_outside_window() {
        let mut harness = Harness::new();
        let (conv, token) = harness.connect(A);
        let mut client = client(conv.get(), token.get());
        let header = SegmentHeader {
            conv: conv.get(),
            token: token.get(),
            cmd: Command::Push,
            frg: 0,
            wnd: 256,
            ts: 0,
            sn: 300,
            una: 0,
        };

        let mut datagram = sent(&mut client, b"hello").remove(0);
        header.encode(HeaderForm::Checked, b"far", &mut datagram);
        harness.deliver(10, A, &[datagram]);
        assert_eq!(harness.rejected(Rejection::OutsideWindow), 1);
        let message = KcpEvent::Message { conv, message: b"hello".to_vec() };
        assert_eq!(harness.events()[1..], [message]);
    }

    #[test]
    fn push_longer_than_the_mss_counts_as_push_too_long_with_the_cap_on() {
        let mut harness =
            Harness::with(KcpConfig { cap_push_length: true, ..KcpConfig::default() });
        let (conv, token) = harness.connect(A);
        let mut client = client(conv.get(), token.get());
        let header = SegmentHeader {
            conv: conv.get(),
            token: token.get(),
            cmd: Command::Push,
            frg: 0,
            wnd: 256,
            ts: 0,
            sn: 1,
            una: 0,
        };

        let mut datagram = sent(&mut client, b"hello").remove(0);
        header.encode(HeaderForm::Checked, &[0; 1169], &mut datagram);
        harness.deliver(10, A, &[datagram]);
        assert_eq!(harness.rejected(Rejection::PushTooLong), 1);
        assert_eq!(harness.rejected(Rejection::BadLength), 0);
        let message = KcpEvent::Message { conv, message: b"hello".to_vec() };
        assert_eq!(harness.events()[1..], [message]);
    }

    fn pending_capped_at_one() -> Harness {
        Harness::with(KcpConfig {
            max_pending_sessions: Some(1),
            ..KcpConfig::default()
        })
    }

    #[test]
    fn pending_cap_drops_new_connects_but_answers_a_pending_peer() {
        let mut harness = pending_capped_at_one();
        let first = harness.connect(A);
        harness.send_connect(0, B, 0, CONNECT_DATA);
        assert!(harness.transmits().is_empty());
        assert_eq!(harness.connect(A), first);
        assert_eq!(harness.server.len(), 1);
        assert_eq!(harness.events().len(), 1);
    }

    #[test]
    fn pending_slot_frees_once_the_session_sends_a_segment() {
        let mut harness = pending_capped_at_one();
        let (_, mut client) = harness.connected_client(A);
        harness.send_connect(0, B, 0, CONNECT_DATA);
        assert_eq!(harness.server.len(), 1);
        harness.deliver(10, A, &sent(&mut client, b"here"));
        harness.transmits();
        harness.connect(B);
        assert_eq!(harness.server.len(), 2);
    }

    #[test]
    fn full_pending_table_evicts_the_oldest_pending_session_for_a_new_connect() {
        let mut harness = Harness::with(KcpConfig {
            max_pending_sessions: Some(2),
            evict_oldest_pending: true,
            ..KcpConfig::default()
        });

        harness.send_connect(0, A, 0, CONNECT_DATA);
        harness.send_connect(10, B, 0, CONNECT_DATA);
        harness.transmits();
        harness.events();
        let (oldest, newer) = (harness.server.pending[&A], harness.server.pending[&B]);
        harness.send_connect(20, C, 0, CONNECT_DATA);
        let transmits = harness.transmits();
        assert_eq!(transmits[0].to, A);
        let timeout = CloseReason::Timeout.code();
        assert_eq!(disconnect_code(&transmits[..1]), Some(timeout));
        assert_eq!(transmits[1].to, C);
        let events = harness.events();
        assert_eq!(events[0], closed(oldest, CloseCause::Evicted));
        assert!(matches!(events[1], KcpEvent::Connected { peer: C, .. }));
        assert!(harness.server.stats(newer).is_some());
        assert_eq!(harness.server.len(), 2);
    }

    #[test]
    fn eviction_skips_sessions_that_have_sent_a_segment() {
        let mut harness = Harness::with(KcpConfig {
            max_pending_sessions: Some(1),
            evict_oldest_pending: true,
            ..KcpConfig::default()
        });

        let (active, mut client) = harness.connected_client(A);
        harness.deliver(10, A, &sent(&mut client, b"here"));
        harness.send_connect(20, B, 0, CONNECT_DATA);
        let pending = harness.server.pending[&B];
        harness.send_connect(30, C, 0, CONNECT_DATA);
        harness.transmits();
        let closes: Vec<_> = harness
            .events()
            .into_iter()
            .filter(|event| matches!(event, KcpEvent::Closed { .. }))
            .collect();
        assert_eq!(closes, [closed(pending, CloseCause::Evicted)]);
        assert!(harness.server.stats(active).is_some());
        assert_eq!(harness.server.len(), 2);
    }

    #[test]
    fn eviction_never_lets_a_connect_past_a_zero_pending_cap() {
        let mut harness = Harness::with(KcpConfig {
            max_pending_sessions: Some(0),
            evict_oldest_pending: true,
            ..KcpConfig::default()
        });
        harness.send_connect(0, A, 0, CONNECT_DATA);
        assert!(harness.transmits().is_empty());
        assert!(harness.server.is_empty());
    }

    #[test]
    fn eviction_frees_a_slot_in_a_full_session_table() {
        let mut harness = Harness::with(KcpConfig {
            max_sessions: 3,
            max_pending_sessions: Some(2),
            evict_oldest_pending: true,
            ..KcpConfig::default()
        });

        let (active, mut client) = harness.connected_client(A);
        harness.deliver(10, A, &sent(&mut client, b"here"));
        harness.send_connect(20, B, 0, CONNECT_DATA);
        harness.send_connect(30, C, 0, CONNECT_DATA);
        let (oldest, newer) = (harness.server.pending[&B], harness.server.pending[&C]);
        harness.transmits();
        harness.events();
        let fourth = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 4)), 8000);
        harness.send_connect(40, fourth, 0, CONNECT_DATA);
        let events = harness.events();
        assert_eq!(events[0], closed(oldest, CloseCause::Evicted));
        assert!(matches!(events[1], KcpEvent::Connected { peer, .. } if peer == fourth));
        assert!(harness.server.stats(active).is_some());
        assert!(harness.server.stats(newer).is_some());
        assert_eq!(harness.server.len(), 3);
    }

    #[test]
    fn full_session_table_of_established_sessions_still_drops_connects_with_eviction_on() {
        let mut harness = Harness::with(KcpConfig {
            max_sessions: 1,
            evict_oldest_pending: true,
            ..KcpConfig::default()
        });

        let (active, mut client) = harness.connected_client(A);
        harness.deliver(10, A, &sent(&mut client, b"here"));
        harness.transmits();
        harness.send_connect(20, B, 0, CONNECT_DATA);
        assert!(harness.transmits().is_empty());
        assert!(harness.server.stats(active).is_some());
        assert_eq!(harness.server.len(), 1);
    }

    #[test]
    fn eviction_skips_a_lingering_pending_session() {
        let mut harness = Harness::with(KcpConfig {
            max_pending_sessions: Some(1),
            evict_oldest_pending: true,
            ..KcpConfig::default()
        });

        let (lingering, _) = harness.connect(A);
        let reason = CloseReason::ServerShutdown;
        harness
            .server
            .close_after_flush(lingering, reason, harness.at(5000));
        harness.events();
        harness.send_connect(10, B, 0, CONNECT_DATA);
        assert!(harness.transmits().is_empty());
        assert!(harness.events().is_empty());
        harness.update(20);
        assert_eq!(
            harness.events(),
            [closed(lingering, CloseCause::Local(reason))]
        );
    }
}
