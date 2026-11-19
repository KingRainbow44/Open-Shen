//! `GamePayload`, a client command carried inside a broker message.

use open_shen_proto::{MessageKind, Packet};
use open_shen_protobuf::DecodeError;

use crate::proto::GamePayload;

#[derive(Debug, thiserror::Error)]
pub enum GamePayloadError {
    #[error("kind {0} is not a command in this build")]
    UnknownKind(u32),
    #[error("decoding {kind:?}: {source}")]
    Decode {
        kind: MessageKind,
        source: DecodeError,
    },
}

impl GamePayload {
    pub fn from_packet(packet: &Packet) -> Self {
        let mut body = Vec::new();
        packet.encode_base(&mut body);
        Self {
            kind: u32::from(packet.kind().to_u16()),
            body: body.into(),
            ..Self::default()
        }
    }

    /// `UnknownKind` for a command this build predates; the caller logs it and drops the message.
    pub fn to_packet(&self) -> Result<Packet, GamePayloadError> {
        let kind = u16::try_from(self.kind)
            .ok()
            .and_then(MessageKind::from_u16)
            .ok_or(GamePayloadError::UnknownKind(self.kind))?;
        Packet::decode_base(kind, &self.body)
            .map_err(|source| GamePayloadError::Decode { kind, source })
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::PingReq;
    use open_shen_protobuf::Message;

    use super::*;

    #[test]
    fn game_payload_encoding_matches_the_golden_bytes() {
        let payload = GamePayload {
            kind: 300,
            body: vec![0xAA, 0xBB].into(),
            ..GamePayload::default()
        };
        // kind = 300 as field 1, then body as field 2.
        let golden = [0x08, 0xAC, 0x02, 0x12, 0x02, 0xAA, 0xBB];

        assert_eq!(payload.encode_to_vec(), golden);
        assert_eq!(GamePayload::decode(&golden[..]).unwrap(), payload);
    }

    #[test]
    fn game_payload_round_trips_a_packet_through_base_encoding() {
        let packet = Packet::from(PingReq {
            seq: 7,
            client_time: 1_700_000_000,
            ..PingReq::default()
        });

        let payload = GamePayload::from_packet(&packet);

        assert_eq!(payload.kind, u32::from(MessageKind::PingReq.to_u16()));
        assert_eq!(payload.to_packet().unwrap(), packet);
    }

    #[test]
    fn game_payload_with_an_unknown_kind_is_rejected() {
        assert_eq!(MessageKind::from_u16(u16::MAX), None);
        let unknown = [u32::from(u16::MAX), u32::from(u16::MAX) + 1];

        for kind in unknown {
            let payload = GamePayload {
                kind,
                ..GamePayload::default()
            };
            let refused = payload.to_packet();
            assert!(
                matches!(refused, Err(GamePayloadError::UnknownKind(found)) if found == kind),
                "{kind}"
            );
        }
    }

    #[test]
    fn transport_messages_keep_fields_added_by_a_newer_build_on_re_encode() {
        // kind = 1, body = [0xAA], then a field 9 varint 5 this build has never heard of.
        let newer = [0x08, 0x01, 0x12, 0x01, 0xAA, 0x48, 0x05];

        let payload = GamePayload::decode(&newer[..]).unwrap();

        assert_eq!((payload.kind, &payload.body[..]), (1, &[0xAA][..]));
        assert_eq!(payload.encode_to_vec(), newer);
    }
}
