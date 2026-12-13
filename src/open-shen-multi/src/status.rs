//! Node's player status topic, read once per process for the region-wide actors.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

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

/// Where node's offline players go: the actors of each partition served right now.
#[derive(Clone, Default)]
pub(crate) struct OfflineSinks {
    sinks: Arc<Mutex<BTreeMap<(MultiService, Partition), Sink>>>,
}

impl OfflineSinks {
    fn sinks(&self) -> std::sync::MutexGuard<'_, BTreeMap<(MultiService, Partition), Sink>> {
        self.sinks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn insert(&self, service: MultiService, partition: Partition, sink: Sink) {
        self.sinks().insert((service, partition), sink);
    }

    pub(crate) fn remove(&self, service: MultiService, partition: Partition) {
        self.sinks().remove(&(service, partition));
    }

    fn all(&self) -> Vec<Sink> {
        self.sinks().values().cloned().collect()
    }
}

type Sink = mpsc::Sender<Vec<Offline>>;

/// Feeds every sink.
///
/// A fanout, so mp and match in two processes each get every status.
pub(crate) async fn follow_offline(
    broker: &Broker,
    service: MultiService,
    sinks: &OfflineSinks,
    tasks: &mut JoinSet<(MultiService, Partition)>,
) -> Result<(), BrokerError> {
    let sinks = sinks.clone();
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

            for sink in sinks.all() {
                if sink.send(offline.clone()).await.is_err() {
                    debug!("an offline sink closed; {} offline dropped", offline.len());
                }
            }
        }

        (service, PartitionMap::REGION)
    });

    Ok(())
}
