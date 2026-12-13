pub(crate) mod partition;

use std::sync::Arc;
use std::time::Duration;

use open_shen_protobuf::Message;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{ServiceAliveReq, ServiceAliveRsp};
use open_shen_transport::{
    Broker, BrokerError, Context, Delivery, FailStatus, PartitionRpc, PartitionTopic, QueueGroup,
    Sender, ServiceKind,
};
use serde::Deserialize;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tracing::{debug, warn};

use crate::MultiError;
use crate::metrics::{self, InFlight};
use crate::store::blobs::StoreError;

const ALIVE_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MultiService {
    Mail,
    Social,
    Offline,
    Activity,
    Blueprint,
    Mp,
    Match,
    Gcg,
}

impl MultiService {
    pub const ALL: [Self; 8] = [
        Self::Mail,
        Self::Social,
        Self::Offline,
        Self::Activity,
        Self::Blueprint,
        Self::Mp,
        Self::Match,
        Self::Gcg,
    ];

    /// Also the service's word in its subjects.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Mail => "mail",
            Self::Social => "social",
            Self::Offline => "offline",
            Self::Activity => "activity",
            Self::Blueprint => "blueprint",
            Self::Mp => "mp",
            Self::Match => "match",
            Self::Gcg => "gcg",
        }
    }

    /// Served on partition 0 by every multi at once, with no lease.
    ///
    /// The others are keyed by uid, duel id or match id, one owner per partition.
    pub const fn is_replicated(self) -> bool {
        matches!(self, Self::Activity | Self::Blueprint | Self::Mp)
    }

    const fn alive_operation(self) -> &'static str {
        match self {
            Self::Mail => "mail.alive",
            Self::Social => "social.alive",
            Self::Offline => "offline.alive",
            Self::Activity => "activity.alive",
            Self::Blueprint => "blueprint.alive",
            Self::Mp => "mp.alive",
            Self::Match => "match.alive",
            Self::Gcg => "gcg.alive",
        }
    }

    /// `R.multi.{part}.<label>.alive`.
    const fn alive(self) -> PartitionRpc<ServiceAliveReq, ServiceAliveRsp> {
        PartitionRpc::new(ServiceKind::Multi, self.alive_operation())
    }
}

/// A request answered with a failed reply status instead of a message.
#[derive(Debug)]
pub(crate) struct Fail {
    pub(crate) status: FailStatus,
    pub(crate) reason: String,
}

impl Fail {
    pub(crate) fn bad_request(reason: impl Into<String>) -> Self {
        Self {
            status: FailStatus::BadRequest,
            reason: reason.into(),
        }
    }
}

/// dbgate out of reach, or a partition that moved, is `Unavailable`.
///
/// Anything else it answered is `Internal`.
impl From<StoreError> for Fail {
    fn from(error: StoreError) -> Self {
        let status = match error {
            StoreError::Broker(_) | StoreError::Fence { .. } => FailStatus::Unavailable,
            _ => FailStatus::Internal,
        };
        Self { status, reason: error.to_string() }
    }
}

/// Serves `rpc` on `partition` into `tasks`, each request in its own task. Ends when it closes.
pub(crate) async fn serve_rpc<Q, R, F, Fut>(
    broker: &Broker,
    rpc: &PartitionRpc<Q, R>,
    (service, partition): (MultiService, Partition),
    limit: &Arc<Semaphore>,
    tasks: &mut JoinSet<(MultiService, Partition)>,
    handle: F,
) -> Result<(), BrokerError>
where
    Q: Message + Send + 'static,
    R: Message + Send + Sync + 'static,
    F: Fn(Q, Sender) -> Fut + Clone + Send + 'static,
    Fut: Future<Output = Result<R, Fail>> + Send + 'static,
{
    let route = broker.route_part(rpc, partition.0);
    let delivery = Delivery::Queue(QueueGroup::service(ServiceKind::Multi));
    let mut requests = broker.serve(&route, delivery).await?;
    let limit = Arc::clone(limit);
    let tag = (service, partition);

    tasks.spawn(async move {
        let mut inflight = JoinSet::new();

        while let Some(request) = requests.next().await {
            metrics::request(tag);
            let Ok(permit) = Arc::clone(&limit).try_acquire_owned() else {
                metrics::request_failed(tag);
                if let Err(error) = request.fail(FailStatus::Unavailable, "too busy").await {
                    debug!("busy reply failed: {error}");
                }
                continue;
            };

            let counted = InFlight::start(tag);
            let (message, sender, _, responder) = request.into_parts();
            let handle = handle.clone();
            inflight.spawn(async move {
                let answered = match handle(message, sender).await {
                    Ok(reply) => responder.reply(&reply).await,
                    Err(fail) => {
                        metrics::request_failed(tag);
                        responder.fail(fail.status, &fail.reason).await
                    }
                };
                if let Err(error) = answered {
                    debug!("reply failed: {error}");
                }
                drop((permit, counted));
            });

            while inflight.try_join_next().is_some() {}
        }

        (service, partition)
    });

    Ok(())
}

/// Serves `topic` on `partition` like `serve_rpc`, but waits for a permit instead of dropping.
pub(crate) async fn serve_topic<M, F, Fut>(
    broker: &Broker,
    topic: &PartitionTopic<M>,
    (service, partition): (MultiService, Partition),
    limit: &Arc<Semaphore>,
    tasks: &mut JoinSet<(MultiService, Partition)>,
    handle: F,
) -> Result<(), BrokerError>
where
    M: Message + Send + 'static,
    F: Fn(M) -> Fut + Clone + Send + 'static,
    Fut: Future<Output = Result<(), Fail>> + Send + 'static,
{
    let route = broker.topic_part(topic, partition.0);
    let delivery = Delivery::Queue(QueueGroup::service(ServiceKind::Multi));
    let mut messages = broker.subscribe(&route, delivery).await?;
    let limit = Arc::clone(limit);
    let tag = (service, partition);

    tasks.spawn(async move {
        let mut inflight = JoinSet::new();

        while let Some(delivered) = messages.next().await {
            metrics::request(tag);
            let Ok(permit) = Arc::clone(&limit).acquire_owned().await else {
                break;
            };

            let counted = InFlight::start(tag);
            let handle = handle.clone();
            inflight.spawn(async move {
                if let Err(fail) = handle(delivered.message).await {
                    metrics::request_failed(tag);
                    warn!("{} message dropped: {}", service.label(), fail.reason);
                }
                drop((permit, counted));
            });

            while inflight.try_join_next().is_some() {}
        }

        (service, partition)
    });

    Ok(())
}

/// Multi's queue group: each message to one multi.
pub(crate) fn queue() -> Delivery {
    Delivery::Queue(QueueGroup::service(ServiceKind::Multi))
}

/// Serves `topic` like `serve_topic`, but each message after the previous one's handler returns.
pub(crate) async fn serve_topic_in_order<M, F, Fut>(
    broker: &Broker,
    topic: &PartitionTopic<M>,
    (service, partition): (MultiService, Partition),
    delivery: Delivery,
    tasks: &mut JoinSet<(MultiService, Partition)>,
    handle: F,
) -> Result<(), BrokerError>
where
    M: Message + Send + 'static,
    F: Fn(M) -> Fut + Send + 'static,
    Fut: Future<Output = Result<(), Fail>> + Send + 'static,
{
    let route = broker.topic_part(topic, partition.0);
    let mut messages = broker.subscribe(&route, delivery).await?;

    tasks.spawn(async move {
        while let Some(delivered) = messages.next().await {
            if let Err(fail) = handle(delivered.message).await {
                warn!("{} message dropped: {}", service.label(), fail.reason);
            }
        }

        (service, partition)
    });

    Ok(())
}

/// Each service on each served partition, a replicated one only on partition 0.
pub(crate) fn assignments(
    services: &[MultiService],
    served: &[Partition],
) -> Vec<(MultiService, Partition)> {
    let mut assignments = Vec::new();

    for &service in services {
        for &partition in served {
            if !service.is_replicated() || partition == PartitionMap::REGION {
                assignments.push((service, partition));
            }
        }
    }

    assignments
}

/// Any answer on an `alive` subject this process would serve means another multi serves it.
pub(crate) async fn ensure_alone(
    broker: &Broker,
    assignments: &[(MultiService, Partition)],
) -> Result<(), MultiError> {
    let request = ServiceAliveReq::default();

    for &(service, partition) in assignments {
        let route = broker.route_part(&service.alive(), partition.0);
        let context = Context::default();
        let asked = broker.request_with_timeout(&route, &request, &context, ALIVE_TIMEOUT);
        match asked.await {
            Err(BrokerError::NoResponders { .. } | BrokerError::Timeout { .. }) => {}
            Ok(_)
            | Err(
                BrokerError::Remote { .. }
                | BrokerError::Decode { .. }
                | BrokerError::Envelope { .. },
            ) => return Err(MultiError::AnotherInstance(service, partition)),
            Err(error) => return Err(error.into()),
        }
    }

    Ok(())
}

/// Subscribes before returning so a later multi's guard sees this one. Ends when it closes.
pub(crate) async fn serve_alive(
    broker: &Broker,
    service: MultiService,
    partition: Partition,
    tasks: &mut JoinSet<(MultiService, Partition)>,
) -> Result<(), BrokerError> {
    let route = broker.route_part(&service.alive(), partition.0);
    let delivery = Delivery::Queue(QueueGroup::service(ServiceKind::Multi));
    let mut alive = broker.serve(&route, delivery).await?;

    tasks.spawn(async move {
        while let Some(request) = alive.next().await {
            if let Err(error) = request.reply(&ServiceAliveRsp::default()).await {
                debug!("{} alive reply failed: {error}", service.label());
            }
        }

        (service, partition)
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_transport::catalogue::multi::MATCH_UNIT_MEMBER;
    use open_shen_transport::proto::MatchMemberNotify;
    use open_shen_transport::{BrokerConfig, Identity, InProcessBus, Region, Scope, ServerId};

    use super::*;

    fn broker(bus: &InProcessBus, id: u32) -> Broker {
        let scope = Scope::Region(Region::new("dev").unwrap());
        let identity = Identity::new(scope, ServiceKind::Multi, ServerId::new(id).unwrap());
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        Broker::in_process(bus, identity.unwrap(), &config)
    }

    #[test]
    fn replicated_services_run_only_on_partition_zero_and_match_on_every_one() {
        let services = [MultiService::Match, MultiService::Activity];
        let both = assignments(&services, &[Partition(0), Partition(1)]);
        assert_eq!(
            both,
            [
                (MultiService::Match, Partition(0)),
                (MultiService::Match, Partition(1)),
                (MultiService::Activity, PartitionMap::REGION),
            ]
        );
        let second = assignments(&services, &[Partition(1)]);
        assert_eq!(second, [(MultiService::Match, Partition(1))]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_guard_refuses_only_a_partition_another_multi_answers() {
        let bus = InProcessBus::new();
        let (first, second) = (broker(&bus, 1), broker(&bus, 2));
        let mut tasks = JoinSet::new();
        serve_alive(&first, MultiService::Mail, Partition(0), &mut tasks)
            .await
            .unwrap();

        let taken = ensure_alone(&second, &[(MultiService::Mail, Partition(0))]).await;
        assert!(
            matches!(
                taken,
                Err(MultiError::AnotherInstance(
                    MultiService::Mail,
                    Partition(0)
                ))
            ),
            "{taken:?}"
        );

        let free = [
            (MultiService::Mail, Partition(1)),
            (MultiService::Social, Partition(0)),
        ];
        ensure_alone(&second, &free).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn an_ordered_topic_handles_a_slow_message_before_the_next_one() {
        let bus = InProcessBus::new();
        let (multi, game) = (broker(&bus, 1), broker(&bus, 2));
        let (seen, mut order) = tokio::sync::mpsc::channel(4);
        let handle = move |notify: MatchMemberNotify| {
            let seen = seen.clone();
            async move {
                if notify.uid == 1 {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                seen.send(notify.uid).await.unwrap();
                Ok(())
            }
        };
        let mut tasks = JoinSet::new();
        let tag = (MultiService::Match, Partition(0));
        serve_topic_in_order(&multi, &MATCH_UNIT_MEMBER, tag, queue(), &mut tasks, handle)
            .await
            .unwrap();

        let route = game.topic_part(&MATCH_UNIT_MEMBER, 0);
        for uid in [1, 2] {
            let notify = MatchMemberNotify { uid, ..MatchMemberNotify::default() };
            game.publish(&route, &notify, &Context::default())
                .await
                .unwrap();
        }

        assert_eq!(order.recv().await, Some(1));
        assert_eq!(order.recv().await, Some(2));
    }
}
