pub(crate) mod service;
pub(crate) mod session;
pub(crate) mod state;
pub(crate) mod thread;

use std::any::Any;
use std::num::NonZeroU32;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;
use std::time::{Duration, Instant};

use open_shen_proto::MessageKind;
use tracing::warn;
use wasmtime::{ResourceLimiter, Store, Trap};

use crate::engine::wasi_io::WaitedTooLong;
use crate::engine::{deadline_ticks, engine};
use crate::imports::game::lua_fits;
use crate::imports::messages::ToWorld;
use crate::instance::state::InstanceState;
use crate::plugin::log::printable;
use crate::plugin::series::MemoryChange;
use crate::plugin::{Code, LoadedPlugin};
use crate::wit::Plugin;
use crate::wit::commands::{CommandCall, CommandReply};
use crate::wit::events::{Check, Event, Verdict};
use crate::wit::http::{HttpReply, HttpRequest};
use crate::wit::messages::Message;
use crate::wit::packets::{Direction, PacketAction, PacketTarget};
use crate::wit::replies::Reply;
use crate::wit::script::{LuaValues, ScriptContext};
use crate::wit::types::InstanceKind;

/// Milliseconds on the role's clock: the world's in a world instance, the process's otherwise.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

const MIB: usize = 1024 * 1024;
/// Across every table of the instance, as the memory cap is across every memory.
const MAX_TABLE_ELEMENTS: usize = 10_000;
const MAX_CORE_INSTANCES: usize = 64;
const MAX_MEMORIES: usize = 4;
const MAX_TABLES: usize = 16;
const SERVICE_DEADLINE: Duration = Duration::from_millis(50);
const WORLD_DEADLINE: Duration = Duration::from_millis(2);
const WORKER_DEADLINE: Duration = Duration::from_millis(1);
const WORLD_MEMORY_MIB: u32 = 16;
const SERVICE_MEMORY_MIB: u32 = 64;
/// Instantiating and `init` run once per instance, so they get at least the service budget.
const START_DEADLINE: Duration = SERVICE_DEADLINE;

/// Why a call into a plugin gave no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CallError {
    #[error("the plugin is disabled on this process")]
    Disabled,
    #[error("the plugin faulted: {}", .0.label())]
    Fault(FaultKind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultKind {
    Deadline,
    Memory,
    Trap,
    /// `init` answered an error.
    Init,
    /// The instance could not be built: its sandbox or instantiation failed.
    Create,
}

impl FaultKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Deadline => "deadline",
            Self::Memory => "memory",
            Self::Trap => "trap",
            Self::Init => "init",
            Self::Create => "create",
        }
    }
}

/// A fault and what wasmtime or the plugin said about it, for the log.
#[derive(Debug)]
pub(crate) struct Fault {
    pub(crate) kind: FaultKind,
    pub(crate) detail: String,
}

/// One instance of a plugin, created on its first call and again after a fault drops it.
pub struct PluginInstance {
    plugin: Arc<LoadedPlugin>,
    kind: InstanceKind,
    clock: Clock,
    deadline: Duration,
    /// The world of the running call: fixed for a world instance, set per call for a thread one.
    world: Option<u64>,
    live: Option<Live>,
    /// In exports since the last `take_spent`.
    spent: Duration,
}

struct Live {
    /// The build it started from; a reload makes it stale.
    code: Arc<Code>,
    store: Store<InstanceState>,
    bindings: Plugin,
    /// Granted memory already added to the plugin's memory gauge.
    reported_bytes: usize,
}

impl PluginInstance {
    pub(crate) fn new(plugin: Arc<LoadedPlugin>, kind: InstanceKind, clock: Clock) -> Self {
        Self {
            deadline: call_deadline(kind, plugin.config().deadline_ms),
            world: match kind {
                InstanceKind::World(world) => Some(world),
                _ => None,
            },
            plugin,
            kind,
            clock,
            live: None,
            spent: Duration::ZERO,
        }
    }

    pub fn kind(&self) -> InstanceKind {
        self.kind
    }

    pub fn plugin(&self) -> &Arc<LoadedPlugin> {
        &self.plugin
    }

    /// What one call may take before it traps.
    pub fn deadline(&self) -> Duration {
        self.deadline
    }

    /// Names `world` as the calling world of a thread instance's next calls.
    pub(crate) fn serve(&mut self, world: u64) {
        self.world = Some(world);
    }

    /// False until the first call, and again after a fault.
    pub fn is_live(&self) -> bool {
        self.live.is_some()
    }

    /// Live on a build a reload has since replaced.
    pub fn is_stale(&self) -> bool {
        self.live
            .as_ref()
            .is_some_and(|live| !self.plugin.runs(&live.code))
    }

    /// Runs one export under the call deadline, moving a stale instance to the current build first.
    ///
    /// A trap, or a panic in a host function, drops the instance and counts a fault.
    pub fn call<R>(
        &mut self,
        call: impl FnOnce(&Plugin, &mut Store<InstanceState>) -> wasmtime::Result<R>,
    ) -> Result<R, CallError> {
        if self.plugin.is_disabled() {
            return Err(CallError::Disabled);
        }

        self.renew()?;
        if self.live.is_none() {
            self.start().map_err(|fault| self.fail(fault))?;
        }

        self.guarded(call)
    }

    /// Replaces a stale instance with one of the current build, handing it the old one's snapshot.
    ///
    /// A trap in `on-snapshot` or `on-restore` counts a fault and leaves the new one empty.
    /// A disabled plugin's instance stays stale until its first call after `enable`.
    pub fn renew(&mut self) -> Result<(), CallError> {
        if !self.is_stale() {
            return Ok(());
        }
        if self.plugin.is_disabled() {
            return Err(CallError::Disabled);
        }

        let state = self.leave();
        self.start().map_err(|fault| self.fail(fault))?;
        if let Some(state) = state {
            // A trap drops it, so whatever called next starts an empty one.
            let _ = self.guarded(|bindings, store| bindings.call_on_restore(store, &state));
        }

        Ok(())
    }

    /// Starts `code` in place of this service instance, carrying its state over.
    ///
    /// The plugin moves to `code` only when its `init` succeeds; the old instance runs on if not.
    pub(crate) fn adopt(&mut self, code: Arc<Code>) -> Result<(), Fault> {
        let state = match &self.live {
            Some(_) if self.plugin.config().snapshot => self
                .guarded(|bindings, store| bindings.call_on_snapshot(store))
                .ok(),
            _ => None,
        };

        let fresh = self.create(Arc::clone(&code))?;
        if self.live.is_some() {
            let _ = self.guarded(|bindings, store| bindings.call_on_unload(store));
        }
        self.live = Some(fresh);
        self.plugin.set_code(code);
        if let Some(state) = state {
            let _ = self.guarded(|bindings, store| bindings.call_on_restore(store, &state));
        }

        Ok(())
    }

    /// Snapshots and unloads the live instance, best effort, then drops it.
    fn leave(&mut self) -> Option<Vec<u8>> {
        // A thread instance keeps its per-world state in the host, so it has none of its own.
        let thread = matches!(self.kind, InstanceKind::Thread(_));
        let state = if self.plugin.config().snapshot && !thread {
            self.guarded(|bindings, store| bindings.call_on_snapshot(store))
                .ok()
        } else {
            None
        };
        if self.live.is_some() {
            let _ = self.guarded(|bindings, store| bindings.call_on_unload(store));
        }
        self.live = None;

        state
    }

    /// One export on the live instance, catching a host panic; none live answers a trap.
    fn guarded<R>(
        &mut self,
        call: impl FnOnce(&Plugin, &mut Store<InstanceState>) -> wasmtime::Result<R>,
    ) -> Result<R, CallError> {
        if self.live.is_none() {
            return Err(CallError::Fault(FaultKind::Trap));
        }

        match panic::catch_unwind(AssertUnwindSafe(|| self.run(call))) {
            Ok(result) => result,
            Err(panic) => {
                self.live = None;
                Err(self.fail(Fault::panicked(&*panic)))
            }
        }
    }

    fn run<R>(
        &mut self,
        call: impl FnOnce(&Plugin, &mut Store<InstanceState>) -> wasmtime::Result<R>,
    ) -> Result<R, CallError> {
        let live = self.live.as_mut().expect("checked by `guarded`");
        let state = live.store.data_mut();
        state.world = self.world;
        state.limits.forget_refusal();
        state.call_ends = Instant::now() + self.deadline;
        state.mutations = 0;
        live.store.set_epoch_deadline(deadline_ticks(self.deadline));

        let started = Instant::now();
        let result = call(&live.bindings, &mut live.store);
        let elapsed = started.elapsed();
        self.plugin.series.call(elapsed);
        self.spent += elapsed;
        live.report_memory();

        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                let fault = Fault::from_trap(&error, &live.store.data().limits);
                self.live = None;
                Err(self.fail(fault))
            }
        }
    }

    pub fn on_event(&mut self, event: &Event) -> Result<(), CallError> {
        self.call(|bindings, store| bindings.call_on_event(store, event))
    }

    /// A fault or a disabled plugin allows, so a broken plugin never locks players out.
    pub fn on_check(&mut self, check: &Check) -> Verdict {
        self.call(|bindings, store| bindings.call_on_check(store, check))
            .unwrap_or(Verdict::Allow)
    }

    /// A fault or a disabled plugin passes the packet through unchanged.
    pub fn on_packet(
        &mut self,
        direction: Direction,
        target: &PacketTarget,
        kind: MessageKind,
        body: &[u8],
    ) -> PacketAction {
        let kind = kind.to_u16();
        self.call(|bindings, store| bindings.call_on_packet(store, direction, target, kind, body))
            .unwrap_or(PacketAction::Pass)
    }

    pub fn on_message(&mut self, message: &Message) -> Result<(), CallError> {
        self.call(|bindings, store| bindings.call_on_message(store, message))
    }

    pub fn on_request(&mut self, message: &Message) -> Result<Result<Vec<u8>, String>, CallError> {
        self.call(|bindings, store| bindings.call_on_request(store, message))
    }

    /// A message or a reply a role posted to this world instance.
    pub fn deliver(&mut self, delivery: &ToWorld) -> Result<(), CallError> {
        match delivery {
            ToWorld::Message(message) => self.on_message(message),
            ToWorld::Reply(ticket, reply) => self.on_reply(*ticket, reply),
        }
    }

    pub fn on_timer(&mut self, id: u64, tag: u64) -> Result<(), CallError> {
        self.call(|bindings, store| bindings.call_on_timer(store, id, tag))
    }

    pub fn on_command(&mut self, call: &CommandCall) -> Result<CommandReply, CallError> {
        self.call(|bindings, store| bindings.call_on_command(store, call))
    }

    pub fn on_reply(&mut self, ticket: u64, reply: &Reply) -> Result<(), CallError> {
        self.call(|bindings, store| bindings.call_on_reply(store, ticket, reply))
    }

    /// Scene Lua calling `ScriptLib.<name>`, a name the plugin defined.
    pub fn on_script_call(
        &mut self,
        name: &str,
        cx: ScriptContext,
        args: &LuaValues,
    ) -> Result<Result<LuaValues, String>, CallError> {
        let answered =
            self.call(|bindings, store| bindings.call_on_script_call(store, name, cx, args))?;

        Ok(answered.and_then(|values| lua_fits(&values).map(|()| values)))
    }

    pub fn on_http(&mut self, request: &HttpRequest) -> Result<HttpReply, CallError> {
        self.call(|bindings, store| bindings.call_on_http(store, request))
    }

    /// Starts the instance ahead of its first call.
    ///
    /// A failure is logged but never counted.
    pub fn warm_up(&mut self) {
        if self.live.is_some() || self.plugin.is_disabled() {
            return;
        }

        if let Err(fault) = self.start() {
            let _entered = self.plugin.log.span().enter();
            warn!(
                "{:?} instance not started ahead of its first call ({}), no fault counted: {}",
                self.kind,
                fault.kind.label(),
                printable(&fault.detail)
            );
        }
    }

    /// Time spent in exports since the last take, instantiation left out.
    pub fn take_spent(&mut self) -> Duration {
        std::mem::take(&mut self.spent)
    }

    /// Creates the instance and runs `init`, so a broken service instance fails its load.
    pub(crate) fn start(&mut self) -> Result<(), Fault> {
        self.live = Some(self.create(self.plugin.code())?);

        Ok(())
    }

    /// An instance of `code` that has run `init`.
    fn create(&self, code: Arc<Code>) -> Result<Live, Fault> {
        let mut state = InstanceState::new(
            self.plugin.clone(),
            Arc::clone(&code),
            self.kind,
            self.clock.clone(),
        )
        .map_err(|error| Fault { kind: FaultKind::Create, detail: error.to_string() })?;
        state.world = self.world;
        let start_deadline = START_DEADLINE.max(self.deadline);
        let mut store = Store::new(engine(), state);
        store.limiter(|state| &mut state.limits);
        store.data_mut().call_ends = Instant::now() + start_deadline;
        store.set_epoch_deadline(deadline_ticks(start_deadline));

        let bindings = match code.pre().instantiate(&mut store) {
            Ok(bindings) => bindings,
            Err(error) => return Err(Fault::from_trap(&error, &store.data().limits)),
        };

        store.data_mut().call_ends = Instant::now() + start_deadline;
        store.set_epoch_deadline(deadline_ticks(start_deadline));
        store.data_mut().in_init = true;
        let init = bindings.call_init(&mut store, &self.plugin.config().config);
        store.data_mut().in_init = false;

        let mut live = Live { code, store, bindings, reported_bytes: 0 };
        live.report_memory();
        match init {
            Ok(Ok(())) => Ok(live),
            Ok(Err(message)) => Err(Fault { kind: FaultKind::Init, detail: message }),
            Err(error) => Err(Fault::from_trap(&error, &live.store.data().limits)),
        }
    }

    fn fail(&self, fault: Fault) -> CallError {
        self.plugin.record_fault(&fault);
        CallError::Fault(fault.kind)
    }

    pub(crate) fn state_mut(&mut self) -> Option<&mut InstanceState> {
        self.live.as_mut().map(|live| live.store.data_mut())
    }

    #[cfg(test)]
    pub(crate) fn set_deadline(&mut self, deadline: Duration) {
        self.deadline = deadline;
    }
}

impl Fault {
    fn from_trap(error: &wasmtime::Error, limits: &Limits) -> Self {
        Self {
            kind: classify(error, limits),
            detail: format!("{error:#}"),
        }
    }

    fn panicked(panic: &(dyn Any + Send)) -> Self {
        let message = panic
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| panic.downcast_ref::<String>().map(String::as_str));

        Self {
            kind: FaultKind::Trap,
            detail: format!(
                "a host function panicked: {}",
                message.unwrap_or("no message")
            ),
        }
    }
}

impl Live {
    /// Wasm memory never shrinks, so only growth is reported.
    fn report_memory(&mut self) {
        let granted = self.store.data().limits.granted_bytes;
        if granted > self.reported_bytes {
            let grown = MemoryChange::Grew(granted - self.reported_bytes);
            self.store.data().plugin().series.memory(grown);
            self.reported_bytes = granted;
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let plugin = self.store.data().plugin().clone();
        plugin
            .series
            .memory(MemoryChange::Freed(self.reported_bytes));
    }
}

/// The operator's `deadline_ms` wins over the default for the kind.
fn call_deadline(kind: InstanceKind, deadline_ms: Option<NonZeroU32>) -> Duration {
    if let Some(deadline_ms) = deadline_ms {
        return Duration::from_millis(deadline_ms.get().into());
    }

    match kind {
        InstanceKind::Service => SERVICE_DEADLINE,
        InstanceKind::World(_) | InstanceKind::Thread(_) => WORLD_DEADLINE,
        InstanceKind::Worker(_) => WORKER_DEADLINE,
    }
}

/// The operator's `memory_mib` wins over the default for the kind.
pub(crate) fn memory_cap(kind: InstanceKind, memory_mib: Option<u32>) -> usize {
    let mib = memory_mib.unwrap_or(match kind {
        InstanceKind::World(_) | InstanceKind::Worker(_) => WORLD_MEMORY_MIB,
        InstanceKind::Service | InstanceKind::Thread(_) => SERVICE_MEMORY_MIB,
    });

    mib as usize * MIB
}

/// Linear memory and table elements summed over the instance, recording a refused growth.
#[derive(Debug)]
pub(crate) struct Limits {
    memory_bytes: usize,
    granted_bytes: usize,
    table_elements: usize,
    memory_refused: bool,
}

impl Limits {
    pub(crate) fn new(memory_bytes: usize) -> Self {
        Self {
            memory_bytes,
            granted_bytes: 0,
            table_elements: 0,
            memory_refused: false,
        }
    }

    /// A refusal the guest survived must not explain a later, unrelated trap.
    fn forget_refusal(&mut self) {
        self.memory_refused = false;
    }
}

impl ResourceLimiter for Limits {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let granted = self.granted_bytes + (desired - current);
        if granted > self.memory_bytes {
            self.memory_refused = true;
            return Ok(false);
        }

        self.granted_bytes = granted;

        Ok(true)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let elements = self.table_elements + (desired - current);
        if elements > MAX_TABLE_ELEMENTS {
            return Ok(false);
        }

        self.table_elements = elements;

        Ok(true)
    }

    fn instances(&self) -> usize {
        MAX_CORE_INSTANCES
    }

    fn tables(&self) -> usize {
        MAX_TABLES
    }

    fn memories(&self) -> usize {
        MAX_MEMORIES
    }
}

/// Names a trap's fault, blaming a refused growth for whatever trap follows it.
///
/// Rust guests abort on a failed allocation, so the trap alone says little.
fn classify(error: &wasmtime::Error, limits: &Limits) -> FaultKind {
    if limits.memory_refused {
        FaultKind::Memory
    } else if error.downcast_ref::<Trap>() == Some(&Trap::Interrupt)
        || error.downcast_ref::<WaitedTooLong>().is_some()
    {
        FaultKind::Deadline
    } else {
        FaultKind::Trap
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;
    use std::thread;

    use open_shen_bootstrap::MountConfig;

    use super::*;
    use crate::testing::{LOGIN, Loaded, TempDir, clock};
    use crate::wit::commands::{CommandOutput, Host as _};
    use crate::wit::events::{GachaRequest, PlayerLogin, SessionToken};
    use crate::wit::host::Host as _;
    use crate::wit::storage::Host as _;
    use crate::wit::types::{CommandStatus, HostError, ServiceKind};

    const STORAGE_LOCAL: &str = "storage.local";

    fn login() -> Event {
        Event::PlayerLoggedIn(PlayerLogin { uid: 10_001, last_ms: 0, now_ms: 1 })
    }

    fn gacha() -> Check {
        Check::GachaPull(GachaRequest {
            uid: 10_001,
            schedule_id: 1,
            gacha_type: 301,
            times: 10,
        })
    }

    #[test]
    fn warming_up_starts_the_instance_ahead_of_its_first_call() {
        let loaded = Loaded::new("warm-up", "noop", &[]);
        let mut worker = loaded.plugin().instance(InstanceKind::Worker(0), clock());

        worker.warm_up();

        assert!(worker.is_live());
    }

    #[test]
    fn warming_up_an_instance_that_cannot_start_counts_no_fault() {
        let dir = TempDir::new("warm-up-mount");
        let folder = dir.path().join("data");
        std::fs::create_dir_all(&folder).unwrap();
        let mount = MountConfig {
            path: folder.clone(),
            mount: "/data".into(),
            write: false,
        };
        let loaded = Loaded::with("warm-up-quiet", "noop", &[], |operator| {
            operator.sandbox.filesystem = vec![mount];
        });
        std::fs::remove_dir(&folder).unwrap();
        let mut warmed = loaded.plugin().instance(InstanceKind::Service, clock());
        let mut called = loaded.plugin().instance(InstanceKind::Service, clock());

        warmed.warm_up();
        let faults_after_warming = loaded.plugin().faults_total();
        let call = called.call(|_, _| Ok(()));

        assert!(!warmed.is_live());
        assert_eq!(faults_after_warming, 0);
        assert_eq!(call, Err(CallError::Fault(FaultKind::Create)));
        assert_eq!(loaded.plugin().faults_total(), 1);
    }

    #[test]
    fn export_time_is_handed_over_once() {
        let loaded = Loaded::new("spent", "noop", &[]);
        let mut world = loaded.world(1);

        world.call(|_, _| Ok(())).unwrap();
        let spent = world.take_spent();

        assert!(spent > Duration::ZERO);
        assert_eq!(world.take_spent(), Duration::ZERO);
    }

    #[test]
    fn a_call_that_loops_hits_its_deadline() {
        let loaded = Loaded::with("deadline", "spin", &[LOGIN], |operator| {
            operator.deadline_ms = None;
        });
        let mut world = loaded.world(1);
        assert_eq!(
            world.on_event(&login()),
            Err(CallError::Fault(FaultKind::Deadline))
        );
        assert!(!world.is_live());
    }

    #[test]
    fn an_allocation_past_the_memory_cap_traps() {
        let loaded = Loaded::with("memory", "memory_hog", &[LOGIN], |operator| {
            operator.memory_mib = Some(4);
        });
        let mut world = loaded.world(1);
        assert_eq!(
            world.on_event(&login()),
            Err(CallError::Fault(FaultKind::Memory))
        );
    }

    #[test]
    fn a_panic_faults_and_the_next_call_gets_a_fresh_instance() {
        let loaded = Loaded::new("recreate", "panicker", &[LOGIN]);
        let mut world = loaded.world(1);
        assert_eq!(
            world.on_event(&login()),
            Err(CallError::Fault(FaultKind::Trap))
        );
        assert!(!world.is_live());

        assert_eq!(world.on_timer(1, 2), Ok(()));
        assert!(world.is_live());
    }

    #[test]
    fn a_panicking_packet_hook_passes_and_a_panicking_check_allows() {
        let loaded = Loaded::new("fault-hooks", "panicker", &[LOGIN]);
        let mut world = loaded.world(1);
        let target = PacketTarget::Player(10_001);
        let token = Check::SessionToken(SessionToken {
            session: 7,
            uid: 10_001,
            account_id: "7".into(),
            address: "10.1.2.3".into(),
        });

        let action = world.on_packet(Direction::ToServer, &target, MessageKind::PingReq, &[]);
        assert!(matches!(action, PacketAction::Pass));
        assert!(!world.is_live());

        assert!(matches!(world.on_check(&token), Verdict::Allow));
        assert!(!world.is_live());
    }

    /// A world call runs on a tokio worker, where blocking on tokio panics.
    fn on_a_tokio_worker(fixture: &str) -> Result<(), CallError> {
        let loaded = Loaded::new(fixture, fixture, &[LOGIN]);
        let mut world = loaded.world(1);
        let runtime = tokio::runtime::Runtime::new().unwrap();

        let call = runtime.spawn(async move { world.on_event(&login()) });

        runtime
            .block_on(call)
            .expect("the world call returns instead of panicking")
    }

    #[test]
    fn a_guest_panic_on_a_tokio_worker_faults_as_a_trap() {
        assert_eq!(
            on_a_tokio_worker("panicker"),
            Err(CallError::Fault(FaultKind::Trap))
        );
    }

    #[test]
    fn a_guest_printing_on_a_tokio_worker_returns() {
        assert_eq!(on_a_tokio_worker("printer"), Ok(()));
    }

    #[test]
    fn a_host_panic_during_a_call_faults_as_a_trap() {
        let loaded = Loaded::new("host-panic", "noop", &[]);
        let mut world = loaded.world(1);

        let result = world.call(|_, _| -> wasmtime::Result<()> { panic!("a host bug") });

        assert_eq!(result, Err(CallError::Fault(FaultKind::Trap)));
        assert!(!world.is_live());
    }

    #[test]
    fn a_world_call_that_sleeps_faults_at_once() {
        let loaded = Loaded::new("world-sleep", "sleeper", &[LOGIN]);
        let mut world = loaded.world(1);
        let started = Instant::now();

        assert_eq!(
            world.on_event(&login()),
            Err(CallError::Fault(FaultKind::Deadline))
        );
        assert!(started.elapsed() < SERVICE_DEADLINE * 10);
    }

    #[test]
    fn a_service_call_that_sleeps_is_cut_at_its_deadline() {
        let loaded = Loaded::with("service-sleep", "sleeper", &[LOGIN], |operator| {
            operator.deadline_ms = None;
        });
        let mut service = loaded.plugin().instance(InstanceKind::Service, clock());
        let started = Instant::now();

        assert_eq!(
            service.on_event(&login()),
            Err(CallError::Fault(FaultKind::Deadline))
        );
        assert!(started.elapsed() < SERVICE_DEADLINE * 10);
    }

    #[test]
    fn the_sixth_fault_in_a_minute_disables_the_plugin_on_this_process() {
        let loaded = Loaded::new("breaker", "panicker", &[LOGIN]);
        let mut world = loaded.world(1);
        for _ in 0..5 {
            assert!(world.on_event(&login()).is_err());
        }
        assert!(!loaded.plugin().is_disabled());

        assert_eq!(
            world.on_event(&login()),
            Err(CallError::Fault(FaultKind::Trap))
        );
        assert!(loaded.plugin().is_disabled());
        assert_eq!(world.on_timer(1, 2), Err(CallError::Disabled));

        loaded.plugin().enable();
        assert_eq!(world.on_timer(1, 2), Ok(()));
    }

    #[test]
    fn a_check_whose_call_times_out_allows() {
        let loaded = Loaded::new("check-allows", "noop", &[]);
        let mut world = loaded.world(1);
        assert_eq!(world.on_timer(1, 2), Ok(()));

        world.set_deadline(Duration::ZERO);
        assert!(matches!(world.on_check(&gacha()), Verdict::Allow));
        assert!(!world.is_live());
    }

    #[test]
    fn local_storage_is_shared_by_the_plugins_instances() {
        let loaded = Loaded::new("local-shared", "noop", &[STORAGE_LOCAL]);
        let written = loaded
            .world(1)
            .call(|_, store| Ok(store.data_mut().local_set("hits".into(), Some(vec![3]))));
        assert!(matches!(written, Ok(Ok(()))));

        let read = loaded
            .world(2)
            .call(|_, store| Ok(store.data_mut().local_get("hits".into())));
        assert!(matches!(read, Ok(Ok(Some(value))) if value == [3]));
    }

    #[test]
    fn local_storage_without_its_capability_answers_denied() {
        let loaded = Loaded::new("local-denied", "noop", &[]);
        let read = loaded
            .world(1)
            .call(|_, store| Ok(store.data_mut().local_get("hits".into())));
        assert!(matches!(read, Ok(Err(HostError::Denied(node))) if node == STORAGE_LOCAL));
    }

    #[test]
    fn world_local_rows_stay_with_their_world_and_go_with_it() {
        let loaded = Loaded::new("world-local", "noop", &[]);
        let set = |world: u64, value: u8| {
            loaded
                .world(world)
                .call(|_, store| Ok(store.data_mut().world_set("hits".into(), Some(vec![value]))))
        };
        let get = |world: u64| {
            let read = loaded
                .world(world)
                .call(|_, store| Ok(store.data_mut().world_get("hits".into())));
            read.unwrap().unwrap()
        };

        assert!(matches!(set(1, 3), Ok(Ok(()))));
        assert!(matches!(set(2, 4), Ok(Ok(()))));
        assert_eq!(get(1), Some(vec![3]));
        assert_eq!(get(2), Some(vec![4]));

        loaded.plugin().forget_world(1);
        assert_eq!(get(1), None);
        assert_eq!(get(2), Some(vec![4]));
    }

    #[test]
    fn a_service_instance_has_no_world_local_rows() {
        let loaded = Loaded::new("world-local-service", "noop", &[]);
        let mut service = loaded.plugin().instance(InstanceKind::Service, clock());

        let read = service.call(|_, store| Ok(store.data_mut().world_get("hits".into())));

        assert!(matches!(read, Ok(Err(HostError::WrongInstance))));
    }

    #[test]
    fn a_later_reply_reaches_the_call_waiting_for_it_once() {
        let loaded = Loaded::new("later-reply", "noop", &[]);
        let (answered, answer) = std::sync::mpsc::channel();
        let call = loaded.plugin().await_reply(move |output| {
            let _ = answered.send(output.status);
        });
        let output = || CommandOutput { status: CommandStatus::Warning, lines: Vec::new() };

        let replied = loaded.world(1).call(|_, store| {
            let state = store.data_mut();
            Ok([state.reply(call, output()), state.reply(call, output())])
        });

        let [first, again] = replied.unwrap();
        assert!(first.is_ok());
        assert!(matches!(again, Err(HostError::NotFound)));
        assert_eq!(answer.try_recv(), Ok(CommandStatus::Warning));
    }

    #[test]
    fn a_forgotten_call_takes_no_reply() {
        let loaded = Loaded::new("forgotten-reply", "noop", &[]);
        let call = loaded
            .plugin()
            .await_reply(|_| panic!("answered a forgotten call"));
        loaded.plugin().forget_reply(call);

        let replied = loaded.world(1).call(|_, store| {
            let output = CommandOutput { status: CommandStatus::Success, lines: Vec::new() };
            Ok(store.data_mut().reply(call, output))
        });

        assert!(matches!(replied, Ok(Err(HostError::NotFound))));
    }

    #[test]
    fn context_names_the_server_and_the_calling_world() {
        let loaded = Loaded::new("context", "noop", &[]);
        let context = loaded
            .world(7)
            .call(|_, store| Ok(store.data_mut().context()))
            .unwrap();
        assert_eq!(context.plugin, "noop");
        assert_eq!(context.service, ServiceKind::Game);
        assert_eq!(context.region.as_deref(), Some("dev"));
        assert_eq!(context.server_id, 1);
        assert_eq!(context.world, Some(7));
        assert!(matches!(context.instance, InstanceKind::World(7)));
    }

    #[test]
    fn a_world_instance_gets_16_mib_unless_the_operator_says_otherwise() {
        assert_eq!(memory_cap(InstanceKind::World(1), None), 16 * MIB);
        assert_eq!(memory_cap(InstanceKind::Service, None), 64 * MIB);
        assert_eq!(memory_cap(InstanceKind::World(1), Some(4)), 4 * MIB);
    }

    #[test]
    fn a_world_call_gets_2_ms_unless_the_operator_says_otherwise() {
        assert_eq!(call_deadline(InstanceKind::World(1), None), WORLD_DEADLINE);
        assert_eq!(call_deadline(InstanceKind::Service, None), SERVICE_DEADLINE);
        assert_eq!(
            call_deadline(InstanceKind::Worker(0), None),
            WORKER_DEADLINE
        );

        let operator = Duration::from_millis(9);
        assert_eq!(
            call_deadline(InstanceKind::World(1), NonZeroU32::new(9)),
            operator
        );
        assert_eq!(
            call_deadline(InstanceKind::Service, NonZeroU32::new(9)),
            operator
        );
    }

    #[test]
    fn two_memories_share_one_cap() {
        let mut limits = Limits::new(3 * MIB);
        assert!(limits.memory_growing(0, 2 * MIB, None).unwrap());
        assert!(!limits.memory_growing(0, 2 * MIB, None).unwrap());
        assert!(limits.memory_growing(0, MIB, None).unwrap());
        assert_eq!(limits.granted_bytes, 3 * MIB);
    }

    #[test]
    fn two_tables_share_one_element_cap() {
        let mut limits = Limits::new(MIB);
        let half = MAX_TABLE_ELEMENTS / 2;
        assert!(limits.table_growing(0, half, None).unwrap());
        assert!(limits.table_growing(0, half, None).unwrap());
        assert!(!limits.table_growing(0, 1, None).unwrap());
    }

    #[test]
    fn growth_past_the_cap_is_refused_and_remembered() {
        let mut limits = Limits::new(2 * MIB);
        assert!(limits.memory_growing(0, MIB, None).unwrap());
        assert!(!limits.memory_growing(MIB, 3 * MIB, None).unwrap());
        assert!(limits.memory_refused);
        assert_eq!(limits.granted_bytes, MIB);
    }

    /// Run with `--release --ignored --nocapture`: what one export costs on a no-op world instance.
    #[test]
    #[ignore = "a benchmark, run by hand in release"]
    fn plugin_call() {
        const CALLS: u32 = 100_000;
        let loaded = Loaded::new("plugin-call", "noop", &[]);
        let mut world = loaded.world(1);
        let event = login();
        world.on_event(&event).unwrap();

        let started = Instant::now();
        for _ in 0..CALLS {
            world.on_event(&event).unwrap();
        }

        let each = started.elapsed() / CALLS;
        println!(
            "plugin_call: {} ns per `on-event` on a no-op guest",
            each.as_nanos()
        );
    }

    /// Run with `--release --ignored --nocapture`: starting 1,000 worlds with 3 Rust plugins each.
    #[test]
    #[ignore = "a benchmark, run by hand in release"]
    fn plugin_instances() {
        const WORLDS: u64 = 1_000;
        const MONSTER_DIED: &str = "event.game.monster.died";
        const COMMANDS: &str = "command.register";
        const SYSTEM_MESSAGE: &str = "game.write.system_message";
        let plugins = [
            Loaded::new("instances-noop", "noop", &[]),
            Loaded::new(
                "instances-greeter",
                "greeter",
                &[LOGIN, COMMANDS, SYSTEM_MESSAGE],
            ),
            Loaded::new("instances-kills", "kill_counter", &[MONSTER_DIED, COMMANDS]),
        ];
        let resident = resident_kib();

        let started = Instant::now();
        let mut worlds = Vec::new();
        for world in 1..=WORLDS {
            for plugin in &plugins {
                let mut instance = plugin.world(world);
                instance.start().unwrap();
                worlds.push(instance);
            }
        }
        let elapsed = started.elapsed();
        let grown = resident_kib().saturating_sub(resident);

        println!(
            "plugin_instances: {WORLDS} worlds x {} plugins, {:?} and {} KiB resident per world",
            plugins.len(),
            elapsed / u32::try_from(WORLDS).unwrap(),
            grown / WORLDS
        );
        drop(worlds);
    }

    /// Run with `--release --ignored --nocapture`: 1,000 worlds sharing 4 threads' instances.
    #[test]
    #[ignore = "a benchmark, run by hand in release"]
    fn plugin_instances_on_threads() {
        const WORLDS: u64 = 1_000;
        const THREADS: u64 = 4;
        const NODES: &[&str] = &[LOGIN, "command.register", "game.write.system_message"];

        for fixture in ["greeter", "greeter_ts", "greeter_py", "greeter_cs"] {
            let loaded = Loaded::new(&format!("threads-{fixture}"), fixture, NODES);
            let resident = resident_kib();
            let done = Barrier::new(usize::try_from(THREADS).unwrap() + 1);

            let (first, rest, grown) = thread::scope(|scope| {
                let (loaded, done) = (&loaded, &done);
                let workers: Vec<_> = (0..THREADS)
                    .map(|thread| scope.spawn(move || logins(loaded, thread, done)))
                    .collect();
                done.wait();
                let grown = resident_kib().saturating_sub(resident);
                done.wait();
                let timings = workers.into_iter().map(|worker| worker.join().unwrap());
                let (first, rest) = timings.fold((Duration::ZERO, Duration::ZERO), |sum, add| {
                    (sum.0 + add.0, sum.1 + add.1)
                });

                (first, rest, grown)
            });

            let threads = u32::try_from(THREADS).unwrap();
            let calls = u32::try_from(WORLDS - THREADS).unwrap();
            println!(
                "plugin_instances_on_threads: {fixture}, {WORLDS} worlds on {THREADS} threads: \
                 {:?} to start each thread's instance, {:?} per later login, {} KiB resident per thread",
                first / threads,
                rest / calls,
                grown / THREADS
            );
        }

        /// One login per world of `thread`'s share; the first call's time, then the rest's.
        fn logins(loaded: &Loaded, thread: u64, done: &Barrier) -> (Duration, Duration) {
            let mut times = Vec::new();
            for world in (thread..WORLDS).step_by(usize::try_from(THREADS).unwrap()) {
                let started = Instant::now();
                let mut instance = loaded.plugin().thread_instance(&clock(), world).unwrap();
                instance.on_event(&login()).unwrap();
                times.push(started.elapsed());
            }
            done.wait();
            done.wait();

            (times[0], times[1..].iter().sum())
        }
    }

    /// The process's resident set from `/proc`, 0 where there is none.
    fn resident_kib() -> u64 {
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let line = status.lines().find(|line| line.starts_with("VmRSS:"));
        let kib = line.and_then(|line| line.split_whitespace().nth(1));

        kib.and_then(|kib| kib.parse().ok()).unwrap_or(0)
    }
}
