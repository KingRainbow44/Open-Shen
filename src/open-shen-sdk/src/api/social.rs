//! `/api/v1` social routes.

use std::net::{IpAddr, SocketAddr};

use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, StatusCode};
use open_shen_data::{AccountRow, IdentityRow};
use open_shen_types::UnixMillis;
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::accounts::{AccountError, Created};
use crate::api::FrontendState;
use crate::api::auth::{ApiKeyCaller, WebSession};
use crate::api::body::Body;
use crate::api::error::{ApiError, ErrorCode};
use crate::api::view::{AccountView, SessionView};
use crate::http::bounded;
use crate::http::envelope::Refused;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SignInRequest {
    provider: String,
    subject: String,
    #[serde(default)]
    reactivate: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct IdentityRequest {
    provider: String,
    subject: String,
}

#[derive(Serialize)]
pub(crate) struct SocialSignedIn {
    created: bool,
    account: AccountView,
    session: SessionView,
}

#[derive(Serialize)]
pub(crate) struct IdentityView {
    provider: String,
    subject: String,
    linked_at_ms: u64,
}

#[derive(Serialize)]
pub(crate) struct IdentityList {
    identities: Vec<IdentityView>,
}

/// A new account is asked of server plugins as a registration, and every sign-in as a login.
pub(crate) async fn sign_in(
    State(state): State<FrontendState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    key: ApiKeyCaller,
    Body(request): Body<SignInRequest>,
) -> Result<Json<SocialSignedIn>, ApiError> {
    let now = UnixMillis::now();
    let client = state.client_ip(peer, &headers);
    let found = state
        .accounts
        .social_account(&request.provider, &request.subject, now, |name| {
            admit(&state, name, client)
        });
    let (mut account, created) = bounded(found).await?;
    #[cfg(feature = "plugins")]
    if created == Created::AutoCreated {
        crate::plugin::registered(&state.plugins, &account, client);
    }
    #[cfg(feature = "plugins")]
    if let Some(reason) = crate::plugin::login_denied(&state.plugins, &account, client).await {
        return Err(ApiError::plugin_refused(&reason));
    }

    if account.deleted_at.is_some() {
        account = reactivate(&state, &account, request.reactivate, now).await?;
    }

    let session = bounded(state.accounts.issue_web_session(account.id, now)).await?;
    info!(
        "web session for account {} through {} by key {}",
        account.id, request.provider, key.name
    );

    Ok(Json(SocialSignedIn {
        created: created == Created::AutoCreated,
        account: AccountView::new(&account, now),
        session: (&session).into(),
    }))
}

pub(crate) async fn link(
    State(state): State<FrontendState>,
    key: ApiKeyCaller,
    session: WebSession,
    Body(request): Body<IdentityRequest>,
) -> Result<(StatusCode, Json<IdentityView>), ApiError> {
    let account = session.account.id;
    let linked = state.accounts.link_identity(
        account,
        &request.provider,
        &request.subject,
        UnixMillis::now(),
    );
    let linked = bounded(linked).await?;
    info!(
        "{} linked to account {account} by key {}",
        linked.provider, key.name
    );

    Ok((StatusCode::CREATED, Json(IdentityView::from(linked))))
}

pub(crate) async fn identities(
    State(state): State<FrontendState>,
    session: WebSession,
) -> Result<Json<IdentityList>, ApiError> {
    let rows = bounded(state.accounts.identities(session.account.id)).await?;
    let identities = rows.into_iter().map(IdentityView::from).collect();

    Ok(Json(IdentityList { identities }))
}

/// A segment that isn't UTF-8 once decoded can't name a linked identity.
pub(crate) async fn unlink(
    State(state): State<FrontendState>,
    session: WebSession,
    pair: Result<Path<(String, String)>, PathRejection>,
) -> Result<StatusCode, ApiError> {
    let Ok(Path((provider, subject))) = pair else {
        return Err(ApiError::new(ErrorCode::IdentityNotFound));
    };

    let account = session.account.id;
    match bounded(state.accounts.unlink_identity(account, &provider, &subject)).await {
        Ok(()) => {}
        // Purged since the session was checked.
        Err(Refused::Account(AccountError::UnknownAccount)) => {
            return Err(ApiError::new(ErrorCode::InvalidSession));
        }
        Err(other) => return Err(other.into()),
    }
    info!("{provider} unlinked from account {account}");

    Ok(StatusCode::NO_CONTENT)
}

#[cfg(feature = "plugins")]
async fn admit(state: &FrontendState, name: String, client: IpAddr) -> Result<(), AccountError> {
    match crate::plugin::register_denied(&state.plugins, &name, client).await {
        Some(reason) => Err(AccountError::PluginRefused(reason)),
        None => Ok(()),
    }
}

#[cfg(not(feature = "plugins"))]
async fn admit(_state: &FrontendState, _name: String, _client: IpAddr) -> Result<(), AccountError> {
    Ok(())
}

/// Past the grace the account stays deleted, reactivate or not.
async fn reactivate(
    state: &FrontendState,
    account: &AccountRow,
    requested: bool,
    now: UnixMillis,
) -> Result<AccountRow, ApiError> {
    if !requested {
        return Err(ApiError::deleted(account));
    }

    match bounded(state.accounts.reactivate(account.id, now)).await {
        Ok(row) => Ok(row),
        Err(Refused::Account(AccountError::UnknownAccount)) => Err(ApiError::deleted(account)),
        Err(refused) => Err(refused.into()),
    }
}

impl From<IdentityRow> for IdentityView {
    fn from(row: IdentityRow) -> Self {
        Self {
            provider: row.provider,
            subject: row.subject,
            linked_at_ms: row.created_at.0,
        }
    }
}
