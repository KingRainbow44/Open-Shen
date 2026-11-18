use axum::Json;
use axum::body::Bytes;
use open_shen_types::UnixMillis;
use rand::RngExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::http::envelope::Api;

const FINGERPRINT_LEN: usize = 13;
/// Longer sent values are replaced, not echoed.
const MAX_FINGERPRINT_LEN: usize = 64;

#[derive(Default, Deserialize)]
struct FingerprintReq {
    #[serde(default)]
    device_fp: String,
}

#[derive(Serialize)]
pub(crate) struct Fingerprint {
    code: u32,
    msg: &'static str,
    device_fp: String,
}

/// `POST /device-fp/api/getFp`: echoes the sent fingerprint, or makes 13 lowercase hex.
pub(crate) async fn get_fp(body: Bytes) -> Api<Fingerprint> {
    let sent = serde_json::from_slice::<FingerprintReq>(&body).unwrap_or_default();
    let echoed = (1..=MAX_FINGERPRINT_LEN).contains(&sent.device_fp.len())
        && sent
            .device_fp
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric());
    let device_fp = if echoed {
        sent.device_fp
    } else {
        random_fingerprint()
    };
    Api::ok(Fingerprint {
        code: 200,
        msg: "ok",
        device_fp,
    })
}

/// `GET /_ts`, the server clock in unix ms as text.
pub(crate) async fn server_time() -> Json<Value> {
    Json(json!({
        "code": 0,
        "message": "app running",
        "milliTs": UnixMillis::now().0.to_string(),
    }))
}

fn random_fingerprint() -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut rng = rand::rng();
    (0..FINGERPRINT_LEN)
        .map(|_| char::from(HEX[rng.random_range(0..HEX.len())]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn get_fp_echoes_a_sent_fingerprint() {
        let answer = get_fp(Bytes::from_static(br#"{"device_fp":"38d7f2b1a0c4e"}"#)).await;
        assert_eq!(answer.data.unwrap().device_fp, "38d7f2b1a0c4e");
    }

    #[tokio::test]
    async fn get_fp_makes_13_hex_when_none_is_sent() {
        for body in [&b"{}"[..], br#"{"device_fp":""}"#, b"not json"] {
            let answer = get_fp(Bytes::copy_from_slice(body)).await;
            let fp = answer.data.unwrap().device_fp;
            assert_eq!(fp.len(), FINGERPRINT_LEN);
            assert!(
                fp.bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')),
                "{fp}"
            );
        }
    }
}
