//! Which partitions of each service this multi serves, held by lease.

use std::collections::{BTreeMap, BTreeSet};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use open_shen_transport::kv::{Kv, KvConfigError, LeaseEvent, Leases, StateKv, Tenure};
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::{Broker, Identity, Region};
use tokio::sync::mpsc;
use tokio::task::{AbortHandle, Id, JoinError, JoinSet};
use tokio_util::sync::CancellationToken;
use tracing::{error, info};

use crate::MultiError;
use crate::service::{MultiService, serve_alive};

pub(crate) type Tasks = JoinSet<(MultiService, Partition)>;

pub(crate) type Serving = Pin<Box<dyn Future<Output = Result<Tasks, MultiError>> + Send>>;

/// What a service runs on a partition it wins, and drops when it loses one.
pub(crate) struct PartitionHooks {
    pub(crate) serve: Box<dyn FnMut(Partition) -> Serving + Send>,
    pub(crate) forget: Box<dyn FnMut(Partition) + Send>,
}

impl PartitionHooks {
    pub(crate) fn new(
        serve: impl FnMut(Partition) -> Serving + Send + 'static,
        forget: impl FnMut(Partition) + Send + 'static,
    ) -> Self {
        Self { serve: Box::new(serve), forget: Box::new(forget) }
    }
}

/// How this multi's partitions are owned.
pub(crate) enum Mode {
    /// In-process or hub: every partition won at once, and `ensure_alone` refuses a twin.
    Static,
    /// NATS: partitions move between every multi of the region by lease.
    Shared { leases: Kv, state: StateKv },
}

/// Keeps every follower fed until shutdown.
pub(crate) struct Runner {
    /// Followers whose partitions never move, so their channels only have to stay open.
    unleased: Vec<mpsc::UnboundedSender<LeaseEvent>>,
    /// A set, so dropping it mid-run stops the runner instead of leaving it renewing.
    leases: Option<JoinSet<()>>,
}

impl Mode {
    /// The hub has no key-value store yet, so it stays static.
    pub(crate) async fn open(broker: &Broker, region: &Region) -> Result<Self, KvConfigError> {
        if broker.is_in_process() {
            return Ok(Self::Static);
        }

        let bucket = format!("{}_multi_leases", region.as_str());
        let leases = match Kv::open_leases(broker, &bucket).await {
            Err(KvConfigError::HubBackend) => return Ok(Self::Static),
            opened => opened?,
        };
        let state = StateKv::open(broker, &format!("{}_multi_state", region.as_str())).await?;

        Ok(Self::Shared { leases, state })
    }

    /// The in-process store, shared the way JetStream shares it between processes.
    #[cfg(test)]
    pub(crate) async fn shared_in_process(broker: &Broker, ttl: std::time::Duration) -> Self {
        let leases = Kv::open(broker, "dev_multi_leases", Some(ttl)).await;
        let state = StateKv::open(broker, "dev_multi_state").await;

        Self::Shared { leases: leases.unwrap(), state: state.unwrap() }
    }

    /// Spawns every follower; a static multi serves `serve` (empty: everything) before returning.
    ///
    /// A replicated service is served at once here too. One runner leases the rest until `release`.
    pub(crate) async fn follow(
        &self,
        identity: &Identity,
        serve: &[Partition],
        followers: Vec<(Follower, PartitionMap)>,
        tasks: &mut Tasks,
        release: &CancellationToken,
    ) -> Result<Runner, MultiError> {
        let (mut senders, mut contended, mut unleased) = (Vec::new(), Vec::new(), Vec::new());
        for (mut follower, map) in followers {
            let (sender, events) = mpsc::unbounded_channel();
            let replicated = follower.service().is_replicated();
            if matches!(self, Self::Static) || replicated {
                let served = map
                    .all()
                    .filter(|partition| serve.is_empty() || serve.contains(partition));
                for partition in served {
                    let won = LeaseEvent::Won { partition, tenure: Tenure::LOCAL };
                    follower.apply(won).await?;
                }
            }

            if replicated {
                unleased.push(sender);
            } else {
                contended.push((follower.service().label(), map));
                senders.push(sender);
            }
            tasks.spawn(follower.run(events));
        }

        let Self::Shared { leases, state } = self else {
            senders.append(&mut unleased);
            return Ok(Runner { unleased: senders, leases: None });
        };
        let owner = owner_name(identity);
        let leases = Leases::shared(leases.clone(), state.clone(), &owner, &contended)?;
        let mut runner = JoinSet::new();
        runner.spawn(leases.run(senders, release.clone()));

        Ok(Runner { unleased, leases: Some(runner) })
    }
}

impl Runner {
    /// Waits out the release; fire `release` once nothing is served.
    pub(crate) async fn finish(self) {
        if let Some(mut runner) = self.leases
            && let Some(Err(error)) = runner.join_next().await
        {
            error!("lease runner failed: {error}");
        }
        drop(self.unleased);
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FenceError {
    #[error("this multi doesn't hold the partition")]
    NotHeld,
}

/// The partitions served here; a record write outside them never leaves the process.
#[derive(Clone)]
pub(crate) struct Owned {
    map: PartitionMap,
    held: Arc<Mutex<BTreeSet<(MultiService, Partition)>>>,
}

impl Owned {
    pub(crate) fn new(map: PartitionMap) -> Self {
        Self { map, held: Arc::default() }
    }

    /// Every service on every partition, held for good: the tests' single multi.
    #[cfg(test)]
    pub(crate) fn every(map: PartitionMap) -> Self {
        let every: Vec<_> = MultiService::ALL
            .into_iter()
            .flat_map(|service| map.all().map(move |partition| (service, partition)))
            .collect();

        Self::holding(map, &every)
    }

    #[cfg(test)]
    pub(crate) fn holding(map: PartitionMap, held: &[(MultiService, Partition)]) -> Self {
        let owned = Self::new(map);
        for &(service, partition) in held {
            owned.hold(service, partition);
        }

        owned
    }

    pub(crate) fn map(&self) -> PartitionMap {
        self.map
    }

    fn held(&self) -> std::sync::MutexGuard<'_, BTreeSet<(MultiService, Partition)>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn hold(&self, service: MultiService, partition: Partition) {
        self.held().insert((service, partition));
    }

    fn release(&self, service: MultiService, partition: Partition) {
        self.held().remove(&(service, partition));
    }

    /// A stalled owner still passes until it hears `Lost`; dbgate's version check stops its save.
    pub(crate) fn check(
        &self,
        service: MultiService,
        partition: Partition,
    ) -> Result<(), FenceError> {
        if self.held().contains(&(service, partition)) {
            Ok(())
        } else {
            Err(FenceError::NotHeld)
        }
    }
}

/// Serves one service's partitions while their leases are held.
pub(crate) struct Follower {
    broker: Broker,
    service: MultiService,
    owned: Owned,
    hooks: PartitionHooks,
    served: JoinSet<Partition>,
    handles: BTreeMap<Partition, AbortHandle>,
}

impl Follower {
    pub(crate) fn new(
        broker: &Broker,
        service: MultiService,
        owned: &Owned,
        hooks: PartitionHooks,
    ) -> Self {
        Self {
            broker: broker.clone(),
            service,
            owned: owned.clone(),
            hooks,
            served: JoinSet::new(),
            handles: BTreeMap::new(),
        }
    }

    pub(crate) fn service(&self) -> MultiService {
        self.service
    }

    pub(crate) async fn apply(&mut self, event: LeaseEvent) -> Result<(), MultiError> {
        match event {
            LeaseEvent::Won { partition, .. } => self.win(partition).await,
            LeaseEvent::Lost { partition } => {
                self.lose(partition);
                info!(
                    "{} partition {} moved away",
                    self.service.label(),
                    partition.0
                );
                Ok(())
            }
        }
    }

    async fn win(&mut self, partition: Partition) -> Result<(), MultiError> {
        self.lose(partition);
        self.owned.hold(self.service, partition);

        let mut tasks = (self.hooks.serve)(partition).await?;
        serve_alive(&self.broker, self.service, partition, &mut tasks).await?;
        let handle = self.served.spawn(async move {
            tasks.join_next().await;
            partition
        });
        self.handles.insert(partition, handle);
        info!("{} partition {} served", self.service.label(), partition.0);

        Ok(())
    }

    /// Refuses its writes first, so a handler still running when aborted can't land one.
    fn lose(&mut self, partition: Partition) {
        self.owned.release(self.service, partition);
        if let Some(handle) = self.handles.remove(&partition) {
            handle.abort();
        }
        (self.hooks.forget)(partition);
    }

    /// Ends with the partition whose subjects closed, or once the lease runner stopped.
    pub(crate) async fn run(
        mut self,
        mut events: mpsc::UnboundedReceiver<LeaseEvent>,
    ) -> (MultiService, Partition) {
        loop {
            tokio::select! {
                event = events.recv() => {
                    let Some(event) = event else {
                        return (self.service, PartitionMap::REGION);
                    };
                    let partition = partition_of(&event);
                    if let Err(error) = self.apply(event).await {
                        let label = self.service.label();
                        error!("{label} partition {} not served: {error}", partition.0);
                        return (self.service, partition);
                    }
                }
                Some(ended) = self.served.join_next_with_id() => {
                    if let Some(partition) = self.stopped(ended) {
                        return (self.service, partition);
                    }
                }
            }
        }
    }

    /// The partition whose tasks ended on their own; one we aborted is not.
    fn stopped(&self, ended: Result<(Id, Partition), JoinError>) -> Option<Partition> {
        let error = match ended {
            Ok((_, partition)) => return Some(partition),
            Err(error) if error.is_cancelled() => return None,
            Err(error) => error,
        };

        error!("{} partition task failed: {error}", self.service.label());
        let failed = self
            .handles
            .iter()
            .find(|(_, handle)| handle.id() == error.id());

        Some(failed.map_or(PartitionMap::REGION, |(&partition, _)| partition))
    }
}

/// Names this very process: a lease held under our name counts as ours, a restarted multi's too.
pub(crate) fn owner_name(identity: &Identity) -> String {
    format!("multi-{}-{}", identity.id.get(), identity.incarnation.get())
}

fn partition_of(event: &LeaseEvent) -> Partition {
    match event {
        LeaseEvent::Won { partition, .. } | LeaseEvent::Lost { partition } => *partition,
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;
    use std::time::Duration;

    use open_shen_transport::kv::KvError;
    use open_shen_transport::{BrokerConfig, InProcessBus, Scope, ServerId, ServiceKind};
    use tokio::time::Instant;

    use super::*;

    /// `[broker.nats] lease_ttl_ms`'s default, so the failover budget below is the shipped one.
    const TTL: Duration = Duration::from_secs(6);

    /// The pause the human accepted when an owner dies.
    const FAILOVER_BUDGET: Duration = Duration::from_secs(15);

    fn region() -> Region {
        Region::new("dev").unwrap()
    }

    fn broker(bus: &InProcessBus, id: u32) -> Broker {
        let scope = Scope::Region(region());
        let identity = Identity::new(scope, ServiceKind::Multi, ServerId::new(id).unwrap());
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        Broker::in_process(bus, identity.unwrap(), &config)
    }

    async fn shared(bus: &InProcessBus) -> Mode {
        Mode::shared_in_process(&broker(bus, 99), TTL).await
    }

    fn map(count: u16) -> PartitionMap {
        PartitionMap::new(NonZeroU16::new(count).unwrap())
    }

    type Partitions = Arc<Mutex<BTreeSet<Partition>>>;

    /// Takes its partition out of the served set once its task is dropped.
    struct Live(Partitions, Partition);

    impl Drop for Live {
        fn drop(&mut self) {
            self.0.lock().unwrap().remove(&self.1);
        }
    }

    /// Hooks whose served set holds exactly the partitions with a live task.
    fn recording(served: &Partitions, forgotten: &Partitions) -> PartitionHooks {
        let served = Arc::clone(served);
        let forgotten = Arc::clone(forgotten);
        let serve = move |partition| -> Serving {
            let served = Arc::clone(&served);
            Box::pin(async move {
                assert!(
                    served.lock().unwrap().insert(partition),
                    "{partition:?} served twice"
                );
                let guard = Live(served, partition);
                let mut tasks = Tasks::new();
                tasks.spawn(async move {
                    let _guard = guard;
                    std::future::pending().await
                });
                Ok(tasks)
            })
        };
        let forget = move |partition| {
            forgotten.lock().unwrap().insert(partition);
        };

        PartitionHooks::new(serve, forget)
    }

    struct Instance {
        owned: Owned,
        served: Partitions,
        forgotten: Partitions,
        runner: Runner,
        follower: Tasks,
    }

    impl Instance {
        async fn start(bus: &InProcessBus, id: u32, mode: &Mode, map: PartitionMap) -> Self {
            Self::running(bus, id, mode, map, MultiService::Mail).await
        }

        async fn running(
            bus: &InProcessBus,
            id: u32,
            mode: &Mode,
            map: PartitionMap,
            service: MultiService,
        ) -> Self {
            let broker = broker(bus, id);
            let owned = Owned::new(map);
            let (served, forgotten) = (Partitions::default(), Partitions::default());
            let hooks = recording(&served, &forgotten);
            let follower = Follower::new(&broker, service, &owned, hooks);
            let mut tasks = Tasks::new();
            let release = CancellationToken::new();
            let identity = broker.identity();
            let followed = mode.follow(identity, &[], vec![(follower, map)], &mut tasks, &release);
            let runner = followed.await.unwrap();

            Self { owned, served, forgotten, runner, follower: tasks }
        }

        fn served(&self) -> BTreeSet<Partition> {
            self.served.lock().unwrap().clone()
        }

        /// Dies without releasing anything, as a killed or frozen process does.
        fn kill(&mut self) {
            if let Some(runner) = &mut self.runner.leases {
                runner.abort_all();
            }
            self.follower.abort_all();
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_all_in_one_owns_statically_and_serves_every_partition_at_once() {
        let bus = InProcessBus::new();
        let mode = Mode::open(&broker(&bus, 1), &region()).await.unwrap();
        assert!(matches!(mode, Mode::Static));

        let lone = Instance::start(&bus, 1, &mode, PartitionMap::ALL_IN_ONE).await;

        assert_eq!(lone.served(), BTreeSet::from([PartitionMap::REGION]));
        let checked = lone.owned.check(MultiService::Mail, PartitionMap::REGION);
        checked.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn two_multis_split_the_partitions_and_a_third_takes_its_share_never_serving_one_twice() {
        let bus = InProcessBus::new();
        let mode = shared(&bus).await;
        let first = Instance::start(&bus, 1, &mode, map(6)).await;
        let second = Instance::start(&bus, 2, &mode, map(6)).await;
        let mut third = None;

        let start = Instant::now();
        while start.elapsed() < TTL * 12 {
            if third.is_none() && start.elapsed() >= TTL * 5 {
                let halves = (first.served().len(), second.served().len());
                assert_eq!(halves, (3, 3), "two multis split six partitions evenly");
                third = Some(Instance::start(&bus, 3, &mode, map(6)).await);
            }
            let mut seen = BTreeSet::new();
            let all = [Some(&first), Some(&second), third.as_ref()];
            for partition in all.into_iter().flatten().flat_map(Instance::served) {
                assert!(seen.insert(partition), "{partition:?} served twice");
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        let third = third.unwrap();
        let shares: Vec<_> = [&first, &second, &third]
            .map(|one| one.served().len())
            .into();
        assert_eq!(shares, [2, 2, 2]);
        let forgotten =
            first.forgotten.lock().unwrap().len() + second.forgotten.lock().unwrap().len();
        assert!(
            forgotten >= 2,
            "each partition handed to the third is forgotten by its old owner"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_dead_multis_partitions_move_to_the_other_within_the_failover_budget() {
        let bus = InProcessBus::new();
        let mode = shared(&bus).await;
        let mut doomed = Instance::start(&bus, 1, &mode, map(4)).await;
        let survivor = Instance::start(&bus, 2, &mode, map(4)).await;
        tokio::time::sleep(TTL * 5).await;
        assert_eq!((doomed.served().len(), survivor.served().len()), (2, 2));

        doomed.kill();
        let died = Instant::now();
        while survivor.served().len() < 4 {
            assert!(
                died.elapsed() < FAILOVER_BUDGET,
                "still {:?}",
                survivor.served()
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_multi_that_stalled_never_takes_the_lease_of_its_restarted_self() {
        let bus = InProcessBus::new();
        let Mode::Shared { leases, .. } = shared(&bus).await else {
            unreachable!("shared above");
        };
        let owners = [1, 1].map(|id| owner_name(broker(&bus, id).identity()));
        let [stalled, restarted] = owners;
        let old = leases.acquire("lease.mail.0", &stalled).await.unwrap();
        let mut old = old.unwrap();

        // Its last renewal hangs, and the lease runs out before the process wakes again.
        leases.set_delay(TTL);
        let hung = tokio::time::timeout(TTL / 6, leases.renew(&mut old)).await;
        assert!(hung.is_err());
        leases.set_delay(Duration::ZERO);
        tokio::time::sleep(TTL).await;
        let new = leases.acquire("lease.mail.0", &restarted).await.unwrap();
        let mut new = new.unwrap();

        let woken = leases.renew(&mut old).await;

        assert!(matches!(woken, Err(KvError::Conflict)), "{woken:?}");
        leases.renew(&mut new).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_replicated_service_is_served_by_every_multi_at_once_without_a_lease() {
        let bus = InProcessBus::new();
        let mode = shared(&bus).await;
        let map = PartitionMap::ALL_IN_ONE;
        let mut first = Instance::running(&bus, 1, &mode, map, MultiService::Mp).await;
        let second = Instance::running(&bus, 2, &mode, map, MultiService::Mp).await;

        let region = BTreeSet::from([PartitionMap::REGION]);
        assert_eq!(
            (first.served(), second.served()),
            (region.clone(), region.clone())
        );
        first
            .owned
            .check(MultiService::Mp, PartitionMap::REGION)
            .unwrap();

        tokio::time::sleep(TTL * 5).await;
        assert_eq!(
            (first.served(), second.served()),
            (region.clone(), region.clone())
        );
        let Mode::Shared { leases, .. } = &mode else {
            unreachable!("shared above");
        };
        assert!(leases.scan("lease.mp.").await.unwrap().is_empty());

        first.kill();
        tokio::time::sleep(TTL).await;
        assert_eq!(
            second.served(),
            region,
            "a dead copy takes nothing from the other"
        );
    }
}
