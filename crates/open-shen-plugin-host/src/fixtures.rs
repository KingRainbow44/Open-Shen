//! Plugins dirs of the SDK's fixture components, for the server roles' tests.

use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use open_shen_bootstrap::{PluginConfig, PluginsConfig};
use open_shen_transport::Identity;
use open_shen_types::PermissionSet;

use crate::host::PluginHost;
use crate::instance::Clock;
use crate::plugin::manifest::PluginId;
use crate::wit::commands::{CommandCall, CommandReply};
use crate::wit::events::EventKind;

const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../src/open-shen-plugin-sdk/fixtures"
);
/// A debug build can spend a real call budget before the guest does anything.
const TEST_DEADLINE_MS: u32 = 1_000;
const REPLY_WAIT: Duration = Duration::from_secs(10);

/// A plugins dir under the system temp dir, removed on drop.
pub struct Fixtures {
    dir: PathBuf,
    config: PluginsConfig,
}

impl Fixtures {
    pub fn new(test: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "open-shen-plugin-fixtures-{}-{test}",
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

    /// `fixture` as plugin `id` for `service`, asking for and granted `nodes`, given `config`.
    pub fn add(
        mut self,
        id: &str,
        fixture: &str,
        service: &str,
        nodes: &[&str],
        config: &str,
    ) -> Self {
        let folder = self.config.dir.join(id);
        fs::create_dir_all(&folder).unwrap();
        let requires: Vec<String> = nodes.iter().map(|node| format!("\"{node}\"")).collect();
        let manifest = format!(
            "id = \"{id}\"\nversion = \"1.0.0\"\napi = \"0.1\"\nservices = [\"{service}\"]\n\
             requires = [{}]\n",
            requires.join(", ")
        );
        fs::write(folder.join("plugin.toml"), manifest).unwrap();
        let wasm = Path::new(FIXTURES).join(format!("{fixture}.wasm"));
        fs::write(folder.join("plugin.wasm"), fs::read(wasm).unwrap()).unwrap();

        let operator = PluginConfig {
            grants: PermissionSet::parse(&nodes.join(",")).unwrap(),
            deadline_ms: NonZeroU32::new(TEST_DEADLINE_MS),
            config: config.to_owned(),
            ..PluginConfig::default()
        };
        self.config.plugins.insert(id.to_owned(), operator);
        self.config.enabled.push(id.to_owned());

        self
    }

    pub fn config(&self) -> &PluginsConfig {
        &self.config
    }

    /// Every plugin loaded for `identity`, or a panic naming the ones that refused.
    pub fn host(&self, identity: &Identity, raised: &'static [EventKind]) -> PluginHost {
        let clock: Clock = Arc::new(|| 0);
        let host = PluginHost::new(&self.config, identity, clock, raised);
        assert!(host.failed().is_empty(), "{:?}", host.failed());

        host
    }
}

impl Drop for Fixtures {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// The text of plugin `id`'s answer to `word`, run on its service instance after the jobs queued.
pub fn command(host: &PluginHost, id: &str, word: &str) -> String {
    let call = CommandCall {
        id: 0,
        path: vec![word.to_owned()],
        args: Vec::new(),
        caller: None,
        target: None,
    };
    let (answer, answered) = mpsc::channel();
    let id = PluginId::parse(id).unwrap();
    let service = host.service(&id).unwrap();
    service
        .run(move |instance| {
            let _ = answer.send(instance.on_command(&call));
        })
        .unwrap();

    let Ok(CommandReply::Output(output)) = answered.recv_timeout(REPLY_WAIT).unwrap() else {
        panic!("`{word}` answers with its lines");
    };

    output
        .lines
        .iter()
        .flat_map(|line| &line.spans)
        .map(|span| span.text.as_str())
        .collect()
}
