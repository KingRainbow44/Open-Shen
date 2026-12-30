use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use tokio::time::Instant;

use crate::kv::{BucketKind, DELETE_MARKER_TTL, Expect, KvEntry, KvError, Revision};

/// Every this many writes, one drops every expired key, so keys nobody touches again don't pile up.
const EXPIRE_EVERY: u64 = 1024;

/// The all-in-one's bucket, held by its `InProcessBus`.
#[derive(Clone)]
pub struct MemoryKv {
    bucket: Arc<Mutex<Bucket>>,
    kind: BucketKind,
}

#[derive(Default)]
struct Bucket {
    entries: BTreeMap<String, Stored>,
    last: u64,
    #[cfg(any(test, feature = "fixtures"))]
    delay: Duration,
    #[cfg(test)]
    answer_delay: Duration,
    #[cfg(feature = "fixtures")]
    failing_writes: u32,
}

/// A `None` value is a delete marker, kept until it expires as JetStream keeps it.
struct Stored {
    value: Option<Bytes>,
    revision: Revision,
    expires: Option<Instant>,
}

impl MemoryKv {
    pub(crate) fn new(kind: BucketKind) -> Self {
        Self { bucket: Arc::default(), kind }
    }

    pub(crate) fn kind(&self) -> BucketKind {
        self.kind
    }

    fn bucket(&self) -> MutexGuard<'_, Bucket> {
        self.bucket.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn ttl(&self) -> Option<Duration> {
        self.kind.ttl()
    }

    /// A state bucket's delete markers expire, as JetStream's per-message ttl drops them.
    fn ttl_of(&self, value: Option<&Bytes>) -> Option<Duration> {
        match (self.kind, value) {
            (BucketKind::State, None) => Some(DELETE_MARKER_TTL),
            _ => self.ttl(),
        }
    }

    /// Holds every later call for `delay`, standing in for a slow or cut-off JetStream.
    #[cfg(any(test, feature = "fixtures"))]
    pub(crate) fn set_delay(&self, delay: Duration) {
        self.bucket().delay = delay;
    }

    /// Lands every later update at once, but answers it only after `delay`.
    #[cfg(test)]
    pub(crate) fn set_answer_delay(&self, delay: Duration) {
        self.bucket().answer_delay = delay;
    }

    /// Fails the next `count` writes as an unreachable JetStream would.
    #[cfg(feature = "fixtures")]
    pub(crate) fn fail_writes(&self, count: u32) {
        self.bucket().failing_writes = count;
    }

    fn injected_failure(&self) -> Result<(), KvError> {
        #[cfg(feature = "fixtures")]
        {
            let mut bucket = self.bucket();
            if bucket.failing_writes > 0 {
                bucket.failing_writes -= 1;
                return Err(KvError::Nats("injected write failure".into()));
            }
        }

        Ok(())
    }

    async fn settle(&self) {
        #[cfg(any(test, feature = "fixtures"))]
        {
            let delay = self.bucket().delay;
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
        }
    }

    pub(crate) async fn get(&self, key: &str) -> Result<Option<KvEntry>, KvError> {
        self.settle().await;
        let mut bucket = self.bucket();

        Ok(bucket.last_write(key).and_then(|stored| stored.entry(key)))
    }

    pub(crate) async fn create(&self, key: &str, value: Bytes) -> Result<Revision, KvError> {
        self.settle().await;
        let mut bucket = self.bucket();
        if bucket
            .last_write(key)
            .is_some_and(|stored| stored.value.is_some())
        {
            return Err(KvError::Exists);
        }

        Ok(bucket.write(key, Some(value), self.ttl()))
    }

    pub(crate) async fn update(
        &self,
        key: &str,
        value: Bytes,
        expected: Revision,
    ) -> Result<Revision, KvError> {
        self.settle().await;
        let updated = {
            let mut bucket = self.bucket();
            if bucket.revision(key) != Some(expected) {
                return Err(KvError::Conflict);
            }

            bucket.write(key, Some(value), self.ttl())
        };

        #[cfg(test)]
        {
            let delay = self.bucket().answer_delay;
            tokio::time::sleep(delay).await;
        }

        Ok(updated)
    }

    pub(crate) async fn delete(
        &self,
        key: &str,
        expected: Option<Revision>,
    ) -> Result<Revision, KvError> {
        self.settle().await;
        let mut bucket = self.bucket();
        if expected.is_some_and(|expected| bucket.revision(key) != Some(expected)) {
            return Err(KvError::Conflict);
        }

        Ok(bucket.write(key, None, self.ttl()))
    }

    /// An unfenced write only comes from the all-in-one's local tenure.
    pub(crate) async fn write_fenced(
        &self,
        key: &str,
        value: Option<Bytes>,
        expect: Expect,
        fence: Option<(&str, Revision)>,
    ) -> Result<Revision, KvError> {
        self.settle().await;
        self.injected_failure()?;
        let mut bucket = self.bucket();
        if let Some((fence_key, held)) = fence
            && bucket.revision(fence_key) != Some(held)
        {
            return Err(KvError::Fenced);
        }
        if let Expect::Revision(expected) = expect
            && bucket.revision(key) != Some(expected)
        {
            return Err(KvError::Conflict);
        }

        let ttl = self.ttl_of(value.as_ref());
        Ok(bucket.write(key, value, ttl))
    }

    /// Writes nothing unless every fence still holds.
    pub(crate) async fn write_all(
        &self,
        writes: &[(String, Option<Bytes>)],
        fences: &[(&str, Revision)],
    ) -> Result<Revision, KvError> {
        self.settle().await;
        self.injected_failure()?;
        let mut bucket = self.bucket();
        if fences
            .iter()
            .any(|(fence_key, held)| bucket.revision(fence_key) != Some(*held))
        {
            return Err(KvError::Fenced);
        }

        let mut newest = None;
        for (key, value) in writes {
            let ttl = self.ttl_of(value.as_ref());
            newest = Some(bucket.write(key, value.clone(), ttl));
        }

        Ok(newest.expect("write_all is never called empty"))
    }

    pub(crate) async fn scan(&self, prefix: &str) -> Result<Vec<KvEntry>, KvError> {
        self.settle().await;
        let mut bucket = self.bucket();
        let now = Instant::now();
        bucket.entries.retain(|_, stored| !stored.expired(now));

        let under = bucket.entries.range(prefix.to_owned()..);
        let entries = under
            .take_while(|(key, _)| key.starts_with(prefix))
            .filter_map(|(key, stored)| stored.entry(key))
            .collect();

        Ok(entries)
    }
}

impl Bucket {
    /// The key's newest write, a delete marker included; drops it first once expired.
    fn last_write(&mut self, key: &str) -> Option<&Stored> {
        let now = Instant::now();
        if self
            .entries
            .get(key)
            .is_some_and(|stored| stored.expired(now))
        {
            self.entries.remove(key);
        }

        self.entries.get(key)
    }

    fn revision(&mut self, key: &str) -> Option<Revision> {
        self.last_write(key).map(|stored| stored.revision)
    }

    fn write(&mut self, key: &str, value: Option<Bytes>, ttl: Option<Duration>) -> Revision {
        self.last += 1;
        let now = Instant::now();
        if self.last.is_multiple_of(EXPIRE_EVERY) {
            self.entries.retain(|_, stored| !stored.expired(now));
        }

        let revision = Revision::from_sequence(self.last);
        let expires = ttl.map(|ttl| now + ttl);
        self.entries
            .insert(key.to_owned(), Stored { value, revision, expires });

        revision
    }
}

impl Stored {
    fn expired(&self, now: Instant) -> bool {
        self.expires.is_some_and(|expires| expires <= now)
    }

    fn entry(&self, key: &str) -> Option<KvEntry> {
        let value = self.value.clone()?;

        Some(KvEntry {
            key: key.to_owned(),
            value,
            revision: self.revision,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn expired_keys_nobody_touches_again_are_dropped() {
        let ttl = Duration::from_secs(60);
        let kv = MemoryKv::new(BucketKind::Plain(Some(ttl)));
        for key in 0..EXPIRE_EVERY {
            kv.create(&format!("old.{key}"), Bytes::new())
                .await
                .unwrap();
        }

        tokio::time::advance(ttl).await;
        for key in 0..EXPIRE_EVERY {
            kv.create(&format!("new.{key}"), Bytes::new())
                .await
                .unwrap();
        }

        assert_eq!(kv.bucket().entries.len() as u64, EXPIRE_EVERY);
    }
}
