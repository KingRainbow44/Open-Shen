//! The ticket the website hands to the game client's loopback callback.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use open_shen_types::UnixMillis;
use serde::Serialize;
use tracing::info;

use crate::accounts::AccountError;
use crate::api::FrontendState;
use crate::api::auth::{ApiKeyCaller, WebSession};
use crate::api::error::{ApiError, ErrorCode};
use crate::http::bounded;
use crate::http::envelope::Refused;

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
    let issued = bounded(state.accounts.issue_game_login(account, UnixMillis::now()))
        .await
        .map_err(|refused| match refused {
            // A new password ended this web session while the ticket was being made.
            Refused::Account(AccountError::WrongPassword) => {
                ApiError::new(ErrorCode::InvalidSession)
            }
            other => other.into(),
        })?;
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
