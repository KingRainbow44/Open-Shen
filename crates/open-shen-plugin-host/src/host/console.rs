//! The console's `plugin` command: list, enable, disable or reload the plugins of this process.

use std::sync::{Arc, Mutex, PoisonError};

use open_shen_i18n::{FluentValue, Locale, count};
use open_shen_transport::proto::{
    PluginAdminOp, PluginAdminReq, PluginAdminResult, PluginRunState, PluginStatus,
};

use crate::host::admin;
use crate::host::{PluginHost, Reloader};
use crate::plugin::LoadedPlugin;

/// Every host this process linked, as admin's calls reach it.
static LINKED: Mutex<Vec<Linked>> = Mutex::new(Vec::new());

/// One host's plugins and reloader, shared with its admin service.
#[derive(Clone)]
pub(crate) struct Linked {
    pub(crate) plugins: Arc<[Arc<LoadedPlugin>]>,
    pub(crate) reloader: Arc<Reloader>,
}

/// A `plugin` console line, by the words after `plugin`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConsoleCommand {
    List,
    Enable(String),
    Disable(String),
    Reload(String),
}

impl ConsoleCommand {
    /// None when the words fit no subcommand.
    pub fn parse(words: &[&str]) -> Option<Self> {
        let [subcommand, rest @ ..] = words else {
            return None;
        };

        match (subcommand.to_ascii_lowercase().as_str(), rest) {
            ("list", []) => Some(Self::List),
            ("enable", [id]) => Some(Self::Enable((*id).to_owned())),
            ("disable", [id]) => Some(Self::Disable((*id).to_owned())),
            ("reload", [id]) => Some(Self::Reload((*id).to_owned())),
            _ => None,
        }
    }
}

/// Runs on every host this process linked; Err holds the lines when a host failed or none had it.
///
/// A reload blocks until the service instance moves over, up to the admin wait.
pub fn run_console(command: &ConsoleCommand, locale: Locale) -> Result<Vec<String>, Vec<String>> {
    let mut linked = LINKED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    linked.sort_by_key(|host| host.reloader.identity.kind.label());

    run(command, &linked, locale)
}

impl Linked {
    pub(crate) fn of(host: &PluginHost) -> Self {
        Self {
            plugins: host.plugins.clone().into(),
            reloader: Arc::clone(&host.reloader),
        }
    }
}

pub(crate) fn link(host: Linked) {
    LINKED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(host);
}

pub(crate) fn unlink(reloader: &Arc<Reloader>) {
    LINKED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|host| !Arc::ptr_eq(&host.reloader, reloader));
}

fn run(
    command: &ConsoleCommand,
    linked: &[Linked],
    locale: Locale,
) -> Result<Vec<String>, Vec<String>> {
    let (op, id, done, absent) = match command {
        ConsoleCommand::List => return Ok(list(linked, locale)),
        ConsoleCommand::Enable(id) => (
            PluginAdminOp::ENABLE,
            id,
            "operator-plugin-console-enabled",
            "operator-plugin-console-not-loaded",
        ),
        ConsoleCommand::Disable(id) => (
            PluginAdminOp::DISABLE,
            id,
            "operator-plugin-console-disabled",
            "operator-plugin-console-not-running",
        ),
        ConsoleCommand::Reload(id) => (
            PluginAdminOp::RELOAD,
            id,
            "operator-plugin-console-reloaded",
            "operator-plugin-console-not-running",
        ),
    };
    let request = PluginAdminReq {
        op,
        plugin: id.clone(),
        ..PluginAdminReq::default()
    };

    let (mut lines, mut done_anywhere, mut failed) = (Vec::new(), false, false);
    for host in linked {
        let answered = admin::answer(&host.plugins, &host.reloader, &request);
        let role = host.reloader.identity.kind.label();
        let mut args = vec![arg("id", id), arg("role", role)];
        match answered.result {
            PluginAdminResult::OK => {
                done_anywhere = true;
                lines.push(locale.format(done, &args));
            }
            PluginAdminResult::NOT_LOADED => {}
            _ => {
                failed = true;
                args.push(arg("error", &answered.error));
                lines.push(locale.format("operator-plugin-console-failed", &args));
            }
        }
    }

    if done_anywhere && !failed {
        return Ok(lines);
    }
    if lines.is_empty() {
        lines.push(locale.format(absent, &[arg("id", id)]));
    }

    Err(lines)
}

fn list(linked: &[Linked], locale: Locale) -> Vec<String> {
    let request = PluginAdminReq {
        op: PluginAdminOp::LIST,
        ..PluginAdminReq::default()
    };
    let mut lines = Vec::new();
    for host in linked {
        let role = host.reloader.identity.kind.label();
        let answered = admin::answer(&host.plugins, &host.reloader, &request);
        lines.extend(
            answered
                .plugins
                .iter()
                .map(|status| entry(role, status, locale)),
        );
    }

    if lines.is_empty() {
        lines.push(locale.text("operator-plugin-console-none"));
    }

    lines
}

fn entry(role: &str, status: &PluginStatus, locale: Locale) -> String {
    let state = match status.state {
        PluginRunState::RUNNING => "operator-plugin-console-running",
        PluginRunState::DISABLED => "operator-plugin-console-off",
        _ => "operator-plugin-console-faulted",
    };
    let state = locale.text(state);
    let grants = match status.grants.as_str() {
        "" => locale.text("operator-plugin-console-no-grants"),
        grants => grants.to_owned(),
    };
    let faults = i64::try_from(status.faults).unwrap_or(i64::MAX);

    let args = [
        arg("role", role),
        arg("id", &status.id),
        arg("version", &status.version),
        arg("state", &state),
        ("faults", count(faults)),
        arg("grants", &grants),
    ];
    locale.format("operator-plugin-console-entry", &args)
}

fn arg<'a>(name: &'a str, text: &'a str) -> (&'a str, FluentValue<'a>) {
    (name, FluentValue::from(text))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::plugin::PluginState;
    use crate::testing::{Loaded, TestPlugins};

    const MONSTER_DIED: &str = "event.game.monster.died";
    const COMMANDS: &str = "command.register";
    const NOT_LOADED: &str = "Plugin 'absent' is not loaded in this process. List it under \
                              [plugins] enabled with its grants and restart; a server started \
                              on a terminal asks about it.";

    fn counter(test: &str) -> Loaded {
        Loaded::new(test, "kill_counter", &[MONSTER_DIED, COMMANDS])
    }

    fn ran(command: ConsoleCommand, loaded: &Loaded) -> Result<Vec<String>, Vec<String>> {
        run(&command, &[Linked::of(&loaded.host)], Locale::EnUs)
    }

    fn listed(loaded: &Loaded) -> String {
        let lines = ran(ConsoleCommand::List, loaded).unwrap();
        assert_eq!(lines.len(), 1, "{lines:?}");

        lines[0].clone()
    }

    #[test]
    fn the_words_after_plugin_parse_into_one_subcommand() {
        let id = || "greeter".to_owned();
        let parsed = [
            (&["list"][..], ConsoleCommand::List),
            (&["LIST"], ConsoleCommand::List),
            (&["enable", "greeter"], ConsoleCommand::Enable(id())),
            (&["Disable", "greeter"], ConsoleCommand::Disable(id())),
            (&["reload", "greeter"], ConsoleCommand::Reload(id())),
        ];

        for (words, command) in parsed {
            assert_eq!(ConsoleCommand::parse(words), Some(command), "{words:?}");
        }
        for words in [
            &[][..],
            &["list", "greeter"],
            &["enable"],
            &["reload", "a", "b"],
            &["unload", "greeter"],
        ] {
            assert_eq!(ConsoleCommand::parse(words), None, "{words:?}");
        }
    }

    #[test]
    fn the_list_names_the_role_build_state_faults_and_grants() {
        let loaded = counter("console-list");

        assert_eq!(
            listed(&loaded),
            "game: kill_counter 1.0.0, running, 0 faults, grants: \
             command.register,event.game.monster.died"
        );
    }

    #[test]
    fn a_process_with_no_plugins_lists_none() {
        let lines = run(&ConsoleCommand::List, &[], Locale::EnUs);

        assert_eq!(
            lines,
            Ok(vec!["No plugin is loaded in this process.".to_owned()])
        );
    }

    #[test]
    fn disable_and_enable_switch_the_plugin_on_each_role() {
        let loaded = counter("console-toggle");
        let id = || "kill_counter".to_owned();

        let disabled = ran(ConsoleCommand::Disable(id()), &loaded);
        let state = loaded.plugin().state();
        let shown = listed(&loaded);
        let enabled = ran(ConsoleCommand::Enable(id()), &loaded);

        assert_eq!(
            disabled,
            Ok(vec!["Disabled plugin 'kill_counter' on game.".to_owned()])
        );
        assert_eq!(state, PluginState::Disabled);
        assert!(shown.contains(", disabled, "), "{shown}");
        assert_eq!(
            enabled,
            Ok(vec!["Enabled plugin 'kill_counter' on game.".to_owned()])
        );
        assert_eq!(loaded.plugin().state(), PluginState::Running);
    }

    #[test]
    fn reload_swaps_the_build_and_says_so() {
        let loaded = counter("console-reload");
        let before = loaded.plugin().code();

        let reloaded = ran(ConsoleCommand::Reload("kill_counter".into()), &loaded);

        assert_eq!(
            reloaded,
            Ok(vec!["Reloaded plugin 'kill_counter' on game.".to_owned()])
        );
        assert!(!Arc::ptr_eq(&before, &loaded.plugin().code()));
        assert_eq!(loaded.host.reloaded(), 1);
    }

    #[test]
    fn a_reload_that_fails_keeps_the_old_build_and_shows_why() {
        let mut plugins = TestPlugins::new("console-reload-broken");
        plugins.add("noop", "noop", "", "");
        let host = plugins.host();
        let wasm = plugins.config.dir.join("noop").join("plugin.wasm");
        fs::write(&wasm, b"not a component").unwrap();

        let reloaded = run(
            &ConsoleCommand::Reload("noop".into()),
            &[Linked::of(&host)],
            Locale::EnUs,
        );

        let lines = reloaded.unwrap_err();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].starts_with("Plugin 'noop' on game did not reload: compiling: "),
            "{lines:?}"
        );
        assert_eq!(host.reloaded(), 0);
    }

    #[test]
    fn a_reload_that_fails_on_one_server_fails_the_line() {
        let mut working = TestPlugins::new("console-reload-one-ok");
        working.add("noop", "noop", "", "");
        let mut broken = TestPlugins::new("console-reload-one-broken");
        broken.add("noop", "noop", "", "");
        let hosts = [working.host(), broken.host_on(2)];
        let wasm = broken.config.dir.join("noop").join("plugin.wasm");
        fs::write(&wasm, b"not a component").unwrap();

        let reloaded = run(
            &ConsoleCommand::Reload("noop".into()),
            &hosts.each_ref().map(Linked::of),
            Locale::EnUs,
        );

        let lines = reloaded.unwrap_err();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[0], "Reloaded plugin 'noop' on game.");
        assert!(
            lines[1].starts_with("Plugin 'noop' on game did not reload: "),
            "{lines:?}"
        );
    }

    #[test]
    fn a_plugin_without_grants_lists_none() {
        let mut plugins = TestPlugins::new("console-no-grants");
        plugins.add("noop", "noop", "", "");
        let host = plugins.host();

        let lines = run(&ConsoleCommand::List, &[Linked::of(&host)], Locale::EnUs);

        assert_eq!(
            lines,
            Ok(vec![
                "game: noop 1.0.0, running, 0 faults, grants: none".to_owned()
            ])
        );
    }

    #[test]
    fn a_plugin_not_loaded_here_is_refused_with_what_to_do() {
        let loaded = counter("console-absent");
        let absent = || "absent".to_owned();

        assert_eq!(
            ran(ConsoleCommand::Enable(absent()), &loaded),
            Err(vec![NOT_LOADED.to_owned()])
        );
        for command in [
            ConsoleCommand::Disable(absent()),
            ConsoleCommand::Reload(absent()),
        ] {
            assert_eq!(
                ran(command, &loaded),
                Err(vec!["No plugin 'absent' runs in this process.".to_owned()])
            );
        }
        assert_eq!(
            run(
                &ConsoleCommand::Enable("Not An Id".into()),
                &[],
                Locale::EnUs
            ),
            Err(vec![NOT_LOADED.replace("absent", "Not An Id")])
        );
    }

    #[test]
    fn a_dropped_host_leaves_the_process_list() {
        let loaded = counter("console-unlink");
        let reloader = Arc::clone(&loaded.host.reloader);
        link(Linked::of(&loaded.host));
        let linked = |reloader: &Arc<Reloader>| {
            let hosts = LINKED.lock().unwrap();
            hosts
                .iter()
                .any(|host| Arc::ptr_eq(&host.reloader, reloader))
        };
        assert!(linked(&reloader));

        drop(loaded);

        assert!(!linked(&reloader));
    }
}
