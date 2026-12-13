//! Plugins dropped into `[plugins] dir` but not enabled: the operator is asked, or told in the log.

use std::fs;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

use open_shen_bootstrap::{ConfigDoc, PluginsConfig};
use open_shen_i18n::{FluentValue, Locale};
use open_shen_transport::ServiceKind;
use open_shen_types::PermissionSet;
use toml_edit::{Array, DocumentMut, table, value};
use tracing::{info, warn};

use crate::host::discover;
use crate::plugin::log::printable;
use crate::plugin::manifest::{Manifest, PluginId};

/// The game console's language, which these lines follow.
const CONSOLE_LANGUAGE: &str = "game.console.language";
/// Off keeps every role off stdin, these questions included.
const CONSOLE_STDIN: &str = "game.console.stdin";

/// The terminal the operator answers on.
type Terminal<'a> = (&'a mut dyn BufRead, &'a mut dyn Write);

#[derive(Debug, thiserror::Error)]
enum WriteError {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("{0}")]
    Toml(#[from] toml_edit::TomlError),
    #[error("`{0}` is not a table")]
    NotATable(String),
    #[error("`plugins.enabled` is not an array")]
    NotAnArray,
}

/// Asks about each plugin in `[plugins] dir` that runs in `kinds` but is not enabled.
///
/// Runs before anything reads stdin; off a foreground terminal, or stdin off, it only logs them.
pub fn admit(doc: &mut ConfigDoc, kinds: &[ServiceKind]) {
    let stdin = doc.section::<bool>(CONSOLE_STDIN).unwrap_or(true);
    if !(stdin && io::stdin().is_terminal() && io::stdout().is_terminal() && foreground()) {
        return admit_with(doc, kinds, None);
    }

    let (mut input, mut output) = (io::stdin().lock(), io::stdout());
    admit_with(doc, kinds, Some((&mut input, &mut output)));
}

fn admit_with(doc: &mut ConfigDoc, kinds: &[ServiceKind], terminal: Option<Terminal<'_>>) {
    // A broken `[plugins]` fails the role's own config load, which says why.
    let Ok(config) = doc.section_or_default::<PluginsConfig>("plugins") else {
        return;
    };
    let pending = pending(&config, kinds);
    let path = doc.file().map(Path::to_path_buf);
    let (Some((input, output)), Some(path)) = (terminal, path) else {
        for manifest in &pending {
            info!("Plugin '{}' is present, but not enabled.", manifest.id);
        }
        return;
    };

    let locale = doc
        .section::<String>(CONSOLE_LANGUAGE)
        .ok()
        .and_then(|tag| Locale::from_tag(&tag))
        .unwrap_or_default();
    let mut enabled = config.enabled;
    for manifest in pending {
        let grants = match ask(&manifest, &path, locale, (&mut *input, &mut *output)) {
            Ok(Some(grants)) => grants,
            Ok(None) => continue,
            Err(error) => {
                warn!("plugin prompt stopped: {error}");
                return;
            }
        };

        let id = manifest.id.as_str();
        let shown = path.display().to_string();
        let line = match write_back(&path, &manifest.id, &grants) {
            Ok(()) => locale.format(
                "operator-plugin-enabled",
                &[arg("id", id), arg("path", &shown)],
            ),
            Err(error) => {
                let error = error.to_string();
                let args = [arg("id", id), arg("path", &shown), arg("error", &error)];
                locale.format("operator-plugin-write-failed", &args)
            }
        };
        if let Err(error) = writeln!(output, "{line}") {
            warn!("plugin prompt stopped: {error}");
        }

        enabled.push(id.to_owned());
        let listed = enabled.iter().cloned().map(toml::Value::String).collect();
        doc.set("plugins.enabled", toml::Value::Array(listed))
            .and_then(|_| doc.set(&format!("plugins.{id}.grants"), grants.to_db_string()))
            .expect("`[plugins]` parsed, so it and its plugin tables are tables");
    }
}

/// Parsed manifests that run in `kinds` and whose id `enabled` lacks, by id, once each.
fn pending(config: &PluginsConfig, kinds: &[ServiceKind]) -> Vec<Manifest> {
    // `discover` warns on a missing dir, which only matters once something is enabled.
    if !config.dir.is_dir() {
        return Vec::new();
    }

    let mut pending: Vec<Manifest> = discover(&config.dir)
        .into_iter()
        .map(|(_, manifest)| manifest)
        .filter(|manifest| !config.enabled.iter().any(|id| id == manifest.id.as_str()))
        .filter(|manifest| manifest.services.iter().any(|kind| kinds.contains(kind)))
        .collect();
    pending.sort_by(|left, right| left.id.cmp(&right.id));
    pending.dedup_by(|left, right| left.id == right.id);

    pending
}

/// The grants the operator gave, or None when the plugin stays off.
fn ask(
    manifest: &Manifest,
    path: &Path,
    locale: Locale,
    (input, output): Terminal<'_>,
) -> io::Result<Option<PermissionSet>> {
    let id = manifest.id.as_str();
    let name = printable(if manifest.name.is_empty() {
        id
    } else {
        &manifest.name
    });
    let args = [
        arg("id", id),
        arg("name", &name),
        arg("version", &manifest.version),
    ];
    let enable = locale.format("operator-plugin-enable", &args);
    let declined = locale.format("operator-plugin-declined", &[arg("id", id)]);
    if !confirm(&enable, input, output)? {
        writeln!(output, "{declined}")?;
        return Ok(None);
    }

    let mut grants = PermissionSet::empty();
    if manifest.requires.iter().next().is_some() {
        let requires = locale.format("operator-plugin-requires", &[arg("id", id)]);
        writeln!(output, "{requires}")?;
        for node in manifest.requires.iter() {
            writeln!(output, "  {}", node.as_str())?;
        }

        if !confirm(
            &locale.text("operator-plugin-grant-required"),
            input,
            output,
        )? {
            writeln!(output, "{declined}")?;
            return Ok(None);
        }
        grants = manifest.requires.clone();
    }

    for node in manifest.optional.iter() {
        let asked = locale.format(
            "operator-plugin-grant-optional",
            &[arg("node", node.as_str())],
        );
        if confirm(&asked, input, output)?
            && let Err(error) = grants.insert(node.clone())
        {
            warn!(
                "plugin {id}: optional `{}` is not granted: {error}",
                node.as_str()
            );
        }
    }

    let shown = path.display().to_string();
    let sandbox = locale.format(
        "operator-plugin-sandbox",
        &[arg("id", id), arg("path", &shown)],
    );
    writeln!(output, "{sandbox}")?;

    Ok(Some(grants))
}

/// Only `y` or `yes` is a yes; the end of input is a no.
fn confirm(question: &str, input: &mut dyn BufRead, output: &mut dyn Write) -> io::Result<bool> {
    write!(output, "{question} ")?;
    output.flush()?;

    let mut answer = String::new();
    if input.read_line(&mut answer)? == 0 {
        writeln!(output)?;
        return Ok(false);
    }

    let answer = answer.trim();
    Ok(answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes"))
}

fn arg<'a>(name: &'a str, text: &'a str) -> (&'a str, FluentValue<'a>) {
    (name, FluentValue::from(text))
}

/// A shell's background job would stop on SIGTTIN at the first question.
#[cfg(unix)]
fn foreground() -> bool {
    // SAFETY: `tcgetpgrp` only reads the terminal's foreground process group.
    let terminal = unsafe { libc::tcgetpgrp(libc::STDIN_FILENO) };
    // SAFETY: `getpgrp` only reads our own process group.
    let own = unsafe { libc::getpgrp() };

    terminal == own
}

#[cfg(not(unix))]
fn foreground() -> bool {
    true
}

/// The config file with the plugin enabled, made when the server read none.
fn write_back(path: &Path, id: &PluginId, grants: &PermissionSet) -> Result<(), WriteError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.into()),
    };

    let edited = edited(&text, id, grants)?;

    let temp = beside(path);
    if let Err(error) = fs::write(&temp, &edited).and_then(|()| keep_mode(path, &temp)) {
        discard(&temp);
        return Err(error.into());
    }
    // A single bind-mounted file can't be renamed over, so that one is written in place.
    if fs::rename(&temp, path).is_err() {
        discard(&temp);
        fs::write(path, edited)?;
    }

    Ok(())
}

fn beside(path: &Path) -> PathBuf {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");

    PathBuf::from(temp)
}

/// The config may hold secrets, so the new file gets the old one's mode.
fn keep_mode(path: &Path, temp: &Path) -> io::Result<()> {
    match fs::metadata(path) {
        Ok(metadata) => fs::set_permissions(temp, metadata.permissions()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn discard(temp: &Path) {
    if let Err(error) = fs::remove_file(temp)
        && error.kind() != io::ErrorKind::NotFound
    {
        warn!("{} not removed: {error}", temp.display());
    }
}

/// `text` with `id` in `[plugins] enabled` and `[plugins.<id>] grants` set.
fn edited(text: &str, id: &PluginId, grants: &PermissionSet) -> Result<String, WriteError> {
    let mut document: DocumentMut = text.parse()?;
    let plugins = document
        .entry("plugins")
        .or_insert(table())
        .as_table_mut()
        .ok_or_else(|| WriteError::NotATable("plugins".into()))?;

    let enabled = plugins
        .entry("enabled")
        .or_insert(value(Array::new()))
        .as_array_mut()
        .ok_or(WriteError::NotAnArray)?;
    // `OPEN_SHEN__PLUGINS__ENABLED` hides the file's list, so the id may be there already.
    if !enabled
        .iter()
        .any(|listed| listed.as_str() == Some(id.as_str()))
    {
        enabled.push(id.as_str());
    }

    let own = plugins
        .entry(id.as_str())
        .or_insert(table())
        .as_table_mut()
        .ok_or_else(|| WriteError::NotATable(format!("plugins.{id}")))?;
    own.insert("grants", value(grants.to_db_string()));

    Ok(document.to_string())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Cursor;
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::host::PluginHost;
    use crate::testing::{TempDir, clock, fixture, identity, manifest_text};

    const GAME: &[ServiceKind] = &[ServiceKind::Game];
    const REQUIRES: &str = r#"requires = ["event.game.player.logged_in", "command.register"]
optional = ["storage.local", "game.read"]"#;
    const NOT_ENABLED: &str = "Plugin 'greeter' is present, but not enabled.";

    fn write_plugin(dir: &Path, folder: &str, manifest: &str) {
        let folder = dir.join(folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("plugin.toml"), manifest).unwrap();
        fs::write(folder.join("plugin.wasm"), fixture("noop")).unwrap();
    }

    fn greeter() -> Manifest {
        Manifest::parse(&manifest_text("greeter", REQUIRES)).unwrap()
    }

    /// Runs `ask` on `answers`, returning the grants and what the operator saw.
    fn asked(manifest: &Manifest, answers: &str) -> (Option<PermissionSet>, String) {
        let (mut input, mut output) = (Cursor::new(answers.as_bytes()), Vec::new());
        let path = Path::new("open-shen.toml");
        let grants = ask(manifest, path, Locale::EnUs, (&mut input, &mut output)).unwrap();

        (grants, String::from_utf8(output).unwrap())
    }

    fn sandbox_line() -> String {
        let args = [("id", "greeter".into()), ("path", "open-shen.toml".into())];
        Locale::EnUs.format("operator-plugin-sandbox", &args)
    }

    /// A config file naming the plugins dir of `dir`, after `rest`.
    fn config_file(dir: &TempDir, rest: &str) -> std::path::PathBuf {
        let plugins = dir.path().join("plugins");
        let cache = dir.path().join("cache");
        let text = format!(
            "# kept\n[plugins]\ndir = {:?}\ncache_dir = {:?}\n{rest}",
            plugins.display().to_string(),
            cache.display().to_string()
        );
        let path = dir.path().join("open-shen.toml");
        fs::write(&path, text).unwrap();

        path
    }

    fn loaded(doc: &ConfigDoc) -> PluginHost {
        let config: PluginsConfig = doc.section_or_default("plugins").unwrap();
        PluginHost::new(&config, &identity(), clock(), &[])
    }

    #[derive(Clone, Default)]
    struct Captured(Arc<Mutex<Vec<u8>>>);

    impl Write for Captured {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn pending_lists_only_parsed_plugins_of_these_roles_that_are_not_enabled() {
        let dir = TempDir::new("admit-pending");
        let plugins = dir.path().join("plugins");
        write_plugin(&plugins, "alpha", &manifest_text("alpha", ""));
        write_plugin(&plugins, "beta", &manifest_text("beta", ""));
        write_plugin(&plugins, "beta_copy", &manifest_text("beta", ""));
        let gate_only = manifest_text("gamma", "").replace("[\"game\"]", "[\"gate\"]");
        write_plugin(&plugins, "gamma", &gate_only);
        write_plugin(&plugins, "broken", "id = \"broken\"\n");
        let config = PluginsConfig {
            dir: plugins,
            enabled: vec!["alpha".into()],
            ..PluginsConfig::default()
        };

        let ids: Vec<String> = pending(&config, GAME)
            .iter()
            .map(|manifest| manifest.id.to_string())
            .collect();

        assert_eq!(ids, ["beta"]);
    }

    #[test]
    fn a_missing_plugins_dir_has_nothing_pending() {
        let dir = TempDir::new("admit-no-dir");
        let config = PluginsConfig {
            dir: dir.path().join("plugins"),
            ..PluginsConfig::default()
        };

        assert!(pending(&config, GAME).is_empty());
    }

    #[test]
    fn yes_to_everything_grants_the_required_and_optional_nodes() {
        let (grants, shown) = asked(&greeter(), "y\nyes\nY\ny\n");

        assert_eq!(
            grants.unwrap().to_db_string(),
            "command.register,event.game.player.logged_in,game.read,storage.local"
        );
        assert!(shown.contains("event.game.player.logged_in"), "{shown}");
        assert!(shown.contains(&sandbox_line()), "{shown}");
    }

    #[test]
    fn a_no_to_an_optional_node_leaves_only_that_node_out() {
        // Optional nodes are asked in node order, so `game.read` comes first.
        let (grants, _) = asked(&greeter(), "y\ny\nn\ny\n");

        assert_eq!(
            grants.unwrap().to_db_string(),
            "command.register,event.game.player.logged_in,storage.local"
        );
    }

    #[test]
    fn a_no_to_the_plugin_or_its_required_nodes_keeps_it_off() {
        for answers in ["n\n", "\n", "y\nn\n", "y\n", ""] {
            let (grants, _) = asked(&greeter(), answers);

            assert!(grants.is_none(), "{answers:?}");
        }
    }

    #[test]
    fn the_sandbox_is_never_offered_only_listed() {
        let (_, shown) = asked(&greeter(), "y\ny\ny\ny\n");

        // The enable question, one for the required nodes and one per optional node.
        assert_eq!(shown.matches("[y/N]").count(), 4, "{shown}");
        assert!(
            shown.contains("edit [plugins.greeter.sandbox] in open-shen.toml"),
            "{shown}"
        );
    }

    #[test]
    fn the_prompt_shows_the_plugins_name_and_version() {
        let manifest = manifest_text("greeter", "name = \"Greeter\\u001b[2J\"");
        let (_, shown) = asked(&Manifest::parse(&manifest).unwrap(), "n\n");

        assert!(
            shown.starts_with("Enable plugin 'greeter' (Greeter\\u{1b}[2J 1.0.0)? [y/N]"),
            "{shown}"
        );
    }

    #[test]
    fn the_write_back_keeps_comments_and_keys_and_appends_to_enabled() {
        let text = "# the operator's notes\n[plugins]\ndir = \"plugins\" # mounted\n\
                    enabled = [\"alpha\"]\n\n[plugins.alpha]\ngrants = \"storage.local\"\n\n\
                    [plugins.beta]\npriority = 3\n";
        let id = PluginId::parse("beta").unwrap();
        let grants = PermissionSet::parse("game.read").unwrap();

        let written = edited(text, &id, &grants).unwrap();

        assert!(written.starts_with("# the operator's notes\n"), "{written}");
        assert!(
            written.contains("dir = \"plugins\" # mounted\n"),
            "{written}"
        );
        assert!(
            written.contains("enabled = [\"alpha\", \"beta\"]"),
            "{written}"
        );
        let config: PluginsConfig = toml::from_str::<toml::Table>(&written).unwrap()["plugins"]
            .clone()
            .try_into()
            .unwrap();
        assert_eq!(
            config.plugins["alpha"].grants.to_db_string(),
            "storage.local"
        );
        assert_eq!(config.plugins["beta"].grants.to_db_string(), "game.read");
        assert_eq!(config.plugins["beta"].priority, 3);

        let again = edited(&written, &id, &grants).unwrap();
        assert!(again.contains("enabled = [\"alpha\", \"beta\"]"), "{again}");
    }

    #[cfg(unix)]
    #[test]
    fn the_write_back_replaces_the_file_whole_and_keeps_its_mode() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDir::new("admit-replace");
        let path = config_file(&dir, "");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let id = PluginId::parse("greeter").unwrap();

        write_back(&path, &id, &PermissionSet::empty()).unwrap();

        let written = fs::read_to_string(&path).unwrap();
        assert!(written.contains("enabled = [\"greeter\"]"), "{written}");
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let left: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        assert!(
            !left
                .iter()
                .any(|name| name.to_string_lossy().ends_with(".tmp")),
            "{left:?}"
        );
    }

    #[test]
    fn the_write_back_creates_the_plugins_table_when_there_is_none() {
        let id = PluginId::parse("beta").unwrap();
        let grants = PermissionSet::parse("game.read").unwrap();

        for text in ["", "[server]\nregion = \"dev\"\n"] {
            let written = edited(text, &id, &grants).unwrap();

            let root: toml::Table = toml::from_str(&written).unwrap();
            let config: PluginsConfig = root["plugins"].clone().try_into().unwrap();
            assert_eq!(config.enabled, ["beta"], "{written}");
            assert_eq!(config.plugins["beta"].grants.to_db_string(), "game.read");
            assert_eq!(text.is_empty(), !root.contains_key("server"), "{written}");
        }
    }

    #[test]
    fn a_plugin_the_operator_enables_is_written_back_and_loads() {
        let dir = TempDir::new("admit-yes");
        write_plugin(
            &dir.path().join("plugins"),
            "greeter",
            &manifest_text("greeter", ""),
        );
        let path = config_file(&dir, "\n[plugins.greeter]\ndeadline_ms = 1000\n");
        let mut doc = ConfigDoc::load(Some(&path)).unwrap();
        let (mut input, mut output) = (Cursor::new(b"y\n".as_slice()), Vec::new());

        admit_with(&mut doc, GAME, Some((&mut input, &mut output)));

        let written = fs::read_to_string(&path).unwrap();
        assert!(written.starts_with("# kept\n"), "{written}");
        assert!(written.contains("enabled = [\"greeter\"]"), "{written}");
        assert!(written.contains("deadline_ms = 1000"), "{written}");
        let host = loaded(&doc);
        assert!(host.failed().is_empty(), "{:?}", host.failed());
        assert_eq!(host.plugins()[0].id().as_str(), "greeter");
    }

    #[test]
    fn a_declined_plugin_writes_nothing_and_loads_nothing() {
        let dir = TempDir::new("admit-no");
        write_plugin(
            &dir.path().join("plugins"),
            "greeter",
            &manifest_text("greeter", ""),
        );
        let path = config_file(&dir, "");
        let before = fs::read_to_string(&path).unwrap();
        let mut doc = ConfigDoc::load(Some(&path)).unwrap();
        let (mut input, mut output) = (Cursor::new(b"n\n".as_slice()), Vec::new());

        admit_with(&mut doc, GAME, Some((&mut input, &mut output)));

        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        assert!(loaded(&doc).is_empty());
    }

    #[test]
    fn without_a_terminal_a_pending_plugin_is_logged_and_not_loaded() {
        let dir = TempDir::new("admit-no-terminal");
        write_plugin(
            &dir.path().join("plugins"),
            "greeter",
            &manifest_text("greeter", ""),
        );
        let path = config_file(&dir, "");
        let before = fs::read_to_string(&path).unwrap();
        let mut doc = ConfigDoc::load(Some(&path)).unwrap();
        let captured = Captured::default();
        let writer = captured.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(move || writer.clone())
            .with_ansi(false)
            .without_time()
            .with_level(false)
            .with_target(false)
            .finish();

        tracing::subscriber::with_default(subscriber, || admit_with(&mut doc, GAME, None));

        let logged = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
        assert_eq!(logged.lines().collect::<Vec<_>>(), [NOT_ENABLED]);
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        assert!(loaded(&doc).is_empty());
    }
}
