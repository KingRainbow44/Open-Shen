//! The message broker: identities, subjects, envelope, typed routes and the backends.

pub mod admin;
mod broker;
pub mod catalogue;
mod client_core;
mod config;
mod envelope;
mod error;
mod hotfix;
pub mod hub;
mod identity;
mod in_process;
mod incoming;
mod metrics;
pub mod multi;
#[cfg(feature = "nats")]
mod nats;
mod payload;
mod presence;
pub mod proto;
mod region_clock;
mod router;
mod settings;
mod subject;
mod ticket;
pub mod tunnel;
mod typed;

pub use broker::Broker;
#[cfg(feature = "nats")]
pub use config::NatsConfig;
pub use config::{BackendConfig, BrokerConfig, HubAddress, HubAddressError, HubConfig};
pub use envelope::{Context, EnvelopeError, ReplyStatus, Sender, TraceId};
pub use error::{BackendError, BrokerError};
pub use hotfix::{HotfixConfig, ResVersionConfigToml, check_hotfix, hotfix_for};
pub use identity::{Identity, IdentityError, Incarnation, Region, Scope, ServerId, ServiceKind};
pub use in_process::InProcessBus;
pub use incoming::{FailStatus, Incoming, Request, Responder, Service, Subscription};
pub use payload::GamePayloadError;
pub use presence::{Load, LoadReport, Presence, PresenceEvent, ServerState};
pub use region_clock::{ClockOffset, follow_clock};
pub use settings::{
    ClockSetting, MAINTENANCE_PREFIX, SettingStamp, StopServerWindow, clock_key, maintenance_key,
};
pub use subject::{Delivery, QueueGroup, Subject, SubjectError, SubjectParts};
pub use ticket::{GateTicket, TicketError};
pub use typed::{
    InstanceRpc, InstanceTopic, KindRpc, PartitionRpc, PartitionTopic, Route, Rpc, Topic,
    TopicRoute,
};

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn schema_matches_the_lock_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/schema.lock");
        open_shen_protobuf_compiler::lock::check(&path, super::proto::SCHEMA_LOCK);
    }
}
