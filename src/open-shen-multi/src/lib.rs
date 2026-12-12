//! Multi: the region's mail, social, offline, calendar and match services, partitioned by uid.

mod activity;
mod blueprint;
mod config;
mod delivery;
mod gcg;
mod lease;
mod limits;
mod mail;
mod matching;
mod metrics;
mod mp;
mod plugin;
pub mod proto;
mod service;
mod social;
mod status;
mod store;

use open_shen_resources::{Area, LoadError, ResourcePack};
use open_shen_transport::catalogue::sdk;
use open_shen_transport::kv::KvConfigError;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::Endpoint;
use open_shen_transport::{
    Broker, BrokerError, ClockOffset, Delivery, LoadReport, Presence, PresenceEvent, Scope,
    follow_clock,
};
use tokio::sync::{mpsc, watch};
use tokio::task::{JoinError, JoinSet};
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

pub use crate::config::{
    BlacklistCap, GcgConfig, MailConfig, MatchConfig, MultiConfig, OperationTimers, SocialConfig,
    load_config,
};
pub use crate::delivery::push::{Pushed, Pusher};
pub use crate::lease::FenceError;
use crate::lease::{Follower, Mode, Owned, PartitionHooks, Serving, Tasks};
use crate::limits::Limits;
pub use crate::limits::MissingConst;
use crate::plugin::Plugins;
pub use crate::service::MultiService;
use crate::status::OfflineSinks;
pub use crate::store::blobs::{BlobKind, BlobStore, StoreError, Versioned};
pub use crate::store::slots::{Slot, SlotGuard, Slots};

/// Node stores it verbatim, as `"mail,social"`.
const SERVICES_ENDPOINT: &str = "services";

#[derive(Debug, thiserror::Error)]
pub enum MultiError {
    #[error("no services enabled in [multi]")]
    NoServices,
    #[error("another multi already serves {0:?} partition {1:?} in this region")]
    AnotherInstance(MultiService, Partition),
    #[error("region runs {region} partitions, this multi is configured for {configured}")]
    PartitionCountMismatch { region: u16, configured: u16 },
    #[error("node answered the server list with retcode {0}")]
    ServerList(i32),
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("another multi registered with this id")]
    Superseded,
    #[error("{0:?} partition {1:?} stopped answering its alive subject")]
    ServiceStopped(MultiService, Partition),
    #[error("service task: {0}")]
    Task(#[from] JoinError),
    #[error("resources: {0}")]
    Resources(#[from] LoadError),
    #[error("resources: {0}")]
    Limits(#[from] MissingConst),
    #[error("leases: {0}")]
    Leases(#[from] KvConfigError),
}

/// Serves until `shutdown`, a newer multi takes this id, or a service task ends.
///
/// On NATS its partitions move between the region's multis by lease; elsewhere it refuses a twin.
pub async fn run(
    config: MultiConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), MultiError> {
    let Scope::Region(region) = broker.scope().clone() else {
        unreachable!("the bootstrap gives multi its region's scope");
    };
    let mode = Mode::open(&broker, &region).await?;

    run_with(config, broker, mode, shutdown).await
}

async fn run_with(
    config: MultiConfig,
    broker: Broker,
    mode: Mode,
    shutdown: CancellationToken,
) -> Result<(), MultiError> {
    if config.services.is_empty() {
        return Err(MultiError::NoServices);
    }
    #[cfg(feature = "plugins")]
    open_shen_resources::install_plugin_overlays(open_shen_plugin_host::overlays(&config.plugins));

    let map = config.partition_map();
    service::partition::check_count(&broker, map).await?;

    let services = runnable(&config.services, &config.serve);
    if services.is_empty() {
        return Err(MultiError::NoServices);
    }
    if matches!(mode, Mode::Static) {
        let served = service::partition::served(&config.serve, map);
        service::ensure_alone(&broker, &service::assignments(&services, &served)).await?;
    }
    let limits = read_limits(&config).await?;

    let stop = shutdown.child_token();
    let ping = broker.serve_ping(stop.clone()).await?;
    let served = serve(&broker, &config, &limits, &services, &mode, &stop).await;
    stop.cancel();
    if let Err(error) = ping.await {
        error!("multi ping task failed: {error}");
    }

    served
}

/// The item and dungeon areas for the caps, the gacha banner ids, the activity area's schedules.
async fn read_limits(config: &MultiConfig) -> Result<Limits, MultiError> {
    let resources = config.resources.clone();
    let areas = [Area::Item, Area::Dungeon, Area::Gacha, Area::Activity];
    let load = tokio::task::spawn_blocking(move || ResourcePack::load(&resources, &areas));
    let pack = load.await??;
    let limits = Limits::read(&pack.item().const_values, pack.dungeon(), &config.social)?;
    let banners = pack.gacha().banners.iter().map(|row| row.id).collect();

    let (pack_calendar, rejects) = activity::pack_entries(pack.activity());
    for reject in rejects {
        warn!("pack calendar entry dropped: {reject}");
    }

    Ok(Limits { banners, pack_calendar, ..limits })
}

/// Registers with node once every static partition is served; leased ones follow as won.
///
/// Stops serving, then releases its leases, so the next owner never overlaps it.
async fn serve(
    broker: &Broker,
    config: &MultiConfig,
    limits: &Limits,
    services: &[MultiService],
    mode: &Mode,
    stop: &CancellationToken,
) -> Result<(), MultiError> {
    let map = config.partition_map();
    let owned = Owned::new(map);
    let (mut tasks, mut runners) = (Tasks::new(), JoinSet::new());
    let hooks = start_services(broker, config, limits, services, &owned, stop, &mut tasks).await?;
    let owner = format!("multi-{}", broker.identity().id.get());
    let leasing = Leasing { owner: &owner, mode, stop };
    for (service, hooks) in hooks {
        let follower = Follower::new(broker, service, &owned, hooks);
        leasing
            .follow(config, follower, &mut tasks, &mut runners)
            .await?;
    }

    let served = service::partition::served(&config.serve, map);
    let endpoints = vec![services_endpoint(services), map.endpoint(&served)];
    info!(
        "multi serving {} on {} partitions",
        endpoints[0].address,
        map.count()
    );

    let Scope::Region(region) = broker.scope().clone() else {
        unreachable!("the bootstrap gives multi its region's scope");
    };

    // Multi reports no load; the receiver keeps the default after the sender drops.
    let (_, load) = watch::channel(LoadReport::default());
    let (presence, events) = Presence::start(
        broker.clone(),
        region,
        endpoints,
        Vec::new(),
        load,
        config.heartbeat_interval,
    );
    let followed = follow_presence(events, &mut tasks, stop).await;
    presence.stop().await;

    stop.cancel();
    tasks.shutdown().await;
    while runners.join_next().await.is_some() {}

    followed
}

/// What every service's lease runner shares.
struct Leasing<'a> {
    owner: &'a str,
    mode: &'a Mode,
    stop: &'a CancellationToken,
}

impl Leasing<'_> {
    /// Starts the runner and its follower; a static one serves every partition before returning.
    async fn follow(
        &self,
        config: &MultiConfig,
        mut follower: Follower,
        tasks: &mut Tasks,
        runners: &mut JoinSet<()>,
    ) -> Result<(), MultiError> {
        let service = follower.service();
        let (map, pinned) = if service.is_region_wide() {
            let pinned = if config.serve.is_empty() {
                Vec::new()
            } else {
                vec![PartitionMap::REGION]
            };
            (PartitionMap::ALL_IN_ONE, pinned)
        } else {
            (config.partition_map(), config.serve.clone())
        };
        let leases = self.mode.leases(service, self.owner, map, &pinned)?;
        let (won, mut events) = mpsc::unbounded_channel();
        runners.spawn(leases.run(won, self.stop.clone()));

        if matches!(self.mode, Mode::Static) {
            let count = if pinned.is_empty() {
                usize::from(map.count())
            } else {
                pinned.len()
            };
            for _ in 0..count {
                let won = events
                    .recv()
                    .await
                    .expect("local leases win every partition at once");
                follower.apply(won).await?;
            }
        }
        tasks.spawn(follower.run(events));

        Ok(())
    }
}

/// Starts what each service runs process-wide, and returns what it runs per partition.
async fn start_services(
    broker: &Broker,
    config: &MultiConfig,
    limits: &Limits,
    services: &[MultiService],
    owned: &Owned,
    stop: &CancellationToken,
    tasks: &mut Tasks,
) -> Result<Vec<(MultiService, PartitionHooks)>, MultiError> {
    let clock = follow_region_clock(broker, stop).await?;
    let plugins = Plugins::start(&config.plugins, broker).await?;
    let sinks = OfflineSinks::default();
    let players = [MultiService::Gcg, MultiService::Mp, MultiService::Match];
    if let Some(&first) = services.iter().find(|service| players.contains(service)) {
        status::follow_offline(broker, first, &sinks, tasks).await?;
    }

    let mut hooks = Vec::new();
    for &service in services {
        let started = match service {
            MultiService::Mail => {
                let caps = limits.mail;
                mail::start(broker, config, caps, &clock, &plugins, owned, tasks).await?
            }
            MultiService::Social => {
                let social = limits.social;
                social::start(broker, config, social, &clock, &plugins, owned, tasks)
            }
            MultiService::Offline => delivery::offline::start(broker, config),
            MultiService::Activity => activity_hooks(broker, config, limits, owned),
            MultiService::Blueprint => blueprint_hooks(broker, config, &clock, owned),
            MultiService::Mp => mp_hooks(broker, config, &sinks),
            MultiService::Match => match_hooks(broker, config, limits, &clock, &plugins, &sinks),
            MultiService::Gcg => gcg::start(broker, config, &clock, owned, &sinks).await?,
        };
        hooks.push((service, started));
    }

    Ok(hooks)
}

fn activity_hooks(
    broker: &Broker,
    config: &MultiConfig,
    limits: &Limits,
    owned: &Owned,
) -> PartitionHooks {
    let (broker, config, owned) = (broker.clone(), config.clone(), owned.clone());
    let (banners, pack) = (limits.banners.clone(), limits.pack_calendar.clone());
    let serve = move |_| -> Serving {
        let (broker, config, owned) = (broker.clone(), config.clone(), owned.clone());
        let (banners, pack) = (banners.clone(), pack.clone());
        Box::pin(async move {
            let mut tasks = Tasks::new();
            activity::start(&broker, &config, banners, pack, &owned, &mut tasks).await?;
            Ok(tasks)
        })
    };

    PartitionHooks::new(serve, |_| {})
}

fn blueprint_hooks(
    broker: &Broker,
    config: &MultiConfig,
    clock: &ClockOffset,
    owned: &Owned,
) -> PartitionHooks {
    let (broker, config) = (broker.clone(), config.clone());
    let (clock, owned) = (clock.clone(), owned.clone());
    let serve = move |_| -> Serving {
        let (broker, config) = (broker.clone(), config.clone());
        let (clock, owned) = (clock.clone(), owned.clone());
        Box::pin(async move {
            let mut tasks = Tasks::new();
            blueprint::start(&broker, &config, &clock, &owned, &mut tasks).await?;
            Ok(tasks)
        })
    };

    PartitionHooks::new(serve, |_| {})
}

/// A fresh directory on every win: listings come back as the games publish them again.
fn mp_hooks(broker: &Broker, config: &MultiConfig, sinks: &OfflineSinks) -> PartitionHooks {
    let (broker, config, sinks) = (broker.clone(), config.clone(), sinks.clone());
    let forgetting = sinks.clone();
    let serve = move |partition| -> Serving {
        let (broker, config, sinks) = (broker.clone(), config.clone(), sinks.clone());
        Box::pin(async move {
            let mut tasks = Tasks::new();
            let offline = mp::start(&broker, &config, &mut tasks).await?;
            sinks.insert(MultiService::Mp, partition, offline);
            Ok(tasks)
        })
    };

    PartitionHooks::new(serve, move |partition| {
        forgetting.remove(MultiService::Mp, partition)
    })
}

/// Fresh pools on every win: units queued with the old owner are gone.
fn match_hooks(
    broker: &Broker,
    config: &MultiConfig,
    limits: &Limits,
    clock: &ClockOffset,
    plugins: &Plugins,
    sinks: &OfflineSinks,
) -> PartitionHooks {
    let (broker, config, sizes) = (broker.clone(), config.clone(), limits.match_sizes.clone());
    let (clock, plugins, sinks) = (clock.clone(), plugins.clone(), sinks.clone());
    let forgetting = sinks.clone();
    let serve = move |partition| -> Serving {
        let (broker, config, sizes) = (broker.clone(), config.clone(), sizes.clone());
        let (clock, plugins, sinks) = (clock.clone(), plugins.clone(), sinks.clone());
        Box::pin(async move {
            let mut tasks = Tasks::new();
            let offline = matching::start(&broker, &config, sizes, &clock, plugins, &mut tasks);
            sinks.insert(MultiService::Match, partition, offline.await?);
            Ok(tasks)
        })
    };

    PartitionHooks::new(serve, move |partition| {
        forgetting.remove(MultiService::Match, partition)
    })
}

/// The game's own clock offset, so the times multi stamps match what the client is told.
async fn follow_region_clock(
    broker: &Broker,
    stop: &CancellationToken,
) -> Result<ClockOffset, BrokerError> {
    let clock = ClockOffset::default();
    let changes = broker.topic(&sdk::SETTING_CHANGED);
    let changes = broker.subscribe(&changes, Delivery::Fanout).await?;
    let follow = follow_clock(broker.clone(), clock.clone(), changes, stop.clone());
    tokio::spawn(follow);

    Ok(clock)
}

/// `"mail,social"`: the services this process runs, in config order.
fn services_endpoint(services: &[MultiService]) -> Endpoint {
    let labels: Vec<&str> = services.iter().map(|service| service.label()).collect();

    Endpoint {
        name: SERVICES_ENDPOINT.into(),
        address: labels.join(","),
        ..Endpoint::default()
    }
}

/// `services` without the region-wide ones when `serve` pins partitions other than 0.
fn runnable(services: &[MultiService], serve: &[Partition]) -> Vec<MultiService> {
    let has_region = serve.is_empty() || serve.contains(&PartitionMap::REGION);
    let mut runnable = Vec::new();
    for &service in services {
        if service.is_region_wide() && !has_region {
            warn!(
                "{} is region-wide and runs only where partition 0 is served; skipped",
                service.label()
            );
            continue;
        }
        runnable.push(service);
    }

    runnable
}

/// Ends on `stop`, on `Superseded`, or with an error once any service task finishes.
async fn follow_presence(
    mut events: mpsc::Receiver<PresenceEvent>,
    tasks: &mut JoinSet<(MultiService, Partition)>,
    stop: &CancellationToken,
) -> Result<(), MultiError> {
    loop {
        let event = tokio::select! {
            () = stop.cancelled() => return Ok(()),
            Some(finished) = tasks.join_next() => {
                let (service, partition) = finished?;
                error!(
                    "{} partition {} stopped serving, shutting down",
                    service.label(),
                    partition.0
                );
                return Err(MultiError::ServiceStopped(service, partition));
            }
            event = events.recv() => event,
        };

        match event {
            Some(PresenceEvent::Registered { node }) => {
                info!("registered with node {}", node.get());
            }
            Some(PresenceEvent::NodeRestarted { node }) => {
                info!("node {} took us back", node.get());
            }
            Some(PresenceEvent::Superseded) => {
                error!("another multi registered with this id, shutting down");
                return Err(MultiError::Superseded);
            }
            None => {
                stop.cancelled().await;
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::ResourcesConfig;
    use open_shen_transport::catalogue::{game, multi, node};
    use open_shen_transport::kv::Kv;
    use open_shen_transport::proto::{
        AddMatchUnitReq, GetMpStatusReq, MatchKindBin, MatchPlayerInfo, MatchRemoveReason,
        MpListingBin, MpSettingKind, PlayerPresence, PlayerStatus, PlayerStatusNotify,
        UpdateMpStatusNotify, match_result_notify,
    };
    use open_shen_transport::proto::{GetMailsReq, ListServersRsp};
    use open_shen_transport::{
        Context, Delivery, FailStatus, InProcessBus, QueueGroup, ServerId, ServiceKind,
    };
    use open_shen_types::Retcode;

    use super::*;
    use crate::limits::MatchSizes;
    use crate::mail::fake::broker;

    #[tokio::test(start_paused = true)]
    async fn a_finished_alive_task_stops_the_run() {
        let (_registered, events) = mpsc::channel(1);
        let mut tasks = JoinSet::new();
        tasks.spawn(async { (MultiService::Mail, Partition(1)) });

        let stopped = follow_presence(events, &mut tasks, &CancellationToken::new()).await;
        assert!(
            matches!(
                stopped,
                Err(MultiError::ServiceStopped(MultiService::Mail, Partition(1)))
            ),
            "{stopped:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn node_offline_status_removes_queued_units_and_directory_listings() {
        let bus = InProcessBus::new();
        let mut tasks = JoinSet::new();
        let multi_broker = broker(&bus, ServiceKind::Multi, 1);
        let config = MultiConfig::default();
        let players = MatchSizes::default();
        let clock = ClockOffset::default();
        let plugins = Plugins::default();
        let matching =
            matching::start(&multi_broker, &config, players, &clock, plugins, &mut tasks);
        let sinks = OfflineSinks::default();
        sinks.insert(
            MultiService::Match,
            PartitionMap::REGION,
            matching.await.unwrap(),
        );
        let mp = mp::start(&multi_broker, &config, &mut tasks).await.unwrap();
        sinks.insert(MultiService::Mp, PartitionMap::REGION, mp);
        status::follow_offline(&multi_broker, MultiService::Mp, &sinks, &mut tasks)
            .await
            .unwrap();
        let game = broker(&bus, ServiceKind::Game, 4);
        let results = game.topic_to(&game::MATCH_RESULT, ServerId::new(4).unwrap());
        let mut results = game.subscribe(&results, Delivery::Fanout).await.unwrap();
        let listing = MpListingBin {
            uid: 1,
            setting: MpSettingKind::FREE,
            ..MpListingBin::default()
        };
        let update = UpdateMpStatusNotify {
            listing: Some(listing),
            ..UpdateMpStatusNotify::default()
        };
        let route = game.topic_part(&multi::MP_STATUS_UPDATE, 0);
        game.publish(&route, &update, &Context::default())
            .await
            .unwrap();
        let unit = AddMatchUnitReq {
            kind: MatchKindBin::DUNGEON,
            target_id: 5101,
            players: vec![MatchPlayerInfo { uid: 1, ..MatchPlayerInfo::default() }],
            ..AddMatchUnitReq::default()
        };
        let add = game.route_part(&multi::MATCH_UNIT_ADD, 0);
        game.request(&add, &unit, &Context::default())
            .await
            .unwrap();

        let offline = PlayerStatus {
            uid: 1,
            presence: PlayerPresence::OFFLINE,
            ..PlayerStatus::default()
        };
        let notify = PlayerStatusNotify {
            players: vec![offline],
            ..PlayerStatusNotify::default()
        };
        let status = game.topic(&node::PLAYER_STATUS);
        game.publish(&status, &notify, &Context::default())
            .await
            .unwrap();

        let removed = results.next().await.unwrap().message;
        let Some(match_result_notify::Event::Removed(removed)) = removed.event else {
            panic!("the unit should be removed");
        };
        assert_eq!(removed.reason, MatchRemoveReason::LOGOUT);
        let get = game.route_part(&multi::MP_STATUS_GET, 0);
        let request = GetMpStatusReq { uid: 1, ..GetMpStatusReq::default() };
        let got = game.request(&get, &request, &Context::default()).await;
        assert_eq!(Retcode(got.unwrap().retcode), Retcode::PLAYER_NOT_ONLINE);
    }

    /// Answers `server.list` with no multi, so any partition count passes.
    async fn empty_server_list(bus: &InProcessBus, tasks: &mut JoinSet<()>) {
        let node = broker(bus, ServiceKind::Node, 1);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let route = node.route(&node::SERVER_LIST);
        let mut list = node.serve(&route, group).await.unwrap();
        tasks.spawn(async move {
            while let Some(request) = list.next().await {
                request.reply(&ListServersRsp::default()).await.unwrap();
            }
        });
    }

    #[tokio::test(start_paused = true)]
    async fn a_multi_on_shared_leases_serves_a_partition_once_won_and_releases_it_on_shutdown() {
        const TTL: std::time::Duration = std::time::Duration::from_secs(6);
        let (bus, mut fakes, shutdown) = (
            InProcessBus::new(),
            JoinSet::new(),
            CancellationToken::new(),
        );
        empty_server_list(&bus, &mut fakes).await;
        let store = broker(&bus, ServiceKind::Multi, 99);
        let mode = Mode::shared_in_process(&store, TTL).await;
        let pack = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../crates/open-shen-resources/tests/fixtures/pack-minimal"
        );
        let config = MultiConfig {
            services: vec![MultiService::Mail],
            partitions: 2,
            resources: ResourcesConfig { path: pack.into() },
            ..MultiConfig::default()
        };
        let multi = broker(&bus, ServiceKind::Multi, 1);
        let running = tokio::spawn(run_with(config, multi, mode, shutdown.clone()));

        let game = broker(&bus, ServiceKind::Game, 4);
        let request = GetMailsReq { uid: 7, ..GetMailsReq::default() };
        let route = game.route_part(&multi::MAIL_LIST, 1);
        tokio::time::sleep(TTL).await;
        let waiting = game.request(&route, &request, &Context::default()).await;
        assert!(
            matches!(waiting, Err(BrokerError::NoResponders { .. })),
            "nothing served before the lease settles: {waiting:?}"
        );
        tokio::time::sleep(TTL * 2).await;
        let served = game.request(&route, &request, &Context::default()).await;
        assert!(
            matches!(
                served,
                Err(BrokerError::Remote { status: FailStatus::Unavailable, .. })
            ),
            "no dbgate, so the won partition answers unavailable: {served:?}"
        );

        shutdown.cancel();
        running.await.unwrap().unwrap();
        let leases = Kv::open(&store, "dev_multi_leases", Some(TTL))
            .await
            .unwrap();
        assert!(leases.scan("lease.mail.").await.unwrap().is_empty());
    }
}
