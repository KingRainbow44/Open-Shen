use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use async_nats::{
    Client, ConnectOptions, Event, HeaderMap, PublishError, PublishErrorKind, Request,
    RequestError, RequestErrorKind, Subscriber,
};
use bytes::Bytes;
use futures_util::StreamExt;
use tokio::sync::watch;
use tracing::{debug, info, warn};

use crate::address::identity::Identity;
use crate::address::subject::{Delivery, ReplyTo, Subject};
use crate::config::{BrokerConfig, NatsConfig};
use crate::error::{BackendError, BrokerError};
use crate::metrics::{self, BackendKind};
use crate::router::client::RawMessage;

const REQUEST_INFO: &str = "Nats-Request-Info";

#[derive(Clone)]
pub(crate) struct NatsBackend {
    client: Client,
    closed: watch::Receiver<bool>,
    reconnects: watch::Receiver<u64>,
    close_limit: Duration,
    jetstream_domain: Option<String>,
    kv_replicas: usize,
    lease_ttl: Duration,
}

/// What the event callback keeps between events.
struct EventLog {
    connected: watch::Sender<bool>,
    closed: watch::Sender<bool>,
    reconnects: watch::Sender<u64>,
    slow_consumers: AtomicU32,
}

impl NatsBackend {
    /// Waits for the first `Connected` event, up to `connect_timeout_ms`.
    pub(crate) async fn connect(
        config: &NatsConfig,
        common: &BrokerConfig,
        identity: &Identity,
    ) -> Result<Self, BrokerError> {
        let (connected, mut connected_rx) = watch::channel(false);
        let (closed, closed_rx) = watch::channel(false);
        let (reconnects, reconnects_rx) = watch::channel(0);
        let log = Arc::new(EventLog {
            connected,
            closed,
            reconnects,
            slow_consumers: AtomicU32::new(0),
        });

        let name = format!(
            "{}-{}-{}",
            identity.scope.as_str(),
            identity.kind.label(),
            identity.id.get()
        );

        let mut options = ConnectOptions::new()
            .name(name)
            .max_reconnects(None)
            .retry_on_initial_connect()
            .subscription_capacity(common.subscription_capacity)
            .request_timeout(None)
            .event_callback(move |event| {
                let log = log.clone();
                async move { log.record(event) }
            });

        if let Some(path) = &config.credentials_file {
            let loaded = options.credentials_file(path).await;
            options = loaded.map_err(|error| {
                BrokerError::Connect(format!("nats credentials {}: {error}", path.display()))
            })?;
        }

        if let Some(token) = &config.token {
            options = options.token(token.clone());
        }

        if let (Some(user), Some(password)) = (&config.user, &config.password) {
            options = options.user_and_password(user.clone(), password.clone());
        }

        let client = options.connect(config.urls.as_slice()).await;
        let client = client.map_err(BackendError::from)?;
        let wait = Duration::from_millis(common.connect_timeout_ms);
        let first = connected_rx.wait_for(|connected| *connected);
        if !matches!(tokio::time::timeout(wait, first).await, Ok(Ok(_))) {
            let urls = config.printable_urls().join(", ");
            return Err(BrokerError::Connect(format!(
                "no nats server on {urls} after {wait:?}"
            )));
        }

        Ok(Self {
            client,
            closed: closed_rx,
            reconnects: reconnects_rx,
            close_limit: Duration::from_millis(common.request_timeout_ms),
            jetstream_domain: config.jetstream_domain.clone(),
            kv_replicas: config.kv_replicas,
            lease_ttl: Duration::from_millis(config.lease_ttl_ms),
        })
    }

    pub(crate) fn client(&self) -> &Client {
        &self.client
    }

    pub(crate) fn request_timeout(&self) -> Duration {
        self.close_limit
    }

    pub(crate) fn jetstream_domain(&self) -> Option<&str> {
        self.jetstream_domain.as_deref()
    }

    pub(crate) fn kv_replicas(&self) -> usize {
        self.kv_replicas
    }

    pub(crate) fn lease_ttl(&self) -> Duration {
        self.lease_ttl
    }

    pub(crate) async fn publish(
        &self,
        subject: &Subject,
        payload: Bytes,
    ) -> Result<(), BackendError> {
        let size = payload.len();
        let published = self.client.publish(subject.to_string(), payload).await;

        published.map_err(|error| publish_error(error, size, self.max_payload()))
    }

    pub(crate) async fn request(
        &self,
        subject: &Subject,
        payload: Bytes,
        timeout: Duration,
    ) -> Result<Bytes, BackendError> {
        let size = payload.len();
        let request = Request::new().payload(payload).timeout(Some(timeout));
        match self.client.send_request(subject.to_string(), request).await {
            Ok(reply) => Ok(reply.payload),
            Err(error) => Err(request_error(error, size, self.max_payload())),
        }
    }

    pub(crate) async fn subscribe(
        &self,
        subject: &Subject,
        delivery: &Delivery,
    ) -> Result<Subscriber, BackendError> {
        let subject = subject.to_string();
        let subscriber = match delivery {
            Delivery::Fanout => self.client.subscribe(subject).await?,
            Delivery::Queue(group) => {
                let group = group.as_str().to_owned();
                self.client.queue_subscribe(subject, group).await?
            }
        };

        Ok(subscriber)
    }

    pub(crate) async fn reply(&self, to: &ReplyTo, payload: Bytes) -> Result<(), BackendError> {
        let size = payload.len();
        let published = self.client.publish(to.as_str().to_owned(), payload).await;

        published.map_err(|error| publish_error(error, size, self.max_payload()))
    }

    pub(crate) fn max_payload(&self) -> usize {
        self.client.max_payload()
    }

    pub(crate) fn reconnects(&self) -> watch::Receiver<u64> {
        self.reconnects.clone()
    }

    /// Flushes, then waits for `Closed`.
    ///
    /// Bounded, since the library can drop that event.
    pub(crate) async fn close(&self) {
        let mut closed = self.closed.clone();
        let drained = async {
            match self.client.drain().await {
                Ok(()) => drop(closed.wait_for(|closed| *closed).await),
                Err(error) => debug!("nats drain failed: {error}"),
            }
        };

        let finished = tokio::time::timeout(self.close_limit, drained).await;
        if finished.is_err() {
            warn!("nats did not close within {:?}", self.close_limit);
        }
    }
}

impl EventLog {
    fn record(&self, event: Event) {
        match event {
            Event::Connected => {
                info!("connected to nats");
                if self.connected.send_replace(true) {
                    metrics::reconnected(BackendKind::Nats);
                    self.reconnects.send_modify(|count| *count += 1);
                }
            }
            Event::SlowConsumer(sid) => {
                metrics::dropped(BackendKind::Nats, 1);
                let count = self.slow_consumers.fetch_add(1, Ordering::Relaxed) + 1;
                if count == 1 || count.is_power_of_two() {
                    warn!("nats dropped a message for full subscription {sid} ({count} so far)");
                }
            }
            Event::Disconnected | Event::LameDuckMode => warn!("nats: {event}"),
            Event::ServerError(error) => warn!("nats server error: {error}"),
            Event::ClientError(error) => warn!("nats client error: {error}"),
            Event::Closed => {
                debug!("nats: {event}");
                self.closed.send_replace(true);
            }
            Event::Draining => debug!("nats: {event}"),
        }
    }
}

/// Skips a message whose subject is not one of ours.
///
/// Exact subscriptions should never see one.
pub(crate) async fn next_message(subscriber: &mut Subscriber) -> Option<RawMessage> {
    loop {
        let message = subscriber.next().await?;
        let subject = match Subject::parse(message.subject.as_str()) {
            Ok(subject) => subject,
            Err(error) => {
                warn!(
                    "nats delivered {} to an exact subscription: {error}",
                    message.subject
                );
                continue;
            }
        };

        let reply = message.reply.map(|reply| ReplyTo::new(reply.as_str()));
        let nats_account = request_account(message.headers.as_ref());

        return Some(RawMessage {
            subject,
            reply,
            payload: message.payload,
            nats_account,
        });
    }
}

/// The `Nats-Request-Info` account; a header that doesn't parse names the empty account.
fn request_account(headers: Option<&HeaderMap>) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct RequestInfo {
        #[serde(default)]
        acc: String,
    }

    let info = headers?.get(REQUEST_INFO)?;
    let parsed = serde_json::from_str::<RequestInfo>(info.as_str());

    Some(parsed.map(|info| info.acc).unwrap_or_default())
}

/// The library checks its own `max_payload`, which a reconnect can lower after ours passed.
fn publish_error(error: PublishError, size: usize, limit: usize) -> BackendError {
    match error.kind() {
        PublishErrorKind::MaxPayloadExceeded => BackendError::PayloadTooLarge { size, limit },
        PublishErrorKind::InvalidSubject | PublishErrorKind::Send => {
            BackendError::NatsPublish(error)
        }
    }
}

/// `size` and `limit` only show up in `PayloadTooLarge`.
fn request_error(error: RequestError, size: usize, limit: usize) -> BackendError {
    match error.kind() {
        RequestErrorKind::NoResponders => BackendError::NoResponders,
        RequestErrorKind::TimedOut => BackendError::Timeout,
        RequestErrorKind::MaxPayloadExceeded => BackendError::PayloadTooLarge { size, limit },
        RequestErrorKind::InvalidSubject | RequestErrorKind::Other => {
            BackendError::NatsRequest(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use crate::address::identity::{Region, Scope, ServerId, ServiceKind};
    use crate::config::BackendConfig;

    use super::*;

    /// Set to a server such as `nats://127.0.0.1:4222` to run the tests that need one.
    const TEST_URL: &str = "OPEN_SHEN_TEST_NATS_URL";

    #[test]
    fn request_errors_map_to_the_backend_errors_of_the_same_meaning() {
        let error = |kind| request_error(RequestError::new(kind), 20, 10);

        assert!(matches!(
            error(RequestErrorKind::NoResponders),
            BackendError::NoResponders
        ));
        assert!(matches!(
            error(RequestErrorKind::TimedOut),
            BackendError::Timeout
        ));
        assert!(matches!(
            error(RequestErrorKind::MaxPayloadExceeded),
            BackendError::PayloadTooLarge { size: 20, limit: 10 }
        ));
        for kind in [RequestErrorKind::InvalidSubject, RequestErrorKind::Other] {
            assert!(matches!(error(kind), BackendError::NatsRequest(_)));
        }
    }

    #[test]
    fn an_oversized_publish_is_payload_too_large_and_the_rest_nats_publish() {
        let error = |kind| publish_error(PublishError::new(kind), 20, 10);

        assert!(matches!(
            error(PublishErrorKind::MaxPayloadExceeded),
            BackendError::PayloadTooLarge { size: 20, limit: 10 }
        ));
        for kind in [PublishErrorKind::InvalidSubject, PublishErrorKind::Send] {
            assert!(matches!(error(kind), BackendError::NatsPublish(_)));
        }
    }

    fn headers(info: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(REQUEST_INFO, info);
        headers
    }

    #[test]
    fn request_account_reads_acc_from_the_request_info_header() {
        let info = r#"{"acc":"region_eu","rtt":1250000,"svc":"infra"}"#;

        assert_eq!(
            request_account(Some(&headers(info))).as_deref(),
            Some("region_eu")
        );
    }

    #[test]
    fn a_request_without_the_header_names_no_account() {
        let mut other = HeaderMap::new();
        other.insert("Nats-Msg-Id", "1");

        assert_eq!(request_account(None), None);
        assert_eq!(request_account(Some(&other)), None);
    }

    #[test]
    fn a_request_info_header_that_does_not_parse_names_the_empty_account() {
        for info in ["not json", "{}", r#"{"acc":7}"#] {
            assert_eq!(
                request_account(Some(&headers(info))).as_deref(),
                Some(""),
                "{info}"
            );
        }
    }

    fn test_scope(rule: &str) -> Scope {
        Scope::Region(Region::new(&format!("{rule}_{}", std::process::id())).unwrap())
    }

    async fn connect(url: &str, scope: &Scope) -> NatsBackend {
        let text =
            format!("kind = \"nats\"\nconnect_timeout_ms = 5000\n[nats]\nurls = [\"{url}\"]");
        let config: BrokerConfig = toml::from_str(&text).unwrap();
        let BackendConfig::Nats { nats } = &config.backend else {
            unreachable!("built as a nats config");
        };

        let identity = Identity::new(scope.clone(), ServiceKind::Game, ServerId::new(1).unwrap());

        NatsBackend::connect(nats, &config, &identity.unwrap())
            .await
            .unwrap()
    }

    fn current_thread() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    /// Here rather than in `conformance.rs`, which cannot reach the client to force a reconnect.
    #[tokio::test]
    async fn s11_subscriptions_survive_a_reconnect() {
        let Ok(url) = std::env::var(TEST_URL) else {
            eprintln!("skipped: {TEST_URL} is not set");
            return;
        };

        let scope = test_scope("s11");
        let backend = connect(&url, &scope).await;
        let subject = Subject::any(&scope, ServiceKind::Game, "test.news").unwrap();
        let mut subscriber = backend
            .subscribe(&subject, &Delivery::Fanout)
            .await
            .unwrap();

        backend.client.force_reconnect().await.unwrap();
        let statistics = backend.client.statistics();
        let reconnected = async {
            while statistics.connects.load(Ordering::Relaxed) < 2 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };

        tokio::time::timeout(Duration::from_secs(5), reconnected)
            .await
            .expect("the client never reconnected");
        backend
            .publish(&subject, Bytes::from_static(b"after"))
            .await
            .unwrap();

        let next = tokio::time::timeout(Duration::from_secs(5), next_message(&mut subscriber));
        let message = next
            .await
            .expect("nothing arrived after the reconnect")
            .unwrap();
        assert_eq!(message.payload, "after");
        backend.close().await;
    }

    #[test]
    fn close_sends_what_was_published_before_it() {
        let Ok(url) = std::env::var(TEST_URL) else {
            eprintln!("skipped: {TEST_URL} is not set");
            return;
        };

        let scope = test_scope("close");
        let subject = Subject::any(&scope, ServiceKind::Game, "test.news").unwrap();
        let unserved = Subject::any(&scope, ServiceKind::Game, "test.unserved").unwrap();
        let receiver = current_thread();
        let (listener, mut subscriber) = receiver.block_on(async {
            let listener = connect(&url, &scope).await;
            let subscriber = listener.subscribe(&subject, &Delivery::Fanout).await;
            let settled = listener.request(&unserved, Bytes::new(), Duration::from_secs(5));
            assert!(matches!(settled.await, Err(BackendError::NoResponders)));
            (listener, subscriber.unwrap())
        });

        // Dropping the runtime stops the library's connection task, so only `close` can flush.
        let sender = current_thread();
        sender.block_on(async {
            let backend = connect(&url, &scope).await;
            let last = Bytes::from_static(b"last words");
            backend.publish(&subject, last).await.unwrap();

            let started = Instant::now();
            backend.close().await;
            let took = started.elapsed();
            assert!(
                took < Duration::from_secs(2),
                "close sat out its limit: {took:?}"
            );
        });

        drop(sender);

        receiver.block_on(async {
            let next = tokio::time::timeout(Duration::from_secs(5), next_message(&mut subscriber));
            let message = next
                .await
                .expect("the publish before close was lost")
                .unwrap();
            assert_eq!(message.payload, "last words");
            listener.close().await;
        });
    }
}
