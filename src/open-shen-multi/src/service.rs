use std::time::Duration;

use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{ServiceAliveReq, ServiceAliveRsp};
use open_shen_transport::{
    Broker, BrokerError, Context, Delivery, PartitionRpc, QueueGroup, ServiceKind,
};
use serde::Deserialize;
use tokio::task::JoinSet;
use tracing::debug;

use crate::MultiError;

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

    /// Runs only on partition 0; the others are keyed by uid or duel id.
    pub const fn is_region_wide(self) -> bool {
        matches!(
            self,
            Self::Activity | Self::Blueprint | Self::Mp | Self::Match
        )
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

/// Each service on each served partition, a region-wide one only on partition 0.
pub(crate) fn assignments(
    services: &[MultiService],
    served: &[Partition],
) -> Vec<(MultiService, Partition)> {
    let mut assignments = Vec::new();
    for &service in services {
        for &partition in served {
            if !service.is_region_wide() || partition == PartitionMap::REGION {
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

/// Subscribes before returning, so a later multi's `ensure_alone` already sees this one; the
/// task ends, naming its pair, only when the subscription closes.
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
    use open_shen_transport::{BrokerConfig, Identity, InProcessBus, Region, Scope, ServerId};

    use super::*;

    fn broker(bus: &InProcessBus, id: u32) -> Broker {
        let scope = Scope::Region(Region::new("dev").unwrap());
        let identity = Identity::new(scope, ServiceKind::Multi, ServerId::new(id).unwrap());
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        Broker::in_process(bus, identity.unwrap(), &config)
    }

    #[test]
    fn region_wide_services_run_only_on_partition_zero() {
        let services = [MultiService::Mail, MultiService::Activity];
        let both = assignments(&services, &[Partition(0), Partition(1)]);
        assert_eq!(
            both,
            [
                (MultiService::Mail, Partition(0)),
                (MultiService::Mail, Partition(1)),
                (MultiService::Activity, PartitionMap::REGION),
            ]
        );
        let second = assignments(&services, &[Partition(1)]);
        assert_eq!(second, [(MultiService::Mail, Partition(1))]);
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
}
