use std::future::Future;
use std::time::Duration;

use async_nats::header::{self, HeaderMap, HeaderValue};
use async_nats::jetstream::consumer::push::OrderedConfig;
use async_nats::jetstream::consumer::{DeliverPolicy, ReplayPolicy};
use async_nats::jetstream::context::{AccountErrorKind, PublishErrorKind};
use async_nats::jetstream::kv::{CreateErrorKind, Operation, Store, UpdateErrorKind};
use async_nats::jetstream::stream::{self, DiscardPolicy, StorageType};
use async_nats::jetstream::{self, Context};
use bytes::Bytes;
use futures_util::{FutureExt, StreamExt, stream as futures_stream};
use serde::Deserialize;
use tracing::warn;

use crate::broker::nats::NatsBackend;
use crate::kv::{
    BATCH_WRITES, BoxError, BucketKind, DELETE_MARKER_TTL, Expect, KvConfigError, KvEntry, KvError,
    Revision,
};

const KV_OPERATION: &str = "KV-Operation";
const KV_DELETE: &str = "DEL";
/// Checks another subject's last sequence in place of the one published to; NATS 2.11 and newer.
const EXPECTED_LAST_SEQUENCE_SUBJECT: &str = "Nats-Expected-Last-Subject-Sequence-Subject";
/// JetStream's code for a failed expected-sequence header.
const WRONG_LAST_SEQUENCE: u64 = 10071;
/// Where a fenced write's check lands; an atomic batch only checks headers on stored messages.
const FENCE_CHECK_SUFFIX: &str = ".check";
/// Batches one `write_all` keeps in flight, well under a stream's 50 open batches.
const BATCHES_IN_FLIGHT: usize = 8;

/// A batch commit's reply: the last stored sequence, or why nothing was stored.
#[derive(Deserialize)]
struct BatchAck {
    seq: Option<u64>,
    error: Option<BatchError>,
}

#[derive(Deserialize)]
struct BatchError {
    err_code: u64,
    description: String,
}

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
        kind: BucketKind,
        max_bytes: Option<u64>,
    ) -> Result<Self, KvConfigError> {
        let ttl = kind.ttl();
        let domain = nats.jetstream_domain().ok_or(KvConfigError::NoDomain)?;
        let version = nats.client().server_info().version;
        if kind == BucketKind::State && !has_atomic_batches(&version) {
            return Err(KvConfigError::ServerTooOld { found: version });
        }
        let request_timeout = nats.request_timeout();
        let mut context = jetstream::with_domain(nats.client().clone(), domain);
        context.set_timeout(request_timeout);

        let unreachable =
            || KvConfigError::Unreachable { domain: domain.to_owned(), after: request_timeout };
        let opened = tokio::time::timeout(request_timeout, async {
            check_domain(&context, domain, bucket, unreachable).await?;
            open_store(&context, bucket, kind, nats.kv_replicas(), max_bytes).await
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

        let subject = format!("{}{key}", self.put_prefix);
        let acked = self.within(async {
            let ack = self
                .context
                .publish_with_headers(subject, headers, Bytes::new());
            ack.await?.await
        });
        match acked.await? {
            Ok(ack) => Ok(Revision::from_sequence(ack.sequence)),
            Err(error) if error.kind() == PublishErrorKind::WrongLastSequence => {
                Err(KvError::Conflict)
            }
            Err(error) => Err(nats_error(error)),
        }
    }

    /// Commits the fence check and the write as one atomic batch, so neither lands alone.
    pub(crate) async fn write_fenced(
        &self,
        key: &str,
        value: Option<Bytes>,
        expect: Expect,
        fence: (&str, Revision),
    ) -> Result<Revision, KvError> {
        self.commit_batch(&[(key, value, expect)], &[fence]).await
    }

    /// One atomic batch per `BATCH_WRITES` keys, a few in flight at once.
    pub(crate) async fn write_all(
        &self,
        writes: &[(String, Option<Bytes>)],
        fence: (&str, Revision),
    ) -> Result<Revision, KvError> {
        let mut batches = Vec::new();
        for chunk in writes.chunks(BATCH_WRITES) {
            let chunk: Vec<_> = chunk
                .iter()
                .map(|(key, value)| (key.as_str(), value.clone(), Expect::Any))
                .collect();
            // Boxed, or proving a spawned caller `Send` overflows rustc's recursion limit.
            batches.push(async move { self.commit_batch(&chunk, &[fence]).await }.boxed());
        }

        let mut committed = futures_stream::iter(batches).buffer_unordered(BATCHES_IN_FLIGHT);
        let mut newest = None;
        while let Some(revision) = committed.next().await {
            newest = newest.max(Some(revision?));
        }

        Ok(newest.expect("write_all is never called empty"))
    }

    /// A check per fence, then every write; the last one commits the batch.
    pub(crate) async fn commit_batch(
        &self,
        writes: &[(&str, Option<Bytes>, Expect)],
        fences: &[(&str, Revision)],
    ) -> Result<Revision, KvError> {
        let client = self.context.client();
        let batch = client.new_inbox();

        let reply = self.within(async {
            for (sequence, (fence_key, held)) in (1..).zip(fences) {
                let mut check = HeaderMap::new();
                check.insert(header::NATS_BATCH_ID, batch.as_str());
                check.insert(header::NATS_BATCH_SEQUENCE, HeaderValue::from(sequence));
                let held_sequence = HeaderValue::from(held.get());
                check.insert(header::NATS_EXPECTED_LAST_SUBJECT_SEQUENCE, held_sequence);
                check.insert(
                    EXPECTED_LAST_SEQUENCE_SUBJECT,
                    format!("{}{fence_key}", self.store.prefix),
                );

                let check_subject = format!("{}{fence_key}{FENCE_CHECK_SUFFIX}", self.put_prefix);
                client
                    .publish_with_headers(check_subject, check, Bytes::new())
                    .await
                    .map_err(nats_error)?;
            }
            let first = fences.len() + 1;
            let last = writes.len() + fences.len();
            for (sequence, (key, value, expect)) in (first..).zip(writes) {
                let mut headers = HeaderMap::new();
                headers.insert(header::NATS_BATCH_ID, batch.as_str());
                headers.insert(header::NATS_BATCH_SEQUENCE, HeaderValue::from(sequence));
                if let Expect::Revision(expected) = expect {
                    let expected = HeaderValue::from(expected.get());
                    headers.insert(header::NATS_EXPECTED_LAST_SUBJECT_SEQUENCE, expected);
                }
                if value.is_none() {
                    headers.insert(KV_OPERATION, KV_DELETE);
                    let ttl = HeaderValue::from(DELETE_MARKER_TTL.as_secs());
                    headers.insert(header::NATS_MESSAGE_TTL, ttl);
                }

                let subject = format!("{}{key}", self.put_prefix);
                let payload = value.clone().unwrap_or_default();
                if sequence < last {
                    let sent = client.publish_with_headers(subject, headers, payload).await;
                    sent.map_err(nats_error)?;
                    continue;
                }

                headers.insert(header::NATS_BATCH_COMMIT, header::NATS_BATCH_COMMIT_FINAL);
                let reply = client.request_with_headers(subject, headers, payload).await;
                return reply.map_err(nats_error);
            }

            unreachable!("a batch holds at least one write")
        });
        let reply = reply.await??;

        let ack: BatchAck = serde_json::from_slice(&reply.payload).map_err(nats_error)?;
        match (ack.seq, ack.error) {
            (_, Some(error)) if error.err_code == WRONG_LAST_SEQUENCE => {
                Err(self.refused_by(fences).await)
            }
            (_, Some(error)) => Err(nats_error(error.description)),
            (Some(sequence), None) if sequence > 0 => Ok(Revision::from_sequence(sequence)),
            (_, None) => Err(nats_error("the batch commit acked no sequence")),
        }
    }

    /// Any header may have failed; a fence having moved means `Fenced`, else `Conflict`.
    async fn refused_by(&self, fences: &[(&str, Revision)]) -> KvError {
        for (fence_key, held) in fences {
            let entry = self.within(self.store.entry(*fence_key)).await;
            match entry {
                Ok(Ok(Some(entry))) if entry.revision == held.get() => {}
                Ok(Ok(_)) => return KvError::Fenced,
                Ok(Err(error)) => return nats_error(error),
                Err(timed_out) => return timed_out,
            }
        }

        KvError::Conflict
    }

    /// The last write of each key under `prefix`, read once from a short-lived ordered consumer.
    ///
    /// Each step gets its own timeout, so a long scan that keeps moving is never cut off.
    pub(crate) async fn scan(&self, prefix: &str) -> Result<Vec<KvEntry>, KvError> {
        let config = OrderedConfig {
            deliver_subject: self.context.client().new_inbox(),
            filter_subject: format!("{}{prefix}>", self.store.prefix),
            deliver_policy: DeliverPolicy::LastPerSubject,
            replay_policy: ReplayPolicy::Instant,
            ..OrderedConfig::default()
        };
        let consumer = self
            .within(self.store.stream.create_consumer(config))
            .await?
            .map_err(nats_error)?;
        let mut pending = consumer.cached_info().num_pending;
        let mut messages = self
            .within(consumer.messages())
            .await?
            .map_err(nats_error)?;

        let mut entries = Vec::new();
        while pending > 0 {
            let message = self
                .within(messages.next())
                .await?
                .ok_or_else(|| nats_error("the scan consumer closed early"))?
                .map_err(nats_error)?;
            let info = message.info().map_err(nats_error)?;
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

        entries.sort_by(|left, right| left.key.cmp(&right.key));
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

/// Creates the bucket, or takes an existing one of `kind`, at most turning its message ttls on.
async fn open_store(
    context: &Context,
    bucket: &str,
    kind: BucketKind,
    replicas: usize,
    max_bytes: Option<u64>,
) -> Result<Store, KvConfigError> {
    let max_bytes = max_bytes.map(|max_bytes| i64::try_from(max_bytes).unwrap_or(i64::MAX));
    // A KV bucket's stream, plus atomic batches on state buckets for fenced writes.
    let config = stream::Config {
        name: format!("KV_{bucket}"),
        subjects: vec![format!("$KV.{bucket}.>")],
        max_messages_per_subject: 1,
        max_age: kind.ttl().unwrap_or_default(),
        storage: StorageType::File,
        discard: DiscardPolicy::New,
        allow_rollup: true,
        deny_delete: true,
        allow_direct: true,
        num_replicas: replicas,
        allow_atomic_publish: kind == BucketKind::State,
        allow_message_ttl: kind == BucketKind::State,
        max_bytes: max_bytes.unwrap_or_default(),
        ..stream::Config::default()
    };

    // Creating over a bucket with any other config fails, so we read the real one back.
    let created = context.create_stream(config).await.err();
    let store = context
        .get_key_value(bucket)
        .await
        .map_err(|opened| KvConfigError::Open {
            bucket: bucket.to_owned(),
            source: created.map_or_else(|| opened.into(), Into::into),
        })?;

    let found = &store.stream.cached_info().config;
    let found_kind = if found.allow_atomic_publish {
        BucketKind::State
    } else {
        BucketKind::Plain(Some(found.max_age).filter(|max_age| !max_age.is_zero()))
    };
    kind.check(found_kind, bucket)?;
    // Made before deletes carried a ttl; JetStream lets the flag be turned on, never off.
    if kind == BucketKind::State && !found.allow_message_ttl {
        let config = stream::Config { allow_message_ttl: true, ..found.clone() };
        context
            .update_stream(config)
            .await
            .map_err(|error| KvConfigError::Open {
                bucket: bucket.to_owned(),
                source: error.into(),
            })?;
    }
    if let Some(max_bytes) = max_bytes
        && found.max_bytes != max_bytes
    {
        warn!(
            "bucket {bucket} holds at most {} bytes, not the {max_bytes} configured",
            found.max_bytes
        );
    }
    if found.num_replicas != replicas {
        warn!(
            "bucket {bucket} keeps {} replicas, not the {replicas} configured",
            found.num_replicas
        );
    }

    Ok(store)
}

/// Atomic batches came with NATS 2.12; an unparsable version is let through to fail on use.
fn has_atomic_batches(version: &str) -> bool {
    let mut parts = version.split('.').map(|part| part.parse::<u32>());
    match (parts.next(), parts.next()) {
        (Some(Ok(major)), Some(Ok(minor))) => (major, minor) >= (2, 12),
        _ => true,
    }
}

fn nats_error(error: impl Into<BoxError>) -> KvError {
    KvError::Nats(error.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_batches_need_nats_2_12_or_newer() {
        for older in ["2.11.9", "2.10.0", "1.4.1"] {
            assert!(!has_atomic_batches(older), "{older}");
        }
        for newer in ["2.12.0", "2.15.1", "3.0.0", "2.12.0-beta.1"] {
            assert!(has_atomic_batches(newer), "{newer}");
        }
    }
}
