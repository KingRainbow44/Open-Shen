use std::collections::{BTreeMap, HashSet};
use std::pin::Pin;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::future::join_all;
use open_shen_common::proto::{PingReq, PingRsp};
use open_shen_protobuf::Message;
use open_shen_transport::catalogue::{game, node, server};
use open_shen_transport::kv::{Kv, KvConfigError, KvError, LeaseEvent, Leases, StateKv, Tenure};
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{
    ClaimHomeReq, ClaimHomeRsp, CommandServersReq, CommandServersRsp, CommitOutcome,
    DropHomeNotify, HeartbeatResult, HoldLoginsReq, HoldLoginsRsp, HomeClaimOutcome, KickOutcome,
    KickPlayerNotify, KickPlayerReq, KickPlayerRsp, ListCommandsReq, ListCommandsRsp,
    ListOnlineReq, ListOnlineRsp, ListServersReq, ListServersRsp, LocateHomeReq, LocateHomeRsp,
    LocatePlayersReq, LocatePlayersRsp, LoginAbortNotify, LoginBeginReq, LoginBeginRsp,
    LoginCommitReq, LoginCommitRsp, LoginOutcome, NicknameChangedNotify, NodeRelayOp, NodeRelayReq,
    NodeRelayRsp, NodeResyncNotify, NodeStartedNotify, OnlineCountReq, OnlineCountRsp,
    PlayerLocation, PlayerNickname, PlayerPresence, PlayerStatus, PlayerStatusNotify,
    ReannounceReq, ReannounceRsp, RegisterServerReq, RegisterServerRsp,
    RegisteredCommand as CommandRow, ReleaseHomeNotify, SdkBackNotify, ServerChange,
    ServerChangedNotify, ServerHeartbeatReq, ServerHeartbeatRsp, ServerInfo,
    ServerUnreachableNotify, UnregisterServerNotify, login_begin_req, online_count_rsp,
};
use open_shen_transport::{
    Broker, BrokerError, Context, Delivery, FailStatus, Identity, Incarnation, Incoming, Load,
    QueueGroup, Region, Request, Responder, Route, Scope, Sender, ServerId, ServerState, Service,
    ServiceKind, Subscription,
};
use open_shen_types::{CloseReason, Retcode, Uid};
use tokio::sync::mpsc::error::TryRecvError;
use tokio::sync::mpsc::{self, UnboundedReceiver};
use tokio::sync::oneshot;
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, debug, error, info, warn};

use crate::config::NodeConfig;
use crate::metrics;
use crate::store::epoch::{HomeEpoch, LoginEpoch};
use crate::store::homes::HomeClaim;
use crate::store::kv::{self, LoadError, NodeKv, Unsaved};
use crate::store::online::{
    CommitRefusal, LoginGrant, LoginIntent, LoginRefusal, PlayerState, Remote, ReportedState,
    StatusUpdate,
};
use crate::store::registry::{CommandListing, CommandMatch, HeartbeatOutcome, ServerRecord};
use crate::store::tracked;
use crate::store::{AnnouncedHome, AnnouncedPlayer, DownReason, Mode, NodeStore, StoreChange};

const EXPIRE_INTERVAL: Duration = Duration::from_secs(1);
const STALL: Duration = Duration::from_secs(3);
const RELOAD_PAUSE: Duration = Duration::from_secs(1);
/// Reads of a partition before every lease is given up.
const LOAD_ATTEMPTS: u32 = 3;
/// Messages taken into one batch before its writes go out, so a flood can't hold replies back.
const MAX_BATCH: usize = 1024;
const UNSAVED: &str = "node state not saved";

#[derive(Debug, thiserror::Error)]
pub enum NodeError {
    #[error("another node already serves region {0}")]
    AnotherNode(String),
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("system clock is before 1970, so login epochs cannot be seeded")]
    ClockBeforeEpoch,
    #[error("node state: {0}")]
    State(#[from] KvConfigError),
}

/// Serves `node.*` until `shutdown`, its share of the uid partitions when others share the bucket.
///
/// Fails once the broker closes, and refuses a second node where no bucket is shared.
pub async fn run(
    config: NodeConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), NodeError> {
    let placement = place(&broker).await?;

    run_placed(config, broker, placement, shutdown).await
}

/// Where node keeps its state: alone in this process, or in the region's shared bucket.
pub(crate) enum Placement {
    Alone(StateKv),
    Shared { kv: StateKv, leases: Kv },
}

/// The region's bucket when the broker shares one, else this process's own.
async fn place(broker: &Broker) -> Result<Placement, NodeError> {
    let bucket = format!("{}_node", broker.scope().as_str());
    if broker.is_in_process() {
        return Ok(Placement::Alone(StateKv::open(broker, &bucket).await?));
    }

    match StateKv::open(broker, &bucket).await {
        Ok(kv) => {
            let leases = Kv::open_leases(broker, &format!("{bucket}_leases")).await?;
            Ok(Placement::Shared { kv, leases })
        }
        Err(KvConfigError::NoDomain | KvConfigError::HubBackend) => {
            warn!(
                "the broker has no shared store (set broker.nats.jetstream_domain), so node runs \
                 alone with its state in memory and a second node cannot stand by"
            );
            Ok(Placement::Alone(StateKv::in_memory()))
        }
        Err(error) => Err(error.into()),
    }
}

pub(crate) async fn run_placed(
    config: NodeConfig,
    broker: Broker,
    placement: Placement,
    shutdown: CancellationToken,
) -> Result<(), NodeError> {
    let stop = shutdown.child_token();
    let ping = broker.serve_ping(stop.clone()).await?;
    let served = serve_node(config, broker, placement, stop.clone()).await;
    stop.cancel();

    if let Err(error) = ping.await {
        error!("node ping task failed: {error}");
    }

    served
}

async fn serve_node(
    config: NodeConfig,
    broker: Broker,
    placement: Placement,
    shutdown: CancellationToken,
) -> Result<(), NodeError> {
    let Scope::Region(region) = broker.scope().clone() else {
        unreachable!("node is a regional kind, so its identity carries a region");
    };

    let identity = broker.identity();
    let owner = format!("{}-{}", identity.id.get(), identity.incarnation.get());
    let (kv, leases) = match placement {
        Placement::Alone(kv) => {
            refuse_another_node(&broker, region.as_str(), config.another_node_timeout()).await?;
            (kv, None)
        }
        Placement::Shared { kv, leases } => (kv, Some(leases)),
    };

    #[cfg(feature = "plugins")]
    let plugins =
        open_shen_plugin_host::PluginHost::start(&config.plugins, &broker, crate::plugin::RAISED)
            .await?;
    #[cfg(not(feature = "plugins"))]
    if !config.plugins.enabled.is_empty() {
        warn!("[plugins] enabled lists plugins, but this build has no plugin support");
    }
    #[cfg(feature = "plugins")]
    let mut presence = crate::plugin::Presence::new(plugins);
    let map = config.partitions();
    let give_up_pause = broker.lease_ttl();

    loop {
        let (events, mut leased) = mpsc::unbounded_channel();
        let release = CancellationToken::new();
        // Both boxed, or proving the spawned node `Send` overflows rustc's recursion limit.
        let life: Pin<Box<dyn Future<Output = _> + Send>> = Box::pin(async {
            let started = Node::start(&config, &broker, &kv, &region, map).await;
            let served = match started {
                Ok(None) => Ok(Ended::GiveUp),
                Ok(Some(mut node)) => {
                    #[cfg(feature = "plugins")]
                    {
                        node.presence = std::mem::take(&mut presence);
                    }
                    let served = node.serve(&mut leased, &shutdown).await;
                    #[cfg(feature = "plugins")]
                    {
                        presence = std::mem::take(&mut node.presence);
                    }
                    served
                }
                Err(error) => Err(error),
            };
            // Released on the way out, so the others take over without waiting out the ttl.
            release.cancel();
            served
        });
        let leasing: Pin<Box<dyn Future<Output = ()> + Send>> = match &leases {
            None => Box::pin(serve_alone(map, events, release.clone())),
            Some(leases) => {
                let services = [("node", map)];
                let runner = Leases::shared(leases.clone(), kv.clone(), &owner, &services)?;
                Box::pin(runner.run(vec![events], release.clone()))
            }
        };
        let (served, ()) = tokio::join!(life, leasing);
        if !matches!(served?, Ended::GiveUp) {
            return Ok(());
        }

        // Long enough for another node to win the leases before this one contends again.
        tokio::select! {
            () = shutdown.cancelled() => return Ok(()),
            () = tokio::time::sleep(give_up_pause) => {}
        }
    }
}

/// Without a shared store nothing else can serve the region, so every partition is won for good.
async fn serve_alone(
    map: PartitionMap,
    events: mpsc::UnboundedSender<LeaseEvent>,
    release: CancellationToken,
) {
    for partition in map.all() {
        if events
            .send(LeaseEvent::Won { partition, tenure: Tenure::LOCAL })
            .is_err()
        {
            return;
        }
    }

    release.cancelled().await;
}

/// Why a node stopped serving.
enum Ended {
    Shutdown,
    /// The store could not be read, so the leases are dropped for a node that can.
    GiveUp,
}

async fn refuse_another_node(
    broker: &Broker,
    region: &str,
    timeout: Duration,
) -> Result<(), NodeError> {
    let route = broker.route(&node::SERVER_LIST);
    let request = ListServersReq::default();
    let context = Context::default();
    let answer = broker
        .request_with_timeout(&route, &request, &context, timeout)
        .await;

    match answer {
        Ok(_) | Err(BrokerError::Remote { .. }) => Err(NodeError::AnotherNode(region.to_owned())),
        Err(BrokerError::NoResponders { .. } | BrokerError::Timeout { .. }) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// Each attempt takes at least `timeout`, so an instant `NoResponders` is retried after a wait.
async fn every_ping_fails(
    broker: &Broker,
    route: &Route<PingReq, PingRsp>,
    context: &Context,
    timeout: Duration,
    attempts: u32,
) -> bool {
    for attempt in 1..=attempts {
        let deadline = Instant::now() + timeout;
        let answer = broker
            .request_with_timeout(route, &PingReq::default(), context, timeout)
            .await;
        if !matches!(
            answer,
            Err(BrokerError::NoResponders { .. } | BrokerError::Timeout { .. })
        ) {
            return false;
        }

        if attempt < attempts {
            tokio::time::sleep_until(deadline).await;
        }
    }

    true
}

/// Fails before 1970: a clock seeded at 1 refuses every epoch the last node issued.
fn wall_micros(now: SystemTime) -> Result<u64, NodeError> {
    let since_epoch = now
        .duration_since(UNIX_EPOCH)
        .map_err(|_| NodeError::ClockBeforeEpoch)?;
    Ok(u64::try_from(since_epoch.as_micros()).unwrap_or(u64::MAX))
}

/// Stored deadlines and last-seen times; 0 before 1970, which `wall_micros` refuses at startup.
fn wall_millis() -> u64 {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX)
}

type ProbeKey = (ServiceKind, ServerId, Incarnation);

/// A finished liveness probe, with the context of the report that started it.
struct Probed {
    key: ProbeKey,
    failed: bool,
    context: Context,
}

/// A request another node relayed to one of this node's partitions.
type Relayed = (Partition, Request<NodeRelayReq, NodeRelayRsp>);

/// A partition this node serves.
struct Owned {
    state: NodeKv,
    relay: AbortHandle,
}

impl Drop for Owned {
    fn drop(&mut self) {
        self.relay.abort();
    }
}

/// A transfer login whose target another node's partition holds, with what that node said.
struct Looked {
    partition: Partition,
    intent: LoginIntent,
    asked: Asked<LoginBeginReq, LoginBeginRsp>,
    remote: Result<Remote, Refused>,
}

struct Node {
    /// Taken by `serve`, which holds them for the node's life.
    subjects: Option<Subjects>,
    broker: Broker,
    kv: StateKv,
    map: PartitionMap,
    store: NodeStore,
    owned: BTreeMap<Partition, Owned>,
    /// Partitions won or to read again, each with its tenure and whether it is a new term.
    winning: Vec<(Partition, Tenure, bool)>,
    /// The incarnation the last `node.started` named, so a reload under it sends none.
    announced: Option<Incarnation>,
    relays: mpsc::UnboundedSender<Relayed>,
    relayed: UnboundedReceiver<Relayed>,
    /// What the batch's messages send once saved, in arrival order, each with its message's last
    /// change and the partition it changed.
    held: Vec<(u64, Option<Partition>, Held)>,
    probe_timeout: Duration,
    probe_attempts: u32,
    probes: JoinSet<Probed>,
    probing: HashSet<ProbeKey>,
    lookups: JoinSet<Looked>,
    /// Records of servers this copy heard a heartbeat from but never saw register.
    learning: JoinSet<Option<ServerRecord>>,
    #[cfg(feature = "plugins")]
    presence: crate::plugin::Presence,
}

struct Subjects {
    register: Service<RegisterServerReq, RegisterServerRsp>,
    heartbeat: Service<ServerHeartbeatReq, ServerHeartbeatRsp>,
    unregister: Subscription<UnregisterServerNotify>,
    list: Service<ListServersReq, ListServersRsp>,
    unreachable: Subscription<ServerUnreachableNotify>,
    login_begin: Service<LoginBeginReq, LoginBeginRsp>,
    login_commit: Service<LoginCommitReq, LoginCommitRsp>,
    login_abort: Subscription<LoginAbortNotify>,
    player_status: Subscription<PlayerStatusNotify>,
    reannounce: Service<ReannounceReq, ReannounceRsp>,
    locate: Service<LocatePlayersReq, LocatePlayersRsp>,
    kick: Service<KickPlayerReq, KickPlayerRsp>,
    count: Service<OnlineCountReq, OnlineCountRsp>,
    hold: Service<HoldLoginsReq, HoldLoginsRsp>,
    nickname: Subscription<NicknameChangedNotify>,
    online: Service<ListOnlineReq, ListOnlineRsp>,
    home_claim: Service<ClaimHomeReq, ClaimHomeRsp>,
    home_release: Subscription<ReleaseHomeNotify>,
    home_locate: Service<LocateHomeReq, LocateHomeRsp>,
    commands_list: Service<ListCommandsReq, ListCommandsRsp>,
    command_servers: Service<CommandServersReq, CommandServersRsp>,
}

impl Subjects {
    /// Registry messages and uid notifies reach every node, each keeping what it owns.
    async fn serve(broker: &Broker) -> Result<Self, BrokerError> {
        let group = || Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let every = || Delivery::Fanout;
        Ok(Self {
            register: broker
                .serve(&broker.route(&node::SERVER_REGISTER), every())
                .await?,
            heartbeat: broker
                .serve(&broker.route(&node::SERVER_HEARTBEAT), every())
                .await?,
            unregister: broker
                .subscribe(&broker.topic(&node::SERVER_UNREGISTER), every())
                .await?,
            list: broker
                .serve(&broker.route(&node::SERVER_LIST), group())
                .await?,
            unreachable: broker
                .subscribe(&broker.topic(&node::SERVER_UNREACHABLE), every())
                .await?,
            login_begin: broker
                .serve(&broker.route(&node::LOGIN_BEGIN), group())
                .await?,
            login_commit: broker
                .serve(&broker.route(&node::LOGIN_COMMIT), group())
                .await?,
            login_abort: broker
                .subscribe(&broker.topic(&node::LOGIN_ABORT), every())
                .await?,
            player_status: broker
                .subscribe(&broker.topic(&node::PLAYER_STATUS), every())
                .await?,
            reannounce: broker
                .serve(&broker.route(&node::PLAYER_REANNOUNCE), group())
                .await?,
            locate: broker
                .serve(&broker.route(&node::PLAYER_LOCATE), group())
                .await?,
            kick: broker
                .serve(&broker.route(&node::PLAYER_KICK), group())
                .await?,
            count: broker
                .serve(&broker.route(&node::PLAYER_COUNT), group())
                .await?,
            hold: broker
                .serve(&broker.route(&node::PLAYER_HOLD), group())
                .await?,
            nickname: broker
                .subscribe(&broker.topic(&node::PLAYER_NICKNAME), every())
                .await?,
            online: broker
                .serve(&broker.route(&node::PLAYER_ONLINE), group())
                .await?,
            home_claim: broker
                .serve(&broker.route(&node::HOME_CLAIM), group())
                .await?,
            home_release: broker
                .subscribe(&broker.topic(&node::HOME_RELEASE), every())
                .await?,
            home_locate: broker
                .serve(&broker.route(&node::HOME_LOCATE), group())
                .await?,
            commands_list: broker
                .serve(&broker.route(&node::COMMANDS_LIST), group())
                .await?,
            command_servers: broker
                .serve(&broker.route(&node::COMMAND_SERVERS), group())
                .await?,
        })
    }
}

/// Serves `partition`'s relay subject into `relays` until the handle is aborted.
async fn serve_relay(
    broker: &Broker,
    partition: Partition,
    relays: mpsc::UnboundedSender<Relayed>,
) -> Result<AbortHandle, BrokerError> {
    let route = broker.route_part(&node::RELAY, partition.0);
    let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
    let mut service = broker.serve(&route, group).await?;
    let pump = async move {
        while let Some(request) = service.next().await {
            if relays.send((partition, request)).is_err() {
                return;
            }
        }
    };

    Ok(tokio::spawn(pump.in_current_span()).abort_handle())
}

/// Where a reply goes: straight to the caller, or back through the node that relayed it.
enum Reply<R> {
    Direct(Responder<R>),
    Relayed(Responder<NodeRelayRsp>),
}

impl<R: Message> Reply<R> {
    async fn send(self, reply: &R) -> Result<(), BrokerError> {
        match self {
            Self::Direct(responder) => responder.reply(reply).await,
            Self::Relayed(responder) => {
                let body = reply.encode_to_vec().into();
                let relayed = NodeRelayRsp { body, ..NodeRelayRsp::default() };
                responder.reply(&relayed).await
            }
        }
    }

    async fn fail(self, status: FailStatus, error: &str) -> Result<(), BrokerError> {
        match self {
            Self::Direct(responder) => responder.fail(status, error).await,
            Self::Relayed(responder) => responder.fail(status, error).await,
        }
    }
}

/// A request to answer, from its caller or relayed to the partition in `via`.
struct Asked<Q, R> {
    message: Q,
    sender: Sender,
    context: Context,
    reply: Reply<R>,
    via: Option<Partition>,
}

impl<Q, R: Message> From<Request<Q, R>> for Asked<Q, R> {
    fn from(request: Request<Q, R>) -> Self {
        let (message, sender, context, responder) = request.into_parts();
        let reply = Reply::Direct(responder);
        Self { message, sender, context, reply, via: None }
    }
}

/// A refusal to hand back to the caller of a relayed request.
#[derive(Debug)]
struct Refused {
    status: FailStatus,
    error: String,
}

type Relay<R> = Pin<Box<dyn Future<Output = Result<R, Refused>> + Send>>;

/// Asks the node owning `partition` as `sender` would have.
fn relay_call<Q: Message, R: Message + Default + Send + 'static>(
    broker: &Broker,
    partition: Partition,
    op: NodeRelayOp,
    sender: &Sender,
    context: &Context,
    body: &Q,
) -> Relay<R> {
    let request = NodeRelayReq {
        sender_kind: u32::from(sender.kind as u8),
        sender_id: sender.id.get(),
        sender_incarnation: sender.incarnation.get(),
        op,
        body: body.encode_to_vec().into(),
        ..NodeRelayReq::default()
    };
    let (broker, context) = (broker.clone(), context.clone());
    let route = broker.route_part(&node::RELAY, partition.0);

    Box::pin(async move {
        let refused = |status, error| Refused { status, error };
        match broker.request(&route, &request, &context).await {
            Ok(reply) => R::decode(&reply.body)
                .map_err(|error| refused(FailStatus::Internal, error.to_string())),
            Err(BrokerError::Remote { status, error, .. }) => Err(refused(status, error)),
            Err(BrokerError::NoResponders { .. }) => {
                let moving = format!("node partition {} is moving, retry", partition.0);
                Err(refused(FailStatus::Unavailable, moving))
            }
            Err(error) => Err(refused(FailStatus::Unavailable, error.to_string())),
        }
    })
}

/// A reply held until its batch is saved; called with whether the writes landed.
type HeldReply = Box<dyn FnOnce(bool) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// What one message sends after its batch is saved; `saved` false means the writes failed.
enum Held {
    /// Server changes, published before the replies after them by partition 0's owner.
    Changes(Vec<StoreChange>, Context),
    Evict {
        players: Vec<(ServerId, Uid)>,
        homes: Vec<(ServerId, Uid, HomeEpoch)>,
        context: Context,
    },
    /// Sync too, as `Node` is borrowed across awaits.
    Reply(HeldReply),
}

/// Sends `status` once the batch goes out, saved or not: the request was refused unread.
fn held_failure<R: Message + Send + Sync + 'static>(
    reply: Reply<R>,
    status: FailStatus,
    error: String,
) -> Held {
    let span = tracing::Span::current();
    Held::Reply(Box::new(move |_| {
        let sent = async move { answer(reply.fail(status, &error).await) };
        Box::pin(sent.instrument(span))
    }))
}

/// Sends `reply` once the batch is saved, or `UNSAVED` in its place.
fn held_reply<R: Message + Send + Sync + 'static>(reply: Reply<R>, body: R) -> Held {
    let span = tracing::Span::current();
    Held::Reply(Box::new(move |saved| {
        let sent = async move {
            let sent = match saved {
                true => reply.send(&body).await,
                false => reply.fail(FailStatus::Unavailable, UNSAVED).await,
            };
            answer(sent);
        };
        Box::pin(sent.instrument(span))
    }))
}

/// What one pass of the select loop did.
enum Step {
    /// Handled a message; `true` when it may have moved a player.
    Handled(bool),
    /// Nothing else was ready, so the batch goes out.
    Idle,
    Ended(Ended),
}

/// What reading a won partition came to.
enum Taken {
    /// Serving it; `true` when it was read back rather than opened empty.
    Served(bool),
    Lost,
    GiveUp,
}

impl Node {
    /// Subscribes and reads the region's server records; no partition is served yet.
    async fn start(
        config: &NodeConfig,
        broker: &Broker,
        kv: &StateKv,
        region: &Region,
        map: PartitionMap,
    ) -> Result<Option<Self>, NodeError> {
        // Subscribed first, so a registration after the read is heard and none falls between.
        let subjects = Subjects::serve(broker).await?;
        let mut attempt = 1;
        let store = loop {
            let incarnation = broker.identity().incarnation;
            let opened = kv::open_store(kv, region, incarnation, config.store(), Instant::now());
            match opened.await {
                Ok(store) => break store,
                Err(error) if attempt == LOAD_ATTEMPTS => {
                    warn!("server records not read after {attempt} tries, giving up: {error}");
                    return Ok(None);
                }
                Err(error) => warn!("server records not read, trying again: {error}"),
            }
            tokio::time::sleep(RELOAD_PAUSE).await;
            attempt += 1;
        };

        let (relays, relayed) = mpsc::unbounded_channel();
        Ok(Some(Self {
            subjects: Some(subjects),
            broker: broker.clone(),
            kv: kv.clone(),
            map,
            store,
            owned: BTreeMap::new(),
            winning: Vec::new(),
            announced: None,
            relays,
            relayed,
            held: Vec::new(),
            probe_timeout: config.probe_timeout(),
            probe_attempts: config.probe_attempts,
            probes: JoinSet::new(),
            probing: HashSet::new(),
            lookups: JoinSet::new(),
            learning: JoinSet::new(),
            #[cfg(feature = "plugins")]
            presence: crate::plugin::Presence::default(),
        }))
    }

    fn owns(&self, uid: Uid) -> bool {
        self.owned.contains_key(&self.map.of_uid(uid))
    }

    /// Partition 0's owner answers registrations and writes and publishes the registry.
    fn keeps_registry(&self) -> bool {
        self.owned.contains_key(&PartitionMap::REGION)
    }

    /// Every partition another node serves, or nobody yet.
    fn elsewhere(&self) -> impl Iterator<Item = Partition> + '_ {
        self.map
            .all()
            .filter(|partition| !self.owned.contains_key(partition))
    }

    /// Reads every partition just won, then says so; `Some` when the store can't be read.
    async fn take_won(&mut self) -> Result<Option<Ended>, NodeError> {
        if self.winning.is_empty() {
            return Ok(None);
        }

        let (mut started, mut resync) = (false, false);
        for (partition, tenure, won) in std::mem::take(&mut self.winning) {
            match self.take(partition, tenure).await? {
                Taken::Served(restored) => {
                    resync |= restored;
                    let incarnation = Some(self.store.incarnation());
                    started |=
                        partition == PartitionMap::REGION && (won || self.announced != incarnation);
                }
                Taken::Lost => {}
                Taken::GiveUp => return Ok(Some(Ended::GiveUp)),
            }
        }

        self.announce(started, resync).await?;
        Ok(None)
    }

    async fn take(&mut self, partition: Partition, tenure: Tenure) -> Result<Taken, NodeError> {
        // A bucket lost after an announce needs a new incarnation, or no game re-announces.
        if partition == PartitionMap::REGION && self.announced.is_some() {
            self.store.incarnation = Incarnation::random();
        }
        for attempt in 1..=LOAD_ATTEMPTS {
            let epoch_base = wall_micros(SystemTime::now())?;
            let clock = (Instant::now(), wall_millis());
            let (kv, tenure) = (self.kv.clone(), tenure.clone());
            let loaded = NodeKv::load(
                kv,
                self.map,
                partition,
                tenure,
                epoch_base,
                &mut self.store,
                clock,
            );
            let error = match loaded.await {
                Ok((state, restored)) => {
                    let relays = self.relays.clone();
                    let relay = serve_relay(&self.broker, partition, relays).await?;
                    self.owned.insert(partition, Owned { state, relay });
                    info!("node serving partition {}", partition.0);
                    return Ok(Taken::Served(restored));
                }
                Err(error) => error,
            };

            self.store.forget_partition(self.map, partition);
            match error {
                LoadError::Kv(KvError::Fenced) => return Ok(Taken::Lost),
                LoadError::CorruptMeta(_) => {
                    error!("node state refused, giving the leases up: {error}");
                    return Ok(Taken::GiveUp);
                }
                LoadError::Kv(_) if attempt < LOAD_ATTEMPTS => {
                    warn!("partition {} not read, trying again: {error}", partition.0);
                    tokio::time::sleep(RELOAD_PAUSE).await;
                }
                LoadError::Kv(_) => {
                    warn!(
                        "partition {} not read after {attempt} tries, giving the leases up: \
                         {error}",
                        partition.0
                    );
                }
            }
        }

        Ok(Taken::GiveUp)
    }

    /// Stops serving `partition` and forgets its entries, writing nothing for them.
    fn lose(&mut self, partition: Partition) {
        self.winning.retain(|(won, ..)| *won != partition);
        if self.owned.remove(&partition).is_none() {
            return;
        }

        warn!("node lost partition {}", partition.0);
        self.store.forget_partition(self.map, partition);
        #[cfg(feature = "plugins")]
        self.presence
            .forget(|uid| self.map.of_uid(uid) == partition);
    }

    /// `node.started` from partition 0's owner, `node.resync` whenever state was read back.
    async fn announce(&mut self, started: bool, resync: bool) -> Result<(), BrokerError> {
        let node_incarnation = self.store.incarnation().get();
        if started {
            let notify = NodeStartedNotify { node_incarnation, ..NodeStartedNotify::default() };
            let topic = self.broker.topic(&node::STARTED);
            self.broker
                .publish(&topic, &notify, &Context::default())
                .await?;
            self.announced = Some(self.store.incarnation());
        }

        let region = self.store.region().as_str();
        if let Mode::Recovering { .. } = self.store.mode() {
            info!("node for {region} recovering for its window");
        }
        if resync {
            // A notify sent while no node listened, or held when a write failed, is gone.
            let notify = NodeResyncNotify { node_incarnation, ..NodeResyncNotify::default() };
            let topic = self.broker.topic(&node::RESYNC);
            self.broker
                .publish(&topic, &notify, &Context::default())
                .await?;
            info!("node for {region} serving partitions from their stored state");
        }
        metrics::gauges(&self.store);
        Ok(())
    }

    /// Takes every message ready at once into one batch, saves it, then sends what it held.
    ///
    /// Messages still apply one at a time, so every store decision stays atomic.
    async fn serve(
        &mut self,
        leased: &mut UnboundedReceiver<LeaseEvent>,
        shutdown: &CancellationToken,
    ) -> Result<Ended, NodeError> {
        let mut subjects = self.subjects.take().expect("served once");
        // Not at once: right after a takeover no server has had a chance to heartbeat yet.
        let mut ticker =
            tokio::time::interval_at(Instant::now() + EXPIRE_INTERVAL, EXPIRE_INTERVAL);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut ticked = Instant::now();
        loop {
            let mut moved_players = false;
            let mut ended = None;
            for taken in 0..MAX_BATCH {
                let drain = taken > 0;
                let before = self.held.len();
                let step = self
                    .step(
                        &mut subjects,
                        leased,
                        shutdown,
                        &mut ticker,
                        &mut ticked,
                        drain,
                    )
                    .await?;
                let last_change = tracked::last_change();
                for (change, _, _) in &mut self.held[before..] {
                    *change = last_change;
                }
                match step {
                    Step::Handled(moved) => moved_players |= moved,
                    Step::Idle => break,
                    Step::Ended(end) => {
                        ended = Some(end);
                        break;
                    }
                }
            }

            let committed = self.commit(leased).await;
            if moved_players {
                self.players_moved();
            }
            if let Some(ended) = ended.or(committed) {
                return Ok(ended);
            }
            if let Some(ended) = self.take_won().await? {
                return Ok(ended);
            }
        }
    }

    /// One message, or `Idle` when `drain` is set and nothing is ready.
    async fn step(
        &mut self,
        subjects: &mut Subjects,
        leased: &mut UnboundedReceiver<LeaseEvent>,
        shutdown: &CancellationToken,
        ticker: &mut tokio::time::Interval,
        ticked: &mut Instant,
        drain: bool,
    ) -> Result<Step, NodeError> {
        let moved_players = tokio::select! {
            // Leases and shutdown first, so a lost partition never waits behind a full batch.
            biased;
            () = shutdown.cancelled() => return Ok(Step::Ended(Ended::Shutdown)),
            event = leased.recv() => match event {
                Some(LeaseEvent::Won { partition, tenure }) => {
                    self.winning.push((partition, tenure, true));
                    false
                }
                Some(LeaseEvent::Lost { partition }) => {
                    self.lose(partition);
                    true
                }
                None => return Ok(Step::Ended(Ended::GiveUp)),
            },
            _ = ticker.tick() => {
                self.on_tick(ticked);
                true
            }
            Some(probe) = self.probes.join_next(), if !self.probes.is_empty() => {
                self.on_probe(probe);
                true
            }
            Some(looked) = self.lookups.join_next(), if !self.lookups.is_empty() => {
                self.on_looked(looked);
                true
            }
            Some(learned) = self.learning.join_next(), if !self.learning.is_empty() => {
                if let Ok(Some(record)) = learned {
                    self.store.servers.learn(record);
                }
                false
            }
            Some((partition, request)) = self.relayed.recv() => {
                traced(Some(request), |r| self.on_relayed(partition, r))?;
                true
            }
            request = subjects.register.next() => {
                traced(request, |r| self.on_register(r))?;
                true
            }
            request = subjects.heartbeat.next() => {
                traced(request, |r| self.on_heartbeat(r))?;
                true
            }
            notify = subjects.unregister.next() => {
                traced(notify, |n| self.on_unregister(n))?;
                true
            }
            request = subjects.list.next() => {
                traced(request, |r| self.on_list(r.into()))?;
                false
            }
            notify = subjects.unreachable.next() => {
                traced(notify, |n| self.on_unreachable(n))?;
                true
            }
            request = subjects.login_begin.next() => {
                traced(request, |r| self.on_login_begin(r.into()))?;
                true
            }
            request = subjects.login_commit.next() => {
                traced(request, |r| self.on_login_commit(r.into()))?;
                true
            }
            notify = subjects.login_abort.next() => {
                traced(notify, |n| self.on_login_abort(n))?;
                true
            }
            notify = subjects.player_status.next() => {
                traced(notify, |n| self.on_player_status(n))?;
                true
            }
            request = subjects.reannounce.next() => {
                traced(request, |r| self.on_reannounce(r.into()))?;
                true
            }
            request = subjects.locate.next() => {
                traced(request, |r| self.on_locate(r.into()))?;
                false
            }
            request = subjects.kick.next() => {
                traced(request, |r| self.on_kick(r.into()))?;
                true
            }
            request = subjects.count.next() => {
                traced(request, |r| self.on_count(r.into()))?;
                false
            }
            request = subjects.hold.next() => {
                traced(request, |r| self.on_hold(r.into()))?;
                false
            }
            notify = subjects.nickname.next() => {
                traced(notify, |n| self.on_nickname(n))?;
                false
            }
            request = subjects.online.next() => {
                traced(request, |r| self.on_list_online(r.into()))?;
                false
            }
            request = subjects.home_claim.next() => {
                traced(request, |r| self.on_home_claim(r.into()))?;
                false
            }
            notify = subjects.home_release.next() => {
                traced(notify, |n| self.on_home_release(n))?;
                false
            }
            request = subjects.home_locate.next() => {
                traced(request, |r| self.on_home_locate(r.into()))?;
                false
            }
            request = subjects.commands_list.next() => {
                traced(request, |r| self.on_commands_list(r.into()))?;
                false
            }
            request = subjects.command_servers.next() => {
                traced(request, |r| self.on_command_servers(r.into()))?;
                false
            }
            () = std::future::ready(()), if drain => return Ok(Step::Idle),
        };

        Ok(Step::Handled(moved_players))
    }

    /// Saves each partition's changes at once, then sends what the batch held.
    ///
    /// A partition whose write failed is read back, or dropped once fenced out. Nothing goes out
    /// for a partition lost past its local deadline, as another node may serve it by then.
    async fn commit(&mut self, leased: &mut UnboundedReceiver<LeaseEvent>) -> Option<Ended> {
        let writes = kv::changes(&mut self.store, self.map, Instant::now(), wall_millis());
        let owned = self
            .owned
            .iter_mut()
            .map(|(&partition, owned)| (partition, &mut owned.state))
            .collect();
        let written = kv::write_owned(&self.kv, owned, writes).await;

        let mut saved = BTreeMap::new();
        let mut failed = Vec::new();
        for (partition, result) in written {
            let state = &mut self.owned.get_mut(&partition).expect("owned").state;
            let result = match result {
                Ok(Some(newest)) => state.keep_floor(&mut self.store, newest).await,
                Ok(None) => Ok(()),
                Err(unsaved) => Err(unsaved),
            };
            let upto = match result {
                Ok(()) => u64::MAX,
                Err(Unsaved { saved_upto, error }) => {
                    warn!(
                        "{UNSAVED} in partition {}, reading it back: {error}",
                        partition.0
                    );
                    failed.push((partition, state.tenure().clone(), error));
                    saved_upto
                }
            };
            saved.insert(partition, upto);
        }

        let mut ended = None;
        loop {
            match leased.try_recv() {
                Ok(LeaseEvent::Won { partition, tenure }) => {
                    self.winning.push((partition, tenure, true));
                }
                Ok(LeaseEvent::Lost { partition }) => {
                    self.lose(partition);
                    saved.remove(&partition);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    ended = Some(Ended::GiveUp);
                    break;
                }
            }
        }
        let saved = ended.is_none().then_some(&saved);
        self.send_held(saved).await;

        for (partition, tenure, error) in failed {
            if !self.owned.contains_key(&partition) {
                continue;
            }
            self.lose(partition);
            if !matches!(error, KvError::Fenced) {
                self.winning.push((partition, tenure, false));
            }
        }

        ended
    }

    /// A message counts as saved when its partition's changes up to its last one are, or every
    /// partition's for a message of none; `None` saved nothing.
    ///
    /// Changes and kicks only go out once saved; replies always do, `UNSAVED` if not.
    async fn send_held(&mut self, saved: Option<&BTreeMap<Partition, u64>>) {
        let all = saved.map(|saved| saved.values().copied().min().unwrap_or(u64::MAX));
        for (last_change, partition, held) in std::mem::take(&mut self.held) {
            let upto = match partition {
                Some(partition) => saved.and_then(|saved| saved.get(&partition).copied()),
                None => all,
            };
            let saved = upto.is_some_and(|upto| last_change <= upto);
            match held {
                Held::Changes(changes, context) if saved && self.keeps_registry() => {
                    let span = context.span();
                    self.publish_changes(changes, &context)
                        .instrument(span)
                        .await;
                }
                Held::Evict { players, homes, context } if saved => {
                    self.evict_displaced(players, homes, &context).await;
                }
                Held::Reply(reply) => reply(saved).await,
                Held::Changes(..) | Held::Evict { .. } => {}
            }
        }
    }

    /// Numbered with its message's last change once the message is handled.
    fn hold(&mut self, partition: Option<Partition>, held: Held) {
        self.held.push((u64::MAX, partition, held));
    }

    /// `asked` with its partition when this node owns `uid`'s; else relays it there.
    ///
    /// A request already relayed here is refused instead, so two nodes never bounce it.
    fn local<Q, R>(
        &mut self,
        uid: Uid,
        op: NodeRelayOp,
        asked: Asked<Q, R>,
    ) -> Option<(Partition, Asked<Q, R>)>
    where
        Q: Message + Send + 'static,
        R: Message + Default + Send + Sync + 'static,
    {
        let partition = self.map.of_uid(uid);
        if self.owned.contains_key(&partition) {
            return Some((partition, asked));
        }

        if asked.via.is_some() {
            let moved = format!("node partition {} moved", partition.0);
            self.hold(
                None,
                held_failure(asked.reply, FailStatus::Unavailable, moved),
            );
            return None;
        }

        let call = relay_call(
            &self.broker,
            partition,
            op,
            &asked.sender,
            &asked.context,
            &asked.message,
        );
        let reply = asked.reply;
        let relayed = async move {
            let sent = match call.await {
                Ok(body) => reply.send(&body).await,
                Err(refused) => reply.fail(refused.status, &refused.error).await,
            };
            answer(sent);
        };
        tokio::spawn(relayed.in_current_span());
        None
    }

    /// Replies `local` merged with what each other partition's owner answers, once saved.
    fn gather<R>(
        &mut self,
        reply: Reply<R>,
        local: R,
        parts: Vec<Relay<R>>,
        merge: fn(R, Vec<R>) -> R,
    ) where
        R: Message + Send + Sync + 'static,
    {
        if parts.is_empty() {
            self.hold(None, held_reply(reply, local));
            return;
        }

        let (saved_tx, saved_rx) = oneshot::channel();
        self.hold(
            None,
            Held::Reply(Box::new(move |saved| {
                Box::pin(async move {
                    let _ = saved_tx.send(saved);
                })
            })),
        );
        let gathered = async move {
            let answers: Result<Vec<R>, Refused> = join_all(parts).await.into_iter().collect();
            let sent = match (saved_rx.await, answers) {
                (Ok(true), Ok(answers)) => reply.send(&merge(local, answers)).await,
                (Ok(true), Err(refused)) => reply.fail(refused.status, &refused.error).await,
                _ => reply.fail(FailStatus::Unavailable, UNSAVED).await,
            };
            answer(sent);
        };
        tokio::spawn(gathered.in_current_span());
    }

    /// One relay per partition, each asking for the part `ask` builds for it.
    fn relay_parts<Q: Message, R: Message + Default + Send + 'static>(
        &self,
        op: NodeRelayOp,
        sender: &Sender,
        context: &Context,
        asks: impl IntoIterator<Item = (Partition, Q)>,
    ) -> Vec<Relay<R>> {
        asks.into_iter()
            .map(|(partition, ask)| relay_call(&self.broker, partition, op, sender, context, &ask))
            .collect()
    }

    #[cfg(feature = "plugins")]
    fn players_moved(&mut self) {
        self.presence.sync(self.store.online_games());
    }

    #[cfg(not(feature = "plugins"))]
    fn players_moved(&mut self) {}

    /// Expires silent servers, forgiving a stall of the node itself.
    fn on_tick(&mut self, ticked: &mut Instant) {
        let now = Instant::now();
        let gap = now.saturating_duration_since(*ticked);
        *ticked = now;
        // In the all-in-one every heartbeat stalls with node, so the gap isn't silence.
        if gap > STALL {
            self.store.forgive_stall(gap - EXPIRE_INTERVAL, now);
        }

        let changes = self.store.expire(now);
        self.hold(None, Held::Changes(changes, Context::default()));
        // Once a second, not per message: the gauges walk every entry.
        metrics::gauges(&self.store);
    }

    /// Every node applies it to its copy; only partition 0's owner answers.
    fn on_register(&mut self, request: Request<RegisterServerReq, RegisterServerRsp>) {
        let (message, sender, context, responder) = request.into_parts();
        let identity = identity(&sender);
        let changes = self.store.register(
            identity,
            message.endpoints,
            message.commands,
            Instant::now(),
        );
        // Before the reply, so a watcher subscribed after it never sees this up.
        self.hold(None, Held::Changes(changes, context));
        if !self.keeps_registry() {
            responder.pass();
            return;
        }

        let server_ttl = self.store.config.server_ttl.as_millis();
        let reply = RegisterServerRsp {
            retcode: Retcode::SUCC.0,
            node_incarnation: self.store.incarnation().get(),
            server_ttl_ms: u64::try_from(server_ttl).unwrap_or(u64::MAX),
            ..RegisterServerRsp::default()
        };

        self.hold(None, held_reply(Reply::Direct(responder), reply));
    }

    fn on_heartbeat(&mut self, request: Request<ServerHeartbeatReq, ServerHeartbeatRsp>) {
        let (message, sender, _, responder) = request.into_parts();
        let load = Load { current: message.load, max: message.max_load };
        let state = ServerState::from_status(message.status);
        let outcome = self.store.heartbeat(&sender, load, state, Instant::now());
        if !self.keeps_registry() {
            responder.pass();
            if outcome == HeartbeatOutcome::Unknown {
                self.learn(&sender);
            }
            return;
        }

        let result = match outcome {
            HeartbeatOutcome::Known => HeartbeatResult::KNOWN,
            HeartbeatOutcome::Unknown => HeartbeatResult::UNKNOWN,
            HeartbeatOutcome::Superseded => HeartbeatResult::SUPERSEDED,
        };

        let reply = ServerHeartbeatRsp {
            retcode: Retcode::SUCC.0,
            result,
            node_incarnation: self.store.incarnation().get(),
            ..ServerHeartbeatRsp::default()
        };

        self.hold(None, held_reply(Reply::Direct(responder), reply));
    }

    /// Reads the record of a server this copy missed the registration of.
    fn learn(&mut self, sender: &Sender) {
        let (kv, region) = (self.kv.clone(), self.store.region().clone());
        let (kind, id, incarnation) = (sender.kind, sender.id, sender.incarnation);
        self.learning.spawn(async move {
            let stored = kv::stored_server(&kv, &region, kind, id, Instant::now()).await;
            stored
                .ok()
                .flatten()
                .filter(|record| record.identity.incarnation == incarnation)
        });
    }

    fn on_unregister(&mut self, notify: Incoming<UnregisterServerNotify>) {
        let changes = self.store.unregister(&notify.sender);
        self.hold(None, Held::Changes(changes, notify.context));
    }

    fn on_list(&mut self, asked: Asked<ListServersReq, ListServersRsp>) {
        let kind = match asked.message.kind {
            0 => None,
            value => match u8::try_from(value).ok().and_then(ServiceKind::from_u8) {
                Some(kind) => Some(kind),
                None => {
                    let unknown = format!("unknown server kind {value}");
                    self.hold(
                        None,
                        held_failure(asked.reply, FailStatus::BadRequest, unknown),
                    );
                    return;
                }
            },
        };

        // Node never registers with itself, so only it can list itself.
        let servers = match kind {
            Some(ServiceKind::Node) => vec![identity_info(self.broker.identity())],
            _ => self.store.list(kind).into_iter().map(server_info).collect(),
        };
        let reply = ListServersRsp {
            retcode: Retcode::SUCC.0,
            servers,
            ..ListServersRsp::default()
        };

        self.hold(None, held_reply(asked.reply, reply));
    }

    fn on_unreachable(&mut self, notify: Incoming<ServerUnreachableNotify>) {
        let report = &notify.message;
        let kind = u8::try_from(report.kind)
            .ok()
            .and_then(ServiceKind::from_u8);
        let id = ServerId::new(report.server_id);
        let (Some(kind), Some(id)) = (kind, id) else {
            debug!("malformed unreachable report ignored: {report:?}");
            return;
        };

        if kind.is_global() {
            debug!(
                "unreachable report for global {} {} ignored",
                kind.label(),
                id.get()
            );
            return;
        }

        // 0 from a gate whose `tunnel.open` met no responder, so it never learned one.
        let registered = || Some(self.store.servers.get(kind, id)?.identity.incarnation);
        let Some(incarnation) = Incarnation::new(report.incarnation).or_else(registered) else {
            return;
        };

        let key = (kind, id, incarnation);
        if !self.store.servers.probe_wanted(kind, id, incarnation) || !self.probing.insert(key) {
            return;
        }

        let route = server::PING
            .to(self.broker.scope(), kind, id)
            .expect("regional kinds have ping subjects");
        let broker = self.broker.clone();
        let (timeout, attempts) = (self.probe_timeout, self.probe_attempts);

        // Trace only: the reporting login's uid would pin a server-wide DOWN on one player.
        let context = Context { trace: notify.context.trace, uid: None };
        let probe = async move {
            let failed = every_ping_fails(&broker, &route, &context, timeout, attempts).await;
            Probed { key, failed, context }
        };
        self.probes.spawn(probe.in_current_span());
    }

    fn on_probe(&mut self, probe: Result<Probed, tokio::task::JoinError>) {
        let probed = match probe {
            Ok(probed) => probed,
            Err(error) => {
                warn!("liveness probe task failed: {error}");
                return;
            }
        };

        let (kind, id, incarnation) = probed.key;
        self.probing.remove(&probed.key);
        if probed.failed {
            let changes = self
                .store
                .mark_down(id, kind, incarnation, DownReason::ProbeFailed);
            self.hold(None, Held::Changes(changes, probed.context));
        }
    }

    /// A request another node relayed, answered as if its original sender had asked here.
    fn on_relayed(&mut self, partition: Partition, request: Request<NodeRelayReq, NodeRelayRsp>) {
        let (relay, sender, context, responder) = request.into_parts();
        let kind = u8::try_from(relay.sender_kind)
            .ok()
            .and_then(ServiceKind::from_u8);
        let caller = kind
            .zip(ServerId::new(relay.sender_id))
            .zip(Incarnation::new(relay.sender_incarnation));
        let refusal = match caller {
            _ if sender.kind != ServiceKind::Node => {
                Some((FailStatus::BadRequest, "only a node relays".to_owned()))
            }
            None => Some((FailStatus::BadRequest, "relay names no sender".to_owned())),
            Some(_) if !self.owned.contains_key(&partition) => {
                let moved = format!("node partition {} moved", partition.0);
                Some((FailStatus::Unavailable, moved))
            }
            Some(_) => None,
        };
        let (Some(((kind, id), incarnation)), None) = (caller, refusal.clone()) else {
            let (status, error) = refusal.unwrap_or((FailStatus::BadRequest, String::new()));
            let reply = Reply::<NodeRelayRsp>::Direct(responder);
            self.hold(None, held_failure(reply, status, error));
            return;
        };

        let scope = match kind.is_global() {
            true => Scope::Global,
            false => Scope::Region(self.store.region().clone()),
        };
        let caller = Sender { scope, kind, id, incarnation };
        let relayed = RelayedAsk {
            partition,
            caller,
            context,
            responder,
            body: relay.body,
        };
        match relay.op {
            NodeRelayOp::LOGIN_BEGIN => self.relayed(relayed, Self::on_login_begin),
            NodeRelayOp::LOGIN_COMMIT => self.relayed(relayed, Self::on_login_commit),
            NodeRelayOp::LOCATE => self.relayed(relayed, Self::on_locate),
            NodeRelayOp::KICK => self.relayed(relayed, Self::on_kick),
            NodeRelayOp::COUNT => self.relayed(relayed, Self::on_count),
            NodeRelayOp::HOLD => self.relayed(relayed, Self::on_hold),
            NodeRelayOp::ONLINE => self.relayed(relayed, Self::on_list_online),
            NodeRelayOp::HOME_CLAIM => self.relayed(relayed, Self::on_home_claim),
            NodeRelayOp::HOME_LOCATE => self.relayed(relayed, Self::on_home_locate),
            NodeRelayOp::REANNOUNCE => self.relayed(relayed, Self::on_reannounce),
            op => {
                let unknown = format!("unknown relay op {op:?}");
                let reply = Reply::<NodeRelayRsp>::Direct(relayed.responder);
                self.hold(None, held_failure(reply, FailStatus::BadRequest, unknown));
            }
        }
    }

    fn relayed<Q: Message + Default, R: Message + Send + Sync + 'static>(
        &mut self,
        relayed: RelayedAsk,
        handle: fn(&mut Self, Asked<Q, R>),
    ) {
        let reply = Reply::Relayed(relayed.responder);
        match Q::decode(&relayed.body) {
            Ok(message) => {
                let (sender, context) = (relayed.caller, relayed.context);
                let via = Some(relayed.partition);
                handle(self, Asked { message, sender, context, reply, via });
            }
            Err(error) => {
                let undecodable = error.to_string();
                self.hold(
                    None,
                    held_failure(reply, FailStatus::BadRequest, undecodable),
                );
            }
        }
    }

    fn on_login_begin(&mut self, asked: Asked<LoginBeginReq, LoginBeginRsp>) {
        if asked.sender.kind != ServiceKind::Gate {
            let refused = "only a gate begins logins".to_owned();
            self.hold(
                None,
                held_failure(asked.reply, FailStatus::BadRequest, refused),
            );
            return;
        }

        let Some(intent) = login_intent(asked.message.intent.as_ref()) else {
            let unset = "login intent is unset".to_owned();
            self.hold(
                None,
                held_failure(asked.reply, FailStatus::BadRequest, unset),
            );
            return;
        };

        let uid = Uid(asked.message.uid);
        let Some((partition, asked)) = self.local(uid, NodeRelayOp::LOGIN_BEGIN, asked) else {
            return;
        };
        let target = match intent {
            LoginIntent::Fresh => None,
            LoginIntent::TransferToPlayer(target) | LoginIntent::TransferToHome(target) => {
                Some(target)
            }
        };
        match target.filter(|target| !self.owns(*target)) {
            Some(target) => self.look_up(partition, intent, target, asked),
            None => self.begin(partition, intent, None, asked),
        }
    }

    /// Asks the node owning `target`'s partition where the transfer goes, then begins it.
    fn look_up(
        &mut self,
        partition: Partition,
        intent: LoginIntent,
        target: Uid,
        asked: Asked<LoginBeginReq, LoginBeginRsp>,
    ) {
        let owner = self.map.of_uid(target);
        let (sender, context) = (&asked.sender, &asked.context);
        let locate = LocatePlayersReq {
            uids: vec![target.0],
            ..LocatePlayersReq::default()
        };
        let player: Relay<LocatePlayersRsp> = relay_call(
            &self.broker,
            owner,
            NodeRelayOp::LOCATE,
            sender,
            context,
            &locate,
        );
        let home = matches!(intent, LoginIntent::TransferToHome(_)).then(|| {
            let ask = LocateHomeReq { owner_uid: target.0, ..LocateHomeReq::default() };
            relay_call::<_, LocateHomeRsp>(
                &self.broker,
                owner,
                NodeRelayOp::HOME_LOCATE,
                sender,
                context,
                &ask,
            )
        });

        let looked = async move {
            let online = |located: LocatePlayersRsp| {
                let player = located.players.into_iter().next();
                let player = player.filter(|player| player.presence == PlayerPresence::ONLINE);
                player.and_then(|player| ServerId::new(player.game_id))
            };
            let remote = match home {
                None => player.await.map(|located| Remote::Player(online(located))),
                Some(home) => match tokio::join!(player, home) {
                    (Ok(located), Ok(home)) => Ok(Remote::Home {
                        hosted: ServerId::new(home.game_id).filter(|_| home.hosted),
                        online: online(located),
                    }),
                    (Err(refused), _) | (_, Err(refused)) => Err(refused),
                },
            };
            Looked { partition, intent, asked, remote }
        };
        self.lookups.spawn(looked.in_current_span());
    }

    fn on_looked(&mut self, looked: Result<Looked, tokio::task::JoinError>) {
        let Looked { partition, intent, asked, remote } = match looked {
            Ok(looked) => looked,
            Err(error) => {
                warn!("transfer lookup task failed: {error}");
                return;
            }
        };

        if !self.owned.contains_key(&partition) {
            let moved = format!("node partition {} moved", partition.0);
            self.hold(
                None,
                held_failure(asked.reply, FailStatus::Unavailable, moved),
            );
            return;
        }
        match remote {
            Ok(remote) => self.begin(partition, intent, Some(remote), asked),
            Err(refused) => {
                let reply = held_failure(asked.reply, refused.status, refused.error);
                self.hold(None, reply);
            }
        }
    }

    fn begin(
        &mut self,
        partition: Partition,
        intent: LoginIntent,
        remote: Option<Remote>,
        asked: Asked<LoginBeginReq, LoginBeginRsp>,
    ) {
        let (gate, uid) = (asked.sender.id, Uid(asked.message.uid));
        let session = asked.message.session_id;
        let now = Instant::now();
        let result = self
            .store
            .login_begin_with(gate, session, uid, intent, remote, now);
        let reply = begin_reply(result);

        metrics::login(reply.outcome);
        if reply.outcome == LoginOutcome::GRANTED {
            info!("login of {uid} granted on game {}", reply.game_server_id);
        }

        self.hold(Some(partition), held_reply(asked.reply, reply));
    }

    fn on_login_commit(&mut self, asked: Asked<LoginCommitReq, LoginCommitRsp>) {
        if asked.sender.kind != ServiceKind::Game {
            let refused = "only a game commits logins".to_owned();
            self.hold(
                None,
                held_failure(asked.reply, FailStatus::BadRequest, refused),
            );
            return;
        }

        let uid = Uid(asked.message.uid);
        let Some((partition, asked)) = self.local(uid, NodeRelayOp::LOGIN_COMMIT, asked) else {
            return;
        };
        let game = asked.sender.id;
        let result = match LoginEpoch::new(asked.message.login_epoch) {
            Some(epoch) => self.store.login_commit(game, uid, epoch),
            None => Err(CommitRefusal::NotPending),
        };

        let (outcome, current) = match result {
            Ok(()) => (CommitOutcome::COMMITTED, 0),
            Err(CommitRefusal::Superseded { current }) => {
                (CommitOutcome::SUPERSEDED, current.get())
            }
            Err(CommitRefusal::NotPending) => (CommitOutcome::NOT_PENDING, 0),
        };

        metrics::commit(outcome);

        let reply = LoginCommitRsp {
            retcode: Retcode::SUCC.0,
            outcome,
            current_epoch: current,
            ..LoginCommitRsp::default()
        };

        self.hold(Some(partition), held_reply(asked.reply, reply));
    }

    fn on_login_abort(&mut self, notify: Incoming<LoginAbortNotify>) {
        let uid = Uid(notify.message.uid);
        if !self.owns(uid) {
            return;
        }
        if let Some(epoch) = LoginEpoch::new(notify.message.login_epoch) {
            let game = (notify.sender.kind == ServiceKind::Game).then_some(notify.sender.id);
            self.store.login_abort(uid, epoch, game);
        }
    }

    fn on_player_status(&mut self, notify: Incoming<PlayerStatusNotify>) {
        if !from_game(&notify.sender, "player status") {
            return;
        }
        let updates: Vec<StatusUpdate> = notify
            .message
            .players
            .iter()
            .filter(|status| self.owns(Uid(status.uid)))
            .filter_map(|status| {
                Some(StatusUpdate {
                    uid: Uid(status.uid),
                    state: reported_state(status.presence)?,
                    epoch: LoginEpoch::new(status.login_epoch)?,
                })
            })
            .collect();
        self.store.player_status(notify.sender.id, &updates);
    }

    /// Takes the players and homes of this node's partitions, and relays each other partition's.
    fn on_reannounce(&mut self, asked: Asked<ReannounceReq, ReannounceRsp>) {
        let Asked { message, sender, context, reply, via } = asked;
        let mut parts: BTreeMap<Partition, ReannounceReq> = BTreeMap::new();
        let mut local = ReannounceReq::default();
        for player in message.players {
            let partition = self.map.of_uid(Uid(player.uid));
            match self.owned.contains_key(&partition) {
                true => local.players.push(player),
                false => parts.entry(partition).or_default().players.push(player),
            }
        }
        for home in message.homes {
            let partition = self.map.of_uid(Uid(home.owner_uid));
            match self.owned.contains_key(&partition) {
                true => local.homes.push(home),
                false => parts.entry(partition).or_default().homes.push(home),
            }
        }
        if via.is_some() {
            parts.clear();
        }

        let players: Vec<AnnouncedPlayer> =
            local.players.iter().filter_map(announced_player).collect();
        let homes: Vec<AnnouncedHome> = local
            .homes
            .iter()
            .filter_map(|home| {
                Some(AnnouncedHome {
                    owner: Uid(home.owner_uid),
                    epoch: HomeEpoch::new(home.home_epoch)?,
                })
            })
            .collect();

        let outcome = self.store.reannounce(&sender, &players, &homes);
        self.hold(
            None,
            Held::Evict {
                players: outcome.displaced_players,
                homes: outcome.displaced_homes,
                context: context.clone(),
            },
        );

        let uids = |uids: Vec<Uid>| uids.into_iter().map(|uid| uid.0).collect();
        let answered = ReannounceRsp {
            retcode: Retcode::SUCC.0,
            conflicting_uids: uids(outcome.conflicting_players),
            conflicting_homes: uids(outcome.conflicting_homes),
            ..ReannounceRsp::default()
        };

        let parts = self.relay_parts(NodeRelayOp::REANNOUNCE, &sender, &context, parts);
        self.gather(reply, answered, parts, |mut all, parts| {
            for part in parts {
                all.conflicting_uids.extend(part.conflicting_uids);
                all.conflicting_homes.extend(part.conflicting_homes);
            }
            all
        });
    }

    /// Tells each game that lost a player or home to the reannounce to drop it.
    async fn evict_displaced(
        &self,
        players: Vec<(ServerId, Uid)>,
        homes: Vec<(ServerId, Uid, HomeEpoch)>,
        context: &Context,
    ) {
        let relogin = CloseReason::ServerRelogin.code();
        for (holder, uid) in players {
            let context = context.with_uid(uid);
            if let Err(error) = send_kick(&self.broker, holder, uid, relogin, &context).await {
                warn!(
                    "kick of displaced {uid} not sent to game {}: {error}",
                    holder.get()
                );
            }
        }

        for (holder, owner, epoch) in homes {
            let context = context.with_uid(owner);
            if let Err(error) = self.send_home_drop(holder, owner, epoch, &context).await {
                warn!(
                    "drop of displaced home {owner} not sent to game {}: {error}",
                    holder.get()
                );
            }
        }
    }

    fn on_locate(&mut self, asked: Asked<LocatePlayersReq, LocatePlayersRsp>) {
        let Asked { message, sender, context, reply, via } = asked;
        let mut parts: BTreeMap<Partition, LocatePlayersReq> = BTreeMap::new();
        let mut players = Vec::new();
        for uid in message.uids {
            let partition = self.map.of_uid(Uid(uid));
            if self.owned.contains_key(&partition) {
                players.extend(self.player_location(Uid(uid)));
            } else if via.is_none() {
                parts.entry(partition).or_default().uids.push(uid);
            }
        }

        let located = LocatePlayersRsp {
            retcode: Retcode::SUCC.0,
            players,
            ..LocatePlayersRsp::default()
        };
        let parts = self.relay_parts(NodeRelayOp::LOCATE, &sender, &context, parts);
        self.gather(reply, located, parts, |mut all, parts| {
            all.players
                .extend(parts.into_iter().flat_map(|part| part.players));
            all
        });
    }

    fn player_location(&self, uid: Uid) -> Option<PlayerLocation> {
        let entry = self.store.located(uid)?;
        let presence = match entry.state {
            PlayerState::Online => PlayerPresence::ONLINE,
            PlayerState::SaveWait => PlayerPresence::SAVE_WAIT,
            PlayerState::Pending => PlayerPresence::PENDING,
        };
        let (gate_id, session_id) = entry
            .gate
            .map_or((0, 0), |(gate, session)| (gate.get(), session));
        Some(PlayerLocation {
            uid: uid.0,
            presence,
            game_id: entry.game.get(),
            gate_id,
            session_id,
            ..PlayerLocation::default()
        })
    }

    /// Sent at once, as a kick writes nothing.
    fn on_kick(&mut self, asked: Asked<KickPlayerReq, KickPlayerRsp>) {
        let uid = Uid(asked.message.uid);
        let Some((_, asked)) = self.local(uid, NodeRelayOp::KICK, asked) else {
            return;
        };
        let game = self.store.locate(uid).map(|entry| entry.game);
        let (broker, reason) = (self.broker.clone(), asked.message.reason);
        let (context, reply) = (asked.context.with_uid(uid), asked.reply);
        let kicked = async move {
            let mut outcome = KickOutcome::NOT_ONLINE;
            if let Some(game) = game {
                if let Err(error) = send_kick(&broker, game, uid, reason, &context).await {
                    warn!("kick of {uid} not sent to game {}: {error}", game.get());
                    answer(reply.fail(FailStatus::Internal, &error.to_string()).await);
                    return;
                }
                outcome = KickOutcome::KICKED;
            }

            metrics::kick(outcome);
            let kicked = KickPlayerRsp {
                retcode: Retcode::SUCC.0,
                outcome,
                ..KickPlayerRsp::default()
            };
            answer(reply.send(&kicked).await);
        };
        tokio::spawn(kicked.in_current_span());
    }

    async fn send_home_drop(
        &self,
        game: ServerId,
        owner: Uid,
        epoch: HomeEpoch,
        context: &Context,
    ) -> Result<(), BrokerError> {
        let topic = self.broker.topic_to(&game::HOME_DROP, game);
        let notify = DropHomeNotify {
            owner_uid: owner.0,
            home_epoch: epoch.get(),
            ..DropHomeNotify::default()
        };
        self.broker.publish(&topic, &notify, context).await
    }

    /// Whether a count or list should take `uid`: every owned one, or the relayed partition's.
    fn counted(&self, via: Option<Partition>) -> impl Fn(Uid) -> bool + use<> {
        let map = self.map;
        move |uid| via.is_none_or(|partition| map.of_uid(uid) == partition)
    }

    fn on_count(&mut self, asked: Asked<OnlineCountReq, OnlineCountRsp>) {
        let Asked { message, sender, context, reply, via } = asked;
        let count = self.store.online_count(self.counted(via));
        let games = count
            .games
            .iter()
            .map(|game| online_count_rsp::PerGame {
                game_id: game.game.get(),
                online: game.online,
                save_wait: game.save_wait,
                ..online_count_rsp::PerGame::default()
            })
            .collect();
        let counted = OnlineCountRsp {
            retcode: Retcode::SUCC.0,
            total: count.total,
            games,
            ..OnlineCountRsp::default()
        };

        let elsewhere: Vec<Partition> = match via {
            Some(_) => Vec::new(),
            None => self.elsewhere().collect(),
        };
        let asks = elsewhere
            .into_iter()
            .map(|partition| (partition, message.clone()));
        let parts = self.relay_parts(NodeRelayOp::COUNT, &sender, &context, asks);
        self.gather(reply, counted, parts, merge_counts);
    }

    fn on_hold(&mut self, asked: Asked<HoldLoginsReq, HoldLoginsRsp>) {
        let uid = Uid(asked.message.uid);
        let Some((partition, asked)) = self.local(uid, NodeRelayOp::HOLD, asked) else {
            return;
        };
        let hold = Duration::from_millis(u64::from(asked.message.hold_ms));
        let held = self.store.hold(uid, hold, Instant::now());

        let retcode = match held {
            Ok(()) => Retcode::SUCC,
            Err(_) => Retcode::ANOTHER_LOGIN,
        };

        let reply = HoldLoginsRsp { retcode: retcode.0, ..HoldLoginsRsp::default() };
        self.hold(Some(partition), held_reply(asked.reply, reply));
    }

    fn on_nickname(&mut self, notify: Incoming<NicknameChangedNotify>) {
        if !from_game(&notify.sender, "nickname") {
            return;
        }

        for player in &notify.message.players {
            let uid = Uid(player.uid);
            if self.owns(uid) {
                self.store
                    .set_nickname(notify.sender.id, uid, &player.nickname);
            }
        }
    }

    fn on_list_online(&mut self, asked: Asked<ListOnlineReq, ListOnlineRsp>) {
        let Asked { message, sender, context, reply, via } = asked;
        let online = self.store.list_online(&message.prefix, self.counted(via));
        let players = online
            .into_iter()
            .map(|(uid, nickname)| PlayerNickname {
                uid: uid.0,
                nickname: nickname.to_owned(),
                ..PlayerNickname::default()
            })
            .collect();
        let listed = ListOnlineRsp {
            retcode: Retcode::SUCC.0,
            players,
            ..ListOnlineRsp::default()
        };

        let elsewhere: Vec<Partition> = match via {
            Some(_) => Vec::new(),
            None => self.elsewhere().collect(),
        };
        let asks = elsewhere
            .into_iter()
            .map(|partition| (partition, message.clone()));
        let parts = self.relay_parts(NodeRelayOp::ONLINE, &sender, &context, asks);
        self.gather(reply, listed, parts, |mut all, parts| {
            all.players
                .extend(parts.into_iter().flat_map(|part| part.players));
            all.players.sort_unstable_by_key(|player| player.uid);
            all
        });
    }

    fn on_home_claim(&mut self, asked: Asked<ClaimHomeReq, ClaimHomeRsp>) {
        if asked.sender.kind != ServiceKind::Game {
            let refused = "only a game claims homes".to_owned();
            self.hold(
                None,
                held_failure(asked.reply, FailStatus::BadRequest, refused),
            );
            return;
        }

        let owner = Uid(asked.message.owner_uid);
        let Some((partition, asked)) = self.local(owner, NodeRelayOp::HOME_CLAIM, asked) else {
            return;
        };
        let game = asked.sender.id;
        let claim = self.store.home_claim(game, owner);
        let (outcome, game_id, home_epoch) = match claim {
            HomeClaim::Granted(epoch) => (HomeClaimOutcome::GRANTED, game.get(), epoch.get()),
            HomeClaim::HostedElsewhere(host) => (HomeClaimOutcome::HOSTED_ELSEWHERE, host.get(), 0),
        };

        let reply = ClaimHomeRsp {
            retcode: Retcode::SUCC.0,
            outcome,
            game_id,
            home_epoch,
            ..ClaimHomeRsp::default()
        };

        self.hold(Some(partition), held_reply(asked.reply, reply));
    }

    fn on_home_release(&mut self, notify: Incoming<ReleaseHomeNotify>) {
        if !from_game(&notify.sender, "home release") {
            return;
        }

        let owner = Uid(notify.message.owner_uid);
        if !self.owns(owner) {
            return;
        }
        if let Some(epoch) = HomeEpoch::new(notify.message.home_epoch) {
            self.store.home_release(notify.sender.id, owner, epoch);
        }
    }

    fn on_home_locate(&mut self, asked: Asked<LocateHomeReq, LocateHomeRsp>) {
        let owner = Uid(asked.message.owner_uid);
        let Some((partition, asked)) = self.local(owner, NodeRelayOp::HOME_LOCATE, asked) else {
            return;
        };
        let host = self.store.home_locate(owner);
        let reply = LocateHomeRsp {
            retcode: Retcode::SUCC.0,
            hosted: host.is_some(),
            game_id: host.map_or(0, ServerId::get),
            ..LocateHomeRsp::default()
        };
        self.hold(Some(partition), held_reply(asked.reply, reply));
    }

    fn on_commands_list(&mut self, asked: Asked<ListCommandsReq, ListCommandsRsp>) {
        let listing = match asked.message.stock {
            true => CommandListing::WithStock,
            false => CommandListing::Custom,
        };

        let commands = self
            .store
            .commands(listing)
            .into_iter()
            .map(|row| CommandRow {
                info: Some(row.info.clone()),
                server_ids: row.servers.iter().map(|id| id.get()).collect(),
                differs: row.differs,
                ..CommandRow::default()
            })
            .collect();
        let reply = ListCommandsRsp {
            retcode: Retcode::SUCC.0,
            commands,
            ..ListCommandsRsp::default()
        };
        self.hold(None, held_reply(asked.reply, reply));
    }

    fn on_command_servers(&mut self, asked: Asked<CommandServersReq, CommandServersRsp>) {
        let matching = match asked.message.names_only {
            true => CommandMatch::NameOnly,
            false => CommandMatch::NameOrAlias,
        };
        let servers = self.store.command_servers(&asked.message.name, matching);
        let reply = CommandServersRsp {
            retcode: Retcode::SUCC.0,
            server_ids: servers.iter().map(|id| id.get()).collect(),
            ..CommandServersRsp::default()
        };
        self.hold(None, held_reply(asked.reply, reply));
    }

    async fn publish_changes(&self, changes: Vec<StoreChange>, context: &Context) {
        let topic = self.broker.topic(&node::SERVER_CHANGED);
        for change in changes {
            if matches!(&change, StoreChange::ServerUp(up) if up.kind == ServiceKind::Sdk)
                && self.store.list(Some(ServiceKind::Sdk)).len() == 1
            {
                self.publish_sdk_back(context).await;
            }

            let notify = match change {
                StoreChange::ServerUp(identity) => {
                    info!("{} {} registered", identity.kind.label(), identity.id.get());
                    let record = self.store.servers.get(identity.kind, identity.id);
                    ServerChangedNotify {
                        server: Some(record.map_or_else(|| identity_info(&identity), server_info)),
                        change: ServerChange::UP,
                        ..ServerChangedNotify::default()
                    }
                }
                StoreChange::ServerDown { identity, reason, players_purged, homes_purged } => {
                    let (kind, id) = (identity.kind.label(), identity.id.get());
                    let (label, players, homes) = (reason.label(), players_purged, homes_purged);
                    info!("{kind} {id} down ({label}), dropped {players} players, {homes} homes");
                    metrics::server_down(reason);
                    ServerChangedNotify {
                        server: Some(identity_info(&identity)),
                        change: ServerChange::DOWN,
                        down_reason: reason.code(),
                        ..ServerChangedNotify::default()
                    }
                }
                StoreChange::RecoveryFinished => {
                    info!("recovery window over, serving logins");
                    continue;
                }
            };

            if let Err(error) = self.broker.publish(&topic, &notify, context).await {
                warn!("server change not published: {error}");
            }
        }
    }

    async fn publish_sdk_back(&self, context: &Context) {
        info!("an sdk is live again, games recheck their accounts");
        let topic = self.broker.topic(&node::SDK_BACK);
        let notify = SdkBackNotify::default();
        if let Err(error) = self.broker.publish(&topic, &notify, context).await {
            warn!("sdk back not published: {error}");
        }
    }
}

/// A relayed request's parts, before its body is decoded.
struct RelayedAsk {
    partition: Partition,
    caller: Sender,
    context: Context,
    responder: Responder<NodeRelayRsp>,
    body: Vec<u8>,
}

fn merge_counts(mut all: OnlineCountRsp, parts: Vec<OnlineCountRsp>) -> OnlineCountRsp {
    let mut games: BTreeMap<u32, online_count_rsp::PerGame> = BTreeMap::new();
    for part in std::iter::once(std::mem::take(&mut all.games))
        .chain(parts.iter().map(|part| part.games.clone()))
    {
        for game in part {
            let merged = games
                .entry(game.game_id)
                .or_insert_with(|| online_count_rsp::PerGame {
                    game_id: game.game_id,
                    ..online_count_rsp::PerGame::default()
                });
            merged.online += game.online;
            merged.save_wait += game.save_wait;
        }
    }
    all.total += parts.iter().map(|part| part.total).sum::<u32>();
    all.games = games.into_values().collect();

    all
}

async fn send_kick(
    broker: &Broker,
    game: ServerId,
    uid: Uid,
    reason: u32,
    context: &Context,
) -> Result<(), BrokerError> {
    let topic = broker.topic_to(&game::PLAYER_KICK, game);
    let notify = KickPlayerNotify { uid: uid.0, reason, ..KickPlayerNotify::default() };
    broker.publish(&topic, &notify, context).await
}

/// Ids are unique per kind only, so gate 1 must not pass for game 1.
fn from_game(sender: &Sender, what: &str) -> bool {
    let game = sender.kind == ServiceKind::Game;
    if !game {
        let (kind, id) = (sender.kind.label(), sender.id.get());
        debug!("{what} from {kind} {id} ignored: only games send it");
    }

    game
}

fn identity(sender: &Sender) -> Identity {
    Identity {
        scope: sender.scope.clone(),
        kind: sender.kind,
        id: sender.id,
        incarnation: sender.incarnation,
    }
}

fn identity_info(identity: &Identity) -> ServerInfo {
    ServerInfo {
        kind: u32::from(identity.kind as u8),
        server_id: identity.id.get(),
        incarnation: identity.incarnation.get(),
        ..ServerInfo::default()
    }
}

fn server_info(record: &ServerRecord) -> ServerInfo {
    ServerInfo {
        endpoints: record.endpoints.clone(),
        load: record.load.current.saturating_add(record.optimistic),
        max_load: record.load.max,
        status: record.state.status(),
        ..identity_info(&record.identity)
    }
}

fn reported_state(presence: PlayerPresence) -> Option<ReportedState> {
    match presence {
        PlayerPresence::ONLINE => Some(ReportedState::Online),
        PlayerPresence::SAVE_WAIT => Some(ReportedState::SaveWait),
        PlayerPresence::OFFLINE => Some(ReportedState::Offline),
        _ => None,
    }
}

fn login_intent(intent: Option<&login_begin_req::Intent>) -> Option<LoginIntent> {
    Some(match intent? {
        login_begin_req::Intent::Fresh(_) => LoginIntent::Fresh,
        login_begin_req::Intent::TransferToPlayer(host) => {
            LoginIntent::TransferToPlayer(Uid(*host))
        }
        login_begin_req::Intent::TransferToHome(owner) => LoginIntent::TransferToHome(Uid(*owner)),
    })
}

/// The reply for a begin result, naming the game a grant or a refusal points at.
fn begin_reply(result: Result<LoginGrant, LoginRefusal>) -> LoginBeginRsp {
    let mut reply = LoginBeginRsp {
        retcode: Retcode::SUCC.0,
        ..LoginBeginRsp::default()
    };
    reply.outcome = match result {
        Ok(grant) => {
            reply.game_server_id = grant.game.get();
            reply.login_epoch = grant.epoch.get();
            LoginOutcome::GRANTED
        }
        Err(LoginRefusal::StillOnlineElsewhere(game)) => {
            reply.game_server_id = game.get();
            LoginOutcome::STILL_ONLINE_ELSEWHERE
        }
        Err(LoginRefusal::Recovering) => LoginOutcome::NODE_RECOVERING,
        Err(LoginRefusal::NoGameServer) => LoginOutcome::NO_GAME_SERVER,
        Err(LoginRefusal::TargetOffline) => LoginOutcome::TARGET_OFFLINE,
        Err(LoginRefusal::Held) => LoginOutcome::HELD,
    };

    reply
}

fn announced_player(status: &PlayerStatus) -> Option<AnnouncedPlayer> {
    let gate = ServerId::new(status.gate_id).map(|gate| (gate, status.session_id));
    Some(AnnouncedPlayer {
        uid: Uid(status.uid),
        state: reported_state(status.presence)?,
        epoch: LoginEpoch::new(status.login_epoch)?,
        gate,
    })
}

/// Every subscription ends together, when the broker closes.
fn or_closed<T>(next: Option<T>) -> Result<T, NodeError> {
    next.ok_or(NodeError::Broker(BrokerError::Closed))
}

/// A request or notify, so `traced` serves both.
trait Delivered {
    fn context(&self) -> &Context;
}

impl<Q, R> Delivered for Request<Q, R> {
    fn context(&self) -> &Context {
        &self.context
    }
}

impl<M> Delivered for Incoming<M> {
    fn context(&self) -> &Context {
        &self.context
    }
}

/// Runs `handle` in the message's `rpc` span.
///
/// A closed subscription ends `serve`.
fn traced<T: Delivered>(next: Option<T>, handle: impl FnOnce(T)) -> Result<(), NodeError> {
    let message = or_closed(next)?;
    let span = message.context().span();
    let started = Instant::now();
    span.in_scope(|| handle(message));
    metrics::handled(started.elapsed());

    Ok(())
}

/// A failed reply only means the caller times out, so it is not worth more than a debug line.
fn answer(sent: Result<(), BrokerError>) {
    if let Err(error) = sent {
        debug!("node reply failed: {error}");
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_common::proto::PingRsp;
    use open_shen_transport::catalogue::{game, node};
    use open_shen_transport::proto::{
        AnnouncedHomeBody, KickOutcome, KickPlayerReq, ListServersReq, LoginBeginReq, LoginOutcome,
        NodeResyncNotify, NodeStartedNotify, RegisterServerReq, ServerChange,
        ServerUnreachableNotify, login_begin_req,
    };
    use open_shen_transport::{
        Context, Delivery, Identity, InProcessBus, Region, Scope, ServerId, ServiceKind,
        Subscription,
    };
    use open_shen_types::CloseReason;
    use tokio::task::JoinHandle;

    use super::*;
    use crate::store::DownReason;

    const PROBE_WAIT: Duration = Duration::from_secs(2);
    /// A missing message fails the test instead of hanging it.
    const WAIT: Duration = Duration::from_secs(30);

    fn dev() -> Scope {
        Scope::Region(Region::new("dev").unwrap())
    }

    fn broker(bus: &InProcessBus, kind: ServiceKind, id: u32) -> Broker {
        let scope = if kind.is_global() {
            Scope::Global
        } else {
            dev()
        };
        let identity = Identity::new(scope, kind, ServerId::new(id).unwrap()).unwrap();
        let config = toml::from_str("kind = \"in_process\"").unwrap();
        Broker::in_process(bus, identity, &config)
    }

    struct Running {
        task: JoinHandle<Result<(), NodeError>>,
        shutdown: CancellationToken,
        started: NodeStartedNotify,
        incarnation: Incarnation,
    }

    impl Running {
        async fn stop(self) {
            self.shutdown.cancel();
            self.task.await.unwrap().unwrap();
        }
    }

    /// Spawns node 1 and waits for its `node.started`, so every subject is served.
    async fn start_node(bus: &InProcessBus) -> Running {
        let watcher = broker(bus, ServiceKind::Admin, 1);
        let mut started = watcher
            .subscribe(&watcher.topic(&node::STARTED), Delivery::Fanout)
            .await
            .unwrap();
        let shutdown = CancellationToken::new();
        let node = broker(bus, ServiceKind::Node, 1);
        let incarnation = node.identity().incarnation;
        let task = tokio::spawn(run(NodeConfig::default(), node, shutdown.clone()));
        let started = tokio::time::timeout(WAIT, started.next()).await;
        let started = started.expect("node started in time").unwrap().message;
        Running { task, shutdown, started, incarnation }
    }

    async fn register(server: &Broker) {
        let route = node::SERVER_REGISTER.to(&dev()).unwrap();
        let request = RegisterServerReq::default();
        server
            .request(&route, &request, &Context::default())
            .await
            .unwrap();
    }

    async fn changes(
        watcher: &Broker,
    ) -> Subscription<open_shen_transport::proto::ServerChangedNotify> {
        let topic = watcher.topic(&node::SERVER_CHANGED);
        watcher.subscribe(&topic, Delivery::Fanout).await.unwrap()
    }

    async fn report_unreachable(gate: &Broker, server: &Broker) {
        let incarnation = server.identity().incarnation.get();
        report_unreachable_as(gate, server, incarnation).await;
    }

    async fn report_unreachable_as(gate: &Broker, server: &Broker, incarnation: u64) {
        let identity = server.identity();
        let notify = ServerUnreachableNotify {
            kind: u32::from(identity.kind as u8),
            server_id: identity.id.get(),
            incarnation,
            ..ServerUnreachableNotify::default()
        };
        let topic = gate.topic(&node::SERVER_UNREACHABLE);
        gate.publish(&topic, &notify, &Context::default())
            .await
            .unwrap();
    }

    async fn listed(client: &Broker) -> Vec<(u32, u32)> {
        let route = node::SERVER_LIST.to(&dev()).unwrap();
        let request = ListServersReq::default();
        let reply = client
            .request(&route, &request, &Context::default())
            .await
            .unwrap();
        reply
            .servers
            .iter()
            .map(|server| (server.kind, server.server_id))
            .collect()
    }

    async fn kick(admin: &Broker, uid: u32, context: &Context) -> KickOutcome {
        let request = KickPlayerReq {
            uid,
            reason: CloseReason::ServerKick.code(),
            ..KickPlayerReq::default()
        };
        let route = admin.route(&node::PLAYER_KICK);
        admin
            .request(&route, &request, context)
            .await
            .unwrap()
            .outcome
    }

    #[test]
    fn a_wall_clock_before_1970_is_a_startup_error() {
        let before = UNIX_EPOCH - Duration::from_secs(1);
        let after = UNIX_EPOCH + Duration::from_secs(2);

        assert!(matches!(
            wall_micros(before),
            Err(NodeError::ClockBeforeEpoch)
        ));
        assert_eq!(wall_micros(after).unwrap(), 2_000_000);
    }

    #[tokio::test(start_paused = true)]
    async fn node_started_is_published_on_startup() {
        let bus = InProcessBus::new();

        let node = start_node(&bus).await;

        assert_eq!(node.started.node_incarnation, node.incarnation.get());
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_running_node_answers_its_own_ping() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let prober = broker(&bus, ServiceKind::Admin, 1);
        let (region, id) = (dev(), ServerId::new(1).unwrap());
        let route = server::PING.to(&region, ServiceKind::Node, id).unwrap();

        let (request, context) = (PingReq::default(), Context::default());
        let answer = prober.request_with_timeout(&route, &request, &context, WAIT);

        let answer: PingRsp = answer.await.expect("node answers its ping");
        assert_eq!(answer.incarnation, node.incarnation.get());
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn node_stops_with_an_error_when_its_broker_closes() {
        let bus = InProcessBus::new();
        let node = broker(&bus, ServiceKind::Node, 1);
        let task = tokio::spawn(run(
            NodeConfig::default(),
            node.clone(),
            CancellationToken::new(),
        ));
        tokio::time::sleep(PROBE_WAIT).await;

        node.close().await.unwrap();
        let ended = tokio::time::timeout(WAIT, task).await;

        let ended = ended.expect("node ends once its broker closes").unwrap();
        assert!(matches!(ended, Err(NodeError::Broker(BrokerError::Closed))));
    }

    #[tokio::test(start_paused = true)]
    async fn second_node_in_one_region_refuses_to_start() {
        let bus = InProcessBus::new();
        let first = start_node(&bus).await;

        let second = broker(&bus, ServiceKind::Node, 2);
        let refused = run(NodeConfig::default(), second, CancellationToken::new()).await;

        assert!(matches!(refused, Err(NodeError::AnotherNode(region)) if region == "dev"));
        first.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_node_answering_slower_than_a_second_still_refuses_a_second_node() {
        let bus = InProcessBus::new();
        let first = broker(&bus, ServiceKind::Node, 1);
        let list = node::SERVER_LIST.to(&dev()).unwrap();
        let mut lists: Service<ListServersReq, ListServersRsp> =
            first.serve(&list, Delivery::Fanout).await.unwrap();
        let slow = tokio::spawn(async move {
            let request = lists.next().await.unwrap();
            tokio::time::sleep(Duration::from_secs(2)).await;
            request.reply(&ListServersRsp::default()).await.unwrap();
        });

        let second = broker(&bus, ServiceKind::Node, 2);
        let refused = run(NodeConfig::default(), second, CancellationToken::new());
        let refused = tokio::time::timeout(WAIT, refused).await;

        let refused = refused.expect("startup ends once the other node answers");
        assert!(matches!(refused, Err(NodeError::AnotherNode(region)) if region == "dev"));
        slow.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn kick_is_published_to_the_game_holding_the_player() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (game_server, gate, admin) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
            broker(&bus, ServiceKind::Admin, 1),
        );
        register(&game_server).await;
        let kick_topic = game_server.topic_to(&game::PLAYER_KICK, ServerId::new(1).unwrap());
        let mut kicks = game_server
            .subscribe(&kick_topic, Delivery::Fanout)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_secs(11)).await;
        let login = LoginBeginReq {
            uid: 7,
            session_id: 3,
            intent: Some(login_begin_req::Intent::Fresh(true)),
            ..LoginBeginReq::default()
        };
        let route = gate.route(&node::LOGIN_BEGIN);
        let granted = gate
            .request(&route, &login, &Context::default())
            .await
            .unwrap();

        let context = Context::new_trace();
        let outcome = kick(&admin, 7, &context).await;
        let kicked = tokio::time::timeout(WAIT, kicks.next()).await.unwrap();
        let (notify, kicked_context) = kicked
            .map(|kicked| (kicked.message, kicked.context))
            .unwrap();

        assert_eq!(
            (granted.outcome, granted.game_server_id),
            (LoginOutcome::GRANTED, 1)
        );
        assert_eq!(outcome, KickOutcome::KICKED);
        assert_eq!(
            (notify.uid, notify.reason),
            (7, CloseReason::ServerKick.code())
        );
        let carried = (kicked_context.trace, kicked_context.uid);
        assert_eq!(
            carried,
            (context.trace, Some(Uid(7))),
            "the kick lost its trace"
        );
        node.stop().await;
    }

    async fn reannounce(game_server: &Broker, uid: u32, epoch: u64) -> ReannounceRsp {
        let player = PlayerStatus {
            uid,
            presence: PlayerPresence::ONLINE,
            login_epoch: epoch,
            ..PlayerStatus::default()
        };
        let request = ReannounceReq { players: vec![player], ..ReannounceReq::default() };
        let route = game_server.route(&node::PLAYER_REANNOUNCE);
        game_server
            .request(&route, &request, &Context::default())
            .await
            .unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn reannounce_conflict_kicks_the_player_on_the_losing_game() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (first, second) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Game, 2),
        );
        register(&first).await;
        register(&second).await;
        let kick_topic = first.topic_to(&game::PLAYER_KICK, ServerId::new(1).unwrap());
        let mut kicks = first
            .subscribe(&kick_topic, Delivery::Fanout)
            .await
            .unwrap();
        reannounce(&first, 7, 10).await;

        let reply = reannounce(&second, 7, 20).await;
        let notify = tokio::time::timeout(WAIT, kicks.next())
            .await
            .unwrap()
            .unwrap()
            .message;

        assert!(reply.conflicting_uids.is_empty());
        assert_eq!(
            (notify.uid, notify.reason),
            (7, CloseReason::ServerRelogin.code())
        );
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_lower_incarnation_register_and_reannounce_get_succ_and_are_ignored() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let newer = broker(&bus, ServiceKind::Game, 1);
        let lower = Incarnation::new(newer.identity().incarnation.get() - 1).unwrap();
        let older = Identity { incarnation: lower, ..newer.identity().clone() };
        let config = toml::from_str("kind = \"in_process\"").unwrap();
        let older = Broker::in_process(&bus, older, &config);
        register(&newer).await;

        let route = node::SERVER_REGISTER.to(&dev()).unwrap();
        let registered = older
            .request(&route, &RegisterServerReq::default(), &Context::default())
            .await
            .unwrap();
        let reannounced = reannounce(&older, 7, 10).await;
        let request = LocatePlayersReq { uids: vec![7], ..LocatePlayersReq::default() };
        let route = older.route(&node::PLAYER_LOCATE);
        let located = older
            .request(&route, &request, &Context::default())
            .await
            .unwrap();

        assert_eq!(registered.retcode, Retcode::SUCC.0);
        assert_eq!(reannounced.retcode, Retcode::SUCC.0);
        assert!(reannounced.conflicting_uids.is_empty());
        assert!(located.players.is_empty());
        node.stop().await;
    }

    async fn reannounce_home(game_server: &Broker, owner: u32, epoch: u64) {
        let home = AnnouncedHomeBody {
            owner_uid: owner,
            home_epoch: epoch,
            ..AnnouncedHomeBody::default()
        };
        let request = ReannounceReq { homes: vec![home], ..ReannounceReq::default() };
        let route = game_server.route(&node::PLAYER_REANNOUNCE);
        game_server
            .request(&route, &request, &Context::default())
            .await
            .unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn reannounce_conflict_drops_the_home_on_the_losing_game() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (first, second) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Game, 2),
        );
        register(&first).await;
        register(&second).await;
        let drop_topic = first.topic_to(&game::HOME_DROP, ServerId::new(1).unwrap());
        let mut drops = first
            .subscribe(&drop_topic, Delivery::Fanout)
            .await
            .unwrap();
        reannounce_home(&first, 7, 10).await;

        reannounce_home(&second, 7, 20).await;
        let notify = tokio::time::timeout(WAIT, drops.next())
            .await
            .unwrap()
            .unwrap()
            .message;

        assert_eq!((notify.owner_uid, notify.home_epoch), (7, 10));
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_gate_cannot_commit_a_login_for_the_game_sharing_its_id() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;
        tokio::time::sleep(Duration::from_secs(11)).await;
        let login = LoginBeginReq {
            uid: 7,
            session_id: 3,
            intent: Some(login_begin_req::Intent::Fresh(true)),
            ..LoginBeginReq::default()
        };
        let route = gate.route(&node::LOGIN_BEGIN);
        let granted = gate
            .request(&route, &login, &Context::default())
            .await
            .unwrap();
        let commit = LoginCommitReq {
            uid: 7,
            login_epoch: granted.login_epoch,
            ..LoginCommitReq::default()
        };
        let route = gate.route(&node::LOGIN_COMMIT);

        let by_gate = gate.request(&route, &commit, &Context::default()).await;
        let by_game = game_server
            .request(&route, &commit, &Context::default())
            .await
            .unwrap();

        let refused = matches!(
            by_gate,
            Err(BrokerError::Remote { status: FailStatus::BadRequest, .. })
        );
        assert!(refused, "{by_gate:?}");
        assert_eq!(by_game.outcome, CommitOutcome::COMMITTED);
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_registration_reply_carries_node_s_server_ttl() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let game_server = broker(&bus, ServiceKind::Game, 1);

        let route = node::SERVER_REGISTER.to(&dev()).unwrap();
        let request = RegisterServerReq::default();
        let context = Context::default();

        let reply = game_server.request(&route, &request, &context).await;
        let reply = reply.unwrap();
        assert_eq!(reply.server_ttl_ms, 15_000);
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn locate_reports_a_pending_login_as_pending() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;
        tokio::time::sleep(Duration::from_secs(11)).await;
        let login = LoginBeginReq {
            uid: 7,
            session_id: 3,
            intent: Some(login_begin_req::Intent::Fresh(true)),
            ..LoginBeginReq::default()
        };
        let route = gate.route(&node::LOGIN_BEGIN);
        gate.request(&route, &login, &Context::default())
            .await
            .unwrap();

        let request = LocatePlayersReq { uids: vec![7], ..LocatePlayersReq::default() };
        let route = gate.route(&node::PLAYER_LOCATE);
        let reply = gate
            .request(&route, &request, &Context::default())
            .await
            .unwrap();

        let located: Vec<_> = reply
            .players
            .iter()
            .map(|player| (player.uid, player.presence, player.game_id, player.gate_id))
            .collect();
        assert_eq!(located, [(7, PlayerPresence::PENDING, 1, 1)]);
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn asked_for_node_servers_node_lists_itself() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let node_kind = u32::from(ServiceKind::Node as u8);
        let request = ListServersReq { kind: node_kind, ..ListServersReq::default() };

        let route = admin.route(&node::SERVER_LIST);
        let reply = admin.request(&route, &request, &Context::default()).await;

        let servers = reply.unwrap().servers;
        let answered: Vec<(u32, u32)> = servers.iter().map(|s| (s.kind, s.server_id)).collect();
        assert_eq!(answered, [(node_kind, 1)]);
        assert!(listed(&admin).await.is_empty());
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn listing_an_unknown_kind_is_a_bad_request() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let request = ListServersReq { kind: 200, ..ListServersReq::default() };

        let route = admin.route(&node::SERVER_LIST);
        let reply = admin.request(&route, &request, &Context::default()).await;

        let refused = matches!(
            reply,
            Err(BrokerError::Remote { status: FailStatus::BadRequest, .. })
        );
        assert!(refused, "{reply:?}");
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn kick_for_an_offline_player_reports_not_online() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let admin = broker(&bus, ServiceKind::Admin, 1);

        assert_eq!(
            kick(&admin, 7, &Context::default()).await,
            KickOutcome::NOT_ONLINE
        );
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn unreachable_report_with_no_ping_responder_takes_the_server_down() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;
        let mut changed = changes(&gate).await;

        report_unreachable(&gate, &game_server).await;
        let change = tokio::time::timeout(WAIT, changed.next())
            .await
            .unwrap()
            .unwrap()
            .message;

        let server = change.server.unwrap();
        assert_eq!((server.kind, server.server_id), (5, 1));
        assert_eq!(change.change, ServerChange::DOWN);
        assert_eq!(change.down_reason, DownReason::ProbeFailed.code());
        assert!(listed(&gate).await.is_empty());
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_probe_and_its_down_change_carry_the_reports_trace() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        let ping = server::PING
            .to(&dev(), ServiceKind::Game, ServerId::new(1).unwrap())
            .unwrap();
        let mut pings: Service<PingReq, PingRsp> =
            game_server.serve(&ping, Delivery::Fanout).await.unwrap();
        register(&game_server).await;
        let mut changed = changes(&gate).await;

        let notify = ServerUnreachableNotify {
            kind: ServiceKind::Game as u32,
            server_id: 1,
            incarnation: game_server.identity().incarnation.get(),
            ..ServerUnreachableNotify::default()
        };
        let context = Context::new_trace().with_uid(Uid(7));
        let topic = gate.topic(&node::SERVER_UNREACHABLE);
        gate.publish(&topic, &notify, &context).await.unwrap();
        // Held unanswered, so the probe times out and node takes the game down.
        let pinged = tokio::time::timeout(WAIT, pings.next()).await.unwrap();
        let pinged = pinged.unwrap();
        let change = tokio::time::timeout(WAIT, changed.next()).await.unwrap();
        let change = change.unwrap();

        assert_eq!(pinged.context.trace, context.trace);
        assert_eq!(pinged.context.uid, None);
        assert_eq!(change.message.change, ServerChange::DOWN);
        assert_eq!(change.context.trace, context.trace);
        assert_eq!(change.context.uid, None);
        drop(pinged);
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn one_unanswered_ping_takes_no_server_down() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        let ping = server::PING
            .to(&dev(), ServiceKind::Game, ServerId::new(1).unwrap())
            .unwrap();
        let mut pings: Service<PingReq, PingRsp> =
            game_server.serve(&ping, Delivery::Fanout).await.unwrap();
        register(&game_server).await;
        let mut changed = changes(&gate).await;

        report_unreachable(&gate, &game_server).await;
        let held = tokio::time::timeout(WAIT, pings.next()).await.unwrap();
        let answered = tokio::time::timeout(WAIT, pings.next()).await.unwrap();
        answered.unwrap().reply(&PingRsp::default()).await.unwrap();
        // Short of the 15 s server TTL, which would take the silent game down on its own.
        let quiet = tokio::time::timeout(Duration::from_secs(6), changed.next()).await;

        assert!(quiet.is_err());
        assert_eq!(listed(&gate).await, [(5, 1)]);
        drop(held);
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_with_no_ping_responder_goes_down_only_after_every_attempt() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;
        let mut changed = changes(&gate).await;
        let config = NodeConfig::default();
        let retries = config.probe_attempts - 1;

        let reported = Instant::now();
        report_unreachable(&gate, &game_server).await;
        let change = tokio::time::timeout(WAIT, changed.next()).await.unwrap();

        assert_eq!(change.unwrap().message.change, ServerChange::DOWN);
        assert!(reported.elapsed() >= config.probe_timeout() * retries);
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_ping_is_retried_and_the_server_goes_down_after_the_last_attempt() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        let ping = server::PING
            .to(&dev(), ServiceKind::Game, ServerId::new(1).unwrap())
            .unwrap();
        let mut pings: Service<PingReq, PingRsp> =
            game_server.serve(&ping, Delivery::Fanout).await.unwrap();
        register(&game_server).await;
        let mut changed = changes(&gate).await;
        let config = NodeConfig::default();

        report_unreachable(&gate, &game_server).await;
        let mut held = Vec::new();
        for _ in 0..config.probe_attempts {
            held.push(tokio::time::timeout(WAIT, pings.next()).await.unwrap());
        }
        let early = tokio::time::timeout(config.probe_timeout() / 2, changed.next()).await;
        let change = tokio::time::timeout(WAIT, changed.next()).await.unwrap();
        let extra = tokio::time::timeout(config.probe_timeout(), pings.next()).await;

        assert!(early.is_err());
        assert_eq!(change.unwrap().message.change, ServerChange::DOWN);
        assert!(extra.is_err());
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn unreachable_report_with_incarnation_zero_probes_the_registered_server() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;
        let mut changed = changes(&gate).await;

        report_unreachable_as(&gate, &game_server, 0).await;
        let change = tokio::time::timeout(WAIT, changed.next())
            .await
            .unwrap()
            .unwrap()
            .message;

        let server = change.server.unwrap();
        let incarnation = game_server.identity().incarnation.get();
        assert_eq!((server.server_id, server.incarnation), (1, incarnation));
        assert_eq!(change.down_reason, DownReason::ProbeFailed.code());
        assert!(listed(&gate).await.is_empty());
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn unreachable_report_with_incarnation_zero_for_an_unregistered_server_starts_no_probe() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        let ping = server::PING
            .to(&dev(), ServiceKind::Game, ServerId::new(1).unwrap())
            .unwrap();
        let mut pings: Service<PingReq, PingRsp> =
            game_server.serve(&ping, Delivery::Fanout).await.unwrap();

        report_unreachable_as(&gate, &game_server, 0).await;
        let pinged = tokio::time::timeout(PROBE_WAIT, pings.next()).await;

        assert!(pinged.is_err());
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_stall_of_node_itself_past_the_ttl_takes_no_server_down() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;

        tokio::time::advance(Duration::from_secs(21)).await;
        let kept = listed(&gate).await;
        tokio::time::sleep(Duration::from_secs(16)).await;

        assert_eq!(kept, [(5, 1)]);
        assert!(listed(&gate).await.is_empty());
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn unreachable_report_for_a_live_server_changes_nothing() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        let ping = game_server
            .serve_ping(CancellationToken::new())
            .await
            .unwrap();
        register(&game_server).await;
        let mut changed = changes(&gate).await;

        report_unreachable(&gate, &game_server).await;
        tokio::time::sleep(PROBE_WAIT).await;

        assert_eq!(listed(&gate).await, [(5, 1)]);
        let quiet = tokio::time::timeout(Duration::from_millis(10), changed.next()).await;
        assert!(quiet.is_err());
        ping.abort();
        node.stop().await;
    }

    async fn unregister(server: &Broker) {
        let topic = node::SERVER_UNREGISTER.to(&dev()).unwrap();
        let notify = UnregisterServerNotify::default();
        server
            .publish(&topic, &notify, &Context::default())
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn sdk_back_is_published_only_when_an_sdk_registers_with_none_live() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let game = broker(&bus, ServiceKind::Game, 1);
        let topic = game.topic(&node::SDK_BACK);
        let mut back = game.subscribe(&topic, Delivery::Fanout).await.unwrap();
        let (first, second) = (
            broker(&bus, ServiceKind::Sdk, 1),
            broker(&bus, ServiceKind::Sdk, 2),
        );
        let quiet = Duration::from_millis(10);

        register(&first).await;
        assert!(tokio::time::timeout(WAIT, back.next()).await.is_ok());
        register(&second).await;
        assert!(tokio::time::timeout(quiet, back.next()).await.is_err());

        unregister(&first).await;
        unregister(&second).await;
        register(&second).await;
        assert!(tokio::time::timeout(WAIT, back.next()).await.is_ok());
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn unreachable_report_for_a_global_server_starts_no_probe() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (dispatch, gate) = (
            broker(&bus, ServiceKind::Dispatch, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&dispatch).await;
        let mut changed = changes(&gate).await;

        report_unreachable(&gate, &dispatch).await;
        tokio::time::sleep(PROBE_WAIT).await;

        assert_eq!(listed(&gate).await, [(2, 1)]);
        let quiet = tokio::time::timeout(Duration::from_millis(10), changed.next()).await;
        assert!(quiet.is_err());
        node.stop().await;
    }

    async fn shared(node: &Broker) -> Placement {
        let kv = StateKv::open(node, "dev_node").await.unwrap();
        let leases = Kv::open_leases(node, "dev_node_leases").await.unwrap();

        Placement::Shared { kv, leases }
    }

    /// Spawns node `id` sharing the region's bucket, without waiting for it to serve.
    async fn spawn_shared(bus: &InProcessBus, id: u32) -> JoinHandle<Result<(), NodeError>> {
        let node = broker(bus, ServiceKind::Node, id);
        let placement = shared(&node).await;

        tokio::spawn(run_placed(
            NodeConfig::default(),
            node,
            placement,
            CancellationToken::new(),
        ))
    }

    async fn next_started(started: &mut Subscription<NodeStartedNotify>) -> NodeStartedNotify {
        let notify = tokio::time::timeout(WAIT, started.next()).await;

        notify.expect("a node started in time").unwrap().message
    }

    async fn begin(gate: &Broker, uid: u32) -> LoginBeginRsp {
        let login = LoginBeginReq {
            uid,
            session_id: 3,
            intent: Some(login_begin_req::Intent::Fresh(true)),
            ..LoginBeginReq::default()
        };
        let route = gate.route(&node::LOGIN_BEGIN);

        gate.request(&route, &login, &Context::default())
            .await
            .unwrap()
    }

    async fn commit(game_server: &Broker, uid: u32, epoch: u64) {
        let commit = LoginCommitReq {
            uid,
            login_epoch: epoch,
            ..LoginCommitReq::default()
        };
        let route = game_server.route(&node::LOGIN_COMMIT);
        let reply = game_server
            .request(&route, &commit, &Context::default())
            .await
            .unwrap();

        assert_eq!(reply.outcome, CommitOutcome::COMMITTED);
    }

    async fn log_off(game_server: &Broker, uid: u32, epoch: u64) {
        let player = PlayerStatus {
            uid,
            presence: PlayerPresence::OFFLINE,
            login_epoch: epoch,
            ..PlayerStatus::default()
        };
        let notify = PlayerStatusNotify {
            players: vec![player],
            ..PlayerStatusNotify::default()
        };
        let topic = game_server.topic(&node::PLAYER_STATUS);
        game_server
            .publish(&topic, &notify, &Context::default())
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    async fn home_host(client: &Broker, owner: u32) -> u32 {
        let request = LocateHomeReq { owner_uid: owner, ..LocateHomeReq::default() };
        let route = client.route(&node::HOME_LOCATE);
        let reply = client
            .request(&route, &request, &Context::default())
            .await
            .unwrap();

        reply.game_id
    }

    #[tokio::test(start_paused = true)]
    async fn a_fresh_node_refuses_logins_until_its_recovery_window_ends() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;

        let early = begin(&gate, 7).await;
        tokio::time::sleep(Duration::from_secs(11)).await;
        let later = begin(&gate, 7).await;

        assert_eq!(early.outcome, LoginOutcome::NODE_RECOVERING);
        assert_eq!(later.outcome, LoginOutcome::GRANTED);
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_restarted_node_serves_logins_at_once_from_the_stored_state() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;
        tokio::time::sleep(Duration::from_secs(11)).await;
        let before = begin(&gate, 7).await;
        commit(&game_server, 7, before.login_epoch).await;
        let first_incarnation = node.started.node_incarnation;
        node.stop().await;

        let again = start_node(&bus).await;
        let after = begin(&gate, 7).await;

        assert_eq!(again.started.node_incarnation, first_incarnation);
        assert_eq!(after.outcome, LoginOutcome::GRANTED);
        assert_eq!(after.game_server_id, before.game_server_id);
        assert!(after.login_epoch > before.login_epoch);
        again.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_second_node_stands_by_and_serves_from_the_store_once_the_first_dies() {
        let bus = InProcessBus::new();
        let watcher = broker(&bus, ServiceKind::Admin, 1);
        let topic = watcher.topic(&node::STARTED);
        let mut started = watcher.subscribe(&topic, Delivery::Fanout).await.unwrap();
        let first = spawn_shared(&bus, 1).await;
        let active = next_started(&mut started).await;
        let second = spawn_shared(&bus, 2).await;
        let standby = tokio::time::timeout(Duration::from_secs(20), started.next()).await;
        assert!(standby.is_err(), "the second node serves beside the first");

        let (game_one, game_two, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Game, 2),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_one).await;
        register(&game_two).await;
        let on_one = begin(&gate, 5).await;
        commit(&game_one, 5, on_one.login_epoch).await;
        let on_two = begin(&gate, 7).await;
        commit(&game_two, 7, on_two.login_epoch).await;
        let gone = begin(&gate, 9).await;
        commit(&game_one, 9, gone.login_epoch).await;
        log_off(&game_one, 9, gone.login_epoch).await;
        let claim = ClaimHomeReq { owner_uid: 7, ..ClaimHomeReq::default() };
        let route = game_two.route(&node::HOME_CLAIM);
        let claimed = game_two.request(&route, &claim, &Context::default()).await;
        assert_eq!(claimed.unwrap().outcome, HomeClaimOutcome::GRANTED);

        first.abort();
        let killed = Instant::now();
        let taken = next_started(&mut started).await;
        let failover = killed.elapsed();

        assert!(
            failover <= Duration::from_secs(15),
            "took over after {failover:?}"
        );
        assert_eq!(taken.node_incarnation, active.node_incarnation);
        let (five, seven, nine) = (
            begin(&gate, 5).await,
            begin(&gate, 7).await,
            begin(&gate, 9).await,
        );
        let granted = [&five, &seven, &nine].map(|reply| (reply.outcome, reply.game_server_id));
        let expected = [
            (LoginOutcome::GRANTED, 1),
            (LoginOutcome::GRANTED, 2),
            (LoginOutcome::GRANTED, 1),
        ];
        assert_eq!(granted, expected);
        assert!(seven.login_epoch > on_two.login_epoch);
        assert!(nine.login_epoch > gone.login_epoch);
        assert_eq!(home_host(&gate, 7).await, 2);
        second.abort();
    }

    async fn resyncs(watcher: &Broker) -> Subscription<NodeResyncNotify> {
        let topic = watcher.topic(&node::RESYNC);
        watcher.subscribe(&topic, Delivery::Fanout).await.unwrap()
    }

    async fn presence(client: &Broker, uid: u32) -> Option<PlayerPresence> {
        let request = LocatePlayersReq { uids: vec![uid], ..LocatePlayersReq::default() };
        let route = client.route(&node::PLAYER_LOCATE);
        let reply = client
            .request(&route, &request, &Context::default())
            .await
            .unwrap();

        reply.players.first().map(|player| player.presence)
    }

    #[tokio::test(start_paused = true)]
    async fn every_login_is_in_the_bucket_by_the_time_it_is_answered() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;
        tokio::time::sleep(Duration::from_secs(11)).await;
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let kv = StateKv::open(&admin, "dev_node").await.unwrap();

        let logins = (1..=50).map(|uid| {
            let (gate, kv) = (gate.clone(), kv.clone());
            async move {
                let reply = begin(&gate, uid).await;
                let stored = kv.get(&format!("p0.online.{uid}")).await.unwrap();
                (reply.outcome, stored.is_some())
            }
        });
        let seen = futures_util::future::join_all(logins).await;

        assert!(
            seen.iter()
                .all(|seen| *seen == (LoginOutcome::GRANTED, true))
        );
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_node_reading_its_state_back_asks_games_to_resync_and_a_fresh_one_does_not() {
        let bus = InProcessBus::new();
        let watcher = broker(&bus, ServiceKind::Admin, 1);
        let mut resync = resyncs(&watcher).await;

        let fresh = start_node(&bus).await;
        let quiet = tokio::time::timeout(Duration::from_millis(10), resync.next()).await;
        fresh.stop().await;
        let again = start_node(&bus).await;
        let asked = tokio::time::timeout(WAIT, resync.next()).await;

        assert!(quiet.is_err(), "a fresh node has nothing to resync");
        let asked = asked.expect("a restored node asks for a resync").unwrap();
        assert_eq!(
            asked.message.node_incarnation,
            again.started.node_incarnation
        );
        again.stop().await;
    }

    /// The game's own resend after `node.resync` is what frees the player.
    #[tokio::test(start_paused = true)]
    async fn a_logout_lost_in_a_failover_frees_the_player_once_resent_on_resync() {
        let bus = InProcessBus::new();
        let watcher = broker(&bus, ServiceKind::Admin, 1);
        let mut started = watcher
            .subscribe(&watcher.topic(&node::STARTED), Delivery::Fanout)
            .await
            .unwrap();
        let mut resync = resyncs(&watcher).await;
        let first = spawn_shared(&bus, 1).await;
        next_started(&mut started).await;
        let second = spawn_shared(&bus, 2).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;
        tokio::time::sleep(Duration::from_secs(11)).await;
        let login = begin(&gate, 9).await;
        commit(&game_server, 9, login.login_epoch).await;

        first.abort();
        log_off(&game_server, 9, login.login_epoch).await;
        let asked = tokio::time::timeout(WAIT, resync.next()).await;
        let stuck = presence(&gate, 9).await;
        log_off(&game_server, 9, login.login_epoch).await;

        assert!(asked.is_ok(), "the standby asks for a resync");
        assert_eq!(stuck, Some(PlayerPresence::ONLINE));
        assert_eq!(presence(&gate, 9).await, None);
        second.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn a_node_that_cannot_read_its_state_gives_its_lease_up() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let kv = StateKv::open(&admin, "dev_node").await.unwrap();
        let garbage = bytes::Bytes::from_static(&[0xff, 0xff, 0xff]);
        kv.put("meta", garbage, &Tenure::LOCAL).await.unwrap();
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let node = spawn_shared(&bus, 1).await;

        let mut held = false;
        let released = tokio::time::timeout(WAIT, async {
            loop {
                tokio::time::sleep(Duration::from_millis(200)).await;
                let leased = !leases.scan("lease.").await.unwrap().is_empty();
                if held && !leased {
                    return;
                }
                held |= leased;
            }
        });

        assert!(released.await.is_ok(), "the lease is still held");
        node.abort();
    }

    /// Past the recovery window a node started on an empty bucket sits in.
    const RECOVERED: Duration = Duration::from_secs(11);

    fn split(partitions: u16) -> NodeConfig {
        NodeConfig { partitions, ..NodeConfig::default() }
    }

    /// Spawns node `id` sharing the region's bucket and its `partitions`.
    async fn spawn_split(
        bus: &InProcessBus,
        id: u32,
        partitions: u16,
    ) -> JoinHandle<Result<(), NodeError>> {
        let node = broker(bus, ServiceKind::Node, id);
        let placement = shared(&node).await;
        let shutdown = CancellationToken::new();

        tokio::spawn(run_placed(split(partitions), node, placement, shutdown))
    }

    /// Each node id and the partitions its leases hold.
    async fn owners(leases: &Kv) -> std::collections::BTreeMap<u32, Vec<u16>> {
        let mut owners = std::collections::BTreeMap::<u32, Vec<u16>>::new();
        for entry in leases.scan("lease.node.").await.unwrap() {
            let lease =
                <open_shen_transport::proto::LeaseBin as open_shen_protobuf::Message>::decode(
                    &entry.value,
                )
                .unwrap();
            let (id, _) = lease.owner.split_once('-').unwrap();
            let partition = entry.key.rsplit('.').next().unwrap().parse().unwrap();
            owners
                .entry(id.parse().unwrap())
                .or_default()
                .push(partition);
        }

        owners
    }

    /// Waits until `nodes` nodes hold every partition between them, then out the grace.
    async fn settled(
        leases: &Kv,
        nodes: usize,
        partitions: u16,
    ) -> std::collections::BTreeMap<u32, Vec<u16>> {
        let held = tokio::time::timeout(WAIT * 2, async {
            loop {
                let owners = owners(leases).await;
                let count: usize = owners.values().map(Vec::len).sum();
                if owners.len() == nodes && count == usize::from(partitions) {
                    return owners;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        });
        let owners = held.await.expect("the partitions settled in time");
        tokio::time::sleep(leases.ttl().unwrap()).await;

        owners
    }

    async fn try_begin(
        gate: &Broker,
        uid: u32,
        intent: login_begin_req::Intent,
    ) -> Result<LoginBeginRsp, BrokerError> {
        let login = LoginBeginReq {
            uid,
            session_id: 3,
            intent: Some(intent),
            ..LoginBeginReq::default()
        };
        let route = gate.route(&node::LOGIN_BEGIN);

        gate.request(&route, &login, &Context::default()).await
    }

    async fn claim_home(game_server: &Broker, owner: u32) -> ClaimHomeRsp {
        let claim = ClaimHomeReq { owner_uid: owner, ..ClaimHomeReq::default() };
        let route = game_server.route(&node::HOME_CLAIM);

        game_server
            .request(&route, &claim, &Context::default())
            .await
            .unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn two_nodes_split_the_partitions_and_store_each_login_under_its_partition() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let kv = StateKv::open(&admin, "dev_node").await.unwrap();
        let one = spawn_split(&bus, 1, 4).await;
        let two = spawn_split(&bus, 2, 4).await;
        let owners = settled(&leases, 2, 4).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;
        tokio::time::sleep(RECOVERED).await;

        let mut seen = Vec::new();
        for uid in 1..=8 {
            let reply = begin(&gate, uid).await;
            commit(&game_server, uid, reply.login_epoch).await;
            let stored = kv.get(&format!("p{}.online.{uid}", uid % 4)).await.unwrap();
            seen.push((reply.outcome, stored.is_some()));
        }

        let shares: Vec<usize> = owners.values().map(Vec::len).collect();
        assert_eq!(shares, [2, 2]);
        assert!(
            seen.iter()
                .all(|seen| *seen == (LoginOutcome::GRANTED, true))
        );
        one.abort();
        two.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn every_uid_request_reaches_the_node_owning_its_partition() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let one = spawn_split(&bus, 1, 4).await;
        let two = spawn_split(&bus, 2, 4).await;
        settled(&leases, 2, 4).await;
        let (game_one, game_two, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Game, 2),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_one).await;
        register(&game_two).await;
        tokio::time::sleep(RECOVERED).await;

        let host = begin(&gate, 1).await;
        commit(&game_one, 1, host.login_epoch).await;
        let to_player = login_begin_req::Intent::TransferToPlayer(1);
        let guest = try_begin(&gate, 2, to_player).await.unwrap();
        let claimed = claim_home(&game_two, 3).await;
        let to_home = login_begin_req::Intent::TransferToHome(3);
        let visitor = try_begin(&gate, 4, to_home).await.unwrap();
        let request = LocatePlayersReq {
            uids: vec![1, 2, 99],
            ..LocatePlayersReq::default()
        };
        let route = gate.route(&node::PLAYER_LOCATE);
        let located = gate.request(&route, &request, &Context::default()).await;
        let mut located = located.unwrap().players;
        located.sort_unstable_by_key(|player| player.uid);
        let hold = HoldLoginsReq {
            uid: 6,
            hold_ms: 30_000,
            ..HoldLoginsReq::default()
        };
        let route = admin.route(&node::PLAYER_HOLD);
        let held = admin
            .request(&route, &hold, &Context::default())
            .await
            .unwrap();
        let refused = begin(&gate, 6).await;
        let route = admin.route(&node::PLAYER_COUNT);
        let ask = OnlineCountReq::default();
        let count = admin
            .request(&route, &ask, &Context::default())
            .await
            .unwrap();

        assert_eq!(
            (guest.outcome, guest.game_server_id),
            (LoginOutcome::GRANTED, host.game_server_id)
        );
        assert_eq!(claimed.outcome, HomeClaimOutcome::GRANTED);
        assert_eq!(home_host(&gate, 3).await, 2);
        assert_eq!(
            (visitor.outcome, visitor.game_server_id),
            (LoginOutcome::GRANTED, 2)
        );
        let presences: Vec<_> = located
            .iter()
            .map(|player| (player.uid, player.presence))
            .collect();
        assert_eq!(
            presences,
            [(1, PlayerPresence::ONLINE), (2, PlayerPresence::PENDING)]
        );
        assert_eq!(held.retcode, Retcode::SUCC.0);
        assert_eq!(refused.outcome, LoginOutcome::HELD);
        assert_eq!(count.total, 1);
        assert_eq!(
            kick(&admin, 1, &Context::default()).await,
            KickOutcome::KICKED
        );
        assert_eq!(
            kick(&admin, 5, &Context::default()).await,
            KickOutcome::NOT_ONLINE
        );
        one.abort();
        two.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn a_dead_node_s_partitions_move_with_their_homes_and_epochs_and_no_others_pause() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let mut nodes = Vec::new();
        for id in 1..=3 {
            nodes.push(spawn_split(&bus, id, 6).await);
        }
        let before = settled(&leases, 3, 6).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;
        let alive = keep_alive(&game_server);
        tokio::time::sleep(RECOVERED).await;
        let mut epochs = std::collections::BTreeMap::new();
        for uid in 1..=6 {
            let reply = begin(&gate, uid).await;
            commit(&game_server, uid, reply.login_epoch).await;
            assert_eq!(
                claim_home(&game_server, uid).await.outcome,
                HomeClaimOutcome::GRANTED
            );
            epochs.insert(uid, reply.login_epoch);
        }
        let moved = before[&1].clone();
        let kept = u32::from(*before[&2].first().unwrap()) + 6;

        nodes[0].abort();
        let killed = Instant::now();
        // Gone from the queue group, so a request sent now isn't lost in its inbox.
        tokio::time::sleep(Duration::from_millis(10)).await;
        let at_once = begin(&gate, kept).await;
        let uid = u32::from(moved[0]) + 6 * u32::from(moved[0] == 0);
        let fresh = login_begin_req::Intent::Fresh(true);
        let taken = tokio::time::timeout(WAIT, async {
            loop {
                if let Ok(reply) = try_begin(&gate, uid, fresh.clone()).await {
                    return reply;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        let taken = taken.await.expect("the moved partition is served again");
        let failover = killed.elapsed();
        let after = owners(&leases).await;

        assert!(
            failover <= Duration::from_secs(15),
            "took over after {failover:?}"
        );
        assert_eq!(at_once.outcome, LoginOutcome::GRANTED);
        assert_eq!(
            (taken.outcome, taken.game_server_id),
            (LoginOutcome::GRANTED, 1)
        );
        assert!(taken.login_epoch > epochs[&uid]);
        assert_eq!(home_host(&gate, uid).await, 1);
        assert!(!after.contains_key(&1));
        for id in [2, 3] {
            assert!(before[&id].iter().all(|part| after[&id].contains(part)));
        }
        for node in &nodes[1..] {
            node.abort();
        }
        alive.abort();
    }

    /// Heartbeats `server` every 5 s, as presence does, answered or not.
    fn keep_alive(server: &Broker) -> JoinHandle<()> {
        let server = server.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                let _ = heartbeat(&server).await;
            }
        })
    }

    async fn heartbeat(server: &Broker) -> Result<HeartbeatResult, BrokerError> {
        let route = server.route(&node::SERVER_HEARTBEAT);
        let request = ServerHeartbeatReq::default();
        let reply = server
            .request(&route, &request, &Context::default())
            .await?;

        Ok(reply.result)
    }

    #[tokio::test(start_paused = true)]
    async fn every_node_drops_a_gone_game_and_the_registry_survives_its_owner() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let nodes = [spawn_split(&bus, 1, 4).await, spawn_split(&bus, 2, 4).await];
        let owners = settled(&leases, 2, 4).await;
        let (game_one, game_two, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Game, 2),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_one).await;
        tokio::time::sleep(RECOVERED).await;
        for uid in 1..=4 {
            let reply = begin(&gate, uid).await;
            commit(&game_one, uid, reply.login_epoch).await;
        }
        register(&game_two).await;

        unregister(&game_one).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        let mut gone = Vec::new();
        for uid in 1..=4 {
            gone.push(presence(&gate, uid).await);
        }
        let mut games = Vec::new();
        for uid in 1..=4 {
            games.push(begin(&gate, uid).await.game_server_id);
        }
        let registry = owners
            .iter()
            .find(|(_, parts)| parts.contains(&0))
            .unwrap()
            .0;
        nodes[usize::try_from(*registry).unwrap() - 1].abort();
        let known = tokio::time::timeout(WAIT, async {
            loop {
                if let Ok(result) = heartbeat(&game_two).await {
                    return result;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        let known = known.await.expect("the registry moved in time");

        assert_eq!(gone, [None; 4]);
        assert_eq!(games, [2; 4]);
        assert_eq!(known, HeartbeatResult::KNOWN);
        assert_eq!(listed(&gate).await, [(5, 2)]);
        for node in &nodes {
            node.abort();
        }
    }
}
