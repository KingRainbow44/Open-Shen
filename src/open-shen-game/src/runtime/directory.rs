use std::collections::{BTreeMap, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use open_shen_ecs::prelude::{Registry, World, WorldKind};
use open_shen_resources::ResourcePack;
use open_shen_transport::Broker;
use open_shen_types::Uid;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{OwnedMutexGuard, mpsc, oneshot};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tracing::{Instrument, info_span};

use super::input::{InboundPacket, WorldCall, WorldCx, WorldInput};
use super::task;
use super::{RuntimeClock, RuntimeConfig, SessionTable};
use crate::commands::{CommandRegistry, ConsoleHandle};
use crate::login::LoginService;
use crate::preset::WorldPreset;
use crate::save::offline::OfflineOpTable;
use crate::save::queue::SaveQueue;

/// Big worlds are keyed by their host, homes by their owner, and dungeons are scenes of the host's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WorldKey {
    pub kind: WorldKind,
    pub owner: Uid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WorldTaskId(u64);

impl WorldTaskId {
    pub fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone)]
pub struct WorldHandle {
    key: WorldKey,
    id: WorldTaskId,
    tx: mpsc::Sender<WorldInput>,
    /// Set by `shutdown`, so the directory stops handing the world out before it has stopped.
    stopping: Arc<AtomicBool>,
    /// Cancelled once the task has ended, its stop and every leave in it done.
    finished: CancellationToken,
}

/// A call for an owner's home world, run when it next loads.
pub type HomeCall = Box<dyn FnOnce(&mut World) + Send>;

/// What a pending home call sets.
///
/// A newer call of the same fact replaces the older one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HomeFact {
    FirstModule,
    Unlocks,
    FriendOption,
}

/// The latest call per fact for home worlds not loaded here, in memory so a restart drops them.
#[derive(Default)]
pub struct PendingHomeCalls(Mutex<HashMap<Uid, BTreeMap<HomeFact, HomeCall>>>);

impl PendingHomeCalls {
    pub fn push(&self, owner: Uid, fact: HomeFact, call: HomeCall) {
        let mut pending = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        pending.entry(owner).or_default().insert(fact, call);
    }

    pub fn take(&self, owner: Uid) -> Vec<HomeCall> {
        let mut pending = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let calls = pending.remove(&owner).unwrap_or_default();

        calls.into_values().collect()
    }
}

/// Per-owner home starts, and the epochs node granted this game until each is released.
#[derive(Default)]
pub struct HomeHosts {
    starts: Mutex<HashMap<Uid, Arc<tokio::sync::Mutex<Option<WorldHandle>>>>>,
    claims: Mutex<BTreeMap<Uid, u64>>,
}

impl HomeHosts {
    /// Held across a home's start or release.
    ///
    /// The guard keeps the last world started.
    pub async fn lock(&self, owner: Uid) -> OwnedMutexGuard<Option<WorldHandle>> {
        let start = {
            let mut starts = self.starts.lock().unwrap_or_else(PoisonError::into_inner);
            starts.entry(owner).or_default().clone()
        };
        start.lock_owned().await
    }

    pub fn claimed(&self, owner: Uid, epoch: u64) {
        self.claims().insert(owner, epoch);
    }

    /// Forgets the claim only while it is still `epoch`'s.
    pub fn released(&self, owner: Uid, epoch: u64) {
        let mut claims = self.claims();
        if claims.get(&owner) == Some(&epoch) {
            claims.remove(&owner);
        }
    }

    pub fn held(&self, owner: Uid) -> Option<u64> {
        self.claims().get(&owner).copied()
    }

    pub fn claims_held(&self) -> Vec<(Uid, u64)> {
        self.claims()
            .iter()
            .map(|(&owner, &epoch)| (owner, epoch))
            .collect()
    }

    fn claims(&self) -> MutexGuard<'_, BTreeMap<Uid, u64>> {
        self.claims.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What every world task needs from the process.
#[derive(Clone)]
pub struct RuntimeEnv {
    pub registry: Arc<Registry>,
    pub commands: Arc<CommandRegistry>,
    pub offline_ops: Arc<OfflineOpTable>,
    pub data: Arc<ResourcePack>,
    pub config: RuntimeConfig,
    pub clock: RuntimeClock,
    pub directory: Arc<WorldDirectory>,
    pub sessions: Arc<SessionTable>,
    pub broker: Broker,
    pub login: Arc<LoginService>,
    pub saves: SaveQueue,
    /// Inserted into every new world before any plugin's `init_world`.
    pub preset: Arc<WorldPreset>,
    pub http: reqwest::Client,
    /// Audit `POST`s and routed console ops, which shutdown waits on up to `save_drain_timeout_ms`.
    pub audits: TaskTracker,
    /// How a world's chat command reaches `Console::execute`.
    pub console: ConsoleHandle,
    pub shutdown: CancellationToken,
    pub home_pending: Arc<PendingHomeCalls>,
    pub homes: Arc<HomeHosts>,
    #[cfg(any(
        feature = "feature-activity",
        feature = "feature-gacha",
        feature = "feature-shop"
    ))]
    pub calendar: crate::multi::calendar::LatestCalendar,
    #[cfg(feature = "feature-gacha")]
    pub gacha: crate::seam::gacha::GachaReload,
    /// None when no server plugin loaded.
    #[cfg(feature = "plugins")]
    pub plugins: Option<Arc<crate::plugin::GamePlugins>>,
}

#[derive(Debug, thiserror::Error)]
pub enum WorldError {
    #[error("world {0:?} has stopped")]
    Gone(WorldKey),
    #[error("world {0:?} panicked while running a call")]
    Panicked(WorldKey),
}

#[derive(Debug, thiserror::Error)]
pub enum InboundError {
    #[error("world inbox is full")]
    Full,
    #[error("world task has stopped")]
    Gone,
}

impl WorldHandle {
    pub fn key(&self) -> WorldKey {
        self.key
    }

    pub fn id(&self) -> WorldTaskId {
        self.id
    }

    pub fn is_stopped(&self) -> bool {
        self.tx.is_closed()
    }

    /// Resolves once the task has ended: a stopping world has left every player by then.
    pub async fn finished(&self) {
        self.finished.cancelled().await;
    }

    /// Never awaits, so the tunnel reader cannot stall behind one busy world.
    pub fn try_packet(&self, packet: InboundPacket) -> Result<(), InboundError> {
        self.try_send(WorldInput::Packet(packet))
    }

    /// Like `run`, but never awaits, never answers, and leaves half the inbox to packets.
    #[cfg(feature = "plugins")]
    pub(crate) fn try_run(&self, call: WorldCall) -> Result<(), InboundError> {
        // A full inbox kicks the players whose packets it refuses.
        if self.tx.capacity() <= self.tx.max_capacity() / 2 {
            return Err(InboundError::Full);
        }

        self.try_send(WorldInput::Run(call))
    }

    fn try_send(&self, input: WorldInput) -> Result<(), InboundError> {
        self.tx.try_send(input).map_err(|error| match error {
            TrySendError::Full(_) => InboundError::Full,
            TrySendError::Closed(_) => InboundError::Gone,
        })
    }

    /// Runs `f` on the world task, then settles and flushes like any other input.
    pub async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut WorldCx<'_>) -> T + Send + 'static,
    ) -> Result<T, WorldError> {
        let key = self.key;
        let (reply, answer) = oneshot::channel();
        let call: WorldCall = Box::new(move |cx| match catch_unwind(AssertUnwindSafe(|| f(cx))) {
            Ok(value) => {
                let _ = reply.send(Ok(value));
            }
            Err(payload) => {
                let _ = reply.send(Err(WorldError::Panicked(key)));
                resume_unwind(payload);
            }
        });

        let sent = self.tx.send(WorldInput::Run(call)).await;
        sent.map_err(|_| WorldError::Gone(key))?;

        answer.await.unwrap_or(Err(WorldError::Gone(key)))
    }

    /// Asks the world to stop, and `get_or_start` starts a fresh one for the key from now on.
    pub async fn shutdown(&self) {
        self.stopping.store(true, Ordering::Relaxed);
        let _ = self.tx.send(WorldInput::Shutdown).await;
    }

    fn is_live(&self) -> bool {
        !self.is_stopped() && !self.stopping.load(Ordering::Relaxed)
    }
}

struct Listed {
    handle: WorldHandle,
    /// The world's idle unload counts from this too, so a caller can still reach it.
    handed_out: Instant,
}

#[derive(Default)]
pub struct WorldDirectory {
    worlds: Mutex<HashMap<WorldKey, Listed>>,
    next_id: AtomicU64,
    tasks: TaskTracker,
}

impl WorldDirectory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the live task for `key`, or spawns one, replacing a stopped or stopping handle.
    pub fn get_or_start(&self, key: WorldKey, env: &RuntimeEnv) -> WorldHandle {
        let mut worlds = self.worlds();
        if let Some(handle) = hand_out(&mut worlds, key) {
            return handle;
        }

        let (tx, rx) = mpsc::channel(env.config.inbox_capacity);
        let id = WorldTaskId(self.next_id.fetch_add(1, Ordering::Relaxed));
        let stopping = Arc::new(AtomicBool::new(false));
        let handle = WorldHandle {
            key,
            id,
            tx,
            stopping,
            finished: CancellationToken::new(),
        };

        let span = info_span!("world", kind = ?key.kind, owner = key.owner.0);

        let task = task::supervise(handle.clone(), rx, env.clone());
        let finished = handle.finished.clone().drop_guard();
        let task = async move {
            let _finished = finished;
            task.await;
        };

        self.tasks.spawn(task.instrument(span));
        #[cfg(feature = "plugins")]
        if let Some(plugins) = &env.plugins {
            plugins.world_started(id.get(), key.owner);
        }

        let listed = Listed { handle: handle.clone(), handed_out: Instant::now() };
        worlds.insert(key, listed);

        handle
    }

    pub fn get(&self, key: WorldKey) -> Option<WorldHandle> {
        hand_out(&mut self.worlds(), key)
    }

    /// Every listed world, sleeping ones too, without counting as a hand-out.
    pub(crate) fn handles(&self) -> Vec<WorldHandle> {
        let worlds = self.worlds();
        worlds
            .values()
            .map(|listed| listed.handle.clone())
            .collect()
    }

    /// The listed world of task `id`, sleeping or not, without counting as a hand-out.
    #[cfg(feature = "plugins")]
    pub(crate) fn by_task(&self, id: u64) -> Option<WorldHandle> {
        let worlds = self.worlds();
        let mut listed = worlds.values();

        listed
            .find(|listed| listed.handle.id.get() == id)
            .map(|listed| listed.handle.clone())
    }

    pub fn len(&self) -> usize {
        self.worlds().len()
    }

    pub fn is_empty(&self) -> bool {
        self.worlds().is_empty()
    }

    /// Only while the entry is still this task's, as a successor keeps its own.
    pub(crate) fn remove(&self, key: WorldKey, id: WorldTaskId) {
        let mut worlds = self.worlds();
        if worlds
            .get(&key)
            .is_some_and(|listed| listed.handle.id == id)
        {
            worlds.remove(&key);
        }
    }

    /// Unlists task `id` when `idle`, given its last hand-out, says so, atomic with handing out.
    pub(crate) fn unlist_if(
        &self,
        key: WorldKey,
        id: WorldTaskId,
        idle: impl FnOnce(Option<Instant>) -> bool,
    ) -> bool {
        let mut worlds = self.worlds();
        let handed_out = worlds
            .get(&key)
            .filter(|listed| listed.handle.id == id)
            .map(|listed| listed.handed_out);
        let unlist = idle(handed_out);
        if unlist && handed_out.is_some() {
            worlds.remove(&key);
        }

        unlist
    }

    /// Waits up to `within` for every world task, then returns the listed worlds still running.
    pub(crate) async fn wait(&self, within: Duration) -> Result<(), Vec<WorldKey>> {
        self.tasks.close();
        if tokio::time::timeout(within, self.tasks.wait())
            .await
            .is_ok()
        {
            return Ok(());
        }

        let worlds = self.worlds();
        let running = worlds
            .iter()
            .filter(|(_, listed)| !listed.handle.finished.is_cancelled())
            .map(|(key, _)| *key);

        Err(running.collect())
    }

    fn worlds(&self) -> MutexGuard<'_, HashMap<WorldKey, Listed>> {
        self.worlds.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn hand_out(worlds: &mut HashMap<WorldKey, Listed>, key: WorldKey) -> Option<WorldHandle> {
    let listed = worlds
        .get_mut(&key)
        .filter(|listed| listed.handle.is_live())?;
    listed.handed_out = Instant::now();

    Some(listed.handle.clone())
}

#[cfg(test)]
impl WorldHandle {
    /// A handle whose inbox nobody reads, so a test can fill it.
    pub(crate) fn unserved(key: WorldKey, capacity: usize) -> (Self, mpsc::Receiver<WorldInput>) {
        let (tx, rx) = mpsc::channel(capacity);
        let handle = Self {
            key,
            id: WorldTaskId(u64::MAX),
            tx,
            stopping: Arc::default(),
            finished: CancellationToken::new(),
        };

        (handle, rx)
    }

    /// Marks an unserved handle's task as ended.
    pub(crate) fn finish(&self) {
        self.finished.cancel();
    }
}

#[cfg(test)]
impl WorldDirectory {
    /// Unbounded, so a test's own timeout is what catches a world that never stops.
    pub(crate) async fn wait_all(&self) {
        let stuck = self.wait(Duration::MAX).await;
        stuck.expect("an unbounded wait never gives up");
    }

    /// A world task that never ends, unlisted, as one wedged while stopping would be.
    pub(crate) fn wedge(&self) {
        self.tasks.spawn(std::future::pending::<()>());
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_ecs::prelude::{GameData, Registrar, RegistryRef};

    use super::*;
    use crate::runtime::testing::{big, empty_registry, env, within};

    #[tokio::test(start_paused = true)]
    async fn get_or_start_returns_the_running_world_for_a_key() {
        let env = env(empty_registry());
        let first = env.directory.get_or_start(big(1), &env);
        let again = env.directory.get_or_start(big(1), &env);
        let other = env.directory.get_or_start(big(2), &env);
        assert_eq!(first.id(), again.id());
        assert_ne!(first.id(), other.id());
        assert_eq!(env.directory.len(), 2);
        assert_eq!(env.directory.get(big(1)).unwrap().id(), first.id());
        assert!(env.directory.get(big(3)).is_none());
    }

    #[cfg(feature = "plugins")]
    #[test]
    fn plugin_runs_take_at_most_half_the_inbox() {
        let (handle, _inbox) = WorldHandle::unserved(big(1), 4);
        let run = || -> WorldCall { Box::new(|_| {}) };

        let taken = (0..4).filter(|_| handle.try_run(run()).is_ok()).count();

        assert_eq!(taken, 2);
        assert_eq!(handle.tx.capacity(), 2);
    }

    #[cfg(feature = "plugins")]
    #[tokio::test(start_paused = true)]
    async fn a_world_is_found_by_its_task_id() {
        let env = env(empty_registry());
        let first = env.directory.get_or_start(big(1), &env);
        env.directory.get_or_start(big(2), &env);

        let found = env.directory.by_task(first.id().get());

        assert_eq!(found.map(|handle| handle.id()), Some(first.id()));
        assert!(env.directory.by_task(u64::MAX).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_stopped_world_is_replaced_by_a_fresh_task() {
        let env = env(empty_registry());
        let first = env.directory.get_or_start(big(1), &env);
        first.shutdown().await;
        within(first.tx.closed()).await;
        assert!(env.directory.get(big(1)).is_none());

        let second = env.directory.get_or_start(big(1), &env);
        assert_ne!(first.id(), second.id());
        assert_eq!(second.run(|cx| cx.key()).await.unwrap(), big(1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_world_holds_the_registry_and_the_pack() {
        let env = env(empty_registry());
        let world = env.directory.get_or_start(big(1), &env);
        let (registry, data) = world
            .run(|cx| {
                let registry = cx.world.resource::<RegistryRef>().0.clone();
                let data = cx.world.resource::<GameData>().0.clone();
                (registry, data)
            })
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&registry, &env.registry));
        assert!(Arc::ptr_eq(&data, &env.data));
    }

    #[tokio::test(start_paused = true)]
    async fn a_stopping_task_does_not_remove_its_successor_entry() {
        let env = env(empty_registry());
        let first = env.directory.get_or_start(big(1), &env);
        first.shutdown().await;
        within(first.tx.closed()).await;
        let second = env.directory.get_or_start(big(1), &env);

        env.directory.remove(big(1), first.id());
        assert_eq!(env.directory.get(big(1)).unwrap().id(), second.id());
        tokio::time::sleep(Duration::from_millis(1)).await;
        assert!(!second.is_stopped());
    }

    #[tokio::test(start_paused = true)]
    async fn a_world_whose_init_panics_stops_without_failing_the_caller() {
        let mut registrar = Registrar::new();
        registrar.init_world(|_, _| panic!("init"));
        let env = env(registrar.finish().unwrap());
        let world = env.directory.get_or_start(big(1), &env);
        assert!(matches!(world.run(|_| ()).await, Err(WorldError::Gone(_))));
        assert!(env.directory.get(big(1)).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn get_or_start_starts_a_fresh_world_once_shutdown_is_requested() {
        let env = env(empty_registry());
        let first = env.directory.get_or_start(big(1), &env);
        first.shutdown().await;
        let second = env.directory.get_or_start(big(1), &env);
        assert_ne!(first.id(), second.id());
        assert_eq!(second.run(|cx| cx.key()).await.unwrap(), big(1));
        assert_eq!(env.directory.get(big(1)).unwrap().id(), second.id());
    }

    #[tokio::test(start_paused = true)]
    async fn the_shutdown_wait_gives_up_on_a_wedged_world_and_names_it() {
        let env = env(empty_registry());
        let stopped = env.directory.get_or_start(big(1), &env);
        stopped.shutdown().await;
        let (wedged, _inbox) = WorldHandle::unserved(big(2), 1);
        let listed = Listed { handle: wedged, handed_out: Instant::now() };
        env.directory.worlds().insert(big(2), listed);
        env.directory.tasks.spawn(std::future::pending::<()>());

        let started = Instant::now();
        let stuck = env.directory.wait(Duration::from_secs(60)).await;

        assert_eq!(stuck, Err(vec![big(2)]));
        assert_eq!(started.elapsed(), Duration::from_secs(60));
    }

    #[test]
    fn a_release_of_an_older_epoch_keeps_the_newer_claim() {
        let homes = HomeHosts::default();
        homes.claimed(Uid(7), 3);
        homes.claimed(Uid(7), 4);
        homes.released(Uid(7), 3);
        assert_eq!(homes.claims_held(), [(Uid(7), 4)]);
        homes.released(Uid(7), 4);
        assert!(homes.claims_held().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_call_on_a_stopped_world_is_gone() {
        let env = env(empty_registry());
        let world = env.directory.get_or_start(big(1), &env);
        world.shutdown().await;
        within(world.tx.closed()).await;
        assert!(matches!(world.run(|_| ()).await, Err(WorldError::Gone(_))));
    }
}
