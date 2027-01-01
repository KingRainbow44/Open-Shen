use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, StatusCode, header};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use open_shen_bootstrap::ConfigDoc;
use open_shen_crypto::PasswordKey;
use open_shen_data::{Store, TokenKind, TokenRow};
use open_shen_sdk::accounts::{Accounts, BanUntil, CreateAccount, NewAccountSource, TokenSecret};
use open_shen_sdk::config::load_password_key;
use open_shen_sdk::http::{SdkState, router};
use open_shen_sdk::load_config;
use open_shen_types::{AccountId, PermissionSet, UnixMillis};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tower::ServiceExt;

const PASSWORD: &str = "hunter2 hunter2";
const DEVICE: &str = "0123456789abcdef-device";
const PASSPORT_LOGIN: &str = "/hk4e_global/account/ma-passport/api/appLoginByPassword";
const VERIFY_STOKEN: &str = "/hk4e_global/account/ma-passport/token/verifySToken";
const THIRD_PARTY_LOGIN: &str = "/hk4e_global/account/ma-passport/api/appLoginByThirdParty";
const OAUTH_PAGE: &str = "/single-page/third-party-oauth.html";
const SHIELD_LOGIN: &str = "/hk4e_global/mdk/shield/api/login";
const SHIELD_VERIFY: &str = "/hk4e_global/mdk/shield/api/verify";
const GRANTER_LOGIN: &str = "/hk4e_global/combo/granter/login/v2/login";
const LOAD_CONFIG: &str = "/hk4e_global/mdk/shield/api/loadConfig";

struct Harness {
    router: Router,
    accounts: Accounts,
    store: Arc<Store>,
    key: PasswordKey,
}

fn keys_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/keys")
}

/// The fixture password key under the rsa transport. `sdk` lands in `[sdk]`.
async fn harness(sdk: &str) -> Harness {
    harness_in(sdk, "", "", &keys_dir()).await
}

/// `http` lands in `[sdk.http]`, `rest` after `[crypto]`, whose `keys_dir` is `keys`.
async fn harness_in(sdk: &str, http: &str, rest: &str, keys: &Path) -> Harness {
    harness_on(sdk, http, rest, keys, |state| state).await
}

async fn harness_on(
    sdk: &str,
    http: &str,
    rest: &str,
    keys: &Path,
    finish: impl FnOnce(SdkState) -> SdkState,
) -> Harness {
    let text = format!(
        "[sdk]\npassword_transport = \"rsa\"\n{sdk}\n\
         [sdk.http]\nlisten = \"127.0.0.1:0\"\n{http}\n[sdk.database]\nurl = \"sqlite::memory:\"\n\
         [broker]\nkind = \"in_process\"\n[crypto]\nkeys_dir = {:?}\n{rest}",
        keys.display().to_string()
    );
    let config = load_config(&ConfigDoc::from_parts(&text, Vec::new()).unwrap()).unwrap();

    let store = Arc::new(Store::connect(&config.database).await.unwrap());
    let key = Arc::new(load_password_key(&keys_dir()).unwrap());
    let accounts = Accounts::new(store.clone(), &config, Some(key.clone()));

    let client = reqwest::Client::new();
    let no_tiers = serde_json::Value::Array(Vec::new());
    let state = SdkState::load(
        Arc::new(config),
        accounts.clone(),
        Some(&key),
        client,
        &no_tiers,
    )
    .unwrap();
    let peer: SocketAddr = "127.0.0.1:40000".parse().unwrap();

    Harness {
        router: router(finish(state)).layer(MockConnectInfo(peer)),
        accounts,
        store,
        key: load_password_key(&keys_dir()).unwrap(),
    }
}

impl Harness {
    async fn create(&self, username: &str) -> AccountId {
        let email = format!("{username}@example.com");
        let new = CreateAccount {
            username,
            email: Some(&email),
            password: PASSWORD,
            permissions: None,
        };
        let created = self
            .accounts
            .create(new, NewAccountSource::Admin, UnixMillis::now());
        created.await.unwrap().id
    }

    fn encrypt(&self, text: &str) -> String {
        let ciphertext = self.key.public().pkcs1v15_encrypt(text.as_bytes()).unwrap();
        STANDARD.encode(ciphertext)
    }

    async fn send(&self, request: Request<Body>) -> (StatusCode, Vec<u8>) {
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, body.to_vec())
    }

    async fn get(&self, uri: &str) -> (StatusCode, Vec<u8>) {
        self.send(Request::get(uri).body(Body::empty()).unwrap())
            .await
    }

    async fn post_raw(&self, uri: &str, body: Vec<u8>, device: bool) -> (StatusCode, Vec<u8>) {
        let mut request = Request::post(uri).header("content-type", "application/json");
        if device {
            request = request.header("x-rpc-device_id", DEVICE);
        }
        self.send(request.body(Body::from(body)).unwrap()).await
    }

    /// Asserts HTTP 200, as every refusal is a retcode.
    async fn post(&self, uri: &str, body: Value) -> Value {
        let (status, body) = self
            .post_raw(uri, body.to_string().into_bytes(), true)
            .await;
        assert_eq!(status, StatusCode::OK);
        serde_json::from_slice(&body).unwrap()
    }

    async fn passport_login(&self, account: &str, password: &str) -> Value {
        let body = json!({ "account": self.encrypt(account), "password": self.encrypt(password) });
        self.post(PASSPORT_LOGIN, body).await
    }

    async fn shield_login(&self, account: &str, password: &str) -> Value {
        let body =
            json!({ "account": account, "password": self.encrypt(password), "is_crypto": true });
        self.post(SHIELD_LOGIN, body).await
    }

    async fn ticket(&self, account: AccountId) -> String {
        let row = self.store.account_by_id(account).await.unwrap().unwrap();
        let issued = self.accounts.issue_game_login(&row, UnixMillis::now());
        issued.await.unwrap().secret.expose().to_owned()
    }

    async fn third_party_login(&self, ticket: &str) -> Value {
        let body = json!({ "thirdparty_type": "gl", "token": ticket, "login_only": false });
        self.post(THIRD_PARTY_LOGIN, body).await
    }

    async fn granter_login(&self, uid: &str, token: &str) -> Value {
        let data = json!({ "uid": uid, "token": token, "guest": false }).to_string();
        let body =
            json!({ "app_id": 4, "channel_id": 1, "data": data, "device": DEVICE, "sign": "x" });
        self.post(GRANTER_LOGIN, body).await
    }
}

fn retcode(answer: &Value) -> i64 {
    answer["retcode"].as_i64().unwrap()
}

fn keys(object: &Value) -> Vec<&String> {
    object.as_object().unwrap().keys().collect()
}

#[tokio::test]
async fn an_unknown_path_answers_404_with_an_empty_body() {
    let harness = harness("").await;
    let (status, body) = harness.get("/hk4e_global/mdk/guest/guest/v2/login").await;
    assert_eq!((status, body.len()), (StatusCode::NOT_FOUND, 0));
}

#[tokio::test]
async fn create_order_issues_an_order_whose_pay_page_reports_success() {
    let harness = harness("").await;
    let answer = harness
        .post(
            "/hk4e_global/mdk/luckycat/luckycat/createOrder",
            json!({ "order": "{}" }),
        )
        .await;
    let order_no = answer["data"]["order_no"].as_str().unwrap();
    assert_eq!(retcode(&answer), 0);
    assert_eq!(answer["data"]["session_token"], order_no);
    assert_eq!(answer["data"]["cluster"], "default");

    let (status, page) = harness
        .get(&format!("/payment/index.html?order_no={order_no}"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        String::from_utf8(page)
            .unwrap()
            .contains("uniwebview://pay_success")
    );
}

#[tokio::test]
async fn the_checkout_path_is_the_pay_page_without_an_order_marker() {
    let harness = harness("").await;
    let (status, page) = harness
        .get("/default/payment/global-platform/checkout/index.html")
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        String::from_utf8(page)
            .unwrap()
            .contains("uniwebview://pay_success")
    );
}

#[tokio::test]
async fn get_gate_address_lists_the_configured_gate() {
    let harness = harness("gate_address = \"127.0.0.1:22102\"").await;

    let (status, body) = harness
        .get("/dispatch/dispatch/getGateAddress?region=dev")
        .await;

    assert_eq!(status, StatusCode::OK);
    let answer: Value = serde_json::from_slice(&body).unwrap();
    let gate = json!({ "address_list": [{ "ip": "127.0.0.1", "port": 22102 }] });
    assert_eq!(
        answer,
        json!({ "retcode": 0, "message": "OK", "data": gate })
    );
}

#[tokio::test]
async fn get_gate_address_answers_the_gate_of_the_region_the_client_names() {
    let sdk = "gate_address = \"127.0.0.1:22102\"\ngate_addresses = { na = \"203.0.113.7:22103\" }";
    let harness = harness(sdk).await;
    let gate = |ip, port| json!({ "address_list": [{ "ip": ip, "port": port }] });

    for (query, expected) in [
        ("?region=na", gate("203.0.113.7", 22103)),
        ("?region=%20NA%20", gate("203.0.113.7", 22103)),
        ("?region=eu", gate("127.0.0.1", 22102)),
        ("", gate("127.0.0.1", 22102)),
    ] {
        let path = format!("/dispatch/dispatch/getGateAddress{query}");
        let (status, body) = harness.get(&path).await;

        assert_eq!(status, StatusCode::OK, "{query}");
        let answer: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(answer["data"], expected, "{query}");
    }
}

#[tokio::test]
async fn get_gate_address_for_an_unlisted_region_without_a_fallback_answers_404() {
    let harness = harness("gate_addresses = { na = \"203.0.113.7:22103\" }").await;

    let (listed, _) = harness
        .get("/dispatch/dispatch/getGateAddress?region=na")
        .await;
    let (unlisted, body) = harness
        .get("/dispatch/dispatch/getGateAddress?region=eu")
        .await;

    assert_eq!(listed, StatusCode::OK);
    assert_eq!((unlisted, body.len()), (StatusCode::NOT_FOUND, 0));
}

#[tokio::test]
async fn get_gate_address_without_a_configured_gate_answers_404() {
    let harness = harness("").await;
    let (status, body) = harness.get("/dispatch/dispatch/getGateAddress").await;
    assert_eq!((status, body.len()), (StatusCode::NOT_FOUND, 0));
}

#[tokio::test]
async fn a_known_path_with_an_unregistered_method_answers_404() {
    let harness = harness("").await;
    let (status, body) = harness.get("/hk4e_global/combo/red_dot/list").await;
    assert_eq!((status, body.len()), (StatusCode::NOT_FOUND, 0));
    let (status, _) = harness.post_raw("/_ts", Vec::new(), false).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn every_stub_answers_json_under_each_prefix() {
    let harness = harness("").await;
    for path in [
        "/hk4e_global/combo/granter/api/getConfig",
        "/combo/granter/api/getConfig",
        "/hk4e_global/combo/box/api/config/sdk/combo",
        "/hk4e_global/mdk/shield/api/loadConfig",
        "/hk4e_global/account/ma-passport/api/getSwitchStatus",
        "/device-fp/api/getExtList",
        "/perf/config/verify",
        "/common/hk4e_global/announcement/api/getAlertAnn",
        "/common/hk4eugc_global/announcement/api/getAlertAnn",
    ] {
        let (status, body) = harness.get(path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert!(body.is_object(), "{path}");
    }

    let compare =
        json!({ "app_id": 4, "channel_id": 1, "language": "en", "major": 7, "minimum": 0 });
    let answer = harness
        .post(
            "/hk4e_global/combo/granter/api/compareProtocolVersion",
            compare,
        )
        .await;
    assert_eq!(
        answer["data"],
        json!({ "modified": false, "protocol": null })
    );

    let (status, body) = harness
        .post_raw("/sdk/dataUpload", b"[1,2,3]".to_vec(), false)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({ "code": 0 })
    );
}

/// The 7.2 client under Proton reads a reset, not the reply, when its body is left unread.
#[tokio::test]
async fn body_ignoring_posts_answer_only_after_reading_the_whole_body() {
    let harness = harness("").await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(axum::serve(listener, harness.router.clone()).into_future());

    for path in [
        "/hk4e_global/mdk/shopwindow/shopwindow/listPriceTier",
        "/hk4e_global/mdk/luckycat/luckycat/createOrder",
        "/hk4e_global/mdk/not/an/endpoint",
    ] {
        let mut stream = TcpStream::connect(address).await.unwrap();
        let head = format!("POST {path} HTTP/1.1\r\nhost: sdk\r\ncontent-length: 2\r\n\r\n");
        stream.write_all(head.as_bytes()).await.unwrap();
        stream.shutdown().await.unwrap();

        let mut reply = String::new();
        stream.read_to_string(&mut reply).await.unwrap();
        assert!(reply.starts_with("HTTP/1.1 400"), "{path}: {reply}");
    }

    server.abort();
}

#[tokio::test]
async fn granter_get_config_answers_booleans_where_the_client_parses_them() {
    let harness = harness("").await;
    let (_, body) = harness
        .get("/hk4e_global/combo/granter/api/getConfig?app_id=4&channel_id=1&client_type=3")
        .await;
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(retcode(&body), 0);
    for flag in [
        "protocol",
        "qr_enabled",
        "disable_ysdk_guard",
        "enable_announce_pic_popup",
    ] {
        assert!(body["data"][flag].is_boolean(), "{flag}");
    }
    let (_, body) = harness
        .get("/hk4e_global/combo/box/api/config/sdk/combo?biz_key=hk4e_global&client_type=3")
        .await;
    let body: Value = serde_json::from_slice(&body).unwrap();
    let vals = body["data"]["vals"].as_object().unwrap();
    assert!(vals.values().all(Value::is_string));
    assert_eq!(vals["enable_telemetry_data_upload"], "false");
}

#[tokio::test]
async fn passport_logout_answers_ok_with_empty_data() {
    let harness = harness("").await;
    let answer = harness
        .post("/hk4e_global/account/ma-passport/api/logout", json!({}))
        .await;
    assert_eq!(answer, json!({ "retcode": 0, "message": "OK", "data": {} }));
}

#[tokio::test]
async fn get_config_fills_the_country_code_per_request() {
    let harness = harness(r#"country = "DE""#).await;
    let answer = harness
        .post("/hk4e_global/account/ma-passport/api/getConfig", json!({}))
        .await;
    assert_eq!(answer["data"]["ip"]["country_code"], "DE");
}

#[tokio::test]
async fn a_login_body_over_1_mib_is_rejected_before_the_handler() {
    let harness = harness("").await;
    let body = vec![b' '; 1024 * 1024 + 1];
    let (status, _) = harness.post_raw(SHIELD_LOGIN, body, true).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn a_body_that_is_not_json_answers_the_groups_parameter_error() {
    let harness = harness("").await;
    for (path, code) in [
        (SHIELD_LOGIN, -103),
        (PASSPORT_LOGIN, -3001),
        (THIRD_PARTY_LOGIN, -3001),
        (GRANTER_LOGIN, -103),
    ] {
        let (status, body) = harness.post_raw(path, b"not json".to_vec(), true).await;
        assert_eq!(status, StatusCode::OK);
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(retcode(&body), code, "{path}");
        assert!(body["data"].is_null());
    }
}

#[tokio::test]
async fn passport_login_with_encrypted_credentials_returns_a_session_token() {
    let harness = harness("auto_create = true").await;
    let answer = harness.passport_login("traveler", PASSWORD).await;
    assert_eq!(retcode(&answer), 0, "{answer}");
    let data = &answer["data"];
    assert_eq!(data["token"]["token_type"], 1);
    assert_eq!(data["token"]["token"].as_str().unwrap().len(), 32);
    assert_eq!(data["user_info"]["aid"], data["user_info"]["mid"]);
    assert_eq!(data["user_info"]["account_name"], "traveler");
    assert_eq!(data["user_info"]["country"], "US");
    assert_eq!(data["ext_user_info"]["birth"], "0");
    assert!(data.get("tokens").is_none());
}

#[tokio::test]
async fn passport_login_with_a_wrong_password_answers_3208() {
    let harness = harness("").await;
    harness.create("traveler").await;
    let answer = harness.passport_login("traveler", "not the password").await;
    assert_eq!(retcode(&answer), -3208);
}

#[tokio::test]
async fn passport_login_with_undecryptable_fields_answers_minus_10() {
    let harness = harness("").await;
    harness.create("traveler").await;
    let body = json!({ "account": "traveler", "password": "bm90IHJzYQ==" });
    let answer = harness.post(PASSPORT_LOGIN, body).await;
    assert_eq!(retcode(&answer), -10);
}

#[tokio::test]
async fn passport_login_for_a_deleted_account_answers_3203() {
    let harness = harness("").await;
    let id = harness.create("traveler").await;
    harness
        .accounts
        .delete(id, UnixMillis::now())
        .await
        .unwrap();
    let answer = harness.passport_login("traveler", PASSWORD).await;
    assert_eq!(retcode(&answer), -3203);
}

#[tokio::test]
async fn passport_login_without_a_device_header_answers_parameter_error() {
    let harness = harness("").await;
    harness.create("traveler").await;
    let body =
        json!({ "account": harness.encrypt("traveler"), "password": harness.encrypt(PASSWORD) });
    let (_, body) = harness
        .post_raw(PASSPORT_LOGIN, body.to_string().into_bytes(), false)
        .await;
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(retcode(&body), -3001);
}

#[tokio::test]
async fn verify_stoken_answers_both_token_and_tokens() {
    let harness = harness("").await;
    let id = harness.create("traveler").await;
    let login = harness.passport_login("traveler", PASSWORD).await;
    let stoken = login["data"]["token"]["token"].as_str().unwrap();
    let answer = harness
        .post(
            VERIFY_STOKEN,
            json!({ "mid": id.0.to_string(), "stoken": stoken }),
        )
        .await;
    assert_eq!(retcode(&answer), 0, "{answer}");
    assert_eq!(answer["data"]["token"]["token"], stoken);
    assert_eq!(answer["data"]["tokens"][0]["token"], stoken);
    assert_eq!(answer["data"]["user_info"]["aid"], id.0.to_string());
}

#[tokio::test]
async fn verify_stoken_with_an_unknown_token_answers_relogin_required() {
    let harness = harness("").await;
    let id = harness.create("traveler").await;
    let body = json!({ "mid": id.0.to_string(), "stoken": "A".repeat(32) });
    assert_eq!(retcode(&harness.post(VERIFY_STOKEN, body).await), -101);
}

#[tokio::test]
async fn verify_stoken_with_an_expired_token_answers_relogin_required() {
    let harness = harness("").await;
    let id = harness.create("traveler").await;
    let secret = TokenSecret::generate();
    let past = UnixMillis(UnixMillis::now().0 - 1000);
    let token = TokenRow {
        token_key: secret.hash().as_str().to_owned(),
        account_id: id,
        kind: TokenKind::Session,
        created_at: UnixMillis(past.0 - 1000),
        expires_at: past,
        detail: None,
    };
    harness.store.insert_token(&token).await.unwrap();
    let body = json!({ "mid": id.0.to_string(), "stoken": secret.expose() });
    assert_eq!(retcode(&harness.post(VERIFY_STOKEN, body).await), -101);
}

#[tokio::test]
async fn verify_stoken_with_a_mid_that_is_not_an_account_id_resolves_by_the_token() {
    let harness = harness("").await;
    let id = harness.create("traveler").await;
    let login = harness.passport_login("traveler", PASSWORD).await;
    let stoken = login["data"]["token"]["token"].as_str().unwrap();
    let body = json!({ "mid": "18w9wecbdl_hy", "stoken": stoken });
    let answer = harness.post(VERIFY_STOKEN, body).await;
    assert_eq!(retcode(&answer), 0, "{answer}");
    assert_eq!(answer["data"]["user_info"]["aid"], id.0.to_string());
}

#[tokio::test]
async fn shield_login_sends_both_id_and_uid() {
    let harness = harness("").await;
    let id = harness.create("traveler").await;
    let answer = harness.shield_login("traveler", PASSWORD).await;
    assert_eq!(retcode(&answer), 0, "{answer}");
    let account = &answer["data"]["account"];
    assert_eq!(account["uid"], id.0.to_string());
    assert_eq!(account["id"], id.0.to_string());
    assert_eq!(account["name"], "traveler");
    assert_eq!(account["email"], "t******************m");
    assert_eq!(account["token"].as_str().unwrap().len(), 32);
    assert_eq!(answer["data"]["realname_operation"], "None");
}

#[tokio::test]
async fn cn_android_shield_login_skips_the_password_only_when_enabled() {
    let body = json!({ "account": "traveler", "password": "not encrypted", "is_crypto": false });
    let request = |body: Value| {
        Request::post("/hk4e_cn/mdk/shield/api/login")
            .header("content-type", "application/json")
            .header("user-agent", "okhttp/4.9.3")
            .header("x-rpc-device_id", DEVICE)
            .body(Body::from(body.to_string()))
            .unwrap()
    };

    let on = harness("cn_android_passwordless = true").await;
    on.create("traveler").await;
    let (status, bytes) = on.send(request(body.clone())).await;
    assert_eq!(status, StatusCode::OK);
    let answer: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(retcode(&answer), 0, "{answer}");
    let (status, _) = on.get("/hk4e_cn/mdk/shield/api/loadConfig").await;
    assert_eq!(status, StatusCode::OK);

    let off = harness("").await;
    off.create("traveler").await;
    let (_, bytes) = off.send(request(body)).await;
    let answer: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(retcode(&answer), -111, "{answer}");
    let encrypted = json!({
        "account": "traveler",
        "password": off.encrypt(PASSWORD),
        "is_crypto": true
    });
    let (_, bytes) = off.send(request(encrypted)).await;
    let answer: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(retcode(&answer), 0, "{answer}");
}

#[tokio::test]
async fn a_login_stores_the_resolved_country() {
    let harness = harness("country = \"DE\"").await;
    let id = harness.create("traveler").await;
    let answer = harness.shield_login("traveler", PASSWORD).await;
    assert_eq!(retcode(&answer), 0, "{answer}");
    let row = harness.store.account_by_id(id).await.unwrap().unwrap();
    assert_eq!(row.country, "DE");
}

#[tokio::test]
async fn shield_login_without_a_device_header_answers_network_at_risk() {
    let harness = harness("").await;
    harness.create("traveler").await;
    let body =
        json!({ "account": "traveler", "password": harness.encrypt(PASSWORD), "is_crypto": true });
    let (_, body) = harness
        .post_raw(SHIELD_LOGIN, body.to_string().into_bytes(), false)
        .await;
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(retcode(&body), -115);
}

#[tokio::test]
async fn shield_verify_accepts_a_live_session_token() {
    let harness = harness("").await;
    let id = harness.create("traveler").await;
    let login = harness.shield_login("traveler", PASSWORD).await;
    let token = login["data"]["account"]["token"].as_str().unwrap();
    let body = json!({ "uid": id.0.to_string(), "token": token });
    let answer = harness.post(SHIELD_VERIFY, body).await;
    assert_eq!(retcode(&answer), 0, "{answer}");
    assert_eq!(answer["data"]["account"]["token"], token);
    let stale = json!({ "uid": id.0.to_string(), "token": "B".repeat(32) });
    assert_eq!(retcode(&harness.post(SHIELD_VERIFY, stale).await), -3201);
}

#[tokio::test]
async fn a_throttled_login_answers_with_the_retry_message() {
    let harness = harness("login_failures_per_account = 2").await;
    harness.create("traveler").await;
    for _ in 0..2 {
        let answer = harness.shield_login("traveler", "not the password").await;
        assert_eq!(retcode(&answer), -216);
    }
    let answer = harness.shield_login("traveler", PASSWORD).await;
    assert_eq!(retcode(&answer), -111);
    assert_eq!(
        answer["message"],
        "Too many failed logins. Try again in 15 minutes."
    );
    let answer = harness.passport_login("traveler", PASSWORD).await;
    assert_eq!(retcode(&answer), -1);
}

const VERIFYING: &str = "[sdk.frontend]\nfrontend_url = \"https://account.example.com\"\n\
                         require_email_verification = true";
const VERIFY_TEXT: &str = "Verify your email address before you log in.";

#[tokio::test]
async fn logins_of_an_unverified_email_answer_the_verify_text() {
    let harness = harness(VERIFYING).await;
    let id = harness.create("traveler").await;
    let answer = harness.shield_login("traveler", PASSWORD).await;
    assert_eq!(retcode(&answer), -111, "{answer}");
    assert_eq!(answer["message"], VERIFY_TEXT);
    let answer = harness.passport_login("traveler", PASSWORD).await;
    assert_eq!(retcode(&answer), -1, "{answer}");
    assert_eq!(answer["message"], VERIFY_TEXT);

    let email = Some("traveler@example.com");
    let now = UnixMillis::now();
    harness
        .store
        .set_account_email(id, email, Some(now), now)
        .await
        .unwrap();
    let login = harness.shield_login("traveler", PASSWORD).await;
    assert_eq!(retcode(&login), 0, "{login}");
    let token = login["data"]["account"]["token"].as_str().unwrap();

    harness
        .store
        .set_account_email(id, email, None, now)
        .await
        .unwrap();
    let answer = harness.granter_login(&id.0.to_string(), token).await;
    assert_eq!(retcode(&answer), -111, "{answer}");
    assert_eq!(answer["message"], VERIFY_TEXT);
}

#[tokio::test]
async fn a_frontend_url_shows_the_register_button_while_registration_is_closed() {
    let (_, body) = harness("").await.get(LOAD_CONFIG).await;
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["data"]["disable_regist"], true);

    let frontend = "[sdk.frontend]\nfrontend_url = \"https://account.example.com\"";
    let (_, body) = harness(frontend).await.get(LOAD_CONFIG).await;
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["data"]["disable_regist"], false);
}

#[tokio::test]
async fn password_logins_for_a_banned_account_succeed() {
    let harness = harness("").await;
    let id = harness.create("traveler").await;
    let now = UnixMillis::now();
    harness
        .accounts
        .ban(id, BanUntil::Permanent, "cheating", now)
        .await
        .unwrap();
    let answer = harness.shield_login("traveler", PASSWORD).await;
    assert_eq!(retcode(&answer), 0, "{answer}");
    let answer = harness.passport_login("traveler", PASSWORD).await;
    assert_eq!(retcode(&answer), 0, "{answer}");
}

#[tokio::test]
async fn granter_login_returns_a_combo_token_for_a_matching_session() {
    let harness = harness("").await;
    let id = harness.create("traveler").await;
    let login = harness.shield_login("traveler", PASSWORD).await;
    let token = login["data"]["account"]["token"].as_str().unwrap();
    let answer = harness.granter_login(&id.0.to_string(), token).await;
    assert_eq!(retcode(&answer), 0, "{answer}");
    let data = &answer["data"];
    assert_eq!(data["open_id"], id.0.to_string());
    assert_eq!(data["combo_id"], "0");
    assert_eq!(data["account_type"], 1);
    assert_eq!(data["heartbeat"], false);
    assert!(data["fatigue_remind"].is_null());
    assert_eq!(data["combo_token"].as_str().unwrap().len(), 32);
    let inner: Value = serde_json::from_str(data["data"].as_str().unwrap()).unwrap();
    assert_eq!(
        inner,
        json!({ "guest": false, "country_code": "US", "is_new_register": false })
    );
}

#[tokio::test]
async fn granter_login_with_a_session_of_another_account_answers_3201() {
    let harness = harness("").await;
    harness.create("traveler").await;
    let other = harness.create("paimon").await;
    let login = harness.shield_login("traveler", PASSWORD).await;
    let token = login["data"]["account"]["token"].as_str().unwrap();
    let answer = harness.granter_login(&other.0.to_string(), token).await;
    assert_eq!(retcode(&answer), -3201);
}

#[tokio::test]
async fn granter_login_with_data_that_is_not_json_answers_parameter_error() {
    let harness = harness("").await;
    let body = json!({ "app_id": 4, "channel_id": 1, "data": "{nope", "device": DEVICE });
    assert_eq!(retcode(&harness.post(GRANTER_LOGIN, body).await), -103);
    let answer = harness.granter_login("not a number", "x").await;
    assert_eq!(retcode(&answer), -103);
}

#[tokio::test]
async fn granter_login_for_a_guest_answers_fail() {
    let harness = harness("").await;
    let data = json!({ "uid": "1", "token": "", "guest": true }).to_string();
    let body = json!({ "app_id": 4, "channel_id": 1, "data": data, "device": DEVICE });
    assert_eq!(retcode(&harness.post(GRANTER_LOGIN, body).await), -1);
}

#[tokio::test]
async fn granter_login_for_a_banned_account_returns_a_combo_token() {
    let harness = harness("").await;
    let id = harness.create("traveler").await;
    let login = harness.shield_login("traveler", PASSWORD).await;
    let token = login["data"]["account"]["token"]
        .as_str()
        .unwrap()
        .to_owned();
    harness
        .accounts
        .ban(id, BanUntil::Permanent, "botting", UnixMillis::now())
        .await
        .unwrap();
    let answer = harness.granter_login(&id.0.to_string(), &token).await;
    assert_eq!(retcode(&answer), 0, "{answer}");
    assert_eq!(answer["data"]["combo_token"].as_str().unwrap().len(), 32);
}

#[tokio::test]
async fn the_patch_config_route_answers_404_without_a_server_key() {
    let harness = harness("").await;
    let (status, _) = harness.get("/starlight/patchConfig").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_server_json_route_answers_404_without_a_server_key() {
    let harness = harness("").await;
    let (status, _) = harness.get("/server.json").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn server_json_names_the_requested_origin_and_the_dispatch_public_url() {
    let committed = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/keys");
    let server_json = async |harness: Harness| {
        let request = Request::get("/server.json").header(header::HOST, "sdk.test:21000");
        let (status, body) = harness.send(request.body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        serde_json::from_slice::<Value>(&body).unwrap()
    };

    let public = "[dispatch]\npublic_url = \"https://dispatch.test/\"\n";
    let body = server_json(harness_in("", "", public, &committed).await).await;
    assert_eq!(body["sdkServer"], "http://sdk.test:21000");
    assert_eq!(body["dispatchServer"], "https://dispatch.test");
    assert!(
        body["sdkKey"]
            .as_str()
            .unwrap()
            .starts_with("<RSAKeyValue>")
    );
    let dispatch_key = body["dispatchKey"].as_str().unwrap();
    assert!(dispatch_key.starts_with("-----BEGIN PUBLIC KEY-----"));

    let body = server_json(harness_in("", "", "", &committed).await).await;
    assert_eq!(body["dispatchServer"], "http://sdk.test:21000");
}

fn committed_keys() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/keys")
}

/// The status, `Cache-Control` and `sdkServer` of `/server.json` with `headers`.
async fn server_json_with(
    harness: &Harness,
    headers: &[(&str, &str)],
) -> (StatusCode, String, Value) {
    let mut request = Request::get("/server.json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = harness
        .router
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let cache = response
        .headers()
        .get(header::CACHE_CONTROL)
        .map(|value| value.to_str().unwrap().to_owned())
        .unwrap_or_default();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let sdk_server = serde_json::from_slice::<Value>(&body)
        .map(|body| body["sdkServer"].clone())
        .unwrap_or(Value::Null);

    (status, cache, sdk_server)
}

#[tokio::test]
async fn server_json_names_the_sdk_public_url_over_the_request_and_is_never_cached() {
    let public = "public_url = \"https://play.example.org/\"";
    let harness = harness_in(public, "", "", &committed_keys()).await;
    let answer = server_json_with(&harness, &[("host", "10.0.0.5:8080")]).await;
    assert_eq!(
        answer,
        (
            StatusCode::OK,
            "no-store".into(),
            json!("https://play.example.org")
        )
    );
}

#[tokio::test]
async fn server_json_takes_the_forwarded_origin_only_from_a_trusted_proxy() {
    let forwarded = [
        ("host", "sdk:8080"),
        ("x-forwarded-proto", "https"),
        ("x-forwarded-host", "play.example.org"),
    ];
    let trusted = "trusted_proxies = [\"127.0.0.1\"]";
    let harness = harness_in("", trusted, "", &committed_keys()).await;
    let (_, _, sdk_server) = server_json_with(&harness, &forwarded).await;
    assert_eq!(sdk_server, json!("https://play.example.org"));

    let harness = harness_in("", "", "", &committed_keys()).await;
    let (_, _, sdk_server) = server_json_with(&harness, &forwarded).await;
    assert_eq!(sdk_server, json!("http://sdk:8080"));
}

#[tokio::test]
async fn server_json_refuses_a_host_the_patch_could_not_take_as_an_origin() {
    let harness = harness_in("", "", "", &committed_keys()).await;
    let (status, _, _) = server_json_with(&harness, &[("host", "a:b:c")]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn server_time_and_mi18n_versions_answer() {
    let harness = harness("").await;
    let (status, body) = harness.get("/_ts").await;
    assert_eq!(status, StatusCode::OK);
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert!(body["milliTs"].as_str().unwrap().parse::<u64>().is_ok());
    let (status, body) = harness
        .get("/admin/mi18n/plat_oversea/m2020030410/m2020030410-version.json")
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({ "version": 1 })
    );
    let (status, _) = harness
        .get("/admin/mi18n/plat_oversea/m2020030410/m2020030410-en-us.json")
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_empty_board_answers_without_entries() {
    let harness = harness("").await;
    let (status, body) = harness
        .get("/common/hk4e_global/announcement/api/getAnnList?lang=en-us")
        .await;
    assert_eq!(status, StatusCode::OK);
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["data"]["total"], 0);
    let (status, _) = harness
        .get("/common/hk4e_global/announcement/api/getAnnContent")
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = harness.get("/announcement/assets/a.png").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_board_page_is_html_that_calls_the_board_apis() {
    let harness = harness("").await;
    let request = Request::get("/hk4e/announcement/index.html?lang=en&game_biz=hk4e_global")
        .body(Body::empty())
        .unwrap();
    let response = harness.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/html; charset=utf-8"
    );

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let page = String::from_utf8(body.to_vec()).unwrap();
    assert!(page.contains("/common/hk4e_global/announcement/api/"));
    assert!(page.contains("getAnnList"));
    assert!(page.contains("getAnnContent"));
    assert!(page.contains("location.search"));
}

const FRONTEND: &str = "[sdk.frontend]\nfrontend_url = \"https://account.example.com\"";
const ENCODED_QUERY: &str = "route=google&client_id=1&scope=email%20profile%20openid\
                             &callback=http%3A%2F%2F127.0.0.1%3A52417%2Fcallback%2F\
                             &callback_method=fetch&lang=en-us";
const PLAIN_QUERY: &str = "route=discord&client_id=1&callback=http://127.0.0.1:52417/callback/\
                           &callback_method=fetch&lang=en-us";

#[tokio::test]
async fn the_oauth_page_sends_the_clients_query_on_to_the_website() {
    let harness = harness(FRONTEND).await;
    for prefix in ["", "/hk4e_global"] {
        for query in [ENCODED_QUERY, PLAIN_QUERY] {
            let uri = format!("{prefix}{OAUTH_PAGE}?{query}");
            let request = Request::get(&uri).body(Body::empty()).unwrap();
            let response = harness.router.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::FOUND, "{uri}");
            let location = &response.headers()[header::LOCATION];
            let expected = format!("https://account.example.com/game-login?{query}");
            assert_eq!(location, expected.as_str());
        }
    }
}

#[tokio::test]
async fn the_oauth_page_refuses_a_callback_off_the_clients_listener() {
    let harness = harness(FRONTEND).await;
    for query in [
        "route=google",
        "callback=https%3A%2F%2Fevil.example.com%2Fcallback%2F",
        "callback=http://127.0.0.1:52417/callback/&callback=https://evil.example.com/",
    ] {
        let (status, _) = harness.get(&format!("{OAUTH_PAGE}?{query}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
    }
}

#[tokio::test]
async fn without_a_frontend_the_oauth_page_says_the_sign_in_is_not_offered() {
    let harness = harness("").await;
    let (status, page) = harness.get(&format!("{OAUTH_PAGE}?{PLAIN_QUERY}")).await;
    assert_eq!(status, StatusCode::OK);
    let page = String::from_utf8(page).unwrap();
    assert!(page.contains("does not offer sign-in with other accounts"));
}

#[tokio::test]
async fn a_third_party_login_with_a_ticket_answers_like_a_password_login() {
    let harness = harness("").await;
    let id = harness.create("traveler").await;
    let by_password = harness.passport_login("traveler", PASSWORD).await;

    let answer = harness.third_party_login(&harness.ticket(id).await).await;
    assert_eq!(retcode(&answer), 0, "{answer}");
    let (data, expected) = (&answer["data"], &by_password["data"]);
    assert_eq!(keys(data), keys(expected));
    assert_eq!(keys(&data["user_info"]), keys(&expected["user_info"]));
    assert_eq!(data["user_info"]["aid"], id.0.to_string());

    let stoken = data["token"]["token"].as_str().unwrap();
    let body = json!({ "mid": id.0.to_string(), "stoken": stoken });
    assert_eq!(retcode(&harness.post(VERIFY_STOKEN, body).await), 0);
}

#[tokio::test]
async fn a_reused_ticket_answers_the_expired_sign_in_text() {
    let harness = harness("").await;
    let id = harness.create("traveler").await;
    let ticket = harness.ticket(id).await;
    assert_eq!(retcode(&harness.third_party_login(&ticket).await), 0);

    let answer = harness.third_party_login(&ticket).await;
    assert_eq!(retcode(&answer), -1, "{answer}");
    assert_eq!(
        answer["message"],
        "This sign-in has expired or was already used. Please try again."
    );
    assert!(answer["data"].is_null());
}

#[tokio::test]
async fn a_third_party_login_without_a_ticket_or_device_answers_parameter_error() {
    let harness = harness("").await;
    assert_eq!(retcode(&harness.third_party_login("").await), -3001);

    let id = harness.create("traveler").await;
    let body = json!({ "thirdparty_type": "gl", "token": harness.ticket(id).await });
    let (_, body) = harness
        .post_raw(THIRD_PARTY_LOGIN, body.to_string().into_bytes(), false)
        .await;
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(retcode(&body), -3001);
}

#[cfg(feature = "plugins")]
mod plugins {
    use open_shen_plugin_host::PluginHost;
    use open_shen_plugin_host::fixtures::{Fixtures, command};
    use open_shen_plugin_host::wit::events::EventKind;
    use open_shen_transport::{Identity, Scope, ServerId, ServiceKind};

    use super::*;

    const RAISED: &[EventKind] = &[EventKind::AccountRegistered];
    const NODES: &[&str] = &[
        "command.register",
        "check.sdk.account.register",
        "event.sdk.account.registered",
    ];
    const REFUSED: &str = "A server plugin refused this: this name may not register";

    struct Ruled {
        _fixtures: Fixtures,
        host: Arc<PluginHost>,
        harness: Harness,
    }

    async fn ruled(test: &str, rules: &str) -> Ruled {
        let fixtures = Fixtures::new(test).add("rules", "service_rules", "sdk", NODES, rules);
        let sdk = Identity::new(Scope::Global, ServiceKind::Sdk, ServerId::new(1).unwrap());
        let host = Arc::new(fixtures.host(&sdk.unwrap(), RAISED));
        let plugins = Some(Arc::clone(&host));
        let finish = |state: SdkState| state.with_plugins(plugins);
        let harness = harness_on("auto_create = true", "", "", &keys_dir(), finish).await;

        Ruled { _fixtures: fixtures, host, harness }
    }

    async fn no_row(harness: &Harness, name: &str) {
        let row = harness.store.account_by_username(name).await.unwrap();
        assert!(row.is_none(), "{name} was created");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_passport_auto_create_a_plugin_denies_answers_minus_1() {
        let ruled = ruled("http-passport-register-denied", "deny register bob").await;

        let answer = ruled.harness.passport_login("bob", PASSWORD).await;

        assert_eq!(retcode(&answer), -1, "{answer}");
        assert_eq!(answer["message"], REFUSED);
        no_row(&ruled.harness, "bob").await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_shield_auto_create_a_plugin_denies_answers_minus_111() {
        let ruled = ruled("http-shield-register-denied", "deny register bob").await;

        let answer = ruled.harness.shield_login("bob", PASSWORD).await;

        assert_eq!(retcode(&answer), -111, "{answer}");
        assert_eq!(answer["message"], REFUSED);
        no_row(&ruled.harness, "bob").await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_auto_created_account_is_heard_as_a_registration() {
        let ruled = ruled("http-auto-create-registered", "deny register bob").await;

        let answer = ruled.harness.passport_login("alice", PASSWORD).await;

        assert_eq!(retcode(&answer), 0, "{answer}");
        let heard = command(&ruled.host, "rules", "heard");
        assert_eq!(heard, "registered alice from 127.0.0.1");
    }
}

async fn operator(harness: &Harness, username: &str) -> AccountId {
    let id = harness.create(username).await;
    let ban = PermissionSet::parse("admin.account.ban").unwrap();
    let set = harness.accounts.set_permissions(id, ban, UnixMillis::now());
    set.await.unwrap();

    id
}

async fn operator_login(harness: &Harness, username: &str, password: &str) -> (StatusCode, Value) {
    let body = json!({ "username": username, "password": password }).to_string();
    let (status, body) = harness
        .post_raw("/operator/login", body.into_bytes(), false)
        .await;

    (status, serde_json::from_slice(&body).unwrap())
}

#[tokio::test]
async fn operator_login_answers_a_token_that_logout_ends() {
    let harness = harness("").await;
    let id = operator(&harness, "alice").await;

    let (status, reply) = operator_login(&harness, "alice", PASSWORD).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reply["account_id"].as_u64(), Some(u64::from(id.0)));
    assert!(reply["expires_at_ms"].as_u64().unwrap() > UnixMillis::now().0);
    let token = reply["token"].as_str().unwrap();
    let secret = TokenSecret::parse(token).unwrap();
    let hash = secret.hash();
    let stored = harness.store.token(TokenKind::Operator, hash.as_str());
    assert_eq!(stored.await.unwrap().unwrap().account_id, id);

    let logout = json!({ "token": token }).to_string().into_bytes();
    let (status, _) = harness.post_raw("/operator/logout", logout, false).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let stored = harness.store.token(TokenKind::Operator, hash.as_str());
    assert!(stored.await.unwrap().is_none());
}

#[tokio::test]
async fn operator_login_refuses_a_wrong_password_and_an_account_without_admin_nodes() {
    let harness = harness("").await;
    operator(&harness, "alice").await;
    harness.create("bob").await;

    let (status, reply) = operator_login(&harness, "alice", "wrong horse!").await;
    assert_eq!(
        (status, reply["code"].as_str()),
        (StatusCode::UNAUTHORIZED, Some("invalid_credentials"))
    );
    let (status, reply) = operator_login(&harness, "bob", PASSWORD).await;
    assert_eq!(
        (status, reply["code"].as_str()),
        (StatusCode::UNAUTHORIZED, Some("invalid_credentials"))
    );
}

#[tokio::test]
async fn operator_logout_of_an_unknown_token_answers_no_content() {
    let harness = harness("").await;

    for token in ["Abc123Abc123Abc123Abc123Abc123Ab", "not a token"] {
        let body = json!({ "token": token }).to_string().into_bytes();
        let (status, _) = harness.post_raw("/operator/logout", body, false).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{token}");
    }
}
