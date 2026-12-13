use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use tracing::{Span, debug, error, info, info_span, trace, warn};

use crate::plugin::manifest::PluginId;
use crate::wit::host::LogLevel;

/// Lines a plugin may log per window before the rest are dropped and counted.
const LINES_PER_WINDOW: u32 = 100;
const WINDOW: Duration = Duration::from_secs(1);
const MAX_LINE_BYTES: usize = 1024;
const TRUNCATED: &str = " (cut)";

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

        let message = printable(message);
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

/// At most 1 KiB of `message`, each control character escaped, so a plugin forges no line.
pub fn printable(message: &str) -> String {
    let mut printed = String::with_capacity(message.len().min(MAX_LINE_BYTES));
    for letter in message.chars() {
        if printed.len() >= MAX_LINE_BYTES {
            printed.push_str(TRUNCATED);
            break;
        }

        if letter.is_control() {
            printed.extend(letter.escape_default());
        } else {
            printed.push(letter);
        }
    }

    printed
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

    #[test]
    fn a_line_keeps_no_control_characters() {
        let printed = printable("one\ntwo\r\u{1b}[31mred\u{0}");

        assert_eq!(printed, "one\\ntwo\\r\\u{1b}[31mred\\u{0}");
    }

    #[test]
    fn a_long_line_is_cut_to_one_kib() {
        let printed = printable(&"é".repeat(MAX_LINE_BYTES));

        assert!(
            printed.len() <= MAX_LINE_BYTES + TRUNCATED.len(),
            "{}",
            printed.len()
        );
        assert!(printed.ends_with(TRUNCATED));
        assert_eq!(printable("short"), "short");
    }
}
