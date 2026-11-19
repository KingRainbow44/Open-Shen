//! The region's node: server registry, online and home maps, login arbitration.

mod chooser;
mod config;
mod epoch;
mod homes;
mod metrics;
mod online;
mod registry;
mod service;
mod store;

pub use config::{NodeConfig, load_config};
pub use epoch::{EpochClock, HomeEpoch, LoginEpoch};
pub use homes::{HomeClaim, HomeEntry};
pub use online::{
    CommitRefusal, HoldRefusal, LoginGrant, LoginIntent, LoginRefusal, MAX_HOLD, PendingLogin,
    PlayerEntry, PlayerState, ReportedState, StatusUpdate,
};
pub use registry::{
    CommandMatch, HeartbeatOutcome, RegisteredCommand, ServerRecord, ServerRegistry,
};
pub use service::{NodeError, run};
pub use store::{
    AnnouncedHome, AnnouncedPlayer, DownReason, GameCount, Mode, NodeStore, OnlineCount,
    ReannounceOutcome, StoreChange, StoreConfig,
};
