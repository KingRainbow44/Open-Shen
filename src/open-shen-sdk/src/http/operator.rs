//! `POST /operator/login` and `/operator/logout`, the admin CLI's operator token.

use std::net::SocketAddr;

use axum::Json;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode};
use open_shen_types::UnixMillis;
use serde::{Deserialize, Serialize};

use crate::accounts::TokenSecret;
use crate::api::body::Body;
use crate::api::error::ApiError;
use crate::http::{SdkState, bounded};

pub const LOGIN_PATH: &str = "/operator/login";
pub const LOGOUT_PATH: &str = "/operator/logout";

#[derive(Deserialize)]
pub(crate) struct LoginRequest {
    username: String,
    password: String,
}

#[derive(Serialize)]
pub(crate) struct LoginReply {
    account_id: u32,
    token: String,
    expires_at_ms: u64,
}

#[derive(Deserialize)]
pub(crate) struct LogoutRequest {
    token: String,
}

pub(crate) async fn login(
    State(state): State<SdkState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Body(request): Body<LoginRequest>,
) -> Result<Json<LoginReply>, ApiError> {
    let client = state.client_ip(peer, &headers);
    let (username, password) = (&request.username, &request.password);
    let login = state
        .accounts
        .login_operator(username, password, client, UnixMillis::now());
    let (account, token) = bounded(login).await?;

    Ok(Json(LoginReply {
        account_id: account.id.0,
        token: token.secret.expose().to_owned(),
        expires_at_ms: token.expires_at.0,
    }))
}

/// An unknown or malformed token is already logged out.
pub(crate) async fn logout(
    State(state): State<SdkState>,
    Body(request): Body<LogoutRequest>,
) -> Result<StatusCode, ApiError> {
    if let Some(secret) = TokenSecret::parse(&request.token) {
        bounded(state.accounts.end_operator(&secret)).await?;
    }

    Ok(StatusCode::NO_CONTENT)
}
