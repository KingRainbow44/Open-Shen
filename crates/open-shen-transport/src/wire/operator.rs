//! A login token's HMAC over one sdk request, which sdk checks against the token it stores.

use std::fmt;
use std::time::Duration;

use hmac::{Hmac, KeyInit, Mac};
use open_shen_types::{AccountId, UnixMillis};
use sha2::{Digest, Sha256};
use zeroize::Zeroize;

use crate::proto::OperatorProof;

/// How far `issued_at_ms` may sit from sdk's clock, either way.
pub const OPERATOR_SKEW: Duration = Duration::from_secs(60);
pub const NONCE_LEN: usize = 16;
const MAC_LEN: usize = 32;
const VERSION: &[u8] = b"open-shen-operator-v1\0";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperatorTokenKind {
    Combo,
    Operator,
}

impl OperatorTokenKind {
    /// Keep in sync with the store's `TokenKind` codes.
    pub const fn code(self) -> u32 {
        match self {
            Self::Combo => 2,
            Self::Operator => 10,
        }
    }

    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            2 => Some(Self::Combo),
            10 => Some(Self::Operator),
            _ => None,
        }
    }
}

/// SHA-256 of a login token, which sdk stores as the token's hash.
pub struct OperatorKey {
    account: AccountId,
    kind: OperatorTokenKind,
    key: [u8; 32],
}

impl OperatorKey {
    pub fn from_token(account: AccountId, kind: OperatorTokenKind, token: &str) -> Self {
        let key = Sha256::digest(token.as_bytes()).into();
        Self { account, kind, key }
    }

    pub fn from_key(account: AccountId, kind: OperatorTokenKind, key: [u8; 32]) -> Self {
        Self { account, kind, key }
    }

    pub fn account(&self) -> AccountId {
        self.account
    }

    pub fn kind(&self) -> OperatorTokenKind {
        self.kind
    }

    pub fn key(&self) -> &[u8; 32] {
        &self.key
    }

    pub fn sign(
        &self,
        subject: &str,
        sender_region: &str,
        body: &[u8],
        issued_at: UnixMillis,
        nonce: [u8; NONCE_LEN],
    ) -> OperatorProof {
        let (kind, account) = (self.kind, self.account);
        let input = signing_input(
            subject,
            sender_region,
            kind,
            account,
            issued_at,
            &nonce,
            body,
        );

        OperatorProof {
            account_id: account.0,
            token_kind: kind.code(),
            issued_at_ms: issued_at.0,
            nonce: nonce.to_vec(),
            mac: mac(&self.key, &input).finalize().into_bytes().to_vec(),
            ..OperatorProof::default()
        }
    }
}

impl fmt::Debug for OperatorKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OperatorKey")
            .field("account", &self.account)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl Drop for OperatorKey {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

/// A received proof with the bytes its MAC covers.
#[derive(Clone, Debug)]
pub struct OperatorClaim {
    pub account: AccountId,
    pub kind: OperatorTokenKind,
    pub issued_at: UnixMillis,
    nonce: [u8; NONCE_LEN],
    mac: [u8; MAC_LEN],
    input: Vec<u8>,
}

impl OperatorClaim {
    /// `None` for a proof whose kind, nonce or MAC doesn't parse.
    pub fn new(
        subject: &str,
        sender_region: &str,
        proof: &OperatorProof,
        body: &[u8],
    ) -> Option<Self> {
        let kind = OperatorTokenKind::from_code(proof.token_kind)?;
        let nonce: [u8; NONCE_LEN] = proof.nonce.as_slice().try_into().ok()?;
        let mac = proof.mac.as_slice().try_into().ok()?;
        let account = AccountId(proof.account_id);
        let issued_at = UnixMillis(proof.issued_at_ms);
        let input = signing_input(
            subject,
            sender_region,
            kind,
            account,
            issued_at,
            &nonce,
            body,
        );

        Some(Self { account, kind, issued_at, nonce, mac, input })
    }

    /// Compares in constant time.
    pub fn verify(&self, key: &[u8; 32]) -> bool {
        mac(key, &self.input).verify_slice(&self.mac).is_ok()
    }

    pub fn within_skew(&self, now: UnixMillis) -> bool {
        let skew = u64::try_from(OPERATOR_SKEW.as_millis()).expect("the skew is a minute");
        self.issued_at.0.abs_diff(now.0) <= skew
    }

    pub fn nonce_hex(&self) -> String {
        self.nonce
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

fn signing_input(
    subject: &str,
    sender_region: &str,
    kind: OperatorTokenKind,
    account: AccountId,
    issued_at: UnixMillis,
    nonce: &[u8; NONCE_LEN],
    body: &[u8],
) -> Vec<u8> {
    let mut input = Vec::with_capacity(VERSION.len() + subject.len() + 96);
    input.extend_from_slice(VERSION);
    for text in [subject, sender_region] {
        let len = u16::try_from(text.len()).expect("subjects and region names are short");
        input.extend_from_slice(&len.to_be_bytes());
        input.extend_from_slice(text.as_bytes());
    }

    let kind = u8::try_from(kind.code()).expect("token kind codes fit a byte");
    input.push(kind);
    input.extend_from_slice(&account.0.to_be_bytes());
    input.extend_from_slice(&issued_at.0.to_be_bytes());
    input.extend_from_slice(nonce);
    input.extend_from_slice(&Sha256::digest(body));

    input
}

fn mac(key: &[u8; 32], input: &[u8]) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes any key length");
    mac.update(input);

    mac
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "Abc123Abc123Abc123Abc123Abc123Ab";
    const SUBJECT: &str = "global.sdk.account.ban";
    const AT: UnixMillis = UnixMillis(1_795_003_200_000);
    const NONCE: [u8; NONCE_LEN] = [0x11; NONCE_LEN];
    /// `BanAccountReq { account_id: 7 }`.
    const BODY: [u8; 2] = [0x08, 0x07];

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn key() -> OperatorKey {
        OperatorKey::from_token(AccountId(7), OperatorTokenKind::Operator, TOKEN)
    }

    fn proof() -> OperatorProof {
        key().sign(SUBJECT, "eu", &BODY, AT, NONCE)
    }

    fn claim(proof: &OperatorProof) -> OperatorClaim {
        OperatorClaim::new(SUBJECT, "eu", proof, &BODY).unwrap()
    }

    #[test]
    fn the_key_is_the_stored_token_hash() {
        assert_eq!(
            hex(key().key()),
            "fdb1faa60404ee166c5bfb309f1b00582b8481b6dd9142072913b487ff53532e"
        );
    }

    #[test]
    fn the_signing_input_matches_the_golden_bytes() {
        let kind = OperatorTokenKind::Operator;
        let input = signing_input(SUBJECT, "eu", kind, AccountId(7), AT, &NONCE, &BODY);

        assert_eq!(
            hex(&input),
            "6f70656e2d7368656e2d6f70657261746f722d7631000016676c6f62616c2e73646b2e6163636f756e74\
             2e62616e000265750a00000007000001a1ee87320011111111111111111111111111111111c3aefc14ee\
             1131201d705d4da641e4729e40fcd15a0d80015a9deba1164959f9"
        );
    }

    #[test]
    fn the_mac_matches_the_golden_vector() {
        let proof = proof();

        // Computed with Python's hmac, independently of this crate.
        assert_eq!(
            hex(&proof.mac),
            "aa112b1ea0203a001147787fecc1c2471b680ee32d216ba300ca2eff32f76f00"
        );
        assert_eq!((proof.account_id, proof.token_kind), (7, 10));
        assert_eq!(
            (proof.issued_at_ms, proof.nonce.as_slice()),
            (AT.0, &NONCE[..])
        );
        assert!(claim(&proof).verify(key().key()));
    }

    #[test]
    fn a_changed_subject_region_account_kind_time_nonce_or_body_fails_verification() {
        let proof = proof();
        let key = key();
        let changed = [
            OperatorClaim::new("global.sdk.account.unban", "eu", &proof, &BODY),
            OperatorClaim::new(SUBJECT, "na", &proof, &BODY),
            OperatorClaim::new(SUBJECT, "eu", &proof, &[0x08, 0x08]),
            OperatorClaim::new(
                SUBJECT,
                "eu",
                &OperatorProof { account_id: 8, ..proof.clone() },
                &BODY,
            ),
            OperatorClaim::new(
                SUBJECT,
                "eu",
                &OperatorProof { token_kind: 2, ..proof.clone() },
                &BODY,
            ),
            OperatorClaim::new(
                SUBJECT,
                "eu",
                &OperatorProof { issued_at_ms: AT.0 + 1, ..proof.clone() },
                &BODY,
            ),
            OperatorClaim::new(
                SUBJECT,
                "eu",
                &OperatorProof { nonce: vec![0x12; NONCE_LEN], ..proof.clone() },
                &BODY,
            ),
        ];

        for (index, claim) in changed.into_iter().enumerate() {
            assert!(!claim.unwrap().verify(key.key()), "{index}");
        }

        let other = OperatorKey::from_token(
            AccountId(7),
            OperatorTokenKind::Operator,
            &TOKEN.to_lowercase(),
        );
        assert!(!claim(&proof).verify(other.key()));
    }

    #[test]
    fn a_proof_with_an_unknown_kind_or_a_short_nonce_or_mac_is_no_claim() {
        let proof = proof();
        let malformed = [
            OperatorProof { token_kind: 1, ..proof.clone() },
            OperatorProof { nonce: vec![0x11; NONCE_LEN - 1], ..proof.clone() },
            OperatorProof {
                mac: proof.mac[..MAC_LEN - 1].to_vec(),
                ..proof.clone()
            },
        ];

        for proof in malformed {
            assert!(OperatorClaim::new(SUBJECT, "eu", &proof, &BODY).is_none());
        }
    }

    #[test]
    fn a_signature_inside_the_skew_is_accepted_and_one_past_it_refused() {
        let claim = claim(&proof());
        let skew = OPERATOR_SKEW.as_millis() as u64;

        assert!(claim.within_skew(AT));
        assert!(claim.within_skew(UnixMillis(AT.0 + skew)));
        assert!(claim.within_skew(UnixMillis(AT.0 - skew)));
        assert!(!claim.within_skew(UnixMillis(AT.0 + skew + 1)));
        assert!(!claim.within_skew(UnixMillis(AT.0 - skew - 1)));
    }

    #[test]
    fn the_token_kind_codes_round_trip() {
        for kind in [OperatorTokenKind::Combo, OperatorTokenKind::Operator] {
            assert_eq!(OperatorTokenKind::from_code(kind.code()), Some(kind));
        }
        assert_eq!(OperatorTokenKind::Combo.code(), 2);
        assert_eq!(OperatorTokenKind::from_code(1), None);
    }

    #[test]
    fn the_nonce_reads_as_lowercase_hex() {
        assert_eq!(claim(&proof()).nonce_hex(), "11".repeat(NONCE_LEN));
    }

    #[test]
    fn the_operator_key_never_shows_in_debug_output() {
        let printed = format!("{:?}", key());

        assert!(printed.contains("account"));
        assert!(!printed.contains("253"), "{printed}");
        assert!(!printed.contains("key"), "{printed}");
    }
}
