use open_shen_types::{BlockId, ConfigId, GadgetId, GroupId, MonsterId, SceneId, Vec3};
use serde::Deserialize;

use crate::table::Row;

/// `{"sceneId": 3, "groupId": 133001001, "blockId": 3001, "pos": .., "spawns": [..]}`.
///
/// Fan-made.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorldSpawnRow {
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub block_id: BlockId,
    pub pos: Vec3,
    /// A row without one never respawns its kills: only a refresh clears dead records.
    #[serde(default)]
    pub refresh_id: Option<u32>,
    pub spawns: Vec<WorldSpawn>,
}

/// One member.
///
/// A spawn naming neither a monster nor a gadget spawns nothing.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorldSpawn {
    #[serde(default)]
    pub monster_id: Option<MonsterId>,
    #[serde(default)]
    pub gadget_id: Option<GadgetId>,
    pub config_id: ConfigId,
    pub level: u32,
    #[serde(default)]
    pub pose_id: u32,
    pub pos: Vec3,
    #[serde(default)]
    pub rot: Vec3,
}

impl Row for WorldSpawnRow {
    type Key = (SceneId, GroupId);
    fn key(&self) -> (SceneId, GroupId) {
        (self.scene_id, self.group_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Table;

    const ROWS: &str = r#"[
        {"blockId": 2, "groupId": 9, "pos": {"x": 10.0, "y": 1.0, "z": 20.0}, "refreshId": 1003,
         "sceneId": 3, "spawns": [{"configId": 1, "level": 5, "monsterId": 21010101, "poseId": 9003,
                     "pos": {"x": 11.0, "y": 1.0, "z": 21.0}, "rot": {"x": 0.0, "y": 90.0, "z": 0.0}},
                    {"configId": 2, "gadgetId": 70500000, "level": 1,
                     "pos": {"x": 12.0, "y": 1.0, "z": 22.0}}]},
        {"blockId": 2, "groupId": 9, "pos": {"x": 0.0, "y": 0.0, "z": 0.0}, "sceneId": 4,
         "spawns": []}
    ]"#;

    #[test]
    fn world_spawn_rows_are_keyed_by_scene_and_group() {
        let rows: Vec<WorldSpawnRow> = serde_json::from_str(ROWS).unwrap();
        let table = Table::from_rows("Server/WorldSpawns.json", rows).unwrap();

        let row = table.get((SceneId(3), GroupId(9))).unwrap();
        assert_eq!(row.block_id, BlockId(2));
        assert_eq!(row.refresh_id, Some(1003));
        assert_eq!(row.spawns[0].monster_id, Some(MonsterId(21010101)));
        assert_eq!(row.spawns[0].pose_id, 9003);
        assert_eq!(row.spawns[0].rot, Vec3::new(0.0, 90.0, 0.0));
        assert_eq!(row.spawns[1].gadget_id, Some(GadgetId(70500000)));
        assert_eq!(row.spawns[1].monster_id, None);
        assert_eq!(
            table.get((SceneId(4), GroupId(9))).unwrap().refresh_id,
            None
        );
    }

    #[test]
    fn a_world_spawn_with_a_field_the_overlay_lacks_is_refused() {
        let json = r#"{"configId": 1, "level": 1, "pos": {"x": 0.0, "y": 0.0, "z": 0.0},
            "gatherItemId": 100}"#;
        assert!(serde_json::from_str::<WorldSpawn>(json).is_err());
    }
}
