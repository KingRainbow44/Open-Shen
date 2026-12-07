use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rsa::PublicKey;
use rsa::pkcs8::{EncodePublicKey, LineEnding};
use rsa::traits::PublicKeyParts;
use serde::Serialize;

use crate::http::SdkState;

/// The field names the patched client reads from `/starlight/patchConfig`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PatchConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    sdk_key: Option<String>,
    check_sign_key: String,
    use_sdk_rsa: bool,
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
    fn patch_config_omits_the_password_key_when_none_is_loaded() {
        let body = patch_config_body(&server_key(), None);
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert!(body.get("sdkKey").is_none());
        assert_eq!(body["useSdkRsa"], false);
    }
}
