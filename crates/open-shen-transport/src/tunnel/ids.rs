use std::num::NonZeroU32;

use crate::address::identity::ServerId;

pub use open_shen_types::{ClientSeq, CloseReason};

/// Allocated by the gate, unique per gate incarnation, never 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SessionId(NonZeroU32);

impl SessionId {
    pub const fn new(value: u32) -> Option<Self> {
        match NonZeroU32::new(value) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

/// What a game server keys a session by: two gates can both have session 7.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SessionKey {
    pub gate: ServerId,
    pub session: SessionId,
}
