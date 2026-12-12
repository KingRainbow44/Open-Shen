//! Node failover against a real JetStream server.

use std::time::Duration;

use open_shen_node::{NodeConfig, NodeError, run};
use open_shen_transport::catalogue::node;
use open_shen_transport::proto::{
    LoginBeginReq, LoginBeginRsp, LoginCommitReq, LoginOutcome, NodeStartedNotify,
    RegisterServerReq, login_begin_req,
};
use open_shen_transport::{
    Broker, BrokerConfig, Context, Delivery, Identity, Region, Scope, ServerId, ServiceKind,
    Subscription,
};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// A NATS server with JetStream in domain `hub`; the test fails without it.
const JETSTREAM_URL: &str = "OPEN_SHEN_TEST_JETSTREAM_URL";
const WAIT: Duration = Duration::from_secs(40);
/// About 15 s was agreed for a failover, and the default 6 s lease ttl lands under it.
const FAILOVER_BUDGET: Duration = Duration::from_secs(15);

fn region() -> Region {
    Region::new(&format!("nodekv{}", std::process::id())).unwrap()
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

async fn broker(kind: ServiceKind, id: u32) -> Broker {
    let url = std::env::var(JETSTREAM_URL)
        .unwrap_or_else(|_| panic!("{JETSTREAM_URL} must name a JetStream server"));
    let keys = nats_keys(&url);
    let text = format!(
        "kind = \"nats\"\nconnect_timeout_ms = 5000\n[nats]\n{keys}jetstream_domain = \"hub\"\n"
    );
    let config: BrokerConfig = toml::from_str(&text).unwrap();
    let identity = Identity::new(Scope::Region(region()), kind, ServerId::new(id).unwrap());

    Broker::connect(&config, identity.unwrap()).await.unwrap()
}

async fn spawn_node(id: u32) -> JoinHandle<Result<(), NodeError>> {
    let node = broker(ServiceKind::Node, id).await;

    tokio::spawn(run(NodeConfig::default(), node, CancellationToken::new()))
}

async fn next_started(started: &mut Subscription<NodeStartedNotify>) -> NodeStartedNotify {
    let notify = tokio::time::timeout(WAIT, started.next()).await;

    notify.expect("a node started in time").unwrap().message
}

async fn begin(gate: &Broker, uid: u32) -> LoginBeginRsp {
    let login = LoginBeginReq {
        uid,
        session_id: 3,
        intent: Some(login_begin_req::Intent::Fresh(true)),
        ..LoginBeginReq::default()
    };
    let route = gate.route(&node::LOGIN_BEGIN);

    gate.request(&route, &login, &Context::default())
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "needs a JetStream server in OPEN_SHEN_TEST_JETSTREAM_URL"]
async fn a_standby_node_takes_over_from_jetstream_within_the_failover_budget() {
    let watcher = broker(ServiceKind::Admin, 1).await;
    let topic = watcher.topic(&node::STARTED);
    let mut started = watcher.subscribe(&topic, Delivery::Fanout).await.unwrap();
    let first = spawn_node(1).await;
    let active = next_started(&mut started).await;
    let second = spawn_node(2).await;
    let (game, gate) = (
        broker(ServiceKind::Game, 1).await,
        broker(ServiceKind::Gate, 1).await,
    );
    let route = game.route(&node::SERVER_REGISTER);
    let register = RegisterServerReq::default();
    game.request(&route, &register, &Context::default())
        .await
        .unwrap();
    // A fresh bucket has nothing to restore, so the first node waits out its recovery window.
    tokio::time::sleep(Duration::from_secs(11)).await;
    let before = begin(&gate, 7).await;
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
    let after = begin(&gate, 7).await;

    println!("node failover on JetStream took {failover:?}");
    assert!(failover <= FAILOVER_BUDGET, "took over after {failover:?}");
    assert_eq!(taken.node_incarnation, active.node_incarnation);
    assert_eq!(after.outcome, LoginOutcome::GRANTED);
    assert_eq!(after.game_server_id, before.game_server_id);
    assert!(after.login_epoch > before.login_epoch);
    second.abort();
}
