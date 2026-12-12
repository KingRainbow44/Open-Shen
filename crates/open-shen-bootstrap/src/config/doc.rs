use std::io;
use std::path::{Path, PathBuf};

use serde::de::{DeserializeOwned, Error as _};
use toml::{Table, Value};

use crate::config::env::{EnvError, apply_env};

const CONFIG_PATH_VAR: &str = "OPEN_SHEN_CONFIG";
const DEFAULT_PATH: &str = "open-shen.toml";

pub struct ConfigDoc {
    root: Table,
    source: ConfigSource,
    overridden: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigSource {
    File(PathBuf),
    /// `./open-shen.toml` is absent: environment only.
    DefaultFileMissing,
    /// Built by `ConfigDoc::from_parts`. Parse errors name the path `<inline>`.
    Inline,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("parse {path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("environment: {0}")]
    Env(#[from] EnvError),
    #[error("section [{0}] is missing")]
    MissingSection(String),
    #[error("[{path}]: {source}")]
    Section {
        path: String,
        #[source]
        source: toml::de::Error,
    },
    /// The section holds an environment override, and those values may be secrets.
    #[error("[{path}]: invalid, set from the environment, value hidden")]
    SectionFromEnv { path: String },
    #[error("[{path}] {key}: {detail}")]
    Invalid {
        path: String,
        key: &'static str,
        detail: String,
    },
}

#[derive(Debug, PartialEq, Eq)]
enum Location<'a> {
    Explicit(&'a Path),
    Default(&'a Path),
}

impl ConfigDoc {
    /// `--config`, else `OPEN_SHEN_CONFIG`, else `./open-shen.toml`.
    ///
    /// Only the last may be absent.
    pub fn load(explicit: Option<&Path>) -> Result<Self, ConfigError> {
        let from_env = std::env::var_os(CONFIG_PATH_VAR).map(PathBuf::from);
        Self::read(location(explicit, from_env.as_deref()), process_env())
    }

    /// Text and variables in memory, for tests and the all-in-one's checks.
    pub fn from_parts(
        toml_text: &str,
        env: impl IntoIterator<Item = (String, String)>,
    ) -> Result<Self, ConfigError> {
        Self::parse(toml_text, Path::new("<inline>"), ConfigSource::Inline, env)
    }

    fn read(
        location: Location<'_>,
        env: impl IntoIterator<Item = (String, String)>,
    ) -> Result<Self, ConfigError> {
        let (Location::Explicit(path) | Location::Default(path)) = location;
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text, path, ConfigSource::File(path.into()), env),
            Err(error)
                if matches!(location, Location::Default(_))
                    && error.kind() == io::ErrorKind::NotFound =>
            {
                Self::parse("", path, ConfigSource::DefaultFileMissing, env)
            }
            Err(source) => Err(ConfigError::Read { path: path.into(), source }),
        }
    }

    fn parse(
        text: &str,
        path: &Path,
        source: ConfigSource,
        env: impl IntoIterator<Item = (String, String)>,
    ) -> Result<Self, ConfigError> {
        let mut root: Table = toml::from_str(text)
            .map_err(|source| ConfigError::Parse { path: path.into(), source })?;
        let overridden = apply_env(&mut root, env)?;

        Ok(Self { root, source, overridden })
    }

    pub(crate) fn source(&self) -> &ConfigSource {
        &self.source
    }

    /// The file this config came from, or the default path when that was absent; None in memory.
    pub fn file(&self) -> Option<&Path> {
        match &self.source {
            ConfigSource::File(path) => Some(path),
            ConfigSource::DefaultFileMissing => Some(Path::new(DEFAULT_PATH)),
            ConfigSource::Inline => None,
        }
    }

    /// Dotted keys set from the environment.
    ///
    /// Their values may be secrets, so never log those.
    pub(crate) fn overridden(&self) -> &[String] {
        &self.overridden
    }

    pub fn has(&self, path: &str) -> bool {
        matches!(self.lookup(path), Ok(Some(_)))
    }

    pub fn section<T: DeserializeOwned>(&self, path: &str) -> Result<T, ConfigError> {
        let value = self
            .lookup(path)?
            .ok_or_else(|| ConfigError::MissingSection(path.into()))?;
        self.deserialize(path, value.clone())
    }

    /// Absent section deserialises from an empty table, so `#[serde(default)]` fills it.
    pub fn section_or_default<T: DeserializeOwned>(&self, path: &str) -> Result<T, ConfigError> {
        let value = self
            .lookup(path)?
            .cloned()
            .unwrap_or_else(|| Value::Table(Table::new()));
        self.deserialize(path, value)
    }

    /// Through `Value` rather than text, so the error names the bad key.
    fn deserialize<T: DeserializeOwned>(&self, path: &str, value: Value) -> Result<T, ConfigError> {
        value.try_into().map_err(|source| {
            if self.overrides_any_of(path) {
                ConfigError::SectionFromEnv { path: path.into() }
            } else {
                ConfigError::Section { path: path.into(), source }
            }
        })
    }

    /// True when an override sits inside `path` or replaced a table above it.
    fn overrides_any_of(&self, path: &str) -> bool {
        let within = |outer: &str, inner: &str| {
            inner
                .strip_prefix(outer)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        };
        self.overridden
            .iter()
            .any(|key| within(path, key) || within(key, path))
    }

    /// Replaces the value at the dotted `path` and returns the old one, creating missing tables.
    pub fn set(
        &mut self,
        path: &str,
        value: impl Into<Value>,
    ) -> Result<Option<Value>, ConfigError> {
        let segments: Vec<&str> = path.split('.').collect();
        let (last, parents) = segments
            .split_last()
            .expect("split always yields a segment");
        let mut table = &mut self.root;
        for (depth, segment) in parents.iter().enumerate() {
            let child = table
                .entry(*segment)
                .or_insert_with(|| Value::Table(Table::new()));
            let Value::Table(child) = child else {
                return Err(through_value(path, &segments[..=depth]));
            };
            table = child;
        }

        Ok(table.insert((*last).to_owned(), value.into()))
    }

    /// Deletes the value at the dotted `path`, if any, and returns it.
    pub fn remove(&mut self, path: &str) -> Result<Option<Value>, ConfigError> {
        let segments: Vec<&str> = path.split('.').collect();
        let (last, parents) = segments
            .split_last()
            .expect("split always yields a segment");
        let mut table = &mut self.root;
        for (depth, segment) in parents.iter().enumerate() {
            match table.get_mut(*segment) {
                None => return Ok(None),
                Some(Value::Table(child)) => table = child,
                Some(_) => return Err(through_value(path, &segments[..=depth])),
            }
        }

        Ok(table.remove(*last))
    }

    /// A value where a table belongs is an error, so a malformed parent can't pass as absent.
    fn lookup(&self, path: &str) -> Result<Option<&Value>, ConfigError> {
        let segments: Vec<&str> = path.split('.').collect();
        let (last, parents) = segments
            .split_last()
            .expect("split always yields a segment");
        let mut table = &self.root;
        for (depth, segment) in parents.iter().enumerate() {
            match table.get(*segment) {
                None => return Ok(None),
                Some(Value::Table(child)) => table = child,
                Some(_) => return Err(through_value(path, &segments[..=depth])),
            }
        }

        Ok(table.get(*last))
    }
}

fn through_value(path: &str, at: &[&str]) -> ConfigError {
    let at = at.join(".");
    ConfigError::Section {
        path: path.into(),
        source: toml::de::Error::custom(format!("`{at}` is a value, not a table")),
    }
}

fn location<'a>(explicit: Option<&'a Path>, from_env: Option<&'a Path>) -> Location<'a> {
    match explicit.or(from_env) {
        Some(path) => Location::Explicit(path),
        None => Location::Default(Path::new(DEFAULT_PATH)),
    }
}

/// Lossy, so a stray non-UTF-8 variable elsewhere in the environment can't stop startup.
fn process_env() -> impl Iterator<Item = (String, String)> {
    std::env::vars_os().map(|(name, value)| {
        (
            name.to_string_lossy().into_owned(),
            value.to_string_lossy().into_owned(),
        )
    })
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct DropSection {
        #[serde(default = "ten")]
        max_split_count: u32,
    }

    fn ten() -> u32 {
        10
    }

    fn no_env() -> Vec<(String, String)> {
        Vec::new()
    }

    #[test]
    fn a_missing_default_config_file_loads_as_an_empty_document() {
        let location = Location::Default(Path::new("missing/open-shen.toml"));
        let doc = ConfigDoc::read(location, no_env()).unwrap();
        assert_eq!(doc.source(), &ConfigSource::DefaultFileMissing);
        assert!(!doc.has("server"));
    }

    #[test]
    fn the_config_flag_wins_over_open_shen_config_which_wins_over_the_default() {
        let flag = Path::new("flag.toml");
        let from_env = Path::new("env.toml");
        assert_eq!(
            location(Some(flag), Some(from_env)),
            Location::Explicit(flag)
        );
        assert_eq!(location(None, Some(from_env)), Location::Explicit(from_env));

        let default = Location::Default(Path::new(DEFAULT_PATH));
        assert_eq!(location(None, None), default);
    }

    #[test]
    fn a_missing_explicit_config_file_is_a_read_error() {
        let path = Path::new("missing/open-shen.toml");
        let error = ConfigDoc::read(Location::Explicit(path), no_env())
            .err()
            .unwrap();
        assert!(
            matches!(&error, ConfigError::Read { path: named, .. } if named == path),
            "{error}"
        );
    }

    #[test]
    fn a_section_error_names_the_dotted_path_and_the_bad_key() {
        let doc = ConfigDoc::from_parts("[game.world.drop]\nmax_split_count = \"x\"\n", no_env())
            .unwrap();
        let error = doc
            .section::<DropSection>("game.world.drop")
            .unwrap_err()
            .to_string();
        assert!(error.contains("[game.world.drop]"), "{error}");
        assert!(error.contains("max_split_count"), "{error}");
    }

    #[test]
    fn a_document_built_from_parts_records_an_inline_source() {
        let doc = ConfigDoc::from_parts("", no_env()).unwrap();
        assert_eq!(doc.source(), &ConfigSource::Inline);
    }

    #[test]
    fn a_section_error_hides_a_value_set_from_the_environment() {
        let overrides = [
            ("OPEN_SHEN__GAME__WORLD__DROP__MAX_SPLIT_COUNT", "hunter2"),
            (
                "OPEN_SHEN__GAME",
                r#"{ world = { drop = { max_split_count = "hunter2" } } }"#,
            ),
        ];
        for (var, value) in overrides {
            let doc = ConfigDoc::from_parts("", [(var.to_string(), value.to_string())]).unwrap();
            assert_eq!(doc.overridden().len(), 1);

            let error = doc.section::<DropSection>("game.world.drop").unwrap_err();
            assert!(
                matches!(&error, ConfigError::SectionFromEnv { path } if path == "game.world.drop"),
                "{error}"
            );
            assert!(!error.to_string().contains("hunter2"), "{error}");
        }
    }

    #[test]
    fn an_override_in_another_section_leaves_the_error_text_alone() {
        let env = [("OPEN_SHEN__GAME__WORLD__DROPS".to_string(), "1".to_string())];
        let doc =
            ConfigDoc::from_parts("[game.world.drop]\nmax_split_count = \"x\"\n", env).unwrap();
        let error = doc.section::<DropSection>("game.world.drop").unwrap_err();
        assert!(matches!(error, ConfigError::Section { .. }), "{error}");
    }

    #[test]
    fn section_or_default_deserialises_an_absent_section_from_defaults() {
        let doc = ConfigDoc::from_parts("[game]\n", no_env()).unwrap();
        let drop: DropSection = doc.section_or_default("game.world.drop").unwrap();
        assert_eq!(drop.max_split_count, 10);

        let error = doc.section::<DropSection>("game.world.drop").unwrap_err();
        assert!(
            matches!(&error, ConfigError::MissingSection(path) if path == "game.world.drop"),
            "{error}"
        );
    }

    #[test]
    fn an_unknown_key_in_a_deny_unknown_fields_section_is_rejected() {
        let doc = ConfigDoc::from_parts("[game.world.drop]\nmax_splits = 3\n", no_env()).unwrap();
        let error = doc
            .section::<DropSection>("game.world.drop")
            .unwrap_err()
            .to_string();
        assert!(error.contains("unknown field `max_splits`"), "{error}");
    }

    #[test]
    fn set_replaces_a_value_and_creates_missing_tables() {
        let mut doc =
            ConfigDoc::from_parts("[game.tunnel]\nlisten = \"tcp:0.0.0.0:1\"\n", no_env()).unwrap();
        let old = doc.set("game.tunnel.listen", "mem").unwrap();
        assert_eq!(old, Some(Value::from("tcp:0.0.0.0:1")));
        assert_eq!(
            doc.set("dbgate.database.url", "sqlite::memory:").unwrap(),
            None
        );
        assert!(doc.has("dbgate.database.url"));

        let tunnel: Table = doc.section("game.tunnel").unwrap();
        assert_eq!(tunnel.get("listen"), Some(&Value::from("mem")));
    }

    #[test]
    fn set_through_a_value_is_a_section_error() {
        let mut doc = ConfigDoc::from_parts("[game]\ntunnel = 5\n", no_env()).unwrap();
        let error = doc.set("game.tunnel.listen", "mem").unwrap_err();
        assert!(
            matches!(&error, ConfigError::Section { path, .. } if path == "game.tunnel.listen"),
            "{error}"
        );
    }

    #[test]
    fn remove_deletes_a_value_and_ignores_a_missing_one() {
        let text = "[game.tunnel]\nlisten = \"mem\"\nadvertise = \"tcp:game:1\"\n";
        let mut doc = ConfigDoc::from_parts(text, no_env()).unwrap();
        let old = doc.remove("game.tunnel.advertise").unwrap();
        assert_eq!(old, Some(Value::from("tcp:game:1")));
        assert!(!doc.has("game.tunnel.advertise") && doc.has("game.tunnel.listen"));
        assert_eq!(doc.remove("game.tunnel.advertise").unwrap(), None);
        assert_eq!(doc.remove("broker.hub").unwrap(), None);
        assert!(!doc.has("broker"));
    }

    #[test]
    fn remove_through_a_value_is_a_section_error() {
        let mut doc = ConfigDoc::from_parts("[game]\ntunnel = 5\n", no_env()).unwrap();
        let error = doc.remove("game.tunnel.advertise").unwrap_err();
        assert!(
            matches!(&error, ConfigError::Section { path, .. } if path == "game.tunnel.advertise"),
            "{error}"
        );
    }

    #[test]
    fn a_section_path_through_a_value_is_a_section_error() {
        let doc = ConfigDoc::from_parts("[game]\nworld = 5\n", no_env()).unwrap();
        let error = doc
            .section_or_default::<DropSection>("game.world.drop")
            .unwrap_err();
        assert!(
            matches!(&error, ConfigError::Section { path, .. } if path == "game.world.drop"),
            "{error}"
        );
        assert!(error.to_string().contains("`game.world`"), "{error}");
        assert!(!doc.has("game.world.drop"));
    }
}
