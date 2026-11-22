//! Players who left this server and whose last save dbgate has not acknowledged yet.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use open_shen_data::DataVersion;
use open_shen_ecs::prelude::SaveEnvelope;
use open_shen_types::{AccountId, BlockId, Uid, UnixMillis};

use super::envelope::BlockGroups;
use super::queue::AggregateKey;
use crate::login::LoginEpoch;

/// What a relogin loads instead of the older row dbgate may still hold.
#[derive(Clone, Debug)]
pub struct SaveWaitEntry {
    pub epoch: LoginEpoch,
    pub version: DataVersion,
    /// `None` when only block saves were left waiting; a relogin reads the player from dbgate.
    pub envelope: Option<Arc<SaveEnvelope>>,
    pub account: AccountId,
    pub created_at: UnixMillis,
    /// Official `block_info_map`: the owner's blocks, each acked or still saving.
    pub blocks: BTreeMap<BlockId, WaitingBlock>,
    pub coverage: BlockCoverage,
    /// The player save at `version` is acknowledged; the entry waits on `blocks` alone.
    pub player_acked: bool,
}

#[derive(Clone, Debug)]
pub struct WaitingBlock {
    pub version: DataVersion,
    pub groups: Arc<BlockGroups>,
    /// Its save at `version` landed; another game may load the row from dbgate.
    pub acked: bool,
}

/// Which of the owner's blocks `SaveWaitEntry::blocks` holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockCoverage {
    /// Every block its world held at the leave, so a relogin asks dbgate for none.
    Every,
    /// Only the saves still queued, laid over dbgate's rows: no world store was at hand.
    Unacked,
}

/// Std lock, never held across an await.
#[derive(Default)]
pub struct SaveWaitCache(Mutex<HashMap<Uid, SaveWaitEntry>>);

impl SaveWaitCache {
    /// Replaces the entry, unless the one already there holds a newer version; blocks merge.
    pub fn insert(&self, uid: Uid, mut entry: SaveWaitEntry) {
        let mut entries = self.entries();
        if let Some(held) = entries.get(&uid) {
            if held.version > entry.version {
                return;
            }
            for (block, waiting) in &held.blocks {
                let newer = entry
                    .blocks
                    .get(block)
                    .is_none_or(|ours| ours.version < waiting.version);
                if newer {
                    entry.blocks.insert(*block, waiting.clone());
                }
            }
        }

        entries.insert(uid, entry);
    }

    pub fn get(&self, uid: Uid) -> Option<SaveWaitEntry> {
        self.entries().get(&uid).cloned()
    }

    /// Removes and returns the entry once acks cover its player and every block in it.
    pub fn mark_acked(&self, key: AggregateKey, version: DataVersion) -> Option<SaveWaitEntry> {
        let mut entries = self.entries();
        let uid = key.uid();
        let entry = entries.get_mut(&uid)?;

        match key {
            AggregateKey::Player(_) if entry.version <= version => entry.player_acked = true,
            AggregateKey::Player(_) | AggregateKey::Home(_) => {}
            AggregateKey::Block(_, block) => {
                if let Some(waiting) = entry.blocks.get_mut(&block)
                    && waiting.version <= version
                {
                    waiting.acked = true;
                }
            }
        }
        if !entry.player_acked || entry.blocks.values().any(|waiting| !waiting.acked) {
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
            envelope: Some(Arc::default()),
            account: AccountId(1),
            created_at: UnixMillis(0),
            blocks: BTreeMap::new(),
            coverage: BlockCoverage::Every,
            player_acked: false,
        }
    }

    fn waiting(version: u32) -> WaitingBlock {
        WaitingBlock {
            version: DataVersion(version),
            groups: Arc::default(),
            acked: false,
        }
    }

    fn player(version: u32) -> (AggregateKey, DataVersion) {
        (AggregateKey::Player(UID), DataVersion(version))
    }

    fn block(id: u32, version: u32) -> (AggregateKey, DataVersion) {
        (AggregateKey::Block(UID, BlockId(id)), DataVersion(version))
    }

    #[test]
    fn an_entry_completes_when_its_save_is_acked() {
        let cache = SaveWaitCache::default();
        cache.insert(UID, entry(3));
        let done = cache
            .mark_acked(AggregateKey::Player(UID), DataVersion(3))
            .unwrap();
        assert_eq!(done.version, DataVersion(3));
        assert!(cache.get(UID).is_none());
        assert!(cache.is_empty());
    }

    #[test]
    fn an_ack_for_an_older_version_does_not_complete_the_entry() {
        let cache = SaveWaitCache::default();
        cache.insert(UID, entry(3));
        assert!(
            cache
                .mark_acked(AggregateKey::Player(UID), DataVersion(2))
                .is_none()
        );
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

    #[test]
    fn an_entry_completes_only_when_its_player_and_blocks_are_acked() {
        let cache = SaveWaitCache::default();
        let mut waiting_entry = entry(3);
        waiting_entry.blocks = BTreeMap::from([(BlockId(1), waiting(2)), (BlockId(4), waiting(1))]);
        cache.insert(UID, waiting_entry);
        let (key, version) = player(3);
        assert!(cache.mark_acked(key, version).is_none());
        let (key, version) = block(1, 2);
        assert!(cache.mark_acked(key, version).is_none());
        let (key, version) = block(4, 1);
        let done = cache.mark_acked(key, version).unwrap();
        assert!(done.blocks.values().all(|waiting| waiting.acked));
        assert!(cache.is_empty());
    }

    #[test]
    fn blocks_acked_before_the_leave_hold_nothing_back() {
        let cache = SaveWaitCache::default();
        let mut waiting_entry = entry(3);
        let clean = WaitingBlock {
            acked: true,
            ..waiting(2)
        };
        waiting_entry.blocks = BTreeMap::from([(BlockId(1), clean)]);
        cache.insert(UID, waiting_entry);
        let (key, version) = player(3);
        assert!(cache.mark_acked(key, version).is_some());
    }

    #[test]
    fn an_older_block_ack_leaves_the_block_waiting() {
        let cache = SaveWaitCache::default();
        let mut waiting_entry = entry(3);
        waiting_entry.blocks = BTreeMap::from([(BlockId(1), waiting(5))]);
        cache.insert(UID, waiting_entry);
        let (key, version) = player(3);
        cache.mark_acked(key, version);
        let (key, version) = block(1, 4);
        assert!(cache.mark_acked(key, version).is_none());
        assert_eq!(
            cache.get(UID).unwrap().blocks[&BlockId(1)].version,
            DataVersion(5)
        );
    }

    #[test]
    fn a_reinsert_keeps_the_blocks_still_waiting_from_the_older_entry() {
        let cache = SaveWaitCache::default();
        let mut older = entry(3);
        older.blocks = BTreeMap::from([(BlockId(1), waiting(2)), (BlockId(2), waiting(6))]);
        cache.insert(UID, older);
        let mut newer = entry(4);
        newer.blocks = BTreeMap::from([(BlockId(1), waiting(3)), (BlockId(2), waiting(5))]);
        cache.insert(UID, newer);
        let held = cache.get(UID).unwrap();
        let versions: Vec<(u32, u32)> = held
            .blocks
            .iter()
            .map(|(block, waiting)| (block.0, waiting.version.0))
            .collect();
        assert_eq!(versions, [(1, 3), (2, 6)]);
    }
}
