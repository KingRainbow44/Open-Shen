use std::future::Future;
use std::time::Duration;

use async_nats::header::{self, HeaderMap, HeaderValue};
use async_nats::jetstream::consumer::push::OrderedConfig;
use async_nats::jetstream::consumer::{DeliverPolicy, ReplayPolicy};
use async_nats::jetstream::context::{AccountErrorKind, PublishErrorKind};
use async_nats::jetstream::kv::{Config, CreateErrorKind, Operation, Store, UpdateErrorKind};
use async_nats::jetstream::{self, Context};
use bytes::Bytes;
use futures_util::StreamExt;
use tracing::warn;

use crate::broker::nats::NatsBackend;
use crate::kv::{BoxError, KvConfigError, KvEntry, KvError, Revision};

const KV_OPERATION: &str = "KV-Operation";
const KV_DELETE: &str = "DEL";
/// Checks another subject's last sequence in place of the one published to; NATS 2.11 and newer.
const EXPECTED_LAST_SEQUENCE_SUBJECT: &str = "Nats-Expected-Last-Subject-Sequence-Subject";

/// A JetStream bucket in the broker's `jetstream_domain`.
#[derive(Clone)]
pub struct NatsKv {
    store: Store,
    context: Context,
    ttl: Option<Duration>,
    op_timeout: Duration,
    /// Where writes go: `$JS.<domain>.API.$KV.<bucket>.`, what a leaf user may publish to.
    put_prefix: String,
}

impl NatsKv {
    /// The domain-prefixed API is what a leaf user's permissions allow, never the bare one.
    pub(crate) async fn open(
        nats: &NatsBackend,
        bucket: &str,
        ttl: Option<Duration>,
    ) -> Result<Self, KvConfigError> {
        let domain = nats.jetstream_domain().ok_or(KvConfigError::NoDomain)?;
        let request_timeout = nats.request_timeout();
        let mut context = jetstream::with_domain(nats.client().clone(), domain);
        context.set_timeout(request_timeout);

        let unreachable =
            || KvConfigError::Unreachable { domain: domain.to_owned(), after: request_timeout };
        let opened = tokio::time::timeout(request_timeout, async {
            check_domain(&context, domain, bucket, unreachable).await?;
            open_store(&context, bucket, ttl, nats.kv_replicas()).await
        });
        let store = opened.await.map_err(|_| unreachable())??;

        let base = store.put_prefix.as_ref().unwrap_or(&store.prefix);
        let put_prefix = if store.use_jetstream_prefix {
            format!("$JS.{domain}.API.{base}")
        } else {
            base.clone()
        };
        // Leases must give up well inside their ttl, whatever JetStream does.
        let op_timeout = ttl.map_or(request_timeout, |ttl| (ttl / 8).min(request_timeout));

        Ok(Self { store, context, ttl, op_timeout, put_prefix })
    }

    pub(crate) fn ttl(&self) -> Option<Duration> {
        self.ttl
    }

    async fn within<T>(&self, op: impl Future<Output = T>) -> Result<T, KvError> {
        let bounded = tokio::time::timeout(self.op_timeout, op).await;

        bounded.map_err(|_| KvError::TimedOut(self.op_timeout))
    }

    pub(crate) async fn get(&self, key: &str) -> Result<Option<KvEntry>, KvError> {
        let entry = self
            .within(self.store.entry(key))
            .await?
            .map_err(nats_error)?;
        let entry = entry.filter(|entry| entry.operation == Operation::Put);

        Ok(entry.map(|entry| KvEntry {
            key: entry.key,
            value: entry.value,
            revision: Revision::from_sequence(entry.revision),
        }))
    }

    pub(crate) async fn create(&self, key: &str, value: Bytes) -> Result<Revision, KvError> {
        match self.within(self.store.create(key, value)).await? {
            Ok(sequence) => Ok(Revision::from_sequence(sequence)),
            Err(error) if error.kind() == CreateErrorKind::AlreadyExists => Err(KvError::Exists),
            Err(error) => Err(nats_error(error)),
        }
    }

    pub(crate) async fn update(
        &self,
        key: &str,
        value: Bytes,
        expected: Revision,
    ) -> Result<Revision, KvError> {
        let updated = self
            .within(self.store.update(key, value, expected.get()))
            .await?;
        match updated {
            Ok(sequence) => Ok(Revision::from_sequence(sequence)),
            Err(error) if error.kind() == UpdateErrorKind::WrongLastRevision => {
                Err(KvError::Conflict)
            }
            Err(error) => Err(nats_error(error)),
        }
    }

    pub(crate) async fn delete(
        &self,
        key: &str,
        expected: Option<Revision>,
    ) -> Result<Revision, KvError> {
        let mut headers = HeaderMap::new();
        headers.insert(KV_OPERATION, KV_DELETE);
        if let Some(expected) = expected {
            headers.insert(
                header::NATS_EXPECTED_LAST_SUBJECT_SEQUENCE,
                HeaderValue::from(expected.get()),
            );
        }

        self.publish(key, headers, Bytes::new(), KvError::Conflict)
            .await
    }

    pub(crate) async fn put(
        &self,
        key: &str,
        value: Bytes,
        fence: Option<(&str, Revision)>,
    ) -> Result<Revision, KvError> {
        let mut headers = HeaderMap::new();
        if let Some((fence_key, held)) = fence {
            headers.insert(
                header::NATS_EXPECTED_LAST_SUBJECT_SEQUENCE,
                HeaderValue::from(held.get()),
            );
            let subject = format!("{}{fence_key}", self.store.prefix);
            headers.insert(EXPECTED_LAST_SEQUENCE_SUBJECT, subject);
        }

        self.publish(key, headers, value, KvError::Fenced).await
    }

    /// `refused` is what a failed expected-sequence header means for this write.
    async fn publish(
        &self,
        key: &str,
        headers: HeaderMap,
        value: Bytes,
        refused: KvError,
    ) -> Result<Revision, KvError> {
        let subject = format!("{}{key}", self.put_prefix);
        let acked = self.within(async {
            let ack = self.context.publish_with_headers(subject, headers, value);
            ack.await?.await
        });
        match acked.await? {
            Ok(ack) => Ok(Revision::from_sequence(ack.sequence)),
            Err(error) if error.kind() == PublishErrorKind::WrongLastSequence => Err(refused),
            Err(error) => Err(nats_error(error)),
        }
    }

    /// The last write of each key under `prefix`, read once from a short-lived ordered consumer.
    pub(crate) async fn scan(&self, prefix: &str) -> Result<Vec<KvEntry>, KvError> {
        let scanned = self.within(self.read_last_per_key(prefix)).await?;
        let mut entries = scanned.map_err(KvError::Nats)?;
        entries.sort_by(|left, right| left.key.cmp(&right.key));

        Ok(entries)
    }

    async fn read_last_per_key(&self, prefix: &str) -> Result<Vec<KvEntry>, BoxError> {
        let config = OrderedConfig {
            deliver_subject: self.context.client().new_inbox(),
            filter_subject: format!("{}{prefix}>", self.store.prefix),
            deliver_policy: DeliverPolicy::LastPerSubject,
            replay_policy: ReplayPolicy::Instant,
            ..OrderedConfig::default()
        };
        let consumer = self.store.stream.create_consumer(config).await?;
        let mut pending = consumer.cached_info().num_pending;
        let mut messages = consumer.messages().await?;

        let mut entries = Vec::new();
        while pending > 0 {
            let message = messages
                .next()
                .await
                .ok_or("the scan consumer closed early")??;
            let info = message.info()?;
            pending = info.pending;
            let revision = Revision::from_sequence(info.stream_sequence);

            let deleted = message
                .headers
                .as_ref()
                .is_some_and(|headers| headers.get(KV_OPERATION).is_some());
            let key = message.subject.strip_prefix(self.store.prefix.as_str());
            if let (false, Some(key)) = (deleted, key) {
                let value = message.payload.clone();
                entries.push(KvEntry { key: key.to_owned(), value, revision });
            }
        }

        Ok(entries)
    }

    /// The stream's creation time, read fresh so a bucket recreated under us is seen.
    pub(crate) async fn incarnation(&self) -> Result<u64, KvError> {
        let mut stream = self.store.stream.clone();
        let created = self.within(async move { stream.info().await.map(|info| info.created) });
        let created = created.await?.map_err(nats_error)?;

        Ok(u64::try_from(created.unix_timestamp_nanos()).unwrap_or_default())
    }
}

/// A wrong domain gets no responders, which async-nats words as a generic failure.
async fn check_domain(
    context: &Context,
    domain: &str,
    bucket: &str,
    unreachable: impl Fn() -> KvConfigError,
) -> Result<(), KvConfigError> {
    let Err(error) = context.query_account().await else {
        return Ok(());
    };

    Err(match error.kind() {
        AccountErrorKind::JetStreamUnavailable => {
            KvConfigError::NoJetStream { domain: domain.to_owned() }
        }
        AccountErrorKind::TimedOut => unreachable(),
        _ => KvConfigError::Open { bucket: bucket.to_owned(), source: error.into() },
    })
}

/// Creates the bucket, or takes the existing one only when its ttl matches; never updates it.
async fn open_store(
    context: &Context,
    bucket: &str,
    ttl: Option<Duration>,
    replicas: usize,
) -> Result<Store, KvConfigError> {
    let config = Config {
        bucket: bucket.to_owned(),
        history: 1,
        max_age: ttl.unwrap_or_default(),
        num_replicas: replicas,
        ..Config::default()
    };

    // Creating over a bucket with any other config fails, so we read the real one back.
    let store = match context.create_key_value(config).await {
        Ok(store) => store,
        Err(created) => context
            .get_key_value(bucket)
            .await
            .map_err(|_| KvConfigError::Open {
                bucket: bucket.to_owned(),
                source: created.into(),
            })?,
    };

    let found = &store.stream.cached_info().config;
    let found_ttl = Some(found.max_age).filter(|max_age| !max_age.is_zero());
    if found_ttl != ttl {
        return Err(KvConfigError::TtlMismatch {
            bucket: bucket.to_owned(),
            wanted: ttl,
            found: found_ttl,
        });
    }
    if found.num_replicas != replicas {
        warn!(
            "bucket {bucket} keeps {} replicas, not the {replicas} configured",
            found.num_replicas
        );
    }

    Ok(store)
}

fn nats_error(error: impl Into<BoxError>) -> KvError {
    KvError::Nats(error.into())
}
