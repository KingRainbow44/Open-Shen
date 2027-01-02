use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use open_shen_bootstrap::{ConfigDoc, ConfigError, CryptoConfig, HttpConfig, PluginsConfig};
use open_shen_crypto::PasswordKey;
use open_shen_data::DatabaseConfig;
use open_shen_transport::{BrokerConfig, Region};
use open_shen_types::PermissionSet;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::warn;
use zeroize::Zeroizing;

use crate::api::config::{self as frontend, FrontendConfig};
use crate::http::announce::{Announcements, AnnouncementsConfig};
use crate::http::gate::GateEndpoint;
use crate::http::geoip::{GeoIpConfig, is_country_code};
use crate::http::patch::http_origin;
use crate::http::stubs::{StubSet, client_registration};

const PASSWORD_KEY_FILES: [&str; 2] = ["password.pem", "password.der"];

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SdkConfig {
    /// Every region whose node lists this sdk. The sdk serves every region's players either way.
    #[serde(default)]
    pub regions: Vec<String>,
    #[serde(default)]
    pub auto_create: bool,
    /// Lets the CN Android client, whose password we cannot decrypt, sign in by name alone.
    #[serde(default)]
    pub cn_android_passwordless: bool,
    #[serde(default)]
    pub registration: Registration,
    #[serde(default)]
    pub password_transport: PasswordTransport,
    /// Copied into each new account. Existing accounts keep the set they were created with.
    #[serde(default)]
    pub default_permissions: Vec<String>,
    #[serde(default = "defaults::session_ttl")]
    pub session_token_ttl_secs: u64,
    #[serde(default = "defaults::combo_ttl")]
    pub combo_token_ttl_secs: u64,
    #[serde(default = "defaults::authkey_ttl")]
    pub authkey_ttl_secs: u64,
    /// How long an `open-shen-cli login` signs account calls for.
    #[serde(default = "defaults::operator_ttl")]
    pub operator_token_ttl_secs: u64,
    #[serde(default = "defaults::delete_grace")]
    pub delete_grace_secs: u64,
    #[serde(default = "defaults::login_failures_per_account")]
    pub login_failures_per_account: u32,
    #[serde(default = "defaults::login_failures_per_address")]
    pub login_failures_per_address: u32,
    /// Each shared limits bucket's cap in JetStream; past it, writes fail and sdks count alone.
    #[serde(default = "defaults::limits_max_bytes")]
    pub limits_max_bytes: u64,
    /// 0 keeps audit rows forever.
    #[serde(default = "defaults::audit_keep_days")]
    pub audit_keep_days: u32,
    /// How far back the wish history lists. 0 lists every record.
    #[serde(default = "defaults::gacha_history_days")]
    pub gacha_history_days: u32,
    /// Per pool (`token.verify`, the rest). More wait in the subscription buffer, which drops some.
    #[serde(default = "defaults::max_requests_in_flight")]
    pub max_requests_in_flight: u32,
    /// Required when `registration = "open"`.
    pub turnstile: Option<TurnstileConfig>,
    /// The last fallback for every country a response names.
    #[serde(default = "defaults::country")]
    pub country: String,
    #[serde(default)]
    pub geoip: GeoIpConfig,
    /// Stub body overrides and announcement files. Unset serves the compiled-in bodies only.
    pub static_dir: Option<PathBuf>,
    #[serde(default)]
    pub announcements: AnnouncementsConfig,
    /// A pack directory or a `.zip` of one. Unset, no price tiers and the wish pages show ids.
    pub pack_path: Option<PathBuf>,
    /// What `getGateAddress` lists for a region missing from `gate_addresses`. Unset, a 404.
    pub gate_address: Option<GateEndpoint>,
    /// Keyed by the `region` query of `getGateAddress`, matched trimmed and ignoring case.
    #[serde(default)]
    pub gate_addresses: BTreeMap<String, GateEndpoint>,
    /// The origin `/server.json` names for this sdk. Unset or empty, the request's own.
    pub public_url: Option<String>,
    #[serde(default)]
    pub socials: Socials,
    /// Should the client open register and forgot password in the player's own browser?
    #[serde(default)]
    pub external_account_pages: bool,
    /// Present, the sdk serves the `/api/v1` account API.
    pub frontend: Option<FrontendConfig>,
    pub http: HttpConfig,
    pub database: DatabaseConfig,
    /// From `[crypto]`, set by `load_config`.
    #[serde(skip)]
    pub keys_dir: PathBuf,
    /// `[broker] heartbeat_interval_ms`, the node presence period, set by `load_config`.
    #[serde(skip)]
    pub heartbeat_interval: Duration,
    /// `[dispatch] public_url`, set by `load_config`, for `/server.json`.
    #[serde(skip)]
    pub dispatch_url: Option<String>,
    /// `[plugins]`, set by `load_config`.
    #[serde(skip)]
    pub plugins: PluginsConfig,
}

/// The one `[dispatch]` key the sdk reads; the rest is dispatch's to check.
#[derive(Default, Deserialize)]
struct DispatchUrl {
    public_url: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnstileConfig {
    pub site_key: String,
    /// The secret is the file's text minus one trailing `\n`, then one `\r`. Never inline.
    pub secret_file: PathBuf,
}

/// The community links `/server.json` serves as `socials`. Unset or empty, a link is left out.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Socials {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub youtube: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub twitter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discord: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reddit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub messenger: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub whatsapp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
}

impl Socials {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn links_mut(&mut self) -> [(&'static str, &mut Option<String>); 7] {
        [
            ("youtube", &mut self.youtube),
            ("twitter", &mut self.twitter),
            ("discord", &mut self.discord),
            ("reddit", &mut self.reddit),
            ("messenger", &mut self.messenger),
            ("whatsapp", &mut self.whatsapp),
            ("homepage", &mut self.homepage),
        ]
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Registration {
    #[default]
    Closed,
    Open,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PasswordTransport {
    #[default]
    Rsa,
    RsaOrPlain,
}

impl TurnstileConfig {
    /// The error text names the file, never its contents.
    pub fn secret(&self) -> Result<Zeroizing<String>, String> {
        let path = self.secret_file.display();
        let text = std::fs::read_to_string(&self.secret_file)
            .map(Zeroizing::new)
            .map_err(|error| format!("cannot read secret_file {path}: {error}"))?;

        let secret = text.strip_suffix('\n').unwrap_or(&text);
        let secret = secret.strip_suffix('\r').unwrap_or(secret);
        if secret.is_empty() {
            return Err(format!("secret_file {path} is empty"));
        }

        Ok(Zeroizing::new(secret.to_owned()))
    }
}

impl SdkConfig {
    pub fn default_permission_set(&self) -> Result<PermissionSet, String> {
        PermissionSet::parse(&self.default_permissions.join(",")).map_err(|error| error.to_string())
    }
}

/// Reads `[sdk]`, `[crypto]`, `[broker]` and `[dispatch] public_url`.
///
/// The password key is loaded so a bad one fails here.
pub fn load_config(doc: &ConfigDoc) -> Result<SdkConfig, ConfigError> {
    let mut config: SdkConfig = doc.section("sdk")?;
    let crypto: CryptoConfig = doc.section_or_default("crypto")?;
    config.keys_dir = crypto.keys_dir;
    let dispatch: DispatchUrl = doc.section_or_default("dispatch")?;
    config.public_url = origin_url("sdk", config.public_url)?;
    config.dispatch_url = origin_url("dispatch", dispatch.public_url)?;
    check_socials(&mut config.socials)?;
    let broker: BrokerConfig = doc.section("broker")?;
    if broker.heartbeat_interval_ms == 0 {
        return Err(ConfigError::Invalid {
            path: "broker".into(),
            key: "heartbeat_interval_ms",
            detail: "must be above 0".into(),
        });
    }

    config.heartbeat_interval = Duration::from_millis(broker.heartbeat_interval_ms);
    config.plugins = doc.section_or_default("plugins")?;
    if let Some(frontend) = config.frontend.as_mut() {
        frontend::validate(frontend).map_err(|(key, detail)| ConfigError::Invalid {
            path: "sdk".into(),
            key,
            detail,
        })?;
        if config.auto_create && frontend.require_email_verification {
            return Err(ConfigError::Invalid {
                path: "sdk".into(),
                key: "auto_create",
                detail: "an auto-created account has no email, so it could never log in while \
                         [sdk.frontend] require_email_verification is on"
                    .into(),
            });
        }
    }

    validate(&config).map_err(|(key, detail)| ConfigError::Invalid {
        path: "sdk".into(),
        key,
        detail,
    })?;

    let defaults = config
        .default_permission_set()
        .expect("default_permissions checked by validate");
    for warning in defaults.exact_command_warnings() {
        warn!("[sdk] default_permissions: {warning}");
    }

    Ok(config)
}

/// A `public_url` as the origin `/server.json` serves; the compose's empty one is unset.
fn origin_url(section: &str, url: Option<String>) -> Result<Option<String>, ConfigError> {
    let Some(url) = url.filter(|url| !url.is_empty()) else {
        return Ok(None);
    };

    http_origin(&url)
        .map(Some)
        .ok_or_else(|| ConfigError::Invalid {
            path: section.into(),
            key: "public_url",
            detail: format!("`{url}` is not a bare http(s) origin"),
        })
}

/// Drops the empty links and refuses any other that is not an http(s) URL with a host.
fn check_socials(socials: &mut Socials) -> Result<(), ConfigError> {
    for (key, link) in socials.links_mut() {
        let Some(url) = link.take().filter(|url| !url.is_empty()) else {
            continue;
        };

        let parsed = reqwest::Url::parse(&url);
        let web = parsed.is_ok_and(|parsed| {
            matches!(parsed.scheme(), "http" | "https") && parsed.host().is_some()
        });
        if !web {
            return Err(ConfigError::Invalid {
                path: "sdk.socials".into(),
                key,
                detail: format!("`{url}` is not an http(s) URL"),
            });
        }

        *link = Some(url);
    }

    Ok(())
}

/// `pem` or `der` under `keys_dir`, never both.
pub fn load_password_key(keys_dir: &Path) -> Result<PasswordKey, String> {
    let found: Vec<_> = PASSWORD_KEY_FILES
        .iter()
        .map(|name| keys_dir.join(name))
        .filter(|path| path.exists())
        .collect();
    match found.as_slice() {
        [path] => PasswordKey::load(path).map_err(|error| error.to_string()),
        [] => Err(format!(
            "no password.pem or password.der in {}",
            keys_dir.display()
        )),
        _ => Err(format!(
            "{} holds both password.pem and password.der",
            keys_dir.display()
        )),
    }
}

fn validate(config: &SdkConfig) -> Result<(), (&'static str, String)> {
    check_regions(&config.regions)?;

    if config.password_transport == PasswordTransport::Rsa {
        load_password_key(&config.keys_dir).map_err(|detail| ("password_transport", detail))?;
    }
    config
        .default_permission_set()
        .map_err(|detail| ("default_permissions", detail))?;

    check_nonzero(config)?;

    if !is_country_code(&config.country) {
        return Err(("country", "must be two uppercase letters".into()));
    }

    check_static_files(config)?;

    check_turnstile(config)
}

fn check_regions(regions: &[String]) -> Result<(), (&'static str, String)> {
    let mut seen = HashSet::new();
    for region in regions {
        Region::new(region).map_err(|error| ("regions", error.to_string()))?;
        if !seen.insert(region) {
            return Err(("regions", format!("`{region}` is listed twice")));
        }
    }

    Ok(())
}

fn check_nonzero(config: &SdkConfig) -> Result<(), (&'static str, String)> {
    let nonzero = [
        ("session_token_ttl_secs", config.session_token_ttl_secs),
        ("combo_token_ttl_secs", config.combo_token_ttl_secs),
        ("authkey_ttl_secs", config.authkey_ttl_secs),
        ("operator_token_ttl_secs", config.operator_token_ttl_secs),
        ("delete_grace_secs", config.delete_grace_secs),
        (
            "login_failures_per_account",
            config.login_failures_per_account.into(),
        ),
        (
            "login_failures_per_address",
            config.login_failures_per_address.into(),
        ),
        (
            "max_requests_in_flight",
            config.max_requests_in_flight.into(),
        ),
        ("limits_max_bytes", config.limits_max_bytes),
    ];
    if let Some((key, _)) = nonzero.into_iter().find(|&(_, value)| value == 0) {
        return Err((key, "must be above 0".into()));
    }

    Ok(())
}

fn check_static_files(config: &SdkConfig) -> Result<(), (&'static str, String)> {
    let static_dir = config.static_dir.as_deref();
    let registration = client_registration(config);
    StubSet::load(static_dir, registration, &Value::Array(Vec::new()))
        .map_err(|error| ("static_dir", error.to_string()))?;
    Announcements::load(&config.announcements, static_dir)
        .map_err(|error| ("announcements", error.to_string()))?;

    Ok(())
}

fn check_turnstile(config: &SdkConfig) -> Result<(), (&'static str, String)> {
    match (&config.turnstile, config.registration) {
        (None, Registration::Open) => Err((
            "turnstile",
            "registration = \"open\" needs [sdk.turnstile]".into(),
        )),
        (Some(turnstile), _) => turnstile
            .secret()
            .map(drop)
            .map_err(|detail| ("turnstile", detail)),
        (None, Registration::Closed) => Ok(()),
    }
}

mod defaults {
    pub(super) fn country() -> String {
        "US".into()
    }

    pub(super) fn session_ttl() -> u64 {
        30 * 24 * 60 * 60
    }

    pub(super) fn combo_ttl() -> u64 {
        24 * 60 * 60
    }

    pub(super) fn operator_ttl() -> u64 {
        12 * 60 * 60
    }

    pub(super) fn authkey_ttl() -> u64 {
        24 * 60 * 60
    }

    pub(super) fn delete_grace() -> u64 {
        7 * 24 * 60 * 60
    }

    pub(super) fn login_failures_per_account() -> u32 {
        5
    }

    pub(super) fn login_failures_per_address() -> u32 {
        20
    }

    pub(super) fn limits_max_bytes() -> u64 {
        64 * 1024 * 1024
    }

    pub(super) fn audit_keep_days() -> u32 {
        365
    }

    /// The six months the history page shows.
    pub(super) fn gacha_history_days() -> u32 {
        180
    }

    pub(super) fn max_requests_in_flight() -> u32 {
        32
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const BASE: &str = r#"
[sdk]
password_transport = "rsa_or_plain"
[sdk.http]
listen = "127.0.0.1:8080"
[sdk.database]
url = "sqlite::memory:"
[broker]
kind = "in_process"
"#;

    fn load(extra_sdk: &str, rest: &str) -> Result<SdkConfig, ConfigError> {
        let text = BASE.replacen("[sdk]\n", &format!("[sdk]\n{extra_sdk}\n"), 1);
        let doc = ConfigDoc::from_parts(&format!("{text}\n{rest}"), Vec::new()).unwrap();
        load_config(&doc)
    }

    fn rejected_key(result: Result<SdkConfig, ConfigError>) -> &'static str {
        match result {
            Err(ConfigError::Invalid { key, .. }) => key,
            Err(other) => panic!("expected an invalid key, got {other}"),
            Ok(_) => panic!("expected an invalid key, the config loaded"),
        }
    }

    fn fixture_keys() -> String {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/keys");
        format!("[crypto]\nkeys_dir = {:?}", dir.display().to_string())
    }

    #[test]
    fn the_defaults_load_from_the_minimal_sections() {
        let config = load("", "").unwrap();
        assert!(!config.auto_create);
        assert!(!config.cn_android_passwordless);
        assert_eq!(config.registration, Registration::Closed);
        assert_eq!(config.session_token_ttl_secs, 2_592_000);
        assert_eq!(config.combo_token_ttl_secs, 86_400);
        assert_eq!(config.operator_token_ttl_secs, 43_200);
        assert_eq!(config.delete_grace_secs, 604_800);
        assert_eq!(config.login_failures_per_account, 5);
        assert_eq!(config.login_failures_per_address, 20);
        assert_eq!(config.gacha_history_days, 180);
        assert!(config.http.trusted_proxies.is_empty());
        assert_eq!(config.http.trusted_proxy_count.get(), 1);
        assert!(!config.http.trust_cf_connecting_ip);
        assert_eq!(config.heartbeat_interval, Duration::from_secs(5));
    }

    #[test]
    fn auto_create_is_refused_while_email_verification_is_required() {
        let frontend = "[sdk.frontend]\nfrontend_url = \"https://account.example.com\"\n\
                        require_email_verification = true";
        assert!(load("", frontend).is_ok());
        assert_eq!(
            rejected_key(load("auto_create = true", frontend)),
            "auto_create"
        );
    }

    #[test]
    fn the_frontend_section_loads_its_defaults_and_checks_its_key_file() {
        let config = load("", "[sdk.frontend]").unwrap();
        let frontend = config.frontend.unwrap();
        assert!(!frontend.require_email_verification);
        assert_eq!(frontend.web_session_ttl_secs, 604_800);
        assert_eq!(frontend.password_reset_ttl_secs, 3600);
        assert!(load("", "").unwrap().frontend.is_none());

        let missing = load(
            "",
            "[sdk.frontend]\nkey_file = \"/nonexistent/frontend.keys\"",
        );
        assert_eq!(rejected_key(missing), "frontend.key_file");
    }

    #[test]
    fn the_heartbeat_interval_is_read_from_the_broker_section() {
        let text = BASE.replace(
            "kind = \"in_process\"",
            "kind = \"in_process\"\nheartbeat_interval_ms = 750",
        );
        let config = load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap()).unwrap();
        assert_eq!(config.heartbeat_interval, Duration::from_millis(750));
    }

    fn fixture_secret() -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/turnstile.secret");
        format!("{:?}", path.display().to_string())
    }

    fn turnstile(secret_file: &str) -> String {
        format!("[sdk.turnstile]\nsite_key = \"k\"\nsecret_file = {secret_file}")
    }

    #[test]
    fn a_zero_heartbeat_interval_fails_to_load() {
        let text = BASE.replace(
            "kind = \"in_process\"",
            "kind = \"in_process\"\nheartbeat_interval_ms = 0",
        );
        let doc = ConfigDoc::from_parts(&text, Vec::new()).unwrap();
        assert_eq!(rejected_key(load_config(&doc)), "heartbeat_interval_ms");
    }

    #[test]
    fn social_links_must_be_web_urls_and_empty_ones_are_unset() {
        let socials = |links: &str| load("", &format!("[sdk.socials]\n{links}"));
        let loaded = socials("discord = \"https://discord.gg/x\"\nreddit = \"\"").unwrap();
        assert_eq!(
            loaded.socials.discord.as_deref(),
            Some("https://discord.gg/x")
        );
        assert_eq!(loaded.socials.reddit, None);
        assert!(load("", "").unwrap().socials.is_empty());

        for bad in [
            "javascript:alert(1)",
            "discord.gg/x",
            "ftp://x.org",
            "https://",
        ] {
            let result = socials(&format!("homepage = {bad:?}"));
            assert_eq!(rejected_key(result), "homepage", "{bad}");
        }
        assert!(socials("mastodon = \"https://x.org\"").is_err());
    }

    #[test]
    fn max_requests_in_flight_defaults_to_32_and_refuses_0() {
        assert_eq!(load("", "").unwrap().max_requests_in_flight, 32);
        let raised = load("max_requests_in_flight = 64", "").unwrap();
        assert_eq!(raised.max_requests_in_flight, 64);
        let zero = load("max_requests_in_flight = 0", "");
        assert_eq!(rejected_key(zero), "max_requests_in_flight");
    }

    #[test]
    fn open_registration_without_turnstile_fails_to_load() {
        let result = load(r#"registration = "open""#, "");
        assert_eq!(rejected_key(result), "turnstile");
        let with = turnstile(&fixture_secret());
        assert!(load(r#"registration = "open""#, &with).is_ok());
    }

    #[test]
    fn the_turnstile_secret_is_read_from_secret_file_without_its_newline() {
        let config = load("", &turnstile(&fixture_secret())).unwrap();
        let secret = config.turnstile.unwrap().secret().unwrap();
        assert_eq!(secret.as_str(), "test-turnstile-secret");
    }

    #[test]
    fn a_missing_or_empty_turnstile_secret_file_fails_to_load() {
        let missing = turnstile(r#""does/not/exist.secret""#);
        assert_eq!(rejected_key(load("", &missing)), "turnstile");
        let empty = std::env::temp_dir().join(format!("open-shen-empty-{}", std::process::id()));
        std::fs::write(&empty, "\n").unwrap();
        let result = load(
            "",
            &turnstile(&format!("{:?}", empty.display().to_string())),
        );
        std::fs::remove_file(&empty).unwrap();
        assert_eq!(rejected_key(result), "turnstile");
    }

    #[test]
    fn an_inline_turnstile_secret_is_refused() {
        let valid = turnstile(&fixture_secret());
        let inline = format!("{valid}\nsecret = \"hunter2-secret\"");
        let error = load("", &inline).unwrap_err();
        assert!(matches!(error, ConfigError::Section { .. }));
        assert!(!error.to_string().contains("hunter2-secret"));
        let env = format!("{valid}\nsecret_env = \"PATH\"");
        assert!(matches!(load("", &env), Err(ConfigError::Section { .. })));
    }

    #[test]
    fn trusted_proxies_load_as_addresses_or_ranges_with_a_nonzero_count() {
        let http = "[sdk.http]\nlisten = \"127.0.0.1:8080\"\n";
        let text = |keys: &str| BASE.replace(http, &format!("{http}{keys}\n"));
        let doc = |keys: &str| ConfigDoc::from_parts(&text(keys), Vec::new()).unwrap();
        let keys = "trusted_proxies = [\"10.0.0.2\", \"173.245.48.0/20\"]\ntrusted_proxy_count = 2";
        let config = load_config(&doc(keys)).unwrap();
        assert_eq!(config.http.trusted_proxies.len(), 2);
        assert_eq!(config.http.trusted_proxy_count.get(), 2);
        let cloudflare = load_config(&doc("trust_cf_connecting_ip = true")).unwrap();
        assert!(cloudflare.http.trust_cf_connecting_ip);
        let zero = load_config(&doc("trusted_proxy_count = 0"));
        assert!(matches!(zero, Err(ConfigError::Section { .. })));
        let bad = load_config(&doc("trusted_proxies = [\"proxy.local\"]"));
        assert!(matches!(bad, Err(ConfigError::Section { .. })));
    }

    #[test]
    fn load_config_rejects_a_region_named_global_or_listed_twice() {
        assert_eq!(rejected_key(load(r#"regions = ["global"]"#, "")), "regions");
        assert_eq!(
            rejected_key(load(r#"regions = ["dev", "dev"]"#, "")),
            "regions"
        );
        assert_eq!(rejected_key(load(r#"regions = ["Dev"]"#, "")), "regions");
        assert_eq!(
            load(r#"regions = ["dev", "eu"]"#, "")
                .unwrap()
                .regions
                .len(),
            2
        );
    }

    #[test]
    fn zero_ttls_grace_and_limits_fail_to_load() {
        for key in [
            "session_token_ttl_secs",
            "combo_token_ttl_secs",
            "authkey_ttl_secs",
            "operator_token_ttl_secs",
            "delete_grace_secs",
            "login_failures_per_account",
            "login_failures_per_address",
        ] {
            assert_eq!(rejected_key(load(&format!("{key} = 0"), "")), key);
        }
        assert!(load("audit_keep_days = 0", "").is_ok());
    }

    #[test]
    fn a_country_that_is_not_two_uppercase_letters_fails_to_load() {
        assert_eq!(load("", "").unwrap().country, "US");
        assert_eq!(load(r#"country = "DE""#, "").unwrap().country, "DE");
        assert_eq!(rejected_key(load(r#"country = "de""#, "")), "country");
        assert_eq!(rejected_key(load(r#"country = "USA""#, "")), "country");
    }

    #[test]
    fn a_missing_static_dir_or_a_broken_announcement_fails_to_load() {
        let missing = r#"static_dir = "does/not/exist""#;
        assert_eq!(rejected_key(load(missing, "")), "static_dir");
        let entry = "[[sdk.announcements.entry]]\nid = 1\nkind = \"system\"\ntitle = \"t\"\n\
                     start = 5\nend = 5";
        assert_eq!(rejected_key(load("", entry)), "announcements");
    }

    #[test]
    fn default_permissions_load_as_written() {
        let config = load(
            r#"default_permissions = ["command.quest.*", "command.spawn.monster"]"#,
            "",
        )
        .unwrap();

        assert_eq!(
            config.default_permissions,
            ["command.quest.*", "command.spawn.monster"]
        );
    }

    #[test]
    fn a_default_permission_that_does_not_parse_fails_to_load() {
        let result = load(r#"default_permissions = ["player.*", "Bad Node"]"#, "");
        assert_eq!(rejected_key(result), "default_permissions");
        assert!(load(r#"default_permissions = ["*", "-admin.*"]"#, "").is_ok());
    }

    #[test]
    fn the_rsa_transport_needs_a_password_key_that_parses() {
        let rsa = r#"password_transport = "rsa""#;
        let text = BASE.replace(r#"password_transport = "rsa_or_plain""#, rsa);
        let doc = ConfigDoc::from_parts(&format!("{text}\n{}", fixture_keys()), Vec::new());
        assert!(load_config(&doc.unwrap()).is_ok());
        let missing = "[crypto]\nkeys_dir = \"does/not/exist\"";
        let doc = ConfigDoc::from_parts(&format!("{text}\n{missing}"), Vec::new()).unwrap();
        assert_eq!(rejected_key(load_config(&doc)), "password_transport");
    }

    #[test]
    fn public_urls_must_be_bare_origins() {
        let config = load("public_url = \"https://play.example.org/\"", "").unwrap();
        assert_eq!(
            config.public_url.as_deref(),
            Some("https://play.example.org")
        );
        assert_eq!(load("public_url = \"\"", "").unwrap().public_url, None);
        assert_eq!(
            rejected_key(load("public_url = \"https://x.org/sdk\"", "")),
            "public_url"
        );

        let dispatch = |url: &str| load("", &format!("[dispatch]\npublic_url = \"{url}\""));
        let config = dispatch("HTTPS://d.example.org").unwrap();
        assert_eq!(
            config.dispatch_url.as_deref(),
            Some("https://d.example.org")
        );
        assert_eq!(
            rejected_key(dispatch("https://d.example.org/x")),
            "public_url"
        );
    }

    #[test]
    fn external_account_pages_is_off_unless_set() {
        assert!(!load("", "").unwrap().external_account_pages);
        assert!(
            load("external_account_pages = true", "")
                .unwrap()
                .external_account_pages
        );
    }
}
