use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::pin::Pin;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use open_shen_types::{AccountId, Uid};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::error;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LaneKey {
    Player(Uid),
    Home(Uid),
    Account(AccountId),
    Multi {
        kind: u32,
        owner: u32,
    },
    /// Admin finds and the dead-letter list of every uid, spread by a counter.
    Unkeyed(u64),
}

impl LaneKey {
    /// `DefaultHasher::new` has fixed keys, so a key keeps its lane for the process lifetime.
    pub(crate) fn lane(self, lanes: usize) -> usize {
        let mut hasher = DefaultHasher::new();
        self.hash(&mut hasher);
        (hasher.finish() % lanes as u64) as usize
    }

    pub(crate) fn uid(self) -> Option<Uid> {
        match self {
            Self::Player(uid) | Self::Home(uid) => Some(uid),
            Self::Account(_) | Self::Multi { .. } | Self::Unkeyed(_) => None,
        }
    }
}

/// One request's whole handling, reply included; `operation` and `uid` name it if abandoned.
pub(crate) struct Job {
    operation: &'static str,
    uid: Option<Uid>,
    work: Pin<Box<dyn Future<Output = ()> + Send>>,
}

impl Job {
    pub(crate) fn new(
        operation: &'static str,
        uid: Option<Uid>,
        work: impl Future<Output = ()> + Send + 'static,
    ) -> Self {
        Self {
            operation,
            uid,
            work: Box::pin(work),
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("lane {0} is full")]
pub(crate) struct LaneFull(pub(crate) usize);

/// Jobs hashed to one lane run one after another, so one uid's work keeps its arrival order.
pub(crate) struct Lanes {
    senders: Vec<mpsc::Sender<Job>>,
    abandon: CancellationToken,
    tasks: JoinSet<usize>,
}

impl Lanes {
    /// `lanes` and `lane_queue` above 0, checked by `load_config`.
    pub(crate) fn start(lanes: usize, lane_queue: usize) -> Self {
        let abandon = CancellationToken::new();
        let mut tasks = JoinSet::new();
        let mut senders = Vec::with_capacity(lanes);
        for _ in 0..lanes {
            let (sender, jobs) = mpsc::channel(lane_queue);
            tasks.spawn(run_lane(jobs, abandon.clone()));
            senders.push(sender);
        }
        Self {
            senders,
            abandon,
            tasks,
        }
    }

    /// Never awaits, so a hung database turns into fast refusals instead of a growing queue.
    pub(crate) fn reserve(&self, key: LaneKey) -> Result<mpsc::Permit<'_, Job>, LaneFull> {
        let lane = key.lane(self.senders.len());
        self.senders[lane].try_reserve().map_err(|_| LaneFull(lane))
    }

    /// Closes the queues and runs what they hold for at most `timeout`; returns jobs abandoned.
    pub(crate) async fn drain(self, timeout: Duration) -> usize {
        let Self {
            senders,
            abandon,
            mut tasks,
        } = self;
        drop(senders);
        let mut abandoned = 0;
        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);
        loop {
            tokio::select! {
                finished = tasks.join_next() => match finished {
                    Some(Ok(count)) => abandoned += count,
                    Some(Err(error)) => error!("a lane task failed: {error}"),
                    None => return abandoned,
                },
                () = &mut deadline, if !abandon.is_cancelled() => abandon.cancel(),
            }
        }
    }
}

/// Runs jobs in order until the queue closes; once abandoned, counts and logs what is left.
async fn run_lane(mut jobs: mpsc::Receiver<Job>, abandon: CancellationToken) -> usize {
    loop {
        let job = tokio::select! {
            biased;
            () = abandon.cancelled() => break,
            job = jobs.recv() => job,
        };
        let Some(Job {
            operation,
            uid,
            work,
        }) = job
        else {
            return 0;
        };
        // Its own task, so a panicking job fails alone instead of closing the lane for good.
        let mut running = tokio::spawn(work);
        tokio::select! {
            biased;
            finished = &mut running => {
                if let Err(error) = finished {
                    error!("{} failed: {error}", describe(operation, uid));
                }
            }
            () = abandon.cancelled() => {
                running.abort();
                log_abandoned(operation, uid);
                return 1 + abandon_queued(&mut jobs);
            }
        }
    }
    abandon_queued(&mut jobs)
}

fn abandon_queued(jobs: &mut mpsc::Receiver<Job>) -> usize {
    jobs.close();
    let mut abandoned = 0;
    while let Ok(job) = jobs.try_recv() {
        log_abandoned(job.operation, job.uid);
        abandoned += 1;
    }
    abandoned
}

fn log_abandoned(operation: &str, uid: Option<Uid>) {
    error!(
        "{} abandoned at the drain deadline",
        describe(operation, uid)
    );
}

fn describe(operation: &str, uid: Option<Uid>) -> String {
    match uid {
        Some(uid) => format!("{operation} for uid {uid}"),
        None => operation.to_owned(),
    }
}

/// Newest queued save version per player or home row, as the official `DataVersionMgr` keeps.
#[derive(Default)]
pub(crate) struct SupersedeTable(Mutex<HashMap<LaneKey, u32>>);

impl SupersedeTable {
    /// Called before the save is queued; keeps the maximum.
    pub(crate) fn queued(&self, key: LaneKey, version: u32) {
        let mut newest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = newest.entry(key).or_insert(version);
        *entry = (*entry).max(version);
    }

    pub(crate) fn is_superseded(&self, key: LaneKey, version: u32) -> bool {
        let newest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        newest.get(&key).is_some_and(|&queued| queued > version)
    }

    /// After a write or skip of `version`: forgets the entry if nothing newer was queued.
    pub(crate) fn finished(&self, key: LaneKey, version: u32) {
        let mut newest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if newest.get(&key) == Some(&version) {
            newest.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::Mutex as StdMutex;

    use super::*;

    const PLAYER: LaneKey = LaneKey::Player(Uid(100_000_001));

    fn push(order: &Arc<StdMutex<Vec<u32>>>, value: u32, delay: Duration) -> Job {
        let order = Arc::clone(order);
        Job::new("test", None, async move {
            tokio::time::sleep(delay).await;
            order.lock().unwrap().push(value);
        })
    }

    #[test]
    fn the_same_uid_always_maps_to_the_same_lane() {
        let lane = PLAYER.lane(16);
        assert!(lane < 16);
        for _ in 0..100 {
            assert_eq!(PLAYER.lane(16), lane);
        }
        let spread: std::collections::HashSet<_> = (0..64)
            .map(|uid| LaneKey::Player(Uid(uid)).lane(16))
            .collect();
        assert!(spread.len() > 1);
    }

    #[tokio::test(start_paused = true)]
    async fn jobs_for_one_uid_run_in_submit_order() {
        let lanes = Lanes::start(4, 8);
        let order = Arc::new(StdMutex::new(Vec::new()));
        lanes
            .reserve(PLAYER)
            .unwrap()
            .send(push(&order, 1, Duration::from_secs(5)));
        lanes
            .reserve(PLAYER)
            .unwrap()
            .send(push(&order, 2, Duration::ZERO));
        assert_eq!(lanes.drain(Duration::from_secs(60)).await, 0);
        assert_eq!(*order.lock().unwrap(), [1, 2]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_full_lane_refuses_without_awaiting() {
        let lanes = Lanes::start(1, 1);
        let stuck = || Job::new("stuck", Some(Uid(1)), std::future::pending());
        lanes.reserve(PLAYER).unwrap().send(stuck());
        tokio::task::yield_now().await;
        lanes.reserve(PLAYER).unwrap().send(stuck());
        assert!(matches!(lanes.reserve(PLAYER), Err(LaneFull(0))));
        assert_eq!(lanes.drain(Duration::from_secs(1)).await, 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_panicking_job_leaves_its_lane_serving_the_next_one() {
        let lanes = Lanes::start(1, 8);
        let order = Arc::new(StdMutex::new(Vec::new()));
        let panics = Job::new("panics", None, async { panic!("job panicked on purpose") });
        lanes.reserve(PLAYER).unwrap().send(panics);
        tokio::task::yield_now().await;
        lanes
            .reserve(PLAYER)
            .unwrap()
            .send(push(&order, 1, Duration::ZERO));
        assert_eq!(lanes.drain(Duration::from_secs(60)).await, 0);
        assert_eq!(*order.lock().unwrap(), [1]);
    }

    #[tokio::test(start_paused = true)]
    async fn drain_finishes_queued_jobs_before_returning() {
        let lanes = Lanes::start(2, 8);
        let order = Arc::new(StdMutex::new(Vec::new()));
        for value in 0..5 {
            let key = LaneKey::Player(Uid(value));
            let job = push(&order, value, Duration::from_secs(1));
            lanes.reserve(key).unwrap().send(job);
        }
        assert_eq!(lanes.drain(Duration::from_secs(60)).await, 0);
        assert_eq!(order.lock().unwrap().len(), 5);
    }

    #[test]
    fn an_older_queued_save_is_superseded_by_a_newer_one() {
        let table = SupersedeTable::default();
        table.queued(PLAYER, 4);
        table.queued(PLAYER, 5);
        assert!(table.is_superseded(PLAYER, 4));
        assert!(!table.is_superseded(LaneKey::Home(Uid(100_000_001)), 4));
    }

    #[test]
    fn the_newest_save_is_never_superseded() {
        let table = SupersedeTable::default();
        table.queued(PLAYER, 5);
        table.queued(PLAYER, 4);
        assert!(!table.is_superseded(PLAYER, 5));
        assert!(!table.is_superseded(PLAYER, 6));
    }

    #[test]
    fn finishing_an_old_version_keeps_the_newer_entry() {
        let table = SupersedeTable::default();
        table.queued(PLAYER, 4);
        table.queued(PLAYER, 5);
        table.finished(PLAYER, 4);
        assert!(table.is_superseded(PLAYER, 4));
        table.finished(PLAYER, 5);
        assert!(!table.is_superseded(PLAYER, 4));
    }
}
