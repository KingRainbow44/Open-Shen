use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};

use crate::error::CryptoError;

/// PHC string, `$argon2id$v=19$m=19456,t=2,p=1$...`.
///
/// Tens of milliseconds, keep it off async.
pub fn hash_password(password: &str) -> Result<String, CryptoError> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|phc: PasswordHash| phc.to_string())
        .map_err(|error| CryptoError::PasswordHash(error.to_string()))
}

/// Ok(false) for a wrong password.
///
/// Err only for a stored hash that does not parse.
pub fn verify_password(password: &str, phc: &str) -> Result<bool, CryptoError> {
    let phc =
        PasswordHash::new(phc).map_err(|error| CryptoError::PasswordHash(error.to_string()))?;
    match Argon2::default().verify_password(password.as_bytes(), &phc) {
        Ok(()) => Ok(true),
        Err(argon2::password_hash::Error::PasswordInvalid) => Ok(false),
        Err(error) => Err(CryptoError::PasswordHash(error.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_produces_an_argon2id_phc_string_with_default_parameters() {
        let phc = hash_password("hunter2").expect("hashes");
        assert!(phc.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"), "{phc}");
    }

    #[test]
    fn verify_accepts_the_right_password() {
        let phc = hash_password("hunter2").expect("hashes");
        assert_eq!(verify_password("hunter2", &phc).ok(), Some(true));
    }

    #[test]
    fn verify_rejects_a_wrong_password() {
        let phc = hash_password("hunter2").expect("hashes");
        assert_eq!(verify_password("hunter3", &phc).ok(), Some(false));
    }

    #[test]
    fn verify_reports_a_malformed_hash_as_an_error() {
        let result = verify_password("hunter2", "argon2id$hash$salt");
        assert!(matches!(result, Err(CryptoError::PasswordHash(_))));
    }

    #[test]
    fn two_hashes_of_one_password_differ_by_salt() {
        let first = hash_password("hunter2").expect("hashes");
        let second = hash_password("hunter2").expect("hashes");
        assert_ne!(first, second);
    }
}
