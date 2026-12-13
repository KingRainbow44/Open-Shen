use std::collections::{BTreeSet, HashMap, VecDeque};
use std::num::NonZeroU16;
use std::sync::Mutex;
use std::time::Duration;

use open_shen_transport::catalogue::node;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{
    LoginAbortNotify, PlayerStatus, PlayerStatusNotify, ReleaseHomeNotify,
};
use open_shen_transport::{Broker, BrokerError, Context};
use open_shen_types::Uid;
use tokio::time::Instant;
use tracing::{info, warn};

use super::lock;

/// Outlasts node's failover of about 15 s with room to spare.
const RESEND_WINDOW: Duration = Duration::from_secs(60);
const STATUSES_PER_NOTIFY: usize = 500;

/// The uids a node notify names: every one, or those in some of its partitions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Uids {
    All,
    In {
        map: PartitionMap,
        partitions: BTreeSet<Partition>,
    },
}

impl Uids {
    /// No partitions, or no count from a node before partitions, names every uid.
    pub(crate) fn named(count: u32, partitions: &[u32]) -> Self {
        let count = u16::try_from(count).ok().and_then(NonZeroU16::new);
        let partitions: BTreeSet<Partition> = partitions
            .iter()
            .filter_map(|part| u16::try_from(*part).ok())
            .map(Partition)
            .collect();
        match count {
            Some(count) if !partitions.is_empty() => {
                Self::In { map: PartitionMap::new(count), partitions }
            }
            _ => Self::All,
        }
    }

    pub(crate) fn contains(&self, uid: Uid) -> bool {
        match self {
            Self::All => true,
            Self::In { map, partitions } => partitions.contains(&map.of_uid(uid)),
        }
    }

    /// Joins `other` in, every uid once their partition counts differ.
    pub(crate) fn merge(&mut self, other: Self) {
        match (&mut *self, other) {
            (Self::In { map, partitions }, Self::In { map: theirs, partitions: more })
                if *map == theirs =>
            {
                partitions.extend(more);
            }
            _ => *self = Self::All,
        }
    }
}

/// A notify node acts on but never acknowledges.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Sent {
    Status(PlayerStatus),
    Abort(LoginAbortNotify),
    HomeRelease(ReleaseHomeNotify),
}

/// The notifies sent to node lately, resent when it reads its state back and may have lost them.
#[derive(Default)]
pub(crate) struct SentToNode(Mutex<VecDeque<(Instant, Sent)>>);

impl SentToNode {
    pub(crate) fn record(&self, sent: Sent) {
        let now = Instant::now();
        let mut queue = lock(&self.0);
        while queue
            .front()
            .is_some_and(|(at, _)| now.duration_since(*at) > RESEND_WINDOW)
        {
            queue.pop_front();
        }

        queue.push_back((now, sent));
    }

    /// Oldest first, with only each player's newest status, as node applies each in turn.
    pub(crate) fn recent(&self) -> Vec<Sent> {
        let now = Instant::now();
        let queue = lock(&self.0);
        let recent: Vec<&Sent> = queue
            .iter()
            .filter(|(at, _)| now.duration_since(*at) <= RESEND_WINDOW)
            .map(|(_, sent)| sent)
            .collect();
        let mut newest = HashMap::new();
        for (index, sent) in recent.iter().enumerate() {
            if let Sent::Status(status) = sent {
                newest.insert(status.uid, index);
            }
        }

        let kept = recent
            .into_iter()
            .enumerate()
            .filter(|(index, sent)| match sent {
                Sent::Status(status) => newest[&status.uid] == *index,
                Sent::Abort(_) | Sent::HomeRelease(_) => true,
            });

        kept.map(|(_, sent)| sent.clone()).collect()
    }
}

/// Answers `node.resync` for the uids it names.
///
/// Each notify carries its epoch, so node drops the ones it already has.
pub(crate) async fn resend(broker: &Broker, sent: &SentToNode, uids: &Uids) {
    let named = |sent: &Sent| match sent {
        Sent::Status(status) => uids.contains(Uid(status.uid)),
        Sent::Abort(abort) => uids.contains(Uid(abort.uid)),
        Sent::HomeRelease(release) => uids.contains(Uid(release.owner_uid)),
    };
    let recent: Vec<Sent> = sent.recent().into_iter().filter(named).collect();
    info!(
        "node read its state back, resending {} notifies",
        recent.len()
    );

    let context = Context::new_trace();
    let mut statuses = Vec::new();
    for sent in recent {
        let published = match sent {
            Sent::Status(status) => {
                statuses.push(status);
                Ok(())
            }
            Sent::Abort(abort) => {
                let topic = broker.topic(&node::LOGIN_ABORT);
                broker.publish(&topic, &abort, &context).await
            }
            Sent::HomeRelease(release) => {
                let topic = broker.topic(&node::HOME_RELEASE);
                broker.publish(&topic, &release, &context).await
            }
        };
        warn_unsent(published);
    }

    let topic = broker.topic(&node::PLAYER_STATUS);
    for players in statuses.chunks(STATUSES_PER_NOTIFY) {
        let notify = PlayerStatusNotify {
            players: players.to_vec(),
            ..PlayerStatusNotify::default()
        };
        warn_unsent(broker.publish(&topic, &notify, &context).await);
    }
}

fn warn_unsent(published: Result<(), BrokerError>) {
    if let Err(error) = published {
        warn!("notify not resent to node: {error}");
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::proto::PlayerPresence;

    use super::*;

    fn status(uid: u32, presence: PlayerPresence) -> Sent {
        Sent::Status(PlayerStatus { uid, presence, ..PlayerStatus::default() })
    }

    #[tokio::test(start_paused = true)]
    async fn only_each_players_newest_status_inside_the_window_is_resent() {
        let sent = SentToNode::default();
        sent.record(status(1, PlayerPresence::ONLINE));
        tokio::time::sleep(RESEND_WINDOW).await;
        let release = Sent::HomeRelease(ReleaseHomeNotify::default());
        sent.record(status(2, PlayerPresence::ONLINE));
        sent.record(release.clone());
        tokio::time::sleep(Duration::from_secs(1)).await;
        sent.record(status(2, PlayerPresence::OFFLINE));
        sent.record(status(3, PlayerPresence::SAVE_WAIT));

        let recent = sent.recent();

        let expected = [
            release,
            status(2, PlayerPresence::OFFLINE),
            status(3, PlayerPresence::SAVE_WAIT),
        ];
        assert_eq!(recent, expected);
    }
}
