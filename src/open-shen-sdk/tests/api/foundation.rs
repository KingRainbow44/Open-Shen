use axum::Router;
use open_shen_data::{NewAccount, TokenKind};
use open_shen_sdk::accounts::{AccountError, ClientPassword, OneTimeKind};
use open_shen_sdk::api::auth::API_KEY_HEADER;
use open_shen_sdk::http::unknown;
use open_shen_types::{PermissionSet, UnixMillis};
use reqwest::StatusCode;
use reqwest::header::{
    ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_REQUEST_HEADERS,
    ACCESS_CONTROL_REQUEST_METHOD, ORIGIN, RETRY_AFTER,
};
use serde_json::{Value, json};

use crate::harness::{
    FILE_KEY, LoginPassword, ORIGIN as ALLOWED, PASSWORD, answer, assert_documented, error_code,
    harness, harness_with, serve, spec,
};

#[tokio::test]
async fn a_malformed_body_answers_bad_request_as_json() {
    let harness = harness().await;
    let (status, body) = answer(harness.post("/login").json(&json!({}))).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["message"], "The request is not valid.");
    let details = error_code(&body, "bad_request");
    assert!(
        details["reason"].as_str().unwrap().contains("identifier"),
        "{details}"
    );
}

#[tokio::test]
async fn an_unknown_path_and_a_wrong_method_answer_json_errors() {
    let harness = harness().await;

    let (status, body) = answer(harness.get("/nowhere")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    error_code(&body, "not_found");

    let (status, body) = answer(harness.get("/login")).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    error_code(&body, "method_not_allowed");
}

#[tokio::test]
async fn the_spec_is_served_as_json() {
    let harness = harness().await;
    let (status, body) = answer(harness.get("/openapi.json")).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["servers"][0]["url"], "/api/v1");
}

#[tokio::test]
async fn an_api_key_route_takes_the_file_key_and_refuses_a_missing_or_wrong_one() {
    let harness = harness().await;
    let route = "/password-reset/tokens";

    let (status, body) = answer(harness.post(route)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    error_code(&body, "invalid_api_key");

    let wrong = format!("{FILE_KEY}x");
    let (status, body) = answer(harness.post(route).header(API_KEY_HEADER, wrong)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    error_code(&body, "invalid_api_key");

    let (_, body) = answer(harness.post(route).header(API_KEY_HEADER, FILE_KEY)).await;
    error_code(&body, "bad_request");
}

#[tokio::test]
async fn wrong_api_keys_from_one_address_are_rate_limited_and_right_ones_are_not() {
    let harness = harness_with("login_failures_per_address = 2", "").await;
    let route = "/password-reset/tokens";
    for _ in 0..3 {
        let (_, body) = answer(harness.post(route).header(API_KEY_HEADER, FILE_KEY)).await;
        error_code(&body, "bad_request");
    }

    let wrong = format!("{FILE_KEY}x");
    for _ in 0..2 {
        let (_, body) = answer(harness.post(route).header(API_KEY_HEADER, &wrong)).await;
        error_code(&body, "invalid_api_key");
    }

    let (status, body) = answer(harness.post(route).header(API_KEY_HEADER, &wrong)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    error_code(&body, "rate_limited");
}

#[tokio::test]
async fn an_admin_issued_key_works_until_it_is_revoked() {
    let harness = harness().await;
    let issued = harness
        .keys
        .create("discord-bot", "ops", UnixMillis::now())
        .await
        .unwrap();
    let key = issued.key.as_str();
    assert_eq!(issued.row.key_hash.len(), 64);
    assert!(!issued.row.key_hash.contains(key));

    let route = "/password-reset/tokens";
    let (_, body) = answer(harness.post(route).header(API_KEY_HEADER, key)).await;
    error_code(&body, "bad_request");

    assert!(harness.keys.revoke("discord-bot").await.unwrap());
    let (status, body) = answer(harness.post(route).header(API_KEY_HEADER, key)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    error_code(&body, "invalid_api_key");
}

#[tokio::test]
async fn an_admin_key_cannot_take_a_file_keys_name() {
    let harness = harness().await;
    let taken = harness
        .keys
        .create("website", "ops", UnixMillis::now())
        .await;

    assert!(taken.is_err());
}

#[tokio::test]
async fn a_session_route_takes_a_live_session_and_refuses_a_missing_or_ended_one() {
    let harness = harness().await;
    let account = harness.account("lumine", None).await;
    let session = harness.session(account.id).await;

    let (status, body) = answer(harness.get("/account")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    error_code(&body, "invalid_session");

    let (status, _) = answer(harness.get("/account").bearer_auth(&session)).await;
    assert_eq!(status, StatusCode::OK);

    let secret = open_shen_sdk::accounts::TokenSecret::parse(&session).unwrap();
    harness.accounts.end_web_session(&secret).await.unwrap();
    let (status, body) = answer(harness.get("/account").bearer_auth(&session)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    error_code(&body, "invalid_session");
}

#[tokio::test]
async fn a_game_session_token_is_no_web_session() {
    let harness = harness().await;
    harness.account("aether", None).await;
    let login = harness
        .accounts
        .login_password(
            "aether",
            ClientPassword::Plain(PASSWORD),
            "127.0.0.1".parse().unwrap(),
            UnixMillis::now(),
        )
        .await
        .unwrap();

    let game = login.session.secret.expose();
    let (status, body) = answer(harness.get("/account").bearer_auth(game)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    error_code(&body, "invalid_session");
}

#[tokio::test]
async fn a_key_and_session_route_checks_the_key_first() {
    let harness = harness().await;
    let account = harness.account("paimon", None).await;
    let session = harness.session(account.id).await;
    let route = "/email/verification-tokens";

    let (_, body) = answer(harness.post(route).bearer_auth(&session)).await;
    error_code(&body, "invalid_api_key");

    let keyed = harness.post(route).header(API_KEY_HEADER, FILE_KEY);
    let (_, body) = answer(keyed).await;
    error_code(&body, "invalid_session");

    let both = harness
        .post(route)
        .header(API_KEY_HEADER, FILE_KEY)
        .bearer_auth(&session);
    let (_, body) = answer(both).await;
    error_code(&body, "no_email");
}

#[tokio::test]
async fn the_sixth_registration_from_one_address_in_an_hour_answers_429() {
    let harness = harness().await;
    for _ in 0..5 {
        let (status, _) = answer(harness.post("/register")).await;
        assert_ne!(status, StatusCode::TOO_MANY_REQUESTS);
    }

    let response = harness.post("/register").send().await.unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(response.headers()[RETRY_AFTER], "3600");
    let body = response.json().await.unwrap();
    let details = error_code(&body, "rate_limited");
    assert_eq!(details["retry_after_secs"], 3600);
    assert_eq!(body["retcode"], 3);
}

#[tokio::test]
async fn a_preflight_from_an_allowed_origin_allows_the_session_header_but_never_the_key() {
    let harness = harness().await;
    let preflight = |origin: &str, headers: &str| {
        harness
            .client
            .request(reqwest::Method::OPTIONS, harness.url("/login"))
            .header(ORIGIN, origin)
            .header(ACCESS_CONTROL_REQUEST_METHOD, "POST")
            .header(ACCESS_CONTROL_REQUEST_HEADERS, headers)
            .send()
    };

    let allowed = preflight(ALLOWED, "authorization,content-type")
        .await
        .unwrap();
    assert_eq!(allowed.headers()[ACCESS_CONTROL_ALLOW_ORIGIN], ALLOWED);
    let headers = allowed.headers()[ACCESS_CONTROL_ALLOW_HEADERS]
        .to_str()
        .unwrap();
    assert!(headers.contains("authorization"), "{headers}");
    assert!(!headers.contains(API_KEY_HEADER), "{headers}");

    let other = preflight("https://evil.example.com", "content-type")
        .await
        .unwrap();
    assert!(other.headers().get(ACCESS_CONTROL_ALLOW_ORIGIN).is_none());
}

#[tokio::test]
async fn the_api_keeps_its_json_405_inside_the_assembled_router() {
    let harness = harness().await;
    let config = harness.config.clone();
    let keys = harness.keys.clone();
    let frontend = config.frontend.clone().unwrap();
    let state = open_shen_sdk::api::FrontendState::new(
        harness.accounts.clone(),
        keys,
        frontend,
        config.http.clone(),
        None,
    );
    let router = Router::new()
        .merge(open_shen_sdk::api::router(state))
        .method_not_allowed_fallback(unknown);
    let address = serve(router).await;

    let url = format!("http://{address}/api/v1/login");
    let (status, body) = answer(harness.client.get(url)).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    error_code(&body, "method_not_allowed");
}

#[tokio::test]
async fn a_one_time_token_redeems_once_and_never_after_it_expires() {
    let harness = harness().await;
    let id = harness.account("nilou", Some("nilou@sumeru.com")).await.id;
    let now = UnixMillis(1_000_000);
    let kind = OneTimeKind::PasswordReset;
    let issued = harness
        .accounts
        .issue_one_time(id, kind, "nilou@sumeru.com", now)
        .await
        .unwrap();
    let secret = issued.secret.expose();

    let token = harness
        .accounts
        .redeem_one_time(kind, secret, now)
        .await
        .unwrap();
    assert_eq!(token.account_id, id);
    assert_eq!(token.detail.as_deref(), Some("nilou@sumeru.com"));
    let again = harness.accounts.redeem_one_time(kind, secret, now).await;
    assert!(matches!(again, Err(AccountError::TokenRejected)));

    let late = harness
        .accounts
        .issue_one_time(id, kind, "nilou@sumeru.com", now)
        .await
        .unwrap();
    let expired = harness
        .accounts
        .redeem_one_time(kind, late.secret.expose(), late.expires_at)
        .await;
    assert!(matches!(expired, Err(AccountError::TokenRejected)));
}

#[tokio::test]
async fn a_new_one_time_token_replaces_the_earlier_one_of_its_kind_only() {
    let harness = harness().await;
    let id = harness.account("layla", Some("layla@sumeru.com")).await.id;
    let now = UnixMillis::now();
    let issue = |kind| {
        harness
            .accounts
            .issue_one_time(id, kind, "layla@sumeru.com", now)
    };

    let first = issue(OneTimeKind::EmailVerify).await.unwrap();
    let change = issue(OneTimeKind::EmailChange).await.unwrap();
    let second = issue(OneTimeKind::EmailVerify).await.unwrap();

    let accounts = &harness.accounts;
    let replaced = accounts.redeem_one_time(OneTimeKind::EmailVerify, first.secret.expose(), now);
    assert!(matches!(replaced.await, Err(AccountError::TokenRejected)));
    let wrong_kind =
        accounts.redeem_one_time(OneTimeKind::EmailChange, second.secret.expose(), now);
    assert!(matches!(wrong_kind.await, Err(AccountError::TokenRejected)));

    let verify = accounts.redeem_one_time(OneTimeKind::EmailVerify, second.secret.expose(), now);
    verify.await.unwrap();
    let change = accounts.redeem_one_time(OneTimeKind::EmailChange, change.secret.expose(), now);
    change.await.unwrap();
}

#[tokio::test]
async fn concurrent_one_time_tokens_of_a_kind_leave_only_the_last_live() {
    let harness = harness().await;
    let id = harness
        .account("tighnari", Some("tighnari@sumeru.com"))
        .await
        .id;
    let now = UnixMillis::now();
    let issue = || {
        harness
            .accounts
            .issue_one_time(id, OneTimeKind::PasswordReset, "tighnari@sumeru.com", now)
    };

    let (first, second) = tokio::join!(issue(), issue());
    first.unwrap();
    second.unwrap();

    let live = harness.store.delete_tokens(id, TokenKind::PasswordReset);
    assert_eq!(live.await.unwrap(), 1);
}

#[tokio::test]
async fn deleting_an_account_ends_its_web_sessions_and_one_time_tokens() {
    let harness = harness().await;
    let id = harness
        .account("wanderer", Some("kuni@inazuma.com"))
        .await
        .id;
    let now = UnixMillis::now();
    let session = harness.session(id).await;
    let reset = harness
        .accounts
        .issue_one_time(id, OneTimeKind::PasswordReset, "kuni@inazuma.com", now)
        .await
        .unwrap();

    harness.accounts.delete(id, now).await.unwrap();

    let web = harness.accounts.web_session(&session, now).await;
    assert!(matches!(web, Err(AccountError::TokenRejected)));
    let redeemed = harness
        .accounts
        .redeem_one_time(OneTimeKind::PasswordReset, reset.secret.expose(), now)
        .await;
    assert!(matches!(redeemed, Err(AccountError::TokenRejected)));
}

#[tokio::test]
async fn a_passwordless_account_never_logs_in_with_a_password() {
    let harness = harness().await;
    let new = NewAccount {
        username: "social-account".into(),
        email: None,
        password_hash: String::new(),
        permissions: PermissionSet::empty(),
        username_chosen: false,
    };
    harness
        .store
        .create_account(&new, UnixMillis(1))
        .await
        .unwrap();

    for guess in ["", PASSWORD] {
        let login = harness
            .accounts
            .login_password(
                "social-account",
                ClientPassword::Plain(guess),
                "127.0.0.1".parse().unwrap(),
                UnixMillis::now(),
            )
            .await;
        assert!(
            matches!(login, Err(AccountError::WrongPassword)),
            "{guess:?}"
        );
    }
}

#[tokio::test]
async fn every_success_body_is_the_one_the_spec_documents() {
    let harness = harness().await;
    let keyed = |request: reqwest::RequestBuilder| request.header(API_KEY_HEADER, FILE_KEY);
    let mut checked = 0;
    let mut check = |method: &str, path: &str, (status, body): (StatusCode, Value)| {
        assert!(status.is_success(), "{method} {path}: {status} {body}");
        assert_documented(method, path, status, &body);
        checked += 1;
    };

    let register = json!({ "username": "collei", "email": "collei@sumeru.com",
                            "password": PASSWORD, "captcha": "pass" });
    let signed_in = answer(harness.post("/register").json(&register)).await;
    let session = signed_in.1["session"]["token"].as_str().unwrap().to_owned();
    check("post", "/register", signed_in);

    let login = json!({ "identifier": "collei", "password": PASSWORD });
    check(
        "post",
        "/login",
        answer(harness.post("/login").json(&login)).await,
    );
    check(
        "get",
        "/account",
        answer(harness.get("/account").bearer_auth(&session)).await,
    );
    let token = keyed(harness.post("/email/verification-tokens")).bearer_auth(&session);
    check("post", "/email/verification-tokens", answer(token).await);
    let change = json!({ "new_email": "collei@amurta.com", "current_password": PASSWORD });
    let token = keyed(harness.post("/email/change-tokens")).bearer_auth(&session);
    check(
        "post",
        "/email/change-tokens",
        answer(token.json(&change)).await,
    );
    let reset = json!({ "email": "collei@sumeru.com" });
    let token = keyed(harness.post("/password-reset/tokens")).json(&reset);
    check("post", "/password-reset/tokens", answer(token).await);

    let pair = json!({ "provider": "github", "subject": "4242" });
    let link = keyed(harness.post("/social/link")).bearer_auth(&session);
    check("post", "/social/link", answer(link.json(&pair)).await);
    let listed = harness.get("/account/identities").bearer_auth(&session);
    check("get", "/account/identities", answer(listed).await);
    let social = keyed(harness.post("/social/sign-in")).json(&pair);
    check("post", "/social/sign-in", answer(social).await);

    let password = json!({ "current_password": PASSWORD, "new_password": "battery staple" });
    let changed = harness.post("/account/password").bearer_auth(&session);
    let changed = answer(changed.json(&password)).await;
    let session = changed.1["session"]["token"].as_str().unwrap().to_owned();
    check("post", "/account/password", changed);
    let delete = json!({ "current_password": "battery staple" });
    let deleted = harness.post("/account/delete").bearer_auth(&session);
    check(
        "post",
        "/account/delete",
        answer(deleted.json(&delete)).await,
    );
    let reactivate = json!({ "identifier": "collei", "password": "battery staple" });
    let reactivated = answer(harness.post("/account/reactivate").json(&reactivate)).await;
    check("post", "/account/reactivate", reactivated);

    assert_eq!(checked, 12);
}

#[tokio::test]
async fn every_request_field_in_the_spec_is_one_its_route_takes() {
    let harness = harness().await;
    let account = harness.account("dehya", None).await;
    let session = harness.session(account.id).await;
    let spec = spec();

    for (path, item) in spec["paths"].as_object().unwrap() {
        for (method, operation) in item.as_object().unwrap() {
            let schema = &operation["requestBody"]["content"]["application/json"]["schema"];
            let Some(reference) = schema["$ref"].as_str() else {
                continue;
            };
            let name = reference.rsplit('/').next().unwrap();
            let properties = spec["components"]["schemas"][name]["properties"].as_object();
            let body: serde_json::Map<String, Value> = properties
                .unwrap()
                .iter()
                .map(|(key, field)| (key.clone(), sample(field)))
                .collect();

            let request = harness
                .client
                .request(method.to_uppercase().parse().unwrap(), harness.url(path))
                .header(API_KEY_HEADER, FILE_KEY)
                .bearer_auth(&session)
                .json(&body);
            let (_, answer) = answer(request).await;
            let reason = answer["details"]["reason"].as_str().unwrap_or_default();
            assert!(
                !reason.contains("unknown field") && !reason.contains("missing field"),
                "{method} {path}: {reason}"
            );
        }
    }
}

fn sample(field: &Value) -> Value {
    let named = |name: &str| {
        field["type"] == name
            || field["type"]
                .as_array()
                .is_some_and(|types| types.contains(&json!(name)))
    };
    match () {
        () if named("boolean") => json!(false),
        () if named("integer") => json!(1),
        _ => json!("x"),
    }
}
