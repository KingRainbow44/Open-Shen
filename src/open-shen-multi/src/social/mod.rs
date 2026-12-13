mod bin;
mod brief;
mod chat;
mod record;
mod service;

use std::sync::Arc;
use std::time::Duration;

use open_shen_transport::catalogue::multi;
use open_shen_transport::multi::Partition;
use open_shen_transport::{Broker, BrokerError, ClockOffset};
use tokio::sync::Semaphore;
use tokio::time::Instant;

pub(crate) use record::SocialLimits;
use service::SocialService;

use crate::config::MultiConfig;
use crate::lease::{Owned, PartitionHooks, Serving, Tasks};
use crate::plugin::Plugins;
use crate::service::{MultiService, serve_rpc, serve_topic};

const SWEEP_EVERY: Duration = Duration::from_secs(60);

/// Runs the sweep; partitions are served as won, from one shared service.
pub(crate) fn start(
    broker: &Broker,
    config: &MultiConfig,
    limits: SocialLimits,
    clock: &ClockOffset,
    plugins: &Plugins,
    owned: &Owned,
    tasks: &mut Tasks,
) -> PartitionHooks {
    let service = SocialService::new(broker.clone(), config, limits, clock.clone(), owned.clone());
    let service = Arc::new(service.with_plugins(plugins.clone()));
    let limit = Arc::new(Semaphore::new(config.max_inflight));

    let swept = Arc::clone(&service);
    tasks.spawn(async move {
        let mut ticks = tokio::time::interval(SWEEP_EVERY);
        loop {
            ticks.tick().await;
            swept.sweep(Instant::now());
        }
    });

    let serving = Arc::clone(&service);
    let serve = move |partition| -> Serving {
        let (service, limit) = (Arc::clone(&serving), Arc::clone(&limit));
        Box::pin(async move {
            let mut tasks = Tasks::new();
            serve_partition(&service, partition, &limit, &mut tasks).await?;
            Ok(tasks)
        })
    };

    PartitionHooks::new(serve, move |partition| service.forget(partition))
}

/// Each subject's handler is the service method of the same name, given the partition.
macro_rules! serve_each {
    ($service:expr, $partition:expr, $limit:expr, $tasks:expr,
     $($subject:ident => $method:ident),+ $(,)?) => {{
        let tag = (MultiService::Social, $partition);
        $(
            let social = Arc::clone($service);
            let handle = move |message, _| {
                let social = Arc::clone(&social);
                async move { social.$method($partition, message).await }
            };
            serve_rpc($service.broker(), &multi::$subject, tag, $limit, $tasks, handle).await?;
        )+
    }};
}

async fn serve_partition(
    service: &Arc<SocialService>,
    partition: Partition,
    limit: &Arc<Semaphore>,
    tasks: &mut Tasks,
) -> Result<(), BrokerError> {
    serve_each!(service, partition, limit, tasks,
        SOCIAL_FRIEND_LIST => friends,
        SOCIAL_FRIEND_REMARK => remark,
        SOCIAL_BLOCK_REMOVE => unblock,
        SOCIAL_FRIEND_ASK => ask,
        SOCIAL_FRIEND_DEAL => deal,
        SOCIAL_FRIEND_DELETE => delete,
        SOCIAL_BLOCK_ADD => block,
        SOCIAL_PEER_APPLY => peer_apply,
        SOCIAL_BRIEF_GET => brief_get,
        SOCIAL_BRIEF_PEEK => brief_peek,
        SOCIAL_BRIEF_AVATARS => show_avatars,
        SOCIAL_CHAT_SEND => chat_send,
        SOCIAL_CHAT_PULL => chat_pull,
        SOCIAL_CHAT_RECENT => chat_recent,
        SOCIAL_CHAT_PEEK => chat_peek,
    );

    let tag = (MultiService::Social, partition);
    let broker = service.broker();
    let brief = Arc::clone(service);
    let update = move |notify| {
        let social = Arc::clone(&brief);
        async move { social.brief_update(partition, notify).await }
    };
    let topic = &multi::SOCIAL_BRIEF_UPDATE;
    serve_topic(broker, topic, tag, limit, tasks, update).await?;

    let chat = Arc::clone(service);
    let read = move |notify| {
        let social = Arc::clone(&chat);
        async move { social.chat_read(partition, notify).await }
    };

    serve_topic(broker, &multi::SOCIAL_CHAT_READ, tag, limit, tasks, read).await
}
