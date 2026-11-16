use crate::pad::{PAD_LEN, XorPad};

const STATE_LEN: usize = 312;
const SHIFT: usize = 156;
const MATRIX_A: u64 = 0xB502_6F5A_A966_19E9;
const UPPER_MASK: u64 = 0xFFFF_FFFF_8000_0000;
const LOWER_MASK: u64 = 0x7FFF_FFFF;

/// std::mt19937_64; must match the C++ engine bit for bit.
pub struct Mt19937_64 {
    state: [u64; STATE_LEN],
    index: usize,
}

impl Mt19937_64 {
    pub fn new(seed: u64) -> Self {
        let mut state = [0u64; STATE_LEN];
        state[0] = seed;
        for i in 1..STATE_LEN {
            let previous = state[i - 1];
            state[i] = 6364136223846793005u64
                .wrapping_mul(previous ^ (previous >> 62))
                .wrapping_add(i as u64);
        }
        Self {
            state,
            index: STATE_LEN,
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        if self.index >= STATE_LEN {
            self.twist();
        }
        let mut x = self.state[self.index];
        self.index += 1;

        x ^= (x >> 29) & 0x5555_5555_5555_5555;
        x ^= (x << 17) & 0x71D6_7FFF_EDA6_0000;
        x ^= (x << 37) & 0xFFF7_EEE0_0000_0000;
        x ^ (x >> 43)
    }

    fn twist(&mut self) {
        for i in 0..STATE_LEN {
            let x = (self.state[i] & UPPER_MASK) | (self.state[(i + 1) % STATE_LEN] & LOWER_MASK);
            let mut next = x >> 1;
            if x & 1 == 1 {
                next ^= MATRIX_A;
            }
            self.state[i] = self.state[(i + SHIFT) % STATE_LEN] ^ next;
        }
        self.index = 0;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ClientSeed(pub u64);

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ServerSeed(pub u64);

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SessionSeed(pub u64);

impl ServerSeed {
    pub fn random() -> Self {
        Self(rand::random())
    }
}

impl SessionSeed {
    pub const fn combine(client: ClientSeed, server: ServerSeed) -> Self {
        Self(client.0 ^ server.0)
    }

    /// The seed when the client sent no RSA key id: the server seed goes out in the clear.
    pub const fn plain(server: ServerSeed) -> Self {
        Self(server.0)
    }
}

/// The pad both sides switch to after `GetPlayerTokenRsp`.
pub fn session_pad(seed: SessionSeed) -> XorPad {
    let mut outer = Mt19937_64::new(seed.0);
    let mut mt = Mt19937_64::new(outer.next_u64());
    mt.next_u64();

    let mut pad = [0u8; PAD_LEN];
    for word in pad.as_chunks_mut::<8>().0 {
        *word = mt.next_u64().to_be_bytes();
    }
    XorPad::from_bytes(pad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_pad_is_big_endian() {
        let mut outer = Mt19937_64::new(42);
        let mut inner = Mt19937_64::new(outer.next_u64());
        inner.next_u64();
        let first_word = inner.next_u64();

        let pad = session_pad(SessionSeed(42));
        assert_eq!(pad.as_bytes()[..8], first_word.to_be_bytes());
    }

    #[test]
    fn session_seed_combines_client_and_server_by_xor() {
        let session = SessionSeed::combine(ClientSeed(0xF0F0), ServerSeed(0x0FF0));
        assert!(session == SessionSeed(0xFF00));
        assert!(SessionSeed::plain(ServerSeed(7)) == SessionSeed(7));
    }
}
