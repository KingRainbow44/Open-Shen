//! Key-value and lease rules, run against the in-process and JetStream backends.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use open_shen_transport::kv::{Kv, KvConfigError, KvError};
use open_shen_transport::{
    Broker, BrokerConfig, Identity, InProcessBus, Region, Scope, ServerId, ServiceKind,
};
use tokio::sync::Barrier;

/// A NATS server with JetStream in domain `hub`; the JetStream tests fail without it.
const JETSTREAM_URL: &str = "OPEN_SHEN_TEST_JETSTREAM_URL";
const TTL: Duration = Duration::from_secs(2);
/// JetStream expires on a timer, so a real server gets this long past the ttl.
const MARGIN: Duration = Duration::from_secs(1);

/// The lease bucket, a second handle on it as another server holds one, and a state bucket.
struct Buckets {
    kv: Kv,
    rival: Kv,
    state: Kv,
}

fn identity() -> Identity {
    let scope = Scope::Region(Region::new("kvtest").unwrap());

    Identity::new(scope, ServiceKind::Multi, ServerId::new(1).unwrap()).unwrap()
}

fn in_process_broker(bus: &InProcessBus) -> Broker {
    let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();

    Broker::in_process(bus, identity(), &config)
}

async fn memory(rule: &str) -> Buckets {
    let bus = InProcessBus::new();
    let (mine, theirs) = (in_process_broker(&bus), in_process_broker(&bus));

    Buckets {
        kv: Kv::open(&mine, rule, Some(TTL)).await.unwrap(),
        rival: Kv::open(&theirs, rule, Some(TTL)).await.unwrap(),
        state: Kv::open(&mine, &format!("{rule}_state"), None)
            .await
            .unwrap(),
    }
}

async fn nats_broker(domain: Option<&str>) -> Broker {
    let url = std::env::var(JETSTREAM_URL)
        .unwrap_or_else(|_| panic!("{JETSTREAM_URL} must name a JetStream server"));
    let domain = domain.map_or(String::new(), |domain| {
        format!("jetstream_domain = \"{domain}\"\n")
    });
    let text =
        format!("kind = \"nats\"\nconnect_timeout_ms = 5000\n[nats]\nurls = [\"{url}\"]\n{domain}");
    let config: BrokerConfig = toml::from_str(&text).unwrap();

    Broker::connect(&config, identity()).await.unwrap()
}

fn bucket_name(rule: &str) -> String {
    format!("kvtest_{}_{rule}", std::process::id())
}

async fn jetstream(rule: &str) -> Buckets {
    let (mine, theirs) = (
        nats_broker(Some("hub")).await,
        nats_broker(Some("hub")).await,
    );
    let bucket = bucket_name(rule);

    Buckets {
        kv: Kv::open(&mine, &bucket, Some(TTL)).await.unwrap(),
        rival: Kv::open(&theirs, &bucket, Some(TTL)).await.unwrap(),
        state: Kv::open(&mine, &format!("{bucket}_state"), None)
            .await
            .unwrap(),
    }
}

fn value(text: &'static str) -> Bytes {
    Bytes::from_static(text.as_bytes())
}

macro_rules! suite {
    ($($rule:ident),* $(,)?) => {
        mod in_process {
            $(
                #[tokio::test(start_paused = true)]
                async fn $rule() {
                    super::$rule(super::memory(stringify!($rule)).await).await;
                }
            )*
        }

        mod jetstream {
            $(
                #[tokio::test]
                #[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL; run with --ignored"]
                async fn $rule() {
                    super::$rule(super::jetstream(stringify!($rule)).await).await;
                }
            )*
        }
    };
}

suite!(
    a_create_on_a_live_key_is_refused,
    an_update_with_a_stale_revision_is_refused,
    a_delete_with_a_stale_revision_is_refused_and_a_deleted_key_is_created_again,
    an_update_on_a_delete_marker_revision_revives_the_key,
    a_key_expires_one_ttl_after_its_last_write,
    a_scan_lists_only_live_keys_under_the_prefix,
    an_invalid_key_is_refused_on_every_backend,
    only_one_of_two_contenders_acquires_a_lease,
    renewing_keeps_a_lease_past_its_ttl,
    an_expired_lease_is_taken_over_with_a_higher_term,
    a_stale_owner_cannot_renew_after_a_takeover,
    a_stale_owners_fenced_write_fails_after_a_takeover,
    a_released_lease_is_acquired_again_at_once,
);

async fn a_create_on_a_live_key_is_refused(Buckets { kv, .. }: Buckets) {
    let revision = kv.create("a", value("one")).await.unwrap();

    let refused = kv.create("a", value("two")).await;

    assert!(matches!(refused, Err(KvError::Exists)), "{refused:?}");
    let entry = kv.get("a").await.unwrap().unwrap();
    assert_eq!((entry.value, entry.revision), (value("one"), revision));
    assert_eq!(kv.get("missing").await.unwrap(), None);
}

async fn an_update_with_a_stale_revision_is_refused(Buckets { kv, .. }: Buckets) {
    let first = kv.create("a", value("one")).await.unwrap();
    let second = kv.update("a", value("two"), first).await.unwrap();

    let refused = kv.update("a", value("three"), first).await;

    assert!(second > first);
    assert!(matches!(refused, Err(KvError::Conflict)), "{refused:?}");
    assert_eq!(kv.get("a").await.unwrap().unwrap().value, value("two"));
}

async fn a_delete_with_a_stale_revision_is_refused_and_a_deleted_key_is_created_again(
    Buckets { kv, .. }: Buckets,
) {
    let first = kv.create("a", value("one")).await.unwrap();
    let second = kv.update("a", value("two"), first).await.unwrap();

    let refused = kv.delete("a", Some(first)).await;
    assert!(matches!(refused, Err(KvError::Conflict)), "{refused:?}");

    kv.delete("a", Some(second)).await.unwrap();
    assert_eq!(kv.get("a").await.unwrap(), None);
    let again = kv.create("a", value("three")).await.unwrap();
    assert!(again > second);
}

async fn an_update_on_a_delete_marker_revision_revives_the_key(Buckets { kv, .. }: Buckets) {
    let first = kv.create("a", value("one")).await.unwrap();
    let marker = kv.delete("a", Some(first)).await.unwrap();

    let stale = kv.update("a", value("two"), first).await;
    let revived = kv.update("a", value("three"), marker).await.unwrap();

    assert!(marker > first);
    assert!(matches!(stale, Err(KvError::Conflict)), "{stale:?}");
    let entry = kv.get("a").await.unwrap().unwrap();
    assert_eq!((entry.value, entry.revision), (value("three"), revived));
}

async fn a_key_expires_one_ttl_after_its_last_write(Buckets { kv, .. }: Buckets) {
    let first = kv.create("a", value("one")).await.unwrap();
    tokio::time::sleep(TTL / 2).await;
    let second = kv.update("a", value("two"), first).await.unwrap();

    tokio::time::sleep(TTL * 3 / 4).await;
    assert_eq!(kv.get("a").await.unwrap().unwrap().revision, second);

    tokio::time::sleep(TTL / 2 + MARGIN).await;
    assert_eq!(kv.get("a").await.unwrap(), None);
    let refused = kv.update("a", value("three"), second).await;
    assert!(matches!(refused, Err(KvError::Conflict)), "{refused:?}");
    assert!(kv.create("a", value("four")).await.unwrap() > second);
}

async fn a_scan_lists_only_live_keys_under_the_prefix(Buckets { kv, .. }: Buckets) {
    for key in [
        "lease.mail.1",
        "lease.mail.0",
        "lease.social.0",
        "member.mail.a",
    ] {
        kv.create(key, value("x")).await.unwrap();
    }
    let gone = kv.create("lease.mail.2", value("x")).await.unwrap();
    kv.delete("lease.mail.2", Some(gone)).await.unwrap();

    let scanned = kv.scan("lease.mail.").await.unwrap();

    let keys: Vec<_> = scanned.iter().map(|entry| entry.key.as_str()).collect();
    assert_eq!(keys, ["lease.mail.0", "lease.mail.1"]);
    assert!(kv.scan("nothing.").await.unwrap().is_empty());
}

async fn an_invalid_key_is_refused_on_every_backend(Buckets { kv, .. }: Buckets) {
    for key in ["", ".a", "a.", "a..b", "a b", "a*", "a>"] {
        let refused = kv.create(key, value("x")).await;

        assert!(
            matches!(refused, Err(KvError::InvalidKey(_))),
            "{key:?}: {refused:?}"
        );
    }
    let unanchored = kv.scan("lease").await;
    assert!(
        matches!(unanchored, Err(KvError::InvalidKey(_))),
        "{unanchored:?}"
    );
}

/// Two handles race each key from their own tasks, released together by a barrier.
async fn only_one_of_two_contenders_acquires_a_lease(Buckets { kv, rival, .. }: Buckets) {
    for round in 0..20 {
        let key = format!("lease.mail.{round}");
        let start = Arc::new(Barrier::new(2));
        let racers = [("multi-1", kv.clone()), ("multi-2", rival.clone())].map(|(owner, kv)| {
            let (key, start) = (key.clone(), Arc::clone(&start));
            tokio::spawn(async move {
                start.wait().await;
                kv.acquire(&key, owner).await.unwrap().is_some()
            })
        });

        let mut winners = 0;
        for racer in racers {
            winners += usize::from(racer.await.unwrap());
        }
        assert_eq!(winners, 1, "{key}");
    }
}

async fn renewing_keeps_a_lease_past_its_ttl(Buckets { kv, rival, .. }: Buckets) {
    let mut lease = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();

    for _ in 0..6 {
        tokio::time::sleep(TTL / 3).await;
        kv.renew(&mut lease).await.unwrap();
        let taken = rival.acquire("lease.mail.0", "multi-2").await.unwrap();
        assert!(taken.is_none());
    }
}

async fn an_expired_lease_is_taken_over_with_a_higher_term(buckets: Buckets) {
    let Buckets { kv, rival, state } = buckets;
    let old = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    let old = state.take_over(&old).await.unwrap();

    tokio::time::sleep(TTL + MARGIN).await;
    let new = rival
        .acquire("lease.mail.0", "multi-2")
        .await
        .unwrap()
        .unwrap();
    let new = state.take_over(&new).await.unwrap();

    assert!(new.term() > old.term());
}

async fn a_stale_owner_cannot_renew_after_a_takeover(Buckets { kv, rival, .. }: Buckets) {
    let mut old = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    tokio::time::sleep(TTL + MARGIN).await;
    let mut new = rival
        .acquire("lease.mail.0", "multi-2")
        .await
        .unwrap()
        .unwrap();

    let refused = kv.renew(&mut old).await;

    assert!(matches!(refused, Err(KvError::Conflict)), "{refused:?}");
    rival.renew(&mut new).await.unwrap();
    kv.release(old).await.unwrap();
    let taken = kv.acquire("lease.mail.0", "multi-1").await.unwrap();
    assert!(taken.is_none());
}

async fn a_stale_owners_fenced_write_fails_after_a_takeover(buckets: Buckets) {
    let Buckets { kv, rival, state } = buckets;
    let old = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    let old = state.take_over(&old).await.unwrap();
    let written = state.put_fenced("online.0.1", value("old"), &old).await;
    written.unwrap();

    tokio::time::sleep(TTL + MARGIN).await;
    let new = rival
        .acquire("lease.mail.0", "multi-2")
        .await
        .unwrap()
        .unwrap();
    let new = state.take_over(&new).await.unwrap();
    let stale = state.put_fenced("online.0.1", value("stale"), &old).await;
    let fresh = state.put_fenced("online.0.1", value("new"), &new).await;

    assert!(matches!(stale, Err(KvError::Fenced)), "{stale:?}");
    fresh.unwrap();
    assert_eq!(
        state.get("online.0.1").await.unwrap().unwrap().value,
        value("new")
    );
}

async fn a_released_lease_is_acquired_again_at_once(Buckets { kv, rival, .. }: Buckets) {
    let old = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();

    kv.release(old).await.unwrap();
    let new = rival.acquire("lease.mail.0", "multi-2").await.unwrap();

    assert!(new.is_some());
}

#[tokio::test(start_paused = true)]
async fn the_all_in_one_servers_share_one_bucket_per_name() {
    let bus = InProcessBus::new();
    let (game, multi) = (in_process_broker(&bus), in_process_broker(&bus));
    let mine = Kv::open(&game, "shared", Some(TTL)).await.unwrap();
    let theirs = Kv::open(&multi, "shared", Some(TTL)).await.unwrap();
    let other = Kv::open(&multi, "other", Some(TTL)).await.unwrap();

    mine.create("a", value("one")).await.unwrap();

    assert_eq!(theirs.get("a").await.unwrap().unwrap().value, value("one"));
    assert_eq!(other.get("a").await.unwrap(), None);
}

#[tokio::test(start_paused = true)]
async fn an_in_process_bucket_reopened_with_another_ttl_is_refused() {
    let broker = in_process_broker(&InProcessBus::new());
    Kv::open(&broker, "leases", Some(TTL)).await.unwrap();

    let refused = Kv::open(&broker, "leases", None).await;

    assert!(
        matches!(
            refused,
            Err(KvConfigError::TtlMismatch { found: Some(TTL), .. })
        ),
        "{:?}",
        refused.err()
    );
}

#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL; run with --ignored"]
async fn a_jetstream_bucket_reopened_with_another_ttl_is_refused_and_keeps_its_ttl() {
    let broker = nats_broker(Some("hub")).await;
    let bucket = bucket_name("reopened");
    let leases = Kv::open(&broker, &bucket, Some(TTL)).await.unwrap();

    let refused = Kv::open(&broker, &bucket, None).await;

    assert!(
        matches!(
            refused,
            Err(KvConfigError::TtlMismatch { found: Some(TTL), .. })
        ),
        "{:?}",
        refused.err()
    );
    let lease = leases.acquire("lease.mail.0", "multi-1").await.unwrap();
    tokio::time::sleep(TTL + MARGIN).await;
    assert!(lease.is_some());
    assert_eq!(leases.get("lease.mail.0").await.unwrap(), None);
}

#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL; run with --ignored"]
async fn a_nats_broker_without_a_jetstream_domain_opens_no_bucket() {
    let broker = nats_broker(None).await;

    let refused = Kv::open(&broker, "kvtest_no_domain", None).await;

    assert!(
        matches!(refused, Err(KvConfigError::NoDomain)),
        "{:?}",
        refused.err()
    );
}

#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL; run with --ignored"]
async fn a_jetstream_domain_nobody_serves_is_named_in_the_error() {
    let broker = nats_broker(Some("nowhere")).await;

    let refused = Kv::open(&broker, "kvtest_wrong_domain", None).await;

    let Err(KvConfigError::NoJetStream { domain }) = refused else {
        panic!("{:?}", refused.err());
    };
    assert_eq!(domain, "nowhere");
}

#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL; run with --ignored"]
async fn a_recreated_state_bucket_fences_old_tenures_and_ranks_new_terms_higher() {
    let broker = nats_broker(Some("hub")).await;
    let bucket = bucket_name("recreated");
    let leases = Kv::open(&broker, &bucket, Some(TTL)).await.unwrap();
    let state_bucket = format!("{bucket}_state");
    let state = Kv::open(&broker, &state_bucket, None).await.unwrap();
    for padding in 0..5 {
        state
            .create(&format!("pad.{padding}"), value("x"))
            .await
            .unwrap();
    }
    let lease = leases
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    let old = state.take_over(&lease).await.unwrap();

    delete_bucket(&state_bucket).await;
    let state = Kv::open(&broker, &state_bucket, None).await.unwrap();
    let stale = state.put_fenced("online.0.1", value("stale"), &old).await;
    let new = state.take_over(&lease).await.unwrap();

    assert!(matches!(stale, Err(KvError::Fenced)), "{stale:?}");
    assert!(new.term() > old.term());
}

async fn delete_bucket(bucket: &str) {
    let client = async_nats::connect(std::env::var(JETSTREAM_URL).unwrap())
        .await
        .unwrap();
    let context = async_nats::jetstream::with_domain(client, "hub");

    context.delete_key_value(bucket).await.unwrap();
}
