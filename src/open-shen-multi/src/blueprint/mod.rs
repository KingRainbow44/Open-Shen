mod index;
mod service;

use std::sync::Arc;

use open_shen_transport::catalogue::multi;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::{Broker, BrokerError, ClockOffset};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::config::MultiConfig;
use crate::lease::Owned;
use crate::service::{MultiService, serve_rpc};
use service::BlueprintService;

/// Serves the share code subjects on partition 0, the only partition the index runs on.
pub(crate) async fn start(
    broker: &Broker,
    config: &MultiConfig,
    clock: &ClockOffset,
    owned: &Owned,
    tasks: &mut JoinSet<(MultiService, Partition)>,
) -> Result<(), BrokerError> {
    let service = BlueprintService::new(broker.clone(), clock.clone(), owned.clone());
    let service = Arc::new(service);
    let limit = Arc::new(Semaphore::new(config.max_inflight));
    let tag = (MultiService::Blueprint, PartitionMap::REGION);

    let blueprints = Arc::clone(&service);
    let publish = move |request, _| {
        let blueprints = Arc::clone(&blueprints);
        async move { blueprints.publish(request).await }
    };
    serve_rpc(
        broker,
        &multi::BLUEPRINT_PUBLISH,
        tag,
        &limit,
        tasks,
        publish,
    )
    .await?;

    let blueprints = Arc::clone(&service);
    let lookup = move |request, _| {
        let blueprints = Arc::clone(&blueprints);
        async move { blueprints.lookup(request).await }
    };
    serve_rpc(broker, &multi::BLUEPRINT_LOOKUP, tag, &limit, tasks, lookup).await?;

    let blueprints = Arc::clone(&service);
    let delete = move |request, _| {
        let blueprints = Arc::clone(&blueprints);
        async move { blueprints.delete(request).await }
    };
    serve_rpc(broker, &multi::BLUEPRINT_DELETE, tag, &limit, tasks, delete).await?;

    let update = move |request, _| {
        let blueprints = Arc::clone(&service);
        async move { blueprints.update(request).await }
    };
    serve_rpc(broker, &multi::BLUEPRINT_UPDATE, tag, &limit, tasks, update).await
}
