use std::fmt;
use std::num::NonZeroU64;

use bytes::Bytes;
use open_shen_protobuf::{DecodeError, Message};
use open_shen_types::Uid;
use tracing::{Span, field, info_span};

use crate::address::identity::{
    IdentityError, Incarnation, Region, Scope, ServerId, ServiceKind, check_kind_scope,
};
use crate::address::subject::SubjectError;
pub use crate::proto::ReplyStatus;
use crate::proto::{Envelope, OperatorProof};

const LENGTH_PREFIX: usize = 2;
const MAX_HEADER_LEN: usize = 4096;
const MAX_ERROR_LEN: usize = 1024;

/// Correlates log lines across servers.
///
/// Carried as a span field, never used for routing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TraceId(NonZeroU64);

impl TraceId {
    fn random() -> Self {
        Self(NonZeroU64::new(rand::random()).unwrap_or(NonZeroU64::MIN))
    }

    /// `None` for 0, which the wire uses for no trace.
    pub fn new(value: u64) -> Option<Self> {
        NonZeroU64::new(value).map(Self)
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

impl fmt::Display for TraceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Context {
    pub trace: Option<TraceId>,
    pub uid: Option<Uid>,
}

impl Context {
    pub fn new_trace() -> Self {
        Self { trace: Some(TraceId::random()), uid: None }
    }

    pub fn for_player(uid: Uid) -> Self {
        Self::new_trace().with_uid(uid)
    }

    pub fn with_uid(&self, uid: Uid) -> Self {
        Self { uid: Some(uid), ..self.clone() }
    }

    /// The `rpc` span a handler of this message runs in.
    ///
    /// An unset trace or uid stays empty.
    pub fn span(&self) -> Span {
        info_span!(
            "rpc",
            trace = self.trace.map(field::display),
            uid = self.uid.map(field::display)
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    pub scope: Scope,
    pub kind: ServiceKind,
    pub id: ServerId,
    pub incarnation: Incarnation,
}

pub(crate) struct Header {
    pub sender: Sender,
    pub context: Context,
    pub status: ReplyStatus,
    pub error: String,
    /// Only a request `Broker::request_signed` sent carries one.
    pub operator: Option<OperatorProof>,
}

/// `header_len: u16 BE`, the `Envelope`, then the body.
///
/// `error` is cut to 1024 bytes.
pub(crate) fn encode_payload<M: Message>(header: &Header, body: &M) -> Bytes {
    let error = &header.error[..header.error.floor_char_boundary(MAX_ERROR_LEN)];
    let sender_region = match &header.sender.scope {
        Scope::Global => String::new(),
        Scope::Region(region) => region.as_str().to_owned(),
    };

    let envelope = Envelope {
        sender_kind: u32::from(header.sender.kind as u8),
        sender_id: header.sender.id.get(),
        sender_incarnation: header.sender.incarnation.get(),
        sender_region,
        trace_id: header.context.trace.map_or(0, TraceId::get),
        uid: header.context.uid.map_or(0, |uid| uid.0),
        status: header.status,
        error: error.to_owned(),
        operator: header.operator.clone(),
        ..Envelope::default()
    };

    let header_len = envelope.encoded_len();
    let prefix = u16::try_from(header_len).expect("region and error caps keep the header small");
    let mut out = Vec::with_capacity(LENGTH_PREFIX + header_len + body.encoded_len());
    out.extend_from_slice(&prefix.to_be_bytes());
    envelope.encode(&mut out);
    body.encode(&mut out);

    Bytes::from(out)
}

/// The body is a slice of `payload`, never a copy.
///
/// Player blobs reach several MiB.
pub(crate) fn decode_header(payload: &Bytes) -> Result<(Header, Bytes), EnvelopeError> {
    let prefix = payload.first_chunk().ok_or(EnvelopeError::Truncated)?;
    let header_len = usize::from(u16::from_be_bytes(*prefix));
    if header_len > MAX_HEADER_LEN {
        return Err(EnvelopeError::HeaderTooLarge(header_len));
    }

    let body_start = LENGTH_PREFIX + header_len;
    let header_bytes = payload
        .get(LENGTH_PREFIX..body_start)
        .ok_or(EnvelopeError::Truncated)?;
    let envelope = Envelope::decode(header_bytes)?;
    let kind = u8::try_from(envelope.sender_kind)
        .ok()
        .and_then(ServiceKind::from_u8)
        .ok_or(EnvelopeError::UnknownKind(envelope.sender_kind))?;
    let id = ServerId::new(envelope.sender_id).ok_or(EnvelopeError::ZeroSender)?;
    let incarnation =
        Incarnation::new(envelope.sender_incarnation).ok_or(EnvelopeError::ZeroIncarnation)?;
    let scope = match envelope.sender_region.as_str() {
        "" => Scope::Global,
        region => Scope::Region(Region::new(region).map_err(EnvelopeError::BadRegion)?),
    };

    check_kind_scope(&scope, kind)?;
    let header = Header {
        sender: Sender { scope, kind, id, incarnation },
        context: Context {
            trace: NonZeroU64::new(envelope.trace_id).map(TraceId),
            uid: (envelope.uid != 0).then_some(Uid(envelope.uid)),
        },
        status: envelope.status,
        error: envelope.error,
        operator: envelope.operator,
    };

    Ok((header, payload.slice(body_start..)))
}

#[derive(Debug, thiserror::Error)]
pub enum EnvelopeError {
    #[error("payload shorter than its header length")]
    Truncated,
    #[error("header of {0} bytes exceeds 4096")]
    HeaderTooLarge(usize),
    #[error("header: {0}")]
    Decode(#[from] DecodeError),
    #[error("unknown sender kind {0}")]
    UnknownKind(u32),
    #[error("sender id is 0")]
    ZeroSender,
    #[error("sender incarnation is 0")]
    ZeroIncarnation,
    #[error("sender region: {0}")]
    BadRegion(SubjectError),
    #[error("sender: {0}")]
    SenderScope(#[from] IdentityError),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// header_len 38, then fields 1 to 8 in order, then an `Envelope { uid: 7 }` body.
    const GOLDEN: [u8; 42] = [
        0x00, 0x26, 0x08, 0x05, 0x10, 0x03, 0x19, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01,
        0x22, 0x03, b'd', b'e', b'v', 0x29, 0x18, 0x17, 0x16, 0x15, 0x14, 0x13, 0x12, 0x11, 0x30,
        0x91, 0x4e, 0x38, 0x02, 0x42, 0x04, b'b', b'o', b'o', b'm', 0x30, 0x07,
    ];

    fn full_header() -> Header {
        Header {
            sender: Sender {
                scope: Scope::Region(Region::new("dev").unwrap()),
                kind: ServiceKind::Game,
                id: ServerId::new(3).unwrap(),
                incarnation: Incarnation::new(0x0102_0304_0506_0708).unwrap(),
            },
            context: Context {
                trace: NonZeroU64::new(0x1112_1314_1516_1718).map(TraceId),
                uid: Some(Uid(10001)),
            },
            status: ReplyStatus::INTERNAL,
            error: "boom".into(),
            operator: None,
        }
    }

    fn empty_header() -> Header {
        Header {
            sender: Sender {
                scope: Scope::Global,
                kind: ServiceKind::Sdk,
                id: ServerId::new(1).unwrap(),
                incarnation: Incarnation::new(1).unwrap(),
            },
            context: Context::default(),
            status: ReplyStatus::OK,
            error: String::new(),
            operator: None,
        }
    }

    fn body(uid: u32) -> Envelope {
        Envelope { uid, ..Envelope::default() }
    }

    fn assert_same(decoded: &Header, expected: &Header) {
        assert_eq!(decoded.sender, expected.sender);
        assert_eq!(decoded.context.trace, expected.context.trace);
        assert_eq!(decoded.context.uid, expected.context.uid);
        assert_eq!(decoded.status, expected.status);
        assert_eq!(decoded.error, expected.error);
        assert_eq!(decoded.operator, expected.operator);
    }

    fn payload_with_header(envelope: &Envelope) -> Bytes {
        let mut bytes = (envelope.encoded_len() as u16).to_be_bytes().to_vec();
        envelope.encode(&mut bytes);

        Bytes::from(bytes)
    }

    #[test]
    fn envelope_round_trips_with_every_field_set_and_with_none() {
        for header in [full_header(), empty_header()] {
            let payload = encode_payload(&header, &body(42));
            let (decoded, rest) = decode_header(&payload).unwrap();
            assert_same(&decoded, &header);
            assert_eq!(Envelope::decode(&rest).unwrap().uid, 42);
        }

        let payload = encode_payload(&empty_header(), &body(0));
        let incarnation = [0x19, 0x01, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(payload[..6], [0x00, 0x0d, 0x08, 0x01, 0x10, 0x01]);
        assert_eq!(payload[6..], incarnation);
    }

    #[test]
    fn a_proof_round_trips_through_the_envelope() {
        let proof = OperatorProof {
            account_id: 7,
            token_kind: 10,
            issued_at_ms: 1_795_003_200_000,
            nonce: vec![0x11; 16],
            mac: vec![0x22; 32],
            ..OperatorProof::default()
        };
        let header = Header { operator: Some(proof), ..full_header() };

        let payload = encode_payload(&header, &body(7));
        let (decoded, rest) = decode_header(&payload).unwrap();
        assert_same(&decoded, &header);
        assert_eq!(rest.as_ref(), [0x30, 0x07]);
    }

    #[test]
    fn envelope_golden_bytes_match_the_documented_layout() {
        assert_eq!(encode_payload(&full_header(), &body(7)).as_ref(), GOLDEN);
        let (decoded, rest) = decode_header(&Bytes::from_static(&GOLDEN)).unwrap();
        assert_same(&decoded, &full_header());
        assert_eq!(rest.as_ref(), [0x30, 0x07]);
    }

    #[test]
    fn envelope_body_is_sliced_without_copying() {
        let payload = encode_payload(&full_header(), &body(7));
        let (_, rest) = decode_header(&payload).unwrap();
        assert_eq!(rest.as_ptr(), payload[GOLDEN.len() - 2..].as_ptr());
    }

    #[test]
    fn envelope_with_a_header_length_past_the_payload_is_truncated() {
        for bytes in [&[][..], &[0x00], &[0x00, 0x05, 0x08, 0x05]] {
            let result = decode_header(&Bytes::copy_from_slice(bytes));
            assert!(matches!(result, Err(EnvelopeError::Truncated)), "{bytes:?}");
        }
    }

    #[test]
    fn envelope_header_over_4096_bytes_is_refused_before_decoding() {
        let mut bytes = vec![0x10, 0x01];
        bytes.resize(2 + 4097, 0);
        let result = decode_header(&Bytes::from(bytes));
        assert!(matches!(result, Err(EnvelopeError::HeaderTooLarge(4097))));
    }

    #[test]
    fn envelope_rejects_an_unknown_kind_a_zero_sender_and_a_bad_region() {
        let sender = |kind: u32, id: u32, region: &str| Envelope {
            sender_kind: kind,
            sender_id: id,
            sender_incarnation: 1,
            sender_region: region.into(),
            ..Envelope::default()
        };

        let decode = |envelope| decode_header(&payload_with_header(&envelope));
        assert!(matches!(
            decode(sender(9, 1, "dev")),
            Err(EnvelopeError::UnknownKind(9))
        ));
        assert!(matches!(
            decode(sender(261, 1, "dev")),
            Err(EnvelopeError::UnknownKind(261))
        ));
        assert!(matches!(
            decode(sender(5, 0, "dev")),
            Err(EnvelopeError::ZeroSender)
        ));
        assert!(matches!(
            decode(sender(5, 1, "dev.*")),
            Err(EnvelopeError::BadRegion(SubjectError::BadToken(_)))
        ));
        assert!(decode(sender(5, 1, "dev")).is_ok());
    }

    #[test]
    fn envelope_rejects_a_zero_sender_incarnation() {
        let sender = |incarnation: u64| Envelope {
            sender_kind: 5,
            sender_id: 1,
            sender_incarnation: incarnation,
            sender_region: "dev".into(),
            ..Envelope::default()
        };

        let decode = |envelope| decode_header(&payload_with_header(&envelope));
        assert!(matches!(
            decode(sender(0)),
            Err(EnvelopeError::ZeroIncarnation)
        ));
        let decoded = decode(sender(u64::MAX)).unwrap().0;
        assert_eq!(decoded.sender.incarnation.get(), u64::MAX);
    }

    #[test]
    fn envelope_header_of_exactly_4096_bytes_is_accepted() {
        let mut envelope = Envelope {
            sender_kind: 5,
            sender_id: 1,
            sender_incarnation: 1,
            sender_region: "dev".into(),
            ..Envelope::default()
        };
        envelope.error = "e".repeat(MAX_HEADER_LEN - envelope.encoded_len() - 3);
        assert_eq!(envelope.encoded_len(), MAX_HEADER_LEN);
        assert!(decode_header(&payload_with_header(&envelope)).is_ok());
    }

    #[test]
    fn envelope_rejects_a_sender_region_that_does_not_match_its_kind() {
        let sender = |kind: u32, region: &str| Envelope {
            sender_kind: kind,
            sender_id: 1,
            sender_incarnation: 1,
            sender_region: region.into(),
            ..Envelope::default()
        };

        let decode = |envelope| decode_header(&payload_with_header(&envelope));
        assert!(matches!(
            decode(sender(5, "")),
            Err(EnvelopeError::SenderScope(
                IdentityError::RegionalKindWithoutRegion(ServiceKind::Game)
            ))
        ));
        assert!(matches!(
            decode(sender(1, "dev")),
            Err(EnvelopeError::SenderScope(
                IdentityError::GlobalKindInRegion(ServiceKind::Sdk)
            ))
        ));
        assert!(decode(sender(1, "")).is_ok());
    }

    #[test]
    fn envelope_error_text_is_cut_to_1024_bytes_on_a_char_boundary() {
        let mut header = empty_header();
        header.status = ReplyStatus::INTERNAL;
        header.error = format!("{}é", "e".repeat(1023));
        let (decoded, _) = decode_header(&encode_payload(&header, &body(0))).unwrap();
        assert_eq!(decoded.error, "e".repeat(1023));
    }
}
