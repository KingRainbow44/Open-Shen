use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use open_shen_bootstrap::{PluginConfig, PluginsConfig};
use open_shen_transport::{
    Broker, BrokerConfig, Identity, InProcessBus, Region, Scope, ServerId, ServiceKind,
};
use open_shen_types::PermissionSet;

use crate::host::PluginHost;
use crate::imports::messages::{ToWorld, WorldPost};
use crate::instance::state::InstanceState;
use crate::instance::{Clock, PluginInstance};
use crate::plugin::LoadedPlugin;
use crate::wit::events::EventKind;
use crate::wit::types::{HostError, InstanceKind};

const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../src/open-shen-plugin-sdk/fixtures"
);
const TEST_NOW_MS: u64 = 1_000;
/// A loaded debug build can spend the real 2 ms world budget before the guest does anything.
const TEST_DEADLINE_MS: u32 = 1_000;

pub(crate) const LOGIN: &str = "event.game.player.logged_in";
/// What the test role raises: every event a fixture listens to.
pub(crate) const RAISED: &[EventKind] = &[
    EventKind::PlayerLoggedIn,
    EventKind::PlayerLeaving,
    EventKind::MonsterDied,
];

pub(crate) fn fixture(name: &str) -> Vec<u8> {
    fs::read(Path::new(FIXTURES).join(format!("{name}.wasm"))).unwrap()
}

pub(crate) fn clock() -> Clock {
    Arc::new(|| TEST_NOW_MS)
}

/// A folder under the system temp dir, removed on drop.
pub(crate) struct TempDir(PathBuf);

impl TempDir {
    pub(crate) fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "open-shen-plugin-host-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();

        Self(path)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A plugins dir of fixture components, each with a written manifest and operator table.
pub(crate) struct TestPlugins {
    _dir: TempDir,
    pub(crate) config: PluginsConfig,
}

impl TestPlugins {
    pub(crate) fn new(name: &str) -> Self {
        let dir = TempDir::new(name);
        let config = PluginsConfig {
            dir: dir.path().join("plugins"),
            cache_dir: dir.path().join("cache"),
            ..PluginsConfig::default()
        };

        Self { _dir: dir, config }
    }

    /// Writes a manifest with the folder's name as its id.
    ///
    /// `rest` follows the fixed lines.
    pub(crate) fn add(&mut self, folder: &str, fixture_name: &str, rest: &str, grants: &str) {
        self.add_with(folder, fixture_name, &manifest_text(folder, rest), grants);
    }

    pub(crate) fn add_with(
        &mut self,
        folder: &str,
        fixture_name: &str,
        manifest: &str,
        grants: &str,
    ) {
        let path = self.config.dir.join(folder);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("plugin.toml"), manifest).unwrap();
        fs::write(path.join("plugin.wasm"), fixture(fixture_name)).unwrap();

        let operator = PluginConfig {
            grants: PermissionSet::parse(grants).unwrap(),
            deadline_ms: NonZeroU32::new(TEST_DEADLINE_MS),
            ..PluginConfig::default()
        };
        self.config.plugins.insert(folder.to_owned(), operator);
        self.config.enabled.push(folder.to_owned());
    }

    pub(crate) fn operator(&mut self, id: &str) -> &mut PluginConfig {
        self.config.plugins.get_mut(id).unwrap()
    }

    pub(crate) fn host(&self) -> PluginHost {
        self.host_on(1)
    }

    /// The host of game server `server` in region `dev`.
    pub(crate) fn host_on(&self, server: u32) -> PluginHost {
        PluginHost::new(&self.config, &game_server(server), clock(), RAISED)
    }
}

/// A game-role manifest, with the version and api the host runs.
pub(crate) fn manifest_text(id: &str, rest: &str) -> String {
    format!("id = \"{id}\"\nversion = \"1.0.0\"\napi = \"0.1\"\nservices = [\"game\"]\n{rest}\n")
}

pub(crate) fn identity() -> Identity {
    game_server(1)
}

pub(crate) fn game_server(id: u32) -> Identity {
    let scope = Scope::Region(Region::new("dev").unwrap());
    Identity::new(scope, ServiceKind::Game, ServerId::new(id).unwrap()).unwrap()
}

/// One fixture loaded on its own, asking for and granted `nodes`.
pub(crate) struct Loaded {
    _plugins: TestPlugins,
    pub(crate) host: PluginHost,
}

impl Loaded {
    pub(crate) fn new(test: &str, fixture_name: &str, nodes: &[&str]) -> Self {
        Self::with(test, fixture_name, nodes, |_| {})
    }

    pub(crate) fn with(
        test: &str,
        fixture_name: &str,
        nodes: &[&str],
        operator: impl FnOnce(&mut PluginConfig),
    ) -> Self {
        let requires: Vec<String> = nodes.iter().map(|node| format!("\"{node}\"")).collect();
        let mut plugins = TestPlugins::new(test);
        plugins.add(
            fixture_name,
            fixture_name,
            &format!("requires = [{}]", requires.join(",")),
            &nodes.join(","),
        );
        operator(plugins.operator(fixture_name));

        let host = plugins.host();
        assert!(host.failed().is_empty(), "{:?}", host.failed());

        Self { _plugins: plugins, host }
    }

    pub(crate) fn plugin(&self) -> &Arc<LoadedPlugin> {
        &self.host.plugins()[0]
    }

    pub(crate) fn world(&self, world: u64) -> PluginInstance {
        self.plugin().instance(InstanceKind::World(world), clock())
    }
}

/// A game server's broker on `bus`.
pub(crate) fn broker(bus: &InProcessBus, server: u32) -> Broker {
    let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
    Broker::in_process(bus, game_server(server), &config)
}

/// Polls `found` until it gives something.
pub(crate) async fn eventually<T>(mut found: impl FnMut() -> Option<T>) -> T {
    for _ in 0..500 {
        if let Some(value) = found() {
            return value;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nothing arrived in time");
}

pub(crate) fn plugin<'a>(host: &'a PluginHost, id: &str) -> &'a Arc<LoadedPlugin> {
    let mut plugins = host.plugins().iter();

    plugins.find(|plugin| plugin.id().as_str() == id).unwrap()
}

pub(crate) fn local(host: &PluginHost, id: &str, key: &str) -> Option<String> {
    let value = plugin(host, id).local().get(key)?;

    Some(String::from_utf8(value).unwrap())
}

pub(crate) fn state(host: &PluginHost, id: &str, kind: InstanceKind) -> InstanceState {
    let plugin = plugin(host, id);

    InstanceState::new(Arc::clone(plugin), plugin.code(), kind, clock()).unwrap()
}

pub(crate) fn open_network(operator: &mut PluginConfig) {
    operator.sandbox.network = vec!["*".into()];
}

/// A world delivery: plugin id, world, asking thread and what was posted.
pub(crate) type Delivery = (String, u64, Option<u32>, ToWorld);

/// Hands every world delivery to the returned receiver.
pub(crate) fn worlds() -> (WorldPost, mpsc::Receiver<Delivery>) {
    let (deliveries, delivered) = mpsc::channel();
    let deliveries = Mutex::new(deliveries);
    let post: WorldPost = Box::new(move |plugin, world, thread, delivery| {
        let sent = deliveries
            .lock()
            .unwrap()
            .send((plugin.to_string(), world, thread, delivery));
        sent.map_err(|_| HostError::NotLoaded)
    });

    (post, delivered)
}
