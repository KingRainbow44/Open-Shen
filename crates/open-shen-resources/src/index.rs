use serde::Deserialize;

use crate::error::PackError;
use crate::json::{Presence, read_rows};
use crate::pack::PackDir;
use crate::table::{Row, Table};

const PATH_HASH_INDEX: &str = "Index/PathHash.json";

/// 64-bit path hash the client uses for config file names and excel references.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(transparent)]
pub struct PathHash(pub u64);

#[derive(Debug, Default)]
pub struct PathHashIndex {
    by_hash: Table<PathHashRow>,
}

/// One entry of `Index/PathHash.json`; its `source` field is not read.
#[derive(Debug, Deserialize)]
pub struct PathHashRow {
    pub hash: PathHash,
    pub path: String,
}

impl Row for PathHashRow {
    type Key = PathHash;
    fn key(&self) -> PathHash {
        self.hash
    }
}

impl PathHashIndex {
    /// Rejects a duplicate hash, naming `Index/PathHash.json`.
    pub fn from_rows(rows: Vec<PathHashRow>) -> Result<Self, PackError> {
        Ok(Self {
            by_hash: Table::from_rows(PATH_HASH_INDEX, rows)?,
        })
    }

    // Unused until it is settled which `ResourcePack::load` calls read the index.
    #[cfg_attr(not(test), expect(dead_code))]
    pub(crate) fn load(pack: &PackDir) -> Result<Self, PackError> {
        Self::from_rows(read_rows(pack, PATH_HASH_INDEX, Presence::Required)?)
    }

    pub fn path(&self, hash: PathHash) -> Option<&str> {
        self.by_hash.get(hash).map(|entry| entry.path.as_str())
    }

    pub fn len(&self) -> usize {
        self.by_hash.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_hash.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::config::ResourcesConfig;

    #[test]
    fn path_hash_index_resolves_a_hash_to_its_pack_path() {
        let pack = PackDir::open(&ResourcesConfig {
            path: PathBuf::from(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/pack-minimal"
            )),
        })
        .unwrap();

        let index = PathHashIndex::load(&pack).unwrap();

        assert_eq!(
            index.path(PathHash(17_000_000_000_000_000_001)),
            Some("BinOutput/_unknown/17000000000000000001.json")
        );
        assert_eq!(
            index.path(PathHash(2_499_878_023_253_964_449)),
            Some("BinOutput/Monster/ConfigMonster_Fixture.json")
        );
        assert_eq!(index.path(PathHash(1001)), None);
    }

    #[test]
    fn path_hash_index_from_rows_rejects_a_duplicate_hash() {
        let row = |hash, path: &str| PathHashRow {
            hash: PathHash(hash),
            path: path.to_owned(),
        };

        let index = PathHashIndex::from_rows(vec![row(7, "BinOutput/Gadget/A.json")]).unwrap();
        let error = PathHashIndex::from_rows(vec![
            row(7, "BinOutput/Gadget/A.json"),
            row(9, "BinOutput/Gadget/B.json"),
            row(7, "BinOutput/Gadget/C.json"),
        ])
        .unwrap_err();

        assert_eq!(index.path(PathHash(7)), Some("BinOutput/Gadget/A.json"));
        let PackError::DuplicateKey { path, row, .. } = error else {
            panic!("{error:?}");
        };
        assert_eq!((path.as_str(), row), (PATH_HASH_INDEX, 2));
    }
}
