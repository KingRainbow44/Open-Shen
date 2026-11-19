//! Delivery rules S1 to S11, run against every backend.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use open_shen_transport::hub::{HubHandle, serve_hub};
use open_shen_transport::proto::Envelope;
use open_shen_transport::{
    BackendConfig, Broker, BrokerConfig, BrokerError, Context, Delivery, Identity, InProcessBus,
    QueueGroup, Region, Rpc, Scope, ServerId, ServiceKind, Subscription, Topic,
};
use tokio_util::sync::CancellationToken;

/// Any generated message serves as a body; `uid` numbers it, `error` pads it.
const NEWS: Topic<Envelope> = Topic::new(ServiceKind::Game, "test.news");
const OTHER: Topic<Envelope> = Topic::new(ServiceKind::Game, "test.other");
const ECHO: Rpc<Envelope, Envelope> = Rpc::new(ServiceKind::Game, "test.echo");
const UNSERVED: Rpc<Envelope, Envelope> = Rpc::new(ServiceKind::Game, "test.unserved");

/// S8's per-subscription buffer.
const CAPACITY: usize = 4;
/// How long a subscription must stay silent to count as having nothing more.
const QUIET: Duration = Duration::from_millis(50);
/// A lost message fails the rule after this long instead of hanging the suite.
const WAIT: Duration = Duration::from_secs(5);
/// Set to a server such as `nats://127.0.0.1:4222` to run the NATS rules.
const NATS_URL: &str = "OPEN_SHEN_TEST_NATS_URL";

enum Harness {
    InProcess(InProcessBus),
    Hub {
        config: BrokerConfig,
        path: PathBuf,
        handle: Mutex<Option<HubHandle>>,
    },
    /// Every harness on one shared server gets its own region, so parallel rules never cross.
    Nats {
        config: BrokerConfig,
        region: Region,
    },
}

impl Harness {
    fn in_process() -> Self {
        Self::InProcess(InProcessBus::new())
    }

    /// A hub on a fresh Unix socket, without a secret.
    async fn hub() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "open-shen-conformance-{}-{}.sock",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        let backend = format!(
            "kind = \"hub\"\n[hub]\naddress = \"unix:{}\"\nserve = true",
            path.display()
        );
        let config: BrokerConfig = toml::from_str(&backend).unwrap();
        let handle = Mutex::new(Some(Self::serve(&config).await));
        Self::Hub {
            config,
            path,
            handle,
        }
    }

    /// `None`, after a skip line, when `OPEN_SHEN_TEST_NATS_URL` is unset.
    fn nats() -> Option<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let Ok(url) = std::env::var(NATS_URL) else {
            eprintln!("skipped: {NATS_URL} is not set");
            return None;
        };
        let text =
            format!("kind = \"nats\"\nconnect_timeout_ms = 5000\n[nats]\nurls = [\"{url}\"]");
        let config = toml::from_str(&text).unwrap();
        let region = format!(
            "conformance_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let region = Region::new(&region).unwrap();
        Some(Self::Nats { config, region })
    }

    async fn serve(config: &BrokerConfig) -> HubHandle {
        let BackendConfig::Hub { hub } = &config.backend else {
            unreachable!("built as a hub config");
        };
        serve_hub(hub, CancellationToken::new()).await.unwrap()
    }

    /// Stops the hub and serves a fresh one on the same socket.
    async fn restart(&self) {
        let Self::Hub { config, handle, .. } = self else {
            unreachable!("only the hub reconnects");
        };
        let old = handle.lock().unwrap().take().unwrap();
        old.stop().await;
        let new = Self::serve(config).await;
        *handle.lock().unwrap() = Some(new);
    }

    async fn stop(self) {
        if let Self::Hub { path, handle, .. } = self {
            let handle = handle.into_inner().unwrap();
            if let Some(handle) = handle {
                handle.stop().await;
            }
            assert!(!path.exists());
        }
    }

    async fn broker(&self) -> Broker {
        self.broker_with(4096).await
    }

    async fn broker_with(&self, capacity: usize) -> Broker {
        static NEXT_ID: AtomicU32 = AtomicU32::new(1);
        let id = ServerId::new(NEXT_ID.fetch_add(1, Ordering::Relaxed)).unwrap();
        let region = match self {
            Self::Nats { region, .. } => region.clone(),
            _ => Region::new("dev").unwrap(),
        };
        let identity = Identity::new(Scope::Region(region), ServiceKind::Game, id).unwrap();
        match self {
            Self::InProcess(bus) => {
                let config = toml::from_str("kind = \"in_process\"").unwrap();
                Broker::in_process(bus, identity, &with_capacity(config, capacity))
            }
            Self::Hub { config, .. } | Self::Nats { config, .. } => {
                let config = with_capacity(config.clone(), capacity);
                Broker::connect(&config, identity).await.unwrap()
            }
        }
    }
}

fn with_capacity(mut config: BrokerConfig, capacity: usize) -> BrokerConfig {
    config.subscription_capacity = capacity;
    config
}

fn numbered(uid: u32) -> Envelope {
    Envelope {
        uid,
        ..Envelope::default()
    }
}

async fn publish(broker: &Broker, topic: &Topic<Envelope>, uid: u32) {
    let route = broker.topic(topic);
    broker
        .publish(&route, &numbered(uid), &Context::default())
        .await
        .unwrap();
}

async fn subscribe(broker: &Broker, delivery: Delivery) -> Subscription<Envelope> {
    let subscription = broker.subscribe(&broker.topic(&NEWS), delivery).await;
    settle(broker).await;
    subscription.unwrap()
}

/// A round trip on `broker`'s connection: NATS and the hub return from subscribe before the
/// server holds the subscription, and another connection's publish can overtake it.
async fn settle(broker: &Broker) {
    let route = broker.route(&UNSERVED);
    let result = broker
        .request(&route, &numbered(0), &Context::default())
        .await;
    assert!(matches!(result, Err(BrokerError::NoResponders { .. })));
}

async fn next_uid(subscription: &mut Subscription<Envelope>) -> u32 {
    let next = tokio::time::timeout(WAIT, subscription.next()).await;
    next.expect("no message arrived").unwrap().message.uid
}

/// Every uid the subscription receives until it goes quiet.
async fn drain_uids(subscription: &mut Subscription<Envelope>) -> Vec<u32> {
    let mut uids = Vec::new();
    while let Ok(Some(incoming)) = tokio::time::timeout(QUIET, subscription.next()).await {
        uids.push(incoming.message.uid);
    }
    uids
}

async fn is_quiet(subscription: &mut Subscription<Envelope>) -> bool {
    tokio::time::timeout(QUIET, subscription.next())
        .await
        .is_err()
}

async fn s1(harness: Harness) {
    let broker = harness.broker().await;
    let mut other = broker
        .subscribe(&broker.topic(&OTHER), Delivery::Fanout)
        .await
        .unwrap();

    publish(&broker, &NEWS, 1).await;

    assert!(is_quiet(&mut other).await);
    harness.stop().await;
}

async fn s2(harness: Harness) {
    let publisher = harness.broker().await;
    let (first, second) = (harness.broker().await, harness.broker().await);
    let mut subscriptions = vec![
        subscribe(&first, Delivery::Fanout).await,
        subscribe(&first, Delivery::Fanout).await,
        subscribe(&second, Delivery::Fanout).await,
    ];

    publish(&publisher, &NEWS, 1).await;
    publish(&publisher, &NEWS, 2).await;

    for subscription in &mut subscriptions {
        assert_eq!(next_uid(subscription).await, 1);
        assert_eq!(
            next_uid(subscription).await,
            2,
            "a second copy of 1 arrived"
        );
    }
    harness.stop().await;
}

async fn s3(harness: Harness) {
    let publisher = harness.broker().await;
    let game = QueueGroup::service(ServiceKind::Game);
    let node = QueueGroup::service(ServiceKind::Node);
    let mut game_members = Vec::new();
    for _ in 0..2 {
        let member = harness.broker().await;
        game_members.push(subscribe(&member, Delivery::Queue(game.clone())).await);
    }
    let mut node_member = subscribe(&harness.broker().await, Delivery::Queue(node)).await;

    for uid in 0..4 {
        publish(&publisher, &NEWS, uid).await;
    }

    let mut seen = Vec::new();
    for member in &mut game_members {
        seen.extend(drain_uids(member).await);
    }
    seen.sort_unstable();
    assert_eq!(seen, [0, 1, 2, 3]);
    assert_eq!(drain_uids(&mut node_member).await, [0, 1, 2, 3]);
    harness.stop().await;
}

async fn s4(harness: Harness) {
    let (publisher, receiver) = (harness.broker().await, harness.broker().await);
    let mut subscription = subscribe(&receiver, Delivery::Fanout).await;

    for uid in 0..100 {
        publish(&publisher, &NEWS, uid).await;
    }

    for uid in 0..100 {
        assert_eq!(next_uid(&mut subscription).await, uid);
    }
    harness.stop().await;
}

async fn s5(harness: Harness) {
    let client = harness.broker().await;
    let mut handlers = Vec::new();
    for marker in 1..=2 {
        let server = harness.broker().await;
        let mut service = server
            .serve(&server.route(&ECHO), Delivery::Fanout)
            .await
            .unwrap();
        settle(&server).await;
        handlers.push(tokio::spawn(async move {
            let _server = server;
            while let Some(request) = service.next().await {
                let uid = request.message.uid * 10 + marker;
                request.reply(&numbered(uid)).await.unwrap();
            }
        }));
    }
    let route = client.route(&ECHO);

    let first = client
        .request(&route, &numbered(1), &Context::default())
        .await
        .unwrap();
    let second = client
        .request(&route, &numbered(2), &Context::default())
        .await
        .unwrap();

    assert!([11, 12].contains(&first.uid), "{}", first.uid);
    assert!(
        [21, 22].contains(&second.uid),
        "a late reply to the first request: {}",
        second.uid
    );
    for handler in handlers {
        handler.abort();
    }
    harness.stop().await;
}

async fn s6(harness: Harness) {
    let client = harness.broker().await;
    let route = client.route(&ECHO);
    let context = Context::default();

    let result = client
        .request_with_timeout(&route, &numbered(1), &context, Duration::MAX)
        .await;

    assert!(matches!(result, Err(BrokerError::NoResponders { .. })));
    harness.stop().await;
}

async fn s7(harness: Harness, timeout: Duration) {
    let (server, client) = (harness.broker().await, harness.broker().await);
    let mut service = server
        .serve(&server.route(&ECHO), Delivery::Fanout)
        .await
        .unwrap();
    settle(&server).await;
    let silent = tokio::spawn(async move {
        let mut held = Vec::new();
        while let Some(request) = service.next().await {
            held.push(request);
        }
    });
    let (route, context) = (client.route(&ECHO), Context::default());

    let result = client
        .request_with_timeout(&route, &numbered(1), &context, timeout)
        .await;

    assert!(matches!(result, Err(BrokerError::Timeout { timeout: after, .. }) if after == timeout));
    silent.abort();
    harness.stop().await;
}

async fn s8(harness: Harness) {
    let (publisher, receiver) = (harness.broker().await, harness.broker_with(CAPACITY).await);
    let mut slow = subscribe(&receiver, Delivery::Fanout).await;
    let mut fast = subscribe(&receiver, Delivery::Fanout).await;
    let total = u32::try_from(CAPACITY).unwrap() + 4;

    for uid in 0..total {
        publish(&publisher, &NEWS, uid).await;
        assert_eq!(next_uid(&mut fast).await, uid);
    }

    for uid in 0..u32::try_from(CAPACITY).unwrap() {
        assert_eq!(next_uid(&mut slow).await, uid);
    }
    assert!(
        is_quiet(&mut slow).await,
        "the full subscription was not dropped from"
    );
    harness.stop().await;
}

async fn s9(harness: Harness) {
    let broker = harness.broker().await;
    let huge = Envelope {
        error: "x".repeat(16 * 1024 * 1024),
        ..Envelope::default()
    };

    let result = broker
        .publish(&broker.topic(&NEWS), &huge, &Context::default())
        .await;

    assert!(matches!(result, Err(BrokerError::PayloadTooLarge { .. })));
    harness.stop().await;
}

async fn s10(harness: Harness) {
    let broker = harness.broker().await;
    let mut subscription = subscribe(&broker, Delivery::Fanout).await;

    publish(&broker, &NEWS, 7).await;

    assert_eq!(next_uid(&mut subscription).await, 7);
    harness.stop().await;
}

mod in_process {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn s1_publish_without_subscribers_succeeds() {
        s1(Harness::in_process()).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s2_every_fanout_subscription_receives_one_copy() {
        s2(Harness::in_process()).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s3_each_queue_group_gives_one_copy_to_one_member() {
        s3(Harness::in_process()).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s4_one_brokers_messages_arrive_in_publish_order() {
        s4(Harness::in_process()).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s5_request_resolves_with_the_first_reply() {
        s5(Harness::in_process()).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s6_request_without_a_subscription_fails_with_no_responders() {
        s6(Harness::in_process()).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s7_request_to_a_silent_responder_times_out() {
        s7(Harness::in_process(), Duration::from_secs(5)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s8_full_subscription_drops_for_that_subscription_only() {
        s8(Harness::in_process()).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s9_payload_over_the_limit_fails_at_the_sender() {
        s9(Harness::in_process()).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s10_broker_receives_its_own_publications() {
        s10(Harness::in_process()).await;
    }
}

async fn s11(harness: Harness) {
    let (publisher, receiver) = (harness.broker().await, harness.broker().await);
    let mut subscription = subscribe(&receiver, Delivery::Fanout).await;

    harness.restart().await;

    let mut delivered = false;
    for uid in 0..100 {
        publish(&publisher, &NEWS, uid).await;
        if let Ok(Some(_)) = tokio::time::timeout(QUIET, subscription.next()).await {
            delivered = true;
            break;
        }
    }
    assert!(
        delivered,
        "the subscription never received after the restart"
    );
    harness.stop().await;
}

mod hub {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn s1_publish_without_subscribers_succeeds() {
        s1(Harness::hub().await).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s2_every_fanout_subscription_receives_one_copy() {
        s2(Harness::hub().await).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s3_each_queue_group_gives_one_copy_to_one_member() {
        s3(Harness::hub().await).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s4_one_brokers_messages_arrive_in_publish_order() {
        s4(Harness::hub().await).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s5_request_resolves_with_the_first_reply() {
        s5(Harness::hub().await).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s6_request_without_a_subscription_fails_with_no_responders() {
        s6(Harness::hub().await).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s7_request_to_a_silent_responder_times_out() {
        s7(Harness::hub().await, Duration::from_secs(5)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s8_full_subscription_drops_for_that_subscription_only() {
        s8(Harness::hub().await).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s9_payload_over_the_limit_fails_at_the_sender() {
        s9(Harness::hub().await).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s10_broker_receives_its_own_publications() {
        s10(Harness::hub().await).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s11_subscriptions_survive_a_reconnect() {
        s11(Harness::hub().await).await;
    }
}

/// Real time: a paused clock would jump while the runtime waits on the server's socket.
mod nats {
    use super::*;

    #[tokio::test]
    async fn s1_publish_without_subscribers_succeeds() {
        let Some(harness) = Harness::nats() else {
            return;
        };
        s1(harness).await;
    }

    #[tokio::test]
    async fn s2_every_fanout_subscription_receives_one_copy() {
        let Some(harness) = Harness::nats() else {
            return;
        };
        s2(harness).await;
    }

    #[tokio::test]
    async fn s3_each_queue_group_gives_one_copy_to_one_member() {
        let Some(harness) = Harness::nats() else {
            return;
        };
        s3(harness).await;
    }

    #[tokio::test]
    async fn s4_one_brokers_messages_arrive_in_publish_order() {
        let Some(harness) = Harness::nats() else {
            return;
        };
        s4(harness).await;
    }

    #[tokio::test]
    async fn s5_request_resolves_with_the_first_reply() {
        let Some(harness) = Harness::nats() else {
            return;
        };
        s5(harness).await;
    }

    #[tokio::test]
    async fn s6_request_without_a_subscription_fails_with_no_responders() {
        let Some(harness) = Harness::nats() else {
            return;
        };
        s6(harness).await;
    }

    #[tokio::test]
    async fn s7_request_to_a_silent_responder_times_out() {
        let Some(harness) = Harness::nats() else {
            return;
        };
        s7(harness, Duration::from_millis(200)).await;
    }

    #[tokio::test]
    async fn s8_full_subscription_drops_for_that_subscription_only() {
        let Some(harness) = Harness::nats() else {
            return;
        };
        s8(harness).await;
    }

    #[tokio::test]
    async fn s9_payload_over_the_limit_fails_at_the_sender() {
        let Some(harness) = Harness::nats() else {
            return;
        };
        s9(harness).await;
    }

    #[tokio::test]
    async fn s10_broker_receives_its_own_publications() {
        let Some(harness) = Harness::nats() else {
            return;
        };
        s10(harness).await;
    }
}
