use std::collections::HashMap;

const MAX_KEY_BYTES: usize = 128;
const MAX_VALUE_BYTES: usize = 64 * 1024;
const MAX_ROWS: usize = 10_000;

/// A plugin's process-local store, shared by its instances and gone on restart.
#[derive(Debug, Default)]
pub(crate) struct LocalStore {
    rows: HashMap<String, Vec<u8>>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum StoreError {
    #[error("keys are at most {MAX_KEY_BYTES} bytes")]
    KeyTooLong,
    #[error("values are at most {MAX_VALUE_BYTES} bytes")]
    ValueTooLong,
    #[error("local rows")]
    Full,
}

impl LocalStore {
    pub(crate) fn get(&self, key: &str) -> Option<Vec<u8>> {
        self.rows.get(key).cloned()
    }

    /// None removes the row.
    pub(crate) fn set(&mut self, key: String, value: Option<Vec<u8>>) -> Result<(), StoreError> {
        if key.len() > MAX_KEY_BYTES {
            return Err(StoreError::KeyTooLong);
        }

        let Some(value) = value else {
            self.rows.remove(&key);
            return Ok(());
        };
        if value.len() > MAX_VALUE_BYTES {
            return Err(StoreError::ValueTooLong);
        }
        if self.rows.len() >= MAX_ROWS && !self.rows.contains_key(&key) {
            return Err(StoreError::Full);
        }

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
    ) -> Result<bool, StoreError> {
        if self.rows.get(&key).map(Vec::as_slice) != expected {
            return Ok(false);
        }

        self.set(key, value)?;

        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_row_reads_back_and_none_removes_it() {
        let mut store = LocalStore::default();
        store.set("a".into(), Some(vec![1, 2])).unwrap();
        assert_eq!(store.get("a"), Some(vec![1, 2]));

        store.set("a".into(), None).unwrap();
        assert_eq!(store.get("a"), None);
    }

    #[test]
    fn cas_writes_only_over_the_expected_value() {
        let mut store = LocalStore::default();
        assert!(store.cas("n".into(), None, Some(vec![1])).unwrap());
        assert!(!store.cas("n".into(), None, Some(vec![2])).unwrap());
        assert!(!store.cas("n".into(), Some(&[9]), Some(vec![2])).unwrap());
        assert!(store.cas("n".into(), Some(&[1]), Some(vec![2])).unwrap());
        assert_eq!(store.get("n"), Some(vec![2]));

        assert!(store.cas("n".into(), Some(&[2]), None).unwrap());
        assert_eq!(store.get("n"), None);
    }

    #[test]
    fn oversized_keys_and_values_are_refused() {
        let mut store = LocalStore::default();
        let long_key = "k".repeat(MAX_KEY_BYTES + 1);
        assert_eq!(
            store.set(long_key, Some(Vec::new())),
            Err(StoreError::KeyTooLong)
        );
        assert_eq!(
            store.set("k".into(), Some(vec![0; MAX_VALUE_BYTES + 1])),
            Err(StoreError::ValueTooLong)
        );
    }

    #[test]
    fn a_full_store_refuses_new_keys_but_updates_old_ones() {
        let mut store = LocalStore::default();
        for row in 0..MAX_ROWS {
            store.set(row.to_string(), Some(Vec::new())).unwrap();
        }
        assert_eq!(
            store.set("new".into(), Some(Vec::new())),
            Err(StoreError::Full)
        );
        assert_eq!(store.set("0".into(), Some(vec![1])), Ok(()));
    }
}
