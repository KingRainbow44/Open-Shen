use std::collections::HashSet;
use std::pin::Pin;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use open_shen_common::proto::{PingReq, PingRsp};
use open_shen_transport::catalogue::{game, node, server};
use open_shen_transport::kv::{Kv, KvConfigError, KvError, LeaseEvent, Leases, StateKv, Tenure};
use open_shen_transport::multi::PartitionMap;
use open_shen_transport::proto::{
    ClaimHomeReq, ClaimHomeRsp, CommandServersReq, CommandServersRsp, CommitOutcome,
    DropHomeNotify, HeartbeatResult, HoldLoginsReq, HoldLoginsRsp, HomeClaimOutcome, KickOutcome,
    KickPlayerNotify, KickPlayerReq, KickPlayerRsp, ListCommandsReq, ListCommandsRsp,
    ListOnlineReq, ListOnlineRsp, ListServersReq, ListServersRsp, LocateHomeReq, LocateHomeRsp,
    LocatePlayersReq, LocatePlayersRsp, LoginAbortNotify, LoginBeginReq, LoginBeginRsp,
    LoginCommitReq, LoginCommitRsp, LoginOutcome, NicknameChangedNotify, NodeStartedNotify,
    OnlineCountReq, OnlineCountRsp, PlayerLocation, PlayerNickname, PlayerPresence, PlayerStatus,
    PlayerStatusNotify, ReannounceReq, ReannounceRsp, RegisterServerReq, RegisterServerRsp,
    RegisteredCommand as CommandRow, ReleaseHomeNotify, SdkBackNotify, ServerChange,
    ServerChangedNotify, ServerHeartbeatReq, ServerHeartbeatRsp, ServerInfo,
    ServerUnreachableNotify, UnregisterServerNotify, login_begin_req, online_count_rsp,
};
use open_shen_transport::{
    Broker, BrokerError, Context, Delivery, FailStatus, Identity, Incarnation, Incoming, Load,
    QueueGroup, Region, Request, Route, Scope, Sender, ServerId, ServerState, Service, ServiceKind,
    Subscription,
};
use open_shen_types::{CloseReason, Retcode, Uid};
use tokio::sync::mpsc::{self, UnboundedReceiver};
use tokio::task::JoinSet;
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;
use tracing::{Instrument, debug, error, info, warn};

use crate::config::NodeConfig;
use crate::metrics;
use crate::store::epoch::{HomeEpoch, LoginEpoch};
use crate::store::homes::HomeClaim;
use crate::store::kv::{NodeKv, Seed};
use crate::store::online::{
    CommitRefusal, LoginGrant, LoginIntent, LoginRefusal, PlayerState, ReportedState, StatusUpdate,
};
use crate::store::registry::{CommandListing, CommandMatch, HeartbeatOutcome, ServerRecord};
use crate::store::{AnnouncedHome, AnnouncedPlayer, DownReason, Mode, NodeStore, StoreChange};

const EXPIRE_INTERVAL: Duration = Duration::from_secs(1);
const STALL: Duration = Duration::from_secs(3);
const RELOAD_PAUSE: Duration = Duration::from_secs(1);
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

/// Serves `node.*` until `shutdown`, or stands by while another node does.
///
/// Fails once the broker closes, and refuses a second node where none can stand by.
pub async fn run(
    config: NodeConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), NodeError> {
    let placement = place(&broker).await?;

    run_placed(config, broker, placement, shutdown).await
}

/// Where node keeps its state: alone in this process, or in the region's bucket with a standby.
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
            info!("the broker has no shared store, so node runs alone with its state in memory");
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

    let (kv, leases) = match placement {
        Placement::Alone(kv) => {
            refuse_another_node(&broker, region.as_str(), config.another_node_timeout()).await?;
            (kv, Leases::local(PartitionMap::ALL_IN_ONE))
        }
        Placement::Shared { kv, leases } => {
            let identity = broker.identity();
            let owner = format!("{}-{}", identity.id.get(), identity.incarnation.get());
            let map = PartitionMap::ALL_IN_ONE;
            let runner = Leases::shared(leases, kv.clone(), "node", &owner, map)?;
            (kv, runner)
        }
    };

    #[cfg(feature = "plugins")]
    let plugins =
        open_shen_plugin_host::PluginHost::start(&config.plugins, &broker, crate::plugin::RAISED)
            .await?;
    #[cfg(not(feature = "plugins"))]
    if !config.plugins.enabled.is_empty() {
        warn!("[plugins] enabled lists plugins, but this build has no plugin support");
    }
    let standby = Standby {
        incarnation: broker.identity().incarnation,
        config,
        broker,
        kv,
        region,
        #[cfg(feature = "plugins")]
        presence: crate::plugin::Presence::new(plugins),
    };

    let (events, mut leased) = mpsc::unbounded_channel();
    let release = CancellationToken::new();
    let terms = async {
        let served = standby.run(&mut leased, shutdown).await;
        // Released on the way out, so the standby takes over without waiting out the ttl.
        release.cancel();
        served
    };
    // Boxed, or proving the spawned node `Send` overflows rustc's recursion limit.
    let leasing: Pin<Box<dyn Future<Output = ()> + Send>> =
        Box::pin(leases.run(events, release.clone()));
    let (served, ()) = tokio::join!(terms, leasing);

    served
}

/// Node between terms: what it keeps while another instance holds the lease.
struct Standby {
    /// What servers are told the node is when it starts from an empty bucket.
    incarnation: Incarnation,
    config: NodeConfig,
    broker: Broker,
    kv: StateKv,
    region: Region,
    #[cfg(feature = "plugins")]
    presence: crate::plugin::Presence,
}

/// Why a term of serving ended.
enum Ended {
    Shutdown,
    /// The lease moved to another node, so this one stands by.
    Lost,
    /// A write failed, so the store is read back before serving again.
    Reload,
}

impl Standby {
    async fn run(
        mut self,
        leased: &mut UnboundedReceiver<LeaseEvent>,
        shutdown: CancellationToken,
    ) -> Result<(), NodeError> {
        loop {
            let tenure = tokio::select! {
                () = shutdown.cancelled() => return Ok(()),
                event = leased.recv() => match event {
                    Some(LeaseEvent::Won { tenure, .. }) => tenure,
                    Some(LeaseEvent::Lost { .. }) => continue,
                    None => return Ok(()),
                },
            };

            loop {
                match self.serve_term(&tenure, leased, &shutdown).await? {
                    Ended::Shutdown => return Ok(()),
                    Ended::Lost => break,
                    Ended::Reload => {}
                }
            }

            info!("node for {} standing by", self.region.as_str());
        }
    }

    async fn serve_term(
        &mut self,
        tenure: &Tenure,
        leased: &mut UnboundedReceiver<LeaseEvent>,
        shutdown: &CancellationToken,
    ) -> Result<Ended, NodeError> {
        let seed = Seed {
            region: self.region.clone(),
            incarnation: self.incarnation,
            config: self.config.store(),
            epoch_base: wall_micros(SystemTime::now())?,
        };
        let loaded = NodeKv::load(self.kv.clone(), tenure.clone(), seed, Instant::now()).await;
        let (store, state) = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                warn!("node state not read, trying again: {error}");
                return Ok(pause(leased, shutdown).await);
            }
        };

        let mut subjects = Subjects::serve(&self.broker).await?;
        let mut node = Node {
            broker: self.broker.clone(),
            store,
            state,
            broken: None,
            probe_timeout: self.config.probe_timeout(),
            probe_attempts: self.config.probe_attempts,
            probes: JoinSet::new(),
            probing: HashSet::new(),
            #[cfg(feature = "plugins")]
            presence: std::mem::take(&mut self.presence),
        };

        node.announce_start().await?;
        let ended = node.serve(&mut subjects, leased, shutdown).await;
        // A bucket lost under this process must still look like a new node, or nobody re-announces.
        self.incarnation = Incarnation::random();
        #[cfg(feature = "plugins")]
        {
            self.presence = node.presence;
        }

        ended
    }
}

/// Waits before the store is read again, unless the lease goes or node stops first.
async fn pause(leased: &mut UnboundedReceiver<LeaseEvent>, shutdown: &CancellationToken) -> Ended {
    tokio::select! {
        () = shutdown.cancelled() => Ended::Shutdown,
        () = tokio::time::sleep(RELOAD_PAUSE) => Ended::Reload,
        event = leased.recv() => match event {
            Some(LeaseEvent::Won { .. }) => Ended::Reload,
            Some(LeaseEvent::Lost { .. }) | None => Ended::Lost,
        },
    }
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

type ProbeKey = (ServiceKind, ServerId, Incarnation);

/// A finished liveness probe, with the context of the report that started it.
struct Probed {
    key: ProbeKey,
    failed: bool,
    context: Context,
}

struct Node {
    broker: Broker,
    store: NodeStore,
    state: NodeKv,
    /// A failed write, which ends the term once the message that made it is answered.
    broken: Option<KvError>,
    probe_timeout: Duration,
    probe_attempts: u32,
    probes: JoinSet<Probed>,
    probing: HashSet<ProbeKey>,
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
    async fn serve(broker: &Broker) -> Result<Self, BrokerError> {
        let group = || Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        Ok(Self {
            register: broker
                .serve(&broker.route(&node::SERVER_REGISTER), group())
                .await?,
            heartbeat: broker
                .serve(&broker.route(&node::SERVER_HEARTBEAT), group())
                .await?,
            unregister: broker
                .subscribe(&broker.topic(&node::SERVER_UNREGISTER), group())
                .await?,
            list: broker
                .serve(&broker.route(&node::SERVER_LIST), group())
                .await?,
            unreachable: broker
                .subscribe(&broker.topic(&node::SERVER_UNREACHABLE), group())
                .await?,
            login_begin: broker
                .serve(&broker.route(&node::LOGIN_BEGIN), group())
                .await?,
            login_commit: broker
                .serve(&broker.route(&node::LOGIN_COMMIT), group())
                .await?,
            login_abort: broker
                .subscribe(&broker.topic(&node::LOGIN_ABORT), group())
                .await?,
            player_status: broker
                .subscribe(&broker.topic(&node::PLAYER_STATUS), group())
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
                .subscribe(&broker.topic(&node::PLAYER_NICKNAME), group())
                .await?,
            online: broker
                .serve(&broker.route(&node::PLAYER_ONLINE), group())
                .await?,
            home_claim: broker
                .serve(&broker.route(&node::HOME_CLAIM), group())
                .await?,
            home_release: broker
                .subscribe(&broker.topic(&node::HOME_RELEASE), group())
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

impl Node {
    async fn announce_start(&self) -> Result<(), BrokerError> {
        let notify = NodeStartedNotify {
            node_incarnation: self.store.incarnation().get(),
            ..NodeStartedNotify::default()
        };
        let topic = self.broker.topic(&node::STARTED);
        self.broker
            .publish(&topic, &notify, &Context::default())
            .await?;
        let region = self.store.region().as_str();
        match self.store.mode() {
            Mode::Recovering { .. } => info!("node for {region} recovering for its window"),
            Mode::Serving => info!("node for {region} serving from its stored state"),
        }
        metrics::gauges(&self.store);
        Ok(())
    }

    /// One message at a time, so every store decision is atomic.
    async fn serve(
        &mut self,
        subjects: &mut Subjects,
        leased: &mut UnboundedReceiver<LeaseEvent>,
        shutdown: &CancellationToken,
    ) -> Result<Ended, NodeError> {
        let mut ticker = tokio::time::interval(EXPIRE_INTERVAL);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut ticked = Instant::now();
        loop {
            let moved_players = tokio::select! {
                () = shutdown.cancelled() => return Ok(Ended::Shutdown),
                event = leased.recv() => match event {
                    Some(LeaseEvent::Lost { .. }) | None => {
                        warn!("node lost its lease, standing by");
                        return Ok(Ended::Lost);
                    }
                    Some(LeaseEvent::Won { .. }) => false,
                },
                _ = ticker.tick() => {
                    self.on_tick(&mut ticked).await;
                    true
                }
                Some(probe) = self.probes.join_next(), if !self.probes.is_empty() => {
                    self.on_probe(probe).await;
                    true
                }
                request = subjects.register.next() => {
                    traced(request, |r| self.on_register(r)).await?;
                    true
                }
                request = subjects.heartbeat.next() => {
                    traced(request, |r| self.on_heartbeat(r)).await?;
                    true
                }
                notify = subjects.unregister.next() => {
                    traced(notify, |n| self.on_unregister(n)).await?;
                    true
                }
                request = subjects.list.next() => {
                    traced(request, |r| self.on_list(r)).await?;
                    false
                }
                notify = subjects.unreachable.next() => {
                    traced(notify, |n| self.on_unreachable(n)).await?;
                    true
                }
                request = subjects.login_begin.next() => {
                    traced(request, |r| self.on_login_begin(r)).await?;
                    true
                }
                request = subjects.login_commit.next() => {
                    traced(request, |r| self.on_login_commit(r)).await?;
                    true
                }
                notify = subjects.login_abort.next() => {
                    traced(notify, |n| self.on_login_abort(n)).await?;
                    true
                }
                notify = subjects.player_status.next() => {
                    traced(notify, |n| self.on_player_status(n)).await?;
                    true
                }
                request = subjects.reannounce.next() => {
                    traced(request, |r| self.on_reannounce(r)).await?;
                    true
                }
                request = subjects.locate.next() => {
                    traced(request, |r| self.on_locate(r)).await?;
                    false
                }
                request = subjects.kick.next() => {
                    traced(request, |r| self.on_kick(r)).await?;
                    true
                }
                request = subjects.count.next() => {
                    traced(request, |r| self.on_count(r)).await?;
                    false
                }
                request = subjects.hold.next() => {
                    traced(request, |r| self.on_hold(r)).await?;
                    false
                }
                notify = subjects.nickname.next() => {
                    traced(notify, |n| self.on_nickname(n)).await?;
                    false
                }
                request = subjects.online.next() => {
                    traced(request, |r| self.on_list_online(r)).await?;
                    false
                }
                request = subjects.home_claim.next() => {
                    traced(request, |r| self.on_home_claim(r)).await?;
                    false
                }
                notify = subjects.home_release.next() => {
                    traced(notify, |n| self.on_home_release(n)).await?;
                    false
                }
                request = subjects.home_locate.next() => {
                    traced(request, |r| self.on_home_locate(r)).await?;
                    false
                }
                request = subjects.commands_list.next() => {
                    traced(request, |r| self.on_commands_list(r)).await?;
                    false
                }
                request = subjects.command_servers.next() => {
                    traced(request, |r| self.on_command_servers(r)).await?;
                    false
                }
            };
            if moved_players {
                self.players_moved();
            }

            match self.broken.take() {
                Some(KvError::Fenced) => return Ok(Ended::Lost),
                Some(_) => return Ok(Ended::Reload),
                None => {}
            }
        }
    }

    /// Writes the store's changes before anything answers them; false once a write failed.
    async fn persist(&mut self) -> bool {
        if self.broken.is_some() {
            return false;
        }

        let flushed = self.state.flush(&mut self.store, Instant::now()).await;
        if let Err(error) = flushed {
            warn!("node state not saved, reading it back: {error}");
            self.broken = Some(error);
            return false;
        }

        true
    }

    #[cfg(feature = "plugins")]
    fn players_moved(&mut self) {
        self.presence.sync(self.store.online_games());
    }

    #[cfg(not(feature = "plugins"))]
    fn players_moved(&mut self) {}

    /// Expires silent servers, forgiving a stall of the node itself.
    async fn on_tick(&mut self, ticked: &mut Instant) {
        let now = Instant::now();
        let gap = now.saturating_duration_since(*ticked);
        *ticked = now;
        // In the all-in-one every heartbeat stalls with node, so the gap isn't silence.
        if gap > STALL {
            self.store.forgive_stall(gap - EXPIRE_INTERVAL, now);
        }

        let changes = self.store.expire(now);
        if !self.persist().await {
            return;
        }

        self.publish_changes(changes, &Context::default()).await;
        // Once a second, not per message: the gauges walk every entry.
        metrics::gauges(&self.store);
    }

    async fn on_register(&mut self, request: Request<RegisterServerReq, RegisterServerRsp>) {
        let (message, sender, context, responder) = request.into_parts();
        let identity = identity(&sender);
        let changes = self.store.register(
            identity,
            message.endpoints,
            message.commands,
            Instant::now(),
        );
        if !self.persist().await {
            answer(responder.fail(FailStatus::Unavailable, UNSAVED).await);
            return;
        }

        // Before the reply, so a watcher subscribed after it never sees this up.
        self.publish_changes(changes, &context).await;

        let server_ttl = self.store.config.server_ttl.as_millis();
        let reply = RegisterServerRsp {
            retcode: Retcode::SUCC.0,
            node_incarnation: self.store.incarnation().get(),
            server_ttl_ms: u64::try_from(server_ttl).unwrap_or(u64::MAX),
            ..RegisterServerRsp::default()
        };

        answer(responder.reply(&reply).await);
    }

    async fn on_heartbeat(&mut self, request: Request<ServerHeartbeatReq, ServerHeartbeatRsp>) {
        let message = &request.message;
        let load = Load { current: message.load, max: message.max_load };
        let state = ServerState::from_status(message.status);
        let outcome = self
            .store
            .heartbeat(&request.sender, load, state, Instant::now());
        if !self.persist().await {
            answer(request.fail(FailStatus::Unavailable, UNSAVED).await);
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

        answer(request.reply(&reply).await);
    }

    async fn on_unregister(&mut self, notify: Incoming<UnregisterServerNotify>) {
        let changes = self.store.unregister(&notify.sender);
        if self.persist().await {
            self.publish_changes(changes, &notify.context).await;
        }
    }

    async fn on_list(&mut self, request: Request<ListServersReq, ListServersRsp>) {
        let kind = match request.message.kind {
            0 => None,
            value => match u8::try_from(value).ok().and_then(ServiceKind::from_u8) {
                Some(kind) => Some(kind),
                None => {
                    let unknown = format!("unknown server kind {value}");
                    answer(request.fail(FailStatus::BadRequest, &unknown).await);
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

        answer(request.reply(&reply).await);
    }

    async fn on_unreachable(&mut self, notify: Incoming<ServerUnreachableNotify>) {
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

    async fn on_probe(&mut self, probe: Result<Probed, tokio::task::JoinError>) {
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
            if !self.persist().await {
                return;
            }

            let span = probed.context.span();
            self.publish_changes(changes, &probed.context)
                .instrument(span)
                .await;
        }
    }

    async fn on_login_begin(&mut self, request: Request<LoginBeginReq, LoginBeginRsp>) {
        if request.sender.kind != ServiceKind::Gate {
            answer(
                request
                    .fail(FailStatus::BadRequest, "only a gate begins logins")
                    .await,
            );
            return;
        }

        let message = &request.message;
        let Some(intent) = login_intent(message.intent.as_ref()) else {
            answer(
                request
                    .fail(FailStatus::BadRequest, "login intent is unset")
                    .await,
            );
            return;
        };

        let (gate, uid, session) = (request.sender.id, Uid(message.uid), message.session_id);
        let result = self
            .store
            .login_begin(gate, session, uid, intent, Instant::now());
        if !self.persist().await {
            answer(request.fail(FailStatus::Unavailable, UNSAVED).await);
            return;
        }

        let reply = begin_reply(result);

        metrics::login(reply.outcome);
        if reply.outcome == LoginOutcome::GRANTED {
            info!("login of {uid} granted on game {}", reply.game_server_id);
        }

        answer(request.reply(&reply).await);
    }

    async fn on_login_commit(&mut self, request: Request<LoginCommitReq, LoginCommitRsp>) {
        if request.sender.kind != ServiceKind::Game {
            answer(
                request
                    .fail(FailStatus::BadRequest, "only a game commits logins")
                    .await,
            );
            return;
        }

        let (game, uid) = (request.sender.id, Uid(request.message.uid));
        let result = match LoginEpoch::new(request.message.login_epoch) {
            Some(epoch) => self.store.login_commit(game, uid, epoch),
            None => Err(CommitRefusal::NotPending),
        };
        if !self.persist().await {
            answer(request.fail(FailStatus::Unavailable, UNSAVED).await);
            return;
        }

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

        answer(request.reply(&reply).await);
    }

    async fn on_login_abort(&mut self, notify: Incoming<LoginAbortNotify>) {
        if let Some(epoch) = LoginEpoch::new(notify.message.login_epoch) {
            self.store.login_abort(Uid(notify.message.uid), epoch);
            self.persist().await;
        }
    }

    async fn on_player_status(&mut self, notify: Incoming<PlayerStatusNotify>) {
        if !from_game(&notify.sender, "player status") {
            return;
        }
        let updates: Vec<StatusUpdate> = notify
            .message
            .players
            .iter()
            .filter_map(|status| {
                Some(StatusUpdate {
                    uid: Uid(status.uid),
                    state: reported_state(status.presence)?,
                    epoch: LoginEpoch::new(status.login_epoch)?,
                })
            })
            .collect();
        self.store.player_status(notify.sender.id, &updates);
        self.persist().await;
    }

    async fn on_reannounce(&mut self, request: Request<ReannounceReq, ReannounceRsp>) {
        let players: Vec<AnnouncedPlayer> = request
            .message
            .players
            .iter()
            .filter_map(announced_player)
            .collect();

        let homes: Vec<AnnouncedHome> = request
            .message
            .homes
            .iter()
            .filter_map(|home| {
                Some(AnnouncedHome {
                    owner: Uid(home.owner_uid),
                    epoch: HomeEpoch::new(home.home_epoch)?,
                })
            })
            .collect();

        let outcome = self.store.reannounce(&request.sender, &players, &homes);
        if !self.persist().await {
            answer(request.fail(FailStatus::Unavailable, UNSAVED).await);
            return;
        }

        self.evict_displaced(
            outcome.displaced_players,
            outcome.displaced_homes,
            &request.context,
        )
        .await;

        let uids = |uids: Vec<Uid>| uids.into_iter().map(|uid| uid.0).collect();
        let reply = ReannounceRsp {
            retcode: Retcode::SUCC.0,
            conflicting_uids: uids(outcome.conflicting_players),
            conflicting_homes: uids(outcome.conflicting_homes),
            ..ReannounceRsp::default()
        };

        answer(request.reply(&reply).await);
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
            if let Err(error) = self.send_kick(holder, uid, relogin, &context).await {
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

    async fn on_locate(&mut self, request: Request<LocatePlayersReq, LocatePlayersRsp>) {
        let players = request
            .message
            .uids
            .iter()
            .filter_map(|uid| self.player_location(Uid(*uid)))
            .collect();
        let reply = LocatePlayersRsp {
            retcode: Retcode::SUCC.0,
            players,
            ..LocatePlayersRsp::default()
        };
        answer(request.reply(&reply).await);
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

    async fn on_kick(&mut self, request: Request<KickPlayerReq, KickPlayerRsp>) {
        let (uid, reason) = (Uid(request.message.uid), request.message.reason);
        let mut outcome = KickOutcome::NOT_ONLINE;
        if let Some(game) = self.store.locate(uid).map(|entry| entry.game) {
            let context = request.context.with_uid(uid);
            if let Err(error) = self.send_kick(game, uid, reason, &context).await {
                warn!("kick of {uid} not sent to game {}: {error}", game.get());
                answer(request.fail(FailStatus::Internal, &error.to_string()).await);
                return;
            }

            outcome = KickOutcome::KICKED;
        }

        metrics::kick(outcome);

        let reply = KickPlayerRsp {
            retcode: Retcode::SUCC.0,
            outcome,
            ..KickPlayerRsp::default()
        };

        answer(request.reply(&reply).await);
    }

    async fn send_kick(
        &self,
        game: ServerId,
        uid: Uid,
        reason: u32,
        context: &Context,
    ) -> Result<(), BrokerError> {
        let topic = self.broker.topic_to(&game::PLAYER_KICK, game);
        let notify = KickPlayerNotify { uid: uid.0, reason, ..KickPlayerNotify::default() };
        self.broker.publish(&topic, &notify, context).await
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

    async fn on_count(&mut self, request: Request<OnlineCountReq, OnlineCountRsp>) {
        let count = self.store.online_count();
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
        let reply = OnlineCountRsp {
            retcode: Retcode::SUCC.0,
            total: count.total,
            games,
            ..OnlineCountRsp::default()
        };
        answer(request.reply(&reply).await);
    }

    async fn on_hold(&mut self, request: Request<HoldLoginsReq, HoldLoginsRsp>) {
        let hold = Duration::from_millis(u64::from(request.message.hold_ms));
        let held = self
            .store
            .hold(Uid(request.message.uid), hold, Instant::now());
        if !self.persist().await {
            answer(request.fail(FailStatus::Unavailable, UNSAVED).await);
            return;
        }

        let retcode = match held {
            Ok(()) => Retcode::SUCC,
            Err(_) => Retcode::ANOTHER_LOGIN,
        };

        let reply = HoldLoginsRsp { retcode: retcode.0, ..HoldLoginsRsp::default() };
        answer(request.reply(&reply).await);
    }

    async fn on_nickname(&mut self, notify: Incoming<NicknameChangedNotify>) {
        if !from_game(&notify.sender, "nickname") {
            return;
        }

        for player in &notify.message.players {
            let uid = Uid(player.uid);
            self.store
                .set_nickname(notify.sender.id, uid, &player.nickname);
        }

        self.persist().await;
    }

    async fn on_list_online(&mut self, request: Request<ListOnlineReq, ListOnlineRsp>) {
        let online = self.store.list_online(&request.message.prefix);
        let players = online
            .into_iter()
            .map(|(uid, nickname)| PlayerNickname {
                uid: uid.0,
                nickname: nickname.to_owned(),
                ..PlayerNickname::default()
            })
            .collect();

        let reply = ListOnlineRsp {
            retcode: Retcode::SUCC.0,
            players,
            ..ListOnlineRsp::default()
        };
        answer(request.reply(&reply).await);
    }

    async fn on_home_claim(&mut self, request: Request<ClaimHomeReq, ClaimHomeRsp>) {
        if request.sender.kind != ServiceKind::Game {
            answer(
                request
                    .fail(FailStatus::BadRequest, "only a game claims homes")
                    .await,
            );
            return;
        }

        let game = request.sender.id;
        let claim = self.store.home_claim(game, Uid(request.message.owner_uid));
        if !self.persist().await {
            answer(request.fail(FailStatus::Unavailable, UNSAVED).await);
            return;
        }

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

        answer(request.reply(&reply).await);
    }

    async fn on_home_release(&mut self, notify: Incoming<ReleaseHomeNotify>) {
        if !from_game(&notify.sender, "home release") {
            return;
        }

        if let Some(epoch) = HomeEpoch::new(notify.message.home_epoch) {
            let owner = Uid(notify.message.owner_uid);
            self.store.home_release(notify.sender.id, owner, epoch);
            self.persist().await;
        }
    }

    async fn on_home_locate(&mut self, request: Request<LocateHomeReq, LocateHomeRsp>) {
        let host = self.store.home_locate(Uid(request.message.owner_uid));
        let reply = LocateHomeRsp {
            retcode: Retcode::SUCC.0,
            hosted: host.is_some(),
            game_id: host.map_or(0, ServerId::get),
            ..LocateHomeRsp::default()
        };
        answer(request.reply(&reply).await);
    }

    async fn on_commands_list(&mut self, request: Request<ListCommandsReq, ListCommandsRsp>) {
        let listing = match request.message.stock {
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
        answer(request.reply(&reply).await);
    }

    async fn on_command_servers(&mut self, request: Request<CommandServersReq, CommandServersRsp>) {
        let matching = match request.message.names_only {
            true => CommandMatch::NameOnly,
            false => CommandMatch::NameOrAlias,
        };
        let servers = self.store.command_servers(&request.message.name, matching);
        let reply = CommandServersRsp {
            retcode: Retcode::SUCC.0,
            server_ids: servers.iter().map(|id| id.get()).collect(),
            ..CommandServersRsp::default()
        };
        answer(request.reply(&reply).await);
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
async fn traced<T: Delivered, F: Future<Output = ()>>(
    next: Option<T>,
    handle: impl FnOnce(T) -> F,
) -> Result<(), NodeError> {
    let message = or_closed(next)?;
    let span = message.context().span();
    handle(message).instrument(span).await;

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
        NodeStartedNotify, RegisterServerReq, ServerChange, ServerUnreachableNotify,
        login_begin_req,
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
}
