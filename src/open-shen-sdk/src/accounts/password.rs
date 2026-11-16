use open_shen_crypto::{CryptoError, PasswordKey};
use zeroize::Zeroizing;

use crate::config::PasswordTransport;

/// What the client sent; `Encrypted` is base64 of PKCS#1 v1.5 under the password key.
#[derive(Clone, Copy, Debug)]
pub enum ClientPassword<'a> {
    Encrypted(&'a str),
    Plain(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PasswordPolicy {
    pub min_chars: usize,
    pub max_chars: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum PasswordError {
    /// Also bad base64 and non-UTF-8 (`PasswordKey::decrypt`).
    #[error("password does not decrypt: {0}")]
    Decrypt(CryptoError),
    #[error("password is encrypted but no password key is loaded")]
    NoKey,
    #[error("plain passwords are refused (sdk.password_transport = rsa)")]
    PlainRefused,
    #[error("password has {0} characters, expected 8 to 128")]
    Length(usize),
}

impl PasswordPolicy {
    pub const DEFAULT: Self = Self {
        min_chars: 8,
        max_chars: 128,
    };

    /// Applied when a password is set, never on login, so older accounts keep working.
    pub fn check(&self, password: &str) -> Result<(), PasswordError> {
        let chars = password.chars().count();
        if !(self.min_chars..=self.max_chars).contains(&chars) {
            return Err(PasswordError::Length(chars));
        }
        Ok(())
    }
}

#[cfg_attr(not(test), expect(dead_code, reason = "`Accounts` is not built yet"))]
pub(crate) fn reveal(
    sent: ClientPassword<'_>,
    key: Option<&PasswordKey>,
    transport: PasswordTransport,
) -> Result<Zeroizing<String>, PasswordError> {
    match sent {
        ClientPassword::Plain(_) if transport == PasswordTransport::Rsa => {
            Err(PasswordError::PlainRefused)
        }
        ClientPassword::Plain(plain) => Ok(Zeroizing::new(plain.to_owned())),
        ClientPassword::Encrypted(ciphertext) => {
            let key = key.ok_or(PasswordError::NoKey)?;
            key.decrypt(ciphertext)
                .map(Zeroizing::new)
                .map_err(PasswordError::Decrypt)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    use super::*;

    fn test_key() -> PasswordKey {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/keys/password.der");
        PasswordKey::load(&path).expect("the fixture key loads")
    }

    fn encrypt(key: &PasswordKey, password: &str) -> String {
        let ciphertext = key.public().pkcs1v15_encrypt(password.as_bytes()).unwrap();
        STANDARD.encode(ciphertext)
    }

    #[test]
    fn an_encrypted_password_is_revealed_with_the_password_key_file() {
        let key = test_key();
        let sent = encrypt(&key, "hunter2 hunter2");
        let revealed = reveal(
            ClientPassword::Encrypted(&sent),
            Some(&key),
            PasswordTransport::Rsa,
        )
        .unwrap();
        assert_eq!(revealed.as_str(), "hunter2 hunter2");
    }

    #[test]
    fn a_plain_password_is_refused_under_the_rsa_transport() {
        let key = test_key();
        let result = reveal(
            ClientPassword::Plain("hunter2 hunter2"),
            Some(&key),
            PasswordTransport::Rsa,
        );
        assert!(matches!(result, Err(PasswordError::PlainRefused)));
    }

    #[test]
    fn a_plain_password_is_accepted_under_rsa_or_plain() {
        let revealed = reveal(
            ClientPassword::Plain("hunter2 hunter2"),
            None,
            PasswordTransport::RsaOrPlain,
        )
        .unwrap();
        assert_eq!(revealed.as_str(), "hunter2 hunter2");
        let key = test_key();
        let sent = encrypt(&key, "hunter2 hunter2");
        let revealed = reveal(
            ClientPassword::Encrypted(&sent),
            Some(&key),
            PasswordTransport::RsaOrPlain,
        )
        .unwrap();
        assert_eq!(revealed.as_str(), "hunter2 hunter2");
    }

    #[test]
    fn a_password_that_is_not_base64_is_rejected() {
        let key = test_key();
        let result = reveal(
            ClientPassword::Encrypted("not base64!"),
            Some(&key),
            PasswordTransport::Rsa,
        );
        assert!(matches!(
            result,
            Err(PasswordError::Decrypt(CryptoError::Base64(_)))
        ));
    }

    #[test]
    fn an_encrypted_password_without_a_key_is_refused() {
        let result = reveal(
            ClientPassword::Encrypted("aGk="),
            None,
            PasswordTransport::RsaOrPlain,
        );
        assert!(matches!(result, Err(PasswordError::NoKey)));
    }

    #[test]
    fn the_policy_rejects_passwords_shorter_than_8_or_longer_than_128_characters() {
        let policy = PasswordPolicy::DEFAULT;
        assert!(matches!(
            policy.check("1234567"),
            Err(PasswordError::Length(7))
        ));
        assert!(policy.check("12345678").is_ok());
        assert!(policy.check(&"é".repeat(128)).is_ok());
        assert!(matches!(
            policy.check(&"a".repeat(129)),
            Err(PasswordError::Length(129))
        ));
    }
}
