use open_shen_data::{AccountRow, NewAccount};
use open_shen_sdk::accounts::{AccountError, ClientPassword};
use open_shen_sdk::api::auth::API_KEY_HEADER;
use open_shen_types::{AccountId, PermissionSet, UnixMillis};
use reqwest::{RequestBuilder, StatusCode};
use serde_json::{Value, json};

use crate::harness::{FILE_KEY, Harness, LoginPassword, PASSWORD, answer, error_code, harness};

const VERIFICATION: &str = "/email/verification-tokens";
const CHANGE_TOKEN: &str = "/email/change-tokens";

/// An api-key route called for the account's player.
async fn keyed(harness: &Harness, path: &str, account: AccountId) -> RequestBuilder {
    let session = harness.session(account).await;
    harness
        .post(path)
        .header(API_KEY_HEADER, FILE_KEY)
        .bearer_auth(session)
}

async fn reload(harness: &Harness, account: AccountId) -> AccountRow {
    harness.store.account_by_id(account).await.unwrap().unwrap()
}

async fn verification_token(harness: &Harness, account: AccountId) -> String {
    let (status, body) = answer(keyed(harness, VERIFICATION, account).await).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    body["token"].as_str().unwrap().to_owned()
}

async fn change_token(harness: &Harness, account: AccountId, new_email: &str) -> String {
    let request = json!({ "new_email": new_email, "current_password": PASSWORD });
    let (status, body) = answer(keyed(harness, CHANGE_TOKEN, account).await.json(&request)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    body["token"].as_str().unwrap().to_owned()
}

async fn redeem(harness: &Harness, path: &str, token: &str) -> (StatusCode, Value) {
    answer(harness.post(path).json(&json!({ "token": token }))).await
}

async fn logs_in(harness: &Harness, identifier: &str) -> Result<AccountId, AccountError> {
    let login = harness
        .accounts
        .login_password(
            identifier,
            ClientPassword::Plain(PASSWORD),
            "127.0.0.1".parse().unwrap(),
            UnixMillis::now(),
        )
        .await?;

    Ok(login.account.id)
}

async fn passwordless(harness: &Harness, username: &str) -> AccountRow {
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
}

#[tokio::test]
async fn both_token_routes_need_the_key_and_the_session() {
    let harness = harness().await;
    let account = harness.account("kaveh", Some("kaveh@sumeru.com")).await;
    let session = harness.session(account.id).await;

    for path in [VERIFICATION, CHANGE_TOKEN] {
        let (status, body) = answer(harness.post(path).bearer_auth(&session)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        error_code(&body, "invalid_api_key");

        let (status, body) = answer(harness.post(path).header(API_KEY_HEADER, FILE_KEY)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        error_code(&body, "invalid_session");
    }
}

#[tokio::test]
async fn a_verification_token_is_issued_for_the_current_address() {
    let harness = harness().await;
    let account = harness
        .account("alhaitham", Some("Haitham@Sumeru.com"))
        .await;

    let (status, body) = answer(keyed(&harness, VERIFICATION, account.id).await).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["account_id"], account.id.0);
    assert_eq!(body["email"], "haitham@sumeru.com");
    assert!(body["expires_at_ms"].as_u64().unwrap() > UnixMillis::now().0);
    assert_eq!(body["token"].as_str().unwrap().len(), 32);
}

#[tokio::test]
async fn an_account_without_an_address_gets_no_verification_token() {
    let harness = harness().await;
    let account = harness.account("tighnari", None).await;

    let (status, body) = answer(keyed(&harness, VERIFICATION, account.id).await).await;
    assert_eq!(status, StatusCode::CONFLICT);
    error_code(&body, "no_email");
}

#[tokio::test]
async fn a_verified_address_gets_no_second_verification_token() {
    let harness = harness().await;
    let account = harness.account("collei", Some("collei@sumeru.com")).await;
    let token = verification_token(&harness, account.id).await;
    let (status, _) = redeem(&harness, "/email/verify", &token).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = answer(keyed(&harness, VERIFICATION, account.id).await).await;
    assert_eq!(status, StatusCode::CONFLICT);
    error_code(&body, "email_already_verified");
}

#[tokio::test]
async fn a_verification_token_verifies_the_address_once() {
    let harness = harness().await;
    let account = harness.account("cyno", Some("cyno@sumeru.com")).await;
    let token = verification_token(&harness, account.id).await;

    let (status, body) = redeem(&harness, "/email/verify", &token).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let row = reload(&harness, account.id).await;
    assert_eq!(row.email.as_deref(), Some("cyno@sumeru.com"));
    assert!(row.email_verified_at.is_some());

    let (status, body) = redeem(&harness, "/email/verify", &token).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error_code(&body, "invalid_token");
}

#[tokio::test]
async fn a_redeem_refuses_a_malformed_body_and_an_unknown_token() {
    let harness = harness().await;
    for path in ["/email/verify", "/email/change"] {
        let (status, body) = answer(harness.post(path).json(&json!({}))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        error_code(&body, "bad_request");

        let (status, body) = redeem(&harness, path, "0123456789abcdefghijABCDEFGHIJ01").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        error_code(&body, "invalid_token");

        let (status, body) = redeem(&harness, path, "short").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        error_code(&body, "invalid_token");
    }
}

#[tokio::test]
async fn the_eleventh_redeem_from_one_address_answers_429() {
    let harness = harness().await;
    for _ in 0..10 {
        let (_, body) = redeem(&harness, "/email/verify", "short").await;
        error_code(&body, "invalid_token");
    }

    let (status, body) = redeem(&harness, "/email/change", "short").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let details = error_code(&body, "rate_limited");
    assert!(details["retry_after_secs"].as_u64().unwrap() > 0);
}

#[tokio::test]
async fn a_verification_token_for_an_address_the_account_no_longer_has_is_refused() {
    let harness = harness().await;
    let account = harness.account("dehya", Some("dehya@sumeru.com")).await;
    let token = verification_token(&harness, account.id).await;
    harness
        .store
        .set_account_email(
            account.id,
            Some("dehya@deshret.com"),
            None,
            UnixMillis::now(),
        )
        .await
        .unwrap();

    let (status, body) = redeem(&harness, "/email/verify", &token).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error_code(&body, "invalid_token");
    assert!(
        reload(&harness, account.id)
            .await
            .email_verified_at
            .is_none()
    );
}

#[tokio::test]
async fn an_expired_verification_token_is_refused() {
    let harness = harness().await;
    let account = harness.account("candace", Some("candace@sumeru.com")).await;
    let now = UnixMillis(1_000_000);
    let (_, issued) = harness
        .accounts
        .issue_email_verification(&account, now)
        .await
        .unwrap();

    let late = harness
        .accounts
        .verify_email(issued.secret.expose(), issued.expires_at)
        .await;
    assert!(matches!(late, Err(AccountError::TokenRejected)));
}

#[tokio::test]
async fn a_change_token_is_issued_for_the_new_address() {
    let harness = harness().await;
    let account = harness.account("faruzan", Some("faruzan@sumeru.com")).await;
    let request = json!({ "new_email": "Faruzan@Akademiya.edu", "current_password": PASSWORD });

    let (status, body) = answer(
        keyed(&harness, CHANGE_TOKEN, account.id)
            .await
            .json(&request),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["account_id"], account.id.0);
    assert_eq!(body["email"], "faruzan@akademiya.edu");
    assert_eq!(body["token"].as_str().unwrap().len(), 32);
    let row = reload(&harness, account.id).await;
    assert_eq!(row.email.as_deref(), Some("faruzan@sumeru.com"));
}

#[tokio::test]
async fn a_change_token_needs_the_current_password_of_a_password_account() {
    let harness = harness().await;
    let account = harness.account("layla", Some("layla@sumeru.com")).await;

    for request in [
        json!({ "new_email": "layla@akademiya.edu" }),
        json!({ "new_email": "layla@akademiya.edu", "current_password": "wrong password" }),
    ] {
        let keyed = keyed(&harness, CHANGE_TOKEN, account.id).await;
        let (status, body) = answer(keyed.json(&request)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{request}");
        error_code(&body, "wrong_password");
    }
}

#[tokio::test]
async fn wrong_current_passwords_past_the_account_limit_answer_429() {
    let harness = harness().await;
    let account = harness.account("nahida", Some("nahida@sumeru.com")).await;
    let request = json!({ "new_email": "nahida@akademiya.edu", "current_password": "wrong guess" });
    for _ in 0..5 {
        let keyed = keyed(&harness, CHANGE_TOKEN, account.id).await;
        let (_, body) = answer(keyed.json(&request)).await;
        error_code(&body, "wrong_password");
    }

    let right = json!({ "new_email": "nahida@akademiya.edu", "current_password": PASSWORD });
    let (status, body) = answer(keyed(&harness, CHANGE_TOKEN, account.id).await.json(&right)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    error_code(&body, "rate_limited");
}

#[tokio::test]
async fn a_passwordless_account_gets_a_change_token_without_a_password() {
    let harness = harness().await;
    let account = passwordless(&harness, "github-0123456789").await;
    let request = json!({ "new_email": "mona@mondstadt.com" });

    let (status, body) = answer(
        keyed(&harness, CHANGE_TOKEN, account.id)
            .await
            .json(&request),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["email"], "mona@mondstadt.com");
}

#[tokio::test]
async fn a_change_token_refuses_a_bad_body_or_address() {
    let harness = harness().await;
    let account = harness.account("sethos", Some("sethos@sumeru.com")).await;

    for (request, code) in [
        (json!({}), "bad_request"),
        (json!({ "new_email": "a@b.c", "extra": 1 }), "bad_request"),
        (
            json!({ "new_email": "not-an-address", "current_password": PASSWORD }),
            "invalid_email",
        ),
    ] {
        let keyed = keyed(&harness, CHANGE_TOKEN, account.id).await;
        let (status, body) = answer(keyed.json(&request)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{request}");
        error_code(&body, code);
    }
}

#[tokio::test]
async fn a_change_token_refuses_an_address_another_account_holds_as_email_or_username() {
    let harness = harness().await;
    let account = harness.account("diluc", Some("diluc@mondstadt.com")).await;
    harness.account("kaeya", Some("kaeya@mondstadt.com")).await;
    harness.account("jean@mondstadt.com", None).await;

    for taken in ["KAEYA@mondstadt.com", "jean@mondstadt.com"] {
        let request = json!({ "new_email": taken, "current_password": PASSWORD });
        let keyed = keyed(&harness, CHANGE_TOKEN, account.id).await;
        let (status, body) = answer(keyed.json(&request)).await;
        assert_eq!(status, StatusCode::CONFLICT, "{taken}");
        error_code(&body, "email_taken");
    }
}

#[tokio::test]
async fn a_change_token_moves_the_account_to_the_new_verified_address_once() {
    let harness = harness().await;
    let account = harness.account("xiao", Some("xiao@liyue.com")).await;
    let token = change_token(&harness, account.id, "alatus@liyue.com").await;

    let (status, body) = redeem(&harness, "/email/change", &token).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let row = reload(&harness, account.id).await;
    assert_eq!(row.email.as_deref(), Some("alatus@liyue.com"));
    assert!(row.email_verified_at.is_some());

    let (status, body) = redeem(&harness, "/email/change", &token).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error_code(&body, "invalid_token");
}

#[tokio::test]
async fn after_a_change_the_old_address_finds_nothing_and_the_new_one_logs_in() {
    let harness = harness().await;
    let account = harness.account("zhongli", Some("zhongli@liyue.com")).await;
    let token = change_token(&harness, account.id, "morax@liyue.com").await;
    let (status, _) = redeem(&harness, "/email/change", &token).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let old = logs_in(&harness, "zhongli@liyue.com").await;
    assert!(matches!(old, Err(AccountError::UnknownAccount)), "{old:?}");
    assert_eq!(
        logs_in(&harness, "morax@liyue.com").await.unwrap(),
        account.id
    );
}

#[tokio::test]
async fn a_verification_token_stops_working_after_an_email_change() {
    let harness = harness().await;
    let account = harness.account("venti", Some("venti@mondstadt.com")).await;
    let verify = verification_token(&harness, account.id).await;
    let change = change_token(&harness, account.id, "barbatos@mondstadt.com").await;
    let (status, _) = redeem(&harness, "/email/change", &change).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Changing back would make the old token's address current again.
    harness
        .store
        .set_account_email(
            account.id,
            Some("venti@mondstadt.com"),
            None,
            UnixMillis::now(),
        )
        .await
        .unwrap();

    let (status, body) = redeem(&harness, "/email/verify", &verify).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    error_code(&body, "invalid_token");
}

#[tokio::test]
async fn a_change_to_an_address_taken_since_the_token_was_issued_is_refused() {
    let harness = harness().await;
    let account = harness.account("ayaka", Some("ayaka@inazuma.com")).await;
    let by_email = change_token(&harness, account.id, "shirasagi@inazuma.com").await;
    let by_name = change_token(&harness, account.id, "kamisato@inazuma.com").await;
    harness
        .account("ayato", Some("shirasagi@inazuma.com"))
        .await;
    harness.account("kamisato@inazuma.com", None).await;

    // The second token replaced the first, so only it reaches the taken check.
    let (_, body) = redeem(&harness, "/email/change", &by_email).await;
    error_code(&body, "invalid_token");
    let (status, body) = redeem(&harness, "/email/change", &by_name).await;
    assert_eq!(status, StatusCode::CONFLICT);
    error_code(&body, "email_taken");
    let row = reload(&harness, account.id).await;
    assert_eq!(row.email.as_deref(), Some("ayaka@inazuma.com"));
}

#[tokio::test]
async fn a_change_to_an_address_another_account_registered_since_is_refused() {
    let harness = harness().await;
    let account = harness
        .account("yoimiya", Some("yoimiya@inazuma.com"))
        .await;
    let token = change_token(&harness, account.id, "naganohara@inazuma.com").await;
    harness
        .account("naganohara", Some("naganohara@inazuma.com"))
        .await;

    let (status, body) = redeem(&harness, "/email/change", &token).await;
    assert_eq!(status, StatusCode::CONFLICT);
    error_code(&body, "email_taken");
}

#[tokio::test]
async fn an_expired_change_token_is_refused() {
    let harness = harness().await;
    let account = harness.account("itto", Some("itto@inazuma.com")).await;
    let now = UnixMillis(1_000_000);
    let (_, issued) = harness
        .accounts
        .issue_email_change(&account, "oni@inazuma.com", Some(PASSWORD), now)
        .await
        .unwrap();

    let late = harness
        .accounts
        .change_email(issued.secret.expose(), issued.expires_at)
        .await;
    assert!(matches!(late, Err(AccountError::TokenRejected)));
}
