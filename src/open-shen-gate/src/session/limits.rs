use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Hits in the last `window`, sliding: an idle window forgets, a busy one never resets at once.
pub(crate) struct RateWindow {
    window: Duration,
    hits: VecDeque<Instant>,
}

impl RateWindow {
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            hits: VecDeque::new(),
        }
    }

    /// Records one hit and returns how many fall inside the window ending at `now`.
    pub fn hit(&mut self, now: Instant) -> usize {
        while let Some(&oldest) = self.hits.front()
            && now.saturating_duration_since(oldest) >= self.window
        {
            self.hits.pop_front();
        }
        self.hits.push_back(now);
        self.hits.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn rate_window_slides() {
        let start = Instant::now();
        let mut window = RateWindow::new(Duration::from_millis(1000));
        assert_eq!(window.hit(at(start, 0)), 1);
        assert_eq!(window.hit(at(start, 600)), 2);
        assert_eq!(window.hit(at(start, 999)), 3);
        assert_eq!(window.hit(at(start, 1100)), 3);
        assert_eq!(window.hit(at(start, 1700)), 3);
    }

    #[test]
    fn rate_window_resets_after_idle() {
        let start = Instant::now();
        let mut window = RateWindow::new(Duration::from_millis(1000));
        for ms in 0..50 {
            window.hit(at(start, ms));
        }
        assert_eq!(window.hit(at(start, 5000)), 1);
    }
}
