use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use tokio::io::DuplexStream;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use crate::address::identity::{Region, ServerId};
use crate::address::subject::{self, ReplyTo, Subject};
use crate::config::DEFAULT_MAX_PAYLOAD;
use crate::error::BackendError;
use crate::kv::KvConfigError;
use crate::kv::memory::MemoryKv;
use crate::metrics::{self, BackendKind};
use crate::router::client::{ClientCore, RawMessage};
use crate::router::{ConnId, Router, RouterError, Sid};

/// One router shared by every server of the all-in-one binary.
///
/// Payloads are still serialised.
#[derive(Clone)]
pub struct InProcessBus {
    router: Arc<Mutex<Router>>,
    tunnels: Arc<Mutex<HashMap<TunnelKey, mpsc::Sender<DuplexStream>>>>,
    buckets: Arc<Mutex<HashMap<String, MemoryKv>>>,
}

pub(crate) type TunnelKey = (Region, ServerId);

/// A game's in-process tunnel listener.
///
/// Dropping it frees the key.
pub(crate) struct TunnelSlot {
    bus: InProcessBus,
    key: TunnelKey,
}

impl Drop for TunnelSlot {
    fn drop(&mut self) {
        self.bus.tunnels().remove(&self.key);
    }
}

impl InProcessBus {
    pub fn new() -> Self {
        Self {
            router: Arc::new(Mutex::new(Router::new(DEFAULT_MAX_PAYLOAD))),
            tunnels: Arc::default(),
            buckets: Arc::default(),
        }
    }

    fn router(&self) -> MutexGuard<'_, Router> {
        self.router.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tunnels(&self) -> MutexGuard<'_, HashMap<TunnelKey, mpsc::Sender<DuplexStream>>> {
        self.tunnels.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `None` while another listener holds `key`.
    pub(crate) fn register_tunnel(
        &self,
        key: TunnelKey,
        streams: mpsc::Sender<DuplexStream>,
    ) -> Option<TunnelSlot> {
        let mut tunnels = self.tunnels();
        if tunnels.contains_key(&key) {
            return None;
        }
        tunnels.insert(key.clone(), streams);

        Some(TunnelSlot { bus: self.clone(), key })
    }

    pub(crate) fn tunnel(&self, key: &TunnelKey) -> Option<mpsc::Sender<DuplexStream>> {
        self.tunnels().get(key).cloned()
    }

    /// Every server of the process opening `name` shares one bucket, as on NATS.
    pub(crate) fn bucket(
        &self,
        name: &str,
        ttl: Option<Duration>,
    ) -> Result<MemoryKv, KvConfigError> {
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        let bucket = buckets
            .entry(name.to_owned())
            .or_insert_with(|| MemoryKv::new(ttl));
        if bucket.ttl() != ttl {
            return Err(KvConfigError::TtlMismatch {
                bucket: name.to_owned(),
                wanted: ttl,
                found: bucket.ttl(),
            });
        }

        Ok(bucket.clone())
    }
}

impl Default for InProcessBus {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
pub(crate) struct InProcessClient {
    bus: InProcessBus,
    conn: ConnId,
    core: Arc<ClientCore>,
    pump: Arc<PumpGuard>,
}

/// Owns the demux task.
///
/// Dropping the last client clone stops it.
struct PumpGuard(AbortHandle);

impl Drop for PumpGuard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl InProcessClient {
    /// Spawns the demux task, so it must run inside a tokio runtime.
    pub(crate) fn connect(bus: &InProcessBus, capacity: usize) -> Self {
        let (sink, mut deliveries) = mpsc::channel(capacity);
        let inbox = ClientCore::random_inbox();
        let conn = bus
            .router()
            .attach(sink, inbox.clone())
            .expect("64 random bits do not repeat an attached inbox");
        let core = Arc::new(ClientCore::new(inbox, capacity, BackendKind::InProcess));
        let demux = core.clone();
        let pump = tokio::spawn(async move {
            while let Some(delivery) = deliveries.recv().await {
                demux.handle(delivery);
            }
        });

        Self {
            bus: bus.clone(),
            conn,
            core,
            pump: Arc::new(PumpGuard(pump.abort_handle())),
        }
    }

    pub(crate) fn bus(&self) -> &InProcessBus {
        &self.bus
    }

    pub(crate) fn publish(&self, subject: &Subject, payload: Bytes) -> Result<(), BackendError> {
        self.route(subject.as_str(), None, payload)
    }

    pub(crate) async fn request(
        &self,
        subject: &Subject,
        payload: Bytes,
        timeout: Duration,
    ) -> Result<Bytes, BackendError> {
        let send = |to| async move { self.route(subject.as_str(), Some(to), payload) };
        self.core.request(timeout, send).await
    }

    pub(crate) fn subscribe(
        &self,
        subject: &Subject,
        delivery: &subject::Delivery,
    ) -> Result<(Sid, mpsc::Receiver<RawMessage>), BackendError> {
        if self.core.is_closed() {
            return Err(BackendError::Closed);
        }

        let group = match delivery {
            subject::Delivery::Fanout => None,
            subject::Delivery::Queue(group) => Some(group.clone()),
        };

        let (sid, receiver) = self.core.add_sub();
        let subscribed = self
            .bus
            .router()
            .subscribe(self.conn, sid, subject.clone(), group);
        if let Err(error) = subscribed {
            self.core.remove_sub(sid);
            return Err(router_error(error));
        }

        Ok((sid, receiver))
    }

    pub(crate) fn unsubscribe(&self, sid: Sid) {
        self.core.remove_sub(sid);
        self.bus.router().unsubscribe(self.conn, sid);
    }

    pub(crate) fn reply(&self, to: &ReplyTo, payload: Bytes) -> Result<(), BackendError> {
        self.route(to.as_str(), None, payload)
    }

    pub(crate) fn max_payload(&self) -> usize {
        self.bus.router().max_payload()
    }

    pub(crate) fn close(&self) {
        self.bus.router().detach(self.conn);
        self.core.close();
        self.pump.0.abort();
    }

    fn route(
        &self,
        target: &str,
        reply: Option<ReplyTo>,
        payload: Bytes,
    ) -> Result<(), BackendError> {
        if self.core.is_closed() {
            return Err(BackendError::Closed);
        }
        let outcome = self
            .bus
            .router()
            .publish(target, reply, payload)
            .map_err(router_error)?;
        metrics::dropped(BackendKind::InProcess, u64::from(outcome.dropped));

        Ok(())
    }
}

fn router_error(error: RouterError) -> BackendError {
    match error {
        RouterError::PayloadTooLarge { size, limit } => {
            BackendError::PayloadTooLarge { size, limit }
        }
        RouterError::UnknownConn => BackendError::Closed,
        RouterError::DuplicateInbox
        | RouterError::DuplicateSid(_)
        | RouterError::InvalidSubject(_) => {
            unreachable!("in-process callers pass typed subjects and core-allocated sids: {error}")
        }
    }
}
