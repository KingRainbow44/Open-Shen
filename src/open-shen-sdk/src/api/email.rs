//! Email verification and change: tokens for the frontend, redeems for the player.

use crate::api::error::ApiError;

pub(crate) async fn verification_token() -> ApiError {
    ApiError::not_implemented()
}

pub(crate) async fn verify() -> ApiError {
    ApiError::not_implemented()
}

pub(crate) async fn change_token() -> ApiError {
    ApiError::not_implemented()
}

pub(crate) async fn change() -> ApiError {
    ApiError::not_implemented()
}
