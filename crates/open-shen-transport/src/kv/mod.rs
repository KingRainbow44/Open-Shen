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

/// One tenure and the writes its fence guards.
type WriteGroup<'a> = (&'a Tenure, &'a [(String, Option<Bytes>)]);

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
    #[error("bucket {bucket} is {found}, not {wanted}")]
    KindMismatch {
        bucket: String,
        wanted: &'static str,
        found: &'static str,
    },
    #[error("bucket {bucket} already exists with ttl {found:?}, not {wanted:?}")]
    TtlMismatch {
        bucket: String,
        wanted: Option<Duration>,
        found: Option<Duration>,
    },
    #[error("partition state needs NATS 2.12 or newer for atomic batches, the server runs {found}")]
    ServerTooOld { found: String },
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
    #[error("the all-in-one's local tenure only writes to the in-process store")]
    LocalTenure,
    #[error("key {0:?} is a lease fence, which only a takeover writes")]
    Reserved(String),
    #[error("key {0:?} is not dot-separated letters, digits, `-`, `_`, `/` and `=`")]
    InvalidKey(String),
    #[error("jetstream did not answer within {0:?}")]
    TimedOut(Duration),
    #[error("{0} writes in one atomic batch, more than the {BATCH_WRITES} JetStream takes")]
    TooManyWrites(usize),
    #[error("jetstream: {0}")]
    Nats(#[source] BoxError),
}

/// A plain bucket: leases, members, anything not owned by a partition.
#[derive(Clone)]
pub struct Kv {
    backend: KvBackend,
}

/// A partition state bucket: every write carries the owner's `Tenure` and fails once it moved.
#[derive(Clone)]
pub struct StateKv {
    backend: KvBackend,
}

#[derive(Clone)]
enum KvBackend {
    #[cfg(feature = "nats")]
    Nats(Box<NatsKv>),
    Memory(MemoryKv),
}

/// What a bucket was made for, fixed at creation; reopening it as the other kind is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BucketKind {
    Plain(Option<Duration>),
    State,
}

/// What a fenced write expects of the key's last write, a delete marker included.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Expect {
    Any,
    Revision(Revision),
}

/// Keys only `StateKv::take_over` writes.
const FENCE_PREFIX: &str = "fence.";

/// Writes per atomic batch; with a fence check per partition JetStream may get up to twice this.
pub const BATCH_WRITES: usize = 500;

/// How long a state bucket keeps a delete marker, so deleted keys don't pile up for every scan.
pub const DELETE_MARKER_TTL: Duration = Duration::from_secs(1);

impl BucketKind {
    pub(crate) fn ttl(self) -> Option<Duration> {
        match self {
            Self::Plain(ttl) => ttl,
            Self::State => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Plain(_) => "a plain bucket",
            Self::State => "a partition state bucket",
        }
    }

    /// Refuses a bucket that already exists as another kind or with another ttl.
    pub(crate) fn check(self, found: Self, bucket: &str) -> Result<(), KvConfigError> {
        match (found, self) {
            (found, wanted) if found == wanted => Ok(()),
            (Self::Plain(found), Self::Plain(wanted)) => {
                Err(KvConfigError::TtlMismatch { bucket: bucket.to_owned(), wanted, found })
            }
            (found, wanted) => Err(KvConfigError::KindMismatch {
                bucket: bucket.to_owned(),
                wanted: wanted.label(),
                found: found.label(),
            }),
        }
    }
}

impl KvBackend {
    async fn open(
        broker: &Broker,
        bucket: &str,
        kind: BucketKind,
        max_bytes: Option<u64>,
    ) -> Result<Self, KvConfigError> {
        if !is_bucket_name(bucket) {
            return Err(KvConfigError::InvalidBucket(bucket.to_owned()));
        }

        match broker.backend() {
            #[cfg(feature = "nats")]
            Backend::Nats(nats) => Ok(Self::Nats(Box::new(
                NatsKv::open(nats, bucket, kind, max_bytes).await?,
            ))),
            Backend::Hub(_) => Err(KvConfigError::HubBackend),
            Backend::InProcess(client) => Ok(Self::Memory(client.bus().bucket(bucket, kind)?)),
        }
    }

    async fn get(&self, key: &str) -> Result<Option<KvEntry>, KvError> {
        check_key(key)?;
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(kv) => kv.get(key).await,
            Self::Memory(kv) => kv.get(key).await,
        }
    }

    async fn create(&self, key: &str, value: Bytes) -> Result<Revision, KvError> {
        check_key(key)?;
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(kv) => kv.create(key, value).await,
            Self::Memory(kv) => kv.create(key, value).await,
        }
    }

    async fn update(
        &self,
        key: &str,
        value: Bytes,
        expected: Revision,
    ) -> Result<Revision, KvError> {
        check_key(key)?;
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(kv) => kv.update(key, value, expected).await,
            Self::Memory(kv) => kv.update(key, value, expected).await,
        }
    }

    async fn scan(&self, prefix: &str) -> Result<Vec<KvEntry>, KvError> {
        let Some(parent) = prefix.strip_suffix('.') else {
            return Err(KvError::InvalidKey(prefix.to_owned()));
        };
        check_key(parent)?;
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(kv) => kv.scan(prefix).await,
            Self::Memory(kv) => kv.scan(prefix).await,
        }
    }

    /// `value` `None` writes a delete marker.
    async fn write_fenced(
        &self,
        key: &str,
        value: Option<Bytes>,
        expect: Expect,
        tenure: &Tenure,
    ) -> Result<Revision, KvError> {
        check_state_key(key)?;
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(kv) => {
                let fence = tenure.fence().ok_or(KvError::LocalTenure)?;
                kv.write_fenced(key, value, expect, fence).await
            }
            Self::Memory(kv) => kv.write_fenced(key, value, expect, tenure.fence()).await,
        }
    }

    /// Not empty; each key's write lands whole or not at all, but the set may land in parts.
    async fn write_all(
        &self,
        writes: &[(String, Option<Bytes>)],
        tenure: &Tenure,
    ) -> Result<Revision, KvError> {
        for (key, _) in writes {
            check_state_key(key)?;
        }
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(kv) => {
                let fence = tenure.fence().ok_or(KvError::LocalTenure)?;
                kv.write_all(writes, fence).await
            }
            Self::Memory(kv) => {
                let fences: Vec<_> = tenure.fence().into_iter().collect();
                kv.write_all(writes, &fences).await
            }
        }
    }

    /// Every group's writes in one atomic batch that checks each group's fence.
    async fn write_grouped(&self, groups: &[WriteGroup<'_>]) -> Result<Revision, KvError> {
        let writes = groups.iter().flat_map(|(_, writes)| writes.iter());
        for (key, _) in writes.clone() {
            check_state_key(key)?;
        }
        let fences: Vec<Option<(&str, Revision)>> =
            groups.iter().map(|(tenure, _)| tenure.fence()).collect();
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(kv) => {
                let fences: Option<Vec<_>> = fences.into_iter().collect();
                let fences = fences.ok_or(KvError::LocalTenure)?;
                let writes: Vec<_> = writes
                    .map(|(key, value)| (key.as_str(), value.clone(), Expect::Any))
                    .collect();
                kv.commit_batch(&writes, &fences).await
            }
            Self::Memory(kv) => {
                let fences: Vec<_> = fences.into_iter().flatten().collect();
                let writes: Vec<_> = writes.cloned().collect();
                kv.write_all(&writes, &fences).await
            }
        }
    }

    /// Changes every time the bucket is recreated.
    async fn incarnation(&self) -> Result<u64, KvError> {
        match self {
            #[cfg(feature = "nats")]
            Self::Nats(kv) => kv.incarnation().await,
            Self::Memory(_) => Ok(0),
        }
    }
}

impl Kv {
    /// Opens `bucket`, creating it with `ttl` on first use and refusing one made otherwise.
    pub async fn open(
        broker: &Broker,
        bucket: &str,
        ttl: Option<Duration>,
    ) -> Result<Self, KvConfigError> {
        let backend = KvBackend::open(broker, bucket, BucketKind::Plain(ttl), None).await?;

        Ok(Self { backend })
    }

    /// `open`, with JetStream refusing writes once the bucket holds `max_bytes`.
    ///
    /// The cap applies only when the bucket is created; the in-process store has none.
    pub async fn open_capped(
        broker: &Broker,
        bucket: &str,
        ttl: Option<Duration>,
        max_bytes: u64,
    ) -> Result<Self, KvConfigError> {
        let kind = BucketKind::Plain(ttl);
        let backend = KvBackend::open(broker, bucket, kind, Some(max_bytes)).await?;

        Ok(Self { backend })
    }

    /// Opens a lease bucket with `[broker] lease_ttl_ms`.
    pub async fn open_leases(broker: &Broker, bucket: &str) -> Result<Self, KvConfigError> {
        Self::open(broker, bucket, Some(broker.lease_ttl())).await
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

    /// Holds every later call for `delay`, standing in for a slow or cut-off JetStream.
    #[cfg(feature = "fixtures")]
    pub fn set_delay(&self, delay: Duration) {
        match &self.backend {
            #[cfg(feature = "nats")]
            KvBackend::Nats(_) => panic!("only the in-process store can be slowed"),
            KvBackend::Memory(kv) => kv.set_delay(delay),
        }
    }

    pub async fn get(&self, key: &str) -> Result<Option<KvEntry>, KvError> {
        self.backend.get(key).await
    }

    /// Fails with `Exists` while the key is live.
    pub async fn create(&self, key: &str, value: Bytes) -> Result<Revision, KvError> {
        self.backend.create(key, value).await
    }

    /// Fails with `Conflict` once `expected` is no longer the key's revision, a delete's included.
    pub async fn update(
        &self,
        key: &str,
        value: Bytes,
        expected: Revision,
    ) -> Result<Revision, KvError> {
        self.backend.update(key, value, expected).await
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

    /// Every live key under `prefix`, which ends in `.`, in key order.
    pub async fn scan(&self, prefix: &str) -> Result<Vec<KvEntry>, KvError> {
        self.backend.scan(prefix).await
    }
}

impl StateKv {
    /// Opens `bucket`, creating it on first use; it never expires keys.
    pub async fn open(broker: &Broker, bucket: &str) -> Result<Self, KvConfigError> {
        let backend = KvBackend::open(broker, bucket, BucketKind::State, None).await?;

        Ok(Self { backend })
    }

    /// A bucket of this process alone, for a broker with no shared store.
    pub fn in_memory() -> Self {
        Self {
            backend: KvBackend::Memory(MemoryKv::new(BucketKind::State)),
        }
    }

    #[cfg(test)]
    pub(crate) fn memory(kv: MemoryKv) -> Self {
        Self { backend: KvBackend::Memory(kv) }
    }

    /// Holds every later call for `delay`, standing in for a slow or cut-off JetStream.
    #[cfg(feature = "fixtures")]
    pub fn set_delay(&self, delay: Duration) {
        match &self.backend {
            #[cfg(feature = "nats")]
            KvBackend::Nats(_) => panic!("only the in-process store can be slowed"),
            KvBackend::Memory(kv) => kv.set_delay(delay),
        }
    }

    /// Fails the next `count` writes as an unreachable JetStream would.
    #[cfg(feature = "fixtures")]
    pub fn fail_writes(&self, count: u32) {
        match &self.backend {
            #[cfg(feature = "nats")]
            KvBackend::Nats(_) => panic!("only the in-process store can fail on demand"),
            KvBackend::Memory(kv) => kv.fail_writes(count),
        }
    }

    pub async fn get(&self, key: &str) -> Result<Option<KvEntry>, KvError> {
        self.backend.get(key).await
    }

    /// Every live key under `prefix`, which ends in `.`, in key order.
    pub async fn scan(&self, prefix: &str) -> Result<Vec<KvEntry>, KvError> {
        self.backend.scan(prefix).await
    }

    /// Fails with `Fenced` once another owner took over the lease behind `tenure`.
    pub async fn put(&self, key: &str, value: Bytes, tenure: &Tenure) -> Result<Revision, KvError> {
        let value = Some(value);
        self.backend
            .write_fenced(key, value, Expect::Any, tenure)
            .await
    }

    /// Fails with `Fenced` as `put` does, and with `Conflict` once `expected` is stale.
    pub async fn update(
        &self,
        key: &str,
        value: Bytes,
        expected: Revision,
        tenure: &Tenure,
    ) -> Result<Revision, KvError> {
        let expect = Expect::Revision(expected);
        self.backend
            .write_fenced(key, Some(value), expect, tenure)
            .await
    }

    /// Writes every key under `tenure`, `None` deleting it; the newest revision, `None` if empty.
    pub async fn write_all(
        &self,
        writes: &[(String, Option<Bytes>)],
        tenure: &Tenure,
    ) -> Result<Option<Revision>, KvError> {
        if writes.is_empty() {
            return Ok(None);
        }

        self.backend.write_all(writes, tenure).await.map(Some)
    }

    /// `write_all` for several tenures at once, as one atomic batch: all of it lands or none.
    ///
    /// Fails with `Fenced` when any tenure was taken over, `TooManyWrites` past `BATCH_WRITES`.
    pub async fn write_grouped(
        &self,
        groups: &[WriteGroup<'_>],
    ) -> Result<Option<Revision>, KvError> {
        let groups: Vec<_> = groups
            .iter()
            .filter(|(_, writes)| !writes.is_empty())
            .copied()
            .collect();
        if groups.is_empty() {
            return Ok(None);
        }
        let count = groups.iter().map(|(_, writes)| writes.len()).sum();
        if count > BATCH_WRITES {
            return Err(KvError::TooManyWrites(count));
        }

        self.backend.write_grouped(&groups).await.map(Some)
    }

    /// Writes a delete marker; fails with `Fenced` as `put` does, `Conflict` as `update` does.
    pub async fn delete(
        &self,
        key: &str,
        expected: Option<Revision>,
        tenure: &Tenure,
    ) -> Result<Revision, KvError> {
        let expect = expected.map_or(Expect::Any, Expect::Revision);
        self.backend.write_fenced(key, None, expect, tenure).await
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

fn check_state_key(key: &str) -> Result<(), KvError> {
    check_key(key)?;
    if key.starts_with(FENCE_PREFIX) {
        return Err(KvError::Reserved(key.to_owned()));
    }

    Ok(())
}

fn is_bucket_name(bucket: &str) -> bool {
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';

    !bucket.is_empty() && bucket.chars().all(allowed)
}
