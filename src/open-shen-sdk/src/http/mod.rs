pub mod client_ip;
pub mod register;
pub mod turnstile;

use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;

/// `GET /healthz`, 200 with an empty body; sdk is global, so it answers no broker ping.
pub fn health() -> Router {
    Router::new().route("/healthz", get(StatusCode::OK))
}
