use open_shen_ecs::prelude::*;
use open_shen_types::{GroupId, Guid, PointId, QuestId, SceneId, Uid};

use crate::enter::{CrossWorldDest, TransferReason};
use crate::ids::{AreaId, LevelTagId, SceneTagId};
use crate::kind::SceneKind;
use crate::tags::TagOp;

/// `area_id` as the client sent it: a level 2 id for `area_type` 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldAreaEntered {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub area_type: u32,
    pub area_id: AreaId,
}

impl Event for WorldAreaEntered {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneTagChanged {
    pub scene_id: SceneId,
    pub tag: SceneTagId,
    pub op: TagOp,
}

impl Event for SceneTagChanged {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelTagChanged {
    pub scene_id: SceneId,
    pub removed: Vec<LevelTagId>,
    pub added: LevelTagId,
    pub load_groups: Vec<GroupId>,
}

impl Event for LevelTagChanged {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameTimeChanged {
    pub owner: Uid,
    pub minutes: u64,
}

impl Event for GameTimeChanged {}

/// Hour timer only: a time jump emits `GameTimeChanged` alone, as official `forceSetGameTime`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameHourPassed {
    pub owner: Uid,
    pub hour: u32,
}

impl Event for GameHourPassed {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeftQuestSceneRange {
    pub uid: Uid,
    pub quest: QuestId,
}

impl Event for LeftQuestSceneRange {}

/// Emitted only with `[game.world.speed_check] kick` on; the game kicks the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeedKick {
    pub uid: Uid,
}

impl Event for SpeedKick {}

/// A player spawned into a world whose four peers are taken; the game kicks the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldFullKick {
    pub uid: Uid,
}

impl Event for WorldFullKick {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnteredScene {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub kind: SceneKind,
    pub owner_uid: Uid,
}

impl Event for EnteredScene {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeftScene {
    pub uid: Uid,
    pub scene_id: SceneId,
}

impl Event for LeftScene {}

/// Emitted by `despawn_scene` once the scene entity and its members are gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneDespawned {
    pub scene: Entity,
    pub scene_id: SceneId,
}

impl Event for SceneDespawned {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneInitFinished {
    pub uid: Uid,
    pub scene_id: SceneId,
}

impl Event for SceneInitFinished {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneEnterDone {
    pub uid: Uid,
    pub scene_id: SceneId,
}

impl Event for SceneEnterDone {}

/// Every finished transfer, a same-scene one included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransferFinished {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub reason: TransferReason,
}

impl Event for TransferFinished {}

/// The game moves the player to the other world and calls `begin_arrival` there.
#[derive(Clone, Debug, PartialEq)]
pub struct CrossWorldTransfer {
    pub uid: Uid,
    pub dest: CrossWorldDest,
    pub reason: TransferReason,
}

impl Event for CrossWorldTransfer {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransPointUnlocked {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub point_id: PointId,
}

impl Event for TransPointUnlocked {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarSwitched {
    pub uid: Uid,
    pub from: Guid,
    pub to: Guid,
}

impl Event for AvatarSwitched {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneTeamChanged {
    pub uid: Uid,
}

impl Event for SceneTeamChanged {}
