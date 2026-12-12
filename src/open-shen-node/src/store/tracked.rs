use std::collections::hash_map::{Iter, Values};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::ops::Index;

/// A map that remembers every key written since the last `take_changed`, so only those persist.
pub(crate) struct Tracked<K, V> {
    map: HashMap<K, V>,
    changed: HashSet<K>,
}

impl<K, V> Default for Tracked<K, V> {
    fn default() -> Self {
        Self { map: HashMap::new(), changed: HashSet::new() }
    }
}

impl<K: Copy + Eq + Hash, V> Tracked<K, V> {
    /// Fills the map from the store, so nothing is marked changed.
    pub(crate) fn restored(entries: impl IntoIterator<Item = (K, V)>) -> Self {
        Self {
            map: entries.into_iter().collect(),
            changed: HashSet::new(),
        }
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
        self.changed.insert(*key);

        Some(value)
    }

    pub(crate) fn insert(&mut self, key: K, value: V) -> Option<V> {
        self.changed.insert(key);
        self.map.insert(key, value)
    }

    pub(crate) fn remove(&mut self, key: &K) -> Option<V> {
        let removed = self.map.remove(key)?;
        self.changed.insert(*key);

        Some(removed)
    }

    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&K, &mut V) -> bool) {
        let changed = &mut self.changed;
        self.map.retain(|key, value| {
            let kept = keep(key, value);
            if !kept {
                changed.insert(*key);
            }

            kept
        });
    }

    pub(crate) fn take_changed(&mut self) -> HashSet<K> {
        std::mem::take(&mut self.changed)
    }
}

impl<K: Eq + Hash, V> Index<&K> for Tracked<K, V> {
    type Output = V;

    fn index(&self, key: &K) -> &V {
        &self.map[key]
    }
}
