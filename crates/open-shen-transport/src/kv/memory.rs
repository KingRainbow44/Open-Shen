use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use tokio::time::Instant;

use crate::kv::{KvEntry, KvError, Revision};

/// The all-in-one's bucket, held by its `InProcessBus`.
#[derive(Clone, Default)]
pub struct MemoryKv {
    bucket: Arc<Mutex<Bucket>>,
}

#[derive(Default)]
struct Bucket {
    entries: BTreeMap<String, Stored>,
    last: u64,
    ttl: Option<Duration>,
}

struct Stored {
    value: Bytes,
    revision: Revision,
    expires: Option<Instant>,
}

impl MemoryKv {
    fn bucket(&self) -> MutexGuard<'_, Bucket> {
        self.bucket.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn set_ttl(&self, ttl: Option<Duration>) {
        self.bucket().ttl = ttl;
    }

    pub(crate) fn ttl(&self) -> Option<Duration> {
        self.bucket().ttl
    }

    pub(crate) fn get(&self, key: &str) -> Option<KvEntry> {
        let mut bucket = self.bucket();
        let stored = bucket.live(key)?;

        Some(stored.entry(key))
    }

    pub(crate) fn create(&self, key: &str, value: Bytes) -> Result<Revision, KvError> {
        let mut bucket = self.bucket();
        if bucket.live(key).is_some() {
            return Err(KvError::Exists);
        }

        Ok(bucket.write(key, value))
    }

    pub(crate) fn update(
        &self,
        key: &str,
        value: Bytes,
        expected: Revision,
    ) -> Result<Revision, KvError> {
        let mut bucket = self.bucket();
        let current = bucket.live(key).map(|stored| stored.revision);
        if current != Some(expected) {
            return Err(KvError::Conflict);
        }

        Ok(bucket.write(key, value))
    }

    pub(crate) fn delete(&self, key: &str, expected: Option<Revision>) -> Result<(), KvError> {
        let mut bucket = self.bucket();
        let current = bucket.live(key).map(|stored| stored.revision);
        if expected.is_some_and(|expected| current != Some(expected)) {
            return Err(KvError::Conflict);
        }

        bucket.entries.remove(key);

        Ok(())
    }

    pub(crate) fn scan(&self, prefix: &str) -> Vec<KvEntry> {
        let mut bucket = self.bucket();
        let now = Instant::now();
        bucket.entries.retain(|_, stored| !stored.expired(now));

        let under = bucket.entries.range(prefix.to_owned()..);
        under
            .take_while(|(key, _)| key.starts_with(prefix))
            .map(|(key, stored)| stored.entry(key))
            .collect()
    }
}

impl Bucket {
    /// Drops the key first when it has expired.
    fn live(&mut self, key: &str) -> Option<&Stored> {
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

    fn write(&mut self, key: &str, value: Bytes) -> Revision {
        self.last += 1;
        let revision = Revision::from_sequence(self.last);
        let expires = self.ttl.map(|ttl| Instant::now() + ttl);
        self.entries
            .insert(key.to_owned(), Stored { value, revision, expires });

        revision
    }
}

impl Stored {
    fn expired(&self, now: Instant) -> bool {
        self.expires.is_some_and(|expires| expires <= now)
    }

    fn entry(&self, key: &str) -> KvEntry {
        KvEntry {
            key: key.to_owned(),
            value: self.value.clone(),
            revision: self.revision,
        }
    }
}
