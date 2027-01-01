use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use open_shen_crypto::{CryptoError, Ec2b, KeyId, RsaKeys};
use serde::Serialize;
use tracing::debug;

use crate::version::ClientVersion;

/// The JSON body of cur region.
#[derive(Debug, Serialize)]
pub struct Sealed {
    pub content: String,
    pub sign: String,
}

/// Seals the body to the request's `key_id`.
///
/// A key id that is not loaded gets plain base64 and no signature.
pub fn seal_response(
    plain: &[u8],
    key_id: Option<&str>,
    keys: &RsaKeys,
) -> Result<Sealed, CryptoError> {
    let loaded = key_id
        .and_then(|text| text.parse().ok())
        .map(KeyId)
        .filter(|&key| keys.has_key(key));
    let Some(key) = loaded else {
        debug!("cur region for key id {key_id:?} sent unsealed");
        return Ok(Sealed {
            content: STANDARD.encode(plain),
            sign: String::new(),
        });
    };

    let sealed = keys.seal_region(key, plain)?;

    Ok(Sealed { content: sealed.content, sign: sealed.sign })
}

/// Rewrites `sdkenv` to `"0"` for CN clients, which refuse `"2"`.
///
/// Everything else stays byte for byte, key order included.
pub fn custom_config_for(json: &str, version: &ClientVersion) -> String {
    if !version.is_cn() {
        return json.to_owned();
    }
    let Some(key) = json.find("\"sdkenv\"") else {
        return json.to_owned();
    };
    let after_key = &json[key + "\"sdkenv\"".len()..];
    let Some(colon) = after_key.find(':') else {
        return json.to_owned();
    };
    let value = &after_key[colon + 1..];
    let trimmed = value.trim_start();
    let Some(quoted) = trimmed.strip_prefix('"') else {
        return json.to_owned();
    };
    let Some(end) = quoted.find('"') else {
        return json.to_owned();
    };
    let start = key + "\"sdkenv\"".len() + colon + 1 + (value.len() - trimmed.len()) + 1;
    format!("{}0{}", &json[..start], &json[start + end..])
}

/// The 7.2 `region_custom_config_encrypted`, RSA to the server key.
pub fn seal_region_config(json: &str, keys: &RsaKeys) -> Result<Vec<u8>, CryptoError> {
    keys.encrypt_to_server(json.as_bytes())
}

/// The region list's `client_custom_config_encrypted`, XORed with the list secret's pad.
pub fn xor_client_config(json: &str, ec2b: &Ec2b) -> Vec<u8> {
    let mut sealed = json.as_bytes().to_vec();
    ec2b.derive_pad().apply(&mut sealed);

    sealed
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use rsa::PrivateKey;
    use rsa::pkcs1::DecodeRsaPrivateKey;
    use rsa::pkcs8::DecodePrivateKey;
    use rsa::sha2::Sha256;

    use super::*;

    fn keys_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/keys")
    }

    fn keys() -> RsaKeys {
        RsaKeys::load(&keys_dir()).unwrap()
    }

    fn decrypt(key: &PrivateKey, ciphertext: &[u8]) -> Vec<u8> {
        let mut plain = Vec::new();
        for chunk in ciphertext.chunks(256) {
            plain.extend(key.pkcs1v15_decrypt(chunk).unwrap());
        }
        plain
    }

    #[test]
    fn a_loaded_key_id_seals_with_that_client_key() {
        let keys = keys();
        let plain = vec![7u8; 600];
        let sealed = seal_response(&plain, Some("2"), &keys).unwrap();
        let pem = fs::read_to_string(keys_dir().join("client/2.pem")).unwrap();
        let client = PrivateKey::from_pkcs1_pem(&pem).unwrap();
        assert_eq!(
            decrypt(&client, &STANDARD.decode(&sealed.content).unwrap()),
            plain
        );
        let sign = STANDARD.decode(&sealed.sign).unwrap();
        let public = keys.server_public();
        assert!(public.pkcs1v15_verify::<Sha256>(&plain, &sign).is_ok());
    }

    #[test]
    fn an_unknown_or_unparsable_key_id_gives_plain_base64_and_an_empty_sign() {
        let keys = keys();
        for key_id in [None, Some("3"), Some("two"), Some("")] {
            let sealed = seal_response(b"region", key_id, &keys).unwrap();
            assert_eq!(sealed.content, STANDARD.encode(b"region"), "{key_id:?}");
            assert!(sealed.sign.is_empty());
        }
    }

    #[test]
    fn the_region_config_decrypts_with_the_server_private_key() {
        let json = r#"{"sdkenv":"2","coverSwitch":[40,41,42]}"#;
        let sealed = seal_region_config(json, &keys()).unwrap();
        let pem = fs::read_to_string(keys_dir().join("server.pem")).unwrap();
        let server = PrivateKey::from_pkcs8_pem(&pem).unwrap();
        assert_eq!(decrypt(&server, &sealed), json.as_bytes());
    }

    #[test]
    fn client_config_xor_round_trips_with_the_pad() {
        let ec2b = Ec2b::for_region("dev");
        let json = r#"{"sdkenv":"2"}"#;
        let mut sealed = xor_client_config(json, &ec2b);
        assert_ne!(sealed, json.as_bytes());
        ec2b.derive_pad().apply(&mut sealed);
        assert_eq!(sealed, json.as_bytes());
    }

    #[test]
    fn custom_config_sets_sdkenv_for_cn_clients_and_keeps_the_rest_verbatim() {
        let cn = ClientVersion::parse("CNRELAndroid7.3.0").unwrap();
        let global = ClientVersion::parse("OSRELWin7.3.0").unwrap();
        let json = r#"{"sdkenv": "2", "regionConfig":"pm","coverSwitch":[40,41,42]}"#;
        assert_eq!(
            custom_config_for(json, &cn),
            r#"{"sdkenv": "0", "regionConfig":"pm","coverSwitch":[40,41,42]}"#
        );
        assert_eq!(custom_config_for(json, &global), json);
        assert_eq!(custom_config_for("{}", &cn), "{}");
    }
}
