use std::collections::BTreeSet;
use std::time::Duration;

use open_shen_multi::{MultiConfig, MultiError, MultiService, run};
use open_shen_resources::ResourcesConfig;
use open_shen_transport::catalogue::{multi, node};
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{GetFriendsReq, GetMailsReq, ListServersRsp, ServerInfo};
use open_shen_transport::{
    Broker, BrokerConfig, BrokerError, Context, Delivery, FailStatus, Identity, InProcessBus,
    QueueGroup, Region, Scope, ServerId, ServiceKind,
};
use tokio::task::JoinSet;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

fn broker(bus: &InProcessBus, kind: ServiceKind, id: u32) -> Broker {
    let scope = Scope::Region(Region::new("dev").unwrap());
    let identity = Identity::new(scope, kind, ServerId::new(id).unwrap()).unwrap();
    let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
    Broker::in_process(bus, identity, &config)
}

/// Answers `server.list` with `servers`.
///
/// Registrations go unanswered, which presence retries.
async fn fake_node(bus: &InProcessBus, servers: Vec<ServerInfo>, tasks: &mut JoinSet<()>) {
    let node = broker(bus, ServiceKind::Node, 1);
    let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
    let mut list = node
        .serve(&node.route(&node::SERVER_LIST), group)
        .await
        .unwrap();
    tasks.spawn(async move {
        while let Some(request) = list.next().await {
            let reply = ListServersRsp {
                servers: servers.clone(),
                ..ListServersRsp::default()
            };
            request.reply(&reply).await.unwrap();
        }
    });
}

const PACK: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../crates/open-shen-resources/tests/fixtures/pack-minimal"
);

fn config(services: &[MultiService], partitions: u16, serve: &[u16]) -> MultiConfig {
    MultiConfig {
        services: services.to_vec(),
        partitions,
        serve: serve.iter().copied().map(Partition).collect(),
        resources: ResourcesConfig { path: PACK.into() },
        ..MultiConfig::default()
    }
}

#[tokio::test(start_paused = true)]
async fn a_second_multi_serving_the_same_mail_partition_refuses_to_start() {
    let (bus, mut tasks, shutdown) = (
        InProcessBus::new(),
        JoinSet::new(),
        CancellationToken::new(),
    );
    fake_node(&bus, Vec::new(), &mut tasks).await;
    let first = config(&[MultiService::Mail, MultiService::Social], 2, &[0, 1]);
    let running = tokio::spawn(run(
        first,
        broker(&bus, ServiceKind::Multi, 1),
        shutdown.clone(),
    ));
    tokio::time::sleep(Duration::from_secs(1)).await;

    let second = config(&[MultiService::Mail], 2, &[1]);
    let refused = run(
        second,
        broker(&bus, ServiceKind::Multi, 2),
        shutdown.clone(),
    )
    .await;
    assert!(
        matches!(
            refused,
            Err(MultiError::AnotherInstance(
                MultiService::Mail,
                Partition(1)
            ))
        ),
        "{refused:?}"
    );

    shutdown.cancel();
    running.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_multi_with_another_partition_count_refuses_to_start() {
    let (bus, mut tasks) = (InProcessBus::new(), JoinSet::new());
    let count = std::num::NonZeroU16::new(3).unwrap();
    let registered = ServerInfo {
        kind: u32::from(ServiceKind::Multi as u8),
        server_id: 2,
        endpoints: vec![PartitionMap::new(count).endpoint(&[Partition(0)])],
        ..ServerInfo::default()
    };
    fake_node(&bus, vec![registered], &mut tasks).await;

    let ours = config(&[MultiService::Mail], 2, &[1]);
    let refused = run(
        ours,
        broker(&bus, ServiceKind::Multi, 1),
        CancellationToken::new(),
    )
    .await;
    assert!(
        matches!(
            refused,
            Err(MultiError::PartitionCountMismatch { region: 3, configured: 2 })
        ),
        "{refused:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_multi_with_no_services_refuses_to_start() {
    let bus = InProcessBus::new();
    let empty = config(&[], 1, &[]);
    let refused = run(
        empty,
        broker(&bus, ServiceKind::Multi, 1),
        CancellationToken::new(),
    )
    .await;
    assert!(
        matches!(refused, Err(MultiError::NoServices)),
        "{refused:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_multi_left_with_only_skipped_region_wide_services_refuses_to_start() {
    let (bus, mut tasks) = (InProcessBus::new(), JoinSet::new());
    fake_node(&bus, Vec::new(), &mut tasks).await;

    let off_region = config(&[MultiService::Activity], 2, &[1]);
    let refused = run(
        off_region,
        broker(&bus, ServiceKind::Multi, 1),
        CancellationToken::new(),
    )
    .await;
    assert!(
        matches!(refused, Err(MultiError::NoServices)),
        "{refused:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_running_multi_serves_the_mail_subjects_of_its_partitions_only() {
    let (bus, mut tasks, shutdown) = (
        InProcessBus::new(),
        JoinSet::new(),
        CancellationToken::new(),
    );
    fake_node(&bus, Vec::new(), &mut tasks).await;
    let ours = config(&[MultiService::Mail], 2, &[1]);
    let running = tokio::spawn(run(
        ours,
        broker(&bus, ServiceKind::Multi, 1),
        shutdown.clone(),
    ));
    tokio::time::sleep(Duration::from_secs(1)).await;

    let game = broker(&bus, ServiceKind::Game, 4);
    let request = GetMailsReq { uid: 7, ..GetMailsReq::default() };
    let ours = game.route_part(&multi::MAIL_LIST, 1);
    let answered = game.request(&ours, &request, &Context::default()).await;
    assert!(
        matches!(
            answered,
            Err(BrokerError::Remote { status: FailStatus::Unavailable, .. })
        ),
        "no dbgate, so the served partition answers unavailable: {answered:?}"
    );
    let other = game.route_part(&multi::MAIL_LIST, 0);
    let unserved = game.request(&other, &request, &Context::default()).await;
    assert!(
        matches!(unserved, Err(BrokerError::NoResponders { .. })),
        "{unserved:?}"
    );

    shutdown.cancel();
    running.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_running_multi_serves_the_social_subjects_of_its_partitions_only() {
    let (bus, mut tasks, shutdown) = (
        InProcessBus::new(),
        JoinSet::new(),
        CancellationToken::new(),
    );
    fake_node(&bus, Vec::new(), &mut tasks).await;
    let ours = config(&[MultiService::Social], 2, &[1]);
    let running = tokio::spawn(run(
        ours,
        broker(&bus, ServiceKind::Multi, 1),
        shutdown.clone(),
    ));
    tokio::time::sleep(Duration::from_secs(1)).await;

    let game = broker(&bus, ServiceKind::Game, 4);
    let request = GetFriendsReq { uid: 7, ..GetFriendsReq::default() };
    let ours = game.route_part(&multi::SOCIAL_FRIEND_LIST, 1);
    let answered = game.request(&ours, &request, &Context::default()).await;
    assert!(
        matches!(
            answered,
            Err(BrokerError::Remote { status: FailStatus::Unavailable, .. })
        ),
        "no dbgate, so the served partition answers unavailable: {answered:?}"
    );
    let other = game.route_part(&multi::SOCIAL_FRIEND_LIST, 0);
    let unserved = game.request(&other, &request, &Context::default()).await;
    assert!(
        matches!(unserved, Err(BrokerError::NoResponders { .. })),
        "{unserved:?}"
    );

    shutdown.cancel();
    running.await.unwrap().unwrap();
}

const JETSTREAM_URL: &str = "OPEN_SHEN_TEST_JETSTREAM_URL";

/// The pause the human accepted when a multi dies, at the default 6 s lease ttl.
const FAILOVER_BUDGET: Duration = Duration::from_secs(15);

/// A NATS broker in `region`, with JetStream in domain `hub` as CI starts it.
async fn nats_broker(region: &str, kind: ServiceKind, id: u32) -> Broker {
    let url =
        std::env::var(JETSTREAM_URL).unwrap_or_else(|_| panic!("{JETSTREAM_URL} must be set"));
    let scope = Scope::Region(Region::new(region).unwrap());
    let identity = Identity::new(scope, kind, ServerId::new(id).unwrap()).unwrap();
    let text = format!(
        "kind = \"nats\"\nrequest_timeout_ms = 2000\n[nats]\n{}jetstream_domain = \"hub\"\n",
        nats_keys(&url)
    );
    let config: BrokerConfig = toml::from_str(&text).unwrap();

    Broker::connect(&config, identity).await.unwrap()
}

/// The URL as broker keys; async-nats ignores a login in the URL, so it moves to `user`.
fn nats_keys(url: &str) -> String {
    let login = url.split_once("://").and_then(|(scheme, rest)| {
        let (login, host) = rest.rsplit_once('@')?;
        let (user, password) = login.split_once(':')?;
        Some(format!(
            "urls = [\"{scheme}://{host}\"]\nuser = \"{user}\"\npassword = \"{password}\"\n"
        ))
    });

    login.unwrap_or_else(|| format!("urls = [\"{url}\"]\n"))
}

/// The partitions whose mail subjects someone answers; with no dbgate a served one is unavailable.
async fn answered(game: &Broker, count: u16) -> BTreeSet<u16> {
    let mut answered = BTreeSet::new();
    for partition in 0..count {
        let request = GetMailsReq {
            uid: u32::from(partition),
            ..GetMailsReq::default()
        };
        let route = game.route_part(&multi::MAIL_LIST, partition);
        match game.request(&route, &request, &Context::default()).await {
            Err(BrokerError::NoResponders { .. }) => {}
            Err(BrokerError::Remote { status: FailStatus::Unavailable, .. }) => {
                answered.insert(partition);
            }
            other => panic!("partition {partition}: {other:?}"),
        }
    }

    answered
}

#[tokio::test]
#[ignore = "needs a JetStream server at OPEN_SHEN_TEST_JETSTREAM_URL"]
async fn two_multis_on_jetstream_split_the_partitions_and_a_dead_ones_move_within_the_budget() {
    let region = format!("leases{}", std::process::id());
    let node = nats_broker(&region, ServiceKind::Node, 1).await;
    let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
    let mut list = node
        .serve(&node.route(&node::SERVER_LIST), group)
        .await
        .unwrap();
    tokio::spawn(async move {
        while let Some(request) = list.next().await {
            request.reply(&ListServersRsp::default()).await.unwrap();
        }
    });

    let shutdown = CancellationToken::new();
    let mut multis = Vec::new();
    for id in [1, 2] {
        let broker = nats_broker(&region, ServiceKind::Multi, id).await;
        let mail = config(&[MultiService::Mail], 4, &[]);
        multis.push(tokio::spawn(run(mail, broker, shutdown.clone())));
    }
    let game = nats_broker(&region, ServiceKind::Game, 4).await;
    let all: BTreeSet<u16> = (0..4).collect();
    let started = Instant::now();
    while answered(&game, 4).await != all {
        assert!(
            started.elapsed() < Duration::from_secs(40),
            "never served every partition"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }

    multis[0].abort();
    let died = Instant::now();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let left = answered(&game, 4).await;
    assert!(
        !left.is_empty() && left != all,
        "each multi held part of the region: {left:?}"
    );
    while answered(&game, 4).await != all {
        assert!(
            died.elapsed() < FAILOVER_BUDGET,
            "still dark after {:?}",
            died.elapsed()
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    println!("failover took {:?}", died.elapsed());

    shutdown.cancel();
    multis.remove(1).await.unwrap().unwrap();
}
