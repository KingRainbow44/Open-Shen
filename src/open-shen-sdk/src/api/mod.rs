//! The `/api/v1` account API for a custom website and its server.

pub mod account;
pub mod auth;
pub mod body;
pub mod config;
pub mod email;
pub mod error;
pub mod game_login;
pub mod limit;
pub mod password;
pub mod session;
pub mod social;
pub mod view;

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::handler::Handler;
use axum::http::{HeaderMap, HeaderValue, Method, header};
use axum::middleware::{from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodFilter, MethodRouter, on};
use open_shen_bootstrap::HttpConfig;
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::accounts::Accounts;
use crate::api::auth::{ApiKeys, authenticate};
use crate::api::config::FrontendConfig;
use crate::api::error::{ApiError, ErrorCode};
use crate::api::limit::{Limit, Limits};
use crate::http::log_request;
use crate::http::register::turnstile::Turnstile;

pub const PREFIX: &str = "/api/v1";
/// The OpenAPI 3.1 description of every route and error code, served at `/api/v1/openapi.json`.
pub const SPEC: &str = include_str!("../../openapi.json");
const BODY_LIMIT: usize = 64 * 1024;
const CORS_MAX_AGE: Duration = Duration::from_secs(60 * 60);

/// What every `/api/v1` handler reads, cheap to clone.
#[derive(Clone)]
pub struct FrontendState {
    pub accounts: Accounts,
    pub keys: ApiKeys,
    pub config: Arc<FrontendConfig>,
    pub http: Arc<HttpConfig>,
    /// `Some` whenever registration is open: `load_config` requires it then.
    pub turnstile: Option<Turnstile>,
    limits: Arc<Limits>,
    #[cfg(feature = "plugins")]
    pub(crate) plugins: crate::plugin::Plugins,
}

/// Who may call a route; its auth layer checks this before the handler runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caller {
    /// The player's browser, unauthenticated.
    Public,
    /// The player's browser with `Authorization: Bearer <web session>`.
    Session,
    /// The frontend's server with `X-Api-Key`.
    ApiKey,
    /// The frontend's server with `X-Api-Key`, acting for the player whose session it forwards.
    ApiKeyAndSession,
}

impl Caller {
    pub const fn needs_api_key(self) -> bool {
        matches!(self, Self::ApiKey | Self::ApiKeyAndSession)
    }

    pub const fn needs_session(self) -> bool {
        matches!(self, Self::Session | Self::ApiKeyAndSession)
    }
}

struct Route {
    method: Method,
    path: &'static str,
    caller: Caller,
    /// `None` only on api-key routes, where a wrong key counts as a failed login instead.
    limit: Option<Limit>,
    handler: MethodRouter<FrontendState>,
}

impl FrontendState {
    pub fn new(
        accounts: Accounts,
        keys: ApiKeys,
        config: FrontendConfig,
        http: HttpConfig,
        turnstile: Option<Turnstile>,
    ) -> Self {
        Self {
            accounts,
            keys,
            config: Arc::new(config),
            http: Arc::new(http),
            turnstile,
            limits: Arc::new(Limits::new()),
            #[cfg(feature = "plugins")]
            plugins: None,
        }
    }

    /// The plugins asked about registrations and logins.
    #[cfg(feature = "plugins")]
    pub fn with_plugins(self, plugins: Option<Arc<open_shen_plugin_host::PluginHost>>) -> Self {
        Self { plugins, ..self }
    }

    pub fn client_ip(&self, peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
        self.http.client_ip(peer.ip(), headers)
    }
}

/// Every `/api/v1` route, each with its caller and limit.
///
/// `openapi.json` lists the same set; a test compares them.
fn routes() -> Vec<Route> {
    use Caller::{ApiKey, ApiKeyAndSession, Public, Session};
    use Limit::{General, Redeem, Register, Rename, SignIn};

    vec![
        route(Method::GET, "/openapi.json", Public, Some(General), spec),
        route(
            Method::POST,
            "/register",
            Public,
            Some(Register),
            session::register,
        ),
        route(Method::POST, "/login", Public, Some(SignIn), session::login),
        route(
            Method::POST,
            "/logout",
            Session,
            Some(General),
            session::logout,
        ),
        route(
            Method::GET,
            "/account",
            Session,
            Some(General),
            account::status,
        ),
        route(
            Method::PATCH,
            "/account/username",
            Session,
            Some(Rename),
            account::rename,
        ),
        route(
            Method::POST,
            "/account/delete",
            Session,
            Some(General),
            account::delete,
        ),
        route(
            Method::POST,
            "/account/reactivate",
            Public,
            Some(SignIn),
            account::reactivate,
        ),
        route(
            Method::POST,
            "/account/password",
            Session,
            Some(General),
            password::change,
        ),
        route(
            Method::POST,
            "/password-reset/tokens",
            ApiKey,
            None,
            password::reset_token,
        ),
        route(
            Method::POST,
            "/password-reset",
            Public,
            Some(Redeem),
            password::reset,
        ),
        route(
            Method::POST,
            "/email/verification-tokens",
            ApiKeyAndSession,
            None,
            email::verification_token,
        ),
        route(
            Method::POST,
            "/email/verify",
            Public,
            Some(Redeem),
            email::verify,
        ),
        route(
            Method::POST,
            "/email/change-tokens",
            ApiKeyAndSession,
            None,
            email::change_token,
        ),
        route(
            Method::POST,
            "/email/change",
            Public,
            Some(Redeem),
            email::change,
        ),
        route(
            Method::POST,
            "/game-login/tickets",
            ApiKeyAndSession,
            None,
            game_login::ticket,
        ),
        route(
            Method::POST,
            "/social/sign-in",
            ApiKey,
            None,
            social::sign_in,
        ),
        route(
            Method::POST,
            "/social/link",
            ApiKeyAndSession,
            None,
            social::link,
        ),
        route(
            Method::GET,
            "/account/identities",
            Session,
            Some(General),
            social::identities,
        ),
        route(
            Method::DELETE,
            "/account/identities/{provider}/{subject}",
            Session,
            Some(General),
            social::unlink,
        ),
    ]
}

fn route<H, T>(
    method: Method,
    path: &'static str,
    caller: Caller,
    limit: Option<Limit>,
    handler: H,
) -> Route
where
    H: Handler<T, FrontendState>,
    T: 'static,
{
    let filter = MethodFilter::try_from(method.clone()).expect("routes use standard methods");
    Route {
        method,
        path,
        caller,
        limit,
        handler: on(filter, handler),
    }
}

/// `/api/v1` with its CORS layer.
///
/// Needs `ConnectInfo<SocketAddr>` like `serve_http` gives.
pub fn router(state: FrontendState) -> Router {
    let mut api = Router::new();
    for route in routes() {
        let authenticated = from_fn_with_state((state.clone(), route.caller), authenticate);
        let mut handler = route.handler.route_layer(authenticated);
        if let Some(limit) = route.limit {
            handler = handler.route_layer(from_fn_with_state((state.clone(), limit), limit::limit));
        }

        let allowed = route.method;
        let handler = handler.fallback(move || method_not_allowed(allowed.clone()));
        api = api.route(route.path, handler);
    }

    let api = api
        .fallback(not_found)
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(from_fn(log_request))
        .with_state(state.clone());

    Router::new()
        .nest(PREFIX, api)
        .layer(cors(&state.config.cors_origins))
}

/// The API-key header is left out, so a browser can never send one cross-origin.
fn cors(origins: &[String]) -> CorsLayer {
    let origins = origins
        .iter()
        .map(|origin| HeaderValue::from_str(origin).expect("cors_origins checked by load_config"));

    CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_methods([Method::GET, Method::POST, Method::PATCH, Method::DELETE])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE])
        .expose_headers([header::RETRY_AFTER])
        .max_age(CORS_MAX_AGE)
}

async fn spec() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "application/json")], SPEC)
}

async fn not_found() -> ApiError {
    ApiError::new(ErrorCode::NotFound)
}

/// With the `Allow` header a 405 must carry.
async fn method_not_allowed(allowed: Method) -> Response {
    let mut response = ApiError::new(ErrorCode::MethodNotAllowed).into_response();
    let allowed = HeaderValue::from_str(allowed.as_str()).expect("a method name is a header value");
    response.headers_mut().insert(header::ALLOW, allowed);

    response
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::{Value, json};

    use super::*;

    const METHODS: [&str; 5] = ["get", "post", "put", "patch", "delete"];

    fn spec() -> Value {
        serde_json::from_str(SPEC).expect("openapi.json is JSON")
    }

    /// `(method, path)` of every operation in the spec.
    fn spec_operations(spec: &Value) -> BTreeSet<(String, String)> {
        let mut operations = BTreeSet::new();
        let paths = spec["paths"].as_object().expect("the spec has paths");
        for (path, item) in paths {
            for method in METHODS {
                if item.get(method).is_some() {
                    operations.insert((method.to_owned(), path.clone()));
                }
            }
        }

        operations
    }

    #[test]
    fn the_spec_is_openapi_3_1_served_under_the_prefix() {
        let spec = spec();
        assert!(spec["openapi"].as_str().unwrap().starts_with("3.1"));
        assert_eq!(spec["servers"][0]["url"], PREFIX);
    }

    #[test]
    fn every_route_is_in_the_spec_and_every_spec_operation_is_routed() {
        let routed: BTreeSet<_> = routes()
            .iter()
            .map(|route| (route.method.as_str().to_lowercase(), route.path.to_owned()))
            .collect();

        let listed = spec_operations(&spec());
        let unlisted: Vec<_> = routed.difference(&listed).collect();
        let unrouted: Vec<_> = listed.difference(&routed).collect();
        assert!(
            unlisted.is_empty(),
            "routes missing from openapi.json: {unlisted:?}"
        );
        assert!(
            unrouted.is_empty(),
            "openapi.json operations with no route: {unrouted:?}"
        );
    }

    #[test]
    fn every_operation_declares_its_routes_caller_as_its_security() {
        let spec = spec();
        for route in routes() {
            let method = route.method.as_str().to_lowercase();
            let operation = &spec["paths"][route.path][&method];
            let expected = match route.caller {
                Caller::Public => json!([]),
                Caller::Session => json!([{ "webSession": [] }]),
                Caller::ApiKey => json!([{ "apiKey": [] }]),
                Caller::ApiKeyAndSession => json!([{ "apiKey": [], "webSession": [] }]),
            };
            assert_eq!(operation["security"], expected, "{method} {}", route.path);
        }
    }

    #[test]
    fn every_error_code_is_in_the_spec_with_its_status_retcode_and_message() {
        let spec = spec();
        let listed = spec["x-error-codes"]
            .as_array()
            .expect("the spec has x-error-codes");
        assert_eq!(
            listed.len(),
            ErrorCode::ALL.len(),
            "x-error-codes lists another set"
        );
        for code in ErrorCode::ALL {
            let name = code.as_str();
            let entry = listed
                .iter()
                .find(|entry| entry["code"] == name)
                .unwrap_or_else(|| panic!("{name} is missing from x-error-codes"));
            assert_eq!(entry["status"], code.status().as_u16(), "{name}");
            assert_eq!(
                entry["retcode"],
                json!(code.retcode().map(|retcode| retcode.0)),
                "{name}"
            );
            assert_eq!(entry["message"], code.message(), "{name}");
        }

        let enumerated = &spec["components"]["schemas"]["Error"]["properties"]["code"]["enum"];
        let enumerated: BTreeSet<&str> = enumerated
            .as_array()
            .unwrap()
            .iter()
            .map(|code| code.as_str().unwrap())
            .collect();
        let names: BTreeSet<&str> = ErrorCode::ALL.iter().map(|code| code.as_str()).collect();
        assert_eq!(enumerated, names, "the Error schema's code enum");
    }

    #[test]
    fn every_operations_error_codes_match_its_error_responses() {
        let spec = spec();
        for (method, path) in spec_operations(&spec) {
            let operation = &spec["paths"][&path][&method];
            let listed: BTreeSet<&str> = operation["x-error-codes"]
                .as_array()
                .unwrap_or_else(|| panic!("{method} {path} has no x-error-codes"))
                .iter()
                .map(|code| code.as_str().unwrap())
                .collect();

            let mut described = BTreeSet::new();
            let responses = operation["responses"].as_object().unwrap();
            for (status, response) in responses {
                // A description names its codes in backticks, beside other quoted words.
                let text = response["description"].as_str().unwrap();
                let quoted = text.split('`').skip(1).step_by(2);
                for code in ErrorCode::ALL
                    .iter()
                    .filter(|code| quoted.clone().any(|word| word == code.as_str()))
                {
                    assert_eq!(code.status().as_str(), status, "{method} {path}: {code:?}");
                    described.insert(code.as_str());
                }
            }

            assert_eq!(listed, described, "{method} {path}");
        }
    }

    #[test]
    fn only_api_key_routes_skip_the_address_limit() {
        for route in routes() {
            let limited = route.limit.is_some();
            assert_eq!(limited, !route.caller.needs_api_key(), "{}", route.path);
        }
    }
}
