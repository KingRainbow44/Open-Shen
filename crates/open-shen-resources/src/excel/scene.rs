use open_shen_types::SceneId;
use serde::Deserialize;

use crate::table::Row;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SceneRow {
    pub id: SceneId,
}

impl Row for SceneRow {
    type Key = SceneId;
    fn key(&self) -> SceneId {
        self.id
    }
}
