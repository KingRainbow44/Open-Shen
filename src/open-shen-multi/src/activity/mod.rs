mod calendar;
mod service;

use std::collections::BTreeSet;
use std::sync::Arc;

use open_shen_common::proto::CalendarEntryBin;
use open_shen_transport::catalogue::multi;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::GetGlobalActivityReq;
use open_shen_transport::{Broker, BrokerError};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::config::MultiConfig;
use crate::lease::Owned;
use crate::service::{MultiService, serve_rpc};
pub(crate) use calendar::pack_entries;
use service::ActivityService;

/// Serves the calendar subjects on partition 0, the only partition the activity service runs on.
pub(crate) async fn start(
    broker: &Broker,
    config: &MultiConfig,
    banners: BTreeSet<u32>,
    pack: Vec<CalendarEntryBin>,
    owned: &Owned,
    tasks: &mut JoinSet<(MultiService, Partition)>,
) -> Result<(), BrokerError> {
    let service = ActivityService::new(broker.clone(), banners, pack, owned.clone());
    let service = Arc::new(service);
    let limit = Arc::new(Semaphore::new(config.max_inflight));
    let tag = (MultiService::Activity, PartitionMap::REGION);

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
