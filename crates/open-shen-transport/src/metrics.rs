use std::time::Duration;

use metrics::{counter, gauge, histogram};

use crate::address::subject::Subject;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BackendKind {
    #[cfg(feature = "nats")]
    Nats,
    Hub,
    InProcess,
}

impl BackendKind {
    const fn label(self) -> &'static str {
        match self {
            #[cfg(feature = "nats")]
            Self::Nats => "nats",
            Self::Hub => "hub",
            Self::InProcess => "in_process",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FailureReason {
    NoResponders,
    Timeout,
    Remote,
    Decode,
    TooLarge,
}

impl FailureReason {
    const fn label(self) -> &'static str {
        match self {
            Self::NoResponders => "no_responders",
            Self::Timeout => "timeout",
            Self::Remote => "remote",
            Self::Decode => "decode",
            Self::TooLarge => "too_large",
        }
    }
}

/// The subject's service and operation, never the server id, so the label set stays bounded.
fn labels(subject: &Subject) -> (&'static str, String) {
    let parts = subject.parts();
    (parts.kind.label(), parts.operation.to_owned())
}

pub(crate) fn sent(subject: &Subject) {
    let (service, operation) = labels(subject);
    counter!("broker_sent_total", "service" => service, "operation" => operation).increment(1);
}

pub(crate) fn received(subject: &Subject) {
    let (service, operation) = labels(subject);
    counter!("broker_received_total", "service" => service, "operation" => operation).increment(1);
}

pub(crate) fn undecodable(subject: &Subject) {
    let (service, operation) = labels(subject);
    counter!("broker_undecodable_total", "service" => service, "operation" => operation)
        .increment(1);
}

pub(crate) fn request_failed(subject: &Subject, reason: FailureReason) {
    let (service, operation) = labels(subject);
    counter!(
        "broker_request_failures_total",
        "service" => service,
        "operation" => operation,
        "reason" => reason.label()
    )
    .increment(1);
}

pub(crate) fn request_succeeded(subject: &Subject, elapsed: Duration) {
    let (service, operation) = labels(subject);
    histogram!("broker_request_seconds", "service" => service, "operation" => operation)
        .record(elapsed.as_secs_f64());
}

pub(crate) fn dropped(backend: BackendKind, count: u64) {
    if count > 0 {
        counter!("broker_dropped_total", "backend" => backend.label()).increment(count);
    }
}

pub(crate) fn reconnected(backend: BackendKind) {
    counter!("broker_reconnects_total", "backend" => backend.label()).increment(1);
}

pub(crate) fn hub_connections(delta: f64) {
    gauge!("hub_connections").increment(delta);
}

pub(crate) fn hub_auth_failed() {
    counter!("hub_auth_failures_total").increment(1);
}
