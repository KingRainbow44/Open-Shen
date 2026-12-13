//! A robot's pings in flight, matched to their replies by seq and timed from the planned send.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tokio::time::{Duration, Instant};

use crate::swarm::stats::Histogram;

/// One ping interval: a reply slower than this is late, though still timed.
pub(crate) const PING_TIMEOUT: Duration = Duration::from_secs(5);
/// A ping unanswered this long is lost, and its reply no longer looked for.
const PING_LOST: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct PingCounts {
    pub sent: u64,
    pub answered: u64,
    /// Answered, but after `PING_TIMEOUT`.
    pub late: u64,
    pub lost: u64,
}

impl PingCounts {
    pub fn add(&mut self, other: &Self) {
        self.sent += other.sent;
        self.answered += other.answered;
        self.late += other.late;
        self.lost += other.lost;
    }
}

#[derive(Debug, Default)]
pub(crate) struct Pings {
    /// When each ping in flight was due, not when the robot got round to sending it.
    in_flight: HashMap<u32, Instant>,
    pub counts: PingCounts,
    pub rtt: Histogram,
}

impl Pings {
    /// Also gives up on pings unanswered past `PING_LOST`.
    pub fn sent(&mut self, seq: u32, due: Instant) {
        self.give_up(due, PING_LOST);
        self.in_flight.insert(seq, due);
        self.counts.sent += 1;
    }

    /// A reply to a seq not in flight (a duplicate, or one already lost) is ignored.
    pub fn answered(&mut self, seq: u32, now: Instant) {
        let Some(due) = self.in_flight.remove(&seq) else {
            return;
        };

        let rtt = now.saturating_duration_since(due);
        self.rtt
            .record(u64::try_from(rtt.as_micros()).unwrap_or(u64::MAX));
        self.counts.answered += 1;
        self.counts.late += u64::from(rtt > PING_TIMEOUT);
    }

    /// At the robot's end: pings past `PING_TIMEOUT` are lost, younger ones were still in time.
    pub fn finish(&mut self, now: Instant) {
        self.give_up(now, PING_TIMEOUT);
        self.in_flight.clear();
    }

    fn give_up(&mut self, now: Instant, after: Duration) {
        let before = self.in_flight.len();
        self.in_flight
            .retain(|_, due| now.saturating_duration_since(*due) <= after);
        self.counts.lost += (before - self.in_flight.len()) as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_are_matched_by_seq_even_out_of_order() {
        let start = Instant::now();
        let mut pings = Pings::default();
        pings.sent(1, start);
        pings.sent(2, start + Duration::from_millis(10));
        pings.answered(2, start + Duration::from_millis(30));
        pings.answered(1, start + Duration::from_millis(50));
        pings.answered(1, start + Duration::from_millis(60));
        pings.answered(9, start + Duration::from_millis(60));

        assert_eq!(pings.counts.answered, 2);
        let rtt = pings.rtt.percentiles().unwrap();
        assert_eq!((rtt.min, rtt.max), (20.0, 50.0));
    }

    #[test]
    fn a_round_trip_counts_from_the_planned_send() {
        let due = Instant::now();
        let mut pings = Pings::default();
        pings.sent(1, due);
        pings.answered(1, due + Duration::from_millis(80));
        assert_eq!(pings.rtt.max_us, 80_000);
    }

    #[test]
    fn a_slow_reply_is_late_and_timed_and_a_missing_one_is_lost() {
        let start = Instant::now();
        let mut pings = Pings::default();
        pings.sent(1, start);
        pings.sent(2, start);
        pings.answered(1, start + Duration::from_secs(7));
        pings.sent(3, start + Duration::from_secs(31));
        pings.answered(2, start + Duration::from_secs(31));

        let counts = &pings.counts;
        assert_eq!(
            (counts.sent, counts.answered, counts.late, counts.lost),
            (3, 1, 1, 1)
        );
        assert_eq!(pings.rtt.max_us, 7_000_000);
    }

    #[test]
    fn at_the_end_only_pings_past_the_timeout_are_lost() {
        let start = Instant::now();
        let mut pings = Pings::default();
        pings.sent(1, start);
        pings.sent(2, start + Duration::from_secs(4));
        pings.finish(start + Duration::from_secs(6));
        assert_eq!((pings.counts.lost, pings.counts.answered), (1, 0));
    }
}
