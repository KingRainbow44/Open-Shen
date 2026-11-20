use std::time::{Duration, Instant};

/// Official gate's receive count: a window opens on its first frame and is judged at its end.
pub(crate) struct RateWindow {
    window: Duration,
    max_frames: u32,
    start: Option<Instant>,
    frames: u32,
}

/// A window judged by the frame that landed past its end, that frame included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Judged {
    pub frames: u32,
    pub elapsed: Duration,
    pub flood: bool,
}

impl RateWindow {
    pub fn new(window: Duration, max_frames: u32) -> Self {
        Self {
            window,
            max_frames,
            start: None,
            frames: 0,
        }
    }

    /// Counts one frame; `Some` when it closes a window, a flood over `max_frames` pro-rated.
    pub fn hit(&mut self, now: Instant) -> Option<Judged> {
        self.frames = self.frames.saturating_add(1);
        let Some(start) = self.start else {
            self.start = Some(now);
            return None;
        };

        let elapsed = now.saturating_duration_since(start);
        let window_ms = self.window.as_millis();
        if elapsed.as_millis() <= window_ms {
            return None;
        }

        let frames = std::mem::take(&mut self.frames);
        let allowed = elapsed.as_millis() * u128::from(self.max_frames) / window_ms;
        let flood = u128::from(frames) > allowed;
        // Official keeps the old start after a flood, so the next frame closes a window at once.
        if !flood {
            self.start = Some(now);
        }

        Some(Judged {
            frames,
            elapsed,
            flood,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    fn five_seconds_of(max_frames: u32) -> RateWindow {
        RateWindow::new(Duration::from_millis(5000), max_frames)
    }

    #[test]
    fn a_burst_inside_the_window_is_not_judged_until_a_frame_lands_past_its_end() {
        let start = Instant::now();
        let mut window = five_seconds_of(10);
        for ms in 0..=5000 {
            assert_eq!(window.hit(at(start, ms)), None);
        }
    }

    #[test]
    fn the_frame_past_the_end_judges_the_window_it_closes() {
        let start = Instant::now();
        let mut window = five_seconds_of(10);
        for ms in 0..10 {
            window.hit(at(start, ms));
        }
        let judged = window.hit(at(start, 5001)).unwrap();
        assert_eq!(judged.frames, 11);
        assert_eq!(judged.elapsed, Duration::from_millis(5001));
        assert!(judged.flood);
    }

    #[test]
    fn the_limit_is_pro_rated_to_how_long_the_window_ran() {
        let start = Instant::now();
        let mut window = five_seconds_of(10);
        for ms in 0..19 {
            window.hit(at(start, ms));
        }
        let judged = window.hit(at(start, 10_000)).unwrap();
        assert_eq!(judged.frames, 20);
        assert!(!judged.flood);
    }

    #[test]
    fn a_window_under_the_limit_restarts_at_the_judging_frame() {
        let start = Instant::now();
        let mut window = five_seconds_of(10);
        window.hit(at(start, 0));
        assert!(!window.hit(at(start, 5001)).unwrap().flood);
        for ms in 5002..5020 {
            assert_eq!(window.hit(at(start, ms)), None);
        }
        let judged = window.hit(at(start, 10_002)).unwrap();
        assert_eq!(judged.frames, 19);
        assert!(judged.flood);
    }

    #[test]
    fn after_a_flood_the_next_frame_judges_a_fresh_window_from_the_old_start() {
        let start = Instant::now();
        let mut window = five_seconds_of(10);
        for ms in 0..20 {
            window.hit(at(start, ms));
        }
        assert!(window.hit(at(start, 5001)).unwrap().flood);
        let judged = window.hit(at(start, 5002)).unwrap();
        assert_eq!(judged.frames, 1);
        assert_eq!(judged.elapsed, Duration::from_millis(5002));
        assert!(!judged.flood);
        assert_eq!(window.hit(at(start, 5003)), None);
    }

    #[test]
    fn the_openstate_burst_stays_under_the_official_defaults() {
        let start = Instant::now();
        let mut window = five_seconds_of(500);
        let mut flooded = false;
        for ms in 0..5100 {
            let combat = ms % 70 == 0;
            let burst = (1000..1290).contains(&ms);
            if combat || burst {
                flooded |= window.hit(at(start, ms)).is_some_and(|judged| judged.flood);
            }
        }
        assert!(!flooded);
    }
}
