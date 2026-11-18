use open_shen_ecs::prelude::*;
use open_shen_types::SceneId;

use crate::kind::SceneKind;

/// The player is a member of this scene: from `SceneInitFinishReq` until it leaves.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScenePresence {
    pub scene: Entity,
    pub scene_id: SceneId,
    pub kind: SceneKind,
}
