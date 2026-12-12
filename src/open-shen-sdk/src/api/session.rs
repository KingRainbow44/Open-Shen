//! Register, login and logout.

use std::net::{IpAddr, SocketAddr};

use axum::Json;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode};
use open_shen_types::UnixMillis;
use serde::Deserialize;
use tracing::{debug, warn};

use crate::accounts::CreateAccount;
use crate::api::FrontendState;
use crate::api::auth::WebSession;
use crate::api::body::Body;
use crate::api::error::{ApiError, ErrorCode};
use crate::api::view::SignedIn;
use crate::http::bounded;
use crate::http::register::turnstile::TurnstileError;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RegisterRequest {
    username: String,
    email: Option<String>,
    password: String,
    captcha: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LoginRequest {
    identifier: String,
    password: String,
}

/// Cheapest check first: registration open, the captcha, server plugins, then `register_web`.
pub(crate) async fn register(
    State(state): State<FrontendState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Body(request): Body<RegisterRequest>,
) -> Result<(StatusCode, Json<SignedIn>), ApiError> {
    let client = state.client_ip(peer, &headers);
    check_captcha(&state, request.captcha.as_deref(), client).await?;

    #[cfg(feature = "plugins")]
    if let Some(reason) =
        crate::plugin::register_denied(&state.plugins, &request.username, client).await
    {
        return Err(ApiError::plugin_refused(&reason));
    }

    let new = CreateAccount {
        username: &request.username,
        // An empty form field is no email, as on the built-in page.
        email: request.email.as_deref().filter(|email| !email.is_empty()),
        password: &request.password,
        permissions: None,
    };
    let now = UnixMillis::now();
    let (account, session) = bounded(state.accounts.register_web(new, now)).await?;
    #[cfg(feature = "plugins")]
    crate::plugin::registered(&state.plugins, &account, client);

    #[cfg(feature = "plugins")]
    if let Some(reason) = crate::plugin::login_denied(&state.plugins, &account, client).await {
        bounded(state.accounts.end_web_session(&session.secret)).await?;
        return Err(ApiError::plugin_refused(&reason));
    }

    Ok((
        StatusCode::CREATED,
        Json(SignedIn::new(&account, &session, now)),
    ))
}

/// Turnstile is `Some` whenever registration is open, so `None` reads as closed.
async fn check_captcha(
    state: &FrontendState,
    captcha: Option<&str>,
    client: IpAddr,
) -> Result<(), ApiError> {
    let turnstile = match &state.turnstile {
        Some(turnstile) if state.accounts.registration_open() => turnstile,
        _ => return Err(ApiError::new(ErrorCode::RegistrationClosed)),
    };

    if let Err(error) = turnstile.verify(captcha.unwrap_or_default(), client).await {
        match error {
            TurnstileError::Unreachable(_) => warn!("/api/v1 registration refused, {error}"),
            _ => debug!("/api/v1 registration from {client} failed the captcha: {error}"),
        }
        return Err(ApiError::new(ErrorCode::CaptchaFailed));
    }

    Ok(())
}

pub(crate) async fn login(
    State(state): State<FrontendState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Body(request): Body<LoginRequest>,
) -> Result<Json<SignedIn>, ApiError> {
    let client = state.client_ip(peer, &headers);
    let now = UnixMillis::now();
    let login = state
        .accounts
        .login_web(&request.identifier, &request.password, client, now);
    let (account, session) = bounded(login).await?;

    let Some(session) = session else {
        return Err(ApiError::deleted(&account));
    };

    #[cfg(feature = "plugins")]
    if let Some(reason) = crate::plugin::login_denied(&state.plugins, &account, client).await {
        bounded(state.accounts.end_web_session(&session.secret)).await?;
        return Err(ApiError::plugin_refused(&reason));
    }

    Ok(Json(SignedIn::new(&account, &session, now)))
}

pub(crate) async fn logout(
    State(state): State<FrontendState>,
    session: WebSession,
) -> Result<StatusCode, ApiError> {
    bounded(state.accounts.end_web_session(&session.secret)).await?;

    Ok(StatusCode::NO_CONTENT)
}
