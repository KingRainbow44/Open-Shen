use std::fmt::Debug;

use tracing::warn;

use crate::error::PackError;

pub trait Row {
    type Key: Copy + Ord + Debug + Default;
    /// True for tables where key 0 is a real row.
    ///
    /// `Table::from_rows` then keeps it.
    const ZERO_KEY_VALID: bool = false;
    fn key(&self) -> Self::Key;
}

/// Rows sorted by key.
///
/// Lookup is a binary search, no hash map, no global.
#[derive(Debug)]
pub struct Table<R: Row> {
    rows: Box<[R]>,
}

impl<R: Row> Table<R> {
    /// Sorts, drops key-0 rows, rejects duplicate keys.
    ///
    /// `row` in errors is the 0-based array index.
    pub fn from_rows(path: &str, rows: Vec<R>) -> Result<Self, PackError> {
        let mut indexed: Vec<(usize, R)> = rows.into_iter().enumerate().collect();
        indexed.retain(|(index, row)| keeps(path, *index, row));
        indexed.sort_by_key(|(_, row)| row.key());
        if let Some(pair) = indexed
            .windows(2)
            .find(|pair| pair[0].1.key() == pair[1].1.key())
        {
            let (row, duplicate) = &pair[1];
            return Err(PackError::DuplicateKey {
                path: path.to_owned(),
                row: *row,
                key: format!("{:?}", duplicate.key()),
            });
        }

        Ok(Self {
            rows: indexed.into_iter().map(|(_, row)| row).collect(),
        })
    }

    pub fn get(&self, key: R::Key) -> Option<&R> {
        let index = self.rows.binary_search_by_key(&key, R::key).ok()?;
        Some(&self.rows[index])
    }

    pub fn contains(&self, key: R::Key) -> bool {
        self.get(key).is_some()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, R> {
        self.rows.iter()
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

impl<R: Row> Default for Table<R> {
    fn default() -> Self {
        Self { rows: Box::default() }
    }
}

fn keeps<R: Row>(path: &str, index: usize, row: &R) -> bool {
    if R::ZERO_KEY_VALID || row.key() != R::Key::default() {
        return true;
    }
    warn!("{path}: row {index}: key {:?} dropped", row.key());

    false
}

/// Several rows per key (promote levels of one promote id), each group kept in file order.
#[derive(Debug)]
pub struct MultiTable<R: Row> {
    rows: Box<[R]>,
}

impl<R: Row> MultiTable<R> {
    /// Drops key-0 rows unless `R::ZERO_KEY_VALID`, like `Table::from_rows`.
    pub fn from_rows(path: &str, rows: Vec<R>) -> Self {
        let mut rows: Vec<R> = rows
            .into_iter()
            .enumerate()
            .filter(|(index, row)| keeps(path, *index, row))
            .map(|(_, row)| row)
            .collect();
        rows.sort_by_key(R::key);

        Self { rows: rows.into() }
    }

    pub fn get(&self, key: R::Key) -> &[R] {
        let start = self.rows.partition_point(|row| row.key() < key);
        let end = start + self.rows[start..].partition_point(|row| row.key() == key);

        &self.rows[start..end]
    }

    pub fn iter(&self) -> std::slice::Iter<'_, R> {
        self.rows.iter()
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

impl<R: Row> Default for MultiTable<R> {
    fn default() -> Self {
        Self { rows: Box::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct Item {
        id: u32,
        name: &'static str,
    }

    impl Row for Item {
        type Key = u32;
        fn key(&self) -> u32 {
            self.id
        }
    }

    #[derive(Debug, PartialEq)]
    struct Goal {
        id: u32,
    }

    impl Row for Goal {
        type Key = u32;
        const ZERO_KEY_VALID: bool = true;
        fn key(&self) -> u32 {
            self.id
        }
    }

    fn item(id: u32, name: &'static str) -> Item {
        Item { id, name }
    }

    #[test]
    fn table_lookup_finds_every_row_by_key() {
        let ids = [7, 3, 11, 1, 5];
        let rows = ids.iter().map(|&id| item(id, "x")).collect();

        let table = Table::from_rows("Items.json", rows).unwrap();

        assert_eq!(table.len(), ids.len());
        for id in ids {
            assert_eq!(table.get(id).map(|row| row.id), Some(id));
            assert!(table.contains(id));
        }

        assert!(table.get(4).is_none());

        let sorted: Vec<u32> = table.iter().map(|row| row.id).collect();
        assert_eq!(sorted, [1, 3, 5, 7, 11]);
    }

    #[test]
    fn table_from_rows_rejects_a_duplicate_key_naming_file_and_row() {
        let rows = vec![item(4, "a"), item(2, "b"), item(4, "c")];

        let error = Table::from_rows("ExcelBinOutput/Items.json", rows).unwrap_err();

        assert_eq!(
            error.to_string(),
            "ExcelBinOutput/Items.json: row 2: duplicate key 4"
        );
    }

    #[test]
    fn a_row_with_key_zero_is_dropped_with_a_warning() {
        let rows = vec![item(0, "zero"), item(1, "one")];

        let table = Table::from_rows("Items.json", rows).unwrap();

        assert_eq!(table.iter().collect::<Vec<_>>(), [&item(1, "one")]);
    }

    #[test]
    fn a_table_that_allows_key_zero_keeps_its_first_row() {
        let table = Table::from_rows("Goals.json", vec![Goal { id: 0 }, Goal { id: 1 }]).unwrap();

        assert_eq!(table.get(0), Some(&Goal { id: 0 }));
        assert_eq!(table.len(), 2);
    }

    #[test]
    fn a_multi_table_row_with_key_zero_is_dropped_with_a_warning() {
        let rows = vec![item(0, "zero"), item(1, "one")];

        let table = MultiTable::from_rows("Items.json", rows);

        assert!(table.get(0).is_empty());
        assert_eq!(table.iter().collect::<Vec<_>>(), [&item(1, "one")]);
    }

    #[test]
    fn multi_table_returns_rows_of_one_key_in_file_order() {
        let rows = vec![
            item(2, "first"),
            item(1, "other"),
            item(2, "second"),
            item(3, "last"),
            item(2, "third"),
        ];

        let table = MultiTable::from_rows("Items.json", rows);

        let names: Vec<&str> = table.get(2).iter().map(|row| row.name).collect();
        assert_eq!(names, ["first", "second", "third"]);
        assert_eq!(table.get(1), [item(1, "other")]);
        assert!(table.get(9).is_empty());
    }
}
