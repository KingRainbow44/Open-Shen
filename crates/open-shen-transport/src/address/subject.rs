use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use crate::address::identity::{Region, Scope, ServerId, ServiceKind};
use crate::plugin::GLOBAL_INSTANCE_OPERATIONS;

pub(crate) const MAX_SUBJECT_LEN: usize = 128;
const MAX_OPERATION_WORDS: usize = 4;
const MAX_GROUP_LEN: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Subject(Arc<str>);

/// Kinds whose instances split uids by partition and serve `<scope>.<kind>.p<k>.<op>`.
const PARTITIONED: [ServiceKind; 2] = [ServiceKind::Multi, ServiceKind::Node];

impl Subject {
    pub fn any(scope: &Scope, kind: ServiceKind, operation: &str) -> Result<Self, SubjectError> {
        check_operation(operation)?;
        check_scope(scope, kind)?;

        Self::build(format!("{}.{}.{operation}", scope.as_str(), kind.label()))
    }

    pub fn instance(
        scope: &Scope,
        kind: ServiceKind,
        server: ServerId,
        operation: &str,
    ) -> Result<Self, SubjectError> {
        if kind.is_global() && !GLOBAL_INSTANCE_OPERATIONS.contains(&operation) {
            return Err(SubjectError::InstanceOfGlobal(kind));
        }

        check_operation(operation)?;
        check_scope(scope, kind)?;
        let (scope, kind, server) = (scope.as_str(), kind.label(), server.get());

        Self::build(format!("{scope}.{kind}.{server}.{operation}"))
    }

    /// Builds a partitioned subject, for the kinds in `PARTITIONED` only.
    ///
    /// Any other kind is `SubjectError::NotPartitioned`.
    pub fn partition(
        scope: &Scope,
        kind: ServiceKind,
        partition: u16,
        operation: &str,
    ) -> Result<Self, SubjectError> {
        if !PARTITIONED.contains(&kind) {
            return Err(SubjectError::NotPartitioned(kind));
        }

        check_operation(operation)?;
        check_scope(scope, kind)?;
        let (scope, kind) = (scope.as_str(), kind.label());

        Self::build(format!("{scope}.{kind}.p{partition}.{operation}"))
    }

    pub fn parse(text: &str) -> Result<Self, SubjectError> {
        split(text)?;
        Ok(Self(text.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn parts(&self) -> SubjectParts<'_> {
        split(&self.0).expect("subjects are validated on construction")
    }

    fn build(text: String) -> Result<Self, SubjectError> {
        if text.len() > MAX_SUBJECT_LEN {
            return Err(SubjectError::TooLong(text.len()));
        }
        Ok(Self(text.into()))
    }
}

impl fmt::Display for Subject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct SubjectParts<'a> {
    pub scope: &'a str,
    pub kind: ServiceKind,
    pub server: Option<ServerId>,
    pub partition: Option<u16>,
    pub operation: &'a str,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SubjectError {
    #[error("subject is empty")]
    Empty,
    #[error("subject is {0} bytes, over the 128 byte limit")]
    TooLong(usize),
    #[error("token {0:?} is not lowercase ascii, digits and underscores")]
    BadToken(String),
    #[error("unknown service {0:?}")]
    UnknownService(String),
    #[error("{kind:?} must use scope {expected}")]
    WrongScope {
        kind: ServiceKind,
        expected: &'static str,
    },
    #[error("operation needs 1 to 4 words, got {0}")]
    OperationLength(usize),
    #[error("server id {0:?} is not a nonzero u32")]
    BadServerId(String),
    #[error("region name `global` is reserved")]
    ReservedRegion,
    #[error("{0:?} is global and has no instance subjects")]
    InstanceOfGlobal(ServiceKind),
    #[error("{0:?} has no partition subjects")]
    NotPartitioned(ServiceKind),
    #[error("partition {0:?} is not p followed by a u16")]
    BadPartition(String),
}

/// A queue group name, a token on the wire.
///
/// `QueueGroup::service(kind)` is the default group, named after the service.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct QueueGroup(Arc<str>);

impl QueueGroup {
    pub fn service(kind: ServiceKind) -> Self {
        Self(kind.label().into())
    }

    /// A group named on the wire, which must be a token like the default names.
    pub(crate) fn new(name: &str) -> Result<Self, SubjectError> {
        if name.len() > MAX_GROUP_LEN || !is_word(name) {
            return Err(SubjectError::BadToken(name.to_owned()));
        }
        Ok(Self(name.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Delivery {
    Fanout,
    Queue(QueueGroup),
}

/// A reply inbox owned by the backend.
///
/// Never a `Subject`, which refuses the `_INBOX.` prefix.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ReplyTo(Arc<str>);

impl ReplyTo {
    pub(crate) fn new(text: impl Into<Arc<str>>) -> Self {
        Self(text.into())
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

/// `lower *( lower | digit | "_" )`, the shape of every operation word and region.
pub(crate) fn is_word(text: &str) -> bool {
    let mut bytes = text.bytes();
    bytes.next().is_some_and(|first| first.is_ascii_lowercase())
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn is_partition_shaped(word: &str) -> bool {
    word.strip_prefix('p')
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

fn is_digits(token: &str) -> bool {
    !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_digit())
}

/// `None` for a leading zero, which `str::parse` would accept.
fn parse_decimal<T: FromStr>(digits: &str) -> Option<T> {
    if digits.len() > 1 && digits.starts_with('0') {
        return None;
    }
    digits.parse().ok()
}

fn check_scope(scope: &Scope, kind: ServiceKind) -> Result<(), SubjectError> {
    let expected = match (scope, kind.is_global()) {
        (Scope::Region(_), true) => "global",
        (Scope::Global, false) => "a region",
        _ => return Ok(()),
    };
    Err(SubjectError::WrongScope { kind, expected })
}

fn check_operation(operation: &str) -> Result<(), SubjectError> {
    let count = operation.split('.').count();
    if count > MAX_OPERATION_WORDS {
        return Err(SubjectError::OperationLength(count));
    }

    for (index, word) in operation.split('.').enumerate() {
        if !is_word(word) || (index == 0 && is_partition_shaped(word)) {
            return Err(SubjectError::BadToken(word.to_owned()));
        }
    }

    Ok(())
}

fn split(text: &str) -> Result<SubjectParts<'_>, SubjectError> {
    if text.is_empty() {
        return Err(SubjectError::Empty);
    }

    if text.len() > MAX_SUBJECT_LEN {
        return Err(SubjectError::TooLong(text.len()));
    }

    let mut tokens = text.splitn(3, '.');
    let scope_token = tokens.next().unwrap_or_default();
    let service_token = tokens.next().unwrap_or_default();
    let scope = match scope_token {
        "global" => Scope::Global,
        region => Scope::Region(Region::new(region)?),
    };

    let kind = ServiceKind::from_label(service_token)
        .ok_or_else(|| SubjectError::UnknownService(service_token.to_owned()))?;
    check_scope(&scope, kind)?;
    let rest = tokens.next().ok_or(SubjectError::OperationLength(0))?;
    let (third, after_third) = match rest.split_once('.') {
        Some((third, after)) => (third, Some(after)),
        None => (rest, None),
    };

    let mut parts = SubjectParts {
        scope: scope_token,
        kind,
        server: None,
        partition: None,
        operation: rest,
    };

    if is_digits(third) {
        let operation = after_third.unwrap_or_default();
        if kind.is_global() && !GLOBAL_INSTANCE_OPERATIONS.contains(&operation) {
            return Err(SubjectError::InstanceOfGlobal(kind));
        }

        let server = parse_decimal(third).and_then(ServerId::new);
        parts.server = Some(server.ok_or_else(|| SubjectError::BadServerId(third.to_owned()))?);
        parts.operation = after_third.ok_or(SubjectError::OperationLength(0))?;
    } else if is_partition_shaped(third) {
        if !PARTITIONED.contains(&kind) {
            return Err(SubjectError::NotPartitioned(kind));
        }

        let partition = parse_decimal(&third[1..]);
        parts.partition =
            Some(partition.ok_or_else(|| SubjectError::BadPartition(third.to_owned()))?);
        parts.operation = after_third.ok_or(SubjectError::OperationLength(0))?;
    }

    check_operation(parts.operation)?;

    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev() -> Scope {
        Scope::Region(Region::new("dev").unwrap())
    }

    fn id(value: u32) -> ServerId {
        ServerId::new(value).unwrap()
    }

    fn parts(text: &str) -> SubjectParts<'_> {
        SubjectParts {
            scope: "dev",
            kind: ServiceKind::Game,
            server: None,
            partition: None,
            operation: text,
        }
    }

    #[test]
    fn any_instance_subject_formats_as_scope_service_operation() {
        let subject = Subject::any(&dev(), ServiceKind::Dbgate, "player.load").unwrap();
        assert_eq!(subject.as_str(), "dev.dbgate.player.load");
        let subject = Subject::any(&Scope::Global, ServiceKind::Sdk, "token.verify").unwrap();
        assert_eq!(subject.as_str(), "global.sdk.token.verify");
        assert_eq!(Subject::parse(subject.as_str()), Ok(subject));
    }

    #[test]
    fn instance_subject_formats_with_the_server_id_as_third_token() {
        let subject = Subject::instance(&dev(), ServiceKind::Game, id(12), "tunnel.open").unwrap();
        assert_eq!(subject.as_str(), "dev.game.12.tunnel.open");
        assert_eq!(
            subject.parts(),
            SubjectParts { server: Some(id(12)), ..parts("tunnel.open") }
        );
        assert_eq!(Subject::parse(subject.as_str()), Ok(subject));
    }

    #[test]
    fn parse_tells_instance_and_any_forms_apart_by_the_third_token() {
        let any = Subject::parse("dev.game.server.announce").unwrap();
        assert_eq!(any.parts(), parts("server.announce"));
        let instance = Subject::parse("dev.game.4294967295.server.ping").unwrap();
        assert_eq!(
            instance.parts(),
            SubjectParts { server: Some(id(u32::MAX)), ..parts("server.ping") }
        );
        for bad in ["0", "01", "4294967296"] {
            let text = format!("dev.game.{bad}.server.ping");
            assert_eq!(
                Subject::parse(&text),
                Err(SubjectError::BadServerId(bad.into()))
            );
        }

        assert_eq!(
            Subject::parse("dev.game.5"),
            Err(SubjectError::OperationLength(0))
        );
    }

    #[test]
    fn partition_subjects_format_as_p_and_the_number_and_allow_partition_zero() {
        let subject = Subject::partition(&dev(), ServiceKind::Multi, 0, "mail.send").unwrap();
        assert_eq!(subject.as_str(), "dev.multi.p0.mail.send");
        assert_eq!(
            subject.parts(),
            SubjectParts {
                kind: ServiceKind::Multi,
                partition: Some(0),
                ..parts("mail.send")
            }
        );
        assert_eq!(Subject::parse(subject.as_str()), Ok(subject));
        let last = Subject::partition(&dev(), ServiceKind::Multi, u16::MAX, "mail.send").unwrap();
        assert_eq!(last.as_str(), "dev.multi.p65535.mail.send");
        for bad in ["p01", "p65536"] {
            let text = format!("dev.multi.{bad}.mail.send");
            assert_eq!(
                Subject::parse(&text),
                Err(SubjectError::BadPartition(bad.into()))
            );
        }

        let ping = Subject::parse("dev.multi.1.server.ping").unwrap();
        assert_eq!(
            (ping.parts().server, ping.parts().partition),
            (Some(id(1)), None)
        );
    }

    #[test]
    fn only_multi_and_node_have_partition_subjects() {
        let node = Subject::partition(&dev(), ServiceKind::Node, 3, "relay").unwrap();
        assert_eq!(node.as_str(), "dev.node.p3.relay");
        assert_eq!(Subject::parse(node.as_str()), Ok(node));
        for kind in ServiceKind::ALL {
            if PARTITIONED.contains(&kind) || kind.is_global() {
                continue;
            }

            let error = Err(SubjectError::NotPartitioned(kind));
            assert_eq!(Subject::partition(&dev(), kind, 1, "x"), error);
            assert_eq!(Subject::parse(&format!("dev.{}.p1.x", kind.label())), error);
        }

        assert_eq!(
            Subject::partition(&Scope::Global, ServiceKind::Sdk, 1, "x"),
            Err(SubjectError::NotPartitioned(ServiceKind::Sdk))
        );
    }

    #[test]
    fn an_operation_never_starts_with_a_partition_shaped_word() {
        let error = Err(SubjectError::BadToken("p1".into()));
        assert_eq!(Subject::any(&dev(), ServiceKind::Multi, "p1.x"), error);
        assert_eq!(Subject::parse("dev.multi.p0.p1.x"), error);
        assert_eq!(Subject::parse("dev.game.3.p1"), error);
        let bare_p = Subject::parse("dev.game.p.x").unwrap();
        assert_eq!(bare_p.parts(), parts("p.x"));
        assert!(Subject::parse("dev.game.x.p1").is_ok());
    }

    #[test]
    fn parse_rejects_wildcards_uppercase_and_empty_tokens() {
        let cases = [
            ("dev.game.*", "*"),
            ("dev.game.>", ">"),
            ("dev.game.player.*", "*"),
            ("Dev.game.x", "Dev"),
            ("dev.game.Player", "Player"),
            ("dev.game..x", ""),
            ("dev.game.x.", ""),
            (".game.x", ""),
        ];
        for (text, token) in cases {
            assert_eq!(
                Subject::parse(text),
                Err(SubjectError::BadToken(token.into())),
                "{text}"
            );
        }

        assert_eq!(Subject::parse(""), Err(SubjectError::Empty));
        assert_eq!(
            Subject::parse("dev.gam.x"),
            Err(SubjectError::UnknownService("gam".into()))
        );
        assert_eq!(
            Subject::parse("dev.game"),
            Err(SubjectError::OperationLength(0))
        );
        assert_eq!(
            Subject::parse("dev.game.a.b.c.d.e"),
            Err(SubjectError::OperationLength(5))
        );
        assert!(Subject::parse("dev.game.a.b.c.d").is_ok());
    }

    #[test]
    fn parse_rejects_an_operation_word_that_starts_with_a_digit() {
        assert_eq!(
            Subject::parse("dev.game.1abc"),
            Err(SubjectError::BadToken("1abc".into()))
        );
        assert_eq!(
            Subject::parse("dev.game.5.2x"),
            Err(SubjectError::BadToken("2x".into()))
        );
        assert_eq!(
            Subject::any(&dev(), ServiceKind::Game, "player.2x"),
            Err(SubjectError::BadToken("2x".into()))
        );
        assert!(Subject::parse("dev.game.x2_y").is_ok());
    }

    #[test]
    fn parse_rejects_subjects_longer_than_128_bytes() {
        let word = "w".repeat(128 - "dev.game.".len());
        let at_limit = format!("dev.game.{word}");
        assert!(Subject::parse(&at_limit).is_ok());
        let over = format!("{at_limit}x");
        assert_eq!(Subject::parse(&over), Err(SubjectError::TooLong(129)));
        assert_eq!(
            Subject::any(&dev(), ServiceKind::Game, &format!("{word}x")),
            Err(SubjectError::TooLong(129))
        );
    }

    #[test]
    fn parse_rejects_reply_inboxes() {
        let inbox = "_INBOX.ab12cd.1";
        assert_eq!(
            Subject::parse(inbox),
            Err(SubjectError::BadToken("_INBOX".into()))
        );
    }

    #[test]
    fn sdk_and_dispatch_subjects_always_use_the_global_scope() {
        for kind in [ServiceKind::Sdk, ServiceKind::Dispatch] {
            let error = Err(SubjectError::WrongScope { kind, expected: "global" });
            assert_eq!(Subject::any(&dev(), kind, "x"), error);
            assert_eq!(Subject::parse(&format!("dev.{}.x", kind.label())), error);
        }
    }

    #[test]
    fn regional_service_with_the_global_scope_is_rejected() {
        let error = Err(SubjectError::WrongScope { kind: ServiceKind::Node, expected: "a region" });
        assert_eq!(
            Subject::any(&Scope::Global, ServiceKind::Node, "server.list"),
            error
        );
        assert_eq!(
            Subject::instance(&Scope::Global, ServiceKind::Node, id(1), "x"),
            error
        );
        assert_eq!(Subject::parse("global.node.server.list"), error);
    }

    #[test]
    fn global_services_have_no_instance_subjects() {
        for kind in [ServiceKind::Sdk, ServiceKind::Dispatch] {
            let error = Err(SubjectError::InstanceOfGlobal(kind));
            assert_eq!(
                Subject::instance(&Scope::Global, kind, id(1), "server.ping"),
                error
            );
            let text = format!("global.{}.1.server.ping", kind.label());
            assert_eq!(Subject::parse(&text), error);
        }
    }

    #[test]
    fn parse_rejects_a_region_over_32_bytes() {
        let long = "r".repeat(33);
        let text = format!("{long}.game.x");
        assert_eq!(Subject::parse(&text), Err(SubjectError::BadToken(long)));
    }

    #[test]
    fn queue_group_from_the_wire_is_a_token_of_at_most_32_bytes() {
        assert!(QueueGroup::new(&"g".repeat(32)).is_ok());
        assert!(QueueGroup::new(&"g".repeat(33)).is_err());
        assert!(QueueGroup::new("Game").is_err());
    }
}
