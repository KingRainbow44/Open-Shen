pub mod announce;
pub mod device;
pub mod envelope;
pub mod gacha;
pub mod gate;
pub mod geoip;
pub mod headers;
pub mod login;
pub(crate) mod luckycat;
pub mod operator;
pub mod patch;
pub(crate) mod price_tier;
pub mod register;
pub mod stubs;
pub(crate) mod third_party;

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, Request, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, on, post};
use open_shen_crypto::{PasswordKey, RsaKeys};
use open_shen_data::AccountRow;
use open_shen_types::UnixMillis;
use serde_json::Value;
use tokio::time::Instant;
use tracing::{debug, info, warn};

use crate::accounts::{AccountError, Accounts};
use crate::config::SdkConfig;
use crate::http::announce::{AnnError, Announcements};
use crate::http::envelope::Refused;
use crate::http::geoip::{GeoIp, is_country_code};
use crate::http::stubs::{COUNTRY, STUBS, Stub, StubError, StubSet, client_registration};

/// `/mdk/shield/api/login` is served under `/hk4e_global` and bare.
///
/// The CN routes add their `/hk4e_cn` form on top.
pub(crate) const PREFIXES: [&str; 2] = ["/hk4e_global", ""];
const BODY_LIMIT: usize = 1024 * 1024;
const STORE_TIMEOUT: Duration = Duration::from_secs(10);
/// The CN client's login screen text, served at `/admin/mi18n`.
const WEBSTATIC_ZH_CN: &str = include_str!("../../static/webstatic/zh-cn.json");

/// What every client-facing handler reads, cheap to clone.
#[derive(Clone)]
pub struct SdkState {
    pub accounts: Accounts,
    pub config: Arc<SdkConfig>,
    pub stubs: Arc<StubSet>,
    pub announcements: Arc<Announcements>,
    pub geoip: Arc<GeoIp>,
    /// The `/starlight/patchConfig` body. `None` without a loadable server key.
    pub patch_config: Option<Arc<str>>,
    /// What `/server.json` carries besides the URLs. `None` without a loadable server key.
    pub server_keys: Option<Arc<patch::ServerKeys>>,
    #[cfg(feature = "plugins")]
    pub(crate) plugins: crate::plugin::Plugins,
}

#[derive(Debug, thiserror::Error)]
pub enum StateError {
    #[error("sdk.static_dir: {0}")]
    Stubs(#[from] StubError),
    #[error("sdk.announcements: {0}")]
    Announcements(#[from] AnnError),
}

impl SdkState {
    /// Reads the overrides and announcement files.
    ///
    /// The patch body comes from `[crypto] keys_dir`.
    pub fn load(
        config: Arc<SdkConfig>,
        accounts: Accounts,
        password: Option<&PasswordKey>,
        client: reqwest::Client,
        price_tiers: &Value,
    ) -> Result<Self, StateError> {
        let static_dir = config.static_dir.as_deref();
        let registration = client_registration(&config);
        let stubs = StubSet::load(static_dir, registration, price_tiers)?;
        let announcements = Announcements::load(&config.announcements, static_dir)?;
        let (patch_config, server_keys) = match RsaKeys::load(&config.keys_dir) {
            Ok(keys) => {
                let (server, password) = (keys.server_public(), password.map(PasswordKey::public));
                let body = patch::patch_config_body(&server, password.as_ref());
                let server_keys = patch::ServerKeys::new(&server, password.as_ref());
                (Some(Arc::from(body)), Some(Arc::new(server_keys)))
            }
            Err(error) => {
                warn!("/starlight/patchConfig and /server.json answer 404, no server key: {error}");
                (None, None)
            }
        };

        let geoip = GeoIp::new(client, config.geoip.clone());

        Ok(Self {
            accounts,
            config,
            stubs: Arc::new(stubs),
            announcements: Arc::new(announcements),
            geoip: Arc::new(geoip),
            patch_config,
            server_keys,
            #[cfg(feature = "plugins")]
            plugins: None,
        })
    }

    #[cfg(feature = "plugins")]
    pub fn with_plugins(self, plugins: crate::plugin::Plugins) -> Self {
        Self { plugins, ..self }
    }

    fn client_ip(&self, peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
        self.config.http.client_ip(peer.ip(), headers)
    }

    /// The lookup, else the account's stored country, else `sdk.country`.
    async fn country(&self, client: IpAddr, stored: &str) -> String {
        let looked_up = self.geoip.country(client, UnixMillis::now()).await;
        pick_country(looked_up, stored, &self.config.country)
    }

    /// Stores a changed country so the last known one survives a lookup outage.
    async fn login_country(&self, account: &AccountRow, client: IpAddr) -> String {
        let country = self.country(client, &account.country).await;
        if country != account.country {
            let stored = self
                .accounts
                .set_country(account.id, &country, UnixMillis::now());
            if let Err(error) = bounded(stored).await {
                warn!(
                    "account {}: country {country} not stored: {error:?}",
                    account.id
                );
            }
        }

        country
    }
}

/// Every client-facing sdk route.
///
/// Needs `ConnectInfo<SocketAddr>` like `serve_http` gives.
pub fn router(state: SdkState) -> Router {
    let router = login_routes(Router::new());
    let router = stub_routes(router);
    let router = announcement_routes(router);

    router
        .route(gate::GATE_ADDRESS_PATH, get(gate::gate_address))
        .route("/device-fp/api/getFp", post(device::get_fp))
        .route("/_ts", get(device::server_time))
        .route("/starlight/patchConfig", get(patch::patch_config))
        .route("/server.json", get(patch::server_json))
        .route(announce::PAGE_PATH, get(announce::page))
        .route("/announcement/assets/{*path}", get(announce::asset))
        .route("/admin/mi18n/{*path}", get(mi18n))
        .route(luckycat::CHECKOUT_PATH, get(luckycat::pay_page))
        .route(operator::LOGIN_PATH, post(operator::login))
        .route(operator::LOGOUT_PATH, post(operator::logout))
        .fallback(luckycat::pay_page_or_unknown)
        .method_not_allowed_fallback(unknown)
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(middleware::from_fn(log_request))
        .with_state(state)
}

fn login_routes(mut router: Router<SdkState>) -> Router<SdkState> {
    for (path, method) in [
        (
            "/account/ma-passport/api/appLoginByPassword",
            post(login::passport::login),
        ),
        (
            "/account/ma-passport/api/appLoginByThirdParty",
            post(login::passport::login_third_party),
        ),
        (
            "/account/ma-passport/token/verifySToken",
            post(login::passport::verify_stoken),
        ),
        (third_party::OAUTH_PATH, get(third_party::oauth_page)),
        ("/mdk/shield/api/login", post(login::shield::login)),
        ("/mdk/shield/api/verify", post(login::shield::verify)),
        ("/combo/granter/login/v2/login", post(login::granter::login)),
        ("/combo/granter/login/login", post(login::granter::login)),
        (
            "/mdk/luckycat/luckycat/createOrder",
            post(luckycat::create_order),
        ),
    ] {
        for path in prefixed(path) {
            router = router.route(&path, method.clone());
        }
        // The CN client prefixes every SDK call with `/hk4e_cn`.
        router = router.route(&format!("/hk4e_cn{path}"), method.clone());
    }

    router
}

fn stub_routes(mut router: Router<SdkState>) -> Router<SdkState> {
    for stub in STUBS {
        for &path in stub.paths {
            let paths = if stub.prefixed {
                let mut paths = prefixed(path).to_vec();
                paths.push(format!("/hk4e_cn{path}"));
                paths
            } else {
                vec![path.to_owned()]
            };
            // Left unread, the body costs the 7.2 client under Proton its reply.
            let serve = move |State(state), ConnectInfo(peer), headers, _body: Bytes| {
                serve_stub(state, stub, peer, headers)
            };
            for path in paths {
                router = router.route(&path, on(stub.methods, serve));
            }
        }
    }

    router
}

fn announcement_routes(mut router: Router<SdkState>) -> Router<SdkState> {
    for board in ["/common/hk4e_global", "/common/hk4e_cn"] {
        let api = format!("{board}/announcement/api");
        router = router
            .route(&format!("{api}/getAnnList"), get(announce::ann_list))
            .route(&format!("{api}/getAnnContent"), get(announce::ann_content));
    }

    router
}

/// `GET /healthz`, 200 with an empty body.
///
/// The sdk is global, so it answers no broker ping.
pub fn health() -> Router {
    Router::new().route("/healthz", get(StatusCode::OK))
}

/// `"/mdk/shield/api/login"` -> the `/hk4e_global` and bare forms.
pub(crate) fn prefixed(path: &str) -> [String; 2] {
    PREFIXES.map(|prefix| format!("{prefix}{path}"))
}

pub(crate) fn pick_country(looked_up: Option<String>, stored: &str, fallback: &str) -> String {
    match looked_up {
        Some(country) => country,
        None if is_country_code(stored) => stored.to_owned(),
        None => fallback.to_owned(),
    }
}

/// The first and last character kept, the rest `*`.
///
/// `None` and one character are `""`.
pub(crate) fn mask(text: Option<&str>) -> String {
    let chars: Vec<char> = text.unwrap_or_default().chars().collect();
    let [first, .., last] = chars.as_slice() else {
        return String::new();
    };

    let hidden = "*".repeat(chars.len() - 2);

    format!("{first}{hidden}{last}")
}

/// The store's answer within `STORE_TIMEOUT`.
pub(crate) async fn bounded<T>(
    work: impl Future<Output = Result<T, AccountError>>,
) -> Result<T, Refused> {
    match tokio::time::timeout(STORE_TIMEOUT, work).await {
        Ok(result) => result.map_err(Refused::from),
        Err(_) => Err(Refused::TimedOut),
    }
}

/// Query strings are never logged: they carry tokens.
pub(crate) async fn log_request(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let started = Instant::now();

    let response = next.run(request).await;
    let status = response.status();
    debug!("{method} {path} -> {status} in {:?}", started.elapsed());

    response
}

/// Logged every time for the endpoint sweep, wrong methods too (axum would 405 them silently).
pub async fn unknown(method: Method, uri: Uri, _body: Bytes) -> StatusCode {
    info!("unhandled {method} {}", uri.path());
    StatusCode::NOT_FOUND
}

async fn serve_stub(
    state: SdkState,
    stub: &'static Stub,
    peer: SocketAddr,
    headers: HeaderMap,
) -> Response {
    let mut body = state.stubs.body(stub.name).to_string();
    if body.contains(COUNTRY) {
        let client = state.client_ip(peer, &headers);
        body = body.replace(COUNTRY, &state.country(client, "").await);
    }

    ([(header::CONTENT_TYPE, "application/json")], body).into_response()
}

/// `GET /admin/mi18n/{*path}`: `{"version": 1}` for a `*-version.json`, the CN bundle for `*-zh-cn.json`.
async fn mi18n(Path(path): Path<String>) -> Response {
    if path.ends_with("-version.json") {
        return (
            [(header::CONTENT_TYPE, "application/json")],
            r#"{"version":1}"#,
        )
            .into_response();
    }
    if path.ends_with("-zh-cn.json") {
        return (
            [(header::CONTENT_TYPE, "application/json")],
            WEBSTATIC_ZH_CN,
        )
            .into_response();
    }

    StatusCode::NOT_FOUND.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixed_yields_the_global_and_bare_forms() {
        assert_eq!(
            prefixed("/mdk/shield/api/login"),
            ["/hk4e_global/mdk/shield/api/login", "/mdk/shield/api/login"]
        );
    }

    #[test]
    fn the_country_falls_back_to_the_account_then_the_config() {
        assert_eq!(pick_country(Some("DE".into()), "FR", "US"), "DE");
        assert_eq!(pick_country(None, "FR", "US"), "FR");
        assert_eq!(pick_country(None, "", "US"), "US");
        assert_eq!(pick_country(None, "fr", "US"), "US");
    }

    #[test]
    fn mask_keeps_the_first_and_last_character() {
        assert_eq!(mask(Some("traveler@example.com")), "t******************m");
        assert_eq!(mask(Some("ab")), "ab");
        assert_eq!(mask(Some("a")), "");
        assert_eq!(mask(None), "");
    }

    #[tokio::test]
    async fn mi18n_serves_the_cn_bundle_and_keeps_the_version_answer() {
        let path = "plat_oversea/m202003049/m202003049-zh-cn.json";
        let bundle = mi18n(Path(path.into())).await;
        assert_eq!(bundle.status(), StatusCode::OK);
        let body = axum::body::to_bytes(bundle.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(body, WEBSTATIC_ZH_CN.as_bytes());

        let version = "m202003049/m202003049-zh-cn-version.json";
        assert_eq!(mi18n(Path(version.into())).await.status(), StatusCode::OK);
        let other = "m202003049/m202003049-en-us.json";
        assert_eq!(
            mi18n(Path(other.into())).await.status(),
            StatusCode::NOT_FOUND
        );
    }
}
