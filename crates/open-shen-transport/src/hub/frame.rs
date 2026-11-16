use std::io;

use bytes::{Buf, BufMut, Bytes, BytesMut};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::hub::HubError;
use crate::router::Sid;

pub(crate) const PROTOCOL_VERSION: u16 = 1;
const LEN_PREFIX: usize = 4;
/// Room for a frame's fields beside its payload: `max_payload_bytes + 1024` is the frame limit.
pub(crate) const FRAME_OVERHEAD: usize = 1024;
/// CHALLENGE, HELLO, HELLO_OK and a refusal fit; the payload limit applies once a peer is in.
pub(crate) const HANDSHAKE_FRAME: u32 = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Op {
    Hello = 0x01,
    HelloOk = 0x02,
    Sub = 0x03,
    Unsub = 0x04,
    Pub = 0x05,
    Msg = 0x06,
    NoResp = 0x07,
    Ping = 0x08,
    Pong = 0x09,
    Err = 0x0A,
    Challenge = 0x0B,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum HubErrCode {
    BadFrame = 1,
    Version = 2,
    InvalidSubject = 3,
    PayloadTooLarge = 4,
    DuplicateInbox = 5,
    DuplicateSid = 6,
    HelloRequired = 7,
    Unauthorized = 8,
}

impl HubErrCode {
    const ALL: [Self; 8] = [
        Self::BadFrame,
        Self::Version,
        Self::InvalidSubject,
        Self::PayloadTooLarge,
        Self::DuplicateInbox,
        Self::DuplicateSid,
        Self::HelloRequired,
        Self::Unauthorized,
    ];

    fn from_u16(value: u16) -> Option<Self> {
        Self::ALL.into_iter().find(|code| *code as u16 == value)
    }
}

/// Big-endian; `string` is a `u16` length then UTF-8, `bytes` a `u32` length then raw bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Frame {
    Challenge {
        nonce: [u8; 32],
    },
    Hello {
        version: u16,
        name: String,
        inbox: String,
        client_nonce: [u8; 32],
        proof: Bytes,
    },
    HelloOk {
        version: u16,
        hub_incarnation: u64,
        max_payload: u32,
        proof: Bytes,
    },
    Sub {
        sid: Sid,
        subject: String,
        group: Option<String>,
    },
    Unsub {
        sid: Sid,
    },
    Pub {
        target: String,
        reply: Option<String>,
        payload: Bytes,
    },
    /// Sid 0 carries a reply to this client's inbox.
    Msg {
        sid: Sid,
        target: String,
        reply: Option<String>,
        payload: Bytes,
    },
    NoResponders {
        reply: String,
    },
    Ping {
        nonce: u64,
    },
    Pong {
        nonce: u64,
    },
    Err {
        code: HubErrCode,
        text: String,
    },
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum FrameError {
    #[error("frame of {len} bytes exceeds the {limit} byte limit")]
    Oversized { len: u32, limit: u32 },
    #[error("unknown op {0:#04x}")]
    UnknownOp(u8),
    #[error("frame ends inside a field")]
    Truncated,
    #[error("string field is not UTF-8")]
    Utf8,
    #[error("nonce is {0} bytes, not 32")]
    NonceLength(usize),
    #[error("unknown error code {0}")]
    UnknownErrCode(u16),
    #[error("{0} bytes after the last field")]
    Trailing(usize),
}

pub(crate) fn encode(frame: &Frame, out: &mut BytesMut) {
    let start = out.len();
    out.put_u32(0);
    match frame {
        Frame::Challenge { nonce } => {
            out.put_u8(Op::Challenge as u8);
            put_bytes(out, nonce);
        }
        Frame::Hello {
            version,
            name,
            inbox,
            client_nonce,
            proof,
        } => {
            out.put_u8(Op::Hello as u8);
            out.put_u16(*version);
            put_string(out, name);
            put_string(out, inbox);
            put_bytes(out, client_nonce);
            put_bytes(out, proof);
        }
        Frame::HelloOk {
            version,
            hub_incarnation,
            max_payload,
            proof,
        } => {
            out.put_u8(Op::HelloOk as u8);
            out.put_u16(*version);
            out.put_u64(*hub_incarnation);
            out.put_u32(*max_payload);
            put_bytes(out, proof);
        }
        Frame::Sub {
            sid,
            subject,
            group,
        } => {
            out.put_u8(Op::Sub as u8);
            out.put_u32(*sid);
            put_string(out, subject);
            put_string(out, group.as_deref().unwrap_or_default());
        }
        Frame::Unsub { sid } => {
            out.put_u8(Op::Unsub as u8);
            out.put_u32(*sid);
        }
        Frame::Pub {
            target,
            reply,
            payload,
        } => {
            out.put_u8(Op::Pub as u8);
            put_string(out, target);
            put_string(out, reply.as_deref().unwrap_or_default());
            put_bytes(out, payload);
        }
        Frame::Msg {
            sid,
            target,
            reply,
            payload,
        } => {
            out.put_u8(Op::Msg as u8);
            out.put_u32(*sid);
            put_string(out, target);
            put_string(out, reply.as_deref().unwrap_or_default());
            put_bytes(out, payload);
        }
        Frame::NoResponders { reply } => {
            out.put_u8(Op::NoResp as u8);
            put_string(out, reply);
        }
        Frame::Ping { nonce } => {
            out.put_u8(Op::Ping as u8);
            out.put_u64(*nonce);
        }
        Frame::Pong { nonce } => {
            out.put_u8(Op::Pong as u8);
            out.put_u64(*nonce);
        }
        Frame::Err { code, text } => {
            out.put_u8(Op::Err as u8);
            out.put_u16(*code as u16);
            put_string(out, text);
        }
    }
    let len =
        u32::try_from(out.len() - start - LEN_PREFIX).expect("payloads are capped below 4 GiB");
    out[start..start + LEN_PREFIX].copy_from_slice(&len.to_be_bytes());
}

/// Ok(None) when `buf` holds less than one frame; payload is a zero-copy slice of `buf`.
pub(crate) fn decode(buf: &mut BytesMut, max_frame: u32) -> Result<Option<Frame>, FrameError> {
    let Some(prefix) = buf.first_chunk::<LEN_PREFIX>() else {
        return Ok(None);
    };
    let len = u32::from_be_bytes(*prefix);
    if len > max_frame {
        return Err(FrameError::Oversized {
            len,
            limit: max_frame,
        });
    }
    let total = LEN_PREFIX + len as usize;
    if buf.len() < total {
        return Ok(None);
    }
    let mut body = buf.split_to(total).freeze().slice(LEN_PREFIX..);
    let frame = parse(&mut body)?;
    if body.has_remaining() {
        return Err(FrameError::Trailing(body.remaining()));
    }
    Ok(Some(frame))
}

pub(crate) fn max_frame(max_payload: usize) -> u32 {
    u32::try_from(max_payload + FRAME_OVERHEAD).unwrap_or(u32::MAX)
}

pub(crate) struct FrameReader<R> {
    io: R,
    buf: BytesMut,
    max_frame: u32,
}

impl<R: AsyncRead + Unpin> FrameReader<R> {
    pub(crate) fn new(io: R, max_frame: u32) -> Self {
        Self {
            io,
            buf: BytesMut::with_capacity(64 * 1024),
            max_frame,
        }
    }

    pub(crate) fn set_max_frame(&mut self, max_frame: u32) {
        self.max_frame = max_frame;
    }

    /// Cancel-safe, since a partial frame stays buffered; `None` at a clean EOF.
    pub(crate) async fn next(&mut self) -> Result<Option<Frame>, HubError> {
        loop {
            if let Some(frame) = decode(&mut self.buf, self.max_frame)? {
                return Ok(Some(frame));
            }
            if self.io.read_buf(&mut self.buf).await? == 0 {
                return Ok(None);
            }
        }
    }
}

pub(crate) async fn write_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    frame: &Frame,
) -> io::Result<()> {
    let mut out = BytesMut::new();
    encode(frame, &mut out);
    writer.write_all(&out).await
}

fn parse(body: &mut Bytes) -> Result<Frame, FrameError> {
    let op = take_u8(body)?;
    let frame = match op {
        op if op == Op::Challenge as u8 => Frame::Challenge {
            nonce: take_nonce(body)?,
        },
        op if op == Op::Hello as u8 => Frame::Hello {
            version: take_u16(body)?,
            name: take_string(body)?,
            inbox: take_string(body)?,
            client_nonce: take_nonce(body)?,
            proof: take_bytes(body)?,
        },
        op if op == Op::HelloOk as u8 => Frame::HelloOk {
            version: take_u16(body)?,
            hub_incarnation: take_u64(body)?,
            max_payload: take_u32(body)?,
            proof: take_bytes(body)?,
        },
        op if op == Op::Sub as u8 => Frame::Sub {
            sid: take_u32(body)?,
            subject: take_string(body)?,
            group: take_optional(body)?,
        },
        op if op == Op::Unsub as u8 => Frame::Unsub {
            sid: take_u32(body)?,
        },
        op if op == Op::Pub as u8 => Frame::Pub {
            target: take_string(body)?,
            reply: take_optional(body)?,
            payload: take_bytes(body)?,
        },
        op if op == Op::Msg as u8 => Frame::Msg {
            sid: take_u32(body)?,
            target: take_string(body)?,
            reply: take_optional(body)?,
            payload: take_bytes(body)?,
        },
        op if op == Op::NoResp as u8 => Frame::NoResponders {
            reply: take_string(body)?,
        },
        op if op == Op::Ping as u8 => Frame::Ping {
            nonce: take_u64(body)?,
        },
        op if op == Op::Pong as u8 => Frame::Pong {
            nonce: take_u64(body)?,
        },
        op if op == Op::Err as u8 => {
            let value = take_u16(body)?;
            let code = HubErrCode::from_u16(value).ok_or(FrameError::UnknownErrCode(value))?;
            Frame::Err {
                code,
                text: take_string(body)?,
            }
        }
        unknown => return Err(FrameError::UnknownOp(unknown)),
    };
    Ok(frame)
}

fn put_string(out: &mut BytesMut, text: &str) {
    let len =
        u16::try_from(text.len()).expect("hub strings are subjects, inboxes and short labels");
    out.put_u16(len);
    out.put_slice(text.as_bytes());
}

fn put_bytes(out: &mut BytesMut, bytes: &[u8]) {
    out.put_u32(u32::try_from(bytes.len()).expect("payloads are capped below 4 GiB"));
    out.put_slice(bytes);
}

fn need(body: &Bytes, len: usize) -> Result<(), FrameError> {
    if body.remaining() < len {
        return Err(FrameError::Truncated);
    }
    Ok(())
}

fn take_u8(body: &mut Bytes) -> Result<u8, FrameError> {
    need(body, 1)?;
    Ok(body.get_u8())
}

fn take_u16(body: &mut Bytes) -> Result<u16, FrameError> {
    need(body, 2)?;
    Ok(body.get_u16())
}

fn take_u32(body: &mut Bytes) -> Result<u32, FrameError> {
    need(body, 4)?;
    Ok(body.get_u32())
}

fn take_u64(body: &mut Bytes) -> Result<u64, FrameError> {
    need(body, 8)?;
    Ok(body.get_u64())
}

fn take_bytes(body: &mut Bytes) -> Result<Bytes, FrameError> {
    let len = take_u32(body)? as usize;
    need(body, len)?;
    Ok(body.split_to(len))
}

fn take_string(body: &mut Bytes) -> Result<String, FrameError> {
    let len = usize::from(take_u16(body)?);
    need(body, len)?;
    String::from_utf8(body.split_to(len).to_vec()).map_err(|_| FrameError::Utf8)
}

/// An empty string means none.
fn take_optional(body: &mut Bytes) -> Result<Option<String>, FrameError> {
    let text = take_string(body)?;
    Ok((!text.is_empty()).then_some(text))
}

fn take_nonce(body: &mut Bytes) -> Result<[u8; 32], FrameError> {
    let bytes = take_bytes(body)?;
    bytes[..]
        .try_into()
        .map_err(|_| FrameError::NonceLength(bytes.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: u32 = 1024;

    fn round_trip(frame: Frame) {
        let mut buf = BytesMut::new();
        encode(&frame, &mut buf);
        assert_eq!(decode(&mut buf, LIMIT), Ok(Some(frame)));
        assert!(buf.is_empty());
    }

    #[test]
    fn each_hub_frame_round_trips_through_the_codec() {
        let payload = Bytes::from_static(b"payload");
        let frames = [
            Frame::Challenge { nonce: [7; 32] },
            Frame::Hello {
                version: 1,
                name: "dev-game-1".into(),
                inbox: "_INBOX.0123456789abcdef".into(),
                client_nonce: [9; 32],
                proof: Bytes::from_static(&[3; 32]),
            },
            Frame::Hello {
                version: 1,
                name: "global-sdk-1".into(),
                inbox: "_INBOX.0123456789abcdef".into(),
                client_nonce: [9; 32],
                proof: Bytes::new(),
            },
            Frame::HelloOk {
                version: 1,
                hub_incarnation: u64::MAX,
                max_payload: 8,
                proof: Bytes::new(),
            },
            Frame::Sub {
                sid: 1,
                subject: "dev.game.a".into(),
                group: None,
            },
            Frame::Sub {
                sid: 2,
                subject: "dev.game.a".into(),
                group: Some("game".into()),
            },
            Frame::Unsub { sid: u32::MAX },
            Frame::Pub {
                target: "dev.game.a".into(),
                reply: None,
                payload: payload.clone(),
            },
            Frame::Pub {
                target: "dev.game.a".into(),
                reply: Some("_INBOX.0123456789abcdef.1".into()),
                payload: payload.clone(),
            },
            Frame::Msg {
                sid: 0,
                target: "_INBOX.0123456789abcdef.1".into(),
                reply: None,
                payload,
            },
            Frame::NoResponders {
                reply: "_INBOX.0123456789abcdef.1".into(),
            },
            Frame::Ping { nonce: 1 },
            Frame::Pong { nonce: 1 },
            Frame::Err {
                code: HubErrCode::Unauthorized,
                text: "bad proof".into(),
            },
        ];
        for frame in frames {
            round_trip(frame);
        }
    }

    #[test]
    fn pub_frame_golden_bytes_match_the_documented_layout() {
        let golden: &[u8] = &[
            0x00, 0x00, 0x00, 0x15, 0x05, 0x00, 0x0A, b'd', b'e', b'v', b'.', b'g', b'a', b'm',
            b'e', b'.', b'a', 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, b'h', b'i',
        ];
        let frame = Frame::Pub {
            target: "dev.game.a".into(),
            reply: None,
            payload: Bytes::from_static(b"hi"),
        };

        let mut out = BytesMut::new();
        encode(&frame, &mut out);

        assert_eq!(&out[..], golden);
        assert_eq!(decode(&mut BytesMut::from(golden), LIMIT), Ok(Some(frame)));
    }

    #[test]
    fn decode_waits_for_a_whole_frame_before_returning_one() {
        let mut whole = BytesMut::new();
        encode(&Frame::Ping { nonce: 5 }, &mut whole);
        encode(&Frame::Pong { nonce: 6 }, &mut whole);
        let mut buf = BytesMut::new();

        for byte in &whole[..13] {
            assert_eq!(decode(&mut buf, LIMIT), Ok(None));
            buf.put_u8(*byte);
        }
        assert_eq!(decode(&mut buf, LIMIT), Ok(Some(Frame::Ping { nonce: 5 })));
        assert_eq!(decode(&mut buf, LIMIT), Ok(None));
        buf.extend_from_slice(&whole[13..]);
        assert_eq!(decode(&mut buf, LIMIT), Ok(Some(Frame::Pong { nonce: 6 })));
    }

    #[test]
    fn decode_rejects_a_length_over_the_frame_limit() {
        let mut buf = BytesMut::from(&[0x00, 0x00, 0x04, 0x01][..]);

        assert_eq!(
            decode(&mut buf, LIMIT),
            Err(FrameError::Oversized {
                len: 1025,
                limit: 1024
            })
        );
    }

    #[test]
    fn decode_rejects_an_unknown_op() {
        let mut buf = BytesMut::from(&[0x00, 0x00, 0x00, 0x01, 0x0C][..]);

        assert_eq!(decode(&mut buf, LIMIT), Err(FrameError::UnknownOp(0x0C)));
    }

    #[test]
    fn decode_rejects_truncated_fields_and_trailing_bytes() {
        let truncated = &[0x00, 0x00, 0x00, 0x03, 0x08, 0x00, 0x01][..];
        let trailing = &[0x00, 0x00, 0x00, 0x06, 0x04, 0x00, 0x00, 0x00, 0x01, 0xFF][..];

        assert_eq!(
            decode(&mut BytesMut::from(truncated), LIMIT),
            Err(FrameError::Truncated)
        );
        assert_eq!(
            decode(&mut BytesMut::from(trailing), LIMIT),
            Err(FrameError::Trailing(1))
        );
    }

    #[test]
    fn msg_payload_is_sliced_without_copying() {
        let mut buf = BytesMut::new();
        let frame = Frame::Msg {
            sid: 1,
            target: "dev.game.a".into(),
            reply: None,
            payload: Bytes::from_static(b"body"),
        };
        encode(&frame, &mut buf);
        let start = buf.as_ptr() as usize;
        let end = start + buf.len();

        let Ok(Some(Frame::Msg { payload, .. })) = decode(&mut buf, LIMIT) else {
            panic!("expected a message");
        };

        let at = payload.as_ptr() as usize;
        assert!(
            (start..end).contains(&at),
            "payload was copied out of the read buffer"
        );
        assert_eq!(&payload[..], b"body");
    }
}
