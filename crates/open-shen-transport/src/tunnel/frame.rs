use std::sync::Arc;

use bytes::{BufMut, Bytes, BytesMut};
use open_shen_protobuf::Message;
use open_shen_types::UnixMillis;

use crate::envelope::TraceId;
use crate::proto::{
    TunnelGoAway, TunnelHello, TunnelHelloOk, TunnelSessionClose, TunnelSessionOpen,
    TunnelSessionTransfer,
};
use crate::tunnel::ids::{ClientSeq, SessionId};
use crate::tunnel::{ProtocolError, Role};

const LEN_PREFIX: usize = 4;
pub(crate) const HEADER_LEN: usize = 16;
/// `SENT_MS` and `TRACE_ID` each put one big-endian `u64` ahead of the body.
pub(crate) const STAMP_LEN: usize = 8;
/// `RTT` puts one big-endian `u32` after any `SENT_MS` stamp.
pub(crate) const RTT_LEN: usize = 4;
/// `frame_len` counts the bytes after itself, so a bare header is 12.
const MIN_FRAME_LEN: u32 = (HEADER_LEN - LEN_PREFIX) as u32;
/// The largest `frame_len` either end accepts; the peer loses the tunnel on a longer one.
pub const MAX_FRAME: u32 = 8 * 1024 * 1024;
/// Targets one `DataFanout` frame lists; its count field is a `u16`.
pub(crate) const MAX_FANOUT: usize = u16::MAX as usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FrameType {
    Hello = 1,
    HelloOk = 2,
    Ping = 3,
    Pong = 4,
    Data = 5,
    DataFanout = 6,
    SessionOpen = 7,
    SessionClose = 8,
    SessionTransfer = 9,
    GoAway = 10,
}

impl FrameType {
    const ALL: [Self; 10] = [
        Self::Hello,
        Self::HelloOk,
        Self::Ping,
        Self::Pong,
        Self::Data,
        Self::DataFanout,
        Self::SessionOpen,
        Self::SessionClose,
        Self::SessionTransfer,
        Self::GoAway,
    ];

    fn from_u8(value: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| *kind as u8 == value)
    }

    pub(crate) const fn sent_by(self, role: Role) -> bool {
        match self {
            Self::Hello | Self::SessionOpen => matches!(role, Role::Gate),
            Self::HelloOk | Self::DataFanout | Self::SessionTransfer => matches!(role, Role::Game),
            Self::Ping | Self::Pong | Self::Data | Self::SessionClose | Self::GoAway => true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameFlags(u8);

impl FrameFlags {
    /// Last frame of one outbox batch for these sessions; the gate flushes KCP on it.
    pub const BATCH_END: Self = Self(0x01);
    /// Gate to game `Data` only: the body opens with the client head's `sent_ms`, a `u64`.
    pub(crate) const SENT_MS: Self = Self(0x02);
    /// Gate to game `SessionOpen` only: the body opens with the gate session's trace, a `u64`.
    pub(crate) const TRACE_ID: Self = Self(0x04);
    /// Gate to game `Data` only: the session's KCP round trip in ms, a `u32` after `SENT_MS`'s.
    pub(crate) const RTT: Self = Self(0x08);
    pub const KNOWN: u8 = 0x0F;

    pub const fn is_batch_end(self) -> bool {
        self.0 & Self::BATCH_END.0 != 0
    }
}

/// One decoded frame; `kind` stays raw since the peer may know commands this build lacks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Frame {
    Hello(TunnelHello),
    HelloOk(TunnelHelloOk),
    Ping(u64),
    Pong(u64),
    Data {
        session: SessionId,
        kind: u16,
        client_seq: ClientSeq,
        flags: FrameFlags,
        body: Bytes,
        sent_ms: Option<UnixMillis>,
        rtt_ms: Option<u32>,
    },
    DataFanout {
        sessions: Arc<[SessionId]>,
        kind: u16,
        flags: FrameFlags,
        body: Bytes,
    },
    SessionOpen {
        session: SessionId,
        open: TunnelSessionOpen,
        trace: Option<TraceId>,
    },
    SessionClose {
        session: SessionId,
        close: TunnelSessionClose,
    },
    SessionTransfer {
        session: SessionId,
        transfer: TunnelSessionTransfer,
    },
    GoAway(TunnelGoAway),
}

#[derive(Clone, Debug)]
pub(crate) enum Target {
    None,
    One(SessionId),
    Fanout(Arc<[SessionId]>),
}

impl Target {
    pub(crate) fn sessions(&self) -> &[SessionId] {
        match self {
            Self::None => &[],
            Self::One(session) => std::slice::from_ref(session),
            Self::Fanout(sessions) => sessions,
        }
    }
}

/// A frame ready for the writer; `body` may be shared with other frames.
#[derive(Clone, Debug)]
pub(crate) struct WireFrame {
    pub(crate) frame_type: FrameType,
    pub(crate) flags: FrameFlags,
    kind: u16,
    pub(crate) target: Target,
    client_seq: ClientSeq,
    sent_ms: Option<UnixMillis>,
    pub(crate) rtt_ms: Option<u32>,
    trace: Option<TraceId>,
    body: Bytes,
}

impl WireFrame {
    fn new(frame_type: FrameType, target: Target, body: Bytes) -> Self {
        Self {
            frame_type,
            flags: FrameFlags::default(),
            kind: 0,
            target,
            client_seq: ClientSeq::NONE,
            sent_ms: None,
            rtt_ms: None,
            trace: None,
            body,
        }
    }

    fn control(frame_type: FrameType, session: SessionId, body: &impl Message) -> Self {
        Self::new(
            frame_type,
            Target::One(session),
            body.encode_to_vec().into(),
        )
    }

    pub(crate) fn data(
        session: SessionId,
        kind: u16,
        client_seq: ClientSeq,
        sent_ms: Option<UnixMillis>,
        body: Bytes,
    ) -> Self {
        Self {
            kind,
            client_seq,
            sent_ms,
            ..Self::new(FrameType::Data, Target::One(session), body)
        }
    }

    pub(crate) fn fanout(sessions: Arc<[SessionId]>, kind: u16, body: Bytes) -> Self {
        Self {
            kind,
            ..Self::new(FrameType::DataFanout, Target::Fanout(sessions), body)
        }
    }

    pub(crate) fn session_open(
        session: SessionId,
        open: &TunnelSessionOpen,
        trace: Option<TraceId>,
    ) -> Self {
        Self {
            trace,
            ..Self::control(FrameType::SessionOpen, session, open)
        }
    }

    pub(crate) fn session_close(session: SessionId, close: &TunnelSessionClose) -> Self {
        Self::control(FrameType::SessionClose, session, close)
    }

    pub(crate) fn session_transfer(session: SessionId, transfer: &TunnelSessionTransfer) -> Self {
        Self::control(FrameType::SessionTransfer, session, transfer)
    }

    pub(crate) fn go_away(go_away: &TunnelGoAway) -> Self {
        let body = go_away.encode_to_vec().into();
        Self::new(FrameType::GoAway, Target::None, body)
    }

    pub(crate) fn mark_batch_end(&mut self) {
        self.flags = FrameFlags(self.flags.0 | FrameFlags::BATCH_END.0);
    }

    fn fanout_list_len(&self) -> usize {
        match &self.target {
            Target::Fanout(sessions) => fanout_list_len(sessions.len()),
            Target::None | Target::One(_) => 0,
        }
    }

    fn stamp(&self) -> Option<(FrameFlags, u64)> {
        match (self.sent_ms, self.trace) {
            (Some(sent_ms), _) => Some((FrameFlags::SENT_MS, sent_ms.0)),
            (None, Some(trace)) => Some((FrameFlags::TRACE_ID, trace.get())),
            (None, None) => None,
        }
    }

    /// Bytes on the wire, length prefix included.
    pub(crate) fn len(&self) -> usize {
        let stamp_len = self.stamp().map_or(0, |_| STAMP_LEN);
        let rtt_len = self.rtt_ms.map_or(0, |_| RTT_LEN);
        HEADER_LEN + self.fanout_list_len() + stamp_len + rtt_len + self.body.len()
    }

    pub(crate) fn encode(&self, out: &mut Vec<u8>) {
        let session = match &self.target {
            Target::One(session) => session.get(),
            Target::None | Target::Fanout(_) => 0,
        };
        let frame_len = u32::try_from(self.len() - LEN_PREFIX).unwrap_or(u32::MAX);
        let stamp = self.stamp();
        let mut flags = match stamp {
            Some((stamp_flag, _)) => self.flags.0 | stamp_flag.0,
            None => self.flags.0,
        };
        if self.rtt_ms.is_some() {
            flags |= FrameFlags::RTT.0;
        }
        out.reserve(self.len());
        out.put_u32(frame_len);
        out.put_u8(self.frame_type as u8);
        out.put_u8(flags);
        out.put_u16(self.kind);
        out.put_u32(session);
        out.put_u32(self.client_seq.0);
        if let Some((_, value)) = stamp {
            out.put_u64(value);
        }
        if let Some(rtt_ms) = self.rtt_ms {
            out.put_u32(rtt_ms);
        }
        if let Target::Fanout(sessions) = &self.target {
            let count = u16::try_from(sessions.len()).expect("OutboundBatch splits fan-outs");
            out.put_u16(count);
            for session in sessions.iter() {
                out.put_u32(session.get());
            }
        }
        out.extend_from_slice(&self.body);
    }
}

fn fanout_list_len(count: usize) -> usize {
    2 + 4 * count
}

/// `frame_len` of the `Data` frame, or for several targets the fullest fan-out, carrying `body`.
pub(crate) fn data_frame_len(body: usize, targets: usize, stamps: usize) -> usize {
    let extra = match targets {
        0 | 1 => stamps,
        targets => fanout_list_len(targets.min(MAX_FANOUT)),
    };
    MIN_FRAME_LEN as usize + extra + body
}

impl Frame {
    pub(crate) fn frame_type(&self) -> FrameType {
        match self {
            Self::Hello(_) => FrameType::Hello,
            Self::HelloOk(_) => FrameType::HelloOk,
            Self::Ping(_) => FrameType::Ping,
            Self::Pong(_) => FrameType::Pong,
            Self::Data { .. } => FrameType::Data,
            Self::DataFanout { .. } => FrameType::DataFanout,
            Self::SessionOpen { .. } => FrameType::SessionOpen,
            Self::SessionClose { .. } => FrameType::SessionClose,
            Self::SessionTransfer { .. } => FrameType::SessionTransfer,
            Self::GoAway(_) => FrameType::GoAway,
        }
    }

    pub(crate) fn to_wire(&self) -> WireFrame {
        let nonce = |nonce: &u64| Bytes::copy_from_slice(&nonce.to_be_bytes());
        match self {
            Self::Hello(hello) => {
                WireFrame::new(FrameType::Hello, Target::None, hello.encode_to_vec().into())
            }
            Self::HelloOk(ok) => {
                WireFrame::new(FrameType::HelloOk, Target::None, ok.encode_to_vec().into())
            }
            Self::Ping(value) => WireFrame::new(FrameType::Ping, Target::None, nonce(value)),
            Self::Pong(value) => WireFrame::new(FrameType::Pong, Target::None, nonce(value)),
            Self::Data {
                session,
                kind,
                client_seq,
                flags,
                body,
                sent_ms,
                rtt_ms,
            } => WireFrame {
                flags: *flags,
                rtt_ms: *rtt_ms,
                ..WireFrame::data(*session, *kind, *client_seq, *sent_ms, body.clone())
            },
            Self::DataFanout {
                sessions,
                kind,
                flags,
                body,
            } => WireFrame {
                flags: *flags,
                ..WireFrame::fanout(sessions.clone(), *kind, body.clone())
            },
            Self::SessionOpen {
                session,
                open,
                trace,
            } => WireFrame::session_open(*session, open, *trace),
            Self::SessionClose { session, close } => WireFrame::session_close(*session, close),
            Self::SessionTransfer { session, transfer } => {
                WireFrame::session_transfer(*session, transfer)
            }
            Self::GoAway(go_away) => WireFrame::go_away(go_away),
        }
    }
}

/// Takes one frame off the front of `buf`; `None` until a whole frame is buffered.
pub(crate) fn decode(buf: &mut BytesMut, max_frame: u32) -> Result<Option<Frame>, ProtocolError> {
    let Some(prefix) = buf.first_chunk::<LEN_PREFIX>() else {
        return Ok(None);
    };
    let frame_len = u32::from_be_bytes(*prefix);
    if !(MIN_FRAME_LEN..=max_frame).contains(&frame_len) {
        return Err(ProtocolError::Length(frame_len));
    }
    let total = LEN_PREFIX + frame_len as usize;
    // No reserve for the declared length: an unauthenticated peer could claim 8 MiB for free.
    if buf.len() < total {
        return Ok(None);
    }
    let frame = buf.split_to(total).freeze();
    parse(frame_len, frame).map(Some)
}

fn parse(frame_len: u32, frame: Bytes) -> Result<Frame, ProtocolError> {
    let field = |at: usize| u32::from_be_bytes(frame[at..at + 4].try_into().expect("4 bytes"));
    let type_byte = frame[4];
    let flags = frame[5];
    let kind = u16::from_be_bytes([frame[6], frame[7]]);
    let (session, client_seq) = (field(8), ClientSeq(field(12)));
    let body = frame.slice(HEADER_LEN..);

    let frame_type = FrameType::from_u8(type_byte).ok_or(ProtocolError::UnknownType(type_byte))?;
    let stamped = flags & FrameFlags::SENT_MS.0 != 0;
    let traced = flags & FrameFlags::TRACE_ID.0 != 0;
    let timed = flags & FrameFlags::RTT.0 != 0;
    if flags & !FrameFlags::KNOWN != 0
        || ((stamped || timed) && frame_type != FrameType::Data)
        || (traced && frame_type != FrameType::SessionOpen)
    {
        return Err(ProtocolError::UnknownFlags(flags));
    }
    let flags = FrameFlags(flags & FrameFlags::BATCH_END.0);
    let session = || SessionId::new(session).ok_or(ProtocolError::ZeroSession);
    let nonce = || {
        let bytes = body
            .first_chunk::<8>()
            .ok_or(ProtocolError::Length(frame_len))?;
        Ok::<_, ProtocolError>(u64::from_be_bytes(*bytes))
    };
    Ok(match frame_type {
        FrameType::Hello => Frame::Hello(TunnelHello::decode(&body)?),
        FrameType::HelloOk => Frame::HelloOk(TunnelHelloOk::decode(&body)?),
        FrameType::Ping => Frame::Ping(nonce()?),
        FrameType::Pong => Frame::Pong(nonce()?),
        FrameType::Data => {
            let (sent_ms, body) = split_stamp(frame_len, stamped, body)?;
            let (rtt_ms, body) = split_rtt(frame_len, timed, body)?;
            Frame::Data {
                session: session()?,
                kind,
                client_seq,
                flags,
                body,
                sent_ms: sent_ms.map(UnixMillis),
                rtt_ms,
            }
        }
        FrameType::DataFanout => parse_fanout(frame_len, kind, flags, body)?,
        FrameType::SessionOpen => {
            let (trace, body) = split_stamp(frame_len, traced, body)?;
            Frame::SessionOpen {
                session: session()?,
                open: TunnelSessionOpen::decode(&body)?,
                trace: trace.and_then(TraceId::new),
            }
        }
        FrameType::SessionClose => Frame::SessionClose {
            session: session()?,
            close: TunnelSessionClose::decode(&body)?,
        },
        FrameType::SessionTransfer => Frame::SessionTransfer {
            session: session()?,
            transfer: TunnelSessionTransfer::decode(&body)?,
        },
        FrameType::GoAway => Frame::GoAway(TunnelGoAway::decode(&body)?),
    })
}

fn split_stamp(
    frame_len: u32,
    stamped: bool,
    body: Bytes,
) -> Result<(Option<u64>, Bytes), ProtocolError> {
    if !stamped {
        return Ok((None, body));
    }

    let stamp = body
        .first_chunk::<STAMP_LEN>()
        .ok_or(ProtocolError::Length(frame_len))?;
    let stamp = u64::from_be_bytes(*stamp);

    Ok((Some(stamp), body.slice(STAMP_LEN..)))
}

fn split_rtt(
    frame_len: u32,
    timed: bool,
    body: Bytes,
) -> Result<(Option<u32>, Bytes), ProtocolError> {
    if !timed {
        return Ok((None, body));
    }

    let rtt = body
        .first_chunk::<RTT_LEN>()
        .ok_or(ProtocolError::Length(frame_len))?;
    let rtt = u32::from_be_bytes(*rtt);

    Ok((Some(rtt), body.slice(RTT_LEN..)))
}

fn parse_fanout(
    frame_len: u32,
    kind: u16,
    flags: FrameFlags,
    body: Bytes,
) -> Result<Frame, ProtocolError> {
    let count = body
        .first_chunk::<2>()
        .ok_or(ProtocolError::Length(frame_len))?;
    let count = usize::from(u16::from_be_bytes(*count));
    if count == 0 {
        return Err(ProtocolError::EmptyFanout);
    }
    let list_end = 2 + 4 * count;
    let list = body
        .get(2..list_end)
        .ok_or(ProtocolError::Length(frame_len))?;
    let mut sessions = Vec::with_capacity(count);
    for id in list.as_chunks::<4>().0 {
        let id = u32::from_be_bytes(*id);
        sessions.push(SessionId::new(id).ok_or(ProtocolError::ZeroSession)?);
    }
    Ok(Frame::DataFanout {
        sessions: sessions.into(),
        kind,
        flags,
        body: body.slice(list_end..),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{TransferTarget, transfer_target, tunnel_go_away};

    fn session(value: u32) -> SessionId {
        SessionId::new(value).unwrap()
    }

    fn encoded(frame: &Frame) -> BytesMut {
        let mut out = Vec::new();
        frame.to_wire().encode(&mut out);
        BytesMut::from(&out[..])
    }

    fn decode_all(bytes: &[u8]) -> Result<Option<Frame>, ProtocolError> {
        decode(&mut BytesMut::from(bytes), MAX_FRAME)
    }

    fn header(frame_len: u32, frame_type: u8, flags: u8, session: u32) -> Vec<u8> {
        let mut out = Vec::new();
        out.put_u32(frame_len);
        out.put_u8(frame_type);
        out.put_u8(flags);
        out.put_u16(0);
        out.put_u32(session);
        out.put_u32(0);
        out
    }

    fn every_frame() -> Vec<Frame> {
        let target = TransferTarget {
            target: Some(transfer_target::Target::HomeOwnerUid(10002)),
            ..TransferTarget::default()
        };
        vec![
            Frame::Hello(TunnelHello {
                token: vec![7; 16],
                gate_id: 3,
                gate_incarnation: u64::MAX,
                ..TunnelHello::default()
            }),
            Frame::HelloOk(TunnelHelloOk {
                max_frame: MAX_FRAME,
                ..TunnelHelloOk::default()
            }),
            Frame::Ping(0x0102_0304_0506_0708),
            Frame::Pong(9),
            Frame::Data {
                session: session(7),
                kind: 1234,
                client_seq: ClientSeq(42),
                flags: FrameFlags::BATCH_END,
                body: Bytes::from_static(b"\x08\x01"),
                sent_ms: None,
                rtt_ms: None,
            },
            Frame::Data {
                session: session(7),
                kind: 1235,
                client_seq: ClientSeq(43),
                flags: FrameFlags::default(),
                body: Bytes::from_static(b"\x08\x02"),
                sent_ms: Some(UnixMillis(1_795_046_400_123)),
                rtt_ms: Some(87),
            },
            Frame::DataFanout {
                sessions: Arc::from([session(1), session(2), session(3)]),
                kind: 77,
                flags: FrameFlags::default(),
                body: Bytes::from_static(b"\x10\x02"),
            },
            Frame::SessionOpen {
                session: session(8),
                open: TunnelSessionOpen {
                    uid: 10001,
                    account_id: 5,
                    login_epoch: 99,
                    client_ip: vec![127, 0, 0, 1],
                    transfer: Some(target.clone()),
                    client_version: "OSRELWin7.0.0".to_owned(),
                    protocol_version: "v70".to_owned(),
                    ..TunnelSessionOpen::default()
                },
                trace: TraceId::new(0x0102_0304_0506_0708),
            },
            Frame::SessionOpen {
                session: session(9),
                open: TunnelSessionOpen::default(),
                trace: None,
            },
            Frame::SessionClose {
                session: session(8),
                close: TunnelSessionClose {
                    reason: 6,
                    ..TunnelSessionClose::default()
                },
            },
            Frame::SessionTransfer {
                session: session(9),
                transfer: TunnelSessionTransfer {
                    target: Some(target),
                    ..TunnelSessionTransfer::default()
                },
            },
            Frame::GoAway(TunnelGoAway {
                reason: tunnel_go_away::Reason::SHUTDOWN,
                ..TunnelGoAway::default()
            }),
        ]
    }

    #[test]
    fn each_frame_type_round_trips_through_the_codec() {
        let frames = every_frame();
        let mut stream = BytesMut::new();
        for frame in &frames {
            let bytes = encoded(frame);
            assert_eq!(bytes.len(), frame.to_wire().len());
            stream.extend_from_slice(&bytes);
        }
        for frame in &frames {
            assert_eq!(
                decode(&mut stream, MAX_FRAME).unwrap().as_ref(),
                Some(frame)
            );
        }
        assert!(stream.is_empty());
        assert_eq!(decode(&mut stream, MAX_FRAME).unwrap(), None);
    }

    #[test]
    fn data_frame_golden_bytes_match_the_documented_header() {
        let frame = Frame::Data {
            session: session(0x0A0B_0C0D),
            kind: 0x0102,
            client_seq: ClientSeq(0x1122_3344),
            flags: FrameFlags::BATCH_END,
            body: Bytes::from_static(&[0xAA, 0xBB, 0xCC]),
            sent_ms: None,
            rtt_ms: None,
        };
        let golden = [
            0x00, 0x00, 0x00, 0x0F, // frame_len: 12 header bytes after it, 3 body bytes
            0x05, 0x01, 0x01, 0x02, // Data, BATCH_END, message_kind
            0x0A, 0x0B, 0x0C, 0x0D, // session_id
            0x11, 0x22, 0x33, 0x44, // client_seq
            0xAA, 0xBB, 0xCC,
        ];
        assert_eq!(&encoded(&frame)[..], &golden);
        assert_eq!(decode_all(&golden).unwrap(), Some(frame));
    }

    #[test]
    fn a_sent_ms_data_frame_golden_bytes_put_sent_ms_ahead_of_the_body() {
        let frame = Frame::Data {
            session: session(0x0A0B_0C0D),
            kind: 0x0102,
            client_seq: ClientSeq(0x1122_3344),
            flags: FrameFlags::BATCH_END,
            body: Bytes::from_static(&[0xAA, 0xBB, 0xCC]),
            sent_ms: Some(UnixMillis(0x0000_0192_3456_789A)),
            rtt_ms: None,
        };
        let golden = [
            0x00, 0x00, 0x00,
            0x17, // frame_len: 12 header bytes, 8 sent_ms bytes, 3 body bytes
            0x05, 0x03, 0x01, 0x02, // Data, BATCH_END | SENT_MS, message_kind
            0x0A, 0x0B, 0x0C, 0x0D, // session_id
            0x11, 0x22, 0x33, 0x44, // client_seq
            0x00, 0x00, 0x01, 0x92, 0x34, 0x56, 0x78, 0x9A, // sent_ms
            0xAA, 0xBB, 0xCC,
        ];

        assert_eq!(&encoded(&frame)[..], &golden);
        assert_eq!(frame.to_wire().len(), golden.len());
        assert_eq!(decode_all(&golden).unwrap(), Some(frame));
    }

    #[test]
    fn an_rtt_data_frame_golden_bytes_put_the_rtt_after_sent_ms() {
        let frame = Frame::Data {
            session: session(0x0A0B_0C0D),
            kind: 0x0102,
            client_seq: ClientSeq(0x1122_3344),
            flags: FrameFlags::default(),
            body: Bytes::from_static(&[0xAA]),
            sent_ms: Some(UnixMillis(0x0000_0192_3456_789A)),
            rtt_ms: Some(0x0000_01F4),
        };
        let golden = [
            0x00, 0x00, 0x00, 0x19, // frame_len: 12 header, 8 sent_ms, 4 rtt and 1 body bytes
            0x05, 0x0A, 0x01, 0x02, // Data, SENT_MS | RTT, message_kind
            0x0A, 0x0B, 0x0C, 0x0D, // session_id
            0x11, 0x22, 0x33, 0x44, // client_seq
            0x00, 0x00, 0x01, 0x92, 0x34, 0x56, 0x78, 0x9A, // sent_ms
            0x00, 0x00, 0x01, 0xF4, // rtt: 500 ms
            0xAA,
        ];

        assert_eq!(&encoded(&frame)[..], &golden);
        assert_eq!(frame.to_wire().len(), golden.len());
        assert_eq!(decode_all(&golden).unwrap(), Some(frame));
    }

    #[test]
    fn an_rtt_alone_sits_right_after_the_header() {
        let frame = Frame::Data {
            session: session(1),
            kind: 7,
            client_seq: ClientSeq(2),
            flags: FrameFlags::default(),
            body: Bytes::from_static(&[0xAA]),
            sent_ms: None,
            rtt_ms: Some(87),
        };

        let bytes = encoded(&frame);

        assert_eq!(bytes[5], FrameFlags::RTT.0);
        assert_eq!(&bytes[HEADER_LEN..], &[0, 0, 0, 87, 0xAA]);
        assert_eq!(decode_all(&bytes).unwrap(), Some(frame));
    }

    #[test]
    fn decode_rejects_an_rtt_on_a_frame_other_than_data() {
        let mut bytes = header(16, FrameType::SessionClose as u8, FrameFlags::RTT.0, 1);
        bytes.extend_from_slice(&[0; 4]);
        assert!(matches!(
            decode_all(&bytes),
            Err(ProtocolError::UnknownFlags(0x08))
        ));
    }

    #[test]
    fn decode_rejects_an_rtt_data_frame_too_short_for_its_rtt() {
        let mut bytes = header(15, FrameType::Data as u8, FrameFlags::RTT.0, 1);
        bytes.extend_from_slice(&[0; 3]);
        assert!(matches!(decode_all(&bytes), Err(ProtocolError::Length(15))));
    }

    #[test]
    fn a_traced_session_open_golden_bytes_put_the_trace_ahead_of_the_body() {
        let frame = Frame::SessionOpen {
            session: session(0x0A0B_0C0D),
            open: TunnelSessionOpen {
                uid: 1,
                ..TunnelSessionOpen::default()
            },
            trace: TraceId::new(0x0102_0304_0506_0708),
        };
        let golden = [
            0x00, 0x00, 0x00, 0x16, // frame_len: 12 header bytes, 8 trace bytes, 2 body bytes
            0x07, 0x04, 0x00, 0x00, // SessionOpen, TRACE_ID, no message_kind
            0x0A, 0x0B, 0x0C, 0x0D, // session_id
            0x00, 0x00, 0x00, 0x00, // client_seq
            0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, // trace id
            0x08, 0x01, // uid = 1
        ];

        assert_eq!(&encoded(&frame)[..], &golden);
        assert_eq!(frame.to_wire().len(), golden.len());
        assert_eq!(decode_all(&golden).unwrap(), Some(frame));
    }

    #[test]
    fn an_untraced_session_open_golden_bytes_carry_no_flag_and_no_trace() {
        let frame = Frame::SessionOpen {
            session: session(0x0A0B_0C0D),
            open: TunnelSessionOpen {
                uid: 1,
                ..TunnelSessionOpen::default()
            },
            trace: None,
        };
        let golden = [
            0x00, 0x00, 0x00, 0x0E, // frame_len: 12 header bytes, 2 body bytes
            0x07, 0x00, 0x00, 0x00, // SessionOpen, no flags, no message_kind
            0x0A, 0x0B, 0x0C, 0x0D, // session_id
            0x00, 0x00, 0x00, 0x00, // client_seq
            0x08, 0x01, // uid = 1
        ];

        assert_eq!(&encoded(&frame)[..], &golden);
        assert_eq!(decode_all(&golden).unwrap(), Some(frame));
    }

    #[test]
    fn decode_rejects_a_trace_id_on_a_frame_other_than_session_open() {
        let mut bytes = header(20, FrameType::Data as u8, FrameFlags::TRACE_ID.0, 1);
        bytes.extend_from_slice(&[0; 8]);
        assert!(matches!(
            decode_all(&bytes),
            Err(ProtocolError::UnknownFlags(0x04))
        ));
    }

    #[test]
    fn decode_rejects_sent_ms_on_a_session_open() {
        let mut bytes = header(20, FrameType::SessionOpen as u8, FrameFlags::SENT_MS.0, 1);
        bytes.extend_from_slice(&[0; 8]);
        assert!(matches!(
            decode_all(&bytes),
            Err(ProtocolError::UnknownFlags(0x02))
        ));
    }

    #[test]
    fn decode_rejects_a_traced_session_open_too_short_for_its_trace() {
        let mut bytes = header(19, FrameType::SessionOpen as u8, FrameFlags::TRACE_ID.0, 1);
        bytes.extend_from_slice(&[0; 7]);
        assert!(matches!(decode_all(&bytes), Err(ProtocolError::Length(19))));
    }

    #[test]
    fn decode_rejects_sent_ms_on_a_frame_other_than_data() {
        let mut bytes = header(20, FrameType::Ping as u8, FrameFlags::SENT_MS.0, 0);
        bytes.extend_from_slice(&[0; 8]);
        assert!(matches!(
            decode_all(&bytes),
            Err(ProtocolError::UnknownFlags(0x02))
        ));
    }

    #[test]
    fn decode_rejects_a_sent_ms_data_frame_too_short_for_its_sent_ms() {
        let mut bytes = header(19, FrameType::Data as u8, FrameFlags::SENT_MS.0, 1);
        bytes.extend_from_slice(&[0; 7]);
        assert!(matches!(decode_all(&bytes), Err(ProtocolError::Length(19))));
    }

    #[test]
    fn fanout_body_lists_its_sessions_before_the_message() {
        let frame = Frame::DataFanout {
            sessions: Arc::from([session(1), session(0x0102_0304)]),
            kind: 9,
            flags: FrameFlags::default(),
            body: Bytes::from_static(b"msg"),
        };
        let bytes = encoded(&frame);
        assert_eq!(&bytes[4..6], &[6, 0]);
        assert_eq!(&bytes[8..12], &[0, 0, 0, 0]);
        assert_eq!(
            &bytes[HEADER_LEN..],
            &[0, 2, 0, 0, 0, 1, 1, 2, 3, 4, b'm', b's', b'g']
        );
    }

    #[test]
    fn decode_rejects_unknown_flag_bits() {
        let bytes = header(12, FrameType::Data as u8, 0x10, 1);
        assert!(matches!(
            decode_all(&bytes),
            Err(ProtocolError::UnknownFlags(0x10))
        ));
    }

    #[test]
    fn decode_rejects_an_unknown_frame_type() {
        let bytes = header(12, 11, 0, 1);
        assert!(matches!(
            decode_all(&bytes),
            Err(ProtocolError::UnknownType(11))
        ));
    }

    #[test]
    fn decode_rejects_a_length_below_the_header_size() {
        let bytes = header(11, FrameType::Data as u8, 0, 1);
        assert!(matches!(decode_all(&bytes), Err(ProtocolError::Length(11))));
    }

    #[test]
    fn decode_rejects_a_length_over_max_frame() {
        let bytes = (MAX_FRAME + 1).to_be_bytes();
        let error = decode_all(&bytes).unwrap_err();
        assert!(matches!(error, ProtocolError::Length(len) if len == MAX_FRAME + 1));
    }

    #[test]
    fn a_declared_length_reserves_nothing_before_its_bytes_arrive() {
        let mut buf = BytesMut::from(&header(MAX_FRAME, FrameType::Hello as u8, 0, 0)[..]);
        assert!(decode(&mut buf, MAX_FRAME).unwrap().is_none());
        assert!(
            buf.capacity() < 64 * 1024,
            "reserved {} bytes",
            buf.capacity()
        );
    }

    #[test]
    fn decode_rejects_session_frames_with_session_zero() {
        let session_frames = [
            FrameType::Data,
            FrameType::SessionOpen,
            FrameType::SessionClose,
            FrameType::SessionTransfer,
        ];
        for frame_type in session_frames {
            let bytes = header(12, frame_type as u8, 0, 0);
            let decoded = decode_all(&bytes);
            assert!(
                matches!(decoded, Err(ProtocolError::ZeroSession)),
                "{frame_type:?}"
            );
        }
        let mut fanout = header(18, FrameType::DataFanout as u8, 0, 0);
        fanout.extend_from_slice(&[0, 1, 0, 0, 0, 0]);
        assert!(matches!(
            decode_all(&fanout),
            Err(ProtocolError::ZeroSession)
        ));
    }

    #[test]
    fn decode_rejects_an_empty_fanout() {
        let mut bytes = header(14, FrameType::DataFanout as u8, 0, 0);
        bytes.extend_from_slice(&[0, 0]);
        assert!(matches!(
            decode_all(&bytes),
            Err(ProtocolError::EmptyFanout)
        ));
    }

    #[test]
    fn decode_waits_for_a_whole_frame() {
        let bytes = encoded(&every_frame()[4]);
        let mut partial = BytesMut::from(&bytes[..bytes.len() - 1]);
        assert_eq!(decode(&mut partial, MAX_FRAME).unwrap(), None);
        assert_eq!(partial.len(), bytes.len() - 1);
    }
}
