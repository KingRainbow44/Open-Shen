//! What a session does with decoded client packets and with its game's tunnel traffic.

pub(crate) mod forward;
#[cfg(feature = "plugins")]
mod hooks;
pub(crate) mod kick;
pub(crate) mod login;
mod no_game;
pub(crate) mod refuse;
pub(crate) mod report;
pub(crate) mod router;
pub(crate) mod token;
pub(crate) mod transfer;

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use open_shen_crypto::{RsaKeys, SeedRules};
use open_shen_i18n::Locale;
#[cfg(feature = "plugins")]
use open_shen_plugin_host::wit::packets::Direction;
use open_shen_proto::game::{GetPlayerTokenReq, GetPlayerTokenRsp, PlayerLoginReq};
use open_shen_proto::{CmdId, MessageKind, Packet};
use open_shen_transport::proto::{LoginBeginRsp, TransferTarget, TunnelSessionTransfer};
use open_shen_transport::tunnel::{
    FrameFlags, OutboundBatch, TunnelConnector, TunnelError, TunnelTx,
};
use open_shen_transport::{Broker, BrokerError, Context, ServerId};
use open_shen_types::{ClientSeq, CloseReason, Uid};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tracing::debug;

#[cfg(feature = "plugins")]
use crate::plugin::GatePlugins;
use crate::routing::refuse::Refusal;
use crate::routing::token::{FoundUid, Verified};
use crate::session::inbound::ClientHead;
use crate::session::outbound::Outbound;
use crate::session::table::SessionHandle;
use crate::throttle::Throttle;

pub(crate) struct RoutingDeps {
    pub broker: Broker,
    pub connector: TunnelConnector,
    pub keys: RsaKeys,
    pub seed_rules: SeedRules,
    /// How long a token request waits for an unreached sdk before it is answered `FAIL`.
    pub sdk_retry_window: Duration,
    pub login_deadline: Duration,
    pub zero_fresh_transfer_fields: bool,
    /// Closed sessions' waits for a grant node may still return. The drain waits for them last.
    pub late_aborts: TaskTracker,
    #[cfg(feature = "plugins")]
    pub plugins: Option<Arc<GatePlugins>>,
    tunnels: Mutex<HashMap<ServerId, Reached>>,
}

/// One game's tunnels as the gate saw them: `Lost` names no tunnel.
#[derive(Default)]
struct Reached {
    /// Every tunnel handed out, oldest first, each until its own `Lost`.
    tunnels: Vec<TunnelTx>,
    /// The incarnation of the last tunnel whose `Lost` was handled.
    lost: Option<u64>,
}

impl RoutingDeps {
    pub fn new(
        broker: Broker,
        connector: TunnelConnector,
        keys: RsaKeys,
        seed_rules: SeedRules,
        sdk_retry_window: Duration,
        login_deadline: Duration,
        zero_fresh_transfer_fields: bool,
    ) -> Self {
        Self {
            broker,
            connector,
            keys,
            seed_rules,
            sdk_retry_window,
            login_deadline,
            zero_fresh_transfer_fields,
            late_aborts: TaskTracker::new(),
            #[cfg(feature = "plugins")]
            plugins: None,
            tunnels: Mutex::default(),
        }
    }

    /// The connector's tunnel to `game`, remembered for the drain, node's down notice and reports.
    pub async fn tunnel(&self, game: ServerId) -> Result<TunnelTx, TunnelError> {
        let tunnel = self.connector.get(game).await?;
        self.remember(game, &tunnel);
        Ok(tunnel)
    }

    /// Skips a tunnel already closed, checked under the lock: its `Lost` may be handled already.
    fn remember(&self, game: ServerId, tunnel: &TunnelTx) {
        let mut tunnels = self.tunnels();
        let reached = tunnels.entry(game).or_default();
        // The connector redials only once the last tunnel closed, so an open last is this one.
        if !tunnel.is_closed() && reached.tunnels.last().is_none_or(TunnelTx::is_closed) {
            reached.tunnels.push(tunnel.clone());
        }
    }

    /// The current tunnel to each game, for the drain's `GoAway`.
    pub fn open_tunnels(&self) -> Vec<TunnelTx> {
        let tunnels = self.tunnels();
        let current = tunnels
            .values()
            .filter_map(|reached| reached.tunnels.last());

        current
            .filter(|tunnel| !tunnel.is_closed())
            .cloned()
            .collect()
    }

    /// Forgets the oldest tunnel to `game` if closed: tunnels close in the order they open.
    pub fn forget_lost(&self, game: ServerId) -> Option<TunnelTx> {
        let mut tunnels = self.tunnels();
        let reached = tunnels.get_mut(&game)?;
        if !reached.tunnels.first()?.is_closed() {
            return None;
        }

        let lost = reached.tunnels.remove(0);
        reached.lost = Some(lost.peer().incarnation.get());

        Some(lost)
    }

    /// The tunnels to close for node's DOWN, kept until their `Lost`, `None` when it is stale.
    pub fn down_tunnels(&self, game: ServerId, incarnation: u64) -> Option<Vec<TunnelTx>> {
        let mut tunnels = self.tunnels();
        let reached = tunnels.entry(game).or_default();
        let newest = match reached.tunnels.last() {
            Some(tunnel) => Some((tunnel.peer().incarnation.get(), tunnel.is_closed())),
            None => reached.lost.map(|lost| (lost, true)),
        };

        // Sessions on `game` still head to an open tunnel's incarnation, or past a closed one's.
        let stale = match newest {
            Some((newest, false)) => newest != incarnation,
            Some((newest, true)) => newest == incarnation,
            None => false,
        };

        if incarnation != 0 && stale {
            return None;
        }

        Some(reached.tunnels.clone())
    }

    fn tunnels(&self) -> MutexGuard<'_, HashMap<ServerId, Reached>> {
        self.tunnels.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) type StepFuture = Pin<Box<dyn Future<Output = Step> + Send>>;

/// The result of the one broker or tunnel step a session has in flight.
pub(crate) enum Step {
    Verified(Result<Verified, Refusal>),
    UidFound(Result<FoundUid, Refusal>),
    LoginAnswered(Result<LoginBeginRsp, BrokerError>),
    /// `None`: refused for good or the broker failed. Only the session deadline ends retries.
    TransferAnswered(Option<Grant>),
    TunnelReady(Result<TunnelTx, TunnelError>),
}

#[derive(Debug)]
pub(crate) enum TunnelInput {
    Frame {
        kind: MessageKind,
        client_seq: ClientSeq,
        body: Bytes,
        flags: FrameFlags,
    },
    /// A fan-out body already encoded for this session's version.
    Encoded {
        cmd_id: CmdId,
        body: Bytes,
        flags: FrameFlags,
    },
    Closed(CloseReason),
    Transfer(TunnelSessionTransfer),
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Grant {
    pub game: ServerId,
    pub epoch: u64,
}

enum Phase {
    AwaitToken,
    Verifying {
        request: Box<GetPlayerTokenReq>,
        client_seq: ClientSeq,
    },
    /// A refusal is out. Closing now would hide the 7.2 client's prompt behind a disconnect.
    Rejected,
    AwaitLogin,
    /// Node is being asked for a fresh login.
    LoggingIn,
    /// Node granted. The tunnel is being opened.
    Opening {
        grant: Grant,
        transfer: Option<TransferTarget>,
    },
    Routed {
        tunnel: TunnelTx,
    },
    Transferring {
        target: TransferTarget,
    },
    Closed,
}

/// The success `GetPlayerTokenRsp`, so a repeated request gets the same seed back.
struct Issued {
    token: String,
    response: Box<GetPlayerTokenRsp>,
}

struct CachedLogin {
    request: Box<PlayerLoginReq>,
    client_seq: ClientSeq,
}

pub(crate) struct Routing {
    deps: Arc<RoutingDeps>,
    phase: Phase,
    pending: Option<StepFuture>,
    deadline: Option<Instant>,
    issued: Option<Issued>,
    /// The client's text language, from its token request.
    locale: Locale,
    login: Option<CachedLogin>,
    parked: Vec<(Packet, ClientHead)>,
    /// One trace for every broker message this session's login sends. The uid joins once found.
    context: Context,
    /// Cancelled by `on_closed`, so a transfer stops asking node between retries.
    closing: CancellationToken,
    /// A fresh login went to the game, which has not answered it yet.
    #[cfg(feature = "plugins")]
    login_unanswered: bool,
}

impl Routing {
    pub fn new(deps: Arc<RoutingDeps>) -> Self {
        Self {
            deps,
            phase: Phase::AwaitToken,
            pending: None,
            deadline: None,
            issued: None,
            locale: Locale::default(),
            login: None,
            parked: Vec::new(),
            context: Context::new_trace(),
            closing: CancellationToken::new(),
            #[cfg(feature = "plugins")]
            login_unanswered: false,
        }
    }

    pub fn context(&self) -> &Context {
        &self.context
    }

    pub fn on_client_packet(
        &mut self,
        packet: Packet,
        head: ClientHead,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        #[cfg(feature = "plugins")]
        if let Some(plugins) = self.hooking(Direction::ToServer, packet.kind()) {
            return self.hook_client_packet(&plugins, packet, head, out);
        }

        self.route_client_packet(packet, head, out)
    }

    /// Past the plugins' hooks: what they kept or injected goes here too.
    fn route_client_packet(
        &mut self,
        packet: Packet,
        head: ClientHead,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        match packet {
            Packet::GetPlayerTokenReq(request) => self.on_token_request(request, head.seq, out),
            Packet::PlayerLoginReq(request) => self.on_login_request(request, head.seq, out),
            packet => self.on_other_packet(packet, head, out),
        }
    }

    pub fn on_tunnel(&mut self, input: TunnelInput, out: &mut Outbound<'_>) -> Option<CloseReason> {
        if !matches!(self.phase, Phase::Routed { .. }) {
            debug!("tunnel input outside a routed session dropped: {input:?}");
            return None;
        }

        match input {
            TunnelInput::Frame { kind, client_seq, body, flags } => {
                #[cfg(feature = "plugins")]
                if self.deps.plugins.is_some() {
                    return self.on_game_frame(kind, client_seq, &body, flags, out);
                }

                forward::to_client(out, kind, client_seq, &body, flags);
            }
            TunnelInput::Encoded { cmd_id, body, flags } => {
                forward::encoded_to_client(out, cmd_id, &body, flags)
            }
            TunnelInput::Closed(reason) => {
                self.phase = Phase::Closed;
                kick::game_kick(out, reason);
            }
            TunnelInput::Transfer(transfer) => return self.on_transfer(transfer, out),
            TunnelInput::Lost => {
                if let Phase::Routed { tunnel } = &self.phase
                    && !tunnel.is_closed()
                {
                    debug!("Lost for a tunnel this session no longer uses, ignored");
                    return None;
                }

                self.phase = Phase::Closed;
                return Some(CloseReason::ServerShutdown);
            }
        }

        None
    }

    pub fn on_step(&mut self, step: Step, out: &mut Outbound<'_>) -> Option<CloseReason> {
        match step {
            Step::Verified(verified) => self.on_verified(verified, out),
            Step::UidFound(found) => self.on_uid_found(found, out),
            Step::LoginAnswered(answer) => self.on_login_answered(answer, out),
            Step::TransferAnswered(grant) => self.on_transfer_answered(grant, out),
            Step::TunnelReady(ready) => self.on_tunnel_ready(ready, out),
        }
    }

    pub fn on_deadline(&mut self) -> Option<CloseReason> {
        self.deadline = None;
        match &self.phase {
            Phase::Rejected
            | Phase::AwaitLogin
            | Phase::LoggingIn
            | Phase::Opening { transfer: None, .. } => Some(CloseReason::LoginUnfinished),
            Phase::Transferring { .. } | Phase::Opening { transfer: Some(_), .. } => {
                transfer::transfer_failed()
            }
            _ => None,
        }
    }

    /// The client side is gone.
    ///
    /// Tells the game or node, then the session's lease drops.
    pub async fn on_closed(&mut self, handle: &SessionHandle, reason: CloseReason) {
        let pending = self.pending.take();
        self.closing.cancel();
        #[cfg(feature = "plugins")]
        self.raise_closed(handle);

        match std::mem::replace(&mut self.phase, Phase::Closed) {
            Phase::Routed { tunnel } => {
                let mut batch = OutboundBatch::default();
                batch.session_close(handle.id, reason);
                if let Err(error) = tunnel.send(batch) {
                    debug!("session close not sent to its game: {error}");
                }
            }
            Phase::Opening { grant, .. } => {
                let uid = logged_in_uid(handle);
                login::abort_login(&self.deps, &self.context, uid, grant.epoch).await;
            }
            Phase::LoggingIn | Phase::Transferring { .. } => {
                let (deps, context) = (self.deps.clone(), self.context.clone());
                let uid = logged_in_uid(handle);
                // Off the session, so a slow node cannot hold the gate's shutdown drain.
                self.deps.late_aborts.spawn(async move {
                    if let Some(grant) = late_grant(pending).await {
                        login::abort_login(&deps, &context, uid, grant.epoch).await;
                    }
                });
            }
            _ => {}
        }
    }

    fn on_other_packet(
        &mut self,
        packet: Packet,
        head: ClientHead,
        out: &mut Outbound<'_>,
    ) -> Option<CloseReason> {
        match &self.phase {
            Phase::Routed { tunnel } => {
                forward::to_game(tunnel, out.handle().id, &packet, head);
                None
            }
            Phase::LoggingIn | Phase::Opening { transfer: None, .. } => self.park(packet, head),
            _ => {
                static DROPPED: Throttle = Throttle::new();
                if let Some(count) = DROPPED.hit() {
                    let kind = packet.kind();
                    debug!("{kind:?} outside a routed session dropped ({count} so far)");
                }
                None
            }
        }
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// Never resolves while nothing is in flight.
    ///
    /// Dropping it keeps the step's progress.
    pub async fn next_step(&mut self) -> Step {
        match &mut self.pending {
            Some(pending) => {
                let step = pending.await;
                self.pending = None;
                step
            }
            None => std::future::pending().await,
        }
    }
}

/// The grant of a `login.begin` still in flight when the session closed, held pending by node.
async fn late_grant(pending: Option<StepFuture>) -> Option<Grant> {
    match pending?.await {
        Step::LoginAnswered(Ok(answer)) => login::grant(&answer),
        Step::TransferAnswered(grant) => grant,
        _ => None,
    }
}

/// Every phase past the token step has one.
fn logged_in_uid(handle: &SessionHandle) -> Uid {
    *handle
        .uid
        .get()
        .expect("the token step sets the uid before any login")
}

#[cfg(test)]
pub(crate) mod testing {
    use std::net::SocketAddr;
    use std::time::Instant as StdInstant;

    use open_shen_crypto::{SessionSeed, XorPad, session_pad};
    use open_shen_kcp::{Conv, Token};
    use open_shen_proto::Message;
    use open_shen_proto::Version;
    use open_shen_proto::game::PacketHead;
    use open_shen_transport::tunnel::{
        DEFAULT_MAX_HANDSHAKES, Tunnel, TunnelDialConfig, TunnelEvent, TunnelIdentity,
        TunnelListenConfig, TunnelListener,
    };
    use open_shen_transport::{
        BackendConfig, BrokerConfig, Delivery, Identity, InProcessBus, QueueGroup, Region, Route,
        Scope, ServiceKind,
    };
    use open_shen_types::AccountId;
    use tokio::sync::mpsc;
    use tokio::task::JoinHandle;
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::config::LimitsConfig;
    use crate::session::cipher::Cipher;
    use crate::session::table::SessionTable;
    use crate::session::testing::{REGION, keys, region_pad, shared};
    use crate::session::{DriverCmd, SessionCore, SessionInput, SessionTask};

    pub const UID: u32 = 10_001;
    pub const GATE: ServerId = ServerId::new(2).unwrap();
    pub const GAME: ServerId = ServerId::new(1).unwrap();
    pub const OTHER_GAME: ServerId = ServerId::new(3).unwrap();
    pub const KCP_TOKEN: Token = Token::new(0x1234_5678).unwrap();

    pub fn broker(bus: &InProcessBus, kind: ServiceKind, id: ServerId) -> Broker {
        let scope = Scope::Region(Region::new(REGION).unwrap());
        let identity = Identity::new(scope, kind, id).unwrap();
        Broker::in_process(bus, identity, &broker_config())
    }

    /// sdk's broker, in the global scope.
    pub fn sdk_broker(bus: &InProcessBus) -> Broker {
        let id = ServerId::new(1).unwrap();
        let identity = Identity::new(Scope::Global, ServiceKind::Sdk, id).unwrap();
        Broker::in_process(bus, identity, &broker_config())
    }

    fn broker_config() -> BrokerConfig {
        BrokerConfig {
            backend: BackendConfig::InProcess,
            request_timeout_ms: 1000,
            heartbeat_interval_ms: 5000,
            subscription_capacity: 64,
            connect_timeout_ms: 1000,
        }
    }

    pub fn deps(bus: &InProcessBus) -> (Arc<RoutingDeps>, mpsc::Receiver<(ServerId, TunnelEvent)>) {
        let gate = broker(bus, ServiceKind::Gate, GATE);
        let (connector, events) = TunnelConnector::new(gate.clone(), TunnelDialConfig::default());
        let deps = RoutingDeps::new(
            gate,
            connector,
            keys(),
            SeedRules::Official,
            Duration::from_millis(30_000),
            Duration::from_millis(30_000),
            false,
        );
        (Arc::new(deps), events)
    }

    /// Routing on a bus with no other server, for session tests that never reach a game.
    pub fn idle_routing() -> Routing {
        let bus = InProcessBus::new();
        Routing::new(deps(&bus).0)
    }

    /// Answers every request on `route` with `reply`, until the bus goes.
    pub async fn answer<Q, R>(
        broker: &Broker,
        route: Route<Q, R>,
        reply: impl Fn(Q) -> R + Send + 'static,
    ) -> JoinHandle<()>
    where
        Q: Message + Send + 'static,
        R: Message + Send + Sync + 'static,
    {
        let delivery = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let mut service = broker.serve(&route, delivery).await.unwrap();
        tokio::spawn(async move {
            while let Some(request) = service.next().await {
                let (message, _, _, responder) = request.into_parts();
                let _ = responder.reply(&reply(message)).await;
            }
        })
    }

    /// A game's tunnel listener on the bus, as `mem:dev/<id>`.
    pub async fn game_listener(bus: &InProcessBus, game: ServerId) -> TunnelListener {
        game_listener_at(bus, game, game.get()).await
    }

    /// A listener for `game` at `mem:dev/<slot>`, so a restarted game need not wait for the old.
    pub async fn game_listener_at(bus: &InProcessBus, game: ServerId, slot: u32) -> TunnelListener {
        let broker = broker(bus, ServiceKind::Game, game);
        let config = TunnelListenConfig {
            listen: format!("mem:{REGION}/{slot}"),
            advertise: None,
            max_handshakes: DEFAULT_MAX_HANDSHAKES,
        };
        let identity = TunnelIdentity::generate().unwrap();
        TunnelListener::start(&broker, &config, identity, CancellationToken::new())
            .await
            .unwrap()
    }

    pub async fn next_event(tunnel: &mut Tunnel) -> TunnelEvent {
        let wait = Duration::from_secs(5);
        tokio::time::timeout(wait, tunnel.rx.recv())
            .await
            .expect("a tunnel event within 5 s")
            .expect("the tunnel is open")
    }

    /// A session past its token step: uid, account and the combo token `combo` set.
    pub fn after_token(harness: &mut Harness) {
        harness.handle().uid.set(Uid(UID)).unwrap();
        harness.handle().account.set(AccountId(7)).unwrap();
        let response = GetPlayerTokenRsp {
            account_uid: "7".into(),
            ..GetPlayerTokenRsp::default()
        };
        harness.routing.issued = Some(Issued {
            token: "combo".into(),
            response: Box::new(response),
        });
        harness.routing.phase = Phase::AwaitLogin;
        harness.routing.deadline = Some(Instant::now() + Duration::from_secs(30));
    }

    pub fn login(token: &str) -> Packet {
        Packet::PlayerLoginReq(Box::new(PlayerLoginReq {
            token: token.into(),
            account_uid: "7".into(),
            ..PlayerLoginReq::default()
        }))
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Pad {
        Region,
        Session,
    }

    #[derive(Debug)]
    pub enum Sent {
        Packet(Packet, ClientSeq),
        CloseAfterFlush(CloseReason, StdInstant),
        Close,
    }

    /// One detected session with its routing, reading back what it queued.
    pub struct Harness {
        pub core: SessionCore,
        pub routing: Routing,
        pub commands: mpsc::Receiver<DriverCmd>,
        pub session_pad: Option<XorPad>,
        /// The pad each frame read back so far opened under.
        pub pads: Vec<Pad>,
    }

    impl Harness {
        pub fn new(deps: &Arc<RoutingDeps>) -> Self {
            let (shared, commands) = shared(LimitsConfig::default());
            let table = Arc::new(SessionTable::default());
            let peer = SocketAddr::from(([10, 1, 2, 3], 5000));
            let handle = table.insert(Conv::new(77).unwrap(), peer, mpsc::channel(8).0);
            handle.version.set(Version::V72).unwrap();
            handle.kcp_token.set(KCP_TOKEN).unwrap();
            let core = SessionCore::new(shared, handle);
            Self {
                core,
                routing: Routing::new(deps.clone()),
                commands,
                session_pad: None,
                pads: Vec::new(),
            }
        }

        pub fn handle(&self) -> &SessionHandle {
            &self.core.handle
        }

        /// Runs the session task over this session.
        ///
        /// Its inbox, the driver's end and the task.
        pub fn spawn(
            self,
        ) -> (
            mpsc::Sender<SessionInput>,
            mpsc::Receiver<DriverCmd>,
            JoinHandle<()>,
        ) {
            let (inbox, receiver) = mpsc::channel(8);
            let task = SessionTask::new(self.core, receiver, self.routing);
            let task = tokio::spawn(task.run(CancellationToken::new()));
            (inbox, self.commands, task)
        }

        pub fn client(&mut self, packet: Packet, client_seq: ClientSeq) -> Option<CloseReason> {
            let head = ClientHead { seq: client_seq, sent_ms: None, rtt_ms: None };
            self.client_with(packet, head)
        }

        pub fn client_with(&mut self, packet: Packet, head: ClientHead) -> Option<CloseReason> {
            let mut out = Outbound::new(&mut self.core);
            self.routing.on_client_packet(packet, head, &mut out)
        }

        pub fn tunnel(&mut self, input: TunnelInput) -> Option<CloseReason> {
            let mut out = Outbound::new(&mut self.core);
            self.routing.on_tunnel(input, &mut out)
        }

        pub fn step_with(&mut self, step: Step) -> Option<CloseReason> {
            let mut out = Outbound::new(&mut self.core);
            self.routing.on_step(step, &mut out)
        }

        /// Runs the step in flight, failing the test if none finishes within 10 s.
        pub async fn step(&mut self) -> Option<CloseReason> {
            let wait = Duration::from_secs(10);
            let step = tokio::time::timeout(wait, self.routing.next_step())
                .await
                .expect("a step within 10 s");
            self.step_with(step)
        }

        pub fn has_pending(&self) -> bool {
            self.routing.pending.is_some()
        }

        pub async fn sent(&mut self) -> Vec<Sent> {
            self.core.flush_queued().await.unwrap();
            let mut sent = Vec::new();
            while let Ok(command) = self.commands.try_recv() {
                sent.push(match command {
                    DriverCmd::Send { message, .. } => self.open(message),
                    DriverCmd::CloseAfterFlush { reason, deadline, .. } => {
                        Sent::CloseAfterFlush(reason, deadline)
                    }
                    DriverCmd::Close { .. } => Sent::Close,
                });
            }
            sent
        }

        pub async fn packets(&mut self) -> Vec<(Packet, ClientSeq)> {
            let sent = self.sent().await;
            let packets = sent.into_iter().filter_map(|sent| match sent {
                Sent::Packet(packet, client_seq) => Some((packet, client_seq)),
                _ => None,
            });
            packets.collect()
        }

        fn open(&mut self, message: Vec<u8>) -> Sent {
            let limits = LimitsConfig::default();
            let mut pads = vec![(Pad::Region, region_pad())];
            pads.extend(self.session_pad.clone().map(|pad| (Pad::Session, pad)));
            for (name, pad) in pads {
                let mut copy = message.clone();
                let Ok(frame) = Cipher::new(pad).open(&mut copy, &limits) else {
                    continue;
                };
                self.pads.push(name);
                let head = PacketHead::decode(frame.head).unwrap();
                let packet = Version::V72.decode(frame.cmd_id, frame.body).unwrap();
                if let Packet::GetPlayerTokenRsp(response) = &packet
                    && response.secret_key_seed != 0
                {
                    let seed = SessionSeed(response.secret_key_seed);
                    self.session_pad = Some(session_pad(seed));
                }
                return Sent::Packet(packet, ClientSeq(head.client_sequence_id));
            }
            panic!("a queued frame opens under neither the region nor the session pad");
        }
    }
}
