use std::collections::{BTreeMap, HashMap, VecDeque};
use std::iter;
use std::net::IpAddr;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use open_shen_bootstrap::per_host;
use open_shen_protobuf::Message;
use open_shen_transport::kv::{Kv, KvError};
use open_shen_transport::proto::LoginFailuresBin;
use open_shen_types::{AccountId, UnixMillis};
use tracing::warn;

/// Sliding login window: a refusal lasts until the oldest counted failure is this old.
pub const LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);

/// The bucket every sdk counts kept failures in, with `LOGIN_WINDOW` as its ttl.
pub const LIMITS_BUCKET: &str = "global_limits";

/// Past this, a KV call counts as an outage and this sdk's own count decides alone.
const SHARED_TIMEOUT: Duration = Duration::from_secs(1);

/// Compare-and-set rounds before a failure is counted by this sdk alone.
const APPEND_ATTEMPTS: usize = 8;

static SHARED_FAILURES: AtomicU32 = AtomicU32::new(0);

/// IPv6 is keyed by its /64, since one host commonly holds a whole /64.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum LimitKey {
    Account(AccountId),
    /// A name no account holds, hashed, so guessing it costs what guessing a real one does.
    Unknown(u64),
    Address(IpAddr),
}

type Failures = HashMap<LimitKey, VecDeque<UnixMillis>>;

/// Counts per sdk instance, and across every sdk sharing `shared` once it has one.
pub struct LoginLimiter {
    failures: Mutex<Failures>,
    shared: Option<Kv>,
    per_account: NonZeroU32,
    per_address: NonZeroU32,
}

/// A failure counted up front.
///
/// Dropping it takes it back, `keep` makes it stick.
#[must_use]
pub struct Reserved<'a> {
    limiter: &'a LoginLimiter,
    key: LimitKey,
    at: UnixMillis,
    kept: bool,
    /// Did the KV hold failures for the key when it was reserved?
    shared_seen: bool,
}

impl Reserved<'_> {
    pub async fn keep(mut self) {
        self.kept = true;
        self.limiter.append_shared(self.key, self.at).await;
    }

    /// A success: forgets the key's failures, and touches the KV only when it held some.
    pub async fn clear(mut self) {
        self.kept = true;
        self.limiter.lock().remove(&self.key);
        if self.shared_seen {
            self.limiter.clear_shared(self.key).await;
        }
    }
}

impl LoginLimiter {
    pub fn new(per_account: NonZeroU32, per_address: NonZeroU32) -> Self {
        Self {
            failures: Mutex::default(),
            shared: None,
            per_account,
            per_address,
        }
    }

    /// The same limits, counted in `shared` as well; this sdk's own count starts empty.
    pub fn sharing(&self, shared: Kv) -> Self {
        Self {
            failures: Mutex::default(),
            shared: Some(shared),
            per_account: self.per_account,
            per_address: self.per_address,
        }
    }

    /// `Err(retry_after_secs)` once the key holds its limit of failures inside the window.
    pub async fn check(&self, key: LimitKey, now: UnixMillis) -> Result<(), u64> {
        let key = normalized(key);
        let shared = self.shared_failures(key).await;

        self.admits(&self.lock(), &shared, key, now)
    }

    /// `check` and `fail` under one lock, so parallel guesses cannot all pass before one fails.
    pub async fn reserve(&self, key: LimitKey, now: UnixMillis) -> Result<Reserved<'_>, u64> {
        let key = normalized(key);
        let shared = self.shared_failures(key).await;
        let mut failures = self.lock();
        self.admits(&failures, &shared, key, now)?;
        record(&mut failures, key, now);

        Ok(Reserved {
            limiter: self,
            key,
            at: now,
            kept: false,
            shared_seen: !shared.is_empty(),
        })
    }

    pub async fn fail(&self, key: LimitKey, now: UnixMillis) {
        let key = normalized(key);
        record(&mut self.lock(), key, now);
        self.append_shared(key, now).await;
    }

    pub async fn clear(&self, key: LimitKey) {
        let key = normalized(key);
        self.lock().remove(&key);
        self.clear_shared(key).await;
    }

    /// Drops keys whose newest failure left the window, run by the sweep.
    pub fn prune(&self, now: UnixMillis) {
        self.lock()
            .retain(|_, times| times.back().is_some_and(|&at| in_window(at, now)));
    }

    fn limit(&self, key: LimitKey) -> usize {
        let limit = match key {
            LimitKey::Account(_) | LimitKey::Unknown(_) => self.per_account,
            LimitKey::Address(_) => self.per_address,
        };

        limit.get() as usize
    }

    fn admits(
        &self,
        failures: &Failures,
        shared: &[UnixMillis],
        key: LimitKey,
        now: UnixMillis,
    ) -> Result<(), u64> {
        let limit = self.limit(key);
        let live = live_failures(failures.get(&key), shared, now);
        if live.len() < limit {
            return Ok(());
        }

        let freed_at = live[live.len() - limit].saturating_add(LOGIN_WINDOW);

        Err(freed_at.saturating_since(now).as_millis().div_ceil(1000) as u64)
    }

    /// The key's failures in the KV, empty without one or when it doesn't answer.
    async fn shared_failures(&self, key: LimitKey) -> Vec<UnixMillis> {
        let Some(shared) = &self.shared else {
            return Vec::new();
        };

        match bounded(shared.get(&shared_key(key))).await {
            Ok(entry) => entry.map_or_else(Vec::new, |entry| decode(&entry.value)),
            Err(error) => {
                shared_failed("a read", &error);
                Vec::new()
            }
        }
    }

    /// Adds a kept failure to the KV; a lost race or an outage leaves it counted here only.
    async fn append_shared(&self, key: LimitKey, at: UnixMillis) {
        let Some(shared) = &self.shared else {
            return;
        };

        let name = shared_key(key);
        if let Err(error) = bounded(append(shared, &name, at, self.limit(key))).await {
            shared_failed("an append", &error);
        }
    }

    async fn clear_shared(&self, key: LimitKey) {
        let Some(shared) = &self.shared else {
            return;
        };

        if let Err(error) = bounded(shared.delete(&shared_key(key), None)).await {
            shared_failed("a clear", &error);
        }
    }

    fn release(&self, key: LimitKey, at: UnixMillis) {
        let mut failures = self.lock();
        let Some(times) = failures.get_mut(&key) else {
            return;
        };

        if let Some(index) = times.iter().rposition(|&time| time == at) {
            times.remove(index);
        }
        if times.is_empty() {
            failures.remove(&key);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Failures> {
        self.failures.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Reserved<'_> {
    fn drop(&mut self) {
        if !self.kept {
            self.limiter.release(self.key, self.at);
        }
    }
}

fn record(failures: &mut Failures, key: LimitKey, now: UnixMillis) {
    let times = failures.entry(key).or_default();
    while times.front().is_some_and(|&at| !in_window(at, now)) {
        times.pop_front();
    }
    times.push_back(now);
}

/// Retries a lost compare-and-set, keeping the newest `limit` failures inside the window.
async fn append(kv: &Kv, key: &str, at: UnixMillis, limit: usize) -> Result<(), KvError> {
    for _ in 0..APPEND_ATTEMPTS {
        let entry = kv.get(key).await?;
        let mut times = entry
            .as_ref()
            .map_or_else(Vec::new, |entry| decode(&entry.value));
        times.retain(|&time| in_window(time, at));
        times.push(at);
        times.sort_unstable();
        times.drain(..times.len().saturating_sub(limit));

        let value = LoginFailuresBin {
            at_ms: times.iter().map(|time| time.0).collect(),
            ..LoginFailuresBin::default()
        };
        let value = value.encode_to_vec().into();
        let written = match entry {
            Some(entry) => kv.update(key, value, entry.revision).await,
            None => kv.create(key, value).await,
        };

        match written {
            Ok(_) => return Ok(()),
            Err(KvError::Conflict | KvError::Exists) => {}
            Err(error) => return Err(error),
        }
    }

    Err(KvError::Conflict)
}

/// A value that doesn't decode counts as no failures; the next append overwrites it.
fn decode(value: &[u8]) -> Vec<UnixMillis> {
    match LoginFailuresBin::decode(value) {
        Ok(failures) => failures.at_ms.into_iter().map(UnixMillis).collect(),
        Err(error) => {
            warn!("dropped an unreadable login limit value: {error}");
            Vec::new()
        }
    }
}

/// Fixed-width numbers, since an address holds `:` and a key can't.
fn shared_key(key: LimitKey) -> String {
    match key {
        LimitKey::Account(account) => format!("login.account.{}", account.0),
        LimitKey::Unknown(hash) => format!("login.unknown.{hash:016x}"),
        LimitKey::Address(IpAddr::V4(address)) => {
            format!("login.address.{:08x}", u32::from(address))
        }
        LimitKey::Address(IpAddr::V6(address)) => {
            format!("login.address.{:032x}", u128::from(address))
        }
    }
}

async fn bounded<T>(call: impl Future<Output = Result<T, KvError>>) -> Result<T, KvError> {
    tokio::time::timeout(SHARED_TIMEOUT, call)
        .await
        .unwrap_or(Err(KvError::TimedOut(SHARED_TIMEOUT)))
}

fn shared_failed(doing: &str, error: &KvError) {
    let count = SHARED_FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!(
            "login limits fell back to this sdk's own count, {doing} failed ({count} so far): {error}"
        );
    }
}

/// The larger count per instant, not the sum: this sdk's kept failures are in the KV too.
fn live_failures(
    local: Option<&VecDeque<UnixMillis>>,
    shared: &[UnixMillis],
    now: UnixMillis,
) -> Vec<UnixMillis> {
    let mut counts: BTreeMap<UnixMillis, (usize, usize)> = BTreeMap::new();
    for &at in local.into_iter().flatten() {
        counts.entry(at).or_default().0 += 1;
    }

    for &at in shared {
        counts.entry(at).or_default().1 += 1;
    }

    let mut live = Vec::new();
    for (at, (local, shared)) in counts {
        if in_window(at, now) {
            live.extend(iter::repeat_n(at, local.max(shared)));
        }
    }

    live
}

fn in_window(at: UnixMillis, now: UnixMillis) -> bool {
    at.saturating_add(LOGIN_WINDOW) > now
}

fn normalized(key: LimitKey) -> LimitKey {
    match key {
        LimitKey::Address(address) => LimitKey::Address(per_host(address)),
        account => account,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::{
        Broker, BrokerConfig, Identity, InProcessBus, Scope, ServerId, ServiceKind,
    };
    use tokio::time::Instant;

    use super::*;

    const WINDOW_MS: u64 = 15 * 60 * 1000;

    fn limiter(per_account: u32, per_address: u32) -> LoginLimiter {
        let limit = |n| NonZeroU32::new(n).unwrap();
        LoginLimiter::new(limit(per_account), limit(per_address))
    }

    /// One sdk on `bus`, counting in its `global_limits` bucket.
    async fn sharing(bus: &InProcessBus, per_account: u32) -> LoginLimiter {
        let identity = Identity::new(Scope::Global, ServiceKind::Sdk, ServerId::new(1).unwrap());
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        let broker = Broker::in_process(bus, identity.unwrap(), &config);
        let kv = Kv::open(&broker, LIMITS_BUCKET, Some(LOGIN_WINDOW))
            .await
            .unwrap();

        limiter(per_account, 20).sharing(kv)
    }

    fn address(text: &str) -> LimitKey {
        LimitKey::Address(text.parse().unwrap())
    }

    const ACCOUNT: LimitKey = LimitKey::Account(AccountId(7));

    #[tokio::test]
    async fn an_address_is_refused_after_its_failure_limit_until_the_window_passes() {
        let limiter = limiter(5, 20);
        let key = address("203.0.113.9");
        for at in 0..20 {
            assert_eq!(limiter.check(key, UnixMillis(at * 1000)).await, Ok(()));
            limiter.fail(key, UnixMillis(at * 1000)).await;
        }
        assert_eq!(limiter.check(key, UnixMillis(20_000)).await, Err(880));
        assert_eq!(limiter.check(key, UnixMillis(WINDOW_MS - 1)).await, Err(1));
        assert_eq!(limiter.check(key, UnixMillis(WINDOW_MS)).await, Ok(()));
        let other = address("203.0.113.10");
        assert_eq!(limiter.check(other, UnixMillis(20_000)).await, Ok(()));
    }

    #[tokio::test]
    async fn an_account_is_refused_after_five_failures_in_fifteen_minutes() {
        let limiter = limiter(5, 20);
        for minute in 0..4 {
            limiter.fail(ACCOUNT, UnixMillis(minute * 60_000)).await;
        }
        assert_eq!(limiter.check(ACCOUNT, UnixMillis(240_000)).await, Ok(()));
        limiter.fail(ACCOUNT, UnixMillis(240_000)).await;
        assert_eq!(limiter.check(ACCOUNT, UnixMillis(300_000)).await, Err(600));
        assert_eq!(limiter.check(ACCOUNT, UnixMillis(WINDOW_MS)).await, Ok(()));
        let other = LimitKey::Account(AccountId(8));
        assert_eq!(limiter.check(other, UnixMillis(300_000)).await, Ok(()));
    }

    #[tokio::test]
    async fn a_successful_login_clears_the_account_failures() {
        let limiter = limiter(5, 20);
        for _ in 0..5 {
            limiter.fail(ACCOUNT, UnixMillis(0)).await;
        }
        assert!(limiter.check(ACCOUNT, UnixMillis(1)).await.is_err());
        limiter.clear(ACCOUNT).await;
        assert_eq!(limiter.check(ACCOUNT, UnixMillis(1)).await, Ok(()));
    }

    #[tokio::test]
    async fn a_reserved_failure_counts_until_it_is_released() {
        let limiter = limiter(2, 20);
        let kept = limiter.reserve(ACCOUNT, UnixMillis(0)).await.unwrap();
        let released = limiter.reserve(ACCOUNT, UnixMillis(0)).await.unwrap();
        assert!(limiter.reserve(ACCOUNT, UnixMillis(0)).await.is_err());
        drop(released);
        kept.keep().await;
        assert!(limiter.check(ACCOUNT, UnixMillis(1)).await.is_ok());
        limiter.fail(ACCOUNT, UnixMillis(1)).await;
        assert!(limiter.check(ACCOUNT, UnixMillis(1)).await.is_err());
    }

    #[tokio::test]
    async fn ipv6_addresses_in_one_slash_64_share_a_counter() {
        let limiter = limiter(5, 2);
        limiter.fail(address("2001:db8::1"), UnixMillis(0)).await;
        limiter
            .fail(address("2001:db8::ffff:2"), UnixMillis(0))
            .await;
        let same_host = address("2001:db8::abcd");
        assert!(limiter.check(same_host, UnixMillis(1)).await.is_err());
        let next_host = address("2001:db8:0:1::1");
        assert_eq!(limiter.check(next_host, UnixMillis(1)).await, Ok(()));
        limiter
            .fail(address("::ffff:198.51.100.1"), UnixMillis(0))
            .await;
        limiter.fail(address("198.51.100.1"), UnixMillis(0)).await;
        let mapped = address("198.51.100.1");
        assert!(limiter.check(mapped, UnixMillis(1)).await.is_err());
    }

    #[tokio::test]
    async fn prune_drops_keys_outside_the_window() {
        let limiter = limiter(5, 20);
        limiter.fail(address("203.0.113.9"), UnixMillis(0)).await;
        limiter.fail(ACCOUNT, UnixMillis(60_000)).await;
        limiter.prune(UnixMillis(WINDOW_MS));
        assert_eq!(limiter.failures.lock().unwrap().len(), 1);
        limiter.prune(UnixMillis(WINDOW_MS + 60_000));
        assert!(limiter.failures.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn two_sdks_sharing_a_bucket_enforce_one_combined_limit() {
        let bus = InProcessBus::new();
        let (first, second) = (sharing(&bus, 5).await, sharing(&bus, 5).await);
        for at in 0..3 {
            first.fail(ACCOUNT, UnixMillis(at)).await;
        }
        for at in 3..5 {
            let reserved = second.reserve(ACCOUNT, UnixMillis(at)).await.unwrap();
            reserved.keep().await;
        }

        assert_eq!(first.check(ACCOUNT, UnixMillis(10)).await, Err(900));
        assert!(second.reserve(ACCOUNT, UnixMillis(10)).await.is_err());
        let third = sharing(&bus, 5).await;
        assert!(third.check(ACCOUNT, UnixMillis(10)).await.is_err());
    }

    #[tokio::test]
    async fn this_sdks_own_failures_are_not_counted_twice() {
        let bus = InProcessBus::new();
        let limiter = sharing(&bus, 3).await;
        for _ in 0..2 {
            limiter.fail(ACCOUNT, UnixMillis(0)).await;
        }

        assert_eq!(limiter.check(ACCOUNT, UnixMillis(1)).await, Ok(()));
    }

    #[tokio::test(start_paused = true)]
    async fn a_shared_failure_leaves_the_window_and_the_bucket_after_fifteen_minutes() {
        let bus = InProcessBus::new();
        let (first, second) = (sharing(&bus, 1).await, sharing(&bus, 1).await);
        first.fail(ACCOUNT, UnixMillis(0)).await;

        assert_eq!(second.check(ACCOUNT, UnixMillis(1000)).await, Err(899));
        assert_eq!(second.check(ACCOUNT, UnixMillis(WINDOW_MS)).await, Ok(()));
        let kv = first.shared.as_ref().unwrap();
        assert!(kv.get("login.account.7").await.unwrap().is_some());
        tokio::time::advance(LOGIN_WINDOW).await;
        assert!(kv.get("login.account.7").await.unwrap().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn racing_failures_from_two_sdks_all_land_in_the_bucket() {
        let bus = InProcessBus::new();
        let (first, second) = (sharing(&bus, 10).await, sharing(&bus, 10).await);
        let one = first.reserve(ACCOUNT, UnixMillis(0)).await.unwrap();
        let two = second.reserve(ACCOUNT, UnixMillis(0)).await.unwrap();
        let three = first.reserve(ACCOUNT, UnixMillis(0)).await.unwrap();
        let four = second.reserve(ACCOUNT, UnixMillis(0)).await.unwrap();

        // Every get lands before any write, so all but one write per round conflicts.
        let kv = first.shared.as_ref().unwrap();
        kv.set_delay(Duration::from_millis(10));
        tokio::join!(one.keep(), two.keep(), three.keep(), four.keep());
        kv.set_delay(Duration::ZERO);
        let fresh = sharing(&bus, 4).await;

        assert!(fresh.check(ACCOUNT, UnixMillis(1)).await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_bucket_that_stops_answering_leaves_each_sdk_its_own_count() {
        let bus = InProcessBus::new();
        let (first, second) = (sharing(&bus, 2).await, sharing(&bus, 2).await);
        first
            .shared
            .as_ref()
            .unwrap()
            .set_delay(Duration::from_secs(3600));
        for at in 0..2 {
            let started = Instant::now();
            let reserved = first.reserve(ACCOUNT, UnixMillis(at)).await.unwrap();
            reserved.keep().await;
            assert!(started.elapsed() <= 2 * SHARED_TIMEOUT);
        }

        assert!(first.reserve(ACCOUNT, UnixMillis(2)).await.is_err());
        assert!(second.reserve(ACCOUNT, UnixMillis(2)).await.is_ok());
    }

    #[tokio::test]
    async fn a_success_clears_the_shared_failures() {
        let bus = InProcessBus::new();
        let (first, second) = (sharing(&bus, 2).await, sharing(&bus, 1).await);
        first.fail(ACCOUNT, UnixMillis(0)).await;
        let reserved = first.reserve(ACCOUNT, UnixMillis(1)).await.unwrap();
        reserved.clear().await;

        assert_eq!(second.check(ACCOUNT, UnixMillis(2)).await, Ok(()));
    }
}
