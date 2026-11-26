use std::collections::HashMap;
use std::mem::discriminant;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use metrics::counter;
use open_shen_types::Retcode;
use serde::{Deserialize, Deserializer};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, timeout};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::broker::Broker;
use crate::catalogue::game;
use crate::identity::{Identity, Scope, ServerId, ServiceKind};
use crate::incoming::{FailStatus, Request, Service};
use crate::proto::{TunnelHello, TunnelHelloOk, TunnelOpenRefusal, TunnelOpenReq, TunnelOpenRsp};
use crate::subject::Delivery;
use crate::tunnel::connection::{DEFAULT_MAX_QUEUED_BYTES, Handshake};
use crate::tunnel::endpoint::{Accepted, Bound, TunnelEndpoint};
use crate::tunnel::frame::{Frame, MAX_FRAME};
use crate::tunnel::{LostReason, Role, Tunnel, TunnelError, TunnelIdentity, TunnelTx};

/// 4 since `Data` carries `RTT`, which a version 3 peer loses the tunnel on.
pub(crate) const PROTOCOL_VERSION: u32 = 4;
const TOKEN_TTL: Duration = Duration::from_secs(10);
/// How long a dialer has to finish TLS and send `Hello`, matching the gate's own limit.
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
/// EMFILE fails every accept at once; without a pause the loop spins a core.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(100);
const ACCEPTED_CAPACITY: usize = 16;
pub const DEFAULT_MAX_HANDSHAKES: usize = 64;

/// `[game.tunnel]`; `listen = "mem"` serves the all-in-one binary's in-process tunnels.
#[derive(Clone, Debug, Deserialize)]
pub struct TunnelListenConfig {
    pub listen: String,
    /// Defaults to the bound listen address; required when that is a wildcard.
    #[serde(default, deserialize_with = "advertise")]
    pub advertise: Option<String>,
    /// Dialers past this many are closed at once, so the gate retries instead of queueing.
    #[serde(
        default = "default_max_handshakes",
        deserialize_with = "crate::config::nonzero"
    )]
    pub max_handshakes: usize,
}

fn default_max_handshakes() -> usize {
    DEFAULT_MAX_HANDSHAKES
}

/// Port 0 would send every gate to a port nobody listens on.
fn advertise<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let text = String::deserialize(deserializer)?;
    match text.parse::<TunnelEndpoint>() {
        Ok(endpoint) if endpoint.tcp_port() == Some(0) => Err(serde::de::Error::custom(
            "advertise needs a real port, not 0",
        )),
        Ok(_) => Ok(Some(text)),
        Err(error) => Err(serde::de::Error::custom(error)),
    }
}

pub struct TunnelListener {
    accepted: mpsc::Receiver<Tunnel>,
    task: JoinHandle<()>,
    shared: Arc<Shared>,
    endpoint: TunnelEndpoint,
}

impl TunnelListener {
    /// Binds the listen endpoint and serves `R.game.{own id}.tunnel.open`.
    pub async fn start(
        broker: &Broker,
        config: &TunnelListenConfig,
        identity: TunnelIdentity,
        shutdown: CancellationToken,
    ) -> Result<Self, TunnelError> {
        let own = broker.identity();
        let listen = listen_endpoint(&config.listen, &own.scope, own.id)?;
        let advertise = match &config.advertise {
            // The pin and the TLS layer follow `advertise` and `listen` respectively.
            Some(text) => match text.parse::<TunnelEndpoint>()? {
                advertise if same_transport(&advertise, &listen) => Some(advertise),
                _ => return Err(TunnelError::BadEndpoint(text.clone())),
            },
            None if is_wildcard(&listen) => {
                return Err(TunnelError::BadEndpoint(config.listen.clone()));
            }
            None => None,
        };
        let bound = listen.bind(broker.in_process_bus(), &identity).await?;
        let advertise = match advertise {
            Some(advertise) => advertise,
            None => bound.local_endpoint(&listen)?,
        };
        let cert_sha256 = if advertise.is_tcp() {
            identity.cert_sha256().to_vec()
        } else {
            Vec::new()
        };
        let route = broker.route_to(&game::TUNNEL_OPEN, own.id);
        let service = broker.serve(&route, Delivery::Fanout).await?;
        info!("tunnel listener on {listen}, advertised as {advertise}");
        let shared = Arc::new(Shared::default());
        let (tunnels, accepted) = mpsc::channel(ACCEPTED_CAPACITY);
        let offer = Offer {
            endpoint: advertise.to_string(),
            cert_sha256,
            incarnation: own.incarnation.get(),
        };
        let task = tokio::spawn(serve(
            service,
            bound,
            offer,
            shared.clone(),
            tunnels,
            config.max_handshakes,
            shutdown,
        ));
        Ok(Self {
            accepted,
            task,
            shared,
            endpoint: advertise,
        })
    }

    pub async fn accept(&mut self) -> Option<Tunnel> {
        self.accepted.recv().await
    }

    /// What `tunnel.open` hands gates, with the real port when `listen` asked for port 0.
    pub fn endpoint(&self) -> &TunnelEndpoint {
        &self.endpoint
    }

    /// Answers tunnel.open with DRAINING and sends GoAway on every open tunnel.
    pub fn drain(&self) {
        self.shared.draining.store(true, Ordering::Release);
        for tunnel in self.shared.tunnels().values() {
            if let Err(error) = tunnel.go_away() {
                debug!("go away to gate {} failed: {error}", tunnel.peer().id.get());
            }
        }
    }
}

impl Drop for TunnelListener {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Grant {
    peer: Identity,
    expires: Instant,
}

#[derive(Default)]
struct Shared {
    draining: AtomicBool,
    grants: Mutex<HashMap<[u8; 16], Grant>>,
    tunnels: Mutex<HashMap<ServerId, TunnelTx>>,
}

impl Shared {
    fn grants(&self) -> MutexGuard<'_, HashMap<[u8; 16], Grant>> {
        self.grants.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tunnels(&self) -> MutexGuard<'_, HashMap<ServerId, TunnelTx>> {
        self.tunnels.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn issue(&self, peer: Identity) -> [u8; 16] {
        let now = Instant::now();
        let token = rand::random();
        let mut grants = self.grants();
        grants.retain(|_, grant| grant.expires > now);
        let expires = now + TOKEN_TTL;
        grants.insert(token, Grant { peer, expires });
        token
    }

    /// The token is spent whatever the outcome; `None` means hang up without a reply.
    fn redeem(&self, hello: &TunnelHello) -> Option<Identity> {
        let token: [u8; 16] = hello.token.as_slice().try_into().ok()?;
        let grant = self.grants().remove(&token)?;
        let peer = grant.peer;
        let matches = peer.id.get() == hello.gate_id
            && peer.incarnation.get() == hello.gate_incarnation
            && Instant::now() < grant.expires;
        matches.then_some(peer)
    }

    /// Newest wins: a gate opens a second tunnel only once it believes the first is gone.
    fn install(&self, tx: &TunnelTx) {
        let mut tunnels = self.tunnels();
        tunnels.retain(|_, tunnel| !tunnel.is_closed());
        if let Some(older) = tunnels.insert(tx.peer().id, tx.clone()) {
            older.lose(LostReason::Replaced);
        }
    }
}

/// What a successful `tunnel.open` reply carries besides the token.
struct Offer {
    endpoint: String,
    cert_sha256: Vec<u8>,
    incarnation: u64,
}

fn listen_endpoint(
    listen: &str,
    scope: &Scope,
    own: ServerId,
) -> Result<TunnelEndpoint, TunnelError> {
    if listen != "mem" {
        return listen.parse();
    }
    let Scope::Region(region) = scope else {
        return Err(TunnelError::BadEndpoint(listen.to_owned()));
    };
    Ok(TunnelEndpoint::Memory {
        region: region.clone(),
        game: own,
    })
}

/// A host name advertises an IP listen; any other kind only advertises its own.
fn same_transport(advertise: &TunnelEndpoint, listen: &TunnelEndpoint) -> bool {
    (advertise.is_tcp() && listen.is_tcp()) || discriminant(advertise) == discriminant(listen)
}

fn is_wildcard(endpoint: &TunnelEndpoint) -> bool {
    matches!(endpoint, TunnelEndpoint::Tcp(address) if address.ip().is_unspecified())
}

async fn serve(
    mut service: Service<TunnelOpenReq, TunnelOpenRsp>,
    mut bound: Bound,
    offer: Offer,
    shared: Arc<Shared>,
    tunnels: mpsc::Sender<Tunnel>,
    max_handshakes: usize,
    shutdown: CancellationToken,
) {
    let mut handshakes = JoinSet::new();
    let slots = Arc::new(Semaphore::new(max_handshakes));
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return,
            request = service.next() => {
                let Some(request) = request else { return };
                answer(request, &offer, &shared).await;
            }
            accepted = bound.accept() => match accepted {
                Ok(accepted) => match slots.clone().try_acquire_owned() {
                    Ok(slot) => {
                        let shared = shared.clone();
                        handshakes.spawn(handshake(accepted, slot, shared, tunnels.clone()));
                    }
                    Err(_) => {
                        counter!("tunnel_handshakes_refused_total").increment(1);
                        debug!("tunnel dialer closed: {max_handshakes} handshakes in flight");
                    }
                },
                Err(error) => {
                    warn!("tunnel accept failed: {error}");
                    tokio::time::sleep(ACCEPT_BACKOFF).await;
                }
            },
            Some(_) = handshakes.join_next() => {}
        }
    }
}

async fn answer(request: Request<TunnelOpenReq, TunnelOpenRsp>, offer: &Offer, shared: &Shared) {
    // Tunnels are keyed by `ServerId`, which another kind can share with a gate.
    if request.sender.kind != ServiceKind::Gate {
        let sender = &request.sender;
        debug!(
            "tunnel.open from {} {} refused: not a gate",
            sender.kind.label(),
            sender.id.get()
        );
        if let Err(error) = request.fail(FailStatus::BadRequest, "not a gate").await {
            debug!("tunnel.open reply failed: {error}");
        }
        return;
    }
    let refusal = if shared.draining.load(Ordering::Acquire) {
        TunnelOpenRefusal::DRAINING
    } else if request.message.protocol_version != PROTOCOL_VERSION {
        TunnelOpenRefusal::PROTOCOL_MISMATCH
    } else {
        TunnelOpenRefusal::NONE
    };
    let reply = if refusal == TunnelOpenRefusal::NONE {
        let sender = &request.sender;
        let peer = Identity {
            scope: sender.scope.clone(),
            kind: sender.kind,
            id: sender.id,
            incarnation: sender.incarnation,
        };
        TunnelOpenRsp {
            retcode: Retcode::SUCC.0,
            endpoint: offer.endpoint.clone(),
            token: shared.issue(peer).to_vec(),
            game_incarnation: offer.incarnation,
            cert_sha256: offer.cert_sha256.clone(),
            ..TunnelOpenRsp::default()
        }
    } else {
        debug!(
            "tunnel.open from gate {} refused: {refusal:?}",
            request.sender.id.get()
        );
        TunnelOpenRsp {
            retcode: Retcode::FAIL.0,
            refusal,
            ..TunnelOpenRsp::default()
        }
    };
    if let Err(error) = request.reply(&reply).await {
        debug!("tunnel.open reply failed: {error}");
    }
}

async fn handshake(
    accepted: Accepted,
    slot: OwnedSemaphorePermit,
    shared: Arc<Shared>,
    tunnels: mpsc::Sender<Tunnel>,
) {
    let greeted = timeout(HELLO_TIMEOUT, async {
        let mut handshake = Handshake::new(accepted.finish().await?, Role::Game);
        let Some(Frame::Hello(hello)) = handshake.read().await? else {
            return Ok(None);
        };
        let Some(peer) = shared.redeem(&hello) else {
            return Ok(None);
        };
        let ok = TunnelHelloOk {
            max_frame: MAX_FRAME,
            ..TunnelHelloOk::default()
        };
        handshake.write(&Frame::HelloOk(ok)).await?;
        Ok::<_, TunnelError>(Some((handshake, peer)))
    })
    .await;
    drop(slot);
    let (handshake, peer) = match greeted {
        Ok(Ok(Some(greeted))) => greeted,
        Ok(Ok(None)) => {
            debug!("tunnel hello refused: unknown, spent or foreign token");
            return;
        }
        Ok(Err(error)) => {
            debug!("tunnel handshake failed: {error}");
            return;
        }
        Err(_) => {
            debug!("tunnel handshake timed out");
            return;
        }
    };
    let tunnel = handshake.into_tunnel(peer, DEFAULT_MAX_QUEUED_BYTES);
    shared.install(&tunnel.tx);
    if shared.draining.load(Ordering::Acquire) {
        let _ = tunnel.tx.go_away();
    }
    let _ = tunnels.send(tunnel).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BrokerConfig;
    use crate::envelope::Context;
    use crate::error::BrokerError;
    use crate::identity::Region;
    use crate::in_process::InProcessBus;
    use crate::tunnel::TunnelEvent;
    use crate::tunnel::endpoint::Stream;

    fn broker(bus: &InProcessBus, kind: ServiceKind, id: u32) -> Broker {
        let scope = Scope::Region(Region::new("dev").unwrap());
        let identity = Identity::new(scope, kind, ServerId::new(id).unwrap()).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        Broker::in_process(bus, identity, &config)
    }

    async fn listener(bus: &InProcessBus) -> TunnelListener {
        let game = broker(bus, ServiceKind::Game, 1);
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

    async fn open(gate: &Broker, protocol_version: u32) -> TunnelOpenRsp {
        let route = gate.route_to(&game::TUNNEL_OPEN, ServerId::new(1).unwrap());
        let request = TunnelOpenReq {
            protocol_version,
            ..TunnelOpenReq::default()
        };
        gate.request(&route, &request, &Context::default())
            .await
            .unwrap()
    }

    /// Dials the advertised endpoint and sends `Hello`; the reply is `None` when the game hangs up.
    async fn hello(
        bus: &InProcessBus,
        reply: &TunnelOpenRsp,
        gate: &Identity,
    ) -> (Handshake<Box<dyn Stream>>, Option<Frame>) {
        let endpoint: TunnelEndpoint = reply.endpoint.parse().unwrap();
        let stream = endpoint.dial(Some(bus), None).await.unwrap();
        let mut handshake = Handshake::new(stream, Role::Gate);
        let hello = TunnelHello {
            token: reply.token.clone(),
            gate_id: gate.id.get(),
            gate_incarnation: gate.incarnation.get(),
            ..TunnelHello::default()
        };
        if handshake.write(&Frame::Hello(hello)).await.is_err() {
            return (handshake, None);
        }
        let answer = handshake.read().await.ok().flatten();
        (handshake, answer)
    }

    fn is_hello_ok(frame: &Option<Frame>) -> bool {
        matches!(frame, Some(Frame::HelloOk(ok)) if ok.max_frame == MAX_FRAME)
    }

    #[test]
    fn max_handshakes_defaults_to_sixty_four_and_refuses_zero() {
        let config: TunnelListenConfig = toml::from_str("listen = \"mem\"").unwrap();
        assert_eq!(config.max_handshakes, 64);
        let zero = toml::from_str::<TunnelListenConfig>("listen = \"mem\"\nmax_handshakes = 0");
        assert!(zero.is_err());
    }

    #[tokio::test]
    async fn the_listener_reports_the_port_it_bound_for_port_zero() {
        let bus = InProcessBus::new();
        let game = broker(&bus, ServiceKind::Game, 1);
        let config = TunnelListenConfig {
            listen: "tcp:127.0.0.1:0".to_owned(),
            advertise: None,
            max_handshakes: DEFAULT_MAX_HANDSHAKES,
        };
        let identity = TunnelIdentity::generate().unwrap();
        let listener = TunnelListener::start(&game, &config, identity, CancellationToken::new())
            .await
            .unwrap();
        let TunnelEndpoint::Tcp(address) = listener.endpoint() else {
            panic!("expected a tcp endpoint, got {}", listener.endpoint());
        };
        assert_ne!(address.port(), 0);
        let gate = broker(&bus, ServiceKind::Gate, 2);
        let reply = open(&gate, PROTOCOL_VERSION).await;
        assert_eq!(reply.endpoint, listener.endpoint().to_string());
    }

    #[test]
    fn an_advertise_on_port_zero_is_refused_at_load() {
        let zero = "listen = \"tcp:0.0.0.0:22301\"\nadvertise = \"tcp:10.0.0.5:0\"";
        assert!(toml::from_str::<TunnelListenConfig>(zero).is_err());
        let real = "listen = \"tcp:0.0.0.0:22301\"\nadvertise = \"tcp:10.0.0.5:22301\"";
        let config: TunnelListenConfig = toml::from_str(real).unwrap();
        assert_eq!(config.advertise.as_deref(), Some("tcp:10.0.0.5:22301"));
        let named_zero = "listen = \"tcp:0.0.0.0:22301\"\nadvertise = \"tcp:eu-game-1:0\"";
        assert!(toml::from_str::<TunnelListenConfig>(named_zero).is_err());
    }

    #[tokio::test]
    async fn an_advertised_host_name_is_handed_to_gates_with_the_pin() {
        let bus = InProcessBus::new();
        let game = broker(&bus, ServiceKind::Game, 1);
        let config = TunnelListenConfig {
            listen: "tcp:0.0.0.0:0".to_owned(),
            advertise: Some("tcp:eu-game-1:22301".to_owned()),
            max_handshakes: DEFAULT_MAX_HANDSHAKES,
        };
        let identity = TunnelIdentity::generate().unwrap();
        let pin = identity.cert_sha256();
        let _listener = TunnelListener::start(&game, &config, identity, CancellationToken::new())
            .await
            .unwrap();
        let gate = broker(&bus, ServiceKind::Gate, 2);
        let reply = open(&gate, PROTOCOL_VERSION).await;
        assert_eq!(reply.endpoint, "tcp:eu-game-1:22301");
        assert_eq!(reply.cert_sha256, pin);
    }

    async fn capped_listener(bus: &InProcessBus) -> TunnelListener {
        let game = broker(bus, ServiceKind::Game, 1);
        let config = TunnelListenConfig {
            listen: "mem".to_owned(),
            advertise: None,
            max_handshakes: 1,
        };
        let identity = TunnelIdentity::generate().unwrap();
        TunnelListener::start(&game, &config, identity, CancellationToken::new())
            .await
            .unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn a_dialer_past_the_handshake_cap_is_closed_at_once() {
        let bus = InProcessBus::new();
        let _listener = capped_listener(&bus).await;
        let endpoint: TunnelEndpoint = "mem:dev/1".parse().unwrap();
        let _silent = endpoint.dial(Some(&bus), None).await.unwrap();
        let gate = broker(&bus, ServiceKind::Gate, 2);

        let reply = open(&gate, PROTOCOL_VERSION).await;
        let started = Instant::now();
        let (_refused, answer) = hello(&bus, &reply, gate.identity()).await;
        assert_eq!(answer, None);
        assert!(started.elapsed() < HELLO_TIMEOUT);

        tokio::time::advance(HELLO_TIMEOUT).await;
        let reply = open(&gate, PROTOCOL_VERSION).await;
        let (_stream, answer) = hello(&bus, &reply, gate.identity()).await;
        assert!(is_hello_ok(&answer));
    }

    #[tokio::test(start_paused = true)]
    async fn a_finished_handshake_frees_its_slot_before_the_game_takes_the_tunnel() {
        let bus = InProcessBus::new();
        let _listener = capped_listener(&bus).await;
        let gate = broker(&bus, ServiceKind::Gate, 2);
        let mut streams = Vec::new();

        for dialed in 0..ACCEPTED_CAPACITY + 2 {
            let reply = open(&gate, PROTOCOL_VERSION).await;
            let (stream, answer) = hello(&bus, &reply, gate.identity()).await;
            assert!(is_hello_ok(&answer), "dialer {dialed} was refused");
            streams.push(stream);
        }
    }

    #[tokio::test]
    async fn an_advertise_of_another_kind_than_listen_is_refused() {
        let bus = InProcessBus::new();
        let game = broker(&bus, ServiceKind::Game, 1);
        let config = TunnelListenConfig {
            listen: "mem".to_owned(),
            advertise: Some("tcp:10.0.0.5:22301".to_owned()),
            max_handshakes: DEFAULT_MAX_HANDSHAKES,
        };
        let identity = TunnelIdentity::generate().unwrap();
        let started =
            TunnelListener::start(&game, &config, identity, CancellationToken::new()).await;
        assert!(
            matches!(started, Err(TunnelError::BadEndpoint(text)) if text == "tcp:10.0.0.5:22301")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn token_is_single_use() {
        let bus = InProcessBus::new();
        let _listener = listener(&bus).await;
        let gate = broker(&bus, ServiceKind::Gate, 2);
        let reply = open(&gate, PROTOCOL_VERSION).await;
        assert_eq!(reply.retcode, Retcode::SUCC.0);
        assert_eq!(reply.endpoint, "mem:dev/1");
        assert_eq!(reply.token.len(), 16);
        assert!(reply.cert_sha256.is_empty());
        let (_first, answer) = hello(&bus, &reply, gate.identity()).await;
        assert!(is_hello_ok(&answer));
        let (_second, answer) = hello(&bus, &reply, gate.identity()).await;
        assert_eq!(answer, None);
    }

    #[tokio::test(start_paused = true)]
    async fn token_expires_after_ten_seconds() {
        let bus = InProcessBus::new();
        let _listener = listener(&bus).await;
        let gate = broker(&bus, ServiceKind::Gate, 2);
        let reply = open(&gate, PROTOCOL_VERSION).await;
        tokio::time::advance(TOKEN_TTL).await;
        let (_stream, answer) = hello(&bus, &reply, gate.identity()).await;
        assert_eq!(answer, None);
    }

    #[tokio::test(start_paused = true)]
    async fn hello_with_another_gates_token_is_refused() {
        let bus = InProcessBus::new();
        let _listener = listener(&bus).await;
        let gate = broker(&bus, ServiceKind::Gate, 2);
        let other = broker(&bus, ServiceKind::Gate, 3);
        let reply = open(&gate, PROTOCOL_VERSION).await;
        let (_stream, answer) = hello(&bus, &reply, other.identity()).await;
        assert_eq!(answer, None);
    }

    #[tokio::test(start_paused = true)]
    async fn protocol_version_mismatch_is_refused() {
        let bus = InProcessBus::new();
        let _listener = listener(&bus).await;
        let gate = broker(&bus, ServiceKind::Gate, 2);
        let reply = open(&gate, PROTOCOL_VERSION + 1).await;
        assert_eq!(reply.retcode, Retcode::FAIL.0);
        assert_eq!(reply.refusal, TunnelOpenRefusal::PROTOCOL_MISMATCH);
        assert!(reply.token.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_gate_built_before_sent_ms_is_refused() {
        let bus = InProcessBus::new();
        let _listener = listener(&bus).await;
        let gate = broker(&bus, ServiceKind::Gate, 2);

        let reply = open(&gate, 1).await;
        assert_eq!(reply.refusal, TunnelOpenRefusal::PROTOCOL_MISMATCH);
    }

    #[tokio::test(start_paused = true)]
    async fn a_gate_built_before_the_trace_header_is_refused() {
        let bus = InProcessBus::new();
        let _listener = listener(&bus).await;
        let gate = broker(&bus, ServiceKind::Gate, 2);

        let reply = open(&gate, 2).await;
        assert_eq!(reply.refusal, TunnelOpenRefusal::PROTOCOL_MISMATCH);
    }

    #[tokio::test(start_paused = true)]
    async fn a_gate_built_before_the_rtt_header_is_refused() {
        let bus = InProcessBus::new();
        let _listener = listener(&bus).await;
        let gate = broker(&bus, ServiceKind::Gate, 2);

        let reply = open(&gate, 3).await;
        assert_eq!(reply.refusal, TunnelOpenRefusal::PROTOCOL_MISMATCH);
    }

    #[tokio::test(start_paused = true)]
    async fn newer_tunnel_from_the_same_gate_replaces_the_older_one() {
        let bus = InProcessBus::new();
        let mut listener = listener(&bus).await;
        let gate = broker(&bus, ServiceKind::Gate, 2);
        let reply = open(&gate, PROTOCOL_VERSION).await;
        let (_older_stream, answer) = hello(&bus, &reply, gate.identity()).await;
        assert!(is_hello_ok(&answer));
        let mut older = listener.accept().await.unwrap();
        assert_eq!(older.peer.id, gate.identity().id);
        let reply = open(&gate, PROTOCOL_VERSION).await;
        let (_newer_stream, answer) = hello(&bus, &reply, gate.identity()).await;
        assert!(is_hello_ok(&answer));
        let newer = listener.accept().await.unwrap();
        assert!(matches!(
            older.rx.recv().await,
            Some(TunnelEvent::Lost(LostReason::Replaced))
        ));
        assert!(!newer.tx.is_closed());
    }

    #[tokio::test(start_paused = true)]
    async fn tunnel_open_from_a_server_that_is_not_a_gate_is_refused() {
        let bus = InProcessBus::new();
        let mut listener = listener(&bus).await;
        let gate = broker(&bus, ServiceKind::Gate, 2);
        let reply = open(&gate, PROTOCOL_VERSION).await;
        let (_stream, answer) = hello(&bus, &reply, gate.identity()).await;
        assert!(is_hello_ok(&answer));
        let mut tunnel = listener.accept().await.unwrap();
        let multi = broker(&bus, ServiceKind::Multi, 2);
        let route = multi.route_to(&game::TUNNEL_OPEN, ServerId::new(1).unwrap());
        let request = TunnelOpenReq {
            protocol_version: PROTOCOL_VERSION,
            ..TunnelOpenReq::default()
        };
        let refused = multi.request(&route, &request, &Context::default()).await;
        assert!(matches!(
            refused,
            Err(BrokerError::Remote {
                status: FailStatus::BadRequest,
                ..
            })
        ));
        let idle = timeout(Duration::from_secs(1), tunnel.rx.recv()).await;
        assert!(idle.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn draining_listener_refuses_new_tunnels_and_sends_go_away() {
        let bus = InProcessBus::new();
        let mut listener = listener(&bus).await;
        let gate = broker(&bus, ServiceKind::Gate, 2);
        let reply = open(&gate, PROTOCOL_VERSION).await;
        let (mut stream, answer) = hello(&bus, &reply, gate.identity()).await;
        assert!(is_hello_ok(&answer));
        let _tunnel = listener.accept().await.unwrap();
        listener.drain();
        loop {
            match stream.read().await.unwrap() {
                Some(Frame::Ping(_)) => continue,
                Some(Frame::GoAway(_)) => break,
                other => panic!("expected GoAway, got {other:?}"),
            }
        }
        let reply = open(&gate, PROTOCOL_VERSION).await;
        assert_eq!(reply.retcode, Retcode::FAIL.0);
        assert_eq!(reply.refusal, TunnelOpenRefusal::DRAINING);
    }
}
