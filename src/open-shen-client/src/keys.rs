//! The server and SDK public keys the hooks swap in.

use std::ffi::CString;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rsa::PublicKey;
use rsa::pkcs1::EncodeRsaPublicKey;
use rsa::pkcs8::spki::DecodePublicKey;
use rsa::sha2::{Digest, Sha256};
use serde::Deserialize;

/// A 270-byte RSA-2048 PKCS#1 key minus the `30 82` header the client writes itself.
pub const SERVER_KEY_BLOB_LEN: usize = 268;

/// Lengths, then a modulus whose top bit is set: exactly 2048 bits.
const RSA_2048_DER_HEAD: [u8; 9] = [0x30, 0x82, 0x01, 0x0a, 0x02, 0x82, 0x01, 0x01, 0x00];
const EXPONENT_65537_DER: [u8; 5] = [0x02, 0x03, 0x01, 0x00, 0x01];

static EMBEDDED_SERVER_KEY: &[u8; SERVER_KEY_BLOB_LEN] =
    include_bytes!(concat!(env!("OUT_DIR"), "/server_key.bin"));
static EMBEDDED_SDK_KEY_XML: &str = include_str!(concat!(env!("OUT_DIR"), "/sdk_key.xml"));

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerKeyBlob([u8; SERVER_KEY_BLOB_LEN]);

impl ServerKeyBlob {
    pub fn as_bytes(&self) -> &[u8; SERVER_KEY_BLOB_LEN] {
        &self.0
    }
}

/// What the hooks swap in: fetched from the server, else embedded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchKeys {
    pub server: ServerKeyBlob,
    pub sdk_xml: CString,  // .NET RSAKeyValue, Exponent first, no whitespace
    pub use_sdk_rsa: bool, // false: the client keeps its own SDK key
    pub source: KeySource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySource {
    Fetched,
    Embedded,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum KeyError {
    #[error("patch config: {0}")]
    Json(String),
    #[error("RSAKeyValue lacks {0}")]
    MissingPart(&'static str),
    #[error("{0} is not standard base64")]
    Base64(&'static str),
    #[error("checkSignKey is not an SPKI PEM public key")]
    Pem,
    #[error("server key ({0} PKCS#1 bytes) is not RSA-2048 with e = 65537")]
    ServerKeyShape(usize),
}

/// Field names are Starlight's, as 024's `/starlight/patchConfig` serves them.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PatchConfigBody {
    sdk_key: Option<String>,
    check_sign_key: String,
    use_sdk_rsa: bool,
}

pub fn embedded() -> PatchKeys {
    PatchKeys {
        server: ServerKeyBlob(*EMBEDDED_SERVER_KEY),
        sdk_xml: CString::new(EMBEDDED_SDK_KEY_XML).expect("build.rs writes no NUL byte"),
        use_sdk_rsa: true,
        source: KeySource::Embedded,
    }
}

/// The JSON body of 024's endpoint; `sdkKey` may be absent only with `useSdkRsa: false`.
pub fn parse_patch_config(body: &[u8]) -> Result<PatchKeys, KeyError> {
    let body: PatchConfigBody =
        serde_json::from_slice(body).map_err(|e| KeyError::Json(e.to_string()))?;
    let server = server_key_blob_from_pem(&body.check_sign_key)?;
    let sdk_xml = match body.sdk_key {
        Some(xml) => {
            check_sdk_key_xml(&xml)?;
            CString::new(xml).map_err(|_| KeyError::Json("sdkKey holds a NUL byte".into()))?
        }
        None if !body.use_sdk_rsa => CString::default(),
        None => {
            return Err(KeyError::Json(
                "sdkKey is required while useSdkRsa is true".into(),
            ));
        }
    };
    Ok(PatchKeys {
        server,
        sdk_xml,
        use_sdk_rsa: body.use_sdk_rsa,
        source: KeySource::Fetched,
    })
}

/// `checkSignKey`: an SPKI PEM public key, re-encoded as PKCS#1 DER minus its 2-byte header.
pub fn server_key_blob_from_pem(pem: &str) -> Result<ServerKeyBlob, KeyError> {
    let key = PublicKey::from_public_key_pem(pem).map_err(|_| KeyError::Pem)?;
    let der = key.to_pkcs1_der().map_err(|_| KeyError::Pem)?;
    let der = der.as_bytes();
    let shaped = der.starts_with(&RSA_2048_DER_HEAD) && der.ends_with(&EXPONENT_65537_DER);
    let blob = der.get(2..).and_then(|body| body.try_into().ok());
    blob.filter(|_| shaped)
        .map(ServerKeyBlob)
        .ok_or(KeyError::ServerKeyShape(der.len()))
}

/// Reads Modulus and Exponent in either order; used to check `sdkKey`'s shape.
pub fn check_sdk_key_xml(xml: &str) -> Result<(), KeyError> {
    let body = xml
        .strip_prefix("<RSAKeyValue>")
        .and_then(|rest| rest.strip_suffix("</RSAKeyValue>"))
        .ok_or(KeyError::MissingPart("RSAKeyValue"))?;
    check_base64_element(body, "Modulus")?;
    check_base64_element(body, "Exponent")
}

fn check_base64_element(body: &str, name: &'static str) -> Result<(), KeyError> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let value = body
        .split_once(&open)
        .and_then(|(_, rest)| rest.split_once(&close))
        .map(|(value, _)| value)
        .filter(|value| !value.is_empty())
        .ok_or(KeyError::MissingPart(name))?;
    STANDARD
        .decode(value)
        .map(drop)
        .map_err(|_| KeyError::Base64(name))
}

/// First 8 bytes of SHA-256 over the blob, as 16 lowercase hex digits.
pub fn fingerprint(blob: &ServerKeyBlob) -> String {
    Sha256::digest(blob.as_bytes())[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use rsa::PrivateKey;
    use rsa::pkcs1::DecodeRsaPublicKey;
    use rsa::pkcs8::DecodePrivateKey;
    use rsa::pkcs8::spki::EncodePublicKey;
    use rsa::pkcs8::spki::der::pem::LineEnding;

    use super::*;

    const SERVER_KEY_SHA256: &str =
        "c2fa85c0e70922380c10ffdc8f20b9ada0be2db3e226132587f10fd77a2ef017";
    const SDK_KEY_XML_SHA256: &str =
        "5560cdf92420b36855d50a28a487f1980746c8b1cedbf7f337fea7f0367bc052";

    fn committed_public(der: &[u8]) -> PublicKey {
        PrivateKey::from_pkcs8_der(der)
            .expect("the committed keys are PKCS#8 DER")
            .to_public_key()
    }

    fn server_public() -> PublicKey {
        committed_public(include_bytes!("../../../resources/keys/server.der"))
    }

    fn spki_pem(key: &PublicKey) -> String {
        key.to_public_key_pem(LineEnding::LF)
            .expect("an RSA key encodes as SPKI")
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    fn body(sdk_key: Option<&str>, check_sign_key: Option<&str>, use_sdk_rsa: bool) -> Vec<u8> {
        let mut json = serde_json::Map::new();
        if let Some(sdk_key) = sdk_key {
            json.insert("sdkKey".into(), sdk_key.into());
        }
        if let Some(check_sign_key) = check_sign_key {
            json.insert("checkSignKey".into(), check_sign_key.into());
        }
        json.insert("useSdkRsa".into(), use_sdk_rsa.into());
        serde_json::to_vec(&json).expect("a JSON map serializes")
    }

    #[test]
    fn the_embedded_server_blob_is_the_pkcs1_der_without_its_first_two_bytes() {
        let der = server_public()
            .to_pkcs1_der()
            .expect("an RSA key encodes as PKCS#1");
        assert_eq!(&der.as_bytes()[..2], [0x30, 0x82]);
        assert_eq!(&der.as_bytes()[2..], embedded().server.as_bytes());
    }

    #[test]
    fn embedded_keys_match_their_recorded_sha256() {
        let keys = embedded();
        assert_eq!(sha256_hex(keys.server.as_bytes()), SERVER_KEY_SHA256);
        assert_eq!(sha256_hex(keys.sdk_xml.as_bytes()), SDK_KEY_XML_SHA256);
        assert_eq!(keys.source, KeySource::Embedded);
        assert!(keys.use_sdk_rsa);
    }

    #[test]
    fn the_embedded_fingerprint_is_c2fa85c0e7092238() {
        assert_eq!(fingerprint(&embedded().server), "c2fa85c0e7092238");
    }

    #[test]
    fn a_patch_config_body_parses_into_fetched_keys() {
        let pem = spki_pem(&server_public());
        let xml = EMBEDDED_SDK_KEY_XML;
        let keys = parse_patch_config(&body(Some(xml), Some(&pem), true)).unwrap();
        assert_eq!(keys.source, KeySource::Fetched);
        assert!(keys.use_sdk_rsa);
        assert_eq!(keys.sdk_xml.to_str(), Ok(xml));
    }

    #[test]
    fn use_sdk_rsa_false_keeps_the_clients_sdk_key() {
        let pem = spki_pem(&server_public());
        let keys = parse_patch_config(&body(Some(EMBEDDED_SDK_KEY_XML), Some(&pem), false));
        assert!(!keys.unwrap().use_sdk_rsa);
    }

    #[test]
    fn a_body_without_sdk_key_parses_only_when_use_sdk_rsa_is_false() {
        let pem = spki_pem(&server_public());
        assert!(
            !parse_patch_config(&body(None, Some(&pem), false))
                .unwrap()
                .use_sdk_rsa
        );
        assert!(matches!(
            parse_patch_config(&body(None, Some(&pem), true)),
            Err(KeyError::Json(_))
        ));
    }

    #[test]
    fn a_body_missing_check_sign_key_is_an_error() {
        let result = parse_patch_config(&body(Some(EMBEDDED_SDK_KEY_XML), None, true));
        assert!(matches!(result, Err(KeyError::Json(_))));
    }

    #[test]
    fn xml_parts_are_read_in_either_order() {
        let exponent_first = "<RSAKeyValue><Exponent>AQAB</Exponent><Modulus>AAEC</Modulus>\
                              </RSAKeyValue>";
        let modulus_first = "<RSAKeyValue><Modulus>AAEC</Modulus><Exponent>AQAB</Exponent>\
                             </RSAKeyValue>";
        assert_eq!(check_sdk_key_xml(exponent_first), Ok(()));
        assert_eq!(check_sdk_key_xml(modulus_first), Ok(()));
        assert_eq!(
            check_sdk_key_xml("<RSAKeyValue><Exponent>AQAB</Exponent></RSAKeyValue>"),
            Err(KeyError::MissingPart("Modulus"))
        );
        assert_eq!(
            check_sdk_key_xml(
                "<RSAKeyValue><Exponent>A!AB</Exponent><Modulus>AAEC</Modulus></RSAKeyValue>"
            ),
            Err(KeyError::Base64("Exponent"))
        );
    }

    #[test]
    fn a_check_sign_key_that_is_not_rsa_2048_is_refused() {
        let password = committed_public(include_bytes!("../../../resources/keys/password.der"));
        let result = server_key_blob_from_pem(&spki_pem(&password));
        assert!(matches!(result, Err(KeyError::ServerKeyShape(len)) if len != 270));
        assert_eq!(server_key_blob_from_pem("not a key"), Err(KeyError::Pem));
    }

    #[test]
    fn a_check_sign_key_with_an_exponent_other_than_65537_is_refused() {
        let mut der = server_public().to_pkcs1_der().unwrap().as_bytes().to_vec();
        *der.last_mut().unwrap() = 0x03;
        let e_65539 = PublicKey::from_pkcs1_der(&der).expect("e = 65539 is a valid RSA key");
        let result = server_key_blob_from_pem(&spki_pem(&e_65539));
        assert_eq!(result, Err(KeyError::ServerKeyShape(270)));
    }

    #[test]
    fn fetched_spki_pem_converts_to_the_268_byte_blob() {
        let blob = server_key_blob_from_pem(&spki_pem(&server_public())).unwrap();
        assert_eq!(blob, embedded().server);
    }

    #[test]
    fn the_body_024_serves_for_the_committed_keys_parses_back_to_the_embedded_values() {
        let pem = spki_pem(&server_public());
        let keys = parse_patch_config(&body(Some(EMBEDDED_SDK_KEY_XML), Some(&pem), true));
        let expected = PatchKeys {
            source: KeySource::Fetched,
            ..embedded()
        };
        assert_eq!(keys, Ok(expected));
    }
}
