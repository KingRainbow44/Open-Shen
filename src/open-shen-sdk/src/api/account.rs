//! Account status, the rename, the delete request and reactivation.

use std::net::SocketAddr;

use axum::Json;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode};
use open_shen_types::UnixMillis;
use serde::Deserialize;

use crate::accounts::{AccountError, Username};
use crate::api::FrontendState;
use crate::api::auth::WebSession;
use crate::api::body::Body;
use crate::api::error::{ApiError, ErrorCode};
use crate::api::limit::admit_rename;
use crate::api::view::{AccountView, SignedIn};
use crate::http::bounded;
use crate::http::envelope::Refused;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeleteRequest {
    current_password: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RenameRequest {
    username: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReactivateRequest {
    identifier: String,
    password: String,
}

pub(crate) async fn status(session: WebSession) -> Json<AccountView> {
    Json(AccountView::new(&session.account, UnixMillis::now()))
}

/// A malformed name is refused before it counts against the account's budget.
pub(crate) async fn rename(
    State(state): State<FrontendState>,
    session: WebSession,
    Body(request): Body<RenameRequest>,
) -> Result<Json<AccountView>, ApiError> {
    let username = Username::parse(&request.username).map_err(AccountError::from)?;
    let account = session.account.id;
    if let Err(retry_after_secs) = admit_rename(&state.accounts, account).await {
        return Err(ApiError::rate_limited(retry_after_secs));
    }

    let now = UnixMillis::now();
    let row = match bounded(state.accounts.rename(account, &username, now)).await {
        Ok(row) => row,
        // Purged since the session was checked.
        Err(Refused::Account(AccountError::UnknownAccount)) => {
            return Err(ApiError::new(ErrorCode::InvalidSession));
        }
        Err(other) => return Err(other.into()),
    };

    Ok(Json(AccountView::new(&row, now)))
}

pub(crate) async fn delete(
    State(state): State<FrontendState>,
    session: WebSession,
    Body(request): Body<DeleteRequest>,
) -> Result<(StatusCode, Json<AccountView>), ApiError> {
    let now = UnixMillis::now();
    let current = request.current_password.as_deref();
    let row = match bounded(state.accounts.delete_web(&session.account, current, now)).await {
        Ok(row) => row,
        // Purged since the session was checked.
        Err(Refused::Account(AccountError::UnknownAccount)) => {
            return Err(ApiError::new(ErrorCode::InvalidSession));
        }
        Err(other) => return Err(other.into()),
    };

    Ok((StatusCode::ACCEPTED, Json(AccountView::new(&row, now))))
}

pub(crate) async fn reactivate(
    State(state): State<FrontendState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Body(request): Body<ReactivateRequest>,
) -> Result<Json<SignedIn>, ApiError> {
    let now = UnixMillis::now();
    let client = state.client_ip(peer, &headers);
    let checked = bounded(state.accounts.check_web_password(
        &request.identifier,
        &request.password,
        client,
        now,
    ))
    .await?;

    // Asked before the reactivation, so a refused login leaves the delete pending.
    #[cfg(feature = "plugins")]
    if let Some(reason) = crate::plugin::login_denied(&state.plugins, &checked, client).await {
        return Err(ApiError::plugin_refused(&reason));
    }

    let (row, session) = bounded(state.accounts.reactivate_web(checked, now)).await?;

    Ok(Json(SignedIn::new(&row, &session, now)))
}
