use open_shen_types::{ConfigId, GroupId, SceneId};
use serde::Deserialize;

use crate::table::Row;

/// An arc light players may fly along while the gadget at its start stands.
///
/// `{"id": 10003, "sceneId": 20366, "groupId": 220366010, "configId": 10002}`
///
/// A curve the client's own data opens has no place here: its row would shut it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArcLightRow {
    /// The level curve's id.
    pub id: u32,
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub config_id: ConfigId,
}

impl Row for ArcLightRow {
    type Key = (GroupId, ConfigId);
    fn key(&self) -> (GroupId, ConfigId) {
        (self.group_id, self.config_id)
    }
}
