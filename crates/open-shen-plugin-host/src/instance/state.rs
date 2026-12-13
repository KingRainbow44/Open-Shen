use std::sync::Arc;
use std::time::Instant;

use open_shen_types::PermissionNode;
use rand_core::SeedableRng;
use rand_pcg::Pcg64Mcg;
use wasmtime::component::ResourceTable;
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};
use wasmtime_wasi_http::{WasiHttpCtx, WasiHttpCtxView, WasiHttpView};

use crate::engine::sandbox::{HostIo, OutgoingHttp, SandboxError};
use crate::engine::wasi_io::{Io, Wait};
use crate::instance::service::Timers;
use crate::instance::session::SessionCall;
use crate::instance::{Clock, Limits, memory_cap};
use crate::plugin::{Code, LoadedPlugin};
use crate::wit::types::{HostError, InstanceKind};

/// Host calls with side effects one call into a plugin may make.
const MAX_MUTATIONS: u32 = 64;

/// What one instance's store holds: its plugin, its limits, its WASI context and its timers.
pub struct InstanceState {
    plugin: Arc<LoadedPlugin>,
    /// Capabilities and registrations are this build's, not the plugin's current one.
    code: Arc<Code>,
    kind: InstanceKind,
    /// The calling world, which a thread instance changes on every call.
    pub(crate) world: Option<u64>,
    pub(crate) clock: Clock,
    pub(crate) rng: Pcg64Mcg,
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

#[cfg(test)]
mod tests {
    use wasmtime::component::Resource;
    use wasmtime_wasi::p2::bindings::sockets::instance_network::Host as _;
    use wasmtime_wasi::p2::bindings::sockets::network::{
        IpAddressFamily, IpSocketAddress, Ipv4SocketAddress,
    };
    use wasmtime_wasi::p2::bindings::sockets::tcp_create_socket::Host as _;
    use wasmtime_wasi::p2::bindings::sync::sockets::tcp::HostTcpSocket as _;
    use wasmtime_wasi::sockets::WasiSocketsView as _;

    use super::*;
    use crate::testing::{Loaded, open_network, state};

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
}
