use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv6Addr};
use std::num::NonZeroU32;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// A sliding window of attempts per client address, IPv6 per /64; counts per process.
pub struct AddressLimiter {
    limit: usize,
    window_ms: u64,
    recent: Mutex<HashMap<IpAddr, VecDeque<u64>>>,
}

impl AddressLimiter {
    pub fn new(limit: NonZeroU32, window: Duration) -> Self {
        Self {
            limit: usize::try_from(limit.get()).unwrap_or(usize::MAX),
            window_ms: u64::try_from(window.as_millis()).unwrap_or(u64::MAX),
            recent: Mutex::default(),
        }
    }

    /// Counts the attempt when admitted; `now_ms` must come from one clock per limiter.
    pub fn admit(&self, ip: IpAddr, now_ms: u64) -> bool {
        let mut recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        recent.retain(|_, attempts| {
            while attempts
                .front()
                .is_some_and(|&at| at.saturating_add(self.window_ms) <= now_ms)
            {
                attempts.pop_front();
            }
            !attempts.is_empty()
        });
        let attempts = recent.entry(per_host(ip)).or_default();
        if attempts.len() >= self.limit {
            return false;
        }
        attempts.push_back(now_ms);
        true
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
    }

    #[test]
    fn the_limiter_forgets_attempts_older_than_the_window() {
        let limiter = five_an_hour();
        limiter.admit(ip("203.0.113.9"), 0);
        limiter.admit(ip("203.0.113.10"), HOUR_MS / 2);
        limiter.admit(ip("203.0.113.11"), HOUR_MS);
        let recent = limiter.recent.lock().unwrap();
        let mut kept: Vec<_> = recent.keys().copied().collect();
        kept.sort();
        assert_eq!(kept, [ip("203.0.113.10"), ip("203.0.113.11")]);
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
