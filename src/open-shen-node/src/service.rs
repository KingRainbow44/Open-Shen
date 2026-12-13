use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use open_shen_common::proto::{PingReq, PingRsp};
use open_shen_protobuf::Message;
use open_shen_transport::catalogue::{game, node, server};
use open_shen_transport::kv::{Kv, KvConfigError, KvError, LeaseEvent, Leases, StateKv, Tenure};
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{
    ClaimHomeReq, ClaimHomeRsp, CommandServersReq, CommandServersRsp, CommitOutcome,
    DropHomeNotify, HeartbeatResult, HoldLoginsReq, HoldLoginsRsp, HomeClaimOutcome, KickOutcome,
    KickPlayerNotify, KickPlayerReq, KickPlayerRsp, LeaseBin, ListCommandsReq, ListCommandsRsp,
    ListOnlineReq, ListOnlineRsp, ListServersReq, ListServersRsp, LocateHomeReq, LocateHomeRsp,
    LocatePlayersReq, LocatePlayersRsp, LoginAbortNotify, LoginBeginReq, LoginBeginRsp,
    LoginCommitReq, LoginCommitRsp, LoginOutcome, NicknameChangedNotify, NodeReannounceNotify,
    NodeRelayOp, NodeRelayReq, NodeRelayRsp, NodeResyncNotify, NodeStartedNotify, OnlineCountReq,
    OnlineCountRsp, PlayerLocation, PlayerNickname, PlayerPresence, PlayerStatus,
    PlayerStatusNotify, ReannounceReq, ReannounceRsp, RegisterServerReq, RegisterServerRsp,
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
use tokio::sync::{Semaphore, oneshot, watch};
use tokio::task::{self, AbortHandle, JoinError, JoinSet};
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, debug, error, info, warn};

use crate::config::NodeConfig;
use crate::metrics;
use crate::store::epoch::{HomeEpoch, LoginEpoch};
use crate::store::homes::HomeClaim;
use crate::store::kv::{self, LoadError, LoadPlan, Loaded, NodeKv, Unsaved};
use crate::store::online::{
    CommitRefusal, LoginGrant, LoginIntent, LoginRefusal, PlayerState, Remote, ReportedState,
    StatusUpdate,
};
use crate::store::registry::{CommandListing, CommandMatch, HeartbeatOutcome, ServerRecord};
use crate::store::tracked;
use crate::store::{
    AnnouncedHome, AnnouncedPlayer, DownReason, GameEntries, NodeStore, StoreChange,
};

const EXPIRE_INTERVAL: Duration = Duration::from_secs(1);
const STALL: Duration = Duration::from_secs(3);
const RELOAD_PAUSE: Duration = Duration::from_secs(1);
/// Reads of a partition before every lease is given up.
const LOAD_ATTEMPTS: u32 = 3;
/// Partitions read back at once, so a takeover of many doesn't flood JetStream.
const LOAD_FAN_OUT: usize = 8;
/// Leases are `lease.uid.<k>`, so a node from before partitions, on `lease.node.0`, is told apart.
const LEASE_SERVICE: &str = "uid";
/// Takeovers this close together share one resync and one re-announce ask.
const ANNOUNCE_DEBOUNCE: Duration = Duration::from_millis(200);
/// What a partition asked of a node that no longer serves it waits before its own relay.
const MOVING_PAUSE: Duration = Duration::from_millis(150);
/// How often a node checks that no other layout or older node took the region.
const LAYOUT_CHECK: Duration = Duration::from_secs(2);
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
    #[error("node refuses to serve: {0}")]
    Refused(String),
}

/// Serves `node.*` until `shutdown`, its share of the uid partitions when others share the bucket.
///
/// Fails once the broker closes, and refuses a second node where no bucket is shared.
pub async fn run(
    config: NodeConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), NodeError> {
    let placement = place(&broker, config.buckets()).await?;

    run_placed(config, broker, placement, shutdown).await
}

/// Where node keeps its state: alone in this process, or in the region's shared buckets.
pub(crate) enum Placement {
    Alone(StateKv),
    Shared { buckets: Buckets, leases: Kv },
}

/// The region's state buckets: partition k's keys and fence live in `of(k)`.
#[derive(Clone)]
pub(crate) struct Buckets(Vec<StateKv>);

impl Buckets {
    /// `<region>_node`, then `<region>_node_1` on, opened or created.
    pub(crate) async fn open(broker: &Broker, count: u16) -> Result<Self, KvConfigError> {
        let base = format!("{}_node", broker.scope().as_str());
        let mut buckets = vec![StateKv::open(broker, &base).await?];
        for index in 1..count {
            buckets.push(StateKv::open(broker, &format!("{base}_{index}")).await?);
        }

        Ok(Self(buckets))
    }

    fn of(&self, partition: Partition) -> &StateKv {
        &self.0[usize::from(partition.0) % self.0.len()]
    }

    /// Partition 0's, which also holds `meta` and the server records.
    fn region(&self) -> &StateKv {
        &self.0[0]
    }

    fn count(&self) -> u16 {
        u16::try_from(self.0.len()).expect("opened from a u16 count")
    }
}

/// The region's buckets when the broker shares them, else this process's own.
async fn place(broker: &Broker, buckets: u16) -> Result<Placement, NodeError> {
    let bucket = format!("{}_node", broker.scope().as_str());
    if broker.is_in_process() {
        return Ok(Placement::Alone(StateKv::open(broker, &bucket).await?));
    }

    match Buckets::open(broker, buckets).await {
        Ok(buckets) => {
            let leases = Kv::open_leases(broker, &format!("{bucket}_leases")).await?;
            Ok(Placement::Shared { buckets, leases })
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
    let (buckets, leases) = match placement {
        Placement::Alone(kv) => {
            refuse_another_node(&broker, region.as_str(), config.another_node_timeout()).await?;
            (Buckets(vec![kv]), None)
        }
        Placement::Shared { buckets, leases } => (buckets, Some(leases)),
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
            let started =
                Node::start(&config, &broker, &buckets, leases.clone(), &region, map).await;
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
                let services = [(LEASE_SERVICE, map)];
                let states = buckets.0.clone();
                let runner = Leases::split(leases.clone(), states, &owner, &services)?;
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

/// A request another node relayed: on one partition's relay subject, or `None` on `gather`.
type Relayed = (Option<Partition>, Request<NodeRelayReq, NodeRelayRsp>);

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

/// A task node owns, stopped with it.
struct Background(AbortHandle);

impl Drop for Background {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// A transfer login whose target another node's partition holds, with what that node said.
struct Looked {
    partition: Partition,
    intent: LoginIntent,
    target: Uid,
    asked: Asked<LoginBeginReq, LoginBeginRsp>,
    remote: Result<Remote, Refused>,
}

/// Notifies held back a moment, so takeovers close together send one each.
#[derive(Default)]
struct Announcing {
    started: bool,
    /// `started` names a new incarnation, so every game re-announces everything unasked.
    restarted: bool,
    asks: BTreeSet<Partition>,
    /// Asked once already, asked again without moving their window.
    reasks: BTreeSet<Partition>,
    resyncs: BTreeSet<Partition>,
    due: Option<Instant>,
}

impl Announcing {
    fn add(&mut self, now: Instant, change: impl FnOnce(&mut Self)) {
        change(self);
        self.due.get_or_insert(now + ANNOUNCE_DEBOUNCE);
    }
}

/// Each partition's lease holder, by node id.
type Owners = BTreeMap<Partition, ServerId>;

type LoadDone = (Partition, Result<Loaded, LoadError>);

struct Node {
    /// Taken by `serve`, which holds them for the node's life.
    subjects: Option<Subjects>,
    broker: Broker,
    buckets: Buckets,
    leases: Option<Kv>,
    map: PartitionMap,
    store: NodeStore,
    owned: BTreeMap<Partition, Owned>,
    /// Partitions being read off the loop, each with its task and whether it is a new term.
    loading: BTreeMap<Partition, (AbortHandle, bool)>,
    loads: JoinSet<LoadDone>,
    load_slots: Arc<Semaphore>,
    recovery_window: Duration,
    /// Partitions opened empty, refusing logins until the window after their re-announce ask.
    recovering: BTreeMap<Partition, Instant>,
    /// When a recovering partition's ask goes out again, once, for a game that missed it.
    reasks: BTreeMap<Partition, Instant>,
    announcing: Announcing,
    /// The incarnation the last `node.started` named, so a reload under it sends none.
    announced: Option<Incarnation>,
    owners: watch::Receiver<Owners>,
    _owners_task: Option<Background>,
    /// Holds the old node's lease while partition 0 is served here.
    legacy_guard: Option<Background>,
    layout: JoinSet<Result<(), LoadError>>,
    layout_checked: Instant,
    relays: mpsc::UnboundedSender<Relayed>,
    relayed: UnboundedReceiver<Relayed>,
    /// What the batch's messages send once saved, in arrival order.
    ///
    /// Each comes with its message's last change and what it waits on.
    held: Vec<(u64, Covers, Held)>,
    /// Held messages before this index read a partition lost since, so they fail.
    lost_upto: usize,
    probe_timeout: Duration,
    probe_attempts: u32,
    probes: JoinSet<Probed>,
    probing: HashSet<ProbeKey>,
    lookups: JoinSet<Looked>,
    /// Records of servers this copy heard a heartbeat from but never saw register.
    learning: JoinSet<(ProbeKey, Option<ServerRecord>, GameEntries)>,
    /// The incarnations being learned, so a burst of their messages reads each once.
    learning_of: HashSet<ProbeKey>,
    /// Servers silent on this copy, each with whether the store still holds that incarnation.
    rechecks: JoinSet<(Identity, bool)>,
    #[cfg(feature = "plugins")]
    presence: crate::plugin::Presence,
}

struct Subjects {
    register: Service<RegisterServerReq, RegisterServerRsp>,
    heartbeat: Service<ServerHeartbeatReq, ServerHeartbeatRsp>,
    unregister: Subscription<UnregisterServerNotify>,
    changed: Subscription<ServerChangedNotify>,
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
    gather: Service<NodeRelayReq, NodeRelayRsp>,
}

impl Subjects {
    /// Registry messages and uid notifies reach every node, each keeping what it owns.
    async fn serve(broker: &Broker) -> Result<Self, BrokerError> {
        let group = || Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let every = || Delivery::Fanout;
        let gather = broker.route_to(&node::GATHER, broker.identity().id);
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
            changed: broker
                .subscribe(&broker.topic(&node::SERVER_CHANGED), every())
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
            gather: broker.serve(&gather, every()).await?,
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
            if relays.send((Some(partition), request)).is_err() {
                return;
            }
        }
    };

    Ok(tokio::spawn(pump.in_current_span()).abort_handle())
}

/// Keeps `owners` naming each partition's lease holder, read once per lease renewal.
async fn watch_owners(leases: Kv, owners: watch::Sender<Owners>, every: Duration) {
    let prefix = format!("lease.{LEASE_SERVICE}.");
    loop {
        match leases.scan(&prefix).await {
            Ok(entries) => {
                let read = entries.iter().filter_map(|entry| {
                    let partition = entry.key.strip_prefix(&prefix)?.parse().ok()?;
                    let lease = LeaseBin::decode(&entry.value).ok()?;
                    let (id, _) = lease.owner.split_once('-')?;
                    Some((Partition(partition), ServerId::new(id.parse().ok()?)?))
                });
                owners.send_replace(read.collect());
            }
            Err(error) => debug!("partition owners not read: {error}"),
        }
        tokio::time::sleep(every).await;
    }
}

/// Where a reply goes: straight to the caller, or back through the node that relayed it.
enum Reply<R> {
    Direct(Responder<R>),
    /// With the partitions the answer covers.
    Relayed(Responder<NodeRelayRsp>, BTreeSet<Partition>),
}

impl<R: Message> Reply<R> {
    async fn send(self, reply: &R) -> Result<(), BrokerError> {
        match self {
            Self::Direct(responder) => responder.reply(reply).await,
            Self::Relayed(responder, answered) => {
                let relayed = NodeRelayRsp {
                    body: reply.encode_to_vec(),
                    partitions: answered.iter().map(|part| u32::from(part.0)).collect(),
                    ..NodeRelayRsp::default()
                };
                responder.reply(&relayed).await
            }
        }
    }

    async fn fail(self, status: FailStatus, error: &str) -> Result<(), BrokerError> {
        match self {
            Self::Direct(responder) => responder.fail(status, error).await,
            Self::Relayed(responder, _) => responder.fail(status, error).await,
        }
    }
}

/// A request to answer, from its caller or relayed for the partitions in `via`.
struct Asked<Q, R> {
    message: Q,
    sender: Sender,
    context: Context,
    reply: Reply<R>,
    via: Option<BTreeSet<Partition>>,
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

/// What every other partition answered, and the partitions nobody answered for.
type Fanned<R> = Pin<Box<dyn Future<Output = (Vec<R>, BTreeSet<Partition>)> + Send>>;

/// What a gathered reply does when a partition went unanswered.
#[derive(Clone, Copy)]
enum Partial {
    /// Names it in the reply, for a count or list a caller can take in part.
    Named,
    /// Fails `Unavailable`, as leaving a uid out would read as offline.
    Refused,
}

/// `body` as `sender` would have asked it.
fn relay_request<Q: Message>(sender: &Sender, op: NodeRelayOp, body: &Q) -> NodeRelayReq {
    NodeRelayReq {
        sender_kind: u32::from(sender.kind as u8),
        sender_id: sender.id.get(),
        sender_incarnation: sender.incarnation.get(),
        op,
        body: body.encode_to_vec(),
        ..NodeRelayReq::default()
    }
}

fn refused_by(error: BrokerError, moving: impl FnOnce() -> String) -> Refused {
    let refused = |status, error| Refused { status, error };
    match error {
        BrokerError::Remote { status, error, .. } => refused(status, error),
        BrokerError::NoResponders { .. } => refused(FailStatus::Unavailable, moving()),
        error => refused(FailStatus::Unavailable, error.to_string()),
    }
}

/// Asks the node owning `partition` as `sender` would have.
fn relay_call<Q: Message, R: Message + Default + Send + 'static>(
    broker: &Broker,
    partition: Partition,
    op: NodeRelayOp,
    sender: &Sender,
    context: &Context,
    body: &Q,
) -> Relay<R> {
    let request = relay_request(sender, op, body);
    let (broker, context) = (broker.clone(), context.clone());
    let route = broker.route_part(&node::RELAY, partition.0);

    Box::pin(async move {
        let moving = || format!("node partition {} is moving, retry", partition.0);
        let reply = broker.request(&route, &request, &context).await;
        let reply = reply.map_err(|error| refused_by(error, moving))?;
        let refused = |error: String| Refused { status: FailStatus::Internal, error };

        R::decode(&reply.body).map_err(|error| refused(error.to_string()))
    })
}

/// Asks node `id` for every partition in `partitions` it serves, in one request.
async fn gather_call<R: Message + Default>(
    broker: &Broker,
    id: ServerId,
    mut request: NodeRelayReq,
    partitions: &[Partition],
    context: &Context,
) -> Result<(R, Vec<Partition>), Refused> {
    request.partitions = partitions.iter().map(|part| u32::from(part.0)).collect();
    let route = broker.route_to(&node::GATHER, id);
    let moving = || format!("node {} is gone", id.get());
    let reply = broker.request(&route, &request, context).await;
    let reply = reply.map_err(|error| refused_by(error, moving))?;

    let refused = |error: String| Refused { status: FailStatus::Internal, error };
    let body = R::decode(&reply.body).map_err(|error| refused(error.to_string()))?;
    let answered = reply
        .partitions
        .iter()
        .filter_map(|part| u16::try_from(*part).ok());

    Ok((body, answered.map(Partition).collect()))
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

/// What a held message's answer waits on.
#[derive(Clone, Copy, Debug)]
enum Covers {
    /// Nothing partitioned: it goes out as it is.
    Nothing,
    /// One partition's changes, and that partition still served.
    One(Partition),
    /// Every owned partition's, and none lost after the message was handled.
    Owned,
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

/// Reads one partition in a load slot, first waiting, holding none, for the stored layout.
///
/// Holding one, partition 0's read could queue behind every partition waiting on it.
async fn read_in_turn(
    plan: LoadPlan,
    epoch_base: u64,
    slots: Arc<Semaphore>,
) -> Result<Loaded, LoadError> {
    loop {
        if plan.partition != PartitionMap::REGION {
            let mut stored = kv::stored_layout(&plan.region, plan.map, plan.buckets).await;
            while let Err(LoadError::NoLayout) = stored {
                debug!(
                    "partition {} waits for partition 0's layout",
                    plan.partition.0
                );
                tokio::time::sleep(RELOAD_PAUSE).await;
                stored = kv::stored_layout(&plan.region, plan.map, plan.buckets).await;
            }
        }
        let _slot = slots
            .acquire()
            .await
            .expect("the load semaphore is never closed");
        match read_partition(plan.clone(), epoch_base).await {
            Err(LoadError::NoLayout) => {}
            read => return read,
        }
    }
}

/// Reads one partition, trying again on a JetStream error, never once fenced.
async fn read_partition(plan: LoadPlan, epoch_base: u64) -> Result<Loaded, LoadError> {
    let mut attempt = 1;
    loop {
        let clock = (Instant::now(), wall_millis());
        let error = match NodeKv::load(plan.clone(), epoch_base, clock).await {
            Ok(loaded) => return Ok(loaded),
            Err(error) => error,
        };
        let partition = plan.partition.0;
        match error {
            LoadError::Kv(KvError::Fenced) => return Err(error),
            LoadError::Kv(_) if attempt < LOAD_ATTEMPTS => {
                warn!("partition {partition} not read, trying again: {error}");
                tokio::time::sleep(RELOAD_PAUSE).await;
            }
            error => return Err(error),
        }
        attempt += 1;
    }
}

impl Node {
    /// Subscribes and reads the region's server records, serving no partition yet.
    async fn start(
        config: &NodeConfig,
        broker: &Broker,
        buckets: &Buckets,
        leases: Option<Kv>,
        region: &Region,
        map: PartitionMap,
    ) -> Result<Option<Self>, NodeError> {
        // Subscribed first, so a registration after the read is heard and none falls between.
        let subjects = Subjects::serve(broker).await?;
        let mut attempt = 1;
        let store = loop {
            let incarnation = broker.identity().incarnation;
            let kv = buckets.region();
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
        let layout = kv::check_layout(buckets.region(), leases.as_ref(), map, buckets.count());
        match layout.await {
            Ok(()) => {}
            Err(error @ (LoadError::Layout { .. } | LoadError::LegacyNode)) => {
                return Err(NodeError::Refused(error.to_string()));
            }
            // A corrupt `meta` gives the leases up once partition 0 is read.
            Err(error) => warn!("node layout not checked yet: {error}"),
        }

        let (owners_tx, owners) = watch::channel(Owners::new());
        let owners_task = leases.as_ref().map(|leases| {
            let watched = watch_owners(leases.clone(), owners_tx, broker.lease_ttl() / 3);
            Background(tokio::spawn(watched.in_current_span()).abort_handle())
        });
        let (relays, relayed) = mpsc::unbounded_channel();
        Ok(Some(Self {
            subjects: Some(subjects),
            broker: broker.clone(),
            buckets: buckets.clone(),
            leases,
            map,
            store,
            owned: BTreeMap::new(),
            loading: BTreeMap::new(),
            loads: JoinSet::new(),
            load_slots: Arc::new(Semaphore::new(LOAD_FAN_OUT)),
            recovery_window: config.store().recovery_window,
            recovering: BTreeMap::new(),
            reasks: BTreeMap::new(),
            announcing: Announcing::default(),
            announced: None,
            owners,
            _owners_task: owners_task,
            legacy_guard: None,
            layout: JoinSet::new(),
            layout_checked: Instant::now(),
            relays,
            relayed,
            held: Vec::new(),
            lost_upto: 0,
            probe_timeout: config.probe_timeout(),
            probe_attempts: config.probe_attempts,
            probes: JoinSet::new(),
            probing: HashSet::new(),
            lookups: JoinSet::new(),
            learning: JoinSet::new(),
            learning_of: HashSet::new(),
            rechecks: JoinSet::new(),
            #[cfg(feature = "plugins")]
            presence: crate::plugin::Presence::default(),
        }))
    }

    fn owns(&self, uid: Uid) -> bool {
        self.owned.contains_key(&self.map.of_uid(uid))
    }

    /// Whether this node answers for `partition`: owned, and asked when relayed.
    fn answers(&self, partition: Partition, via: Option<&BTreeSet<Partition>>) -> bool {
        self.owned.contains_key(&partition) && via.is_none_or(|via| via.contains(&partition))
    }

    /// Whether `partition` was opened empty and its uids may not all be re-announced yet.
    fn recovering(&self, partition: Partition) -> bool {
        self.recovering
            .get(&partition)
            .is_some_and(|until| *until > Instant::now())
    }

    /// Fails `reply` when `partition` is recovering, as its state would read as empty.
    fn refuse_recovering<R>(&mut self, partition: Partition, reply: Reply<R>) -> Option<Reply<R>>
    where
        R: Message + Send + Sync + 'static,
    {
        if !self.recovering(partition) {
            return Some(reply);
        }

        let recovering = format!("node partition {} is recovering, retry", partition.0);
        let refused = held_failure(reply, FailStatus::Unavailable, recovering);
        self.hold(Covers::Nothing, refused);
        None
    }

    /// Partition 0's owner answers registrations, decides liveness and publishes the registry.
    fn keeps_registry(&self) -> bool {
        self.owned.contains_key(&PartitionMap::REGION)
    }

    /// Every partition another node serves, or nobody yet.
    fn elsewhere(&self) -> impl Iterator<Item = Partition> + '_ {
        self.map
            .all()
            .filter(|partition| !self.owned.contains_key(partition))
    }

    /// Starts reading `partition` off the loop, to serve it once read.
    fn load(&mut self, partition: Partition, tenure: Tenure, fresh: bool) -> Result<(), NodeError> {
        if let Some((task, _)) = self.loading.remove(&partition) {
            task.abort();
        }
        // A bucket lost after an announce needs a new incarnation, or no game re-announces.
        let incarnation = match self.announced {
            Some(_) => Incarnation::random(),
            None => self.store.incarnation(),
        };
        let plan = LoadPlan {
            kv: self.buckets.of(partition).clone(),
            region: self.buckets.region().clone(),
            map: self.map,
            buckets: self.buckets.count(),
            partition,
            tenure,
            incarnation,
        };
        let epoch_base = wall_micros(SystemTime::now())?;
        let slots = self.load_slots.clone();
        let read = async move { (partition, read_in_turn(plan, epoch_base, slots).await) };
        let task = self.loads.spawn(read.in_current_span());
        self.loading.insert(partition, (task, fresh));

        Ok(())
    }

    /// Serves a partition once read, or says why the node stops.
    async fn on_loaded(
        &mut self,
        done: Result<(task::Id, LoadDone), JoinError>,
    ) -> Result<Option<Ended>, NodeError> {
        let (task, (partition, loaded)) = match done {
            Ok(done) => done,
            Err(error) if error.is_cancelled() => return Ok(None),
            Err(error) => {
                warn!("partition read task failed: {error}");
                return Ok(Some(Ended::GiveUp));
            }
        };
        // Lost while it was read, or read under a tenure lost and won again since.
        match self.loading.get(&partition) {
            Some((reading, _)) if reading.id() == task => {}
            _ => return Ok(None),
        }
        let (_, fresh) = self.loading.remove(&partition).expect("found just above");
        let loaded = match loaded {
            Ok(loaded) => loaded,
            Err(LoadError::Kv(KvError::Fenced)) => return Ok(None),
            Err(error @ (LoadError::Layout { .. } | LoadError::LegacyNode)) => {
                error!("{error}");
                return Err(NodeError::Refused(error.to_string()));
            }
            Err(error) => {
                error!(
                    "partition {} not read, giving the leases up: {error}",
                    partition.0
                );
                return Ok(Some(Ended::GiveUp));
            }
        };

        let restored = loaded.restored;
        let new_incarnation = loaded.region.as_ref().is_some_and(|r| r.new_incarnation);
        let (state, changes) = loaded.apply(&mut self.store);
        let relay = serve_relay(&self.broker, partition, self.relays.clone()).await?;
        self.owned.insert(partition, Owned { state, relay });
        info!("node serving partition {}", partition.0);
        if partition == PartitionMap::REGION
            && let Some(leases) = self.leases.clone()
        {
            let identity = self.broker.identity();
            let owner = format!("{}-{}", identity.id.get(), identity.incarnation.get());
            let every = self.broker.lease_ttl() / 3;
            let guard = kv::guard_legacy_lease(leases, owner, every).in_current_span();
            self.legacy_guard = Some(Background(tokio::spawn(guard).abort_handle()));
        }
        if !changes.is_empty() {
            self.hold(Covers::Owned, Held::Changes(changes, Context::default()));
        }

        let now = Instant::now();
        let incarnation = Some(self.store.incarnation());
        let started = partition == PartitionMap::REGION && (fresh || self.announced != incarnation);
        self.announcing.add(now, |announcing| {
            announcing.started |= started;
            announcing.restarted |= started && new_incarnation;
            match restored {
                true => announcing.resyncs.insert(partition),
                false => announcing.asks.insert(partition),
            };
        });
        if !restored {
            self.recovering
                .insert(partition, now + self.recovery_window);
        }

        Ok(None)
    }

    /// Stops serving `partition`, or reading it, and forgets its entries, writing nothing.
    fn lose(&mut self, partition: Partition) {
        if let Some((task, _)) = self.loading.remove(&partition) {
            task.abort();
        }
        self.recovering.remove(&partition);
        self.reasks.remove(&partition);
        if self.owned.remove(&partition).is_none() {
            return;
        }

        warn!("node lost partition {}", partition.0);
        if partition == PartitionMap::REGION {
            self.legacy_guard = None;
        }
        self.lost_upto = self.held.len();
        self.store.forget_partition(self.map, partition);
        #[cfg(feature = "plugins")]
        self.presence
            .forget(|uid| self.map.of_uid(uid) == partition);
    }

    /// `node.started`, the re-announce ask and `node.resync`, each naming its partitions.
    async fn announce(&mut self) -> Result<(), BrokerError> {
        let announcing = std::mem::take(&mut self.announcing);
        let Announcing { started, restarted, asks, reasks, resyncs, .. } = announcing;
        let node_incarnation = self.store.incarnation().get();
        let partition_count = u32::from(self.map.count());
        let served = |parts: BTreeSet<Partition>| -> Vec<Partition> {
            let served = parts
                .into_iter()
                .filter(|part| self.owned.contains_key(part));
            served.collect()
        };
        let (asks, resyncs) = (served(asks), served(resyncs));
        let ids = |parts: &[Partition]| -> Vec<u32> {
            parts.iter().map(|part| u32::from(part.0)).collect()
        };
        let context = Context::default();

        if started {
            let notify = NodeStartedNotify { node_incarnation, ..NodeStartedNotify::default() };
            let topic = self.broker.topic(&node::STARTED);
            self.broker.publish(&topic, &notify, &context).await?;
            self.announced = Some(self.store.incarnation());
        }

        if !asks.is_empty() {
            // The window runs from the ask, so every game has all of it to answer.
            let now = Instant::now();
            for part in &asks {
                if let Some(recovering) = self.recovering.get_mut(part) {
                    *recovering = now + self.recovery_window;
                    if !restarted {
                        self.reasks.insert(*part, now + self.recovery_window / 2);
                    }
                }
            }
            let partitions = ids(&asks);
            info!("node recovering partitions {partitions:?}, asking games to re-announce them");
        }
        let asks = match restarted {
            true => Vec::new(),
            false => asks,
        };
        let reasks: BTreeSet<Partition> = reasks
            .into_iter()
            .filter(|part| self.recovering(*part))
            .collect();
        if !reasks.is_empty() {
            let partitions: Vec<u32> = reasks.iter().map(|part| u32::from(part.0)).collect();
            info!("node still recovering partitions {partitions:?}, asking games again");
        }
        let asked: BTreeSet<Partition> = reasks.into_iter().chain(asks).collect();
        if !asked.is_empty() {
            let partitions = asked.iter().map(|part| u32::from(part.0)).collect();
            let notify = NodeReannounceNotify {
                node_incarnation,
                partition_count,
                partitions,
                ..NodeReannounceNotify::default()
            };
            let topic = self.broker.topic(&node::REANNOUNCE_ASK);
            self.broker.publish(&topic, &notify, &context).await?;
        }

        if !resyncs.is_empty() {
            let partitions = ids(&resyncs);
            info!("node serving partitions {partitions:?} from their stored state");
            // A notify sent while no node listened, or held when a write failed, is gone.
            let notify = NodeResyncNotify {
                node_incarnation,
                partition_count,
                partitions,
                ..NodeResyncNotify::default()
            };
            let topic = self.broker.topic(&node::RESYNC);
            self.broker.publish(&topic, &notify, &context).await?;
        }

        metrics::gauges(&self.store, !self.recovering.is_empty());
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

            let committed = self.commit(leased).await?;
            if moved_players {
                self.players_moved();
            }
            if let Some(ended) = ended.or(committed) {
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
        let due = self.announcing.due;
        let announce = async move {
            match due {
                Some(due) => tokio::time::sleep_until(due).await,
                None => std::future::pending().await,
            }
        };
        let moved_players = tokio::select! {
            // Leases and shutdown first, so a lost partition never waits behind a full batch.
            biased;
            () = shutdown.cancelled() => return Ok(Step::Ended(Ended::Shutdown)),
            event = leased.recv() => match event {
                Some(LeaseEvent::Won { partition, tenure }) => {
                    self.load(partition, tenure, true)?;
                    false
                }
                Some(LeaseEvent::Lost { partition }) => {
                    self.lose(partition);
                    true
                }
                None => return Ok(Step::Ended(Ended::GiveUp)),
            },
            Some(done) = self.loads.join_next_with_id(), if !self.loads.is_empty() => {
                if let Some(ended) = self.on_loaded(done).await? {
                    return Ok(Step::Ended(ended));
                }
                true
            }
            Some(checked) = self.layout.join_next(), if !self.layout.is_empty() => {
                match checked {
                    Ok(Err(error @ (LoadError::Layout { .. } | LoadError::LegacyNode))) => {
                        error!("{error}");
                        return Err(NodeError::Refused(error.to_string()));
                    }
                    Ok(Err(error)) => debug!("node layout not checked: {error}"),
                    Ok(Ok(())) | Err(_) => {}
                }
                false
            }
            () = announce => {
                self.announce().await?;
                false
            }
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
                if let Ok((key, record, before)) = learned {
                    self.learning_of.remove(&key);
                    if let Some(record) = record {
                        self.store.learn(record, &before);
                    }
                }
                false
            }
            Some(rechecked) = self.rechecks.join_next(), if !self.rechecks.is_empty() => {
                self.on_rechecked(rechecked);
                true
            }
            Some((partition, request)) = self.relayed.recv() => {
                traced(Some(request), |r| self.on_relayed(partition, r))?;
                true
            }
            request = subjects.gather.next() => {
                traced(request, |r| self.on_relayed(None, r))?;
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
            notify = subjects.changed.next() => {
                traced(notify, |n| self.on_server_changed(n))?;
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
    async fn commit(
        &mut self,
        leased: &mut UnboundedReceiver<LeaseEvent>,
    ) -> Result<Option<Ended>, NodeError> {
        let writes = kv::changes(&mut self.store, self.map, Instant::now(), wall_millis());
        let owned = self
            .owned
            .iter_mut()
            .map(|(&partition, owned)| (partition, &mut owned.state))
            .collect();
        let written = kv::write_owned(owned, writes, self.buckets.count()).await;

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
                Ok(LeaseEvent::Won { partition, tenure }) => self.load(partition, tenure, true)?,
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
                self.load(partition, tenure, false)?;
            }
        }
        self.lost_upto = 0;

        Ok(ended)
    }

    /// A message counts as saved when what it `Covers` is, and nothing does under `None`.
    ///
    /// Changes and kicks only go out once saved.
    /// Replies always do, `UNSAVED` if not.
    async fn send_held(&mut self, saved: Option<&BTreeMap<Partition, u64>>) {
        let all = saved.map(|saved| saved.values().copied().min().unwrap_or(u64::MAX));
        let lost_upto = std::mem::take(&mut self.lost_upto);
        let held = std::mem::take(&mut self.held);
        for (index, (last_change, covers, held)) in held.into_iter().enumerate() {
            let saved = match covers {
                Covers::Nothing => saved.is_some(),
                Covers::One(partition) => saved
                    .and_then(|saved| saved.get(&partition))
                    .is_some_and(|upto| last_change <= *upto),
                Covers::Owned => index >= lost_upto && all.is_some_and(|all| last_change <= all),
            };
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
    fn hold(&mut self, covers: Covers, held: Held) {
        self.held.push((u64::MAX, covers, held));
    }

    /// `asked` with its partition when this node answers for `uid`, else relayed there.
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
        if self.answers(partition, asked.via.as_ref()) {
            return Some((partition, asked));
        }

        if asked.via.is_some() {
            let moved = format!("node partition {} moved", partition.0);
            self.hold(
                Covers::Nothing,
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

    /// Replies `local` merged with the other partitions' answers, once saved.
    ///
    /// `merge` also gets the partitions nobody answered for, unless `partial` refuses them.
    fn gather<R>(
        &mut self,
        reply: Reply<R>,
        local: R,
        fanned: Fanned<R>,
        partial: Partial,
        merge: fn(R, Vec<R>, Vec<u32>) -> R,
    ) where
        R: Message + Send + Sync + 'static,
    {
        let (saved_tx, saved_rx) = oneshot::channel();
        self.hold(
            Covers::Owned,
            Held::Reply(Box::new(move |saved| {
                Box::pin(async move {
                    let _ = saved_tx.send(saved);
                })
            })),
        );
        let gathered = async move {
            let (answers, missing) = fanned.await;
            let missing: Vec<u32> = missing.into_iter().map(|part| u32::from(part.0)).collect();
            let sent = match saved_rx.await {
                Ok(true) if !missing.is_empty() && matches!(partial, Partial::Refused) => {
                    let moving = format!("node partitions {missing:?} are moving, retry");
                    reply.fail(FailStatus::Unavailable, &moving).await
                }
                Ok(true) => reply.send(&merge(local, answers, missing)).await,
                _ => reply.fail(FailStatus::Unavailable, UNSAVED).await,
            };
            answer(sent);
        };
        tokio::spawn(gathered.in_current_span());
    }

    /// Asks each other node once for the partitions of `asks` it holds, `join` merging them.
    ///
    /// A partition left unanswered is asked again on its own relay subject after a moment.
    /// All of it ends by half the request timeout, so the caller hears what was answered by then.
    fn fan_out<Q, R>(
        &self,
        op: NodeRelayOp,
        sender: &Sender,
        context: &Context,
        asks: BTreeMap<Partition, Q>,
        join: fn(&mut Q, Q),
    ) -> Fanned<R>
    where
        Q: Message + Clone + Send + 'static,
        R: Message + Default + Send + 'static,
    {
        let owners = self.owners.borrow().clone();
        let me = self.broker.identity().id;
        let mut nodes: BTreeMap<ServerId, (Vec<Partition>, Q)> = BTreeMap::new();
        for (partition, ask) in &asks {
            let Some(&node) = owners.get(partition).filter(|node| **node != me) else {
                continue;
            };
            match nodes.get_mut(&node) {
                Some((partitions, all)) => {
                    partitions.push(*partition);
                    join(all, ask.clone());
                }
                None => {
                    nodes.insert(node, (vec![*partition], ask.clone()));
                }
            }
        }
        let (broker, sender, context) = (self.broker.clone(), sender.clone(), context.clone());
        let deadline = Instant::now() + broker.request_timeout() / 2;

        Box::pin(async move {
            let calls = nodes.into_iter().map(|(node, (partitions, ask))| {
                let request = relay_request(&sender, op, &ask);
                let (broker, context) = (&broker, &context);
                async move { gather_call::<R>(broker, node, request, &partitions, context).await }
            });
            let mut calls: FuturesUnordered<_> = calls.collect();
            let (mut answers, mut answered) = (Vec::new(), BTreeSet::new());
            while let Ok(Some(result)) = tokio::time::timeout_at(deadline, calls.next()).await {
                match result {
                    Ok((answer, partitions)) => {
                        answers.push(answer);
                        answered.extend(partitions);
                    }
                    Err(refused) => debug!("gather refused: {}", refused.error),
                }
            }
            drop(calls);

            let left: Vec<(Partition, Q)> = asks
                .into_iter()
                .filter(|(partition, _)| !answered.contains(partition))
                .collect();
            let moving = left
                .iter()
                .any(|(partition, _)| owners.contains_key(partition));
            if moving {
                tokio::time::sleep_until((Instant::now() + MOVING_PAUSE).min(deadline)).await;
            }
            let mut missing: BTreeSet<Partition> = left.iter().map(|(part, _)| *part).collect();
            let relays = left.into_iter().map(|(partition, ask)| {
                let call = relay_call::<Q, R>(&broker, partition, op, &sender, &context, &ask);
                async move { (partition, call.await) }
            });
            let mut relays: FuturesUnordered<_> = relays.collect();
            while let Ok(Some((partition, result))) =
                tokio::time::timeout_at(deadline, relays.next()).await
            {
                if let Ok(answer) = result {
                    answers.push(answer);
                    missing.remove(&partition);
                }
            }

            (answers, missing)
        })
    }

    #[cfg(feature = "plugins")]
    fn players_moved(&mut self) {
        self.presence.sync(self.store.online_games());
    }

    #[cfg(not(feature = "plugins"))]
    fn players_moved(&mut self) {}

    /// Expires pending logins and holds, and silent servers on partition 0's owner alone.
    ///
    /// Another node drops a silent server once its stored record is gone.
    /// A stall of the node itself is forgiven.
    fn on_tick(&mut self, ticked: &mut Instant) {
        let now = Instant::now();
        let gap = now.saturating_duration_since(*ticked);
        *ticked = now;
        // In the all-in-one every heartbeat stalls with node, so the gap isn't silence.
        if gap > STALL {
            self.store.forgive_stall(gap - EXPIRE_INTERVAL, now);
        }

        // A copy can miss heartbeats, so it drops a server only once the registry's owner did.
        if self.keeps_registry() {
            let changes = self.store.expire(now);
            self.hold(Covers::Owned, Held::Changes(changes, Context::default()));
        } else {
            self.store.expire_logins(now);
            self.recheck_silent(now);
        }
        self.recovering.retain(|partition, until| {
            let over = *until <= now;
            if over {
                info!(
                    "partition {} recovery window over, serving logins",
                    partition.0
                );
            }
            !over
        });
        let mut due = BTreeSet::new();
        self.reasks.retain(|partition, at| {
            let waiting = *at > now;
            if !waiting {
                due.insert(*partition);
            }
            waiting
        });
        if !due.is_empty() {
            self.announcing
                .add(now, |announcing| announcing.reasks.extend(due));
        }
        self.check_layout(now);
        // Once a second, not per message: the gauges walk every entry.
        metrics::gauges(&self.store, !self.recovering.is_empty());
    }

    /// Reads the stored record of each server silent on this copy, off the loop.
    fn recheck_silent(&mut self, now: Instant) {
        for identity in self.store.recheck_silent(now) {
            let (kv, region) = (self.buckets.region().clone(), self.store.region().clone());
            self.rechecks.spawn(async move {
                let (kind, id) = (identity.kind, identity.id);
                let stored = kv::stored_server(&kv, &region, kind, id, now).await;
                let gone = matches!(&stored, Ok(stored) if stored.as_ref().is_none_or(|record| {
                    record.identity.incarnation != identity.incarnation
                }));
                (identity, !gone)
            });
        }
    }

    /// Drops a silent server whose record partition 0's owner already deleted or replaced.
    fn on_rechecked(&mut self, rechecked: Result<(Identity, bool), JoinError>) {
        if let Ok((identity, false)) = rechecked
            && !self.keeps_registry()
        {
            self.store
                .apply_down(&identity, DownReason::HeartbeatMissed);
        }
    }

    /// Reads `meta` and the old node's lease again now and then, off the loop.
    fn check_layout(&mut self, now: Instant) {
        let Some(leases) = self.leases.clone() else {
            return;
        };
        if !self.layout.is_empty() || now < self.layout_checked + LAYOUT_CHECK {
            return;
        }

        self.layout_checked = now;
        let (kv, map, buckets) = (
            self.buckets.region().clone(),
            self.map,
            self.buckets.count(),
        );
        let checked = async move { kv::check_layout(&kv, Some(&leases), map, buckets).await };
        self.layout.spawn(checked.in_current_span());
    }

    /// Applied by every node to its copy, answered by partition 0's owner alone.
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
        self.hold(Covers::Owned, Held::Changes(changes, context));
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

        let region = Covers::One(PartitionMap::REGION);
        self.hold(region, held_reply(Reply::Direct(responder), reply));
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

        let region = Covers::One(PartitionMap::REGION);
        self.hold(region, held_reply(Reply::Direct(responder), reply));
    }

    /// Reads the record of a server this copy missed the registration of.
    fn learn(&mut self, sender: &Sender) {
        let (kind, id, incarnation) = (sender.kind, sender.id, sender.incarnation);
        if !self.learning_of.insert((kind, id, incarnation)) {
            return;
        }
        let (kv, region) = (self.buckets.region().clone(), self.store.region().clone());
        let before = self.store.game_entries(id);
        self.learning.spawn(async move {
            let stored = kv::stored_server(&kv, &region, kind, id, Instant::now()).await;
            let stored = stored.ok().flatten();
            let record = stored.filter(|record| record.identity.incarnation == incarnation);
            ((kind, id, incarnation), record, before)
        });
    }

    fn on_unregister(&mut self, notify: Incoming<UnregisterServerNotify>) {
        let changes = self.store.unregister(&notify.sender);
        self.hold(Covers::Owned, Held::Changes(changes, notify.context));
    }

    /// Applies a down partition 0's owner decided, which that owner skips.
    fn on_server_changed(&mut self, notify: Incoming<ServerChangedNotify>) {
        let changed = &notify.message;
        if notify.sender.kind != ServiceKind::Node
            || changed.change != ServerChange::DOWN
            || self.keeps_registry()
        {
            return;
        }
        let region = self.store.region();
        let named = changed.server.as_ref();
        let Some(identity) = named.and_then(|info| server_identity(info, region)) else {
            debug!("malformed server change ignored: {changed:?}");
            return;
        };

        let reason = DownReason::ALL
            .into_iter()
            .find(|reason| reason.code() == changed.down_reason)
            .unwrap_or(DownReason::Unregistered);
        self.store.apply_down(&identity, reason);
    }

    fn on_list(&mut self, asked: Asked<ListServersReq, ListServersRsp>) {
        let kind = match asked.message.kind {
            0 => None,
            value => match u8::try_from(value).ok().and_then(ServiceKind::from_u8) {
                Some(kind) => Some(kind),
                None => {
                    let unknown = format!("unknown server kind {value}");
                    self.hold(
                        Covers::Nothing,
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

        self.hold(Covers::Nothing, held_reply(asked.reply, reply));
    }

    /// Only partition 0's owner probes, as only it takes servers down.
    fn on_unreachable(&mut self, notify: Incoming<ServerUnreachableNotify>) {
        if !self.keeps_registry() {
            return;
        }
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
        if probed.failed && self.keeps_registry() {
            let changes = self
                .store
                .mark_down(id, kind, incarnation, DownReason::ProbeFailed);
            self.hold(Covers::Owned, Held::Changes(changes, probed.context));
        }
    }

    /// A request another node relayed, answered as if its original sender had asked here.
    ///
    /// On a relay subject it asks for that partition, on `gather` for those it lists.
    fn on_relayed(
        &mut self,
        subject: Option<Partition>,
        request: Request<NodeRelayReq, NodeRelayRsp>,
    ) {
        let (relay, sender, context, responder) = request.into_parts();
        let asked: Vec<Partition> = match subject {
            Some(partition) => vec![partition],
            None => relay
                .partitions
                .iter()
                .filter_map(|part| u16::try_from(*part).ok())
                .map(Partition)
                .collect(),
        };
        let answered: BTreeSet<Partition> = asked
            .into_iter()
            .filter(|partition| self.owned.contains_key(partition))
            .collect();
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
            Some(_) if answered.is_empty() => {
                let moved = "node partitions moved".to_owned();
                Some((FailStatus::Unavailable, moved))
            }
            Some(_) => None,
        };
        let (Some(((kind, id), incarnation)), None) = (caller, refusal.clone()) else {
            let (status, error) = refusal.unwrap_or((FailStatus::BadRequest, String::new()));
            let reply = Reply::<NodeRelayRsp>::Direct(responder);
            self.hold(Covers::Nothing, held_failure(reply, status, error));
            return;
        };

        let scope = match kind.is_global() {
            true => Scope::Global,
            false => Scope::Region(self.store.region().clone()),
        };
        let caller = Sender { scope, kind, id, incarnation };
        let relayed = RelayedAsk {
            answered,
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
                self.hold(
                    Covers::Nothing,
                    held_failure(reply, FailStatus::BadRequest, unknown),
                );
            }
        }
    }

    fn relayed<Q: Message + Default, R: Message + Send + Sync + 'static>(
        &mut self,
        relayed: RelayedAsk,
        handle: fn(&mut Self, Asked<Q, R>),
    ) {
        let reply = Reply::Relayed(relayed.responder, relayed.answered.clone());
        match Q::decode(&relayed.body) {
            Ok(message) => {
                let (sender, context) = (relayed.caller, relayed.context);
                let via = Some(relayed.answered);
                handle(self, Asked { message, sender, context, reply, via });
            }
            Err(error) => {
                let undecodable = error.to_string();
                self.hold(
                    Covers::Nothing,
                    held_failure(reply, FailStatus::BadRequest, undecodable),
                );
            }
        }
    }

    fn on_login_begin(&mut self, asked: Asked<LoginBeginReq, LoginBeginRsp>) {
        if asked.sender.kind != ServiceKind::Gate {
            let refused = "only a gate begins logins".to_owned();
            self.hold(
                Covers::Nothing,
                held_failure(asked.reply, FailStatus::BadRequest, refused),
            );
            return;
        }

        let Some(intent) = login_intent(asked.message.intent.as_ref()) else {
            let unset = "login intent is unset".to_owned();
            self.hold(
                Covers::Nothing,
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
    ///
    /// A read, not fenced on the target's partition.
    /// A host who moves before the commit makes its game refuse the transfer, as after a logout.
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
            Looked { partition, intent, target, asked, remote }
        };
        self.lookups.spawn(looked.in_current_span());
    }

    fn on_looked(&mut self, looked: Result<Looked, tokio::task::JoinError>) {
        let Looked { partition, intent, target, asked, remote } = match looked {
            Ok(looked) => looked,
            Err(error) => {
                warn!("transfer lookup task failed: {error}");
                return;
            }
        };

        if !self.owned.contains_key(&partition) {
            let moved = format!("node partition {} moved", partition.0);
            self.hold(
                Covers::Nothing,
                held_failure(asked.reply, FailStatus::Unavailable, moved),
            );
            return;
        }
        // The target's partition moved here meanwhile, so what its old owner said is stale.
        if self.owns(target) {
            self.begin(partition, intent, None, asked);
            return;
        }
        match remote {
            Ok(remote) => self.begin(partition, intent, Some(remote), asked),
            Err(refused) => {
                let reply = held_failure(asked.reply, refused.status, refused.error);
                self.hold(Covers::Nothing, reply);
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
        // A target read here, not looked up, is decided on this node's state of its partition.
        let target = match (intent, &remote) {
            (LoginIntent::TransferToPlayer(target) | LoginIntent::TransferToHome(target), None) => {
                Some(self.map.of_uid(target))
            }
            _ => None,
        };
        let result = match self.recovering(partition) || target.is_some_and(|t| self.recovering(t))
        {
            true => Err(LoginRefusal::Recovering),
            false => self
                .store
                .login_begin_with(gate, session, uid, intent, remote, now),
        };
        let reply = begin_reply(result);

        metrics::login(reply.outcome);
        if reply.outcome == LoginOutcome::GRANTED {
            info!("login of {uid} granted on game {}", reply.game_server_id);
        }

        self.hold(Covers::One(partition), held_reply(asked.reply, reply));
    }

    fn on_login_commit(&mut self, asked: Asked<LoginCommitReq, LoginCommitRsp>) {
        if asked.sender.kind != ServiceKind::Game {
            let refused = "only a game commits logins".to_owned();
            self.hold(
                Covers::Nothing,
                held_failure(asked.reply, FailStatus::BadRequest, refused),
            );
            return;
        }

        let uid = Uid(asked.message.uid);
        let Some((partition, asked)) = self.local(uid, NodeRelayOp::LOGIN_COMMIT, asked) else {
            return;
        };
        let game = asked.sender.id;
        // A process this copy never saw register: what the old one held is read before this lands.
        let held = self.store.servers.get(ServiceKind::Game, game);
        if !self.keeps_registry()
            && held.is_some_and(|held| held.identity.incarnation < asked.sender.incarnation)
        {
            self.learn(&asked.sender);
        }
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

        self.hold(Covers::One(partition), held_reply(asked.reply, reply));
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

    /// Takes the players and homes of this node's partitions, and gathers each other partition's.
    fn on_reannounce(&mut self, asked: Asked<ReannounceReq, ReannounceRsp>) {
        let Asked { message, sender, context, reply, via } = asked;
        let mut asks: BTreeMap<Partition, ReannounceReq> = BTreeMap::new();
        let mut local = ReannounceReq::default();
        let mut local_parts = BTreeSet::new();
        for player in message.players {
            let partition = self.map.of_uid(Uid(player.uid));
            if self.answers(partition, via.as_ref()) {
                local.players.push(player);
                local_parts.insert(partition);
            } else if via.is_none() {
                asks.entry(partition).or_default().players.push(player);
            }
        }
        for home in message.homes {
            let partition = self.map.of_uid(Uid(home.owner_uid));
            if self.answers(partition, via.as_ref()) {
                local.homes.push(home);
                local_parts.insert(partition);
            } else if via.is_none() {
                asks.entry(partition).or_default().homes.push(home);
            }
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
            Covers::Owned,
            Held::Evict {
                players: outcome.displaced_players,
                homes: outcome.displaced_homes,
                context: context.clone(),
            },
        );

        let uids = |uids: Vec<Uid>| uids.into_iter().map(|uid| uid.0).collect();
        // Taken by none, so the game announces them again once this copy has its registration.
        let unheard = match outcome.unregistered {
            true => local_parts.iter().map(|part| u32::from(part.0)).collect(),
            false => Vec::new(),
        };
        let answered = ReannounceRsp {
            retcode: Retcode::SUCC.0,
            conflicting_uids: uids(outcome.conflicting_players),
            conflicting_homes: uids(outcome.conflicting_homes),
            partition_count: u32::from(self.map.count()),
            missing_partitions: unheard,
            ..ReannounceRsp::default()
        };

        let join = |all: &mut ReannounceReq, part: ReannounceReq| {
            all.players.extend(part.players);
            all.homes.extend(part.homes);
        };
        let fanned = self.fan_out(NodeRelayOp::REANNOUNCE, &sender, &context, asks, join);
        self.gather(
            reply,
            answered,
            fanned,
            Partial::Named,
            |mut all, parts, missing| {
                for part in parts {
                    all.conflicting_uids.extend(part.conflicting_uids);
                    all.conflicting_homes.extend(part.conflicting_homes);
                    all.missing_partitions.extend(part.missing_partitions);
                }
                all.missing_partitions.extend(missing);
                all.missing_partitions.sort_unstable();
                all.missing_partitions.dedup();
                all
            },
        );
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
        let mut asks: BTreeMap<Partition, LocatePlayersReq> = BTreeMap::new();
        let mut players = Vec::new();
        let mut recovering = None;
        for uid in message.uids {
            let partition = self.map.of_uid(Uid(uid));
            if self.answers(partition, via.as_ref()) {
                players.extend(self.player_location(Uid(uid)));
                recovering = recovering.or(self.recovering(partition).then_some(partition));
            } else if via.is_none() {
                asks.entry(partition).or_default().uids.push(uid);
            }
        }
        // Its uids may not be re-announced yet, so leaving one out would read as offline.
        let reply = match recovering {
            Some(partition) => self.refuse_recovering(partition, reply),
            None => Some(reply),
        };
        let Some(reply) = reply else {
            return;
        };

        let located = LocatePlayersRsp {
            retcode: Retcode::SUCC.0,
            players,
            ..LocatePlayersRsp::default()
        };
        let join = |all: &mut LocatePlayersReq, part: LocatePlayersReq| all.uids.extend(part.uids);
        let fanned = self.fan_out(NodeRelayOp::LOCATE, &sender, &context, asks, join);
        self.gather(
            reply,
            located,
            fanned,
            Partial::Refused,
            |mut all, parts, _| {
                all.players
                    .extend(parts.into_iter().flat_map(|part| part.players));
                all
            },
        );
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

    /// Whether a count or list should take `uid`: every owned one, or the relayed partitions'.
    fn counted(&self, via: Option<BTreeSet<Partition>>) -> impl Fn(Uid) -> bool + use<> {
        let map = self.map;
        move |uid| {
            via.as_ref()
                .is_none_or(|via| via.contains(&map.of_uid(uid)))
        }
    }

    /// The same ask for every partition another node serves, or none when relayed here.
    fn ask_elsewhere<Q: Clone>(
        &self,
        via: Option<&BTreeSet<Partition>>,
        ask: &Q,
    ) -> BTreeMap<Partition, Q> {
        match via {
            Some(_) => BTreeMap::new(),
            None => self
                .elsewhere()
                .map(|partition| (partition, ask.clone()))
                .collect(),
        }
    }

    fn on_count(&mut self, asked: Asked<OnlineCountReq, OnlineCountRsp>) {
        let Asked { message, sender, context, reply, via } = asked;
        let count = self.store.online_count(self.counted(via.clone()));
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

        let asks = self.ask_elsewhere(via.as_ref(), &message);
        let fanned = self.fan_out(NodeRelayOp::COUNT, &sender, &context, asks, |_, _| {});
        self.gather(reply, counted, fanned, Partial::Named, merge_counts);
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
        self.hold(Covers::One(partition), held_reply(asked.reply, reply));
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
        let online = self
            .store
            .list_online(&message.prefix, self.counted(via.clone()));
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

        let asks = self.ask_elsewhere(via.as_ref(), &message);
        let fanned = self.fan_out(NodeRelayOp::ONLINE, &sender, &context, asks, |_, _| {});
        self.gather(
            reply,
            listed,
            fanned,
            Partial::Named,
            |mut all, parts, missing| {
                all.players
                    .extend(parts.into_iter().flat_map(|part| part.players));
                all.players.sort_unstable_by_key(|player| player.uid);
                all.missing_partitions = missing;
                all
            },
        );
    }

    fn on_home_claim(&mut self, asked: Asked<ClaimHomeReq, ClaimHomeRsp>) {
        if asked.sender.kind != ServiceKind::Game {
            let refused = "only a game claims homes".to_owned();
            self.hold(
                Covers::Nothing,
                held_failure(asked.reply, FailStatus::BadRequest, refused),
            );
            return;
        }

        let owner = Uid(asked.message.owner_uid);
        let Some((partition, asked)) = self.local(owner, NodeRelayOp::HOME_CLAIM, asked) else {
            return;
        };
        let game = asked.sender.id;
        let Some(reply) = self.refuse_recovering(partition, asked.reply) else {
            return;
        };
        let claim = self.store.home_claim(game, owner);
        let (outcome, game_id, home_epoch) = match claim {
            HomeClaim::Granted(epoch) => (HomeClaimOutcome::GRANTED, game.get(), epoch.get()),
            HomeClaim::HostedElsewhere(host) => (HomeClaimOutcome::HOSTED_ELSEWHERE, host.get(), 0),
        };

        let claimed = ClaimHomeRsp {
            retcode: Retcode::SUCC.0,
            outcome,
            game_id,
            home_epoch,
            ..ClaimHomeRsp::default()
        };

        self.hold(Covers::One(partition), held_reply(reply, claimed));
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
        let Some(reply) = self.refuse_recovering(partition, asked.reply) else {
            return;
        };
        let host = self.store.home_locate(owner);
        let located = LocateHomeRsp {
            retcode: Retcode::SUCC.0,
            hosted: host.is_some(),
            game_id: host.map_or(0, ServerId::get),
            ..LocateHomeRsp::default()
        };
        self.hold(Covers::One(partition), held_reply(reply, located));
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
        self.hold(Covers::Nothing, held_reply(asked.reply, reply));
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
        self.hold(Covers::Nothing, held_reply(asked.reply, reply));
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
    /// The partitions asked of this node that it serves.
    answered: BTreeSet<Partition>,
    caller: Sender,
    context: Context,
    responder: Responder<NodeRelayRsp>,
    body: Vec<u8>,
}

fn merge_counts(
    mut all: OnlineCountRsp,
    parts: Vec<OnlineCountRsp>,
    missing: Vec<u32>,
) -> OnlineCountRsp {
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
    all.missing_partitions = missing;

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

/// The server a change names, `None` for an unknown kind or a zero id or incarnation.
fn server_identity(info: &ServerInfo, region: &Region) -> Option<Identity> {
    let kind = ServiceKind::from_u8(u8::try_from(info.kind).ok()?)?;
    let scope = match kind.is_global() {
        true => Scope::Global,
        false => Scope::Region(region.clone()),
    };
    Some(Identity {
        scope,
        kind,
        id: ServerId::new(info.server_id)?,
        incarnation: Incarnation::new(info.incarnation)?,
    })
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
    use std::sync::Mutex;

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
        tokio::time::sleep(Duration::from_secs(11)).await;
        let request = LocatePlayersReq { uids: vec![7], ..LocatePlayersReq::default() };
        let route = older.route(&node::PLAYER_LOCATE);
        let located = older
            .request(&route, &request, &Context::default())
            .await
            .unwrap();

        assert_eq!(registered.retcode, Retcode::SUCC.0);
        assert_eq!(reannounced.retcode, Retcode::SUCC.0);
        assert!(reannounced.conflicting_uids.is_empty());
        assert!(reannounced.missing_partitions.is_empty());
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

    async fn shared(node: &Broker, buckets: u16) -> Placement {
        let buckets = Buckets::open(node, buckets).await.unwrap();
        let leases = Kv::open_leases(node, "dev_node_leases").await.unwrap();

        Placement::Shared { buckets, leases }
    }

    /// Spawns node `id` sharing the region's buckets, without waiting for it to serve.
    async fn spawn_shared(bus: &InProcessBus, id: u32) -> JoinHandle<Result<(), NodeError>> {
        spawn_config(bus, id, NodeConfig::default()).await
    }

    async fn spawn_config(
        bus: &InProcessBus,
        id: u32,
        config: NodeConfig,
    ) -> JoinHandle<Result<(), NodeError>> {
        let node = broker(bus, ServiceKind::Node, id);
        let placement = shared(&node, config.buckets()).await;

        tokio::spawn(run_placed(
            config,
            node,
            placement,
            CancellationToken::new(),
        ))
    }

    /// The bucket holding `partition` when the partitions are spread over `buckets`.
    async fn bucket_of(client: &Broker, partition: u16, buckets: u16) -> StateKv {
        let name = match partition % buckets {
            0 => "dev_node".to_owned(),
            index => format!("dev_node_{index}"),
        };

        StateKv::open(client, &name).await.unwrap()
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
        NodeConfig {
            partitions,
            buckets: partitions,
            ..NodeConfig::default()
        }
    }

    /// Spawns node `id` sharing the region's buckets, one per partition, and its `partitions`.
    async fn spawn_split(
        bus: &InProcessBus,
        id: u32,
        partitions: u16,
    ) -> JoinHandle<Result<(), NodeError>> {
        spawn_config(bus, id, split(partitions)).await
    }

    /// Each node id and the partitions its leases hold.
    async fn owners(leases: &Kv) -> BTreeMap<u32, Vec<u16>> {
        let mut owners = BTreeMap::<u32, Vec<u16>>::new();
        for entry in leases.scan("lease.uid.").await.unwrap() {
            let lease = LeaseBin::decode(&entry.value).unwrap();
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
    async fn settled(leases: &Kv, nodes: usize, partitions: u16) -> BTreeMap<u32, Vec<u16>> {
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
            let partition = u16::try_from(uid % 4).unwrap();
            let kv = bucket_of(&admin, partition, 4).await;
            let stored = kv.get(&format!("p{partition}.online.{uid}")).await.unwrap();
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

    /// Each request relayed on a partition's subject, as its op and partition, left unanswered.
    async fn spy_relays(client: &Broker, partitions: u16) -> Arc<Mutex<Vec<(NodeRelayOp, u16)>>> {
        let seen = Arc::new(Mutex::new(Vec::new()));
        for partition in 0..partitions {
            let route = client.route_part(&node::RELAY, partition);
            let mut relays = client.serve(&route, Delivery::Fanout).await.unwrap();
            let seen = seen.clone();
            tokio::spawn(async move {
                while let Some(request) = relays.next().await {
                    let (relay, _, _, responder) = request.into_parts();
                    seen.lock().unwrap().push((relay.op, partition));
                    responder.pass();
                }
            });
        }

        seen
    }

    #[tokio::test(start_paused = true)]
    async fn every_uid_request_reaches_the_node_owning_its_partition() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let one = spawn_split(&bus, 1, 4).await;
        let two = spawn_split(&bus, 2, 4).await;
        settled(&leases, 2, 4).await;
        let relayed = spy_relays(&admin, 4).await;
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
        // The node group takes turns, so one of two asks lands on the node not owning uid 6.
        let again = admin.request(&route, &hold, &Context::default()).await;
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
        assert_eq!(again.unwrap().retcode, Retcode::SUCC.0);
        let holds = relayed.lock().unwrap().clone();
        assert!(holds.contains(&(NodeRelayOp::HOLD, 2)), "{holds:?}");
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
    async fn a_dead_nodes_partitions_move_with_their_homes_and_epochs_and_no_others_pause() {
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
        let mut epochs = BTreeMap::new();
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
        // Never logged in, so its login writes a new entry rather than replacing one.
        let kept = u32::from(*before[&2].first().unwrap()) + 6 * 100;

        nodes[0].abort();
        let killed = Instant::now();
        // Gone from the queue group, so a request sent now isn't lost in its inbox.
        tokio::time::sleep(Duration::from_millis(10)).await;
        let asked = Instant::now();
        let at_once = begin(&gate, kept).await;
        let unpaused = asked.elapsed();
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
        assert!(unpaused < Duration::from_millis(100), "{unpaused:?}");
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

    /// Drops every message already waiting, so the next one read is new.
    async fn drained<M: Message + Default>(subscription: &mut Subscription<M>) {
        while tokio::time::timeout(Duration::from_millis(10), subscription.next())
            .await
            .is_ok()
        {}
    }

    fn part_ids(partitions: &[u16]) -> Vec<u32> {
        partitions.iter().map(|part| u32::from(*part)).collect()
    }

    /// A uid in `partition` of 4 that no test logs in before.
    fn fresh_in(partition: u16, nth: u32) -> u32 {
        u32::from(partition) + 4 * (1000 + nth)
    }

    #[tokio::test(start_paused = true)]
    async fn a_partition_opened_empty_asks_for_its_uids_and_recovers_alone() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let mut asks = admin
            .subscribe(&admin.topic(&node::REANNOUNCE_ASK), Delivery::Fanout)
            .await
            .unwrap();
        let nodes = [spawn_split(&bus, 1, 4).await, spawn_split(&bus, 2, 4).await];
        let owners = settled(&leases, 2, 4).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;
        let alive = keep_alive(&game_server);
        tokio::time::sleep(RECOVERED).await;
        drained(&mut asks).await;

        // As if their bucket was lost: the next owner finds nothing.
        let lost = owners[&1].clone();
        for &partition in &lost {
            let kv = bucket_of(&admin, partition, 4).await;
            for entry in kv.scan(&format!("p{partition}.")).await.unwrap() {
                kv.delete(&entry.key, None, &Tenure::LOCAL).await.unwrap();
            }
        }
        nodes[0].abort();
        let asked = tokio::time::timeout(WAIT, asks.next()).await;
        let asked = asked.expect("asked in time").unwrap().message;
        let kept = begin(&gate, fresh_in(owners[&2][0], 0)).await;
        let refused = begin(&gate, fresh_in(lost[0], 0)).await;
        tokio::time::sleep(RECOVERED).await;
        let later = begin(&gate, fresh_in(lost[0], 0)).await;

        assert_eq!(
            (asked.partition_count, asked.partitions),
            (4, part_ids(&lost))
        );
        assert_eq!(kept.outcome, LoginOutcome::GRANTED);
        assert_eq!(refused.outcome, LoginOutcome::NODE_RECOVERING);
        assert_eq!(later.outcome, LoginOutcome::GRANTED);
        nodes[1].abort();
        alive.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn a_reannounce_names_the_partitions_nobody_served_and_a_locate_into_them_fails() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let nodes = [spawn_split(&bus, 1, 4).await, spawn_split(&bus, 2, 4).await];
        let owners = settled(&leases, 2, 4).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;
        let alive = keep_alive(&game_server);
        tokio::time::sleep(RECOVERED).await;
        let mut players = Vec::new();
        for uid in 1..=4 {
            let reply = begin(&gate, uid).await;
            commit(&game_server, uid, reply.login_epoch).await;
            players.push(PlayerStatus {
                uid,
                presence: PlayerPresence::ONLINE,
                login_epoch: reply.login_epoch,
                ..PlayerStatus::default()
            });
        }

        nodes[0].abort();
        tokio::time::sleep(Duration::from_millis(10)).await;
        let request = ReannounceReq { players, ..ReannounceReq::default() };
        let route = game_server.route(&node::PLAYER_REANNOUNCE);
        let announced = game_server
            .request(&route, &request, &Context::default())
            .await;
        let request = LocatePlayersReq {
            uids: vec![1, 2, 3, 4],
            ..LocatePlayersReq::default()
        };
        let route = gate.route(&node::PLAYER_LOCATE);
        let refused = gate.request(&route, &request, &Context::default()).await;
        let kept: Vec<u32> = (1..=4)
            .filter(|uid| owners[&2].contains(&u16::try_from(uid % 4).unwrap()))
            .collect();
        let request = LocatePlayersReq { uids: kept.clone(), ..LocatePlayersReq::default() };
        let located = gate.request(&route, &request, &Context::default()).await;

        let mut lost = part_ids(&owners[&1]);
        lost.sort_unstable();
        let announced = announced.unwrap();
        assert_eq!(announced.partition_count, 4);
        assert_eq!(announced.missing_partitions, lost);
        assert!(announced.conflicting_uids.is_empty());
        assert!(refused.is_err(), "{refused:?}");
        let mut found: Vec<u32> = located.unwrap().players.iter().map(|p| p.uid).collect();
        found.sort_unstable();
        assert_eq!(found, kept);
        nodes[1].abort();
        alive.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn a_node_refuses_a_bucket_written_for_another_partition_count() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let first = spawn_split(&bus, 1, 4).await;
        settled(&leases, 1, 4).await;

        let second = spawn_split(&bus, 2, 2).await;
        let refused = tokio::time::timeout(WAIT, second).await;

        let refused = refused.expect("refused in time").unwrap();
        assert!(matches!(refused, Err(NodeError::Refused(_))), "{refused:?}");
        assert!(!first.is_finished());
        first.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn a_node_stops_once_a_node_from_before_partitions_holds_its_lease() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let node = spawn_split(&bus, 1, 4).await;
        settled(&leases, 1, 4).await;

        // Taken from under partition 0's owner, as an old node would after it expired.
        leases.delete("lease.node.0", None).await.unwrap();
        let old = leases.acquire("lease.node.0", "9-1").await.unwrap();
        let stopped = tokio::time::timeout(Duration::from_secs(5), node).await;

        assert!(old.is_some());
        let stopped = stopped.expect("stopped in time").unwrap();
        assert!(matches!(stopped, Err(NodeError::Refused(_))), "{stopped:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn locate_asks_each_other_node_once_however_many_partitions_it_owns() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let nodes = [spawn_split(&bus, 1, 8).await, spawn_split(&bus, 2, 8).await];
        settled(&leases, 2, 8).await;
        tokio::time::sleep(RECOVERED).await;
        let relayed = spy_relays(&admin, 8).await;
        let gathered = Arc::new(Mutex::new(Vec::new()));
        for id in [1, 2] {
            let route = admin.route_to(&node::GATHER, ServerId::new(id).unwrap());
            let mut gathers = admin.serve(&route, Delivery::Fanout).await.unwrap();
            let gathered = gathered.clone();
            tokio::spawn(async move {
                while let Some(request) = gathers.next().await {
                    let (relay, _, _, responder) = request.into_parts();
                    gathered.lock().unwrap().push((id, relay.partitions));
                    responder.pass();
                }
            });
        }

        let request = LocatePlayersReq {
            uids: (1..=8).collect(),
            ..LocatePlayersReq::default()
        };
        let route = admin.route(&node::PLAYER_LOCATE);
        let located = admin.request(&route, &request, &Context::default()).await;

        let gathered = gathered.lock().unwrap().clone();
        assert!(located.unwrap().missing_partitions.is_empty());
        assert_eq!(gathered.len(), 1, "{gathered:?}");
        assert_eq!(gathered[0].1.len(), 4, "{gathered:?}");
        assert!(relayed.lock().unwrap().is_empty());
        for node in nodes {
            node.abort();
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_takeover_reads_its_partitions_while_the_owned_ones_keep_serving() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let mut resync = resyncs(&admin).await;
        let nodes = [spawn_split(&bus, 1, 4).await, spawn_split(&bus, 2, 4).await];
        let owners = settled(&leases, 2, 4).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;
        let alive = keep_alive(&game_server);
        tokio::time::sleep(RECOVERED).await;
        for &partition in &owners[&1] {
            for nth in 0..200 {
                let uid = fresh_in(partition, nth);
                let reply = begin(&gate, uid).await;
                commit(&game_server, uid, reply.login_epoch).await;
            }
            bucket_of(&admin, partition, 4)
                .await
                .set_delay(Duration::from_millis(250));
        }

        nodes[0].abort();
        tokio::time::sleep(Duration::from_millis(10)).await;
        let mut slowest = Duration::ZERO;
        let mut nth = 0;
        let resynced = tokio::time::timeout(WAIT, async {
            loop {
                let asked = Instant::now();
                let reply = begin(&gate, fresh_in(owners[&2][0], nth)).await;
                slowest = slowest.max(asked.elapsed());
                assert_eq!(reply.outcome, LoginOutcome::GRANTED);
                nth += 1;
                let notify = tokio::time::timeout(Duration::from_millis(100), resync.next()).await;
                if let Ok(Some(notify)) = notify {
                    return notify.message;
                }
            }
        });
        let resynced = resynced
            .await
            .expect("the moved partitions are read in time");

        assert!(slowest < Duration::from_millis(300), "{slowest:?}");
        assert_eq!(resynced.partitions, part_ids(&owners[&1]));
        let moved = begin(&gate, fresh_in(owners[&1][0], 0)).await;
        assert_eq!(
            (moved.outcome, moved.game_server_id),
            (LoginOutcome::GRANTED, 1)
        );
        nodes[1].abort();
        alive.abort();
    }

    /// Partition 0 moves while the game is silent: only its next owner may take the game down.
    #[tokio::test(start_paused = true)]
    async fn a_node_without_the_registry_never_takes_a_silent_server_down_itself() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let nodes = [spawn_split(&bus, 1, 4).await, spawn_split(&bus, 2, 4).await];
        let owners = settled(&leases, 2, 4).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        let registry = *owners
            .iter()
            .find(|(_, parts)| parts.contains(&0))
            .unwrap()
            .0;
        let other = 3 - registry;
        register(&game_server).await;
        tokio::time::sleep(RECOVERED).await;
        let uid = fresh_in(owners[&other][0], 0);
        let reply = begin(&gate, uid).await;
        commit(&game_server, uid, reply.login_epoch).await;

        nodes[usize::try_from(registry).unwrap() - 1].abort();
        // Past the game's ttl, before the survivor serves partition 0.
        tokio::time::sleep(Duration::from_secs(5)).await;
        let held = presence(&gate, uid).await;

        assert_eq!(held, Some(PlayerPresence::ONLINE));
        for node in nodes {
            node.abort();
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_game_registering_while_partition_0_moves_is_announced_by_its_next_owner() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let nodes = [spawn_split(&bus, 1, 4).await, spawn_split(&bus, 2, 4).await];
        let owners = settled(&leases, 2, 4).await;
        let mut changed = changes(&admin).await;
        let registry = *owners
            .iter()
            .find(|(_, parts)| parts.contains(&0))
            .unwrap()
            .0;

        nodes[usize::try_from(registry).unwrap() - 1].abort();
        tokio::time::sleep(Duration::from_millis(10)).await;
        let late = broker(&bus, ServiceKind::Game, 7);
        let route = late.route(&node::SERVER_REGISTER);
        let request = RegisterServerReq::default();
        let unanswered = late
            .request_with_timeout(
                &route,
                &request,
                &Context::default(),
                Duration::from_secs(1),
            )
            .await;
        let up = tokio::time::timeout(WAIT, async {
            loop {
                let notify = changed.next().await.unwrap().message;
                let server = notify.server.unwrap_or_default();
                if notify.change == ServerChange::UP && server.server_id == 7 {
                    return server;
                }
            }
        });

        assert!(unanswered.is_err());
        let up = up.await.expect("announced in time");
        assert_eq!(up.kind, u32::from(ServiceKind::Game as u8));
        for node in nodes {
            node.abort();
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_takeover_resyncs_only_the_partitions_it_read_back_in_one_notify() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let mut resync = resyncs(&admin).await;
        let nodes = [spawn_split(&bus, 1, 4).await, spawn_split(&bus, 2, 4).await];
        let owners = settled(&leases, 2, 4).await;
        drained(&mut resync).await;

        nodes[0].abort();
        let first = tokio::time::timeout(WAIT, resync.next()).await;
        let second = tokio::time::timeout(Duration::from_secs(2), resync.next()).await;

        let first = first.expect("resynced in time").unwrap().message;
        assert_eq!(
            (first.partition_count, first.partitions),
            (4, part_ids(&owners[&1]))
        );
        assert!(second.is_err(), "one notify for both partitions");
        nodes[1].abort();
    }

    /// The batch's save outlasts the lease, which moves meanwhile.
    #[tokio::test(start_paused = true)]
    async fn a_read_answered_before_its_partition_was_lost_is_refused() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let node = spawn_shared(&bus, 1).await;
        settled(&leases, 1, 1).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;
        let alive = keep_alive(&game_server);
        tokio::time::sleep(RECOVERED).await;
        let reply = begin(&gate, 7).await;
        commit(&game_server, 7, reply.login_epoch).await;
        StateKv::open(&admin, "dev_node")
            .await
            .unwrap()
            .set_delay(Duration::from_secs(4));

        let stolen = leases.clone();
        let steal = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            stolen.delete("lease.uid.0", None).await.unwrap();
            stolen.acquire("lease.uid.0", "9-1").await.unwrap()
        });
        let request = LocatePlayersReq { uids: vec![7], ..LocatePlayersReq::default() };
        let route = gate.route(&node::PLAYER_LOCATE);
        let fresh = login_begin_req::Intent::Fresh(true);
        let context = Context::default();
        let (written, read) = tokio::join!(
            try_begin(&gate, 8, fresh),
            gate.request(&route, &request, &context)
        );

        assert!(steal.await.unwrap().is_some());
        assert!(written.is_err(), "{written:?}");
        assert!(read.is_err(), "{read:?}");
        node.abort();
        alive.abort();
    }

    /// A node built without its loop, sharing the region's buckets and serving no partition.
    async fn idle_node(bus: &InProcessBus, config: &NodeConfig) -> (Node, Kv) {
        let broker = broker(bus, ServiceKind::Node, 1);
        let buckets = Buckets::open(&broker, config.buckets()).await.unwrap();
        let leases = Kv::open_leases(&broker, "dev_node_leases").await.unwrap();
        let region = Region::new("dev").unwrap();
        let map = config.partitions();
        let started = Node::start(
            config,
            &broker,
            &buckets,
            Some(leases.clone()),
            &region,
            map,
        );

        (started.await.unwrap().unwrap(), leases)
    }

    /// Takes `lease.uid.<partition>` over for owner `1-1`, as the lease runner does.
    async fn won(node: &Node, leases: &Kv, partition: u16) -> Tenure {
        let key = format!("lease.uid.{partition}");
        let mut lease = leases.acquire(&key, "1-1").await.unwrap().unwrap();
        let state = node.buckets.of(Partition(partition));

        state.take_over(leases, &mut lease).await.unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn a_read_finished_under_a_lost_tenure_is_dropped_for_the_one_won_since() {
        let bus = InProcessBus::new();
        let (mut node, leases) = idle_node(&bus, &NodeConfig::default()).await;
        let old = won(&node, &leases, 0).await;
        node.load(Partition(0), old, true).unwrap();
        while !node.loading[&Partition(0)].0.is_finished() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }

        node.lose(Partition(0));
        leases.delete("lease.uid.0", None).await.unwrap();
        let new = won(&node, &leases, 0).await;
        node.load(Partition(0), new.clone(), true).unwrap();
        while let Some(done) = node.loads.join_next_with_id().await {
            node.on_loaded(done).await.unwrap();
        }

        let served = node
            .owned
            .get(&Partition(0))
            .map(|owned| owned.state.tenure());
        assert_eq!(served, Some(&new));
    }

    #[tokio::test(start_paused = true)]
    async fn a_copy_drops_a_silent_server_once_its_stored_record_is_gone() {
        let bus = InProcessBus::new();
        let (mut node, _) = idle_node(&bus, &NodeConfig::default()).await;
        let (gone, live) = (
            broker(&bus, ServiceKind::Game, 1).identity().clone(),
            broker(&bus, ServiceKind::Game, 2).identity().clone(),
        );
        let now = Instant::now();
        node.store
            .register(gone.clone(), Vec::new(), Vec::new(), now);
        node.store
            .register(live.clone(), Vec::new(), Vec::new(), now);
        // As if partition 0's owner took game 1 down and its notify never arrived.
        let stored = open_shen_transport::proto::NodeServerBin {
            incarnation: live.incarnation.get(),
            ..Default::default()
        };
        let key = format!("server.{}.2", ServiceKind::Game as u8);
        let region = node.buckets.region();
        let value = stored.encode_to_vec().into();
        region.put(&key, value, &Tenure::LOCAL).await.unwrap();

        tokio::time::advance(node.store.config.server_ttl + EXPIRE_INTERVAL).await;
        node.on_tick(&mut Instant::now());
        while let Some(rechecked) = node.rechecks.join_next().await {
            node.on_rechecked(rechecked);
        }

        assert!(node.store.servers.get(ServiceKind::Game, gone.id).is_none());
        assert!(node.store.servers.get(ServiceKind::Game, live.id).is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn a_reannounce_from_a_game_this_node_has_not_seen_register_names_its_partitions() {
        let bus = InProcessBus::new();
        let node = start_node(&bus).await;
        let game_server = broker(&bus, ServiceKind::Game, 1);

        let unheard = reannounce(&game_server, 7, 10).await;
        register(&game_server).await;
        let heard = reannounce(&game_server, 7, 10).await;

        tokio::time::sleep(Duration::from_secs(11)).await;
        let online = presence(&game_server, 7).await;

        assert_eq!(unheard.missing_partitions, [0]);
        assert!(heard.missing_partitions.is_empty());
        assert_eq!(online, Some(PlayerPresence::ONLINE));
        node.stop().await;
    }

    /// Holds `lease.uid.0` for a node that never serves it, so nobody writes `meta`.
    fn squat_partition_0(leases: &Kv) -> JoinHandle<()> {
        let leases = leases.clone();
        tokio::spawn(async move {
            let mut lease = leases.acquire("lease.uid.0", "9-1").await.unwrap().unwrap();
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                leases.renew(&mut lease).await.unwrap();
            }
        })
    }

    #[tokio::test(start_paused = true)]
    async fn a_partition_other_than_0_waits_for_partition_0_to_store_the_layout() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let squatter = squat_partition_0(&leases);
        let node = spawn_split(&bus, 1, 4).await;
        settled(&leases, 2, 4).await;
        let gate = broker(&bus, ServiceKind::Gate, 1);
        let fresh = login_begin_req::Intent::Fresh(true);

        let unlaid = try_begin(&gate, 1, fresh.clone()).await;
        let meta = open_shen_transport::proto::NodeMetaBin {
            incarnation: 1,
            partitions: 4,
            buckets: 4,
            ..Default::default()
        };
        let kv = bucket_of(&admin, 0, 4).await;
        let value = meta.encode_to_vec().into();
        kv.put("meta", value, &Tenure::LOCAL).await.unwrap();
        tokio::time::sleep(Duration::from_secs(2)).await;
        let laid = try_begin(&gate, 1, fresh).await;

        assert!(unlaid.is_err(), "{unlaid:?}");
        assert!(laid.is_ok(), "{laid:?}");
        node.abort();
        squatter.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn partition_0_s_owner_keeps_a_node_from_before_partitions_from_its_lease() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let node = spawn_split(&bus, 1, 4).await;
        settled(&leases, 1, 4).await;

        let old = leases.acquire("lease.node.0", "9-1").await.unwrap();
        tokio::time::sleep(Duration::from_secs(5)).await;

        assert!(old.is_none());
        assert!(!node.is_finished());
        node.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn a_partition_opened_empty_refuses_transfers_claims_and_lookups_into_it() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let mut asks = admin
            .subscribe(&admin.topic(&node::REANNOUNCE_ASK), Delivery::Fanout)
            .await
            .unwrap();
        let nodes = [spawn_split(&bus, 1, 4).await, spawn_split(&bus, 2, 4).await];
        let owners = settled(&leases, 2, 4).await;
        let (game_server, gate) = (
            broker(&bus, ServiceKind::Game, 1),
            broker(&bus, ServiceKind::Gate, 1),
        );
        register(&game_server).await;
        let alive = keep_alive(&game_server);
        tokio::time::sleep(RECOVERED).await;
        drained(&mut asks).await;
        let lost = owners[&1].clone();
        for &partition in &lost {
            let kv = bucket_of(&admin, partition, 4).await;
            for entry in kv.scan(&format!("p{partition}.")).await.unwrap() {
                kv.delete(&entry.key, None, &Tenure::LOCAL).await.unwrap();
            }
        }
        nodes[0].abort();
        let asked = tokio::time::timeout(WAIT, asks.next()).await;
        asked.expect("asked in time").unwrap();
        let (guest, owner) = (fresh_in(owners[&2][0], 0), fresh_in(lost[0], 0));

        let to_home = login_begin_req::Intent::TransferToHome(owner);
        let transfer = try_begin(&gate, guest, to_home).await.unwrap();
        let claim = ClaimHomeReq { owner_uid: owner, ..ClaimHomeReq::default() };
        let route = game_server.route(&node::HOME_CLAIM);
        let claimed = game_server
            .request(&route, &claim, &Context::default())
            .await;
        let request = LocateHomeReq { owner_uid: owner, ..LocateHomeReq::default() };
        let route = gate.route(&node::HOME_LOCATE);
        let located = gate.request(&route, &request, &Context::default()).await;
        let request = LocatePlayersReq { uids: vec![owner], ..LocatePlayersReq::default() };
        let route = gate.route(&node::PLAYER_LOCATE);
        let player = gate.request(&route, &request, &Context::default()).await;

        assert_eq!(transfer.outcome, LoginOutcome::NODE_RECOVERING);
        assert!(claimed.is_err(), "{claimed:?}");
        assert!(located.is_err(), "{located:?}");
        assert!(player.is_err(), "{player:?}");
        nodes[1].abort();
        alive.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn a_count_with_a_silent_node_answers_by_half_the_request_timeout() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let nodes = [spawn_split(&bus, 1, 4).await, spawn_split(&bus, 2, 4).await];
        let owners = settled(&leases, 2, 4).await;
        // Node 2 dies with its leases still live, and its gathers are swallowed unanswered.
        let route = admin.route_to(&node::GATHER, ServerId::new(2).unwrap());
        let mut gathers = admin.serve(&route, Delivery::Fanout).await.unwrap();
        let swallow = tokio::spawn(async move {
            while let Some(request) = gathers.next().await {
                request.into_parts().3.pass();
            }
        });
        nodes[1].abort();
        tokio::time::sleep(Duration::from_millis(10)).await;

        let asked = Instant::now();
        let route = admin.route(&node::PLAYER_COUNT);
        let count = admin
            .request(&route, &OnlineCountReq::default(), &Context::default())
            .await;
        let waited = asked.elapsed();

        let count = count.unwrap();
        assert_eq!(count.missing_partitions, part_ids(&owners[&2]));
        assert!(waited < admin.request_timeout(), "{waited:?}");
        nodes[0].abort();
        swallow.abort();
    }

    /// Starts node 1 again with partition 0's keys gone but `meta`, so its incarnation, kept.
    async fn restart_with_partition_0_lost(bus: &InProcessBus) -> Running {
        let admin = broker(bus, ServiceKind::Admin, 1);
        let kv = StateKv::open(&admin, "dev_node").await.unwrap();
        for entry in kv.scan("p0.").await.unwrap() {
            kv.delete(&entry.key, None, &Tenure::LOCAL).await.unwrap();
        }

        start_node(bus).await
    }

    #[tokio::test(start_paused = true)]
    async fn a_reannounce_ask_goes_out_once_more_at_half_the_recovery_window() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let topic = admin.topic(&node::REANNOUNCE_ASK);
        let mut asks = admin.subscribe(&topic, Delivery::Fanout).await.unwrap();
        start_node(&bus).await.stop().await;
        drained(&mut asks).await;

        let node = restart_with_partition_0_lost(&bus).await;
        let first = tokio::time::timeout(WAIT, asks.next()).await;
        let asked = Instant::now();
        let again = tokio::time::timeout(WAIT, asks.next()).await;
        let between = asked.elapsed();
        let more = tokio::time::timeout(Duration::from_secs(20), asks.next()).await;

        assert_eq!(first.unwrap().unwrap().message.partitions, [0]);
        assert_eq!(again.unwrap().unwrap().message.partitions, [0]);
        let window = NodeConfig::default().store().recovery_window;
        assert!(between >= window / 2 && between < window, "{between:?}");
        assert!(more.is_err(), "asked a third time");
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_fresh_node_sends_no_reannounce_ask_beside_its_new_incarnation() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let topic = admin.topic(&node::REANNOUNCE_ASK);
        let mut asks = admin.subscribe(&topic, Delivery::Fanout).await.unwrap();

        let node = start_node(&bus).await;
        let window = NodeConfig::default().store().recovery_window;
        let asked = tokio::time::timeout(window, asks.next()).await;

        assert!(asked.is_err(), "asked beside node.started");
        node.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn partition_0_is_read_while_more_partitions_than_load_slots_wait_for_it() {
        let bus = InProcessBus::new();
        let admin = broker(&bus, ServiceKind::Admin, 1);
        let leases = Kv::open_leases(&admin, "dev_node_leases").await.unwrap();
        let squatter = squat_partition_0(&leases);
        let config = NodeConfig { partitions: 16, ..NodeConfig::default() };
        let node = spawn_config(&bus, 1, config).await;
        settled(&leases, 2, 16).await;
        let gate = broker(&bus, ServiceKind::Gate, 1);

        squatter.abort();
        leases.delete("lease.uid.0", None).await.unwrap();
        let fresh = login_begin_req::Intent::Fresh(true);
        let served = tokio::time::timeout(WAIT, async {
            for uid in [16, 1] {
                while try_begin(&gate, uid, fresh.clone()).await.is_err() {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
        });

        assert!(served.await.is_ok(), "partition 0 or 1 was never read");
        node.abort();
    }
}
