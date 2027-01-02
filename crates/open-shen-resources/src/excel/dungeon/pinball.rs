use open_shen_types::DungeonId;
use serde::Deserialize;

use crate::table::Row;

/// `ActivityBirdPinBallLevelExcelConfigData`: a level of the bird pinball and its dungeon.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PinballLevelRow {
    #[serde(rename = "levelID")]
    pub level_id: u32,
    pub dungeon_id: DungeonId,
}

impl Row for PinballLevelRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.level_id
    }
}
