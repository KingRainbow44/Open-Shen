use open_shen_sdk::accounts::GAME_LOGIN_TTL;
use open_shen_sdk::api::auth::API_KEY_HEADER;
use open_shen_types::UnixMillis;
use reqwest::StatusCode;

use crate::harness::{FILE_KEY, answer, assert_documented, error_code, harness, harness_with};

const TICKETS: &str = "/game-login/tickets";

#[tokio::test]
async fn a_ticket_needs_the_key_and_the_session() {
    let harness = harness().await;
    let account = harness.account("kirara", None).await;
    let session = harness.session(account.id).await;

    let (status, body) = answer(harness.post(TICKETS).bearer_auth(&session)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    error_code(&body, "invalid_api_key");

    let (status, body) = answer(harness.post(TICKETS).header(API_KEY_HEADER, FILE_KEY)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    error_code(&body, "invalid_session");
}

#[tokio::test]
async fn a_ticket_signs_the_sessions_account_into_the_game_once() {
    let harness = harness().await;
    let account = harness.account("kirara", None).await;
    let session = harness.session(account.id).await;
    let before = UnixMillis::now();

    let request = harness
        .post(TICKETS)
        .header(API_KEY_HEADER, FILE_KEY)
        .bearer_auth(&session);
    let (status, body) = answer(request).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_documented("post", TICKETS, status, &body);
    let expires_at = body["expires_at_ms"].as_u64().unwrap();
    assert!(expires_at >= before.saturating_add(GAME_LOGIN_TTL).0);

    let ticket = body["ticket"].as_str().unwrap();
    let client = "203.0.113.9".parse().unwrap();
    let login = harness
        .accounts
        .login_ticket(ticket, client, UnixMillis::now());
    assert_eq!(login.await.unwrap().account.id, account.id);
    let again = harness
        .accounts
        .login_ticket(ticket, client, UnixMillis::now());
    assert!(again.await.is_err());
}

#[tokio::test]
async fn an_unverified_email_gets_no_ticket_while_verification_is_required() {
    let frontend = "frontend_url = \"https://account.example.com\"\n\
                    require_email_verification = true";
    let harness = harness_with("", frontend).await;
    let account = harness.account("kirara", Some("kirara@inazuma.com")).await;
    let session = harness.session(account.id).await;

    let request = harness
        .post(TICKETS)
        .header(API_KEY_HEADER, FILE_KEY)
        .bearer_auth(&session);
    let (status, body) = answer(request).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    error_code(&body, "email_unverified");
}
