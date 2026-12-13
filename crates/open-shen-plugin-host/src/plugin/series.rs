use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use metrics::{counter, gauge, histogram};

use crate::instance::FaultKind;
use crate::plugin::manifest::PluginId;

/// Counted by each role that queues events for a service instance, by plugin.
pub const DEFERRED_DROPPED: &str = "open_shen_plugin_deferred_dropped_total";
const MAX_SERIES: usize = 32;
/// Names never hold it, so no plugin series reads as another plugin's or as the host's.
const SEPARATOR: &str = "__";
/// The plugin's part of the name only.
const MAX_NAME_BYTES: usize = 64;

/// A plugin's own series, `open_shen_plugin_<id>__<name>`, and the host's series about it.
#[derive(Debug)]
pub(crate) struct PluginSeries {
    id: String,
    names: Mutex<HashSet<String>>,
    replies_dropped: AtomicU64,
}

impl PluginSeries {
    pub(crate) fn new(id: &PluginId) -> Self {
        Self {
            id: id.to_string(),
            names: Mutex::new(HashSet::new()),
            replies_dropped: AtomicU64::new(0),
        }
    }

    pub(crate) fn counter_add(&self, name: &str, value: u64) {
        if let Some(name) = self.admit(name) {
            counter!(name).increment(value);
        }
    }

    pub(crate) fn gauge_set(&self, name: &str, value: f64) {
        if let Some(name) = self.admit(name) {
            gauge!(name).set(value);
        }
    }

    pub(crate) fn histogram_record(&self, name: &str, value: f64) {
        if let Some(name) = self.admit(name) {
            histogram!(name).record(value);
        }
    }

    pub(crate) fn call(&self, elapsed: Duration) {
        counter!("open_shen_plugin_calls_total", "plugin" => self.id.clone()).increment(1);
        histogram!("open_shen_plugin_call_seconds", "plugin" => self.id.clone())
            .record(elapsed.as_secs_f64());
    }

    pub(crate) fn fault(&self, kind: FaultKind) {
        let plugin = self.id.clone();
        counter!("open_shen_plugin_faults_total", "plugin" => plugin, "kind" => kind.label())
            .increment(1);
    }

    /// A message, request or key-value call the host queued for the broker.
    pub(crate) fn message_sent(&self) {
        let plugin = self.id.clone();
        counter!("open_shen_plugin_messages_sent_total", "plugin" => plugin).increment(1);
    }

    /// A message the plugin sent past its rate or the host's queue.
    pub(crate) fn message_dropped(&self) {
        let plugin = self.id.clone();
        counter!("open_shen_plugin_messages_dropped_total", "plugin" => plugin).increment(1);
    }

    /// A ticket's reply its instance could not take; returns how many so far.
    pub(crate) fn reply_dropped(&self) -> u64 {
        let plugin = self.id.clone();
        counter!("open_shen_plugin_replies_dropped_total", "plugin" => plugin).increment(1);

        self.replies_dropped.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Linear memory granted to the plugin's live instances, summed.
    pub(crate) fn memory(&self, change: MemoryChange) {
        let series = gauge!("open_shen_plugin_memory_bytes", "plugin" => self.id.clone());
        match change {
            MemoryChange::Grew(bytes) => series.increment(bytes as f64),
            MemoryChange::Freed(bytes) => series.decrement(bytes as f64),
        }
    }

    /// The full name, or None when it is malformed or past the plugin's series cap.
    fn admit(&self, name: &str) -> Option<String> {
        if !is_series_name(name) {
            return None;
        }

        let mut names = self.names.lock().unwrap_or_else(PoisonError::into_inner);
        if !names.contains(name) {
            if names.len() >= MAX_SERIES {
                let plugin = self.id.clone();
                counter!("open_shen_plugin_series_dropped_total", "plugin" => plugin).increment(1);
                return None;
            }
            names.insert(name.to_owned());
        }

        Some(format!("open_shen_plugin_{}{SEPARATOR}{name}", self.id))
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum MemoryChange {
    Grew(usize),
    Freed(usize),
}

fn is_series_name(name: &str) -> bool {
    let mut chars = name.chars();
    name.len() <= MAX_NAME_BYTES
        && chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !name.contains(SEPARATOR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_gets_at_most_32_series_and_reuses_its_own() {
        let series = PluginSeries::new(&PluginId::parse("counter").unwrap());
        for index in 0..MAX_SERIES {
            assert_eq!(
                series.admit(&format!("s{index}")),
                Some(format!("open_shen_plugin_counter__s{index}"))
            );
        }
        assert_eq!(series.admit("one_more"), None);
        assert!(series.admit("s0").is_some());
    }

    #[test]
    fn a_plugin_series_never_takes_a_host_name() {
        let series = PluginSeries::new(&PluginId::parse("calls").unwrap());
        assert_eq!(
            series.admit("total").as_deref(),
            Some("open_shen_plugin_calls__total")
        );
    }

    #[test]
    fn a_malformed_series_name_is_ignored() {
        let series = PluginSeries::new(&PluginId::parse("counter").unwrap());
        for bad in [
            "",
            "Kills",
            "kills-total",
            "9",
            "a__b",
            &"k".repeat(MAX_NAME_BYTES + 1),
        ] {
            assert_eq!(series.admit(bad), None, "{bad}");
        }
    }
}
