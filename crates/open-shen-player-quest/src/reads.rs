//! World state some conds and content refreshes read, through functions the game seam installs.

use open_shen_ecs::prelude::*;
use open_shen_types::{ConfigId, GroupId, SceneId, Vec3};

/// Each read answers "unknown" until the seam installs the world's; this crate names no world type.
#[derive(Resource, Clone, Copy)]
pub struct WorldReads {
    /// The player's scene and current avatar position; `None` with no scene or mid-transfer.
    pub location: fn(&World, Entity) -> Option<(SceneId, Vec3)>,
    /// Level tags active in the player's current scene.
    pub level_tags: fn(&World, Entity) -> Vec<u32>,
    /// The state of a loaded group gadget, in whichever scene holds the group.
    pub gadget_state: fn(&World, GroupId, ConfigId) -> Option<u32>,
    pub game_minutes: fn(&World) -> Option<u64>,
    /// Official `getSceneIdByGroupId`: the scene whose scripts hold the group.
    pub group_scene: fn(&World, GroupId) -> Option<SceneId>,
    /// Official `isCurAvatarOnScene`; answers yes until the seam installs the world's.
    pub cur_avatar_on_scene: fn(&World, Entity) -> bool,
}

impl Default for WorldReads {
    fn default() -> Self {
        Self {
            location: |_, _| None,
            level_tags: |_, _| Vec::new(),
            gadget_state: |_, _, _| None,
            game_minutes: |_| None,
            group_scene: |_, _| None,
            cur_avatar_on_scene: |_, _| true,
        }
    }
}

impl WorldReads {
    pub fn of(world: &World) -> Self {
        world.get_resource::<Self>().copied().unwrap_or_default()
    }
}
