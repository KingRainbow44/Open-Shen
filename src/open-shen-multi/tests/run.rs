use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_multi::{MultiConfig, MultiError, MultiService, run};
use open_shen_resources::ResourcesConfig;
use open_shen_transport::catalogue::{multi, node};
use open_shen_transport::kv::Kv;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{
    AddMatchUnitReq, GetFriendsReq, GetMailsReq, GetMpStatusReq, ListServersRsp, MatchKindBin,
    MatchPlayerInfo, MpListingBin, MpSettingKind, ServerInfo, SyncMatchUnitReq,
    UpdateMpStatusNotify,
};
use open_shen_transport::{
    Broker, BrokerConfig, BrokerError, Context, Delivery, FailStatus, Identity, InProcessBus,
    QueueGroup, Region, Scope, ServerId, ServiceKind,
};
use open_shen_types::Retcode;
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
async fn a_multi_left_with_only_skipped_replicated_services_refuses_to_start() {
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

/// How long two fresh multis may take to win every partition between them.
const START_LIMIT: Duration = Duration::from_secs(40);

/// The region's partitions in the JetStream tests, so each of two multis holds some.
const PARTITIONS: u16 = 4;

/// Enough asks in a row that each multi's queue member answers some.
const ASKS: usize = 8;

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

/// Waits until each of two multis leases half of `service`'s partitions.
///
/// Until then the one that started first may serve them all.
async fn split_in_half(game: &Broker, region: &str, service: MultiService) {
    let leases = Kv::open_leases(game, &format!("{region}_multi_leases"))
        .await
        .unwrap();
    let prefix = format!("lease.{}.", service.label());
    let half = usize::from(PARTITIONS) / 2;
    let started = Instant::now();

    loop {
        let mut held = BTreeMap::new();
        for lease in leases.scan(&prefix).await.unwrap() {
            *held.entry(lease.value).or_insert(0) += 1;
        }
        if held.values().eq(&[half, half]) {
            return;
        }

        assert!(started.elapsed() < START_LIMIT, "never split: {held:?}");
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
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
        let mail = config(&[MultiService::Mail], PARTITIONS, &[]);
        multis.push(tokio::spawn(run(mail, broker, shutdown.clone())));
    }
    let game = nats_broker(&region, ServiceKind::Game, 4).await;
    let all: BTreeSet<u16> = (0..PARTITIONS).collect();
    split_in_half(&game, &region, MultiService::Mail).await;
    let started = Instant::now();
    while answered(&game, PARTITIONS).await != all {
        assert!(
            started.elapsed() < START_LIMIT,
            "never served every partition"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
    }

    multis[0].abort();
    let died = Instant::now();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let left = answered(&game, PARTITIONS).await;
    assert!(
        !left.is_empty() && left != all,
        "each multi held part of the region: {left:?}"
    );
    while answered(&game, PARTITIONS).await != all {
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

/// Node answering `server.list` with nobody, so no partition count or warm copy is seen.
async fn empty_nats_node(region: &str) {
    let node = nats_broker(region, ServiceKind::Node, 1).await;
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
}

const DUNGEONS: [u32; 4] = [5100, 5101, 5102, 5103];

fn match_partition(dungeon: u32) -> u16 {
    let count = std::num::NonZeroU16::new(PARTITIONS).unwrap();
    PartitionMap::new(count).of_key(dungeon).0
}

/// Each dungeon's unit sync retcode, or `None` while nobody serves its match partition.
async fn synced(game: &Broker) -> Vec<Option<Retcode>> {
    let mut retcodes = Vec::new();
    for (uid, dungeon) in (1..).zip(DUNGEONS) {
        let route = game.route_part(&multi::MATCH_UNIT_SYNC, match_partition(dungeon));
        let request = SyncMatchUnitReq { uid, ..SyncMatchUnitReq::default() };
        match game.request(&route, &request, &Context::default()).await {
            Ok(synced) => retcodes.push(Some(Retcode(synced.retcode))),
            Err(BrokerError::NoResponders { .. } | BrokerError::Timeout { .. }) => {
                retcodes.push(None);
            }
            Err(other) => panic!("dungeon {dungeon}: {other:?}"),
        }
    }

    retcodes
}

async fn listed_uid(game: &Broker, uid: u32) -> Option<u32> {
    let route = game.route_part(&multi::MP_STATUS_GET, 0);
    let request = GetMpStatusReq { uid, ..GetMpStatusReq::default() };
    let got = game.request(&route, &request, &Context::default()).await;

    got.ok()?.listing.map(|listing| listing.uid)
}

#[tokio::test]
#[ignore = "needs a JetStream server at OPEN_SHEN_TEST_JETSTREAM_URL"]
async fn two_multis_on_jetstream_share_the_directory_and_split_the_match_pools() {
    let region = format!("pools{}", std::process::id());
    empty_nats_node(&region).await;
    let shutdown = CancellationToken::new();
    let mut multis = Vec::new();
    for id in [1, 2] {
        let broker = nats_broker(&region, ServiceKind::Multi, id).await;
        let pools = config(&[MultiService::Mp, MultiService::Match], PARTITIONS, &[]);
        multis.push(tokio::spawn(run(pools, broker, shutdown.clone())));
    }
    let game = nats_broker(&region, ServiceKind::Game, 4).await;
    split_in_half(&game, &region, MultiService::Match).await;
    let started = Instant::now();
    while synced(&game).await.contains(&None) {
        assert!(started.elapsed() < START_LIMIT, "match never served");
        tokio::time::sleep(Duration::from_millis(250)).await;
    }

    let listing = MpListingBin {
        uid: 5,
        setting: MpSettingKind::FREE,
        ..MpListingBin::default()
    };
    let update = UpdateMpStatusNotify {
        listing: Some(listing),
        ..UpdateMpStatusNotify::default()
    };
    let route = game.topic_part(&multi::MP_STATUS_UPDATE, 0);
    game.publish(&route, &update, &Context::default())
        .await
        .unwrap();
    for (uid, dungeon) in (1..).zip(DUNGEONS) {
        let unit = AddMatchUnitReq {
            kind: MatchKindBin::DUNGEON,
            target_id: dungeon,
            players: vec![MatchPlayerInfo { uid, ..MatchPlayerInfo::default() }],
            ..AddMatchUnitReq::default()
        };
        let route = game.route_part(&multi::MATCH_UNIT_ADD, match_partition(dungeon));
        let added = game
            .request(&route, &unit, &Context::default())
            .await
            .unwrap();
        assert_eq!(Retcode(added.retcode), Retcode::SUCC, "dungeon {dungeon}");
    }
    tokio::time::sleep(Duration::from_millis(250)).await;
    for _ in 0..ASKS {
        assert_eq!(listed_uid(&game, 5).await, Some(5));
    }

    multis[0].abort();
    let died = Instant::now();
    tokio::time::sleep(Duration::from_millis(500)).await;
    for _ in 0..ASKS {
        assert_eq!(
            listed_uid(&game, 5).await,
            Some(5),
            "the other copy answers at once"
        );
    }
    let left = synced(&game).await;
    assert!(
        left.contains(&None) && left.contains(&Some(Retcode::SUCC)),
        "each multi held part of the pools: {left:?}"
    );
    let mut after = left.clone();
    while after.contains(&None) {
        assert!(died.elapsed() < FAILOVER_BUDGET, "still dark: {after:?}");
        tokio::time::sleep(Duration::from_millis(250)).await;
        after = synced(&game).await;
    }
    println!("match failover took {:?}", died.elapsed());
    let expected: Vec<Option<Retcode>> = left
        .into_iter()
        .map(|kept| kept.or(Some(Retcode::MATCH_NOT_IN_MATCH)))
        .collect();
    assert_eq!(
        after, expected,
        "kept pools keep their units, moved ones start empty"
    );

    shutdown.cancel();
    multis.remove(1).await.unwrap().unwrap();
}
