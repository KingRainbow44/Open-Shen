//! Node failover against a real JetStream server.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_node::{NodeConfig, NodeError, run};
use open_shen_protobuf::Message;
use open_shen_transport::catalogue::node;
use open_shen_transport::kv::Kv;
use open_shen_transport::proto::{
    CommitOutcome, LeaseBin, LoginBeginReq, LoginBeginRsp, LoginCommitReq, LoginCommitRsp,
    LoginOutcome, NicknameChangedNotify, NodeStartedNotify, PlayerNickname, RegisterServerReq,
    ServerHeartbeatReq, login_begin_req,
};
use open_shen_transport::{
    Broker, BrokerConfig, BrokerError, Context, Delivery, Identity, Region, Scope, ServerId,
    ServiceKind, Subscription,
};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// A NATS server with JetStream in domain `hub`; the test fails without it.
const JETSTREAM_URL: &str = "OPEN_SHEN_TEST_JETSTREAM_URL";
/// The same server as node sees it, such as through a delay proxy; defaults to the one above.
const NODE_URL: &str = "OPEN_SHEN_TEST_NODE_JETSTREAM_URL";
/// `[node] buckets` for every node a test starts, the default when unset.
const BUCKETS: &str = "OPEN_SHEN_TEST_NODE_BUCKETS";
const WAIT: Duration = Duration::from_secs(40);
/// About 15 s was agreed for a failover.
const AGREED_FAILOVER: Duration = Duration::from_secs(15);
/// A recovery window short enough that no test sleeps through a long one.
const RECOVERY_MS: u64 = 1_000;

/// Expiry, the standby's renew tick and its grace come to 7/3 ttls; a second covers the reads.
fn failover_budget(lease_ttl: Duration) -> Duration {
    lease_ttl * 7 / 3 + Duration::from_secs(1)
}

fn config() -> NodeConfig {
    NodeConfig {
        recovery_window_ms: RECOVERY_MS,
        ..NodeConfig::default()
    }
}

/// One per test, as tests in this binary run side by side.
fn region(test: &str) -> Region {
    Region::new(&format!("{test}{}", std::process::id())).unwrap()
}

/// Splits `nats://user:password@host`, since async-nats ignores a login in the URL.
fn nats_keys(url: &str) -> String {
    let login = url.split_once("://").and_then(|(scheme, rest)| {
        let (login, host) = rest.rsplit_once('@')?;
        let (user, password) = login.split_once(':')?;
        Some((format!("{scheme}://{host}"), user, password))
    });

    match login {
        Some((url, user, password)) => {
            format!("urls = [\"{url}\"]\nuser = \"{user}\"\npassword = \"{password}\"\n")
        }
        None => format!("urls = [\"{url}\"]\n"),
    }
}

async fn broker(region: &Region, kind: ServiceKind, id: u32) -> Broker {
    let url = std::env::var(JETSTREAM_URL)
        .unwrap_or_else(|_| panic!("{JETSTREAM_URL} must name a JetStream server"));
    let url = match kind {
        ServiceKind::Node => std::env::var(NODE_URL).unwrap_or(url),
        _ => url,
    };
    let keys = nats_keys(&url);
    let text = format!(
        "kind = \"nats\"\nconnect_timeout_ms = 5000\n[nats]\n{keys}jetstream_domain = \"hub\"\n"
    );
    let config: BrokerConfig = toml::from_str(&text).unwrap();
    let identity = Identity::new(
        Scope::Region(region.clone()),
        kind,
        ServerId::new(id).unwrap(),
    );

    Broker::connect(&config, identity.unwrap()).await.unwrap()
}

async fn spawn_node(region: &Region, id: u32) -> JoinHandle<Result<(), NodeError>> {
    spawn_split(region, id, 1).await
}

async fn spawn_split(
    region: &Region,
    id: u32,
    partitions: u16,
) -> JoinHandle<Result<(), NodeError>> {
    let node = broker(region, ServiceKind::Node, id).await;
    let buckets = std::env::var(BUCKETS).map_or(NodeConfig::default().buckets, |buckets| {
        buckets.parse().unwrap()
    });
    let config = NodeConfig { partitions, buckets, ..config() };

    tokio::spawn(run(config, node, CancellationToken::new()))
}

/// Each node id and the partitions its leases hold.
async fn owners(leases: &Kv) -> BTreeMap<u32, Vec<u16>> {
    let mut owners = BTreeMap::<u32, Vec<u16>>::new();
    for entry in leases.scan("lease.uid.").await.unwrap() {
        let lease = LeaseBin::decode(&entry.value).unwrap();
        let (id, _) = lease.owner.split_once('-').unwrap();
        let partition = entry.key.rsplit('.').next().unwrap().parse().unwrap();
        owners
            .entry(id.parse().unwrap())
            .or_default()
            .push(partition);
    }

    owners
}

/// Waits until `nodes` nodes hold all `partitions` between them, then out the grace.
async fn settle(leases: &Kv, nodes: usize, partitions: u16) -> BTreeMap<u32, Vec<u16>> {
    let settled = tokio::time::timeout(WAIT * 2, async {
        loop {
            let owners = owners(leases).await;
            let held: usize = owners.values().map(Vec::len).sum();
            if owners.len() == nodes && held == usize::from(partitions) {
                return owners;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    });
    let owners = settled.await.expect("the nodes share the partitions");
    tokio::time::sleep(leases.ttl().unwrap()).await;

    owners
}

/// Heartbeats `game` every 2 s until aborted, answered or not.
fn keep_alive(game: &Broker) -> JoinHandle<()> {
    let beat = game.clone();
    tokio::spawn(async move {
        let route = beat.route(&node::SERVER_HEARTBEAT);
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let heartbeat = ServerHeartbeatReq::default();
            let _ = beat.request(&route, &heartbeat, &Context::default()).await;
        }
    })
}

async fn commit(game: &Broker, uid: u32, login_epoch: u64) {
    let commit = LoginCommitReq { uid, login_epoch, ..LoginCommitReq::default() };
    let route = game.route(&node::LOGIN_COMMIT);
    let reply: LoginCommitRsp = game
        .request(&route, &commit, &Context::default())
        .await
        .unwrap();
    assert_eq!(reply.outcome, CommitOutcome::COMMITTED);
}

/// Registers game 1 and waits out the fresh node's recovery window by asking until it grants.
///
/// Only partition 0's owner answers a registration, so it is asked until that one serves.
async fn first_login(game: &Broker, gate: &Broker, uid: u32) -> LoginBeginRsp {
    let route = game.route(&node::SERVER_REGISTER);
    let deadline = Instant::now() + WAIT;
    while let Err(error) = game
        .request(&route, &RegisterServerReq::default(), &Context::default())
        .await
    {
        assert!(
            Instant::now() < deadline,
            "registration unanswered: {error}"
        );
    }
    // Unavailable while the uid's partition is still read, recovering once served.
    loop {
        let reply = try_begin(gate, uid).await;
        let waiting = reply
            .as_ref()
            .map_or(true, |reply| reply.outcome == LoginOutcome::NODE_RECOVERING);
        if !waiting || Instant::now() > deadline {
            return reply.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn next_started(started: &mut Subscription<NodeStartedNotify>) -> NodeStartedNotify {
    let notify = tokio::time::timeout(WAIT, started.next()).await;

    notify.expect("a node started in time").unwrap().message
}

async fn begin(gate: &Broker, uid: u32) -> LoginBeginRsp {
    try_begin(gate, uid).await.unwrap()
}

async fn try_begin(gate: &Broker, uid: u32) -> Result<LoginBeginRsp, BrokerError> {
    let login = LoginBeginReq {
        uid,
        session_id: 3,
        intent: Some(login_begin_req::Intent::Fresh(true)),
        ..LoginBeginReq::default()
    };
    let route = gate.route(&node::LOGIN_BEGIN);

    gate.request(&route, &login, &Context::default()).await
}

/// Begin, commit and the nickname report, what a game's login costs node.
async fn log_in(gate: &Broker, game: &Broker, uid: u32) -> Result<(), String> {
    let begun = try_begin(gate, uid)
        .await
        .map_err(|error| error.to_string())?;
    if begun.outcome != LoginOutcome::GRANTED {
        return Err(format!("begin {:?}", begun.outcome));
    }

    let commit = LoginCommitReq {
        uid,
        login_epoch: begun.login_epoch,
        ..LoginCommitReq::default()
    };
    let route = game.route(&node::LOGIN_COMMIT);
    let committed: LoginCommitRsp = game
        .request(&route, &commit, &Context::default())
        .await
        .map_err(|error| error.to_string())?;
    if committed.outcome != CommitOutcome::COMMITTED {
        return Err(format!("commit {:?}", committed.outcome));
    }

    let nickname = NicknameChangedNotify {
        players: vec![PlayerNickname {
            uid,
            nickname: format!("player{uid}"),
            ..PlayerNickname::default()
        }],
        ..NicknameChangedNotify::default()
    };
    let topic = game.topic(&node::PLAYER_NICKNAME);
    game.publish(&topic, &nickname, &Context::default())
        .await
        .map_err(|error| error.to_string())
}

#[tokio::test]
#[ignore = "needs a JetStream server in OPEN_SHEN_TEST_JETSTREAM_URL"]
async fn a_standby_node_takes_over_from_jetstream_within_the_failover_budget() {
    let region = region("nodekv");
    let watcher = broker(&region, ServiceKind::Admin, 1).await;
    let topic = watcher.topic(&node::STARTED);
    let mut started = watcher.subscribe(&topic, Delivery::Fanout).await.unwrap();
    let topic = watcher.topic(&node::RESYNC);
    let mut resync = watcher.subscribe(&topic, Delivery::Fanout).await.unwrap();
    let first = spawn_node(&region, 1).await;
    let active = next_started(&mut started).await;
    let second = spawn_node(&region, 2).await;
    let (game, gate) = (
        broker(&region, ServiceKind::Game, 1).await,
        broker(&region, ServiceKind::Gate, 1).await,
    );
    let before = first_login(&game, &gate, 7).await;
    let alive = keep_alive(&game);
    assert_eq!(before.outcome, LoginOutcome::GRANTED);
    let commit = LoginCommitReq {
        uid: 7,
        login_epoch: before.login_epoch,
        ..LoginCommitReq::default()
    };
    let route = game.route(&node::LOGIN_COMMIT);
    game.request(&route, &commit, &Context::default())
        .await
        .unwrap();

    first.abort();
    let killed = Instant::now();
    let taken = next_started(&mut started).await;
    let failover = killed.elapsed();
    let asked = tokio::time::timeout(WAIT, resync.next()).await;
    let after = begin(&gate, 7).await;

    let budget = failover_budget(watcher.lease_ttl());
    println!("node failover on JetStream took {failover:?} of {budget:?}");
    assert!(
        failover <= budget.min(AGREED_FAILOVER),
        "took over after {failover:?}"
    );
    assert_eq!(taken.node_incarnation, active.node_incarnation);
    assert!(asked.is_ok(), "the standby asks games to resync");
    assert_eq!(after.outcome, LoginOutcome::GRANTED);
    assert_eq!(after.game_server_id, before.game_server_id);
    assert!(after.login_epoch > before.login_epoch);
    alive.abort();
    second.abort();
}

#[tokio::test]
#[ignore = "needs a JetStream server in OPEN_SHEN_TEST_JETSTREAM_URL"]
async fn a_dead_node_s_partitions_move_within_the_failover_budget_on_jetstream() {
    const PARTITIONS: u16 = 64;
    let region = region("nodeparts");
    let watcher = broker(&region, ServiceKind::Admin, 1).await;
    let bucket = format!("{}_node_leases", region.as_str());
    let leases = Kv::open_leases(&watcher, &bucket).await.unwrap();
    let mut nodes = Vec::new();
    for id in 1..=3 {
        nodes.push(spawn_split(&region, id, PARTITIONS).await);
    }
    let before = settle(&leases, 3, PARTITIONS).await;
    let (game, gate) = (
        broker(&region, ServiceKind::Game, 1).await,
        broker(&region, ServiceKind::Gate, 1).await,
    );
    let alive = keep_alive(&game);
    let uid_of = |partition: u16| u32::from(partition) + u32::from(PARTITIONS);
    let mut epochs = BTreeMap::new();
    for partition in 0..PARTITIONS {
        let uid = uid_of(partition);
        let begun = first_login(&game, &gate, uid).await;
        assert_eq!(begun.outcome, LoginOutcome::GRANTED, "uid {uid}");
        commit(&game, uid, begun.login_epoch).await;
        epochs.insert(uid, begun.login_epoch);
    }
    let moved = before[&1].clone();
    let kept = uid_of(before[&2][0]);

    nodes[0].abort();
    let killed = Instant::now();
    // Its connection closes as a killed process's would, so no request waits in its inbox.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let asked = Instant::now();
    let at_once = try_begin(&gate, kept).await;
    let unpaused = asked.elapsed();
    let mut taken = Vec::new();
    for partition in &moved {
        let uid = uid_of(*partition);
        let reply = tokio::time::timeout(WAIT, async {
            loop {
                if let Ok(reply) = try_begin(&gate, uid).await {
                    return reply;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        taken.push((
            uid,
            reply.await.expect("the moved partition is served again"),
        ));
    }
    let failover = killed.elapsed();

    let budget = failover_budget(watcher.lease_ttl());
    println!(
        "{} of {PARTITIONS} partitions moved on JetStream in {failover:?} of {budget:?}; a login \
         in a kept partition took {unpaused:?}",
        moved.len()
    );
    assert!(
        failover <= budget.min(AGREED_FAILOVER),
        "took over after {failover:?}"
    );
    assert_eq!(at_once.unwrap().outcome, LoginOutcome::GRANTED);
    for (uid, reply) in taken {
        assert_eq!(reply.outcome, LoginOutcome::GRANTED, "uid {uid}");
        assert!(reply.login_epoch > epochs[&uid], "uid {uid}");
    }
    alive.abort();
    for node in &nodes[1..] {
        node.abort();
    }
}

/// Prints logins per second over several threads, so the nodes of the process don't share one.
///
/// `OPEN_SHEN_TEST_NODE_JETSTREAM_URL` can put node behind a delay proxy.
/// `OPEN_SHEN_TEST_NODES` above 1 starts that many nodes sharing 64 partitions.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "needs a JetStream server in OPEN_SHEN_TEST_JETSTREAM_URL"]
async fn logins_per_second_against_jetstream() {
    let region = region("nodebench");
    let workers: u32 = std::env::var("OPEN_SHEN_TEST_LOGIN_WORKERS")
        .map_or(256, |workers| workers.parse().unwrap());
    let run_for = Duration::from_secs(5);
    let count: u32 =
        std::env::var("OPEN_SHEN_TEST_NODES").map_or(1, |nodes| nodes.parse().unwrap());
    let partitions = std::env::var("OPEN_SHEN_TEST_PARTITIONS")
        .map_or(if count > 1 { 64 } else { 1 }, |partitions| {
            partitions.parse().unwrap()
        });
    let watcher = broker(&region, ServiceKind::Admin, 1).await;
    let bucket = format!("{}_node_leases", region.as_str());
    let leases = Kv::open_leases(&watcher, &bucket).await.unwrap();
    let mut nodes = Vec::new();
    for id in 1..=count {
        nodes.push(spawn_split(&region, id, partitions).await);
    }
    settle(&leases, usize::try_from(count).unwrap(), partitions).await;
    let (game, gate) = (
        broker(&region, ServiceKind::Game, 1).await,
        broker(&region, ServiceKind::Gate, 1).await,
    );
    let first = first_login(&game, &gate, u32::MAX).await;
    assert_eq!(first.outcome, LoginOutcome::GRANTED);
    let heartbeats = keep_alive(&game);

    let begun = Instant::now();
    let runs = (0..workers).map(|worker| {
        let (gate, game) = (gate.clone(), game.clone());
        tokio::spawn(async move {
            let (mut done, mut failed, mut uid) = (0_u32, Vec::new(), worker + 1);
            while begun.elapsed() < run_for {
                match log_in(&gate, &game, uid).await {
                    Ok(()) => done += 1,
                    Err(error) => failed.push(error),
                }
                uid += workers;
            }
            (done, failed)
        })
    });
    let (mut done, mut failed) = (0, Vec::new());
    for run in futures_util::future::join_all(runs).await {
        let (logins, errors) = run.unwrap();
        done += logins;
        failed.extend(errors);
    }
    let rate = f64::from(done) / begun.elapsed().as_secs_f64();

    println!(
        "{done} logins in {:?} by {workers} workers on {count} nodes: {rate:.0} logins/s",
        begun.elapsed()
    );
    heartbeats.abort();
    for node in nodes {
        node.abort();
    }
    assert!(
        failed.is_empty(),
        "{} failed, first {:?}",
        failed.len(),
        failed.first()
    );
}
