use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv6Addr};
use std::num::NonZeroU32;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// Attempts remembered across every address.
///
/// Past it the oldest is forgotten first.
const MAX_TRACKED_ATTEMPTS: usize = 1 << 16;

/// A sliding window of attempts per client address, IPv6 per /64.
///
/// Counts per process.
pub struct AddressLimiter {
    limit: u32,
    window_ms: u64,
    max_tracked: usize,
    recent: Mutex<Recent>,
}

/// Every admitted attempt in arrival order, and how many of them each address holds.
#[derive(Default)]
struct Recent {
    attempts: VecDeque<(u64, IpAddr)>,
    per_address: HashMap<IpAddr, u32>,
}

impl AddressLimiter {
    pub fn new(limit: NonZeroU32, window: Duration) -> Self {
        Self::bounded(limit, window, MAX_TRACKED_ATTEMPTS)
    }

    fn bounded(limit: NonZeroU32, window: Duration, max_tracked: usize) -> Self {
        Self {
            limit: limit.get(),
            window_ms: u64::try_from(window.as_millis()).unwrap_or(u64::MAX),
            max_tracked,
            recent: Mutex::default(),
        }
    }

    /// Counts the attempt when admitted.
    ///
    /// `now_ms` must come from one clock per limiter.
    pub fn admit(&self, ip: IpAddr, now_ms: u64) -> bool {
        let mut recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        while recent
            .attempts
            .front()
            .is_some_and(|&(at, _)| at.saturating_add(self.window_ms) <= now_ms)
        {
            recent.forget_oldest();
        }

        let key = per_host(ip);
        if recent.per_address.get(&key).copied().unwrap_or(0) >= self.limit {
            return false;
        }

        if recent.attempts.len() >= self.max_tracked {
            recent.forget_oldest();
        }

        recent.attempts.push_back((now_ms, key));
        *recent.per_address.entry(key).or_default() += 1;

        true
    }
}

impl Recent {
    fn forget_oldest(&mut self) {
        let Some((_, key)) = self.attempts.pop_front() else {
            return;
        };

        if let Some(count) = self.per_address.get_mut(&key) {
            *count -= 1;
            if *count == 0 {
                self.per_address.remove(&key);
            }
        }
    }
}

/// IPv4-mapped addresses as IPv4, IPv6 cut to its /64.
pub fn per_host(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from_bits(v6.to_bits() & (u128::MAX << 64))),
        v4 => v4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR_MS: u64 = 60 * 60 * 1000;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn five_an_hour() -> AddressLimiter {
        AddressLimiter::new(NonZeroU32::new(5).unwrap(), Duration::from_secs(60 * 60))
    }

    fn tracked(limiter: &AddressLimiter) -> Vec<IpAddr> {
        let recent = limiter.recent.lock().unwrap();
        let mut kept: Vec<_> = recent.per_address.keys().copied().collect();
        kept.sort();

        kept
    }

    #[test]
    fn the_limiter_admits_its_limit_per_address_per_window() {
        let limiter = five_an_hour();
        for minute in 0..5 {
            assert!(limiter.admit(ip("203.0.113.9"), minute * 60_000));
        }

        assert!(!limiter.admit(ip("203.0.113.9"), 10 * 60_000));
        assert!(limiter.admit(ip("203.0.113.10"), 10 * 60_000));
        assert!(limiter.admit(ip("203.0.113.9"), HOUR_MS));
        assert!(!limiter.admit(ip("203.0.113.9"), HOUR_MS + 1));
        assert!(limiter.admit(ip("203.0.113.9"), HOUR_MS + 60_000));
    }

    #[test]
    fn a_refused_attempt_is_not_counted() {
        let limiter = five_an_hour();
        for _ in 0..5 {
            assert!(limiter.admit(ip("203.0.113.9"), 0));
        }

        for minute in 1..60 {
            assert!(!limiter.admit(ip("203.0.113.9"), minute * 60_000));
        }

        assert!(limiter.admit(ip("203.0.113.9"), HOUR_MS));
    }

    #[test]
    fn the_limiter_forgets_attempts_older_than_the_window() {
        let limiter = five_an_hour();
        limiter.admit(ip("203.0.113.9"), 0);
        limiter.admit(ip("203.0.113.10"), HOUR_MS / 2);
        limiter.admit(ip("203.0.113.11"), HOUR_MS);
        assert_eq!(tracked(&limiter), [ip("203.0.113.10"), ip("203.0.113.11")]);
        assert_eq!(limiter.recent.lock().unwrap().attempts.len(), 2);
    }

    #[test]
    fn past_its_bound_the_limiter_forgets_the_oldest_attempt() {
        let limit = NonZeroU32::new(2).unwrap();
        let limiter = AddressLimiter::bounded(limit, Duration::from_secs(60 * 60), 3);
        assert!(limiter.admit(ip("203.0.113.9"), 0));
        assert!(limiter.admit(ip("203.0.113.9"), 1));
        assert!(!limiter.admit(ip("203.0.113.9"), 2));
        for (host, at) in (10..20).zip(3..) {
            assert!(limiter.admit(ip(&format!("198.51.100.{host}")), at));
            assert!(limiter.recent.lock().unwrap().attempts.len() <= 3);
            assert!(tracked(&limiter).len() <= 3);
        }

        assert_eq!(
            tracked(&limiter),
            [
                ip("198.51.100.17"),
                ip("198.51.100.18"),
                ip("198.51.100.19")
            ]
        );
        assert!(limiter.admit(ip("203.0.113.9"), 20));
    }

    #[test]
    fn ipv6_addresses_in_one_slash_64_share_the_limit() {
        let limiter = five_an_hour();
        for host in 1..=5 {
            assert!(limiter.admit(ip(&format!("2001:db8::{host}")), 0));
        }

        assert!(!limiter.admit(ip("2001:db8::ffff:6"), 0));
        assert!(limiter.admit(ip("2001:db8:0:1::1"), 0));
        assert!(limiter.admit(ip("::ffff:198.51.100.1"), 0));
        assert_eq!(per_host(ip("::ffff:198.51.100.1")), ip("198.51.100.1"));
    }
}
