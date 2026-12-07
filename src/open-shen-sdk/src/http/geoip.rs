use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use open_shen_types::UnixMillis;
use serde::Deserialize;
use tracing::{debug, info};

const MAX_CACHED: usize = 10_000;
/// The pause when a rate-limited reply names no `x-ttl`.
const DEFAULT_PAUSE_SECS: u64 = 60;

/// `[sdk.geoip]`.
///
/// The free tier of ip-api serves HTTP only, 45 requests a minute.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeoIpConfig {
    #[serde(default = "defaults::enabled")]
    pub enabled: bool,
    #[serde(default = "defaults::endpoint")]
    pub endpoint: String,
    /// The pro tier's key, sent as `&key=`.
    ///
    /// It comes with an https endpoint.
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "defaults::timeout_ms")]
    pub timeout_ms: u64,
    /// 0 caches nothing.
    #[serde(default = "defaults::cache_secs")]
    pub cache_secs: u64,
}

impl Default for GeoIpConfig {
    fn default() -> Self {
        Self {
            enabled: defaults::enabled(),
            endpoint: defaults::endpoint(),
            api_key: String::new(),
            timeout_ms: defaults::timeout_ms(),
            cache_secs: defaults::cache_secs(),
        }
    }
}

/// The caller's country from ip-api, one lookup per login.
///
/// Never fails a request.
pub struct GeoIp {
    client: reqwest::Client,
    config: GeoIpConfig,
    /// Misses are cached too, so a blackholed endpoint costs one timeout per address.
    cache: Mutex<HashMap<IpAddr, (Option<String>, UnixMillis)>>,
    paused_until: AtomicU64,
}

impl GeoIp {
    pub fn new(client: reqwest::Client, config: GeoIpConfig) -> Self {
        Self {
            client,
            config,
            cache: Mutex::default(),
            paused_until: AtomicU64::new(0),
        }
    }

    /// Two uppercase letters, or `None` for a local address, a pause, a timeout or any failure.
    pub async fn country(&self, ip: IpAddr, now: UnixMillis) -> Option<String> {
        let ip = ip.to_canonical();
        if !self.config.enabled || is_local(ip) || now.0 < self.paused_until.load(Ordering::Relaxed)
        {
            return None;
        }

        if let Some(country) = self.cached(ip, now) {
            return country;
        }

        let country = self.look_up(ip, now).await;
        let rate_limited = now.0 < self.paused_until.load(Ordering::Relaxed);
        if country.is_some() || !rate_limited {
            self.remember(ip, country.clone(), now);
        }

        country
    }

    async fn look_up(&self, ip: IpAddr, now: UnixMillis) -> Option<String> {
        let mut url = format!(
            "{}/{ip}?fields=status,message,countryCode",
            self.config.endpoint
        );
        if !self.config.api_key.is_empty() {
            url.push_str("&key=");
            url.push_str(&self.config.api_key);
        }

        let timeout = Duration::from_millis(self.config.timeout_ms);
        let reply = match self.client.get(&url).timeout(timeout).send().await {
            Ok(reply) => reply,
            Err(error) => {
                debug!("geoip lookup failed: {}", error.without_url());
                return None;
            }
        };

        let header = |name| {
            let value = reply.headers().get(name)?.to_str().ok()?;
            value.trim().parse::<u64>().ok()
        };
        let limited = reply.status() == reqwest::StatusCode::TOO_MANY_REQUESTS;
        if limited || header("x-rl") == Some(0) {
            self.pause(now, header("x-ttl").unwrap_or(DEFAULT_PAUSE_SECS));
        }
        if limited || !reply.status().is_success() {
            debug!("geoip lookup answered HTTP {}", reply.status());
            return None;
        }

        let body = reply.bytes().await.ok()?;
        let country = read_reply(&body);
        if country.is_none() {
            debug!("geoip lookup answered without a country");
        }

        country
    }

    fn pause(&self, now: UnixMillis, secs: u64) {
        let until = now.saturating_add(Duration::from_secs(secs)).0;
        let before = self.paused_until.swap(until, Ordering::Relaxed);
        if before <= now.0 {
            info!("geoip lookups paused for {secs} s by the rate limit");
        }
    }

    fn cached(&self, ip: IpAddr, now: UnixMillis) -> Option<Option<String>> {
        let cache = self.cache.lock().expect("no panic holds the geoip cache");
        let (country, expires) = cache.get(&ip)?;
        (now < *expires).then(|| country.clone())
    }

    /// When the map is full, expired entries go first, then the one closest to expiring.
    fn remember(&self, ip: IpAddr, country: Option<String>, now: UnixMillis) {
        if self.config.cache_secs == 0 {
            return;
        }

        let expires = now.saturating_add(Duration::from_secs(self.config.cache_secs));
        let mut cache = self.cache.lock().expect("no panic holds the geoip cache");
        if cache.len() >= MAX_CACHED {
            cache.retain(|_, (_, at)| *at > now);
        }
        if cache.len() >= MAX_CACHED {
            let oldest = cache
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(ip, _)| *ip);
            if let Some(oldest) = oldest {
                cache.remove(&oldest);
            }
        }
        cache.insert(ip, (country, expires));
    }
}

/// Loopback, unspecified, RFC 1918, link-local, CGNAT 100.64/10, IPv6 ULA and link-local.
pub(crate) fn is_local(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => {
            let [first, second, ..] = v4.octets();
            let cgnat = first == 100 && (64..128).contains(&second);

            v4.is_loopback()
                || v4.is_unspecified()
                || v4.is_private()
                || v4.is_link_local()
                || cgnat
        }
        IpAddr::V6(v6) => {
            let segment = v6.segments()[0];
            let unique_local = segment & 0xfe00 == 0xfc00;
            let link_local = segment & 0xffc0 == 0xfe80;

            v6.is_loopback() || v6.is_unspecified() || unique_local || link_local
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reply {
    status: String,
    #[serde(default)]
    country_code: String,
}

/// ip-api's `{"status":"success","countryCode":"DE"}`.
///
/// Anything else is `None`.
pub(crate) fn read_reply(body: &[u8]) -> Option<String> {
    let reply: Reply = serde_json::from_slice(body).ok()?;
    let found = reply.status == "success" && is_country_code(&reply.country_code);

    found.then_some(reply.country_code)
}

/// Two ASCII uppercase letters, the only country text any response carries.
pub(crate) fn is_country_code(code: &str) -> bool {
    code.len() == 2 && code.bytes().all(|byte| byte.is_ascii_uppercase())
}

mod defaults {
    pub(super) fn enabled() -> bool {
        true
    }

    pub(super) fn endpoint() -> String {
        "http://ip-api.com/json".into()
    }

    pub(super) fn timeout_ms() -> u64 {
        2000
    }

    pub(super) fn cache_secs() -> u64 {
        300
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicU32;

    use axum::Router;
    use axum::routing::get;
    use tokio::net::TcpListener;

    use super::*;

    const PUBLIC: &str = "8.8.8.8";
    const NOW: UnixMillis = UnixMillis(1_763_300_000_000);

    #[test]
    fn local_and_private_addresses_are_local() {
        for local in [
            "127.0.0.1",
            "0.0.0.0",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.0.1",
            "100.64.0.1",
            "::1",
            "::",
            "fd00::1",
            "fe80::1",
            "::ffff:192.168.1.1",
        ] {
            assert!(is_local(local.parse().unwrap()), "{local}");
        }
        for public in [PUBLIC, "100.128.0.1", "172.32.0.1", "2001:4860::8888"] {
            assert!(!is_local(public.parse().unwrap()), "{public}");
        }
    }

    #[test]
    fn read_reply_takes_the_country_code() {
        let body = br#"{"status":"success","countryCode":"DE"}"#;
        assert_eq!(read_reply(body).as_deref(), Some("DE"));
    }

    #[test]
    fn a_failed_status_reads_as_none() {
        assert_eq!(
            read_reply(br#"{"status":"fail","message":"reserved range"}"#),
            None
        );
        assert_eq!(
            read_reply(br#"{"status":"success","countryCode":"de"}"#),
            None
        );
        assert_eq!(read_reply(br#"{"status":"success"}"#), None);
        assert_eq!(read_reply(b"not json"), None);
    }

    struct Stand {
        geoip: GeoIp,
        calls: Arc<AtomicU32>,
    }

    /// A local ip-api stand-in answering `DE` with the given `X-Rl` and `X-Ttl`.
    async fn stand(requests_left: &'static str, cache_secs: u64) -> Stand {
        let body = r#"{"status":"success","countryCode":"DE"}"#;
        stand_answering(body, requests_left, cache_secs).await
    }

    async fn stand_answering(
        body: &'static str,
        requests_left: &'static str,
        cache_secs: u64,
    ) -> Stand {
        let calls = Arc::new(AtomicU32::new(0));
        let counted = calls.clone();
        let app = Router::new().route(
            "/json/{ip}",
            get(move || {
                counted.fetch_add(1, Ordering::Relaxed);
                async move { ([("x-rl", requests_left), ("x-ttl", "60")], body) }
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let config = GeoIpConfig {
            endpoint: format!("http://{address}/json"),
            cache_secs,
            ..GeoIpConfig::default()
        };
        Stand {
            geoip: GeoIp::new(reqwest::Client::new(), config),
            calls,
        }
    }

    #[tokio::test]
    async fn a_zero_x_rl_pauses_lookups_for_x_ttl_seconds() {
        let stand = stand("0", 0).await;
        let ip = PUBLIC.parse().unwrap();
        assert_eq!(stand.geoip.country(ip, NOW).await.as_deref(), Some("DE"));
        let paused = UnixMillis(NOW.0 + 59_000);
        assert_eq!(stand.geoip.country(ip, paused).await, None);
        assert_eq!(stand.calls.load(Ordering::Relaxed), 1);
        let resumed = UnixMillis(NOW.0 + 60_000);
        assert_eq!(
            stand.geoip.country(ip, resumed).await.as_deref(),
            Some("DE")
        );
        assert_eq!(stand.calls.load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn a_cached_answer_makes_no_second_call() {
        let stand = stand("40", 300).await;
        let ip = PUBLIC.parse().unwrap();
        assert_eq!(stand.geoip.country(ip, NOW).await.as_deref(), Some("DE"));
        let later = UnixMillis(NOW.0 + 299_000);
        assert_eq!(stand.geoip.country(ip, later).await.as_deref(), Some("DE"));
        assert_eq!(stand.calls.load(Ordering::Relaxed), 1);
        let expired = UnixMillis(NOW.0 + 300_000);
        assert_eq!(
            stand.geoip.country(ip, expired).await.as_deref(),
            Some("DE")
        );
        assert_eq!(stand.calls.load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn a_failed_answer_is_cached_too() {
        let stand = stand_answering(r#"{"status":"fail"}"#, "40", 300).await;
        let ip = PUBLIC.parse().unwrap();
        assert_eq!(stand.geoip.country(ip, NOW).await, None);
        let later = UnixMillis(NOW.0 + 299_000);
        assert_eq!(stand.geoip.country(ip, later).await, None);
        assert_eq!(stand.calls.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn local_addresses_and_a_disabled_lookup_make_no_call() {
        let mut stand = stand("40", 0).await;
        let local = "192.168.1.1".parse().unwrap();
        assert_eq!(stand.geoip.country(local, NOW).await, None);
        stand.geoip.config.enabled = false;
        assert_eq!(
            stand.geoip.country(PUBLIC.parse().unwrap(), NOW).await,
            None
        );
        assert_eq!(stand.calls.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn an_unreachable_endpoint_reads_as_none() {
        let config = GeoIpConfig {
            endpoint: "http://127.0.0.1:9/json".into(),
            timeout_ms: 500,
            ..GeoIpConfig::default()
        };
        let geoip = GeoIp::new(reqwest::Client::new(), config);
        assert_eq!(geoip.country(PUBLIC.parse().unwrap(), NOW).await, None);
    }
}
