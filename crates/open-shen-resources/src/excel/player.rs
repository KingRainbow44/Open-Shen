use serde::Deserialize;

use crate::table::Row;

/// `exp` is what level `level` needs to reach the next; the last level carries none.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlayerLevelRow {
    pub level: u32,
    pub exp: u32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OpenStateRow {
    pub id: u32,
}

impl Row for PlayerLevelRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.level
    }
}

impl Row for OpenStateRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}
