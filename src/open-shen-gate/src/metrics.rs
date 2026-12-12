//! The gate's metric names and the peaks it tracks for tuning its limits.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use metrics::{counter, gauge};
use open_shen_kcp::Rejection;
use open_shen_proto::MessageKind;
use tracing::debug;

pub(crate) const SESSIONS: &str = "open_shen_gate_sessions";
pub(crate) const FRAMES: &str = "open_shen_gate_frames_total";
pub(crate) const FRAMES_DROPPED: &str = "open_shen_gate_frames_dropped_total";
pub(crate) const RAW_INVOKE_DROPPED: &str = "open_shen_gate_raw_invoke_dropped_total";
pub(crate) const KCP_REJECTIONS: &str = "open_shen_gate_kcp_rejections_total";
pub(crate) const KCP_RETRANSMITS: &str = "open_shen_gate_kcp_retransmits_total";
pub(crate) const UDP_BUSY: &str = "open_shen_gate_udp_busy_ratio";
pub(crate) const ROUTER_QUEUE: &str = "open_shen_gate_router_queue_depth";
pub(crate) const SESSION_CLOSES: &str = "open_shen_gate_session_closes_total";
pub(crate) const FOREIGN_DROPPED: &str = "open_shen_gate_foreign_datagrams_dropped_total";
pub(crate) const PEAK_FRAMES: &str = "open_shen_gate_peak_frames_per_window";
pub(crate) const LARGEST_BODY: &str = "open_shen_gate_largest_body_bytes";

pub(crate) const TOKEN_REQUESTS: &str = "open_shen_gate_token_requests_total";
pub(crate) const LOGINS: &str = "open_shen_gate_logins_total";
pub(crate) const TRANSFERS: &str = "open_shen_gate_transfers_total";
pub(crate) const RAW_INVOKE_ENTRIES: &str = "open_shen_gate_raw_invoke_entries_total";
pub(crate) const ENCODE_DROPS: &str = "open_shen_gate_encode_drops_total";
pub(crate) const TUNNEL_LOST: &str = "open_shen_gate_tunnel_lost_total";

/// The `version` label of a session not yet detected.
pub(crate) const UNDETECTED: &str = "none";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    Inbound,
    Outbound,
}

impl Direction {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Inbound => "C>S",
            Self::Outbound => "S>C",
        }
    }
}

/// Why a client frame, a union entry or an outbound packet went nowhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DropReason {
    TooLarge,
    Frame,
    Head,
    Compressed,
    Chunked,
    UnknownCmd,
    Decode,
    NotInVersion,
    Union,
    CmdFrequency,
}

impl DropReason {
    pub const fn label(self) -> &'static str {
        match self {
            Self::TooLarge => "too_large",
            Self::Frame => "frame",
            Self::Head => "head",
            Self::Compressed => "compressed",
            Self::Chunked => "chunked",
            Self::UnknownCmd => "unknown_cmd",
            Self::Decode => "decode",
            Self::NotInVersion => "not_in_version",
            Self::Union => "union",
            Self::CmdFrequency => "cmd_frequency",
        }
    }
}

pub(crate) fn count_frame(direction: Direction, version: &'static str) {
    counter!(FRAMES, "dir" => direction.label(), "version" => version).increment(1);
}

pub(crate) fn count_drop(reason: DropReason) {
    counter!(FRAMES_DROPPED, "reason" => reason.label()).increment(1);
}

pub(crate) fn session_opened() {
    gauge!(SESSIONS, "version" => UNDETECTED).increment(1);
}

/// `version` is `None` for a session that never got past detection.
pub(crate) fn session_closed(version: Option<&'static str>) {
    gauge!(SESSIONS, "version" => version.unwrap_or(UNDETECTED)).decrement(1);
}

pub(crate) fn move_session(from: &'static str, to: &'static str) {
    gauge!(SESSIONS, "version" => from).decrement(1);
    gauge!(SESSIONS, "version" => to).increment(1);
}

pub(crate) fn rejection_label(rejection: Rejection) -> &'static str {
    match rejection {
        Rejection::TooShort => "too_short",
        Rejection::UnknownHandshake => "unknown_handshake",
        Rejection::UnknownConv => "unknown_conv",
        Rejection::PeerMismatch => "peer_mismatch",
        Rejection::TokenMismatch => "token_mismatch",
        Rejection::FormUndecided => "form_undecided",
        Rejection::BadLength => "bad_length",
        Rejection::CheckCode => "check_code",
        Rejection::UnsupportedCmd => "unsupported_cmd",
        Rejection::OutsideWindow => "outside_window",
        Rejection::PushTooLong => "push_too_long",
    }
}

/// Gate-wide highs, logged at `debug!` when they rise, to tune the rate limit and frame caps by.
#[derive(Default)]
pub(crate) struct Peaks {
    frames_per_window: AtomicUsize,
    bodies: Mutex<HashMap<MessageKind, usize>>,
    largest_body: AtomicUsize,
}

impl Peaks {
    pub fn record_frames(&self, count: usize) {
        if self.frames_per_window.fetch_max(count, Ordering::Relaxed) < count {
            gauge!(PEAK_FRAMES).set(count as f64);
            debug!("peak packet rate now {count} frames in one window");
        }
    }

    pub fn record_body(&self, kind: MessageKind, len: usize) {
        let mut bodies = self.bodies.lock().expect("peaks lock is never poisoned");
        let largest = bodies.entry(kind).or_default();
        if len <= *largest {
            return;
        }

        *largest = len;

        drop(bodies);
        debug!("largest {kind:?} body now {len} bytes");
        if self.largest_body.fetch_max(len, Ordering::Relaxed) < len {
            gauge!(LARGEST_BODY).set(len as f64);
        }
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use std::sync::Arc;
    use std::sync::atomic::AtomicU64;

    use metrics::{
        Counter, Gauge, Histogram, Key, KeyName, Label, Metadata, Recorder, SharedString, Unit,
    };

    use super::*;

    /// Each counter by name and labels, for `metrics::with_local_recorder`.
    #[derive(Default)]
    pub struct Counters(Mutex<HashMap<Key, Arc<AtomicU64>>>);

    impl Counters {
        /// `labels` in the order the `counter!` call names them.
        pub fn get(&self, name: &'static str, labels: &[(&'static str, &'static str)]) -> u64 {
            let labels: Vec<Label> = labels.iter().map(Label::from).collect();
            let key = Key::from_parts(name, labels);
            let counters = self.0.lock().unwrap();
            counters
                .get(&key)
                .map_or(0, |count| count.load(Ordering::Relaxed))
        }
    }

    impl Recorder for Counters {
        fn describe_counter(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}

        fn describe_gauge(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}

        fn describe_histogram(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}

        fn register_counter(&self, key: &Key, _: &Metadata<'_>) -> Counter {
            let mut counters = self.0.lock().unwrap();
            Counter::from_arc(counters.entry(key.clone()).or_default().clone())
        }

        fn register_gauge(&self, _: &Key, _: &Metadata<'_>) -> Gauge {
            Gauge::noop()
        }

        fn register_histogram(&self, _: &Key, _: &Metadata<'_>) -> Histogram {
            Histogram::noop()
        }
    }
}
