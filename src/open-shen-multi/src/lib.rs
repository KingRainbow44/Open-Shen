//! Multi: the region's mail, social, offline, calendar and match services, partitioned by uid.

mod blobs;
mod config;
mod partition;
mod push;
mod service;
mod slots;

use std::num::NonZeroU16;

use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::Endpoint;
use open_shen_transport::{Broker, BrokerError, LoadReport, Presence, PresenceEvent, Scope};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

pub use crate::blobs::{BlobKind, BlobStore, StoreError, Versioned};
pub use crate::config::{MultiConfig, load_config};
pub use crate::push::{Pushed, Pusher};
pub use crate::service::MultiService;
pub use crate::slots::{Slot, SlotGuard, Slots};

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
}

/// Serves until `shutdown` or a newer multi takes this id; refuses to start beside a twin.
pub async fn run(
    config: MultiConfig,
    broker: Broker,
    shutdown: CancellationToken,
) -> Result<(), MultiError> {
    if config.services.is_empty() {
        return Err(MultiError::NoServices);
    }

    let count = NonZeroU16::new(config.partitions).expect("multi config validated at startup");
    let map = PartitionMap::new(count);
    partition::check_count(&broker, map).await?;

    let served = partition::served(&config.serve, map);
    let assignments = service::assignments(&config.services, &served);
    warn_skipped(&config.services, &assignments);
    if assignments.is_empty() {
        return Err(MultiError::NoServices);
    }

    service::ensure_alone(&broker, &assignments).await?;

    let stop = shutdown.child_token();
    let ping = broker.serve_ping(stop.clone()).await?;
    let served = serve(&broker, &config, map, &served, &assignments, &stop).await;
    stop.cancel();
    if let Err(error) = ping.await {
        error!("multi ping task failed: {error}");
    }

    served
}

/// Registers with node only once every `alive` subject is served; drops them after unregistering.
async fn serve(
    broker: &Broker,
    config: &MultiConfig,
    map: PartitionMap,
    served: &[Partition],
    assignments: &[(MultiService, Partition)],
    stop: &CancellationToken,
) -> Result<(), MultiError> {
    let mut tasks = JoinSet::new();
    for &(service, partition) in assignments {
        service::serve_alive(broker, service, partition, &mut tasks).await?;
    }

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
    let followed = follow_presence(events, stop).await;
    presence.stop().await;

    followed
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

async fn follow_presence(
    mut events: mpsc::Receiver<PresenceEvent>,
    stop: &CancellationToken,
) -> Result<(), MultiError> {
    loop {
        let event = tokio::select! {
            () = stop.cancelled() => return Ok(()),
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
