//! Multi: the region's mail, social, offline, calendar and match services, partitioned by uid.

mod activity;
mod blueprint;
mod config;
mod delivery;
mod gcg;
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

use std::num::NonZeroU16;

use open_shen_resources::{Area, LoadError, ResourcePack};
use open_shen_transport::catalogue::sdk;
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
use crate::limits::Limits;
pub use crate::limits::MissingConst;
use crate::plugin::Plugins;
pub use crate::service::MultiService;
use crate::status::Offline;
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
}

/// Serves until `shutdown`, a newer multi takes this id, or a service task ends. Refuses a twin.
pub async fn run(
    config: MultiConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), MultiError> {
    if config.services.is_empty() {
        return Err(MultiError::NoServices);
    }
    #[cfg(feature = "plugins")]
    open_shen_resources::install_plugin_overlays(open_shen_plugin_host::overlays(&config.plugins));

    let count = NonZeroU16::new(config.partitions).expect("multi config validated at startup");
    let map = PartitionMap::new(count);
    service::partition::check_count(&broker, map).await?;

    let served = service::partition::served(&config.serve, map);
    let assignments = service::assignments(&config.services, &served);
    warn_skipped(&config.services, &assignments);
    if assignments.is_empty() {
        return Err(MultiError::NoServices);
    }

    service::ensure_alone(&broker, &assignments).await?;
    let limits = read_limits(&config).await?;

    let stop = shutdown.child_token();
    let ping = broker.serve_ping(stop.clone()).await?;
    let served = serve(&broker, &config, &limits, map, &served, &assignments, &stop).await;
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

/// Registers with node only once every subject is served.
///
/// Drops them after unregistering.
async fn serve(
    broker: &Broker,
    config: &MultiConfig,
    limits: &Limits,
    map: PartitionMap,
    served: &[Partition],
    assignments: &[(MultiService, Partition)],
    stop: &CancellationToken,
) -> Result<(), MultiError> {
    let mut tasks = JoinSet::new();
    start_services(broker, config, limits, assignments, stop, &mut tasks).await?;

    let endpoints = vec![services_endpoint(assignments), map.endpoint(served)];
    info!(
        "multi serving {} on partitions {served:?} of {}",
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

    followed
}

/// Starts every assigned service.
///
/// Each is subscribed before the next starts.
async fn start_services(
    broker: &Broker,
    config: &MultiConfig,
    limits: &Limits,
    assignments: &[(MultiService, Partition)],
    stop: &CancellationToken,
    tasks: &mut JoinSet<(MultiService, Partition)>,
) -> Result<(), MultiError> {
    for &(service, partition) in assignments {
        service::serve_alive(broker, service, partition, tasks).await?;
    }

    let clock = follow_region_clock(broker, stop).await?;
    let plugins = Plugins::start(&config.plugins, broker).await?;

    let mail = served_by(assignments, MultiService::Mail);
    mail::start(broker, config, limits.mail, &clock, &plugins, &mail, tasks).await?;

    let social = served_by(assignments, MultiService::Social);
    social::start(
        broker,
        config,
        limits.social,
        &clock,
        &plugins,
        &social,
        tasks,
    )
    .await?;

    let offline = served_by(assignments, MultiService::Offline);
    delivery::offline::start(broker, config, &offline, tasks).await?;

    if assignments.contains(&(MultiService::Activity, PartitionMap::REGION)) {
        let banners = limits.banners.clone();
        let pack = limits.pack_calendar.clone();
        activity::start(broker, config, banners, pack, tasks).await?;
    }
    if assignments.contains(&(MultiService::Blueprint, PartitionMap::REGION)) {
        blueprint::start(broker, config, &clock, tasks).await?;
    }

    let gcg = served_by(assignments, MultiService::Gcg);
    let gcg_offline = if gcg.is_empty() {
        None
    } else {
        Some(gcg::start(broker, config, &clock, &gcg, tasks).await?)
    };

    let matching = if assignments.contains(&(MultiService::Match, PartitionMap::REGION)) {
        let players = limits.match_sizes.clone();
        Some(matching::start(broker, config, players, &clock, plugins, tasks).await?)
    } else {
        None
    };
    start_players_actors(broker, config, assignments, gcg_offline, matching, tasks).await?;

    Ok(())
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
fn services_endpoint(assignments: &[(MultiService, Partition)]) -> Endpoint {
    let mut labels: Vec<&str> = Vec::new();
    for &(service, _) in assignments {
        if !labels.contains(&service.label()) {
            labels.push(service.label());
        }
    }

    Endpoint {
        name: SERVICES_ENDPOINT.into(),
        address: labels.join(","),
        ..Endpoint::default()
    }
}

/// The directory, the pools and the duel rooms, fed by one subscription to node's offline players.
async fn start_players_actors(
    broker: &Broker,
    config: &MultiConfig,
    assignments: &[(MultiService, Partition)],
    gcg_offline: Option<mpsc::Sender<Vec<Offline>>>,
    matching: Option<mpsc::Sender<Vec<Offline>>>,
    tasks: &mut JoinSet<(MultiService, Partition)>,
) -> Result<(), BrokerError> {
    let mut sinks = Vec::new();
    let mut first = None;
    if let Some(gcg) = gcg_offline {
        sinks.push(gcg);
        first = Some(MultiService::Gcg);
    }
    if assignments.contains(&(MultiService::Mp, PartitionMap::REGION)) {
        sinks.push(mp::start(broker, config, tasks).await?);
        first = first.or(Some(MultiService::Mp));
    }
    if let Some(matching) = matching {
        sinks.push(matching);
        first = first.or(Some(MultiService::Match));
    }

    match first {
        Some(service) => status::follow_offline(broker, service, sinks, tasks).await,
        None => Ok(()),
    }
}

fn served_by(assignments: &[(MultiService, Partition)], service: MultiService) -> Vec<Partition> {
    assignments
        .iter()
        .filter(|&&(running, _)| running == service)
        .map(|&(_, partition)| partition)
        .collect()
}

fn warn_skipped(services: &[MultiService], assignments: &[(MultiService, Partition)]) {
    for &service in services {
        if !assignments.iter().any(|&(running, _)| running == service) {
            warn!(
                "{} is region-wide and runs only where partition 0 is served; skipped",
                service.label()
            );
        }
    }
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
    use open_shen_transport::catalogue::{game, multi, node};
    use open_shen_transport::proto::{
        AddMatchUnitReq, GetMpStatusReq, MatchKindBin, MatchPlayerInfo, MatchRemoveReason,
        MpListingBin, MpSettingKind, PlayerPresence, PlayerStatus, PlayerStatusNotify,
        UpdateMpStatusNotify, match_result_notify,
    };
    use open_shen_transport::{Context, Delivery, InProcessBus, ServerId, ServiceKind};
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
        let both = [
            (MultiService::Mp, PartitionMap::REGION),
            (MultiService::Match, PartitionMap::REGION),
        ];
        let players = MatchSizes::default();
        let clock = ClockOffset::default();
        let plugins = Plugins::default();
        let matching =
            matching::start(&multi_broker, &config, players, &clock, plugins, &mut tasks);
        let matching = matching.await.unwrap();
        start_players_actors(
            &multi_broker,
            &config,
            &both,
            None,
            Some(matching),
            &mut tasks,
        )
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
}
