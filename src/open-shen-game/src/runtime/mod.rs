//! World tasks, session routing, and the flush from outbox to gate.

mod clock;
mod config;
mod directory;
mod dispatch;
mod flush;
mod guard;
mod input;
#[cfg(test)]
mod input_cost;
mod laps;
mod repeats;
mod sessions;
mod stats;
mod task;
#[cfg(test)]
pub(crate) mod testing;
mod trim;

pub use clock::RuntimeClock;
pub use config::RuntimeConfig;
pub use directory::{
    HomeCall, HomeFact, HomeHosts, InboundError, PendingHomeCalls, RuntimeEnv, WorldDirectory,
    WorldError, WorldHandle, WorldKey, WorldTaskId,
};
pub use input::{InboundPacket, WorldCall, WorldCx, WorldInput, defer};
pub use sessions::{Route, SessionRef, SessionTable, run_tunnel_reader};
pub use stats::WorldStats;

#[cfg(all(test, feature = "plugins"))]
pub(crate) use flush::group as flush_group;
pub(crate) use laps::Laps;
pub(crate) use stats::{describe as describe_metrics, record_tick_period, throttle};
