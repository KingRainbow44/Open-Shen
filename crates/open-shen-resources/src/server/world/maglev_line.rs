use open_shen_types::SceneId;
use serde::Deserialize;

use crate::table::Row;

/// `{"id": 360100018, "sceneId": 3}`: a level curve of the maglev that players may ride.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MaglevLineRow {
    /// The curve's id.
    pub id: u32,
    pub scene_id: SceneId,
}

impl Row for MaglevLineRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}
