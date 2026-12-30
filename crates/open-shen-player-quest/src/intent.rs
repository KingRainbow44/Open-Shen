//! Requests the quest crate pushes to the world, each executed by the game seam.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::DepotPlan;
use open_shen_types::{
    AvatarId, DungeonId, EntityId, GadgetId, GroupId, MainQuestId, PointId, QuestId, SceneId,
    TalkId, Uid, Vec3,
};

/// Registers a quest scene range when its quest starts.
///
/// Which crossing of a quest's range the world reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeEdge {
    Leave,
    Reach,
    /// Out of a place a running step fields the shooter in.
    LeaveShooterPlace,
    /// Into such a place.
    ReachShooterPlace,
}

/// The world reports the edge once, then drops the range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegisterQuestSceneRange {
    pub uid: Uid,
    pub quest: QuestId,
    pub edge: RangeEdge,
    pub scene_id: SceneId,
    pub center: Vec3,
    pub radius: f32,
}

impl Intent for RegisterQuestSceneRange {}

/// On finish, fail and remove.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnregisterQuestSceneRange {
    pub uid: Uid,
    pub quest: QuestId,
}

impl Intent for UnregisterQuestSceneRange {}

/// The group loaded now if missing.
///
/// Suite 0 lets the group pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefreshGroupSuite {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub suite: u32,
}

impl Intent for RefreshGroupSuite {}

/// Registers groups in the own world.
///
/// `Refresh` then refreshes a loaded group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegisterDynamicGroup {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub revise_level: u32,
    pub suite: InitSuite,
}

impl Intent for RegisterDynamicGroup {}

/// `Refresh` is `REGISTER_DYNAMIC_GROUP`'s reset of a loaded group, `Keep` the `_ONLY` exec's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InitSuite {
    Refresh,
    Keep,
}

/// Unregisters groups in the player's own world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnregisterDynamicGroup {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub groups: Vec<GroupId>,
    pub unload: GroupUnload,
}

impl Intent for UnregisterDynamicGroup {}

/// `WhenOutOfRange` keeps a loaded group until it leaves range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupUnload {
    Now,
    WhenOutOfRange,
}

/// `force` refreshes the current suite too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefreshWorldQuestFlowSuite {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub suite: u32,
    pub force: bool,
    pub load: FlowGroupLoad,
}

impl Intent for RefreshWorldQuestFlowSuite {}

/// The plain exec loads a missing group.
///
/// The builtin one takes only an active group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowGroupLoad {
    IfMissing,
    ActiveOnly,
}

/// Refreshes every monster of a group in the player's current scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefreshGroupMonster {
    pub uid: Uid,
    pub group_id: GroupId,
}

impl Intent for RefreshGroupMonster {}

/// Creates a pattern group in the player's own world.
///
/// One live group per parent and pattern.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreatePatternGroup {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub pattern_id: u32,
    pub parent_quest: MainQuestId,
    pub pos: Vec3,
    /// `None` takes the scene encounter's last zone level.
    pub revise_level: Option<u32>,
}

impl Intent for CreatePatternGroup {}

/// Finds the pattern group by parent quest, then removes it, in the player's own world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemovePatternGroup {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub pattern_id: u32,
    pub parent_quest: MainQuestId,
}

impl Intent for RemovePatternGroup {}

/// The group, loaded if missing, hears the quest start or end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotifyGroupLua {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub quest: QuestId,
    pub event: QuestLuaEvent,
}

impl Intent for NotifyGroupLua {}

/// The quest's state when the exec ran: `Started` is `EVENT_QUEST_START`, the others finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestLuaEvent {
    Started,
    Finished,
    Failed,
}

/// Adds or removes a scene tag, per `op`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetSceneTag {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub tag: u32,
    pub op: TagOp,
}

impl Intent for SetSceneTag {}

/// Each player of the scene jumps in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReloadTerrain {
    pub uid: Uid,
    pub scene_id: SceneId,
}

impl Intent for ReloadTerrain {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagOp {
    Add,
    Del,
}

/// The scene is the level tag row's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeLevelTag {
    pub uid: Uid,
    pub level_tag: u32,
}

impl Intent for ChangeLevelTag {}

/// The area is a weather row's `areaID`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetWeatherArea {
    pub uid: Uid,
    pub area_id: u32,
    pub state: AreaState,
}

impl Intent for SetWeatherArea {}

/// Modifies the climate area of the player's own scene.
///
/// Climate type 0 closes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetClimateArea {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub area_id: u32,
    pub climate_type: u32,
}

impl Intent for SetClimateArea {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AreaState {
    Open,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LockWeather {
    pub uid: Uid,
    pub lock: QuestLock,
}

impl Intent for LockWeather {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LockGameTime {
    pub uid: Uid,
    pub lock: QuestLock,
}

impl Intent for LockGameTime {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestLock {
    Free,
    Locked,
}

/// Forward only, locked or not, refused in another's world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetGameTime {
    pub uid: Uid,
    pub minute_of_day: u32,
}

impl Intent for SetGameTime {}

/// The owner's daily task groups load in their scene.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisterDailyTaskGroups {
    pub uid: Uid,
    pub task_id: u32,
    pub scene_id: SceneId,
    pub groups: Vec<GroupId>,
    /// The group revise level of the player's level when the task starts.
    pub revise_level: u32,
}

impl Intent for RegisterDailyTaskGroups {}

/// Unregisters a daily task's groups from a scene.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnregisterDailyTaskGroups {
    pub uid: Uid,
    pub task_id: u32,
    pub scene_id: SceneId,
    pub groups: Vec<GroupId>,
}

impl Intent for UnregisterDailyTaskGroups {}

/// The current avatar's energy to its max.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FillCurAvatarEnergy {
    pub uid: Uid,
}

impl Intent for FillCurAvatarEnergy {}

/// The world zeroes the avatar's energy, then the depot swaps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeAvatarElement {
    pub uid: Uid,
    pub plan: DepotPlan,
}

impl Intent for ChangeAvatarElement {}

/// The player's dead field avatars revive, then all refill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviveTeam {
    pub uid: Uid,
    pub refill: TeamRefill,
}

impl Intent for ReviveTeam {}

/// The exec's revival type: 1 is `Hp`, 2 `Energy`, 3 both, any other only revives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeamRefill {
    Nothing,
    Hp,
    Energy,
    HpAndEnergy,
}

/// Talk exec `TRANS_SCENE_DUMMY_POINT`: jumps in the player's own world.
#[derive(Clone, Debug, PartialEq)]
pub struct TransferToScenePoint {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub point: ScenePoint,
}

impl Intent for TransferToScenePoint {}

/// Talk exec `SET_GADGET_STATE`: sets the gadget talk state, then a non-zero one's group event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetGadgetTalkState {
    pub uid: Uid,
    pub entity_id: EntityId,
    pub talk: TalkId,
    pub state: u32,
}

impl Intent for SetGadgetTalkState {}

/// `Named` is a scene dummy point.
///
/// `Placed` is the 7.2 `[3_13648:x,y,z,rx,ry,rz]` form.
#[derive(Clone, Debug, PartialEq)]
pub enum ScenePoint {
    Named(Arc<str>),
    Placed { pos: Vec3, rot: Option<Vec3> },
}

/// Assumed for the post-3.4 `ENTER_VEHICLE` and `CREATE_VEHICLE`: a player vehicle at the point.
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnVehicle {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub gadget_id: GadgetId,
    pub point: ScenePoint,
    pub boarding: Boarding,
}

impl Intent for SpawnVehicle {}

/// `Driver` seats the player in slot 0 once the vehicle stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boarding {
    Driver,
    Empty,
}

/// Assumed for `EXIT_VEHICLE`: off the vehicle the player rides.
///
/// `None` takes any gadget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExitVehicle {
    pub uid: Uid,
    pub gadget_id: Option<GadgetId>,
}

impl Intent for ExitVehicle {}

/// Assumed for `CLEAR_VEHICLE`: the player's vehicles of this gadget in the scene die.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClearVehicle {
    pub uid: Uid,
    pub scene_id: SceneId,
    pub gadget_id: GadgetId,
}

impl Intent for ClearVehicle {}

/// Assumed for `CLEAR_PERSISTENT_DUNGEON_SCENE`: the owner's stored state of the scene goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResetPersistentDungeon {
    pub uid: Uid,
    pub scene_id: SceneId,
}

impl Intent for ResetPersistentDungeon {}

/// Assumed for `MODIFY_DUNGEON_EXIT_POINT`: leaving the dungeon goes to this point instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetDungeonExitPoint {
    pub uid: Uid,
    pub dungeon_id: DungeonId,
    pub scene_id: SceneId,
    pub point_id: PointId,
}

impl Intent for SetDungeonExitPoint {}

/// Assumed for `DEFERRED_DUNGEON_MODIFY_WEATHER_AREA`: an area of the dungeon the player is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetDungeonWeatherArea {
    pub uid: Uid,
    pub area_id: u32,
    pub state: AreaState,
}

impl Intent for SetDungeonWeatherArea {}

/// Assumed for `CHANGE_CURRENT_AVATAR`: the team member of this avatar becomes current.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeCurrentAvatar {
    pub uid: Uid,
    pub avatar_id: AvatarId,
}

impl Intent for ChangeCurrentAvatar {}

/// `CHANGE_PLAYER_TRAIN_FIGURE_SGV`: a figure of the player's own train shows or goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShowTrainFigure {
    pub uid: Uid,
    pub figure: u32,
    pub is_shown: bool,
}

impl Intent for ShowTrainFigure {}

/// `ACTIVE_DAMSELETTE_FREE_MOON_PHASE`: the party's moon phase is worked out again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefreshMoonPhase {
    pub uid: Uid,
}

impl Intent for RefreshMoonPhase {}

/// Run by the seam on feature-exploration's Aranara records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetAranaraCollection {
    pub uid: Uid,
    pub collection_type: u32,
    pub id: u32,
    pub state: u32,
}

impl Intent for SetAranaraCollection {}

/// Run by the seam on feature-activity's records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetActivityCondState {
    pub uid: Uid,
    pub activity_id: u32,
    pub cond_id: u32,
    pub state: CondActive,
}

impl Intent for SetActivityCondState {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CondActive {
    Active,
    Inactive,
}
