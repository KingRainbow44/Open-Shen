//! Test environments and in-process gate tunnels for the runtime's tests.

use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::prelude::{Registrar, Registry, WorldKind, spawn_player};
use open_shen_resources::ResourcePack;
use open_shen_transport::catalogue::{self, dbgate};
use open_shen_transport::proto::{
    CommitOutcome, LoadPlayerReq, LoadPlayerRsp, LoginAbortNotify, LoginCommitReq, LoginCommitRsp,
    PlayerStatus, PlayerStatusNotify, SavePlayerReq, SavePlayerRsp, TunnelSessionOpen,
};
use open_shen_transport::tunnel::{
    DEFAULT_MAX_HANDSHAKES, OutFrame, OutboundBatch, SessionId, SessionKey, Tunnel,
    TunnelConnector, TunnelDialConfig, TunnelEvent, TunnelIdentity, TunnelListenConfig,
    TunnelListener, TunnelTx,
};
use open_shen_transport::{
    Broker, BrokerConfig, Delivery, Identity, InProcessBus, QueueGroup, Region, Request, Scope,
    ServerId, Service, ServiceKind, Subscription,
};
use open_shen_types::{Uid, UnixMillis};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::sessions::ReaderId;
use super::{
    Route, RuntimeClock, RuntimeConfig, RuntimeEnv, SessionRef, SessionTable, WorldDirectory,
    WorldHandle, WorldKey, run_tunnel_reader,
};

pub(crate) const GAME: ServerId = ServerId::new(1).unwrap();
/// A missing event fails the test after this long instead of hanging the suite.
const WAIT: Duration = Duration::from_secs(5);

pub(crate) fn env(registry: Registry) -> RuntimeEnv {
    env_with(registry, RuntimeConfig::default())
}

pub(crate) fn env_with(registry: Registry, config: RuntimeConfig) -> RuntimeEnv {
    RuntimeEnv {
        registry: Arc::new(registry),
        data: Arc::new(ResourcePack::for_tests("7.2.0")),
        config,
        clock: RuntimeClock::starting_at(UnixMillis(1_000_000)),
        directory: Arc::new(WorldDirectory::new()),
        sessions: Arc::new(SessionTable::new()),
        shutdown: CancellationToken::new(),
    }
}

/// A reader that closes its tunnel on `env.shutdown`, as the worlds stop.
pub(crate) fn spawn_reader(tunnel: Tunnel, env: &RuntimeEnv) -> JoinHandle<()> {
    tokio::spawn(run_tunnel_reader(tunnel, env.clone(), env.shutdown.clone()))
}

pub(crate) fn empty_registry() -> Registry {
    Registrar::new().finish().unwrap()
}

pub(crate) async fn within<T>(future: impl Future<Output = T>) -> T {
    timeout(WAIT, future).await.expect("timed out")
}

pub(crate) async fn until(mut condition: impl FnMut() -> bool) {
    within(async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await;
}

pub(crate) fn big(owner: u32) -> WorldKey {
    WorldKey {
        kind: WorldKind::Big,
        owner: Uid(owner),
    }
}

/// Opens `session` on `gate`, puts player `uid` in its own world and routes the session there.
pub(crate) async fn in_world(env: &RuntimeEnv, gate: &Gate, session: u32, uid: u32) -> WorldHandle {
    gate.open(session);
    let key = gate.key(session);
    until(|| env.sessions.route(key).is_some()).await;
    let world = env.directory.get_or_start(big(uid), env);
    let tunnel = env.sessions.session(key).unwrap();
    world
        .run(move |cx| {
            spawn_player(cx.world, Uid(uid)).unwrap();
            cx.attach(Uid(uid), tunnel);
        })
        .await
        .unwrap();
    let route = Route::InWorld {
        uid: Uid(uid),
        world: world.clone(),
    };
    assert!(env.sessions.set_route(key, route));
    world
}

fn broker(bus: &InProcessBus, kind: ServiceKind, id: u32) -> Broker {
    let scope = Scope::Region(Region::new("dev").unwrap());
    let identity = Identity::new(scope, kind, ServerId::new(id).unwrap()).unwrap();
    let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
    Broker::in_process(bus, identity, &config)
}

/// A game broker on a fresh in-process bus, for the fake services below.
pub(crate) fn game_broker() -> (InProcessBus, Broker) {
    let bus = InProcessBus::new();
    let game = broker(&bus, ServiceKind::Game, GAME.get());
    (bus, game)
}

/// Serves dbgate's player routes on `bus`; each request waits for the test to answer it.
pub(crate) struct Dbgate {
    saves: Service<SavePlayerReq, SavePlayerRsp>,
    loads: Service<LoadPlayerReq, LoadPlayerRsp>,
}

impl Dbgate {
    pub(crate) async fn serve(bus: &InProcessBus) -> Self {
        let dbgate = broker(bus, ServiceKind::Dbgate, 1);
        let group = || Delivery::Queue(QueueGroup::service(ServiceKind::Dbgate));
        let saves = dbgate.route(&dbgate::PLAYER_SAVE);
        let loads = dbgate.route(&dbgate::PLAYER_LOAD);
        Self {
            saves: dbgate.serve(&saves, group()).await.unwrap(),
            loads: dbgate.serve(&loads, group()).await.unwrap(),
        }
    }

    pub(crate) async fn next_save(&mut self) -> Request<SavePlayerReq, SavePlayerRsp> {
        within(self.saves.next()).await.unwrap()
    }

    pub(crate) async fn next_load(&mut self) -> Request<LoadPlayerReq, LoadPlayerRsp> {
        within(self.loads.next()).await.unwrap()
    }
}

/// Serves node's login and status routes on `bus`.
pub(crate) struct Node {
    commits: Service<LoginCommitReq, LoginCommitRsp>,
    aborts: Subscription<LoginAbortNotify>,
    statuses: Subscription<PlayerStatusNotify>,
}

impl Node {
    pub(crate) async fn serve(bus: &InProcessBus) -> Self {
        let node = broker(bus, ServiceKind::Node, 1);
        let group = || Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let commits = node.route(&catalogue::node::LOGIN_COMMIT);
        let aborts = node.topic(&catalogue::node::LOGIN_ABORT);
        let statuses = node.topic(&catalogue::node::PLAYER_STATUS);
        Self {
            commits: node.serve(&commits, group()).await.unwrap(),
            aborts: node.subscribe(&aborts, group()).await.unwrap(),
            statuses: node.subscribe(&statuses, group()).await.unwrap(),
        }
    }

    pub(crate) async fn next_commit(&mut self) -> Request<LoginCommitReq, LoginCommitRsp> {
        within(self.commits.next()).await.unwrap()
    }

    /// Commits with `COMMITTED` and returns the request's uid.
    pub(crate) async fn commit(&mut self) -> u32 {
        let request = self.next_commit().await;
        let uid = request.message.uid;
        let reply = LoginCommitRsp {
            outcome: CommitOutcome::COMMITTED,
            current_epoch: request.message.login_epoch,
            ..LoginCommitRsp::default()
        };
        request.reply(&reply).await.unwrap();
        uid
    }

    pub(crate) async fn next_abort(&mut self) -> LoginAbortNotify {
        within(self.aborts.next()).await.unwrap().message
    }

    pub(crate) async fn next_status(&mut self) -> PlayerStatus {
        let notify = within(self.statuses.next()).await.unwrap().message;
        let [status] = <[PlayerStatus; 1]>::try_from(notify.players).unwrap();
        status
    }
}

/// A game listener on an in-process bus that gates dial with `gate`.
pub(crate) struct Link {
    bus: InProcessBus,
    listener: TunnelListener,
}

/// The gate end of one tunnel; `events` carries what the game sent.
pub(crate) struct Gate {
    pub id: ServerId,
    pub reader: ReaderId,
    pub tx: TunnelTx,
    pub events: mpsc::Receiver<(ServerId, TunnelEvent)>,
    _connector: TunnelConnector,
}

impl Link {
    pub(crate) async fn new() -> Self {
        let bus = InProcessBus::new();
        let game = broker(&bus, ServiceKind::Game, GAME.get());
        let config = TunnelListenConfig {
            listen: "mem".to_owned(),
            advertise: None,
            max_handshakes: DEFAULT_MAX_HANDSHAKES,
        };
        let identity = TunnelIdentity::generate().unwrap();
        let listener = TunnelListener::start(&game, &config, identity, CancellationToken::new())
            .await
            .unwrap();
        Self { bus, listener }
    }

    /// The gate end and the game end of a fresh tunnel from gate `id`.
    pub(crate) async fn gate(&mut self, id: u32) -> (Gate, Tunnel) {
        let gate = broker(&self.bus, ServiceKind::Gate, id);
        let (connector, events) = TunnelConnector::new(gate, TunnelDialConfig::default());
        let tx = within(connector.get(GAME)).await.unwrap();
        let game_end = within(self.listener.accept()).await.unwrap();
        let gate = Gate {
            id: ServerId::new(id).unwrap(),
            reader: ReaderId::for_tests(),
            tx,
            events,
            _connector: connector,
        };
        (gate, game_end)
    }
}

impl Gate {
    pub(crate) fn key(&self, session: u32) -> SessionKey {
        SessionKey {
            gate: self.id,
            session: SessionId::new(session).unwrap(),
        }
    }

    /// What the game end would hold for this gate's `session`.
    pub(crate) fn session_ref(&self, session: u32, game_end: &Tunnel) -> SessionRef {
        SessionRef {
            key: self.key(session),
            tunnel: game_end.tx.clone(),
            reader: self.reader,
        }
    }

    pub(crate) fn open(&self, session: u32) {
        let mut batch = OutboundBatch::default();
        batch.session_open(
            SessionId::new(session).unwrap(),
            &TunnelSessionOpen::default(),
        );
        self.tx.send(batch).unwrap();
    }

    pub(crate) fn send(&self, session: u32, frames: &[OutFrame]) {
        let mut batch = OutboundBatch::default();
        batch.frames(SessionId::new(session).unwrap(), frames);
        self.tx.send(batch).unwrap();
    }

    pub(crate) async fn next(&mut self) -> TunnelEvent {
        within(self.events.recv()).await.unwrap().1
    }
}
