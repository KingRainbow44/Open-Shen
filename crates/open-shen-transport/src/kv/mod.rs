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

pub use lease::{Fence, Lease, LeaseTerm};
pub use leases::{LeaseEvent, Leases};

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

#[derive(Debug, thiserror::Error)]
pub enum KvError {
    #[error("the key is already live")]
    Exists,
    #[error("the key's revision is no longer the expected one")]
    Conflict,
    #[error("key {0:?} is not dot-separated letters, digits, `-`, `_`, `/` and `=`")]
    InvalidKey(String),
    #[error("bucket name {0:?} is not letters, digits, `-` and `_`")]
    InvalidBucket(String),
    #[error("broker.nats.jetstream_domain is not set")]
    NoDomain,
    #[error("the hub broker has no key-value store")]
    HubBackend,
    #[error("leases need a bucket with a ttl")]
    NoTtl,
    #[error("jetstream: {0}")]
    Nats(String),
}

/// One bucket on the broker's backend.
#[derive(Clone)]
pub enum Kv {
    #[cfg(feature = "nats")]
    Nats(NatsKv),
    Memory(MemoryKv),
}

impl Kv {
    /// Opens `bucket`, creating it on first use.
    ///
    /// Every write expires `ttl` after it lands; `None` keeps keys until deleted.
    /// The last open's ttl wins, on both backends.
    pub async fn open(
        broker: &Broker,
        bucket: &str,
        ttl: Option<Duration>,
    ) -> Result<Self, KvError> {
        if !is_bucket_name(bucket) {
            return Err(KvError::InvalidBucket(bucket.to_owned()));
        }

        match broker.backend() {
            #[cfg(feature = "nats")]
            Backend::Nats(nats) => Ok(Self::Nats(NatsKv::open(nats, bucket, ttl).await?)),
            Backend::Hub(_) => Err(KvError::HubBackend),
            Backend::InProcess(client) => Ok(Self::Memory(client.bus().bucket(bucket, ttl))),
        }
    }

    pub fn ttl(&self) -> Option<Duration> {
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(kv) => kv.ttl(),
            Self::Memory(kv) => kv.ttl(),
        }
    }

    pub async fn get(&self, key: &str) -> Result<Option<KvEntry>, KvError> {
        check_key(key)?;
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(kv) => kv.get(key).await,
            Self::Memory(kv) => Ok(kv.get(key)),
        }
    }

    /// Fails with `Exists` while the key is live.
    pub async fn create(&self, key: &str, value: Bytes) -> Result<Revision, KvError> {
        check_key(key)?;
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(kv) => kv.create(key, value).await,
            Self::Memory(kv) => kv.create(key, value),
        }
    }

    /// Fails with `Conflict` once `expected` is no longer the key's revision, or the key expired.
    pub async fn update(
        &self,
        key: &str,
        value: Bytes,
        expected: Revision,
    ) -> Result<Revision, KvError> {
        check_key(key)?;
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(kv) => kv.update(key, value, expected).await,
            Self::Memory(kv) => kv.update(key, value, expected),
        }
    }

    /// Fails with `Conflict` when `expected` is set and is no longer the key's revision.
    pub async fn delete(&self, key: &str, expected: Option<Revision>) -> Result<(), KvError> {
        check_key(key)?;
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(kv) => kv.delete(key, expected).await,
            Self::Memory(kv) => kv.delete(key, expected),
        }
    }

    /// Every live key starting with `prefix`, in key order.
    pub async fn scan(&self, prefix: &str) -> Result<Vec<KvEntry>, KvError> {
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(kv) => kv.scan(prefix).await,
            Self::Memory(kv) => Ok(kv.scan(prefix)),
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
