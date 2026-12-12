//! Server plugins at sdk: the account checks and event, and the plugins' `/plugins/<id>` routes.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::body::{self, Body};
use axum::extract::{ConnectInfo, Path, Request, State};
use axum::http::header::{CONTENT_SECURITY_POLICY, SET_COOKIE, X_CONTENT_TYPE_OPTIONS};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use open_shen_bootstrap::HttpConfig;
use open_shen_data::AccountRow;
use open_shen_i18n::Locale;
use open_shen_plugin_host::wit::events::{Account, Check, Event, EventKind, Registration};
use open_shen_plugin_host::wit::http::{HttpRequest, HttpResponse};
use open_shen_plugin_host::{HttpError, MAX_REQUEST_BODY, PluginHost, printable};
use tracing::{debug, info};

use crate::api::auth::API_KEY_HEADER;

pub(crate) const RAISED: &[EventKind] = &[EventKind::AccountRegistered];
/// The caller's credentials for sdk itself, which no plugin sees.
const WITHHELD: [&str; 4] = [
    "authorization",
    "proxy-authorization",
    "cookie",
    API_KEY_HEADER,
];
/// The game client's language, as `en` or `zh-cn`.
pub(crate) const CLIENT_LANGUAGE: &str = "x-rpc-language";
/// The register page's browser languages, first choice first.
pub(crate) const PAGE_LANGUAGE: &str = "accept-language";
/// A plugin's reason is cut to this, as the game cuts one.
const REASON_CHARS: usize = 1000;

/// None when no plugin loaded for sdk.
pub(crate) type Plugins = Option<Arc<PluginHost>>;

/// The refusal to show, in the client's language, when a plugin denies the login.
pub(crate) async fn login_refused(
    plugins: &Plugins,
    account: &AccountRow,
    client: IpAddr,
    headers: &HeaderMap,
) -> Option<String> {
    let reason = login_denied(plugins, account, client).await?;

    Some(refused(locale(headers, CLIENT_LANGUAGE), &reason))
}

/// A plugin's reason as the game client shows it, in its language.
pub(crate) fn client_refusal(reason: &str, headers: &HeaderMap) -> String {
    refused(locale(headers, CLIENT_LANGUAGE), reason)
}

/// The plugin's reason, cut, when a plugin denies the login.
pub(crate) async fn login_denied(
    plugins: &Plugins,
    account: &AccountRow,
    client: IpAddr,
) -> Option<String> {
    let check = Check::AccountLogin(account_of(account, client));
    let reason = cut(&plugins.as_ref()?.ask(check).await.err()?);
    let logged = printable(&reason);
    info!(
        account = account.id.0,
        "a plugin refused the login: {logged}"
    );

    Some(reason)
}

/// The refusal to show on the register page when a plugin denies the name.
pub(crate) async fn register_refused(
    plugins: &Plugins,
    name: &str,
    client: IpAddr,
    headers: &HeaderMap,
) -> Option<String> {
    let reason = register_denied(plugins, name, client).await?;

    Some(refused(locale(headers, PAGE_LANGUAGE), &reason))
}

/// The plugin's reason, cut, when a plugin denies registering `name`.
pub(crate) async fn register_denied(
    plugins: &Plugins,
    name: &str,
    client: IpAddr,
) -> Option<String> {
    let registration = Registration { name: name.to_owned(), address: client.to_string() };
    let check = Check::AccountRegister(registration);
    let reason = cut(&plugins.as_ref()?.ask(check).await.err()?);
    let logged = printable(&reason);
    info!("a plugin refused registering {name:?}: {logged}");

    Some(reason)
}

pub(crate) fn registered(plugins: &Plugins, account: &AccountRow, client: IpAddr) {
    if let Some(plugins) = plugins {
        let registered = || Event::AccountRegistered(account_of(account, client));
        plugins.raise(EventKind::AccountRegistered, registered);
    }
}

#[derive(Clone)]
struct Routes {
    host: Arc<PluginHost>,
    http: Arc<HttpConfig>,
}

/// `/plugins/<id>` and below, each request handed to that plugin's `http.route`.
///
/// Needs `ConnectInfo<SocketAddr>` like `serve_http` gives.
pub(crate) fn router(host: Arc<PluginHost>, http: HttpConfig) -> Router {
    let routes = Routes { host, http: Arc::new(http) };

    Router::new()
        .route("/plugins/{id}", any(route))
        .route("/plugins/{id}/{*rest}", any(route))
        .with_state(routes)
}

async fn route(
    State(routes): State<Routes>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(params): Path<HashMap<String, String>>,
    request: Request,
) -> Response {
    harden(forward(&routes, peer, &params, request).await)
}

async fn forward(
    routes: &Routes,
    peer: SocketAddr,
    params: &HashMap<String, String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let locale = locale(&parts.headers, PAGE_LANGUAGE);
    let Ok(body) = body::to_bytes(body, MAX_REQUEST_BODY).await else {
        return failed(
            StatusCode::PAYLOAD_TOO_LARGE,
            locale,
            "plugin-http-request-too-large",
        );
    };

    let id = params.get("id").map_or("", String::as_str);
    let rest = params.get("rest").map_or("", String::as_str);
    let request = HttpRequest {
        id: 0,
        method: parts.method.as_str().to_owned(),
        path: format!("/{rest}"),
        query: parts.uri.query().unwrap_or_default().to_owned(),
        headers: request_headers(&parts.headers),
        body: body.to_vec(),
        address: routes.http.client_ip(peer.ip(), &parts.headers).to_string(),
    };

    match routes.host.http(id, request).await {
        Ok(response) => answer(response, locale),
        Err(error) => {
            debug!("plugin {id} gave no HTTP answer: {error}");
            let (status, key) = match error {
                HttpError::NotFound => (StatusCode::NOT_FOUND, "plugin-http-not-found"),
                HttpError::Unavailable => {
                    (StatusCode::SERVICE_UNAVAILABLE, "plugin-http-unavailable")
                }
                HttpError::Timeout => (StatusCode::GATEWAY_TIMEOUT, "plugin-http-timeout"),
                HttpError::TooLarge => (StatusCode::BAD_GATEWAY, "plugin-http-response-too-large"),
            };
            failed(status, locale, key)
        }
    }
}

/// The request's headers but the caller's credentials for sdk itself.
///
/// A value that isn't visible ASCII is left out.
fn request_headers(headers: &HeaderMap) -> Vec<(String, String)> {
    let forwarded = headers
        .iter()
        .filter(|(name, _)| !WITHHELD.contains(&name.as_str()));

    forwarded
        .filter_map(|(name, value)| {
            Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned()))
        })
        .collect()
}

/// A header the plugin wrote that HTTP can't carry, or a cookie, is left out.
fn answer(response: HttpResponse, locale: Locale) -> Response {
    let Ok(status) = StatusCode::from_u16(response.status) else {
        return failed(StatusCode::BAD_GATEWAY, locale, "plugin-http-bad-status");
    };

    let mut answered = Response::new(Body::from(response.body));
    *answered.status_mut() = status;
    for (name, value) in response.headers {
        if let (Ok(name), Ok(value)) = (HeaderName::try_from(name), HeaderValue::try_from(value))
            && name != SET_COOKIE
        {
            answered.headers_mut().append(name, value);
        }
    }

    answered
}

/// A plugin page shares sdk's origin, so it runs sandboxed and is never sniffed into a script.
fn harden(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox"));

    response
}

fn failed(status: StatusCode, locale: Locale, key: &str) -> Response {
    (status, locale.text(key)).into_response()
}

/// Never the password or a token.
fn account_of(account: &AccountRow, client: IpAddr) -> Account {
    Account {
        account_id: account.id.to_string(),
        name: account.username.clone(),
        address: client.to_string(),
    }
}

fn cut(reason: &str) -> String {
    reason.chars().take(REASON_CHARS).collect()
}

fn refused(locale: Locale, reason: &str) -> String {
    locale.format("plugin-refused", &[("reason", reason.to_owned().into())])
}

/// `ja-JP`, `ja_jp` or a bare `ja`, the first of a list; en-US for anything else.
fn locale(headers: &HeaderMap, header: &str) -> Locale {
    let value = headers.get(header).and_then(|value| value.to_str().ok());
    let tag = value
        .and_then(|list| list.split([',', ';']).next())
        .unwrap_or_default()
        .trim();
    let language = tag.split(['-', '_']).next().unwrap_or_default();
    let speaks = |locale: &Locale| {
        let ours = locale.tag().split('-').next().unwrap_or_default();
        ours.eq_ignore_ascii_case(language)
    };

    Locale::from_tag(tag)
        .or_else(|| Locale::ALL.into_iter().find(speaks))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use axum::extract::connect_info::MockConnectInfo;
    use open_shen_plugin_host::fixtures::{Fixtures, command};
    use open_shen_transport::{Identity, Scope, ServerId, ServiceKind};
    use open_shen_types::{AccountId, PermissionSet, UnixMillis};
    use tower::ServiceExt;

    use super::*;

    const HEARD: &str = "command.register";
    const LOGIN: &str = "check.sdk.account.login";
    const REGISTER: &str = "check.sdk.account.register";
    const REGISTERED: &str = "event.sdk.account.registered";
    const ROUTE: &str = "http.route";
    const CLIENT: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(10, 1, 2, 3));

    fn plugins(test: &str, nodes: &[&str], config: &str) -> (Fixtures, Plugins) {
        let fixtures = Fixtures::new(test).add("rules", "service_rules", "sdk", nodes, config);
        let sdk = Identity::new(Scope::Global, ServiceKind::Sdk, ServerId::new(1).unwrap());
        let host = fixtures.host(&sdk.unwrap(), RAISED);

        (fixtures, Some(Arc::new(host)))
    }

    fn row(name: &str) -> AccountRow {
        AccountRow {
            id: AccountId(7),
            username: name.to_owned(),
            email: None,
            password_hash: String::new(),
            permissions: PermissionSet::empty(),
            banned_until: None,
            ban_reason: None,
            deleted_at: None,
            purge_after: None,
            created_at: UnixMillis(0),
            updated_at: UnixMillis(0),
            password_changed_at: UnixMillis(0),
            country: String::new(),
            email_verified_at: None,
            username_chosen: true,
        }
    }

    fn language(header: &'static str, value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header, HeaderValue::from_str(value).unwrap());
        headers
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_denied_login_is_refused_in_the_clients_language() {
        let (_fixtures, plugins) = plugins("sdk-login", &[HEARD, LOGIN], "deny login bob");
        let japanese = language(CLIENT_LANGUAGE, "ja");

        let bob = login_refused(&plugins, &row("bob"), CLIENT, &japanese).await;
        let alice = login_refused(&plugins, &row("alice"), CLIENT, &japanese).await;

        let expected = Locale::JaJp.format(
            "plugin-refused",
            &[("reason", "this account may not log in".into())],
        );
        assert_eq!(bob, Some(expected));
        assert_eq!(alice, None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_login_is_asked_with_the_client_address() {
        let (_fixtures, plugins) = plugins("sdk-address", &[HEARD, LOGIN], "deny login 10.1.2.3");

        let refused = login_refused(&plugins, &row("alice"), CLIENT, &HeaderMap::new()).await;

        assert!(refused.unwrap().starts_with("A server plugin refused this"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_denied_name_is_refused_in_the_browsers_first_language() {
        let (_fixtures, plugins) = plugins("sdk-register", &[HEARD, REGISTER], "deny register bob");
        let german = language(PAGE_LANGUAGE, "de-DE,de;q=0.9,en;q=0.8");

        let bob = register_refused(&plugins, "bob", CLIENT, &german).await;
        let alice = register_refused(&plugins, "alice", CLIENT, &german).await;

        let expected = Locale::DeDe.format(
            "plugin-refused",
            &[("reason", "this name may not register".into())],
        );
        assert_eq!(bob, Some(expected));
        assert_eq!(alice, None);
    }

    #[test]
    fn a_registration_is_heard_with_its_name_and_address() {
        let (_fixtures, plugins) = plugins("sdk-registered", &[HEARD, REGISTERED], "");

        registered(&plugins, &row("bob"), CLIENT);

        let host = plugins.as_ref().unwrap();
        assert_eq!(
            command(host, "rules", "heard"),
            "registered bob from 10.1.2.3"
        );
    }

    #[test]
    fn a_language_outside_the_fifteen_falls_back_to_en_us() {
        let cases = [
            ("zh-cn", Locale::ZhCn),
            ("pt-BR", Locale::PtPt),
            ("ja_jp", Locale::JaJp),
            ("xx", Locale::EnUs),
            ("", Locale::EnUs),
        ];

        for (value, expected) in cases {
            assert_eq!(
                locale(&language(CLIENT_LANGUAGE, value), CLIENT_LANGUAGE),
                expected
            );
        }
        assert_eq!(locale(&HeaderMap::new(), CLIENT_LANGUAGE), Locale::EnUs);
    }

    fn http_config() -> HttpConfig {
        toml::from_str("listen = \"127.0.0.1:0\"").unwrap()
    }

    async fn ask(router: &Router, request: Request) -> (StatusCode, String) {
        let response = router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();

        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    fn get(path: &str) -> Request {
        Request::get(path)
            .header(PAGE_LANGUAGE, "de-DE")
            .body(Body::empty())
            .unwrap()
    }

    #[tokio::test]
    async fn a_plugin_route_answers_through_sdk_and_a_refusal_is_localized() {
        let fixtures = Fixtures::new("sdk-http").add("hooks", "http_routes", "sdk", &[ROUTE], "");
        let sdk = Identity::new(Scope::Global, ServiceKind::Sdk, ServerId::new(1).unwrap());
        let host = Arc::new(fixtures.host(&sdk.unwrap(), RAISED));
        let peer = SocketAddr::from((CLIENT, 1));
        let router = router(host, http_config()).layer(MockConnectInfo(peer));
        let big = Request::post("/plugins/hooks/hooks/now")
            .body(Body::from(vec![0; MAX_REQUEST_BODY + 1]))
            .unwrap();

        let now = ask(&router, get("/plugins/hooks/hooks/now?x=1")).await;
        let later = ask(&router, get("/plugins/hooks/hooks/later")).await;
        let missing = ask(&router, get("/plugins/hooks/elsewhere")).await;
        let too_big = ask(&router, big).await;

        assert_eq!(now, (StatusCode::OK, "GET /hooks/now".to_owned()));
        assert_eq!(later, (StatusCode::OK, "later".to_owned()));
        let not_found = Locale::DeDe.text("plugin-http-not-found");
        assert_eq!(missing, (StatusCode::NOT_FOUND, not_found));
        assert_eq!(too_big.0, StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[test]
    fn a_plugin_never_sees_the_callers_credentials() {
        let mut headers = HeaderMap::new();
        for name in WITHHELD.into_iter().chain(["accept"]) {
            headers.insert(name, HeaderValue::from_static("secret"));
        }

        let seen: Vec<String> = request_headers(&headers)
            .into_iter()
            .map(|(name, _)| name)
            .collect();

        assert_eq!(seen, ["accept"]);
    }

    #[test]
    fn a_plugin_answer_sets_no_cookie() {
        let response = HttpResponse {
            status: StatusCode::OK.as_u16(),
            headers: vec![
                ("set-cookie".into(), "session=1".into()),
                ("content-type".into(), "text/html".into()),
            ],
            body: Vec::new(),
        };

        let answered = answer(response, Locale::EnUs);

        assert!(answered.headers().get(SET_COOKIE).is_none());
        assert_eq!(answered.headers()["content-type"], "text/html");
    }

    #[tokio::test]
    async fn every_plugin_response_is_sandboxed_and_never_sniffed() {
        let fixtures =
            Fixtures::new("sdk-http-hardened").add("hooks", "http_routes", "sdk", &[ROUTE], "");
        let sdk = Identity::new(Scope::Global, ServiceKind::Sdk, ServerId::new(1).unwrap());
        let host = Arc::new(fixtures.host(&sdk.unwrap(), RAISED));
        let peer = SocketAddr::from((CLIENT, 1));
        let router = router(host, http_config()).layer(MockConnectInfo(peer));

        for path in ["/plugins/hooks/hooks/now", "/plugins/hooks/elsewhere"] {
            let response = router.clone().oneshot(get(path)).await.unwrap();
            let headers = response.headers();
            assert_eq!(headers[X_CONTENT_TYPE_OPTIONS], "nosniff", "{path}");
            assert_eq!(headers[CONTENT_SECURITY_POLICY], "sandbox", "{path}");
        }
    }

    #[test]
    fn a_plugins_own_security_policy_is_replaced() {
        let mut response = Response::new(Body::empty());
        let headers = response.headers_mut();
        headers.insert(
            CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src *"),
        );
        headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("off"));

        let hardened = harden(response);

        let policies: Vec<_> = hardened
            .headers()
            .get_all(CONTENT_SECURITY_POLICY)
            .iter()
            .collect();
        assert_eq!(policies, ["sandbox"]);
        assert_eq!(hardened.headers()[X_CONTENT_TYPE_OPTIONS], "nosniff");
    }
}
