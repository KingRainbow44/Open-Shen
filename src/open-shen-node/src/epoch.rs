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

pub struct EpochClock {
    next: u64,
}

impl EpochClock {
    /// Seeded from wall-clock microseconds so a restarted node never reissues an old epoch.
    pub fn new(wall_micros: u64) -> Self {
        Self {
            next: wall_micros.max(1),
        }
    }

    /// Sticks at `u64::MAX` instead of wrapping, since a game can re-announce any epoch.
    pub fn issue(&mut self) -> u64 {
        let epoch = self.next;
        self.next = self.next.saturating_add(1);
        epoch
    }

    /// Called with every re-announced epoch so new ones stay above them.
    pub fn observe(&mut self, seen: u64) {
        self.next = self.next.max(seen.saturating_add(1));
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
        clock.observe(5_000);
        assert!(clock.issue() > 5_000);
        clock.observe(10);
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
        let mut clock = EpochClock::new(1_000);
        clock.observe(u64::MAX - 1);

        let issued = [clock.next_login().get(), clock.next_login().get()];

        assert_eq!(issued, [u64::MAX, u64::MAX]);
    }

    #[test]
    fn a_zero_seed_still_issues_nonzero_epochs() {
        let mut clock = EpochClock::new(0);
        assert_ne!(clock.issue(), 0);
    }
}
