//! The player save envelope: `SaveEnvelope` to `PlayerData` bytes, sealed for dbgate.

use open_shen_data::{BlobError, BlobKind, SealedBlob};
use open_shen_ecs::prelude::{SaveEnvelope, SchemaVersion, StoredBlob};
use open_shen_protobuf::{DecodeError, Message};
use open_shen_types::Uid;
use tracing::warn;

use crate::proto::{PartData, PlayerData};

pub const PLAYER_FORMAT: u32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum EnvelopeError {
    #[error("blob: {0}")]
    Blob(#[from] BlobError),
    #[error("envelope decode: {0}")]
    Decode(#[from] DecodeError),
    #[error("envelope format {stored} is newer than {current}")]
    NewerFormat { stored: u32, current: u32 },
    #[error("part version {0} does not fit u16")]
    BadVersion(u32),
}

/// Parts in tag byte order, so unchanged state encodes to identical bytes.
pub fn encode_player(envelope: &SaveEnvelope) -> Vec<u8> {
    let parts = envelope
        .components
        .iter()
        .map(|(tag, blob)| PartData {
            tag: tag.clone(),
            version: u32::from(blob.schema.0),
            bytes: blob.data.to_vec(),
            ..PartData::default()
        })
        .collect();
    let data = PlayerData {
        format: PLAYER_FORMAT,
        parts,
        ..PlayerData::default()
    };
    data.encode_to_vec()
}

/// `uid` is only error context; the envelope itself names no player.
pub fn decode_player(uid: Uid, bytes: &[u8]) -> Result<SaveEnvelope, EnvelopeError> {
    let data = PlayerData::decode(bytes)?;
    if data.format > PLAYER_FORMAT {
        warn!("save of {} has envelope format {}", uid.0, data.format);
        return Err(EnvelopeError::NewerFormat {
            stored: data.format,
            current: PLAYER_FORMAT,
        });
    }
    let mut envelope = SaveEnvelope::default();
    for part in data.parts {
        let schema =
            u16::try_from(part.version).map_err(|_| EnvelopeError::BadVersion(part.version))?;
        let blob = StoredBlob {
            schema: SchemaVersion(schema),
            data: part.bytes.into(),
        };
        envelope.components.insert(part.tag, blob);
    }
    Ok(envelope)
}

pub fn seal_player(envelope: &SaveEnvelope) -> Result<SealedBlob, EnvelopeError> {
    Ok(SealedBlob::seal(
        BlobKind::Player,
        &encode_player(envelope),
    )?)
}

/// The only way a player blob from dbgate is opened.
pub fn open_player(uid: Uid, blob: &SealedBlob) -> Result<SaveEnvelope, EnvelopeError> {
    decode_player(uid, &blob.open(BlobKind::Player)?)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    const UID: Uid = Uid(10001);

    fn part(schema: u16, data: &[u8]) -> StoredBlob {
        StoredBlob {
            schema: SchemaVersion(schema),
            data: Arc::from(data),
        }
    }

    fn envelope(parts: &[(&str, u16, &[u8])]) -> SaveEnvelope {
        let mut envelope = SaveEnvelope::default();
        for &(tag, schema, data) in parts {
            envelope
                .components
                .insert(tag.to_owned(), part(schema, data));
        }
        envelope
    }

    #[test]
    fn a_player_envelope_encodes_to_the_golden_bytes() {
        let golden = [
            b"\x08\x01\x12\x1e\x0a\x16".as_slice(),
            b"game/offline-op-cursor",
            b"\x10\x01\x1a\x02\x08\x07",
        ]
        .concat();
        let encoded = encode_player(&envelope(&[("game/offline-op-cursor", 1, &[0x08, 0x07])]));
        assert_eq!(encoded, golden);
    }

    #[test]
    fn decoding_an_encoded_envelope_returns_it_unchanged() {
        let original = envelope(&[
            ("player-core/basic", 3, b"abc"),
            ("someone-elses/part", 9, b"kept as is"),
        ]);
        let decoded = decode_player(UID, &encode_player(&original)).unwrap();
        assert_eq!(decoded, original);
    }

    #[test]
    fn parts_are_written_in_tag_byte_order() {
        let encoded = encode_player(&envelope(&[
            ("b/b", 1, b""),
            ("a/a", 1, b""),
            ("A/z", 1, b""),
        ]));
        let tags: Vec<String> = PlayerData::decode(&encoded)
            .unwrap()
            .parts
            .into_iter()
            .map(|part| part.tag)
            .collect();
        assert_eq!(tags, ["A/z", "a/a", "b/b"]);
    }

    #[test]
    fn an_envelope_with_a_newer_format_is_rejected_with_newer_format() {
        let newer = PlayerData {
            format: PLAYER_FORMAT + 1,
            ..PlayerData::default()
        };
        let error = decode_player(UID, &newer.encode_to_vec()).unwrap_err();
        assert!(matches!(
            error,
            EnvelopeError::NewerFormat {
                stored: 2,
                current: 1
            }
        ));
    }

    #[test]
    fn a_part_version_above_u16_is_refused() {
        let data = PlayerData {
            format: PLAYER_FORMAT,
            parts: vec![PartData {
                tag: "a/a".to_owned(),
                version: 70_000,
                ..PartData::default()
            }],
            ..PlayerData::default()
        };
        let error = decode_player(UID, &data.encode_to_vec()).unwrap_err();
        assert!(matches!(error, EnvelopeError::BadVersion(70_000)));
    }

    #[test]
    fn a_sealed_envelope_opens_to_the_same_envelope() {
        let original = envelope(&[("player-core/basic", 1, b"profile")]);
        let blob = seal_player(&original).unwrap();
        assert_eq!(open_player(UID, &blob).unwrap(), original);
    }

    #[test]
    fn a_block_blob_does_not_open_as_a_player() {
        let blob = SealedBlob::seal(BlobKind::Block, b"").unwrap();
        assert!(matches!(
            open_player(UID, &blob),
            Err(EnvelopeError::Blob(_))
        ));
    }
}
