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

#[derive(Debug)]
pub struct PathHashIndex {
    by_hash: Table<PathHashEntry>,
}

#[derive(Debug, Deserialize)]
struct PathHashEntry {
    hash: PathHash,
    path: String,
}

impl Row for PathHashEntry {
    type Key = PathHash;
    fn key(&self) -> PathHash {
        self.hash
    }
}

impl PathHashIndex {
    // Nothing loads the index until `ResourcePack` has a slot for it.
    #[cfg_attr(not(test), expect(dead_code))]
    pub(crate) fn load(pack: &PackDir) -> Result<Self, PackError> {
        let rows = read_rows(pack, PATH_HASH_INDEX, Presence::Required)?;
        Ok(Self {
            by_hash: Table::from_rows(PATH_HASH_INDEX, rows)?,
        })
    }

    pub fn path(&self, hash: PathHash) -> Option<&str> {
        self.by_hash.get(hash).map(|entry| entry.path.as_str())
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
            Some("BinOutput/Avatar/ConfigAvatar_Fixture.json")
        );
        assert_eq!(
            index.path(PathHash(1001)),
            Some("BinOutput/Monster/ConfigMonster_Fixture.json")
        );
        assert_eq!(index.path(PathHash(1002)), None);
    }
}
