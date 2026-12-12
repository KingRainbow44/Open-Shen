use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::Form;
use axum::routing::post;
use axum::{Json, Router};
use open_shen_bootstrap::ConfigDoc;
use open_shen_data::{AccountRow, Store};
use open_shen_sdk::accounts::{
    AccountError, Accounts, ClientPassword, CreateAccount, Login, NewAccountSource,
};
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

/// Auto-create asks the plugin check through `admit`; these tests have none.
pub trait LoginPassword {
    async fn login_password(
        &self,
        identifier: &str,
        password: ClientPassword<'_>,
        client: IpAddr,
        now: UnixMillis,
    ) -> Result<Login, AccountError>;
}

impl LoginPassword for Accounts {
    async fn login_password(
        &self,
        identifier: &str,
        password: ClientPassword<'_>,
        client: IpAddr,
        now: UnixMillis,
    ) -> Result<Login, AccountError> {
        let admit_all = |_: String| std::future::ready(Ok(()));
        self.login_password_admitted(identifier, password, client, now, admit_all)
            .await
    }
}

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
    harness_on(config(sdk, frontend), |state| state).await
}

/// As `harness`, asking `plugins` about registrations and logins.
#[cfg(feature = "plugins")]
pub async fn harness_with_plugins(plugins: Arc<open_shen_plugin_host::PluginHost>) -> Harness {
    harness_on(config("", ""), |state| state.with_plugins(Some(plugins))).await
}

async fn harness_on(
    config: SdkConfig,
    finish: impl FnOnce(FrontendState) -> FrontendState,
) -> Harness {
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
    let address = serve(api::router(finish(state))).await;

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

pub fn spec() -> Value {
    serde_json::from_str(api::SPEC).expect("openapi.json is JSON")
}

/// Asserts `body` is what the spec documents for this operation and status, field by field.
pub fn assert_documented(method: &str, path: &str, status: StatusCode, body: &Value) {
    let spec = spec();
    let response = &spec["paths"][path][method]["responses"][status.as_str()];
    let schema = &response["content"]["application/json"]["schema"];
    assert!(
        !schema.is_null(),
        "{method} {path} documents no {status} body"
    );
    assert_schema(&spec, schema, body, &format!("{method} {path}"));
}

fn assert_schema(spec: &Value, schema: &Value, value: &Value, at: &str) {
    let schema = resolve(spec, schema, value);
    let types: Vec<&str> = match &schema["type"] {
        Value::String(name) => vec![name.as_str()],
        Value::Array(names) => names.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    let found = match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(number) if number.is_u64() || number.is_i64() => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    assert!(types.contains(&found), "{at}: {value} is not {types:?}");

    if let Value::Object(object) = value {
        let properties = schema["properties"].as_object().unwrap();
        for (key, field) in object {
            let documented = properties.get(key);
            let documented =
                documented.unwrap_or_else(|| panic!("{at}: `{key}` is not documented"));
            assert_schema(spec, documented, field, &format!("{at}.{key}"));
        }
        for key in schema["required"].as_array().into_iter().flatten() {
            let key = key.as_str().unwrap();
            assert!(object.contains_key(key), "{at}: `{key}` is missing");
        }
    }

    if let Value::Array(items) = value {
        for item in items {
            assert_schema(spec, &schema["items"], item, &format!("{at}[]"));
        }
    }
}

/// Follows a `$ref`, and picks the `oneOf` branch that fits a `null` or not.
fn resolve<'s>(spec: &'s Value, schema: &'s Value, value: &Value) -> &'s Value {
    if let Some(reference) = schema["$ref"].as_str() {
        let name = reference.rsplit('/').next().unwrap();
        return &spec["components"]["schemas"][name];
    }

    let Some(branches) = schema["oneOf"].as_array() else {
        return schema;
    };
    let null_branch = |branch: &&Value| branch["type"] == "null";
    let branch = match value.is_null() {
        true => branches.iter().find(null_branch),
        false => branches.iter().find(|branch| !null_branch(branch)),
    };
    resolve(spec, branch.expect("a nullable oneOf"), value)
}
