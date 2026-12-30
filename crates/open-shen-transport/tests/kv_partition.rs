//! What a lease owner does when its JetStream server stops answering, by pausing its container.

use std::num::NonZeroU16;
use std::process::Command;
use std::time::Duration;

use open_shen_transport::kv::{Kv, KvConfigError, KvError, LeaseEvent, Leases, StateKv};
use open_shen_transport::multi::PartitionMap;
use open_shen_transport::{Broker, BrokerConfig, Identity, Region, Scope, ServerId, ServiceKind};
use tokio::sync::{Mutex, mpsc};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

const JETSTREAM_URL: &str = "OPEN_SHEN_TEST_JETSTREAM_URL";
/// The docker container behind `OPEN_SHEN_TEST_JETSTREAM_URL`, paused and unpaused by these tests.
const JETSTREAM_CONTAINER: &str = "OPEN_SHEN_TEST_JETSTREAM_CONTAINER";
const TTL: Duration = Duration::from_secs(3);
const MARGIN: Duration = Duration::from_millis(300);

/// One pause at a time: the tests share the server.
static PAUSE: Mutex<()> = Mutex::const_new(());

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} must be set"))
}

/// Unpauses on drop, so a failed assertion doesn't leave the server frozen.
struct Paused(String);

impl Paused {
    fn new() -> Self {
        let container = env(JETSTREAM_CONTAINER);
        docker("pause", &container);

        Self(container)
    }
}

impl Drop for Paused {
    fn drop(&mut self) {
        docker("unpause", &self.0);
    }
}

fn docker(action: &str, container: &str) {
    let status = Command::new("docker").args([action, container]).status();
    assert!(status.unwrap().success(), "docker {action} {container}");
}

async fn broker() -> Broker {
    let scope = Scope::Region(Region::new("kvcut").unwrap());
    let identity = Identity::new(scope, ServiceKind::Multi, ServerId::new(1).unwrap()).unwrap();
    let keys = nats_keys(&env(JETSTREAM_URL));
    let text = format!(
        "kind = \"nats\"\nconnect_timeout_ms = 5000\nrequest_timeout_ms = 2000\n[nats]\n\
         {keys}jetstream_domain = \"hub\"\n"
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

fn bucket(rule: &str) -> String {
    format!("kvcut_{}_{rule}", std::process::id())
}

#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL and _CONTAINER; run with --ignored"]
async fn an_owner_cut_off_from_jetstream_loses_every_partition_before_the_ttl_runs_out() {
    let _alone = PAUSE.lock().await;
    let broker = broker().await;
    let leases = Kv::open(&broker, &bucket("owner"), Some(TTL))
        .await
        .unwrap();
    let state = StateKv::open(&broker, &bucket("owner_state"))
        .await
        .unwrap();
    let map = PartitionMap::new(NonZeroU16::new(4).unwrap());
    let runner = Leases::shared(leases, state, "multi-1", &[("mail", map)]).unwrap();
    let (sender, mut events) = mpsc::unbounded_channel();
    let stop = CancellationToken::new();
    let task = tokio::spawn(runner.run(vec![sender], stop.clone()));

    let mut serving = 0;
    while serving < 4 {
        let event = tokio::time::timeout(TTL * 4, events.recv()).await.unwrap();
        assert!(matches!(event, Some(LeaseEvent::Won { .. })), "{event:?}");
        serving += 1;
    }

    let paused = Paused::new();
    let cut = Instant::now();
    while serving > 0 {
        let event = tokio::time::timeout_at(cut + TTL * 5 / 6 + MARGIN, events.recv()).await;
        let event = event.unwrap_or_else(|_| panic!("{serving} still served at 5/6 of the ttl"));
        assert!(matches!(event, Some(LeaseEvent::Lost { .. })), "{event:?}");
        serving -= 1;
    }

    drop(paused);
    stop.cancel();
    task.await.unwrap();
}

#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL and _CONTAINER; run with --ignored"]
async fn every_call_on_a_paused_jetstream_gives_up_within_its_timeout() {
    let _alone = PAUSE.lock().await;
    let broker = broker().await;
    let leases = Kv::open(&broker, &bucket("calls"), Some(TTL))
        .await
        .unwrap();
    leases.create("member.mail.a", "x".into()).await.unwrap();

    let _paused = Paused::new();
    let started = Instant::now();
    let got = leases.get("member.mail.a").await;
    let scanned = leases.scan("member.mail.").await;
    let created = leases.create("member.mail.b", "x".into()).await;

    assert!(matches!(got, Err(KvError::TimedOut(_))), "{got:?}");
    assert!(matches!(scanned, Err(KvError::TimedOut(_))), "{scanned:?}");
    assert!(matches!(created, Err(KvError::TimedOut(_))), "{created:?}");
    assert!(started.elapsed() < TTL / 2, "{:?}", started.elapsed());
}

#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL and _CONTAINER; run with --ignored"]
async fn opening_a_bucket_on_a_paused_jetstream_times_out_with_a_clear_error() {
    let _alone = PAUSE.lock().await;
    let broker = broker().await;

    let _paused = Paused::new();
    let started = Instant::now();
    let refused = Kv::open(&broker, &bucket("open"), None).await;

    let Err(KvConfigError::Unreachable { domain, after }) = refused else {
        panic!("{:?}", refused.err());
    };
    assert_eq!((domain.as_str(), after), ("hub", Duration::from_secs(2)));
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}
