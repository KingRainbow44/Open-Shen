use std::fmt;

use open_shen_transport::ServiceKind;
use open_shen_transport::admin::ADMIN_SENDER;
use open_shen_types::{PermissionError, PermissionNode, PermissionSet};
use serde::Deserialize;
use toml::Table;

pub const MANIFEST_FILE: &str = "plugin.toml";
pub const COMPONENT_FILE: &str = "plugin.wasm";

/// Keys only the operator's `[plugins.<id>.sandbox]` may set.
const SANDBOX_KEYS: [&str; 4] = ["sandbox", "filesystem", "network", "env"];
/// `[plugins]`'s own keys, which a `[plugins.<id>]` table can't share, and the operator's sender.
const RESERVED_IDS: [&str; 4] = ["dir", "enabled", "cache_dir", ADMIN_SENDER];

/// A permission word, so it slots into nodes like `message.send.<id>`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PluginId(Box<str>);

impl PluginId {
    pub const MAX_LEN: usize = 32;

    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let mut chars = text.chars();
        let is_word = chars.next().is_some_and(|first| first.is_ascii_lowercase())
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if !is_word || text.len() > Self::MAX_LEN {
            return Err(ManifestError::BadId(text.to_owned()));
        }
        if RESERVED_IDS.contains(&text) {
            return Err(ManifestError::ReservedId(text.to_owned()));
        }

        Ok(Self(text.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PluginId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// `major.minor` of the `open-shen:plugin` WIT package.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApiVersion {
    pub major: u32,
    pub minor: u32,
}

impl ApiVersion {
    /// Pinned to the package line of the SDK's `wit/plugin.wit` by a test.
    pub const HOST: Self = Self { major: 0, minor: 1 };

    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let bad = || ManifestError::BadApi(text.to_owned());
        let (major, minor) = text.split_once('.').ok_or_else(bad)?;

        Ok(Self {
            major: number(major).ok_or_else(bad)?,
            minor: number(minor).ok_or_else(bad)?,
        })
    }

    /// `0.x` needs the exact minor.
    ///
    /// From `1.0`, the same major and a minor at or below the host's.
    pub fn runs_on(self, host: Self) -> bool {
        if self.major == 0 || host.major == 0 {
            return self == host;
        }

        self.major == host.major && self.minor <= host.minor
    }
}

impl fmt::Display for ApiVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}", self.major, self.minor)
    }
}

/// Where a plugin's game events run: one instance per world, or per worker thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceMode {
    #[default]
    World,
    Thread,
}

/// `plugin.toml`.
#[derive(Clone, Debug)]
pub struct Manifest {
    pub id: PluginId,
    pub name: String,
    /// Semver.
    pub version: String,
    pub api: ApiVersion,
    pub services: Vec<ServiceKind>,
    pub instances: InstanceMode,
    pub description: String,
    /// Informational only, the host never reads it.
    pub license: String,
    pub requires: PermissionSet,
    pub optional: PermissionSet,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    id: String,
    #[serde(default)]
    name: String,
    version: String,
    api: String,
    services: Vec<String>,
    #[serde(default)]
    instances: InstanceMode,
    #[serde(default)]
    description: String,
    #[serde(default)]
    license: String,
    #[serde(default)]
    requires: Vec<String>,
    #[serde(default)]
    optional: Vec<String>,
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let table: Table = toml::from_str(text)?;
        if let Some(key) = SANDBOX_KEYS
            .into_iter()
            .find(|key| table.contains_key(*key))
        {
            return Err(ManifestError::SandboxRequested(key.to_owned()));
        }

        let raw: RawManifest = toml::Value::Table(table).try_into()?;
        if !is_semver(&raw.version) {
            return Err(ManifestError::BadVersion(raw.version));
        }

        let services = raw
            .services
            .iter()
            .map(|label| {
                ServiceKind::from_label(label)
                    .ok_or_else(|| ManifestError::UnknownService(label.clone()))
            })
            .collect::<Result<_, _>>()?;

        Ok(Self {
            id: PluginId::parse(&raw.id)?,
            name: raw.name,
            version: raw.version,
            api: ApiVersion::parse(&raw.api)?,
            services,
            instances: raw.instances,
            description: raw.description,
            license: raw.license,
            requires: asked(&raw.requires)?,
            optional: asked(&raw.optional)?,
        })
    }

    pub fn runs_in(&self, kind: ServiceKind) -> bool {
        self.services.contains(&kind)
    }
}

/// A manifest's `requires` or `optional`: plain or wildcard nodes, never a negation.
fn asked(nodes: &[String]) -> Result<PermissionSet, ManifestError> {
    let mut set = PermissionSet::empty();
    for text in nodes {
        let node = PermissionNode::parse(text)?;
        if node.is_negated() {
            return Err(ManifestError::NegatedNode(text.clone()));
        }
        set.insert(node)?;
    }

    Ok(set)
}

/// `MAJOR.MINOR.PATCH`, an optional `-pre` and an optional `+build`.
fn is_semver(text: &str) -> bool {
    let (rest, build) = split_suffix(text, '+');
    let (core, pre) = split_suffix(rest, '-');
    let numbers: Vec<&str> = core.split('.').collect();

    numbers.len() == 3
        && numbers.iter().all(|part| is_semver_number(part))
        && pre.is_none_or(is_identifiers)
        && build.is_none_or(is_identifiers)
}

fn split_suffix(text: &str, separator: char) -> (&str, Option<&str>) {
    match text.split_once(separator) {
        Some((head, tail)) => (head, Some(tail)),
        None => (text, None),
    }
}

fn is_semver_number(part: &str) -> bool {
    number(part).is_some() && (part == "0" || !part.starts_with('0'))
}

fn is_identifiers(text: &str) -> bool {
    text.split('.').all(|identifier| {
        !identifier.is_empty()
            && identifier
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

/// Digits only: `str::parse` would also take a leading `+`.
fn number(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    text.parse().ok()
}

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("{0}")]
    Toml(#[from] toml::de::Error),
    #[error("the manifest asks for `{0}` access, which only the operator gives")]
    SandboxRequested(String),
    #[error("plugin id {0:?} is not a lowercase word of at most 32 bytes")]
    BadId(String),
    #[error("plugin id {0:?} is reserved, by `[plugins]` itself or for the operator")]
    ReservedId(String),
    #[error("version {0:?} is not semver")]
    BadVersion(String),
    #[error("api {0:?} is not `major.minor`")]
    BadApi(String),
    #[error("unknown service {0:?}")]
    UnknownService(String),
    #[error("capability {0:?} is negated; a manifest only asks")]
    NegatedNode(String),
    #[error("capability: {0}")]
    Node(#[from] PermissionError),
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREETER: &str = r#"
        id = "greeter"
        name = "Greeter"
        version = "1.2.0-beta.1+build.5"
        api = "0.1"
        services = ["game", "gate"]
        instances = "thread"
        requires = ["event.game.player.logged_in"]
        optional = ["command.register"]
    "#;

    #[test]
    fn a_manifest_reads_every_field() {
        let manifest = Manifest::parse(GREETER).unwrap();
        assert_eq!(manifest.id.as_str(), "greeter");
        assert_eq!(manifest.version, "1.2.0-beta.1+build.5");
        assert_eq!(manifest.api, ApiVersion { major: 0, minor: 1 });
        assert_eq!(manifest.services, [ServiceKind::Game, ServiceKind::Gate]);
        assert_eq!(manifest.instances, InstanceMode::Thread);
        assert_eq!(
            manifest.requires.to_db_string(),
            "event.game.player.logged_in"
        );
        assert_eq!(manifest.optional.to_db_string(), "command.register");
    }

    #[test]
    fn instances_default_to_one_per_world() {
        let text = GREETER.replace("instances = \"thread\"", "");
        assert_eq!(
            Manifest::parse(&text).unwrap().instances,
            InstanceMode::World
        );
    }

    #[test]
    fn plugin_ids_are_permission_words() {
        for good in ["a", "login_guard", "k9", &"p".repeat(32)] {
            assert!(PluginId::parse(good).is_ok(), "{good}");
        }
        for bad in ["", "Greeter", "9lives", "_x", "a.b", "a-b", &"p".repeat(33)] {
            assert!(
                matches!(PluginId::parse(bad), Err(ManifestError::BadId(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn the_keys_of_plugins_are_no_plugin_ids() {
        for reserved in RESERVED_IDS {
            assert!(
                matches!(PluginId::parse(reserved), Err(ManifestError::ReservedId(_))),
                "{reserved}"
            );
        }
    }

    #[test]
    fn no_plugin_may_take_the_operators_sender_id() {
        let taken = PluginId::parse(ADMIN_SENDER);

        assert!(matches!(taken, Err(ManifestError::ReservedId(_))));
    }

    #[test]
    fn a_version_that_is_not_semver_is_refused() {
        for bad in ["1.2", "1.2.x", "01.2.3", "1.2.3-", "1.2.3+"] {
            let text = GREETER.replace("1.2.0-beta.1+build.5", bad);
            assert!(
                matches!(Manifest::parse(&text), Err(ManifestError::BadVersion(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn an_unknown_service_is_refused() {
        let text = GREETER.replace("\"gate\"", "\"lobby\"");
        assert!(matches!(
            Manifest::parse(&text),
            Err(ManifestError::UnknownService(name)) if name == "lobby"
        ));
    }

    #[test]
    fn a_negated_or_malformed_capability_is_refused() {
        let negated = GREETER.replace("\"command.register\"", "\"-command.register\"");
        assert!(matches!(
            Manifest::parse(&negated),
            Err(ManifestError::NegatedNode(_))
        ));

        let malformed = GREETER.replace("\"command.register\"", "\"Command\"");
        assert!(matches!(
            Manifest::parse(&malformed),
            Err(ManifestError::Node(_))
        ));
    }

    #[test]
    fn a_manifest_naming_sandbox_access_refuses_to_load() {
        for key in SANDBOX_KEYS {
            let text = format!("{key} = []\n{GREETER}");
            assert!(
                matches!(Manifest::parse(&text), Err(ManifestError::SandboxRequested(found)) if found == key),
                "{key}"
            );
        }
    }

    #[test]
    fn a_0_x_api_runs_only_on_the_same_minor() {
        let host = ApiVersion { major: 0, minor: 2 };
        assert!(ApiVersion::parse("0.2").unwrap().runs_on(host));
        assert!(!ApiVersion::parse("0.1").unwrap().runs_on(host));
        assert!(!ApiVersion::parse("0.3").unwrap().runs_on(host));
    }

    #[test]
    fn from_1_0_an_api_runs_on_its_major_at_or_above_its_minor() {
        let host = ApiVersion { major: 1, minor: 3 };
        assert!(ApiVersion::parse("1.0").unwrap().runs_on(host));
        assert!(ApiVersion::parse("1.3").unwrap().runs_on(host));
        assert!(!ApiVersion::parse("1.4").unwrap().runs_on(host));
        assert!(!ApiVersion::parse("2.0").unwrap().runs_on(host));
        assert!(!ApiVersion::parse("0.3").unwrap().runs_on(host));
    }

    #[test]
    fn an_api_that_is_not_major_minor_is_refused() {
        for bad in ["1", "0.1.0", "a.b", ""] {
            assert!(
                matches!(ApiVersion::parse(bad), Err(ManifestError::BadApi(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn the_host_api_matches_the_wit_package_version() {
        let wit = include_str!("../../../../src/open-shen-plugin-sdk/wit/plugin.wit");
        let host = ApiVersion::HOST;
        let package = format!("package open-shen:plugin@{}.{}.", host.major, host.minor);
        assert!(wit.contains(&package), "{package}");
    }
}
