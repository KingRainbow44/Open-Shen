//! Which partitions of each service this multi serves, held by lease.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use bytes::Bytes;
use open_shen_transport::kv::{Kv, KvConfigError, KvError, LeaseEvent, Leases, StateKv, Tenure};
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::{Broker, Region};
use tokio::sync::mpsc;
use tokio::task::{AbortHandle, Id, JoinError, JoinSet};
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

    pub(crate) fn owned(&self, map: PartitionMap) -> Owned {
        let state = match self {
            Self::Static => None,
            Self::Shared { state, .. } => Some(state.clone()),
        };

        Owned { map, state, held: Arc::default() }
    }

    /// `pinned` empty contends for all of `map`.
    pub(crate) fn leases(
        &self,
        service: MultiService,
        owner: &str,
        map: PartitionMap,
        pinned: &[Partition],
    ) -> Result<Leases, KvConfigError> {
        let leases = match self {
            Self::Static => Leases::local(map),
            Self::Shared { leases, state } => {
                Leases::shared(leases.clone(), state.clone(), service.label(), owner, map)?
            }
        };

        Ok(leases.pin(pinned))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FenceError {
    #[error("this multi doesn't hold the partition")]
    NotHeld,
    #[error("lease state: {0}")]
    State(#[from] KvError),
}

/// The tenure of every partition served here, which each state write is checked against.
#[derive(Clone)]
pub(crate) struct Owned {
    map: PartitionMap,
    state: Option<StateKv>,
    held: Arc<Mutex<BTreeMap<(MultiService, Partition), Tenure>>>,
}

impl Owned {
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
        let owned = Mode::Static.owned(map);
        for &(service, partition) in held {
            owned.hold(service, partition, Tenure::LOCAL);
        }

        owned
    }

    pub(crate) fn map(&self) -> PartitionMap {
        self.map
    }

    fn held(&self) -> std::sync::MutexGuard<'_, BTreeMap<(MultiService, Partition), Tenure>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn hold(&self, service: MultiService, partition: Partition, tenure: Tenure) {
        self.held().insert((service, partition), tenure);
    }

    fn release(&self, service: MultiService, partition: Partition) {
        self.held().remove(&(service, partition));
    }

    /// Fails once the partition moved, here or, on shared leases, at its fence.
    pub(crate) async fn check(
        &self,
        service: MultiService,
        partition: Partition,
    ) -> Result<(), FenceError> {
        let tenure = self.held().get(&(service, partition)).cloned();
        let tenure = tenure.ok_or(FenceError::NotHeld)?;
        let Some(state) = &self.state else {
            return Ok(());
        };

        // A fenced put fails once a newer owner took over, so a stale owner never reaches dbgate.
        let key = format!("write.{}.{}", service.label(), partition.0);
        state.put(&key, Bytes::new(), &tenure).await?;

        Ok(())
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
            LeaseEvent::Won { partition, tenure } => self.win(partition, tenure).await,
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

    async fn win(&mut self, partition: Partition, tenure: Tenure) -> Result<(), MultiError> {
        self.lose(partition);
        self.owned.hold(self.service, partition, tenure);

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

fn partition_of(event: &LeaseEvent) -> Partition {
    match event {
        LeaseEvent::Won { partition, .. } | LeaseEvent::Lost { partition } => *partition,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::num::NonZeroU16;
    use std::time::Duration;

    use open_shen_transport::{BrokerConfig, Identity, InProcessBus, Scope, ServerId, ServiceKind};
    use tokio::task::JoinHandle;
    use tokio::time::Instant;
    use tokio_util::sync::CancellationToken;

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
        runner: JoinHandle<()>,
        follower: JoinHandle<(MultiService, Partition)>,
    }

    impl Instance {
        fn start(bus: &InProcessBus, id: u32, mode: &Mode, map: PartitionMap) -> Self {
            Self::on(&broker(bus, id), mode, map)
        }

        fn on(broker: &Broker, mode: &Mode, map: PartitionMap) -> Self {
            let id = broker.identity().id.get();
            let owned = mode.owned(map);
            let owner = format!("multi-{id}");
            let leases = mode.leases(MultiService::Mail, &owner, map, &[]).unwrap();
            let (sender, events) = mpsc::unbounded_channel();
            let runner = tokio::spawn(leases.run(sender, CancellationToken::new()));
            let (served, forgotten) = (Partitions::default(), Partitions::default());
            let hooks = recording(&served, &forgotten);
            let follower = Follower::new(broker, MultiService::Mail, &owned, hooks);
            let follower = tokio::spawn(follower.run(events));

            Self { owned, served, forgotten, runner, follower }
        }

        fn served(&self) -> BTreeSet<Partition> {
            self.served.lock().unwrap().clone()
        }

        /// Dies without releasing anything, as a killed or frozen process does.
        fn kill(&self) {
            self.runner.abort();
            self.follower.abort();
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_all_in_one_owns_statically_and_serves_every_partition_at_once() {
        let bus = InProcessBus::new();
        let mode = Mode::open(&broker(&bus, 1), &region()).await.unwrap();
        assert!(matches!(mode, Mode::Static));

        let lone = Instance::start(&bus, 1, &mode, PartitionMap::ALL_IN_ONE);
        tokio::time::sleep(Duration::from_millis(1)).await;

        assert_eq!(lone.served(), BTreeSet::from([PartitionMap::REGION]));
        let checked = lone.owned.check(MultiService::Mail, PartitionMap::REGION);
        checked.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn two_multis_split_the_partitions_and_a_third_takes_its_share_never_serving_one_twice() {
        let bus = InProcessBus::new();
        let mode = shared(&bus).await;
        let first = Instance::start(&bus, 1, &mode, map(6));
        let second = Instance::start(&bus, 2, &mode, map(6));
        let mut third = None;

        let start = Instant::now();
        while start.elapsed() < TTL * 12 {
            if third.is_none() && start.elapsed() >= TTL * 5 {
                let halves = (first.served().len(), second.served().len());
                assert_eq!(halves, (3, 3), "two multis split six partitions evenly");
                third = Some(Instance::start(&bus, 3, &mode, map(6)));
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
        let doomed = Instance::start(&bus, 1, &mode, map(4));
        let survivor = Instance::start(&bus, 2, &mode, map(4));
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
    async fn a_stale_owners_writes_are_fenced_once_another_multi_took_its_partitions() {
        let bus = InProcessBus::new();
        let mode = shared(&bus).await;
        let stale = Instance::start(&bus, 1, &mode, map(2));
        tokio::time::sleep(TTL * 3).await;
        assert_eq!(stale.served().len(), 2);
        stale
            .owned
            .check(MultiService::Mail, Partition(1))
            .await
            .unwrap();

        stale.kill();
        let next = Instance::start(&bus, 2, &mode, map(2));
        tokio::time::sleep(TTL * 4).await;
        assert_eq!(next.served().len(), 2);

        let refused = stale.owned.check(MultiService::Mail, Partition(1)).await;
        assert!(
            matches!(refused, Err(FenceError::State(KvError::Fenced))),
            "{refused:?}"
        );
        next.owned
            .check(MultiService::Mail, Partition(1))
            .await
            .unwrap();
        let other = next.owned.check(MultiService::Social, Partition(1)).await;
        assert!(matches!(other, Err(FenceError::NotHeld)), "{other:?}");
    }

    /// A NATS broker in its own region, with JetStream in domain `hub` as CI starts it.
    async fn nats_broker(region: &str, id: u32) -> Broker {
        let url = std::env::var("OPEN_SHEN_TEST_JETSTREAM_URL").expect("JetStream URL set");
        let scope = Scope::Region(Region::new(region).unwrap());
        let identity = Identity::new(scope, ServiceKind::Multi, ServerId::new(id).unwrap());
        let text =
            format!("kind = \"nats\"\n[nats]\nurls = [\"{url}\"]\njetstream_domain = \"hub\"\n");
        let config: BrokerConfig = toml::from_str(&text).unwrap();

        Broker::connect(&config, identity.unwrap()).await.unwrap()
    }

    #[tokio::test]
    #[ignore = "needs a JetStream server at OPEN_SHEN_TEST_JETSTREAM_URL"]
    async fn a_stale_owners_writes_are_fenced_on_jetstream() {
        const SHORT: Duration = Duration::from_secs(2);
        let region = format!("fence{}", std::process::id());
        let (first, second) = (nats_broker(&region, 1).await, nats_broker(&region, 2).await);
        let leases = Kv::open(&first, &format!("{region}_multi_leases"), Some(SHORT)).await;
        let state = StateKv::open(&first, &format!("{region}_multi_state")).await;
        let mode = Mode::Shared { leases: leases.unwrap(), state: state.unwrap() };

        let stale = Instance::on(&first, &mode, map(2));
        tokio::time::sleep(SHORT * 4).await;
        assert_eq!(stale.served().len(), 2);
        stale
            .owned
            .check(MultiService::Mail, Partition(1))
            .await
            .unwrap();

        stale.kill();
        let next = Instance::on(&second, &mode, map(2));
        tokio::time::sleep(SHORT * 6).await;
        assert_eq!(next.served().len(), 2);

        let refused = stale.owned.check(MultiService::Mail, Partition(1)).await;
        assert!(
            matches!(refused, Err(FenceError::State(KvError::Fenced))),
            "{refused:?}"
        );
        next.owned
            .check(MultiService::Mail, Partition(1))
            .await
            .unwrap();
    }
}
