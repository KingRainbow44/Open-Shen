use std::time::Duration;

use open_shen_protobuf::DecodeError;

use crate::envelope::EnvelopeError;
use crate::hub::HubError;
use crate::incoming::FailStatus;
use crate::subject::{Subject, SubjectError};

#[derive(Debug, thiserror::Error)]
pub enum BrokerError {
    #[error("no responders on {subject}")]
    NoResponders { subject: Subject },
    #[error("request on {subject} timed out after {timeout:?}")]
    Timeout { subject: Subject, timeout: Duration },
    #[error("{subject} answered {status:?}: {error}")]
    Remote {
        subject: Subject,
        status: FailStatus,
        error: String,
    },
    #[error("decode on {subject}: {source}")]
    Decode {
        subject: Subject,
        #[source]
        source: DecodeError,
    },
    #[error("envelope on {subject}: {source}")]
    Envelope {
        subject: Subject,
        #[source]
        source: EnvelopeError,
    },
    #[error("payload of {size} bytes on {subject} exceeds the {limit} byte limit")]
    PayloadTooLarge {
        subject: Subject,
        size: usize,
        limit: usize,
    },
    #[error("subject: {0}")]
    Subject(#[from] SubjectError),
    #[error("broker is closed")]
    Closed,
    #[error("in-process broker requested without a bus")]
    InProcessNeedsBus,
    #[error("connect: {0}")]
    Connect(String),
    #[error("backend: {0}")]
    Backend(#[from] BackendError),
}

#[derive(Debug, thiserror::Error)]
pub enum BackendError {
    #[error("no responders")]
    NoResponders,
    #[error("timed out")]
    Timeout,
    #[error("payload of {size} bytes exceeds {limit}")]
    PayloadTooLarge { size: usize, limit: usize },
    #[error("connection closed")]
    Closed,
    #[error("hub: {0}")]
    Hub(#[from] HubError),
    #[cfg(feature = "nats")]
    #[error("nats publish: {0}")]
    NatsPublish(#[from] async_nats::PublishError),
    #[cfg(feature = "nats")]
    #[error("nats subscribe: {0}")]
    NatsSubscribe(#[from] async_nats::SubscribeError),
    #[cfg(feature = "nats")]
    #[error("nats request: {0}")]
    NatsRequest(async_nats::RequestError),
    #[cfg(feature = "nats")]
    #[error("nats connect: {0}")]
    NatsConnect(#[from] async_nats::ConnectError),
}

impl BackendError {
    /// `timeout` only shows up in `BrokerError::Timeout`.
    pub(crate) fn on(self, subject: &Subject, timeout: Duration) -> BrokerError {
        let subject = subject.clone();
        match self {
            Self::NoResponders => BrokerError::NoResponders { subject },
            Self::Timeout => BrokerError::Timeout { subject, timeout },
            Self::PayloadTooLarge { size, limit } => BrokerError::PayloadTooLarge {
                subject,
                size,
                limit,
            },
            other => BrokerError::Backend(other),
        }
    }
}
