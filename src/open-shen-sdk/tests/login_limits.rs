//! Failed-login limits shared by two sdks over JetStream, and what happens when it stops answering.

use std::num::NonZeroU32;
use std::process::Command;
use std::time::Duration;

use open_shen_sdk::accounts::{LOGIN_WINDOW, LimitKey, LoginLimiter};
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

/// sdk `server` on its own NATS connection, counting in the test's bucket.
async fn sdk(server: u32, rule: &str, per_account: u32) -> LoginLimiter {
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
    let kv = Kv::open(&broker, &bucket, Some(LOGIN_WINDOW))
        .await
        .unwrap();
    let limit = |n| NonZeroU32::new(n).unwrap();

    LoginLimiter::new(limit(per_account), limit(20)).sharing(kv)
}

#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL; run with --ignored"]
async fn two_sdks_on_jetstream_enforce_one_combined_limit() {
    let first = sdk(1, "combined", 3).await;
    let second = sdk(2, "combined", 3).await;
    let now = UnixMillis::now();
    first.fail(ACCOUNT, now).await;
    let reserved = second.reserve(ACCOUNT, now).await.unwrap();
    reserved.keep().await;
    first.fail(ACCOUNT, now).await;

    assert!(second.check(ACCOUNT, now).await.is_err());
    assert!(first.reserve(ACCOUNT, now).await.is_err());
}

#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL and _CONTAINER; run with --ignored"]
async fn a_paused_jetstream_leaves_each_sdk_its_own_count_without_stalling_logins() {
    let first = sdk(1, "paused", 2).await;
    let second = sdk(2, "paused", 2).await;
    let now = UnixMillis::now();
    let paused = Paused::new();

    let started = Instant::now();
    for _ in 0..2 {
        let reserved = first.reserve(ACCOUNT, now).await.unwrap();
        reserved.keep().await;
    }
    let refused = first.reserve(ACCOUNT, now).await;
    let admitted = second.reserve(ACCOUNT, now).await;

    assert!(refused.is_err());
    assert!(admitted.is_ok());
    assert!(started.elapsed() < Duration::from_secs(10));
    drop(admitted);
    drop(paused);
}
