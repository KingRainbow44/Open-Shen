use std::marker::PhantomData;

use open_shen_protobuf::Message;

use crate::identity::{Scope, ServerId, ServiceKind};
use crate::subject::{Subject, SubjectError};

pub struct Rpc<Q, R> {
    kind: ServiceKind,
    operation: &'static str,
    _types: PhantomData<fn(Q) -> R>,
}

pub struct InstanceRpc<Q, R> {
    kind: ServiceKind,
    operation: &'static str,
    _types: PhantomData<fn(Q) -> R>,
}

/// An instance rpc every regional kind serves; the kind is given per call.
pub struct KindRpc<Q, R> {
    operation: &'static str,
    _types: PhantomData<fn(Q) -> R>,
}

pub struct PartitionRpc<Q, R> {
    kind: ServiceKind,
    operation: &'static str,
    _types: PhantomData<fn(Q) -> R>,
}

pub struct Topic<M> {
    kind: ServiceKind,
    operation: &'static str,
    _types: PhantomData<fn(M)>,
}

pub struct InstanceTopic<M> {
    kind: ServiceKind,
    operation: &'static str,
    _types: PhantomData<fn(M)>,
}

pub struct PartitionTopic<M> {
    kind: ServiceKind,
    operation: &'static str,
    _types: PhantomData<fn(M)>,
}

/// A subject bound to its message types; only `Broker` methods consume it.
pub struct Route<Q, R> {
    pub(crate) subject: Subject,
    _types: PhantomData<fn(Q) -> R>,
}

pub struct TopicRoute<M> {
    pub(crate) subject: Subject,
    _types: PhantomData<fn(M)>,
}

impl<Q, R> Route<Q, R> {
    fn new(subject: Subject) -> Self {
        Self {
            subject,
            _types: PhantomData,
        }
    }
}

impl<M> TopicRoute<M> {
    fn new(subject: Subject) -> Self {
        Self {
            subject,
            _types: PhantomData,
        }
    }
}

fn any_subject(scope: &Scope, kind: ServiceKind, operation: &str) -> Result<Subject, SubjectError> {
    let scope = if kind.is_global() {
        &Scope::Global
    } else {
        scope
    };
    Subject::any(scope, kind, operation)
}

impl<Q: Message, R: Message> Rpc<Q, R> {
    pub const fn new(kind: ServiceKind, operation: &'static str) -> Self {
        Self {
            kind,
            operation,
            _types: PhantomData,
        }
    }

    /// Global kinds ignore the region; a regional kind with `Scope::Global` is an error.
    pub fn to(&self, scope: &Scope) -> Result<Route<Q, R>, SubjectError> {
        any_subject(scope, self.kind, self.operation).map(Route::new)
    }
}

impl<Q: Message, R: Message> InstanceRpc<Q, R> {
    pub const fn new(kind: ServiceKind, operation: &'static str) -> Self {
        Self {
            kind,
            operation,
            _types: PhantomData,
        }
    }

    pub fn to(&self, scope: &Scope, server: ServerId) -> Result<Route<Q, R>, SubjectError> {
        Subject::instance(scope, self.kind, server, self.operation).map(Route::new)
    }
}

impl<Q: Message, R: Message> KindRpc<Q, R> {
    pub const fn new(operation: &'static str) -> Self {
        Self {
            operation,
            _types: PhantomData,
        }
    }

    pub fn to(
        &self,
        scope: &Scope,
        kind: ServiceKind,
        server: ServerId,
    ) -> Result<Route<Q, R>, SubjectError> {
        Subject::instance(scope, kind, server, self.operation).map(Route::new)
    }
}

impl<Q: Message, R: Message> PartitionRpc<Q, R> {
    pub const fn new(kind: ServiceKind, operation: &'static str) -> Self {
        Self {
            kind,
            operation,
            _types: PhantomData,
        }
    }

    pub fn to(&self, scope: &Scope, partition: u16) -> Result<Route<Q, R>, SubjectError> {
        Subject::partition(scope, self.kind, partition, self.operation).map(Route::new)
    }
}

impl<M: Message> Topic<M> {
    pub const fn new(kind: ServiceKind, operation: &'static str) -> Self {
        Self {
            kind,
            operation,
            _types: PhantomData,
        }
    }

    /// Global kinds ignore the region; a regional kind with `Scope::Global` is an error.
    pub fn to(&self, scope: &Scope) -> Result<TopicRoute<M>, SubjectError> {
        any_subject(scope, self.kind, self.operation).map(TopicRoute::new)
    }
}

impl<M: Message> InstanceTopic<M> {
    pub const fn new(kind: ServiceKind, operation: &'static str) -> Self {
        Self {
            kind,
            operation,
            _types: PhantomData,
        }
    }

    pub fn to(&self, scope: &Scope, server: ServerId) -> Result<TopicRoute<M>, SubjectError> {
        Subject::instance(scope, self.kind, server, self.operation).map(TopicRoute::new)
    }
}

impl<M: Message> PartitionTopic<M> {
    pub const fn new(kind: ServiceKind, operation: &'static str) -> Self {
        Self {
            kind,
            operation,
            _types: PhantomData,
        }
    }

    pub fn to(&self, scope: &Scope, partition: u16) -> Result<TopicRoute<M>, SubjectError> {
        Subject::partition(scope, self.kind, partition, self.operation).map(TopicRoute::new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::Region;
    use crate::proto::Envelope;

    const VERIFY: Rpc<Envelope, Envelope> = Rpc::new(ServiceKind::Sdk, "token.verify");
    const LIST: Rpc<Envelope, Envelope> = Rpc::new(ServiceKind::Node, "server.list");
    const OPEN: InstanceRpc<Envelope, Envelope> =
        InstanceRpc::new(ServiceKind::Game, "tunnel.open");
    const SEND: PartitionRpc<Envelope, Envelope> =
        PartitionRpc::new(ServiceKind::Multi, "mail.send");
    const CHANGED: Topic<Envelope> = Topic::new(ServiceKind::Sdk, "account.changed");
    const ANNOUNCE: Topic<Envelope> = Topic::new(ServiceKind::Game, "server.announce");
    const KICK: InstanceTopic<Envelope> = InstanceTopic::new(ServiceKind::Game, "player.kick");
    const BRIEF: PartitionTopic<Envelope> =
        PartitionTopic::new(ServiceKind::Multi, "social.brief.update");

    fn dev() -> Scope {
        Scope::Region(Region::new("dev").unwrap())
    }

    fn id(value: u32) -> ServerId {
        ServerId::new(value).unwrap()
    }

    #[test]
    fn routes_to_a_global_kind_use_the_global_scope_whatever_the_region() {
        for scope in [dev(), Scope::Global] {
            assert_eq!(
                VERIFY.to(&scope).unwrap().subject.as_str(),
                "global.sdk.token.verify"
            );
            assert_eq!(
                CHANGED.to(&scope).unwrap().subject.as_str(),
                "global.sdk.account.changed"
            );
        }
    }

    #[test]
    fn routes_to_a_regional_kind_with_the_global_scope_are_rejected() {
        let error = SubjectError::WrongScope {
            kind: ServiceKind::Node,
            expected: "a region",
        };
        assert_eq!(LIST.to(&Scope::Global).err(), Some(error));
        assert_eq!(
            LIST.to(&dev()).unwrap().subject.as_str(),
            "dev.node.server.list"
        );
        let error = || {
            Some(SubjectError::WrongScope {
                kind: ServiceKind::Game,
                expected: "a region",
            })
        };
        assert_eq!(ANNOUNCE.to(&Scope::Global).err(), error());
        assert_eq!(OPEN.to(&Scope::Global, id(1)).err(), error());
    }

    #[test]
    fn instance_routes_carry_the_server_id() {
        assert_eq!(
            OPEN.to(&dev(), id(4)).unwrap().subject.as_str(),
            "dev.game.4.tunnel.open"
        );
        assert_eq!(
            KICK.to(&dev(), id(4)).unwrap().subject.as_str(),
            "dev.game.4.player.kick"
        );
        let ping: InstanceRpc<Envelope, Envelope> =
            InstanceRpc::new(ServiceKind::Sdk, "server.ping");
        let error = SubjectError::InstanceOfGlobal(ServiceKind::Sdk);
        assert_eq!(ping.to(&Scope::Global, id(1)).err(), Some(error));
    }

    #[test]
    fn ping_routes_take_the_kind_per_call() {
        let ping: KindRpc<Envelope, Envelope> = KindRpc::new("server.ping");
        assert_eq!(
            ping.to(&dev(), ServiceKind::Gate, id(2))
                .unwrap()
                .subject
                .as_str(),
            "dev.gate.2.server.ping"
        );
        assert_eq!(
            ping.to(&dev(), ServiceKind::Multi, id(9))
                .unwrap()
                .subject
                .as_str(),
            "dev.multi.9.server.ping"
        );
        let error = SubjectError::InstanceOfGlobal(ServiceKind::Dispatch);
        let global = ping.to(&Scope::Global, ServiceKind::Dispatch, id(1));
        assert_eq!(global.err(), Some(error));
    }

    #[test]
    fn partition_routes_carry_the_partition() {
        assert_eq!(
            SEND.to(&dev(), 0).unwrap().subject.as_str(),
            "dev.multi.p0.mail.send"
        );
        let brief = BRIEF.to(&dev(), 3).unwrap();
        assert_eq!(brief.subject.as_str(), "dev.multi.p3.social.brief.update");
    }
}
