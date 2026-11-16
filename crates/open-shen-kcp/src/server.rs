use std::num::NonZeroU32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Conv(NonZeroU32);

impl Conv {
    pub const fn new(raw: u32) -> Option<Self> {
        match NonZeroU32::new(raw) {
            Some(conv) => Some(Self(conv)),
            None => None,
        }
    }

    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

/// Never 0 once established: a zero connect token is replaced by a random one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token(u32);

impl Token {
    pub const fn new(raw: u32) -> Option<Self> {
        match raw {
            0 => None,
            _ => Some(Self(raw)),
        }
    }

    pub const fn get(self) -> u32 {
        self.0
    }
}
