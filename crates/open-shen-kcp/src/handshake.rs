use crate::server::{Conv, Token};

pub const HANDSHAKE_LEN: usize = 20;

/// What the client sends in a connect's data word; `Establish` echoes it back.
pub const CONNECT_DATA: u32 = 1_234_567_890;

const CONNECT_MAGIC: (u32, u32) = (0x0000_00ff, 0xffff_ffff);
const ESTABLISH_MAGIC: (u32, u32) = (0x0000_0145, 0x1451_4545);
const DISCONNECT_MAGIC: (u32, u32) = (0x0000_0194, 0x1941_9494);

/// The 20-byte control frames: five big-endian words, head magic, conv, token, data, tail magic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handshake {
    Connect { token: u32, data: u32 },
    Establish { conv: Conv, token: Token, data: u32 },
    Disconnect { conv: u32, token: u32, code: u32 },
}

impl Handshake {
    /// None for an unknown magic pair, and for an establish carrying a zero conv or token.
    pub fn decode(bytes: &[u8; HANDSHAKE_LEN]) -> Option<Self> {
        let mut words = [0; 5];
        for (word, chunk) in words.iter_mut().zip(bytes.as_chunks::<4>().0) {
            *word = u32::from_be_bytes(*chunk);
        }
        let [head, conv, token, data, tail] = words;
        Some(match (head, tail) {
            CONNECT_MAGIC => Self::Connect { token, data },
            ESTABLISH_MAGIC => Self::Establish {
                conv: Conv::new(conv)?,
                token: Token::new(token)?,
                data,
            },
            DISCONNECT_MAGIC => Self::Disconnect {
                conv,
                token,
                code: data,
            },
            _ => return None,
        })
    }

    pub fn encode(&self) -> [u8; HANDSHAKE_LEN] {
        let ((head, tail), conv, token, data) = match *self {
            Self::Connect { token, data } => (CONNECT_MAGIC, 0, token, data),
            Self::Establish { conv, token, data } => {
                (ESTABLISH_MAGIC, conv.get(), token.get(), data)
            }
            Self::Disconnect { conv, token, code } => (DISCONNECT_MAGIC, conv, token, code),
        };
        let mut bytes = [0; HANDSHAKE_LEN];
        for (index, word) in [head, conv, token, data, tail].into_iter().enumerate() {
            bytes[index * 4..][..4].copy_from_slice(&word.to_be_bytes());
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::CloseReason;

    use super::*;

    const CONNECT: [u8; 20] = [
        0x00, 0x00, 0x00, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x49, 0x96, 0x02,
        0xd2, 0xff, 0xff, 0xff, 0xff,
    ];
    const ESTABLISH: [u8; 20] = [
        0x00, 0x00, 0x01, 0x45, 0x01, 0x02, 0x03, 0x04, 0x0a, 0x0b, 0x0c, 0x0d, 0x49, 0x96, 0x02,
        0xd2, 0x14, 0x51, 0x45, 0x45,
    ];
    const DISCONNECT: [u8; 20] = [
        0x00, 0x00, 0x01, 0x94, 0x01, 0x02, 0x03, 0x04, 0x0a, 0x0b, 0x0c, 0x0d, 0x00, 0x00, 0x00,
        0x05, 0x19, 0x41, 0x94, 0x94,
    ];

    #[test]
    fn connect_frame_golden_bytes_decode() {
        let connect = Handshake::Connect {
            token: 0,
            data: CONNECT_DATA,
        };
        assert_eq!(Handshake::decode(&CONNECT), Some(connect));
        assert_eq!(connect.encode(), CONNECT);
    }

    #[test]
    fn establish_frame_golden_bytes_encode() {
        let establish = Handshake::Establish {
            conv: Conv::new(0x0102_0304).unwrap(),
            token: Token::new(0x0a0b_0c0d).unwrap(),
            data: CONNECT_DATA,
        };
        assert_eq!(establish.encode(), ESTABLISH);
        assert_eq!(Handshake::decode(&ESTABLISH), Some(establish));
    }

    #[test]
    fn disconnect_frame_round_trips_its_reason_code() {
        let disconnect = Handshake::Disconnect {
            conv: 0x0102_0304,
            token: 0x0a0b_0c0d,
            code: CloseReason::ServerKick.code(),
        };
        assert_eq!(disconnect.encode(), DISCONNECT);
        assert_eq!(Handshake::decode(&DISCONNECT), Some(disconnect));
    }

    #[test]
    fn unknown_magic_pair_decodes_to_none() {
        let mut swapped = CONNECT;
        swapped[16..].copy_from_slice(&0x1451_4545u32.to_be_bytes());
        assert_eq!(Handshake::decode(&swapped), None);
        assert_eq!(Handshake::decode(&[0; HANDSHAKE_LEN]), None);
    }
}
