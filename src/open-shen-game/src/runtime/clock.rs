use open_shen_types::UnixMillis;
use tokio::time::Instant;

/// Unix millis that never step back and follow paused tokio time in tests.
#[derive(Clone, Copy, Debug)]
pub struct RuntimeClock {
    start_unix: UnixMillis,
    start: Instant,
}

impl RuntimeClock {
    pub fn new() -> Self {
        Self::starting_at(UnixMillis::now())
    }

    pub fn starting_at(start_unix: UnixMillis) -> Self {
        Self {
            start_unix,
            start: Instant::now(),
        }
    }

    pub fn now(&self) -> UnixMillis {
        self.start_unix.saturating_add(self.start.elapsed())
    }

    /// When `now` reaches `at`; a time before the clock started is its start.
    pub fn instant_at(&self, at: UnixMillis) -> Instant {
        self.start + at.saturating_since(self.start_unix)
    }
}

impl Default for RuntimeClock {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn now_follows_paused_tokio_time() {
        let clock = RuntimeClock::starting_at(UnixMillis(1_000));
        assert_eq!(clock.now(), UnixMillis(1_000));
        tokio::time::advance(Duration::from_millis(1_500)).await;
        assert_eq!(clock.now(), UnixMillis(2_500));
    }

    #[tokio::test(start_paused = true)]
    async fn instant_at_is_when_now_reaches_that_time() {
        let clock = RuntimeClock::starting_at(UnixMillis(1_000));
        let at = clock.instant_at(UnixMillis(1_250));
        tokio::time::sleep_until(at).await;
        assert_eq!(clock.now(), UnixMillis(1_250));
        assert_eq!(
            clock.instant_at(UnixMillis(10)),
            clock.instant_at(UnixMillis(1_000))
        );
    }
}
