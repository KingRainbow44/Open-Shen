mod bin;
#[cfg(test)]
pub(crate) mod fake;
mod global;
mod mailbox;
mod retry;
mod service;

use std::sync::Arc;
use std::time::Duration;

use open_shen_transport::catalogue::multi;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{ClaimMailsReq, GetMailsReq, SendMailReq, UpdateMailsReq};
use open_shen_transport::{BrokerError, ClockOffset, Delivery};
use tokio::sync::Semaphore;
use tokio::time::Instant;

pub(crate) use mailbox::MailCaps;
use service::MailService;

use crate::config::MultiConfig;
use crate::lease::{Owned, PartitionHooks, Serving, Tasks};
use crate::plugin::Plugins;
use crate::service::{MultiService, serve_rpc};

const SWEEP_EVERY: Duration = Duration::from_secs(60);

/// Runs the global mail follower, the retry task and the sweep; partitions are served as won.
pub(crate) async fn start(
    broker: &open_shen_transport::Broker,
    config: &MultiConfig,
    caps: MailCaps,
    clock: &ClockOffset,
    plugins: &Plugins,
    owned: &Owned,
    tasks: &mut Tasks,
) -> Result<PartitionHooks, BrokerError> {
    let service = MailService::new(broker.clone(), config, caps, clock.clone(), owned.clone());
    let service = Arc::new(service.with_plugins(plugins.clone()));
    let limit = Arc::new(Semaphore::new(config.max_inflight));
    let tag = (MultiService::Mail, PartitionMap::REGION);

    let route = broker.topic(&multi::MAIL_GLOBAL_CHANGED);
    let mut changed = broker.subscribe(&route, Delivery::Fanout).await?;
    let follower = Arc::clone(&service);
    tasks.spawn(async move {
        while let Some(change) = changed.next().await {
            follower.on_global_changed(change).await;
        }
        tag
    });

    let every = Duration::from_millis(config.mail.claim_retry_ms);
    let retried = Arc::clone(&service);
    tasks.spawn(async move {
        retry::run(retried, every).await;
        tag
    });

    let swept = Arc::clone(&service);
    tasks.spawn(async move {
        let mut ticks = tokio::time::interval(SWEEP_EVERY);
        loop {
            ticks.tick().await;
            swept.slots().sweep(Instant::now());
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

    Ok(PartitionHooks::new(serve, move |partition| {
        service.forget(partition)
    }))
}

async fn serve_partition(
    service: &Arc<MailService>,
    partition: Partition,
    limit: &Arc<Semaphore>,
    tasks: &mut Tasks,
) -> Result<(), BrokerError> {
    let broker = service.broker();
    let tag = (MultiService::Mail, partition);

    let mail = Arc::clone(service);
    let list = move |request: GetMailsReq, _| {
        let mail = Arc::clone(&mail);
        async move {
            mail.check_owner(partition, request.uid)?;
            mail.list(request).await
        }
    };
    serve_rpc(broker, &multi::MAIL_LIST, tag, limit, tasks, list).await?;

    let mail = Arc::clone(service);
    let send = move |request: SendMailReq, sender| {
        let mail = Arc::clone(&mail);
        async move {
            mail.check_owner(partition, request.to_uid)?;
            mail.send(request, sender).await
        }
    };
    serve_rpc(broker, &multi::MAIL_SEND, tag, limit, tasks, send).await?;

    let mail = Arc::clone(service);
    let update = move |request: UpdateMailsReq, _| {
        let mail = Arc::clone(&mail);
        async move {
            mail.check_owner(partition, request.uid)?;
            mail.update(request).await
        }
    };
    serve_rpc(broker, &multi::MAIL_UPDATE, tag, limit, tasks, update).await?;

    let mail = Arc::clone(service);
    let claim = move |request: ClaimMailsReq, _| {
        let mail = Arc::clone(&mail);
        async move {
            mail.check_owner(partition, request.uid)?;
            mail.claim(request).await
        }
    };
    serve_rpc(broker, &multi::MAIL_CLAIM, tag, limit, tasks, claim).await?;

    if partition != PartitionMap::REGION {
        return Ok(());
    }

    let mail = Arc::clone(service);
    let send_global = move |request, _| {
        let mail = Arc::clone(&mail);
        async move { mail.send_global(request).await }
    };
    serve_rpc(
        broker,
        &multi::MAIL_GLOBAL_SEND,
        tag,
        limit,
        tasks,
        send_global,
    )
    .await?;

    let mail = Arc::clone(service);
    let revoke = move |request, _| {
        let mail = Arc::clone(&mail);
        async move { mail.revoke_global(request).await }
    };
    serve_rpc(
        broker,
        &multi::MAIL_GLOBAL_REVOKE,
        tag,
        limit,
        tasks,
        revoke,
    )
    .await
}
