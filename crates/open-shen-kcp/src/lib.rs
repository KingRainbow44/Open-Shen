//! The client's KCP variant as a sans-IO server: handshake frames, ARQ and the session table.

mod config;
mod error;
mod frame;
mod server;

pub use config::KcpConfig;
pub use error::{KcpError, Rejection};
pub use frame::handshake::{CONNECT_DATA, HANDSHAKE_LEN, Handshake};
pub use frame::segment::{Command, HeaderForm};
pub use server::control::Control;
pub use server::{
    Accepting, CloseCause, Conv, ConvShard, KcpEvent, KcpServer, SessionStats, Token, Transmit,
    datagram_conv,
};
