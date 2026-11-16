use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv6Addr};
use std::num::NonZeroU32;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use open_shen_types::{AccountId, UnixMillis};

/// Sliding window; a refusal lasts until the oldest counted failure is this old.
pub const LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);

/// IPv6 is keyed by its /64, since one host commonly holds a whole /64.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum LimitKey {
    Account(AccountId),
    Address(IpAddr),
}

type Failures = HashMap<LimitKey, VecDeque<UnixMillis>>;

/// Counts per sdk instance, so N instances behind one proxy allow N times the limit.
pub struct LoginLimiter {
    failures: Mutex<Failures>,
    per_account: NonZeroU32,
    per_address: NonZeroU32,
}

/// A failure counted up front; dropping it takes it back, `keep` makes it stick.
#[must_use]
pub struct Reserved<'a> {
    limiter: &'a LoginLimiter,
    key: LimitKey,
    at: UnixMillis,
    kept: bool,
}

impl Reserved<'_> {
    pub fn keep(mut self) {
        self.kept = true;
    }
}

impl LoginLimiter {
    pub fn new(per_account: NonZeroU32, per_address: NonZeroU32) -> Self {
        Self {
            failures: Mutex::default(),
            per_account,
            per_address,
        }
    }

    /// `Err(retry_after_secs)` once the key holds its limit of failures inside the window.
    pub fn check(&self, key: LimitKey, now: UnixMillis) -> Result<(), u64> {
        let key = normalized(key);
        self.admits(&self.lock(), key, now)
    }

    /// `check` and `fail` under one lock, so parallel guesses cannot all pass before one fails.
    pub fn reserve(&self, key: LimitKey, now: UnixMillis) -> Result<Reserved<'_>, u64> {
        let key = normalized(key);
        let mut failures = self.lock();
        self.admits(&failures, key, now)?;
        record(&mut failures, key, now);
        Ok(Reserved {
            limiter: self,
            key,
            at: now,
            kept: false,
        })
    }

    pub fn fail(&self, key: LimitKey, now: UnixMillis) {
        record(&mut self.lock(), normalized(key), now);
    }

    pub fn clear(&self, key: LimitKey) {
        self.lock().remove(&normalized(key));
    }

    /// Drops keys whose newest failure left the window; run by the sweep.
    pub fn prune(&self, now: UnixMillis) {
        self.lock()
            .retain(|_, times| times.back().is_some_and(|&at| in_window(at, now)));
    }

    fn admits(&self, failures: &Failures, key: LimitKey, now: UnixMillis) -> Result<(), u64> {
        let limit = match key {
            LimitKey::Account(_) => self.per_account,
            LimitKey::Address(_) => self.per_address,
        }
        .get() as usize;
        let Some(times) = failures.get(&key) else {
            return Ok(());
        };
        let live: Vec<UnixMillis> = times
            .iter()
            .copied()
            .filter(|&at| in_window(at, now))
            .collect();
        if live.len() < limit {
            return Ok(());
        }
        let freed_at = live[live.len() - limit].saturating_add(LOGIN_WINDOW);
        Err(freed_at.saturating_since(now).as_millis().div_ceil(1000) as u64)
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

fn in_window(at: UnixMillis, now: UnixMillis) -> bool {
    at.saturating_add(LOGIN_WINDOW) > now
}

fn normalized(key: LimitKey) -> LimitKey {
    match key {
        LimitKey::Address(address) => LimitKey::Address(per_host(address)),
        account => account,
    }
}

/// IPv4-mapped addresses as IPv4, IPv6 cut to its /64.
pub(crate) fn per_host(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from_bits(v6.to_bits() & (u128::MAX << 64))),
        v4 => v4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW_MS: u64 = 15 * 60 * 1000;

    fn limiter(per_account: u32, per_address: u32) -> LoginLimiter {
        let limit = |n| NonZeroU32::new(n).unwrap();
        LoginLimiter::new(limit(per_account), limit(per_address))
    }

    fn address(text: &str) -> LimitKey {
        LimitKey::Address(text.parse().unwrap())
    }

    #[test]
    fn an_address_is_refused_after_its_failure_limit_until_the_window_passes() {
        let limiter = limiter(5, 20);
        let key = address("203.0.113.9");
        for at in 0..20 {
            assert_eq!(limiter.check(key, UnixMillis(at * 1000)), Ok(()));
            limiter.fail(key, UnixMillis(at * 1000));
        }
        assert_eq!(limiter.check(key, UnixMillis(20_000)), Err(880));
        assert_eq!(limiter.check(key, UnixMillis(WINDOW_MS - 1)), Err(1));
        assert_eq!(limiter.check(key, UnixMillis(WINDOW_MS)), Ok(()));
        assert_eq!(
            limiter.check(address("203.0.113.10"), UnixMillis(20_000)),
            Ok(())
        );
    }

    #[test]
    fn an_account_is_refused_after_five_failures_in_fifteen_minutes() {
        let limiter = limiter(5, 20);
        let key = LimitKey::Account(AccountId(7));
        for minute in 0..4 {
            limiter.fail(key, UnixMillis(minute * 60_000));
        }
        assert_eq!(limiter.check(key, UnixMillis(240_000)), Ok(()));
        limiter.fail(key, UnixMillis(240_000));
        assert_eq!(limiter.check(key, UnixMillis(300_000)), Err(600));
        assert_eq!(limiter.check(key, UnixMillis(WINDOW_MS)), Ok(()));
        assert_eq!(
            limiter.check(LimitKey::Account(AccountId(8)), UnixMillis(300_000)),
            Ok(())
        );
    }

    #[test]
    fn a_successful_login_clears_the_account_failures() {
        let limiter = limiter(5, 20);
        let key = LimitKey::Account(AccountId(7));
        for _ in 0..5 {
            limiter.fail(key, UnixMillis(0));
        }
        assert!(limiter.check(key, UnixMillis(1)).is_err());
        limiter.clear(key);
        assert_eq!(limiter.check(key, UnixMillis(1)), Ok(()));
    }

    #[test]
    fn a_reserved_failure_counts_until_it_is_released() {
        let limiter = limiter(2, 20);
        let key = LimitKey::Account(AccountId(7));
        let kept = limiter.reserve(key, UnixMillis(0)).unwrap();
        let released = limiter.reserve(key, UnixMillis(0)).unwrap();
        assert!(limiter.reserve(key, UnixMillis(0)).is_err());
        drop(released);
        kept.keep();
        assert!(limiter.check(key, UnixMillis(1)).is_ok());
        limiter.fail(key, UnixMillis(1));
        assert!(limiter.check(key, UnixMillis(1)).is_err());
    }

    #[test]
    fn ipv6_addresses_in_one_slash_64_share_a_counter() {
        let limiter = limiter(5, 2);
        limiter.fail(address("2001:db8::1"), UnixMillis(0));
        limiter.fail(address("2001:db8::ffff:2"), UnixMillis(0));
        assert!(
            limiter
                .check(address("2001:db8::abcd"), UnixMillis(1))
                .is_err()
        );
        assert_eq!(
            limiter.check(address("2001:db8:0:1::1"), UnixMillis(1)),
            Ok(())
        );
        limiter.fail(address("::ffff:198.51.100.1"), UnixMillis(0));
        limiter.fail(address("198.51.100.1"), UnixMillis(0));
        assert!(
            limiter
                .check(address("198.51.100.1"), UnixMillis(1))
                .is_err()
        );
    }

    #[test]
    fn prune_drops_keys_outside_the_window() {
        let limiter = limiter(5, 20);
        limiter.fail(address("203.0.113.9"), UnixMillis(0));
        limiter.fail(LimitKey::Account(AccountId(7)), UnixMillis(60_000));
        limiter.prune(UnixMillis(WINDOW_MS));
        assert_eq!(limiter.failures.lock().unwrap().len(), 1);
        limiter.prune(UnixMillis(WINDOW_MS + 60_000));
        assert!(limiter.failures.lock().unwrap().is_empty());
    }
}
