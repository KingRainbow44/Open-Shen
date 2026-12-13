pub(crate) mod admin;
pub(crate) mod admit;
pub(crate) mod console;
mod link;
pub(crate) mod overlay;
mod role;
mod scripts;

use std::cmp::Reverse;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use open_shen_bootstrap::{PluginConfig, PluginsConfig};
use open_shen_transport::Identity;
use open_shen_types::{PermissionNode, PermissionSet};
use sha2::{Digest, Sha256};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tracing::{debug, error, info, warn};
use wasmtime::component::Component;

use crate::engine::cache::CompileCache;
use crate::engine::sandbox::{Sandbox, SandboxError};
use crate::engine::{engine, linker};
use crate::imports::messages::Messaging;
use crate::instance::Clock;
use crate::instance::service::ServiceHandle;
use crate::instance::state::InstanceState;
use crate::plugin::capability::{Capabilities, CapabilityError};
use crate::plugin::log::printable;
use crate::plugin::manifest::{
    ApiVersion, COMPONENT_FILE, MANIFEST_FILE, Manifest, ManifestError, PluginId,
};
use crate::plugin::{Code, LoadedPlugin, Parts};
use crate::wit::PluginPre;
use crate::wit::events::EventKind;

/// Grants under it move data out through packets, so the load log calls them out.
const PACKET_WRITE: &str = "packet.write";
/// Grants under it move data out through plugin messages, called out the same way.
const MESSAGE_SEND: &str = "message.send";
/// Grants under it change what scene Lua does for every player.
const SCRIPT_DEFINE: &str = "script.define";

/// The plugins one server role loaded, highest priority first, with their service threads.
pub struct PluginHost {
    pub(crate) plugins: Vec<Arc<LoadedPlugin>>,
    pub(crate) services: Vec<ServiceHandle>,
    pub(crate) failed: Vec<(String, LoadError)>,
    pub(crate) messaging: Arc<Messaging>,
    /// The broker link's tasks, stopped with the host.
    pub(crate) tasks: Mutex<JoinSet<()>>,
    pub(crate) reloader: Arc<Reloader>,
}

/// The config and role a host loaded with, kept for reloads, and the count of those that worked.
pub(crate) struct Reloader {
    pub(crate) config: PluginsConfig,
    pub(crate) identity: Identity,
    pub(crate) clock: Clock,
    pub(crate) raised: &'static [EventKind],
    pub(crate) messaging: Arc<Messaging>,
    reloads: watch::Sender<u64>,
    /// The same count, read on every packet without the watch's lock.
    reloaded: AtomicU64,
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("{0}")]
    Manifest(#[from] ManifestError),
    #[error("no folder in the plugins dir holds a manifest with this id")]
    NotFound,
    #[error("{0} folders hold a manifest with this id")]
    Duplicate(usize),
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("built against api {plugin}, this server runs {host}")]
    Api {
        plugin: ApiVersion,
        host: ApiVersion,
    },
    #[error("`plugin.wasm` hashes to {actual}, the config pins {pinned}")]
    Sha256 { pinned: String, actual: String },
    #[error("{0}")]
    Capability(#[from] CapabilityError),
    #[error("{0}")]
    Sandbox(#[from] SandboxError),
    #[error("compiling: {0}")]
    Compile(String),
    #[error("linking: {0}")]
    Link(String),
    #[error("service instance: {0}")]
    Start(String),
    #[error("defines `ScriptLib.{0}`, which the server binds itself")]
    ReservedScript(String),
    #[error("defines `ScriptLib.{name}`, which plugin {other} defines too")]
    SharedScript { name: String, other: String },
}

/// What every plugin load on this process shares.
pub(crate) struct LoadEnv<'a> {
    config: &'a PluginsConfig,
    identity: &'a Identity,
    clock: &'a Clock,
    raised: &'static [EventKind],
    cache: Option<CompileCache>,
    found: Vec<(PathBuf, Manifest)>,
    messaging: Arc<Messaging>,
}

impl PluginHost {
    /// Loads every enabled plugin whose manifest names this role, which raises `raised`.
    ///
    /// A plugin that fails to load is logged and skipped.
    pub fn new(
        config: &PluginsConfig,
        identity: &Identity,
        clock: Clock,
        raised: &'static [EventKind],
    ) -> Self {
        let messaging = Arc::<Messaging>::default();
        let reloader = Reloader {
            config: config.clone(),
            identity: identity.clone(),
            clock: clock.clone(),
            raised,
            messaging: Arc::clone(&messaging),
            reloads: watch::Sender::new(0),
            reloaded: AtomicU64::new(0),
        };
        let mut host = Self {
            plugins: Vec::new(),
            services: Vec::new(),
            failed: Vec::new(),
            messaging,
            tasks: Mutex::default(),
            reloader: Arc::new(reloader),
        };
        if config.enabled.is_empty() {
            return host;
        }

        let env = LoadEnv::new(config, identity, &clock, raised, &host.messaging);
        let mut loaded = Vec::new();
        for name in &config.enabled {
            if loaded
                .iter()
                .any(|(plugin, _): &(Arc<LoadedPlugin>, _)| plugin.id().as_str() == name)
            {
                continue;
            }

            match env.load(name) {
                Ok(Some(pair)) => loaded.push(pair),
                Ok(None) => debug!("plugin {name} does not run in {}", identity.kind.label()),
                Err(error) => {
                    error!("plugin {name} refused to load: {error}");
                    host.failed.push((name.clone(), error));
                }
            }
        }

        loaded.sort_by_key(|(plugin, _)| (Reverse(plugin.priority()), plugin.id().clone()));
        (host.plugins, host.services) = loaded.into_iter().unzip();

        host
    }

    pub fn plugins(&self) -> &[Arc<LoadedPlugin>] {
        &self.plugins
    }

    pub fn service(&self, id: &PluginId) -> Option<&ServiceHandle> {
        let index = self.plugins.iter().position(|plugin| plugin.id() == id)?;
        self.services.get(index)
    }

    /// The enabled plugins that refused to load, by the name `enabled` gave them.
    pub fn failed(&self) -> &[(String, LoadError)] {
        &self.failed
    }

    pub fn is_empty(&self) -> bool {
        self.plugins.is_empty()
    }

    /// Changes after every reload that succeeded, so a role can follow the new registrations.
    pub fn reloads(&self) -> watch::Receiver<u64> {
        self.reloader.reloads.subscribe()
    }

    /// How many reloads have succeeded so far.
    pub fn reloaded(&self) -> u64 {
        self.reloader.reloaded.load(Ordering::Acquire)
    }
}

impl Reloader {
    /// Counts a reload that worked and wakes whoever follows them.
    pub(crate) fn record(&self) {
        let reloaded = self.reloaded.fetch_add(1, Ordering::AcqRel) + 1;
        self.reloads.send_replace(reloaded);
    }
}

impl Drop for PluginHost {
    fn drop(&mut self) {
        console::unlink(&self.reloader);
        // A parked thread instance holds its plugin, so it would keep both alive for good.
        for plugin in &self.plugins {
            plugin.threads().clear();
        }
    }
}

impl<'a> LoadEnv<'a> {
    pub(crate) fn new(
        config: &'a PluginsConfig,
        identity: &'a Identity,
        clock: &'a Clock,
        raised: &'static [EventKind],
        messaging: &Arc<Messaging>,
    ) -> Self {
        let cache = match CompileCache::open(&config.cache_dir) {
            Ok(cache) => Some(cache),
            Err(error) => {
                let dir = config.cache_dir.display();
                warn!("plugin cache {dir} is unusable, compiling on every start: {error}");
                None
            }
        };

        Self {
            config,
            identity,
            clock,
            raised,
            cache,
            found: discover(&config.dir),
            messaging: Arc::clone(messaging),
        }
    }

    /// None when the plugin's manifest doesn't name this role.
    fn load(&self, name: &str) -> Result<Option<(Arc<LoadedPlugin>, ServiceHandle)>, LoadError> {
        let id = PluginId::parse(name)?;
        let operator = self.config.plugins.get(name).cloned().unwrap_or_default();
        let Some(code) = self.code(&id, &operator)? else {
            return Ok(None);
        };

        let sandbox = Sandbox::resolve(&operator.sandbox)?;
        let plugin = Arc::new(LoadedPlugin::new(Parts {
            code,
            config: operator,
            sandbox,
            identity: self.identity.clone(),
            raised: self.raised,
            messaging: Arc::clone(&self.messaging),
        }));

        let service =
            ServiceHandle::spawn(plugin.clone(), self.clock.clone()).map_err(|fault| {
                LoadError::Start(format!(
                    "{}: {}",
                    fault.kind.label(),
                    printable(&fault.detail)
                ))
            })?;
        announce(&plugin);

        Ok(Some((plugin, service)))
    }

    /// The plugin's build as its folder holds it now, None when it doesn't run in this role.
    pub(crate) fn code(
        &self,
        id: &PluginId,
        operator: &PluginConfig,
    ) -> Result<Option<Code>, LoadError> {
        let (folder, manifest) = self.pick(id)?;
        if !manifest.runs_in(self.identity.kind) {
            return Ok(None);
        }

        let (wasm, sha256) = checked_wasm(&folder, &manifest, operator)?;
        let actual = hex(&sha256);
        let capabilities = Capabilities::resolve(&manifest, &operator.grants)?;
        let pre = self.prepare(&wasm, &sha256)?;

        Ok(Some(Code::new(manifest, actual, capabilities, pre)))
    }

    fn pick(&self, id: &PluginId) -> Result<(PathBuf, Manifest), LoadError> {
        let matching: Vec<_> = self
            .found
            .iter()
            .filter(|(_, manifest)| manifest.id == *id)
            .collect();
        match matching.as_slice() {
            [(folder, manifest)] => Ok((folder.clone(), manifest.clone())),
            [] => Err(self.why_missing(id)),
            many => Err(LoadError::Duplicate(many.len())),
        }
    }

    /// A folder named for the id with a broken manifest says more than "not found".
    fn why_missing(&self, id: &PluginId) -> LoadError {
        let path = self.config.dir.join(id.as_str()).join(MANIFEST_FILE);
        match fs::read_to_string(path).map(|text| Manifest::parse(&text)) {
            Ok(Err(error)) => LoadError::Manifest(error),
            Ok(Ok(_)) | Err(_) => LoadError::NotFound,
        }
    }

    fn prepare(
        &self,
        wasm: &[u8],
        sha256: &[u8; 32],
    ) -> Result<PluginPre<InstanceState>, LoadError> {
        let component = match &self.cache {
            Some(cache) => cache.component(engine(), wasm, sha256),
            None => Component::new(engine(), wasm),
        }
        .map_err(|error| LoadError::Compile(format!("{error:#}")))?;

        let pre = linker()
            .instantiate_pre(&component)
            .map_err(|error| LoadError::Link(format!("{error:#}")))?;
        PluginPre::new(pre).map_err(|error| LoadError::Link(format!("{error:#}")))
    }
}

/// The folder's `plugin.wasm` and its digest, once the `api` and the operator's pin allow it.
pub(crate) fn checked_wasm(
    folder: &Path,
    manifest: &Manifest,
    operator: &PluginConfig,
) -> Result<(Vec<u8>, [u8; 32]), LoadError> {
    if !manifest.api.runs_on(ApiVersion::HOST) {
        return Err(LoadError::Api { plugin: manifest.api, host: ApiVersion::HOST });
    }

    let path = folder.join(COMPONENT_FILE);
    let wasm = fs::read(&path).map_err(|source| LoadError::Io { path, source })?;
    let sha256: [u8; 32] = Sha256::digest(&wasm).into();
    if let Some(pinned) = &operator.sha256
        && !pinned.eq_ignore_ascii_case(&hex(&sha256))
    {
        return Err(LoadError::Sha256 { pinned: pinned.clone(), actual: hex(&sha256) });
    }

    Ok((wasm, sha256))
}

/// Every folder of `dir` holding a manifest that parses.
///
/// The others can't be enabled anyway.
pub(crate) fn discover(dir: &Path) -> Vec<(PathBuf, Manifest)> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            warn!("plugins dir {}: {error}", dir.display());
            return Vec::new();
        }
    };

    let mut found = Vec::new();
    for folder in entries.flatten().map(|entry| entry.path()) {
        let Ok(text) = fs::read_to_string(folder.join(MANIFEST_FILE)) else {
            continue;
        };
        match Manifest::parse(&text) {
            Ok(manifest) => found.push((folder, manifest)),
            Err(error) => debug!("plugin folder {}: {error}", folder.display()),
        }
    }

    found
}

/// The load line an operator audits: what runs, from which bytes, with which grants.
pub(crate) fn announce(plugin: &LoadedPlugin) {
    let _entered = plugin.log.span().enter();
    let code = plugin.code();
    let manifest = code.manifest();
    let grants = code.capabilities().effective().to_db_string();
    info!(
        "plugin {} {} loaded, sha256 {}, grants `{grants}`",
        manifest.id,
        manifest.version,
        code.sha256()
    );

    let packet_write = PermissionNode::parse(PACKET_WRITE).expect("a valid node");
    if code.capabilities().effective().allows_under(&packet_write) {
        warn!("plugin {} may change, send and inject packets", manifest.id);
    }
    let message_send = PermissionNode::parse(MESSAGE_SEND).expect("a valid node");
    if code.capabilities().effective().allows_under(&message_send) {
        warn!("plugin {} may send plugin messages", manifest.id);
    }
    let script_define = PermissionNode::parse(SCRIPT_DEFINE).expect("a valid node");
    if code.capabilities().effective().allows_under(&script_define) {
        warn!("plugin {} may add ScriptLib functions", manifest.id);
    }

    let operator = plugin.config();
    if operator.grants == PermissionSet::all() {
        warn!(
            "plugin {} is granted everything it asks for (`*`)",
            manifest.id
        );
    }
    if !operator.sandbox.is_empty() {
        let mounts: Vec<String> = operator
            .sandbox
            .filesystem
            .iter()
            .map(|mount| {
                let access = if mount.write { "writable" } else { "read-only" };
                format!("{} at {} ({access})", mount.path.display(), mount.mount)
            })
            .collect();
        warn!(
            "plugin {} sandbox access: filesystem {mounts:?}, network {:?}, env {:?}",
            manifest.id, operator.sandbox.network, operator.sandbox.env
        );
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{LOGIN, Loaded, TestPlugins, clock, identity, manifest_text};
    use crate::wit::commands::{CommandSpec, Host as _};
    use crate::wit::events::{EventKind, Mode};
    use crate::wit::types::{HostError, InstanceKind};

    const COMMAND_REGISTER: &str = "command.register";

    #[test]
    fn the_service_init_records_subscriptions_and_commands() {
        let loaded = Loaded::new("registrations", "greeter", &[LOGIN, COMMAND_REGISTER]);
        let registrations = loaded.plugin().registrations();
        assert!(matches!(
            registrations.event_mode(EventKind::PlayerLoggedIn),
            Some(Mode::Sync)
        ));
        assert_eq!(registrations.commands()[0].path, ["motd"]);
    }

    #[test]
    fn a_plugin_registers_at_most_64_commands() {
        let loaded = Loaded::new("command-cap", "noop", &[COMMAND_REGISTER]);
        let mut service = loaded.plugin().instance(InstanceKind::Service, clock());
        let spec = |index: usize| CommandSpec {
            path: vec![format!("c{index}")],
            summary: String::new(),
            args: Vec::new(),
            targets_player: false,
        };

        let registered = service.call(|_, store| {
            let state = store.data_mut();
            state.in_init = true;
            Ok((0..=64)
                .map(|index| state.register(spec(index)))
                .collect::<Vec<_>>())
        });

        let registered = registered.unwrap();
        assert!(registered[63].is_ok());
        assert!(matches!(registered[64], Err(HostError::LimitReached(_))));
    }

    #[test]
    fn a_subscription_to_an_event_the_role_never_raises_is_unavailable() {
        let mut plugins = TestPlugins::new("subscribe-unraised");
        plugins.add("spin", "spin", &format!("requires = [\"{LOGIN}\"]"), LOGIN);

        let host = PluginHost::new(&plugins.config, &identity(), clock(), &[]);

        assert!(host.is_empty());
        assert!(
            matches!(&host.failed()[0].1, LoadError::Start(detail) if detail.contains("never raises")),
            "{:?}",
            host.failed()
        );
    }

    #[test]
    fn a_subscription_without_its_capability_is_denied_not_trapped() {
        let mut plugins = TestPlugins::new("subscribe-denied");
        plugins.add("spin", "spin", "", "");
        let host = plugins.host();
        assert!(host.is_empty());
        assert!(
            matches!(&host.failed()[0].1, LoadError::Start(detail) if detail.contains(LOGIN)),
            "{:?}",
            host.failed()
        );
    }

    #[test]
    fn a_missing_required_grant_refuses_to_load() {
        let mut plugins = TestPlugins::new("required-missing");
        plugins.add("noop", "noop", "requires = [\"storage.local\"]", "");
        let host = plugins.host();
        assert!(matches!(
            &host.failed()[0].1,
            LoadError::Capability(CapabilityError::MissingRequired(node)) if node.as_str() == "storage.local"
        ));
    }

    #[test]
    fn a_plugin_for_another_role_is_skipped_without_an_error() {
        let mut plugins = TestPlugins::new("other-role");
        let manifest = manifest_text("noop", "").replace("[\"game\"]", "[\"gate\"]");
        plugins.add_with("noop", "noop", &manifest, "");
        let host = plugins.host();
        assert!(host.is_empty());
        assert!(host.failed().is_empty());
    }

    #[test]
    fn a_manifest_naming_sandbox_access_refuses_to_load() {
        let mut plugins = TestPlugins::new("sandbox-manifest");
        plugins.add("noop", "noop", "network = [\"*\"]", "*");
        let host = plugins.host();
        assert!(matches!(
            &host.failed()[0].1,
            LoadError::Manifest(ManifestError::SandboxRequested(key)) if key == "network"
        ));
    }

    #[test]
    fn granting_everything_opens_no_sandbox() {
        let loaded = Loaded::with("grant-all", "noop", &[], |operator| {
            operator.grants = PermissionSet::all();
        });
        let grants = loaded.plugin().sandbox_grants();
        assert!(grants.filesystem.is_empty() && grants.network.is_empty() && grants.env.is_empty());
    }

    #[test]
    fn a_pinned_hash_that_differs_refuses_to_load() {
        let mut plugins = TestPlugins::new("sha-pin");
        plugins.add("noop", "noop", "", "");
        plugins.operator("noop").sha256 = Some("00".repeat(32));
        let host = plugins.host();
        assert!(matches!(&host.failed()[0].1, LoadError::Sha256 { .. }));
    }

    #[test]
    fn an_api_of_another_minor_refuses_to_load() {
        let mut plugins = TestPlugins::new("api-minor");
        let manifest = manifest_text("noop", "").replace("api = \"0.1\"", "api = \"0.2\"");
        plugins.add_with("noop", "noop", &manifest, "");
        let host = plugins.host();
        assert!(matches!(&host.failed()[0].1, LoadError::Api { .. }));
    }

    #[test]
    fn two_folders_holding_one_id_both_refuse() {
        let mut plugins = TestPlugins::new("duplicate-id");
        plugins.add("noop", "noop", "", "");
        plugins.add_with("noop_copy", "noop", &manifest_text("noop", ""), "");
        plugins.config.enabled.retain(|name| name == "noop");
        let host = plugins.host();
        assert!(matches!(&host.failed()[0].1, LoadError::Duplicate(2)));
    }

    #[test]
    fn plugins_run_highest_priority_first_then_by_id() {
        let mut plugins = TestPlugins::new("priority");
        for (id, priority) in [("alpha", 0), ("beta", 5), ("gamma", 0)] {
            plugins.add_with(id, "noop", &manifest_text(id, ""), "");
            plugins.operator(id).priority = priority;
        }
        let host = plugins.host();
        let order: Vec<_> = host
            .plugins()
            .iter()
            .map(|plugin| plugin.id().as_str())
            .collect();
        assert_eq!(order, ["beta", "alpha", "gamma"]);
    }
}
