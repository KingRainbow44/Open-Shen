use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use bytes::Bytes;
use open_shen_protobuf::{DecodeError, Message};
use tracing::{debug, warn};

use crate::address::identity::Identity;
use crate::address::identity::Scope;
use crate::address::subject::{ReplyTo, Subject};
use crate::broker::{Backend, RawSubscription, own_header};
use crate::error::BrokerError;
use crate::metrics;
use crate::wire::envelope::{
    Context, EnvelopeError, Header, ReplyStatus, Sender, decode_header, encode_payload,
};
use crate::wire::operator::OperatorClaim;

pub struct Subscription<M> {
    raw: RawSubscription,
    subject: Subject,
    _m: PhantomData<fn() -> M>,
}

pub struct Incoming<M> {
    pub message: M,
    pub sender: Sender,
    pub context: Context,
}

pub struct Service<Q, R> {
    raw: RawSubscription,
    backend: Backend,
    identity: Arc<Identity>,
    subject: Subject,
    _types: PhantomData<fn(Q) -> R>,
}

pub struct Request<Q, R> {
    pub message: Q,
    pub sender: Sender,
    pub context: Context,
    /// Set by NATS, not the sender: the account a request crossed in from, if another.
    pub nats_account: Option<String>,
    /// The operator's signature over this request, still unverified.
    pub operator: Option<OperatorClaim>,
    responder: Responder<R>,
}

/// Replies at most once.
///
/// Dropping it unanswered logs a warn and the caller times out.
pub struct Responder<R> {
    backend: Backend,
    to: Option<ReplyTo>,
    header: Header,
    subject: Subject,
    _r: PhantomData<fn(R)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailStatus {
    BadRequest,
    Internal,
    Unavailable,
    Unknown(i32), // a reply status this build does not know
}

impl FailStatus {
    pub(crate) fn from_reply(status: ReplyStatus) -> Self {
        match status {
            ReplyStatus::BAD_REQUEST => Self::BadRequest,
            ReplyStatus::UNAVAILABLE => Self::Unavailable,
            ReplyStatus::INTERNAL => Self::Internal,
            ReplyStatus(other) => Self::Unknown(other),
        }
    }

    const fn reply_status(self) -> ReplyStatus {
        match self {
            Self::BadRequest => ReplyStatus::BAD_REQUEST,
            Self::Internal => ReplyStatus::INTERNAL,
            Self::Unavailable => ReplyStatus::UNAVAILABLE,
            // `fail` must never send OK, which the caller would read as a default body.
            Self::Unknown(0) => ReplyStatus::INTERNAL,
            Self::Unknown(status) => ReplyStatus(status),
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum BodyError {
    #[error("envelope: {0}")]
    Envelope(#[from] EnvelopeError),
    #[error("body: {source}")]
    Body {
        context: Context,
        source: DecodeError,
    },
}

fn decode_message<M: Message>(payload: &Bytes) -> Result<(Header, M), BodyError> {
    let (header, message, _) = decode_with_body(payload)?;
    Ok((header, message))
}

fn decode_with_body<M: Message>(payload: &Bytes) -> Result<(Header, M, Bytes), BodyError> {
    let (header, body) = decode_header(payload)?;
    match M::decode(&body) {
        Ok(message) => Ok((header, message, body)),
        Err(source) => Err(BodyError::Body { context: header.context, source }),
    }
}

/// The claim a signed request carries, over the subject it was served on.
fn operator_claim(subject: &Subject, header: &Header, body: &[u8]) -> Option<OperatorClaim> {
    let proof = header.operator.as_ref()?;
    let region = match &header.sender.scope {
        Scope::Global => "",
        Scope::Region(region) => region.as_str(),
    };

    OperatorClaim::new(subject.as_str(), region, proof, body)
}

fn warn_undecodable(subject: &Subject, error: &BodyError) {
    static FAILURES: AtomicU32 = AtomicU32::new(0);
    let count = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!("undecodable message on {subject} ({count} so far): {error}");
    }
}

impl<M: Message> Subscription<M> {
    pub(crate) fn new(raw: RawSubscription, subject: Subject) -> Self {
        Self { raw, subject, _m: PhantomData }
    }

    /// Skips bodies that fail to decode, with a power-of-two throttled warn naming the subject.
    pub async fn next(&mut self) -> Option<Incoming<M>> {
        loop {
            let raw = self.raw.next().await?;
            match decode_message::<M>(&raw.payload) {
                Ok((header, message)) => {
                    metrics::received(&self.subject);
                    let (sender, context) = (header.sender, header.context);
                    return Some(Incoming { message, sender, context });
                }
                Err(error) => {
                    metrics::undecodable(&self.subject);
                    warn_undecodable(&self.subject, &error);
                }
            }
        }
    }
}

impl<Q: Message, R: Message> Service<Q, R> {
    pub(crate) fn new(
        raw: RawSubscription,
        backend: Backend,
        identity: Arc<Identity>,
        subject: Subject,
    ) -> Self {
        Self {
            raw,
            backend,
            identity,
            subject,
            _types: PhantomData,
        }
    }

    /// Answers undecodable requests with BAD_REQUEST itself and keeps waiting.
    pub async fn next(&mut self) -> Option<Request<Q, R>> {
        loop {
            let raw = self.raw.next().await?;
            match decode_with_body::<Q>(&raw.payload) {
                Ok((header, message, body)) => {
                    metrics::received(&self.subject);
                    let operator = operator_claim(&self.subject, &header, &body);
                    let responder = self.responder(raw.reply, &header.context);
                    let (sender, context) = (header.sender, header.context);
                    let nats_account = raw.nats_account;
                    return Some(Request {
                        message,
                        sender,
                        context,
                        nats_account,
                        operator,
                        responder,
                    });
                }
                Err(error) => {
                    metrics::undecodable(&self.subject);
                    warn_undecodable(&self.subject, &error);
                    let context = match &error {
                        BodyError::Envelope(_) => Context::default(),
                        BodyError::Body { context, .. } => context.clone(),
                    };

                    let responder = self.responder(raw.reply, &context);
                    let answered = responder
                        .fail(FailStatus::BadRequest, &error.to_string())
                        .await;
                    if let Err(error) = answered {
                        debug!("bad request reply on {} failed: {error}", self.subject);
                    }
                }
            }
        }
    }

    fn responder(&self, to: Option<ReplyTo>, context: &Context) -> Responder<R> {
        Responder {
            backend: self.backend.clone(),
            to,
            header: own_header(&self.identity, context),
            subject: self.subject.clone(),
            _r: PhantomData,
        }
    }
}

impl<Q, R: Message> Request<Q, R> {
    pub fn into_parts(self) -> (Q, Sender, Context, Responder<R>) {
        (self.message, self.sender, self.context, self.responder)
    }

    pub async fn reply(self, response: &R) -> Result<(), BrokerError> {
        self.responder.reply(response).await
    }

    pub async fn fail(self, status: FailStatus, error: &str) -> Result<(), BrokerError> {
        self.responder.fail(status, error).await
    }
}

impl<R: Message> Responder<R> {
    /// False for a message published, not requested, onto a served subject.
    pub fn wants_reply(&self) -> bool {
        self.to.is_some()
    }

    /// Leaves a request on a fanned-out subject for another subscriber to answer.
    pub fn pass(mut self) {
        self.to = None;
    }

    pub async fn reply(mut self, response: &R) -> Result<(), BrokerError> {
        let Some(to) = self.to.take() else {
            debug!(
                "request on {} carried no reply inbox; reply dropped",
                self.subject
            );
            return Ok(());
        };

        let payload = encode_payload(&self.header, response);
        self.backend.check_size(&self.subject, &payload)?;
        let sent = self.backend.reply(&to, payload).await;

        sent.map_err(|error| error.on(&self.subject, Duration::ZERO))
    }

    pub async fn fail(mut self, status: FailStatus, error: &str) -> Result<(), BrokerError> {
        self.header.status = status.reply_status();
        self.header.error = error.to_owned();

        self.reply(&R::default()).await
    }
}

impl<R> Drop for Responder<R> {
    fn drop(&mut self) {
        if self.to.is_some() {
            warn!(
                "request on {} dropped unanswered; the caller will time out",
                self.subject
            );
        }
    }
}
