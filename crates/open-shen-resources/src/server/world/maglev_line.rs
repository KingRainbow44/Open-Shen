use open_shen_types::SceneId;
use serde::Deserialize;

use crate::table::Row;

/// `{"id": 360100018, "sceneId": 3}`: a level curve of the maglev that players may ride.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MaglevLineRow {
    /// The curve's id, which another scene can use too.
    pub id: u32,
    pub scene_id: SceneId,
}

impl Row for MaglevLineRow {
    type Key = (SceneId, u32);
    fn key(&self) -> Self::Key {
        (self.scene_id, self.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Table;

    #[test]
    fn two_scenes_may_use_one_curve_id_but_one_scene_only_once() {
        let line = |scene| MaglevLineRow { id: 10005, scene_id: SceneId(scene) };

        assert!(Table::from_rows("MaglevLine.json", vec![line(20278), line(20296)]).is_ok());
        assert!(Table::from_rows("MaglevLine.json", vec![line(20278), line(20278)]).is_err());
    }
}
