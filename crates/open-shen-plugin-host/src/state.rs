use std::sync::Arc;
use std::time::{Duration, Instant};

use open_shen_transport::{Scope, ServiceKind};
use open_shen_types::PermissionNode;
use rand_core::{Rng, SeedableRng};
use rand_pcg::Pcg64Mcg;
use wasmtime::component::ResourceTable;
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

use crate::game;
use crate::instance::{Clock, Limits, memory_cap};
use crate::plugin::LoadedPlugin;
use crate::registrations::{check_node, event_node};
use crate::sandbox::{HostIo, SandboxError};
use crate::service::Timers;
use crate::session::SessionCall;
use crate::store::StoreError;
use crate::unsupported::unsupported;
use crate::wasi_io::{Io, Wait};
use crate::wit::commands::{self, CommandOutput, CommandSpec};
use crate::wit::events::{CheckKind, EventKind, Mode};
use crate::wit::host::{self, LocalTarget, LogLevel, PluginContext, TimerRepeat};
use crate::wit::messages::{Message, Sender};
use crate::wit::types::{self, HostError, InstanceKind, Peer};
use crate::wit::{metrics, storage};

const MAX_CHANNEL_BYTES: usize = 64;
const MAX_PAYLOAD_BYTES: usize = 64 * 1024;
/// Host calls with side effects one call into a plugin may make.
const MAX_MUTATIONS: u32 = 64;
/// Commands one plugin may register.
const MAX_COMMANDS: usize = 64;
const STORAGE_LOCAL: &str = "storage.local";
const STORAGE_PLAYER: &str = "storage.player";
const COMMAND_REGISTER: &str = "command.register";

/// What one instance's store holds: its plugin, its limits, its WASI context and its timers.
pub struct InstanceState {
    plugin: Arc<LoadedPlugin>,
    kind: InstanceKind,
    clock: Clock,
    rng: Pcg64Mcg,
    pub(crate) limits: Limits,
    pub(crate) timers: Timers,
    /// Registrations are taken only while the service instance runs `init`.
    pub(crate) in_init: bool,
    /// The running call's deadline, which a WASI call that waits may not pass.
    pub(crate) call_ends: Instant,
    /// Host calls with side effects made in the running call.
    pub(crate) mutations: u32,
    /// The gate session of the running worker call.
    pub(crate) session: Option<SessionCall>,
    wasi: WasiCtx,
    table: ResourceTable,
}

impl InstanceState {
    pub(crate) fn new(
        plugin: Arc<LoadedPlugin>,
        kind: InstanceKind,
        clock: Clock,
    ) -> Result<Self, SandboxError> {
        let io = match kind {
            InstanceKind::Service => HostIo::Allowed,
            _ => HostIo::Refused,
        };
        let wasi = plugin.sandbox.wasi(&plugin.log, &clock, io)?;
        let limits = Limits::new(memory_cap(kind, plugin.config().memory_mib));

        Ok(Self {
            rng: Pcg64Mcg::seed_from_u64(rand::random()),
            plugin,
            kind,
            clock,
            limits,
            timers: Timers::default(),
            in_init: false,
            call_ends: Instant::now(),
            mutations: 0,
            session: None,
            wasi,
            table: ResourceTable::new(),
        })
    }

    pub fn plugin(&self) -> &Arc<LoadedPlugin> {
        &self.plugin
    }

    pub(crate) fn kind(&self) -> InstanceKind {
        self.kind
    }

    /// A service instance runs on its own thread, so it may wait until its deadline.
    pub(crate) fn io(&mut self) -> Io<'_> {
        let wait = match self.kind {
            InstanceKind::Service => Wait::Until(self.call_ends),
            _ => Wait::Never,
        };

        Io::new(&mut self.table, wait)
    }

    fn world(&self) -> Option<u64> {
        match self.kind {
            InstanceKind::World(world) => Some(world),
            _ => None,
        }
    }

    /// Refuses registering outside the service `init`, since registrations hold process-wide.
    pub(crate) fn registering(&self) -> Result<(), HostError> {
        if matches!(self.kind, InstanceKind::Service) && self.in_init {
            Ok(())
        } else {
            Err(HostError::WrongInstance)
        }
    }

    pub(crate) fn require(&self, node: &str) -> Result<(), HostError> {
        let parsed = PermissionNode::parse(node)
            .map_err(|error| HostError::InvalidArgument(error.to_string()))?;
        if self.plugin.capabilities().allows(&parsed) {
            Ok(())
        } else {
            Err(HostError::Denied(node.to_owned()))
        }
    }

    /// Counts one host call with side effects against the running call's cap.
    pub(crate) fn mutate(&mut self) -> Result<(), HostError> {
        if self.mutations >= MAX_MUTATIONS {
            return Err(HostError::LimitReached("mutations per call".into()));
        }

        self.mutations += 1;

        Ok(())
    }

    fn sender(&self) -> Sender {
        let identity = self.plugin.identity();
        Sender {
            plugin: self.plugin.id().to_string(),
            service: wit_service(identity.kind),
            server_id: identity.id.get(),
            region: region(&identity.scope),
            incarnation: identity.incarnation.get(),
            world: self.world(),
        }
    }
}

impl WasiView for InstanceState {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}

impl host::Host for InstanceState {
    fn context(&mut self) -> PluginContext {
        let identity = self.plugin.identity();
        let manifest = self.plugin.manifest();
        PluginContext {
            plugin: manifest.id.to_string(),
            plugin_version: manifest.version.clone(),
            api: manifest.api.to_string(),
            service: wit_service(identity.kind),
            server_id: identity.id.get(),
            region: region(&identity.scope),
            incarnation: identity.incarnation.get(),
            instance: self.kind,
            world: self.world(),
            sandbox: self.plugin.sandbox.grants(),
        }
    }

    fn peers(&mut self, _kind: types::ServiceKind) -> Vec<Peer> {
        Vec::new()
    }

    fn subscribe(&mut self, kind: EventKind, mode: Mode) -> Result<(), HostError> {
        self.registering()?;
        let node = event_node(kind);
        self.require(node)?;
        if !self.plugin.raises(kind) {
            let service = self.plugin.identity().kind.label();
            return Err(HostError::Unavailable(format!(
                "{service} never raises `{node}`"
            )));
        }
        self.plugin.registrations_mut().subscribe(kind, mode);

        Ok(())
    }

    fn subscribe_check(&mut self, kind: CheckKind) -> Result<(), HostError> {
        self.registering()?;
        self.require(check_node(kind))?;
        self.plugin.registrations_mut().subscribe_check(kind);

        Ok(())
    }

    fn log(&mut self, level: LogLevel, message: String) {
        self.plugin.log.line(level, &message);
    }

    fn now_ms(&mut self) -> u64 {
        (self.clock)()
    }

    fn random_u64(&mut self) -> u64 {
        self.rng.next_u64()
    }

    /// A world or thread instance's timer runs on the world's clock, through the game.
    fn set_timer(
        &mut self,
        delay_ms: u64,
        repeat: TimerRepeat,
        tag: u64,
    ) -> Result<u64, HostError> {
        if !matches!(self.kind, InstanceKind::Service) {
            return (game::imports(self.kind)?.set_timer)(delay_ms, repeat, tag);
        }

        let delay = Duration::from_millis(delay_ms);
        self.timers
            .set(Instant::now(), delay, repeat, tag)
            .ok_or_else(|| HostError::LimitReached("timers".into()))
    }

    fn cancel_timer(&mut self, id: u64) {
        match game::imports(self.kind) {
            Ok(imports) => (imports.cancel_timer)(id),
            Err(_) => self.timers.cancel(id),
        }
    }

    fn post_local(
        &mut self,
        to: LocalTarget,
        channel: String,
        payload: Vec<u8>,
    ) -> Result<(), HostError> {
        if channel.len() > MAX_CHANNEL_BYTES {
            return Err(HostError::InvalidArgument(format!(
                "channels are at most {MAX_CHANNEL_BYTES} bytes"
            )));
        }
        if payload.len() > MAX_PAYLOAD_BYTES {
            return Err(HostError::InvalidArgument(format!(
                "payloads are at most {MAX_PAYLOAD_BYTES} bytes"
            )));
        }

        let message = Message { sender: self.sender(), channel, payload };
        match to {
            LocalTarget::Service => self.plugin.post_to_service(message),
            LocalTarget::World(_) => Err(unsupported("host.post-local to a world")),
        }
    }
}

impl metrics::Host for InstanceState {
    fn counter_add(&mut self, name: String, value: u64) {
        self.plugin.series.counter_add(&name, value);
    }

    fn gauge_set(&mut self, name: String, value: f64) {
        self.plugin.series.gauge_set(&name, value);
    }

    fn histogram_record(&mut self, name: String, value: f64) {
        self.plugin.series.histogram_record(&name, value);
    }
}

impl storage::Host for InstanceState {
    fn player_get(&mut self, uid: u32) -> Result<Option<Vec<u8>>, HostError> {
        self.require(STORAGE_PLAYER)?;
        (game::imports(self.kind)?.player_data)(uid)
    }

    fn player_set(&mut self, uid: u32, value: Option<Vec<u8>>) -> Result<(), HostError> {
        self.require(STORAGE_PLAYER)?;
        self.mutate()?;
        (game::imports(self.kind)?.set_player_data)(uid, value)
    }

    fn kv_get(&mut self, _key: String) -> Result<u64, HostError> {
        Err(unsupported("storage.kv-get"))
    }

    fn kv_put(&mut self, _key: String, _value: Vec<u8>) -> Result<u64, HostError> {
        Err(unsupported("storage.kv-put"))
    }

    fn kv_delete(&mut self, _key: String) -> Result<u64, HostError> {
        Err(unsupported("storage.kv-delete"))
    }

    fn kv_list(&mut self, _prefix: String) -> Result<u64, HostError> {
        Err(unsupported("storage.kv-list"))
    }

    fn kv_cas(
        &mut self,
        _key: String,
        _expected: Option<u64>,
        _value: Option<Vec<u8>>,
    ) -> Result<u64, HostError> {
        Err(unsupported("storage.kv-cas"))
    }

    fn kv_watch(&mut self, _prefix: String) -> Result<(), HostError> {
        Err(unsupported("storage.kv-watch"))
    }

    fn local_get(&mut self, key: String) -> Result<Option<Vec<u8>>, HostError> {
        self.require(STORAGE_LOCAL)?;
        Ok(self.plugin.local().get(&key))
    }

    fn local_set(&mut self, key: String, value: Option<Vec<u8>>) -> Result<(), HostError> {
        self.require(STORAGE_LOCAL)?;
        let cap = self.plugin.store_cap();
        self.plugin
            .local()
            .set(key, value, cap)
            .map_err(store_error)
    }

    fn local_cas(
        &mut self,
        key: String,
        expected: Option<Vec<u8>>,
        value: Option<Vec<u8>>,
    ) -> Result<bool, HostError> {
        self.require(STORAGE_LOCAL)?;
        let cap = self.plugin.store_cap();
        self.plugin
            .local()
            .cas(key, expected.as_deref(), value, cap)
            .map_err(store_error)
    }

    fn world_get(&mut self, key: String) -> Result<Option<Vec<u8>>, HostError> {
        let world = self.world().ok_or(HostError::WrongInstance)?;

        Ok(self.plugin.worlds().get(world, &key))
    }

    fn world_set(&mut self, key: String, value: Option<Vec<u8>>) -> Result<(), HostError> {
        let world = self.world().ok_or(HostError::WrongInstance)?;

        let cap = self.plugin.store_cap();
        self.plugin
            .worlds()
            .set(world, key, value, cap)
            .map_err(store_error)
    }
}

impl commands::Host for InstanceState {
    fn register(&mut self, spec: CommandSpec) -> Result<(), HostError> {
        self.registering()?;
        self.require(COMMAND_REGISTER)?;
        let mut registrations = self.plugin.registrations_mut();
        if registrations.commands().len() >= MAX_COMMANDS {
            return Err(HostError::LimitReached("commands".into()));
        }
        registrations.register_command(spec);

        Ok(())
    }

    fn reply(&mut self, call_id: u64, output: CommandOutput) -> Result<(), HostError> {
        self.mutate()?;
        self.plugin.answer(call_id, output)
    }
}

fn store_error(error: StoreError) -> HostError {
    match error {
        StoreError::Full | StoreError::OutOfBytes => HostError::LimitReached(error.to_string()),
        StoreError::KeyTooLong | StoreError::ValueTooLong => {
            HostError::InvalidArgument(error.to_string())
        }
    }
}

fn region(scope: &Scope) -> Option<String> {
    match scope {
        Scope::Global => None,
        Scope::Region(region) => Some(region.as_str().to_owned()),
    }
}

fn wit_service(kind: ServiceKind) -> types::ServiceKind {
    match kind {
        ServiceKind::Sdk => types::ServiceKind::Sdk,
        ServiceKind::Dispatch => types::ServiceKind::Dispatch,
        ServiceKind::Gate => types::ServiceKind::Gate,
        ServiceKind::Node => types::ServiceKind::Node,
        ServiceKind::Game => types::ServiceKind::Game,
        ServiceKind::Dbgate => types::ServiceKind::Dbgate,
        ServiceKind::Multi => types::ServiceKind::Multi,
        ServiceKind::Admin => types::ServiceKind::Admin,
    }
}
