use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use metrics::counter;
use open_shen_types::Retcode;
use tokio::sync::{Mutex as AsyncMutex, mpsc};
use tokio::time::{Instant, timeout};
use tracing::debug;

use crate::broker::Broker;
use crate::catalogue::game;
use crate::envelope::Context;
use crate::error::BrokerError;
use crate::identity::{Identity, Incarnation, ServerId, ServiceKind};
use crate::proto::{TunnelHello, TunnelOpenRefusal, TunnelOpenReq};
use crate::tunnel::connection::{DEFAULT_MAX_QUEUED_BYTES, Handshake};
use crate::tunnel::endpoint::TunnelEndpoint;
use crate::tunnel::frame::Frame;
use crate::tunnel::listener::PROTOCOL_VERSION;
use crate::tunnel::{Role, Tunnel, TunnelError, TunnelEvent, TunnelTx};

const FIRST_BACKOFF: Duration = Duration::from_millis(250);
const MAX_BACKOFF: Duration = Duration::from_secs(5);
const EVENT_CAPACITY: usize = 4096;

/// Gate side; `Default` gives 5 s, 5 s and 32 MiB.
#[derive(Clone, Debug)]
pub struct TunnelDialConfig {
    /// The `tunnel.open` request.
    pub open_timeout: Duration,
    /// Dial, TLS handshake and `HelloOk` together.
    pub hello_timeout: Duration,
    pub max_queued_bytes: usize,
}

impl Default for TunnelDialConfig {
    fn default() -> Self {
        Self {
            open_timeout: Duration::from_secs(5),
            hello_timeout: Duration::from_secs(5),
            max_queued_bytes: DEFAULT_MAX_QUEUED_BYTES,
        }
    }
}

pub struct TunnelConnector {
    inner: Arc<ConnectorInner>,
}

struct ConnectorInner {
    broker: Broker,
    config: TunnelDialConfig,
    pool: Mutex<HashMap<ServerId, Arc<Entry>>>,
    events: mpsc::Sender<(ServerId, TunnelEvent)>,
}

/// `slot` is only ever locked briefly, so `forward` never waits on a negotiation.
#[derive(Default)]
struct Entry {
    slot: Mutex<Slot>,
    /// Held across negotiation, so concurrent `get`s for one game share one.
    negotiation: AsyncMutex<()>,
}

impl Entry {
    fn slot(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Default)]
struct Slot {
    state: State,
    failures: u32,
}

#[derive(Default)]
enum State {
    #[default]
    Absent,
    Open(TunnelTx),
    Draining(TunnelTx),
    Backoff(Instant),
}

impl TunnelConnector {
    pub fn new(
        broker: Broker,
        config: TunnelDialConfig,
    ) -> (Self, mpsc::Receiver<(ServerId, TunnelEvent)>) {
        let (events, receiver) = mpsc::channel(EVENT_CAPACITY);
        let inner = Arc::new(ConnectorInner {
            broker,
            config,
            pool: Mutex::default(),
            events,
        });
        (Self { inner }, receiver)
    }

    /// Returns the open tunnel to `game`, negotiating one if none is open.
    pub async fn get(&self, game: ServerId) -> Result<TunnelTx, TunnelError> {
        let entry = self.inner.entry(game);
        let _negotiation = entry.negotiation.lock().await;
        match &entry.slot().state {
            State::Open(tx) if !tx.is_closed() => return Ok(tx.clone()),
            State::Draining(_) => return Err(TunnelError::Draining),
            State::Backoff(until) if Instant::now() < *until => {
                return Err(TunnelError::Backoff { until: *until });
            }
            State::Absent | State::Open(_) | State::Backoff(_) => {}
        }
        let inner = &self.inner;
        let negotiated = negotiate(&inner.broker, game, &inner.config).await;
        let mut slot = entry.slot();
        match negotiated {
            Ok(tunnel) => {
                let tx = tunnel.tx.clone();
                slot.state = State::Open(tx.clone());
                slot.failures = 0;
                let events = inner.events.clone();
                tokio::spawn(forward(Arc::downgrade(inner), events, game, tunnel));
                Ok(tx)
            }
            Err(error) => {
                slot.failures += 1;
                slot.state = State::Backoff(Instant::now() + backoff(slot.failures));
                counter!("tunnel_negotiation_failures_total", "reason" => failure_label(&error))
                    .increment(1);
                debug!("tunnel to game {} failed: {error}", game.get());
                Err(error)
            }
        }
    }

    pub fn open_tunnels(&self) -> Vec<ServerId> {
        let mut open = Vec::new();
        for (game, entry) in self.inner.pool().iter() {
            if matches!(&entry.slot().state, State::Open(tx) if !tx.is_closed()) {
                open.push(*game);
            }
        }
        open.sort();
        open
    }
}

impl ConnectorInner {
    fn pool(&self) -> MutexGuard<'_, HashMap<ServerId, Arc<Entry>>> {
        self.pool.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn entry(&self, game: ServerId) -> Arc<Entry> {
        self.pool().entry(game).or_default().clone()
    }
}

impl Drop for ConnectorInner {
    fn drop(&mut self) {
        for entry in self.pool().values() {
            if let State::Open(tx) | State::Draining(tx) = &entry.slot().state {
                tx.close();
            }
        }
    }
}

fn backoff(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    FIRST_BACKOFF
        .saturating_mul(1 << doublings)
        .min(MAX_BACKOFF)
}

fn failure_label(error: &TunnelError) -> &'static str {
    match error {
        TunnelError::Refused(_) => "refusal",
        TunnelError::HandshakeTimeout | TunnelError::Negotiate(BrokerError::Timeout { .. }) => {
            "timeout"
        }
        TunnelError::Tls(_) => "tls",
        TunnelError::BadPin => "bad_pin",
        _ => "dial",
    }
}

async fn negotiate(
    broker: &Broker,
    game: ServerId,
    config: &TunnelDialConfig,
) -> Result<Tunnel, TunnelError> {
    let route = broker.route_to(&game::TUNNEL_OPEN, game);
    let request = TunnelOpenReq {
        protocol_version: PROTOCOL_VERSION,
        ..TunnelOpenReq::default()
    };
    let context = Context::default();
    let reply = broker
        .request_with_timeout(&route, &request, &context, config.open_timeout)
        .await?;
    if !Retcode(reply.retcode).is_success() {
        return Err(TunnelError::Refused(reply.refusal));
    }
    let endpoint: TunnelEndpoint = reply.endpoint.parse()?;
    let pin = match endpoint {
        TunnelEndpoint::Tcp(_) => {
            let pin = reply.cert_sha256.as_slice().try_into();
            Some(pin.map_err(|_| TunnelError::BadPin)?)
        }
        _ => None,
    };
    let incarnation = Incarnation::new(reply.game_incarnation)
        .ok_or(TunnelError::Refused(TunnelOpenRefusal::NONE))?;
    let own = broker.identity();
    let peer = Identity {
        scope: own.scope.clone(),
        kind: ServiceKind::Game,
        id: game,
        incarnation,
    };
    let hello = TunnelHello {
        token: reply.token,
        gate_id: own.id.get(),
        gate_incarnation: own.incarnation.get(),
        ..TunnelHello::default()
    };
    let greeted = timeout(config.hello_timeout, async {
        let stream = endpoint.dial(broker.in_process_bus(), pin).await?;
        let mut handshake = Handshake::new(stream, Role::Gate);
        handshake.write(&Frame::Hello(hello)).await?;
        match handshake.read().await? {
            Some(Frame::HelloOk(_)) => Ok(handshake),
            // The game hangs up without a word on a token it will not take.
            _ => Err(TunnelError::Closed),
        }
    })
    .await;
    let handshake = greeted.map_err(|_| TunnelError::HandshakeTimeout)??;
    Ok(handshake.into_tunnel(peer, config.max_queued_bytes))
}

/// Feeds one tunnel's events into the merged receiver and its pool entry's state.
async fn forward(
    inner: Weak<ConnectorInner>,
    events: mpsc::Sender<(ServerId, TunnelEvent)>,
    game: ServerId,
    tunnel: Tunnel,
) {
    let Tunnel { tx, mut rx, .. } = tunnel;
    while let Some(event) = rx.recv().await {
        if matches!(event, TunnelEvent::GoAway | TunnelEvent::Lost(_))
            && let Some(inner) = inner.upgrade()
        {
            update_state(&mut inner.entry(game).slot(), &tx, &event);
        }
        if events.send((game, event)).await.is_err() {
            tx.close();
        }
    }
}

fn update_state(slot: &mut Slot, tx: &TunnelTx, event: &TunnelEvent) {
    match (&slot.state, event) {
        (State::Open(open), TunnelEvent::GoAway) if open.same_tunnel(tx) => {
            slot.state = State::Draining(tx.clone());
        }
        (State::Open(open), TunnelEvent::Lost(_)) if open.same_tunnel(tx) => {
            slot.failures = 1;
            slot.state = State::Backoff(Instant::now() + FIRST_BACKOFF);
        }
        (State::Draining(draining), TunnelEvent::Lost(_)) if draining.same_tunnel(tx) => {
            slot.state = State::Absent;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::config::BrokerConfig;
    use crate::identity::{Region, Scope};
    use crate::in_process::InProcessBus;
    use crate::proto::TunnelOpenRsp;
    use crate::subject::Delivery;
    use crate::tunnel::{
        DEFAULT_MAX_HANDSHAKES, LostReason, TunnelIdentity, TunnelListenConfig, TunnelListener,
    };

    const GAME: ServerId = ServerId::new(1).unwrap();

    fn broker(bus: &InProcessBus, kind: ServiceKind, id: u32) -> Broker {
        let scope = Scope::Region(Region::new("dev").unwrap());
        let identity = Identity::new(scope, kind, ServerId::new(id).unwrap()).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        Broker::in_process(bus, identity, &config)
    }

    async fn listener(bus: &InProcessBus) -> TunnelListener {
        let game = broker(bus, ServiceKind::Game, GAME.get());
        let config = TunnelListenConfig {
            listen: "mem".to_owned(),
            advertise: None,
            max_handshakes: DEFAULT_MAX_HANDSHAKES,
        };
        let identity = TunnelIdentity::generate().unwrap();
        TunnelListener::start(&game, &config, identity, CancellationToken::new())
            .await
            .unwrap()
    }

    fn connector(bus: &InProcessBus) -> (TunnelConnector, mpsc::Receiver<(ServerId, TunnelEvent)>) {
        let gate = broker(bus, ServiceKind::Gate, 2);
        TunnelConnector::new(gate, TunnelDialConfig::default())
    }

    async fn backoff_after(connector: &TunnelConnector) -> Duration {
        let now = Instant::now();
        match connector.get(GAME).await {
            Err(TunnelError::Backoff { until }) => until - now,
            Err(error) => panic!("expected Backoff, got {error}"),
            Ok(_) => panic!("expected Backoff, got a tunnel"),
        }
    }

    async fn next_lost(events: &mut mpsc::Receiver<(ServerId, TunnelEvent)>) -> LostReason {
        loop {
            match events.recv().await {
                Some((_, TunnelEvent::Lost(reason))) => return reason,
                Some(_) => continue,
                None => panic!("events ended without Lost"),
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn concurrent_gets_share_one_negotiation() {
        let bus = InProcessBus::new();
        let mut listener = listener(&bus).await;
        let (connector, _events) = connector(&bus);
        let (first, second) = tokio::join!(connector.get(GAME), connector.get(GAME));
        let (first, second) = (first.unwrap(), second.unwrap());
        assert!(first.same_tunnel(&second));
        assert_eq!(first.peer().id, GAME);
        assert_eq!(connector.open_tunnels(), [GAME]);
        assert!(listener.accept().await.is_some());
        let another = timeout(Duration::from_secs(30), listener.accept()).await;
        assert!(another.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn failed_negotiation_backs_off_and_doubles() {
        let bus = InProcessBus::new();
        let (connector, _events) = connector(&bus);
        let first = connector.get(GAME).await;
        assert!(matches!(
            first,
            Err(TunnelError::Negotiate(BrokerError::NoResponders { .. }))
        ));
        assert_eq!(backoff_after(&connector).await, FIRST_BACKOFF);
        tokio::time::advance(FIRST_BACKOFF).await;
        assert!(connector.get(GAME).await.is_err());
        assert_eq!(backoff_after(&connector).await, 2 * FIRST_BACKOFF);
    }

    #[tokio::test(start_paused = true)]
    async fn backoff_resets_after_a_tunnel_opens() {
        let bus = InProcessBus::new();
        let (connector, mut events) = connector(&bus);
        assert!(connector.get(GAME).await.is_err());
        tokio::time::advance(FIRST_BACKOFF).await;
        assert!(connector.get(GAME).await.is_err());
        tokio::time::advance(2 * FIRST_BACKOFF).await;
        let mut listener = listener(&bus).await;
        connector.get(GAME).await.unwrap();
        let game_side = listener.accept().await.unwrap();
        listener.drain();
        drop(listener);
        game_side.tx.close();
        assert_eq!(next_lost(&mut events).await, LostReason::PeerClosed);
        assert!(connector.get(GAME).await.is_err());
        assert_eq!(backoff_after(&connector).await, FIRST_BACKOFF);
    }

    #[tokio::test(start_paused = true)]
    async fn a_negotiation_in_progress_does_not_hold_back_the_old_tunnels_lost() {
        let bus = InProcessBus::new();
        let mut listener = listener(&bus).await;
        let (connector, mut events) = connector(&bus);
        let old = connector.get(GAME).await.unwrap();
        let _game_side = listener.accept().await.unwrap();
        drop(listener);
        let game = broker(&bus, ServiceKind::Game, GAME.get());
        let route = game.route_to(&game::TUNNEL_OPEN, GAME);
        let mut silent = game.serve(&route, Delivery::Fanout).await.unwrap();
        tokio::spawn(async move {
            let mut unanswered = Vec::new();
            while let Some(request) = silent.next().await {
                unanswered.push(request);
            }
        });
        old.close();
        let quick = Duration::from_secs(1);
        let (renegotiated, lost) =
            tokio::join!(connector.get(GAME), timeout(quick, next_lost(&mut events)));
        assert_eq!(
            lost.expect("Lost waited on the negotiation"),
            LostReason::LocalClose
        );
        assert!(matches!(
            renegotiated,
            Err(TunnelError::Negotiate(BrokerError::Timeout { .. }))
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn lost_tunnel_is_renegotiated_on_the_next_get() {
        let bus = InProcessBus::new();
        let mut listener = listener(&bus).await;
        let (connector, mut events) = connector(&bus);
        let first = connector.get(GAME).await.unwrap();
        let game_side = listener.accept().await.unwrap();
        game_side.tx.close();
        assert_eq!(next_lost(&mut events).await, LostReason::Io);
        assert!(connector.open_tunnels().is_empty());
        tokio::time::advance(FIRST_BACKOFF).await;
        let second = connector.get(GAME).await.unwrap();
        assert!(!second.same_tunnel(&first));
        assert!(listener.accept().await.is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn go_away_makes_get_fail_with_draining() {
        let bus = InProcessBus::new();
        let mut listener = listener(&bus).await;
        let (connector, mut events) = connector(&bus);
        connector.get(GAME).await.unwrap();
        let _game_side = listener.accept().await.unwrap();
        listener.drain();
        loop {
            if let Some((game, TunnelEvent::GoAway)) = events.recv().await {
                break assert_eq!(game, GAME);
            }
        }
        assert!(matches!(
            connector.get(GAME).await,
            Err(TunnelError::Draining)
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn a_tcp_open_reply_without_a_fingerprint_fails_with_bad_pin() {
        let bus = InProcessBus::new();
        let game = broker(&bus, ServiceKind::Game, GAME.get());
        let route = game.route_to(&game::TUNNEL_OPEN, GAME);
        let mut service = game.serve(&route, Delivery::Fanout).await.unwrap();
        tokio::spawn(async move {
            while let Some(request) = service.next().await {
                let reply = TunnelOpenRsp {
                    retcode: Retcode::SUCC.0,
                    endpoint: "tcp:127.0.0.1:9".to_owned(),
                    token: vec![1; 16],
                    game_incarnation: 7,
                    ..TunnelOpenRsp::default()
                };
                request.reply(&reply).await.unwrap();
            }
        });
        let (connector, _events) = connector(&bus);
        assert!(matches!(
            connector.get(GAME).await,
            Err(TunnelError::BadPin)
        ));
    }
}
