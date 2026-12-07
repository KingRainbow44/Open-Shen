mod aes;
mod tables;

use std::ops::Range;

use rsa::sha2::{Digest, Sha256};

use self::aes::ROUND_KEYS_LEN;
use self::tables::{AES_XORPAD, KEY_XORPAD};
use crate::mt64::Mt19937_64;
use crate::pad::{PAD_LEN, XorPad};

pub const EC2B_LEN: usize = 2076;

const MAGIC: [u8; 4] = *b"Ec2b";
const KEY_LEN_AT: usize = 4;
const KEY_LEN: u32 = 16;
const DATA_LEN_AT: usize = 24;
const DATA_LEN: u32 = 2048;
const KEY: Range<usize> = 8..8 + KEY_LEN as usize;
const DATA: Range<usize> = 28..EC2B_LEN;
/// Starlight hashes `Starlight-Ec2b` here.
///
/// Ours differs so the two never share a blob.
const DOMAIN: &[u8] = b"open-shen-ec2b";
/// Folded into the pad seed by the client.
const SEED_MASK: u64 = 0xCEAC_3B5A_8678_37AC;

/// The blob in `client_secret_key`.
///
/// Public, the client derives its first pad from it.
#[derive(Clone)]
pub struct Ec2b(Box<[u8; EC2B_LEN]>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Ec2bError {
    #[error("ec2b blob is {0} bytes, not 2076")]
    Length(usize),
    #[error("ec2b blob does not start with Ec2b")]
    Magic,
    #[error("ec2b key length field is {0}, not 16")]
    KeyLength(u32),
    #[error("ec2b data length field is {0}, not 2048")]
    DataLength(u32),
}

impl Ec2b {
    pub fn parse(bytes: &[u8]) -> Result<Self, Ec2bError> {
        let blob: [u8; EC2B_LEN] = bytes
            .try_into()
            .map_err(|_| Ec2bError::Length(bytes.len()))?;
        if blob[..4] != MAGIC {
            return Err(Ec2bError::Magic);
        }

        let key_len = read_u32(&blob, KEY_LEN_AT);
        if key_len != KEY_LEN {
            return Err(Ec2bError::KeyLength(key_len));
        }

        let data_len = read_u32(&blob, DATA_LEN_AT);
        if data_len != DATA_LEN {
            return Err(Ec2bError::DataLength(data_len));
        }

        Ok(Self(Box::new(blob)))
    }

    /// Deterministic: the same seed gives the same blob on every server and every start.
    pub fn generate(seed: &[u8]) -> Self {
        let mut material = [0u8; (KEY_LEN + DATA_LEN) as usize];
        for (counter, block) in (0u32..).zip(material.chunks_mut(32)) {
            let digest = Sha256::new()
                .chain_update(DOMAIN)
                .chain_update(counter.to_le_bytes())
                .chain_update(seed)
                .finalize();
            block.copy_from_slice(&digest[..block.len()]);
        }

        let mut blob = [0u8; EC2B_LEN];
        blob[..4].copy_from_slice(&MAGIC);
        blob[KEY_LEN_AT..KEY_LEN_AT + 4].copy_from_slice(&KEY_LEN.to_le_bytes());
        blob[DATA_LEN_AT..DATA_LEN_AT + 4].copy_from_slice(&DATA_LEN.to_le_bytes());

        let (key, data) = material.split_at(KEY.len());
        blob[KEY].copy_from_slice(key);
        blob[DATA].copy_from_slice(data);

        Self(Box::new(blob))
    }

    /// Same blob on every gate and dispatch.
    ///
    /// Pass the region's internal name, never its title.
    pub fn for_region(name: &str) -> Self {
        Self::generate(name.as_bytes())
    }

    /// For the region list's secret.
    ///
    /// A region's own key comes from `for_region`.
    pub fn random() -> Self {
        let mut seed = [0u8; 32];
        rand::fill(&mut seed);

        Self::generate(&seed)
    }

    pub fn as_bytes(&self) -> &[u8; EC2B_LEN] {
        &self.0
    }

    /// The client's derivation of the pad it uses until the session pad takes over.
    pub fn derive_pad(&self) -> XorPad {
        let key = self.0[KEY].try_into().expect("KEY spans 16 bytes");
        let mut key = aes::inverted_aes(key, &round_keys());
        for (byte, mask) in key.iter_mut().zip(KEY_XORPAD) {
            *byte ^= mask;
        }

        let key = u128::from_le_bytes(key);
        let (k0, k1) = (key as u64, (key >> 64) as u64);

        let mut data_fold = u64::MAX;
        for word in self.0[DATA].as_chunks::<8>().0 {
            data_fold ^= u64::from_le_bytes(*word);
        }

        let seed = k1 ^ SEED_MASK ^ data_fold ^ k0;

        let mut mt = Mt19937_64::new(seed);
        let mut pad = [0u8; PAD_LEN];
        // Little-endian, unlike the session pad.
        for word in pad.as_chunks_mut::<8>().0 {
            *word = mt.next_u64().to_le_bytes();
        }

        XorPad::from_bytes(pad)
    }
}

fn read_u32(blob: &[u8; EC2B_LEN], offset: usize) -> u32 {
    let mut field = [0u8; 4];
    field.copy_from_slice(&blob[offset..offset + 4]);

    u32::from_le_bytes(field)
}

/// Byte `16 * round + i` folds row `i` of both pads' 256-byte block for that round.
fn round_keys() -> [u8; ROUND_KEYS_LEN] {
    let [low, high] = &AES_XORPAD;
    let mut keys = [0u8; ROUND_KEYS_LEN];
    for (i, key) in keys.iter_mut().enumerate() {
        let row = 256 * (i / 16) + 16 * (i % 16);
        for index in row..row + 16 {
            *key ^= low[index] ^ high[index];
        }
    }

    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    fn generated() -> [u8; EC2B_LEN] {
        *Ec2b::generate(b"test").as_bytes()
    }

    #[test]
    fn generate_is_deterministic_for_a_seed() {
        assert_eq!(
            Ec2b::generate(b"a").as_bytes(),
            Ec2b::generate(b"a").as_bytes()
        );
        assert_ne!(
            Ec2b::generate(b"a").as_bytes(),
            Ec2b::generate(b"b").as_bytes()
        );
    }

    #[test]
    fn generated_blob_parses() {
        let blob = generated();
        let parsed = Ec2b::parse(&blob).map(|ec2b| *ec2b.as_bytes());
        assert_eq!(parsed, Ok(blob));
    }

    #[test]
    fn parse_rejects_a_short_blob() {
        let blob = generated();
        let error = Ec2b::parse(&blob[..EC2B_LEN - 1]).err();
        assert_eq!(error, Some(Ec2bError::Length(EC2B_LEN - 1)));
    }

    #[test]
    fn parse_rejects_a_bad_magic() {
        let mut blob = generated();
        blob[0] = b'X';
        assert_eq!(Ec2b::parse(&blob).err(), Some(Ec2bError::Magic));
    }

    #[test]
    fn parse_rejects_wrong_length_fields() {
        let mut blob = generated();
        blob[4..8].copy_from_slice(&17u32.to_le_bytes());
        assert_eq!(Ec2b::parse(&blob).err(), Some(Ec2bError::KeyLength(17)));

        let mut blob = generated();
        blob[24..28].copy_from_slice(&2047u32.to_le_bytes());
        assert_eq!(Ec2b::parse(&blob).err(), Some(Ec2bError::DataLength(2047)));
    }
}
