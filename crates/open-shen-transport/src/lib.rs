//! The message broker: identities, subjects, envelope, typed routes and the backends.

mod address;
pub mod admin;
mod broker;
pub mod catalogue;
mod command_tree;
mod config;
mod error;
mod hotfix;
pub mod hub;
pub mod kv;
mod metrics;
pub mod multi;
pub mod plugin;
mod presence;
// The generator boxes a recursive oneof's default as `Box::new(T::default())`.
#[allow(clippy::box_default)]
pub mod proto;
mod router;
mod settings;
mod styled;
mod ticket;
pub mod tunnel;
mod wire;

pub use address::identity::{
    Identity, IdentityError, Incarnation, Region, Scope, ServerId, ServiceKind,
};
pub use address::subject::{Delivery, QueueGroup, Subject, SubjectError, SubjectParts};
pub use address::typed::{
    InstanceRpc, InstanceTopic, KindRpc, PartitionRpc, PartitionTopic, Route, Rpc, Topic,
    TopicRoute,
};
pub use broker::Broker;
pub use broker::in_process::InProcessBus;
pub use broker::incoming::{FailStatus, Incoming, Request, Responder, Service, Subscription};
pub use command_tree::{CommandTreeError, RowTree};
#[cfg(feature = "nats")]
pub use config::NatsConfig;
pub use config::{BackendConfig, BrokerConfig, HubAddress, HubAddressError, HubConfig};
pub use error::{BackendError, BrokerError};
pub use hotfix::{HotfixConfig, ResVersionConfigToml, check_hotfix, hotfix_for};
pub use presence::{Load, LoadReport, Presence, PresenceEvent, ServerState};
pub use settings::clock::{ClockOffset, follow_clock};
pub use settings::{
    ClockSetting, MAINTENANCE_PREFIX, SettingStamp, StopServerWindow, clock_key, maintenance_key,
};
pub use ticket::{GateTicket, TicketError};
pub use wire::envelope::{Context, EnvelopeError, ReplyStatus, Sender, TraceId};
pub use wire::operator::{NONCE_LEN, OPERATOR_SKEW, OperatorClaim, OperatorKey, OperatorTokenKind};
pub use wire::payload::GamePayloadError;

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn schema_matches_the_lock_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto/schema.lock");
        open_shen_protobuf_compiler::lock::check(&path, super::proto::SCHEMA_LOCK);
    }
}
