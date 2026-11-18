use std::num::NonZeroU64;

/// Per-uid login generation; replaces `login_rand`. Monotonic across node restarts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LoginEpoch(NonZeroU64);

/// Per-owner hosting generation for homes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HomeEpoch(NonZeroU64);

impl LoginEpoch {
    pub const fn new(value: u64) -> Option<Self> {
        match NonZeroU64::new(value) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

impl HomeEpoch {
    pub const fn new(value: u64) -> Option<Self> {
        match NonZeroU64::new(value) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

/// Caps a re-announced epoch's lead, or one entry could pin the clock at `u64::MAX`.
const MAX_OBSERVED_LEAD: u64 = 1 << 32;

pub struct EpochClock {
    next: u64,
    lead_limit: u64,
}

impl EpochClock {
    /// Seeded from wall-clock microseconds so a restarted node never reissues an old epoch.
    pub fn new(wall_micros: u64) -> Self {
        let next = wall_micros.max(1);
        Self {
            next,
            lead_limit: next.saturating_add(MAX_OBSERVED_LEAD),
        }
    }

    /// Sticks at `u64::MAX` instead of wrapping.
    pub fn issue(&mut self) -> u64 {
        let epoch = self.next;
        self.next = self.next.saturating_add(1);
        epoch
    }

    /// Highest epoch `observe` takes, fixed at start so no re-announce order moves it.
    pub fn lead_limit(&self) -> u64 {
        self.lead_limit
    }

    /// Keeps new epochs above `seen`; false, changing nothing, past `lead_limit`.
    #[must_use]
    pub fn observe(&mut self, seen: u64) -> bool {
        if seen > self.lead_limit {
            return false;
        }
        self.next = self.next.max(seen.saturating_add(1));
        true
    }

    pub(crate) fn next_login(&mut self) -> LoginEpoch {
        LoginEpoch::new(self.issue()).expect("the clock never issues 0")
    }

    pub(crate) fn next_home(&mut self) -> HomeEpoch {
        HomeEpoch::new(self.issue()).expect("the clock never issues 0")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epochs_increase_strictly() {
        let mut clock = EpochClock::new(1_000);
        let issued: Vec<u64> = (0..5).map(|_| clock.issue()).collect();
        assert!(
            issued.windows(2).all(|pair| pair[0] < pair[1]),
            "{issued:?}"
        );
        assert!(issued[0] >= 1_000);
    }

    #[test]
    fn epochs_stay_above_every_observed_epoch() {
        let mut clock = EpochClock::new(1_000);
        assert!(clock.observe(5_000));
        assert!(clock.issue() > 5_000);
        assert!(clock.observe(10));
        let after_low = clock.issue();
        assert!(after_low > 5_001, "{after_low}");
    }

    #[test]
    fn a_restarted_clock_starts_above_the_previous_wall_clock_seed() {
        let mut first = EpochClock::new(1_000);
        let issued: Vec<u64> = (0..100).map(|_| first.issue()).collect();
        let mut restarted = EpochClock::new(2_000);
        assert!(restarted.issue() > *issued.last().unwrap());
    }

    #[test]
    fn an_observed_maximum_epoch_never_overflows_the_clock() {
        let mut clock = EpochClock::new(u64::MAX - 10);
        assert!(clock.observe(u64::MAX - 1));

        let issued = [clock.next_login().get(), clock.next_login().get()];

        assert_eq!(issued, [u64::MAX, u64::MAX]);
    }

    #[test]
    fn an_epoch_more_than_2_pow_32_above_the_clock_is_refused() {
        let mut clock = EpochClock::new(1_000);

        let refused = clock.observe(1_000 + (1 << 32) + 1);
        let unchanged = clock.issue();
        let accepted = clock.observe(1_000 + (1 << 32));

        assert!(!refused);
        assert_eq!(unchanged, 1_000);
        assert!(accepted);
        assert_eq!(clock.issue(), 1_001 + (1 << 32));
    }

    #[test]
    fn the_lead_limit_stays_where_the_clock_started() {
        let mut clock = EpochClock::new(1_000);
        let limit = clock.lead_limit();

        let at_limit = clock.observe(limit);
        clock.issue();
        let past_limit = clock.observe(limit + 1);

        assert!(at_limit);
        assert!(!past_limit);
        assert_eq!(clock.lead_limit(), limit);
        assert_eq!(clock.issue(), limit + 2);
    }

    #[test]
    fn a_zero_seed_still_issues_nonzero_epochs() {
        let mut clock = EpochClock::new(0);
        assert_ne!(clock.issue(), 0);
    }
}
