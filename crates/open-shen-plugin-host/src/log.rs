use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use tracing::{Span, debug, error, info, info_span, trace, warn};

use crate::manifest::PluginId;
use crate::wit::host::LogLevel;

/// Lines a plugin may log per window before the rest are dropped and counted.
const LINES_PER_WINDOW: u32 = 100;
const WINDOW: Duration = Duration::from_secs(1);

/// A plugin's log lines, as target `plugin` inside a `plugin` span naming its id.
#[derive(Debug)]
pub(crate) struct PluginLog {
    span: Span,
    window: Mutex<Window>,
}

#[derive(Debug)]
struct Window {
    started: Instant,
    lines: u32,
    dropped: u64,
}

impl PluginLog {
    pub(crate) fn new(id: &PluginId) -> Self {
        let window = Window { started: Instant::now(), lines: 0, dropped: 0 };
        Self {
            span: info_span!("plugin", id = %id),
            window: Mutex::new(window),
        }
    }

    pub(crate) fn line(&self, level: LogLevel, message: &str) {
        if !self.admit(Instant::now()) {
            return;
        }

        let _entered = self.span.enter();
        match level {
            LogLevel::Trace => trace!(target: "plugin", "{message}"),
            LogLevel::Debug => debug!(target: "plugin", "{message}"),
            LogLevel::Info => info!(target: "plugin", "{message}"),
            LogLevel::Warn => warn!(target: "plugin", "{message}"),
            LogLevel::Error => error!(target: "plugin", "{message}"),
        }
    }

    /// For the host's own lines about the plugin, which skip the throttle.
    pub(crate) fn span(&self) -> &Span {
        &self.span
    }

    fn admit(&self, now: Instant) -> bool {
        let mut window = self.window.lock().unwrap_or_else(PoisonError::into_inner);
        if now.duration_since(window.started) >= WINDOW {
            window.started = now;
            window.lines = 0;
        }
        if window.lines < LINES_PER_WINDOW {
            window.lines += 1;
            return true;
        }

        window.dropped += 1;
        let dropped = window.dropped;
        if dropped == 1 || dropped.is_power_of_two() {
            let _entered = self.span.enter();
            warn!("plugin log throttled, {dropped} lines dropped so far");
        }

        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_past_the_window_cap_are_dropped_until_the_window_turns() {
        let log = PluginLog::new(&PluginId::parse("chatty").unwrap());
        let start = Instant::now();
        let admitted = (0..LINES_PER_WINDOW + 5)
            .filter(|_| log.admit(start))
            .count();
        assert_eq!(admitted, LINES_PER_WINDOW as usize);
        assert!(log.admit(start + WINDOW));
    }
}
