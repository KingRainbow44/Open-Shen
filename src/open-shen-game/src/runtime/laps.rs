//! Lap times of one world call's phases, for the line that says where a slow join or leave went.

use std::fmt;
use std::time::{Duration, Instant};

pub(crate) struct Laps {
    started: Instant,
    last: Instant,
    laps: Vec<(&'static str, Duration)>,
    faults: Option<u64>,
}

impl Laps {
    pub(crate) fn start() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            last: now,
            laps: Vec::new(),
            faults: major_faults(),
        }
    }

    /// Closes `phase` at now, which took the time since the previous lap.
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

        f.write_str(&faults_since(self.faults))
    }
}

/// This thread's major page faults so far, each a page read back from swap, or `None` off Linux.
#[cfg(target_os = "linux")]
pub(crate) fn major_faults() -> Option<u64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: `usage` is a valid out pointer for one `rusage`.
    let status = unsafe { libc::getrusage(libc::RUSAGE_THREAD, usage.as_mut_ptr()) };
    if status != 0 {
        return None;
    }

    // SAFETY: a zero status means `getrusage` filled `usage`.
    let usage = unsafe { usage.assume_init() };

    u64::try_from(usage.ru_majflt).ok()
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn major_faults() -> Option<u64> {
    None
}

/// `, 3120 major faults` since `before`, or nothing where they are not counted.
pub(crate) fn faults_since(before: Option<u64>) -> String {
    match (before, major_faults()) {
        (Some(before), Some(now)) => format!(", {} major faults", now.saturating_sub(before)),
        _ => String::new(),
    }
}
