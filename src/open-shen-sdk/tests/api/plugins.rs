//! Server plugins asked about `/api/v1` registrations, logins and social sign-ins.

use std::sync::Arc;

use open_shen_plugin_host::PluginHost;
use open_shen_plugin_host::fixtures::{Fixtures, command};
use open_shen_plugin_host::wit::events::EventKind;
use open_shen_sdk::api::auth::API_KEY_HEADER;
use open_shen_transport::{Identity, Scope, ServerId, ServiceKind};
use open_shen_types::UnixMillis;
use reqwest::{RequestBuilder, StatusCode};
use serde_json::{Value, json};

use crate::harness::{FILE_KEY, Harness, PASSWORD, answer, error_code, harness_with_plugins};

const RAISED: &[EventKind] = &[EventKind::AccountRegistered];
const NODES: &[&str] = &[
    "command.register",
    "check.sdk.account.login",
    "check.sdk.account.register",
    "event.sdk.account.registered",
];

struct Ruled {
    _fixtures: Fixtures,
    host: Arc<PluginHost>,
    harness: Harness,
}

/// The `service_rules` fixture as plugin `rules`, answering by `rules`.
async fn ruled(test: &str, rules: &str) -> Ruled {
    let fixtures = Fixtures::new(test).add("rules", "service_rules", "sdk", NODES, rules);
    let sdk = Identity::new(Scope::Global, ServiceKind::Sdk, ServerId::new(1).unwrap()).unwrap();
    let host = Arc::new(fixtures.host(&sdk, RAISED));
    let harness = harness_with_plugins(Arc::clone(&host)).await;

    Ruled { _fixtures: fixtures, host, harness }
}

fn register(harness: &Harness, username: &str) -> RequestBuilder {
    let body = json!({ "username": username, "password": PASSWORD, "captcha": "ok" });
    harness.post("/register").json(&body)
}

fn sign_in(harness: &Harness, subject: &str) -> RequestBuilder {
    harness
        .post("/social/sign-in")
        .header(API_KEY_HEADER, FILE_KEY)
        .json(&json!({ "provider": "discord", "subject": subject }))
}

fn refusal(status: StatusCode, body: &Value) -> Value {
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    error_code(body, "plugin_refused")["reason"].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_a_plugin_denies_cannot_register_through_the_api() {
    let ruled = ruled("api-register-denied", "deny register bob").await;

    let (status, body) = answer(register(&ruled.harness, "bob")).await;

    assert_eq!(refusal(status, &body), "this name may not register");
    let row = ruled
        .harness
        .store
        .account_by_username("bob")
        .await
        .unwrap();
    assert!(row.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_api_registration_is_heard_by_plugins() {
    let ruled = ruled("api-registered", "").await;

    let (status, body) = answer(register(&ruled.harness, "alice")).await;

    assert_eq!(status, StatusCode::CREATED, "{body}");
    let heard = command(&ruled.host, "rules", "heard");
    assert_eq!(heard, "registered alice from 127.0.0.1");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_web_login_a_plugin_denies_is_refused_and_keeps_no_session() {
    let ruled = ruled("api-login-denied", "deny login bob").await;
    let bob = ruled.harness.account("bob", None).await;

    let login = json!({ "identifier": "bob", "password": PASSWORD });
    let (status, body) = answer(ruled.harness.post("/login").json(&login)).await;

    assert_eq!(refusal(status, &body), "this account may not log in");
    let live = ruled
        .harness
        .accounts
        .end_web_sessions(bob.id)
        .await
        .unwrap();
    assert_eq!(live, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_social_sign_up_from_a_denied_address_creates_no_account() {
    let ruled = ruled("api-social-denied", "deny register 127.0.0.1").await;

    let (status, body) = answer(sign_in(&ruled.harness, "1")).await;

    assert_eq!(refusal(status, &body), "this name may not register");
    let link = ruled.harness.store.identity("discord", "1").await.unwrap();
    assert!(link.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_social_sign_up_is_heard_as_a_registration() {
    let ruled = ruled("api-social-registered", "").await;

    let (status, body) = answer(sign_in(&ruled.harness, "1")).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let heard = command(&ruled.host, "rules", "heard");
    let username = body["account"]["username"].as_str().unwrap();
    assert_eq!(heard, format!("registered {username} from 127.0.0.1"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_social_sign_in_a_plugin_denies_is_refused() {
    let ruled = ruled("api-social-login-denied", "deny login 127.0.0.1").await;

    let (status, body) = answer(sign_in(&ruled.harness, "1")).await;

    assert_eq!(refusal(status, &body), "this account may not log in");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_api_registration_whose_login_a_plugin_denies_keeps_no_session() {
    let ruled = ruled("api-register-login-denied", "deny login bob").await;

    let (status, body) = answer(register(&ruled.harness, "bob")).await;

    assert_eq!(refusal(status, &body), "this account may not log in");
    let bob = ruled
        .harness
        .store
        .account_by_username("bob")
        .await
        .unwrap();
    let live = ruled
        .harness
        .accounts
        .end_web_sessions(bob.unwrap().id)
        .await
        .unwrap();
    assert_eq!(live, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reactivation_a_plugin_denies_keeps_the_account_deleted_and_signed_out() {
    let ruled = ruled("api-reactivate-denied", "deny login bob").await;
    let bob = ruled.harness.account("bob", None).await;
    let accounts = &ruled.harness.accounts;
    accounts.delete(bob.id, UnixMillis::now()).await.unwrap();

    let reactivate = json!({ "identifier": "bob", "password": PASSWORD });
    let request = ruled.harness.post("/account/reactivate").json(&reactivate);
    let (status, body) = answer(request).await;

    assert_eq!(refusal(status, &body), "this account may not log in");
    let row = ruled.harness.store.account_by_id(bob.id).await.unwrap();
    assert!(row.unwrap().deleted_at.is_some());
    assert_eq!(accounts.end_web_sessions(bob.id).await.unwrap(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_social_sign_in_a_plugin_denies_leaves_a_pending_delete_in_place() {
    let ruled = ruled("api-social-deleted-denied", "deny login 127.0.0.1").await;
    answer(sign_in(&ruled.harness, "1")).await;
    let link = ruled.harness.store.identity("discord", "1").await.unwrap();
    let account = link.unwrap().account_id;
    let accounts = &ruled.harness.accounts;
    accounts.delete(account, UnixMillis::now()).await.unwrap();

    let pair = json!({ "provider": "discord", "subject": "1", "reactivate": true });
    let request = ruled
        .harness
        .post("/social/sign-in")
        .header(API_KEY_HEADER, FILE_KEY)
        .json(&pair);
    let (status, body) = answer(request).await;

    assert_eq!(refusal(status, &body), "this account may not log in");
    let row = ruled.harness.store.account_by_id(account).await.unwrap();
    assert!(row.unwrap().deleted_at.is_some());
}
