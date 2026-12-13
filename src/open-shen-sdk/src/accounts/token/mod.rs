pub(crate) mod authkey;
pub(crate) mod one_time;

use std::fmt::Write;
use std::time::Duration;

use open_shen_types::UnixMillis;
use rand::RngExt;
use rand::distr::Alphanumeric;
use rand::rand_core::UnwrapErr;
use rand::rngs::SysRng;
use sha2::{Digest, Sha256};

const SECRET_LEN: usize = 32;

/// 32 characters of `[A-Za-z0-9]` from the OS RNG, the secret the client holds.
#[derive(Clone, PartialEq, Eq)]
pub struct TokenSecret(String);

/// Lowercase hex SHA-256 of the secret.
///
/// The only form stored (`account_token.token_key`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenHash(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokenTtl {
    pub session: Duration,
    pub combo: Duration,
    pub authkey: Duration,
    pub web_session: Duration,
    pub password_reset: Duration,
    pub email_verify: Duration,
    pub email_change: Duration,
    pub operator: Duration,
}

#[derive(Clone)]
pub struct IssuedToken {
    pub secret: TokenSecret,
    pub expires_at: UnixMillis,
}

impl TokenSecret {
    pub fn generate() -> Self {
        let secret = UnwrapErr(SysRng)
            .sample_iter(Alphanumeric)
            .take(SECRET_LEN)
            .map(char::from)
            .collect();
        Self(secret)
    }

    /// Rejects anything but 32 alphanumerics, so junk never reaches the database.
    pub fn parse(raw: &str) -> Option<Self> {
        let shaped =
            raw.len() == SECRET_LEN && raw.bytes().all(|byte| byte.is_ascii_alphanumeric());
        shaped.then(|| Self(raw.to_owned()))
    }

    pub fn hash(&self) -> TokenHash {
        TokenHash(sha256_hex(&self.0))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl TokenHash {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

pub(crate) fn sha256_hex(text: &str) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(text.as_bytes()) {
        write!(hex, "{byte:02x}").expect("writing to a String cannot fail");
    }

    hex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_tokens_are_32_alphanumerics() {
        let first = TokenSecret::generate();
        assert_eq!(first.expose().len(), 32);
        assert!(
            first
                .expose()
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric())
        );
        assert!(first != TokenSecret::generate());
    }

    #[test]
    fn token_parse_rejects_anything_but_32_alphanumerics() {
        let good = "Abc123Abc123Abc123Abc123Abc123Ab";
        assert_eq!(TokenSecret::parse(good).unwrap().expose(), good);
        for bad in [
            "",
            &good[..31],
            &format!("{good}x"),
            "Abc123Abc123Abc123Abc123Abc123A-",
        ] {
            assert!(TokenSecret::parse(bad).is_none(), "{bad}");
        }
        assert!(TokenSecret::parse("Abc123Abc123Abc123Abc123Abc123Aé").is_none());
    }

    #[test]
    fn the_stored_hash_is_the_lowercase_hex_sha256_of_the_secret() {
        let secret = TokenSecret::parse("Abc123Abc123Abc123Abc123Abc123Ab").unwrap();
        assert_eq!(
            secret.hash().as_str(),
            "fdb1faa60404ee166c5bfb309f1b00582b8481b6dd9142072913b487ff53532e"
        );
    }
}
