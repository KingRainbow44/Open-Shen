//! Failed-login limits shared by two sdks over JetStream, and what happens when it stops answering.

use std::num::NonZeroU32;
use std::process::Command;
use std::time::Duration;

use open_shen_sdk::accounts::{LOGIN_WINDOW, LimitKey, LoginLimiter, SHARED_TIMEOUT};
use open_shen_transport::kv::Kv;
use open_shen_transport::{Broker, BrokerConfig, Identity, Scope, ServerId, ServiceKind};
use open_shen_types::{AccountId, UnixMillis};
use tokio::time::Instant;

/// A NATS server with JetStream in domain `hub`.
const JETSTREAM_URL: &str = "OPEN_SHEN_TEST_JETSTREAM_URL";
/// The docker container behind `OPEN_SHEN_TEST_JETSTREAM_URL`, paused and unpaused here.
const JETSTREAM_CONTAINER: &str = "OPEN_SHEN_TEST_JETSTREAM_CONTAINER";
const ACCOUNT: LimitKey = LimitKey::Account(AccountId(7));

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

/// sdk `server`'s handle on the test's bucket `rule`, over its own NATS connection.
async fn bucket(server: u32, rule: &str, max_bytes: u64) -> Kv {
    let server = ServerId::new(server).unwrap();
    let identity = Identity::new(Scope::Global, ServiceKind::Sdk, server).unwrap();
    let keys = nats_keys(&env(JETSTREAM_URL));
    let text = format!(
        "kind = \"nats\"\nconnect_timeout_ms = 5000\nrequest_timeout_ms = 5000\n[nats]\n\
         {keys}jetstream_domain = \"hub\"\n"
    );
    let config: BrokerConfig = toml::from_str(&text).unwrap();
    let broker = Broker::connect(&config, identity).await.unwrap();
    let bucket = format!("limits_{}_{rule}", std::process::id());

    Kv::open_capped(&broker, &bucket, Some(LOGIN_WINDOW), max_bytes)
        .await
        .unwrap()
}

async fn sdk(server: u32, rule: &str, per_account: u32) -> LoginLimiter {
    let limit = |n| NonZeroU32::new(n).unwrap();
    let kv = bucket(server, rule, 1 << 20).await;

    LoginLimiter::new(limit(per_account), limit(20)).sharing(kv)
}

async fn fail(limiter: &LoginLimiter, now: UnixMillis) -> Result<(), u64> {
    limiter.reserve(ACCOUNT, now)?.keep().await
}

#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL; run with --ignored"]
async fn two_sdks_on_jetstream_enforce_one_combined_limit() {
    let first = sdk(1, "combined", 3).await;
    let second = sdk(2, "combined", 3).await;
    let now = UnixMillis::now();
    fail(&first, now).await.unwrap();
    fail(&second, now).await.unwrap();
    fail(&first, now).await.unwrap();

    assert!(fail(&second, now).await.is_err());
    assert!(fail(&first, now).await.is_err());
}

#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL; run with --ignored"]
async fn parallel_guesses_on_two_sdks_share_one_jetstream_budget() {
    let first = sdk(1, "parallel", 3).await;
    let second = sdk(2, "parallel", 3).await;
    let now = UnixMillis::now();

    let mut reserved = Vec::new();
    for _ in 0..3 {
        reserved.extend(first.reserve(ACCOUNT, now));
        reserved.extend(second.reserve(ACCOUNT, now));
    }
    let kept: Vec<_> = reserved
        .into_iter()
        .map(|reserved| tokio::spawn(reserved.keep()))
        .collect();
    let mut admitted = 0;
    for kept in kept {
        admitted += usize::from(kept.await.unwrap().is_ok());
    }

    assert_eq!(admitted, 3);
}

#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL; run with --ignored"]
async fn a_full_bucket_leaves_each_sdk_its_own_count() {
    let kv = bucket(1, "full", 4096).await;
    let filled = async {
        for key in 0.. {
            let value = vec![0; 256].into();
            if kv.create(&format!("filler.{key}"), value).await.is_err() {
                return key;
            }
        }
        unreachable!()
    };
    assert!(filled.await < 64);

    let limit = |n| NonZeroU32::new(n).unwrap();
    let limiter = LoginLimiter::new(limit(2), limit(20)).sharing(kv);
    let now = UnixMillis::now();
    fail(&limiter, now).await.unwrap();
    fail(&limiter, now).await.unwrap();

    assert!(fail(&limiter, now).await.is_err());
}

#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL and _CONTAINER; run with --ignored"]
async fn a_paused_jetstream_costs_one_timeout_and_leaves_each_sdk_its_own_count() {
    let first = sdk(1, "paused", 2).await;
    let second = sdk(2, "paused", 2).await;
    let now = UnixMillis::now();
    fail(&second, now).await.unwrap();
    let paused = Paused::new();

    let started = Instant::now();
    fail(&first, now).await.unwrap();
    let stalled = started.elapsed();
    let started = Instant::now();
    fail(&first, now).await.unwrap();
    let refused = fail(&first, now).await;
    let after = started.elapsed();
    eprintln!("first login {stalled:?}, the next two {after:?}");

    assert!(refused.is_err());
    assert!(stalled >= SHARED_TIMEOUT && stalled < SHARED_TIMEOUT * 2);
    assert!(after < Duration::from_millis(50));
    assert!(fail(&second, now).await.is_ok());
    assert!(fail(&second, now).await.is_err());
    drop(paused);
}
