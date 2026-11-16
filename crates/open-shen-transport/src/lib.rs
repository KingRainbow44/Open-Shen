//! The message broker's backend-independent half: identities, subjects, envelope, typed routes.

mod config;
mod envelope;
mod identity;
pub mod proto;
mod router;
mod subject;
mod typed;

pub use config::{BackendConfig, BrokerConfig, HubAddress, HubAddressError, HubConfig};
pub use envelope::{Context, EnvelopeError, ReplyStatus, Sender, TraceId};
pub use identity::{Identity, IdentityError, Incarnation, Region, Scope, ServerId, ServiceKind};
pub use subject::{Delivery, QueueGroup, Subject, SubjectError, SubjectParts};
pub use typed::{
    InstanceRpc, InstanceTopic, PartitionRpc, PartitionTopic, Route, Rpc, Topic, TopicRoute,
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
