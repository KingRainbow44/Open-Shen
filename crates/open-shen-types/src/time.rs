use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Wall-clock milliseconds since the Unix epoch, as saves and the wire carry them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct UnixMillis(pub u64);

impl UnixMillis {
    /// A clock set before 1970 reads as 0.
    pub fn now() -> Self {
        let elapsed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Self(saturating_millis(elapsed))
    }

    pub const fn saturating_add(self, duration: Duration) -> Self {
        Self(self.0.saturating_add(saturating_millis(duration)))
    }

    pub const fn saturating_since(self, earlier: Self) -> Duration {
        Duration::from_millis(self.0.saturating_sub(earlier.0))
    }

    pub const fn as_secs(self) -> u64 {
        self.0 / 1000
    }
}

const fn saturating_millis(duration: Duration) -> u64 {
    let millis = duration.as_millis();
    if millis > u64::MAX as u128 {
        u64::MAX
    } else {
        millis as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_millis_saturates_instead_of_wrapping() {
        let late = UnixMillis(u64::MAX - 1);
        assert_eq!(
            late.saturating_add(Duration::from_millis(5)),
            UnixMillis(u64::MAX)
        );
        assert_eq!(late.saturating_add(Duration::MAX), UnixMillis(u64::MAX));
        assert_eq!(
            UnixMillis(5).saturating_since(UnixMillis(10)),
            Duration::ZERO
        );
        assert_eq!(
            UnixMillis(1500).saturating_since(UnixMillis(500)),
            Duration::from_secs(1)
        );
    }

    #[test]
    fn as_secs_truncates_the_milliseconds() {
        assert_eq!(UnixMillis(1999).as_secs(), 1);
    }
}
