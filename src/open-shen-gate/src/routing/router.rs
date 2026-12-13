//! The tunnel routers: each hands its sessions' game frames to them, fan-out per version.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use bytes::Bytes;
use metrics::{counter, gauge};
#[cfg(feature = "plugins")]
use open_shen_plugin_host::wit::packets::Direction;
use open_shen_proto::{MessageKind, Packet, Version};
use open_shen_transport::catalogue::node;
use open_shen_transport::proto::ServerUnreachableNotify;
use open_shen_transport::tunnel::{FrameFlags, LostReason, SessionId, TunnelEvent};
use open_shen_transport::{Broker, Context, ServerId, ServiceKind};
#[cfg(feature = "plugins")]
use open_shen_types::ClientSeq;
use open_shen_types::CloseReason;
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TrySendError;
use tokio::task::JoinSet;
use tokio::time::{Duration, MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, trace, warn};

use crate::metrics::{ROUTER_QUEUE, TUNNEL_LOST};
use crate::routing::token::broker_failed;
use crate::routing::{RoutingDeps, TunnelInput};
use crate::session::outbound::count_left_out;
use crate::session::table::{SessionHandle, SessionTable};
use crate::session::{DriverCmd, Drivers, SessionInput};
use crate::throttle::Throttle;

type GameEvent = (ServerId, TunnelEvent);

/// What a router reads: a tunnel event, a `Lost` with the routers yet to deliver it.
pub(crate) struct Routed {
    game: ServerId,
    event: TunnelEvent,
    /// None with one router. The last router to deliver the `Lost` forgets and reports it.
    lost_left: Option<Arc<AtomicUsize>>,
}

impl From<GameEvent> for Routed {
    fn from((game, event): GameEvent) -> Self {
        Self { game, event, lost_left: None }
    }
}

const ROUTER_CAPACITY: usize = 4096;
const QUEUE_SAMPLE: Duration = Duration::from_secs(1);

/// Never awaits on the event path, so one slow session cannot stall the tunnels.
pub(crate) struct Router {
    deps: Arc<RoutingDeps>,
    table: Arc<SessionTable>,
    driver: Drivers,
    /// Serves the sessions with `router_of(session, routers) == index`.
    index: usize,
    routers: usize,
    /// Unreachable reports in flight, published off the event path.
    reports: JoinSet<()>,
}

/// With one router it reads the tunnels itself, else a dispatcher splits them by session.
pub(crate) fn spawn_routers(
    background: &mut JoinSet<()>,
    router: impl Fn(usize) -> Router,
    routers: usize,
    events: mpsc::Receiver<GameEvent>,
    stop: &CancellationToken,
) {
    if routers == 1 {
        background.spawn(router(0).run(events, stop.clone()));
        return;
    }

    let mut senders = Vec::with_capacity(routers);
    for index in 0..routers {
        let (sender, receiver) = mpsc::channel(ROUTER_CAPACITY);
        background.spawn(router(index).run(receiver, stop.clone()));
        senders.push(sender);
    }

    background.spawn(dispatch(events, senders, stop.clone()));
}

/// Hands each event to the router of its session until `stop` or a router is gone.
async fn dispatch(
    mut events: mpsc::Receiver<GameEvent>,
    routers: Vec<mpsc::Sender<Routed>>,
    stop: CancellationToken,
) {
    loop {
        let event = tokio::select! {
            () = stop.cancelled() => return,
            event = events.recv() => event,
        };

        let Some((game, event)) = event else {
            return;
        };

        let lost_left = matches!(event, TunnelEvent::Lost(_))
            .then(|| Arc::new(AtomicUsize::new(routers.len())));

        // Awaited: a router that falls behind holds the tunnels back, as the one router did.
        for (router, event) in split(event, routers.len()) {
            let routed = Routed { game, event, lost_left: lost_left.clone() };
            if routers[router].send(routed).await.is_err() {
                error!("tunnel router {router} is gone, no session hears its game from now on");
                return;
            }
        }
    }
}

/// `(router, event)` pairs: a fan-out split by session, a lost tunnel to every router.
fn split(event: TunnelEvent, routers: usize) -> Vec<(usize, TunnelEvent)> {
    let session = match &event {
        TunnelEvent::Frame { session, .. }
        | TunnelEvent::Closed { session, .. }
        | TunnelEvent::Transfer { session, .. } => *session,
        TunnelEvent::Fanout { .. } => return split_fanout(event, routers),
        TunnelEvent::Lost(reason) => {
            let reason = *reason;
            return (0..routers)
                .map(|router| (router, TunnelEvent::Lost(reason)))
                .collect();
        }
        TunnelEvent::GoAway | TunnelEvent::Opened { .. } => return vec![(0, event)],
    };

    vec![(router_of(session, routers), event)]
}

/// One fan-out per router that serves any of its sessions, sharing the body.
fn split_fanout(event: TunnelEvent, routers: usize) -> Vec<(usize, TunnelEvent)> {
    let TunnelEvent::Fanout { sessions, kind, flags, body } = event else {
        unreachable!("split hands over fan-outs only");
    };

    let mut shares = vec![Vec::new(); routers];
    for &session in sessions.iter() {
        shares[router_of(session, routers)].push(session);
    }

    let mut split = Vec::new();
    for (router, share) in shares.into_iter().enumerate() {
        if share.is_empty() {
            continue;
        }

        let sessions = share.into();
        let body = body.clone();
        split.push((router, TunnelEvent::Fanout { sessions, kind, flags, body }));
    }

    split
}

fn router_of(session: SessionId, routers: usize) -> usize {
    session.get() as usize % routers
}

impl Router {
    pub fn new(
        deps: Arc<RoutingDeps>,
        table: Arc<SessionTable>,
        driver: Drivers,
        index: usize,
        routers: usize,
    ) -> Self {
        Self {
            deps,
            table,
            driver,
            index,
            routers,
            reports: JoinSet::new(),
        }
    }

    pub async fn run<E: Into<Routed>>(
        mut self,
        mut events: mpsc::Receiver<E>,
        stop: CancellationToken,
    ) {
        let mut sample = interval(QUEUE_SAMPLE);
        sample.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let depth = gauge!(ROUTER_QUEUE, "router" => self.index.to_string());
        loop {
            tokio::select! {
                () = stop.cancelled() => return,
                event = events.recv() => match event {
                    Some(event) => self.route(event.into()),
                    None => return,
                },
                Some(_) = self.reports.join_next(), if !self.reports.is_empty() => {}
                _ = sample.tick() => depth.set(events.len() as f64),
            }
        }
    }

    fn route(&mut self, routed: Routed) {
        let Routed { game, event, lost_left } = routed;
        match event {
            TunnelEvent::Lost(reason) => self.lost(game, reason, lost_left.as_deref()),
            event => self.handle(game, event),
        }
    }

    fn handle(&mut self, game: ServerId, event: TunnelEvent) {
        match event {
            TunnelEvent::Frame { session, kind, client_seq, flags, body, .. } => {
                let input = TunnelInput::Frame { kind, client_seq, body, flags };
                self.deliver_to(game, session, input);
            }
            TunnelEvent::Fanout { sessions, kind, flags, body } => {
                self.fanout(game, &sessions, kind, flags, &body)
            }
            TunnelEvent::Closed { session, reason } => {
                self.deliver_to(game, session, TunnelInput::Closed(reason));
            }
            TunnelEvent::Transfer { session, transfer } => {
                self.deliver_to(game, session, TunnelInput::Transfer(transfer));
            }
            TunnelEvent::GoAway => info!("game {} is draining", game.get()),
            TunnelEvent::Lost(reason) => self.lost(game, reason, None),
            TunnelEvent::Opened { session, .. } => {
                debug!(
                    "session open from game {} for {session:?} ignored",
                    game.get()
                );
            }
        }
    }

    /// Drops a frame for a session that left `game`: it crossed a transfer.
    fn deliver_to(&self, game: ServerId, session: SessionId, input: TunnelInput) {
        match self.table.get(session) {
            Some(handle) if handle.game() == Some(game) => self.deliver(&handle, input),
            _ => trace!("frame from game {} for {session:?} dropped", game.get()),
        }
    }

    fn fanout(
        &self,
        game: ServerId,
        sessions: &[SessionId],
        kind: MessageKind,
        flags: FrameFlags,
        body: &Bytes,
    ) {
        #[cfg(feature = "plugins")]
        if let Some(plugins) = &self.deps.plugins
            && plugins.hears(Direction::ToClient, kind)
        {
            // Hooked per session, so each worker sees the copy its own session gets.
            for handle in fanout_groups(&self.table, game, sessions)
                .into_iter()
                .flat_map(|(_, handles)| handles)
            {
                let input = TunnelInput::Frame {
                    kind,
                    client_seq: ClientSeq::NONE,
                    body: body.clone(),
                    flags,
                };
                self.deliver(&handle, input);
            }
            return;
        }

        let packet = match Packet::decode_base(kind, body) {
            Ok(packet) => packet,
            Err(error) => {
                static UNDECODABLE: Throttle = Throttle::new();
                if let Some(count) = UNDECODABLE.hit() {
                    warn!("undecodable {kind:?} fan-out ({count} so far): {error}");
                }
                return;
            }
        };

        for (version, handles) in fanout_groups(&self.table, game, sessions) {
            count_left_out(&packet, version);
            let mut encoded = Vec::new();
            let cmd_id = match version.encode(&packet, &mut encoded) {
                Ok(cmd_id) => cmd_id,
                Err(error) => {
                    debug!("{kind:?} fan-out not sent to {version:?}: {error}");
                    continue;
                }
            };

            let body = Bytes::from(encoded);
            for handle in handles {
                let input = TunnelInput::Encoded { cmd_id, body: body.clone(), flags };
                self.deliver(&handle, input);
            }
        }
    }

    /// The last router to deliver it forgets and reports it, so a stale `Lost` can't kick a new dial.
    fn lost(&mut self, game: ServerId, reason: LostReason, left: Option<&AtomicUsize>) {
        for handle in self.table.snapshot() {
            if handle.game() == Some(game) && router_of(handle.id, self.routers) == self.index {
                self.deliver(&handle, TunnelInput::Lost);
            }
        }

        if left.is_some_and(|left| left.fetch_sub(1, Ordering::AcqRel) > 1) {
            return;
        }

        counter!(TUNNEL_LOST).increment(1);
        warn!("tunnel to game {} lost: {reason:?}", game.get());

        let Some(tunnel) = self.deps.forget_lost(game) else {
            return;
        };

        if matches!(reason, LostReason::PeerClosed | LostReason::LocalClose) {
            return;
        }

        let incarnation = tunnel.peer().incarnation.get();
        let broker = self.deps.broker.clone();
        self.reports.spawn(async move {
            report_unreachable(&broker, &Context::new_trace(), game, incarnation).await;
        });
    }

    /// A full inbox closes the session: it cannot keep up with its game.
    fn deliver(&self, handle: &SessionHandle, input: TunnelInput) {
        match handle.inbox.try_send(SessionInput::Tunnel(input)) {
            Ok(()) | Err(TrySendError::Closed(_)) => {}
            Err(TrySendError::Full(_)) => {
                static FULL: Throttle = Throttle::new();
                if let Some(count) = FULL.hit() {
                    let id = handle.id.get();
                    warn!("session {id} cannot keep up with its game, closing ({count} so far)");
                }

                let close = DriverCmd::Close { conv: handle.conv, reason: CloseReason::WaitSndMax };
                if self.driver.for_conv(handle.conv).try_send(close).is_err() {
                    debug!(
                        "udp task busy, session {} closes on its own",
                        handle.id.get()
                    );
                }
            }
        }
    }
}

/// The live sessions of `game` among `targets`, grouped by version so each is encoded once.
pub(crate) fn fanout_groups(
    table: &SessionTable,
    game: ServerId,
    targets: &[SessionId],
) -> Vec<(Version, Vec<Arc<SessionHandle>>)> {
    let mut groups: Vec<(Version, Vec<Arc<SessionHandle>>)> = Vec::new();
    for session in targets {
        let Some(handle) = table.get(*session) else {
            continue;
        };

        let Some(version) = handle.version.get().copied() else {
            continue;
        };

        if handle.game() != Some(game) {
            continue;
        }

        match groups.iter_mut().find(|(grouped, _)| *grouped == version) {
            Some((_, handles)) => handles.push(handle),
            None => groups.push((version, vec![handle])),
        }
    }

    groups
}

/// `incarnation` 0 asks node to probe whichever incarnation it has registered for `game`.
pub(crate) async fn report_unreachable(
    broker: &Broker,
    context: &Context,
    game: ServerId,
    incarnation: u64,
) {
    static FAILED: Throttle = Throttle::new();
    let report = ServerUnreachableNotify {
        kind: ServiceKind::Game as u32,
        server_id: game.get(),
        incarnation,
        ..ServerUnreachableNotify::default()
    };

    let route = broker.topic(&node::SERVER_UNREACHABLE);
    if let Err(error) = broker.publish(&route, &report, context).await {
        broker_failed(&FAILED, &error);
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::time::Duration;

    use open_shen_kcp::Conv;
    use open_shen_proto::game::combat_invoke_entry::CombatData;
    use open_shen_proto::game::{CombatInvocationsNotify, CombatInvokeEntry, CombatTypeArgument};
    use open_shen_transport::proto::TunnelSessionTransfer;
    use open_shen_transport::tunnel::{TunnelListener, TunnelTx};
    use open_shen_transport::{Delivery, InProcessBus, QueueGroup, Subscription};
    use open_shen_types::ClientSeq;

    use super::*;
    use crate::metrics::RAW_INVOKE_DROPPED;
    use crate::metrics::testing::Counters;
    use crate::routing::testing::{
        GAME, Harness, OTHER_GAME, broker, deps, game_listener, game_listener_at,
    };
    use crate::routing::{Phase, RoutingDeps};
    use crate::session::table::SessionLease;

    struct Setup {
        router: Router,
        table: Arc<SessionTable>,
        commands: mpsc::Receiver<DriverCmd>,
    }

    fn setup(bus: &InProcessBus) -> Setup {
        let (deps, _events) = deps(bus);
        let table = Arc::new(SessionTable::default());
        let (driver, commands) = mpsc::channel(8);
        let router = Router::new(deps, table.clone(), driver.into(), 0, 1);
        Setup { router, table, commands }
    }

    fn session(
        table: &Arc<SessionTable>,
        game: Option<ServerId>,
        capacity: usize,
    ) -> (SessionLease, mpsc::Receiver<SessionInput>) {
        let (inbox, receiver) = mpsc::channel(capacity);
        let peer = SocketAddr::from(([127, 0, 0, 1], 5000));
        let lease = table.insert(Conv::new(9).unwrap(), peer, inbox);
        lease.version.set(Version::V72).unwrap();
        lease.set_game(game);
        (lease, receiver)
    }

    fn frame(session: SessionId) -> TunnelEvent {
        let mut body = Vec::new();
        Packet::PingRsp(Box::default()).encode_base(&mut body);
        TunnelEvent::Frame {
            session,
            kind: MessageKind::PingRsp,
            client_seq: ClientSeq(4),
            flags: FrameFlags::BATCH_END,
            body: body.into(),
            sent_ms: None,
            rtt_ms: None,
        }
    }

    fn tunnel_input(receiver: &mut mpsc::Receiver<SessionInput>) -> Option<TunnelInput> {
        match receiver.try_recv() {
            Ok(SessionInput::Tunnel(input)) => Some(input),
            Ok(_) => panic!("not a tunnel input"),
            Err(_) => None,
        }
    }

    #[tokio::test]
    async fn frame_for_a_session_routed_elsewhere_is_dropped() {
        let bus = InProcessBus::new();
        let mut setup = setup(&bus);
        let (elsewhere, mut elsewhere_inbox) = session(&setup.table, Some(OTHER_GAME), 4);
        let (transferring, mut transferring_inbox) = session(&setup.table, None, 4);
        setup.router.handle(GAME, frame(elsewhere.id));
        setup.router.handle(GAME, frame(transferring.id));
        assert!(tunnel_input(&mut elsewhere_inbox).is_none());
        assert!(tunnel_input(&mut transferring_inbox).is_none());
    }

    #[tokio::test]
    async fn frame_for_a_session_on_that_game_reaches_it() {
        let bus = InProcessBus::new();
        let mut setup = setup(&bus);
        let (here, mut inbox) = session(&setup.table, Some(GAME), 4);
        setup.router.handle(GAME, frame(here.id));
        let Some(TunnelInput::Frame { kind, client_seq, .. }) = tunnel_input(&mut inbox) else {
            panic!("no frame delivered");
        };
        assert_eq!((kind, client_seq), (MessageKind::PingRsp, ClientSeq(4)));
    }

    #[tokio::test]
    async fn closes_and_transfers_reach_the_session_like_frames() {
        let bus = InProcessBus::new();
        let mut setup = setup(&bus);
        let (here, mut inbox) = session(&setup.table, Some(GAME), 4);
        let closed = TunnelEvent::Closed { session: here.id, reason: CloseReason::ServerKick };
        setup.router.handle(GAME, closed);
        let transfer = TunnelEvent::Transfer {
            session: here.id,
            transfer: TunnelSessionTransfer::default(),
        };
        setup.router.handle(GAME, transfer);
        assert!(matches!(
            tunnel_input(&mut inbox),
            Some(TunnelInput::Closed(CloseReason::ServerKick))
        ));
        assert!(matches!(
            tunnel_input(&mut inbox),
            Some(TunnelInput::Transfer(_))
        ));
    }

    #[tokio::test]
    async fn fanout_is_encoded_once_per_distinct_version() {
        let bus = InProcessBus::new();
        let setup = setup(&bus);
        let (first, _first_inbox) = session(&setup.table, Some(GAME), 4);
        let (second, _second_inbox) = session(&setup.table, Some(GAME), 4);
        let (elsewhere, _elsewhere_inbox) = session(&setup.table, Some(OTHER_GAME), 4);
        let gone = SessionId::new(999).unwrap();
        let targets = [first.id, second.id, elsewhere.id, gone];
        let groups = fanout_groups(&setup.table, GAME, &targets);
        let [(version, members)] = &groups[..] else {
            panic!("expected one version group, got {}", groups.len());
        };
        assert_eq!(*version, Version::V72);
        let mut ids: Vec<_> = members.iter().map(|handle| handle.id).collect();
        ids.sort();
        assert_eq!(ids, [first.id, second.id]);
    }

    /// An argument no schema maps, so its bytes stay raw and tagged with `origin`.
    fn raw_combat(origin: u16) -> CombatInvokeEntry {
        CombatInvokeEntry {
            combat_data: CombatData::Raw {
                argument: CombatTypeArgument(9999),
                origin,
                bytes: vec![0x08, 0x01],
            },
            ..Default::default()
        }
    }

    fn combat_fanout(sessions: &[SessionId]) -> TunnelEvent {
        let packet = Packet::CombatInvocationsNotify(Box::new(CombatInvocationsNotify {
            invoke_list: vec![raw_combat(72), raw_combat(70)],
            ..Default::default()
        }));
        let mut body = Vec::new();
        packet.encode_base(&mut body);
        TunnelEvent::Fanout {
            sessions: sessions.into(),
            kind: MessageKind::CombatInvocationsNotify,
            flags: FrameFlags::BATCH_END,
            body: body.into(),
        }
    }

    #[tokio::test]
    async fn raw_invoke_entries_reach_same_version_receivers_only() {
        let bus = InProcessBus::new();
        let mut setup = setup(&bus);
        let (here, mut inbox) = session(&setup.table, Some(GAME), 4);
        setup.router.handle(GAME, combat_fanout(&[here.id]));
        let Some(TunnelInput::Encoded { cmd_id, body, .. }) = tunnel_input(&mut inbox) else {
            panic!("no encoded fan-out delivered");
        };
        let Packet::CombatInvocationsNotify(notify) = Version::V72.decode(cmd_id, &body).unwrap()
        else {
            panic!("not a CombatInvocationsNotify");
        };
        let [entry] = &notify.invoke_list[..] else {
            panic!(
                "expected only the v72 entry, got {}",
                notify.invoke_list.len()
            );
        };
        assert!(matches!(
            entry.combat_data,
            CombatData::Raw { origin: 72, .. }
        ));
    }

    #[cfg(feature = "plugins")]
    #[tokio::test]
    async fn a_hooked_fanout_kind_reaches_each_session_as_its_own_frame() {
        use crate::plugin::testing::Fixtures;

        let read = ["packet.read.combat_invocations_notify"];
        let fixtures = Fixtures::new("fanout").add(
            "rules",
            "packet_rules",
            &read,
            "pass combat_invocations_notify",
        );
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let deps = Arc::into_inner(deps).unwrap().with_plugins(fixtures.load());
        let table = Arc::new(SessionTable::default());
        let (driver, _commands) = mpsc::channel(8);
        let mut router = Router::new(Arc::new(deps), table.clone(), driver.into(), 0, 1);
        let (first, mut first_inbox) = session(&table, Some(GAME), 4);
        let (second, mut second_inbox) = session(&table, Some(GAME), 4);

        router.handle(GAME, combat_fanout(&[first.id, second.id]));

        for inbox in [&mut first_inbox, &mut second_inbox] {
            let input = tunnel_input(inbox);
            assert!(
                matches!(
                    input,
                    Some(TunnelInput::Frame { kind: MessageKind::CombatInvocationsNotify, .. })
                ),
                "{input:?}"
            );
        }
    }

    #[tokio::test]
    async fn fanout_counts_left_out_raw_entries_once_per_version() {
        let bus = InProcessBus::new();
        let mut setup = setup(&bus);
        let (first, _first_inbox) = session(&setup.table, Some(GAME), 4);
        let (second, _second_inbox) = session(&setup.table, Some(GAME), 4);
        let counters = Counters::default();
        let event = combat_fanout(&[first.id, second.id]);
        metrics::with_local_recorder(&counters, || setup.router.handle(GAME, event));
        let labels = [("version", Version::V72.name()), ("argument", "unknown")];
        assert_eq!(counters.get(RAW_INVOKE_DROPPED, &labels), 1);
    }

    #[tokio::test]
    async fn lost_tunnel_closes_only_its_sessions() {
        let bus = InProcessBus::new();
        let mut setup = setup(&bus);
        let (_here, mut here_inbox) = session(&setup.table, Some(GAME), 4);
        let (_elsewhere, mut elsewhere_inbox) = session(&setup.table, Some(OTHER_GAME), 4);
        setup.router.handle(GAME, TunnelEvent::Lost(LostReason::Io));
        assert!(matches!(
            tunnel_input(&mut here_inbox),
            Some(TunnelInput::Lost)
        ));
        assert!(tunnel_input(&mut elsewhere_inbox).is_none());
    }

    #[tokio::test]
    async fn a_tunnel_lost_without_go_away_is_reported_unreachable_with_its_incarnation() {
        let bus = InProcessBus::new();
        let mut setup = setup(&bus);
        let node = broker(&bus, ServiceKind::Node, ServerId::new(9).unwrap());
        let delivery = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let route = node.topic(&node::SERVER_UNREACHABLE);
        let mut reports = node.subscribe(&route, delivery).await.unwrap();
        let _listener = game_listener(&bus, GAME).await;
        let tunnel = setup.router.deps.tunnel(GAME).await.unwrap();
        let incarnation = tunnel.peer().incarnation.get();
        tunnel.close();
        setup.router.handle(GAME, TunnelEvent::Lost(LostReason::Io));
        let wait = Duration::from_secs(5);
        let report = tokio::time::timeout(wait, reports.next())
            .await
            .unwrap()
            .unwrap();
        let ServerUnreachableNotify { kind, server_id, incarnation: reported, .. } = report.message;
        assert_eq!((kind, server_id), (ServiceKind::Game as u32, GAME.get()));
        assert_eq!(reported, incarnation);
        assert!(setup.router.deps.tunnels()[&GAME].tunnels.is_empty());
    }

    /// A closed tunnel to `GAME` and the open one the connector redialed before its `Lost`.
    async fn redialed(deps: &RoutingDeps) -> (TunnelTx, TunnelTx) {
        let old = deps.tunnel(GAME).await.unwrap();
        old.close();
        tokio::time::sleep(Duration::from_secs(1)).await;
        let new = deps.tunnel(GAME).await.unwrap();
        assert!(old.is_closed() && !new.is_closed());
        (old, new)
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_for_a_replaced_tunnel_leaves_sessions_on_the_open_one() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let _listener = game_listener(&bus, GAME).await;
        let (old, new) = redialed(&deps).await;
        let mut on_new = Harness::new(&deps);
        on_new.routing.phase = Phase::Routed { tunnel: new };
        assert_eq!(on_new.tunnel(TunnelInput::Lost), None);
        assert!(matches!(on_new.routing.phase, Phase::Routed { .. }));
        let mut on_old = Harness::new(&deps);
        on_old.routing.phase = Phase::Routed { tunnel: old };
        assert_eq!(
            on_old.tunnel(TunnelInput::Lost),
            Some(CloseReason::ServerShutdown)
        );
    }

    async fn unreachable_reports(bus: &InProcessBus) -> Subscription<ServerUnreachableNotify> {
        let node = broker(bus, ServiceKind::Node, ServerId::new(9).unwrap());
        let delivery = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let route = node.topic(&node::SERVER_UNREACHABLE);
        node.subscribe(&route, delivery).await.unwrap()
    }

    async fn next_report(reports: &mut Subscription<ServerUnreachableNotify>) -> Option<u64> {
        let wait = Duration::from_secs(5);
        let report = tokio::time::timeout(wait, reports.next()).await.ok()?;
        Some(report.unwrap().message.incarnation)
    }

    /// A closed tunnel to `GAME`, then the open one to the restarted game behind the listener.
    async fn restarted(
        bus: &InProcessBus,
        deps: &RoutingDeps,
    ) -> (TunnelTx, TunnelTx, TunnelListener) {
        let first = game_listener(bus, GAME).await;
        let old = deps.tunnel(GAME).await.unwrap();
        old.close();
        drop(first);
        let second = game_listener_at(bus, GAME, 42).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        let new = deps.tunnel(GAME).await.unwrap();
        assert_ne!(old.peer().incarnation, new.peer().incarnation);
        (old, new, second)
    }

    #[tokio::test(start_paused = true)]
    async fn a_late_lost_reports_only_the_closed_tunnel() {
        let bus = InProcessBus::new();
        let mut setup = setup(&bus);
        let mut reports = unreachable_reports(&bus).await;
        let (old, new, _listener) = restarted(&bus, &setup.router.deps).await;
        setup.router.handle(GAME, TunnelEvent::Lost(LostReason::Io));
        let old_incarnation = old.peer().incarnation.get();
        assert_eq!(next_report(&mut reports).await, Some(old_incarnation));
        assert_eq!(next_report(&mut reports).await, None);
        let tunnels = setup.router.deps.tunnels();
        let [current] = &tunnels[&GAME].tunnels[..] else {
            panic!("expected only the redialed tunnel left");
        };
        assert_eq!(current.peer().incarnation, new.peer().incarnation);
    }

    #[tokio::test(start_paused = true)]
    async fn each_lost_reports_only_its_own_tunnel() {
        let bus = InProcessBus::new();
        let mut setup = setup(&bus);
        let mut reports = unreachable_reports(&bus).await;
        let (_old, new, _listener) = restarted(&bus, &setup.router.deps).await;
        new.close();
        setup
            .router
            .handle(GAME, TunnelEvent::Lost(LostReason::PeerClosed));
        setup.router.handle(GAME, TunnelEvent::Lost(LostReason::Io));
        let new_incarnation = new.peer().incarnation.get();
        assert_eq!(next_report(&mut reports).await, Some(new_incarnation));
        assert_eq!(next_report(&mut reports).await, None);
        assert!(setup.router.deps.tunnels()[&GAME].tunnels.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_for_a_downed_tunnel_leaves_the_redials_report() {
        let bus = InProcessBus::new();
        let mut setup = setup(&bus);
        let mut reports = unreachable_reports(&bus).await;
        let deps = setup.router.deps.clone();
        let first = game_listener(&bus, GAME).await;
        let downed = deps.tunnel(GAME).await.unwrap();
        let incarnation = downed.peer().incarnation.get();
        for tunnel in deps.down_tunnels(GAME, incarnation).unwrap() {
            tunnel.close();
        }
        drop(first);
        let _second = game_listener_at(&bus, GAME, 42).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        let redial = deps.tunnel(GAME).await.unwrap();
        redial.close();
        setup
            .router
            .handle(GAME, TunnelEvent::Lost(LostReason::LocalClose));
        setup.router.handle(GAME, TunnelEvent::Lost(LostReason::Io));
        let redial_incarnation = redial.peer().incarnation.get();
        assert_eq!(next_report(&mut reports).await, Some(redial_incarnation));
    }

    #[tokio::test(start_paused = true)]
    async fn a_tunnel_is_remembered_once_and_never_after_it_closed() {
        let bus = InProcessBus::new();
        let (deps, _events) = deps(&bus);
        let _listener = game_listener(&bus, GAME).await;
        let tunnel = deps.tunnel(GAME).await.unwrap();
        deps.remember(GAME, &tunnel);
        assert_eq!(deps.tunnels()[&GAME].tunnels.len(), 1);
        tunnel.close();
        deps.remember(GAME, &tunnel);
        assert_eq!(deps.tunnels()[&GAME].tunnels.len(), 1);
        assert!(deps.forget_lost(GAME).is_some());
        deps.remember(GAME, &tunnel);
        assert!(deps.tunnels()[&GAME].tunnels.is_empty());
    }

    #[tokio::test]
    async fn full_inbox_closes_with_wait_snd_max() {
        let bus = InProcessBus::new();
        let mut setup = setup(&bus);
        let (here, _inbox) = session(&setup.table, Some(GAME), 1);
        setup.router.handle(GAME, frame(here.id));
        setup.router.handle(GAME, frame(here.id));
        let Ok(DriverCmd::Close { conv, reason }) = setup.commands.try_recv() else {
            panic!("no close for the full session");
        };
        assert_eq!((conv, reason), (here.conv, CloseReason::WaitSndMax));
    }

    fn three_routers(deps: &Arc<RoutingDeps>, table: &Arc<SessionTable>) -> Vec<Router> {
        (0..3)
            .map(|index| {
                let (driver, _commands) = mpsc::channel(8);
                Router::new(deps.clone(), table.clone(), driver.into(), index, 3)
            })
            .collect()
    }

    /// Three routers over one table, handed `event` the way the dispatcher splits it.
    fn split_across_three(bus: &InProcessBus, table: &Arc<SessionTable>, event: TunnelEvent) {
        let (deps, _events) = deps(bus);
        let mut routers = three_routers(&deps, table);
        let lost_left = Some(Arc::new(AtomicUsize::new(3)));
        for (router, event) in split(event, routers.len()) {
            let lost_left = lost_left.clone();
            routers[router].route(Routed { game: GAME, event, lost_left });
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_tunnel_is_forgotten_and_counted_once_the_last_router_delivered_it() {
        let bus = InProcessBus::new();
        let table = Arc::new(SessionTable::default());
        let (deps, _events) = deps(&bus);
        let _listener = game_listener(&bus, GAME).await;
        deps.tunnel(GAME).await.unwrap().close();
        let mut routers = three_routers(&deps, &table);
        let counters = Counters::default();
        let lost_left = Some(Arc::new(AtomicUsize::new(3)));
        for router in [0, 2, 1] {
            assert_eq!(deps.tunnels()[&GAME].tunnels.len(), 1);
            assert_eq!(counters.get(TUNNEL_LOST, &[]), 0);
            let event = TunnelEvent::Lost(LostReason::PeerClosed);
            let routed = Routed { game: GAME, event, lost_left: lost_left.clone() };
            metrics::with_local_recorder(&counters, || routers[router].route(routed));
        }
        assert_eq!(counters.get(TUNNEL_LOST, &[]), 1);
        assert!(deps.tunnels()[&GAME].tunnels.is_empty());
    }

    #[tokio::test]
    async fn the_dispatcher_hands_a_lost_to_every_router_with_one_shared_tally() {
        let (events, receiver) = mpsc::channel(8);
        let (senders, mut receivers): (Vec<_>, Vec<_>) = (0..2).map(|_| mpsc::channel(8)).unzip();
        let task = tokio::spawn(dispatch(receiver, senders, CancellationToken::new()));
        events
            .send((GAME, TunnelEvent::Lost(LostReason::Io)))
            .await
            .unwrap();
        drop(events);
        task.await.unwrap();

        let tallies: Vec<Arc<AtomicUsize>> = receivers
            .iter_mut()
            .map(|receiver| receiver.try_recv().unwrap().lost_left.unwrap())
            .collect();
        assert!(Arc::ptr_eq(&tallies[0], &tallies[1]));
        assert_eq!(tallies[0].load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn a_fanout_over_sessions_on_several_routers_reaches_each_once() {
        let bus = InProcessBus::new();
        let table = Arc::new(SessionTable::default());
        let sessions: Vec<_> = (0..7).map(|_| session(&table, Some(GAME), 4)).collect();
        let targets: Vec<SessionId> = sessions.iter().map(|(lease, _)| lease.id).collect();
        let owners: Vec<usize> = targets.iter().map(|&id| router_of(id, 3)).collect();
        assert!((0..3).all(|router| owners.contains(&router)), "{owners:?}");

        split_across_three(&bus, &table, combat_fanout(&targets));
        for (_lease, mut inbox) in sessions {
            assert!(matches!(
                tunnel_input(&mut inbox),
                Some(TunnelInput::Encoded { .. })
            ));
            assert!(tunnel_input(&mut inbox).is_none());
        }
    }

    #[tokio::test]
    async fn a_lost_tunnel_reaches_each_session_once_across_routers() {
        let bus = InProcessBus::new();
        let table = Arc::new(SessionTable::default());
        let sessions: Vec<_> = (0..5).map(|_| session(&table, Some(GAME), 4)).collect();
        split_across_three(&bus, &table, TunnelEvent::Lost(LostReason::Io));
        for (_lease, mut inbox) in sessions {
            assert!(matches!(tunnel_input(&mut inbox), Some(TunnelInput::Lost)));
            assert!(tunnel_input(&mut inbox).is_none());
        }
    }

    #[tokio::test]
    async fn a_frame_goes_only_to_the_router_of_its_session() {
        let session = SessionId::new(5).unwrap();
        let routed = split(frame(session), 3);
        let [(router, TunnelEvent::Frame { .. })] = &routed[..] else {
            panic!("expected one frame, got {}", routed.len());
        };
        assert_eq!(*router, router_of(session, 3));
    }

    #[tokio::test]
    async fn the_dispatcher_hands_frames_to_their_routers_in_order() {
        let (events, receiver) = mpsc::channel(8);
        let (senders, mut receivers): (Vec<_>, Vec<_>) = (0..2).map(|_| mpsc::channel(8)).unzip();
        let stop = CancellationToken::new();
        let task = tokio::spawn(dispatch(receiver, senders, stop.clone()));
        for id in [2, 3, 4] {
            let session = SessionId::new(id).unwrap();
            events.send((GAME, frame(session))).await.unwrap();
        }
        drop(events);
        task.await.unwrap();

        let ids = |receiver: &mut mpsc::Receiver<Routed>| {
            let mut ids = Vec::new();
            while let Ok(Routed { event: TunnelEvent::Frame { session, .. }, .. }) =
                receiver.try_recv()
            {
                ids.push(session.get());
            }
            ids
        };
        let even = router_of(SessionId::new(2).unwrap(), 2);
        assert_eq!(ids(&mut receivers[even]), [2, 4]);
        assert_eq!(ids(&mut receivers[1 - even]), [3]);
    }

    #[tokio::test]
    async fn go_away_leaves_existing_sessions_open() {
        let bus = InProcessBus::new();
        let mut setup = setup(&bus);
        let (here, mut inbox) = session(&setup.table, Some(GAME), 4);
        setup.router.handle(GAME, TunnelEvent::GoAway);
        assert!(tunnel_input(&mut inbox).is_none());
        assert!(setup.commands.try_recv().is_err());
        setup.router.handle(GAME, frame(here.id));
        assert!(matches!(
            tunnel_input(&mut inbox),
            Some(TunnelInput::Frame { .. })
        ));
    }
}
