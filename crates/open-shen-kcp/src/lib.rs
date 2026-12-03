//! The client's KCP variant as a sans-IO server: handshake frames, ARQ and the session table.

mod clock;
mod config;
mod control;
mod error;
mod handshake;
mod segment;
mod server;

pub use config::KcpConfig;
pub use control::Control;
pub use error::{KcpError, Rejection};
pub use handshake::{CONNECT_DATA, HANDSHAKE_LEN, Handshake};
pub use segment::{Command, HeaderForm};
pub use server::{Accepting, CloseCause, Conv, KcpEvent, KcpServer, SessionStats, Token, Transmit};
