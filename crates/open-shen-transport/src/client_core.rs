use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, oneshot};
use tracing::warn;

use crate::error::BackendError;
use crate::metrics::{self, BackendKind};
use crate::router::{Delivery, INBOX_PREFIX, Sid};
use crate::subject::{ReplyTo, Subject};

type Pending = oneshot::Sender<Result<Bytes, BackendError>>;

pub(crate) struct RawMessage {
    pub subject: Subject,
    pub reply: Option<ReplyTo>,
    pub payload: Bytes,
}

/// Demux shared by the hub and in-process clients: deliveries to subscriptions and requests.
pub(crate) struct ClientCore {
    /// `_INBOX.<16 hex>`, random per client; a request's reply goes to `<inbox>.<token>`.
    inbox: Arc<str>,
    subs: Mutex<HashMap<Sid, mpsc::Sender<RawMessage>>>,
    pending: Mutex<HashMap<u64, Pending>>,
    next_sid: AtomicU32,
    next_token: AtomicU64,
    capacity: usize,
    backend: BackendKind,
    closed: AtomicBool,
}

impl ClientCore {
    pub(crate) fn new(inbox: Arc<str>, capacity: usize, backend: BackendKind) -> Self {
        Self {
            inbox,
            subs: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
            next_sid: AtomicU32::new(1),
            next_token: AtomicU64::new(1),
            capacity,
            backend,
            closed: AtomicBool::new(false),
        }
    }

    pub(crate) fn random_inbox() -> Arc<str> {
        format!("{INBOX_PREFIX}{:016x}", rand::random::<u64>()).into()
    }

    pub(crate) fn inbox(&self) -> &Arc<str> {
        &self.inbox
    }

    /// Never awaits, so a reader task can call it for every frame.
    pub(crate) fn handle(&self, delivery: Delivery) {
        match delivery {
            Delivery::Message {
                sid,
                subject,
                reply,
                payload,
            } => {
                let subs = self.subs();
                let Some(sender) = subs.get(&sid) else {
                    return;
                };
                if let Err(TrySendError::Full(message)) = sender.try_send(RawMessage {
                    subject,
                    reply,
                    payload,
                }) {
                    metrics::dropped(self.backend, 1);
                    warn_dropped(&message.subject);
                }
            }
            Delivery::Reply { to, payload } => self.resolve(&to, Ok(payload)),
            Delivery::NoResponders { to } => self.resolve(&to, Err(BackendError::NoResponders)),
        }
    }

    /// Registers a pending reply, runs `send` with its inbox, then waits up to `timeout`.
    pub(crate) async fn request<F>(
        &self,
        timeout: Duration,
        send: impl FnOnce(ReplyTo) -> F,
    ) -> Result<Bytes, BackendError>
    where
        F: Future<Output = Result<(), BackendError>>,
    {
        let token = self.next_token.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = oneshot::channel();
        self.pending().insert(token, sender);
        if self.is_closed() {
            self.pending().remove(&token);
            return Err(BackendError::Closed);
        }
        let to = ReplyTo::new(format!("{}.{token}", self.inbox));
        let exchange = async {
            send(to).await?;
            receiver.await.unwrap_or(Err(BackendError::Closed))
        };
        let result = tokio::time::timeout(timeout, exchange).await;
        self.pending().remove(&token);
        result.unwrap_or(Err(BackendError::Timeout))
    }

    pub(crate) fn add_sub(&self) -> (Sid, mpsc::Receiver<RawMessage>) {
        let sid = self.next_sid.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = mpsc::channel(self.capacity);
        self.subs().insert(sid, sender);
        (sid, receiver)
    }

    pub(crate) fn remove_sub(&self, sid: Sid) {
        self.subs().remove(&sid);
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Fails every pending request with `Closed` and ends every subscription.
    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.subs().clear();
        for (_, pending) in self.pending().drain() {
            let _ = pending.send(Err(BackendError::Closed));
        }
    }

    /// A reply whose token is gone belongs to a request that already timed out.
    fn resolve(&self, to: &ReplyTo, result: Result<Bytes, BackendError>) {
        let token = to
            .as_str()
            .strip_prefix(&*self.inbox)
            .and_then(|rest| rest.strip_prefix('.'))
            .and_then(|token| token.parse::<u64>().ok());
        let pending = token.and_then(|token| self.pending().remove(&token));
        if let Some(pending) = pending {
            let _ = pending.send(result);
        }
    }

    fn subs(&self) -> MutexGuard<'_, HashMap<Sid, mpsc::Sender<RawMessage>>> {
        self.subs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn pending(&self) -> MutexGuard<'_, HashMap<u64, Pending>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn warn_dropped(subject: &Subject) {
    static DROPS: AtomicU32 = AtomicU32::new(0);
    let count = DROPS.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!("subscription full, dropped a message on {subject} ({count} so far)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core(capacity: usize) -> ClientCore {
        ClientCore::new(ClientCore::random_inbox(), capacity, BackendKind::InProcess)
    }

    fn message(sid: Sid, body: &'static [u8]) -> Delivery {
        Delivery::Message {
            sid,
            subject: Subject::parse("dev.game.a").unwrap(),
            reply: None,
            payload: Bytes::from_static(body),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn late_reply_after_timeout_is_dropped() {
        let core = core(8);
        let mut sent = None;

        let result = core
            .request(Duration::from_secs(1), |to| {
                sent = Some(to);
                async { Ok(()) }
            })
            .await;

        assert!(matches!(result, Err(BackendError::Timeout)));
        assert!(core.pending.lock().unwrap().is_empty());
        let to = sent.unwrap();
        core.handle(Delivery::Reply {
            to,
            payload: Bytes::from_static(b"late"),
        });
    }

    #[tokio::test]
    async fn reply_resolves_its_pending_request() {
        let core = Arc::new(core(8));
        let replier = core.clone();

        let result = core
            .request(Duration::from_secs(1), |to| async move {
                replier.handle(Delivery::Reply {
                    to,
                    payload: Bytes::from_static(b"ok"),
                });
                Ok(())
            })
            .await;

        assert_eq!(result.unwrap(), Bytes::from_static(b"ok"));
        assert!(core.pending.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn no_responders_fails_its_pending_request() {
        let core = Arc::new(core(8));
        let replier = core.clone();

        let result = core
            .request(Duration::from_secs(1), |to| async move {
                replier.handle(Delivery::NoResponders { to });
                Ok(())
            })
            .await;

        assert!(matches!(result, Err(BackendError::NoResponders)));
    }

    #[tokio::test]
    async fn reply_for_another_inbox_is_ignored() {
        let core = core(8);
        let other = ClientCore::random_inbox();

        core.handle(Delivery::Reply {
            to: ReplyTo::new(format!("{other}.1")),
            payload: Bytes::new(),
        });
        core.handle(Delivery::NoResponders {
            to: ReplyTo::new("_INBOX.short"),
        });
    }

    #[test]
    fn message_for_a_removed_sid_is_discarded() {
        let core = core(8);
        let (sid, mut receiver) = core.add_sub();
        core.remove_sub(sid);

        core.handle(message(sid, b"x"));

        assert!(matches!(
            receiver.try_recv(),
            Err(mpsc::error::TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn full_subscription_channel_drops_for_that_subscription_only() {
        let core = core(1);
        let (slow, mut slow_rx) = core.add_sub();
        let (fast, mut fast_rx) = core.add_sub();

        core.handle(message(slow, b"1"));
        core.handle(message(slow, b"2"));
        core.handle(message(fast, b"3"));

        assert_eq!(&slow_rx.try_recv().unwrap().payload[..], b"1");
        assert!(slow_rx.try_recv().is_err());
        assert_eq!(&fast_rx.try_recv().unwrap().payload[..], b"3");
    }

    #[test]
    fn sids_start_at_one_and_never_repeat() {
        let core = core(1);

        let (first, _first_rx) = core.add_sub();
        let (second, _second_rx) = core.add_sub();

        assert_eq!((first, second), (1, 2));
    }

    #[tokio::test]
    async fn close_fails_pending_requests_and_ends_subscriptions() {
        let core = Arc::new(core(8));
        let (_, mut receiver) = core.add_sub();
        let closer = core.clone();

        let result = core
            .request(Duration::from_secs(1), |_| async move {
                closer.close();
                Ok(())
            })
            .await;

        assert!(matches!(result, Err(BackendError::Closed)));
        assert!(receiver.recv().await.is_none());
        let after = core
            .request(Duration::from_secs(1), |_| async { Ok(()) })
            .await;
        assert!(matches!(after, Err(BackendError::Closed)));
    }
}
