use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::extract::{Form, State};
use axum::routing::post;
use axum::{Json, Router};
use open_shen_bootstrap::ConfigDoc;
use open_shen_data::Store;
use open_shen_sdk::accounts::Accounts;
use open_shen_sdk::http::register::Register;
use open_shen_sdk::http::register::turnstile::Turnstile;
use open_shen_sdk::load_config;
use reqwest::StatusCode;
use tokio::net::TcpListener;

const SECRET: &str = "test-turnstile-secret";

type Seen = Arc<Mutex<Vec<HashMap<String, String>>>>;

struct Harness {
    base: String,
    store: Arc<Store>,
    siteverify: Seen,
}

async fn serve(router: Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    address
}

/// A siteverify stand-in answering `reply` and recording every form it gets.
async fn siteverify(reply: serde_json::Value) -> (String, Seen) {
    let seen = Seen::default();
    let handler = |State((seen, reply)): State<(Seen, serde_json::Value)>,
                   Form(form): Form<HashMap<String, String>>| async move {
        seen.lock().unwrap().push(form);
        Json(reply)
    };
    let router = Router::new()
        .route("/siteverify", post(handler))
        .with_state((seen.clone(), reply));
    let address = serve(router).await;
    (format!("http://{address}/siteverify"), seen)
}

async fn harness(registration: &str, siteverify_url: Option<String>, seen: Seen) -> Harness {
    let secret_file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/turnstile.secret"
    );
    let text = format!(
        "[sdk]\npassword_transport = \"rsa_or_plain\"\nregistration = \"{registration}\"\n\
         default_permissions = [\"player.*\"]\n\
         [sdk.turnstile]\nsite_key = \"1x00000000000000000000AA\"\nsecret_file = {secret_file:?}\n\
         [sdk.http]\nlisten = \"127.0.0.1:0\"\n[sdk.database]\nurl = \"sqlite::memory:\"\n\
         [broker]\nkind = \"in_process\"\n"
    );
    let config = load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap()).unwrap();

    let store = Arc::new(Store::connect(&config.database).await.unwrap());
    let accounts = Accounts::new(store.clone(), &config, None);

    let turnstile = siteverify_url.map(|url| {
        let site_key = &config.turnstile.as_ref().unwrap().site_key;
        Turnstile::new(
            reqwest::Client::new(),
            &url,
            site_key,
            config.turnstile.as_ref().unwrap().secret().unwrap(),
        )
    });

    let register = Register::new(accounts, turnstile, config.http.clone(), None);
    let address = serve(register.router()).await;

    Harness {
        base: format!("http://{address}/account/register"),
        store,
        siteverify: seen,
    }
}

async fn open_with(reply: serde_json::Value) -> Harness {
    let (url, seen) = siteverify(reply).await;
    harness("open", Some(url), seen).await
}

fn form<'a>(username: &'a str, password_again: &'a str) -> Vec<(&'static str, &'a str)> {
    vec![
        ("username", username),
        ("email", "Lumine@Teyvat.com"),
        ("password", "correct horse"),
        ("password_again", password_again),
        ("cf-turnstile-response", "XXXX.DUMMY.TOKEN.XXXX"),
    ]
}

async fn post_form(harness: &Harness, fields: &[(&str, &str)]) -> (StatusCode, String) {
    let reply = reqwest::Client::new()
        .post(&harness.base)
        .form(fields)
        .send()
        .await
        .unwrap();
    (reply.status(), reply.text().await.unwrap())
}

#[tokio::test]
async fn registration_while_closed_answers_404() {
    let (url, seen) = siteverify(serde_json::json!({"success": true})).await;
    let harness = harness("closed", Some(url), seen).await;
    let get = reqwest::get(&harness.base).await.unwrap();
    assert_eq!(get.status(), StatusCode::NOT_FOUND);
    let (status, _) = post_form(&harness, &form("lumine", "correct horse")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(harness.siteverify.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_clients_register_link_lands_on_a_page_that_forwards_to_the_form() {
    let harness = open_with(serde_json::json!({"success": true})).await;
    let url = harness
        .base
        .replace("/account/register", "/login-platform/index.html");
    let page = reqwest::get(format!("{url}?lang=en#/email-register"))
        .await
        .unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    assert!(
        page.text()
            .await
            .unwrap()
            .contains(r#"location.replace("/account/register")"#)
    );
}

#[tokio::test]
async fn the_clients_register_link_answers_404_while_registration_is_closed() {
    let (url, seen) = siteverify(serde_json::json!({"success": true})).await;
    let harness = harness("closed", Some(url), seen).await;
    let url = harness
        .base
        .replace("/account/register", "/login-platform/index.html");
    let page = reqwest::get(url).await.unwrap();
    assert_eq!(page.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_form_shows_the_site_key() {
    let harness = open_with(serde_json::json!({"success": true})).await;
    let page = reqwest::get(&harness.base).await.unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    let page = page.text().await.unwrap();
    assert!(page.contains(r#"data-sitekey="1x00000000000000000000AA""#));
    assert!(!page.contains("{{"));
}

#[tokio::test]
async fn registration_creates_an_account_with_the_default_permissions() {
    let harness = open_with(serde_json::json!({"success": true, "error-codes": []})).await;
    let (status, page) = post_form(&harness, &form("Lumine", "correct horse")).await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(page.contains("Account created. You can log in from the game."));
    let row = harness
        .store
        .account_by_username("lumine")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.permissions.to_db_string(), "player.*");
    assert_eq!(row.email.as_deref(), Some("lumine@teyvat.com"));
    let seen = harness.siteverify.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0]["secret"], SECRET);
    assert_eq!(seen[0]["response"], "XXXX.DUMMY.TOKEN.XXXX");
    assert_eq!(seen[0]["remoteip"], "127.0.0.1");
}

#[tokio::test]
async fn registration_with_a_rejected_captcha_answers_400_and_creates_nothing() {
    let reply = serde_json::json!({"success": false, "error-codes": ["invalid-input-response"]});
    let harness = open_with(reply).await;
    let (status, page) = post_form(&harness, &form("lumine", "correct horse")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(page.contains("The captcha check failed. Please try again."));
    assert!(
        harness
            .store
            .account_by_username("lumine")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn registration_fails_closed_when_siteverify_is_unreachable() {
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/siteverify", closed.local_addr().unwrap());
    drop(closed);
    let harness = harness("open", Some(url), Seen::default()).await;
    let (status, _) = post_form(&harness, &form("lumine", "correct horse")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        harness
            .store
            .account_by_username("lumine")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn mismatched_passwords_answer_400_and_echo_nothing() {
    let harness = open_with(serde_json::json!({"success": true})).await;
    let (status, page) = post_form(&harness, &form("<i>lumine</i>", "correct horsf")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!page.contains("lumine"));
    assert!(
        harness
            .store
            .account_by_username("<i>lumine</i>")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn a_taken_username_answers_400() {
    let harness = open_with(serde_json::json!({"success": true})).await;
    post_form(&harness, &form("lumine", "correct horse")).await;
    let (status, page) = post_form(&harness, &form("LUMINE", "correct horse")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(page.contains("That username is taken."));
}

#[tokio::test]
async fn the_sixth_attempt_from_one_address_in_an_hour_answers_429() {
    let harness = open_with(serde_json::json!({"success": false})).await;
    for _ in 0..5 {
        let (status, _) = post_form(&harness, &form("lumine", "correct horse")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, _) = post_form(&harness, &form("lumine", "correct horse")).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(harness.siteverify.lock().unwrap().len(), 5);
}

const FRONTEND: &str = "https://account.example.com";

/// Registration closed and no Turnstile, so only `frontend_url` can answer.
async fn redirecting() -> String {
    let text = format!(
        "[sdk]\npassword_transport = \"rsa_or_plain\"\n\
         [sdk.frontend]\nfrontend_url = \"{FRONTEND}/\"\n\
         [sdk.http]\nlisten = \"127.0.0.1:0\"\n[sdk.database]\nurl = \"sqlite::memory:\"\n\
         [broker]\nkind = \"in_process\"\n"
    );
    let config = load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap()).unwrap();
    let store = Arc::new(Store::connect(&config.database).await.unwrap());
    let accounts = Accounts::new(store, &config, None);
    let frontend_url = config.frontend.and_then(|frontend| frontend.frontend_url);

    let register = Register::new(accounts, None, config.http.clone(), frontend_url);
    let address = serve(register.router()).await;

    format!("http://{address}")
}

#[tokio::test]
async fn a_frontend_url_redirects_every_register_route_to_its_register_page() {
    let base = redirecting().await;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let get = client.get(format!("{base}/account/register")).send();
    let post = client
        .post(format!("{base}/account/register"))
        .form(&form("lumine", "correct horse"))
        .send();
    let link = client
        .get(format!(
            "{base}/login-platform/index.html?lang=en#/email-register"
        ))
        .send();

    for (reply, status) in [
        (get.await.unwrap(), StatusCode::FOUND),
        (post.await.unwrap(), StatusCode::SEE_OTHER),
        (link.await.unwrap(), StatusCode::FOUND),
    ] {
        assert_eq!(reply.status(), status, "{}", reply.url());
        let location = &reply.headers()[reqwest::header::LOCATION];
        assert_eq!(location, "https://account.example.com/register");
    }
}
