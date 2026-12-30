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
use crate::kv::{Kv, KvConfigError, KvError, StateKv, check_key};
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

/// Which partitions of each of its services this instance serves, all held by one runner.
pub struct Leases {
    leases: Kv,
    /// Partition k's fence lives in `states[k % len]`, the bucket its state is written to.
    states: Vec<StateKv>,
    ttl: Duration,
    owner: String,
    services: Vec<Service>,
    /// `member.<owner>.<service>...`: one key per instance, counted per service it names.
    member_key: String,
}

struct Service {
    name: String,
    lease_prefix: String,
    map: PartitionMap,
}

/// A service, by its index in `Leases::services`, and one of its partitions.
type Slot = (usize, Partition);

struct State {
    held: BTreeMap<Slot, Held>,
    member: Option<Lease>,
    members: Vec<Members>,
    tick: u64,
}

struct Held {
    lease: Lease,
    tenure: Tenure,
    /// Counted in ticks, so a slow round trip can't push the grace one tick later.
    acquired: u64,
    claimed: Instant,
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

const LEASE_PREFIX: &str = "lease.";
const MEMBER_PREFIX: &str = "member.";

/// The receiver hung up, so nobody acts on what we win or lose.
struct Closed;

/// The served partitions and their deadlines, shared by the renew loop and the deadline guard.
struct Serving {
    events: Vec<mpsc::UnboundedSender<LeaseEvent>>,
    deadlines: Mutex<BTreeMap<Slot, Instant>>,
    added: Notify,
}

impl Leases {
    /// Contends for each service's map with every other `owner` that runs that service.
    pub fn shared(
        leases: Kv,
        state: StateKv,
        owner: &str,
        services: &[(&str, PartitionMap)],
    ) -> Result<Self, KvConfigError> {
        Self::split(leases, vec![state], owner, services)
    }

    /// `shared`, with partition k's state and fence in `states[k % states.len()]`.
    pub fn split(
        leases: Kv,
        states: Vec<StateKv>,
        owner: &str,
        services: &[(&str, PartitionMap)],
    ) -> Result<Self, KvConfigError> {
        assert!(!states.is_empty(), "a runner needs a state bucket");
        let ttl = leases.ttl().ok_or(KvConfigError::NoTtl)?;
        let names: Vec<&str> = services.iter().map(|&(name, _)| name).collect();
        for &segment in names.iter().chain([&owner]) {
            if segment.contains('.') || check_key(segment).is_err() {
                return Err(KvConfigError::InvalidName(segment.to_owned()));
            }
        }

        let member_key = [&["member", owner][..], &names[..]].concat().join(".");
        let services = services
            .iter()
            .map(|&(name, map)| Service {
                name: name.to_owned(),
                lease_prefix: format!("{LEASE_PREFIX}{name}."),
                map,
            })
            .collect();

        Ok(Self {
            leases,
            states,
            ttl,
            owner: owner.to_owned(),
            services,
            member_key,
        })
    }

    /// Claims each service's share, renews it every ttl / 3 until `stop`, then releases it all.
    ///
    /// `events[i]` hears the partitions of the `i`th service given to `shared`.
    pub async fn run(
        self,
        events: Vec<mpsc::UnboundedSender<LeaseEvent>>,
        stop: CancellationToken,
    ) {
        let serving = Serving::new(events);
        let mut state = State {
            held: BTreeMap::new(),
            member: None,
            members: self
                .services
                .iter()
                .map(|_| Members { live: 0, since: 0 })
                .collect(),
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
            self.keep_member(&mut state.member).await;
            self.balance(state, serving).await
        };

        tokio::time::timeout(budget, rest).await.unwrap_or(Ok(()))
    }

    /// Renews every held lease at once; one that fails or times out never holds up the rest.
    async fn renew_held(
        &self,
        held: &mut BTreeMap<Slot, Held>,
        serving: &Serving,
    ) -> Result<(), Closed> {
        let budget = self.ttl / 6;
        let renewals = held.iter_mut().map(|(&slot, entry)| async move {
            let sent = Instant::now();
            let renewed = tokio::time::timeout(budget, self.leases.renew(&mut entry.lease)).await;
            let renewed = renewed.unwrap_or(Err(KvError::TimedOut(budget)));
            let verdict = self.judge(slot, entry, sent, renewed, serving);

            (slot, verdict)
        });

        let mut closed = false;
        let mut given_up = Vec::new();
        for (slot, verdict) in join_all(renewals).await {
            match verdict {
                Ok(Renewed::Kept) => {}
                Ok(Renewed::Lost) => given_up.push((slot, false)),
                Ok(Renewed::Late) => given_up.push((slot, true)),
                Err(Closed) => closed = true,
            }
        }

        for (slot, still_ours) in given_up {
            let entry = held.remove(&slot).expect("listed from the held map");
            if still_ours && let Err(error) = self.leases.release(entry.lease).await {
                debug!("late lease on {slot:?} not released, it expires instead: {error}");
            }
        }

        if closed { Err(Closed) } else { Ok(()) }
    }

    fn judge(
        &self,
        slot: Slot,
        entry: &mut Held,
        sent: Instant,
        renewed: Result<(), KvError>,
        serving: &Serving,
    ) -> Result<Renewed, Closed> {
        match renewed {
            Ok(()) => {
                entry.renewed = sent;
                if entry.serving && !serving.extend(slot, sent + self.serves_for()) {
                    return Ok(Renewed::Late);
                }

                Ok(Renewed::Kept)
            }
            Err(KvError::Conflict) => {
                serving.lose(slot)?;

                Ok(Renewed::Lost)
            }
            Err(error) if Instant::now() - entry.renewed >= self.serves_for() => {
                warn!(
                    "lease {} not renewed for most of its ttl: {error}",
                    entry.lease.key()
                );
                serving.lose(slot)?;

                Ok(Renewed::Lost)
            }
            Err(error) => {
                debug!("lease {} not renewed yet: {error}", entry.lease.key());

                Ok(Renewed::Kept)
            }
        }
    }

    /// A new owner waits one ttl in ticks, and at least as long as a cut off old one may serve.
    fn serve_after_grace(
        &self,
        held: &mut BTreeMap<Slot, Held>,
        tick: u64,
        serving: &Serving,
    ) -> Result<(), Closed> {
        let now = Instant::now();
        for (&slot, entry) in held {
            let deadline = entry.renewed + self.serves_for();
            let waited = tick - entry.acquired >= u64::from(TICKS_PER_TTL)
                && now - entry.claimed >= self.serves_for();
            if !entry.serving && waited && deadline > now {
                entry.serving = true;
                serving.win(slot, entry.tenure.clone(), deadline)?;
            }
        }

        Ok(())
    }

    /// Drops every partition whose fence moved: a recreated bucket, or a stale owner took over.
    async fn drop_fenced_out(
        &self,
        held: &mut BTreeMap<Slot, Held>,
        serving: &Serving,
    ) -> Result<(), Closed> {
        // A read per fence, all at once: a scan per bucket built a JetStream consumer each tick.
        let checks = held.iter().map(|(&slot, entry)| {
            let state = &self.states[self.bucket_of(slot.1)];
            async move { (slot, entry.tenure.holds(state).await) }
        });
        let mut fenced_out = Vec::new();
        for (slot, holds) in join_all(checks).await {
            match holds {
                Ok(true) => {}
                Ok(false) => fenced_out.push(slot),
                Err(error) => debug!("fence of {slot:?} not read: {error}"),
            }
        }

        for slot in fenced_out {
            let entry = held.remove(&slot).expect("listed from the held map");
            warn!(
                "fence of {} moved under us, claiming it again",
                entry.lease.key()
            );
            serving.lose(slot)?;
            if let Err(error) = self.leases.release(entry.lease).await {
                debug!("lease on {slot:?} not released, it expires instead: {error}");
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

        let key = &self.member_key;
        *member = match self.leases.acquire(key, &self.owner).await {
            Ok(lease) => lease,
            Err(error) => {
                debug!("member key {key} not written: {error}");
                None
            }
        };
    }

    async fn balance(&self, state: &mut State, serving: &Serving) -> Result<(), Closed> {
        let members = match self.leases.scan(MEMBER_PREFIX).await {
            Ok(members) => members,
            Err(error) => {
                debug!("members not listed: {error}");
                return Ok(());
            }
        };

        let mut shares = Vec::new();
        for (index, service) in self.services.iter().enumerate() {
            let live = members
                .iter()
                .filter(|member| runs(&member.key, &service.name))
                .count();
            if let Some(live) = state.members[index].settled(live.max(1), state.tick) {
                let share = usize::from(service.map.count()).div_ceil(live);
                shares.push((index, share));
            }
        }

        let held = &mut state.held;
        let short = shares
            .iter()
            .any(|&(index, share)| held_of(held, index) < share);
        if short {
            self.claim(held, &shares, state.tick).await;
        }
        for (index, share) in shares {
            while held_of(held, index) > share {
                let newest = held
                    .iter()
                    .filter(|((service, _), _)| *service == index)
                    .max_by_key(|(_, entry)| entry.acquired);
                let newest = *newest.expect("over its share, so not empty").0;
                let entry = held.remove(&newest).expect("found in the held map");
                serving.lose(newest)?;
                if let Err(error) = self.leases.release(entry.lease).await {
                    debug!("lease on {newest:?} not released, it expires instead: {error}");
                }
            }
        }

        Ok(())
    }

    /// One scan for every service short of its share; a claim the budget cuts short expires.
    async fn claim(&self, held: &mut BTreeMap<Slot, Held>, shares: &[(usize, usize)], tick: u64) {
        let taken: BTreeSet<String> = match self.leases.scan(LEASE_PREFIX).await {
            Ok(leases) => leases.into_iter().map(|entry| entry.key).collect(),
            Err(error) => {
                debug!("leases not listed: {error}");
                return;
            }
        };

        let mut wanted = Vec::new();
        for &(index, share) in shares {
            let free = self.services[index]
                .map
                .all()
                .map(|partition| (index, partition))
                .filter(|slot| !held.contains_key(slot) && !taken.contains(&self.lease_key(*slot)));
            wanted.extend(free.take(share.saturating_sub(held_of(held, index))));
        }
        let claims = futures_util::stream::iter(wanted)
            .map(|slot| self.claim_one(slot, tick))
            .buffer_unordered(CLAIM_FAN_OUT);
        let claimed: Vec<_> = claims.collect().await;

        for (slot, entry) in claimed.into_iter().flatten() {
            held.insert(slot, entry);
        }
    }

    async fn claim_one(&self, slot: Slot, tick: u64) -> Option<(Slot, Held)> {
        let key = self.lease_key(slot);
        let sent = Instant::now();
        let mut lease = match self.leases.acquire(&key, &self.owner).await {
            Ok(lease) => lease?,
            Err(error) => {
                debug!("lease {key} not acquired: {error}");
                return None;
            }
        };
        let state = &self.states[self.bucket_of(slot.1)];
        let tenure = match state.take_over(&self.leases, &mut lease).await {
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
            claimed: Instant::now(),
            renewed: sent,
            serving: false,
        };

        Some((slot, entry))
    }

    /// How long a renewal keeps a partition served: past one bad renewal, but short of the ttl.
    fn serves_for(&self) -> Duration {
        self.ttl * 5 / 6
    }

    fn bucket_of(&self, partition: Partition) -> usize {
        usize::from(partition.0) % self.states.len()
    }

    fn lease_key(&self, (index, partition): Slot) -> String {
        format!("{}{}", self.services[index].lease_prefix, partition.0)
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

fn held_of(held: &BTreeMap<Slot, Held>, index: usize) -> usize {
    held.keys().filter(|(service, _)| *service == index).count()
}

/// Whether a `member.<owner>.<service>...` key names `service`.
fn runs(member_key: &str, service: &str) -> bool {
    member_key.split('.').skip(2).any(|name| name == service)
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
    fn new(events: Vec<mpsc::UnboundedSender<LeaseEvent>>) -> Self {
        Self {
            events,
            deadlines: Mutex::default(),
            added: Notify::new(),
        }
    }

    fn deadlines(&self) -> MutexGuard<'_, BTreeMap<Slot, Instant>> {
        self.deadlines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, (index, _): Slot, event: LeaseEvent) -> Result<(), Closed> {
        self.events[index].send(event).map_err(|_| Closed)
    }

    fn win(&self, slot: Slot, tenure: Tenure, deadline: Instant) -> Result<(), Closed> {
        let mut deadlines = self.deadlines();
        deadlines.insert(slot, deadline);
        self.send(slot, LeaseEvent::Won { partition: slot.1, tenure })?;
        self.added.notify_one();

        Ok(())
    }

    /// False once the guard has already given the partition up.
    fn extend(&self, slot: Slot, deadline: Instant) -> bool {
        match self.deadlines().get_mut(&slot) {
            Some(current) => {
                *current = deadline.max(*current);
                true
            }
            None => false,
        }
    }

    fn lose(&self, slot: Slot) -> Result<(), Closed> {
        if self.deadlines().remove(&slot).is_none() {
            return Ok(());
        }

        self.send(slot, LeaseEvent::Lost { partition: slot.1 })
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
        let overdue: Vec<Slot> = deadlines
            .iter()
            .filter(|(_, deadline)| **deadline <= now)
            .map(|(&slot, _)| slot)
            .collect();
        for slot in overdue {
            deadlines.remove(&slot);
            warn!("lease on {slot:?} not renewed by its deadline, no longer served");
            self.send(slot, LeaseEvent::Lost { partition: slot.1 })?;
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
            let task = tokio::spawn(leases.run(vec![sender], stop.clone()));

            Self { events, serving: BTreeMap::new(), stop, task }
        }

        fn shared(buckets: &Buckets, owner: &str, count: u16) -> Self {
            let services = [("mail", map(count))];
            let leases = Leases::shared(buckets.leases(), buckets.state(), owner, &services);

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

    /// Net partitions won so far on one service's channel.
    fn won(events: &mut mpsc::UnboundedReceiver<LeaseEvent>) -> i32 {
        let mut won = 0;
        while let Ok(event) = events.try_recv() {
            won += match event {
                LeaseEvent::Won { .. } => 1,
                LeaseEvent::Lost { .. } => -1,
            };
        }

        won
    }

    #[tokio::test(start_paused = true)]
    async fn one_runner_shares_each_service_only_among_the_instances_that_run_it() {
        let buckets = Buckets::new();
        let services = [("mail", map(4)), ("gcg", map(4))];
        let both = Leases::shared(buckets.leases(), buckets.state(), "multi-1", &services);
        let (mail, mut mail_events) = mpsc::unbounded_channel();
        let (gcg, mut gcg_events) = mpsc::unbounded_channel();
        let stop = CancellationToken::new();
        let _both = tokio::spawn(both.unwrap().run(vec![mail, gcg], stop));
        let mut mail_only = Instance::shared(&buckets, "multi-2", 4);

        tokio::time::sleep(TTL * 6).await;

        assert_eq!((won(&mut mail_events), won(&mut gcg_events)), (2, 4));
        assert_eq!(mail_only.serving().len(), 2);
        let members = buckets.leases().scan("member.").await.unwrap();
        let keys: Vec<_> = members.into_iter().map(|member| member.key).collect();
        assert_eq!(keys, ["member.multi-1.mail.gcg", "member.multi-2.mail"]);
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

    /// A lease may go early, with a recreated bucket say, and its cut off owner won't hear of it.
    #[tokio::test(start_paused = true)]
    async fn a_partition_claimed_late_in_a_tick_still_waits_as_long_as_its_old_owner_may_serve() {
        let buckets = Buckets::new();
        let mut survivor = Instance::shared(&buckets, "multi-1", 4);
        let dead = Instance::shared(&buckets, "multi-2", 4);
        tokio::time::sleep(TTL * 4 + TTL / 12).await;
        assert_eq!(survivor.serving().len(), 2);
        dead.task.abort();

        // The dead one's leases run out at the fifth ttl, in a tick whose renewals take long.
        tokio::time::sleep(TTL * 9 / 10).await;
        buckets.leases.set_delay(TTL * 4 / 25);
        tokio::time::sleep(TTL / 30).await;
        let slow = TTL * 3 / 100;
        let claimed = loop {
            buckets.leases.set_delay(Duration::ZERO);
            let held = held_by_owner(&buckets.leases()).await;
            if held.get("multi-1") == Some(&4) {
                break Instant::now();
            }

            buckets.leases.set_delay(slow);
            tokio::time::sleep(Duration::from_millis(1)).await;
        };
        while survivor.serving().len() < 4 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }

        let waited = claimed.elapsed();
        assert!(waited >= TTL * 5 / 6, "{waited:?}");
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

    /// Each partition's fence sits in its own bucket, and the moved one is lost alone.
    #[tokio::test(start_paused = true)]
    async fn a_split_runner_fences_each_partition_in_its_own_bucket() {
        let buckets = Buckets::new();
        let other = MemoryKv::new(BucketKind::State);
        let states = vec![buckets.state(), StateKv::memory(other.clone())];
        let services = [("mail", map(4))];
        let split = Leases::split(buckets.leases(), states, "multi-1", &services);
        let mut owner = Instance::start(split.unwrap());
        tokio::time::sleep(TTL * 3).await;
        assert_eq!(owner.serving().len(), 4);

        let fences = async |bucket: &MemoryKv| {
            let fences = bucket.scan("fence.").await.unwrap();
            fences
                .into_iter()
                .map(|entry| entry.key)
                .collect::<Vec<_>>()
        };
        let fence = other.get("fence.0.lease.mail.1").await.unwrap().unwrap();
        let moved = other.update(&fence.key, fence.value, fence.revision);
        moved.await.unwrap();
        tokio::time::sleep(TTL / 2).await;

        let serving: Vec<u16> = owner
            .serving()
            .keys()
            .map(|partition| partition.0)
            .collect();
        assert_eq!(serving, [0, 2, 3]);
        assert_eq!(
            fences(&buckets.state).await,
            ["fence.0.lease.mail.0", "fence.0.lease.mail.2"]
        );
        assert_eq!(
            fences(&other).await,
            ["fence.0.lease.mail.1", "fence.0.lease.mail.3"]
        );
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
    async fn a_stalled_store_loses_every_partition_before_the_ttl_runs_out() {
        let buckets = Buckets::new();
        let mut owner = Instance::shared(&buckets, "multi-1", 4);
        tokio::time::sleep(TTL * 3).await;
        assert_eq!(owner.serving().len(), 4);

        buckets.leases.set_delay(Duration::from_secs(3600));
        buckets.state.set_delay(Duration::from_secs(3600));
        tokio::time::sleep(TTL * 5 / 6).await;

        assert!(owner.serving().is_empty());
    }

    /// An owner of four partitions whose store acts up while one renewal goes out.
    async fn owner_after_one_bad_renewal(set_delay: fn(&MemoryKv, Duration)) -> Instance {
        let buckets = Buckets::new();
        let mut owner = Instance::shared(&buckets, "multi-1", 4);
        // Between two renewals, so the next one alone falls into the bad stretch.
        tokio::time::sleep(TTL * 3 + TTL / 12).await;
        assert_eq!(owner.serving().len(), 4);

        set_delay(&buckets.leases, Duration::from_secs(3600));
        tokio::time::sleep(TTL / TICKS_PER_TTL).await;
        set_delay(&buckets.leases, Duration::ZERO);
        // Too short to win a lost partition back.
        tokio::time::sleep(TTL).await;

        owner
    }

    #[tokio::test(start_paused = true)]
    async fn one_renewal_that_never_arrived_loses_no_partition() {
        let mut owner = owner_after_one_bad_renewal(MemoryKv::set_delay).await;

        assert_eq!(owner.serving().len(), 4);
    }

    #[tokio::test(start_paused = true)]
    async fn one_renewal_whose_answer_got_lost_loses_no_partition() {
        let mut owner = owner_after_one_bad_renewal(MemoryKv::set_answer_delay).await;

        assert_eq!(owner.serving().len(), 4);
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
