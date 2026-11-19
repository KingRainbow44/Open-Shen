//! Requests the quest crate pushes to the world; the game seam executes each.

use open_shen_ecs::prelude::*;
use open_shen_types::{QuestId, SceneId, Uid, Vec3};

/// Official `addQuestSceneRange` on start; the world reports leaving it once, then drops it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegisterQuestSceneRange {
    pub uid: Uid,
    pub quest: QuestId,
    pub scene_id: SceneId,
    pub center: Vec3,
    pub radius: f32,
}

impl Intent for RegisterQuestSceneRange {}

/// Official `clearQuestSceneRange`, on finish, fail and remove.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnregisterQuestSceneRange {
    pub uid: Uid,
    pub quest: QuestId,
}

impl Intent for UnregisterQuestSceneRange {}
