use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use open_shen_bootstrap::{ConfigDoc, ConfigError, CryptoConfig, HttpConfig, PluginsConfig};
use open_shen_crypto::RsaKeys;
use open_shen_transport::{BrokerConfig, HotfixConfig, Region, StopServerWindow, check_hotfix};
use serde::Deserialize;

use crate::version::{ClientVersion, is_major_minor};

/// `RegionSimpleInfo.type` of a region that names none.
pub(crate) const DEFAULT_KIND: &str = "DEV_PUBLIC";

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DispatchConfig {
    /// Origin the region list points the client at. Else taken from the request.
    pub public_url: Option<String>,
    /// `GET /query_cur_region` answers per client address (IPv6 per /64) a minute. 0 is no limit.
    #[serde(default = "defaults::cur_region_limit_per_minute")]
    pub cur_region_limit_per_minute: u32,
    /// `/query_cur_region` answers sealing at once across all clients. Past it a 503. 0 is no cap.
    #[serde(default = "defaults::cur_region_max_in_flight")]
    pub cur_region_max_in_flight: u32,
    /// Sent verbatim, never re-serialised: the client is reported to care about key order.
    #[serde(default = "defaults::client_custom_config")]
    pub client_custom_config: String,
    pub http: HttpConfig,
    /// From `[crypto]`, set by `load_config`.
    #[serde(skip)]
    pub keys_dir: PathBuf,
    pub regions: BTreeMap<String, RegionConfig>,
    #[serde(default)]
    pub hotfix: Vec<HotfixConfig>,
    /// `[broker] heartbeat_interval_ms`, the node presence period, set by `load_config`.
    #[serde(skip)]
    pub heartbeat_interval: Duration,
    /// `[plugins]`, set by `load_config`.
    #[serde(skip)]
    pub plugins: PluginsConfig,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionConfig {
    pub title: String,
    /// `RegionSimpleInfo.type`.
    #[serde(default = "defaults::kind")]
    pub kind: String,
    pub dispatch_url: Option<String>,
    /// `major.minor`, compared with the client's `version` parameter.
    pub accept_versions: Vec<String>,
    #[serde(default)]
    pub force_update_url: String,
    #[serde(default = "defaults::region_custom_config")]
    pub region_custom_config: String,
    /// A runtime `maintenance/<region>` setting replaces it.
    pub stop_server: Option<StopServerWindow>,
}

/// Reads `[dispatch]`, `[crypto]` and `[broker]`.
///
/// The keys are loaded, so a bad one fails startup.
pub fn load_config(doc: &ConfigDoc) -> Result<DispatchConfig, ConfigError> {
    let mut config: DispatchConfig = doc.section("dispatch")?;
    // The infra compose sets it empty without a domain; empty would make every URL relative.
    config.public_url = config.public_url.filter(|url| !url.is_empty());
    let crypto: CryptoConfig = doc.section_or_default("crypto")?;
    config.keys_dir = crypto.keys_dir;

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
    validate(&config).map_err(|(path, key, detail)| ConfigError::Invalid { path, key, detail })?;

    Ok(config)
}

type Invalid = (String, &'static str, String);

fn validate(config: &DispatchConfig) -> Result<(), Invalid> {
    let top = |key, detail| ("dispatch".to_owned(), key, detail);
    check_json(&config.client_custom_config)
        .map_err(|detail| top("client_custom_config", detail))?;

    for (name, region) in &config.regions {
        validate_region(name, region)
            .map_err(|(key, detail)| (format!("dispatch.regions.{name}"), key, detail))?;
    }

    for entry in &config.hotfix {
        if ClientVersion::parse(&entry.version).is_none() {
            return Err(top(
                "hotfix",
                format!("`{}` is not a client version", entry.version),
            ));
        }
    }

    check_hotfix(&config.hotfix).map_err(|detail| top("hotfix", detail))?;

    RsaKeys::load(&config.keys_dir)
        .map(drop)
        .map_err(|error| ("crypto".to_owned(), "keys_dir", error.to_string()))
}

fn validate_region(name: &str, region: &RegionConfig) -> Result<(), (&'static str, String)> {
    Region::new(name).map_err(|error| ("regions", format!("`{name}`: {error}")))?;

    if let Some(bad) = region
        .accept_versions
        .iter()
        .find(|version| !is_major_minor(version))
    {
        return Err(("accept_versions", format!("`{bad}` is not major.minor")));
    }

    check_json(&region.region_custom_config).map_err(|detail| ("region_custom_config", detail))?;

    match &region.stop_server {
        Some(window) if window.begin_unix_secs >= window.end_unix_secs => {
            Err(("stop_server", "`begin` must be before `end`".into()))
        }
        _ => Ok(()),
    }
}

fn check_json(text: &str) -> Result<(), String> {
    serde_json::from_str::<serde::de::IgnoredAny>(text)
        .map(drop)
        .map_err(|error| format!("not JSON: {error}"))
}

mod defaults {
    pub(super) fn cur_region_limit_per_minute() -> u32 {
        120
    }

    /// Sealing is two RSA private key operations.
    ///
    /// 64 queued is well under a second of work.
    pub(super) fn cur_region_max_in_flight() -> u32 {
        64
    }

    pub(super) fn kind() -> String {
        super::DEFAULT_KIND.into()
    }

    // The cur-region copy of the custom config keeps fewer cover switches than the region's.
    pub(super) fn client_custom_config() -> String {
        r#"{"sdkenv":"2","checkdevice":"false","loadPatch":"false","showexception":"false","regionConfig":"pm|fk|add","downloadMode":"0","codeSwitch":[4334],"coverSwitch":[40]}"#.into()
    }

    pub(super) fn region_custom_config() -> String {
        r#"{"sdkenv":"2","checkdevice":"false","loadPatch":"false","showexception":"false","regionConfig":"pm","downloadMode":"0","codeSwitch":[4334],"coverSwitch":[40,41,42]}"#.into()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn keys_section() -> String {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/keys");
        format!(
            "[crypto]\nkeys_dir = {:?}\n{BROKER}",
            dir.display().to_string()
        )
    }

    const BROKER: &str = "[broker]\nkind = \"in_process\"\n";

    fn load(regions: &str, extra: &str) -> Result<DispatchConfig, ConfigError> {
        let text = format!(
            "[dispatch]\n{extra}\n[dispatch.http]\nlisten = \"127.0.0.1:8081\"\n{regions}\n{}",
            keys_section()
        );
        load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap())
    }

    const DEV: &str =
        "[dispatch.regions.dev]\ntitle = \"Open Shen\"\naccept_versions = [\"7.2\"]\n";

    fn rejected_key(result: Result<DispatchConfig, ConfigError>) -> &'static str {
        match result {
            Err(ConfigError::Invalid { key, .. }) => key,
            Err(other) => panic!("expected an invalid key, got {other}"),
            Ok(_) => panic!("expected an invalid key, the config loaded"),
        }
    }

    #[test]
    fn a_minimal_region_loads_with_its_defaults() {
        let config = load(DEV, "").unwrap();
        let dev = &config.regions["dev"];
        assert_eq!(dev.kind, "DEV_PUBLIC");
        assert!(dev.stop_server.is_none() && dev.dispatch_url.is_none());
        assert!(config.http.trusted_proxies.is_empty());
        assert_eq!(config.cur_region_limit_per_minute, 120);
        let off = load(DEV, "cur_region_limit_per_minute = 0").unwrap();
        assert_eq!(off.cur_region_limit_per_minute, 0);
        assert_eq!(config.cur_region_max_in_flight, 64);
        assert!(config.keys_dir.ends_with("tests/fixtures/keys"));
    }

    #[test]
    fn an_empty_public_url_is_unset() {
        let config = load(DEV, "public_url = \"\"").unwrap();
        assert_eq!(config.public_url, None);
    }

    #[test]
    fn the_http_section_takes_the_proxy_keys_sdk_takes() {
        let keys = "trusted_proxies = [\"10.0.0.0/8\"]\ntrusted_proxy_count = 2\n\
                    trust_cf_connecting_ip = true";
        let http = "[dispatch.http]\nlisten = \"127.0.0.1:8081\"\n";
        let text = format!("[dispatch]\n{http}{keys}\n{DEV}{}", keys_section());
        let config = load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap()).unwrap();
        assert_eq!(config.http.trusted_proxies.len(), 1);
        assert_eq!(config.http.trusted_proxy_count.get(), 2);
        assert!(config.http.trust_cf_connecting_ip);
        let retired = load(DEV, "trust_forwarded = true");
        assert!(matches!(retired, Err(ConfigError::Section { .. })));
    }

    #[test]
    fn load_config_rejects_a_region_named_global() {
        let global = DEV.replace("regions.dev", "regions.global");
        assert_eq!(rejected_key(load(&global, "")), "regions");
        let upper = DEV.replace("regions.dev", "regions.Dev");
        assert_eq!(rejected_key(load(&upper, "")), "regions");
    }

    #[test]
    fn load_config_rejects_an_accept_version_without_minor() {
        let major = DEV.replace("[\"7.2\"]", "[\"7\"]");
        assert_eq!(rejected_key(load(&major, "")), "accept_versions");
        let full = DEV.replace("[\"7.2\"]", "[\"7.2.0\"]");
        assert_eq!(rejected_key(load(&full, "")), "accept_versions");
    }

    #[test]
    fn load_config_rejects_custom_config_that_is_not_json() {
        let client = load(DEV, "client_custom_config = '{\"sdkenv\":'");
        assert_eq!(rejected_key(client), "client_custom_config");
        let region = format!("{DEV}region_custom_config = 'sdkenv=2'\n");
        assert_eq!(rejected_key(load(&region, "")), "region_custom_config");
    }

    #[test]
    fn load_config_rejects_an_inverted_stop_window_and_bad_hotfix_versions() {
        let window = format!("{DEV}[dispatch.regions.dev.stop_server]\nbegin = 20\nend = 20\n");
        assert_eq!(rejected_key(load(&window, "")), "stop_server");
        let ok = format!("{DEV}[dispatch.regions.dev.stop_server]\nbegin = 10\nend = 20\n");
        assert!(load(&ok, "").is_ok());
        let entry = |version: &str| format!("[[dispatch.hotfix]]\nversion = \"{version}\"\n");
        let bad = format!("{DEV}{}", entry("7.2.0"));
        assert_eq!(rejected_key(load(&bad, "")), "hotfix");
        let twice = format!("{DEV}{}{}", entry("OSRELWin7.2.0"), entry("OSRELWin7.2.0"));
        assert_eq!(rejected_key(load(&twice, "")), "hotfix");
        let once = format!("{DEV}{}", entry("OSRELWin7.2.0"));
        assert_eq!(load(&once, "").unwrap().hotfix.len(), 1);
    }

    #[test]
    fn load_config_rejects_a_keys_dir_without_keys() {
        let text = format!(
            "[dispatch]\n[dispatch.http]\nlisten = \"127.0.0.1:8081\"\n{DEV}\
             [crypto]\nkeys_dir = \"does/not/exist\"\n{BROKER}"
        );
        let result = load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap());
        assert_eq!(rejected_key(result), "keys_dir");
    }

    #[test]
    fn the_heartbeat_interval_comes_from_the_broker_section_and_must_be_above_zero() {
        assert_eq!(
            load(DEV, "").unwrap().heartbeat_interval,
            Duration::from_secs(5)
        );
        let with = |broker: &str| {
            let keys = keys_section().replace(BROKER, broker);
            let text =
                format!("[dispatch]\n[dispatch.http]\nlisten = \"127.0.0.1:8081\"\n{DEV}{keys}");
            load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap())
        };
        let slow = with("[broker]\nkind = \"in_process\"\nheartbeat_interval_ms = 750\n");
        assert_eq!(slow.unwrap().heartbeat_interval, Duration::from_millis(750));
        let zero = with("[broker]\nkind = \"in_process\"\nheartbeat_interval_ms = 0\n");
        assert_eq!(rejected_key(zero), "heartbeat_interval_ms");
        assert!(matches!(with(""), Err(ConfigError::MissingSection(_))));
    }

    #[test]
    fn default_custom_configs_carry_the_agreed_code_and_cover_switches() {
        assert_eq!(
            defaults::client_custom_config(),
            r#"{"sdkenv":"2","checkdevice":"false","loadPatch":"false","showexception":"false","regionConfig":"pm|fk|add","downloadMode":"0","codeSwitch":[4334],"coverSwitch":[40]}"#
        );
        assert_eq!(
            defaults::region_custom_config(),
            r#"{"sdkenv":"2","checkdevice":"false","loadPatch":"false","showexception":"false","regionConfig":"pm","downloadMode":"0","codeSwitch":[4334],"coverSwitch":[40,41,42]}"#
        );
    }
}
