use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use zeroize::Zeroizing;

pub const SITEVERIFY_URL: &str = "https://challenges.cloudflare.com/turnstile/v0/siteverify";

/// Cloudflare's maximum token length, a longer one is refused without a call.
const MAX_TOKEN_LEN: usize = 2048;
const VERIFY_TIMEOUT: Duration = Duration::from_secs(5);

/// Cloudflare Turnstile siteverify.
///
/// Fails closed, and tokens are single use so nothing retries.
#[derive(Clone)]
pub struct Turnstile {
    client: reqwest::Client,
    url: Arc<str>,
    site_key: Arc<str>,
    secret: Arc<Zeroizing<String>>,
}

#[derive(Debug, thiserror::Error)]
pub enum TurnstileError {
    #[error("no captcha token, or one over 2048 bytes")]
    Missing,
    /// Cloudflare's `error-codes`.
    #[error("rejected: {0:?}")]
    Rejected(Vec<String>),
    #[error("siteverify unreachable: {0}")]
    Unreachable(String),
}

#[derive(Deserialize)]
struct Siteverify {
    success: bool,
    #[serde(rename = "error-codes", default)]
    error_codes: Vec<String>,
}

impl Turnstile {
    /// `url` is `SITEVERIFY_URL` outside tests.
    pub fn new(
        client: reqwest::Client,
        url: &str,
        site_key: &str,
        secret: Zeroizing<String>,
    ) -> Self {
        Self {
            client,
            url: url.into(),
            site_key: site_key.into(),
            secret: Arc::new(secret),
        }
    }

    pub fn site_key(&self) -> &str {
        &self.site_key
    }

    /// POSTs `secret`, `response` and `remoteip` as a form, 5 s timeout.
    pub async fn verify(&self, token: &str, client_ip: IpAddr) -> Result<(), TurnstileError> {
        if token.is_empty() || token.len() > MAX_TOKEN_LEN {
            return Err(TurnstileError::Missing);
        }

        let remote_ip = client_ip.to_string();
        let form = [
            ("secret", self.secret.as_str()),
            ("response", token),
            ("remoteip", &remote_ip),
        ];

        let unreachable = |error: reqwest::Error| TurnstileError::Unreachable(error.to_string());
        let reply = self
            .client
            .post(&*self.url)
            .form(&form)
            .timeout(VERIFY_TIMEOUT)
            .send()
            .await
            .map_err(unreachable)?;

        if !reply.status().is_success() {
            return Err(TurnstileError::Unreachable(format!(
                "HTTP {}",
                reply.status()
            )));
        }

        read_siteverify(&reply.bytes().await.map_err(unreachable)?)
    }
}

/// The JSON reply's `success` and `error-codes`.
///
/// Pure, so tested without the network.
pub(crate) fn read_siteverify(body: &[u8]) -> Result<(), TurnstileError> {
    let reply: Siteverify = serde_json::from_slice(body)
        .map_err(|error| TurnstileError::Unreachable(format!("reply does not parse: {error}")))?;
    if reply.success {
        Ok(())
    } else {
        Err(TurnstileError::Rejected(reply.error_codes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_success_reply_passes() {
        let body = br#"{"success":true,"error-codes":[],"hostname":"localhost"}"#;
        assert!(read_siteverify(body).is_ok());
        assert!(read_siteverify(br#"{"success":true}"#).is_ok());
    }

    #[test]
    fn a_failure_reply_carries_the_error_codes() {
        let body =
            br#"{"success":false,"error-codes":["invalid-input-response","timeout-or-duplicate"]}"#;
        match read_siteverify(body) {
            Err(TurnstileError::Rejected(codes)) => {
                assert_eq!(codes, ["invalid-input-response", "timeout-or-duplicate"]);
            }
            other => panic!("expected a rejection, got {other:?}"),
        }
    }

    #[test]
    fn a_reply_that_is_not_json_is_unreachable() {
        for body in [&b"<html>502</html>"[..], b"", br#"{"error-codes":[]}"#] {
            let result = read_siteverify(body);
            assert!(
                matches!(result, Err(TurnstileError::Unreachable(_))),
                "{body:?}"
            );
        }
    }

    #[tokio::test]
    async fn an_empty_or_oversized_token_is_missing() {
        let secret = Zeroizing::new("secret".to_owned());
        let turnstile = Turnstile::new(reqwest::Client::new(), "http://127.0.0.1:9", "key", secret);
        let ip: IpAddr = "203.0.113.9".parse().unwrap();
        for token in [String::new(), "a".repeat(MAX_TOKEN_LEN + 1)] {
            let result = turnstile.verify(&token, ip).await;
            assert!(
                matches!(result, Err(TurnstileError::Missing)),
                "{}",
                token.len()
            );
        }
    }
}
