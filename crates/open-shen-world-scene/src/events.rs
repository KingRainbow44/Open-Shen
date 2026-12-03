use open_shen_ecs::prelude::*;
use open_shen_proto::game::{EnterType, PlayerWorldSceneInfoListNotify};
use open_shen_types::{GroupId, Guid, PointId, QuestId, SceneId, Uid};

use crate::cutscene::CutSceneOutcome;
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

/// The big world sent its owner's scene list; the game carries it to the owner's loaded home.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldSceneListSent {
    pub owner: Uid,
    pub list: PlayerWorldSceneInfoListNotify,
}

impl Event for WorldSceneListSent {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelTagChanged {
    pub scene_id: SceneId,
    pub removed: Vec<LevelTagId>,
    pub added: LevelTagId,
    pub load_groups: Vec<GroupId>,
}

impl Event for LevelTagChanged {}

/// Official `playCutSceneEnd`; 053 raises `EVENT_CUTSCENE_END` on the group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CutSceneEnded {
    pub scene: Entity,
    pub group_id: GroupId,
    pub cutscene_id: u32,
    pub outcome: CutSceneOutcome,
}

impl Event for CutSceneEnded {}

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

/// A forecast moved a big world area's climate on the hour or an entry (`onWeatherChange`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeatherChanged {
    pub scene: Entity,
}

impl Event for WeatherChanged {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeftQuestSceneRange {
    pub uid: Uid,
    pub quest: QuestId,
}

impl Event for LeftQuestSceneRange {}

/// The uid's own avatar moved outside the scene's layout; world-combat kills the team.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarOutOfBounds {
    pub uid: Uid,
}

impl Event for AvatarOutOfBounds {}

/// A monster's move or forced position failed the scene's bounds; world-combat kills it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonsterOutOfBounds {
    pub monster: Entity,
}

impl Event for MonsterOutOfBounds {}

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

/// Official `SceneTransferGuardComp::kickNotGuardPlayer`; the game kicks with `KICK_BY_PLAY`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransferGuardKick {
    pub uid: Uid,
}

impl Event for TransferGuardKick {}

/// A player's climate meter, type, area or area type moved; the game writes its props and buffs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClimateChanged {
    pub uid: Uid,
}

impl Event for ClimateChanged {}

/// Official `ChangeClimateAreaEvent`: the player's climate area id moved, after `ClimateChanged`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClimateAreaChanged {
    pub uid: Uid,
    pub area_type: u32,
}

impl Event for ClimateAreaChanged {}

/// Official `ChangeClimateTypeEvent`: the meter's climate type moved, after the area's events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClimateTypeChanged {
    pub uid: Uid,
    pub climate_type: u32,
}

impl Event for ClimateTypeChanged {}

/// Official `EnterClimateAreaEvent`: the area's climate type moved to this nonzero one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClimateAreaEntered {
    pub uid: Uid,
    pub climate_type: u32,
}

impl Event for ClimateAreaEntered {}

/// Official `ClimateMeterFullEvent` on a trans climate, after the reset; the game moves the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClimateMeterFull {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub area_id: u32,
    pub reason: TransferReason,
}

impl Event for ClimateMeterFull {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnteredScene {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub kind: SceneKind,
    pub owner_uid: Uid,
    pub enter_type: EnterType,
}

impl Event for EnteredScene {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeftScene {
    pub uid: Uid,
    pub scene_id: SceneId,
}

impl Event for LeftScene {}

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

/// Official `jumpToScene` to a scene point: a `TransferDest::Point` transfer in this world began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointJumpStarted {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub point_id: PointId,
}

impl Event for PointJumpStarted {}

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
