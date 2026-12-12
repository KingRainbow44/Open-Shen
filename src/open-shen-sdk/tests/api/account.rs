use std::time::Duration;

use open_shen_data::NewAccount;
use open_shen_sdk::accounts::{AccountError, BanUntil, ClientPassword};
use open_shen_types::{AccountId, PermissionSet, UnixMillis};
use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::harness::{
    Harness, LoginPassword, PASSWORD, answer, assert_documented, error_code, harness,
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

async fn account_status(harness: &Harness, session: &str) -> Value {
    let (status, body) = answer(harness.get("/account").bearer_auth(session)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn game_login(harness: &Harness, identifier: &str) -> Result<(), AccountError> {
    let client = "127.0.0.1".parse().unwrap();
    let password = ClientPassword::Plain(PASSWORD);
    harness
        .accounts
        .login_password(identifier, password, client, UnixMillis::now())
        .await
        .map(drop)
}

async fn deleted(harness: &Harness, account: AccountId) -> bool {
    let row = harness.store.account_by_id(account).await.unwrap().unwrap();
    row.deleted_at.is_some()
}

fn reactivate(identifier: &str, password: &str) -> Value {
    json!({ "identifier": identifier, "password": password })
}

#[tokio::test]
async fn status_shows_the_account_and_a_timed_ban_with_its_end_and_reason() {
    let harness = harness().await;
    let account = harness.account("lumine", Some("lumine@example.com")).await;
    let session = harness.session(account.id).await;
    let until = UnixMillis::now().saturating_add(DAY);
    harness
        .accounts
        .ban(
            account.id,
            BanUntil::At(until),
            "botting",
            UnixMillis::now(),
        )
        .await
        .unwrap();

    let body = account_status(&harness, &session).await;
    assert_eq!(body["id"], account.id.0);
    assert_eq!(body["username"], "lumine");
    assert_eq!(body["email"], "lumine@example.com");
    assert_eq!(body["email_verified"], false);
    assert_eq!(body["has_password"], true);
    assert_eq!(body["created_at_ms"], account.created_at.0);
    assert_eq!(
        body["ban"],
        json!({ "permanent": false, "until_ms": until.0, "reason": "botting" })
    );
    assert_eq!(body["deletion"], Value::Null);
}

#[tokio::test]
async fn status_shows_a_permanent_ban_without_an_end() {
    let harness = harness().await;
    let account = harness.account("aether", None).await;
    let session = harness.session(account.id).await;
    harness
        .accounts
        .ban(
            account.id,
            BanUntil::Permanent,
            "cheating",
            UnixMillis::now(),
        )
        .await
        .unwrap();

    let body = account_status(&harness, &session).await;
    assert_eq!(
        body["ban"],
        json!({ "permanent": true, "until_ms": null, "reason": "cheating" })
    );
}

#[tokio::test]
async fn status_shows_no_ban_once_it_ended() {
    let harness = harness().await;
    let account = harness.account("paimon", None).await;
    let session = harness.session(account.id).await;
    harness
        .store
        .set_account_ban(
            account.id,
            Some(UnixMillis(1_000)),
            "old",
            UnixMillis::now(),
        )
        .await
        .unwrap();

    let body = account_status(&harness, &session).await;
    assert_eq!(body["ban"], Value::Null);
}

#[tokio::test]
async fn status_shows_a_verified_email() {
    let harness = harness().await;
    let account = harness.account("venti", Some("venti@example.com")).await;
    let session = harness.session(account.id).await;
    let now = UnixMillis::now();
    harness
        .store
        .set_account_email(account.id, Some("venti@example.com"), Some(now), now)
        .await
        .unwrap();

    let body = account_status(&harness, &session).await;
    assert_eq!(body["email_verified"], true);
}

#[tokio::test]
async fn delete_needs_the_current_password() {
    let harness = harness().await;
    let account = harness.account("zhongli", None).await;
    let session = harness.session(account.id).await;

    for body in [json!({}), json!({ "current_password": "wrong password" })] {
        let request = harness.post("/account/delete").bearer_auth(&session);
        let (status, answered) = answer(request.json(&body)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        error_code(&answered, "wrong_password");
    }

    assert!(!deleted(&harness, account.id).await);
    account_status(&harness, &session).await;
}

#[tokio::test]
async fn delete_takes_only_known_fields() {
    let harness = harness().await;
    let account = harness.account("nahida", None).await;
    let session = harness.session(account.id).await;

    let body = json!({ "current_password": PASSWORD, "now": 1 });
    let request = harness.post("/account/delete").bearer_auth(&session);
    let (status, answered) = answer(request.json(&body)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error_code(&answered, "bad_request");
    assert!(!deleted(&harness, account.id).await);
}

#[tokio::test]
async fn delete_ends_the_session_and_the_account_then_refuses_logins() {
    let harness = harness().await;
    let account = harness.account("furina", None).await;
    let session = harness.session(account.id).await;
    let other = harness.session(account.id).await;

    let body = json!({ "current_password": PASSWORD });
    let request = harness.post("/account/delete").bearer_auth(&session);
    let (status, answered) = answer(request.json(&body)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{answered}");
    assert_eq!(answered["id"], account.id.0);
    let deletion = &answered["deletion"];
    assert!(deletion["purge_after_ms"].as_u64() > deletion["deleted_at_ms"].as_u64());

    for ended in [&session, &other] {
        let (status, body) = answer(harness.get("/account").bearer_auth(ended)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        error_code(&body, "invalid_session");
    }

    assert!(matches!(
        game_login(&harness, "furina").await,
        Err(AccountError::Deleted)
    ));
}

#[tokio::test]
async fn a_passwordless_account_deletes_without_a_password() {
    let harness = harness().await;
    let new = NewAccount {
        username: "github-0123456789".into(),
        email: None,
        password_hash: String::new(),
        permissions: PermissionSet::empty(),
        username_chosen: false,
    };
    let account = harness
        .store
        .create_account(&new, UnixMillis::now())
        .await
        .unwrap();
    let session = harness.session(account.id).await;

    let request = harness.post("/account/delete").bearer_auth(&session);
    let (status, answered) = answer(request.json(&json!({}))).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{answered}");
    assert!(deleted(&harness, account.id).await);
}

#[tokio::test]
async fn reactivate_within_the_grace_restores_sign_in() {
    let harness = harness().await;
    let account = harness.account("xiao", Some("xiao@example.com")).await;
    harness
        .accounts
        .delete(account.id, UnixMillis::now())
        .await
        .unwrap();

    let request = harness.post("/account/reactivate");
    let (status, body) = answer(request.json(&reactivate("xiao@example.com", PASSWORD))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["account"]["id"], account.id.0);
    assert_eq!(body["account"]["deletion"], Value::Null);

    let session = body["session"]["token"].as_str().unwrap();
    assert_eq!(
        account_status(&harness, session).await["deletion"],
        Value::Null
    );
    assert!(!deleted(&harness, account.id).await);
    game_login(&harness, "xiao").await.unwrap();
}

#[tokio::test]
async fn reactivate_signs_a_live_account_in() {
    let harness = harness().await;
    let account = harness.account("keqing", None).await;

    let request = harness.post("/account/reactivate");
    let (status, body) = answer(request.json(&reactivate("keqing", PASSWORD))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["account"]["id"], account.id.0);
    account_status(&harness, body["session"]["token"].as_str().unwrap()).await;
}

#[tokio::test]
async fn reactivate_past_the_grace_answers_invalid_credentials() {
    let harness = harness().await;
    let account = harness.account("diluc", None).await;
    let now = UnixMillis::now();
    let deleted_at = UnixMillis(now.0 - 2_000);
    let purge_after = UnixMillis(now.0 - 1_000);
    harness
        .store
        .mark_account_deleted(account.id, deleted_at, purge_after, deleted_at)
        .await
        .unwrap();

    let request = harness.post("/account/reactivate");
    let (status, body) = answer(request.json(&reactivate("diluc", PASSWORD))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    error_code(&body, "invalid_credentials");
    assert!(deleted(&harness, account.id).await);
}

#[tokio::test]
async fn reactivate_with_a_wrong_password_changes_nothing() {
    let harness = harness().await;
    let account = harness.account("klee", None).await;
    harness
        .accounts
        .delete(account.id, UnixMillis::now())
        .await
        .unwrap();

    let request = harness.post("/account/reactivate");
    let (status, wrong) = answer(request.json(&reactivate("klee", "not the password"))).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    error_code(&wrong, "invalid_credentials");
    assert!(deleted(&harness, account.id).await);

    let request = harness.post("/account/reactivate");
    let (_, unknown) = answer(request.json(&reactivate("nobody", PASSWORD))).await;
    assert_eq!(unknown, wrong);
}

#[tokio::test]
async fn reactivate_needs_both_fields() {
    let harness = harness().await;
    let request = harness.post("/account/reactivate");
    let (status, body) = answer(request.json(&json!({ "identifier": "klee" }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error_code(&body, "bad_request");
}

fn rename(harness: &Harness, session: &str, username: &str) -> reqwest::RequestBuilder {
    let request = harness.client.patch(harness.url("/account/username"));
    request
        .bearer_auth(session)
        .json(&json!({ "username": username }))
}

#[tokio::test]
async fn a_rename_keeps_the_session_and_marks_the_name_chosen() {
    let harness = harness().await;
    let new = NewAccount {
        username: "discord-0123456789".into(),
        email: None,
        password_hash: String::new(),
        permissions: PermissionSet::empty(),
        username_chosen: false,
    };
    let account = harness
        .store
        .create_account(&new, UnixMillis::now())
        .await
        .unwrap();
    let session = harness.session(account.id).await;
    assert_eq!(
        account_status(&harness, &session).await["username_chosen"],
        false
    );

    let (status, body) = answer(rename(&harness, &session, "Kirara")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_documented("patch", "/account/username", status, &body);
    assert_eq!(
        (&body["username"], &body["username_chosen"]),
        (&json!("kirara"), &json!(true))
    );

    let after = account_status(&harness, &session).await;
    assert_eq!(
        (&after["username"], &after["username_chosen"]),
        (&json!("kirara"), &json!(true))
    );
}

#[tokio::test]
async fn a_renamed_account_logs_into_the_game_by_its_new_name() {
    let harness = harness().await;
    let account = harness.account("lumine", None).await;
    let session = harness.session(account.id).await;
    let (status, body) = answer(rename(&harness, &session, "traveler")).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    game_login(&harness, "traveler").await.unwrap();
    assert!(matches!(
        game_login(&harness, "lumine").await,
        Err(AccountError::UnknownAccount)
    ));
}

#[tokio::test]
async fn a_rename_to_a_taken_or_malformed_name_is_refused() {
    let harness = harness().await;
    harness.account("paimon", Some("paimon@example.com")).await;
    let account = harness.account("lumine", None).await;
    let session = harness.session(account.id).await;

    for taken in ["Paimon", "paimon@example.com"] {
        let (status, body) = answer(rename(&harness, &session, taken)).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        error_code(&body, "username_taken");
    }

    let (status, body) = answer(rename(&harness, &session, "ab")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    error_code(&body, "invalid_username");
}

#[tokio::test]
async fn renames_past_the_accounts_daily_budget_are_rate_limited() {
    let harness = harness().await;
    let account = harness.account("lumine", None).await;
    let session = harness.session(account.id).await;
    for round in 0..5 {
        let (status, body) = answer(rename(&harness, &session, &format!("lumine{round}"))).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    let (status, body) = answer(rename(&harness, &session, "lumine9")).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert!(
        error_code(&body, "rate_limited")["retry_after_secs"]
            .as_u64()
            .unwrap()
            > 0
    );

    let other = harness.account("aether", None).await;
    let other = harness.session(other.id).await;
    let (status, body) = answer(rename(&harness, &other, "traveler")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}
