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
use tokio_util::sync::CancellationToken;

fn broker(bus: &InProcessBus, kind: ServiceKind, id: u32) -> Broker {
    let scope = Scope::Region(Region::new("dev").unwrap());
    let identity = Identity::new(scope, kind, ServerId::new(id).unwrap()).unwrap();
    let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
    Broker::in_process(bus, identity, &config)
}

/// Answers `server.list` with `servers`; registrations go unanswered, which presence retries.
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
            Err(MultiError::PartitionCountMismatch {
                region: 3,
                configured: 2
            })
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
    let request = GetMailsReq {
        uid: 7,
        ..GetMailsReq::default()
    };
    let ours = game.route_part(&multi::MAIL_LIST, 1);
    let answered = game.request(&ours, &request, &Context::default()).await;
    assert!(
        matches!(
            answered,
            Err(BrokerError::Remote {
                status: FailStatus::Unavailable,
                ..
            })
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
    let request = GetFriendsReq {
        uid: 7,
        ..GetFriendsReq::default()
    };
    let ours = game.route_part(&multi::SOCIAL_FRIEND_LIST, 1);
    let answered = game.request(&ours, &request, &Context::default()).await;
    assert!(
        matches!(
            answered,
            Err(BrokerError::Remote {
                status: FailStatus::Unavailable,
                ..
            })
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
