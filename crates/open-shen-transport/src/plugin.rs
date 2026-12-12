//! Where server plugin messages go: one server, any server or every server of a kind.

use crate::address::identity::{Identity, Scope, ServerId, ServiceKind};
use crate::address::subject::{Delivery, QueueGroup, Subject, SubjectError};
use crate::address::typed::{Route, TopicRoute};
use crate::proto::{PluginAdminReq, PluginAdminRsp, PluginMessage, PluginReply};

pub const MAX_CHANNEL_BYTES: usize = 64;
pub const MAX_PAYLOAD_BYTES: usize = 64 * 1024;
const MESSAGE_OPERATION: &str = "plugin.msg";
const CAST_OPERATION: &str = "plugin.cast";
const ADMIN_OPERATION: &str = "plugin.admin";
/// The only operations sdk and dispatch serve per instance.
pub(crate) const GLOBAL_INSTANCE_OPERATIONS: [&str; 2] = [MESSAGE_OPERATION, ADMIN_OPERATION];

/// `<scope>.<kind>.<id>.plugin.admin`: admin's calls to one server's plugin host.
///
/// `scope` is admin's region; sdk and dispatch always sit under `global`.
pub fn admin_route(
    scope: &Scope,
    kind: ServiceKind,
    server: ServerId,
) -> Result<Route<PluginAdminReq, PluginAdminRsp>, SubjectError> {
    let scope = if kind.is_global() {
        &Scope::Global
    } else {
        scope
    };

    Subject::instance(scope, kind, server, ADMIN_OPERATION).map(Route::new)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginTarget {
    /// `<scope>.<kind>.<id>.plugin.msg`
    Instance(ServiceKind, ServerId),
    /// `<scope>.<kind>.plugin.msg`, load-balanced over the kind's queue group.
    Any(ServiceKind),
    /// `<scope>.<kind>.plugin.cast`, fanned out to every server of the kind.
    Every(ServiceKind),
}

impl PluginTarget {
    /// The three subjects a server takes plugin messages on.
    pub fn own(identity: &Identity) -> [Self; 3] {
        let kind = identity.kind;

        [
            Self::Instance(kind, identity.id),
            Self::Any(kind),
            Self::Every(kind),
        ]
    }

    pub fn kind(self) -> ServiceKind {
        match self {
            Self::Instance(kind, _) | Self::Any(kind) | Self::Every(kind) => kind,
        }
    }

    /// `scope` is the sender's; sdk and dispatch always sit under `global`.
    pub fn subject(self, scope: &Scope) -> Result<Subject, SubjectError> {
        let scope = if self.kind().is_global() {
            &Scope::Global
        } else {
            scope
        };

        match self {
            Self::Instance(kind, server) => {
                Subject::instance(scope, kind, server, MESSAGE_OPERATION)
            }
            Self::Any(kind) => Subject::any(scope, kind, MESSAGE_OPERATION),
            Self::Every(kind) => Subject::any(scope, kind, CAST_OPERATION),
        }
    }

    /// How the server the target names subscribes to its subject.
    pub fn delivery(self) -> Delivery {
        match self {
            Self::Any(kind) => Delivery::Queue(QueueGroup::service(kind)),
            Self::Instance(..) | Self::Every(_) => Delivery::Fanout,
        }
    }

    pub fn message_route(self, scope: &Scope) -> Result<TopicRoute<PluginMessage>, SubjectError> {
        self.subject(scope).map(TopicRoute::new)
    }

    pub fn request_route(
        self,
        scope: &Scope,
    ) -> Result<Route<PluginMessage, PluginReply>, SubjectError> {
        self.subject(scope).map(Route::new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::address::identity::Region;

    fn dev() -> Scope {
        Scope::Region(Region::new("dev").unwrap())
    }

    fn id(value: u32) -> ServerId {
        ServerId::new(value).unwrap()
    }

    fn subject(target: PluginTarget, scope: &Scope) -> String {
        target.subject(scope).unwrap().as_str().to_owned()
    }

    #[test]
    fn each_target_has_its_own_subject_under_the_senders_region() {
        let game = ServiceKind::Game;

        assert_eq!(
            subject(PluginTarget::Instance(game, id(3)), &dev()),
            "dev.game.3.plugin.msg"
        );
        assert_eq!(
            subject(PluginTarget::Any(game), &dev()),
            "dev.game.plugin.msg"
        );
        assert_eq!(
            subject(PluginTarget::Every(game), &dev()),
            "dev.game.plugin.cast"
        );
    }

    #[test]
    fn sdk_and_dispatch_take_all_three_targets_under_global() {
        for kind in [ServiceKind::Sdk, ServiceKind::Dispatch] {
            let label = kind.label();
            let instance = subject(PluginTarget::Instance(kind, id(2)), &dev());
            let any = subject(PluginTarget::Any(kind), &Scope::Global);
            let every = subject(PluginTarget::Every(kind), &dev());

            assert_eq!(instance, format!("global.{label}.2.plugin.msg"));
            assert_eq!(any, format!("global.{label}.plugin.msg"));
            assert_eq!(every, format!("global.{label}.plugin.cast"));
            for text in [instance, any, every] {
                assert!(Subject::parse(&text).is_ok(), "{text}");
            }
        }
    }

    #[test]
    fn a_global_kind_still_has_no_other_instance_subject() {
        let error = Err(SubjectError::InstanceOfGlobal(ServiceKind::Sdk));

        assert_eq!(Subject::parse("global.sdk.2.plugin.cast"), error);
        assert_eq!(
            Subject::instance(&Scope::Global, ServiceKind::Sdk, id(2), "plugin.other"),
            error
        );
    }

    #[test]
    fn every_server_takes_admin_calls_on_its_own_subject() {
        let game = admin_route(&dev(), ServiceKind::Game, id(3)).unwrap();
        let sdk = admin_route(&dev(), ServiceKind::Sdk, id(2)).unwrap();

        assert_eq!(game.subject.as_str(), "dev.game.3.plugin.admin");
        assert_eq!(sdk.subject.as_str(), "global.sdk.2.plugin.admin");
        assert!(Subject::parse("global.sdk.2.plugin.admin").is_ok());
    }

    #[test]
    fn a_global_sender_reaches_no_regional_kind() {
        let target = PluginTarget::Any(ServiceKind::Game);

        assert!(matches!(
            target.subject(&Scope::Global),
            Err(SubjectError::WrongScope { .. })
        ));
    }

    #[test]
    fn any_is_load_balanced_and_the_others_reach_every_subscriber() {
        let game = ServiceKind::Game;

        assert_eq!(
            PluginTarget::Any(game).delivery(),
            Delivery::Queue(QueueGroup::service(game))
        );
        assert_eq!(
            PluginTarget::Instance(game, id(1)).delivery(),
            Delivery::Fanout
        );
        assert_eq!(PluginTarget::Every(game).delivery(), Delivery::Fanout);
    }

    #[test]
    fn a_server_takes_messages_on_its_instance_any_and_every_subjects() {
        let identity = Identity::new(dev(), ServiceKind::Gate, id(4)).unwrap();
        let gate = ServiceKind::Gate;

        assert_eq!(
            PluginTarget::own(&identity),
            [
                PluginTarget::Instance(gate, id(4)),
                PluginTarget::Any(gate),
                PluginTarget::Every(gate),
            ]
        );
    }
}
