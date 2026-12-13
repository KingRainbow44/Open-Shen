use std::net::IpAddr;
use std::num::NonZeroU32;
use std::time::Duration;

use open_shen_transport::kv::Kv;
use open_shen_types::{AccountId, UnixMillis};

use crate::accounts::shared::{Reserved, Windows, address_key};

/// Sliding login window: a refusal lasts until the oldest counted failure is this old.
pub const LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);

/// The bucket every sdk counts login attempts in, with `LOGIN_WINDOW` as its ttl.
pub const LIMITS_BUCKET: &str = "global_limits";

/// IPv6 is keyed by its /64, since one host commonly holds a whole /64.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum LimitKey {
    Account(AccountId),
    /// A name no account holds, hashed, so guessing it costs what guessing a real one does.
    Unknown(u64),
    Address(IpAddr),
}

/// Counts per sdk instance, and across every sdk sharing a bucket once it has one.
pub struct LoginLimiter {
    windows: Windows,
    per_account: NonZeroU32,
    per_address: NonZeroU32,
}

impl LoginLimiter {
    pub fn new(per_account: NonZeroU32, per_address: NonZeroU32) -> Self {
        Self {
            windows: Windows::new(None),
            per_account,
            per_address,
        }
    }

    /// The same limits, counted in `shared` as well; this sdk's own count starts empty.
    pub fn sharing(&self, shared: Kv) -> Self {
        Self {
            windows: Windows::new(Some(shared)),
            per_account: self.per_account,
            per_address: self.per_address,
        }
    }

    /// Counts a failure up front, in the KV too, so parallel guesses can't all pass first.
    pub fn reserve(&self, key: LimitKey, now: UnixMillis) -> Result<Reserved, u64> {
        self.windows
            .reserve(shared_key(key), self.limit(key), LOGIN_WINDOW, now)
    }

    /// For a token no one guesses: only a kept failure reaches the KV, so a success never waits.
    pub fn reserve_deferred(&self, key: LimitKey, now: UnixMillis) -> Result<Reserved, u64> {
        self.windows
            .reserve_deferred(shared_key(key), self.limit(key), LOGIN_WINDOW, now)
    }

    pub fn clear(&self, key: LimitKey) {
        self.windows.clear(shared_key(key));
    }

    /// Drops keys whose newest failure left the window, run by the sweep.
    pub fn prune(&self, now: UnixMillis) {
        self.windows.prune(now);
    }

    fn limit(&self, key: LimitKey) -> usize {
        let limit = match key {
            LimitKey::Account(_) | LimitKey::Unknown(_) => self.per_account,
            LimitKey::Address(_) => self.per_address,
        };

        limit.get() as usize
    }
}

fn shared_key(key: LimitKey) -> String {
    match key {
        LimitKey::Account(account) => format!("login.account.{}", account.0),
        LimitKey::Unknown(hash) => format!("login.unknown.{hash:016x}"),
        LimitKey::Address(address) => address_key("login.address", address),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_transport::{
        Broker, BrokerConfig, Identity, InProcessBus, Scope, ServerId, ServiceKind,
    };
    use tokio::time::Instant;

    use super::*;
    use crate::accounts::shared::{BREAKER_COOLDOWN, REFUSAL_TTL, SHARED_TIMEOUT};

    const WINDOW_MS: u64 = LOGIN_WINDOW.as_millis() as u64;
    const ACCOUNT: LimitKey = LimitKey::Account(AccountId(7));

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

    /// A failed attempt, or the refusal that came instead.
    async fn fail(limiter: &LoginLimiter, key: LimitKey, at: u64) -> Result<(), u64> {
        limiter.reserve(key, UnixMillis(at))?.keep().await
    }

    fn kv(limiter: &LoginLimiter) -> &Kv {
        limiter.windows.kv().unwrap()
    }

    #[tokio::test]
    async fn an_address_is_refused_after_its_failure_limit_until_the_window_passes() {
        let limiter = limiter(5, 20);
        let key = address("203.0.113.9");
        for at in 0..20 {
            assert_eq!(fail(&limiter, key, at * 1000).await, Ok(()));
        }

        assert_eq!(fail(&limiter, key, 20_000).await, Err(880));
        assert_eq!(fail(&limiter, key, WINDOW_MS - 1).await, Err(1));
        assert_eq!(fail(&limiter, key, WINDOW_MS).await, Ok(()));
        assert_eq!(
            fail(&limiter, address("203.0.113.10"), 20_000).await,
            Ok(())
        );
    }

    #[tokio::test]
    async fn an_account_is_refused_after_five_failures_in_fifteen_minutes() {
        let limiter = limiter(5, 20);
        for minute in 0..5 {
            assert_eq!(fail(&limiter, ACCOUNT, minute * 60_000).await, Ok(()));
        }

        assert_eq!(fail(&limiter, ACCOUNT, 300_000).await, Err(600));
        assert_eq!(fail(&limiter, ACCOUNT, WINDOW_MS).await, Ok(()));
        let other = LimitKey::Account(AccountId(8));
        assert_eq!(fail(&limiter, other, 300_000).await, Ok(()));
    }

    #[tokio::test]
    async fn a_successful_login_clears_the_account_failures() {
        let limiter = limiter(5, 20);
        for _ in 0..4 {
            fail(&limiter, ACCOUNT, 0).await.unwrap();
        }

        let reserved = limiter.reserve(ACCOUNT, UnixMillis(0)).unwrap();
        assert_eq!(reserved.clear().await, Ok(()));
        for _ in 0..5 {
            assert_eq!(fail(&limiter, ACCOUNT, 1).await, Ok(()));
        }
    }

    #[tokio::test]
    async fn a_reserved_failure_counts_until_it_is_released() {
        let limiter = limiter(2, 20);
        let kept = limiter.reserve(ACCOUNT, UnixMillis(0)).unwrap();
        let released = limiter.reserve(ACCOUNT, UnixMillis(0)).unwrap();
        assert!(limiter.reserve(ACCOUNT, UnixMillis(0)).is_err());

        drop(released);
        kept.keep().await.unwrap();
        assert_eq!(fail(&limiter, ACCOUNT, 1).await, Ok(()));
        assert!(limiter.reserve(ACCOUNT, UnixMillis(1)).is_err());
    }

    #[tokio::test]
    async fn ipv6_addresses_in_one_slash_64_share_a_counter() {
        let limiter = limiter(5, 2);
        fail(&limiter, address("2001:db8::1"), 0).await.unwrap();
        fail(&limiter, address("2001:db8::ffff:2"), 0)
            .await
            .unwrap();
        assert!(
            limiter
                .reserve(address("2001:db8::abcd"), UnixMillis(1))
                .is_err()
        );
        assert!(
            limiter
                .reserve(address("2001:db8:0:1::1"), UnixMillis(1))
                .is_ok()
        );

        fail(&limiter, address("::ffff:198.51.100.1"), 0)
            .await
            .unwrap();
        fail(&limiter, address("198.51.100.1"), 0).await.unwrap();
        assert!(
            limiter
                .reserve(address("198.51.100.1"), UnixMillis(1))
                .is_err()
        );
    }

    #[tokio::test]
    async fn prune_drops_keys_outside_the_window() {
        let limiter = limiter(5, 20);
        fail(&limiter, address("203.0.113.9"), 0).await.unwrap();
        fail(&limiter, ACCOUNT, 60_000).await.unwrap();
        limiter.prune(UnixMillis(WINDOW_MS));
        assert_eq!(limiter.windows.tracked(), 1);

        limiter.prune(UnixMillis(WINDOW_MS + 60_000));
        assert_eq!(limiter.windows.tracked(), 0);
    }

    #[tokio::test]
    async fn failures_in_the_same_millisecond_all_count() {
        let bus = InProcessBus::new();
        let (first, second) = (sharing(&bus, 3).await, sharing(&bus, 3).await);
        fail(&first, ACCOUNT, 5).await.unwrap();
        fail(&first, ACCOUNT, 5).await.unwrap();
        fail(&second, ACCOUNT, 5).await.unwrap();

        assert_eq!(fail(&first, ACCOUNT, 5).await, Err(900));
        assert_eq!(fail(&second, ACCOUNT, 5).await, Err(900));
    }

    #[tokio::test]
    async fn two_sdks_sharing_a_bucket_enforce_one_combined_limit() {
        let bus = InProcessBus::new();
        let (first, second) = (sharing(&bus, 5).await, sharing(&bus, 5).await);
        for at in 0..3 {
            fail(&first, ACCOUNT, at).await.unwrap();
        }
        for at in 3..5 {
            fail(&second, ACCOUNT, at).await.unwrap();
        }

        assert_eq!(fail(&first, ACCOUNT, 10).await, Err(900));
        assert!(fail(&second, ACCOUNT, 10).await.is_err());
        let third = sharing(&bus, 5).await;
        assert!(fail(&third, ACCOUNT, 10).await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn parallel_guesses_on_two_sdks_share_one_budget() {
        let bus = InProcessBus::new();
        let (first, second) = (sharing(&bus, 3).await, sharing(&bus, 3).await);
        kv(&first).set_delay(Duration::from_millis(10));

        let mut reserved = Vec::new();
        for _ in 0..4 {
            reserved.extend(first.reserve(ACCOUNT, UnixMillis(0)));
            reserved.extend(second.reserve(ACCOUNT, UnixMillis(0)));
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

    #[tokio::test(start_paused = true)]
    async fn a_failure_leaves_the_window_and_the_bucket_after_fifteen_minutes() {
        let bus = InProcessBus::new();
        let (first, second) = (sharing(&bus, 1).await, sharing(&bus, 1).await);
        fail(&first, ACCOUNT, 0).await.unwrap();

        assert_eq!(fail(&second, ACCOUNT, 1000).await, Err(899));
        assert!(kv(&first).get("login.account.7").await.unwrap().is_some());
        tokio::time::advance(LOGIN_WINDOW).await;
        assert!(kv(&first).get("login.account.7").await.unwrap().is_none());
        assert_eq!(fail(&second, ACCOUNT, WINDOW_MS + 1).await, Ok(()));
    }

    #[tokio::test(start_paused = true)]
    async fn a_success_on_one_sdk_frees_the_account_on_the_other() {
        let bus = InProcessBus::new();
        let (first, second) = (sharing(&bus, 2).await, sharing(&bus, 2).await);
        fail(&second, ACCOUNT, 0).await.unwrap();
        fail(&second, ACCOUNT, 1).await.unwrap();
        assert!(fail(&second, ACCOUNT, 2).await.is_err());
        assert!(
            first
                .reserve(ACCOUNT, UnixMillis(2))
                .unwrap()
                .keep()
                .await
                .is_err()
        );

        // A reset wipes the key; `second` trusts its own refusal for `REFUSAL_TTL` still.
        first.clear(ACCOUNT);
        tokio::time::sleep(Duration::from_millis(1)).await;
        tokio::time::advance(REFUSAL_TTL).await;

        assert_eq!(fail(&second, ACCOUNT, 3).await, Ok(()));
        let reserved = first.reserve(ACCOUNT, UnixMillis(4)).unwrap();
        assert_eq!(reserved.clear().await, Ok(()));
        tokio::time::sleep(Duration::from_millis(1)).await;
        assert_eq!(fail(&second, ACCOUNT, 5).await, Ok(()));
        assert_eq!(fail(&second, ACCOUNT, 6).await, Ok(()));
    }

    #[tokio::test(start_paused = true)]
    async fn a_released_reservation_leaves_the_bucket() {
        let bus = InProcessBus::new();
        let (first, second) = (sharing(&bus, 1).await, sharing(&bus, 1).await);
        let reserved = first.reserve(ACCOUNT, UnixMillis(0)).unwrap();
        assert_eq!(reserved.release().await, Ok(()));
        tokio::time::sleep(Duration::from_millis(1)).await;

        assert_eq!(fail(&second, ACCOUNT, 1).await, Ok(()));
    }

    #[tokio::test(start_paused = true)]
    async fn a_stalled_bucket_costs_one_timeout_then_nothing_until_the_cooldown_ends() {
        let bus = InProcessBus::new();
        let (first, second) = (sharing(&bus, 3).await, sharing(&bus, 3).await);
        fail(&second, ACCOUNT, 0).await.unwrap();
        kv(&first).set_delay(Duration::from_secs(3600));

        let started = Instant::now();
        fail(&first, ACCOUNT, 1).await.unwrap();
        assert_eq!(started.elapsed(), SHARED_TIMEOUT);

        let started = Instant::now();
        fail(&first, ACCOUNT, 2).await.unwrap();
        let reserved = first.reserve(LimitKey::Account(AccountId(8)), UnixMillis(2));
        reserved.unwrap().release().await.unwrap();
        assert_eq!(started.elapsed(), Duration::ZERO);

        tokio::time::advance(BREAKER_COOLDOWN).await;
        let started = Instant::now();
        fail(&first, ACCOUNT, 3).await.unwrap();
        assert_eq!(started.elapsed(), SHARED_TIMEOUT);
    }

    #[tokio::test(start_paused = true)]
    async fn a_bucket_that_stops_answering_leaves_each_sdk_its_own_count() {
        let bus = InProcessBus::new();
        let (first, second) = (sharing(&bus, 2).await, sharing(&bus, 2).await);
        fail(&second, ACCOUNT, 0).await.unwrap();
        assert!(kv(&first).get("login.account.7").await.unwrap().is_some());

        kv(&first).set_delay(Duration::from_secs(3600));
        fail(&first, ACCOUNT, 1).await.unwrap();
        fail(&first, ACCOUNT, 2).await.unwrap();

        assert!(fail(&first, ACCOUNT, 3).await.is_err());
        assert_eq!(fail(&second, ACCOUNT, 3).await, Ok(()));
        assert!(fail(&second, ACCOUNT, 4).await.is_err());
    }
}
