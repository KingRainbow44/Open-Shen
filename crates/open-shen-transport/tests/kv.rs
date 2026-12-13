//! Key-value and lease rules, run against the in-process and JetStream backends.

use std::num::NonZeroU16;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use open_shen_transport::kv::{
    BATCH_WRITES, DELETE_MARKER_TTL, Kv, KvConfigError, KvError, LeaseEvent, Leases, StateKv,
    Tenure,
};
use open_shen_transport::multi::PartitionMap;
use open_shen_transport::{
    Broker, BrokerConfig, Identity, InProcessBus, Region, Scope, ServerId, ServiceKind,
};
use tokio::sync::{Barrier, mpsc};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// A NATS server with JetStream in domain `hub`; the JetStream tests fail without it.
const JETSTREAM_URL: &str = "OPEN_SHEN_TEST_JETSTREAM_URL";
const TTL: Duration = Duration::from_secs(2);
/// JetStream expires on a timer, so a real server gets this long past the ttl.
const MARGIN: Duration = Duration::from_secs(1);

/// The lease bucket, a second handle on it as another server holds one, and a state bucket.
struct Buckets {
    kv: Kv,
    rival: Kv,
    state: StateKv,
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
        state: StateKv::open(&mine, &format!("{rule}_state"))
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
    let keys = nats_keys(&url);
    let text = format!("kind = \"nats\"\nconnect_timeout_ms = 5000\n[nats]\n{keys}{domain}");
    let config: BrokerConfig = toml::from_str(&text).unwrap();

    Broker::connect(&config, identity()).await.unwrap()
}

/// Splits `nats://user:password@host`, since async-nats ignores a login in the URL.
fn split_login(url: &str) -> (String, Option<(String, String)>) {
    let parsed = url.split_once("://").and_then(|(scheme, rest)| {
        let (login, host) = rest.rsplit_once('@')?;
        let (user, password) = login.split_once(':')?;
        Some((
            format!("{scheme}://{host}"),
            (user.to_owned(), password.to_owned()),
        ))
    });
    match parsed {
        Some((url, login)) => (url, Some(login)),
        None => (url.to_owned(), None),
    }
}

/// The URL as broker keys, the way a deployment logs in to its NATS account.
fn nats_keys(url: &str) -> String {
    match split_login(url) {
        (url, Some((user, password))) => {
            format!("urls = [\"{url}\"]\nuser = \"{user}\"\npassword = \"{password}\"\n")
        }
        (url, None) => format!("urls = [\"{url}\"]\n"),
    }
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
        state: StateKv::open(&mine, &format!("{bucket}_state"))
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
    a_stale_owners_fenced_writes_fail_after_a_takeover,
    a_fenced_update_or_delete_with_a_stale_revision_conflicts,
    a_fence_key_is_never_written_through_the_state_bucket,
    a_takeover_by_an_owner_whose_lease_expired_is_refused,
    a_released_lease_is_acquired_again_at_once,
    a_batch_of_fenced_writes_lands_under_its_tenure_only,
    a_state_delete_marker_is_dropped_one_marker_ttl_later,
    writes_under_several_tenures_land_in_one_batch_or_not_at_all,
    a_grouped_batch_over_the_batch_limit_is_refused_unwritten,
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
    let mut old = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    let old = state.take_over(&kv, &mut old).await.unwrap();

    tokio::time::sleep(TTL + MARGIN).await;
    let mut new = rival
        .acquire("lease.mail.0", "multi-2")
        .await
        .unwrap()
        .unwrap();
    let new = state.take_over(&rival, &mut new).await.unwrap();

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

async fn a_stale_owners_fenced_writes_fail_after_a_takeover(buckets: Buckets) {
    let Buckets { kv, rival, state } = buckets;
    let mut old = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    let old = state.take_over(&kv, &mut old).await.unwrap();
    let first = state.put("online.0.1", value("old"), &old).await.unwrap();

    tokio::time::sleep(TTL + MARGIN).await;
    let mut new = rival
        .acquire("lease.mail.0", "multi-2")
        .await
        .unwrap()
        .unwrap();
    let new = state.take_over(&rival, &mut new).await.unwrap();
    let put = state.put("online.0.1", value("stale"), &old).await;
    let updated = state
        .update("online.0.1", value("stale"), first, &old)
        .await;
    let deleted = state.delete("online.0.1", None, &old).await;

    for refused in [put, updated, deleted] {
        assert!(matches!(refused, Err(KvError::Fenced)), "{refused:?}");
    }
    let entry = state.get("online.0.1").await.unwrap().unwrap();
    assert_eq!((entry.value, entry.revision), (value("old"), first));
    state
        .update("online.0.1", value("new"), first, &new)
        .await
        .unwrap();
}

async fn a_fenced_update_or_delete_with_a_stale_revision_conflicts(buckets: Buckets) {
    let Buckets { kv, state, .. } = buckets;
    let mut lease = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    let tenure = state.take_over(&kv, &mut lease).await.unwrap();
    let first = state
        .put("online.0.1", value("one"), &tenure)
        .await
        .unwrap();
    let second = state
        .update("online.0.1", value("two"), first, &tenure)
        .await
        .unwrap();

    let updated = state
        .update("online.0.1", value("three"), first, &tenure)
        .await;
    let deleted = state.delete("online.0.1", Some(first), &tenure).await;

    for refused in [updated, deleted] {
        assert!(matches!(refused, Err(KvError::Conflict)), "{refused:?}");
    }
    state
        .delete("online.0.1", Some(second), &tenure)
        .await
        .unwrap();
    assert_eq!(state.get("online.0.1").await.unwrap(), None);
}

async fn a_fence_key_is_never_written_through_the_state_bucket(buckets: Buckets) {
    let Buckets { kv, state, .. } = buckets;
    let mut lease = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    let tenure = state.take_over(&kv, &mut lease).await.unwrap();
    let fences = state.scan("fence.").await.unwrap();
    let fence = fences[0].key.clone();

    let put = state.put(&fence, value("x"), &tenure).await;
    let deleted = state.delete(&fence, None, &tenure).await;

    for refused in [put, deleted] {
        assert!(matches!(refused, Err(KvError::Reserved(_))), "{refused:?}");
    }
    state.put("online.0.1", value("x"), &tenure).await.unwrap();
}

async fn a_batch_of_fenced_writes_lands_under_its_tenure_only(buckets: Buckets) {
    let Buckets { kv, rival, state } = buckets;
    let mut old = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    let old = state.take_over(&kv, &mut old).await.unwrap();
    state.put("online.0.1", value("gone"), &old).await.unwrap();
    let mut writes: Vec<(String, Option<Bytes>)> = (10..1_210)
        .map(|uid| (format!("online.0.{uid}"), Some(value("x"))))
        .collect();
    writes.push(("online.0.1".to_owned(), None));

    let newest = state.write_all(&writes, &old).await.unwrap().unwrap();
    let scanned = state.scan("online.").await.unwrap();
    tokio::time::sleep(TTL + MARGIN).await;
    let mut new = rival
        .acquire("lease.mail.0", "multi-2")
        .await
        .unwrap()
        .unwrap();
    state.take_over(&rival, &mut new).await.unwrap();
    let late = vec![("online.0.2".to_owned(), Some(value("late")))];
    let late = state.write_all(&late, &old).await;

    assert_eq!(scanned.len(), 1_200);
    assert!(scanned.iter().all(|entry| entry.revision <= newest));
    assert_eq!(state.get("online.0.1").await.unwrap(), None);
    assert!(matches!(late, Err(KvError::Fenced)), "{late:?}");
    assert_eq!(state.get("online.0.2").await.unwrap(), None);
    assert_eq!(state.write_all(&[], &old).await.unwrap(), None);
}

async fn writes_under_several_tenures_land_in_one_batch_or_not_at_all(buckets: Buckets) {
    let Buckets { kv, rival, state } = buckets;
    let mut tenures = Vec::new();
    for partition in 0..2 {
        let key = format!("lease.mail.{partition}");
        let mut lease = kv.acquire(&key, "multi-1").await.unwrap().unwrap();
        tenures.push(state.take_over(&kv, &mut lease).await.unwrap());
    }
    let zero = vec![("online.0.2".to_owned(), Some(value("a")))];
    let one = vec![("online.1.3".to_owned(), Some(value("b")))];
    let both = [
        (&tenures[0], zero.as_slice()),
        (&tenures[1], one.as_slice()),
    ];

    let newest = state.write_grouped(&both).await.unwrap().unwrap();
    let written = state.scan("online.").await.unwrap();
    tokio::time::sleep(TTL + MARGIN).await;
    let mut taken = rival
        .acquire("lease.mail.1", "multi-2")
        .await
        .unwrap()
        .unwrap();
    state.take_over(&rival, &mut taken).await.unwrap();
    let late_zero = vec![("online.0.4".to_owned(), Some(value("c")))];
    let late_one = vec![("online.1.5".to_owned(), Some(value("d")))];
    let late = [
        (&tenures[0], late_zero.as_slice()),
        (&tenures[1], late_one.as_slice()),
    ];
    let refused = state.write_grouped(&late).await;
    let alone = state.write_grouped(&late[..1]).await;

    assert_eq!(written.len(), 2);
    assert!(written.iter().all(|entry| entry.revision <= newest));
    assert!(matches!(refused, Err(KvError::Fenced)), "{refused:?}");
    assert!(alone.is_ok(), "{alone:?}");
    assert!(state.get("online.0.4").await.unwrap().is_some());
    assert_eq!(state.get("online.1.5").await.unwrap(), None);
    assert_eq!(state.write_grouped(&[]).await.unwrap(), None);
}

async fn a_grouped_batch_over_the_batch_limit_is_refused_unwritten(buckets: Buckets) {
    let Buckets { kv, state, .. } = buckets;
    let mut lease = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    let tenure = state.take_over(&kv, &mut lease).await.unwrap();
    let writes: Vec<_> = (0..=BATCH_WRITES)
        .map(|uid| (format!("online.0.{uid}"), Some(value("x"))))
        .collect();

    let refused = state.write_grouped(&[(&tenure, writes.as_slice())]).await;
    let full = state
        .write_grouped(&[(&tenure, &writes[..BATCH_WRITES])])
        .await;

    assert!(
        matches!(refused, Err(KvError::TooManyWrites(count)) if count == BATCH_WRITES + 1),
        "{refused:?}"
    );
    assert!(full.is_ok(), "{full:?}");
    let written = state.scan("online.").await.unwrap();
    assert_eq!(written.len(), BATCH_WRITES);
}

/// An update expecting the marker's revision lands only while the marker is still stored.
async fn a_state_delete_marker_is_dropped_one_marker_ttl_later(buckets: Buckets) {
    let Buckets { kv, state, .. } = buckets;
    let mut lease = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    let tenure = state.take_over(&kv, &mut lease).await.unwrap();
    for key in ["online.0.1", "online.0.2"] {
        state.put(key, value("x"), &tenure).await.unwrap();
    }
    let kept = state.delete("online.0.1", None, &tenure).await.unwrap();
    let deletes = vec![("online.0.2".to_owned(), None)];
    let dropped = state.write_all(&deletes, &tenure).await.unwrap().unwrap();

    let revived = state.update("online.0.1", value("y"), kept, &tenure).await;
    tokio::time::sleep(DELETE_MARKER_TTL + MARGIN).await;
    let late = state
        .update("online.0.2", value("y"), dropped, &tenure)
        .await;

    assert!(revived.is_ok(), "{revived:?}");
    assert!(matches!(late, Err(KvError::Conflict)), "{late:?}");
}

/// The stalled owner wakes after its lease moved and retries its takeover, as a slow claim would.
async fn a_takeover_by_an_owner_whose_lease_expired_is_refused(buckets: Buckets) {
    let Buckets { kv, rival, state } = buckets;
    let mut stale = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    state.take_over(&kv, &mut stale).await.unwrap();
    tokio::time::sleep(TTL + MARGIN).await;
    let mut owner = rival
        .acquire("lease.mail.0", "multi-2")
        .await
        .unwrap()
        .unwrap();
    let tenure = state.take_over(&rival, &mut owner).await.unwrap();

    let refused = state.take_over(&kv, &mut stale).await;

    assert!(matches!(refused, Err(KvError::Conflict)), "{refused:?}");
    state.put("online.0.1", value("x"), &tenure).await.unwrap();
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
async fn an_in_process_plain_bucket_and_state_bucket_refuse_each_other() {
    let broker = in_process_broker(&InProcessBus::new());
    Kv::open(&broker, "plain", None).await.unwrap();
    StateKv::open(&broker, "state").await.unwrap();

    let as_state = StateKv::open(&broker, "plain").await;
    let as_plain = Kv::open(&broker, "state", None).await;

    assert!(
        matches!(as_state, Err(KvConfigError::KindMismatch { .. })),
        "{:?}",
        as_state.err()
    );
    assert!(
        matches!(as_plain, Err(KvConfigError::KindMismatch { .. })),
        "{:?}",
        as_plain.err()
    );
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

/// The old and the new fence land on the same revision, so only the incarnation tells them apart.
#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL; run with --ignored"]
async fn a_recreated_state_bucket_fences_old_tenures_at_the_same_revision() {
    let broker = nats_broker(Some("hub")).await;
    let bucket = bucket_name("recreated");
    let leases = Kv::open(&broker, &bucket, Some(TTL)).await.unwrap();
    let state_bucket = format!("{bucket}_state");
    let state = StateKv::open(&broker, &state_bucket).await.unwrap();
    let mut lease = leases
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    let old = state.take_over(&leases, &mut lease).await.unwrap();

    delete_bucket(&state_bucket).await;
    let state = StateKv::open(&broker, &state_bucket).await.unwrap();
    let new = state.take_over(&leases, &mut lease).await.unwrap();
    let stale = state.put("online.0.1", value("stale"), &old).await;

    assert!(matches!(stale, Err(KvError::Fenced)), "{stale:?}");
    assert!(new.term() > old.term());
    state.put("online.0.1", value("new"), &new).await.unwrap();
}

#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL; run with --ignored"]
async fn a_local_tenure_is_refused_by_a_jetstream_state_bucket() {
    let broker = nats_broker(Some("hub")).await;
    let state = StateKv::open(&broker, &bucket_name("local")).await.unwrap();

    let refused = state.put("online.0.1", value("x"), &Tenure::LOCAL).await;

    assert!(matches!(refused, Err(KvError::LocalTenure)), "{refused:?}");
}

#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL; run with --ignored"]
async fn a_jetstream_plain_bucket_and_state_bucket_refuse_each_other() {
    let broker = nats_broker(Some("hub")).await;
    let (plain, state) = (bucket_name("plain"), bucket_name("state"));
    Kv::open(&broker, &plain, None).await.unwrap();
    StateKv::open(&broker, &state).await.unwrap();

    let as_state = StateKv::open(&broker, &plain).await;
    let as_plain = Kv::open(&broker, &state, None).await;

    assert!(
        matches!(as_state, Err(KvConfigError::KindMismatch { .. })),
        "{:?}",
        as_state.err()
    );
    assert!(
        matches!(as_plain, Err(KvConfigError::KindMismatch { .. })),
        "{:?}",
        as_plain.err()
    );
}

/// One runner, so it holds every partition: a recreated state bucket has to bring them all back.
#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL; run with --ignored"]
async fn a_runner_claims_again_after_its_state_bucket_is_recreated() {
    let broker = nats_broker(Some("hub")).await;
    let bucket = bucket_name("runner");
    let state_bucket = format!("{bucket}_state");
    let leases = Kv::open(&broker, &bucket, Some(TTL)).await.unwrap();
    let state = StateKv::open(&broker, &state_bucket).await.unwrap();
    let map = PartitionMap::new(NonZeroU16::new(2).unwrap());
    let runner = Leases::shared(leases, state, "multi-1", &[("mail", map)]).unwrap();
    let (sender, mut events) = mpsc::unbounded_channel();
    let stop = CancellationToken::new();
    let task = tokio::spawn(runner.run(vec![sender], stop.clone()));
    let next = async |events: &mut mpsc::UnboundedReceiver<LeaseEvent>| {
        tokio::time::timeout(TTL * 6, events.recv())
            .await
            .unwrap()
            .unwrap()
    };
    for _ in 0..2 {
        assert!(matches!(next(&mut events).await, LeaseEvent::Won { .. }));
    }

    delete_bucket(&state_bucket).await;
    let state = StateKv::open(&broker, &state_bucket).await.unwrap();
    let mut tenures = Vec::new();
    while tenures.len() < 2 {
        if let LeaseEvent::Won { tenure, .. } = next(&mut events).await {
            tenures.push(tenure);
        }
    }

    for tenure in &tenures {
        state.put("online.0.1", value("x"), tenure).await.unwrap();
    }
    stop.cancel();
    task.await.unwrap();
}

/// Prints both times for the plan; asserts the bounds the lease ttl was picked for.
#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL; run with --ignored"]
async fn a_cold_start_serves_within_two_and_a_half_ttls_and_failover_within_three() {
    let bucket = bucket_name("failover");
    let map = PartitionMap::new(NonZeroU16::new(4).unwrap());
    let start = async |owner: &'static str| {
        let broker = nats_broker(Some("hub")).await;
        let leases = Kv::open(&broker, &bucket, Some(TTL)).await.unwrap();
        let state = StateKv::open(&broker, &format!("{bucket}_state"))
            .await
            .unwrap();
        let runner = Leases::shared(leases, state, owner, &[("mail", map)]).unwrap();
        let (sender, events) = mpsc::unbounded_channel();

        (
            tokio::spawn(runner.run(vec![sender], CancellationToken::new())),
            events,
        )
    };
    let serving_after = async |events: &mut mpsc::UnboundedReceiver<LeaseEvent>, count: usize| {
        let mut serving = 0;
        while serving < count {
            match tokio::time::timeout(TTL * 6, events.recv())
                .await
                .unwrap()
                .unwrap()
            {
                LeaseEvent::Won { .. } => serving += 1,
                LeaseEvent::Lost { .. } => serving -= 1,
            }
        }
    };

    let started = Instant::now();
    let (_survivor, mut survivor_events) = start("multi-1").await;
    serving_after(&mut survivor_events, 4).await;
    let cold_start = started.elapsed();
    let (dying, mut dying_events) = start("multi-2").await;
    serving_after(&mut dying_events, 2).await;
    tokio::time::sleep(TTL).await;
    while survivor_events.try_recv().is_ok() {}

    dying.abort();
    let died = Instant::now();
    serving_after(&mut survivor_events, 2).await;
    let failover = died.elapsed();

    eprintln!("ttl {TTL:?}: cold start {cold_start:?}, failover {failover:?}");
    assert!(cold_start <= TTL * 5 / 2, "{cold_start:?}");
    assert!(failover <= TTL * 3, "{failover:?}");
}

/// Thousands of logged-out players must not leave a marker each for the next owner to read.
#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL; run with --ignored"]
async fn thousands_of_deleted_state_keys_leave_nothing_stored() {
    let Buckets { kv, state, .. } = jetstream("markers").await;
    let mut lease = kv
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    let tenure = state.take_over(&kv, &mut lease).await.unwrap();
    let keys: Vec<String> = (0..5_000).map(|uid| format!("online.0.{uid}")).collect();
    let puts: Vec<_> = keys
        .iter()
        .map(|key| (key.clone(), Some(value("x"))))
        .collect();
    let deletes: Vec<_> = keys.iter().map(|key| (key.clone(), None)).collect();
    state.write_all(&puts, &tenure).await.unwrap();
    state.write_all(&deletes, &tenure).await.unwrap();

    tokio::time::sleep(DELETE_MARKER_TTL + MARGIN * 2).await;
    let stream = format!("KV_{}_state", bucket_name("markers"));
    let mut stream = jetstream_context().await.get_stream(stream).await.unwrap();
    let stored = stream.info().await.unwrap().state.messages;
    let scanned = state.scan("online.").await.unwrap();

    // The fence and its check are all that stays.
    assert!(stored <= 2, "{stored} messages stored");
    assert!(scanned.is_empty());
}

/// A state bucket made before deletes carried a ttl is given per-message ttls on open.
#[tokio::test]
#[ignore = "needs OPEN_SHEN_TEST_JETSTREAM_URL; run with --ignored"]
async fn a_state_bucket_without_message_ttls_gets_them_on_open() {
    use async_nats::jetstream::stream;

    let bucket = bucket_name("oldstate");
    let config = stream::Config {
        name: format!("KV_{bucket}"),
        subjects: vec![format!("$KV.{bucket}.>")],
        max_messages_per_subject: 1,
        storage: stream::StorageType::File,
        discard: stream::DiscardPolicy::New,
        allow_rollup: true,
        deny_delete: true,
        allow_direct: true,
        allow_atomic_publish: true,
        ..stream::Config::default()
    };
    let context = jetstream_context().await;
    context.create_stream(config).await.unwrap();
    let broker = nats_broker(Some("hub")).await;
    let leases = Kv::open(&broker, &format!("{bucket}_leases"), Some(TTL))
        .await
        .unwrap();

    let state = StateKv::open(&broker, &bucket).await.unwrap();
    let mut lease = leases
        .acquire("lease.mail.0", "multi-1")
        .await
        .unwrap()
        .unwrap();
    let tenure = state.take_over(&leases, &mut lease).await.unwrap();
    state.put("online.0.1", value("x"), &tenure).await.unwrap();
    let deleted = state.delete("online.0.1", None, &tenure).await;
    let mut stream = context.get_stream(format!("KV_{bucket}")).await.unwrap();

    assert!(deleted.is_ok(), "{deleted:?}");
    assert!(stream.info().await.unwrap().config.allow_message_ttl);
}

async fn jetstream_context() -> async_nats::jetstream::Context {
    let (url, login) = split_login(&std::env::var(JETSTREAM_URL).unwrap());
    let options = match login {
        Some((user, password)) => {
            async_nats::ConnectOptions::with_user_and_password(user, password)
        }
        None => async_nats::ConnectOptions::new(),
    };
    let client = options.connect(url).await.unwrap();

    async_nats::jetstream::with_domain(client, "hub")
}

async fn delete_bucket(bucket: &str) {
    let (url, login) = split_login(&std::env::var(JETSTREAM_URL).unwrap());
    let options = match login {
        Some((user, password)) => {
            async_nats::ConnectOptions::with_user_and_password(user, password)
        }
        None => async_nats::ConnectOptions::new(),
    };
    let client = options.connect(url).await.unwrap();
    let context = async_nats::jetstream::with_domain(client, "hub");

    context.delete_key_value(bucket).await.unwrap();
}
