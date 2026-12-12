use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::{StatusCode, Uri, header};
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;

use crate::http::SdkState;

pub(crate) const OAUTH_PATH: &str = "/single-page/third-party-oauth.html";
const NOT_OFFERED: &str = include_str!("../../static/pages/third_party_oauth.html");

#[derive(Deserialize)]
pub(crate) struct OAuthQuery {
    #[serde(default)]
    callback: String,
}

/// `GET {P}/single-page/third-party-oauth.html`, opened in the player's own browser.
///
/// Sends the client's query on to `<frontend_url>/game-login`.
pub(crate) async fn oauth_page(
    State(state): State<SdkState>,
    uri: Uri,
    query: Result<Query<OAuthQuery>, QueryRejection>,
) -> Response {
    let frontend_url = state
        .config
        .frontend
        .as_ref()
        .and_then(|frontend| frontend.frontend_url.as_deref());
    let Some(frontend_url) = frontend_url else {
        return Html(NOT_OFFERED).into_response();
    };

    let Ok(Query(query)) = query else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !is_game_callback(&query.callback) {
        return StatusCode::BAD_REQUEST.into_response();
    }

    let target = format!(
        "{frontend_url}/game-login?{}",
        uri.query().unwrap_or_default()
    );

    (StatusCode::FOUND, [(header::LOCATION, target)]).into_response()
}

/// `http://127.0.0.1:<port>/callback/`, the loopback listener the client waits on.
fn is_game_callback(callback: &str) -> bool {
    let port = callback
        .strip_prefix("http://127.0.0.1:")
        .and_then(|rest| rest.strip_suffix("/callback/"));

    port.is_some_and(|port| {
        port.bytes().all(|byte| byte.is_ascii_digit())
            && port.parse::<u16>().is_ok_and(|port| port != 0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_clients_loopback_callback_is_accepted() {
        assert!(is_game_callback("http://127.0.0.1:52417/callback/"));
        assert!(is_game_callback("http://127.0.0.1:1/callback/"));
        for bad in [
            "",
            "http://127.0.0.1:0/callback/",
            "http://127.0.0.1:65536/callback/",
            "http://127.0.0.1:+80/callback/",
            "http://127.0.0.1/callback/",
            "http://127.0.0.1:80/callback",
            "http://127.0.0.1:80/callback/x",
            "https://127.0.0.1:80/callback/",
            "http://localhost:80/callback/",
            "http://127.0.0.1.evil.com:80/callback/",
            "http://127.0.0.1:80@evil.com/callback/",
        ] {
            assert!(!is_game_callback(bad), "{bad}");
        }
    }
}
