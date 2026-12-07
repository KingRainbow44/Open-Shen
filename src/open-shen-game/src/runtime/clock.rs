use open_shen_transport::ClockOffset;
use open_shen_types::UnixMillis;
use tokio::time::Instant;

/// Unix millis that follow paused tokio time in tests, plus the region's admin offset.
#[derive(Clone, Debug)]
pub struct RuntimeClock {
    start_unix: UnixMillis,
    start: Instant,
    /// Shared by every clone, so one setting moves every world.
    offset: ClockOffset,
}

impl RuntimeClock {
    pub fn new() -> Self {
        Self::starting_at(UnixMillis::now())
    }

    pub fn starting_at(start_unix: UnixMillis) -> Self {
        Self {
            start_unix,
            start: Instant::now(),
            offset: ClockOffset::default(),
        }
    }

    /// The game-rule clock: real time plus the offset, so it steps back when the offset does.
    pub fn now(&self) -> UnixMillis {
        self.offset.shift(self.real_now())
    }

    /// Never steps back, and is for what is no game rule, such as a ban's end.
    pub fn real_now(&self) -> UnixMillis {
        self.start_unix.saturating_add(self.start.elapsed())
    }

    /// When `now` reaches `at` at the current offset.
    ///
    /// An `at` before the clock started gives its start.
    pub fn instant_at(&self, at: UnixMillis) -> Instant {
        let real_at = shifted(at, self.offset_ms().saturating_neg());
        self.start + real_at.saturating_since(self.start_unix)
    }

    pub fn offset_ms(&self) -> i64 {
        self.offset.get()
    }

    /// Returns the offset it replaces.
    pub fn set_offset_ms(&self, offset_ms: i64) -> i64 {
        self.offset.swap(offset_ms)
    }

    /// The handle `follow_clock` writes the region's setting into.
    pub fn offset(&self) -> &ClockOffset {
        &self.offset
    }
}

impl Default for RuntimeClock {
    fn default() -> Self {
        Self::new()
    }
}

/// Saturates at 1970, which `UnixMillis` cannot go below.
fn shifted(at: UnixMillis, offset_ms: i64) -> UnixMillis {
    UnixMillis(at.0.saturating_add_signed(offset_ms))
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

    #[tokio::test(start_paused = true)]
    async fn the_offset_moves_now_and_instant_at_for_every_clone() {
        let clock = RuntimeClock::starting_at(UnixMillis(1_000));
        let world = clock.clone();

        assert_eq!(clock.set_offset_ms(500), 0);
        let at = world.instant_at(UnixMillis(2_000));
        tokio::time::sleep_until(at).await;

        assert_eq!(world.now(), UnixMillis(2_000));
        assert_eq!(world.real_now(), UnixMillis(1_500));
        assert_eq!(world.offset_ms(), 500);
    }

    #[tokio::test(start_paused = true)]
    async fn a_negative_offset_never_reads_before_1970() {
        let clock = RuntimeClock::starting_at(UnixMillis(1_000));

        clock.set_offset_ms(-400);
        let back = clock.now();
        clock.set_offset_ms(i64::MIN);

        assert_eq!(back, UnixMillis(600));
        assert_eq!(clock.now(), UnixMillis(0));
        assert_eq!(clock.real_now(), UnixMillis(1_000));
    }
}
