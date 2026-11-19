//! The socket hub: one router per host that every server reaches over a Unix or TCP socket.

mod auth;
mod client;
mod frame;
pub(crate) mod server;

use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;

pub use auth::HubSecret;
pub(crate) use client::HubClient;
pub use frame::{FrameError, HubErrCode};
pub use server::{HubHandle, serve_hub};

#[derive(Debug, thiserror::Error)]
pub enum HubError {
    #[error("bind {address}: {source}")]
    Bind {
        address: String,
        #[source]
        source: io::Error,
    },
    #[error("another hub is listening on {0}")]
    AddressInUse(String),
    #[error("hub on tcp {0} needs broker.hub.secret_file")]
    SecretRequired(SocketAddr),
    #[error("hub secret {path}: {source}")]
    Secret {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("hub secret is {0} bytes, under the 32 byte minimum")]
    WeakSecret(usize),
    #[error("hub could not prove it holds the shared secret")]
    HubUnauthenticated,
    #[error("hub answered with incarnation 0")]
    ZeroIncarnation,
    #[error("frame: {0}")]
    Frame(#[from] FrameError),
    #[error("hub refused the connection: {code:?}: {text}")]
    Refused { code: HubErrCode, text: String },
    #[error("io: {0}")]
    Io(#[from] io::Error),
}
