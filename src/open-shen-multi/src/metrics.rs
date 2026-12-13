//! Multi's metrics on the bootstrap's `/metrics`, labelled only by service and partition.

use std::time::Instant;

use metrics::{counter, gauge, histogram};
use open_shen_transport::multi::Partition;

use crate::service::MultiService;

const REQUESTS: &str = "open_shen_multi_requests_total";
const REQUEST_FAILURES: &str = "open_shen_multi_request_failures_total";
const INFLIGHT: &str = "open_shen_multi_inflight_requests";
const REQUEST_SECONDS: &str = "open_shen_multi_request_seconds";
const CACHED_SLOTS: &str = "open_shen_multi_cached_slots";
const SLOT_LOADS: &str = "open_shen_multi_slot_loads_total";
const SLOT_EVICTIONS: &str = "open_shen_multi_slot_evictions_total";
const STALE_SAVES: &str = "open_shen_multi_stale_saves_total";
const CLAIMS_SETTLED: &str = "open_shen_multi_mail_retry_settled_total";
const CLAIMS_WAITING: &str = "open_shen_multi_mail_retry_waiting_uids";
const OFFLINE_APPENDS: &str = "open_shen_multi_offline_appends_total";
const OFFLINE_APPEND_RETRIES: &str = "open_shen_multi_offline_append_retries_total";
const PUSHES_DELIVERED: &str = "open_shen_multi_pushes_delivered_total";
const PUSHES_DROPPED: &str = "open_shen_multi_pushes_dropped_total";
const CALENDAR_REVISION: &str = "open_shen_multi_calendar_revision";

pub(crate) type Tag = (MultiService, Partition);

pub(crate) fn request((service, partition): Tag) {
    counter!(REQUESTS, "service" => service.label(), "partition" => partition.0.to_string())
        .increment(1);
}

/// A request answered with a failed status, a busy refusal included.
pub(crate) fn request_failed((service, partition): Tag) {
    counter!(
        REQUEST_FAILURES,
        "service" => service.label(),
        "partition" => partition.0.to_string()
    )
    .increment(1);
}

/// Counts one request in flight until dropped, then records how long it was handled.
pub(crate) struct InFlight(Tag, Instant);

impl InFlight {
    pub(crate) fn start(tag: Tag) -> Self {
        inflight(tag).increment(1.0);
        Self(tag, Instant::now())
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        inflight(self.0).decrement(1.0);
        histogram!(REQUEST_SECONDS, "service" => self.0.0.label())
            .record(self.1.elapsed().as_secs_f64());
    }
}

fn inflight((service, partition): Tag) -> metrics::Gauge {
    gauge!(INFLIGHT, "service" => service.label(), "partition" => partition.0.to_string())
}

/// Added to, never set: one service may keep several slot caches.
pub(crate) fn slots_cached(service: MultiService, change: f64) {
    gauge!(CACHED_SLOTS, "service" => service.label()).increment(change);
}

pub(crate) fn slot_loaded(service: MultiService) {
    counter!(SLOT_LOADS, "service" => service.label()).increment(1);
}

pub(crate) fn slots_evicted(service: MultiService, count: usize) {
    counter!(SLOT_EVICTIONS, "service" => service.label()).increment(count as u64);
}

pub(crate) fn stale_save(service: MultiService) {
    counter!(STALE_SAVES, "service" => service.label()).increment(1);
}

pub(crate) fn claim_settled() {
    counter!(CLAIMS_SETTLED).increment(1);
}

pub(crate) fn claims_waiting(uids: usize) {
    gauge!(CLAIMS_WAITING).set(uids as f64);
}

/// One append sent to dbgate, `resends` of them after a timeout.
pub(crate) fn offline_append((service, partition): Tag, resends: u32) {
    let (service, partition) = (service.label(), partition.0.to_string());
    counter!(OFFLINE_APPENDS, "service" => service, "partition" => partition.clone()).increment(1);
    counter!(OFFLINE_APPEND_RETRIES, "service" => service, "partition" => partition)
        .increment(u64::from(resends));
}

pub(crate) fn push_delivered(service: MultiService) {
    counter!(PUSHES_DELIVERED, "service" => service.label()).increment(1);
}

/// Node refused the locate, or the locate or publish errored.
///
/// An offline player is not a drop.
pub(crate) fn push_dropped(service: MultiService) {
    counter!(PUSHES_DROPPED, "service" => service.label()).increment(1);
}

pub(crate) fn calendar_revision(revision: u64) {
    gauge!(CALENDAR_REVISION).set(revision as f64);
}
