//! Runs Open Shen server plugins: WebAssembly components of the `open-shen:plugin` world.

mod bindings;
mod engine;
#[cfg(any(test, feature = "fixtures"))]
pub mod fixtures;
#[cfg(test)]
mod guest_files;
mod host;
mod imports;
mod instance;
mod plugin;
#[cfg(test)]
mod testing;

/// The `open-shen:plugin` types, as `bindgen!` generates them from the SDK's WIT.
pub mod wit {
    pub use crate::bindings::open_shen::plugin::*;
    pub use crate::bindings::{Plugin, PluginPre};
}

pub use engine::sandbox::SandboxError;
pub use host::admin::ReloadError;
pub use host::admit::admit;
pub use host::console::{ConsoleCommand, run_console};
pub use host::overlay::{OVERLAY_DIR, overlays};
pub use host::{LoadError, PluginHost};
pub use imports::game::{ADMIN_OP, GameImports, Reach, install_game_imports};
pub use imports::messages::{ToWorld, WorldPost};
pub use imports::op::{op_answer, op_error, routed_request, stays_with_player};
pub use imports::packets::{
    Hooked, Kept, KindSet, PacketHooks, Refused, is_denied, kind_of, name_of, runs_commands,
};
pub use imports::routes::{HTTP_TIMEOUT, HttpError, MAX_REQUEST_BODY, MAX_RESPONSE_BODY};
pub use instance::service::{ServiceHandle, ServiceStopped, timer_delay};
pub use instance::session::{Sent, SessionRef};
pub use instance::state::InstanceState;
pub use instance::thread::ThreadInstance;
pub use instance::{CallError, Clock, FaultKind, PluginInstance};
pub use plugin::capability::{Capabilities, CapabilityError};
pub use plugin::log::printable;
pub use plugin::manifest::{
    ApiVersion, COMPONENT_FILE, InstanceMode, MANIFEST_FILE, Manifest, ManifestError, PluginId,
};
pub use plugin::registrations::{PacketHook, Registrations};
pub use plugin::series::DEFERRED_DROPPED;
pub use plugin::{Code, LoadedPlugin, PluginState};
