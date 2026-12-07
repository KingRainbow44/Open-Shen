//! Node's player status topic, read once per process for the region-wide actors.

use open_shen_transport::catalogue::node;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::PlayerPresence;
use open_shen_transport::{Broker, BrokerError, Delivery};
use open_shen_types::Uid;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tracing::debug;

use crate::service::MultiService;

/// A node `OFFLINE` status: the uid and the login it ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Offline {
    pub(crate) uid: Uid,
    pub(crate) login_epoch: u64,
}

/// Feeds every sink.
///
/// A fanout, so mp and match in two processes each get every status.
pub(crate) async fn follow_offline(
    broker: &Broker,
    service: MultiService,
    sinks: Vec<mpsc::Sender<Vec<Offline>>>,
    tasks: &mut JoinSet<(MultiService, Partition)>,
) -> Result<(), BrokerError> {
    let route = broker.topic(&node::PLAYER_STATUS);
    let mut statuses = broker.subscribe(&route, Delivery::Fanout).await?;

    tasks.spawn(async move {
        while let Some(delivered) = statuses.next().await {
            let offline: Vec<Offline> = delivered
                .message
                .players
                .iter()
                .filter(|player| player.presence == PlayerPresence::OFFLINE)
                .map(|player| Offline {
                    uid: Uid(player.uid),
                    login_epoch: player.login_epoch,
                })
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
