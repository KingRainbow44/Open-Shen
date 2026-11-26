//! Lap times of one world call's phases, for the line that says where a slow join or leave went.

use std::fmt;
use std::time::{Duration, Instant};

pub(crate) struct Laps {
    started: Instant,
    last: Instant,
    laps: Vec<(&'static str, Duration)>,
}

impl Laps {
    pub(crate) fn start() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            last: now,
            laps: Vec::new(),
        }
    }

    /// Closes `phase` at now; it took the time since the previous lap.
    pub(crate) fn lap(&mut self, phase: &'static str) {
        let now = Instant::now();
        self.laps.push((phase, now - self.last));
        self.last = now;
    }

    pub(crate) fn total(&self) -> Duration {
        self.last - self.started
    }
}

/// `restore 1.2ms, login hooks 340ms, ...`
impl fmt::Display for Laps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, (phase, took)) in self.laps.iter().enumerate() {
            if index > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{phase} {took:?}")?;
        }

        Ok(())
    }
}
