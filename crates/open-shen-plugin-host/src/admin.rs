//! What admin asks of one host: list its plugins, enable, disable or reload one.

use std::sync::{Arc, mpsc};
use std::time::Duration;

use open_shen_transport::proto::{
    PluginAdminOp, PluginAdminReq, PluginAdminResult, PluginAdminRsp, PluginMount, PluginRunState,
    PluginStatus,
};
use tracing::{info, warn};

use crate::host::{LoadEnv, LoadError, PluginHost, Reloader, announce};
use crate::manifest::PluginId;
use crate::plugin::{LoadedPlugin, PluginState};

/// The new build's `init` runs on the service thread, after the jobs already queued there.
const RELOAD_WAIT: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum ReloadError {
    #[error("no plugin of this id runs here")]
    NotLoaded,
    #[error("its manifest no longer names this role")]
    NotHere,
    #[error("{0}")]
    Load(#[from] LoadError),
    #[error("the new build's service instance: {0}")]
    Start(String),
}

impl PluginHost {
    /// Reads the plugin's folder again and swaps its service instance to the new build at once.
    ///
    /// The other instances move over at their next call; the old build runs on when this fails.
    pub fn reload(&self, id: &PluginId) -> Result<(), ReloadError> {
        reload(&self.plugins, &self.reloader, id)
    }

    /// False when no plugin of this id runs here.
    pub fn set_enabled(&self, id: &PluginId, enabled: bool) -> bool {
        set_enabled(&self.plugins, id, enabled)
    }

    /// Every plugin loaded here, highest priority first.
    pub fn statuses(&self) -> Vec<PluginStatus> {
        self.plugins.iter().map(|plugin| status(plugin)).collect()
    }
}

/// Admin's call, answered on a blocking thread: a reload compiles and waits for `init`.
pub(crate) fn answer(
    plugins: &[Arc<LoadedPlugin>],
    reloader: &Reloader,
    request: &PluginAdminReq,
) -> PluginAdminRsp {
    let done = |result| PluginAdminRsp { result, ..PluginAdminRsp::default() };
    if request.op == PluginAdminOp::LIST {
        let plugins = plugins.iter().map(|plugin| status(plugin)).collect();
        return PluginAdminRsp { plugins, ..done(PluginAdminResult::OK) };
    }

    let Ok(id) = PluginId::parse(&request.plugin) else {
        return done(PluginAdminResult::NOT_LOADED);
    };
    let found = match request.op {
        PluginAdminOp::ENABLE => set_enabled(plugins, &id, true),
        PluginAdminOp::DISABLE => set_enabled(plugins, &id, false),
        _ => match reload(plugins, reloader, &id) {
            Ok(()) => true,
            Err(ReloadError::NotLoaded) => false,
            Err(error) => {
                let error = error.to_string();
                return PluginAdminRsp { error, ..done(PluginAdminResult::FAILED) };
            }
        },
    };

    done(if found {
        PluginAdminResult::OK
    } else {
        PluginAdminResult::NOT_LOADED
    })
}

fn find<'a>(plugins: &'a [Arc<LoadedPlugin>], id: &PluginId) -> Option<&'a Arc<LoadedPlugin>> {
    plugins.iter().find(|plugin| plugin.id() == id)
}

fn set_enabled(plugins: &[Arc<LoadedPlugin>], id: &PluginId, enabled: bool) -> bool {
    let Some(plugin) = find(plugins, id) else {
        return false;
    };

    let _entered = plugin.log.span().enter();
    if enabled {
        plugin.enable();
        info!("plugin enabled by an operator");
    } else {
        plugin.disable();
        info!("plugin disabled by an operator");
    }

    true
}

fn reload(
    plugins: &[Arc<LoadedPlugin>],
    reloader: &Reloader,
    id: &PluginId,
) -> Result<(), ReloadError> {
    let plugin = find(plugins, id).ok_or(ReloadError::NotLoaded)?;
    let reloaded = swap(plugin, reloader, id);
    let _entered = plugin.log.span().enter();
    if let Err(error) = &reloaded {
        warn!("plugin reload failed, the old build runs on: {error}");
        return reloaded;
    }

    plugin.clear_faults();
    drop(_entered);
    announce(plugin);
    reloader.reloads.send_modify(|count| *count += 1);

    Ok(())
}

fn swap(plugin: &LoadedPlugin, reloader: &Reloader, id: &PluginId) -> Result<(), ReloadError> {
    let env = LoadEnv::new(
        &reloader.config,
        &reloader.identity,
        &reloader.clock,
        reloader.raised,
        &reloader.messaging,
    );
    let code = Arc::new(env.code(id, plugin.config())?.ok_or(ReloadError::NotHere)?);

    let (adopted, outcome) = mpsc::channel();
    plugin
        .run_on_service(move |instance| {
            let _ = adopted.send(instance.adopt(code));
        })
        .map_err(|error| ReloadError::Start(format!("{error:?}")))?;

    match outcome.recv_timeout(RELOAD_WAIT) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(fault)) => Err(ReloadError::Start(format!(
            "{}: {}",
            fault.kind.label(),
            fault.detail
        ))),
        Err(_) => Err(ReloadError::Start(format!("no answer in {RELOAD_WAIT:?}"))),
    }
}

fn status(plugin: &LoadedPlugin) -> PluginStatus {
    let code = plugin.code();
    let sandbox = &plugin.config().sandbox;
    let filesystem = sandbox.filesystem.iter().map(|mount| PluginMount {
        path: mount.path.display().to_string(),
        mount: mount.mount.clone(),
        write: mount.write,
        ..PluginMount::default()
    });
    let state = match plugin.state() {
        PluginState::Running => PluginRunState::RUNNING,
        PluginState::Disabled => PluginRunState::DISABLED,
        PluginState::Faulted => PluginRunState::FAULTED,
    };

    PluginStatus {
        id: plugin.id().to_string(),
        version: code.manifest().version.clone(),
        sha256: code.sha256().to_owned(),
        grants: code.capabilities().effective().to_db_string(),
        filesystem: filesystem.collect(),
        network: sandbox.network.clone(),
        env: sandbox.env.clone(),
        state,
        faults: plugin.faults_total(),
        ..PluginStatus::default()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::instance::{CallError, PluginInstance};
    use crate::testing::{Loaded, TestPlugins, fixture};
    use crate::wit::commands::{CommandCall, CommandReply};
    use crate::wit::events::{Event, MonsterDeath};
    use crate::wit::types::Vec3;

    const MONSTER_DIED: &str = "event.game.monster.died";
    const COMMANDS: &str = "command.register";
    const KILLER: u32 = 7;
    const WAIT: Duration = Duration::from_secs(10);

    fn kill() -> Event {
        Event::MonsterDied(MonsterDeath {
            entity_id: 1,
            monster_id: 1,
            group_id: 0,
            config_id: 0,
            scene_id: 3,
            pos: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            killer: Some(KILLER),
            owners: vec![KILLER],
        })
    }

    fn kills(instance: &mut PluginInstance) -> String {
        let call = CommandCall {
            id: 0,
            path: vec!["kills".into()],
            args: Vec::new(),
            caller: None,
            target: Some(KILLER),
        };
        let Ok(CommandReply::Output(output)) = instance.on_command(&call) else {
            panic!("`kills` answers with its lines");
        };

        output.lines[0]
            .spans
            .iter()
            .map(|span| span.text.as_str())
            .collect()
    }

    fn counter(test: &str, snapshot: bool) -> Loaded {
        Loaded::with(
            test,
            "kill_counter",
            &[MONSTER_DIED, COMMANDS],
            |operator| {
                operator.snapshot = snapshot;
            },
        )
    }

    fn on_service<R: Send + 'static>(
        plugin: &LoadedPlugin,
        call: impl FnOnce(&mut PluginInstance) -> R + Send + 'static,
    ) -> R {
        let (answer, answered) = mpsc::channel();
        plugin
            .run_on_service(move |instance| {
                let _ = answer.send(call(instance));
            })
            .unwrap();

        answered.recv_timeout(WAIT).unwrap()
    }

    #[test]
    fn a_reload_moves_a_world_to_the_new_build_with_its_count() {
        let loaded = counter("reload-world", true);
        let plugin = loaded.plugin();
        let before = plugin.code();
        let mut world = loaded.world(1);
        for _ in 0..3 {
            world.on_event(&kill()).unwrap();
        }

        loaded.host.reload(plugin.id()).unwrap();

        assert!(!Arc::ptr_eq(&before, &plugin.code()));
        assert_eq!(loaded.host.reloaded(), 1);
        assert_eq!(plugin.code().registrations().commands()[0].path, ["kills"]);
        assert!(world.is_stale());
        assert_eq!(kills(&mut world), "7 killed 3 monsters.");
        assert!(!world.is_stale());
    }

    #[test]
    fn a_reload_carries_the_service_instance_over_at_once() {
        let loaded = counter("reload-service", true);
        let plugin = loaded.plugin();
        on_service(plugin, |instance| instance.on_event(&kill())).unwrap();

        loaded.host.reload(plugin.id()).unwrap();

        assert_eq!(on_service(plugin, |instance| instance.is_stale()), false);
        assert_eq!(on_service(plugin, kills), "7 killed 1 monsters.");
    }

    #[test]
    fn snapshot_off_starts_the_new_build_empty() {
        let loaded = counter("reload-no-snapshot", false);
        let plugin = loaded.plugin();
        let mut world = loaded.world(1);
        world.on_event(&kill()).unwrap();

        loaded.host.reload(plugin.id()).unwrap();

        assert_eq!(kills(&mut world), "7 killed 0 monsters.");
    }

    #[test]
    fn a_trapping_restore_counts_a_fault_and_starts_empty() {
        let loaded = Loaded::new("reload-panicker", "panicker", &[]);
        let plugin = loaded.plugin();
        let mut world = loaded.world(1);
        world.start().unwrap();
        let faults = plugin.faults_total();

        loaded.host.reload(plugin.id()).unwrap();
        let after_service = plugin.faults_total();
        world.renew().unwrap();

        assert_eq!(after_service, faults + 1);
        assert_eq!(plugin.faults_total(), faults + 2);
        assert!(world.state_mut().is_none());
        assert_eq!(plugin.state(), PluginState::Running);
    }

    #[test]
    fn a_reload_that_fails_to_load_keeps_the_old_build() {
        let mut plugins = TestPlugins::new("reload-broken");
        let requires = format!("requires = [\"{MONSTER_DIED}\", \"{COMMANDS}\"]");
        plugins.add(
            "kill_counter",
            "kill_counter",
            &requires,
            &[MONSTER_DIED, COMMANDS].join(","),
        );
        let host = plugins.host();
        let plugin = Arc::clone(&host.plugins()[0]);
        let before = plugin.code();
        let wasm = plugins.config.dir.join("kill_counter").join("plugin.wasm");
        fs::write(&wasm, b"not a component").unwrap();

        let reloaded = host.reload(plugin.id());

        assert!(
            matches!(reloaded, Err(ReloadError::Load(_))),
            "{reloaded:?}"
        );
        assert!(Arc::ptr_eq(&before, &plugin.code()));
        assert_eq!(host.reloaded(), 0);
        fs::write(&wasm, fixture("kill_counter")).unwrap();
        assert!(host.reload(plugin.id()).is_ok());
    }

    #[test]
    fn a_disabled_plugin_refuses_calls_until_enabled() {
        let loaded = counter("toggle", true);
        let plugin = loaded.plugin();
        let mut world = loaded.world(1);

        assert!(loaded.host.set_enabled(plugin.id(), false));
        let refused = world.on_event(&kill());
        assert!(loaded.host.set_enabled(plugin.id(), true));

        assert!(matches!(refused, Err(CallError::Disabled)));
        assert!(world.on_event(&kill()).is_ok());
        assert!(
            !loaded
                .host
                .set_enabled(&PluginId::parse("absent").unwrap(), true)
        );
    }

    #[test]
    fn the_list_names_each_plugins_build_grants_sandbox_and_state() {
        let loaded = Loaded::with(
            "list",
            "kill_counter",
            &[MONSTER_DIED, COMMANDS],
            |operator| {
                operator.sandbox.network = vec!["127.0.0.1:443".into()];
                operator.sandbox.env = vec!["HOME".into()];
            },
        );
        let plugin = loaded.plugin();
        plugin.disable();
        let list = PluginAdminReq {
            op: PluginAdminOp::LIST,
            ..PluginAdminReq::default()
        };

        let listed = answer(loaded.host.plugins(), &loaded.host.reloader, &list);

        assert_eq!(listed.result, PluginAdminResult::OK);
        let status = &listed.plugins[0];
        assert_eq!(status.id, "kill_counter");
        assert_eq!(status.version, "1.0.0");
        assert_eq!(status.sha256, plugin.code().sha256());
        assert_eq!(status.sha256.len(), 64);
        let mut grants: Vec<&str> = status.grants.split(',').collect();
        grants.sort_unstable();
        assert_eq!(grants, [COMMANDS, MONSTER_DIED]);
        assert_eq!(status.network, ["127.0.0.1:443"]);
        assert_eq!(status.env, ["HOME"]);
        assert_eq!(status.state, PluginRunState::DISABLED);
    }

    #[test]
    fn an_admin_call_for_a_plugin_not_loaded_answers_so() {
        let loaded = Loaded::new("not-loaded", "noop", &[]);
        let reload = PluginAdminReq {
            op: PluginAdminOp::RELOAD,
            plugin: "absent".into(),
            ..PluginAdminReq::default()
        };

        let answered = answer(loaded.host.plugins(), &loaded.host.reloader, &reload);

        assert_eq!(answered.result, PluginAdminResult::NOT_LOADED);
    }
}
