use std::collections::HashMap;

use open_shen_types::{ConfigId, DropId, GroupId, SceneId};
use serde::Deserialize;

use crate::error::PackError;

/// `{"sceneId": 3, "groupId": 133004176, "configId": 176010, "dropTag": "解谜低级蒙德"}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChestDropFixRow {
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    #[serde(default)]
    pub chest_drop_id: Option<DropId>,
    #[serde(default)]
    pub drop_tag: Option<String>,
}

/// `Server/ChestDropFix.json`, community drops for chests their script left without one.
#[derive(Debug, Default)]
pub struct ChestDropFixes {
    by_chest: HashMap<(SceneId, GroupId, ConfigId), ChestDropFixRow>,
}

impl ChestDropFixes {
    /// A chest twice, or a row with neither `chestDropId` nor `dropTag`, fails the load.
    pub fn from_rows(path: &str, rows: Vec<ChestDropFixRow>) -> Result<Self, PackError> {
        let mut by_chest = HashMap::with_capacity(rows.len());
        for (row, fix) in rows.into_iter().enumerate() {
            if fix.chest_drop_id.is_none() && fix.drop_tag.is_none() {
                return Err(PackError::Invalid {
                    path: path.to_owned(),
                    row,
                    message: "neither chestDropId nor dropTag".to_owned(),
                });
            }

            let key = (fix.scene_id, fix.group_id, fix.config_id);
            if by_chest.insert(key, fix).is_some() {
                return Err(PackError::DuplicateKey {
                    path: path.to_owned(),
                    row,
                    key: format!("scene {} group {} config {}", key.0.0, key.1.0, key.2.0),
                });
            }
        }

        Ok(Self { by_chest })
    }

    pub fn get(
        &self,
        scene: SceneId,
        group: GroupId,
        config: ConfigId,
    ) -> Option<&ChestDropFixRow> {
        self.by_chest.get(&(scene, group, config))
    }

    pub fn len(&self) -> usize {
        self.by_chest.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_chest.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/ChestDropFix.json";

    fn fixes(json: &str) -> Result<ChestDropFixes, PackError> {
        ChestDropFixes::from_rows(PATH, serde_json::from_str(json).unwrap())
    }

    #[test]
    fn a_fix_is_found_by_scene_group_and_config_id() {
        let fixes = fixes(
            r#"[{"sceneId": 3, "groupId": 133004176, "configId": 176010, "dropTag": "chest"},
                {"sceneId": 3, "groupId": 133004176, "configId": 176011, "chestDropId": 9},
                {"sceneId": 3, "groupId": 133009360, "configId": 360001, "chestDropId": 21920001,
                 "dropTag": "spincrystal"}]"#,
        )
        .unwrap();

        assert_eq!(fixes.len(), 3);

        let tagged = fixes
            .get(SceneId(3), GroupId(133004176), ConfigId(176010))
            .unwrap();
        assert_eq!(tagged.drop_tag.as_deref(), Some("chest"));
        assert_eq!(tagged.chest_drop_id, None);

        let both = fixes
            .get(SceneId(3), GroupId(133009360), ConfigId(360001))
            .unwrap();
        assert_eq!(both.chest_drop_id, Some(DropId(21920001)));
        assert_eq!(both.drop_tag.as_deref(), Some("spincrystal"));

        assert!(
            fixes
                .get(SceneId(4), GroupId(133004176), ConfigId(176010))
                .is_none()
        );
        assert!(
            fixes
                .get(SceneId(3), GroupId(133004176), ConfigId(1))
                .is_none()
        );
    }

    #[test]
    fn the_seeded_empty_table_loads_empty() {
        assert!(fixes("[]").unwrap().is_empty());
    }

    #[test]
    fn a_chest_fixed_twice_names_file_and_row() {
        let error = fixes(
            r#"[{"sceneId": 3, "groupId": 7, "configId": 1, "dropTag": "a"},
                {"sceneId": 3, "groupId": 7, "configId": 1, "chestDropId": 9}]"#,
        )
        .unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/ChestDropFix.json: row 1: duplicate key scene 3 group 7 config 1"
        );
    }

    #[test]
    fn a_fix_without_a_drop_fails_the_load() {
        let error = fixes(
            r#"[{"sceneId": 3, "groupId": 7, "configId": 1, "dropTag": "a"},
                {"sceneId": 3, "groupId": 7, "configId": 2}]"#,
        )
        .unwrap_err();

        assert_eq!(
            error.to_string(),
            "Server/ChestDropFix.json: row 1: neither chestDropId nor dropTag"
        );
    }

    #[test]
    fn an_unknown_chest_drop_fix_field_is_refused() {
        let typo = r#"[{"sceneId": 3, "groupId": 7, "configId": 1, "droptag": "a"}]"#;
        assert!(serde_json::from_str::<Vec<ChestDropFixRow>>(typo).is_err());
    }
}
