//! Runs Open Shen server plugins: WebAssembly components of the `open-shen:plugin` world.

mod admin;
mod admit;
mod bindings;
mod breaker;
mod cache;
mod capability;
mod console;
mod engine;
#[cfg(any(test, feature = "fixtures"))]
pub mod fixtures;
mod game;
#[cfg(test)]
mod guest_files;
mod host;
mod instance;
mod kv;
mod link;
mod log;
mod manifest;
mod messages;
mod op;
mod overlay;
mod packets;
mod peers;
mod plugin;
mod registrations;
mod role;
mod routes;
mod sandbox;
mod scripts;
mod series;
mod service;
mod session;
mod state;
mod store;
#[cfg(test)]
mod testing;
mod thread;
mod unsupported;
mod wasi_io;

/// The `open-shen:plugin` types, as `bindgen!` generates them from the SDK's WIT.
pub mod wit {
    pub use crate::bindings::open_shen::plugin::*;
    pub use crate::bindings::{Plugin, PluginPre};
}

pub use admin::ReloadError;
pub use admit::admit;
pub use capability::{Capabilities, CapabilityError};
pub use console::{ConsoleCommand, run_console};
pub use game::{ADMIN_OP, GameImports, Reach, install_game_imports};
pub use host::{LoadError, PluginHost};
pub use instance::{CallError, Clock, FaultKind, PluginInstance};
pub use log::printable;
pub use manifest::{
    ApiVersion, COMPONENT_FILE, InstanceMode, MANIFEST_FILE, Manifest, ManifestError, PluginId,
};
pub use messages::{ToWorld, WorldPost};
pub use op::{op_answer, op_error, routed_request, stays_with_player};
pub use overlay::{OVERLAY_DIR, overlays};
pub use packets::{
    Hooked, Kept, KindSet, PacketHooks, Refused, is_denied, kind_of, name_of, runs_commands,
};
pub use plugin::{Code, LoadedPlugin, PluginState};
pub use registrations::{PacketHook, Registrations};
pub use routes::{HTTP_TIMEOUT, HttpError, MAX_REQUEST_BODY, MAX_RESPONSE_BODY};
pub use sandbox::SandboxError;
pub use series::DEFERRED_DROPPED;
pub use service::{ServiceHandle, ServiceStopped, timer_delay};
pub use session::{Sent, SessionRef};
pub use state::InstanceState;
pub use thread::ThreadInstance;
