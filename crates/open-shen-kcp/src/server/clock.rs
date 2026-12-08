use std::time::Instant;

/// KCP's `ts`: milliseconds since `epoch`, wrapping every 49.7 days like `ikcp.c`'s clock.
pub(crate) fn millis_since(epoch: Instant, now: Instant) -> u32 {
    now.saturating_duration_since(epoch).as_millis() as u32
}
