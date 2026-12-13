use std::sync::Arc;
use std::time::Instant;

use open_shen_transport::{Scope, ServiceKind};
use open_shen_types::PermissionNode;
use rand_core::{Rng, SeedableRng};
use rand_pcg::Pcg64Mcg;
use wasmtime::component::ResourceTable;
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};
use wasmtime_wasi_http::{WasiHttpCtx, WasiHttpCtxView, WasiHttpView};

use crate::engine::sandbox::{HostIo, OutgoingHttp, SandboxError};
use crate::engine::wasi_io::{Io, Wait};
use crate::imports::game;
use crate::imports::kv;
use crate::imports::messages::{ToWorld, check_sizes, service_kind};
use crate::instance::service::{Timers, timer_delay};
use crate::instance::session::SessionCall;
use crate::instance::{Clock, Limits, memory_cap};
use crate::plugin::registrations::{check_node, event_node};
use crate::plugin::store::StoreError;
use crate::plugin::{Code, LoadedPlugin};
use crate::wit::commands::{self, CommandOutput, CommandSpec};
use crate::wit::events::{CheckKind, EventKind, Mode};
use crate::wit::host::{self, LocalTarget, LogLevel, PluginContext, TimerRepeat};
use crate::wit::messages::{Message, Sender};
use crate::wit::types::{self, HostError, InstanceKind, Peer, SandboxGrants};
use crate::wit::{metrics, storage};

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
    /// Capabilities and registrations are this build's, not the plugin's current one.
    code: Arc<Code>,
    kind: InstanceKind,
    /// The calling world, which a thread instance changes on every call.
    pub(crate) world: Option<u64>,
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
    http: WasiHttpCtx,
    outgoing: OutgoingHttp,
    table: ResourceTable,
}

impl InstanceState {
    pub(crate) fn new(
        plugin: Arc<LoadedPlugin>,
        code: Arc<Code>,
        kind: InstanceKind,
        clock: Clock,
    ) -> Result<Self, SandboxError> {
        let io = match kind {
            InstanceKind::Service => HostIo::Allowed,
            _ => HostIo::Refused,
        };
        let wasi = plugin.sandbox.wasi(&plugin.log, &clock, io)?;
        let outgoing = plugin.sandbox.outgoing_http(io);
        let limits = Limits::new(memory_cap(kind, plugin.config().memory_mib));

        Ok(Self {
            rng: Pcg64Mcg::seed_from_u64(rand::random()),
            plugin,
            code,
            kind,
            world: match kind {
                InstanceKind::World(world) => Some(world),
                _ => None,
            },
            clock,
            limits,
            timers: Timers::default(),
            in_init: false,
            call_ends: Instant::now(),
            mutations: 0,
            session: None,
            wasi,
            http: WasiHttpCtx::new(),
            outgoing,
            table: ResourceTable::new(),
        })
    }

    pub fn plugin(&self) -> &Arc<LoadedPlugin> {
        &self.plugin
    }

    pub(crate) fn code(&self) -> &Code {
        &self.code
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
        if self.code.capabilities().allows(&parsed) {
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

    /// The operator's folders and network reach the service instance only, the environment all.
    fn sandbox_grants(&self) -> SandboxGrants {
        let grants = self.plugin.sandbox.grants();
        if matches!(self.kind, InstanceKind::Service) {
            return grants;
        }

        SandboxGrants {
            filesystem: Vec::new(),
            network: Vec::new(),
            env: grants.env,
        }
    }

    fn sender(&self) -> Sender {
        let identity = self.plugin.identity();
        Sender {
            plugin: self.plugin.id().to_string(),
            service: wit_service(identity.kind),
            server_id: identity.id.get(),
            region: region(&identity.scope),
            incarnation: identity.incarnation.get(),
            world: self.world,
        }
    }
}

impl WasiView for InstanceState {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}

impl WasiHttpView for InstanceState {
    fn http(&mut self) -> WasiHttpCtxView<'_> {
        WasiHttpCtxView {
            ctx: &mut self.http,
            table: &mut self.table,
            hooks: &mut self.outgoing,
        }
    }
}

impl host::Host for InstanceState {
    fn context(&mut self) -> PluginContext {
        let identity = self.plugin.identity();
        let manifest = self.code.manifest();
        PluginContext {
            plugin: manifest.id.to_string(),
            plugin_version: manifest.version.clone(),
            api: manifest.api.to_string(),
            service: wit_service(identity.kind),
            server_id: identity.id.get(),
            region: region(&identity.scope),
            incarnation: identity.incarnation.get(),
            instance: self.kind,
            world: self.world,
            sandbox: self.sandbox_grants(),
        }
    }

    fn peers(&mut self, kind: types::ServiceKind) -> Vec<Peer> {
        self.plugin.messaging.peers().of(service_kind(kind))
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
        self.code.registrations_mut().subscribe(kind, mode);

        Ok(())
    }

    fn subscribe_check(&mut self, kind: CheckKind) -> Result<(), HostError> {
        self.registering()?;
        self.require(check_node(kind))?;
        self.code.registrations_mut().subscribe_check(kind);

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

        let delay = timer_delay(delay_ms, repeat);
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
        check_sizes(&channel, &payload)?;
        self.mutate()?;

        let message = Message { sender: self.sender(), channel, payload };
        match to {
            LocalTarget::Service => self.plugin.post_to_service(message),
            LocalTarget::World(world) => {
                self.plugin
                    .post_to_world(world, None, ToWorld::Message(message))
            }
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

    fn kv_get(&mut self, key: String) -> Result<u64, HostError> {
        kv::get(self, key)
    }

    fn kv_put(&mut self, key: String, value: Vec<u8>) -> Result<u64, HostError> {
        kv::put(self, key, value)
    }

    fn kv_delete(&mut self, key: String) -> Result<u64, HostError> {
        kv::delete(self, key)
    }

    fn kv_list(&mut self, prefix: String) -> Result<u64, HostError> {
        kv::list(self, prefix)
    }

    fn kv_cas(
        &mut self,
        key: String,
        expected: Option<u64>,
        value: Option<Vec<u8>>,
    ) -> Result<u64, HostError> {
        kv::cas(self, key, expected, value)
    }

    fn kv_watch(&mut self, prefix: String) -> Result<(), HostError> {
        kv::watch(self, prefix)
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
        let world = self.world.ok_or(HostError::WrongInstance)?;

        Ok(self.plugin.worlds().get(world, &key))
    }

    fn world_set(&mut self, key: String, value: Option<Vec<u8>>) -> Result<(), HostError> {
        let world = self.world.ok_or(HostError::WrongInstance)?;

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
        let mut registrations = self.code.registrations_mut();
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

pub(crate) fn region(scope: &Scope) -> Option<String> {
    match scope {
        Scope::Global => None,
        Scope::Region(region) => Some(region.as_str().to_owned()),
    }
}

pub(crate) fn wit_service(kind: ServiceKind) -> types::ServiceKind {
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

#[cfg(test)]
mod tests {
    use open_shen_bootstrap::{MountConfig, PluginConfig};
    use wasmtime::component::Resource;
    use wasmtime_wasi::p2::bindings::sockets::instance_network::Host as _;
    use wasmtime_wasi::p2::bindings::sockets::network::{
        IpAddressFamily, IpSocketAddress, Ipv4SocketAddress,
    };
    use wasmtime_wasi::p2::bindings::sockets::tcp_create_socket::Host as _;
    use wasmtime_wasi::p2::bindings::sync::sockets::tcp::HostTcpSocket as _;
    use wasmtime_wasi::sockets::WasiSocketsView as _;

    use super::*;
    use crate::instance::service::REPEAT_FLOOR;
    use crate::testing::{Loaded, state};
    use crate::wit::host::Host as _;

    fn open_network(operator: &mut PluginConfig) {
        operator.sandbox.network = vec!["*".into()];
    }

    #[test]
    fn only_the_service_instance_is_told_of_the_operators_folders_and_network() {
        let loaded = Loaded::with("state-context-sandbox", "noop", &[], |operator| {
            open_network(operator);
            operator.sandbox.env = vec!["OPEN_SHEN_UNSET".into()];
            operator.sandbox.filesystem = vec![MountConfig {
                path: std::env::temp_dir(),
                mount: "/tmp".into(),
                write: false,
            }];
        });
        let told = |kind| state(&loaded.host, "noop", kind).context().sandbox;

        for kind in [
            InstanceKind::World(1),
            InstanceKind::Thread(1),
            InstanceKind::Worker(0),
        ] {
            let sandbox = told(kind);
            assert!(sandbox.filesystem.is_empty(), "{kind:?}");
            assert!(sandbox.network.is_empty(), "{kind:?}");
            assert_eq!(sandbox.env, ["OPEN_SHEN_UNSET"], "{kind:?}");
        }
        let service = told(InstanceKind::Service);
        assert_eq!(service.filesystem.len(), 1);
        assert_eq!(service.network, ["*"]);
    }

    #[test]
    fn only_the_service_instance_reaches_the_operators_network() {
        let loaded = Loaded::with("state-network", "noop", &[], open_network);
        let world = state(&loaded.host, "noop", InstanceKind::World(1));
        let worker = state(&loaded.host, "noop", InstanceKind::Worker(0));
        let mut service = state(&loaded.host, "noop", InstanceKind::Service);

        assert!(matches!(world.outgoing, OutgoingHttp::Closed));
        assert!(matches!(worker.outgoing, OutgoingHttp::Closed));
        assert!(matches!(service.outgoing, OutgoingHttp::Any));
        let handed = std::ptr::from_mut(service.http().hooks).cast::<OutgoingHttp>();
        assert!(std::ptr::eq(
            handed.cast_const(),
            &raw const service.outgoing
        ));
    }

    /// Whether a `*` service instance binds `port` and listens on it, 0 being any free port.
    fn listens(port: u16) -> bool {
        let loaded = Loaded::with("state-network-listen", "noop", &[], open_network);
        let mut service = state(&loaded.host, "noop", InstanceKind::Service);
        let mut sockets = service.sockets();
        let network = sockets.instance_network().unwrap();
        let socket = sockets.create_tcp_socket(IpAddressFamily::Ipv4).unwrap();
        let wildcard = Ipv4SocketAddress { port, address: (0, 0, 0, 0) };
        let local = IpSocketAddress::Ipv4(wildcard);

        let held = Resource::new_borrow(socket.rep());
        if sockets.start_bind(socket, network, local).is_err() {
            return false;
        }

        sockets
            .finish_bind(Resource::new_borrow(held.rep()))
            .unwrap();

        sockets.start_listen(held).is_ok()
    }

    #[test]
    fn a_star_network_never_binds_a_port_or_listens() {
        const FIXED_PORT: u16 = 8080;

        assert!(!listens(FIXED_PORT));
        assert!(!listens(0));
    }

    #[test]
    fn a_service_instances_repeating_timer_waits_at_least_the_repeat_floor() {
        let loaded = Loaded::new("state-timer-floor", "noop", &[]);
        let mut service = state(&loaded.host, "noop", InstanceKind::Service);
        let armed = Instant::now();

        service.set_timer(1, TimerRepeat::Every, 7).unwrap();

        let due = service.timers.next_due().unwrap();
        assert!(due >= armed + REPEAT_FLOOR);
        service.timers.take_due(due);
        assert_eq!(service.timers.next_due(), Some(due + REPEAT_FLOOR));
    }
}
