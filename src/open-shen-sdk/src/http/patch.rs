use std::net::{Ipv6Addr, SocketAddr};

use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rsa::PublicKey;
use rsa::pkcs8::{EncodePublicKey, LineEnding};
use rsa::traits::PublicKeyParts;
use serde::Serialize;

use crate::config::Socials;
use crate::http::{SdkState, announce};

/// The field names the patched client reads from `/starlight/patchConfig`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PatchConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    sdk_key: Option<String>,
    check_sign_key: String,
    use_sdk_rsa: bool,
}

/// The `/server.json` fields a client launched with `--server` reads.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerJson<'a> {
    sdk_server: &'a str,
    dispatch_server: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    sdk_key: Option<&'a str>,
    dispatch_key: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    socials: Option<&'a Socials>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    external_account_pages: bool,
}

/// The keys `/server.json` carries, encoded once at startup.
pub struct ServerKeys {
    dispatch_key: String,
    sdk_key: Option<String>,
}

/// `<RSAKeyValue><Exponent>..</Exponent><Modulus>..</Modulus></RSAKeyValue>`, as the client embeds.
pub fn rsa_key_xml(key: &PublicKey) -> String {
    let exponent = STANDARD.encode(key.e_bytes());
    let modulus = STANDARD.encode(key.n_bytes());

    format!(
        "<RSAKeyValue><Exponent>{exponent}</Exponent><Modulus>{modulus}</Modulus></RSAKeyValue>"
    )
}

/// `password` is `None` under `rsa_or_plain` without a key.
///
/// The patch then keeps the client's own.
pub fn patch_config_body(server: &PublicKey, password: Option<&PublicKey>) -> String {
    let check_sign_key = server
        .to_public_key_pem(LineEnding::LF)
        .expect("an RSA public key always encodes as SPKI");
    let config = PatchConfig {
        sdk_key: password.map(rsa_key_xml),
        check_sign_key,
        use_sdk_rsa: password.is_some(),
    };

    serde_json::to_string(&config).expect("the patch config serialises")
}

impl ServerKeys {
    /// `password` is `None` under `rsa_or_plain` without a key, and the client keeps its own.
    pub fn new(server: &PublicKey, password: Option<&PublicKey>) -> Self {
        let dispatch_key = server
            .to_public_key_pem(LineEnding::LF)
            .expect("an RSA public key always encodes as SPKI");

        Self { dispatch_key, sdk_key: password.map(rsa_key_xml) }
    }
}

pub fn server_json_body(
    sdk_server: &str,
    dispatch_server: &str,
    keys: &ServerKeys,
    socials: &Socials,
    external_account_pages: bool,
) -> String {
    let body = ServerJson {
        sdk_server,
        dispatch_server,
        sdk_key: keys.sdk_key.as_deref(),
        dispatch_key: &keys.dispatch_key,
        socials: (!socials.is_empty()).then_some(socials),
        external_account_pages,
    };

    serde_json::to_string(&body).expect("the server json serialises")
}

/// `scheme://host[:port]` with nothing after, as the patch's `parse_origin` takes it.
///
/// A trailing `/` is dropped and the scheme lowercased.
pub fn http_origin(text: &str) -> Option<String> {
    let (scheme, rest) = text.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let authority = rest.strip_suffix('/').unwrap_or(rest);
    let (host, port) = split_authority(authority)?;
    let host_ok = match host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
    {
        Some(v6) => v6.parse::<Ipv6Addr>().is_ok(),
        None => host.split('.').all(is_label),
    };
    let port_ok = port.is_none_or(|port| port.parse::<u16>().is_ok_and(|port| port != 0));

    (matches!(scheme.as_str(), "http" | "https") && host_ok && port_ok)
        .then(|| format!("{scheme}://{authority}"))
}

/// `host`, `host:port`, `[v6]` or `[v6]:port`, the brackets kept.
fn split_authority(authority: &str) -> Option<(&str, Option<&str>)> {
    if authority.starts_with('[') {
        let (host, after) = authority.split_at(authority.find(']')? + 1);
        return match after {
            "" => Some((host, None)),
            after => Some((host, Some(after.strip_prefix(':')?))),
        };
    }

    Some(match authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    })
}

fn is_label(label: &str) -> bool {
    !label.is_empty()
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// `GET /server.json`: `[sdk] public_url` else the request's origin, and `[dispatch] public_url`.
pub(crate) async fn server_json(
    State(state): State<SdkState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    let Some(keys) = &state.server_keys else {
        return StatusCode::NOT_FOUND.into_response();
    };

    let sdk_server = match &state.config.public_url {
        Some(url) => url.clone(),
        None => match http_origin(&announce::base_url(&state.config.http, peer, &headers)) {
            Some(origin) => origin,
            None => return StatusCode::BAD_REQUEST.into_response(),
        },
    };
    let dispatch_server = state.config.dispatch_url.as_deref().unwrap_or(&sdk_server);
    let (socials, external) = (&state.config.socials, state.config.external_account_pages);
    let body = server_json_body(&sdk_server, dispatch_server, keys, socials, external);
    let headers = [
        (header::CONTENT_TYPE, "application/json"),
        (header::CACHE_CONTROL, "no-store"),
    ];

    (headers, body).into_response()
}

/// `GET /starlight/patchConfig`.
///
/// A 404 sends the patch to its embedded copy of the committed keys.
pub(crate) async fn patch_config(State(state): State<SdkState>) -> Response {
    match &state.patch_config {
        Some(body) => (
            [(header::CONTENT_TYPE, "application/json")],
            body.to_string(),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use open_shen_crypto::{PasswordKey, RsaKeys};
    use rsa::pkcs8::DecodePublicKey;

    use super::*;

    /// From `openssl rsa -modulus` on `resources/keys/password.der`, hex to base64.
    const PASSWORD_XML: &str = "<RSAKeyValue><Exponent>AQAB</Exponent><Modulus>\
        hEegnKISgDas5VTuRBUlixB+bvmPvXKa3kVO22UEZjPGMUFLmIl3DhH+dsZo7qJn/GfJCUkP1FA0MJ5Bj8PX8Iat\
        LJKIJ9dMCNdnAlkXTlMg86QQAhHZN83vP4swj5ILcrGNKl3YAZ49fvzo7nheuTt0/40f0HkHdNa1dUHECBs=\
        </Modulus></RSAKeyValue>";

    /// From `openssl pkey -pubout` on `resources/keys/server.der`.
    ///
    /// A swapped committed key fails.
    const SERVER_PEM: &str = "-----BEGIN PUBLIC KEY-----
MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAxbbx2m1feHyrQ7jP+8mt
DF/pyYLrJWKWAdEv3wZrOtjOZzeLGPzsmkcgncgoRhX4dT+1itSMR9j9m0/OwsH2
UoF6U32LxCOQWQD1AMgIZjAkJeJvFTrtn8fMQ1701CkbaLTVIjRMlTw8kNXvNA/A
9UatoiDmi4TFG6mrxTKZpIcTInvPEpkK2A7Qsp1E4skFK8jmysy7uRhMaYHtPTsB
vxP0zn3lhKB3W+HTqpneewXWHjCDfL7Nbby91jbz5EKPZXWLuhXIvR1Cu4tiruor
wXJxmXaP1HQZonytECNU/UOzP6GNLdq0eFDE4b04Wjp396551G99YiFP2nqHVJ5O
MQIDAQAB
-----END PUBLIC KEY-----
";

    fn committed() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/keys")
    }

    fn password_key() -> PublicKey {
        PasswordKey::load(&committed().join("password.der"))
            .unwrap()
            .public()
    }

    fn server_key() -> PublicKey {
        RsaKeys::load(&committed()).unwrap().server_public()
    }

    #[test]
    fn rsa_key_xml_matches_the_golden_string() {
        assert_eq!(rsa_key_xml(&password_key()), PASSWORD_XML);
    }

    #[test]
    fn patch_config_carries_both_keys_and_use_sdk_rsa() {
        let body = patch_config_body(&server_key(), Some(&password_key()));
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body["sdkKey"], PASSWORD_XML);
        assert_eq!(body["useSdkRsa"], true);
        assert!(body["checkSignKey"].is_string());
    }

    #[test]
    fn check_sign_key_is_the_spki_pem_of_the_server_key() {
        let body = patch_config_body(&server_key(), None);
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        let pem = body["checkSignKey"].as_str().unwrap();
        assert!(pem.starts_with("-----BEGIN PUBLIC KEY-----\n"));
        assert!(pem.ends_with("-----END PUBLIC KEY-----\n"));
        assert!(pem.lines().all(|line| line.len() <= 64));
        assert_eq!(PublicKey::from_public_key_pem(pem).unwrap(), server_key());
    }

    #[test]
    fn check_sign_key_matches_the_committed_server_key() {
        let body = patch_config_body(&server_key(), None);
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body["checkSignKey"], SERVER_PEM);
    }

    #[test]
    fn server_json_carries_both_urls_and_both_keys() {
        let keys = ServerKeys::new(&server_key(), Some(&password_key()));
        let (sdk, dispatch) = ("http://sdk.test:21000", "https://dispatch.test");
        let body = server_json_body(sdk, dispatch, &keys, &Socials::default(), false);
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            body,
            serde_json::json!({
                "sdkServer": "http://sdk.test:21000",
                "dispatchServer": "https://dispatch.test",
                "sdkKey": PASSWORD_XML,
                "dispatchKey": SERVER_PEM,
            })
        );
    }

    #[test]
    fn server_json_asks_for_external_account_pages_only_when_set() {
        let keys = ServerKeys::new(&server_key(), None);
        let body = server_json_body("http://a", "http://a", &keys, &Socials::default(), true);
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            body,
            serde_json::json!({
                "sdkServer": "http://a",
                "dispatchServer": "http://a",
                "dispatchKey": SERVER_PEM,
                "externalAccountPages": true,
            })
        );

        let body = server_json_body("http://a", "http://a", &keys, &Socials::default(), false);
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert!(body.get("externalAccountPages").is_none());
    }

    #[test]
    fn server_json_omits_the_sdk_key_when_no_password_key_is_loaded() {
        let keys = ServerKeys::new(&server_key(), None);
        let body = server_json_body("http://a", "http://a", &keys, &Socials::default(), false);
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert!(body.get("sdkKey").is_none());
        assert_eq!(body["dispatchKey"], SERVER_PEM);
    }

    #[test]
    fn server_json_lists_only_the_set_social_links() {
        let keys = ServerKeys::new(&server_key(), None);
        let socials = Socials {
            discord: Some("https://discord.gg/x".into()),
            ..Socials::default()
        };
        let body = server_json_body("http://a", "http://a", &keys, &socials, false);
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            body["socials"],
            serde_json::json!({ "discord": "https://discord.gg/x" })
        );
    }

    #[test]
    fn patch_config_omits_the_password_key_when_none_is_loaded() {
        let body = patch_config_body(&server_key(), None);
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert!(body.get("sdkKey").is_none());
        assert_eq!(body["useSdkRsa"], false);
    }

    #[test]
    fn an_http_origin_is_a_scheme_and_an_authority_only() {
        let origin = |text| http_origin(text);
        assert_eq!(
            origin("https://play.example.org/").as_deref(),
            Some("https://play.example.org")
        );
        assert_eq!(
            origin("HTTP://10.0.0.2:8081").as_deref(),
            Some("http://10.0.0.2:8081")
        );
        assert_eq!(
            origin("http://[::1]:8080").as_deref(),
            Some("http://[::1]:8080")
        );
        for bad in [
            "",
            "play.example.org",
            "ftp://x.org",
            "https://",
            "https://x.org/sdk",
            "https://x.org/?a=1",
            "https://x.org#top",
            "https://user@x.org",
            "http://a:b:c",
            "http://x.org:0",
            "http://x.org:99999",
            "http://-x.org",
            "http://[x]:80",
        ] {
            assert_eq!(origin(bad), None, "{bad}");
        }
    }
}
