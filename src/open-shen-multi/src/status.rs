//! Node's player status topic, read once per process for the region-wide actors.

use open_shen_transport::catalogue::node;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::PlayerPresence;
use open_shen_transport::{Broker, BrokerError, Delivery, QueueGroup, ServiceKind};
use open_shen_types::Uid;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tracing::debug;

use crate::service::MultiService;

/// Fans offline players out to every sink; two subscriptions in one queue group would split them.
pub(crate) async fn follow_offline(
    broker: &Broker,
    service: MultiService,
    sinks: Vec<mpsc::Sender<Vec<Uid>>>,
    tasks: &mut JoinSet<(MultiService, Partition)>,
) -> Result<(), BrokerError> {
    let route = broker.topic(&node::PLAYER_STATUS);
    let group = Delivery::Queue(QueueGroup::service(ServiceKind::Multi));
    let mut statuses = broker.subscribe(&route, group).await?;
    tasks.spawn(async move {
        while let Some(delivered) = statuses.next().await {
            let offline: Vec<Uid> = delivered
                .message
                .players
                .iter()
                .filter(|player| player.presence == PlayerPresence::OFFLINE)
                .map(|player| Uid(player.uid))
                .collect();
            if offline.is_empty() {
                continue;
            }
            for sink in &sinks {
                if sink.send(offline.clone()).await.is_err() {
                    debug!("an offline sink closed; {} offline dropped", offline.len());
                }
            }
        }

        (service, PartitionMap::REGION)
    });

    Ok(())
}
