mod calendar;
mod service;

use std::collections::BTreeSet;
use std::sync::Arc;

use open_shen_common::proto::CalendarEntryBin;
use open_shen_transport::catalogue::{game, multi};
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::GetGlobalActivityReq;
use open_shen_transport::{Broker, BrokerError, Delivery};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::config::MultiConfig;
use crate::lease::Owned;
use crate::service::{MultiService, serve_rpc};
pub(crate) use calendar::pack_entries;
use service::ActivityService;

/// Serves the calendar subjects on partition 0 from this multi's copy, as every multi does.
pub(crate) async fn start(
    broker: &Broker,
    config: &MultiConfig,
    banners: BTreeSet<u32>,
    pack: Vec<CalendarEntryBin>,
    owned: &Owned,
    tasks: &mut JoinSet<(MultiService, Partition)>,
) -> Result<(), BrokerError> {
    let resources = config.resources.clone();
    let service = ActivityService::new(broker.clone(), banners, pack, owned.clone(), resources);
    let service = Arc::new(service);
    let limit = Arc::new(Semaphore::new(config.max_inflight));
    let tag = (MultiService::Activity, PartitionMap::REGION);
    follow_changes(broker, Arc::clone(&service), tasks).await?;

    let activity = Arc::clone(&service);
    let get = move |_: GetGlobalActivityReq, _| {
        let activity = Arc::clone(&activity);
        async move { activity.get().await }
    };
    serve_rpc(broker, &multi::ACTIVITY_GLOBAL_GET, tag, &limit, tasks, get).await?;

    let activity = Arc::clone(&service);
    let set = move |request, _| {
        let activity = Arc::clone(&activity);
        async move { activity.set(request).await }
    };
    serve_rpc(
        broker,
        &multi::ACTIVITY_CALENDAR_SET,
        tag,
        &limit,
        tasks,
        set,
    )
    .await?;

    let remove = move |request, _| {
        let activity = Arc::clone(&service);
        async move { activity.remove(request).await }
    };
    serve_rpc(
        broker,
        &multi::ACTIVITY_CALENDAR_REMOVE,
        tag,
        &limit,
        tasks,
        remove,
    )
    .await
}

/// Drops the copy when another multi stores a newer calendar.
async fn follow_changes(
    broker: &Broker,
    service: Arc<ActivityService>,
    tasks: &mut JoinSet<(MultiService, Partition)>,
) -> Result<(), BrokerError> {
    let route = broker.topic(&game::ACTIVITY_CHANGED);
    let mut changes = broker.subscribe(&route, Delivery::Fanout).await?;

    tasks.spawn(async move {
        while let Some(changed) = changes.next().await {
            service.changed(changed.message.revision).await;
        }

        (MultiService::Activity, PartitionMap::REGION)
    });

    Ok(())
}
