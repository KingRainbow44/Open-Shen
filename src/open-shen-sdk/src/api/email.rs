//! Email verification and change: tokens for the frontend, redeems for the player.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use open_shen_types::UnixMillis;
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::accounts::IssuedToken;
use crate::api::FrontendState;
use crate::api::auth::{ApiKeyCaller, WebSession};
use crate::api::body::Body;
use crate::api::error::ApiError;
use crate::http::bounded;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TokenRequest {
    token: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeTokenRequest {
    new_email: String,
    current_password: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct OneTimeToken {
    account_id: u32,
    /// Where the frontend mails the token.
    email: String,
    token: String,
    expires_at_ms: u64,
}

type Issued = (StatusCode, Json<OneTimeToken>);

pub(crate) async fn verification_token(
    State(state): State<FrontendState>,
    key: ApiKeyCaller,
    session: WebSession,
) -> Result<Issued, ApiError> {
    let account = &session.account;
    let (email, issued) = bounded(
        state
            .accounts
            .issue_email_verification(account, UnixMillis::now()),
    )
    .await?;

    info!(
        "email verification token for account {} by key {}",
        account.id, key.name
    );

    Ok(issued_answer(account.id.0, email, &issued))
}

pub(crate) async fn verify(
    State(state): State<FrontendState>,
    Body(request): Body<TokenRequest>,
) -> Result<StatusCode, ApiError> {
    let now = UnixMillis::now();
    bounded(state.accounts.verify_email(&request.token, now)).await?;

    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn change_token(
    State(state): State<FrontendState>,
    key: ApiKeyCaller,
    session: WebSession,
    Body(request): Body<ChangeTokenRequest>,
) -> Result<Issued, ApiError> {
    let account = &session.account;
    let (email, issued) = bounded(state.accounts.issue_email_change(
        account,
        &request.new_email,
        request.current_password.as_deref(),
        UnixMillis::now(),
    ))
    .await?;

    info!(
        "email change token for account {} by key {}",
        account.id, key.name
    );

    Ok(issued_answer(account.id.0, email, &issued))
}

pub(crate) async fn change(
    State(state): State<FrontendState>,
    Body(request): Body<TokenRequest>,
) -> Result<StatusCode, ApiError> {
    let now = UnixMillis::now();
    bounded(state.accounts.change_email(&request.token, now)).await?;

    Ok(StatusCode::NO_CONTENT)
}

fn issued_answer(account_id: u32, email: String, issued: &IssuedToken) -> Issued {
    let token = OneTimeToken {
        account_id,
        email,
        token: issued.secret.expose().to_owned(),
        expires_at_ms: issued.expires_at.0,
    };

    (StatusCode::CREATED, Json(token))
}
