use open_shen_data::NewAccount;
use open_shen_sdk::accounts::{AccountError, ClientPassword, OneTimeKind};
use open_shen_sdk::api::auth::API_KEY_HEADER;
use open_shen_types::{AccountId, PermissionSet, UnixMillis};
use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::harness::{FILE_KEY, Harness, LoginPassword, PASSWORD, answer, error_code, harness};

const NEW_PASSWORD: &str = "battery staple";

async fn logs_in(harness: &Harness, identifier: &str, password: &str) -> bool {
    harness
        .accounts
        .login_password(
            identifier,
            ClientPassword::Plain(password),
            "127.0.0.1".parse().unwrap(),
            UnixMillis::now(),
        )
        .await
        .is_ok()
}

async fn change(harness: &Harness, session: &str, body: Value) -> (StatusCode, Value) {
    answer(
        harness
            .post("/account/password")
            .bearer_auth(session)
            .json(&body),
    )
    .await
}

async fn reset_token(harness: &Harness, email: &str) -> (StatusCode, Value) {
    let request = harness
        .post("/password-reset/tokens")
        .header(API_KEY_HEADER, FILE_KEY)
        .json(&json!({ "email": email }));
    answer(request).await
}

async fn reset(harness: &Harness, token: &str, new_password: &str) -> (StatusCode, Value) {
    let body = json!({ "token": token, "new_password": new_password });
    answer(harness.post("/password-reset").json(&body)).await
}

/// A reset token for `email`, through the route.
async fn issued_token(harness: &Harness, email: &str) -> String {
    let (status, body) = reset_token(harness, email).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["token"].as_str().unwrap().to_owned()
}

async fn passwordless(harness: &Harness, username: &str) -> AccountId {
    let new = NewAccount {
        username: username.into(),
        email: None,
        password_hash: String::new(),
        permissions: PermissionSet::empty(),
        username_chosen: true,
    };
    harness
        .store
        .create_account(&new, UnixMillis::now())
        .await
        .unwrap()
        .id
}

#[tokio::test]
async fn a_change_with_the_right_current_password_swaps_the_password() {
    let harness = harness().await;
    let account = harness.account("lumine", None).await;
    let session = harness.session(account.id).await;

    let body = json!({ "current_password": PASSWORD, "new_password": NEW_PASSWORD });
    let (status, body) = change(&harness, &session, body).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["session"]["token"].as_str().unwrap().len(), 32);
    assert!(body["session"]["expires_at_ms"].as_u64().is_some());

    assert!(logs_in(&harness, "lumine", NEW_PASSWORD).await);
    assert!(!logs_in(&harness, "lumine", PASSWORD).await);
}

#[tokio::test]
async fn a_wrong_or_missing_current_password_answers_wrong_password() {
    let harness = harness().await;
    let account = harness.account("aether", None).await;
    let session = harness.session(account.id).await;

    let wrong = json!({ "current_password": "not the password", "new_password": NEW_PASSWORD });
    let (status, body) = change(&harness, &session, wrong).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    error_code(&body, "wrong_password");
    assert_eq!(body["retcode"], 12);

    let missing = json!({ "new_password": NEW_PASSWORD });
    let (status, body) = change(&harness, &session, missing).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    error_code(&body, "wrong_password");

    assert!(logs_in(&harness, "aether", PASSWORD).await);
}

#[tokio::test]
async fn the_sixth_wrong_current_password_is_rate_limited() {
    let harness = harness().await;
    let account = harness.account("paimon", None).await;
    let session = harness.session(account.id).await;
    let wrong = json!({ "current_password": "not the password", "new_password": NEW_PASSWORD });

    for _ in 0..5 {
        let (_, body) = change(&harness, &session, wrong.clone()).await;
        error_code(&body, "wrong_password");
    }

    let (status, body) = change(&harness, &session, wrong).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let details = error_code(&body, "rate_limited");
    assert!(details["retry_after_secs"].as_u64().unwrap() > 0);
}

#[tokio::test]
async fn a_short_new_password_answers_invalid_password_and_changes_nothing() {
    let harness = harness().await;
    let account = harness.account("venti", None).await;
    let session = harness.session(account.id).await;

    let body = json!({ "current_password": PASSWORD, "new_password": "short" });
    let (status, body) = change(&harness, &session, body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let details = error_code(&body, "invalid_password");
    assert_eq!(details, json!({ "min_chars": 8, "max_chars": 128 }));

    assert!(logs_in(&harness, "venti", PASSWORD).await);
}

#[tokio::test]
async fn an_unknown_field_answers_bad_request() {
    let harness = harness().await;
    let account = harness.account("zhongli", None).await;
    let session = harness.session(account.id).await;

    let body = json!({ "new_password": NEW_PASSWORD, "password": PASSWORD });
    let (status, body) = change(&harness, &session, body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error_code(&body, "bad_request");
}

#[tokio::test]
async fn a_passwordless_account_sets_its_first_password_without_a_current_one() {
    let harness = harness().await;
    let id = passwordless(&harness, "google-abcdefghij").await;
    let session = harness.session(id).await;

    let (status, body) = change(&harness, &session, json!({ "new_password": NEW_PASSWORD })).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    assert!(logs_in(&harness, "google-abcdefghij", NEW_PASSWORD).await);
}

#[tokio::test]
async fn a_change_ends_every_sign_in_and_returns_a_working_session() {
    let harness = harness().await;
    let account = harness.account("nahida", None).await;
    let session = harness.session(account.id).await;
    let other = harness.session(account.id).await;
    let game = harness
        .accounts
        .login_password(
            "nahida",
            ClientPassword::Plain(PASSWORD),
            "127.0.0.1".parse().unwrap(),
            UnixMillis::now(),
        )
        .await
        .unwrap()
        .session;

    let body = json!({ "current_password": PASSWORD, "new_password": NEW_PASSWORD });
    let (status, body) = change(&harness, &session, body).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let now = UnixMillis::now();
    for ended in [&session, &other] {
        let web = harness.accounts.web_session(ended, now).await;
        assert!(matches!(web, Err(AccountError::TokenRejected)));
    }
    let game = harness
        .accounts
        .login_session(account.id, game.secret.expose(), now)
        .await;
    assert!(matches!(game, Err(AccountError::TokenRejected)));

    let fresh = body["session"]["token"].as_str().unwrap();
    let signed_in = harness.accounts.web_session(fresh, now).await.unwrap();
    assert_eq!(signed_in.id, account.id);
}

#[tokio::test]
async fn a_change_spends_the_pending_reset_and_email_change_tokens() {
    let harness = harness().await;
    let account = harness.account("kaveh", Some("kaveh@sumeru.com")).await;
    let session = harness.session(account.id).await;
    let now = UnixMillis::now();
    let reset_token = issued_token(&harness, "kaveh@sumeru.com").await;
    let (_, change_token) = harness
        .accounts
        .issue_email_change(&account, "thief@sumeru.com", Some(PASSWORD), now)
        .await
        .unwrap();

    let body = json!({ "current_password": PASSWORD, "new_password": NEW_PASSWORD });
    let (status, body) = change(&harness, &session, body).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (_, body) = reset(&harness, &reset_token, "thief password").await;
    error_code(&body, "invalid_token");
    let redeemed = harness
        .accounts
        .change_email(change_token.secret.expose(), now)
        .await;
    assert!(matches!(redeemed, Err(AccountError::TokenRejected)));
}

#[tokio::test]
async fn a_reset_token_names_the_account_and_its_email() {
    let harness = harness().await;
    let account = harness.account("furina", Some("furina@fontaine.com")).await;

    let (status, body) = reset_token(&harness, "Furina@Fontaine.com").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["account_id"], account.id.0);
    assert_eq!(body["email"], "furina@fontaine.com");
    assert_eq!(body["token"].as_str().unwrap().len(), 32);
    assert!(body["expires_at_ms"].as_u64().unwrap() > UnixMillis::now().0);
}

#[tokio::test]
async fn a_reset_token_for_an_unknown_or_malformed_email_is_refused() {
    let harness = harness().await;
    harness.account("neuvillette@fontaine.com", None).await;

    let (status, body) = reset_token(&harness, "nobody@fontaine.com").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    error_code(&body, "account_not_found");

    // Only the email column counts, not a username shaped like one.
    let (status, body) = reset_token(&harness, "neuvillette@fontaine.com").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    error_code(&body, "account_not_found");

    let (status, body) = reset_token(&harness, "not-an-email").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error_code(&body, "invalid_email");
}

#[tokio::test]
async fn a_reset_token_for_a_deleted_account_is_refused() {
    let harness = harness().await;
    let account = harness
        .account("wriothesley", Some("wrio@fontaine.com"))
        .await;
    harness
        .accounts
        .delete(account.id, UnixMillis::now())
        .await
        .unwrap();

    let (status, body) = reset_token(&harness, "wrio@fontaine.com").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let details = error_code(&body, "account_deleted");
    assert!(details["purge_after_ms"].as_u64().unwrap() > UnixMillis::now().0);
}

#[tokio::test]
async fn a_reset_token_resets_once_and_then_answers_invalid_token() {
    let harness = harness().await;
    harness.account("navia", Some("navia@fontaine.com")).await;
    let token = issued_token(&harness, "navia@fontaine.com").await;

    let (status, body) = reset(&harness, &token, NEW_PASSWORD).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert!(logs_in(&harness, "navia", NEW_PASSWORD).await);

    let (status, body) = reset(&harness, &token, "another password").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error_code(&body, "invalid_token");
    assert!(logs_in(&harness, "navia", NEW_PASSWORD).await);
}

#[tokio::test]
async fn an_unknown_token_answers_invalid_token() {
    let harness = harness().await;

    for token in ["nonsense", "Abc123Abc123Abc123Abc123Abc123Ab"] {
        let (status, body) = reset(&harness, token, NEW_PASSWORD).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        error_code(&body, "invalid_token");
    }
}

#[tokio::test]
async fn a_token_issued_before_an_email_change_answers_invalid_token() {
    let harness = harness().await;
    let account = harness
        .account("clorinde", Some("clorinde@fontaine.com"))
        .await;
    let token = issued_token(&harness, "clorinde@fontaine.com").await;

    let changed = harness
        .store
        .set_account_email(
            account.id,
            Some("duelist@fontaine.com"),
            None,
            UnixMillis::now(),
        )
        .await
        .unwrap();
    assert!(changed);

    let (status, body) = reset(&harness, &token, NEW_PASSWORD).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error_code(&body, "invalid_token");
    assert!(logs_in(&harness, "clorinde", PASSWORD).await);
}

#[tokio::test]
async fn a_reset_marks_the_email_verified_and_ends_every_sign_in() {
    let harness = harness().await;
    let account = harness.account("chiori", Some("chiori@fontaine.com")).await;
    assert!(account.email_verified_at.is_none());
    let session = harness.session(account.id).await;
    let game = harness
        .accounts
        .login_password(
            "chiori",
            ClientPassword::Plain(PASSWORD),
            "127.0.0.1".parse().unwrap(),
            UnixMillis::now(),
        )
        .await
        .unwrap()
        .session;
    let token = issued_token(&harness, "chiori@fontaine.com").await;

    let (status, _) = reset(&harness, &token, NEW_PASSWORD).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let row = harness
        .store
        .account_by_id(account.id)
        .await
        .unwrap()
        .unwrap();
    assert!(row.email_verified_at.is_some());

    let now = UnixMillis::now();
    let web = harness.accounts.web_session(&session, now).await;
    assert!(matches!(web, Err(AccountError::TokenRejected)));
    let game = harness
        .accounts
        .login_session(account.id, game.secret.expose(), now)
        .await;
    assert!(matches!(game, Err(AccountError::TokenRejected)));
}

#[tokio::test]
async fn a_short_new_password_leaves_the_reset_token_usable() {
    let harness = harness().await;
    harness
        .account("charlotte", Some("charlotte@fontaine.com"))
        .await;
    let token = issued_token(&harness, "charlotte@fontaine.com").await;

    let (status, body) = reset(&harness, &token, "short").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error_code(&body, "invalid_password");

    let (status, body) = reset(&harness, &token, NEW_PASSWORD).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
}

#[tokio::test]
async fn a_reset_token_of_another_kind_does_not_reset() {
    let harness = harness().await;
    let account = harness.account("lyney", Some("lyney@fontaine.com")).await;
    let verify = harness
        .accounts
        .issue_one_time(
            account.id,
            OneTimeKind::EmailVerify,
            "lyney@fontaine.com",
            UnixMillis::now(),
        )
        .await
        .unwrap();

    let (status, body) = reset(&harness, verify.secret.expose(), NEW_PASSWORD).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error_code(&body, "invalid_token");
}
