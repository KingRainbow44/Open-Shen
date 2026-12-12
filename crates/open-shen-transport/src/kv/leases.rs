use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::future::join_all;
use tokio::sync::{Notify, mpsc};
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use crate::kv::lease::{Lease, Tenure};
use crate::kv::{Kv, KvConfigError, KvError, Revision, StateKv, check_key};
use crate::multi::{Partition, PartitionMap};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeaseEvent {
    /// Write the partition's state with `put_fenced` under this tenure.
    Won {
        partition: Partition,
        tenure: Tenure,
    },
    /// Stop serving it at once: another instance may win it one ttl from now.
    Lost { partition: Partition },
}

/// Which partitions of one service this instance serves.
pub struct Leases {
    kind: Kind,
}

enum Kind {
    Local(Vec<Partition>),
    Shared(Box<Shared>),
}

struct Shared {
    leases: Kv,
    state: StateKv,
    ttl: Duration,
    owner: String,
    lease_prefix: String,
    member_prefix: String,
    map: PartitionMap,
    /// Claims only these, all of them, and stays out of the member count.
    pinned: Option<BTreeSet<Partition>>,
}

struct State {
    held: BTreeMap<Partition, Held>,
    member: Option<Lease>,
    members: Members,
    tick: u64,
}

struct Held {
    lease: Lease,
    tenure: Tenure,
    /// Counted in ticks, so a slow round trip can't push the grace one tick later.
    acquired: u64,
    renewed: Instant,
    serving: bool,
}

/// The live member count, acted on only once it has held still for one ttl.
struct Members {
    live: usize,
    since: u64,
}

enum Renewed {
    Kept,
    Lost,
    /// Renewed, but the deadline already passed and the partition was given up.
    Late,
}

/// Renewals per ttl; the grace and the member count's settling both last this many ticks.
const TICKS_PER_TTL: u32 = 3;

/// Claims in flight at once, so 64 partitions don't queue behind each other.
const CLAIM_FAN_OUT: usize = 16;

/// The receiver hung up, so nobody acts on what we win or lose.
struct Closed;

/// The served partitions and their deadlines, shared by the renew loop and the deadline guard.
struct Serving {
    events: mpsc::UnboundedSender<LeaseEvent>,
    deadlines: Mutex<BTreeMap<Partition, Instant>>,
    added: Notify,
}

impl Leases {
    /// Every partition, won at once and never lost: nothing else can serve them.
    pub fn local(map: PartitionMap) -> Self {
        Self { kind: Kind::Local(map.all().collect()) }
    }

    /// Contends for `map`'s partitions with every other `owner` of `service` on `leases`.
    pub fn shared(
        leases: Kv,
        state: StateKv,
        service: &str,
        owner: &str,
        map: PartitionMap,
    ) -> Result<Self, KvConfigError> {
        let ttl = leases.ttl().ok_or(KvConfigError::NoTtl)?;
        for segment in [service, owner] {
            if segment.contains('.') || check_key(segment).is_err() {
                return Err(KvConfigError::InvalidName(segment.to_owned()));
            }
        }

        Ok(Self {
            kind: Kind::Shared(Box::new(Shared {
                leases,
                state,
                ttl,
                owner: owner.to_owned(),
                lease_prefix: format!("lease.{service}."),
                member_prefix: format!("member.{service}."),
                map,
                pinned: None,
            })),
        })
    }

    /// Only ever serves `pinned`, outside every unpinned instance's share; empty pins nothing.
    pub fn pin(mut self, pinned: &[Partition]) -> Self {
        if pinned.is_empty() {
            return self;
        }

        match &mut self.kind {
            Kind::Local(partitions) => partitions.retain(|partition| pinned.contains(partition)),
            Kind::Shared(shared) => shared.pinned = Some(pinned.iter().copied().collect()),
        }

        self
    }

    /// Claims its share, renews it every ttl / 3 until `stop`, then releases what it holds.
    pub async fn run(self, events: mpsc::UnboundedSender<LeaseEvent>, stop: CancellationToken) {
        match self.kind {
            Kind::Local(partitions) => {
                for partition in partitions {
                    let won = LeaseEvent::Won { partition, tenure: Tenure::LOCAL };
                    if events.send(won).is_err() {
                        return;
                    }
                }

                stop.cancelled().await;
            }
            Kind::Shared(shared) => (*shared).run(events, stop).await,
        }
    }
}

impl Shared {
    async fn run(self, events: mpsc::UnboundedSender<LeaseEvent>, stop: CancellationToken) {
        let serving = Serving::new(events);
        let mut state = State {
            held: BTreeMap::new(),
            member: None,
            members: Members { live: 0, since: 0 },
            tick: 0,
        };

        let work = async {
            let mut ticks = tokio::time::interval(self.ttl / TICKS_PER_TTL);
            ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                ticks.tick().await;
                if self.tick(&mut state, &serving).await.is_err() {
                    return;
                }
            }
        };

        // The guard runs beside the work, so a hung JetStream call can't keep a partition served.
        tokio::select! {
            () = stop.cancelled() => {}
            () = work => {}
            () = serving.guard() => {}
        }

        self.release_all(state).await;
    }

    async fn tick(&self, state: &mut State, serving: &Serving) -> Result<(), Closed> {
        state.tick += 1;
        self.renew_held(&mut state.held, serving).await?;
        self.serve_after_grace(&mut state.held, state.tick, serving)?;

        let budget = self.ttl / 6;
        let rest = async {
            self.drop_fenced_out(&mut state.held, serving).await?;
            if let Some(pinned) = &self.pinned {
                self.claim(&mut state.held, pinned.len(), state.tick).await;
                return Ok(());
            }
            self.keep_member(&mut state.member).await;
            self.balance(state, serving).await
        };

        tokio::time::timeout(budget, rest).await.unwrap_or(Ok(()))
    }

    /// Renews every held lease at once; one that fails or times out never holds up the rest.
    async fn renew_held(
        &self,
        held: &mut BTreeMap<Partition, Held>,
        serving: &Serving,
    ) -> Result<(), Closed> {
        let budget = self.ttl / 6;
        let renewals = held.iter_mut().map(|(&partition, entry)| async move {
            let sent = Instant::now();
            let renewed = tokio::time::timeout(budget, self.leases.renew(&mut entry.lease)).await;
            let renewed = renewed.unwrap_or(Err(KvError::TimedOut(budget)));
            let verdict = self.judge(partition, entry, sent, renewed, serving);

            (partition, verdict)
        });

        let mut closed = false;
        let mut given_up = Vec::new();
        for (partition, verdict) in join_all(renewals).await {
            match verdict {
                Ok(Renewed::Kept) => {}
                Ok(Renewed::Lost) => given_up.push((partition, false)),
                Ok(Renewed::Late) => given_up.push((partition, true)),
                Err(Closed) => closed = true,
            }
        }

        for (partition, still_ours) in given_up {
            let entry = held.remove(&partition).expect("listed from the held map");
            if still_ours && let Err(error) = self.leases.release(entry.lease).await {
                debug!("late lease on {partition:?} not released, it expires instead: {error}");
            }
        }

        if closed { Err(Closed) } else { Ok(()) }
    }

    fn judge(
        &self,
        partition: Partition,
        entry: &mut Held,
        sent: Instant,
        renewed: Result<(), KvError>,
        serving: &Serving,
    ) -> Result<Renewed, Closed> {
        match renewed {
            Ok(()) => {
                entry.renewed = sent;
                if entry.serving && !serving.extend(partition, sent + self.ttl / 2) {
                    return Ok(Renewed::Late);
                }

                Ok(Renewed::Kept)
            }
            Err(KvError::Conflict) => {
                serving.lose(partition)?;

                Ok(Renewed::Lost)
            }
            Err(error) if Instant::now() - entry.renewed >= self.ttl / 2 => {
                warn!(
                    "lease {} not renewed for half its ttl: {error}",
                    entry.lease.key()
                );
                serving.lose(partition)?;

                Ok(Renewed::Lost)
            }
            Err(error) => {
                debug!("lease {} not renewed yet: {error}", entry.lease.key());

                Ok(Renewed::Kept)
            }
        }
    }

    /// A new owner waits one ttl, by which time a fenced old one has stopped serving.
    fn serve_after_grace(
        &self,
        held: &mut BTreeMap<Partition, Held>,
        tick: u64,
        serving: &Serving,
    ) -> Result<(), Closed> {
        let now = Instant::now();
        for (&partition, entry) in held {
            let deadline = entry.renewed + self.ttl / 2;
            let waited = tick - entry.acquired >= u64::from(TICKS_PER_TTL);
            if !entry.serving && waited && deadline > now {
                entry.serving = true;
                serving.win(partition, entry.tenure.clone(), deadline)?;
            }
        }

        Ok(())
    }

    /// Drops every partition whose fence moved: a recreated bucket, or a stale owner took over.
    async fn drop_fenced_out(
        &self,
        held: &mut BTreeMap<Partition, Held>,
        serving: &Serving,
    ) -> Result<(), Closed> {
        if held.is_empty() {
            return Ok(());
        }
        let incarnation = match self.state.incarnation().await {
            Ok(incarnation) => incarnation,
            Err(error) => {
                debug!("state bucket not checked for recreation: {error}");
                return Ok(());
            }
        };
        let prefix = format!("fence.{incarnation}.{}", self.lease_prefix);
        let fences: BTreeMap<String, Revision> = match self.state.scan(&prefix).await {
            Ok(entries) => entries
                .into_iter()
                .map(|entry| (entry.key, entry.revision))
                .collect(),
            Err(error) => {
                debug!("fences under {prefix} not listed: {error}");
                return Ok(());
            }
        };

        let fenced_out: Vec<Partition> = held
            .iter()
            .filter(|(_, entry)| !entry.tenure.is_current(incarnation, &fences))
            .map(|(&partition, _)| partition)
            .collect();
        for partition in fenced_out {
            warn!("fence of {partition:?} moved under us, claiming it again");
            let entry = held.remove(&partition).expect("listed from the held map");
            serving.lose(partition)?;
            if let Err(error) = self.leases.release(entry.lease).await {
                debug!("lease on {partition:?} not released, it expires instead: {error}");
            }
        }

        Ok(())
    }

    /// Our member key, so every instance counts the live ones and takes `count / live`.
    async fn keep_member(&self, member: &mut Option<Lease>) {
        if let Some(lease) = member {
            match self.leases.renew(lease).await {
                Ok(()) => return,
                Err(error) => debug!("member key {} not renewed: {error}", lease.key()),
            }
        }

        let key = format!("{}{}", self.member_prefix, self.owner);
        *member = match self.leases.acquire(&key, &self.owner).await {
            Ok(lease) => lease,
            Err(error) => {
                debug!("member key {key} not written: {error}");
                None
            }
        };
    }

    async fn balance(&self, state: &mut State, serving: &Serving) -> Result<(), Closed> {
        let live = match self.leases.scan(&self.member_prefix).await {
            Ok(members) => members.len().max(1),
            Err(error) => {
                debug!("members of {} not listed: {error}", self.member_prefix);
                return Ok(());
            }
        };
        let Some(live) = state.members.settled(live, state.tick) else {
            return Ok(());
        };
        let share = usize::from(self.map.count()).div_ceil(live);

        let held = &mut state.held;
        if held.len() < share {
            self.claim(held, share, state.tick).await;
        }
        while held.len() > share {
            let newest = held.iter().max_by_key(|(_, entry)| entry.acquired);
            let newest = *newest.expect("over its share, so not empty").0;
            let entry = held.remove(&newest).expect("found in the held map");
            serving.lose(newest)?;
            if let Err(error) = self.leases.release(entry.lease).await {
                debug!("lease on {newest:?} not released, it expires instead: {error}");
            }
        }

        Ok(())
    }

    /// Claims a few at a time; one the budget cuts short leaves its lease to expire.
    async fn claim(&self, held: &mut BTreeMap<Partition, Held>, share: usize, tick: u64) {
        let taken: BTreeSet<String> = match self.leases.scan(&self.lease_prefix).await {
            Ok(leases) => leases.into_iter().map(|entry| entry.key).collect(),
            Err(error) => {
                debug!("leases of {} not listed: {error}", self.lease_prefix);
                return;
            }
        };

        let free = self.map.all().filter(|partition| {
            let allowed = self
                .pinned
                .as_ref()
                .is_none_or(|pinned| pinned.contains(partition));
            allowed && !held.contains_key(partition) && !taken.contains(&self.lease_key(*partition))
        });
        let wanted: Vec<Partition> = free.take(share.saturating_sub(held.len())).collect();
        let claims = futures_util::stream::iter(wanted)
            .map(|partition| self.claim_one(partition, tick))
            .buffer_unordered(CLAIM_FAN_OUT);
        let claimed: Vec<_> = claims.collect().await;

        for (partition, entry) in claimed.into_iter().flatten() {
            held.insert(partition, entry);
        }
    }

    async fn claim_one(&self, partition: Partition, tick: u64) -> Option<(Partition, Held)> {
        let key = self.lease_key(partition);
        let sent = Instant::now();
        let mut lease = match self.leases.acquire(&key, &self.owner).await {
            Ok(lease) => lease?,
            Err(error) => {
                debug!("lease {key} not acquired: {error}");
                return None;
            }
        };
        let tenure = match self.state.take_over(&self.leases, &mut lease).await {
            Ok(tenure) => tenure,
            Err(error) => {
                debug!("fence of {key} not taken over: {error}");
                if let Err(error) = self.leases.release(lease).await {
                    debug!("lease {key} not released, it expires instead: {error}");
                }
                return None;
            }
        };

        let entry = Held {
            lease,
            tenure,
            acquired: tick,
            renewed: sent,
            serving: false,
        };

        Some((partition, entry))
    }

    fn lease_key(&self, partition: Partition) -> String {
        format!("{}{}", self.lease_prefix, partition.0)
    }

    async fn release_all(&self, state: State) {
        let leases = state.held.into_values().map(|entry| entry.lease);
        let releases = leases
            .chain(state.member)
            .map(|lease| self.leases.release(lease));
        for released in join_all(releases).await {
            if let Err(error) = released {
                debug!("lease not released on stop, it expires instead: {error}");
            }
        }
    }
}

impl Members {
    /// `None` for one ttl after the count grows; a drop acts at once, the leaver expires anyway.
    fn settled(&mut self, live: usize, tick: u64) -> Option<usize> {
        if live > self.live {
            self.since = tick;
        }
        self.live = live;

        (tick - self.since >= u64::from(TICKS_PER_TTL)).then_some(live)
    }
}

impl Serving {
    fn new(events: mpsc::UnboundedSender<LeaseEvent>) -> Self {
        Self {
            events,
            deadlines: Mutex::default(),
            added: Notify::new(),
        }
    }

    fn deadlines(&self) -> MutexGuard<'_, BTreeMap<Partition, Instant>> {
        self.deadlines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn win(&self, partition: Partition, tenure: Tenure, deadline: Instant) -> Result<(), Closed> {
        let mut deadlines = self.deadlines();
        deadlines.insert(partition, deadline);
        self.events
            .send(LeaseEvent::Won { partition, tenure })
            .map_err(|_| Closed)?;
        self.added.notify_one();

        Ok(())
    }

    /// False once the guard has already given the partition up.
    fn extend(&self, partition: Partition, deadline: Instant) -> bool {
        match self.deadlines().get_mut(&partition) {
            Some(current) => {
                *current = deadline.max(*current);
                true
            }
            None => false,
        }
    }

    fn lose(&self, partition: Partition) -> Result<(), Closed> {
        if self.deadlines().remove(&partition).is_none() {
            return Ok(());
        }

        self.events
            .send(LeaseEvent::Lost { partition })
            .map_err(|_| Closed)
    }

    /// Gives up each partition at its deadline, even while every JetStream call hangs.
    async fn guard(&self) {
        loop {
            let Ok(next) = self.expire() else {
                return;
            };
            match next {
                Some(deadline) => tokio::select! {
                    () = tokio::time::sleep_until(deadline) => {}
                    () = self.added.notified() => {}
                },
                None => self.added.notified().await,
            }
        }
    }

    /// Sends `Lost` for every overdue partition and returns the next deadline.
    fn expire(&self) -> Result<Option<Instant>, Closed> {
        let now = Instant::now();
        let mut deadlines = self.deadlines();
        let overdue: Vec<Partition> = deadlines
            .iter()
            .filter(|(_, deadline)| **deadline <= now)
            .map(|(&partition, _)| partition)
            .collect();
        for partition in overdue {
            deadlines.remove(&partition);
            warn!("lease on {partition:?} not renewed by its deadline, no longer served");
            self.events
                .send(LeaseEvent::Lost { partition })
                .map_err(|_| Closed)?;
        }

        Ok(deadlines.values().min().copied())
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;

    use open_shen_protobuf::Message;
    use tokio::task::JoinHandle;

    use super::*;
    use crate::kv::BucketKind;
    use crate::kv::memory::MemoryKv;
    use crate::proto::LeaseBin;

    const TTL: Duration = Duration::from_secs(3);

    struct Buckets {
        leases: MemoryKv,
        state: MemoryKv,
    }

    impl Buckets {
        fn new() -> Self {
            Self {
                leases: MemoryKv::new(BucketKind::Plain(Some(TTL))),
                state: MemoryKv::new(BucketKind::State),
            }
        }

        fn leases(&self) -> Kv {
            Kv::memory(self.leases.clone())
        }

        fn state(&self) -> StateKv {
            StateKv::memory(self.state.clone())
        }
    }

    fn map(count: u16) -> PartitionMap {
        PartitionMap::new(NonZeroU16::new(count).unwrap())
    }

    struct Instance {
        events: mpsc::UnboundedReceiver<LeaseEvent>,
        serving: BTreeMap<Partition, Tenure>,
        stop: CancellationToken,
        task: JoinHandle<()>,
    }

    impl Instance {
        fn start(leases: Leases) -> Self {
            let (sender, events) = mpsc::unbounded_channel();
            let stop = CancellationToken::new();
            let task = tokio::spawn(leases.run(sender, stop.clone()));

            Self { events, serving: BTreeMap::new(), stop, task }
        }

        fn shared(buckets: &Buckets, owner: &str, count: u16) -> Self {
            let leases =
                Leases::shared(buckets.leases(), buckets.state(), "mail", owner, map(count));

            Self::start(leases.unwrap())
        }

        fn serving(&mut self) -> &BTreeMap<Partition, Tenure> {
            while let Ok(event) = self.events.try_recv() {
                match event {
                    LeaseEvent::Won { partition, tenure } => {
                        let twice = self.serving.insert(partition, tenure);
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
    async fn local_leases_win_every_partition_at_once_with_the_local_tenure() {
        let mut local = Instance::start(Leases::local(map(4)));

        tokio::time::sleep(Duration::from_millis(1)).await;

        let tenures: Vec<_> = local.serving().values().cloned().collect();
        assert_eq!(tenures, [Tenure::LOCAL; 4]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_lone_instance_serves_every_partition_only_after_settling_and_the_grace() {
        let mut lone = Instance::shared(&Buckets::new(), "multi-1", 4);

        tokio::time::sleep(TTL * 3 / 2).await;
        assert!(lone.serving().is_empty());

        tokio::time::sleep(TTL * 2).await;
        assert_eq!(lone.serving().len(), 4);
    }

    #[tokio::test(start_paused = true)]
    async fn a_joining_instance_takes_its_share_and_nothing_is_served_twice() {
        let buckets = Buckets::new();
        let mut first = Instance::shared(&buckets, "multi-1", 4);
        tokio::time::sleep(TTL * 3).await;
        assert_eq!(first.serving().len(), 4);

        let mut second = Instance::shared(&buckets, "multi-2", 4);
        tokio::time::sleep(TTL * 4).await;

        let first: BTreeSet<_> = first.serving().keys().copied().collect();
        let second: BTreeSet<_> = second.serving().keys().copied().collect();
        assert_eq!((first.len(), second.len()), (2, 2));
        assert!(first.is_disjoint(&second));
    }

    #[tokio::test(start_paused = true)]
    async fn a_pinned_instance_serves_only_its_pin_and_leaves_the_rest_to_the_others() {
        let buckets = Buckets::new();
        let pinned = Leases::shared(buckets.leases(), buckets.state(), "mail", "multi-1", map(4));
        let mut pinned = Instance::start(pinned.unwrap().pin(&[Partition(2)]));
        let mut rest = Instance::shared(&buckets, "multi-2", 4);

        tokio::time::sleep(TTL * 4).await;

        let pinned: Vec<_> = pinned.serving().keys().copied().collect();
        let rest: Vec<_> = rest.serving().keys().copied().collect();
        assert_eq!(pinned, [Partition(2)]);
        assert_eq!(rest, [Partition(0), Partition(1), Partition(3)]);
    }

    #[tokio::test(start_paused = true)]
    async fn pinned_local_leases_win_only_the_pin_and_an_empty_pin_wins_everything() {
        let mut pinned = Instance::start(Leases::local(map(4)).pin(&[Partition(1), Partition(3)]));
        let mut every = Instance::start(Leases::local(map(2)).pin(&[]));

        tokio::time::sleep(Duration::from_millis(1)).await;

        let pinned: Vec<_> = pinned.serving().keys().copied().collect();
        assert_eq!(pinned, [Partition(1), Partition(3)]);
        assert_eq!(every.serving().len(), 2);
    }

    /// How many lease keys each owner holds right now, served or still in its grace.
    async fn held_by_owner(kv: &Kv) -> BTreeMap<String, usize> {
        let mut held = BTreeMap::new();
        for entry in kv.scan("lease.mail.").await.unwrap() {
            let lease = LeaseBin::decode(&entry.value).unwrap();
            *held.entry(lease.owner).or_default() += 1;
        }

        held
    }

    #[tokio::test(start_paused = true)]
    async fn instances_started_together_never_claim_more_than_their_share() {
        let buckets = Buckets::new();
        let mut first = Instance::shared(&buckets, "multi-1", 4);
        let mut second = Instance::shared(&buckets, "multi-2", 4);

        for _ in 0..36 {
            tokio::time::sleep(TTL / 6).await;
            let held = held_by_owner(&buckets.leases()).await;
            assert!(held.values().all(|&count| count <= 2), "{held:?}");
        }

        assert_eq!((first.serving().len(), second.serving().len()), (2, 2));
    }

    #[tokio::test(start_paused = true)]
    async fn a_dead_instance_partitions_move_to_the_survivor_with_higher_terms() {
        let buckets = Buckets::new();
        let mut survivor = Instance::shared(&buckets, "multi-1", 4);
        let mut dead = Instance::shared(&buckets, "multi-2", 4);
        tokio::time::sleep(TTL * 4).await;
        survivor.serving();
        let orphaned = dead.serving().clone();
        assert_eq!(orphaned.len(), 2);

        dead.task.abort();
        tokio::time::sleep(TTL * 5).await;

        let serving = survivor.serving();
        assert_eq!(serving.len(), 4);
        for (partition, old) in orphaned {
            assert!(serving[&partition].term() > old.term(), "{partition:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_dead_instance_partitions_are_served_again_within_two_and_a_half_ttls() {
        let buckets = Buckets::new();
        let mut survivor = Instance::shared(&buckets, "multi-1", 4);
        let dead = Instance::shared(&buckets, "multi-2", 4);
        tokio::time::sleep(TTL * 4).await;
        assert_eq!(survivor.serving().len(), 2);

        dead.task.abort();
        let died = Instant::now();
        while survivor.serving().len() < 4 {
            tokio::time::sleep(TTL / 30).await;
        }

        let failover = died.elapsed();
        assert!(failover <= TTL * 5 / 2, "{failover:?}");
    }

    /// A stale owner bumped our fence: we stop serving and claim it again under a newer term.
    #[tokio::test(start_paused = true)]
    async fn a_partition_whose_fence_moved_is_lost_and_claimed_again() {
        let buckets = Buckets::new();
        let mut owner = Instance::shared(&buckets, "multi-1", 4);
        tokio::time::sleep(TTL * 3).await;
        let old = owner.serving()[&Partition(0)].clone();

        let fence = buckets
            .state
            .get("fence.0.lease.mail.0")
            .await
            .unwrap()
            .unwrap();
        let moved = buckets
            .state
            .update(&fence.key, fence.value, fence.revision);
        moved.await.unwrap();
        tokio::time::sleep(TTL / 2).await;
        assert!(!owner.serving().contains_key(&Partition(0)));

        tokio::time::sleep(TTL * 3).await;
        let new = owner.serving()[&Partition(0)].clone();
        assert!(new.term() > old.term());
    }

    #[tokio::test(start_paused = true)]
    async fn a_lease_taken_from_under_its_owner_is_lost() {
        let buckets = Buckets::new();
        let kv = buckets.leases();
        let mut owner = Instance::shared(&buckets, "multi-1", 4);
        tokio::time::sleep(TTL * 3).await;
        assert_eq!(owner.serving().len(), 4);

        kv.delete("lease.mail.0", None).await.unwrap();
        let intruder = kv.acquire("lease.mail.0", "multi-2").await.unwrap();
        tokio::time::sleep(TTL / 2).await;

        assert!(intruder.is_some());
        assert!(!owner.serving().contains_key(&Partition(0)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_stalled_store_loses_every_partition_by_half_the_ttl() {
        let buckets = Buckets::new();
        let mut owner = Instance::shared(&buckets, "multi-1", 4);
        tokio::time::sleep(TTL * 3).await;
        assert_eq!(owner.serving().len(), 4);

        buckets.leases.set_delay(Duration::from_secs(3600));
        buckets.state.set_delay(Duration::from_secs(3600));
        tokio::time::sleep(TTL / 2).await;

        assert!(owner.serving().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn slow_renewals_of_many_leases_keep_every_partition_served() {
        let buckets = Buckets::new();
        let mut owner = Instance::shared(&buckets, "multi-1", 64);
        tokio::time::sleep(TTL * 3).await;
        assert_eq!(owner.serving().len(), 64);

        buckets.leases.set_delay(TTL / 10);
        tokio::time::sleep(TTL * 3).await;

        assert_eq!(owner.serving().len(), 64);
    }

    #[tokio::test(start_paused = true)]
    async fn a_lone_instance_claims_many_partitions_despite_slow_round_trips() {
        let buckets = Buckets::new();
        buckets.leases.set_delay(TTL / 200);
        buckets.state.set_delay(TTL / 200);
        let mut lone = Instance::shared(&buckets, "multi-1", 64);

        tokio::time::sleep(TTL * 5 / 2).await;

        assert_eq!(lone.serving().len(), 64);
    }

    #[tokio::test(start_paused = true)]
    async fn stopping_releases_every_lease_so_the_next_instance_skips_the_expiry() {
        let buckets = Buckets::new();
        let first = Instance::shared(&buckets, "multi-1", 4);
        tokio::time::sleep(TTL * 3).await;

        first.stop.cancel();
        first.task.await.unwrap();
        let mut next = Instance::shared(&buckets, "multi-2", 4);
        tokio::time::sleep(TTL * 5 / 2).await;

        assert_eq!(next.serving().len(), 4);
    }
}
