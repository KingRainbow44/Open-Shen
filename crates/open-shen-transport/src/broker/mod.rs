pub(crate) mod in_process;
pub(crate) mod incoming;
#[cfg(feature = "nats")]
pub(crate) mod nats;

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bytes::Bytes;
use open_shen_common::proto::PingRsp;
use open_shen_protobuf::Message;
use open_shen_types::UnixMillis;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::debug;

use crate::address::identity::{Identity, Scope, ServerId};
use crate::address::subject::{Delivery, ReplyTo, Subject};
use crate::address::typed::{
    InstanceRpc, InstanceTopic, PartitionRpc, PartitionTopic, Route, Rpc, Topic, TopicRoute,
};
use crate::broker::in_process::{InProcessBus, InProcessClient};
use crate::broker::incoming::{FailStatus, Service, Subscription};
#[cfg(feature = "nats")]
use crate::broker::nats::NatsBackend;
use crate::catalogue::server;
use crate::config::{BackendConfig, BrokerConfig, DEFAULT_LEASE_TTL_MS};
use crate::error::{BackendError, BrokerError};
use crate::hub::HubClient;
use crate::metrics::{self, FailureReason};
use crate::router::Sid;
use crate::router::client::RawMessage;
use crate::wire::envelope::{Context, Header, ReplyStatus, Sender, decode_header, encode_payload};
use crate::wire::operator::{NONCE_LEN, OperatorKey};

#[derive(Clone)]
pub struct Broker {
    backend: Backend,
    identity: Arc<Identity>,
    request_timeout: Duration,
}

/// An enum, not a trait: the set is closed, and `async fn` in a trait is not dyn-compatible.
#[derive(Clone)]
pub(crate) enum Backend {
    #[cfg(feature = "nats")]
    Nats(NatsBackend),
    Hub(HubClient),
    InProcess(InProcessClient),
}

pub(crate) enum RawSubscription {
    /// The subscriber's own Drop unsubscribes, so NATS needs no guard.
    #[cfg(feature = "nats")]
    Nats(async_nats::Subscriber),
    Channel(Box<ChannelSubscription>),
}

pub(crate) struct ChannelSubscription {
    receiver: mpsc::Receiver<RawMessage>,
    _guard: UnsubscribeGuard,
}

impl RawSubscription {
    pub(crate) async fn next(&mut self) -> Option<RawMessage> {
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(subscriber) => nats::next_message(subscriber).await,
            Self::Channel(channel) => channel.receiver.recv().await,
        }
    }
}

/// Drop removes the sid from the client and unsubscribes it at the backend.
struct UnsubscribeGuard {
    backend: Backend,
    sid: Sid,
}

impl Drop for UnsubscribeGuard {
    fn drop(&mut self) {
        match &self.backend {
            #[cfg(feature = "nats")]
            Backend::Nats(_) => {}
            Backend::Hub(client) => client.unsubscribe(self.sid),
            Backend::InProcess(client) => client.unsubscribe(self.sid),
        }
    }
}

impl Backend {
    async fn publish(&self, subject: &Subject, payload: Bytes) -> Result<(), BackendError> {
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(client) => client.publish(subject, payload).await,
            Self::Hub(client) => client.publish(subject, payload).await,
            Self::InProcess(client) => client.publish(subject, payload),
        }
    }

    async fn request(
        &self,
        subject: &Subject,
        payload: Bytes,
        timeout: Duration,
    ) -> Result<Bytes, BackendError> {
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(client) => client.request(subject, payload, timeout).await,
            Self::Hub(client) => client.request(subject, payload, timeout).await,
            Self::InProcess(client) => client.request(subject, payload, timeout).await,
        }
    }

    async fn subscribe(
        &self,
        subject: &Subject,
        delivery: &Delivery,
    ) -> Result<RawSubscription, BackendError> {
        let (sid, receiver) = match self {
            #[cfg(feature = "nats")]
            Self::Nats(client) => {
                let subscriber = client.subscribe(subject, delivery).await?;
                return Ok(RawSubscription::Nats(subscriber));
            }
            Self::Hub(client) => client.subscribe(subject, delivery).await?,
            Self::InProcess(client) => client.subscribe(subject, delivery)?,
        };
        let _guard = UnsubscribeGuard { backend: self.clone(), sid };

        Ok(RawSubscription::Channel(Box::new(ChannelSubscription {
            receiver,
            _guard,
        })))
    }

    pub(crate) async fn reply(&self, to: &ReplyTo, payload: Bytes) -> Result<(), BackendError> {
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(client) => client.reply(to, payload).await,
            Self::Hub(client) => client.reply(to, payload).await,
            Self::InProcess(client) => client.reply(to, payload),
        }
    }

    pub(crate) fn max_payload(&self) -> usize {
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(client) => client.max_payload(),
            Self::Hub(client) => client.max_payload(),
            Self::InProcess(client) => client.max_payload(),
        }
    }

    async fn close(&self) {
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(client) => client.close().await,
            Self::Hub(client) => client.close().await,
            Self::InProcess(client) => client.close(),
        }
    }

    /// Fails with `PayloadTooLarge` before anything is sent.
    pub(crate) fn check_size(&self, subject: &Subject, payload: &Bytes) -> Result<(), BrokerError> {
        let limit = self.max_payload();
        if payload.len() <= limit {
            return Ok(());
        }
        let subject = subject.clone();

        Err(BrokerError::PayloadTooLarge { subject, size: payload.len(), limit })
    }
}

impl Broker {
    /// Waits for the first hub or NATS connection, up to `connect_timeout_ms`.
    pub async fn connect(config: &BrokerConfig, identity: Identity) -> Result<Self, BrokerError> {
        process_start();
        let backend = match &config.backend {
            #[cfg(feature = "nats")]
            BackendConfig::Nats { nats } => {
                Backend::Nats(NatsBackend::connect(nats, config, &identity).await?)
            }
            BackendConfig::Hub { hub } => {
                Backend::Hub(HubClient::connect(hub, config, &identity).await?)
            }
            BackendConfig::InProcess => return Err(BrokerError::InProcessNeedsBus),
        };

        Ok(Self {
            backend,
            identity: Arc::new(identity),
            request_timeout: Duration::from_millis(config.request_timeout_ms),
        })
    }

    /// Spawns the client's demux task, so it must run inside a tokio runtime.
    pub fn in_process(bus: &InProcessBus, identity: Identity, config: &BrokerConfig) -> Self {
        process_start();
        let client = InProcessClient::connect(bus, config.subscription_capacity);

        Self {
            backend: Backend::InProcess(client),
            identity: Arc::new(identity),
            request_timeout: Duration::from_millis(config.request_timeout_ms),
        }
    }

    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    pub fn scope(&self) -> &Scope {
        &self.identity.scope
    }

    pub(crate) fn backend(&self) -> &Backend {
        &self.backend
    }

    /// True in the all-in-one, where every server shares one process.
    pub fn is_in_process(&self) -> bool {
        matches!(self.backend, Backend::InProcess(_))
    }

    /// `request_timeout_ms`, which every request without its own timeout waits.
    pub fn request_timeout(&self) -> Duration {
        self.request_timeout
    }

    /// `[broker.nats] lease_ttl_ms`; the in-process store's leases never move, so any value works.
    pub fn lease_ttl(&self) -> Duration {
        match &self.backend {
            #[cfg(feature = "nats")]
            Backend::Nats(nats) => nats.lease_ttl(),
            Backend::Hub(_) | Backend::InProcess(_) => Duration::from_millis(DEFAULT_LEASE_TTL_MS),
        }
    }

    /// Counts reconnects after the first connection.
    ///
    /// In-process never reconnects, so its sender is already gone and `changed` fails at once.
    pub fn reconnects(&self) -> watch::Receiver<u64> {
        match &self.backend {
            #[cfg(feature = "nats")]
            Backend::Nats(client) => client.reconnects(),
            Backend::Hub(client) => client.reconnects(),
            Backend::InProcess(_) => watch::channel(0).1,
        }
    }

    /// The bus behind an in-process broker.
    ///
    /// In-process tunnels ride on it.
    pub(crate) fn in_process_bus(&self) -> Option<&InProcessBus> {
        match &self.backend {
            Backend::InProcess(client) => Some(client.bus()),
            _ => None,
        }
    }

    pub fn route<Q: Message, R: Message>(&self, rpc: &Rpc<Q, R>) -> Route<Q, R> {
        rpc.to(self.scope())
            .expect("catalogue routes and the broker scope are validated")
    }

    pub fn route_to<Q: Message, R: Message>(
        &self,
        rpc: &InstanceRpc<Q, R>,
        server: ServerId,
    ) -> Route<Q, R> {
        let route = rpc.to(self.scope(), server);
        route.expect("catalogue routes and the broker scope are validated")
    }

    pub fn route_part<Q: Message, R: Message>(
        &self,
        rpc: &PartitionRpc<Q, R>,
        partition: u16,
    ) -> Route<Q, R> {
        let route = rpc.to(self.scope(), partition);
        route.expect("catalogue routes and the broker scope are validated")
    }

    pub fn topic<M: Message>(&self, topic: &Topic<M>) -> TopicRoute<M> {
        topic
            .to(self.scope())
            .expect("catalogue routes and the broker scope are validated")
    }

    pub fn topic_to<M: Message>(
        &self,
        topic: &InstanceTopic<M>,
        server: ServerId,
    ) -> TopicRoute<M> {
        let route = topic.to(self.scope(), server);
        route.expect("catalogue routes and the broker scope are validated")
    }

    pub fn topic_part<M: Message>(
        &self,
        topic: &PartitionTopic<M>,
        partition: u16,
    ) -> TopicRoute<M> {
        let route = topic.to(self.scope(), partition);
        route.expect("catalogue routes and the broker scope are validated")
    }

    pub async fn publish<M: Message>(
        &self,
        route: &TopicRoute<M>,
        message: &M,
        context: &Context,
    ) -> Result<(), BrokerError> {
        let subject = &route.subject;
        let payload = encode_payload(&own_header(&self.identity, context), message);
        self.backend.check_size(subject, &payload)?;
        let sent = self.backend.publish(subject, payload).await;
        sent.map_err(|error| error.on(subject, self.request_timeout))?;
        metrics::sent(subject);

        Ok(())
    }

    pub async fn request<Q: Message, R: Message>(
        &self,
        route: &Route<Q, R>,
        request: &Q,
        context: &Context,
    ) -> Result<R, BrokerError> {
        self.request_with_timeout(route, request, context, self.request_timeout)
            .await
    }

    pub async fn request_with_timeout<Q: Message, R: Message>(
        &self,
        route: &Route<Q, R>,
        request: &Q,
        context: &Context,
        timeout: Duration,
    ) -> Result<R, BrokerError> {
        let payload = encode_payload(&own_header(&self.identity, context), request);
        self.send_request(&route.subject, payload, timeout).await
    }

    /// `request`, signed with an operator's key so sdk serves it from a region's NATS account.
    pub async fn request_signed<Q: Message, R: Message>(
        &self,
        route: &Route<Q, R>,
        request: &Q,
        context: &Context,
        key: &OperatorKey,
    ) -> Result<R, BrokerError> {
        let region = match &self.identity.scope {
            Scope::Global => "",
            Scope::Region(region) => region.as_str(),
        };
        let mut body = Vec::with_capacity(request.encoded_len());
        request.encode(&mut body);
        let nonce: [u8; NONCE_LEN] = rand::random();
        let proof = key.sign(
            route.subject.as_str(),
            region,
            &body,
            UnixMillis::now(),
            nonce,
        );

        let header = Header {
            operator: Some(proof),
            ..own_header(&self.identity, context)
        };
        let payload = encode_payload(&header, request);
        self.send_request(&route.subject, payload, self.request_timeout)
            .await
    }

    async fn send_request<R: Message>(
        &self,
        subject: &Subject,
        payload: Bytes,
        timeout: Duration,
    ) -> Result<R, BrokerError> {
        let started = Instant::now();
        if let Err(error) = self.backend.check_size(subject, &payload) {
            metrics::request_failed(subject, FailureReason::TooLarge);
            return Err(error);
        }

        metrics::sent(subject);
        let reply = match self.backend.request(subject, payload, timeout).await {
            Ok(reply) => reply,
            Err(error) => {
                if let Some(reason) = failure_reason(&error) {
                    metrics::request_failed(subject, reason);
                }
                return Err(error.on(subject, timeout));
            }
        };

        let decoded = decode_reply(subject, &reply);
        if let Err(error) = &decoded {
            let reason = match error {
                BrokerError::Remote { .. } => FailureReason::Remote,
                _ => FailureReason::Decode,
            };
            metrics::request_failed(subject, reason);
        } else {
            metrics::request_succeeded(subject, started.elapsed());
        }

        decoded
    }

    pub async fn subscribe<M: Message>(
        &self,
        route: &TopicRoute<M>,
        delivery: Delivery,
    ) -> Result<Subscription<M>, BrokerError> {
        let subject = &route.subject;
        let subscribed = self.backend.subscribe(subject, &delivery).await;
        let raw = subscribed.map_err(|error| error.on(subject, self.request_timeout))?;

        Ok(Subscription::new(raw, subject.clone()))
    }

    pub async fn serve<Q: Message, R: Message>(
        &self,
        route: &Route<Q, R>,
        delivery: Delivery,
    ) -> Result<Service<Q, R>, BrokerError> {
        let subject = &route.subject;
        let subscribed = self.backend.subscribe(subject, &delivery).await;
        let raw = subscribed.map_err(|error| error.on(subject, self.request_timeout))?;
        let (backend, identity) = (self.backend.clone(), self.identity.clone());

        Ok(Service::new(raw, backend, identity, subject.clone()))
    }

    /// Answers `<region>.<kind>.<id>.server.ping` until `shutdown`.
    ///
    /// A global kind has none.
    pub async fn serve_ping(
        &self,
        shutdown: CancellationToken,
    ) -> Result<JoinHandle<()>, BrokerError> {
        let identity = &self.identity;
        let route = server::PING.to(&identity.scope, identity.kind, identity.id)?;
        let mut service = self.serve(&route, Delivery::Fanout).await?;
        let incarnation = identity.incarnation.get();

        Ok(tokio::spawn(async move {
            loop {
                let request = tokio::select! {
                    () = shutdown.cancelled() => return,
                    request = service.next() => request,
                };

                let Some(request) = request else { return };
                let reply = PingRsp {
                    incarnation,
                    uptime: uptime_ms(),
                    ..PingRsp::default()
                };

                if let Err(error) = request.reply(&reply).await {
                    debug!("ping reply failed: {error}");
                }
            }
        }))
    }

    /// Unsubscribes everything, flushes pending publishes, then closes the connection.
    pub async fn close(self) -> Result<(), BrokerError> {
        self.backend.close().await;
        Ok(())
    }
}

fn failure_reason(error: &BackendError) -> Option<FailureReason> {
    match error {
        BackendError::NoResponders => Some(FailureReason::NoResponders),
        BackendError::Timeout => Some(FailureReason::Timeout),
        BackendError::PayloadTooLarge { .. } => Some(FailureReason::TooLarge),
        BackendError::Closed | BackendError::Hub(_) => None,
        #[cfg(feature = "nats")]
        BackendError::NatsPublish(_)
        | BackendError::NatsSubscribe(_)
        | BackendError::NatsRequest(_)
        | BackendError::NatsConnect(_) => None,
    }
}

fn decode_reply<R: Message>(subject: &Subject, reply: &Bytes) -> Result<R, BrokerError> {
    let (header, body) = decode_header(reply)
        .map_err(|source| BrokerError::Envelope { subject: subject.clone(), source })?;
    if header.status != ReplyStatus::OK {
        return Err(BrokerError::Remote {
            subject: subject.clone(),
            status: FailStatus::from_reply(header.status),
            error: header.error,
        });
    }

    R::decode(&body).map_err(|source| BrokerError::Decode { subject: subject.clone(), source })
}

/// Taken by the first `Broker` built, so every broker in one process reports one uptime.
fn process_start() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

fn uptime_ms() -> u64 {
    u64::try_from(process_start().elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// The header every message this server sends carries.
pub(crate) fn own_header(identity: &Identity, context: &Context) -> Header {
    Header {
        sender: Sender {
            scope: identity.scope.clone(),
            kind: identity.kind,
            id: identity.id,
            incarnation: identity.incarnation,
        },
        context: context.clone(),
        status: ReplyStatus::OK,
        error: String::new(),
        operator: None,
    }
}

#[cfg(test)]
mod tests {
    use metrics_util::debugging::{DebugValue, DebuggingRecorder};
    use open_shen_common::proto::PingReq;
    use open_shen_types::{AccountId, Uid};

    use super::*;
    use crate::address::identity::{Region, ServiceKind};
    use crate::address::subject::{QueueGroup, SubjectError};
    use crate::broker::in_process::InProcessBus;
    use crate::broker::incoming::Request;
    use crate::config::DEFAULT_MAX_PAYLOAD;
    use crate::proto::Envelope;
    use crate::wire::operator::OperatorTokenKind;

    /// Any generated message serves as a body.
    ///
    /// `uid` numbers it, `error` pads it.
    const ECHO: Rpc<Envelope, Envelope> = Rpc::new(ServiceKind::Game, "test.echo");
    const NEWS: Topic<Envelope> = Topic::new(ServiceKind::Game, "test.news");

    fn config() -> BrokerConfig {
        toml::from_str("kind = \"in_process\"").unwrap()
    }

    fn broker(bus: &InProcessBus, kind: ServiceKind) -> Broker {
        let scope = Scope::Region(Region::new("dev").unwrap());
        let identity = Identity::new(scope, kind, ServerId::new(1).unwrap()).unwrap();

        Broker::in_process(bus, identity, &config())
    }

    fn numbered(uid: u32) -> Envelope {
        Envelope { uid, ..Envelope::default() }
    }

    fn huge() -> Envelope {
        let error = "x".repeat(DEFAULT_MAX_PAYLOAD);
        Envelope { error, ..Envelope::default() }
    }

    /// A valid header, then a body that cannot decode as `Envelope`: a string cut short.
    fn garbage(broker: &Broker) -> Bytes {
        let header = own_header(&broker.identity, &Context::default());
        let mut payload = encode_payload(&header, &Envelope::default()).to_vec();
        payload.extend_from_slice(&[0x42, 0x05, b'a']);

        payload.into()
    }

    /// Serves `ECHO` on `server` and hands each request to `handle` until it returns false.
    async fn serve_echo<F>(server: &Broker, mut handle: F) -> JoinHandle<()>
    where
        F: FnMut(Request<Envelope, Envelope>) -> JoinHandle<bool> + Send + 'static,
    {
        let mut service = server
            .serve(&server.route(&ECHO), Delivery::Fanout)
            .await
            .unwrap();
        tokio::spawn(async move {
            while let Some(request) = service.next().await {
                if !handle(request).await.unwrap() {
                    return;
                }
            }
        })
    }

    #[tokio::test]
    async fn a_signed_request_reaches_the_service_with_a_claim_its_key_verifies() {
        let bus = InProcessBus::new();
        let (server, client) = (
            broker(&bus, ServiceKind::Game),
            broker(&bus, ServiceKind::Gate),
        );
        let (claims, mut received) = mpsc::unbounded_channel();
        let handler = serve_echo(&server, move |request| {
            let claims = claims.clone();
            tokio::spawn(async move {
                claims.send(request.operator.clone()).unwrap();
                request.reply(&numbered(2)).await.unwrap();
                true
            })
        })
        .await;

        let kind = OperatorTokenKind::Operator;
        let key = OperatorKey::from_token(AccountId(7), kind, "Abc123Abc123Abc123Abc123Abc123Ab");
        let (route, context) = (client.route(&ECHO), Context::default());
        let signed: Envelope = client
            .request_signed(&route, &numbered(1), &context, &key)
            .await
            .unwrap();
        assert_eq!(signed.uid, 2);
        client
            .request(&route, &numbered(1), &context)
            .await
            .unwrap();

        let claim = received.recv().await.unwrap().unwrap();
        assert_eq!((claim.account, claim.kind), (AccountId(7), kind));
        assert!(claim.verify(key.key()));
        assert!(received.recv().await.unwrap().is_none());
        handler.abort();
    }

    #[tokio::test]
    async fn reply_with_an_error_status_surfaces_as_a_remote_error() {
        let bus = InProcessBus::new();
        let (server, client) = (
            broker(&bus, ServiceKind::Game),
            broker(&bus, ServiceKind::Gate),
        );
        let handler = serve_echo(&server, |request| {
            tokio::spawn(async move {
                request
                    .fail(FailStatus::Unavailable, "draining")
                    .await
                    .unwrap();
                false
            })
        })
        .await;

        let result = client
            .request(&client.route(&ECHO), &numbered(1), &Context::default())
            .await;

        let Err(BrokerError::Remote { status, error, .. }) = result else {
            panic!("expected a remote error, got {:?}", result.map(|_| ()));
        };

        assert_eq!(
            (status, error.as_str()),
            (FailStatus::Unavailable, "draining")
        );
        handler.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn reply_with_an_unknown_status_surfaces_as_unknown_with_its_value() {
        let bus = InProcessBus::new();
        let (server, client) = (
            broker(&bus, ServiceKind::Game),
            broker(&bus, ServiceKind::Gate),
        );
        let handler = serve_echo(&server, |request| {
            tokio::spawn(async move {
                request
                    .fail(FailStatus::Unknown(9), "from a newer build")
                    .await
                    .unwrap();
                false
            })
        })
        .await;

        let result = client
            .request(&client.route(&ECHO), &numbered(1), &Context::default())
            .await;

        let Err(BrokerError::Remote { status, .. }) = result else {
            panic!("expected a remote error, got {:?}", result.map(|_| ()));
        };

        assert_eq!(status, FailStatus::Unknown(9));
        handler.await.unwrap();
    }

    #[tokio::test]
    async fn undecodable_request_is_answered_with_bad_request() {
        let bus = InProcessBus::new();
        let (server, client) = (
            broker(&bus, ServiceKind::Game),
            broker(&bus, ServiceKind::Gate),
        );
        let handler = serve_echo(&server, |request| {
            tokio::spawn(async move {
                assert_eq!(request.message.uid, 2);
                request.reply(&numbered(3)).await.unwrap();
                false
            })
        })
        .await;
        let route = client.route(&ECHO);

        let timeout = Duration::from_secs(5);
        let raw = client
            .backend
            .request(&route.subject, garbage(&client), timeout)
            .await;
        let valid = client
            .request(&route, &numbered(2), &Context::default())
            .await;

        assert_eq!(
            decode_header(&raw.unwrap()).unwrap().0.status,
            ReplyStatus::BAD_REQUEST
        );
        assert_eq!(valid.unwrap().uid, 3);
        handler.await.unwrap();
    }

    #[tokio::test]
    async fn subscription_skips_a_message_whose_body_fails_to_decode() {
        let bus = InProcessBus::new();
        let broker = broker(&bus, ServiceKind::Game);
        let route = broker.topic(&NEWS);
        let mut subscription = broker.subscribe(&route, Delivery::Fanout).await.unwrap();

        broker
            .backend
            .publish(&route.subject, garbage(&broker))
            .await
            .unwrap();
        broker
            .publish(&route, &numbered(7), &Context::default())
            .await
            .unwrap();

        assert_eq!(subscription.next().await.unwrap().message.uid, 7);
    }

    #[tokio::test]
    async fn request_over_the_payload_limit_fails_before_sending() {
        let bus = InProcessBus::new();
        let (server, client) = (
            broker(&bus, ServiceKind::Game),
            broker(&bus, ServiceKind::Gate),
        );
        let handler = serve_echo(&server, |request| {
            tokio::spawn(async move {
                assert_eq!(
                    request.message.uid, 2,
                    "the oversized request reached the server"
                );
                request.reply(&numbered(2)).await.unwrap();
                false
            })
        })
        .await;
        let route = client.route(&ECHO);

        let refused = client.request(&route, &huge(), &Context::default()).await;
        let small = client
            .request(&route, &numbered(2), &Context::default())
            .await;

        assert!(matches!(
            refused,
            Err(BrokerError::PayloadTooLarge { limit: DEFAULT_MAX_PAYLOAD, .. })
        ));
        assert_eq!(small.unwrap().uid, 2);
        handler.await.unwrap();
    }

    #[tokio::test]
    async fn request_carries_the_callers_trace_and_uid_to_the_handler() {
        let bus = InProcessBus::new();
        let (server, client) = (
            broker(&bus, ServiceKind::Game),
            broker(&bus, ServiceKind::Gate),
        );
        let (seen_tx, seen_rx) = tokio::sync::oneshot::channel();
        let mut seen_tx = Some(seen_tx);
        let handler = serve_echo(&server, move |request| {
            let seen = (request.context.clone(), request.sender.clone());
            seen_tx.take().unwrap().send(seen).unwrap();
            tokio::spawn(async move {
                request.reply(&numbered(1)).await.unwrap();
                false
            })
        })
        .await;
        let context = Context::for_player(Uid(10001));

        client
            .request(&client.route(&ECHO), &numbered(1), &context)
            .await
            .unwrap();

        let (seen, sender) = seen_rx.await.unwrap();
        assert_eq!((seen.trace, seen.uid), (context.trace, Some(Uid(10001))));
        assert_eq!(
            (sender.kind, sender.id),
            (ServiceKind::Gate, ServerId::new(1).unwrap())
        );
        handler.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn dropping_a_responder_unanswered_makes_the_caller_time_out() {
        let bus = InProcessBus::new();
        let (server, client) = (
            broker(&bus, ServiceKind::Game),
            broker(&bus, ServiceKind::Gate),
        );
        let handler = serve_echo(&server, |request| {
            drop(request);
            tokio::spawn(async { false })
        })
        .await;
        let (route, context) = (client.route(&ECHO), Context::default());
        let timeout = Duration::from_secs(1);

        let result = client
            .request_with_timeout(&route, &numbered(1), &context, timeout)
            .await;

        assert!(
            matches!(result, Err(BrokerError::Timeout { timeout: after, .. }) if after == timeout)
        );
        handler.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn serve_ping_answers_on_the_instance_ping_subject() {
        let bus = InProcessBus::new();
        let (server, client) = (
            broker(&bus, ServiceKind::Game),
            broker(&bus, ServiceKind::Node),
        );
        let shutdown = CancellationToken::new();
        let pinger = server.serve_ping(shutdown.clone()).await.unwrap();
        let game = ServerId::new(1).unwrap();
        let route = server::PING
            .to(client.scope(), ServiceKind::Game, game)
            .unwrap();
        // Never read: a ping sharing its queue group would lose every other request to it.
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Game));
        let silent = server.serve(&route, group).await.unwrap();
        let (request, context) = (PingReq::default(), Context::default());
        let ping = || client.request(&route, &request, &context);

        let replies = [ping().await.unwrap(), ping().await.unwrap()];
        shutdown.cancel();
        pinger.await.unwrap();
        drop(silent);
        let after = ping().await;

        assert_eq!(route.subject.as_str(), "dev.game.1.server.ping");
        let incarnation = server.identity().incarnation.get();
        assert!(replies.iter().all(|reply| reply.incarnation == incarnation));
        assert!(matches!(after, Err(BrokerError::NoResponders { .. })));
    }

    #[tokio::test(start_paused = true)]
    async fn serve_ping_reports_the_milliseconds_since_the_process_start() {
        let bus = InProcessBus::new();
        let (server, client) = (
            broker(&bus, ServiceKind::Game),
            broker(&bus, ServiceKind::Node),
        );
        let _pinger = server.serve_ping(CancellationToken::new()).await.unwrap();
        let route = server::PING
            .to(client.scope(), ServiceKind::Game, ServerId::new(1).unwrap())
            .unwrap();
        tokio::time::advance(Duration::from_millis(2500)).await;
        // The paused clock stands still from here to the reply.
        let expected = process_start().elapsed().as_millis();

        let (request, context) = (PingReq::default(), Context::default());
        let reply = client.request(&route, &request, &context).await.unwrap();

        assert_eq!(u128::from(reply.uptime), expected);
    }

    #[tokio::test]
    async fn serve_ping_fails_for_a_global_kind() {
        let bus = InProcessBus::new();
        let identity = Identity::new(Scope::Global, ServiceKind::Sdk, ServerId::new(1).unwrap());
        let sdk = Broker::in_process(&bus, identity.unwrap(), &config());

        let result = sdk.serve_ping(CancellationToken::new()).await;

        let error = SubjectError::InstanceOfGlobal(ServiceKind::Sdk);
        assert!(matches!(result, Err(BrokerError::Subject(found)) if found == error));
    }

    #[test]
    fn failed_requests_are_counted_by_reason() {
        let recorder = DebuggingRecorder::new();
        let snapshotter = recorder.snapshotter();
        ::metrics::with_local_recorder(&recorder, || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .start_paused(true)
                .build()
                .unwrap();
            runtime.block_on(fail_one_request_for_each_reason());
        });

        let snapshot = snapshotter.snapshot().into_vec();
        let count = |name: &str, reason: Option<&str>| {
            snapshot.iter().find_map(|(key, _, _, value)| {
                let key = key.key();
                let label = |name: &str, wanted: &str| {
                    key.labels()
                        .any(|label| label.key() == name && label.value() == wanted)
                };
                let wanted = key.name() == name
                    && reason.is_none_or(|reason| label("reason", reason))
                    && label("service", "game")
                    && label("operation", "test.echo");
                match (wanted, value) {
                    (true, DebugValue::Counter(count)) => Some(*count),
                    _ => None,
                }
            })
        };

        for reason in ["no_responders", "timeout", "remote", "too_large"] {
            let failures = count("broker_request_failures_total", Some(reason));
            assert_eq!(failures, Some(1), "{reason}");
        }

        assert_eq!(
            count("broker_sent_total", None),
            Some(3),
            "the oversized request was sent"
        );
    }

    async fn fail_one_request_for_each_reason() {
        let bus = InProcessBus::new();
        let (server, client) = (
            broker(&bus, ServiceKind::Game),
            broker(&bus, ServiceKind::Gate),
        );
        let route = client.route(&ECHO);
        let context = Context::default();

        let nobody = client.request(&route, &numbered(1), &context).await;
        let too_large = client.request(&route, &huge(), &context).await;
        let handler = serve_echo(&server, |request| {
            tokio::spawn(async move {
                if request.message.uid == 3 {
                    request.fail(FailStatus::Internal, "boom").await.unwrap();
                }
                true
            })
        })
        .await;
        let timeout = Duration::from_secs(1);
        let silent = client
            .request_with_timeout(&route, &numbered(2), &context, timeout)
            .await;
        let remote = client.request(&route, &numbered(3), &context).await;

        assert!(matches!(nobody, Err(BrokerError::NoResponders { .. })));
        assert!(matches!(
            too_large,
            Err(BrokerError::PayloadTooLarge { .. })
        ));
        assert!(matches!(silent, Err(BrokerError::Timeout { .. })));
        assert!(matches!(remote, Err(BrokerError::Remote { .. })));
        handler.abort();
    }
}
