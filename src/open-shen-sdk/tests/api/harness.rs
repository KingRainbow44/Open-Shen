use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::Form;
use axum::routing::post;
use axum::{Json, Router};
use open_shen_bootstrap::ConfigDoc;
use open_shen_data::{AccountRow, Store};
use open_shen_sdk::accounts::{Accounts, CreateAccount, NewAccountSource};
use open_shen_sdk::api::auth::ApiKeys;
use open_shen_sdk::api::{self, FrontendState};
use open_shen_sdk::http::register::turnstile::Turnstile;
use open_shen_sdk::{SdkConfig, load_config};
use open_shen_types::{AccountId, UnixMillis};
use reqwest::{RequestBuilder, StatusCode};
use serde_json::{Value, json};
use tokio::net::TcpListener;

/// The `website` key in `tests/fixtures/frontend.keys`.
pub const FILE_KEY: &str = "test-website-key-0123456789abcdef0123";
pub const ORIGIN: &str = "https://account.example.com";
/// The siteverify stand-in fails this captcha and passes any other.
pub const BAD_CAPTCHA: &str = "bad-captcha";
pub const PASSWORD: &str = "correct horse";

pub struct Harness {
    pub base: String,
    pub store: Arc<Store>,
    pub accounts: Accounts,
    pub keys: ApiKeys,
    pub config: SdkConfig,
    pub client: reqwest::Client,
}

pub async fn serve(router: Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    address
}

/// Registration open, Turnstile on the stand-in, the fixture key file, `ORIGIN` allowed.
pub async fn harness() -> Harness {
    harness_with("", "").await
}

/// `sdk` lines go under `[sdk]`, `frontend` lines under `[sdk.frontend]`.
pub async fn harness_with(sdk: &str, frontend: &str) -> Harness {
    let config = config(sdk, frontend);
    let store = Arc::new(Store::connect(&config.database).await.unwrap());
    let accounts = Accounts::new(store.clone(), &config, None);
    let frontend = config.frontend.clone().unwrap();
    let keys = ApiKeys::load(store.clone(), frontend.key_file.as_deref()).unwrap();

    let siteverify = siteverify().await;
    let turnstile = config.turnstile.as_ref().map(|turnstile| {
        let secret = turnstile.secret().unwrap();
        Turnstile::new(
            reqwest::Client::new(),
            &siteverify,
            &turnstile.site_key,
            secret,
        )
    });

    let state = FrontendState::new(
        accounts.clone(),
        keys.clone(),
        frontend,
        config.http.clone(),
        turnstile,
    );
    let address = serve(api::router(state)).await;

    Harness {
        base: format!("http://{address}"),
        store,
        accounts,
        keys,
        config,
        client: reqwest::Client::new(),
    }
}

/// Registration is open unless `sdk` sets it.
pub fn config(sdk: &str, frontend: &str) -> SdkConfig {
    let registration = if sdk.contains("registration") {
        ""
    } else {
        "registration = \"open\"\n"
    };
    let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let text = format!(
        "[sdk]\npassword_transport = \"rsa_or_plain\"\n{registration}{sdk}\n\
         [sdk.turnstile]\nsite_key = \"1x00000000000000000000AA\"\n\
         secret_file = \"{fixtures}/turnstile.secret\"\n\
         [sdk.frontend]\nkey_file = \"{fixtures}/frontend.keys\"\ncors_origins = [\"{ORIGIN}\"]\n\
         {frontend}\n\
         [sdk.http]\nlisten = \"127.0.0.1:0\"\n[sdk.database]\nurl = \"sqlite::memory:\"\n\
         [broker]\nkind = \"in_process\"\n"
    );
    load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap()).unwrap()
}

/// A siteverify stand-in passing every captcha but `BAD_CAPTCHA`.
async fn siteverify() -> String {
    let verify = |Form(form): Form<HashMap<String, String>>| async move {
        let passed = form
            .get("response")
            .is_some_and(|token| token != BAD_CAPTCHA);
        Json(json!({ "success": passed }))
    };
    let address = serve(Router::new().route("/siteverify", post(verify))).await;
    format!("http://{address}/siteverify")
}

impl Harness {
    /// `/login` -> `http://<address>/api/v1/login`.
    pub fn url(&self, path: &str) -> String {
        format!("{}/api/v1{path}", self.base)
    }

    pub fn get(&self, path: &str) -> RequestBuilder {
        self.client.get(self.url(path))
    }

    pub fn post(&self, path: &str) -> RequestBuilder {
        self.client.post(self.url(path))
    }

    /// A password account made the way the admin API makes one.
    pub async fn account(&self, username: &str, email: Option<&str>) -> AccountRow {
        let new = CreateAccount {
            username,
            email,
            password: PASSWORD,
            permissions: None,
        };
        self.accounts
            .create(new, NewAccountSource::Admin, UnixMillis::now())
            .await
            .unwrap()
    }

    /// A web session secret for `Authorization: Bearer`.
    pub async fn session(&self, account: AccountId) -> String {
        let issued = self
            .accounts
            .issue_web_session(account, UnixMillis::now())
            .await
            .unwrap();
        issued.secret.expose().to_owned()
    }
}

/// The status and the JSON body; an empty body reads as `null`.
pub async fn answer(request: RequestBuilder) -> (StatusCode, Value) {
    let response = request.send().await.unwrap();
    let status = response.status();
    let text = response.text().await.unwrap();
    let body = if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap()
    };

    (status, body)
}

/// Asserts the error body's code and returns its details.
pub fn error_code(body: &Value, code: &str) -> Value {
    assert_eq!(body["code"], code, "{body}");
    body["details"].clone()
}
