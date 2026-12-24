//! One aggregate's save state: at most one job in flight and one queued, retries with backoff.

use std::time::Duration;

use open_shen_data::DataVersion;
use tokio::time::Instant;

use super::queue::{AckOutcome, SaveJob};

/// What dbgate answered, or `Transient` for a timeout, no responders or an unavailable dbgate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reply {
    Written,
    Superseded,
    Stale { stored: DataVersion },
    Rejected,
    Transient,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Settled {
    Acked(DataVersion, AckOutcome),
    /// Another writer stored this version or a newer one, so the queued job was dropped with it.
    Foreign {
        sent: DataVersion,
        stored: DataVersion,
    },
    Failed(DataVersion),
    Retry {
        at: Instant,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Backoff {
    pub base: Duration,
    pub cap: Duration,
}

impl Backoff {
    /// `base` doubled per consecutive failure after the first, up to `cap`.
    fn delay(self, failures: u32) -> Duration {
        let doublings = failures.saturating_sub(1).min(31);
        self.base.saturating_mul(1 << doublings).min(self.cap)
    }
}

#[derive(Default)]
pub(crate) struct AggregateState {
    /// In flight, or waiting out its backoff.
    current: Option<SaveJob>,
    queued: Option<SaveJob>,
    in_flight: bool,
    retry_at: Option<Instant>,
    failures: u32,
    highest_sent: DataVersion,
}

impl AggregateState {
    /// A job submitted while another is current replaces any older queued one.
    pub(crate) fn submit(&mut self, job: SaveJob) {
        if self.current.is_none() {
            self.current = Some(job);
        } else {
            self.queued = Some(job);
        }
    }

    /// The job to send now, marked in flight, or `None` while one is in flight or backing off.
    pub(crate) fn start(&mut self, now: Instant) -> Option<SaveJob> {
        if self.in_flight || self.retry_at.is_some_and(|at| at > now) {
            return None;
        }

        if self.retry_at.take().is_some()
            && let Some(newer) = self.queued.take()
        {
            self.current = Some(newer);
        }

        let job = self.current.clone()?;
        self.in_flight = true;
        self.highest_sent = self.highest_sent.max(job.version);

        Some(job)
    }

    pub(crate) fn settle(&mut self, reply: Reply, now: Instant, backoff: Backoff) -> Settled {
        self.in_flight = false;
        let sent = self
            .current
            .as_ref()
            .expect("settle follows a start")
            .version;
        let settled = match reply {
            Reply::Written => Settled::Acked(sent, AckOutcome::Written),
            Reply::Superseded => Settled::Acked(sent, AckOutcome::Superseded),
            Reply::Stale { stored } if stored < self.highest_sent => {
                Settled::Acked(sent, AckOutcome::Stale)
            }
            Reply::Stale { stored } => {
                self.queued = None;
                Settled::Foreign { sent, stored }
            }
            Reply::Rejected => Settled::Failed(sent),
            Reply::Transient => {
                self.failures += 1;
                let at = now + backoff.delay(self.failures);
                self.retry_at = Some(at);
                return Settled::Retry { at };
            }
        };

        if matches!(settled, Settled::Acked(..)) {
            self.failures = 0;
        }

        self.current = self.queued.take();

        settled
    }

    /// A backoff still running ends now, as the shutdown drain has no time to wait it out.
    pub(crate) fn retry_now(&mut self, now: Instant) {
        if self.retry_at.is_some() {
            self.retry_at = Some(now);
        }
    }

    /// The newest job not yet acknowledged: the queued one, else the one in flight.
    pub(crate) fn latest(&self) -> Option<&SaveJob> {
        self.queued.as_ref().or(self.current.as_ref())
    }

    pub(crate) fn is_idle(&self) -> bool {
        self.current.is_none()
    }

    pub(crate) fn retry_at(&self) -> Option<Instant> {
        self.retry_at
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_types::Uid;

    use super::*;
    use crate::save::queue::{AfterAck, AggregateKey, ProfileSummary, SaveBody};

    const BACKOFF: Backoff = Backoff {
        base: Duration::from_secs(1),
        cap: Duration::from_secs(60),
    };

    fn job(version: u32) -> SaveJob {
        SaveJob {
            key: AggregateKey::Player(Uid(10001)),
            version: DataVersion(version),
            body: SaveBody::Player {
                envelope: Arc::default(),
                summary: ProfileSummary::default(),
            },
            after_ack: AfterAck::Nothing,
        }
    }

    fn sent(state: &mut AggregateState, now: Instant) -> Option<u32> {
        state.start(now).map(|job| job.version.0)
    }

    #[test]
    fn a_second_submit_waits_for_the_first_ack() {
        let (mut state, now) = (AggregateState::default(), Instant::now());
        state.submit(job(1));
        assert_eq!(sent(&mut state, now), Some(1));
        state.submit(job(2));
        assert_eq!(sent(&mut state, now), None);
        assert_eq!(
            state.settle(Reply::Written, now, BACKOFF),
            Settled::Acked(DataVersion(1), AckOutcome::Written)
        );
        assert_eq!(sent(&mut state, now), Some(2));
        assert_eq!(
            state.settle(Reply::Written, now, BACKOFF),
            Settled::Acked(DataVersion(2), AckOutcome::Written)
        );
        assert!(state.is_idle());
    }

    #[test]
    fn a_newer_queued_job_replaces_an_older_one() {
        let (mut state, now) = (AggregateState::default(), Instant::now());
        state.submit(job(1));
        sent(&mut state, now);
        state.submit(job(2));
        state.submit(job(3));
        assert_eq!(
            state.settle(Reply::Superseded, now, BACKOFF),
            Settled::Acked(DataVersion(1), AckOutcome::Superseded)
        );
        assert_eq!(sent(&mut state, now), Some(3));
    }

    #[test]
    fn submits_while_in_flight_keep_one_queued_job_per_aggregate() {
        let (mut state, now) = (AggregateState::default(), Instant::now());
        state.submit(job(1));
        sent(&mut state, now);
        for version in 2..10 {
            state.submit(job(version));
        }

        state.settle(Reply::Written, now, BACKOFF);
        assert_eq!(sent(&mut state, now), Some(9));
        state.settle(Reply::Written, now, BACKOFF);
        assert!(state.is_idle());
    }

    #[test]
    fn stale_below_the_highest_sent_version_counts_as_acked() {
        let (mut state, now) = (AggregateState::default(), Instant::now());
        state.submit(job(4));
        sent(&mut state, now);
        let stale = Reply::Stale { stored: DataVersion(3) };
        assert_eq!(
            state.settle(stale, now, BACKOFF),
            Settled::Acked(DataVersion(4), AckOutcome::Stale)
        );
    }

    #[test]
    fn stale_at_the_sent_version_is_foreign() {
        let (mut state, now) = (AggregateState::default(), Instant::now());
        state.submit(job(4));
        sent(&mut state, now);
        let stale = Reply::Stale { stored: DataVersion(4) };
        let foreign = Settled::Foreign { sent: DataVersion(4), stored: DataVersion(4) };
        assert_eq!(state.settle(stale, now, BACKOFF), foreign);
        assert!(state.is_idle());
    }

    #[test]
    fn stale_above_the_highest_sent_version_is_foreign() {
        let (mut state, now) = (AggregateState::default(), Instant::now());
        state.submit(job(4));
        sent(&mut state, now);
        state.submit(job(5));
        let stale = Reply::Stale { stored: DataVersion(9) };
        let foreign = Settled::Foreign { sent: DataVersion(4), stored: DataVersion(9) };
        assert_eq!(state.settle(stale, now, BACKOFF), foreign);
        assert_eq!(sent(&mut state, now), None);
        assert!(state.is_idle());
    }

    #[test]
    fn a_rejected_job_fails_and_the_queued_one_goes_next() {
        let (mut state, now) = (AggregateState::default(), Instant::now());
        state.submit(job(1));
        sent(&mut state, now);
        state.submit(job(2));
        assert_eq!(
            state.settle(Reply::Rejected, now, BACKOFF),
            Settled::Failed(DataVersion(1))
        );
        assert_eq!(sent(&mut state, now), Some(2));
    }

    #[test]
    fn transient_errors_back_off_doubling_up_to_the_cap() {
        let (mut state, start) = (AggregateState::default(), Instant::now());
        state.submit(job(1));
        let mut now = start;
        let mut delays = Vec::new();
        for _ in 0..8 {
            assert_eq!(sent(&mut state, now), Some(1));
            let Settled::Retry { at } = state.settle(Reply::Transient, now, BACKOFF) else {
                panic!("a transient error retries");
            };

            assert_eq!(
                sent(&mut state, now),
                None,
                "nothing goes before the backoff ends"
            );
            delays.push((at - now).as_secs());
            now = at;
        }

        assert_eq!(delays, [1, 2, 4, 8, 16, 32, 60, 60]);
        assert_eq!(state.retry_at(), Some(now));
    }

    #[test]
    fn a_retry_resends_the_same_version() {
        let (mut state, now) = (AggregateState::default(), Instant::now());
        state.submit(job(7));
        sent(&mut state, now);
        let Settled::Retry { at } = state.settle(Reply::Transient, now, BACKOFF) else {
            panic!("a transient error retries");
        };

        assert_eq!(sent(&mut state, at), Some(7));
    }

    #[test]
    fn a_job_queued_during_a_backoff_is_sent_instead_of_the_old_one() {
        let (mut state, now) = (AggregateState::default(), Instant::now());
        state.submit(job(1));
        sent(&mut state, now);
        let Settled::Retry { at } = state.settle(Reply::Transient, now, BACKOFF) else {
            panic!("a transient error retries");
        };

        state.submit(job(2));
        assert_eq!(sent(&mut state, at), Some(2));
    }

    #[test]
    fn retry_now_cuts_a_running_backoff() {
        let (mut state, now) = (AggregateState::default(), Instant::now());
        state.submit(job(1));
        sent(&mut state, now);
        assert!(matches!(
            state.settle(Reply::Transient, now, BACKOFF),
            Settled::Retry { .. }
        ));
        state.retry_now(now);
        assert_eq!(sent(&mut state, now), Some(1));
    }

    #[test]
    fn an_ack_resets_the_backoff() {
        let (mut state, now) = (AggregateState::default(), Instant::now());
        state.submit(job(1));
        sent(&mut state, now);
        let Settled::Retry { at } = state.settle(Reply::Transient, now, BACKOFF) else {
            panic!("a transient error retries");
        };

        sent(&mut state, at);
        state.settle(Reply::Written, at, BACKOFF);
        state.submit(job(2));
        sent(&mut state, at);
        let Settled::Retry { at: next } = state.settle(Reply::Transient, at, BACKOFF) else {
            panic!("a transient error retries");
        };

        assert_eq!(next - at, Duration::from_secs(1));
    }
}
