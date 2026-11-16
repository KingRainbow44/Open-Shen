//! The client's KCP variant as a sans-IO server: handshake frames, ARQ and the session table.

mod handshake;
mod server;

pub use handshake::{CONNECT_DATA, HANDSHAKE_LEN, Handshake};
pub use server::{Conv, Token};
