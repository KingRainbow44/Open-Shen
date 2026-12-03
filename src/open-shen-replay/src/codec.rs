//! Bodies between the log's JSON and the 7.2 wire, and the client's frame around them.

use open_shen_proto::game::PacketHead;
use open_shen_proto::{CmdId, DESCRIPTORS, Message, MessageKind, Packet, ProtoError, Version};
use open_shen_protobuf::Reader;
use open_shen_protobuf::reflect::{Numbering, encode_dynamic};
use open_shen_protobuf::wire::{WireType, tag};
use serde_json::Value as Json;

use crate::json::{JsonError, read_message};

pub(crate) const VERSION: Version = Version::V72;
const HEAD_MAGIC: u16 = 0x4567;
const TAIL_MAGIC: u16 = 0x89AB;
/// Head magic, cmd id, head length, body length, then the tail magic.
const FRAME_OVERHEAD: usize = 12;
/// The 7.2 client's chunk class holds the part as `bytes` at 1.
const CHUNK_BYTES_TAG: u32 = tag(1, WireType::LengthDelimited);

#[derive(Debug, thiserror::Error)]
pub(crate) enum CodecError {
    #[error("no message kind `{0}`")]
    UnknownKind(String),
    #[error("{kind}: {source}")]
    Json { kind: String, source: JsonError },
    #[error("{0}")]
    Proto(#[from] ProtoError),
    #[error("base decode of {kind}: {source}")]
    Base {
        kind: String,
        source: open_shen_proto::DecodeError,
    },
    #[error("frame: {0}")]
    Frame(&'static str),
}

/// The logged JSON body as the 7.2 client would have sent it.
pub(crate) fn encode_client(kind_name: &str, body: &Json) -> Result<(CmdId, Vec<u8>), CodecError> {
    let kind = kind_by_name(kind_name)?;
    let message = message_index(kind).ok_or_else(|| CodecError::UnknownKind(kind_name.into()))?;
    let dynamic =
        read_message(&DESCRIPTORS, message, body, VERSION.origin()).map_err(|source| {
            CodecError::Json {
                kind: kind_name.into(),
                source,
            }
        })?;

    let base = Numbering {
        set: &DESCRIPTORS,
        entity_id_shift: None,
        origin: 0,
    };
    let mut base_bytes = Vec::new();
    encode_dynamic(&base, message, &dynamic, &mut base_bytes);
    let packet = Packet::decode_base(kind, &base_bytes).map_err(|source| CodecError::Base {
        kind: kind_name.into(),
        source,
    })?;

    let mut out = Vec::new();
    let cmd_id = VERSION.encode(&packet, &mut out)?;
    Ok((cmd_id, out))
}

/// The kind name and the body as the gate log writes it.
pub(crate) fn decode_server(cmd_id: CmdId, body: &[u8]) -> Result<(String, Json), CodecError> {
    let packet = VERSION.decode(cmd_id, body)?;
    let json = serde_json::from_str(&packet.to_json()).expect("the writer emits valid JSON");
    Ok((packet.kind().name().to_owned(), json))
}

pub(crate) fn kind_by_name(name: &str) -> Result<MessageKind, CodecError> {
    MessageKind::ALL
        .iter()
        .copied()
        .find(|kind| kind.name() == name)
        .ok_or_else(|| CodecError::UnknownKind(name.into()))
}

fn message_index(kind: MessageKind) -> Option<u32> {
    let position = DESCRIPTORS
        .messages
        .iter()
        .position(|message| message.command == Some(kind.to_u16()))?;
    u32::try_from(position).ok()
}

/// Big-endian magic, cmd id, `u16` head and `u32` body lengths, then the bytes.
pub(crate) fn write_frame(cmd_id: CmdId, head: &PacketHead, body: &[u8]) -> Vec<u8> {
    let head = head.encode_to_vec();
    let head_len = u16::try_from(head.len()).expect("a PacketHead is a few dozen bytes");
    let body_len = u32::try_from(body.len()).expect("a recorded body is far below 4 GiB");
    let mut out = Vec::with_capacity(FRAME_OVERHEAD + head.len() + body.len());
    out.extend_from_slice(&HEAD_MAGIC.to_be_bytes());
    out.extend_from_slice(&cmd_id.0.to_be_bytes());
    out.extend_from_slice(&head_len.to_be_bytes());
    out.extend_from_slice(&body_len.to_be_bytes());
    out.extend_from_slice(&head);
    out.extend_from_slice(body);
    out.extend_from_slice(&TAIL_MAGIC.to_be_bytes());
    out
}

#[derive(Debug)]
pub(crate) struct Frame {
    pub cmd_id: CmdId,
    pub head: PacketHead,
    pub body: Vec<u8>,
}

pub(crate) fn parse_frame(message: &[u8]) -> Result<Frame, CodecError> {
    if message.len() < FRAME_OVERHEAD {
        return Err(CodecError::Frame("shorter than a frame"));
    }
    let word = |at: usize| u16::from_be_bytes([message[at], message[at + 1]]);
    if word(0) != HEAD_MAGIC || word(message.len() - 2) != TAIL_MAGIC {
        return Err(CodecError::Frame("bad magic"));
    }
    let head_len = usize::from(word(4));
    let body_len = u32::from_be_bytes([message[6], message[7], message[8], message[9]]);
    if FRAME_OVERHEAD as u64 + head_len as u64 + u64::from(body_len) != message.len() as u64 {
        return Err(CodecError::Frame("lengths disagree with the message"));
    }

    let (head, body) = message[10..message.len() - 2].split_at(head_len);
    let head = PacketHead::decode(head).map_err(|_| CodecError::Frame("bad PacketHead"))?;
    Ok(Frame {
        cmd_id: CmdId(word(2)),
        head,
        body: body.to_vec(),
    })
}

/// Parts of a frame the gate cut past the KCP limit; each body holds its part as bytes at 1.
#[derive(Default)]
pub(crate) struct Chunks {
    parts: Vec<Option<Vec<u8>>>,
}

impl Chunks {
    /// The whole inner frame once its last part is in; a plain frame passes straight through.
    pub fn take(&mut self, frame: Frame) -> Result<Option<Frame>, CodecError> {
        let count = frame.head.total_chunks_count as usize;
        if count == 0 {
            return Ok(Some(frame));
        }
        if self.parts.len() != count {
            self.parts = vec![None; count];
        }
        let part = chunk_part(&frame.body).ok_or(CodecError::Frame("bad chunk body"))?;
        let slot = self
            .parts
            .get_mut(frame.head.chunk_id as usize)
            .ok_or(CodecError::Frame("chunk id past the count"))?;
        *slot = Some(part);
        if self.parts.iter().any(Option::is_none) {
            return Ok(None);
        }

        let inner: Vec<u8> = std::mem::take(&mut self.parts)
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        parse_frame(&inner).map(Some)
    }
}

fn chunk_part(body: &[u8]) -> Option<Vec<u8>> {
    let mut reader = Reader::new(body);
    if reader.read_tag().ok()? != CHUNK_BYTES_TAG {
        return None;
    }
    reader.read_bytes().ok().map(<[u8]>::to_vec)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bodies as the gate logged them from a 7.2 client.
    const LOGGED: [(&str, &str); 7] = [
        ("EnterSceneReadyReq", r#"{"enter_scene_token":3170}"#),
        (
            "PingReq",
            r#"{"total_tick_time":398819.13851420605,"client_time":1796326481,"ue_time":67.43161,"memory_usage":"2872037376","fps":37}"#,
        ),
        (
            "CombatInvocationsNotify",
            r#"{"invoke_list":[{"combat_data":{"argument":"ENTITY_MOVE","message":{"entity_id":268435471,"motion_info":{"pos":{"x":-1.6509235,"y":0.34308368,"z":5.7069325},"rot":{"y":285.3611},"speed":{"x":0.078947544,"y":-0.06773967,"z":-0.016563684},"state":"WALK","ref_pos":{}},"scene_time":41853,"reliable_seq":600}},"forward_type":"TO_ALL_EXCEPT_CUR"}]}"#,
        ),
        (
            "AbilityInvocationsNotify",
            r#"{"invokes":[{"head":{},"ability_data":{"argument":28,"origin":72,"raw":"UAE="},"entity_id":1207959624,"forward_type":"TO_ALL_EXCEPT_CUR"}]}"#,
        ),
        (
            "AbilityInvocationsNotify",
            r#"{"invokes":[{"head":{},"ability_data":{"argument":"ABILITY_META_UPDATE_BASE_REACTION_DAMAGE","message":{"global_value_key":{"str":"ElementAbility_Burning_BaseReactionDamage"},"_unknown":[{"field":8,"wire":"varint","data":"x4CAwAU="}]}},"entity_id":1476395079,"forward_type":"ONLY_SERVER"}]}"#,
        ),
        (
            "SetEntityClientDataNotify",
            r#"{"entity_client_data":{"wind_change_scene_time":24061,"windmill_sync_angle":240.61002,"wind_change_target_level":1},"entity_id":536871221}"#,
        ),
        (
            "EvtDoSkillSuccNotify",
            r#"{"forward":{"z":1},"forward_type":"ONLY_SERVER","skill_id":10041,"caster_id":134217735}"#,
        ),
    ];

    #[test]
    fn logged_client_bodies_encode_back_to_what_the_gate_decoded() {
        for (kind, body) in LOGGED {
            let json: Json = serde_json::from_str(body).unwrap();
            let (cmd_id, wire) = encode_client(kind, &json).unwrap();
            let packet = VERSION.decode(cmd_id, &wire).unwrap();
            assert_eq!(packet.kind().name(), kind);
            assert_eq!(packet.to_json(), body, "{kind}");
        }
    }

    #[test]
    fn an_unknown_field_name_is_refused() {
        let json: Json = serde_json::from_str(r#"{"no_such_field":1}"#).unwrap();
        assert!(matches!(
            encode_client("PingReq", &json),
            Err(CodecError::Json { .. })
        ));
    }

    #[test]
    fn a_frame_round_trips_with_its_head() {
        let head = PacketHead {
            client_sequence_id: 7,
            ..PacketHead::default()
        };
        let frame = parse_frame(&write_frame(CmdId(26605), &head, &[8, 1])).unwrap();
        assert_eq!(frame.cmd_id, CmdId(26605));
        assert_eq!(frame.head.client_sequence_id, 7);
        assert_eq!(frame.body, [8, 1]);
    }

    #[test]
    fn chunks_reassemble_into_the_inner_frame_in_any_order() {
        let inner = write_frame(CmdId(9), &PacketHead::default(), &[1, 2, 3, 4, 5]);
        let (first, second) = inner.split_at(7);
        let chunk = |chunk_id: u32, part: &[u8]| {
            let head = PacketHead {
                chunk_id,
                total_chunks_count: 2,
                ..PacketHead::default()
            };
            let mut body = vec![0x0a, part.len() as u8];
            body.extend_from_slice(part);
            parse_frame(&write_frame(CmdId(9), &head, &body)).unwrap()
        };

        let mut chunks = Chunks::default();
        assert!(chunks.take(chunk(1, second)).unwrap().is_none());
        let whole = chunks.take(chunk(0, first)).unwrap().unwrap();
        assert_eq!((whole.cmd_id, whole.body), (CmdId(9), vec![1, 2, 3, 4, 5]));
    }
}
