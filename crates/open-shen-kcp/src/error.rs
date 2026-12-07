use crate::server::Conv;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KcpError {
    #[error("no session with conv {0:?}")]
    UnknownConv(Conv),
    #[error("message of {len} bytes exceeds the {max} byte KCP limit")]
    MessageTooLarge { len: usize, max: usize },
    #[error("empty message")]
    EmptyMessage,
}

/// Why a whole inbound datagram, or one segment of it, was dropped.
///
/// Only ever a counter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    TooShort,
    UnknownHandshake,
    UnknownConv,
    PeerMismatch,
    TokenMismatch,
    FormUndecided,
    BadLength,
    CheckCode, // a push with a wrong non-zero check word, skipped alone
    UnsupportedCmd,
    OutsideWindow, // a push at or past `rcv_nxt + receive_window`, skipped alone
    PushTooLong,   // a push over the mss with `cap_push_length` on, skipped alone
}

impl Rejection {
    pub const ALL: [Self; 11] = [
        Self::TooShort,
        Self::UnknownHandshake,
        Self::UnknownConv,
        Self::PeerMismatch,
        Self::TokenMismatch,
        Self::FormUndecided,
        Self::BadLength,
        Self::CheckCode,
        Self::UnsupportedCmd,
        Self::OutsideWindow,
        Self::PushTooLong,
    ];
}
