use std::fmt;
use std::path::Path;

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use crate::hub::HubError;

const MIN_SECRET_LEN: usize = 32;
pub(crate) const HELLO_LABEL: &[u8] = b"open-shen hub hello";
pub(crate) const HELLO_OK_LABEL: &[u8] = b"open-shen hub ok";

/// Raw bytes of `secret_file`, trailing newline trimmed; Debug prints nothing of it.
pub struct HubSecret(Box<[u8]>);

impl HubSecret {
    pub fn load(path: &Path) -> Result<Self, HubError> {
        let bytes = std::fs::read(path).map_err(|source| HubError::Secret {
            path: path.to_owned(),
            source,
        })?;
        Self::from_bytes(&bytes)
    }

    fn from_bytes(bytes: &[u8]) -> Result<Self, HubError> {
        let bytes = bytes.strip_suffix(b"\n").unwrap_or(bytes);
        let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
        if bytes.len() < MIN_SECRET_LEN {
            return Err(HubError::WeakSecret(bytes.len()));
        }
        Ok(Self(bytes.into()))
    }
}

impl fmt::Debug for HubSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HubSecret(..)")
    }
}

pub(crate) fn client_proof(
    secret: &HubSecret,
    hub_nonce: &[u8; 32],
    client_nonce: &[u8; 32],
) -> [u8; 32] {
    mac(secret, &[HELLO_LABEL, hub_nonce, client_nonce])
        .finalize()
        .into_bytes()
        .into()
}

pub(crate) fn hub_proof(
    secret: &HubSecret,
    client_nonce: &[u8; 32],
    hub_nonce: &[u8; 32],
) -> [u8; 32] {
    mac(secret, &[HELLO_OK_LABEL, client_nonce, hub_nonce])
        .finalize()
        .into_bytes()
        .into()
}

/// Constant-time; an empty or short `received` is simply wrong.
pub(crate) fn verify(secret: &HubSecret, message: &[&[u8]], received: &[u8]) -> bool {
    mac(secret, message).verify_slice(received).is_ok()
}

fn mac(secret: &HubSecret, message: &[&[u8]]) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(&secret.0).expect("HMAC takes any key length");
    for part in message {
        mac.update(part);
    }
    mac
}

#[cfg(test)]
mod tests {
    use super::*;

    const HUB_NONCE: [u8; 32] = [0x11; 32];
    const CLIENT_NONCE: [u8; 32] = [0x22; 32];

    fn secret() -> HubSecret {
        HubSecret::from_bytes(b"0123456789abcdef0123456789abcdef").unwrap()
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn proofs_match_the_golden_hmac_sha256_values() {
        let client = client_proof(&secret(), &HUB_NONCE, &CLIENT_NONCE);
        let hub = hub_proof(&secret(), &CLIENT_NONCE, &HUB_NONCE);

        // Computed independently with Python's `hmac` module.
        assert_eq!(
            hex(&client),
            "023fac9bf56ff5cee5ae0dda9a9a2414b71ba32bb11e3c3fd83ec059ac65d9ee"
        );
        assert_eq!(
            hex(&hub),
            "b0041f075950941ff738ea3eb5e7d714c1d91246660f03b1ee2e208402724de9"
        );
        assert!(verify(
            &secret(),
            &[HELLO_LABEL, &HUB_NONCE, &CLIENT_NONCE],
            &client
        ));
        assert!(verify(
            &secret(),
            &[HELLO_OK_LABEL, &CLIENT_NONCE, &HUB_NONCE],
            &hub
        ));
    }

    #[test]
    fn a_wrong_or_empty_proof_fails_verification() {
        let message: [&[u8]; 3] = [HELLO_LABEL, &HUB_NONCE, &CLIENT_NONCE];
        let mut wrong = client_proof(&secret(), &HUB_NONCE, &CLIENT_NONCE);
        wrong[0] ^= 1;

        assert!(!verify(&secret(), &message, &wrong));
        assert!(!verify(&secret(), &message, &[]));
        assert!(!verify(&secret(), &message, &wrong[..16]));
    }

    #[test]
    fn a_secret_shorter_than_32_bytes_is_refused() {
        let refused = HubSecret::from_bytes(&[b'a'; 31]);

        assert!(matches!(refused, Err(HubError::WeakSecret(31))));
        assert!(HubSecret::from_bytes(&[b'a'; 32]).is_ok());
    }

    #[test]
    fn a_trailing_newline_is_not_part_of_the_secret() {
        let plain = b"0123456789abcdef0123456789abcdef";
        let proof = client_proof(&secret(), &HUB_NONCE, &CLIENT_NONCE);

        for file in [
            &b"0123456789abcdef0123456789abcdef\n"[..],
            b"0123456789abcdef0123456789abcdef\r\n",
        ] {
            let loaded = HubSecret::from_bytes(file).unwrap();
            assert_eq!(&*loaded.0, plain);
            assert_eq!(client_proof(&loaded, &HUB_NONCE, &CLIENT_NONCE), proof);
        }
        let mut short = vec![b'a'; 31];
        short.push(b'\n');
        assert!(matches!(
            HubSecret::from_bytes(&short),
            Err(HubError::WeakSecret(31))
        ));
    }

    #[test]
    fn debug_prints_nothing_of_the_secret() {
        assert_eq!(format!("{:?}", secret()), "HubSecret(..)");
    }
}
