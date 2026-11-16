//! Delivery rules S1 to S11, run against every backend.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use open_shen_transport::proto::Envelope;
use open_shen_transport::{
    Broker, BrokerConfig, BrokerError, Context, Delivery, Identity, InProcessBus, QueueGroup,
    Region, Rpc, Scope, ServerId, ServiceKind, Subscription, Topic,
};

/// Any generated message serves as a body; `uid` numbers it, `error` pads it.
const NEWS: Topic<Envelope> = Topic::new(ServiceKind::Game, "test.news");
const OTHER: Topic<Envelope> = Topic::new(ServiceKind::Game, "test.other");
const ECHO: Rpc<Envelope, Envelope> = Rpc::new(ServiceKind::Game, "test.echo");

/// S8's per-subscription buffer.
const CAPACITY: usize = 4;
/// How long a subscription must stay silent to count as having nothing more.
const QUIET: Duration = Duration::from_millis(50);

enum Harness {
    InProcess(InProcessBus),
}

impl Harness {
    fn in_process() -> Self {
        Self::InProcess(InProcessBus::new())
    }

    async fn broker(&self) -> Broker {
        self.broker_with(4096).await
    }

    async fn broker_with(&self, capacity: usize) -> Broker {
        static NEXT_ID: AtomicU32 = AtomicU32::new(1);
        let id = ServerId::new(NEXT_ID.fetch_add(1, Ordering::Relaxed)).unwrap();
        let scope = Scope::Region(Region::new("dev").unwrap());
        let identity = Identity::new(scope, ServiceKind::Game, id).unwrap();
        let config = config("kind = \"in_process\"", capacity);
        match self {
            Self::InProcess(bus) => Broker::in_process(bus, identity, &config),
        }
    }
}

fn config(backend: &str, capacity: usize) -> BrokerConfig {
    toml::from_str(&format!("{backend}\nsubscription_capacity = {capacity}\n")).unwrap()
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
    broker
        .subscribe(&broker.topic(&NEWS), delivery)
        .await
        .unwrap()
}

async fn next_uid(subscription: &mut Subscription<Envelope>) -> u32 {
    subscription.next().await.unwrap().message.uid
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
        seen.push(next_uid(member).await);
        seen.push(next_uid(member).await);
    }
    seen.sort_unstable();
    assert_eq!(seen, [0, 1, 2, 3]);
    for uid in 0..4 {
        assert_eq!(next_uid(&mut node_member).await, uid);
    }
    for member in &mut game_members {
        assert!(is_quiet(member).await);
    }
    assert!(is_quiet(&mut node_member).await);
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
}

async fn s6(harness: Harness) {
    let client = harness.broker().await;
    let route = client.route(&ECHO);
    let context = Context::default();

    let result = client
        .request_with_timeout(&route, &numbered(1), &context, Duration::MAX)
        .await;

    assert!(matches!(result, Err(BrokerError::NoResponders { .. })));
}

async fn s7(harness: Harness, timeout: Duration) {
    let (server, client) = (harness.broker().await, harness.broker().await);
    let mut service = server
        .serve(&server.route(&ECHO), Delivery::Fanout)
        .await
        .unwrap();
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
}

async fn s9(harness: Harness) {
    let broker = harness.broker().await;
    let huge = Envelope {
        error: "x".repeat(8 * 1024 * 1024),
        ..Envelope::default()
    };

    let result = broker
        .publish(&broker.topic(&NEWS), &huge, &Context::default())
        .await;

    assert!(matches!(result, Err(BrokerError::PayloadTooLarge { .. })));
}

async fn s10(harness: Harness) {
    let broker = harness.broker().await;
    let mut subscription = subscribe(&broker, Delivery::Fanout).await;

    publish(&broker, &NEWS, 7).await;

    assert_eq!(next_uid(&mut subscription).await, 7);
}

mod in_process {
    use super::*;

    #[tokio::test]
    async fn s1_publish_without_subscribers_succeeds() {
        s1(Harness::in_process()).await;
    }

    #[tokio::test]
    async fn s2_every_fanout_subscription_receives_one_copy() {
        s2(Harness::in_process()).await;
    }

    #[tokio::test]
    async fn s3_each_queue_group_gives_one_copy_to_one_member() {
        s3(Harness::in_process()).await;
    }

    #[tokio::test]
    async fn s4_one_brokers_messages_arrive_in_publish_order() {
        s4(Harness::in_process()).await;
    }

    #[tokio::test]
    async fn s5_request_resolves_with_the_first_reply() {
        s5(Harness::in_process()).await;
    }

    #[tokio::test]
    async fn s6_request_without_a_subscription_fails_with_no_responders() {
        s6(Harness::in_process()).await;
    }

    #[tokio::test(start_paused = true)]
    async fn s7_request_to_a_silent_responder_times_out() {
        s7(Harness::in_process(), Duration::from_secs(5)).await;
    }

    #[tokio::test]
    async fn s8_full_subscription_drops_for_that_subscription_only() {
        s8(Harness::in_process()).await;
    }

    #[tokio::test]
    async fn s9_payload_over_the_limit_fails_at_the_sender() {
        s9(Harness::in_process()).await;
    }

    #[tokio::test]
    async fn s10_broker_receives_its_own_publications() {
        s10(Harness::in_process()).await;
    }
}
