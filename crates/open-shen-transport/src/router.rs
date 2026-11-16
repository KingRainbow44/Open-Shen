use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use bytes::Bytes;
use tokio::sync::mpsc::{self, error::TrySendError};
use tracing::warn;

use crate::subject::{MAX_SUBJECT_LEN, QueueGroup, ReplyTo, Subject, SubjectError};

pub(crate) type ConnId = u64;
/// Per connection; 0 is reserved for the inbox.
pub(crate) type Sid = u32;

pub(crate) const INBOX_PREFIX: &str = "_INBOX.";
/// `_INBOX.` and 16 hex digits; a reply target appends `.` and the request token.
pub(crate) const INBOX_LEN: usize = INBOX_PREFIX.len() + 16;

/// `_INBOX.` and 16 lowercase hex digits, the shape `ClientCore::random_inbox` makes.
pub(crate) fn is_inbox(text: &str) -> bool {
    let hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    text.len() == INBOX_LEN
        && text
            .strip_prefix(INBOX_PREFIX)
            .is_some_and(|digits| digits.bytes().all(hex))
}

/// An inbox, alone or followed by `.` and a token, no longer than a subject.
pub(crate) fn is_inbox_target(text: &str) -> bool {
    text.len() <= MAX_SUBJECT_LEN
        && text.get(..INBOX_LEN).is_some_and(is_inbox)
        && (text.len() == INBOX_LEN || text.as_bytes()[INBOX_LEN] == b'.')
}

pub(crate) struct Router {
    subjects: HashMap<Subject, SubjectRoutes>,
    inboxes: HashMap<Arc<str>, ConnId>,
    conns: HashMap<ConnId, Conn>,
    next_conn: ConnId,
    max_payload: usize,
}

#[derive(Default)]
struct SubjectRoutes {
    fanout: Vec<SubKey>,
    /// Few groups per subject, so a linear scan.
    groups: Vec<GroupRoutes>,
}

struct GroupRoutes {
    name: QueueGroup,
    members: Vec<SubKey>,
    next: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SubKey {
    conn: ConnId,
    sid: Sid,
}

struct Conn {
    sink: mpsc::Sender<Delivery>,
    inbox: Arc<str>,
    subs: HashMap<Sid, (Subject, Option<QueueGroup>)>,
    dropped: u64,
}

#[derive(Debug)]
pub(crate) enum Delivery {
    Message {
        sid: Sid,
        subject: Subject,
        reply: Option<ReplyTo>,
        payload: Bytes,
    },
    Reply {
        to: ReplyTo,
        payload: Bytes,
    },
    NoResponders {
        to: ReplyTo,
    },
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct PublishOutcome {
    pub delivered: u32,
    pub dropped: u32,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(crate) enum RouterError {
    #[error("inbox prefix is already attached")]
    DuplicateInbox,
    #[error("sid {0} is already subscribed")]
    DuplicateSid(Sid),
    #[error("connection is not attached")]
    UnknownConn,
    #[error("payload of {size} bytes exceeds {limit}")]
    PayloadTooLarge { size: usize, limit: usize },
    #[error("subject: {0}")]
    InvalidSubject(#[from] SubjectError),
}

enum SendResult {
    Sent,
    Full,
    Closed,
    Unknown,
}

impl Router {
    pub(crate) fn new(max_payload: usize) -> Self {
        Self {
            subjects: HashMap::new(),
            inboxes: HashMap::new(),
            conns: HashMap::new(),
            next_conn: 1,
            max_payload,
        }
    }

    pub(crate) fn max_payload(&self) -> usize {
        self.max_payload
    }

    pub(crate) fn attach(
        &mut self,
        sink: mpsc::Sender<Delivery>,
        inbox: Arc<str>,
    ) -> Result<ConnId, RouterError> {
        if self.inboxes.contains_key(&inbox) {
            return Err(RouterError::DuplicateInbox);
        }
        let conn = self.next_conn;
        self.next_conn += 1;
        self.inboxes.insert(inbox.clone(), conn);
        let subs = HashMap::new();
        self.conns.insert(
            conn,
            Conn {
                sink,
                inbox,
                subs,
                dropped: 0,
            },
        );
        Ok(conn)
    }

    /// Drops every subscription and the inbox of `conn`.
    pub(crate) fn detach(&mut self, conn: ConnId) {
        let Some(removed) = self.conns.remove(&conn) else {
            return;
        };
        self.inboxes.remove(&removed.inbox);
        for (sid, (subject, group)) in removed.subs {
            self.remove_route(&subject, group.as_ref(), SubKey { conn, sid });
        }
    }

    pub(crate) fn subscribe(
        &mut self,
        conn: ConnId,
        sid: Sid,
        subject: Subject,
        group: Option<QueueGroup>,
    ) -> Result<(), RouterError> {
        let entry = self.conns.get_mut(&conn).ok_or(RouterError::UnknownConn)?;
        if entry.subs.contains_key(&sid) {
            return Err(RouterError::DuplicateSid(sid));
        }
        entry.subs.insert(sid, (subject.clone(), group.clone()));
        let key = SubKey { conn, sid };
        let routes = self.subjects.entry(subject).or_default();
        let Some(name) = group else {
            routes.fanout.push(key);
            return Ok(());
        };
        match routes.groups.iter_mut().find(|routes| routes.name == name) {
            Some(routes) => routes.members.push(key),
            None => routes.groups.push(GroupRoutes {
                name,
                members: vec![key],
                next: 0,
            }),
        }
        Ok(())
    }

    pub(crate) fn unsubscribe(&mut self, conn: ConnId, sid: Sid) {
        let removed = self
            .conns
            .get_mut(&conn)
            .and_then(|entry| entry.subs.remove(&sid));
        if let Some((subject, group)) = removed {
            self.remove_route(&subject, group.as_ref(), SubKey { conn, sid });
        }
    }

    /// Keys found but all dropped is not no-responders; the requester times out instead.
    pub(crate) fn publish(
        &mut self,
        target: &str,
        reply: Option<ReplyTo>,
        payload: Bytes,
    ) -> Result<PublishOutcome, RouterError> {
        if payload.len() > self.max_payload {
            let (size, limit) = (payload.len(), self.max_payload);
            return Err(RouterError::PayloadTooLarge { size, limit });
        }
        if target.starts_with(INBOX_PREFIX) {
            let to = ReplyTo::new(target);
            return Ok(self.deliver_to_inbox(target, Delivery::Reply { to, payload }));
        }
        let subject = Subject::parse(target)?;
        let keys = self.pick_keys(&subject);
        let mut outcome = PublishOutcome::default();
        let mut closed = Vec::new();
        for key in &keys {
            let delivery = Delivery::Message {
                sid: key.sid,
                subject: subject.clone(),
                reply: reply.clone(),
                payload: payload.clone(),
            };
            match self.send(key.conn, delivery) {
                SendResult::Sent => outcome.delivered += 1,
                SendResult::Full => {
                    outcome.dropped += 1;
                    warn_dropped(&subject);
                }
                SendResult::Closed => closed.push(key.conn),
                SendResult::Unknown => {}
            }
        }
        if keys.is_empty()
            && let Some(to) = reply
        {
            let owner = to.clone();
            self.deliver_to_inbox(owner.as_str(), Delivery::NoResponders { to });
        }
        for conn in closed {
            self.detach(conn);
        }
        Ok(outcome)
    }

    /// Every fan-out key, then one member per queue group, advancing each group's cursor.
    fn pick_keys(&mut self, subject: &Subject) -> Vec<SubKey> {
        let Some(routes) = self.subjects.get_mut(subject) else {
            return Vec::new();
        };
        let mut keys = routes.fanout.clone();
        for group in &mut routes.groups {
            keys.push(group.members[group.next]);
            group.next = (group.next + 1) % group.members.len();
        }
        keys
    }

    /// An unknown inbox is dropped silently: its requester is gone.
    fn deliver_to_inbox(&mut self, target: &str, delivery: Delivery) -> PublishOutcome {
        let owner = target
            .get(..INBOX_LEN)
            .and_then(|prefix| self.inboxes.get(prefix));
        let Some(&conn) = owner else {
            return PublishOutcome::default();
        };
        match self.send(conn, delivery) {
            SendResult::Sent => PublishOutcome {
                delivered: 1,
                dropped: 0,
            },
            SendResult::Full => PublishOutcome {
                delivered: 0,
                dropped: 1,
            },
            SendResult::Closed => {
                self.detach(conn);
                PublishOutcome::default()
            }
            SendResult::Unknown => PublishOutcome::default(),
        }
    }

    fn send(&mut self, conn: ConnId, delivery: Delivery) -> SendResult {
        let Some(entry) = self.conns.get_mut(&conn) else {
            return SendResult::Unknown;
        };
        match entry.sink.try_send(delivery) {
            Ok(()) => SendResult::Sent,
            Err(TrySendError::Full(_)) => {
                entry.dropped += 1;
                SendResult::Full
            }
            Err(TrySendError::Closed(_)) => SendResult::Closed,
        }
    }

    fn remove_route(&mut self, subject: &Subject, group: Option<&QueueGroup>, key: SubKey) {
        let Some(routes) = self.subjects.get_mut(subject) else {
            return;
        };
        match group {
            None => routes.fanout.retain(|member| *member != key),
            Some(name) => {
                if let Some(index) = routes.groups.iter().position(|group| &group.name == name) {
                    routes.groups[index].remove(key);
                    if routes.groups[index].members.is_empty() {
                        routes.groups.remove(index);
                    }
                }
            }
        }
        if routes.fanout.is_empty() && routes.groups.is_empty() {
            self.subjects.remove(subject);
        }
    }
}

impl GroupRoutes {
    /// Keeps the cursor on the same next member, or wraps it to 0.
    fn remove(&mut self, key: SubKey) {
        let Some(index) = self.members.iter().position(|member| *member == key) else {
            return;
        };
        self.members.remove(index);
        if index < self.next {
            self.next -= 1;
        }
        if self.next >= self.members.len() {
            self.next = 0;
        }
    }
}

fn warn_dropped(subject: &Subject) {
    static DROPS: AtomicU32 = AtomicU32::new(0);
    let count = DROPS.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!("router sink full, dropped a message on {subject} ({count} so far)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::ServiceKind;

    fn subject(operation: &str) -> Subject {
        Subject::parse(&format!("dev.game.{operation}")).unwrap()
    }

    fn attach(
        router: &mut Router,
        index: u64,
        capacity: usize,
    ) -> (ConnId, mpsc::Receiver<Delivery>) {
        let (sink, receiver) = mpsc::channel(capacity);
        let conn = router.attach(sink, inbox(index)).unwrap();
        (conn, receiver)
    }

    fn inbox(index: u64) -> Arc<str> {
        format!("{INBOX_PREFIX}{index:016x}").into()
    }

    fn group(kind: ServiceKind) -> Option<QueueGroup> {
        Some(QueueGroup::service(kind))
    }

    fn drain(receiver: &mut mpsc::Receiver<Delivery>) -> Vec<(Sid, Bytes)> {
        let mut out = Vec::new();
        while let Ok(delivery) = receiver.try_recv() {
            match delivery {
                Delivery::Message { sid, payload, .. } => out.push((sid, payload)),
                other => panic!("expected a message, got {other:?}"),
            }
        }
        out
    }

    fn publish(router: &mut Router, operation: &str, body: &'static [u8]) -> PublishOutcome {
        let target = subject(operation);
        router
            .publish(target.as_str(), None, Bytes::from_static(body))
            .unwrap()
    }

    #[test]
    fn fanout_delivers_one_copy_to_every_subscriber() {
        let mut router = Router::new(1024);
        let (first, mut first_rx) = attach(&mut router, 1, 8);
        let (second, mut second_rx) = attach(&mut router, 2, 8);
        router.subscribe(first, 1, subject("a"), None).unwrap();
        router.subscribe(first, 2, subject("a"), None).unwrap();
        router.subscribe(second, 1, subject("a"), None).unwrap();
        router.subscribe(second, 2, subject("b"), None).unwrap();

        let outcome = publish(&mut router, "a", b"x");

        assert_eq!(
            outcome,
            PublishOutcome {
                delivered: 3,
                dropped: 0
            }
        );
        let body = Bytes::from_static(b"x");
        assert_eq!(drain(&mut first_rx), [(1, body.clone()), (2, body.clone())]);
        assert_eq!(drain(&mut second_rx), [(1, body)]);
    }

    #[test]
    fn queue_group_rotates_through_its_members_in_order() {
        let mut router = Router::new(1024);
        let (conn, mut receiver) = attach(&mut router, 1, 16);
        for sid in 1..=3 {
            router
                .subscribe(conn, sid, subject("a"), group(ServiceKind::Game))
                .unwrap();
        }

        for _ in 0..6 {
            assert_eq!(publish(&mut router, "a", b"x").delivered, 1);
        }

        let sids: Vec<Sid> = drain(&mut receiver)
            .into_iter()
            .map(|(sid, _)| sid)
            .collect();
        assert_eq!(sids, [1, 2, 3, 1, 2, 3]);
    }

    #[test]
    fn each_queue_group_and_each_fanout_subscriber_get_a_copy() {
        let mut router = Router::new(1024);
        let (conn, mut receiver) = attach(&mut router, 1, 16);
        router
            .subscribe(conn, 1, subject("a"), group(ServiceKind::Game))
            .unwrap();
        router
            .subscribe(conn, 2, subject("a"), group(ServiceKind::Game))
            .unwrap();
        router
            .subscribe(conn, 3, subject("a"), group(ServiceKind::Node))
            .unwrap();
        router.subscribe(conn, 4, subject("a"), None).unwrap();

        assert_eq!(publish(&mut router, "a", b"x").delivered, 3);
        assert_eq!(publish(&mut router, "a", b"x").delivered, 3);

        let sids: Vec<Sid> = drain(&mut receiver)
            .into_iter()
            .map(|(sid, _)| sid)
            .collect();
        assert_eq!(sids, [4, 1, 3, 4, 2, 3]);
    }

    #[test]
    fn removing_a_queue_member_keeps_the_rotation_going() {
        let mut router = Router::new(1024);
        let (conn, mut receiver) = attach(&mut router, 1, 16);
        for sid in 1..=3 {
            router
                .subscribe(conn, sid, subject("a"), group(ServiceKind::Game))
                .unwrap();
        }
        publish(&mut router, "a", b"x");
        publish(&mut router, "a", b"x");
        // The cursor now points at sid 3; removing sid 1 must not skip it.
        router.unsubscribe(conn, 1);
        publish(&mut router, "a", b"x");
        publish(&mut router, "a", b"x");
        // Removing the last member while the cursor points past the end wraps to 0.
        router.unsubscribe(conn, 3);
        publish(&mut router, "a", b"x");
        router.unsubscribe(conn, 2);
        assert_eq!(publish(&mut router, "a", b"x").delivered, 0);

        let sids: Vec<Sid> = drain(&mut receiver)
            .into_iter()
            .map(|(sid, _)| sid)
            .collect();
        assert_eq!(sids, [1, 2, 3, 2, 2]);
    }

    #[test]
    fn request_with_no_subscriber_gets_no_responders_back() {
        let mut router = Router::new(1024);
        let (_, mut receiver) = attach(&mut router, 1, 8);
        let reply = ReplyTo::new(format!("{}.7", inbox(1)));

        let outcome = router
            .publish(subject("a").as_str(), Some(reply.clone()), Bytes::new())
            .unwrap();

        assert_eq!(outcome, PublishOutcome::default());
        assert!(matches!(receiver.try_recv(), Ok(Delivery::NoResponders { to }) if to == reply));
    }

    #[test]
    fn request_whose_only_target_is_full_is_not_no_responders() {
        let mut router = Router::new(1024);
        let (_, mut requester_rx) = attach(&mut router, 1, 8);
        let (server, _server_rx) = attach(&mut router, 2, 1);
        router
            .subscribe(server, 1, subject("a"), group(ServiceKind::Game))
            .unwrap();
        publish(&mut router, "a", b"fills the sink");
        let reply = ReplyTo::new(format!("{}.7", inbox(1)));

        let outcome = router
            .publish(subject("a").as_str(), Some(reply), Bytes::new())
            .unwrap();

        assert_eq!(
            outcome,
            PublishOutcome {
                delivered: 0,
                dropped: 1
            }
        );
        assert!(requester_rx.try_recv().is_err());
    }

    #[test]
    fn full_sink_drops_for_that_connection_only() {
        let mut router = Router::new(1024);
        let (slow, mut slow_rx) = attach(&mut router, 1, 1);
        let (fast, mut fast_rx) = attach(&mut router, 2, 8);
        router.subscribe(slow, 1, subject("a"), None).unwrap();
        router.subscribe(fast, 1, subject("a"), None).unwrap();

        assert_eq!(
            publish(&mut router, "a", b"1"),
            PublishOutcome {
                delivered: 2,
                dropped: 0
            }
        );
        assert_eq!(
            publish(&mut router, "a", b"2"),
            PublishOutcome {
                delivered: 1,
                dropped: 1
            }
        );

        assert_eq!(drain(&mut slow_rx), [(1, Bytes::from_static(b"1"))]);
        assert_eq!(drain(&mut fast_rx).len(), 2);
        assert_eq!(router.conns[&slow].dropped, 1);
        assert_eq!(router.conns[&fast].dropped, 0);
    }

    #[test]
    fn reply_to_an_inbox_reaches_its_owner() {
        let mut router = Router::new(1024);
        let (_, mut owner_rx) = attach(&mut router, 1, 8);
        let (_, mut other_rx) = attach(&mut router, 2, 8);
        let target = format!("{}.42", inbox(1));

        let outcome = router
            .publish(&target, None, Bytes::from_static(b"ok"))
            .unwrap();

        assert_eq!(outcome.delivered, 1);
        let Ok(Delivery::Reply { to, payload }) = owner_rx.try_recv() else {
            panic!("expected a reply");
        };
        assert_eq!((to.as_str(), &payload[..]), (target.as_str(), &b"ok"[..]));
        assert!(other_rx.try_recv().is_err());
    }

    #[test]
    fn reply_to_an_unknown_inbox_is_dropped() {
        let mut router = Router::new(1024);
        let (_, mut receiver) = attach(&mut router, 1, 8);

        let target = format!("{}.42", inbox(9));
        let outcome = router.publish(&target, None, Bytes::new()).unwrap();

        assert_eq!(outcome, PublishOutcome::default());
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn detach_removes_every_subscription_and_the_inbox() {
        let mut router = Router::new(1024);
        let (conn, _receiver) = attach(&mut router, 1, 8);
        router.subscribe(conn, 1, subject("a"), None).unwrap();
        router
            .subscribe(conn, 2, subject("a"), group(ServiceKind::Game))
            .unwrap();

        router.detach(conn);

        assert!(router.subjects.is_empty());
        assert!(router.inboxes.is_empty());
        assert!(router.conns.is_empty());
        assert_eq!(publish(&mut router, "a", b"x"), PublishOutcome::default());
        let (sink, _) = mpsc::channel(1);
        assert!(router.attach(sink, inbox(1)).is_ok());
    }

    #[test]
    fn duplicate_inbox_prefix_is_refused() {
        let mut router = Router::new(1024);
        attach(&mut router, 1, 8);
        let (sink, _) = mpsc::channel(1);

        assert_eq!(
            router.attach(sink, inbox(1)),
            Err(RouterError::DuplicateInbox)
        );
    }

    #[test]
    fn duplicate_sid_and_unknown_connection_are_refused() {
        let mut router = Router::new(1024);
        let (conn, _receiver) = attach(&mut router, 1, 8);
        router.subscribe(conn, 1, subject("a"), None).unwrap();

        let duplicate = router.subscribe(conn, 1, subject("b"), None);
        let unknown = router.subscribe(conn + 1, 1, subject("a"), None);

        assert_eq!(duplicate, Err(RouterError::DuplicateSid(1)));
        assert_eq!(unknown, Err(RouterError::UnknownConn));
    }

    #[test]
    fn payload_over_the_limit_is_refused() {
        let mut router = Router::new(4);
        let (conn, mut receiver) = attach(&mut router, 1, 8);
        router.subscribe(conn, 1, subject("a"), None).unwrap();

        let refused = router.publish(subject("a").as_str(), None, Bytes::from_static(b"12345"));

        assert_eq!(
            refused,
            Err(RouterError::PayloadTooLarge { size: 5, limit: 4 })
        );
        assert_eq!(publish(&mut router, "a", b"1234").delivered, 1);
        assert_eq!(drain(&mut receiver).len(), 1);
    }

    #[test]
    fn a_closed_sink_detaches_its_connection() {
        let mut router = Router::new(1024);
        let (conn, receiver) = attach(&mut router, 1, 8);
        router.subscribe(conn, 1, subject("a"), None).unwrap();
        drop(receiver);

        assert_eq!(publish(&mut router, "a", b"x"), PublishOutcome::default());
        assert!(router.conns.is_empty());
        assert!(router.subjects.is_empty());
    }
}
