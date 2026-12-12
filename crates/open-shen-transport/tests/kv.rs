//! Key-value and lease rules, run against the in-process and JetStream backends.

use std::time::Duration;

use bytes::Bytes;
use open_shen_transport::kv::{Kv, KvError};
use open_shen_transport::{
    Broker, BrokerConfig, Identity, InProcessBus, Region, Scope, ServerId, ServiceKind,
};

/// Set to a NATS server with JetStream in domain `hub` to run the rules there too.
const JETSTREAM_URL: &str = "OPEN_SHEN_TEST_JETSTREAM_URL";
const TTL: Duration = Duration::from_secs(2);
/// JetStream expires on a timer, so a real server gets this long past the ttl.
const MARGIN: Duration = Duration::from_secs(1);

fn identity() -> Identity {
    let scope = Scope::Region(Region::new("kvtest").unwrap());

    Identity::new(scope, ServiceKind::Multi, ServerId::new(1).unwrap()).unwrap()
}

fn in_process_broker(bus: &InProcessBus) -> Broker {
    let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();

    Broker::in_process(bus, identity(), &config)
}

async fn memory(rule: &str) -> Kv {
    let broker = in_process_broker(&InProcessBus::new());

    Kv::open(&broker, rule, Some(TTL)).await.unwrap()
}

/// `None`, after a skip line, when `OPEN_SHEN_TEST_JETSTREAM_URL` is unset.
async fn jetstream(rule: &str) -> Option<Kv> {
    let Ok(url) = std::env::var(JETSTREAM_URL) else {
        eprintln!("skipped: {JETSTREAM_URL} is not set");
        return None;
    };

    let text = format!(
        "kind = \"nats\"\nconnect_timeout_ms = 5000\n[nats]\nurls = [\"{url}\"]\n\
         jetstream_domain = \"hub\"\n"
    );
    let config: BrokerConfig = toml::from_str(&text).unwrap();
    let broker = Broker::connect(&config, identity()).await.unwrap();
    let bucket = format!("kvtest_{}_{rule}", std::process::id());

    Some(Kv::open(&broker, &bucket, Some(TTL)).await.unwrap())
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
                async fn $rule() {
                    if let Some(kv) = super::jetstream(stringify!($rule)).await {
                        super::$rule(kv).await;
                    }
                }
            )*
        }
    };
}

suite!(
    a_create_on_a_live_key_is_refused,
    an_update_with_a_stale_revision_is_refused,
    a_delete_with_a_stale_revision_is_refused_and_a_deleted_key_is_created_again,
    a_key_expires_one_ttl_after_its_last_write,
    a_scan_lists_only_live_keys_under_the_prefix,
    an_invalid_key_is_refused_on_every_backend,
    only_one_of_two_contenders_acquires_a_lease,
    renewing_keeps_a_lease_past_its_ttl,
    an_expired_lease_is_taken_over_with_a_higher_term,
    a_stale_owner_cannot_renew_after_a_takeover,
    a_released_lease_is_acquired_again_at_once,
);

async fn a_create_on_a_live_key_is_refused(kv: Kv) {
    let revision = kv.create("a", value("one")).await.unwrap();

    let refused = kv.create("a", value("two")).await;

    assert!(matches!(refused, Err(KvError::Exists)), "{refused:?}");
    let entry = kv.get("a").await.unwrap().unwrap();
    assert_eq!((entry.value, entry.revision), (value("one"), revision));
    assert_eq!(kv.get("missing").await.unwrap(), None);
}

async fn an_update_with_a_stale_revision_is_refused(kv: Kv) {
    let first = kv.create("a", value("one")).await.unwrap();
    let second = kv.update("a", value("two"), first).await.unwrap();

    let refused = kv.update("a", value("three"), first).await;

    assert!(second > first);
    assert!(matches!(refused, Err(KvError::Conflict)), "{refused:?}");
    assert_eq!(kv.get("a").await.unwrap().unwrap().value, value("two"));
}

async fn a_delete_with_a_stale_revision_is_refused_and_a_deleted_key_is_created_again(kv: Kv) {
    let first = kv.create("a", value("one")).await.unwrap();
    let second = kv.update("a", value("two"), first).await.unwrap();

    let refused = kv.delete("a", Some(first)).await;
    assert!(matches!(refused, Err(KvError::Conflict)), "{refused:?}");

    kv.delete("a", Some(second)).await.unwrap();
    assert_eq!(kv.get("a").await.unwrap(), None);
    let again = kv.create("a", value("three")).await.unwrap();
    assert!(again > second);
}

async fn a_key_expires_one_ttl_after_its_last_write(kv: Kv) {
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

async fn a_scan_lists_only_live_keys_under_the_prefix(kv: Kv) {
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

async fn an_invalid_key_is_refused_on_every_backend(kv: Kv) {
    for key in ["", ".a", "a.", "a..b", "a b", "a*", "a>"] {
        let refused = kv.create(key, value("x")).await;

        assert!(
            matches!(refused, Err(KvError::InvalidKey(_))),
            "{key:?}: {refused:?}"
        );
    }
}

async fn only_one_of_two_contenders_acquires_a_lease(kv: Kv) {
    let (first, second) = tokio::join!(
        kv.acquire("lease.mail.0", "multi-1"),
        kv.acquire("lease.mail.0", "multi-2"),
    );

    let winners = [first.unwrap(), second.unwrap()];
    assert_eq!(winners.iter().flatten().count(), 1);
}

async fn renewing_keeps_a_lease_past_its_ttl(kv: Kv) {
    let mut lease = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    let term = lease.term();

    for _ in 0..6 {
        tokio::time::sleep(TTL / 3).await;
        kv.renew(&mut lease).await.unwrap();
        assert!(
            kv.acquire("lease.mail.0", "multi-2")
                .await
                .unwrap()
                .is_none()
        );
    }

    assert_eq!(lease.term(), term);
}

async fn an_expired_lease_is_taken_over_with_a_higher_term(kv: Kv) {
    let old = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();

    tokio::time::sleep(TTL + MARGIN).await;
    let new = kv
        .acquire("lease.mail.0", "multi-2")
        .await
        .unwrap()
        .unwrap();

    assert!(new.term() > old.term());
}

async fn a_stale_owner_cannot_renew_after_a_takeover(kv: Kv) {
    let mut old = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    tokio::time::sleep(TTL + MARGIN).await;
    let mut new = kv
        .acquire("lease.mail.0", "multi-2")
        .await
        .unwrap()
        .unwrap();

    let refused = kv.renew(&mut old).await;

    assert!(matches!(refused, Err(KvError::Conflict)), "{refused:?}");
    kv.renew(&mut new).await.unwrap();
    kv.release(old).await.unwrap();
    assert!(
        kv.acquire("lease.mail.0", "multi-1")
            .await
            .unwrap()
            .is_none()
    );
}

async fn a_released_lease_is_acquired_again_at_once(kv: Kv) {
    let old = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    let old_term = old.term();

    kv.release(old).await.unwrap();
    let new = kv
        .acquire("lease.mail.0", "multi-2")
        .await
        .unwrap()
        .unwrap();

    assert!(new.term() > old_term);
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

#[tokio::test]
async fn a_nats_broker_without_a_jetstream_domain_opens_no_bucket() {
    let Ok(url) = std::env::var(JETSTREAM_URL) else {
        eprintln!("skipped: {JETSTREAM_URL} is not set");
        return;
    };
    let text = format!("kind = \"nats\"\nconnect_timeout_ms = 5000\n[nats]\nurls = [\"{url}\"]\n");
    let config: BrokerConfig = toml::from_str(&text).unwrap();
    let broker = Broker::connect(&config, identity()).await.unwrap();

    let refused = Kv::open(&broker, "kvtest_no_domain", None).await;

    assert!(matches!(refused, Err(KvError::NoDomain)));
}
