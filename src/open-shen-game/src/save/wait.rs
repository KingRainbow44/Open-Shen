//! Players who left this server and whose last save dbgate has not acknowledged yet.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use open_shen_data::DataVersion;
use open_shen_ecs::prelude::SaveEnvelope;
use open_shen_types::{AccountId, Uid, UnixMillis};

use crate::login::LoginEpoch;

/// What a relogin loads instead of the older row dbgate may still hold.
#[derive(Clone, Debug)]
pub struct SaveWaitEntry {
    pub epoch: LoginEpoch,
    pub version: DataVersion,
    pub envelope: Arc<SaveEnvelope>,
    pub account: AccountId,
    pub created_at: UnixMillis,
}

/// Std lock, never held across an await.
#[derive(Default)]
pub struct SaveWaitCache(Mutex<HashMap<Uid, SaveWaitEntry>>);

impl SaveWaitCache {
    /// Replaces the entry, unless the one already there holds a newer version.
    pub fn insert(&self, uid: Uid, entry: SaveWaitEntry) {
        let mut entries = self.entries();
        if entries
            .get(&uid)
            .is_some_and(|held| held.version > entry.version)
        {
            return;
        }
        entries.insert(uid, entry);
    }

    pub fn get(&self, uid: Uid) -> Option<SaveWaitEntry> {
        self.entries().get(&uid).cloned()
    }

    /// Removes and returns the entry once `version` covers it; an older ack leaves it waiting.
    pub fn mark_acked(&self, uid: Uid, version: DataVersion) -> Option<SaveWaitEntry> {
        let mut entries = self.entries();
        if entries.get(&uid)?.version > version {
            return None;
        }
        entries.remove(&uid)
    }

    /// Moves the entry to `epoch`; false with no entry, which an ack may just have completed.
    pub fn set_epoch(&self, uid: Uid, epoch: LoginEpoch) -> bool {
        let mut entries = self.entries();
        let Some(entry) = entries.get_mut(&uid) else {
            return false;
        };
        entry.epoch = epoch;
        true
    }

    pub fn remove(&self, uid: Uid) -> Option<SaveWaitEntry> {
        self.entries().remove(&uid)
    }

    /// Removes the entry only while it holds `version`; a later leave's newer entry stays.
    pub fn remove_version(&self, uid: Uid, version: DataVersion) -> Option<SaveWaitEntry> {
        let mut entries = self.entries();
        if entries.get(&uid)?.version != version {
            return None;
        }
        entries.remove(&uid)
    }

    pub fn uids(&self) -> Vec<Uid> {
        self.entries().keys().copied().collect()
    }

    pub fn len(&self) -> usize {
        self.entries().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn entries(&self) -> MutexGuard<'_, HashMap<Uid, SaveWaitEntry>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UID: Uid = Uid(10001);

    fn entry(version: u32) -> SaveWaitEntry {
        SaveWaitEntry {
            epoch: LoginEpoch::new(1).unwrap(),
            version: DataVersion(version),
            envelope: Arc::default(),
            account: AccountId(1),
            created_at: UnixMillis(0),
        }
    }

    #[test]
    fn an_entry_completes_when_its_save_is_acked() {
        let cache = SaveWaitCache::default();
        cache.insert(UID, entry(3));
        let done = cache.mark_acked(UID, DataVersion(3)).unwrap();
        assert_eq!(done.version, DataVersion(3));
        assert!(cache.get(UID).is_none());
        assert!(cache.is_empty());
    }

    #[test]
    fn an_ack_for_an_older_version_does_not_complete_the_entry() {
        let cache = SaveWaitCache::default();
        cache.insert(UID, entry(3));
        assert!(cache.mark_acked(UID, DataVersion(2)).is_none());
        assert_eq!(cache.get(UID).unwrap().version, DataVersion(3));
    }

    #[test]
    fn removing_an_older_version_keeps_the_newer_entry() {
        let cache = SaveWaitCache::default();
        cache.insert(UID, entry(5));
        assert!(cache.remove_version(UID, DataVersion(4)).is_none());
        assert_eq!(cache.get(UID).unwrap().version, DataVersion(5));
        assert!(cache.remove_version(UID, DataVersion(5)).is_some());
        assert!(cache.is_empty());
    }

    #[test]
    fn set_epoch_moves_an_entry_and_never_creates_one() {
        let cache = SaveWaitCache::default();
        let epoch = LoginEpoch::new(9).unwrap();
        assert!(!cache.set_epoch(UID, epoch));
        assert!(cache.is_empty());
        cache.insert(UID, entry(3));
        assert!(cache.set_epoch(UID, epoch));
        assert_eq!(cache.get(UID).unwrap().epoch, epoch);
    }

    #[test]
    fn a_reinsert_keeps_the_newer_versions() {
        let cache = SaveWaitCache::default();
        cache.insert(UID, entry(5));
        cache.insert(UID, entry(4));
        assert_eq!(cache.get(UID).unwrap().version, DataVersion(5));
        cache.insert(UID, entry(6));
        assert_eq!(cache.get(UID).unwrap().version, DataVersion(6));
        assert_eq!(cache.uids(), [UID]);
    }
}
