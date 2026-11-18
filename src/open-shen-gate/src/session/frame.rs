use open_shen_proto::CmdId;

use crate::config::LimitsConfig;

pub(crate) const HEAD_MAGIC: u16 = 0x4567;
pub(crate) const TAIL_MAGIC: u16 = 0x89AB;
/// Head magic, cmd id, head length, body length, then the tail magic.
pub(crate) const FRAME_OVERHEAD: usize = 12;

/// One client frame: big-endian magic, cmd id, `u16` head and `u32` body lengths, then the bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Frame<'a> {
    pub cmd_id: CmdId,
    pub head: &'a [u8],
    pub body: &'a [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum FrameError {
    #[error("{0} bytes, under the 12 byte frame")]
    TooShort(usize),
    #[error("head magic {0:#06x}")]
    HeadMagic(u16),
    #[error("tail magic {0:#06x}")]
    TailMagic(u16),
    #[error("lengths declare {declared} bytes, message has {actual}")]
    Length { declared: u64, actual: usize },
    #[error("head of {0} bytes over the limit")]
    HeadTooLarge(u16),
}

impl<'a> Frame<'a> {
    /// One KCP message is exactly one frame; trailing bytes are a `Length` error.
    pub fn parse(message: &'a [u8], limits: &LimitsConfig) -> Result<Self, FrameError> {
        if message.len() < FRAME_OVERHEAD {
            return Err(FrameError::TooShort(message.len()));
        }
        let word = |at: usize| u16::from_be_bytes([message[at], message[at + 1]]);
        let head_magic = word(0);
        if head_magic != HEAD_MAGIC {
            return Err(FrameError::HeadMagic(head_magic));
        }
        let head_len = word(4);
        if usize::from(head_len) > limits.max_head_bytes {
            return Err(FrameError::HeadTooLarge(head_len));
        }
        let body_len = u32::from_be_bytes([message[6], message[7], message[8], message[9]]);
        // u64: a u32 body length plus the rest wraps a 32-bit usize.
        let declared = FRAME_OVERHEAD as u64 + u64::from(head_len) + u64::from(body_len);
        if declared != message.len() as u64 {
            return Err(FrameError::Length {
                declared,
                actual: message.len(),
            });
        }
        let tail_magic = word(message.len() - 2);
        if tail_magic != TAIL_MAGIC {
            return Err(FrameError::TailMagic(tail_magic));
        }
        let (head, rest) = message[10..message.len() - 2].split_at(usize::from(head_len));
        Ok(Self {
            cmd_id: CmdId(word(2)),
            head,
            body: rest,
        })
    }
}

/// `head` must fit a `u16` and `body` a `u32`; the encoders never come near either.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "only `Outbound` writes frames outside tests")
)]
pub(crate) fn write_frame(cmd_id: CmdId, head: &[u8], body: &[u8], out: &mut Vec<u8>) {
    let head_len = u16::try_from(head.len()).expect("a PacketHead is a few dozen bytes");
    let body_len = u32::try_from(body.len()).expect("KCP caps a message far below 4 GiB");
    out.reserve(FRAME_OVERHEAD + head.len() + body.len());
    out.extend_from_slice(&HEAD_MAGIC.to_be_bytes());
    out.extend_from_slice(&cmd_id.0.to_be_bytes());
    out.extend_from_slice(&head_len.to_be_bytes());
    out.extend_from_slice(&body_len.to_be_bytes());
    out.extend_from_slice(head);
    out.extend_from_slice(body);
    out.extend_from_slice(&TAIL_MAGIC.to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOLDEN: [u8; 14] = [
        0x45, 0x67, 0x67, 0xed, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x08, 0x01, 0x89, 0xab,
    ];

    fn limits() -> LimitsConfig {
        LimitsConfig::default()
    }

    #[test]
    fn frame_golden_bytes_parse_and_write() {
        let frame = Frame::parse(&GOLDEN, &limits()).unwrap();
        assert_eq!(frame.cmd_id, CmdId(26605));
        assert_eq!(frame.head, b"");
        assert_eq!(frame.body, [0x08, 0x01]);
        let mut out = Vec::new();
        write_frame(frame.cmd_id, frame.head, frame.body, &mut out);
        assert_eq!(out, GOLDEN);
    }

    #[test]
    fn a_frame_with_a_head_round_trips() {
        let mut out = Vec::new();
        write_frame(CmdId(7), &[1, 2, 3], &[4, 5], &mut out);
        let frame = Frame::parse(&out, &limits()).unwrap();
        assert_eq!(
            (frame.cmd_id, frame.head, frame.body),
            (CmdId(7), &[1, 2, 3][..], &[4, 5][..])
        );
    }

    #[test]
    fn parse_rejects_a_bad_head_magic() {
        let mut bytes = GOLDEN;
        bytes[0] = 0x46;
        assert_eq!(
            Frame::parse(&bytes, &limits()),
            Err(FrameError::HeadMagic(0x4667))
        );
    }

    #[test]
    fn parse_rejects_a_bad_tail_magic() {
        let mut bytes = GOLDEN;
        bytes[13] = 0xac;
        assert_eq!(
            Frame::parse(&bytes, &limits()),
            Err(FrameError::TailMagic(0x89ac))
        );
    }

    #[test]
    fn parse_rejects_trailing_bytes() {
        let mut bytes = GOLDEN.to_vec();
        bytes.push(0);
        let error = FrameError::Length {
            declared: 14,
            actual: 15,
        };
        assert_eq!(Frame::parse(&bytes, &limits()), Err(error));
    }

    #[test]
    fn parse_rejects_a_frame_shorter_than_its_lengths() {
        let mut bytes = GOLDEN;
        bytes[9] = 0x03;
        let error = FrameError::Length {
            declared: 15,
            actual: 14,
        };
        assert_eq!(Frame::parse(&bytes, &limits()), Err(error));
    }

    #[test]
    fn the_largest_body_length_is_a_length_error_not_an_overflow() {
        let mut bytes = GOLDEN;
        bytes[6..10].copy_from_slice(&u32::MAX.to_be_bytes());
        let error = FrameError::Length {
            declared: 12 + u64::from(u32::MAX),
            actual: 14,
        };
        assert_eq!(Frame::parse(&bytes, &limits()), Err(error));
    }

    #[test]
    fn parse_rejects_a_head_over_the_limit() {
        let mut out = Vec::new();
        write_frame(CmdId(7), &[0; 1025], &[], &mut out);
        assert_eq!(
            Frame::parse(&out, &limits()),
            Err(FrameError::HeadTooLarge(1025))
        );
    }

    #[test]
    fn parse_rejects_a_message_under_twelve_bytes() {
        assert_eq!(
            Frame::parse(&GOLDEN[..11], &limits()),
            Err(FrameError::TooShort(11))
        );
    }
}
