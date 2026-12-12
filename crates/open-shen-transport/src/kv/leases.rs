use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use crate::kv::lease::{Lease, LeaseTerm};
use crate::kv::{Kv, KvError, check_key};
use crate::multi::{Partition, PartitionMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaseEvent {
    Won {
        partition: Partition,
        term: LeaseTerm,
    },
    /// Stop serving it at once: another instance may win it one ttl from now.
    Lost { partition: Partition },
}

/// Which partitions of one service this instance serves.
pub struct Leases {
    kind: Kind,
}

enum Kind {
    Local(PartitionMap),
    Shared(Shared),
}

struct Shared {
    kv: Kv,
    ttl: Duration,
    owner: String,
    lease_prefix: String,
    member_prefix: String,
    map: PartitionMap,
}

#[derive(Default)]
struct State {
    held: BTreeMap<Partition, Held>,
    member: Option<Lease>,
}

struct Held {
    lease: Lease,
    acquired: Instant,
    renewed: Instant,
    serving: bool,
}

/// The receiver hung up, so nobody acts on what we win or lose.
struct Closed;

impl Leases {
    /// Every partition, won at once and never lost: nothing else can serve them.
    pub fn local(map: PartitionMap) -> Self {
        Self { kind: Kind::Local(map) }
    }

    /// Contends for `map`'s partitions with every other `owner` of `service` on `kv`.
    ///
    /// Both names become key segments, so neither may hold a `.`.
    pub fn shared(kv: Kv, service: &str, owner: &str, map: PartitionMap) -> Result<Self, KvError> {
        let ttl = kv.ttl().ok_or(KvError::NoTtl)?;
        for segment in [service, owner] {
            if segment.contains('.') {
                return Err(KvError::InvalidKey(segment.to_owned()));
            }
            check_key(segment)?;
        }

        Ok(Self {
            kind: Kind::Shared(Shared {
                kv,
                ttl,
                owner: owner.to_owned(),
                lease_prefix: format!("lease.{service}."),
                member_prefix: format!("member.{service}."),
                map,
            }),
        })
    }

    /// Claims up to its share of the partitions, renews them every ttl / 3, until `stop`.
    ///
    /// Releases what it holds on the way out.
    pub async fn run(self, events: mpsc::Sender<LeaseEvent>, stop: CancellationToken) {
        match self.kind {
            Kind::Local(map) => {
                for partition in map.all() {
                    let won = LeaseEvent::Won { partition, term: LeaseTerm::LOCAL };
                    if events.send(won).await.is_err() {
                        return;
                    }
                }

                stop.cancelled().await;
            }
            Kind::Shared(shared) => shared.run(events, stop).await,
        }
    }
}

impl Shared {
    async fn run(self, events: mpsc::Sender<LeaseEvent>, stop: CancellationToken) {
        let mut state = State::default();
        let mut ticks = tokio::time::interval(self.ttl / 3);
        loop {
            tokio::select! {
                () = stop.cancelled() => break,
                _ = ticks.tick() => {}
            }

            if self.tick(&mut state, &events).await.is_err() {
                break;
            }
        }

        self.release_all(state).await;
    }

    async fn tick(
        &self,
        state: &mut State,
        events: &mpsc::Sender<LeaseEvent>,
    ) -> Result<(), Closed> {
        let now = Instant::now();
        self.keep_member(&mut state.member).await;
        self.renew_held(&mut state.held, now, events).await?;

        // A new owner waits one ttl, by which time a fenced old one has stopped serving.
        for (&partition, held) in &mut state.held {
            if !held.serving && now - held.acquired >= self.ttl {
                held.serving = true;
                let term = held.lease.term();
                send(events, LeaseEvent::Won { partition, term }).await?;
            }
        }

        self.balance(&mut state.held, now, events).await
    }

    /// Our member key, so every instance counts the live ones and takes `count / live`.
    async fn keep_member(&self, member: &mut Option<Lease>) {
        if let Some(lease) = member {
            match self.kv.renew(lease).await {
                Ok(()) => return,
                Err(error) => debug!("member key {} not renewed: {error}", lease.key()),
            }
        }

        let key = format!("{}{}", self.member_prefix, self.owner);
        *member = match self.kv.acquire(&key, &self.owner).await {
            Ok(lease) => lease,
            Err(error) => {
                debug!("member key {key} not written: {error}");
                None
            }
        };
    }

    async fn renew_held(
        &self,
        held: &mut BTreeMap<Partition, Held>,
        now: Instant,
        events: &mpsc::Sender<LeaseEvent>,
    ) -> Result<(), Closed> {
        let mut lost = Vec::new();
        for (&partition, entry) in held.iter_mut() {
            match self.kv.renew(&mut entry.lease).await {
                Ok(()) => entry.renewed = now,
                Err(KvError::Conflict) => lost.push(partition),
                // Half the ttl gone: stop serving before the key can expire under us.
                Err(error) if now - entry.renewed >= self.ttl / 2 => {
                    warn!(
                        "lease {} not renewed for half its ttl: {error}",
                        entry.lease.key()
                    );
                    lost.push(partition);
                }
                Err(error) => debug!("lease {} not renewed yet: {error}", entry.lease.key()),
            }
        }

        for partition in lost {
            let entry = held.remove(&partition).expect("listed from the held map");
            if entry.serving {
                send(events, LeaseEvent::Lost { partition }).await?;
            }
        }

        Ok(())
    }

    async fn balance(
        &self,
        held: &mut BTreeMap<Partition, Held>,
        now: Instant,
        events: &mpsc::Sender<LeaseEvent>,
    ) -> Result<(), Closed> {
        let live = match self.kv.scan(&self.member_prefix).await {
            Ok(members) => members.len().max(1),
            Err(error) => {
                debug!("members of {} not listed: {error}", self.member_prefix);
                return Ok(());
            }
        };
        let share = usize::from(self.map.count()).div_ceil(live);

        if held.len() < share {
            self.claim(held, share, now).await;
        }
        while held.len() > share {
            let newest = held.iter().max_by_key(|(_, entry)| entry.acquired);
            let newest = *newest.expect("over its share, so not empty").0;
            let entry = held.remove(&newest).expect("found in the held map");
            if entry.serving {
                send(events, LeaseEvent::Lost { partition: newest }).await?;
            }
            if let Err(error) = self.kv.release(entry.lease).await {
                debug!("lease on {newest:?} not released, it expires instead: {error}");
            }
        }

        Ok(())
    }

    async fn claim(&self, held: &mut BTreeMap<Partition, Held>, share: usize, now: Instant) {
        let taken: BTreeSet<String> = match self.kv.scan(&self.lease_prefix).await {
            Ok(leases) => leases.into_iter().map(|entry| entry.key).collect(),
            Err(error) => {
                debug!("leases of {} not listed: {error}", self.lease_prefix);
                return;
            }
        };

        for partition in self.map.all() {
            if held.len() >= share {
                return;
            }
            let key = format!("{}{}", self.lease_prefix, partition.0);
            if held.contains_key(&partition) || taken.contains(&key) {
                continue;
            }

            match self.kv.acquire(&key, &self.owner).await {
                Ok(Some(lease)) => {
                    let entry = Held { lease, acquired: now, renewed: now, serving: false };
                    held.insert(partition, entry);
                }
                Ok(None) => {}
                Err(error) => {
                    debug!("lease {key} not acquired: {error}");
                    return;
                }
            }
        }
    }

    async fn release_all(&self, state: State) {
        let leases = state.held.into_values().map(|entry| entry.lease);
        for lease in leases.chain(state.member) {
            if let Err(error) = self.kv.release(lease).await {
                debug!("lease not released on stop, it expires instead: {error}");
            }
        }
    }
}

async fn send(events: &mpsc::Sender<LeaseEvent>, event: LeaseEvent) -> Result<(), Closed> {
    events.send(event).await.map_err(|_| Closed)
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;

    use tokio::task::JoinHandle;

    use super::*;
    use crate::kv::memory::MemoryKv;

    const TTL: Duration = Duration::from_secs(3);

    fn kv() -> Kv {
        let memory = MemoryKv::default();
        memory.set_ttl(Some(TTL));

        Kv::Memory(memory)
    }

    fn four() -> PartitionMap {
        PartitionMap::new(NonZeroU16::new(4).unwrap())
    }

    struct Instance {
        events: mpsc::Receiver<LeaseEvent>,
        serving: BTreeMap<Partition, LeaseTerm>,
        stop: CancellationToken,
        task: JoinHandle<()>,
    }

    impl Instance {
        fn start(leases: Leases) -> Self {
            let (sender, events) = mpsc::channel(64);
            let stop = CancellationToken::new();
            let task = tokio::spawn(leases.run(sender, stop.clone()));

            Self { events, serving: BTreeMap::new(), stop, task }
        }

        fn shared(kv: &Kv, owner: &str) -> Self {
            Self::start(Leases::shared(kv.clone(), "mail", owner, four()).unwrap())
        }

        fn serving(&mut self) -> &BTreeMap<Partition, LeaseTerm> {
            while let Ok(event) = self.events.try_recv() {
                match event {
                    LeaseEvent::Won { partition, term } => {
                        let twice = self.serving.insert(partition, term);
                        assert_eq!(twice, None, "{partition:?} won while served");
                    }
                    LeaseEvent::Lost { partition } => {
                        let served = self.serving.remove(&partition);
                        assert!(served.is_some(), "{partition:?} lost while not served");
                    }
                }
            }

            &self.serving
        }
    }

    #[tokio::test(start_paused = true)]
    async fn local_leases_win_every_partition_at_once_with_the_local_term() {
        let mut local = Instance::start(Leases::local(four()));

        tokio::time::sleep(Duration::from_millis(1)).await;

        let terms: Vec<_> = local.serving().values().copied().collect();
        assert_eq!(terms, [LeaseTerm::LOCAL; 4]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_lone_instance_serves_every_partition_only_after_the_grace() {
        let mut lone = Instance::shared(&kv(), "multi-1");

        tokio::time::sleep(TTL / 2).await;
        assert!(lone.serving().is_empty());

        tokio::time::sleep(TTL).await;
        assert_eq!(lone.serving().len(), 4);
    }

    #[tokio::test(start_paused = true)]
    async fn a_joining_instance_takes_its_share_and_nothing_is_served_twice() {
        let kv = kv();
        let mut first = Instance::shared(&kv, "multi-1");
        tokio::time::sleep(TTL * 2).await;
        assert_eq!(first.serving().len(), 4);

        let mut second = Instance::shared(&kv, "multi-2");
        tokio::time::sleep(TTL * 3).await;

        let first: BTreeSet<_> = first.serving().keys().copied().collect();
        let second: BTreeSet<_> = second.serving().keys().copied().collect();
        assert_eq!((first.len(), second.len()), (2, 2));
        assert!(first.is_disjoint(&second));
    }

    #[tokio::test(start_paused = true)]
    async fn a_dead_instance_partitions_move_to_the_survivor_with_higher_terms() {
        let kv = kv();
        let mut survivor = Instance::shared(&kv, "multi-1");
        let mut dead = Instance::shared(&kv, "multi-2");
        tokio::time::sleep(TTL * 3).await;
        survivor.serving();
        let orphaned = dead.serving().clone();
        assert_eq!(orphaned.len(), 2);

        dead.task.abort();
        tokio::time::sleep(TTL * 4).await;

        let serving = survivor.serving();
        assert_eq!(serving.len(), 4);
        for (partition, old) in orphaned {
            assert!(serving[&partition] > old, "{partition:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_lease_taken_from_under_its_owner_is_lost() {
        let kv = kv();
        let mut owner = Instance::shared(&kv, "multi-1");
        tokio::time::sleep(TTL * 2).await;
        assert_eq!(owner.serving().len(), 4);

        kv.delete("lease.mail.0", None).await.unwrap();
        let intruder = kv.acquire("lease.mail.0", "multi-2").await.unwrap();
        tokio::time::sleep(TTL / 2).await;

        assert!(intruder.is_some());
        assert!(!owner.serving().contains_key(&Partition(0)));
    }

    #[tokio::test(start_paused = true)]
    async fn stopping_releases_every_lease_so_the_next_instance_skips_the_expiry() {
        let kv = kv();
        let first = Instance::shared(&kv, "multi-1");
        tokio::time::sleep(TTL * 2).await;

        first.stop.cancel();
        first.task.await.unwrap();
        let mut next = Instance::shared(&kv, "multi-2");
        tokio::time::sleep(TTL * 3 / 2).await;

        assert_eq!(next.serving().len(), 4);
    }
}
