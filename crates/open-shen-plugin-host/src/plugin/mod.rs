mod breaker;
pub(crate) mod capability;
pub(crate) mod log;
pub(crate) mod manifest;
pub(crate) mod registrations;
pub(crate) mod series;
pub(crate) mod store;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use open_shen_bootstrap::PluginConfig;
use open_shen_transport::{Identity, Scope};
use open_shen_types::PermissionNode;
use tracing::{error, warn};

use crate::engine::sandbox::Sandbox;
use crate::imports::kv::Watches;
use crate::imports::messages::{Messaging, TokenBucket};
use crate::imports::unsupported::unsupported;
use crate::instance::service::{PostError, ServiceJob, post};
use crate::instance::state::InstanceState;
use crate::instance::thread::ThreadSlots;
use crate::instance::{Clock, Fault, FaultKind, PluginInstance, memory_cap};
use crate::plugin::breaker::FaultWindow;
use crate::plugin::capability::Capabilities;
use crate::plugin::log::{PluginLog, printable};
use crate::plugin::manifest::{Manifest, PluginId};
use crate::plugin::registrations::Registrations;
use crate::plugin::series::PluginSeries;
use crate::plugin::store::{LocalStore, WorldStores};
use crate::wit::PluginPre;
use crate::wit::commands::CommandOutput;
use crate::wit::events::EventKind;
use crate::wit::http::HttpResponse;
use crate::wit::messages::Message;
use crate::wit::types::{HostError, InstanceKind, SandboxGrants};

const MESSAGE_RECEIVE: &str = "message.receive";

/// A plugin loaded into this process: what every one of its instances shares.
pub struct LoadedPlugin {
    id: PluginId,
    /// Swapped whole by a reload; an instance keeps the build it started from.
    code: ArcSwap<Code>,
    config: PluginConfig,
    identity: Identity,
    raised: &'static [EventKind],
    pub(crate) sandbox: Sandbox,
    pub(crate) log: Arc<PluginLog>,
    pub(crate) series: PluginSeries,
    local: Mutex<LocalStore>,
    /// By world task id, dropped with the world.
    worlds: Mutex<WorldStores>,
    threads: Mutex<ThreadSlots>,
    watches: Mutex<Watches>,
    /// Bytes the local store may hold, and every world's rows together.
    store_cap: usize,
    last_ticket: AtomicU64,
    replies: Mutex<Replies>,
    faults: Mutex<FaultWindow>,
    fault_count: AtomicU64,
    /// Tripped by the fault breaker.
    faulted: AtomicBool,
    /// Set by an operator through admin.
    disabled: AtomicBool,
    service: OnceLock<SyncSender<ServiceJob>>,
    pub(crate) messaging: Arc<Messaging>,
    bucket: Mutex<TokenBucket>,
    http: Mutex<Pending>,
}

/// One build of a plugin: its manifest, bytes, grants, compiled component and registrations.
pub struct Code {
    manifest: Manifest,
    sha256: String,
    capabilities: Capabilities,
    pre: PluginPre<InstanceState>,
    registrations: Mutex<Registrations>,
}

/// Whether a plugin's calls run on this process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginState {
    Running,
    /// An operator disabled it.
    Disabled,
    /// The fault breaker tripped.
    Faulted,
}

/// Takes the answer to an HTTP request whose `on-http` answered `pending`.
pub(crate) type HttpAnswer = tokio::sync::oneshot::Sender<HttpResponse>;

/// HTTP requests waiting for `http.respond`, by request id.
#[derive(Default)]
struct Pending {
    last_request: u64,
    waiting: HashMap<u64, HttpAnswer>,
}

/// Takes a command's answer, given later through `commands.reply`.
type Answer = Box<dyn FnOnce(CommandOutput) + Send>;

/// The command calls still waiting for their answer, by call id.
#[derive(Default)]
struct Replies {
    last_call: u64,
    waiting: HashMap<u64, Answer>,
}

/// Everything `LoadedPlugin::new` takes, checked by the loader.
pub(crate) struct Parts {
    pub(crate) code: Code,
    pub(crate) config: PluginConfig,
    pub(crate) sandbox: Sandbox,
    pub(crate) identity: Identity,
    pub(crate) raised: &'static [EventKind],
    pub(crate) messaging: Arc<Messaging>,
}

impl Code {
    pub(crate) fn new(
        manifest: Manifest,
        sha256: String,
        capabilities: Capabilities,
        pre: PluginPre<InstanceState>,
    ) -> Self {
        Self {
            manifest,
            sha256,
            capabilities,
            pre,
            registrations: Mutex::default(),
        }
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// Hex, of `plugin.wasm`.
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    pub fn capabilities(&self) -> &Capabilities {
        &self.capabilities
    }

    /// A copy, fixed once the service instance's `init` returns.
    pub fn registrations(&self) -> Registrations {
        self.registrations_mut().clone()
    }

    pub(crate) fn pre(&self) -> &PluginPre<InstanceState> {
        &self.pre
    }

    pub(crate) fn registrations_mut(&self) -> MutexGuard<'_, Registrations> {
        self.registrations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl LoadedPlugin {
    pub(crate) fn new(parts: Parts) -> Self {
        let id = parts.code.manifest.id.clone();
        let store_cap = memory_cap(InstanceKind::Service, parts.config.memory_mib);
        Self {
            log: Arc::new(PluginLog::new(&id)),
            series: PluginSeries::new(&id),
            id,
            code: ArcSwap::from_pointee(parts.code),
            config: parts.config,
            identity: parts.identity,
            raised: parts.raised,
            sandbox: parts.sandbox,
            local: Mutex::new(LocalStore::default()),
            worlds: Mutex::new(WorldStores::default()),
            threads: Mutex::default(),
            watches: Mutex::new(Watches::default()),
            store_cap,
            last_ticket: AtomicU64::new(0),
            replies: Mutex::new(Replies::default()),
            faults: Mutex::new(FaultWindow::default()),
            fault_count: AtomicU64::new(0),
            faulted: AtomicBool::new(false),
            disabled: AtomicBool::new(false),
            service: OnceLock::new(),
            messaging: parts.messaging,
            bucket: Mutex::new(TokenBucket::new(Instant::now())),
            http: Mutex::default(),
        }
    }

    pub fn id(&self) -> &PluginId {
        &self.id
    }

    /// The build new instances start from.
    pub fn code(&self) -> Arc<Code> {
        self.code.load_full()
    }

    /// Is `code` the build new instances start from?
    pub(crate) fn runs(&self, code: &Arc<Code>) -> bool {
        Arc::ptr_eq(&self.code.load(), code)
    }

    /// Later instances start from `code`. Live ones move over at their next call.
    pub(crate) fn set_code(&self, code: Arc<Code>) {
        self.code.store(code);
    }

    pub fn config(&self) -> &PluginConfig {
        &self.config
    }

    pub fn priority(&self) -> i32 {
        self.config.priority
    }

    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    pub fn sandbox_grants(&self) -> SandboxGrants {
        self.sandbox.grants()
    }

    /// The current build's, fixed once its service instance's `init` returns.
    pub fn registrations(&self) -> Registrations {
        self.code().registrations()
    }

    /// Reads the current build's registrations without copying them.
    pub fn with_registrations<R>(&self, read: impl FnOnce(&Registrations) -> R) -> R {
        read(&self.code.load().registrations_mut())
    }

    /// A world or thread instance for the game's glue.
    ///
    /// Nothing runs until its first call.
    pub fn instance(self: &Arc<Self>, kind: InstanceKind, clock: Clock) -> PluginInstance {
        PluginInstance::new(self.clone(), kind, clock)
    }

    /// Disabled by an operator or by the fault breaker.
    pub fn is_disabled(&self) -> bool {
        self.state() != PluginState::Running
    }

    /// An operator's disable wins over the breaker.
    pub fn state(&self) -> PluginState {
        if self.disabled.load(Ordering::Relaxed) {
            PluginState::Disabled
        } else if self.faulted.load(Ordering::Relaxed) {
            PluginState::Faulted
        } else {
            PluginState::Running
        }
    }

    /// Every fault on this process since it loaded.
    pub fn faults_total(&self) -> u64 {
        self.fault_count.load(Ordering::Relaxed)
    }

    /// Lifts an operator's disable and the fault breaker.
    ///
    /// The next call creates a fresh instance.
    pub fn enable(&self) {
        self.faults().clear();
        self.faulted.store(false, Ordering::Relaxed);
        self.disabled.store(false, Ordering::Relaxed);
    }

    /// Refuses every call until `enable`; live instances are kept.
    pub fn disable(&self) {
        self.disabled.store(true, Ordering::Relaxed);
    }

    /// Lifts the fault breaker only, as a new build may have fixed what tripped it.
    pub(crate) fn clear_faults(&self) {
        self.faults().clear();
        self.faulted.store(false, Ordering::Relaxed);
    }

    /// Does the role this plugin loaded into ever raise `kind`? Every regional one hears node's.
    pub(crate) fn raises(&self, kind: EventKind) -> bool {
        let regional = matches!(self.identity.scope, Scope::Region(_));

        self.raised.contains(&kind) || (kind == EventKind::NodeServerChanged && regional)
    }

    /// May other plugins' messages reach it?
    pub(crate) fn receives(&self) -> bool {
        let node = PermissionNode::parse(MESSAGE_RECEIVE).expect("a valid node");

        !self.is_disabled() && self.code().capabilities().allows(&node)
    }

    pub(crate) fn local(&self) -> MutexGuard<'_, LocalStore> {
        self.local.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn worlds(&self) -> MutexGuard<'_, WorldStores> {
        self.worlds.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn threads(&self) -> MutexGuard<'_, ThreadSlots> {
        self.threads.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn watches(&self) -> MutexGuard<'_, Watches> {
        self.watches.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn store_cap(&self) -> usize {
        self.store_cap
    }

    /// Drops the world's store, as the world unloads.
    pub fn forget_world(&self, world: u64) {
        self.worlds().forget(world);
    }

    /// A ticket no other call of this plugin in this process holds, for its `on-reply`.
    pub fn next_ticket(&self) -> u64 {
        self.last_ticket.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// The id of a command call whose answer `answer` takes, if it comes later.
    pub fn await_reply(&self, answer: impl FnOnce(CommandOutput) + Send + 'static) -> u64 {
        let mut replies = self.replies();
        replies.last_call += 1;
        let call = replies.last_call;
        replies.waiting.insert(call, Box::new(answer));

        call
    }

    /// Stops waiting for the call's answer: it came at once, or it came too late.
    pub fn forget_reply(&self, call: u64) {
        self.replies().waiting.remove(&call);
    }

    /// Hands `output` to the call waiting for it.
    pub(crate) fn answer(&self, call: u64, output: CommandOutput) -> Result<(), HostError> {
        let answer = self.replies().waiting.remove(&call);
        let answer = answer.ok_or(HostError::NotFound)?;
        answer(output);

        Ok(())
    }

    fn replies(&self) -> MutexGuard<'_, Replies> {
        self.replies.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The id of an HTTP request whose answer `answer` takes, if it comes later.
    pub(crate) fn await_http(&self, answer: HttpAnswer) -> u64 {
        let mut pending = self.pending_http();
        pending.last_request += 1;
        let request = pending.last_request;
        pending.waiting.insert(request, answer);

        request
    }

    /// Takes the request's answer slot, so only one answer gets through.
    pub(crate) fn answer_http(&self, request: u64) -> Option<HttpAnswer> {
        self.pending_http().waiting.remove(&request)
    }

    fn pending_http(&self) -> MutexGuard<'_, Pending> {
        self.http.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn set_service(&self, jobs: SyncSender<ServiceJob>) {
        let _ = self.service.set(jobs);
    }

    pub(crate) fn post_to_service(&self, message: Message) -> Result<(), HostError> {
        let Some(jobs) = self.service.get() else {
            return Err(unsupported(
                "host.post-local before the service instance starts",
            ));
        };

        posted(post(jobs, ServiceJob::Message(message)))
    }

    /// Runs `job` on the service thread, after the jobs already queued.
    pub(crate) fn run_on_service(
        &self,
        job: impl FnOnce(&mut PluginInstance) + Send + 'static,
    ) -> Result<(), HostError> {
        let Some(jobs) = self.service.get() else {
            return Err(HostError::NotLoaded);
        };

        posted(post(jobs, ServiceJob::Run(Box::new(job))))
    }

    pub(crate) fn bucket(&self) -> MutexGuard<'_, TokenBucket> {
        self.bucket.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Logs and counts the fault.
    ///
    /// Past the breaker's limit the plugin stops on this process.
    pub(crate) fn record_fault(&self, fault: &Fault) {
        let _entered = self.log.span().enter();
        let detail = printable(&fault.detail);
        warn!("plugin faulted ({}): {detail}", fault.kind.label());
        self.series.fault(fault.kind);
        self.fault_count.fetch_add(1, Ordering::Relaxed);

        if self.faults().record(Instant::now()) && !self.faulted.swap(true, Ordering::Relaxed) {
            error!("plugin disabled on this process: too many faults in a minute");
        }
    }

    /// Counts a deadline fault for calls that together ran past a role's `budget`.
    pub fn overran(&self, spent: Duration, budget: Duration) {
        let detail = format!("its calls took {spent:?} of a {budget:?} budget");
        self.record_fault(&Fault { kind: FaultKind::Deadline, detail });
    }

    fn faults(&self) -> MutexGuard<'_, FaultWindow> {
        self.faults.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn posted(result: Result<(), PostError>) -> Result<(), HostError> {
    match result {
        Ok(()) => Ok(()),
        Err(PostError::Full) => Err(HostError::LimitReached("service queue".into())),
        Err(PostError::Stopped) => Err(HostError::NotLoaded),
    }
}
