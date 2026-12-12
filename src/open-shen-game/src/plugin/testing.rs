//! Fixture plugins from the SDK, loaded for the game into a world of their own.

use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use open_shen_bootstrap::{PluginConfig, PluginsConfig};
use open_shen_ecs::prelude::{
    PLUGIN_API, Plugin, Registrar, Registry, World, WorldInit, WorldKind,
};
use open_shen_plugin_host::ADMIN_OP;
use open_shen_transport::{Identity, Region, Scope, ServerId, ServiceKind};
use open_shen_types::{PermissionSet, Uid, UnixMillis};
use tokio::sync::mpsc::Receiver;

use super::GamePlugins;
use crate::runtime::testing::test_pack;
use crate::runtime::{WorldHandle, WorldInput, WorldKey};

const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../open-shen-plugin-sdk/fixtures"
);
/// A loaded debug build can spend the real 2 ms world budget before the guest does anything.
const TEST_DEADLINE_MS: u32 = 1_000;
const INPUTS: usize = 8;

pub(super) const LOGIN: &str = "event.game.player.logged_in";
pub(super) const MONSTER_DIED: &str = "event.game.monster.died";
pub(super) const COMMANDS: &str = "command.register";
pub(super) const SYSTEM_MESSAGE: &str = "game.write.system_message";
pub(super) const GREETER: &[&str] = &[LOGIN, COMMANDS, SYSTEM_MESSAGE];
/// What the C# demo's `plugin.toml` requires.
pub(super) const DEMO: &[&str] = &[
    LOGIN,
    "event.game.player.leaving",
    COMMANDS,
    "game.write.grant_items",
    "game.write.send_mail",
    ADMIN_OP,
];
/// Every game check, as the `chat_filter` fixture asks for them.
pub(super) const CHECKS: &[&str] = &[
    "check.game.chat.send",
    "check.game.command.run",
    "check.game.gacha.pull",
    "check.game.scene.enter",
];

/// A plugins dir under the system temp dir, removed on drop.
pub(super) struct Fixtures {
    dir: PathBuf,
    config: PluginsConfig,
}

impl Fixtures {
    pub(super) fn new(test: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "open-shen-game-plugins-{}-{test}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let config = PluginsConfig {
            dir: dir.join("plugins"),
            cache_dir: dir.join("cache"),
            ..PluginsConfig::default()
        };

        Self { dir, config }
    }

    /// `fixture` as plugin `id`, asking for and granted `nodes`.
    pub(super) fn add(mut self, id: &str, fixture: &str, nodes: &[&str], priority: i32) -> Self {
        let folder = self.config.dir.join(id);
        fs::create_dir_all(&folder).unwrap();
        let requires: Vec<String> = nodes.iter().map(|node| format!("\"{node}\"")).collect();
        let manifest = format!(
            "id = \"{id}\"\nversion = \"1.0.0\"\napi = \"0.1\"\nservices = [\"game\"]\n\
             requires = [{}]\n",
            requires.join(", ")
        );
        fs::write(folder.join("plugin.toml"), manifest).unwrap();
        let wasm = Path::new(FIXTURES).join(format!("{fixture}.wasm"));
        fs::write(folder.join("plugin.wasm"), fs::read(wasm).unwrap()).unwrap();

        let operator = PluginConfig {
            grants: PermissionSet::parse(&nodes.join(",")).unwrap(),
            priority,
            deadline_ms: NonZeroU32::new(TEST_DEADLINE_MS),
            ..PluginConfig::default()
        };
        self.config.plugins.insert(id.to_owned(), operator);
        self.config.enabled.push(id.to_owned());

        self
    }

    /// Hands plugin `id`'s `init` the text `config`.
    pub(super) fn configured(mut self, id: &str, config: &str) -> Self {
        let plugin = self
            .config
            .plugins
            .get_mut(id)
            .expect("added before it is configured");
        plugin.config = config.to_owned();

        self
    }

    /// Runs plugin `id` at the default limits, without the test deadline.
    pub(super) fn at_default_limits(mut self, id: &str) -> Self {
        let plugin = self
            .config
            .plugins
            .get_mut(id)
            .expect("added before its limits change");
        plugin.deadline_ms = None;

        self
    }

    /// Gives plugin `id` one instance per thread rather than per world.
    pub(super) fn threaded(self, id: &str) -> Self {
        let manifest = self.config.dir.join(id).join("plugin.toml");
        let text = fs::read_to_string(&manifest).unwrap() + "instances = \"thread\"\n";
        fs::write(manifest, text).unwrap();

        self
    }

    /// Puts `fixture`'s component in plugin `id`'s folder, for its next reload.
    pub(super) fn replace(&self, id: &str, fixture: &str) {
        let wasm = Path::new(FIXTURES).join(format!("{fixture}.wasm"));
        let folder = self.config.dir.join(id);
        fs::write(folder.join("plugin.wasm"), fs::read(wasm).unwrap()).unwrap();
    }

    pub(super) fn config(&self) -> &PluginsConfig {
        &self.config
    }

    pub(super) fn load(&self) -> Arc<GamePlugins> {
        let clock = Arc::new(|| 1_000);

        GamePlugins::load(&self.config, &identity(), clock).expect("the fixtures load")
    }
}

impl Drop for Fixtures {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// The C# demo as plugin `demo`, on thread instances as its manifest asks.
pub(super) fn demo(test: &str) -> Fixtures {
    Fixtures::new(test)
        .add("demo", "csharp_demo", DEMO, 0)
        .threaded("demo")
}

/// `fixture` as a plugin of the same id on thread instances, granted the greeter's nodes.
pub(super) fn threaded_greeter(test: &str, fixture: &str) -> Fixtures {
    Fixtures::new(&format!("{test}-{fixture}"))
        .add(fixture, fixture, GREETER, 0)
        .threaded(fixture)
}

pub(super) fn identity() -> Identity {
    let scope = Scope::Region(Region::new("dev").unwrap());

    Identity::new(scope, ServiceKind::Game, ServerId::new(1).unwrap()).unwrap()
}

pub(super) const NOTHING: Plugin = Plugin {
    name: "test-nothing",
    api: PLUGIN_API,
    build: |_| {},
};

/// A world with `before`'s subscribers, then the bridge, and `plugins` attached.
pub(super) fn world(plugins: &Arc<GamePlugins>, before: Plugin) -> (World, Arc<Registry>) {
    let (inputs, _unread) = WorldHandle::unserved(key(), INPUTS);

    world_fed(plugins, before, inputs)
}

/// A world with only the bridge, and the inbox its plugins inject into.
pub(super) fn world_with_inputs(
    plugins: &Arc<GamePlugins>,
) -> (World, Arc<Registry>, Receiver<WorldInput>) {
    let (inputs, inbox) = WorldHandle::unserved(key(), INPUTS);
    let (world, registry) = world_fed(plugins, NOTHING, inputs);

    (world, registry, inbox)
}

fn world_fed(
    plugins: &Arc<GamePlugins>,
    before: Plugin,
    inputs: WorldHandle,
) -> (World, Arc<Registry>) {
    let mut registrar = Registrar::new();
    registrar.add(before);
    registrar.add(super::PLUGIN);
    let registry = Arc::new(registrar.finish().unwrap());

    let world = registry
        .new_world(&init(), &|world| plugins.attach(world, inputs.clone()))
        .world;

    (world, registry)
}

fn key() -> WorldKey {
    WorldKey { kind: WorldKind::Big, owner: Uid(10_001) }
}

pub(super) fn init() -> WorldInit {
    WorldInit {
        owner: Uid(10_001),
        kind: WorldKind::Big,
        seed: 1,
        data: Arc::new(test_pack()),
        now: UnixMillis(1_000_000),
    }
}
