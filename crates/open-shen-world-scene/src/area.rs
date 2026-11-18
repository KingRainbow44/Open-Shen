use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_types::SceneId;

use crate::ids::AreaId;

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CurrentArea {
    pub scene: SceneId,
    pub level1: AreaId,
    pub level2: AreaId,
}

/// Cached fact on the owner's player entity, written only by the game from the unlock events.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SceneUnlockFacts {
    pub unlocked_scenes: BTreeSet<SceneId>,
    pub forces: BTreeMap<SceneId, BTreeSet<u32>>,
}
