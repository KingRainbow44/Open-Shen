//! The sealed blob frame: `OSSV`, version, kind, reserved, length, then one zstd frame.

use std::io::{self, Read, Write};

const MAGIC: [u8; 4] = *b"OSSV";
const FRAME_VERSION: u8 = 1;
const HEADER_LEN: usize = 12;
const ZSTD_LEVEL: i32 = 3;

pub const MAX_UNCOMPRESSED: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum BlobKind {
    Player = 1,
    Block = 2,
    Home = 3,
}

impl BlobKind {
    /// Sealed size ceiling; a player plus dbgate's 30-block page is 8.4 MiB, under the 10 MiB cap.
    pub const fn max_sealed(self) -> usize {
        match self {
            Self::Player | Self::Home => 896 * 1024,
            Self::Block => 256 * 1024,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SealedBlob(Vec<u8>);

impl SealedBlob {
    pub fn seal(kind: BlobKind, payload: &[u8]) -> Result<Self, BlobError> {
        if payload.len() > MAX_UNCOMPRESSED {
            let len = u32::try_from(payload.len()).unwrap_or(u32::MAX);
            return Err(BlobError::TooLargeUncompressed(len));
        }
        let declared = payload.len() as u32;
        let mut frame = MAGIC.to_vec();
        frame.extend([FRAME_VERSION, kind as u8, 0, 0]);
        frame.extend(declared.to_le_bytes());
        let mut encoder = zstd::stream::Encoder::new(frame, ZSTD_LEVEL)?;
        encoder.include_checksum(true)?;
        encoder.write_all(payload)?;
        let frame = encoder.finish()?;
        if frame.len() > kind.max_sealed() {
            return Err(BlobError::TooLargeSealed {
                kind,
                size: frame.len(),
                limit: kind.max_sealed(),
            });
        }
        Ok(Self(frame))
    }

    /// Checks size, header and checksum by decompressing into a counting sink; dbgate calls this.
    pub fn verify(&self, kind: BlobKind) -> Result<(), BlobError> {
        if self.0.len() > kind.max_sealed() {
            return Err(BlobError::TooLargeSealed {
                kind,
                size: self.0.len(),
                limit: kind.max_sealed(),
            });
        }
        let declared = self.check_header(kind)?;
        self.decompress_into(declared, &mut io::sink())
    }

    pub fn open(&self, kind: BlobKind) -> Result<Vec<u8>, BlobError> {
        let declared = self.check_header(kind)?;
        let mut payload = Vec::with_capacity(declared as usize);
        self.decompress_into(declared, &mut payload)?;
        Ok(payload)
    }

    pub fn from_stored(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    fn decompress_into(&self, declared: u32, out: &mut impl Write) -> Result<(), BlobError> {
        let mut decoder = zstd::stream::Decoder::new(&self.0[HEADER_LEN..])?;
        // One byte past `declared` proves a mismatch without inflating a bomb into `out`.
        let mut actual = io::copy(&mut (&mut decoder).take(u64::from(declared) + 1), out)?;
        if actual > u64::from(declared) {
            let rest = (MAX_UNCOMPRESSED as u64 + 1).saturating_sub(actual);
            actual += io::copy(&mut decoder.take(rest), &mut io::sink())?;
        }
        if actual != u64::from(declared) {
            return Err(BlobError::LengthMismatch {
                declared,
                actual: actual as usize,
            });
        }
        Ok(())
    }

    fn check_header(&self, kind: BlobKind) -> Result<u32, BlobError> {
        let Some(header) = self.0.first_chunk::<HEADER_LEN>() else {
            return Err(BlobError::Truncated);
        };
        let magic = [header[0], header[1], header[2], header[3]];
        if magic != MAGIC {
            return Err(BlobError::BadMagic(magic));
        }
        if header[4] != FRAME_VERSION {
            return Err(BlobError::UnknownVersion(header[4]));
        }
        if header[5] != kind as u8 {
            return Err(BlobError::WrongKind {
                expected: kind,
                found: header[5],
            });
        }
        let reserved = [header[6], header[7]];
        if reserved != [0, 0] {
            return Err(BlobError::Reserved(reserved));
        }
        let declared = u32::from_le_bytes([header[8], header[9], header[10], header[11]]);
        if declared as usize > MAX_UNCOMPRESSED {
            return Err(BlobError::TooLargeUncompressed(declared));
        }
        Ok(declared)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum BlobError {
    #[error("blob shorter than its 12-byte header")]
    Truncated,
    #[error("blob magic {0:02x?} is not OSSV")]
    BadMagic([u8; 4]),
    #[error("blob frame version {0} is unknown")]
    UnknownVersion(u8),
    #[error("blob is a {found:?}, expected {expected:?}")]
    WrongKind { expected: BlobKind, found: u8 },
    #[error("blob declares {0} uncompressed bytes, over the limit")]
    TooLargeUncompressed(u32),
    #[error("sealed {kind:?} blob is {size} bytes, over {limit}")]
    TooLargeSealed {
        kind: BlobKind,
        size: usize,
        limit: usize,
    },
    #[error("blob decompressed to {actual} bytes, header says {declared}")]
    LengthMismatch {
        declared: u32,
        /// Counted to `MAX_UNCOMPRESSED + 1` at most, so a bomb reads as one byte over.
        actual: usize,
    },
    #[error("blob reserved bytes are {0:02x?}, expected zero")]
    Reserved([u8; 2]),
    #[error("zstd: {0}")]
    Zstd(#[from] io::Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header_with(kind: u8, declared: u32) -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        bytes.extend([FRAME_VERSION, kind, 0, 0]);
        bytes.extend(declared.to_le_bytes());
        bytes
    }

    #[test]
    fn a_sealed_player_blob_opens_to_the_same_bytes() {
        let payload = b"player envelope bytes".repeat(100);
        let sealed = SealedBlob::seal(BlobKind::Player, &payload).unwrap();
        sealed.verify(BlobKind::Player).unwrap();
        assert_eq!(sealed.open(BlobKind::Player).unwrap(), payload);
    }

    #[test]
    fn the_header_of_a_sealed_blob_matches_the_documented_layout() {
        let sealed = SealedBlob::seal(BlobKind::Block, &[7; 300]).unwrap();
        assert_eq!(
            &sealed.as_bytes()[..12],
            &[0x4F, 0x53, 0x53, 0x56, 1, 2, 0, 0, 0x2C, 0x01, 0, 0]
        );
    }

    #[test]
    fn opening_a_blob_with_a_foreign_magic_fails_with_bad_magic() {
        let mut bytes = SealedBlob::seal(BlobKind::Player, b"x").unwrap().0;
        bytes[..4].copy_from_slice(b"ZLIB");
        let error = SealedBlob::from_stored(bytes)
            .open(BlobKind::Player)
            .unwrap_err();
        assert!(matches!(error, BlobError::BadMagic(magic) if &magic == b"ZLIB"));
    }

    #[test]
    fn opening_a_block_blob_as_a_player_blob_fails_with_wrong_kind() {
        let sealed = SealedBlob::seal(BlobKind::Block, b"x").unwrap();
        let error = sealed.open(BlobKind::Player).unwrap_err();
        assert!(matches!(
            error,
            BlobError::WrongKind {
                expected: BlobKind::Player,
                found: 2
            }
        ));
    }

    #[test]
    fn a_flipped_byte_in_the_payload_fails_the_zstd_checksum() {
        let payload: Vec<u8> = (0..4096u32).map(|i| (i * 31 % 251) as u8).collect();
        let mut bytes = SealedBlob::seal(BlobKind::Home, &payload).unwrap().0;
        let middle = HEADER_LEN + (bytes.len() - HEADER_LEN) / 2;
        bytes[middle] ^= 0x40;
        let corrupt = SealedBlob::from_stored(bytes);
        assert!(corrupt.verify(BlobKind::Home).is_err());
        assert!(corrupt.open(BlobKind::Home).is_err());
    }

    #[test]
    fn a_declared_length_over_the_limit_is_rejected_before_decompressing() {
        let declared = MAX_UNCOMPRESSED as u32 + 1;
        // No zstd frame follows, so only the length check can produce this error.
        let blob = SealedBlob::from_stored(header_with(1, declared));
        assert!(matches!(
            blob.open(BlobKind::Player).unwrap_err(),
            BlobError::TooLargeUncompressed(n) if n == declared
        ));
        assert!(matches!(
            blob.verify(BlobKind::Player).unwrap_err(),
            BlobError::TooLargeUncompressed(_)
        ));
    }

    #[test]
    fn sealing_over_the_kind_limit_fails_with_too_large_sealed() {
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let noise: Vec<u8> = (0..300 * 1024)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as u8
            })
            .collect();
        let error = SealedBlob::seal(BlobKind::Block, &noise).unwrap_err();
        assert!(matches!(
            error,
            BlobError::TooLargeSealed {
                kind: BlobKind::Block,
                limit: 262_144,
                ..
            }
        ));
    }

    #[test]
    fn verifying_a_blob_over_the_kind_limit_fails_before_decompressing() {
        let fits = SealedBlob::seal(BlobKind::Block, &[0; 1024]).unwrap();
        let mut bytes = fits.0.clone();
        bytes.resize(BlobKind::Block.max_sealed() + 1, 0);
        let error = SealedBlob::from_stored(bytes)
            .verify(BlobKind::Block)
            .unwrap_err();
        assert!(matches!(
            error,
            BlobError::TooLargeSealed {
                kind: BlobKind::Block,
                size: 262_145,
                limit: 262_144,
            }
        ));
        fits.verify(BlobKind::Block).unwrap();
    }

    #[test]
    fn a_nonzero_reserved_byte_is_rejected() {
        let mut bytes = SealedBlob::seal(BlobKind::Player, b"x").unwrap().0;
        bytes[7] = 1;
        let blob = SealedBlob::from_stored(bytes);
        for error in [
            blob.open(BlobKind::Player).unwrap_err(),
            blob.verify(BlobKind::Player).unwrap_err(),
        ] {
            assert!(matches!(error, BlobError::Reserved([0, 1])), "{error}");
        }
    }

    #[test]
    fn a_blob_shorter_than_the_header_is_truncated() {
        let blob = SealedBlob::from_stored(MAGIC.to_vec());
        assert!(matches!(
            blob.open(BlobKind::Player).unwrap_err(),
            BlobError::Truncated
        ));
    }

    #[test]
    fn a_payload_longer_than_declared_reports_its_real_length() {
        let mut bytes = SealedBlob::seal(BlobKind::Player, &[1; 100]).unwrap().0;
        bytes[8..12].copy_from_slice(&9u32.to_le_bytes());
        let error = SealedBlob::from_stored(bytes)
            .verify(BlobKind::Player)
            .unwrap_err();
        assert!(matches!(
            error,
            BlobError::LengthMismatch {
                declared: 9,
                actual: 100
            }
        ));
    }

    #[test]
    fn a_bomb_is_counted_only_to_one_byte_past_the_limit() {
        let mut bytes = header_with(1, 9);
        let bomb = zstd::stream::encode_all(&vec![0; MAX_UNCOMPRESSED + 4096][..], 3).unwrap();
        bytes.extend(bomb);
        let error = SealedBlob::from_stored(bytes)
            .verify(BlobKind::Player)
            .unwrap_err();
        assert!(matches!(
            error,
            BlobError::LengthMismatch { declared: 9, actual } if actual == MAX_UNCOMPRESSED + 1
        ));
    }

    #[test]
    fn a_length_that_disagrees_with_the_frame_is_a_mismatch() {
        let mut bytes = SealedBlob::seal(BlobKind::Player, &[1; 10]).unwrap().0;
        bytes[8..12].copy_from_slice(&9u32.to_le_bytes());
        let error = SealedBlob::from_stored(bytes)
            .open(BlobKind::Player)
            .unwrap_err();
        assert!(matches!(
            error,
            BlobError::LengthMismatch {
                declared: 9,
                actual: 10
            }
        ));
    }
}
