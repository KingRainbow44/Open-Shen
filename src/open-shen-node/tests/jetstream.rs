//! Node failover against a real JetStream server.

use std::time::Duration;

use open_shen_node::{NodeConfig, NodeError, run};
use open_shen_transport::catalogue::node;
use open_shen_transport::proto::{
    CommitOutcome, LoginBeginReq, LoginBeginRsp, LoginCommitReq, LoginCommitRsp, LoginOutcome,
    NicknameChangedNotify, NodeStartedNotify, PlayerNickname, RegisterServerReq,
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
    let node = broker(region, ServiceKind::Node, id).await;

    tokio::spawn(run(config(), node, CancellationToken::new()))
}

/// Registers game 1 and waits out the fresh node's recovery window by asking until it grants.
async fn first_login(game: &Broker, gate: &Broker, uid: u32) -> LoginBeginRsp {
    let route = game.route(&node::SERVER_REGISTER);
    game.request(&route, &RegisterServerReq::default(), &Context::default())
        .await
        .unwrap();
    let deadline = Instant::now() + WAIT;
    loop {
        let reply = begin(gate, uid).await;
        if reply.outcome != LoginOutcome::NODE_RECOVERING || Instant::now() > deadline {
            return reply;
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
    second.abort();
}

/// Prints logins per second; `OPEN_SHEN_TEST_NODE_JETSTREAM_URL` can put node behind a delay proxy.
#[tokio::test]
#[ignore = "needs a JetStream server in OPEN_SHEN_TEST_JETSTREAM_URL"]
async fn logins_per_second_against_jetstream() {
    let region = region("nodebench");
    let workers: u32 = std::env::var("OPEN_SHEN_TEST_LOGIN_WORKERS")
        .map_or(256, |workers| workers.parse().unwrap());
    let run_for = Duration::from_secs(5);
    let watcher = broker(&region, ServiceKind::Admin, 1).await;
    let topic = watcher.topic(&node::STARTED);
    let mut started = watcher.subscribe(&topic, Delivery::Fanout).await.unwrap();
    let node = spawn_node(&region, 1).await;
    next_started(&mut started).await;
    let (game, gate) = (
        broker(&region, ServiceKind::Game, 1).await,
        broker(&region, ServiceKind::Gate, 1).await,
    );
    let first = first_login(&game, &gate, u32::MAX).await;
    assert_eq!(first.outcome, LoginOutcome::GRANTED);
    let beat = game.clone();
    let heartbeats = tokio::spawn(async move {
        let route = beat.route(&node::SERVER_HEARTBEAT);
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let heartbeat = ServerHeartbeatReq::default();
            let _ = beat.request(&route, &heartbeat, &Context::default()).await;
        }
    });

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
        "{done} logins in {:?} by {workers} workers: {rate:.0} logins/s",
        begun.elapsed()
    );
    heartbeats.abort();
    node.abort();
    assert!(
        failed.is_empty(),
        "{} failed, first {:?}",
        failed.len(),
        failed.first()
    );
}
