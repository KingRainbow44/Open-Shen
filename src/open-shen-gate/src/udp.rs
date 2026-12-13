use std::collections::{HashMap, HashSet};
use std::future::{Future, poll_fn};
use std::io;
use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::pin::pin;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use metrics::{counter, gauge};
use open_shen_kcp::{
    Accepting, CloseCause, Conv, ConvShard, HANDSHAKE_LEN, Handshake, KcpEvent, KcpServer,
    Rejection, datagram_conv,
};
use open_shen_types::CloseReason;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TrySendError;
use tokio::time::{self, MissedTickBehavior, interval, sleep_until, timeout_at};
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, warn};

use crate::SESSION_DRAIN;
use crate::metrics::{
    self as gate_metrics, FOREIGN_DROPPED, KCP_REJECTIONS, KCP_RETRANSMITS, SESSION_CLOSES,
    UDP_BUSY,
};
use crate::session::table::{SessionHandle, SessionLease, SessionTable};
use crate::session::{DriverCmd, Flush, SessionInput};
use crate::throttle::Throttle;

/// A full inbox means the session task is stuck.
///
/// The udp task closes it rather than wait.
pub(crate) const INBOX_CAPACITY: usize = 8192;
const UPDATE_INTERVAL: Duration = Duration::from_millis(10);
const REPORT_INTERVAL: Duration = Duration::from_secs(1);
const RECV_BUFFER: usize = 64 * 1024;
const FOREIGN_CAPACITY: usize = 1024;

/// Awaits `fut` and returns when its last poll began: the wait ends there, the work starts.
///
/// A recv that finds data runs inside that poll, so its syscall counts as work.
async fn awaited<F: Future>(fut: F) -> (F::Output, Instant) {
    let mut fut = pin!(fut);
    poll_fn(|cx| {
        let polled = Instant::now();
        fut.as_mut().poll(cx).map(|output| (output, polled))
    })
    .await
}

/// What woke the driver's loop, handled after the select so its time counts as busy.
enum Wake {
    Draining,
    Received(io::Result<(usize, SocketAddr)>),
    Foreign(Foreign),
    Command(DriverCmd),
    Update,
    Report,
}

/// A connect KCP accepted, handed to whoever spawns its session task.
pub(crate) struct NewSession {
    pub handle: SessionLease,
    pub inbox: mpsc::Receiver<SessionInput>,
}

/// A datagram that reached another shard's socket, for the shard that owns its conv.
struct Foreign {
    from: SocketAddr,
    datagram: Vec<u8>,
    /// Shards that found this connect full; 0 for a segment or disconnect.
    full_shards: u32,
}

/// One shard's place among its peers: which convs it owns and how to reach the others.
pub(crate) struct ShardLink {
    shard: ConvShard,
    peers: Arc<[mpsc::Sender<Foreign>]>,
    foreign: mpsc::Receiver<Foreign>,
    /// Each shard's live and pending convs, written by that shard alone.
    live: Arc<[RwLock<HashSet<Conv>>]>,
}

impl ShardLink {
    pub fn shard(&self) -> ConvShard {
        self.shard
    }

    /// A conv the owner doesn't hold is a spoof, dropped here before it costs a copy.
    fn forward(&self, conv: Conv, from: SocketAddr, datagram: &[u8]) {
        let owner = conv.shard(self.shard.count()) as usize;
        let live = self.live[owner]
            .read()
            .expect("live conv lock is never poisoned");
        if !live.contains(&conv) {
            counter!(FOREIGN_DROPPED, "reason" => "unknown_conv").increment(1);
            return;
        }
        drop(live);

        let foreign = Foreign { from, datagram: datagram.to_vec(), full_shards: 0 };
        self.send(owner, foreign);
    }

    /// Hands a connect this shard has no room for to the next shard round.
    fn pass_connect(&self, from: SocketAddr, datagram: &[u8], full_shards: u32) {
        let next = (self.shard.index() + 1) % self.shard.count();
        let foreign = Foreign { from, datagram: datagram.to_vec(), full_shards };
        self.send(next as usize, foreign);
    }

    /// Dropped when the shard is behind or stopped: KCP resends it, the client retries a connect.
    fn send(&self, shard: usize, foreign: Foreign) {
        let (reason, state) = match self.peers[shard].try_send(foreign) {
            Ok(()) => return,
            Err(TrySendError::Full(_)) => ("behind", "is behind"),
            Err(TrySendError::Closed(_)) => ("stopped", "has stopped"),
        };

        counter!(FOREIGN_DROPPED, "reason" => reason).increment(1);
        static DROPPED: Throttle = Throttle::new();
        if let Some(count) = DROPPED.hit() {
            debug!("datagram for udp shard {shard} dropped, it {state} ({count} so far)");
        }
    }

    fn set_live(&self, conv: Conv, live: bool) {
        let mut convs = self.live[self.shard.index() as usize]
            .write()
            .expect("live conv lock is never poisoned");
        if live {
            convs.insert(conv);
        } else {
            convs.remove(&conv);
        }
    }
}

/// One link per shard, each able to forward to every other.
pub(crate) fn shard_links(count: NonZeroU32) -> Vec<ShardLink> {
    let (peers, inboxes): (Vec<_>, Vec<_>) = (0..count.get())
        .map(|_| mpsc::channel(FOREIGN_CAPACITY))
        .unzip();
    let peers: Arc<[_]> = peers.into();
    let live: Arc<[_]> = (0..count.get()).map(|_| RwLock::default()).collect();

    let mut links = Vec::with_capacity(inboxes.len());
    for (index, foreign) in (0..count.get()).zip(inboxes) {
        let shard = ConvShard::new(index, count).expect("every index is below the count");
        let (peers, live) = (peers.clone(), live.clone());
        links.push(ShardLink { shard, peers, foreign, live });
    }

    links
}

fn is_connect(datagram: &[u8]) -> bool {
    let Ok(frame) = <&[u8; HANDSHAKE_LEN]>::try_from(datagram) else {
        return false;
    };

    matches!(Handshake::decode(frame), Some(Handshake::Connect { .. }))
}

/// `count` sockets on one address, Linux spreading clients over them by their address and port.
///
/// A port anything holds is refused; a process of our user can still join the group after.
#[cfg(target_os = "linux")]
pub(crate) fn bind_shards(listen: SocketAddr, count: NonZeroU32) -> io::Result<Vec<UdpSocket>> {
    let bound = std::net::UdpSocket::bind(listen)?.local_addr()?;

    (0..count.get()).map(|_| bind_reuse_port(bound)).collect()
}

#[cfg(target_os = "linux")]
fn bind_reuse_port(address: SocketAddr) -> io::Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};

    let socket = Socket::new(
        Domain::for_address(address),
        Type::DGRAM,
        Some(Protocol::UDP),
    )?;
    socket.set_reuse_port(true)?;
    socket.set_nonblocking(true)?;
    socket.bind(&address.into())?;

    UdpSocket::from_std(socket.into())
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn bind_shards(_listen: SocketAddr, _count: NonZeroU32) -> io::Result<Vec<UdpSocket>> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Owns the socket and the `KcpServer`.
///
/// Never awaits anything but the socket and its channels.
pub(crate) struct UdpDriver {
    socket: UdpSocket,
    kcp: KcpServer,
    table: Arc<SessionTable>,
    convs: HashMap<Conv, Arc<SessionHandle>>,
    commands: mpsc::Receiver<DriverCmd>,
    accepted: mpsc::UnboundedSender<NewSession>,
    link: ShardLink,
    /// What `report` last added to the counters, which every shard adds to.
    reported: [u64; Rejection::ALL.len()],
    reported_retransmits: u64,
    /// Time spent handling since the last report, against the time waited.
    busy: Duration,
    reported_at: Instant,
}

impl UdpDriver {
    /// `kcp` must hand out convs of `link`'s shard.
    pub fn new(
        socket: UdpSocket,
        kcp: KcpServer,
        table: Arc<SessionTable>,
        commands: mpsc::Receiver<DriverCmd>,
        accepted: mpsc::UnboundedSender<NewSession>,
        link: ShardLink,
    ) -> Self {
        Self {
            socket,
            kcp,
            table,
            convs: HashMap::new(),
            commands,
            accepted,
            link,
            reported: [0; Rejection::ALL.len()],
            reported_retransmits: 0,
            busy: Duration::ZERO,
            reported_at: Instant::now(),
        }
    }

    /// On `draining`, refuses connects.
    ///
    /// On `stop`, runs out the drain, then closes the rest.
    pub async fn run(mut self, draining: CancellationToken, stop: CancellationToken) {
        let mut buffer = vec![0; RECV_BUFFER];
        let mut update = interval(UPDATE_INTERVAL);
        update.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut report = interval(REPORT_INTERVAL);
        report.set_missed_tick_behavior(MissedTickBehavior::Skip);

        let mut drain_deadline = None;
        loop {
            // Unbiased: a datagram flood must not starve the update tick or the session commands.
            let (wake, woke) = awaited(async {
                tokio::select! {
                    () = stop.cancelled() => None,
                    () = draining.cancelled(), if drain_deadline.is_none() => Some(Wake::Draining),
                    received = self.socket.recv_from(&mut buffer) => Some(Wake::Received(received)),
                    Some(foreign) = self.link.foreign.recv() => Some(Wake::Foreign(foreign)),
                    Some(command) = self.commands.recv() => Some(Wake::Command(command)),
                    _ = update.tick() => Some(Wake::Update),
                    _ = report.tick() => Some(Wake::Report),
                }
            })
            .await;
            let Some(wake) = wake else { break };

            match wake {
                Wake::Draining => {
                    self.kcp.set_accepting(Accepting::No);
                    drain_deadline = Some(time::Instant::now() + SESSION_DRAIN);
                }
                Wake::Received(received) => self.receive(received, &buffer),
                Wake::Foreign(foreign) => self.receive_foreign(&foreign),
                Wake::Command(command) => self.apply(command),
                Wake::Update => self.kcp.update(woke),
                Wake::Report => self.report(),
            }
            self.drain();
            self.busy += woke.elapsed();
        }

        let deadline = match drain_deadline {
            Some(deadline) => deadline,
            None if draining.is_cancelled() => time::Instant::now() + SESSION_DRAIN,
            None => time::Instant::now(),
        };

        self.finish(deadline).await;
    }

    /// Applies every queued command, runs KCP until no session is left or `deadline`, then closes.
    async fn finish(&mut self, deadline: time::Instant) {
        self.kcp.set_accepting(Accepting::No);
        while let Ok(command) = self.commands.try_recv() {
            self.apply(command);
        }

        let mut buffer = vec![0; RECV_BUFFER];
        let mut update = interval(UPDATE_INTERVAL);
        update.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            self.poll_events();
            self.transmit_until(deadline).await;
            if self.kcp.is_empty() {
                return;
            }

            tokio::select! {
                () = sleep_until(deadline) => break,
                received = self.socket.recv_from(&mut buffer) => self.receive(received, &buffer),
                Some(foreign) = self.link.foreign.recv() => self.receive_foreign(&foreign),
                Some(command) = self.commands.recv() => self.apply(command),
                _ = update.tick() => self.kcp.update(Instant::now()),
            }
        }

        let convs: Vec<Conv> = self.convs.keys().copied().collect();
        for conv in convs {
            self.kcp.close(conv, CloseReason::ServerShutdown);
        }

        self.poll_events();
        self.transmit_until(deadline).await;
    }

    /// A conv another shard owns goes there: the client's NAT moved it onto this socket.
    fn receive(&mut self, received: io::Result<(usize, SocketAddr)>, buffer: &[u8]) {
        let (len, from) = match received {
            Ok(received) => received,
            Err(error) => return receive_failed(&error),
        };

        let datagram = &buffer[..len];
        match datagram_conv(datagram) {
            Some(conv) if !self.link.shard.owns(conv) => self.link.forward(conv, from, datagram),
            None if is_connect(datagram) => self.take_connect(from, datagram, 0),
            _ => self.kcp.handle_datagram(Instant::now(), from, datagram),
        }
    }

    fn receive_foreign(&mut self, foreign: &Foreign) {
        if foreign.full_shards > 0 {
            return self.take_connect(foreign.from, &foreign.datagram, foreign.full_shards);
        }

        self.kcp
            .handle_datagram(Instant::now(), foreign.from, &foreign.datagram);
    }

    /// The gate drops a connect only once every shard found itself full.
    fn take_connect(&mut self, from: SocketAddr, datagram: &[u8], full_shards: u32) {
        let full_shards = full_shards + 1;
        if full_shards < self.link.shard.count().get() && self.kcp.is_full_for(from) {
            return self.link.pass_connect(from, datagram, full_shards);
        }

        self.kcp.handle_datagram(Instant::now(), from, datagram);
    }

    fn apply(&mut self, command: DriverCmd) {
        match command {
            DriverCmd::Send { conv, message, flush } => self.send(conv, &message, flush),
            DriverCmd::Close { conv, reason } => self.kcp.close(conv, reason),
            DriverCmd::CloseAfterFlush { conv, reason, deadline } => {
                self.kcp.close_after_flush(conv, reason, deadline)
            }
        }
    }

    fn send(&mut self, conv: Conv, message: &[u8], flush: Flush) {
        match self.kcp.send(conv, message) {
            Ok(()) if flush == Flush::Now => {
                self.kcp.flush(conv).expect("send just found the conv");
            }
            Ok(()) => {}
            Err(open_shen_kcp::KcpError::UnknownConv(_)) => {
                debug!("message for closed conv {} dropped", conv.get());
            }
            // A silently dropped notify leaves the client waiting forever, so the session goes.
            Err(error) => {
                error!("conv {}: {error}, closing", conv.get());
                self.kcp.close(conv, CloseReason::ServerKick);
            }
        }
    }

    fn drain(&mut self) {
        self.poll_events();
        self.transmit();
    }

    fn poll_events(&mut self) {
        while let Some(event) = self.kcp.poll_event() {
            match event {
                KcpEvent::Connected { conv, peer } => self.connected(conv, peer),
                KcpEvent::Message { conv, message } => self.deliver(conv, message),
                KcpEvent::Closed { conv, cause } => self.closed(conv, cause),
            }
        }
    }

    fn transmit(&mut self) {
        while let Some(transmit) = self.kcp.poll_transmit() {
            match self.socket.try_send_to(&transmit.payload, transmit.to) {
                Ok(_) => {}
                // KCP resends a lost segment, never a lost disconnect: that client idles out.
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => send_failed(transmit.to, &error),
            }
        }
    }

    /// `transmit`, but a full socket buffer is waited out until `deadline`.
    async fn transmit_until(&mut self, deadline: time::Instant) {
        while let Some(transmit) = self.kcp.poll_transmit() {
            loop {
                match self.socket.try_send_to(&transmit.payload, transmit.to) {
                    Ok(_) => break,
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        let writable = timeout_at(deadline, self.socket.writable()).await;
                        if !matches!(writable, Ok(Ok(()))) {
                            break;
                        }
                    }
                    Err(error) => {
                        send_failed(transmit.to, &error);
                        break;
                    }
                }
            }
        }
    }

    fn connected(&mut self, conv: Conv, peer: SocketAddr) {
        let (inbox, receiver) = mpsc::channel(INBOX_CAPACITY);
        let handle = self.table.insert(conv, peer, inbox);
        if let Some(stats) = self.kcp.stats(conv) {
            let _ = handle.kcp_token.set(stats.token);
        }

        // A spoofed connect flood lands here; detection logs the real clients at info.
        debug!("session {} connected from {peer}", handle.id.get());
        self.convs.insert(conv, Arc::clone(&handle));
        self.link.set_live(conv, true);

        let session = NewSession { handle, inbox: receiver };
        if self.accepted.send(session).is_err() {
            self.kcp.close(conv, CloseReason::ServerShutdown);
        }
    }

    fn deliver(&mut self, conv: Conv, message: Vec<u8>) {
        let Some(handle) = self.convs.get(&conv) else {
            return;
        };

        if let Some(stats) = self.kcp.stats(conv) {
            handle.set_peer(stats.peer);
            handle.set_rtt(stats.srtt);
        }

        match handle.inbox.try_send(SessionInput::Client(message)) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                static FULL: Throttle = Throttle::new();
                if let Some(count) = FULL.hit() {
                    let id = handle.id.get();
                    warn!("session {id} inbox is full, closing ({count} so far)");
                }
                self.kcp.close(conv, CloseReason::ServerKick);
            }
            Err(TrySendError::Closed(_)) => self.session_task_gone(conv),
        }
    }

    /// A task queues its own close before its inbox goes, so that reason must land first.
    fn session_task_gone(&mut self, conv: Conv) {
        while let Ok(command) = self.commands.try_recv() {
            self.apply(command);
        }
        if self.kcp.stats(conv).is_some() {
            self.kcp.close(conv, CloseReason::ServerKick);
        }
    }

    fn closed(&mut self, conv: Conv, cause: CloseCause) {
        counter!(SESSION_CLOSES, "reason" => close_label(cause)).increment(1);
        self.link.set_live(conv, false);
        let Some(handle) = self.convs.remove(&conv) else {
            return;
        };

        let _ = handle.inbox.try_send(SessionInput::Transport(cause));

        handle.gone.cancel();
    }

    fn report(&mut self) {
        for (rejection, count) in self.kcp.rejections() {
            let reported = &mut self.reported[rejection as usize];
            let reason = gate_metrics::rejection_label(rejection);
            counter!(KCP_REJECTIONS, "reason" => reason).increment(count - *reported);
            *reported = count;
        }

        let retransmits = self.kcp.retransmits();
        counter!(KCP_RETRANSMITS).increment(retransmits - self.reported_retransmits);
        self.reported_retransmits = retransmits;

        let now = Instant::now();
        let waited = now - self.reported_at;
        let ratio = self.busy.as_secs_f64() / waited.as_secs_f64().max(f64::EPSILON);
        let shard = self.link.shard.index().to_string();
        gauge!(UDP_BUSY, "shard" => shard).set(ratio.min(1.0));
        (self.busy, self.reported_at) = (Duration::ZERO, now);
    }
}

fn receive_failed(error: &io::Error) {
    static FAILED: Throttle = Throttle::new();
    if let Some(count) = FAILED.hit() {
        warn!("udp receive failed ({count} so far): {error}");
    }
}

fn send_failed(to: SocketAddr, error: &io::Error) {
    static FAILED: Throttle = Throttle::new();
    if let Some(count) = FAILED.hit() {
        debug!("send to {to} failed ({count} so far): {error}");
    }
}

/// Bounded: a local close by its reason, a transport close by its kind, the client's as `peer`.
fn close_label(cause: CloseCause) -> String {
    match cause {
        CloseCause::Local(reason) => snake_case(&format!("{reason:?}")),
        CloseCause::Peer { .. } => "peer".into(),
        other => snake_case(&format!("{other:?}")),
    }
}

fn snake_case(camel: &str) -> String {
    let mut snake = String::with_capacity(camel.len() + 4);
    for (index, letter) in camel.chars().enumerate() {
        if letter.is_ascii_uppercase() && index > 0 {
            snake.push('_');
        }
        snake.push(letter.to_ascii_lowercase());
    }
    snake
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use kcp::Kcp;
    use open_shen_kcp::{CONNECT_DATA, HANDSHAKE_LEN, Handshake, KcpConfig};
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::{
        AbilityInvokeArgument, AbilityInvokeEntry, ClientAbilityChangeNotify, PacketHead,
    };
    use open_shen_proto::{Message, Packet, Version};
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use tokio::task::JoinHandle;
    use tokio::time::timeout;

    use super::*;
    use crate::config::{KcpSection, LimitsConfig, max_inbound_bytes, max_message_bytes};
    use crate::metrics::testing::Counters;
    use crate::routing::testing::idle_routing;
    use crate::session::frame::write_frame;
    use crate::session::inbound::{InboundAction, process_inbound};
    use crate::session::testing::{core, region_pad, shared};
    use crate::session::{GateShared, SessionCore, SessionTask};

    const WAIT: Duration = Duration::from_secs(5);

    fn sole() -> ShardLink {
        shard_links(NonZeroU32::MIN).pop().unwrap()
    }

    /// Drivers on `sockets`, one shard each, sharing a table and an accept channel.
    struct Shards {
        addresses: Vec<SocketAddr>,
        accepted: mpsc::UnboundedReceiver<NewSession>,
        _commands: Vec<mpsc::Sender<DriverCmd>>,
        stop: CancellationToken,
        tasks: Vec<JoinHandle<()>>,
    }

    impl Shards {
        fn start(sockets: Vec<UdpSocket>) -> Self {
            Self::start_with(sockets, KcpConfig::default())
        }

        fn start_with(sockets: Vec<UdpSocket>, config: KcpConfig) -> Self {
            let count = NonZeroU32::new(sockets.len() as u32).unwrap();
            let (sender, accepted) = mpsc::unbounded_channel();
            let table = Arc::new(SessionTable::default());
            let stop = CancellationToken::new();
            let mut shards = Self {
                addresses: Vec::new(),
                accepted,
                _commands: Vec::new(),
                stop: stop.clone(),
                tasks: Vec::new(),
            };
            for (socket, link) in sockets.into_iter().zip(shard_links(count)) {
                shards.addresses.push(socket.local_addr().unwrap());
                let config = KcpConfig { conv_shard: link.shard(), ..config.clone() };
                let kcp = KcpServer::new(config, Instant::now(), StdRng::seed_from_u64(1));
                let (commands, receiver) = mpsc::channel(64);
                let driver =
                    UdpDriver::new(socket, kcp, table.clone(), receiver, sender.clone(), link);
                shards._commands.push(commands);
                let task = driver.run(CancellationToken::new(), stop.clone());
                shards.tasks.push(tokio::spawn(task));
            }
            shards
        }

        async fn next_session(&mut self) -> NewSession {
            timeout(WAIT, self.accepted.recv()).await.unwrap().unwrap()
        }

        async fn stop(self) {
            self.stop.cancel();
            for task in self.tasks {
                task.await.unwrap();
            }
        }
    }

    async fn loopback_sockets(count: usize) -> Vec<UdpSocket> {
        let mut sockets = Vec::new();
        for _ in 0..count {
            sockets.push(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        }
        sockets
    }

    #[tokio::test]
    async fn a_datagram_on_another_shards_socket_reaches_the_shard_that_owns_its_conv() {
        let mut shards = Shards::start(loopback_sockets(2).await);
        let mut client = Client::connect(shards.addresses[0]).await;
        let mut session = shards.next_session().await;
        let two = NonZeroU32::new(2).unwrap();
        assert_eq!(session.handle.conv.shard(two), 0);

        client.gate = shards.addresses[1];
        client.send(b"through shard 1").await;
        let SessionInput::Client(received) = next_input(&mut session).await else {
            panic!("not a client message");
        };
        assert_eq!(received, b"through shard 1");
        shards.stop().await;
    }

    #[tokio::test]
    async fn a_connect_is_taken_by_the_shard_whose_socket_it_reached() {
        let mut shards = Shards::start(loopback_sockets(3).await);
        let three = NonZeroU32::new(3).unwrap();
        for shard in [2, 0, 1] {
            let _client = Client::connect(shards.addresses[shard]).await;
            let session = shards.next_session().await;
            assert_eq!(session.handle.conv.shard(three), shard as u32);
        }
        shards.stop().await;
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn clients_on_one_reuse_port_address_spread_over_the_shards() {
        let four = NonZeroU32::new(4).unwrap();
        let sockets = bind_shards("127.0.0.1:0".parse().unwrap(), four).unwrap();
        let mut shards = Shards::start(sockets);
        let address = shards.addresses[0];
        assert!(shards.addresses.iter().all(|&shard| shard == address));

        let mut used = Vec::new();
        for index in 0..32 {
            let mut client = Client::connect(address).await;
            let mut session = shards.next_session().await;
            used.push(session.handle.conv.shard(four));
            client.send(&message(index)).await;
            let SessionInput::Client(received) = next_input(&mut session).await else {
                panic!("not a client message");
            };
            assert_eq!(received, message(index));
        }

        let busiest = (0..4).map(|shard| used.iter().filter(|&&used| used == shard).count());
        let busiest = busiest.max().unwrap();
        assert!(
            busiest <= 32 * 2 / 3,
            "{busiest} of 32 clients on one shard: {used:?}"
        );
        shards.stop().await;
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn shards_refuse_a_port_a_stale_reuse_port_socket_holds() {
        let stale = bind_reuse_port("127.0.0.1:0".parse().unwrap()).unwrap();
        let taken = stale.local_addr().unwrap();
        let error = bind_shards(taken, NonZeroU32::new(2).unwrap()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
    }

    #[test]
    fn a_forward_goes_to_the_owner_alone_and_only_for_a_conv_it_holds() {
        let mut links = shard_links(NonZeroU32::new(3).unwrap());
        let from: SocketAddr = "127.0.0.1:9".parse().unwrap();
        let conv = Conv::new(4).unwrap();
        let counters = Counters::default();
        metrics::with_local_recorder(&counters, || links[0].forward(conv, from, b"spoof"));
        assert_eq!(
            counters.get(FOREIGN_DROPPED, &[("reason", "unknown_conv")]),
            1
        );
        assert!(links[1].foreign.try_recv().is_err());

        links[1].set_live(conv, true);
        links[0].forward(conv, from, b"real");
        assert_eq!(links[1].foreign.try_recv().unwrap().datagram, b"real");
        assert!(links[0].foreign.try_recv().is_err());
        assert!(links[2].foreign.try_recv().is_err());
    }

    #[test]
    fn a_forward_to_a_stopped_shard_is_counted_as_stopped() {
        let mut links = shard_links(NonZeroU32::new(2).unwrap());
        let conv = Conv::new(3).unwrap();
        links[1].set_live(conv, true);
        links.pop();
        let counters = Counters::default();
        let from: SocketAddr = "127.0.0.1:9".parse().unwrap();
        metrics::with_local_recorder(&counters, || links[0].forward(conv, from, b"late"));
        assert_eq!(counters.get(FOREIGN_DROPPED, &[("reason", "stopped")]), 1);
    }

    /// Sends a connect to `gate` and says whether an establish came back.
    async fn connect_answered(gate: SocketAddr) -> bool {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let connect = Handshake::Connect { token: 0, data: CONNECT_DATA };
        socket.send_to(&connect.encode(), gate).await.unwrap();
        let mut buffer = [0; RECV_BUFFER];
        let reply = timeout(Duration::from_millis(300), socket.recv_from(&mut buffer)).await;
        reply.is_ok()
    }

    #[tokio::test]
    async fn a_connect_to_a_full_shard_goes_to_one_with_room_until_the_gate_is_full() {
        let config = KcpConfig { max_sessions: 1, ..KcpConfig::default() };
        let mut shards = Shards::start_with(loopback_sockets(2).await, config);
        let two = NonZeroU32::new(2).unwrap();
        let _first = Client::connect(shards.addresses[0]).await;
        assert_eq!(shards.next_session().await.handle.conv.shard(two), 0);

        let mut second = Client::connect(shards.addresses[0]).await;
        let mut session = shards.next_session().await;
        assert_eq!(session.handle.conv.shard(two), 1);
        second.send(b"through shard 0").await;
        let SessionInput::Client(received) = next_input(&mut session).await else {
            panic!("not a client message");
        };
        assert_eq!(received, b"through shard 0");

        assert!(!connect_answered(shards.addresses[0]).await);
        assert!(!connect_answered(shards.addresses[1]).await);
        shards.stop().await;
    }

    struct Gate {
        address: SocketAddr,
        accepted: mpsc::UnboundedReceiver<NewSession>,
        commands: mpsc::Sender<DriverCmd>,
        draining: CancellationToken,
        stop: CancellationToken,
        task: JoinHandle<()>,
        table: Arc<SessionTable>,
    }

    impl Gate {
        async fn start() -> Self {
            Self::start_with(KcpConfig::default()).await
        }

        async fn start_with(config: KcpConfig) -> Self {
            let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let address = socket.local_addr().unwrap();
            let kcp = KcpServer::new(config, Instant::now(), StdRng::seed_from_u64(1));
            let (commands, receiver) = mpsc::channel(64);
            let (sender, accepted) = mpsc::unbounded_channel();
            let table = Arc::new(SessionTable::default());
            let driver = UdpDriver::new(socket, kcp, table.clone(), receiver, sender, sole());
            let (draining, stop) = (CancellationToken::new(), CancellationToken::new());
            let task = tokio::spawn(driver.run(draining.clone(), stop.clone()));
            Self {
                address,
                accepted,
                commands,
                draining,
                stop,
                task,
                table,
            }
        }

        async fn next_session(&mut self) -> NewSession {
            timeout(WAIT, self.accepted.recv()).await.unwrap().unwrap()
        }
    }

    #[derive(Clone, Default)]
    struct Wire(Arc<Mutex<Vec<Vec<u8>>>>);

    impl io::Write for Wire {
        fn write(&mut self, datagram: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().push(datagram.to_vec());
            Ok(datagram.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    struct Client {
        socket: UdpSocket,
        gate: SocketAddr,
        kcp: Kcp<Wire>,
        wire: Wire,
        conv: u32,
        token: u32,
        started: Instant,
    }

    impl Client {
        async fn connect(gate: SocketAddr) -> Self {
            let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let connect = Handshake::Connect { token: 0, data: CONNECT_DATA };
            socket.send_to(&connect.encode(), gate).await.unwrap();

            let mut buffer = [0; RECV_BUFFER];
            let (len, _) = timeout(WAIT, socket.recv_from(&mut buffer))
                .await
                .unwrap()
                .unwrap();
            let frame: &[u8; HANDSHAKE_LEN] = buffer[..len].try_into().unwrap();
            let Some(Handshake::Establish { conv, token, .. }) = Handshake::decode(frame) else {
                panic!("not an establish");
            };

            let wire = Wire::default();
            let mut kcp = Kcp::new(conv.get(), token.get(), wire.clone());
            kcp.set_header_len(32);
            kcp.set_mtu(1200).unwrap();
            kcp.set_nodelay(true, 10, 2, true);
            kcp.set_wndsize(256, 256);
            kcp.update(0).unwrap();

            Self {
                socket,
                gate,
                kcp,
                wire,
                conv: conv.get(),
                token: token.get(),
                started: Instant::now(),
            }
        }

        async fn send(&mut self, message: &[u8]) {
            self.kcp.send(message).unwrap();
            self.kcp.flush().unwrap();
            self.push().await;
        }

        async fn push(&mut self) {
            let datagrams = std::mem::take(&mut *self.wire.0.lock().unwrap());
            for datagram in datagrams {
                self.socket.send_to(&datagram, self.gate).await.unwrap();
            }
        }

        /// Feeds the gate's acks back in until it goes quiet, so the send window keeps moving.
        async fn pump(&mut self) {
            let mut buffer = [0; RECV_BUFFER];
            while let Ok(Ok((len, _))) = timeout(
                Duration::from_millis(20),
                self.socket.recv_from(&mut buffer),
            )
            .await
            {
                if len != HANDSHAKE_LEN {
                    let _ = self.kcp.input(&buffer[..len]);
                }
            }
            let now_ms = self.started.elapsed().as_millis() as u32;
            self.kcp.update(now_ms).unwrap();
            self.push().await;
        }

        /// Reads and acks until the gate's disconnect frame, then returns its code.
        async fn until_disconnect(&mut self) -> u32 {
            let mut buffer = [0; RECV_BUFFER];
            loop {
                let (len, _) = timeout(WAIT, self.socket.recv_from(&mut buffer))
                    .await
                    .unwrap()
                    .unwrap();
                if let Ok(frame) = <&[u8; HANDSHAKE_LEN]>::try_from(&buffer[..len]) {
                    if let Some(Handshake::Disconnect { code, .. }) = Handshake::decode(frame) {
                        return code;
                    }
                    continue;
                }
                let _ = self.kcp.input(&buffer[..len]);
                self.kcp.flush().unwrap();
                self.push().await;
            }
        }

        fn received(&mut self) -> Vec<u8> {
            let mut buffer = [0; RECV_BUFFER];
            let len = self.kcp.recv(&mut buffer).unwrap();
            buffer[..len].to_vec()
        }

        async fn disconnect(&self) {
            let frame = Handshake::Disconnect {
                conv: self.conv,
                token: self.token,
                code: CloseReason::ClientClose.code(),
            };
            self.socket
                .send_to(&frame.encode(), self.gate)
                .await
                .unwrap();
        }
    }

    async fn next_input(session: &mut NewSession) -> SessionInput {
        timeout(WAIT, session.inbox.recv()).await.unwrap().unwrap()
    }

    fn message(index: u32) -> Vec<u8> {
        format!("message {index}").into_bytes()
    }

    fn client_frame(packet: &Packet, seq: u32) -> Vec<u8> {
        let mut body = Vec::new();
        let cmd_id = Version::V72.encode(packet, &mut body).unwrap();
        let head = PacketHead { client_sequence_id: seq, ..Default::default() };
        let mut frame = Vec::new();
        write_frame(cmd_id, &head.encode_to_vec(), &body, &mut frame);
        region_pad().apply(&mut frame);
        frame
    }

    fn ability_change(padding: usize) -> Packet {
        let entry = AbilityInvokeEntry {
            ability_data: AbilityData::Raw {
                argument: AbilityInvokeArgument(9999),
                origin: 72,
                bytes: vec![0; padding],
            },
            ..Default::default()
        };
        Packet::ClientAbilityChangeNotify(Box::new(ClientAbilityChangeNotify {
            invokes: vec![entry],
            ..Default::default()
        }))
    }

    #[tokio::test]
    async fn the_clients_nine_segment_ability_change_passes_a_receive_window_of_8() {
        let kcp = KcpSection { receive_window: 8, ..KcpSection::default() };
        let mut gate = Gate::start_with(kcp.to_kcp_config(16)).await;
        let mut client = Client::connect(gate.address).await;
        let mut session = gate.next_session().await;

        // The 7.2 client's notify right after login: 9355 bytes, 9 segments of its 1168-byte mss.
        let short = client_frame(&ability_change(9000), 2).len();
        let notify = client_frame(&ability_change(9000 + 9355 - short), 2);
        assert_eq!(notify.len(), 9355);
        client
            .send(&client_frame(&Packet::GetPlayerTokenReq(Box::default()), 1))
            .await;
        client.send(&notify).await;

        let mut messages = Vec::new();
        for _ in 0..100 {
            if messages.len() == 2 {
                break;
            }
            client.pump().await;
            while let Ok(SessionInput::Client(message)) = session.inbox.try_recv() {
                messages.push(message);
            }
        }

        let (shared, _commands) = shared(LimitsConfig::default());
        let shared = Arc::new(GateShared {
            max_inbound_bytes: max_inbound_bytes(&kcp),
            max_message_bytes: max_message_bytes(&kcp),
            ..Arc::into_inner(shared).unwrap()
        });
        let mut core = core(&shared);
        let actions: Vec<_> = messages
            .into_iter()
            .flat_map(|message| process_inbound(&mut core, message, Instant::now()))
            .collect();
        assert!(
            matches!(
                actions[..],
                [
                    InboundAction::Forward(Packet::GetPlayerTokenReq(_), _),
                    InboundAction::Forward(Packet::ClientAbilityChangeNotify(_), _),
                ]
            ),
            "{actions:?}"
        );
        gate.stop.cancel();
        gate.task.await.unwrap();
    }

    #[tokio::test]
    async fn messages_of_one_session_reach_the_session_task_in_order() {
        let mut gate = Gate::start().await;
        let mut client = Client::connect(gate.address).await;
        let mut session = gate.next_session().await;
        for index in 0..40 {
            client.send(&message(index)).await;
        }
        for index in 0..40 {
            let SessionInput::Client(received) = next_input(&mut session).await else {
                panic!("not a client message");
            };
            assert_eq!(received, message(index));
        }
        gate.stop.cancel();
        gate.task.await.unwrap();
    }

    #[tokio::test]
    async fn a_full_session_inbox_closes_that_session_only() {
        let mut gate = Gate::start().await;
        let mut stuck = Client::connect(gate.address).await;
        let stuck_session = gate.next_session().await;
        let mut healthy = Client::connect(gate.address).await;
        let mut healthy_session = gate.next_session().await;

        for index in 0..INBOX_CAPACITY as u32 + 50 {
            stuck.kcp.send(&message(index)).unwrap();
            if index % 100 == 0 {
                stuck.kcp.flush().unwrap();
                stuck.push().await;
                stuck.pump().await;
            }
        }

        for _ in 0..20 {
            stuck.pump().await;
            if stuck_session.handle.gone.is_cancelled() {
                break;
            }
        }
        assert!(stuck_session.handle.gone.is_cancelled());

        healthy.send(b"still here").await;
        let SessionInput::Client(received) = next_input(&mut healthy_session).await else {
            panic!("not a client message");
        };
        assert_eq!(received, b"still here");
        assert!(!healthy_session.handle.gone.is_cancelled());
    }

    #[tokio::test]
    async fn client_disconnect_ends_the_session_task() {
        let mut gate = Gate::start().await;
        let client = Client::connect(gate.address).await;
        let session = gate.next_session().await;
        let (shared, _driver) = shared(LimitsConfig::default());
        let id = session.handle.id;
        let core = SessionCore::new(shared, session.handle);
        let task = tokio::spawn(
            SessionTask::new(core, session.inbox, idle_routing()).run(CancellationToken::new()),
        );
        client.disconnect().await;
        timeout(WAIT, task).await.unwrap().unwrap();
        assert!(gate.table.get(id).is_none());
    }

    #[tokio::test]
    async fn an_outbound_message_over_the_kcp_ceiling_closes_the_session_with_server_kick() {
        let mut gate = Gate::start().await;
        let _client = Client::connect(gate.address).await;
        let mut session = gate.next_session().await;
        let command = DriverCmd::Send {
            conv: session.handle.conv,
            message: vec![0; 297_841],
            flush: Flush::Now,
        };
        gate.commands.send(command).await.unwrap();
        let SessionInput::Transport(cause) = next_input(&mut session).await else {
            panic!("not a transport close");
        };
        assert_eq!(cause, CloseCause::Local(CloseReason::ServerKick));
    }

    #[tokio::test]
    async fn close_after_flush_reaches_the_kcp_server_with_its_deadline() {
        let mut gate = Gate::start().await;
        let _client = Client::connect(gate.address).await;
        let mut session = gate.next_session().await;
        let conv = session.handle.conv;
        let unacked = DriverCmd::Send { conv, message: vec![1; 100], flush: Flush::Now };
        gate.commands.send(unacked).await.unwrap();
        let deadline = Instant::now() + Duration::from_millis(300);
        let close = DriverCmd::CloseAfterFlush {
            conv,
            reason: CloseReason::LoginUnfinished,
            deadline,
        };
        gate.commands.send(close).await.unwrap();
        let SessionInput::Transport(cause) = next_input(&mut session).await else {
            panic!("not a transport close");
        };
        assert!(Instant::now() >= deadline);
        assert_eq!(cause, CloseCause::Local(CloseReason::LoginUnfinished));
    }

    #[tokio::test]
    async fn a_client_moving_to_a_new_address_updates_the_session_peer() {
        let mut gate = Gate::start().await;
        let mut client = Client::connect(gate.address).await;
        let mut session = gate.next_session().await;
        client.send(b"first").await;
        next_input(&mut session).await;
        assert_eq!(session.handle.peer(), client.socket.local_addr().unwrap());
        client.socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        client.send(b"second").await;
        let SessionInput::Client(received) = next_input(&mut session).await else {
            panic!("not a client message");
        };
        assert_eq!(received, b"second");
        assert_eq!(session.handle.peer(), client.socket.local_addr().unwrap());
    }

    /// Feeds one datagram to a driver that is not running, as its loop would.
    async fn receive_one(driver: &mut UdpDriver) {
        let mut buffer = [0; RECV_BUFFER];
        let (len, from) = timeout(WAIT, driver.socket.recv_from(&mut buffer))
            .await
            .unwrap()
            .unwrap();
        driver
            .kcp
            .handle_datagram(Instant::now(), from, &buffer[..len]);
        driver.drain();
    }

    struct Idle {
        driver: UdpDriver,
        commands: mpsc::Sender<DriverCmd>,
        accepted: mpsc::UnboundedReceiver<NewSession>,
        address: SocketAddr,
    }

    /// A driver whose loop the test runs by hand.
    async fn idle_driver() -> Idle {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let address = socket.local_addr().unwrap();
        let kcp = KcpServer::new(
            KcpConfig::default(),
            Instant::now(),
            StdRng::seed_from_u64(1),
        );
        let (commands, receiver) = mpsc::channel(64);
        let (sender, accepted) = mpsc::unbounded_channel();
        let table = Arc::new(SessionTable::default());
        let driver = UdpDriver::new(socket, kcp, table, receiver, sender, sole());
        Idle { driver, commands, accepted, address }
    }

    #[tokio::test]
    async fn stopping_applies_every_queued_command_first() {
        let Idle { mut driver, commands, mut accepted, address } = idle_driver().await;
        let connecting = tokio::spawn(Client::connect(address));
        receive_one(&mut driver).await;
        let mut client = connecting.await.unwrap();
        let conv = accepted.try_recv().unwrap().handle.conv;
        driver.kcp.update(Instant::now());
        let last = DriverCmd::Send {
            conv,
            message: b"last words".to_vec(),
            flush: Flush::NextTick,
        };
        commands.send(last).await.unwrap();
        let reason = CloseReason::LoginUnfinished;
        commands
            .send(DriverCmd::Close { conv, reason })
            .await
            .unwrap();
        let stop = CancellationToken::new();
        stop.cancel();
        driver.run(CancellationToken::new(), stop).await;
        assert_eq!(client.until_disconnect().await, reason.code());
        assert_eq!(client.received(), b"last words");
    }

    #[tokio::test]
    async fn a_lingering_close_ends_with_its_own_reason_while_draining() {
        let mut gate = Gate::start().await;
        let mut client = Client::connect(gate.address).await;
        let conv = gate.next_session().await.handle.conv;
        let refusal = DriverCmd::Send {
            conv,
            message: b"refused".to_vec(),
            flush: Flush::Now,
        };
        gate.commands.send(refusal).await.unwrap();
        let close = DriverCmd::CloseAfterFlush {
            conv,
            reason: CloseReason::LoginUnfinished,
            deadline: Instant::now() + Duration::from_secs(3),
        };
        gate.commands.send(close).await.unwrap();
        gate.draining.cancel();
        gate.stop.cancel();
        let code = client.until_disconnect().await;
        assert_eq!(code, CloseReason::LoginUnfinished.code());
        assert_eq!(client.received(), b"refused");
        timeout(WAIT, gate.task).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_session_close_racing_a_datagram_keeps_its_own_reason() {
        let Idle { mut driver, commands, mut accepted, address } = idle_driver().await;
        let connecting = tokio::spawn(Client::connect(address));
        receive_one(&mut driver).await;
        let mut client = connecting.await.unwrap();
        let session = accepted.try_recv().unwrap();

        let close = DriverCmd::Close {
            conv: session.handle.conv,
            reason: CloseReason::LoginUnfinished,
        };
        commands.send(close).await.unwrap();
        drop(session);

        client.send(b"late").await;
        receive_one(&mut driver).await;

        let mut buffer = [0; RECV_BUFFER];
        loop {
            let (len, _) = timeout(WAIT, client.socket.recv_from(&mut buffer))
                .await
                .unwrap()
                .unwrap();
            let Ok(frame) = <&[u8; HANDSHAKE_LEN]>::try_from(&buffer[..len]) else {
                continue;
            };
            if let Some(Handshake::Disconnect { code, .. }) = Handshake::decode(frame) {
                assert_eq!(code, CloseReason::LoginUnfinished.code());
                break;
            }
        }
    }

    #[test]
    fn close_labels_are_snake_case_and_bounded() {
        let kick = CloseCause::Local(CloseReason::ServerKick);
        assert_eq!(close_label(kick), "server_kick");
        assert_eq!(close_label(CloseCause::Peer { code: 77 }), "peer");
        assert_eq!(close_label(CloseCause::Evicted), "evicted");
        assert_eq!(close_label(CloseCause::DeadLink), "dead_link");
        assert_eq!(close_label(CloseCause::WaitSndMax), "wait_snd_max");
    }

    #[tokio::test]
    async fn stopping_closes_every_session_with_server_shutdown() {
        let mut gate = Gate::start().await;
        let _client = Client::connect(gate.address).await;
        let mut session = gate.next_session().await;
        gate.stop.cancel();
        let SessionInput::Transport(cause) = next_input(&mut session).await else {
            panic!("not a transport close");
        };
        assert_eq!(cause, CloseCause::Local(CloseReason::ServerShutdown));
        timeout(WAIT, gate.task).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn draining_refuses_connects_and_keeps_sessions_open() {
        let mut gate = Gate::start().await;
        let mut client = Client::connect(gate.address).await;
        let mut session = gate.next_session().await;
        gate.draining.cancel();
        client.send(b"still here").await;
        let SessionInput::Client(received) = next_input(&mut session).await else {
            panic!("not a client message");
        };
        assert_eq!(received, b"still here");
        let late = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let connect = Handshake::Connect { token: 0, data: CONNECT_DATA };
        late.send_to(&connect.encode(), gate.address).await.unwrap();
        let mut buffer = [0; RECV_BUFFER];
        let reply = timeout(Duration::from_millis(300), late.recv_from(&mut buffer)).await;
        assert!(reply.is_err());
        assert!(!gate.task.is_finished());
    }

    #[tokio::test]
    async fn work_starts_at_the_last_poll_not_after_it() {
        let start = Instant::now();
        let (_, polled) = awaited(async { time::sleep(Duration::from_millis(40)).await }).await;
        assert!(
            polled - start >= Duration::from_millis(30),
            "the wait is not work"
        );

        // A future that blocks inside its only poll models a recv syscall that found data.
        let start = Instant::now();
        let ready = async { std::thread::sleep(Duration::from_millis(40)) };
        let (_, polled) = awaited(ready).await;
        assert!(
            polled - start < Duration::from_millis(10),
            "a ready poll is all work"
        );
    }
}
