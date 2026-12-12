use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// More faults than this inside `BREAKER_WINDOW` disable the plugin on this process.
const BREAKER_FAULTS: usize = 5;
const BREAKER_WINDOW: Duration = Duration::from_secs(60);

/// The fault times of one plugin on one process, for the breaker.
#[derive(Debug, Default)]
pub(crate) struct FaultWindow {
    recent: VecDeque<Instant>,
}

impl FaultWindow {
    /// Records a fault.
    ///
    /// True when it trips the breaker.
    pub(crate) fn record(&mut self, now: Instant) -> bool {
        while let Some(oldest) = self.recent.front()
            && now.duration_since(*oldest) > BREAKER_WINDOW
        {
            self.recent.pop_front();
        }

        self.recent.push_back(now);

        self.recent.len() > BREAKER_FAULTS
    }

    pub(crate) fn clear(&mut self) {
        self.recent.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sixth_fault_inside_a_minute_trips_the_breaker() {
        let start = Instant::now();
        let mut window = FaultWindow::default();
        for second in 0..5 {
            assert!(!window.record(start + Duration::from_secs(second)));
        }
        assert!(window.record(start + Duration::from_secs(5)));
    }

    #[test]
    fn faults_older_than_a_minute_no_longer_count() {
        let start = Instant::now();
        let mut window = FaultWindow::default();
        for fault in 0..10 {
            assert!(!window.record(start + Duration::from_secs(fault * 13)));
        }
    }
}
