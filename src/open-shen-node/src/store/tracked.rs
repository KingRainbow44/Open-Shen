use std::collections::HashMap;
use std::collections::hash_map::{Iter, Values};
use std::hash::Hash;
use std::ops::Index;
use std::sync::atomic::{AtomicU64, Ordering};

/// Orders every first change since a flush, across all maps, so writes go out in that order.
static CHANGES: AtomicU64 = AtomicU64::new(0);

/// The number of the newest change; a message's changes all lie at or below it once handled.
pub(crate) fn last_change() -> u64 {
    CHANGES.load(Ordering::Relaxed)
}

/// Remembers when `key` first changed since the last flush.
pub(crate) fn mark<K: Eq + Hash>(changed: &mut HashMap<K, u64>, key: K) {
    changed
        .entry(key)
        .or_insert_with(|| CHANGES.fetch_add(1, Ordering::Relaxed) + 1);
}

/// A map that remembers every key written since the last `take_changed`, so only those persist.
pub(crate) struct Tracked<K, V> {
    map: HashMap<K, V>,
    changed: HashMap<K, u64>,
}

impl<K, V> Default for Tracked<K, V> {
    fn default() -> Self {
        Self { map: HashMap::new(), changed: HashMap::new() }
    }
}

impl<K: Copy + Eq + Hash, V> Tracked<K, V> {
    /// Adds an entry read from the store, so it isn't marked changed.
    pub(crate) fn insert_stored(&mut self, key: K, value: V) {
        self.map.insert(key, value);
    }

    /// Drops every entry `gone` names, changed or not, so no flush writes or deletes it.
    pub(crate) fn forget(&mut self, gone: impl Fn(&K) -> bool) {
        self.map.retain(|key, _| !gone(key));
        self.changed.retain(|key, _| !gone(key));
    }

    pub(crate) fn get(&self, key: &K) -> Option<&V> {
        self.map.get(key)
    }

    pub(crate) fn contains_key(&self, key: &K) -> bool {
        self.map.contains_key(key)
    }

    pub(crate) fn len(&self) -> usize {
        self.map.len()
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub(crate) fn iter(&self) -> Iter<'_, K, V> {
        self.map.iter()
    }

    pub(crate) fn values(&self) -> Values<'_, K, V> {
        self.map.values()
    }

    /// Marks the key changed even when the caller writes nothing.
    pub(crate) fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        let value = self.map.get_mut(key)?;
        mark(&mut self.changed, *key);

        Some(value)
    }

    pub(crate) fn insert(&mut self, key: K, value: V) -> Option<V> {
        mark(&mut self.changed, key);
        self.map.insert(key, value)
    }

    pub(crate) fn remove(&mut self, key: &K) -> Option<V> {
        let removed = self.map.remove(key)?;
        mark(&mut self.changed, *key);

        Some(removed)
    }

    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&K, &mut V) -> bool) {
        let changed = &mut self.changed;
        self.map.retain(|key, value| {
            let kept = keep(key, value);
            if !kept {
                mark(changed, *key);
            }

            kept
        });
    }

    /// Each key with the number of its first change.
    pub(crate) fn take_changed(&mut self) -> HashMap<K, u64> {
        std::mem::take(&mut self.changed)
    }
}

impl<K: Eq + Hash, V> Index<&K> for Tracked<K, V> {
    type Output = V;

    fn index(&self, key: &K) -> &V {
        &self.map[key]
    }
}
