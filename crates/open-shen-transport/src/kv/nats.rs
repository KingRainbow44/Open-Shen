use std::time::Duration;

use async_nats::jetstream;
use async_nats::jetstream::kv::{Config, CreateErrorKind, Operation, Store, UpdateErrorKind};
use bytes::Bytes;
use futures_util::TryStreamExt;

use crate::broker::nats::NatsBackend;
use crate::kv::{KvEntry, KvError, Revision};

/// A JetStream bucket in the broker's `jetstream_domain`.
#[derive(Clone)]
pub struct NatsKv {
    store: Store,
    ttl: Option<Duration>,
}

impl NatsKv {
    /// The domain-prefixed API is what a leaf user's permissions allow, never the bare one.
    pub(crate) async fn open(
        nats: &NatsBackend,
        bucket: &str,
        ttl: Option<Duration>,
    ) -> Result<Self, KvError> {
        let domain = nats.jetstream_domain().ok_or(KvError::NoDomain)?;
        let context = jetstream::with_domain(nats.client().clone(), domain);
        let config = Config {
            bucket: bucket.to_owned(),
            history: 1,
            max_age: ttl.unwrap_or_default(),
            num_replicas: nats.kv_replicas(),
            ..Config::default()
        };

        let store = context.create_or_update_key_value(config).await;
        let store = store.map_err(|error| KvError::Nats(format!("bucket {bucket}: {error}")))?;

        Ok(Self { store, ttl })
    }

    pub(crate) fn ttl(&self) -> Option<Duration> {
        self.ttl
    }

    pub(crate) async fn get(&self, key: &str) -> Result<Option<KvEntry>, KvError> {
        let entry = self.store.entry(key).await.map_err(nats_error)?;
        let entry = entry.filter(|entry| entry.operation == Operation::Put);

        Ok(entry.map(|entry| KvEntry {
            key: entry.key,
            value: entry.value,
            revision: Revision::from_sequence(entry.revision),
        }))
    }

    pub(crate) async fn create(&self, key: &str, value: Bytes) -> Result<Revision, KvError> {
        match self.store.create(key, value).await {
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
        let updated = self.store.update(key, value, expected.get()).await;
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
    ) -> Result<(), KvError> {
        let expected = expected.map(Revision::get);
        match self.store.delete_expect_revision(key, expected).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == UpdateErrorKind::WrongLastRevision => {
                Err(KvError::Conflict)
            }
            Err(error) => Err(nats_error(error)),
        }
    }

    /// One get per key: fine for lease counts, not for scanning thousands.
    pub(crate) async fn scan(&self, prefix: &str) -> Result<Vec<KvEntry>, KvError> {
        let keys = self.store.keys().await.map_err(nats_error)?;
        let mut keys: Vec<String> = keys.try_collect().await.map_err(nats_error)?;
        keys.retain(|key| key.starts_with(prefix));
        keys.sort();

        let mut entries = Vec::with_capacity(keys.len());
        for key in keys {
            // Expired or deleted between the listing and the get.
            if let Some(entry) = self.get(&key).await? {
                entries.push(entry);
            }
        }

        Ok(entries)
    }
}

fn nats_error(error: impl std::fmt::Display) -> KvError {
    KvError::Nats(error.to_string())
}
