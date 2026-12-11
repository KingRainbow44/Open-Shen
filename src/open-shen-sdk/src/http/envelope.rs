use std::borrow::Cow;

use axum::Json;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use tracing::error;

use crate::accounts::{AccountError, BanUntil, PasswordError};
use crate::http::announce::board_time;

/// The `{ retcode, message, data }` body.
///
/// The client reads `retcode`, never the HTTP status.
#[derive(Debug, Serialize)]
pub struct Api<T: Serialize> {
    pub retcode: i32,
    pub message: Cow<'static, str>,
    pub data: Option<T>,
}

impl<T: Serialize> Api<T> {
    pub fn ok(data: T) -> Self {
        Self {
            retcode: 0,
            message: Cow::Borrowed("OK"),
            data: Some(data),
        }
    }
}

impl Api<()> {
    pub fn fail(retcode: i32, message: impl Into<Cow<'static, str>>) -> Self {
        Self { retcode, message: message.into(), data: None }
    }
}

impl<T: Serialize> IntoResponse for Api<T> {
    fn into_response(self) -> Response {
        Json(self).into_response()
    }
}

/// Shield, granter and device groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ApiRetcode {
    Success = 0,
    Fail = -1,
    SystemError = -101,
    ParameterError = -103,
    LoginFailed = -111,
    NetworkAtRisk = -115,
    AccountBanned = -201,
    AccountNotFound = -216,
    SessionKeyError = -3201,
}

/// The ma-passport group, whose client code reads its own range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum PassportRetcode {
    Success = 0,
    InvalidRequest = -1,
    DecryptFailed = -10,
    ReloginRequired = -101,
    ParameterError = -3001,
    PasswordFormat = -3004,
    AccountNotExist = -3203,
    WrongPassword = -3208,
}

impl ApiRetcode {
    pub const fn message(self) -> &'static str {
        match self {
            Self::Success => "OK",
            Self::Fail => "Failed",
            Self::SystemError => "System error",
            Self::ParameterError => "Invalid parameter",
            Self::LoginFailed => "Login failed, please try again",
            Self::NetworkAtRisk => "Request failed: current network environment is at risk",
            Self::AccountBanned => "This account is banned",
            Self::AccountNotFound => "Wrong account or password",
            Self::SessionKeyError => "Login expired, please log in again",
        }
    }

    pub fn fail(self) -> Api<()> {
        Api::fail(self as i32, self.message())
    }

    pub fn from_error(error: &AccountError) -> Self {
        match error {
            AccountError::Password(PasswordError::Length(_)) | AccountError::Name(_) => {
                Self::ParameterError
            }
            AccountError::Password(_)
            | AccountError::Throttled { .. }
            | AccountError::EmailUnverified => Self::LoginFailed,
            AccountError::UnknownAccount | AccountError::WrongPassword | AccountError::Deleted => {
                Self::AccountNotFound
            }
            AccountError::TokenRejected => Self::SessionKeyError,
            AccountError::Banned { .. } => Self::AccountBanned,
            _ => Self::SystemError,
        }
    }
}

impl PassportRetcode {
    pub const fn message(self) -> &'static str {
        match self {
            Self::Success => "OK",
            Self::InvalidRequest => "Invalid request",
            Self::DecryptFailed => "Unable to decrypt credentials",
            Self::ReloginRequired => "For account safety, please log in again",
            Self::ParameterError => "Passport parameter error",
            Self::PasswordFormat => "Password format error",
            Self::AccountNotExist => "Account does not exist",
            Self::WrongPassword => "Account or password error",
        }
    }

    pub fn fail(self) -> Api<()> {
        Api::fail(self as i32, self.message())
    }

    pub fn from_error(error: &AccountError) -> Self {
        match error {
            AccountError::Password(PasswordError::Length(_)) | AccountError::Name(_) => {
                Self::PasswordFormat
            }
            AccountError::Password(_) => Self::DecryptFailed,
            AccountError::UnknownAccount | AccountError::Deleted => Self::AccountNotExist,
            AccountError::WrongPassword => Self::WrongPassword,
            AccountError::TokenRejected => Self::ReloginRequired,
            _ => Self::InvalidRequest,
        }
    }
}

/// Why a handler that touches the store refuses.
#[derive(Debug)]
pub(crate) enum Refused {
    Account(AccountError),
    TimedOut,
}

impl From<AccountError> for Refused {
    fn from(error: AccountError) -> Self {
        Self::Account(error)
    }
}

/// The shield, granter and device answer, with the ban or throttle text when it has one.
pub(crate) fn api_refusal(refused: &Refused, path: &str) -> Api<()> {
    let Refused::Account(error) = refused else {
        return timed_out(path, ApiRetcode::SystemError.fail());
    };
    let code = ApiRetcode::from_error(error);
    with_text(error, path, code as i32, code.message())
}

pub(crate) fn passport_refusal(refused: &Refused, path: &str) -> Api<()> {
    let Refused::Account(error) = refused else {
        return timed_out(path, PassportRetcode::InvalidRequest.fail());
    };
    let code = PassportRetcode::from_error(error);
    with_text(error, path, code as i32, code.message())
}

fn timed_out(path: &str, answer: Api<()>) -> Api<()> {
    error!("{path}: the account store did not answer within 10 s");
    answer
}

fn with_text(error: &AccountError, path: &str, code: i32, fixed: &'static str) -> Api<()> {
    if matches!(error, AccountError::Store(_) | AccountError::Hash(_)) {
        error!("{path}: {error}");
    }

    match refusal_text(error) {
        Some(text) => Api::fail(code, text),
        None => Api::fail(code, fixed),
    }
}

/// `None` keeps the code's fixed text.
fn refusal_text(error: &AccountError) -> Option<String> {
    match error {
        AccountError::Banned { until, reason } => {
            let until = match until {
                BanUntil::Permanent => "forever".to_owned(),
                BanUntil::At(at) => {
                    let secs = at.as_secs().try_into().unwrap_or(i64::MAX);
                    format!("until {} UTC", board_time(secs, 0))
                }
            };
            let reason = if reason.is_empty() {
                String::new()
            } else {
                format!(": {reason}")
            };

            Some(format!("This account is banned {until}{reason}"))
        }
        AccountError::Throttled { retry_after_secs } => {
            let minutes = retry_after_secs.div_ceil(60).max(1);
            Some(format!(
                "Too many failed logins. Try again in {minutes} minutes."
            ))
        }
        AccountError::EmailUnverified => {
            Some("Verify your email address before you log in.".to_owned())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::UnixMillis;
    use serde_json::json;

    use super::*;

    #[test]
    fn ok_envelope_serialises_retcode_message_and_data() {
        let body = serde_json::to_value(Api::ok(json!({ "a": 1 }))).unwrap();
        assert_eq!(
            body,
            json!({ "retcode": 0, "message": "OK", "data": { "a": 1 } })
        );
    }

    #[test]
    fn fail_envelope_serialises_data_as_null() {
        let body = serde_json::to_value(ApiRetcode::ParameterError.fail()).unwrap();
        assert_eq!(
            body,
            json!({ "retcode": -103, "message": "Invalid parameter", "data": null })
        );
    }

    #[test]
    fn account_errors_map_to_each_groups_codes() {
        let cases = [
            (AccountError::UnknownAccount, -216, -3203),
            (AccountError::WrongPassword, -216, -3208),
            (AccountError::TokenRejected, -3201, -101),
            (AccountError::Deleted, -216, -3203),
            (AccountError::Throttled { retry_after_secs: 1 }, -111, -1),
            (AccountError::EmailUnverified, -111, -1),
            (
                AccountError::Password(PasswordError::PlainRefused),
                -111,
                -10,
            ),
            (
                AccountError::Password(PasswordError::Length(3)),
                -103,
                -3004,
            ),
        ];

        for (error, api, passport) in cases {
            assert_eq!(ApiRetcode::from_error(&error) as i32, api, "{error}");
            assert_eq!(
                PassportRetcode::from_error(&error) as i32,
                passport,
                "{error}"
            );
        }
    }

    #[test]
    fn a_ban_answer_carries_the_end_and_the_reason() {
        let banned = AccountError::Banned {
            until: BanUntil::At(UnixMillis(1_763_300_000_000)),
            reason: "cheating".into(),
        };
        let answer = api_refusal(&Refused::Account(banned), "/p");
        assert_eq!(
            answer.message,
            "This account is banned until 2025-11-16 13:33:20 UTC: cheating"
        );
        let forever = AccountError::Banned { until: BanUntil::Permanent, reason: String::new() };
        let answer = api_refusal(&Refused::Account(forever), "/p");
        assert_eq!(answer.message, "This account is banned forever");
    }

    #[test]
    fn a_throttled_answer_names_the_minutes_left() {
        let throttled = AccountError::Throttled { retry_after_secs: 61 };
        let answer = passport_refusal(&Refused::Account(throttled), "/p");
        assert_eq!(
            answer.message,
            "Too many failed logins. Try again in 2 minutes."
        );
        assert_eq!(answer.retcode, -1);
        let answer = api_refusal(&Refused::Account(AccountError::UnknownAccount), "/p");
        assert_eq!(answer.message, "Wrong account or password");
        assert_eq!(api_refusal(&Refused::TimedOut, "/p").retcode, -101);
    }
}
