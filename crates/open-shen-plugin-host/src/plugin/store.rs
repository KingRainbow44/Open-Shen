use std::collections::HashMap;

const MAX_KEY_BYTES: usize = 128;
const MAX_VALUE_BYTES: usize = 64 * 1024;
const MAX_ROWS: usize = 10_000;

/// A plugin's process-local store, shared by its instances and gone on restart.
#[derive(Debug, Default)]
pub(crate) struct LocalStore {
    rows: HashMap<String, Vec<u8>>,
    /// Keys and values together.
    bytes: usize,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum StoreError {
    #[error("keys are at most {MAX_KEY_BYTES} bytes")]
    KeyTooLong,
    #[error("values are at most {MAX_VALUE_BYTES} bytes")]
    ValueTooLong,
    #[error("local rows")]
    Full,
    #[error("local bytes")]
    OutOfBytes,
}

impl LocalStore {
    pub(crate) fn get(&self, key: &str) -> Option<Vec<u8>> {
        self.rows.get(key).cloned()
    }

    /// None removes the row.
    ///
    /// Refused once the store would hold more than `cap` bytes of keys and values.
    pub(crate) fn set(
        &mut self,
        key: String,
        value: Option<Vec<u8>>,
        cap: usize,
    ) -> Result<(), StoreError> {
        if key.len() > MAX_KEY_BYTES {
            return Err(StoreError::KeyTooLong);
        }

        let held = self.rows.get(&key).map(|old| key.len() + old.len());
        let Some(value) = value else {
            self.rows.remove(&key);
            self.bytes -= held.unwrap_or_default();
            return Ok(());
        };
        if value.len() > MAX_VALUE_BYTES {
            return Err(StoreError::ValueTooLong);
        }
        if self.rows.len() >= MAX_ROWS && held.is_none() {
            return Err(StoreError::Full);
        }

        let bytes = self.bytes - held.unwrap_or_default() + key.len() + value.len();
        if bytes > cap {
            return Err(StoreError::OutOfBytes);
        }

        self.bytes = bytes;
        self.rows.insert(key, value);

        Ok(())
    }

    /// Writes only while the row holds `expected` (None: absent).
    ///
    /// Returns false when it doesn't.
    pub(crate) fn cas(
        &mut self,
        key: String,
        expected: Option<&[u8]>,
        value: Option<Vec<u8>>,
        cap: usize,
    ) -> Result<bool, StoreError> {
        if self.rows.get(&key).map(Vec::as_slice) != expected {
            return Ok(false);
        }

        self.set(key, value, cap)?;

        Ok(true)
    }
}

/// One plugin's rows of every world, all held to one byte cap.
#[derive(Debug, Default)]
pub(crate) struct WorldStores {
    worlds: HashMap<u64, LocalStore>,
    bytes: usize,
}

impl WorldStores {
    pub(crate) fn get(&self, world: u64, key: &str) -> Option<Vec<u8>> {
        self.worlds.get(&world)?.get(key)
    }

    pub(crate) fn set(
        &mut self,
        world: u64,
        key: String,
        value: Option<Vec<u8>>,
        cap: usize,
    ) -> Result<(), StoreError> {
        let store = self.worlds.entry(world).or_default();
        let others = self.bytes - store.bytes;
        store.set(key, value, cap.saturating_sub(others))?;
        self.bytes = others + store.bytes;

        Ok(())
    }

    /// Drops the world's rows, as the world unloads.
    pub(crate) fn forget(&mut self, world: u64) {
        if let Some(store) = self.worlds.remove(&world) {
            self.bytes -= store.bytes;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAP: usize = usize::MAX;

    #[test]
    fn a_set_row_reads_back_and_none_removes_it() {
        let mut store = LocalStore::default();
        store.set("a".into(), Some(vec![1, 2]), CAP).unwrap();
        assert_eq!(store.get("a"), Some(vec![1, 2]));

        store.set("a".into(), None, CAP).unwrap();
        assert_eq!(store.get("a"), None);
    }

    #[test]
    fn cas_writes_only_over_the_expected_value() {
        let mut store = LocalStore::default();
        assert!(store.cas("n".into(), None, Some(vec![1]), CAP).unwrap());
        assert!(!store.cas("n".into(), None, Some(vec![2]), CAP).unwrap());
        assert!(
            !store
                .cas("n".into(), Some(&[9]), Some(vec![2]), CAP)
                .unwrap()
        );
        assert!(
            store
                .cas("n".into(), Some(&[1]), Some(vec![2]), CAP)
                .unwrap()
        );
        assert_eq!(store.get("n"), Some(vec![2]));

        assert!(store.cas("n".into(), Some(&[2]), None, CAP).unwrap());
        assert_eq!(store.get("n"), None);
    }

    #[test]
    fn oversized_keys_and_values_are_refused() {
        let mut store = LocalStore::default();
        let long_key = "k".repeat(MAX_KEY_BYTES + 1);
        assert_eq!(
            store.set(long_key, Some(Vec::new()), CAP),
            Err(StoreError::KeyTooLong)
        );
        assert_eq!(
            store.set("k".into(), Some(vec![0; MAX_VALUE_BYTES + 1]), CAP),
            Err(StoreError::ValueTooLong)
        );
    }

    #[test]
    fn a_full_store_refuses_new_keys_but_updates_old_ones() {
        let mut store = LocalStore::default();
        for row in 0..MAX_ROWS {
            store.set(row.to_string(), Some(Vec::new()), CAP).unwrap();
        }
        assert_eq!(
            store.set("new".into(), Some(Vec::new()), CAP),
            Err(StoreError::Full)
        );
        assert_eq!(store.set("0".into(), Some(vec![1]), CAP), Ok(()));
    }

    #[test]
    fn a_store_refuses_bytes_past_its_cap_and_frees_them_on_removal() {
        let mut store = LocalStore::default();
        let cap = 10;

        assert_eq!(store.set("a".into(), Some(vec![0; 5]), cap), Ok(()));
        assert_eq!(
            store.set("b".into(), Some(vec![0; 5]), cap),
            Err(StoreError::OutOfBytes)
        );
        assert_eq!(store.set("a".into(), Some(vec![0; 9]), cap), Ok(()));
        store.set("a".into(), None, cap).unwrap();
        assert_eq!(store.set("b".into(), Some(vec![0; 9]), cap), Ok(()));
    }

    #[test]
    fn every_world_shares_one_cap_until_one_is_forgotten() {
        let mut worlds = WorldStores::default();
        let cap = 10;

        assert_eq!(worlds.set(1, "a".into(), Some(vec![0; 5]), cap), Ok(()));
        assert_eq!(
            worlds.set(2, "a".into(), Some(vec![0; 5]), cap),
            Err(StoreError::OutOfBytes)
        );
        worlds.forget(1);
        assert_eq!(worlds.set(2, "a".into(), Some(vec![0; 5]), cap), Ok(()));
        assert_eq!(worlds.get(2, "a"), Some(vec![0; 5]));
        assert_eq!(worlds.get(1, "a"), None);
    }
}
