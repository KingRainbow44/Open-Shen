use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use open_shen_data::AccountRow;
use open_shen_types::Retcode;
use serde_json::{Map, Value};
use tracing::error;

use crate::accounts::{AccountError, BanUntil, NameError, PasswordError, PasswordPolicy};
use crate::http::envelope::Refused;

/// Every error `/api/v1` answers.
///
/// Keep in sync with `x-error-codes` in `openapi.json`; a test compares them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCode {
    BadRequest,
    NotFound,
    MethodNotAllowed,
    Internal,
    Unavailable,
    InvalidApiKey,
    InvalidSession,
    InvalidToken,
    RateLimited,
    CaptchaFailed,
    RegistrationClosed,
    InvalidUsername,
    InvalidEmail,
    InvalidPassword,
    EmailRequired,
    UsernameTaken,
    EmailTaken,
    InvalidCredentials,
    WrongPassword,
    AccountNotFound,
    AccountBanned,
    AccountDeleted,
    EmailUnverified,
    NoEmail,
    EmailAlreadyVerified,
    InvalidIdentity,
    IdentityTaken,
    IdentityNotFound,
    LastSignInMethod,
    PluginRefused,
}

impl ErrorCode {
    pub const ALL: [Self; 30] = [
        Self::BadRequest,
        Self::NotFound,
        Self::MethodNotAllowed,
        Self::Internal,
        Self::Unavailable,
        Self::InvalidApiKey,
        Self::InvalidSession,
        Self::InvalidToken,
        Self::RateLimited,
        Self::CaptchaFailed,
        Self::RegistrationClosed,
        Self::InvalidUsername,
        Self::InvalidEmail,
        Self::InvalidPassword,
        Self::EmailRequired,
        Self::UsernameTaken,
        Self::EmailTaken,
        Self::InvalidCredentials,
        Self::WrongPassword,
        Self::AccountNotFound,
        Self::AccountBanned,
        Self::AccountDeleted,
        Self::EmailUnverified,
        Self::NoEmail,
        Self::EmailAlreadyVerified,
        Self::InvalidIdentity,
        Self::IdentityTaken,
        Self::IdentityNotFound,
        Self::LastSignInMethod,
        Self::PluginRefused,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BadRequest => "bad_request",
            Self::NotFound => "not_found",
            Self::MethodNotAllowed => "method_not_allowed",
            Self::Internal => "internal",
            Self::Unavailable => "unavailable",
            Self::InvalidApiKey => "invalid_api_key",
            Self::InvalidSession => "invalid_session",
            Self::InvalidToken => "invalid_token",
            Self::RateLimited => "rate_limited",
            Self::CaptchaFailed => "captcha_failed",
            Self::RegistrationClosed => "registration_closed",
            Self::InvalidUsername => "invalid_username",
            Self::InvalidEmail => "invalid_email",
            Self::InvalidPassword => "invalid_password",
            Self::EmailRequired => "email_required",
            Self::UsernameTaken => "username_taken",
            Self::EmailTaken => "email_taken",
            Self::InvalidCredentials => "invalid_credentials",
            Self::WrongPassword => "wrong_password",
            Self::AccountNotFound => "account_not_found",
            Self::AccountBanned => "account_banned",
            Self::AccountDeleted => "account_deleted",
            Self::EmailUnverified => "email_unverified",
            Self::NoEmail => "no_email",
            Self::EmailAlreadyVerified => "email_already_verified",
            Self::InvalidIdentity => "invalid_identity",
            Self::IdentityTaken => "identity_taken",
            Self::IdentityNotFound => "identity_not_found",
            Self::LastSignInMethod => "last_sign_in_method",
            Self::PluginRefused => "plugin_refused",
        }
    }

    pub const fn status(self) -> StatusCode {
        match self {
            Self::BadRequest
            | Self::InvalidToken
            | Self::CaptchaFailed
            | Self::InvalidUsername
            | Self::InvalidEmail
            | Self::InvalidPassword
            | Self::EmailRequired
            | Self::InvalidIdentity => StatusCode::BAD_REQUEST,
            Self::InvalidApiKey | Self::InvalidSession | Self::InvalidCredentials => {
                StatusCode::UNAUTHORIZED
            }
            Self::RegistrationClosed
            | Self::WrongPassword
            | Self::AccountBanned
            | Self::AccountDeleted
            | Self::EmailUnverified
            | Self::PluginRefused => StatusCode::FORBIDDEN,
            Self::NotFound | Self::AccountNotFound | Self::IdentityNotFound => {
                StatusCode::NOT_FOUND
            }
            Self::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
            Self::UsernameTaken
            | Self::EmailTaken
            | Self::NoEmail
            | Self::EmailAlreadyVerified
            | Self::IdentityTaken
            | Self::LastSignInMethod => StatusCode::CONFLICT,
            Self::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR,
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        }
    }

    /// The game's code for the same refusal, where the game has one.
    pub const fn retcode(self) -> Option<Retcode> {
        match self {
            Self::Internal => Some(Retcode::SVR_ERROR),
            Self::Unavailable => Some(Retcode::SYSTEM_BUSY),
            Self::InvalidSession | Self::InvalidToken => Some(Retcode::TOKEN_ERROR),
            Self::RateLimited => Some(Retcode::FREQUENT),
            Self::RegistrationClosed => Some(Retcode::STOP_REGISTER),
            Self::InvalidCredentials | Self::WrongPassword => Some(Retcode::ACCOUNT_VEIRFY_ERROR),
            Self::AccountNotFound | Self::AccountDeleted => Some(Retcode::ACCOUNT_NOT_EXIST),
            Self::AccountBanned => Some(Retcode::ACCOUNT_FREEZE),
            _ => None,
        }
    }

    pub const fn message(self) -> &'static str {
        match self {
            Self::BadRequest => "The request is not valid.",
            Self::NotFound => "There is no such endpoint.",
            Self::MethodNotAllowed => "The endpoint does not take this method.",
            Self::Internal => "Something went wrong. Please try again later.",
            Self::Unavailable => "The account service did not answer in time.",
            Self::InvalidApiKey => "The API key is missing or not valid.",
            Self::InvalidSession => "The session is missing, expired or signed out.",
            Self::InvalidToken => "The token is unknown, expired or already used.",
            Self::RateLimited => "Too many requests. Please try again later.",
            Self::CaptchaFailed => "The captcha check failed.",
            Self::RegistrationClosed => "Registration is closed.",
            Self::InvalidUsername => "Usernames are 3 to 64 letters, digits or _.@+- characters.",
            Self::InvalidEmail => "That email address is not valid.",
            Self::InvalidPassword => "Passwords are 8 to 128 characters long.",
            Self::EmailRequired => "An email address is required.",
            Self::UsernameTaken => "That username is taken.",
            Self::EmailTaken => "That email address is already registered.",
            Self::InvalidCredentials => "Wrong account or password.",
            Self::WrongPassword => "The current password is wrong.",
            Self::AccountNotFound => "There is no such account.",
            Self::AccountBanned => "This account is banned.",
            Self::AccountDeleted => "This account is deleted.",
            Self::EmailUnverified => "The email address is not verified.",
            Self::NoEmail => "The account has no email address.",
            Self::EmailAlreadyVerified => "The email address is already verified.",
            Self::InvalidIdentity => "The provider or subject is not valid.",
            Self::IdentityTaken => "That sign-in is linked to another account.",
            Self::IdentityNotFound => "That sign-in is not linked to this account.",
            Self::LastSignInMethod => "The account's last way to sign in cannot be removed.",
            Self::PluginRefused => "A server plugin refused this.",
        }
    }
}

/// `{ code, message, retcode?, details? }` with the code's HTTP status.
#[derive(Debug)]
pub struct ApiError {
    pub code: ErrorCode,
    pub details: Map<String, Value>,
}

impl ApiError {
    pub fn new(code: ErrorCode) -> Self {
        Self { code, details: Map::new() }
    }

    pub fn with(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.details.insert(key.to_owned(), value.into());
        self
    }

    pub fn bad_request(reason: impl Into<String>) -> Self {
        Self::new(ErrorCode::BadRequest).with("reason", reason.into())
    }

    pub fn rate_limited(retry_after_secs: u64) -> Self {
        Self::new(ErrorCode::RateLimited).with("retry_after_secs", retry_after_secs)
    }

    /// `reason` is the plugin's own text.
    pub fn plugin_refused(reason: &str) -> Self {
        Self::new(ErrorCode::PluginRefused).with("reason", reason)
    }

    /// `purge_after_ms` is when reactivation stops working.
    pub fn deleted(account: &AccountRow) -> Self {
        let purge_after = account.purge_after.unwrap_or_default();
        Self::new(ErrorCode::AccountDeleted).with("purge_after_ms", purge_after.0)
    }

    /// `until_ms` is `null` for a permanent ban.
    pub fn banned(until: BanUntil, reason: &str) -> Self {
        let (permanent, until_ms) = match until {
            BanUntil::Permanent => (true, Value::Null),
            BanUntil::At(at) => (false, Value::from(at.0)),
        };
        Self::new(ErrorCode::AccountBanned)
            .with("permanent", permanent)
            .with("until_ms", until_ms)
            .with("reason", reason)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let code = self.code;
        let mut body = Map::new();
        body.insert("code".into(), code.as_str().into());
        body.insert("message".into(), code.message().into());
        if let Some(retcode) = code.retcode() {
            body.insert("retcode".into(), retcode.0.into());
        }

        let retry_after = self.details.get("retry_after_secs").and_then(Value::as_u64);
        if !self.details.is_empty() {
            body.insert("details".into(), Value::Object(self.details));
        }

        let mut response = (code.status(), Json(Value::Object(body))).into_response();
        if let Some(secs) = retry_after {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(secs));
        }

        response
    }
}

impl From<AccountError> for ApiError {
    fn from(error: AccountError) -> Self {
        let code = match error {
            AccountError::Name(NameError::NotEmail) => ErrorCode::InvalidEmail,
            AccountError::Name(name) => {
                return Self::new(ErrorCode::InvalidUsername).with("reason", name.to_string());
            }
            AccountError::Password(PasswordError::Length(_)) => {
                let policy = PasswordPolicy::DEFAULT;
                return Self::new(ErrorCode::InvalidPassword)
                    .with("min_chars", policy.min_chars)
                    .with("max_chars", policy.max_chars);
            }
            AccountError::Password(password) => return Self::bad_request(password.to_string()),
            AccountError::UnknownAccount | AccountError::WrongPassword => {
                ErrorCode::InvalidCredentials
            }
            AccountError::Throttled { retry_after_secs } => {
                return Self::rate_limited(retry_after_secs);
            }
            AccountError::TokenRejected => ErrorCode::InvalidToken,
            AccountError::Banned { until, reason } => return Self::banned(until, &reason),
            AccountError::Deleted => ErrorCode::AccountDeleted,
            AccountError::RegistrationClosed => ErrorCode::RegistrationClosed,
            AccountError::UsernameTaken => ErrorCode::UsernameTaken,
            AccountError::EmailTaken => ErrorCode::EmailTaken,
            AccountError::EmailUnverified => ErrorCode::EmailUnverified,
            AccountError::EmailRequired => ErrorCode::EmailRequired,
            AccountError::NoEmail => ErrorCode::NoEmail,
            AccountError::EmailAlreadyVerified => ErrorCode::EmailAlreadyVerified,
            AccountError::CurrentPasswordWrong => ErrorCode::WrongPassword,
            AccountError::InvalidIdentity(reason) => {
                return Self::new(ErrorCode::InvalidIdentity).with("reason", reason);
            }
            AccountError::IdentityTaken => ErrorCode::IdentityTaken,
            AccountError::UnknownIdentity => ErrorCode::IdentityNotFound,
            AccountError::LastSignInMethod => ErrorCode::LastSignInMethod,
            AccountError::PluginRefused(reason) => return Self::plugin_refused(&reason),
            AccountError::BanEndPassed | AccountError::Hash(_) | AccountError::Store(_) => {
                error!("/api/v1: {error}");
                ErrorCode::Internal
            }
        };

        Self::new(code)
    }
}

impl From<Refused> for ApiError {
    fn from(refused: Refused) -> Self {
        match refused {
            Refused::Account(error) => error.into(),
            Refused::TimedOut => {
                error!("/api/v1: the account store did not answer within 10 s");
                Self::new(ErrorCode::Unavailable)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use open_shen_types::UnixMillis;
    use serde_json::json;

    use super::*;

    async fn body(error: ApiError) -> (StatusCode, Option<HeaderValue>, Value) {
        let response = error.into_response();
        let status = response.status();
        let retry_after = response.headers().get(header::RETRY_AFTER).cloned();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, retry_after, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn a_rate_limit_answers_429_with_its_retcode_details_and_retry_after() {
        let (status, retry_after, body) = body(ApiError::rate_limited(90)).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(retry_after, Some(HeaderValue::from(90)));
        assert_eq!(
            body,
            json!({
                "code": "rate_limited",
                "message": "Too many requests. Please try again later.",
                "retcode": 3,
                "details": { "retry_after_secs": 90 },
            })
        );
    }

    #[tokio::test]
    async fn an_error_without_a_retcode_or_details_leaves_both_out() {
        let (status, _, body) = body(ApiError::new(ErrorCode::NoEmail)).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            body,
            json!({ "code": "no_email", "message": "The account has no email address." })
        );
    }

    #[tokio::test]
    async fn a_ban_carries_its_end_and_reason() {
        let banned = AccountError::Banned {
            until: BanUntil::At(UnixMillis(1_700_000_000_000)),
            reason: "cheating".into(),
        };
        let (status, _, body) = body(banned.into()).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            body["details"],
            json!({ "permanent": false, "until_ms": 1_700_000_000_000_u64, "reason": "cheating" })
        );
        assert_eq!(body["retcode"], 13);
    }

    #[test]
    fn an_unknown_account_and_a_wrong_password_answer_alike() {
        let unknown = ApiError::from(AccountError::UnknownAccount);
        let wrong = ApiError::from(AccountError::WrongPassword);
        assert_eq!(unknown.code, ErrorCode::InvalidCredentials);
        assert_eq!(wrong.code, unknown.code);
        assert_eq!(wrong.details, unknown.details);
    }

    #[test]
    fn every_code_is_snake_case_and_listed_once() {
        let mut seen = std::collections::HashSet::new();
        for code in ErrorCode::ALL {
            let text = code.as_str();
            assert!(
                text.bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
            );
            assert!(seen.insert(text), "{text} twice");
        }
    }
}
