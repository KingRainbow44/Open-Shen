//! `/api/v1` session routes.

use open_shen_types::UnixMillis;
use reqwest::StatusCode;
use reqwest::header::RETRY_AFTER;
use serde_json::{Value, json};

use crate::harness::{BAD_CAPTCHA, Harness, PASSWORD, answer, error_code, harness, harness_with};

fn register_body(username: &str, email: Option<&str>, password: &str) -> Value {
    let mut body = json!({ "username": username, "password": password, "captcha": "ok" });
    if let Some(email) = email {
        body["email"] = email.into();
    }

    body
}

async fn register(harness: &Harness, body: &Value) -> (StatusCode, Value) {
    answer(harness.post("/register").json(body)).await
}

async fn login(harness: &Harness, identifier: &str, password: &str) -> (StatusCode, Value) {
    let body = json!({ "identifier": identifier, "password": password });
    answer(harness.post("/login").json(&body)).await
}

/// The session the body carries opens `accounts.web_session` for the body's account.
async fn assert_working_session(harness: &Harness, body: &Value) {
    let token = body["session"]["token"].as_str().unwrap();
    let row = harness
        .accounts
        .web_session(token, UnixMillis::now())
        .await
        .unwrap();
    assert_eq!(body["account"]["id"], row.id.0);
}

#[tokio::test]
async fn register_creates_an_account_with_the_default_permissions_and_signs_it_in() {
    let harness = harness().await;
    let body = register_body("Nahida", Some("nahida@sumeru.com"), PASSWORD);

    let (status, body) = register(&harness, &body).await;

    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["account"]["username"], "nahida");
    assert_eq!(body["account"]["email"], "nahida@sumeru.com");
    assert_eq!(body["account"]["email_verified"], false);
    assert_eq!(body["account"]["has_password"], true);
    assert_working_session(&harness, &body).await;

    let row = harness
        .store
        .account_by_username("nahida")
        .await
        .unwrap()
        .unwrap();
    let defaults = harness.config.default_permission_set().unwrap();
    assert_eq!(row.permissions, defaults);
}

#[tokio::test]
async fn a_failed_or_missing_captcha_creates_nothing() {
    let harness = harness().await;
    let mut body = register_body("nahida", None, PASSWORD);
    body["captcha"] = BAD_CAPTCHA.into();

    let (status, refused) = register(&harness, &body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error_code(&refused, "captcha_failed");

    body.as_object_mut().unwrap().remove("captcha");
    let (status, refused) = register(&harness, &body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error_code(&refused, "captcha_failed");

    let found = harness.store.account_by_username("nahida").await.unwrap();
    assert!(found.is_none());
}

#[tokio::test]
async fn closed_registration_answers_registration_closed() {
    let harness = harness_with("registration = \"closed\"", "").await;
    let body = register_body("nahida", None, PASSWORD);

    let (status, refused) = register(&harness, &body).await;

    assert_eq!(status, StatusCode::FORBIDDEN);
    error_code(&refused, "registration_closed");
    assert_eq!(refused["retcode"], 10);
}

#[tokio::test]
async fn required_verification_needs_an_email_to_register() {
    let frontend = "frontend_url = \"https://account.example.com\"\n\
                    require_email_verification = true";
    let harness = harness_with("", frontend).await;

    let (status, refused) = register(&harness, &register_body("nahida", None, PASSWORD)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error_code(&refused, "email_required");

    let with_email = register_body("nahida", Some("nahida@sumeru.com"), PASSWORD);
    let (status, _) = register(&harness, &with_email).await;
    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
async fn a_taken_username_answers_username_taken() {
    let harness = harness().await;
    harness.account("nahida", None).await;

    let (status, refused) = register(&harness, &register_body("nahida", None, PASSWORD)).await;

    assert_eq!(status, StatusCode::CONFLICT);
    error_code(&refused, "username_taken");
}

#[tokio::test]
async fn a_seven_character_password_answers_invalid_password_with_the_bounds() {
    let harness = harness().await;

    let (status, refused) = register(&harness, &register_body("nahida", None, "1234567")).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    let details = error_code(&refused, "invalid_password");
    assert_eq!(details, json!({ "min_chars": 8, "max_chars": 128 }));
}

#[tokio::test]
async fn login_takes_the_username_or_the_email() {
    let harness = harness().await;
    let account = harness.account("nahida", Some("nahida@sumeru.com")).await;

    for identifier in ["nahida", "nahida@sumeru.com"] {
        let (status, body) = login(&harness, identifier, PASSWORD).await;
        assert_eq!(status, StatusCode::OK, "{identifier}: {body}");
        assert_eq!(body["account"]["id"], account.id.0);
        assert_working_session(&harness, &body).await;
    }
}

#[tokio::test]
async fn an_unknown_account_and_a_wrong_password_answer_the_same_bytes() {
    let harness = harness().await;
    harness.account("nahida", None).await;
    let raw = |identifier: &str, password: &str| {
        let body = json!({ "identifier": identifier, "password": password });
        let request = harness.post("/login").json(&body).send();
        async move {
            let response = request.await.unwrap();
            (response.status(), response.text().await.unwrap())
        }
    };

    let unknown = raw("wanderer", PASSWORD).await;
    let wrong = raw("nahida", "not the password").await;

    assert_eq!(unknown.0, StatusCode::UNAUTHORIZED);
    assert_eq!(unknown, wrong);
    let body: Value = serde_json::from_str(&wrong.1).unwrap();
    error_code(&body, "invalid_credentials");
}

#[tokio::test]
async fn the_sixth_wrong_password_for_an_account_is_rate_limited() {
    let harness = harness().await;
    harness.account("nahida", None).await;
    for _ in 0..5 {
        let (status, _) = login(&harness, "nahida", "not the password").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    let body = json!({ "identifier": "nahida", "password": PASSWORD });
    let response = harness.post("/login").json(&body).send().await.unwrap();

    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(response.headers().contains_key(RETRY_AFTER));
    let body = response.json().await.unwrap();
    let details = error_code(&body, "rate_limited");
    assert!(
        details["retry_after_secs"].as_u64().unwrap() > 0,
        "{details}"
    );
}

#[tokio::test]
async fn an_unknown_account_is_rate_limited_after_as_many_guesses_as_a_known_one() {
    let harness = harness().await;
    for _ in 0..5 {
        let (status, _) = login(&harness, "nobody", "not the password").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    let (status, body) = login(&harness, "nobody", PASSWORD).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    error_code(&body, "rate_limited");
}

#[tokio::test]
async fn a_deleted_account_answers_account_deleted_only_after_the_right_password() {
    let harness = harness().await;
    let account = harness.account("nahida", None).await;
    let deleted = harness
        .accounts
        .delete(account.id, UnixMillis::now())
        .await
        .unwrap();

    let (status, refused) = login(&harness, "nahida", "not the password").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    error_code(&refused, "invalid_credentials");

    let (status, refused) = login(&harness, "nahida", PASSWORD).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let details = error_code(&refused, "account_deleted");
    assert_eq!(details["purge_after_ms"], deleted.purge_after.unwrap().0);
}

#[tokio::test]
async fn login_never_creates_an_account_even_with_auto_create() {
    let harness = harness_with("auto_create = true", "").await;

    let (status, refused) = login(&harness, "wanderer", PASSWORD).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    error_code(&refused, "invalid_credentials");
    let found = harness.store.account_by_username("wanderer").await.unwrap();
    assert!(found.is_none());
}

#[tokio::test]
async fn logout_ends_only_the_presented_session() {
    let harness = harness().await;
    let account = harness.account("nahida", None).await;
    let ending = harness.session(account.id).await;
    let other = harness.session(account.id).await;

    let (status, body) = answer(harness.post("/logout").bearer_auth(&ending)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(body, Value::Null);

    let now = UnixMillis::now();
    assert!(harness.accounts.web_session(&ending, now).await.is_err());
    assert!(harness.accounts.web_session(&other, now).await.is_ok());

    let (status, refused) = answer(harness.post("/logout").bearer_auth(&ending)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    error_code(&refused, "invalid_session");
}
