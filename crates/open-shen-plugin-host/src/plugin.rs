use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use open_shen_bootstrap::PluginConfig;
use open_shen_transport::{Identity, Scope};
use open_shen_types::PermissionNode;
use tracing::{error, warn};

use crate::breaker::FaultWindow;
use crate::capability::Capabilities;
use crate::instance::{Clock, Fault, PluginInstance, memory_cap};
use crate::kv::Watches;
use crate::log::PluginLog;
use crate::manifest::{Manifest, PluginId};
use crate::messages::{Messaging, TokenBucket};
use crate::registrations::Registrations;
use crate::sandbox::Sandbox;
use crate::series::PluginSeries;
use crate::service::{PostError, ServiceJob, post};
use crate::state::InstanceState;
use crate::store::{LocalStore, WorldStores};
use crate::unsupported::unsupported;
use crate::wit::PluginPre;
use crate::wit::commands::CommandOutput;
use crate::wit::events::EventKind;
use crate::wit::messages::Message;
use crate::wit::types::{HostError, InstanceKind, SandboxGrants};

const MESSAGE_RECEIVE: &str = "message.receive";

/// A plugin loaded into this process: what every one of its instances shares.
pub struct LoadedPlugin {
    manifest: Manifest,
    sha256: String,
    config: PluginConfig,
    capabilities: Capabilities,
    identity: Identity,
    raised: &'static [EventKind],
    pre: PluginPre<InstanceState>,
    pub(crate) sandbox: Sandbox,
    pub(crate) log: Arc<PluginLog>,
    pub(crate) series: PluginSeries,
    registrations: Mutex<Registrations>,
    local: Mutex<LocalStore>,
    /// By world task id, dropped with the world.
    worlds: Mutex<WorldStores>,
    watches: Mutex<Watches>,
    /// Bytes the local store may hold, and every world's rows together.
    store_cap: usize,
    last_ticket: AtomicU64,
    replies: Mutex<Replies>,
    faults: Mutex<FaultWindow>,
    disabled: AtomicBool,
    service: OnceLock<SyncSender<ServiceJob>>,
    pub(crate) messaging: Arc<Messaging>,
    bucket: Mutex<TokenBucket>,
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
    pub(crate) manifest: Manifest,
    pub(crate) sha256: String,
    pub(crate) config: PluginConfig,
    pub(crate) capabilities: Capabilities,
    pub(crate) sandbox: Sandbox,
    pub(crate) identity: Identity,
    pub(crate) raised: &'static [EventKind],
    pub(crate) pre: PluginPre<InstanceState>,
    pub(crate) messaging: Arc<Messaging>,
}

impl LoadedPlugin {
    pub(crate) fn new(parts: Parts) -> Self {
        let id = &parts.manifest.id;
        let store_cap = memory_cap(InstanceKind::Service, parts.config.memory_mib);
        Self {
            log: Arc::new(PluginLog::new(id)),
            series: PluginSeries::new(id),
            manifest: parts.manifest,
            sha256: parts.sha256,
            config: parts.config,
            capabilities: parts.capabilities,
            identity: parts.identity,
            raised: parts.raised,
            pre: parts.pre,
            sandbox: parts.sandbox,
            registrations: Mutex::new(Registrations::default()),
            local: Mutex::new(LocalStore::default()),
            worlds: Mutex::new(WorldStores::default()),
            watches: Mutex::new(Watches::default()),
            store_cap,
            last_ticket: AtomicU64::new(0),
            replies: Mutex::new(Replies::default()),
            faults: Mutex::new(FaultWindow::default()),
            disabled: AtomicBool::new(false),
            service: OnceLock::new(),
            messaging: parts.messaging,
            bucket: Mutex::new(TokenBucket::new(Instant::now())),
        }
    }

    pub fn id(&self) -> &PluginId {
        &self.manifest.id
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// Hex, of `plugin.wasm`.
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    pub fn config(&self) -> &PluginConfig {
        &self.config
    }

    pub fn priority(&self) -> i32 {
        self.config.priority
    }

    pub fn capabilities(&self) -> &Capabilities {
        &self.capabilities
    }

    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    pub fn sandbox_grants(&self) -> SandboxGrants {
        self.sandbox.grants()
    }

    /// A copy, fixed once the service instance's `init` returns.
    pub fn registrations(&self) -> Registrations {
        self.registrations_mut().clone()
    }

    /// A world or thread instance for the game's glue.
    ///
    /// Nothing runs until its first call.
    pub fn instance(self: &Arc<Self>, kind: InstanceKind, clock: Clock) -> PluginInstance {
        PluginInstance::new(self.clone(), kind, clock)
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled.load(Ordering::Relaxed)
    }

    /// Lifts the fault breaker.
    ///
    /// The next call creates a fresh instance.
    pub fn enable(&self) {
        self.faults().clear();
        self.disabled.store(false, Ordering::Relaxed);
    }

    /// Does the role this plugin loaded into ever raise `kind`? Every regional one hears node's.
    pub(crate) fn raises(&self, kind: EventKind) -> bool {
        let regional = matches!(self.identity.scope, Scope::Region(_));

        self.raised.contains(&kind) || (kind == EventKind::NodeServerChanged && regional)
    }

    /// May other plugins' messages reach it?
    pub(crate) fn receives(&self) -> bool {
        let node = PermissionNode::parse(MESSAGE_RECEIVE).expect("a valid node");

        !self.is_disabled() && self.capabilities.allows(&node)
    }

    pub(crate) fn pre(&self) -> &PluginPre<InstanceState> {
        &self.pre
    }

    pub(crate) fn registrations_mut(&self) -> MutexGuard<'_, Registrations> {
        self.registrations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn local(&self) -> MutexGuard<'_, LocalStore> {
        self.local.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn worlds(&self) -> MutexGuard<'_, WorldStores> {
        self.worlds.lock().unwrap_or_else(PoisonError::into_inner)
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
        warn!("plugin faulted ({}): {}", fault.kind.label(), fault.detail);
        self.series.fault(fault.kind);

        if self.faults().record(Instant::now()) && !self.disabled.swap(true, Ordering::Relaxed) {
            error!("plugin disabled on this process: too many faults in a minute");
        }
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
