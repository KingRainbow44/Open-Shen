use xxhash_rust::xxh3::xxh3_64;

use crate::error::Rejection;

const PLAIN_HEADER_LEN: usize = 28;
const CHECK_LEN: usize = 4;
const CONV_OFFSET: usize = 0;
const TOKEN_OFFSET: usize = 4;
const CMD_OFFSET: usize = 8;
const FRG_OFFSET: usize = 9;
const WND_OFFSET: usize = 10;
const TS_OFFSET: usize = 12;
const SN_OFFSET: usize = 16;
const UNA_OFFSET: usize = 20;
const LEN_OFFSET: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderForm {
    Plain,   // 28 bytes; Grasscutter-era clients
    Checked, // 32 bytes; 7.x clients (Starlight KCP_HYV_V1, AstaPS byte_check_code)
}

impl HeaderForm {
    pub(crate) const fn header_len(self) -> usize {
        match self {
            Self::Plain => PLAIN_HEADER_LEN,
            Self::Checked => PLAIN_HEADER_LEN + CHECK_LEN,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Command {
    Push = 81,
    Ack = 82,
    WindowAsk = 83,
    WindowTell = 84,
}

impl Command {
    const fn from_u8(raw: u8) -> Option<Self> {
        Some(match raw {
            81 => Self::Push,
            82 => Self::Ack,
            83 => Self::WindowAsk,
            84 => Self::WindowTell,
            _ => return None,
        })
    }
}

/// One segment's header; `len` and the check word come from the data on encode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SegmentHeader {
    pub conv: u32,
    pub token: u32,
    pub cmd: Command,
    pub frg: u8,
    pub wnd: u16,
    pub ts: u32,
    pub sn: u32,
    pub una: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Decoded<'a> {
    pub header: SegmentHeader,
    pub check: u32, // 0 in the plain form
    pub data: &'a [u8],
}

impl SegmentHeader {
    /// Pushes carry `check_code(data)` in the checked form, every other command carries 0.
    pub(crate) fn encode(&self, form: HeaderForm, data: &[u8], out: &mut Vec<u8>) {
        out.extend_from_slice(&self.conv.to_le_bytes());
        out.extend_from_slice(&self.token.to_le_bytes());
        out.extend_from_slice(&[self.cmd as u8, self.frg]);
        out.extend_from_slice(&self.wnd.to_le_bytes());
        out.extend_from_slice(&self.ts.to_le_bytes());
        out.extend_from_slice(&self.sn.to_le_bytes());
        out.extend_from_slice(&self.una.to_le_bytes());
        let len = u32::try_from(data.len()).expect("segment data is at most one mss");
        out.extend_from_slice(&len.to_le_bytes());
        if form == HeaderForm::Checked {
            let check = match self.cmd {
                Command::Push => check_code(data),
                _ => 0,
            };
            out.extend_from_slice(&check.to_le_bytes());
        }
        out.extend_from_slice(data);
    }
}

/// Splits the first segment off `bytes`, returning it and whatever follows it.
pub(crate) fn decode(bytes: &[u8], form: HeaderForm) -> Result<(Decoded<'_>, &[u8]), Rejection> {
    let (head, body) = bytes
        .split_at_checked(form.header_len())
        .ok_or(Rejection::BadLength)?;
    let word = |offset: usize| read_u32(head, offset).expect("header length checked above");
    let cmd = Command::from_u8(head[CMD_OFFSET]).ok_or(Rejection::UnsupportedCmd)?;
    let len = usize::try_from(word(LEN_OFFSET)).map_err(|_| Rejection::BadLength)?;
    let (data, rest) = body.split_at_checked(len).ok_or(Rejection::BadLength)?;
    let header = SegmentHeader {
        conv: word(CONV_OFFSET),
        token: word(TOKEN_OFFSET),
        cmd,
        frg: head[FRG_OFFSET],
        wnd: u16::from_le_bytes([head[WND_OFFSET], head[WND_OFFSET + 1]]),
        ts: word(TS_OFFSET),
        sn: word(SN_OFFSET),
        una: word(UNA_OFFSET),
    };
    let check = match form {
        HeaderForm::Plain => 0,
        HeaderForm::Checked => word(PLAIN_HEADER_LEN),
    };
    Ok((
        Decoded {
            header,
            check,
            data,
        },
        rest,
    ))
}

pub(crate) fn conv_of(datagram: &[u8]) -> Option<u32> {
    read_u32(datagram, CONV_OFFSET)
}

pub(crate) fn check_code(data: &[u8]) -> u32 {
    xxh3_64(data) as u32
}

/// Reads the form off a session's first datagram, as Starlight's `DetermineKcpVersion` does.
pub(crate) fn detect_form(datagram: &[u8]) -> Option<HeaderForm> {
    let conv = conv_of(datagram)?;
    let len = read_u32(datagram, LEN_OFFSET)? as usize;
    let rest = datagram.len().checked_sub(PLAIN_HEADER_LEN)?;
    if len > rest {
        return None;
    }
    if rest == len {
        return Some(HeaderForm::Plain);
    }
    if rest == len + CHECK_LEN {
        return Some(HeaderForm::Checked);
    }
    let after_plain = PLAIN_HEADER_LEN + len;
    if read_u32(datagram, after_plain + CHECK_LEN) == Some(conv) {
        return Some(HeaderForm::Checked);
    }
    if read_u32(datagram, after_plain) == Some(conv) {
        return Some(HeaderForm::Plain);
    }
    None
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let word = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes(word.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHECKED: [u8; 37] = [
        0x04, 0x03, 0x02, 0x01, 0x0d, 0x0c, 0x0b, 0x0a, 0x51, 0x00, 0x00, 0x01, 0xe8, 0x03, 0x00,
        0x00, 0x07, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0xfd, 0xdc,
        0x62, 0x5c, 0x68, 0x65, 0x6c, 0x6c, 0x6f,
    ];
    const CONV: u32 = 0x0102_0304;

    fn header(cmd: Command) -> SegmentHeader {
        SegmentHeader {
            conv: CONV,
            token: 0x0a0b_0c0d,
            cmd,
            frg: 0,
            wnd: 256,
            ts: 1000,
            sn: 7,
            una: 3,
        }
    }

    fn plain_golden() -> Vec<u8> {
        [&CHECKED[..28], &CHECKED[32..]].concat()
    }

    fn encoded(cmd: Command, form: HeaderForm, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        header(cmd).encode(form, data, &mut out);
        out
    }

    #[test]
    fn checked_push_segment_matches_the_golden_bytes() {
        assert_eq!(
            encoded(Command::Push, HeaderForm::Checked, b"hello"),
            CHECKED
        );
        let (decoded, rest) = decode(&CHECKED, HeaderForm::Checked).unwrap();
        let expected = Decoded {
            header: header(Command::Push),
            check: 0x5c62_dcfd,
            data: b"hello",
        };
        assert_eq!((decoded, rest), (expected, &[][..]));
    }

    #[test]
    fn plain_push_segment_matches_the_golden_bytes_without_the_check_word() {
        let plain = plain_golden();
        assert_eq!(encoded(Command::Push, HeaderForm::Plain, b"hello"), plain);
        let (decoded, rest) = decode(&plain, HeaderForm::Plain).unwrap();
        let expected = Decoded {
            header: header(Command::Push),
            check: 0,
            data: b"hello",
        };
        assert_eq!((decoded, rest), (expected, &[][..]));
    }

    #[test]
    fn ack_segments_carry_a_zero_check_word() {
        for cmd in [Command::Ack, Command::WindowAsk, Command::WindowTell] {
            let bytes = encoded(cmd, HeaderForm::Checked, &[]);
            assert_eq!(bytes.len(), 32);
            assert_eq!(bytes[28..], [0; 4]);
        }
    }

    #[test]
    fn check_code_is_the_low_word_of_xxh3() {
        assert_eq!(check_code(b"hello"), 0x5c62_dcfd);
        assert_eq!(check_code(&[]), 0x38d3_94c2);
    }

    #[test]
    fn form_detection_picks_checked_for_a_single_checked_segment() {
        assert_eq!(detect_form(&CHECKED), Some(HeaderForm::Checked));
    }

    #[test]
    fn form_detection_picks_plain_for_a_single_plain_segment() {
        assert_eq!(detect_form(&plain_golden()), Some(HeaderForm::Plain));
    }

    #[test]
    fn form_detection_uses_the_next_segments_conv_when_lengths_are_ambiguous() {
        let checked = [
            encoded(Command::Ack, HeaderForm::Checked, &[]),
            encoded(Command::Push, HeaderForm::Checked, b"hello"),
        ]
        .concat();
        assert_eq!(detect_form(&checked), Some(HeaderForm::Checked));

        let plain = [
            encoded(Command::Ack, HeaderForm::Plain, &[]),
            encoded(Command::Push, HeaderForm::Plain, b"hello"),
        ]
        .concat();
        assert_eq!(detect_form(&plain), Some(HeaderForm::Plain));
    }

    #[test]
    fn undecidable_datagram_leaves_the_form_unset() {
        let mut junk = CHECKED.to_vec();
        junk.extend_from_slice(&[0xee; 9]);
        assert_eq!(detect_form(&junk), None);
        assert_eq!(detect_form(&CHECKED[..30]), None);
    }

    #[test]
    fn segment_longer_than_its_datagram_is_rejected() {
        assert_eq!(
            decode(&CHECKED[..36], HeaderForm::Checked),
            Err(Rejection::BadLength)
        );
        assert_eq!(
            decode(&CHECKED[..31], HeaderForm::Checked),
            Err(Rejection::BadLength)
        );
    }

    #[test]
    fn unknown_command_is_rejected() {
        let mut bytes = CHECKED;
        bytes[8] = 80;
        assert_eq!(
            decode(&bytes, HeaderForm::Checked),
            Err(Rejection::UnsupportedCmd)
        );
    }
}
