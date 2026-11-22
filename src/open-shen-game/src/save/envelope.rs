//! The save envelopes: `SaveEnvelope`s to `PlayerData`, `BlockData` and `HomeData` bytes.

use std::collections::BTreeMap;

use open_shen_data::{BlobError, BlobKind, SealedBlob};
use open_shen_ecs::prelude::{SaveEnvelope, SchemaVersion, StoredBlob};
use open_shen_protobuf::{DecodeError, Message};
use open_shen_types::{GroupId, Uid};
use tracing::{error, warn};

use crate::proto::{BlockData, GroupData, HomeData, PartData, PlayerData};

pub const PLAYER_FORMAT: u32 = 1;
pub const BLOCK_FORMAT: u32 = 1;
pub const HOME_FORMAT: u32 = 1;

/// One block row: each group root of the block by group id.
pub type BlockGroups = BTreeMap<GroupId, SaveEnvelope>;

/// Turns one envelope format into the next; moves data between parts, which part steps can't.
type FormatStep = fn(&mut SaveEnvelope) -> Result<(), String>;

/// Entry `n` upgrades format `n + 1`, so a `PLAYER_FORMAT` bump appends exactly one.
const FORMAT_STEPS: &[FormatStep] = &[];

const _: () = assert!(FORMAT_STEPS.len() + 1 == PLAYER_FORMAT as usize);

#[derive(Debug, thiserror::Error)]
pub enum EnvelopeError {
    #[error("blob: {0}")]
    Blob(#[from] BlobError),
    #[error("envelope decode: {0}")]
    Decode(#[from] DecodeError),
    #[error("envelope format {stored} is newer than {current}")]
    NewerFormat { stored: u32, current: u32 },
    #[error("envelope format {from} to next: {message}")]
    FormatStep { from: u32, message: String },
    #[error("part version {0} does not fit u16")]
    BadVersion(u32),
    #[error("block format {stored} is newer than {current}")]
    NewerBlockFormat { stored: u32, current: u32 },
    #[error("home format {stored} is newer than {current}")]
    NewerHomeFormat { stored: u32, current: u32 },
}

/// Parts in tag byte order, so unchanged state encodes to identical bytes.
pub fn encode_player(envelope: &SaveEnvelope) -> Vec<u8> {
    let data = PlayerData {
        format: PLAYER_FORMAT,
        parts: parts_of(envelope),
        ..PlayerData::default()
    };
    data.encode_to_vec()
}

fn parts_of(envelope: &SaveEnvelope) -> Vec<PartData> {
    envelope
        .components
        .iter()
        .map(|(tag, blob)| PartData {
            tag: tag.clone(),
            version: u32::from(blob.schema.0),
            bytes: blob.data.to_vec(),
            ..PartData::default()
        })
        .collect()
}

fn envelope_of(parts: Vec<PartData>) -> Result<SaveEnvelope, EnvelopeError> {
    let mut envelope = SaveEnvelope::default();
    for part in parts {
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

/// `uid` is only error context; the envelope itself names no player.
pub fn decode_player(uid: Uid, bytes: &[u8]) -> Result<SaveEnvelope, EnvelopeError> {
    decode_with(uid, bytes, FORMAT_STEPS, PLAYER_FORMAT)
}

fn decode_with(
    uid: Uid,
    bytes: &[u8],
    steps: &[FormatStep],
    current: u32,
) -> Result<SaveEnvelope, EnvelopeError> {
    let data = PlayerData::decode(bytes)?;
    if data.format > current {
        warn!("save of {} has envelope format {}", uid.0, data.format);
        return Err(EnvelopeError::NewerFormat {
            stored: data.format,
            current,
        });
    }
    let mut envelope = envelope_of(data.parts)?;
    run_steps(uid, &mut envelope, data.format, steps, current)?;
    Ok(envelope)
}

/// Format 0 is an envelope written without the field, read as the first format.
fn run_steps(
    uid: Uid,
    envelope: &mut SaveEnvelope,
    stored: u32,
    steps: &[FormatStep],
    current: u32,
) -> Result<(), EnvelopeError> {
    for from in stored.max(1)..current {
        let step = steps[from as usize - 1];
        if let Err(message) = step(envelope) {
            error!(
                "save of {} failed envelope format step {from}: {message}",
                uid.0
            );
            return Err(EnvelopeError::FormatStep { from, message });
        }
    }
    Ok(())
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

/// Groups in id order and parts in tag order, so an unchanged block encodes the same.
pub fn encode_block(groups: &BlockGroups) -> Vec<u8> {
    let groups = groups
        .iter()
        .map(|(group, envelope)| GroupData {
            group_id: group.0,
            parts: parts_of(envelope),
            ..GroupData::default()
        })
        .collect();

    let data = BlockData {
        format: BLOCK_FORMAT,
        groups,
        ..BlockData::default()
    };
    data.encode_to_vec()
}

/// `uid` is only error context, as for `decode_player`.
pub fn decode_block(uid: Uid, bytes: &[u8]) -> Result<BlockGroups, EnvelopeError> {
    let data = BlockData::decode(bytes)?;
    if data.format > BLOCK_FORMAT {
        warn!("block of {} has format {}", uid.0, data.format);
        return Err(EnvelopeError::NewerBlockFormat {
            stored: data.format,
            current: BLOCK_FORMAT,
        });
    }
    let mut groups = BlockGroups::new();
    for group in data.groups {
        groups.insert(GroupId(group.group_id), envelope_of(group.parts)?);
    }

    Ok(groups)
}

pub fn seal_block(groups: &BlockGroups) -> Result<SealedBlob, EnvelopeError> {
    Ok(SealedBlob::seal(BlobKind::Block, &encode_block(groups))?)
}

/// The only way a block blob from dbgate is opened.
pub fn open_block(uid: Uid, blob: &SealedBlob) -> Result<BlockGroups, EnvelopeError> {
    decode_block(uid, &blob.open(BlobKind::Block)?)
}

/// Parts in tag byte order, as for `encode_player`.
pub fn encode_home(envelope: &SaveEnvelope) -> Vec<u8> {
    let data = HomeData {
        format: HOME_FORMAT,
        parts: parts_of(envelope),
        ..HomeData::default()
    };
    data.encode_to_vec()
}

/// `owner` is only error context.
pub fn decode_home(owner: Uid, bytes: &[u8]) -> Result<SaveEnvelope, EnvelopeError> {
    let data = HomeData::decode(bytes)?;
    if data.format > HOME_FORMAT {
        warn!("home of {} has format {}", owner.0, data.format);
        return Err(EnvelopeError::NewerHomeFormat {
            stored: data.format,
            current: HOME_FORMAT,
        });
    }
    envelope_of(data.parts)
}

pub fn seal_home(envelope: &SaveEnvelope) -> Result<SealedBlob, EnvelopeError> {
    Ok(SealedBlob::seal(BlobKind::Home, &encode_home(envelope))?)
}

/// The only way a home blob from dbgate is opened.
pub fn open_home(owner: Uid, blob: &SealedBlob) -> Result<SaveEnvelope, EnvelopeError> {
    decode_home(owner, &blob.open(BlobKind::Home)?)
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
    fn an_unknown_part_survives_an_encode_and_decode_unchanged() {
        let stored = PlayerData {
            format: PLAYER_FORMAT,
            parts: vec![PartData {
                tag: "feature-not-built/part".to_owned(),
                version: 7,
                bytes: vec![0x0a, 0x03, 1, 2, 3],
                ..PartData::default()
            }],
            ..PlayerData::default()
        }
        .encode_to_vec();
        let decoded = decode_player(UID, &stored).unwrap();
        assert_eq!(encode_player(&decoded), stored);
    }

    fn move_basic_to_profile(envelope: &mut SaveEnvelope) -> Result<(), String> {
        let basic = envelope
            .components
            .remove("player-core/basic")
            .ok_or("no basic part")?;
        envelope
            .components
            .insert("player-core/profile".to_owned(), basic);
        Ok(())
    }

    fn mark_second_format(envelope: &mut SaveEnvelope) -> Result<(), String> {
        envelope
            .components
            .insert("game/format-two".to_owned(), part(1, b""));
        Ok(())
    }

    fn refuse(_: &mut SaveEnvelope) -> Result<(), String> {
        Err("cannot upgrade".to_owned())
    }

    fn stored_at(format: u32, envelope: &SaveEnvelope) -> Vec<u8> {
        let mut data = PlayerData::decode(encode_player(envelope).as_slice()).unwrap();
        data.format = format;
        data.encode_to_vec()
    }

    #[test]
    fn envelope_format_steps_run_before_the_snapshot_is_returned() {
        let steps: &[FormatStep] = &[move_basic_to_profile, mark_second_format];
        let stored = stored_at(1, &envelope(&[("player-core/basic", 1, b"profile")]));
        let decoded = decode_with(UID, &stored, steps, 3).unwrap();
        let expected = envelope(&[
            ("game/format-two", 1, b""),
            ("player-core/profile", 1, b"profile"),
        ]);
        assert_eq!(decoded, expected);
    }

    #[test]
    fn only_the_steps_from_the_stored_format_up_run() {
        let steps: &[FormatStep] = &[refuse, mark_second_format];
        let stored = stored_at(2, &envelope(&[]));
        let decoded = decode_with(UID, &stored, steps, 3).unwrap();
        assert_eq!(decoded, envelope(&[("game/format-two", 1, b"")]));
    }

    #[test]
    fn a_failing_format_step_is_refused_with_format_step() {
        let steps: &[FormatStep] = &[mark_second_format, refuse];
        let stored = stored_at(1, &envelope(&[]));
        let error = decode_with(UID, &stored, steps, 3).unwrap_err();
        assert!(matches!(
            error,
            EnvelopeError::FormatStep { from: 2, ref message } if message == "cannot upgrade"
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
    fn a_block_encodes_to_the_golden_bytes() {
        let golden = [
            b"\x08\x01\x12\x0e\x08\x07\x12\x0a\x0a\x03".as_slice(),
            b"a/a",
            b"\x10\x02\x1a\x01\x09",
        ]
        .concat();
        let groups = BlockGroups::from([(GroupId(7), envelope(&[("a/a", 2, &[0x09])]))]);
        assert_eq!(encode_block(&groups), golden);
    }

    #[test]
    fn a_sealed_block_opens_to_the_same_groups() {
        let groups = BlockGroups::from([
            (GroupId(9), envelope(&[("world-group/group", 1, b"nine")])),
            (
                GroupId(3),
                envelope(&[("world-gadget/gadgets", 1, b"three")]),
            ),
        ]);
        let blob = seal_block(&groups).unwrap();
        assert_eq!(open_block(UID, &blob).unwrap(), groups);
    }

    #[test]
    fn a_block_with_a_newer_format_is_refused() {
        let newer = BlockData {
            format: BLOCK_FORMAT + 1,
            ..BlockData::default()
        };
        let error = decode_block(UID, &newer.encode_to_vec()).unwrap_err();
        assert!(matches!(
            error,
            EnvelopeError::NewerBlockFormat {
                stored: 2,
                current: 1
            }
        ));
    }

    #[test]
    fn a_player_blob_does_not_open_as_a_block() {
        let blob = seal_player(&envelope(&[])).unwrap();
        assert!(matches!(
            open_block(UID, &blob),
            Err(EnvelopeError::Blob(_))
        ));
    }

    #[test]
    fn a_block_blob_does_not_open_as_a_player() {
        let blob = SealedBlob::seal(BlobKind::Block, b"").unwrap();
        assert!(matches!(
            open_player(UID, &blob),
            Err(EnvelopeError::Blob(_))
        ));
    }

    #[test]
    fn a_home_envelope_encodes_to_the_golden_bytes() {
        let golden = [
            b"\x08\x01\x12\x1a\x0a\x10".as_slice(),
            b"world-home/scene",
            b"\x10\x01\x1a\x04\x0a\x02\x08\x01",
        ]
        .concat();
        let home = envelope(&[("world-home/scene", 1, &[0x0a, 0x02, 0x08, 0x01])]);
        assert_eq!(encode_home(&home), golden);
    }

    #[test]
    fn a_sealed_home_opens_to_the_same_envelope() {
        let original = envelope(&[
            ("world-home/basic", 1, b"level"),
            ("world-home/scene", 2, b"realm"),
        ]);
        let blob = seal_home(&original).unwrap();
        assert_eq!(open_home(UID, &blob).unwrap(), original);
    }

    #[test]
    fn a_home_with_a_newer_format_is_refused() {
        let newer = HomeData {
            format: HOME_FORMAT + 1,
            ..HomeData::default()
        };
        let error = decode_home(UID, &newer.encode_to_vec()).unwrap_err();
        assert!(matches!(
            error,
            EnvelopeError::NewerHomeFormat {
                stored: 2,
                current: 1
            }
        ));
    }

    #[test]
    fn a_player_blob_does_not_open_as_a_home() {
        let blob = seal_player(&envelope(&[])).unwrap();
        assert!(matches!(open_home(UID, &blob), Err(EnvelopeError::Blob(_))));
    }
}
