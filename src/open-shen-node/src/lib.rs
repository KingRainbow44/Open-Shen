//! The region's node: server registry, online and home maps, login arbitration.

mod config;
mod metrics;
#[cfg(feature = "plugins")]
mod plugin;
mod service;
mod store;

pub use config::{NodeConfig, load_config};
pub use service::{NodeError, run};
pub use store::epoch::{EpochClock, HomeEpoch, LoginEpoch};
pub use store::homes::{HomeClaim, HomeEntry};
pub use store::online::{
    CommitRefusal, HoldRefusal, LoginGrant, LoginIntent, LoginRefusal, MAX_HOLD, PendingLogin,
    PlayerEntry, PlayerState, ReportedState, StatusUpdate,
};
pub use store::registry::{
    CommandListing, CommandMatch, HeartbeatOutcome, RegisteredCommand, ServerRecord, ServerRegistry,
};
pub use store::{
    AnnouncedHome, AnnouncedPlayer, DownReason, GameCount, Mode, NodeStore, OnlineCount,
    ReannounceOutcome, StoreChange, StoreConfig,
};
