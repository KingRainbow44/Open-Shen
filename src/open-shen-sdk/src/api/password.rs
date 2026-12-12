//! Password change, reset tokens and their redeem.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use open_shen_types::UnixMillis;
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::accounts::AccountError;
use crate::api::FrontendState;
use crate::api::auth::{ApiKeyCaller, WebSession};
use crate::api::body::Body;
use crate::api::error::{ApiError, ErrorCode};
use crate::api::view::SessionView;
use crate::http::bounded;
use crate::http::envelope::Refused;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeRequest {
    current_password: Option<String>,
    new_password: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResetTokenRequest {
    email: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResetRequest {
    token: String,
    new_password: String,
}

#[derive(Serialize)]
pub(crate) struct SessionOnly {
    session: SessionView,
}

#[derive(Serialize)]
pub(crate) struct OneTimeToken {
    account_id: u32,
    email: String,
    token: String,
    expires_at_ms: u64,
}

pub(crate) async fn change(
    State(state): State<FrontendState>,
    session: WebSession,
    Body(request): Body<ChangeRequest>,
) -> Result<Json<SessionOnly>, ApiError> {
    let changed = state.accounts.change_password(
        &session.account,
        request.current_password.as_deref(),
        &request.new_password,
        UnixMillis::now(),
    );
    let issued = match bounded(changed).await {
        Ok(issued) => issued,
        // Deleted or purged since the session was checked.
        Err(Refused::Account(AccountError::UnknownAccount | AccountError::Deleted)) => {
            return Err(ApiError::new(ErrorCode::InvalidSession));
        }
        Err(other) => return Err(other.into()),
    };

    Ok(Json(SessionOnly { session: (&issued).into() }))
}

/// Says `account_not_found` outright: only the website's server sees it.
pub(crate) async fn reset_token(
    State(state): State<FrontendState>,
    caller: ApiKeyCaller,
    Body(request): Body<ResetTokenRequest>,
) -> Result<(StatusCode, Json<OneTimeToken>), ApiError> {
    let issued = state
        .accounts
        .issue_password_reset(&request.email, UnixMillis::now());
    let (account, issued) = match bounded(issued).await {
        Ok(found) => found,
        Err(Refused::Account(AccountError::UnknownAccount)) => {
            return Err(ApiError::new(ErrorCode::AccountNotFound));
        }
        Err(other) => return Err(other.into()),
    };
    let Some(issued) = issued else {
        return Err(ApiError::deleted(&account));
    };

    info!(
        "password reset token for account {} by key {}",
        account.id, caller.name
    );

    let token = OneTimeToken {
        account_id: account.id.0,
        email: account.email.unwrap_or_default(),
        token: issued.secret.expose().to_owned(),
        expires_at_ms: issued.expires_at.0,
    };

    Ok((StatusCode::CREATED, Json(token)))
}

pub(crate) async fn reset(
    State(state): State<FrontendState>,
    Body(request): Body<ResetRequest>,
) -> Result<StatusCode, ApiError> {
    let reset =
        state
            .accounts
            .reset_password(&request.token, &request.new_password, UnixMillis::now());
    bounded(reset).await?;

    Ok(StatusCode::NO_CONTENT)
}
