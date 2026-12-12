//! A small key-value store with compare-and-set and TTL, and the leases built on it.

mod lease;
mod leases;
pub(crate) mod memory;
#[cfg(feature = "nats")]
mod nats;

use std::num::NonZeroU64;
use std::time::Duration;

use bytes::Bytes;

use crate::broker::{Backend, Broker};
use crate::kv::memory::MemoryKv;
#[cfg(feature = "nats")]
use crate::kv::nats::NatsKv;

pub use lease::{Fence, Lease, LeaseTerm, Tenure};
pub use leases::{LeaseEvent, Leases};

type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// Strictly increasing per bucket, never reused, even across deletes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Revision(NonZeroU64);

impl Revision {
    pub const fn get(self) -> u64 {
        self.0.get()
    }

    pub(crate) fn from_sequence(sequence: u64) -> Self {
        Self(NonZeroU64::new(sequence).expect("a bucket's first revision is 1"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KvEntry {
    pub key: String,
    pub value: Bytes,
    pub revision: Revision,
}

/// Why a bucket or a lease runner could not be set up; fix the config, not the call.
#[derive(Debug, thiserror::Error)]
pub enum KvConfigError {
    #[error("bucket name {0:?} is not letters, digits, `-` and `_`")]
    InvalidBucket(String),
    #[error("lease name {0:?} is not one key segment")]
    InvalidName(String),
    #[error("broker.nats.jetstream_domain is not set")]
    NoDomain,
    #[error("the hub broker has no key-value store")]
    HubBackend,
    #[error("leases need a bucket with a ttl")]
    NoTtl,
    #[error("lease fences need a state bucket without a ttl")]
    StateTtl,
    #[error("bucket {bucket} already exists with ttl {found:?}, not {wanted:?}")]
    TtlMismatch {
        bucket: String,
        wanted: Option<Duration>,
        found: Option<Duration>,
    },
    #[error("no JetStream answers in domain {domain:?}: check broker.nats.jetstream_domain")]
    NoJetStream { domain: String },
    #[error("JetStream in domain {domain:?} did not answer within {after:?}")]
    Unreachable { domain: String, after: Duration },
    #[error("bucket {bucket}: {source}")]
    Open {
        bucket: String,
        #[source]
        source: BoxError,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum KvError {
    #[error("the key is already live")]
    Exists,
    #[error("the key's revision is no longer the expected one")]
    Conflict,
    #[error("the lease this write is fenced on moved to a newer owner")]
    Fenced,
    #[error("key {0:?} is not dot-separated letters, digits, `-`, `_`, `/` and `=`")]
    InvalidKey(String),
    #[error("jetstream did not answer within {0:?}")]
    TimedOut(Duration),
    #[error("jetstream: {0}")]
    Nats(#[source] BoxError),
}

/// One bucket on the broker's backend.
#[derive(Clone)]
pub struct Kv {
    backend: KvBackend,
}

#[derive(Clone)]
enum KvBackend {
    #[cfg(feature = "nats")]
    Nats(NatsKv),
    Memory(MemoryKv),
}

impl Kv {
    /// Opens `bucket`, creating it with `ttl` on first use and refusing one made with another.
    pub async fn open(
        broker: &Broker,
        bucket: &str,
        ttl: Option<Duration>,
    ) -> Result<Self, KvConfigError> {
        if !is_bucket_name(bucket) {
            return Err(KvConfigError::InvalidBucket(bucket.to_owned()));
        }

        let backend = match broker.backend() {
            #[cfg(feature = "nats")]
            Backend::Nats(nats) => KvBackend::Nats(NatsKv::open(nats, bucket, ttl).await?),
            Backend::Hub(_) => return Err(KvConfigError::HubBackend),
            Backend::InProcess(client) => KvBackend::Memory(client.bus().bucket(bucket, ttl)?),
        };

        Ok(Self { backend })
    }

    #[cfg(test)]
    pub(crate) fn memory(kv: MemoryKv) -> Self {
        Self { backend: KvBackend::Memory(kv) }
    }

    pub fn ttl(&self) -> Option<Duration> {
        match &self.backend {
            #[cfg(feature = "nats")]
            KvBackend::Nats(kv) => kv.ttl(),
            KvBackend::Memory(kv) => kv.ttl(),
        }
    }

    pub async fn get(&self, key: &str) -> Result<Option<KvEntry>, KvError> {
        check_key(key)?;
        match &self.backend {
            #[cfg(feature = "nats")]
            KvBackend::Nats(kv) => kv.get(key).await,
            KvBackend::Memory(kv) => kv.get(key).await,
        }
    }

    /// Fails with `Exists` while the key is live.
    pub async fn create(&self, key: &str, value: Bytes) -> Result<Revision, KvError> {
        check_key(key)?;
        match &self.backend {
            #[cfg(feature = "nats")]
            KvBackend::Nats(kv) => kv.create(key, value).await,
            KvBackend::Memory(kv) => kv.create(key, value).await,
        }
    }

    /// Fails with `Conflict` once `expected` is no longer the key's revision, a delete's included.
    pub async fn update(
        &self,
        key: &str,
        value: Bytes,
        expected: Revision,
    ) -> Result<Revision, KvError> {
        check_key(key)?;
        match &self.backend {
            #[cfg(feature = "nats")]
            KvBackend::Nats(kv) => kv.update(key, value, expected).await,
            KvBackend::Memory(kv) => kv.update(key, value, expected).await,
        }
    }

    /// Writes a delete marker, at the returned revision.
    pub async fn delete(&self, key: &str, expected: Option<Revision>) -> Result<Revision, KvError> {
        check_key(key)?;
        match &self.backend {
            #[cfg(feature = "nats")]
            KvBackend::Nats(kv) => kv.delete(key, expected).await,
            KvBackend::Memory(kv) => kv.delete(key, expected).await,
        }
    }

    /// Fails with `Fenced` once another owner took over the lease behind `tenure`.
    pub async fn put_fenced(
        &self,
        key: &str,
        value: Bytes,
        tenure: &Tenure,
    ) -> Result<Revision, KvError> {
        check_key(key)?;
        let fence = tenure.fence();
        match &self.backend {
            #[cfg(feature = "nats")]
            KvBackend::Nats(kv) => kv.put(key, value, fence).await,
            KvBackend::Memory(kv) => kv.put(key, value, fence).await,
        }
    }

    /// Every live key under `prefix`, which ends in `.`, in key order.
    pub async fn scan(&self, prefix: &str) -> Result<Vec<KvEntry>, KvError> {
        let Some(parent) = prefix.strip_suffix('.') else {
            return Err(KvError::InvalidKey(prefix.to_owned()));
        };
        check_key(parent)?;
        match &self.backend {
            #[cfg(feature = "nats")]
            KvBackend::Nats(kv) => kv.scan(prefix).await,
            KvBackend::Memory(kv) => kv.scan(prefix).await,
        }
    }

    /// Changes every time the bucket is recreated, and only ever grows.
    async fn incarnation(&self) -> Result<u64, KvError> {
        match &self.backend {
            #[cfg(feature = "nats")]
            KvBackend::Nats(kv) => kv.incarnation().await,
            KvBackend::Memory(_) => Ok(0),
        }
    }
}

/// A key JetStream takes as one subject, checked here so both backends refuse the same ones.
fn check_key(key: &str) -> Result<(), KvError> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || "-_/=.".contains(c);
    let valid = !key.is_empty()
        && !key.starts_with('.')
        && !key.ends_with('.')
        && !key.contains("..")
        && key.chars().all(allowed);
    if !valid {
        return Err(KvError::InvalidKey(key.to_owned()));
    }

    Ok(())
}

fn is_bucket_name(bucket: &str) -> bool {
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';

    !bucket.is_empty() && bucket.chars().all(allowed)
}
