//! The ticket the website hands to the game client's loopback callback.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use open_shen_types::UnixMillis;
use serde::Serialize;
use tracing::info;

use crate::api::FrontendState;
use crate::api::auth::{ApiKeyCaller, WebSession};
use crate::api::error::ApiError;
use crate::http::bounded;

#[derive(Serialize)]
pub(crate) struct GameLoginTicket {
    ticket: String,
    expires_at_ms: u64,
}

pub(crate) async fn ticket(
    State(state): State<FrontendState>,
    key: ApiKeyCaller,
    session: WebSession,
) -> Result<(StatusCode, Json<GameLoginTicket>), ApiError> {
    let account = &session.account;
    let issued = bounded(state.accounts.issue_game_login(account, UnixMillis::now())).await?;
    info!(
        "game login ticket for account {} by key {}",
        account.id, key.name
    );

    let ticket = GameLoginTicket {
        ticket: issued.secret.expose().to_owned(),
        expires_at_ms: issued.expires_at.0,
    };

    Ok((StatusCode::CREATED, Json(ticket)))
}
