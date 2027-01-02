//! Test-only `Harness`: one restored player over a hand-built quest pack and test handlers.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::avatar::trial::TrialId;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::set_prop;
use open_shen_player_core::intent::{ReviveAvatar, TransferPlayer};
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_proto::{MessageKind, Packet};
use open_shen_resources::{
    AbyssWarLevelRow, AcceptData, AnecdoteAreaRow, AnecdoteRow, AnecdoteRules,
    AvatarInappropriateNameRow, AvatarRenameRow, AvatarRow, AvatarSkillDepotRow, AvatarSkillRow,
    AvatarTables, AvatarTopicRow, ChapterRow, CheckBonusCondType, CityRow, CityTaskOpenRow,
    ConstValueRow, ConstValues, CoopCgRow, CoopCgType, CoopChapterRow, CoopCond, CoopCondType,
    CoopPointRow, CoopPointType, CoopRewardRow, CoopTables, CoopTempVar, DailyAttendanceConfig,
    DailyFinishType, DailyTaskAction, DailyTaskActionType, DailyTaskCondType, DailyTaskDrop,
    DailyTaskFinishExecRow, DailyTaskLevelRow, DailyTaskPoolRow, DailyTaskRewardRow, DailyTaskRow,
    DailyTaskTables, DailyTaskType, DropCountLimits, DropTables, DungeonRow, DungeonTables,
    GadgetTables, GcgGameGroupRow, GcgTables, InferenceAction, InferenceActionType,
    InferenceConclusionRow, InferencePageRow, InferenceTables, InferenceWordRow, ItemTables,
    LevelLockRow, LogicType, MainCoopConfig, MainCoopRow, MainQuestRow, MainQuestType, MapAreaRow,
    MapAreaState, MapLayerFloorRow, MapLayerGroupRow, MapLayerRow, MaterialRow, MaterialType,
    MultiTable, OpenStateRow, OverlaySource, PersonalLineRow, PlayMode, ProfilePictureRow,
    ProfilePictureUnlockType, QuestCheckBonusCond, QuestCheckBonusRow, QuestCheckRow, QuestCond,
    QuestCondType, QuestContent, QuestContentType, QuestElemSample, QuestEventArchiveRow,
    QuestEventsGivingRow, QuestEventsRow, QuestExec, QuestExecType, QuestGlobalVarRow, QuestGuide,
    QuestResCollectionRow, QuestShowType, QuestTables, QuickLaunchRow, RandomElemRow,
    RandomEntranceRow, RandomQuestCond, RandomQuestContent, RandomQuestElem, RandomQuestRow,
    RandomTemplateRow, ResourcePack, RewardControlRow, RewardRow, SceneMpType, ScenePoint,
    ScenePointKind, ScenePoints, SceneRow, SceneTables, SceneTagRow, SubQuestRow, Table,
    TpsWeaponRow, TransPointType, TribalChapterRow, TypeName, WeaponTables, WorldAreaRow,
    WorldAreaType,
};
use open_shen_types::{
    AvatarId, ChapterId, ClientSeq, ConfigId, DungeonId, ElementType, ItemCount, ItemId, ItemType,
    MainQuestId, PointId, QuestId, RewardId, SceneId, SceneType, SkillDepotId, SkillId, Uid,
    UnixMillis,
};

use crate::{
    cond::{CondCx, CondHandler},
    content::CONTENTS,
    event::{
        GadgetGivingChanged, MainCoopSaved, MainCoopVarSet, ParentQuestStateChanged,
        PersonalLineUnlocked, QuestStateChanged,
    },
    exec::{ExecCx, ExecError, ExecHandler, co_op::unlock_scene_mp, set_glasses_chat_progress},
    focus::OPEN_STATE_QUEST_FOCUS,
    gate::Gate,
    gate::handler::ACTIVITY,
    gate::handler::EXPLORATION,
    gate::handler::GCG,
    gate::handler::{Handlers, Needs, Provenance},
    intent::{
        ChangeAvatarElement, ChangeCurrentAvatar, ChangeLevelTag, ClearVehicle, CreatePatternGroup,
        ExitVehicle, FillCurAvatarEnergy, LockGameTime, LockWeather, NotifyGroupLua,
        RefreshGroupMonster, RefreshGroupSuite, RefreshMoonPhase, RefreshWorldQuestFlowSuite,
        RegisterDailyTaskGroups, RegisterDynamicGroup, RegisterQuestSceneRange, ReloadTerrain,
        RemovePatternGroup, ResetPersistentDungeon, ReviveTeam, SetActivityCondState,
        SetAranaraCollection, SetClimateArea, SetDungeonExitPoint, SetDungeonWeatherArea,
        SetGadgetTalkState, SetGameTime, SetSceneTag, SetWeatherArea, ShowTrainFigure,
        SpawnVehicle, TransferToScenePoint, UnregisterDailyTaskGroups, UnregisterDynamicGroup,
        UnregisterQuestSceneRange,
    },
    ops::{AcceptSource, QuestOp, push},
    reads::WorldReads,
    scripts::{ParentQuestScript, Placement, QuestScript, QuestScripts},
    state::{ParentQuest, ParentQuestState, QuestBook, QuestState},
};
use open_shen_resources::{
    AbilityTables, ActivityTables, AssignmentRow, AssignmentRules, AssignmentStageRow,
    AssignmentTables, BargainRow, ExhibitionKeyType, ExhibitionTables, FeatureTagGroupRow,
    FeatureTagGroups, GivingMethod, GivingRow, GivingTables, GivingType, GlassesChatTables,
    GlassesMessageRow, GlassesOptionRow, HolySoilRegionRow, ItemLimitKey, ItemLimits, NpcRow,
    NpcTables, OutputLimit, PlayerExhibitionRow, QuestPlaceRow, RefreshPolicyRow, RefreshType,
    ScheduleBuffRow, ScheduleCond, ScheduleCondType, ScheduleDayKind, ScheduleDayRow,
    ScheduleEffect, ScheduleEndingRow, ScheduleEventRow, ScheduleOperationRow, ScheduleOption,
    ScheduleOverallRow, ScheduleStoryRow, ScheduleTables, SubSceneryRow, TalkExec, TalkExecType,
    TalkRow, TalkTables, TeaPartyOverallRow, TeaPartyRow, TrialAvatarRow, TrialAvatarTemplateRow,
    VehicleRow, WeaponRow,
};
use open_shen_types::{DropId, EntityId, GadgetId, GroupId, ItemLimitType, NpcId, TalkId, Vec3};

pub(crate) const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC.
pub(crate) const NOW: UnixMillis = UnixMillis(1_795_003_200_000);
/// Made up, as is every quest id below: two steps, a chapter from the first to the last.
pub(crate) const MAIN: MainQuestId = MainQuestId(901);
/// `OPEN_STATE_QUEST_QUICKLAUNCH_NK`, which gates the launch row of `QUEST`.
pub(crate) const QUICK_LAUNCH_OPEN_STATE: u32 = 5811;
/// `OPEN_STATE_QUEST_QUICKLAUNCH_DURIN`, for `REWIND` and `HIGH_QUEST`: rows that keep conds.
pub(crate) const PLAIN_LAUNCH_OPEN_STATE: u32 = 6205;
pub(crate) const QUEST: QuestId = QuestId(90101);
/// Accepted once `QUEST` is finished, and finishes the parent.
pub(crate) const NEXT: QuestId = QuestId(90102);
pub(crate) const CHAPTER: ChapterId = ChapterId(9001);
/// 7.3's second event story, here with `MAIN` as its only main.
pub(crate) const EVENT_ARCHIVE: u32 = 101002;
/// 7.3's first question of the Fontaine trials, answered by entry 10110 of event 4001.
pub(crate) const EVENTS_GIVING: u32 = 400_101;
/// Made up: its finish opens the schedule page.
pub(crate) const SCHEDULE_MAIN: MainQuestId = MainQuestId(1990);
pub(crate) const SCHEDULE_OPENER: QuestId = QuestId(199_001);
/// Made up: mains only a page starts. The first has an accept row all the same, as 7700101 does.
pub(crate) const PAGE_MAIN: MainQuestId = MainQuestId(1991);
pub(crate) const PAGE_QUEST: QuestId = QuestId(199_101);
pub(crate) const PAGE_NEXT: QuestId = QuestId(199_102);
pub(crate) const PAGE_STORY_MAIN: MainQuestId = MainQuestId(1992);
pub(crate) const PAGE_STORY: QuestId = QuestId(199_201);
/// Made up, by 7.3's ids: two assignments of the first part, one of a second part that waits.
pub(crate) const ASSIGNMENTS_IN_ORDER: [(u32, QuestId, MainQuestId); 3] = [
    (101, QuestId(198_701), MainQuestId(1987)),
    (102, QuestId(198_801), MainQuestId(1988)),
    (107, QuestId(198_901), MainQuestId(1989)),
];
/// Made up: the vars that open the second part, send the envoy away and bring her back.
pub(crate) const ASSIGNMENT_PART: u32 = 9101;
pub(crate) const ASSIGNMENT_AWAY: u32 = 9102;
pub(crate) const ASSIGNMENT_BACK: u32 = 9103;
const ASSIGNMENT_REFRESH: u32 = 200_006;
/// 7.3's topic about the figure by the sea, and the answer it asks for at step 2.
pub(crate) const GLASSES_TOPIC: u32 = 5;
pub(crate) const GLASSES_OPTION: u32 = 5002;
/// Made up: a character topic, its accept row waiting on `SCHEDULE_OPENER` alone.
pub(crate) const TOPIC_MAIN: MainQuestId = MainQuestId(1999);
pub(crate) const TOPIC_QUEST: QuestId = QuestId(199_901);
pub(crate) const TOPIC_AVATAR: AvatarId = AvatarId(10000021);
pub(crate) const TOPIC_LEVEL: u32 = 70;
/// Made up: `EVENT_ARCHIVE`'s story, its first step without an accept row as 4022201.
pub(crate) const STORY_MAIN: MainQuestId = MainQuestId(1993);
pub(crate) const STORY_QUEST: QuestId = QuestId(199_301);
pub(crate) const STORY_NEXT: QuestId = QuestId(199_302);
/// 7.3's fan meeting and rest day of the schedule page.
pub(crate) const FAN_MEETING: u32 = 1;
pub(crate) const REST: u32 = 4;
/// 7.3's third tea party and its repeat, here on `PAGE_MAIN` and `PAGE_STORY_MAIN`.
pub(crate) const TEA_PARTY: u32 = 4;
pub(crate) const TEA_REPEAT: u32 = 5;
pub(crate) const PRE_ARCHIVE_QUEST: QuestId = PLACE_WAITER;
/// Made up: the profile picture `MAIN` unlocks.
pub(crate) const MAIN_PICTURE: u32 = 990_901;
/// Made up: `MAIN`'s cutscene key.
pub(crate) const VIDEO_KEY: u64 = 9_007_199_254_740_993;
/// Made up: `MAIN`'s AES video key text.
pub(crate) const AES_KEY: &str = "00112233445566778899aabbccddeeff";
/// `MAIN`'s reward: this much Mora.
pub(crate) const REWARD: RewardId = RewardId(90001);
pub(crate) const REWARD_MORA: u32 = 10;
/// `COOP_REWARD`'s reward: `REWARD_MORA` Mora, granted once ever by its control row.
pub(crate) const COOP_REWARD_ITEMS: RewardId = RewardId(90002);
pub(crate) const WORD_BASE: u32 = 901101;
pub(crate) const WORD_LINK: u32 = 901102;
/// Unlocked by associating `WORD_BASE` with `WORD_LINK`, and submitting it gives `WORD_CONCLUSION`.
pub(crate) const WORD_HIDDEN: u32 = 901103;
pub(crate) const WORD_CONCLUSION: u32 = 901101;
const PAGE: u32 = 9011;
pub(crate) const SINGLE: MainQuestId = MainQuestId(903);
pub(crate) const SINGLE_QUEST: QuestId = QuestId(90301);
/// Its finish content is a type this build cannot parse.
pub(crate) const BLOCKED_QUEST: QuestId = QuestId(90401);
/// In `MAIN`, accepted once `QUEST` has failed.
pub(crate) const AFTER_FAIL: QuestId = QuestId(90103);
/// A rewind step with a begin exec, and the step after it.
pub(crate) const REWIND_MAIN: MainQuestId = MainQuestId(905);
pub(crate) const REWIND: QuestId = QuestId(90501);
pub(crate) const REWIND_NEXT: QuestId = QuestId(90502);
/// Begins `HIGH_CHAPTER`, which needs adventure rank `HIGH_LEVEL`.
pub(crate) const HIGH_QUEST: QuestId = QuestId(90601);
pub(crate) const HIGH_MAIN: MainQuestId = MainQuestId(906);
pub(crate) const HIGH_CHAPTER: ChapterId = ChapterId(9002);
pub(crate) const HIGH_LEVEL: u32 = 30;
/// While open, `HIGH_CHAPTER` is pre-open and needs only `IN_ACTIVITY_LEVEL`.
pub(crate) const HIGH_ACTIVITY: u32 = 5001;
/// Resource collections: `MAIN` alone, `HIGH_MAIN` with `SINGLE`, and one no main names.
pub(crate) const MAIN_COLLECTION: u32 = 1001;
pub(crate) const PAIR_COLLECTION: u32 = 1002;
pub(crate) const EMPTY_COLLECTION: u32 = 1003;
pub(crate) const IN_ACTIVITY_LEVEL: u32 = 20;
/// One hidden main, as 101203.
pub(crate) const HIDDEN_CHAPTER: ChapterId = ChapterId(9006);
/// Hidden at both ends with the story between them, as the prologue's 1001.
pub(crate) const HIDDEN_ENDS_CHAPTER: ChapterId = ChapterId(9007);
const HIDDEN_QUEST: QuestId = QuestId(98301);
const HIDDEN_MAIN: MainQuestId = MainQuestId(983);
const LAST_HIDDEN_QUEST: QuestId = QuestId(98401);
const LAST_HIDDEN_MAIN: MainQuestId = MainQuestId(984);
/// Made up: no chapter row, only the Tribal Chronicles row `TRIBAL_ROW`.
pub(crate) const TRIBAL_CHAPTER: ChapterId = ChapterId(9005);
pub(crate) const TRIBAL_ROW: u32 = 1;
/// Repeatable, with `STEP` finishing it and `PARALLEL` waiting on `STEP` being unfinished.
pub(crate) const REPEAT_MAIN: MainQuestId = MainQuestId(907);
pub(crate) const STEP: QuestId = QuestId(90701);
pub(crate) const PARALLEL: QuestId = QuestId(90702);
/// `ENTRANCE` waits on another main, and `MIDDLE` holds on a fresh account but is no entrance.
const ENTRANCE_MAIN: MainQuestId = MainQuestId(908);
pub(crate) const ENTRANCE: QuestId = QuestId(90801);
pub(crate) const MIDDLE: QuestId = QuestId(90802);
/// Wait on `SINGLE_QUEST` and `REWIND_NEXT` not being unfinished, so a removal can accept them.
const WATCH_MAIN: MainQuestId = MainQuestId(909);
pub(crate) const WATCH_SINGLE: QuestId = QuestId(90901);
pub(crate) const WATCH_REWIND: QuestId = QuestId(90902);
/// Accepted only by a GM: finishes on global var 9001 reaching 3, fails on quest var 0 reaching 2.
pub(crate) const VAR_QUEST: QuestId = QuestId(91001);
const VAR_MAIN: MainQuestId = MainQuestId(910);
/// Accepted on level tag 7 and finished by level tag 8, and only the built conds accept it.
pub(crate) const TAG_QUEST: QuestId = QuestId(91101);
const TAG_MAIN: MainQuestId = MainQuestId(911);
/// Accepted once `MATERIAL` was ever obtained, and only the built conds accept it.
pub(crate) const HISTORY_QUEST: QuestId = QuestId(91201);
const HISTORY_MAIN: MainQuestId = MainQuestId(912);
pub(crate) const PROGRESS_QUEST: QuestId = QuestId(91301);
pub(crate) const PROGRESS_MAIN: MainQuestId = MainQuestId(913);
/// Accepted only by a GM: finishes on dungeon 1001 finished, fails on dungeon 1002 failed.
pub(crate) const DUNGEON_QUEST: QuestId = QuestId(91401);
const DUNGEON_MAIN: MainQuestId = MainQuestId(914);
/// Accepted once `DUNGEON_QUEST` finished and the level cond holds, and finishes on dungeon 1001.
pub(crate) const DUNGEON_AFTER: QuestId = QuestId(91501);
const DUNGEON_AFTER_MAIN: MainQuestId = MainQuestId(915);
/// Closed to co-op until `GRANT_STEP` opens it.
pub(crate) const FIRMAMENT: SceneId = SceneId(103);
pub(crate) const DAILY_DUNGEON: DungeonId = DungeonId(5001);
pub(crate) const WEEKLY_DUNGEON: DungeonId = DungeonId(5002);
/// Accepted only by a GM: its begin exec grants `TRIAL`, as 20101's 2010102 grants trial 11.
pub(crate) const BEGIN_TRIAL: QuestId = QuestId(91601);
const BEGIN_TRIAL_MAIN: MainQuestId = MainQuestId(916);
/// Accepted once `BEGIN_TRIAL` finished, and its finish exec removes `TRIAL`.
pub(crate) const BEGIN_TRIAL_END: QuestId = QuestId(91602);
/// In front of the `lending_step`s of its main, all accepted only by a GM.
pub(crate) const BEFORE_LENDING: QuestId = QuestId(98201);
pub(crate) const LENDING_MAIN: MainQuestId = MainQuestId(982);
/// The dungeon the dungeon mirror lock of `LENDERS` names.
pub(crate) const LENDING_DUNGEON: u32 = 177;
/// Each exec that can lend trial avatars as a step starts, with its params.
pub(crate) const LENDERS: [(QuestExecType, &[&str]); 7] = [
    (QuestExecType::GrantTrialAvatar, &["1", "1"]),
    (QuestExecType::GrantTrialAvatarAndLockTeam, &["1", "1"]),
    (
        QuestExecType::GrantTrialAvatarAndLockTeamV2,
        &["1", "1", "1"],
    ),
    (
        QuestExecType::GrantTrialAvatarBatchAndLockTeam,
        &["1,2", "1"],
    ),
    (
        QuestExecType::GrantTrialAvatarBatchAndLockTeamV2,
        &["1", "1,2", "1"],
    ),
    (QuestExecType::LockMirrorAvatarTeam, &["1,2", "1", "3"]),
    (
        QuestExecType::LockDungeonMirrorAvatarTeam,
        &["1,2", "1", "1", "1", "177"],
    ),
];
/// Three steps in a row, the first two lending the shooter in `LENDING_DUNGEON`, the first by GM.
pub(crate) const SHOOTER_STEPS: [QuestId; 3] = [QuestId(98501), QuestId(98502), QuestId(98503)];
pub(crate) const SHOOTER_MAIN: MainQuestId = MainQuestId(985);
/// Two steps of two mains, each fielding the shooter within 100 m of its x on the z axis.
pub(crate) const PLACED_STEPS: [(QuestId, f32); 2] =
    [(QuestId(81101), 0.0), (QuestId(81201), 150.0)];
const PLACED_MAINS: [MainQuestId; 2] = [MainQuestId(811), MainQuestId(812)];
/// The shooter of a player born as `TRAVELER`.
pub(crate) const SHOOTER: AvatarId = AvatarId(10000134);
/// Accepted only by a GM: its finish exec lends `TRIAL` as 601623 lends 187 and 188.
pub(crate) const MIRROR_QUEST: QuestId = QuestId(92301);
pub(crate) const MIRROR_MAIN: MainQuestId = MainQuestId(923);
/// Accepted only by a GM: its finish grants two `MATERIAL`, then its exec takes one back.
pub(crate) const GAIN_QUEST: QuestId = QuestId(91801);
const GAIN_MAIN: MainQuestId = MainQuestId(918);
/// Accepted while standing in scene 20299, and only the built conds accept it.
pub(crate) const PRESENT_QUEST: QuestId = QuestId(91901);
const PRESENT_MAIN: MainQuestId = MainQuestId(919);
/// GM-only: finishes on being in scene 20299, as 600244 does on 20276.
pub(crate) const PRESENT_STEP: QuestId = QuestId(98001);
const PRESENT_STEP_MAIN: MainQuestId = MainQuestId(980);
/// Accepted while a group script raises the key `42`.
pub(crate) const LUA_QUEST: QuestId = QuestId(92001);
const LUA_MAIN: MainQuestId = MainQuestId(920);
/// 357's shape: a rewind entrance with no begin exec, accepted while `ROLLBACK_VAR` is 1.
pub(crate) const ROLLBACK_ENTRANCE: QuestId = QuestId(92101);
/// Its fail exec rolls `ROLLBACK_MAIN` back to `ROLLBACK_ENTRANCE`.
pub(crate) const ROLLBACK_FIGHT: QuestId = QuestId(92102);
pub(crate) const ROLLBACK_MAIN: MainQuestId = MainQuestId(921);
pub(crate) const ROLLBACK_VAR: u32 = 9003;
/// 8011's shape: `LEAVE_ENTRANCE` finished accepts the other three, `LEAVE_VAR` 1 accepts it.
pub(crate) const LEAVE_ENTRANCE: QuestId = QuestId(92201);
/// The rewind step `LEAVE_ROOM` rolls back to.
pub(crate) const LEAVE_DOOR: QuestId = QuestId(92202);
/// Fails on leaving `LEAVE_ROOM_SCENE`, rolling back to `LEAVE_DOOR`.
pub(crate) const LEAVE_ROOM: QuestId = QuestId(92203);
pub(crate) const LEAVE_SIDE: QuestId = QuestId(92204);
/// 801103's shape: fails on entering the player's own world, rolling back to `LEAVE_DOOR`.
pub(crate) const LEAVE_ESCAPE: QuestId = QuestId(92205);
pub(crate) const LEAVE_MAIN: MainQuestId = MainQuestId(922);
pub(crate) const LEAVE_ROOM_SCENE: SceneId = SceneId(20180);
pub(crate) const LEAVE_VAR: u32 = 9008;
/// 10003's shape: `DEAD_RETURN` finishes in scene 3 and accepts `DEAD_FIGHT`, `DEAD_VAR` 1 it.
pub(crate) const DEAD_RETURN: QuestId = QuestId(92501);
/// Fails on a team wipe, rolling back to `DEAD_RETURN`.
pub(crate) const DEAD_FIGHT: QuestId = QuestId(92502);
const DEAD_MAIN: MainQuestId = MainQuestId(925);
pub(crate) const DEAD_VAR: u32 = 9009;
/// Finishes at its start in scene 3 and accepts `BOUNCE_STEP`, `BOUNCE_VAR` 1 accepts it.
pub(crate) const BOUNCE_BACK: QuestId = QuestId(92601);
/// Fails at its start outside `LEAVE_ROOM_SCENE`, rolling back to `BOUNCE_BACK`.
pub(crate) const BOUNCE_STEP: QuestId = QuestId(92602);
const BOUNCE_MAIN: MainQuestId = MainQuestId(926);
pub(crate) const BOUNCE_VAR: u32 = 9010;
/// 75275's shape: opens the two others, `ENCORE_VAR` 1 accepts it.
pub(crate) const ENCORE_OPEN: QuestId = QuestId(92701);
/// No finish content, and its finish restarts the main.
pub(crate) const ENCORE_EMPTY: QuestId = QuestId(92702);
/// Restarts the main too, once its plot is over.
pub(crate) const ENCORE_TALK: QuestId = QuestId(92703);
const ENCORE_MAIN: MainQuestId = MainQuestId(927);
pub(crate) const ENCORE_VAR: u32 = 9127;
/// 4015's shape: `ROUND_VAR` 1 accepts it, and its start opens the next three.
pub(crate) const ROUND_OPEN: QuestId = QuestId(92801);
/// Its finish content holds as it starts.
pub(crate) const ROUND_SEEN: QuestId = QuestId(92802);
/// Fails once `ROUND_RIGHT` or `ROUND_AGAIN` ends.
pub(crate) const ROUND_LEFT: QuestId = QuestId(92803);
/// Fails once `ROUND_LEFT` or `ROUND_AGAIN` ends.
pub(crate) const ROUND_RIGHT: QuestId = QuestId(92804);
/// Opened by `ROUND_LEFT`, its finish rolls the main back to `ROUND_OPEN`.
pub(crate) const ROUND_AGAIN: QuestId = QuestId(92805);
const ROUND_MAIN: MainQuestId = MainQuestId(928);
pub(crate) const ROUND_VAR: u32 = 9128;
/// 74000's shape: `SPIN_VAR` 1 accepts it, and its start opens `SPIN_STEP`.
pub(crate) const SPIN_BACK: QuestId = QuestId(92901);
/// Fails while quest var 0 is 2, rolling back to `SPIN_BACK`.
pub(crate) const SPIN_STEP: QuestId = QuestId(92902);
pub(crate) const SPIN_MAIN: MainQuestId = MainQuestId(929);
pub(crate) const SPIN_VAR: u32 = 9129;
/// Accepted only by a GM: finishes once `TIME_MAIN`'s time var 0 is an hour old.
pub(crate) const TIME_QUEST: QuestId = QuestId(91701);
pub(crate) const TIME_MAIN: MainQuestId = MainQuestId(917);
/// Accepted once `TIME_MAIN`'s time var 0 is a reset day old.
pub(crate) const TIME_ACCEPTED: QuestId = QuestId(91702);

/// Accepted once city 1 is level 2, finished when it reaches 3.
pub(crate) const CITY_QUEST: QuestId = QuestId(94201);
const CITY_MAIN: MainQuestId = MainQuestId(942);
/// Accepted once Aranara 1 of type 1 is collected.
pub(crate) const ARANARA_QUEST: QuestId = QuestId(94301);
const ARANARA_MAIN: MainQuestId = MainQuestId(943);
/// Accepted once `ENDED_SCHEDULE` has passed its end.
pub(crate) const ACTIVITY_END_QUEST: QuestId = QuestId(94901);
const ACTIVITY_END_MAIN: MainQuestId = MainQuestId(949);
/// 7.2 accept 200001 waits on this schedule of activity 2005.
pub(crate) const ENDED_SCHEDULE: u32 = 2005001;
/// Accepted once Invokation exp overflows at `GCG_LOCK_LEVEL`, and finished by winning level 20001.
pub(crate) const GCG_QUEST: QuestId = QuestId(95101);
const GCG_MAIN: MainQuestId = MainQuestId(951);
pub(crate) const GCG_LOCK_LEVEL: u32 = 2;
/// Accepted while standing in climate area 7, whose climate type is 1.
pub(crate) const CLIMATE_QUEST: QuestId = QuestId(95201);
const CLIMATE_MAIN: MainQuestId = MainQuestId(952);
/// Accepted once the world level limit reaches 1.
pub(crate) const WORLD_LEVEL_QUEST: QuestId = QuestId(97801);
const WORLD_LEVEL_MAIN: MainQuestId = MainQuestId(978);
/// Accepted only by a GM: 7402526's shape, finished once 3 `MATERIAL` came in since its start.
pub(crate) const GAIN_COUNT_QUEST: QuestId = QuestId(199_401);
const GAIN_COUNT_MAIN: MainQuestId = MainQuestId(1994);
/// The exhibition `GAIN_COUNT_QUEST` waits on.
const GAIN_EXHIBITION: u32 = 13_502_001;
/// Accepted once Amber's friendship reaches level 3.
pub(crate) const FETTER_QUEST: QuestId = QuestId(199_501);
const FETTER_MAIN: MainQuestId = MainQuestId(1995);
/// Accepted once the player holds Amber.
pub(crate) const HAVE_AVATAR_QUEST: QuestId = QuestId(199_601);
const HAVE_AVATAR_MAIN: MainQuestId = MainQuestId(1996);
/// Accepted once the intel goods 4 were bought.
pub(crate) const INTEL_QUEST: QuestId = QuestId(199_701);
const INTEL_MAIN: MainQuestId = MainQuestId(1997);
/// Accepted once Amber scanned NPC 670005.
pub(crate) const SCANNED_QUEST: QuestId = QuestId(199_801);
const SCANNED_MAIN: MainQuestId = MainQuestId(1998);
pub(crate) const AMBER: AvatarId = AvatarId(10000021);
/// Accepted while exactly one `MATERIAL` is held, and only the built conds accept it.
pub(crate) const ITEM_COUNT_QUEST: QuestId = QuestId(97101);
const ITEM_COUNT_MAIN: MainQuestId = MainQuestId(971);
/// Accepted once global var 9001 leaves its default 0, and only the built conds accept it.
pub(crate) const GLOBAL_NOT_QUEST: QuestId = QuestId(97201);
const GLOBAL_NOT_MAIN: MainQuestId = MainQuestId(972);
/// Accepted between `QUEST`'s start and `NEXT`'s end, and only the built conds accept it.
pub(crate) const INTERVAL_QUEST: QuestId = QuestId(97301);
const INTERVAL_MAIN: MainQuestId = MainQuestId(973);
/// Accepted once `MAIN`'s quest var 0 leaves 0, though its main is 974. Built conds only.
pub(crate) const VAR_READER_QUEST: QuestId = QuestId(97401);
const VAR_READER_MAIN: MainQuestId = MainQuestId(974);
/// Blocked: `FORCED_ENTRANCE` has no accept row, so only a forced accept starts the main.
const FORCED_MAIN: MainQuestId = MainQuestId(944);
pub(crate) const FORCED_ENTRANCE: QuestId = QuestId(94401);
/// Accepted once `FORCED_ENTRANCE` finished.
pub(crate) const FORCED_NEXT: QuestId = QuestId(94402);
/// Accepted at `HIGH_LEVEL`.
pub(crate) const FORCED_SIDE: QuestId = QuestId(94403);
/// Accepted by finishing talk 94411, which no test pack talk is.
pub(crate) const FORCED_TALKED: QuestId = QuestId(94404);
/// Blocked like `FORCED_MAIN`: both steps have no accept row and count to 2.
const ROWLESS_MAIN: MainQuestId = MainQuestId(975);
pub(crate) const ROWLESS_STEP: QuestId = QuestId(97501);
/// A rewind step, so a login rolls the main back to it.
pub(crate) const ROWLESS_REWIND: QuestId = QuestId(97502);
/// Accepted only by a GM: shaped like 7604502, it finishes once `MAIN` has finished.
pub(crate) const PARENT_WAIT_QUEST: QuestId = QuestId(97601);
const PARENT_WAIT_MAIN: MainQuestId = MainQuestId(976);
/// Accepted only by a GM: shaped like 60214, it finishes while `MAIN` is under way.
pub(crate) const PARENT_NONE_QUEST: QuestId = QuestId(97701);
const PARENT_NONE_MAIN: MainQuestId = MainQuestId(977);
/// Accepted only by a GM: shaped like 400625, it finishes once events items 10101 and 10107 are.
pub(crate) const EVENTS_QUEST: QuestId = QuestId(97901);
const EVENTS_MAIN: MainQuestId = MainQuestId(979);
/// Accepted only by a GM: 501124's shape, finished once Abyss war level 10 runs (state 3).
pub(crate) const ABYSS_LEVEL_QUEST: QuestId = QuestId(98601);
/// Accepted only by a GM: 501302's shape, finished once limit region 20238015 starts (state 3).
pub(crate) const ABYSS_REGION_QUEST: QuestId = QuestId(98602);
/// The level `ABYSS_LEVEL_QUEST` waits on, with a `QuestAbyssWarLevelExcelConfigData` row.
pub(crate) const ABYSS_LEVEL: u32 = 10;
/// The region `ABYSS_REGION_QUEST` waits on, named by `ABYSS_LEVEL`'s row.
pub(crate) const ABYSS_REGION: u32 = 20238015;
const ABYSS_MAIN: MainQuestId = MainQuestId(986);
/// 7.2's first two `AnecdoteExcelConfigData` rows, in area 1, the first standing on `HELD_PLACE`.
pub(crate) const ANECDOTE: u32 = 100001;
/// Follows `ANECDOTE`.
pub(crate) const OTHER_ANECDOTE: u32 = 100002;
/// Whom both are listed under.
pub(crate) const ANECDOTE_NPC: NpcId = NpcId(9801);
/// Follows `OTHER_ANECDOTE`, and can't be open beside `ANECDOTE`.
pub(crate) const RIVAL_ANECDOTE: u32 = 100003;
pub(crate) const RIVAL_NPC: NpcId = NpcId(9802);
pub(crate) const ANECDOTE_AREA: u32 = 1;
/// 7.2's `ANECDOTE_GUIDE_PARENT_QUEST_ID`, which no test main finishes.
pub(crate) const ANECDOTE_GUIDE: MainQuestId = MainQuestId(72738);

/// Accepted only by a GM, as are the waiters below, and holds `HELD_NPC` and `HELD_PLACE`.
pub(crate) const HOLDER_QUEST: QuestId = QuestId(98701);
pub(crate) const HOLDER_MAIN: MainQuestId = MainQuestId(987);
/// Lists `HELD_NPC` as shared, and is accepted while `SHARE_VAR` is 1.
pub(crate) const SHARER_QUEST: QuestId = QuestId(98801);
const SHARER_MAIN: MainQuestId = MainQuestId(988);
/// Lists `HELD_NPC` as exclusive, as does `SECOND_WAITER`.
pub(crate) const WAITER_QUEST: QuestId = QuestId(98901);
const WAITER_MAIN: MainQuestId = MainQuestId(989);
pub(crate) const SECOND_WAITER: QuestId = QuestId(99001);
const SECOND_WAITER_MAIN: MainQuestId = MainQuestId(990);
/// Lists `HELD_PLACE` as exclusive.
pub(crate) const PLACE_WAITER: QuestId = QuestId(99101);
pub(crate) const PLACE_WAITER_MAIN: MainQuestId = MainQuestId(991);
pub(crate) const HELD_NPC: NpcId = NpcId(9870);
/// `SHARER_QUEST` is accepted while this global var is 1.
pub(crate) const SHARE_VAR: u32 = 9870;
pub(crate) const HELD_PLACE: u32 = 987;
/// Lists `LOOP_NPC` as both exclusive and shared, and is accepted while `SHARE_VAR` is 1.
pub(crate) const SELF_SHARER: QuestId = QuestId(99201);
const SELF_SHARER_MAIN: MainQuestId = MainQuestId(992);
const LOOP_NPC: NpcId = NpcId(9920);
/// Each holds the NPC the other shares, and both are accepted while `SHARE_VAR` is 1.
pub(crate) const MUTUAL_FIRST: QuestId = QuestId(99301);
pub(crate) const MUTUAL_SECOND: QuestId = QuestId(99302);
const MUTUAL_MAIN: MainQuestId = MainQuestId(993);
const MUTUAL_FIRST_NPC: NpcId = NpcId(9930);
const MUTUAL_SECOND_NPC: NpcId = NpcId(9931);
/// The GM-only root holds the NPC both middles share, and the tail shares each middle's own NPC.
pub(crate) const CONVERGE_ROOT: QuestId = QuestId(99401);
pub(crate) const CONVERGE_LEFT: QuestId = QuestId(99402);
pub(crate) const CONVERGE_RIGHT: QuestId = QuestId(99403);
pub(crate) const CONVERGE_TAIL: QuestId = QuestId(99404);
const CONVERGE_MAIN: MainQuestId = MainQuestId(994);
const CONVERGE_ROOT_NPC: NpcId = NpcId(9940);
const CONVERGE_LEFT_NPC: NpcId = NpcId(9941);
const CONVERGE_RIGHT_NPC: NpcId = NpcId(9942);

/// Accepted only by a GM, and its finish accepts every `FAN_STEPS` step and `FAN_AFTER` together.
pub(crate) const FAN_GATE: QuestId = QuestId(94501);
const FAN_GATE_MAIN: MainQuestId = MainQuestId(945);
/// Main 303's shape: parallel steps, all entrances waiting on the same finished quest.
const FAN_MAIN: MainQuestId = MainQuestId(946);
pub(crate) const FAN_STEPS: u32 = 70;
/// In another main, with `FAN_FOLLOW` accepted once it is unfinished.
pub(crate) const FAN_AFTER: QuestId = QuestId(94701);
const FAN_AFTER_MAIN: MainQuestId = MainQuestId(947);
pub(crate) const FAN_FOLLOW: QuestId = QuestId(94702);

/// Quest 398's shape: three steps in turn, each adding 1 to `COUNTED` as it finishes.
const COUNTER_MAIN: MainQuestId = MainQuestId(948);
/// GM-only, and its finish accepts the first producer, `COUNTER` and `COUNTER_NEXT` together.
pub(crate) const COUNTER_GATE: QuestId = QuestId(94801);
pub(crate) const COUNTER_PRODUCERS: [QuestId; 3] = [QuestId(94802), QuestId(94803), QuestId(94804)];
/// Accepted with the first producer, finished at 3, then adds 1 to `COUNTED_NEXT`.
pub(crate) const COUNTER: QuestId = QuestId(94805);
/// Accepted with `COUNTER`, finished at 1.
pub(crate) const COUNTER_NEXT: QuestId = QuestId(94806);
/// The fan seed's chain: accepted on the last producer's finish, after every increment.
pub(crate) const COUNTER_LATE: QuestId = QuestId(94807);
const COUNTED: i64 = 948_051;
const COUNTED_NEXT: i64 = 948_061;

/// 303202's shape: accepted only by a GM, finished by renaming `WANDERER` through `RENAME`.
pub(crate) const RENAME_QUEST: QuestId = QuestId(95001);
const RENAME_MAIN: MainQuestId = MainQuestId(950);
pub(crate) const RENAME: u32 = 1;
pub(crate) const WANDERER: AvatarId = AvatarId(10_000_075);

/// 7500007's shape: accepted only by a GM, finished by naming the little one, misc rename 2.
pub(crate) const MISC_RENAME_QUEST: QuestId = QuestId(99501);
const MISC_RENAME_MAIN: MainQuestId = MainQuestId(995);
pub(crate) const MISC_RENAME: u32 = 2;

/// 19182's shape: GM-only, finished once `CHECK` succeeds.
pub(crate) const CHECK_QUEST: QuestId = QuestId(99601);
pub(crate) const CHECK_MAIN: MainQuestId = MainQuestId(996);
/// Target 15 on a 20 face die, where `HELD_BONUS` adds 5 and `UNHELD_BONUS` would add 3.
pub(crate) const CHECK: u32 = 9601;
/// A check of another parent quest.
pub(crate) const OTHER_CHECK: u32 = 9602;
pub(crate) const HELD_BONUS: u32 = 960101;
pub(crate) const UNHELD_BONUS: u32 = 960102;

/// Main 356's shape: the middle step sets the glider flag, the last finishes the parent.
pub(crate) const GLIDER_MAIN: MainQuestId = MainQuestId(953);
/// GM-only.
pub(crate) const GLIDER_FIRST: QuestId = QuestId(95301);
pub(crate) const GLIDER_STEP: QuestId = QuestId(95302);
pub(crate) const GLIDER_LAST: QuestId = QuestId(95303);

/// Repeatable, GM-only steps, where the middle one's finish exec rolls back to the first.
pub(crate) const LOOP_MAIN: MainQuestId = MainQuestId(997);
pub(crate) const LOOP_FIRST: QuestId = QuestId(99701);
pub(crate) const LOOP_BACK: QuestId = QuestId(99702);
pub(crate) const LOOP_LAST: QuestId = QuestId(99703);

/// In `HIGH_CHAPTER`, so a GM walk leaves `GRANT_STEP` waiting on the level, as 5034's 503405.
pub(crate) const GRANT_MAIN: MainQuestId = MainQuestId(981);
/// Order 1: opens `GRANTED`, `REOPENED` and `TOGGLED`, closes `CLOSED`, sets `REFRESH_VAR` to 7.
///
/// Opens `GLASSES_TOPIC` too, and `FIRMAMENT` to co-op.
pub(crate) const GRANT_STEP: QuestId = QuestId(98101);
/// Order 2, ends the parent: closes `TOGGLED`.
pub(crate) const GRANT_END: QuestId = QuestId(98102);
/// Order 3: sets `REFRESH_VAR` to 9.
pub(crate) const GRANT_LAST: QuestId = QuestId(98103);
pub(crate) const GRANTED: u32 = 9811;
pub(crate) const CLOSED: u32 = 9812;
pub(crate) const REOPENED: u32 = 9813;
pub(crate) const TOGGLED: u32 = 9814;

/// Accepted while the current avatar stands in `REGION` of `REGION_GROUP`, as 7302301 waits.
pub(crate) const REGION_QUEST: QuestId = QuestId(95401);
const REGION_MAIN: MainQuestId = MainQuestId(954);
pub(crate) const REGION_GROUP: GroupId = GroupId(133303023);
pub(crate) const REGION: ConfigId = ConfigId(23007);

/// 3008's room step, GM-only: finished outside 230 m of a named point, never in rooms 1072-1075.
pub(crate) const ROOM_QUEST: QuestId = QuestId(95501);
const ROOM_MAIN: MainQuestId = MainQuestId(955);
/// 102205's shape, GM-only: fails outside 50 m of a named point.
pub(crate) const RANGE_QUEST: QuestId = QuestId(95601);
const RANGE_MAIN: MainQuestId = MainQuestId(956);
/// Its guide marks a place and it has no finish content.
pub(crate) const ARRIVAL_QUEST: QuestId = QuestId(97001);
const ARRIVAL_MAIN: MainQuestId = MainQuestId(970);

/// 40702's shape, GM-only in a single-mode main: crickets and a plot, with 7.2's absent comb.
pub(crate) const CRICKET_QUEST: QuestId = QuestId(95701);
const CRICKET_MAIN: MainQuestId = MainQuestId(957);
/// The same step with the comb 3.4 gives 40702, `LOGIC_OR`.
pub(crate) const CRICKET_OR_QUEST: QuestId = QuestId(95801);
const CRICKET_OR_MAIN: MainQuestId = MainQuestId(958);
/// Accepted while the current avatar's element is wind.
pub(crate) const ELEMENT_QUEST: QuestId = QuestId(95901);
const ELEMENT_MAIN: MainQuestId = MainQuestId(959);
/// Accepted while the current avatar can change element.
pub(crate) const CAN_CHANGE_QUEST: QuestId = QuestId(96001);
const CAN_CHANGE_MAIN: MainQuestId = MainQuestId(960);
/// Single-mode, accepted only by a GM, finished on `REFRESH_VAR` reaching 3.
///
/// Only the held one is marked refreshed in single mode only.
pub(crate) const HELD_REFRESH_QUEST: QuestId = QuestId(96101);
const HELD_REFRESH_MAIN: MainQuestId = MainQuestId(961);
pub(crate) const FREE_REFRESH_QUEST: QuestId = QuestId(96201);
const FREE_REFRESH_MAIN: MainQuestId = MainQuestId(962);
/// Repeatable like a commission: `COMMISSION_END` finishes it, `COMMISSION_SIBLING` waits on that.
pub(crate) const COMMISSION_MAIN: MainQuestId = MainQuestId(963);
pub(crate) const COMMISSION_END: QuestId = QuestId(96301);
pub(crate) const COMMISSION_SIBLING: QuestId = QuestId(96302);
/// Shaped like commission 24007 with the 3.4 rows, each step also on `COMMISSION_TASK`.
pub(crate) const STARTED_COMMISSION_MAIN: MainQuestId = MainQuestId(968);
/// The same steps with the seed's rows, which lack `DAILY_TASK_START`.
pub(crate) const SEEDED_COMMISSION_MAIN: MainQuestId = MainQuestId(969);
/// Has no row: `DAILY_TASK_START` reads only the held tasks.
pub(crate) const COMMISSION_TASK: u32 = 9104;
/// A global var no login accept writes, unlike 9001.
pub(crate) const REFRESH_VAR: u32 = 9005;
/// Shaped like 14034's 1403406: fails once `BRANCH_VAR` leaves 2 or `SIDE_VAR` leaves 0.
pub(crate) const BRANCH_QUEST: QuestId = QuestId(96401);
const BRANCH_MAIN: MainQuestId = MainQuestId(964);
/// The same step with the fail comb the 7.2 data leaves out, AND.
pub(crate) const BRANCH_AND_QUEST: QuestId = QuestId(96501);
const BRANCH_AND_MAIN: MainQuestId = MainQuestId(965);
pub(crate) const BRANCH_VAR: u32 = 9006;
pub(crate) const SIDE_VAR: u32 = 9007;
/// Shaped like 7526703: fails on getting off `RIDE_VEHICLE`, a team wipe or a teleport.
pub(crate) const RIDE_QUEST: QuestId = QuestId(96601);
const RIDE_MAIN: MainQuestId = MainQuestId(966);
/// The same step with the fail comb the 7.2 data leaves out, AND.
pub(crate) const RIDE_AND_QUEST: QuestId = QuestId(96701);
const RIDE_AND_MAIN: MainQuestId = MainQuestId(967);
pub(crate) const RIDE_VEHICLE: u32 = 45003053;

/// A closed map area of scene 3.
pub(crate) const MAP_AREA: u32 = 7;

/// A material of the test pack.
pub(crate) const MATERIAL: ItemId = ItemId(100305);
/// Two `MATERIAL_CRICKET` materials, 407's kind.
pub(crate) const CRICKET: ItemId = ItemId(100121);
pub(crate) const OTHER_CRICKET: ItemId = ItemId(100122);
/// Accepted only by a GM: `TALK_STEP` finishes on `TALK_FINISH`, `TALK_NEXT` on `TALK_ANY`.
const TALK_MAIN: MainQuestId = MainQuestId(931);
pub(crate) const TALK_STEP: QuestId = QuestId(93101);
pub(crate) const TALK_NEXT: QuestId = QuestId(93102);
/// Offered on `TALK_WAITED`, while `TALK_UNOFFERED` also waits on a cond that never holds.
const TALKED_MAIN: MainQuestId = MainQuestId(932);
pub(crate) const TALKED_INTO: QuestId = QuestId(93201);
pub(crate) const TALK_UNOFFERED: QuestId = QuestId(93202);
/// Accepted only by a GM, finished by `GIVE_EXACT`.
const GIVE_MAIN: MainQuestId = MainQuestId(933);
pub(crate) const GIVE_QUEST: QuestId = QuestId(93301);
/// Accepted only by a GM, finished or failed by `BARGAIN`, failed under its top price too.
const BARGAIN_MAIN: MainQuestId = MainQuestId(934);
pub(crate) const BARGAIN_QUEST: QuestId = QuestId(93401);
/// Owns `TALK_SKIP`, whose execs block it.
pub(crate) const TALK_GAPPED_MAIN: MainQuestId = MainQuestId(935);
/// Saves itself, then sets global var 9001 to 1 and adds 2.
pub(crate) const TALK_SAVE: TalkId = TalkId(93111);
/// Sets `MAIN`'s quest var 1 to 5 and adds 2.
pub(crate) const TALK_QUEST_VAR: TalkId = TalkId(93112);
/// Sets global var 9001 to 4, fails on `REWIND_MAIN`, which is not live, then would set it to 9.
pub(crate) const TALK_BAD: TalkId = TalkId(93113);
/// `TALK_EXEC_NONE` and a name this build cannot parse, both skipped, then 9001 to 6.
pub(crate) const TALK_SKIP: TalkId = TalkId(93114);
pub(crate) const TALK_FINISH: TalkId = TalkId(93115);
pub(crate) const TALK_ANY: TalkId = TalkId(93116);
pub(crate) const TALK_WAITED: TalkId = TalkId(93117);
/// The entity a talk without a gadget exec is held with.
pub(crate) const NPC: EntityId = EntityId::from_raw(0x1800_0001);
/// Sets the talk state of gadget 249014 of group 133107249 to 24901401.
pub(crate) const TALK_GADGET: TalkId = TalkId(93118);
/// Names config 0 of group 0, a gadget off any group.
pub(crate) const TALK_LOOSE_GADGET: TalkId = TalkId(93119);
/// Two `MATERIAL`, taken.
pub(crate) const GIVE_EXACT: u32 = 9301;
/// One `MATERIAL`, taken, repeatable and restarted once given.
pub(crate) const GIVE_RESET: u32 = 9302;
/// One `MATERIAL`, kept, yet repeatable: refused.
pub(crate) const GIVE_KEEP: u32 = 9303;
/// A gadget giving of one `MATERIAL`, taken, repeatable and taken back.
pub(crate) const GIVE_GADGET: u32 = 9304;
/// Sells `MATERIAL` for 100 to 200, mood 80 to 90, space 50, failed under mood 30.
pub(crate) const BARGAIN: u32 = 93;
/// City 1 opens on `DAILY_CITY_QUEST`, and the first refresh issues both daily tasks.
pub(crate) const DAILY_SCENE: u32 = 9101;
pub(crate) const DAILY_QUEST: u32 = 9102;
/// The common pool's one weighted task, drawn by every refresh past the first.
pub(crate) const DAILY_COMMON: u32 = 9103;
pub(crate) const DAILY_GROUP: GroupId = GroupId(133000101);
/// Accepted by `DAILY_TASK_START` of `DAILY_QUEST`.
pub(crate) const DAILY_QUEST_STEP: QuestId = QuestId(93601);
pub(crate) const DAILY_MAIN: MainQuestId = MainQuestId(936);
pub(crate) const DAILY_CITY_QUEST: QuestId = QuestId(93701);
const DAILY_CITY_MAIN: MainQuestId = MainQuestId(937);
/// In `CHAPTER`, waits on `QUEST`, and unlocking it accepts `LINE_QUEST`.
pub(crate) const LINE: u32 = 1;
pub(crate) const LINE_QUEST: QuestId = QuestId(93801);
const LINE_MAIN: MainQuestId = MainQuestId(938);
/// In `HIGH_CHAPTER`, no pre quests.
pub(crate) const LINE_HIGH: u32 = 2;
/// Waits on `LINE_HIGH` in a main of `HIGH_CHAPTER`, so that chapter's pre-open accepts it too.
pub(crate) const HIGH_LINE_QUEST: QuestId = QuestId(92401);
const HIGH_LINE_MAIN: MainQuestId = MainQuestId(924);
/// Starts in 2099.
pub(crate) const LINE_LATER: u32 = 3;
/// In `CHAPTER`, waits on `DAILY_CITY_QUEST`, whose main has no chapter, so it never holds.
pub(crate) const LINE_LOOSE: u32 = 4;
/// Open since 2021, needs `QUEST` finished and level 2, costs one `MATERIAL` and has one ending.
pub(crate) const COOP_CHAPTER: u32 = 9401;
/// Start -> `COOP_MIDDLE` -> `COOP_END`, accepting `COOP_QUEST`.
pub(crate) const COOP_POINT: u32 = 940101;
/// Accepts and ends with `COOP_MIDDLE_QUEST`.
pub(crate) const COOP_MIDDLE: u32 = 940102;
/// Finishes with `COOP_ENDING`.
pub(crate) const COOP_END: u32 = 940191;
/// End save points of `COOP_CHAPTER`'s config, of which only the first names an end point.
pub(crate) const COOP_ENDING: u32 = 101;
pub(crate) const COOP_LOOSE_ENDING: u32 = 102;
/// A plain save point of `COOP_CHAPTER`'s config.
pub(crate) const COOP_SAVE: u32 = 201;
/// Start values: confidence 3 (max 5), temp var 1 at 2.
pub(crate) const COOP_CONFIDENCE: u32 = 3;
pub(crate) const COOP_MAX_CONFIDENCE: u32 = 5;
/// Opens in 2099.
pub(crate) const COOP_LATER: u32 = 9402;
/// Of series 94, `COOP_CHAPTER`'s.
pub(crate) const COOP_MAIN: MainQuestId = MainQuestId(939);
/// GM-only, in `COOP_MAIN`.
pub(crate) const COOP_QUEST: QuestId = QuestId(93901);
/// GM-only, in `COOP_MAIN`.
pub(crate) const COOP_MIDDLE_QUEST: QuestId = QuestId(93902);
/// Accepted by `MAIN_COOP_START` of `COOP_CHAPTER`, finished on reaching `COOP_SAVE`.
pub(crate) const COOP_OPENING: QuestId = QuestId(93903);
/// A rewind step of `COOP_MIDDLE` only, accepted once `COOP_MIDDLE_QUEST` runs, like 1900109.
pub(crate) const COOP_FOLLOW: QuestId = QuestId(93904);
/// `COOP_CHAPTER`'s, no conds, grants `COOP_REWARD_ITEMS`.
pub(crate) const COOP_REWARD: u32 = 94001;
/// `COOP_CHAPTER`'s picture, unlocked and shown once `COOP_END` finishes.
pub(crate) const COOP_CG: u32 = 9401001;
/// Each task drops one `MATERIAL` and shows this reward.
pub(crate) const DAILY_PREVIEW: RewardId = RewardId(91);
pub(crate) const SCORE_PREVIEW: RewardId = RewardId(92);
pub(crate) const DAILY_REVISE_LEVEL: u32 = 7;
/// The score talk, where the test `PARAM` row issues 2 tasks a day, scores at 3, rewards up to 4.
pub(crate) const DAILY_SCORE_TALK: TalkId = TalkId(93118);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TestHandlers {
    Accept,
    Refuse,
}

fn cond(kind: QuestCondType, params: &[i64]) -> QuestCond {
    QuestCond {
        kind: TypeName::Known(kind),
        params: params.to_vec(),
        ..QuestCond::default()
    }
}

pub(crate) fn content(kind: QuestContentType, params: &[i64]) -> QuestContent {
    QuestContent {
        kind: TypeName::Known(kind),
        params: params.to_vec(),
        ..QuestContent::default()
    }
}

/// The plot id each test step's `FINISH_PLOT` waits on: its own quest id.
pub(crate) fn plot(quest: QuestId) -> i64 {
    i64::from(quest.0)
}

fn sub(id: QuestId, main: MainQuestId, order: u32, conds: Vec<QuestCond>) -> SubQuestRow {
    SubQuestRow {
        id,
        main,
        order,
        accept: Some(AcceptData {
            cond_comb: LogicType::None,
            conds,
            begin_exec: Vec::new(),
            source: OverlaySource::Curated,
        }),
        finish_cond: vec![content(QuestContentType::FinishPlot, &[plot(id)])],
        ..SubQuestRow::default()
    }
}

fn main_row(id: MainQuestId, active_mode: PlayMode) -> MainQuestRow {
    let chapter_id = match id {
        MAIN => Some(CHAPTER),
        HIGH_MAIN | HIGH_LINE_MAIN | GRANT_MAIN => Some(HIGH_CHAPTER),
        _ => None,
    };

    let res_id = match id {
        MAIN => MAIN_COLLECTION,
        HIGH_MAIN | SINGLE => PAIR_COLLECTION,
        _ => 0,
    };

    let reward_id_list = if id == MAIN { vec![REWARD] } else { Vec::new() };

    MainQuestRow {
        id,
        active_mode,
        chapter_id,
        res_id,
        reward_id_list,
        ..MainQuestRow::default()
    }
}

pub(crate) fn test_tables() -> QuestTables {
    let level = || vec![cond(QuestCondType::PlayerLevelEqualGreater, &[1])];
    let state = |quest: QuestId, state: QuestState| {
        vec![cond(
            QuestCondType::StateEqual,
            &[i64::from(quest.0), i64::from(state.code())],
        )]
    };

    let set_global = |key: &str, value: &str| QuestExec {
        kind: TypeName::Known(QuestExecType::SetQuestGlobalVar),
        params: vec![key.into(), value.into()],
    };

    let mut first = sub(QUEST, MAIN, 1, level());
    first.fail_cond = vec![content(QuestContentType::TeamDead, &[0, 0])];
    first.finish_exec = vec![set_global("9002", "5")];
    first.fail_parent = true;
    first.is_rewind = true;
    let mut last = sub(NEXT, MAIN, 2, state(QUEST, QuestState::Finished));
    last.finish_parent = true;
    let after_fail = sub(AFTER_FAIL, MAIN, 3, state(QUEST, QuestState::Failed));

    let mut blocked = sub(BLOCKED_QUEST, MainQuestId(904), 1, level());
    blocked.finish_cond = vec![QuestContent {
        kind: TypeName::Unknown("QUEST_CONTENT_LATER".into()),
        ..QuestContent::default()
    }];

    let mut rewind = sub(REWIND, REWIND_MAIN, 1, level());
    rewind.is_rewind = true;
    if let Some(accept) = &mut rewind.accept {
        accept.begin_exec = vec![set_global("9001", "7")];
    }

    let rewind_next = sub(
        REWIND_NEXT,
        REWIND_MAIN,
        2,
        state(REWIND, QuestState::Finished),
    );

    let mut step = sub(STEP, REPEAT_MAIN, 1, level());
    step.finish_parent = true;
    let parallel = sub(
        PARALLEL,
        REPEAT_MAIN,
        2,
        state(STEP, QuestState::Unfinished),
    );

    let not_state = |quest: QuestId, state: QuestState| {
        vec![cond(
            QuestCondType::StateNotEqual,
            &[i64::from(quest.0), i64::from(state.code())],
        )]
    };

    let mut subs = vec![
        first,
        last,
        after_fail,
        sub(SINGLE_QUEST, SINGLE, 1, level()),
        blocked,
        rewind,
        rewind_next,
        sub(HIGH_QUEST, HIGH_MAIN, 1, level()),
        step,
        parallel,
        sub(
            ENTRANCE,
            ENTRANCE_MAIN,
            1,
            state(BLOCKED_QUEST, QuestState::Finished),
        ),
        sub(
            MIDDLE,
            ENTRANCE_MAIN,
            2,
            not_state(ENTRANCE, QuestState::Finished),
        ),
        sub(
            WATCH_SINGLE,
            WATCH_MAIN,
            1,
            not_state(SINGLE_QUEST, QuestState::Unfinished),
        ),
        sub(
            WATCH_REWIND,
            WATCH_MAIN,
            2,
            not_state(REWIND_NEXT, QuestState::Unfinished),
        ),
    ];
    let mut var_step = sub(
        VAR_QUEST,
        VAR_MAIN,
        1,
        state(QuestId(4242), QuestState::Finished),
    );
    var_step.finish_cond = vec![content(QuestContentType::QuestGlobalVarEqual, &[9001, 3])];
    var_step.fail_cond = vec![content(QuestContentType::QuestVarEqual, &[0, 2])];
    subs.push(var_step);
    let tag = |tag: i64| vec![cond(QuestCondType::SceneLevelTagEq, &[tag])];
    let mut tag_step = sub(TAG_QUEST, TAG_MAIN, 1, tag(7));
    tag_step.finish_cond = vec![content(QuestContentType::SceneLevelTagEq, &[8])];
    subs.push(tag_step);
    let history = vec![cond(
        QuestCondType::HistoryGotAnyItem,
        &[i64::from(MATERIAL.0)],
    )];
    subs.push(sub(HISTORY_QUEST, HISTORY_MAIN, 1, history));
    let present = vec![cond(QuestCondType::PresentAtSpecificScene, &[20299, 0])];
    subs.push(sub(PRESENT_QUEST, PRESENT_MAIN, 1, present));
    let mut present_step = sub(
        PRESENT_STEP,
        PRESENT_STEP_MAIN,
        1,
        state(QuestId(4242), QuestState::Finished),
    );
    present_step.finish_cond = vec![content(
        QuestContentType::PresentAtSpecificScene,
        &[20299, 0],
    )];
    subs.push(present_step);
    let lua = vec![cond(QuestCondType::LuaNotify, &[42])];
    subs.push(sub(LUA_QUEST, LUA_MAIN, 1, lua));
    let mut progress = sub(PROGRESS_QUEST, PROGRESS_MAIN, 1, level());
    progress.finish_cond = vec![QuestContent {
        count: 2,
        ..content(QuestContentType::AddQuestProgress, &[100005, 0])
    }];

    subs.push(progress);
    let mut gain = sub(
        GAIN_QUEST,
        GAIN_MAIN,
        1,
        state(QuestId(4242), QuestState::Finished),
    );
    gain.finish_exec = vec![QuestExec {
        kind: TypeName::Known(QuestExecType::DelPackItem),
        params: vec![MATERIAL.0.to_string().into(), "1".into()],
    }];

    gain.gain_items = vec![ItemCount { item: MATERIAL, count: 2 }];
    subs.push(gain);
    subs.extend(time_subs(&state));
    subs.extend(dungeon_subs(&state, &level));
    subs.extend(begin_trial_subs(&state));
    subs.push(mirror_sub(&state));
    subs.extend(lending_subs(&state));
    subs.extend(shooter_subs(&state));
    subs.extend(placed_subs(&state));
    subs.extend(task_subs(&state, &level));
    subs.extend(rollback_subs(&state));
    subs.extend(leave_scene_subs(&state));
    subs.extend(team_dead_subs(&state));
    subs.extend(bounce_subs(&state));
    subs.extend(encore_subs(&state));
    subs.extend(round_subs(&state));
    subs.extend(spin_subs(&state));
    subs.extend(fan_subs(&state));
    subs.extend(counter_subs(&state));
    subs.extend(occupancy_subs(&state));
    subs.extend(assignment_subs());
    let mut city = sub(
        CITY_QUEST,
        CITY_MAIN,
        1,
        vec![cond(QuestCondType::CityLevelEqualGreater, &[1, 2])],
    );
    city.finish_cond = vec![content(QuestContentType::CityLevelUp, &[1, 3])];
    subs.push(city);
    let collected = vec![cond(QuestCondType::AranaraCollectionStateEq, &[1, 1, 2])];
    subs.push(sub(ARANARA_QUEST, ARANARA_MAIN, 1, collected));
    let ended = vec![cond(
        QuestCondType::ActivityEnd,
        &[i64::from(ENDED_SCHEDULE), 0, 0, 0, 0],
    )];
    subs.push(sub(ACTIVITY_END_QUEST, ACTIVITY_END_MAIN, 1, ended));
    let overflowed = vec![cond(
        QuestCondType::GcgExpOverflow,
        &[i64::from(GCG_LOCK_LEVEL)],
    )];
    let mut gcg = sub(GCG_QUEST, GCG_MAIN, 1, overflowed);
    gcg.finish_cond = vec![content(QuestContentType::GcgLevelWin, &[20001, 1])];
    subs.push(gcg);
    let one_held = vec![cond(
        QuestCondType::ItemNumEqual,
        &[i64::from(MATERIAL.0), 1],
    )];
    subs.push(sub(ITEM_COUNT_QUEST, ITEM_COUNT_MAIN, 1, one_held));
    let var_moved = vec![cond(QuestCondType::QuestGlobalVarNotEqual, &[9001, 0])];
    subs.push(sub(GLOBAL_NOT_QUEST, GLOBAL_NOT_MAIN, 1, var_moved));
    let between = vec![cond(
        QuestCondType::StateInterval,
        &[i64::from(QUEST.0), i64::from(NEXT.0)],
    )];
    subs.push(sub(INTERVAL_QUEST, INTERVAL_MAIN, 1, between));
    let parent_var_moved = vec![cond(
        QuestCondType::QuestVarNotEqual,
        &[0, 0, i64::from(MAIN.0)],
    )];
    subs.push(sub(VAR_READER_QUEST, VAR_READER_MAIN, 1, parent_var_moved));
    let in_climate = vec![cond(QuestCondType::CurClimate, &[1, 7])];
    subs.push(sub(CLIMATE_QUEST, CLIMATE_MAIN, 1, in_climate));
    let limit_reached = vec![cond(QuestCondType::WorldLevelReach, &[1])];
    subs.push(sub(WORLD_LEVEL_QUEST, WORLD_LEVEL_MAIN, 1, limit_reached));
    let amber = i64::from(AMBER.0);
    let close_friend = vec![cond(QuestCondType::AvatarFetterEqualGreater, &[amber, 3])];
    subs.push(sub(FETTER_QUEST, FETTER_MAIN, 1, close_friend));
    let bought = vec![cond(QuestCondType::IntelligenceShopItemHasBought, &[4])];
    subs.push(sub(INTEL_QUEST, INTEL_MAIN, 1, bought));
    let scanned = vec![cond(
        QuestCondType::CuratoriumIntelligenceFinishScan,
        &[670_005, amber],
    )];
    subs.push(sub(SCANNED_QUEST, SCANNED_MAIN, 1, scanned));
    let holds_amber = vec![cond(QuestCondType::PlayerHaveAvatar, &[amber])];
    subs.push(sub(HAVE_AVATAR_QUEST, HAVE_AVATAR_MAIN, 1, holds_amber));
    let in_region = vec![cond(
        QuestCondType::PlayerEnterRegion,
        &[i64::from(REGION_GROUP.0), i64::from(REGION.0), 0, 0, 0],
    )];
    subs.push(sub(REGION_QUEST, REGION_MAIN, 1, in_region));
    let wind = i64::from(ElementType::Wind.code());
    let in_wind = vec![cond(QuestCondType::AvatarElementEqual, &[wind])];
    subs.push(sub(ELEMENT_QUEST, ELEMENT_MAIN, 1, in_wind));
    let can_change = vec![cond(QuestCondType::AvatarCanChangeElement, &[1])];
    subs.push(sub(CAN_CHANGE_QUEST, CAN_CHANGE_MAIN, 1, can_change));
    let mut room = sub(
        ROOM_QUEST,
        ROOM_MAIN,
        1,
        state(QuestId(4242), QuestState::Finished),
    );
    room.finish_cond = vec![QuestContent {
        param_str: "Q3007CityCenterPos;1072,1073,1074,1075".into(),
        ..content(QuestContentType::LeaveSceneRangeAndRoom, &[3, 230])
    }];

    subs.push(room);
    let mut range = sub(
        RANGE_QUEST,
        RANGE_MAIN,
        1,
        state(QuestId(4242), QuestState::Finished),
    );
    range.fail_cond = vec![QuestContent {
        param_str: "Q102204Lily".into(),
        ..content(QuestContentType::LeaveSceneRange, &[3, 50])
    }];

    subs.push(range);
    subs.push(SubQuestRow {
        finish_cond: Vec::new(),
        guide: QuestGuide {
            kind: "QUEST_GUIDE_LOCATION".into(),
            params: vec!["[3_5663:3030.5,439.5,3351.0]".into(), "30".into()],
            scene_id: SceneId(3),
        },
        ..sub(
            ARRIVAL_QUEST,
            ARRIVAL_MAIN,
            1,
            state(QuestId(4242), QuestState::Finished),
        )
    });
    subs.push(SubQuestRow {
        accept: None,
        ..sub(FORCED_ENTRANCE, FORCED_MAIN, 1, Vec::new())
    });

    let forced_next = state(FORCED_ENTRANCE, QuestState::Finished);
    subs.push(sub(FORCED_NEXT, FORCED_MAIN, 2, forced_next));
    let high = vec![cond(
        QuestCondType::PlayerLevelEqualGreater,
        &[i64::from(HIGH_LEVEL)],
    )];
    subs.push(sub(FORCED_SIDE, FORCED_MAIN, 3, high));
    let talked = vec![cond(QuestCondType::CompleteTalk, &[94411])];
    subs.push(sub(FORCED_TALKED, FORCED_MAIN, 4, talked));
    let counted = |id, order| SubQuestRow {
        accept: None,
        finish_cond: vec![QuestContent {
            count: 2,
            ..content(QuestContentType::AddQuestProgress, &[100005, 0])
        }],
        ..sub(id, ROWLESS_MAIN, order, Vec::new())
    };

    subs.push(counted(ROWLESS_STEP, 1));
    subs.push(SubQuestRow { is_rewind: true, ..counted(ROWLESS_REWIND, 2) });
    let gm_only = state(QuestId(4242), QuestState::Finished);
    let mut gain_count = sub(GAIN_COUNT_QUEST, GAIN_COUNT_MAIN, 1, gm_only.clone());
    gain_count.is_rewind = true;
    gain_count.finish_cond = vec![QuestContent {
        count: 3,
        ..content(
            QuestContentType::ExhibitionAccumulateGtEq,
            &[i64::from(GAIN_EXHIBITION)],
        )
    }];
    subs.push(gain_count);

    let mut parent_wait = sub(PARENT_WAIT_QUEST, PARENT_WAIT_MAIN, 1, gm_only);
    parent_wait.finish_cond = vec![content(
        QuestContentType::ParentQuestStateEqual,
        &[i64::from(MAIN.0), 1],
    )];
    subs.push(parent_wait);
    let mut parent_none = sub(
        PARENT_NONE_QUEST,
        PARENT_NONE_MAIN,
        1,
        state(QuestId(4242), QuestState::Finished),
    );
    parent_none.finish_cond = vec![content(
        QuestContentType::ParentQuestStateEqual,
        &[i64::from(MAIN.0), 0],
    )];
    subs.push(parent_none);
    let mut events = sub(
        EVENTS_QUEST,
        EVENTS_MAIN,
        1,
        state(QuestId(4242), QuestState::Finished),
    );
    events.finish_cond = vec![QuestContent {
        param_str: "10101,10107".into(),
        ..content(QuestContentType::EventsItemStatus, &[4004, 1])
    }];

    subs.push(events);
    let mut abyss_level = sub(
        ABYSS_LEVEL_QUEST,
        ABYSS_MAIN,
        1,
        state(QuestId(4242), QuestState::Finished),
    );
    abyss_level.finish_cond = vec![content(
        QuestContentType::AbyssWarLevelStateEqual,
        &[i64::from(ABYSS_LEVEL), 3],
    )];
    let mut abyss_region = sub(
        ABYSS_REGION_QUEST,
        ABYSS_MAIN,
        2,
        state(QuestId(4242), QuestState::Finished),
    );
    abyss_region.finish_cond = vec![content(
        QuestContentType::AbyssWarLimitReigonStateEqual,
        &[i64::from(ABYSS_REGION), 3],
    )];
    subs.extend([abyss_level, abyss_region]);
    let mut rename = sub(
        RENAME_QUEST,
        RENAME_MAIN,
        1,
        state(QuestId(4242), QuestState::Finished),
    );
    rename.finish_cond = vec![content(
        QuestContentType::AvatarRenameComplete,
        &[i64::from(RENAME), 0],
    )];
    subs.push(rename);
    let mut misc_rename = sub(
        MISC_RENAME_QUEST,
        MISC_RENAME_MAIN,
        1,
        state(QuestId(4242), QuestState::Finished),
    );
    misc_rename.finish_cond = vec![content(
        QuestContentType::MiscRenameComplete,
        &[i64::from(MISC_RENAME), 0],
    )];
    subs.push(misc_rename);
    let mut checked = sub(
        CHECK_QUEST,
        CHECK_MAIN,
        1,
        state(QuestId(4242), QuestState::Finished),
    );
    checked.finish_cond = vec![content(
        QuestContentType::QuestCheckEqual,
        &[i64::from(CHECK), 1],
    )];
    subs.push(checked);
    for (quest, main) in [
        (HIDDEN_QUEST, HIDDEN_MAIN),
        (LAST_HIDDEN_QUEST, LAST_HIDDEN_MAIN),
    ] {
        let never = state(QuestId(4242), QuestState::Finished);
        subs.push(sub(quest, main, 1, never));
    }
    subs.extend(glider_subs(&state));
    subs.extend(loop_subs(&state));
    subs.extend(grant_subs(&state));
    subs.extend(cricket_subs(&state));
    subs.extend(refresh_subs(&state));
    subs.extend(multi_fail_subs(&state));
    let mut commission_end = sub(COMMISSION_END, COMMISSION_MAIN, 1, level());
    commission_end.finish_parent = true;
    let after_end = state(COMMISSION_END, QuestState::Finished);
    let commission_sibling = sub(COMMISSION_SIBLING, COMMISSION_MAIN, 2, after_end);
    subs.extend([commission_end, commission_sibling]);
    subs.extend(commission_steps(
        STARTED_COMMISSION_MAIN,
        TaskStart::EveryStep,
    ));
    subs.extend(commission_steps(
        SEEDED_COMMISSION_MAIN,
        TaskStart::EntranceOnly,
    ));

    let mut repeat = main_row(REPEAT_MAIN, PlayMode::All);
    repeat.repeatable = true;
    let mut commission = main_row(COMMISSION_MAIN, PlayMode::All);
    commission.repeatable = true;
    let commission_iq = |id| MainQuestRow {
        kind: MainQuestType::Daily,
        repeatable: true,
        ..main_row(id, PlayMode::All)
    };

    let mut mains = vec![
        MainQuestRow {
            video_key: VIDEO_KEY,
            aes_key: AES_KEY.into(),
            ..main_row(MAIN, PlayMode::All)
        },
        main_row(SINGLE, PlayMode::Single),
        main_row(MainQuestId(904), PlayMode::All),
        MainQuestRow {
            show_type: QuestShowType::Hidden,
            ..main_row(HIDDEN_MAIN, PlayMode::All)
        },
        MainQuestRow {
            show_type: QuestShowType::Hidden,
            ..main_row(LAST_HIDDEN_MAIN, PlayMode::All)
        },
        main_row(REWIND_MAIN, PlayMode::All),
        main_row(HIGH_MAIN, PlayMode::All),
        repeat,
        main_row(ENTRANCE_MAIN, PlayMode::All),
        main_row(WATCH_MAIN, PlayMode::All),
        main_row(VAR_MAIN, PlayMode::All),
        main_row(TAG_MAIN, PlayMode::All),
        main_row(HISTORY_MAIN, PlayMode::All),
        main_row(TALK_MAIN, PlayMode::All),
        main_row(TALKED_MAIN, PlayMode::All),
        main_row(GIVE_MAIN, PlayMode::All),
        main_row(BARGAIN_MAIN, PlayMode::All),
        main_row(TALK_GAPPED_MAIN, PlayMode::All),
        main_row(PROGRESS_MAIN, PlayMode::All),
        main_row(DUNGEON_MAIN, PlayMode::All),
        main_row(DUNGEON_AFTER_MAIN, PlayMode::All),
        main_row(BEGIN_TRIAL_MAIN, PlayMode::All),
        main_row(MIRROR_MAIN, PlayMode::All),
        main_row(LENDING_MAIN, PlayMode::All),
        main_row(SHOOTER_MAIN, PlayMode::All),
        main_row(PLACED_MAINS[0], PlayMode::All),
        main_row(PLACED_MAINS[1], PlayMode::All),
        main_row(GAIN_MAIN, PlayMode::All),
        main_row(PRESENT_MAIN, PlayMode::All),
        main_row(LUA_MAIN, PlayMode::All),
        main_row(ROLLBACK_MAIN, PlayMode::All),
        main_row(LEAVE_MAIN, PlayMode::All),
        main_row(DEAD_MAIN, PlayMode::All),
        main_row(BOUNCE_MAIN, PlayMode::All),
        main_row(ENCORE_MAIN, PlayMode::All),
        main_row(ROUND_MAIN, PlayMode::All),
        main_row(SPIN_MAIN, PlayMode::All),
        main_row(TIME_MAIN, PlayMode::All),
        MainQuestRow {
            kind: MainQuestType::Daily,
            ..main_row(DAILY_MAIN, PlayMode::All)
        },
        main_row(DAILY_CITY_MAIN, PlayMode::All),
        main_row(LINE_MAIN, PlayMode::All),
        main_row(HIGH_LINE_MAIN, PlayMode::All),
        main_row(CITY_MAIN, PlayMode::All),
        main_row(ARANARA_MAIN, PlayMode::All),
        main_row(ACTIVITY_END_MAIN, PlayMode::All),
        main_row(GCG_MAIN, PlayMode::All),
        main_row(CLIMATE_MAIN, PlayMode::All),
        main_row(WORLD_LEVEL_MAIN, PlayMode::All),
        main_row(GAIN_COUNT_MAIN, PlayMode::All),
        main_row(FETTER_MAIN, PlayMode::All),
        main_row(HAVE_AVATAR_MAIN, PlayMode::All),
        main_row(INTEL_MAIN, PlayMode::All),
        main_row(SCANNED_MAIN, PlayMode::All),
        main_row(ITEM_COUNT_MAIN, PlayMode::All),
        main_row(GLOBAL_NOT_MAIN, PlayMode::All),
        main_row(INTERVAL_MAIN, PlayMode::All),
        main_row(VAR_READER_MAIN, PlayMode::All),
        main_row(REGION_MAIN, PlayMode::All),
        main_row(ELEMENT_MAIN, PlayMode::All),
        main_row(CAN_CHANGE_MAIN, PlayMode::All),
        main_row(ROOM_MAIN, PlayMode::All),
        main_row(PRESENT_STEP_MAIN, PlayMode::All),
        main_row(RANGE_MAIN, PlayMode::All),
        main_row(ARRIVAL_MAIN, PlayMode::All),
        main_row(FORCED_MAIN, PlayMode::All),
        main_row(ROWLESS_MAIN, PlayMode::All),
        main_row(PARENT_WAIT_MAIN, PlayMode::All),
        main_row(PARENT_NONE_MAIN, PlayMode::All),
        main_row(EVENTS_MAIN, PlayMode::All),
        main_row(ABYSS_MAIN, PlayMode::All),
        main_row(FAN_GATE_MAIN, PlayMode::All),
        main_row(FAN_MAIN, PlayMode::All),
        main_row(FAN_AFTER_MAIN, PlayMode::All),
        main_row(COUNTER_MAIN, PlayMode::All),
        main_row(HOLDER_MAIN, PlayMode::All),
        main_row(SCHEDULE_MAIN, PlayMode::All),
        main_row(PAGE_MAIN, PlayMode::All),
        main_row(PAGE_STORY_MAIN, PlayMode::Single),
        main_row(STORY_MAIN, PlayMode::All),
        main_row(TOPIC_MAIN, PlayMode::Single),
        main_row(SHARER_MAIN, PlayMode::All),
        main_row(WAITER_MAIN, PlayMode::All),
        main_row(SECOND_WAITER_MAIN, PlayMode::All),
        main_row(PLACE_WAITER_MAIN, PlayMode::All),
        main_row(SELF_SHARER_MAIN, PlayMode::All),
        main_row(MUTUAL_MAIN, PlayMode::All),
        main_row(CONVERGE_MAIN, PlayMode::All),
        main_row(RENAME_MAIN, PlayMode::All),
        main_row(MISC_RENAME_MAIN, PlayMode::All),
        main_row(CHECK_MAIN, PlayMode::All),
        main_row(GLIDER_MAIN, PlayMode::All),
        MainQuestRow {
            repeatable: true,
            ..main_row(LOOP_MAIN, PlayMode::All)
        },
        main_row(GRANT_MAIN, PlayMode::All),
        main_row(CRICKET_MAIN, PlayMode::Single),
        main_row(CRICKET_OR_MAIN, PlayMode::Single),
        main_row(HELD_REFRESH_MAIN, PlayMode::Single),
        main_row(FREE_REFRESH_MAIN, PlayMode::Single),
        main_row(BRANCH_MAIN, PlayMode::All),
        main_row(BRANCH_AND_MAIN, PlayMode::All),
        main_row(RIDE_MAIN, PlayMode::All),
        main_row(RIDE_AND_MAIN, PlayMode::All),
        commission,
        commission_iq(STARTED_COMMISSION_MAIN),
        commission_iq(SEEDED_COMMISSION_MAIN),
        MainQuestRow { series: 94, ..main_row(COOP_MAIN, PlayMode::All) },
    ];
    let chapters = vec![
        ChapterRow {
            id: CHAPTER,
            begin_quest_id: QUEST,
            end_quest_id: NEXT,
            need_player_level: 1,
            ..ChapterRow::default()
        },
        ChapterRow {
            id: HIGH_CHAPTER,
            begin_quest_id: HIGH_QUEST,
            end_quest_id: QuestId(0),
            need_player_level: HIGH_LEVEL,
            activity_id: HIGH_ACTIVITY,
            in_activity_need_player_level: IN_ACTIVITY_LEVEL,
            ..ChapterRow::default()
        },
        ChapterRow {
            id: HIDDEN_CHAPTER,
            begin_quest_id: HIDDEN_QUEST,
            end_quest_id: HIDDEN_QUEST,
            ..ChapterRow::default()
        },
        ChapterRow {
            id: HIDDEN_ENDS_CHAPTER,
            begin_quest_id: HIDDEN_QUEST,
            end_quest_id: LAST_HIDDEN_QUEST,
            ..ChapterRow::default()
        },
    ];
    let global_vars = vec![
        QuestGlobalVarRow {
            id: 9001,
            default_value: 0,
            ..QuestGlobalVarRow::default()
        },
        QuestGlobalVarRow {
            id: 9002,
            default_value: 1,
            ..QuestGlobalVarRow::default()
        },
        QuestGlobalVarRow {
            id: BRANCH_VAR,
            default_value: 0,
            ..QuestGlobalVarRow::default()
        },
        QuestGlobalVarRow {
            id: SIDE_VAR,
            default_value: 0,
            ..QuestGlobalVarRow::default()
        },
        QuestGlobalVarRow {
            id: ASSIGNMENT_PART,
            ..QuestGlobalVarRow::default()
        },
        QuestGlobalVarRow {
            id: ASSIGNMENT_AWAY,
            ..QuestGlobalVarRow::default()
        },
        QuestGlobalVarRow {
            id: ASSIGNMENT_BACK,
            ..QuestGlobalVarRow::default()
        },
    ];
    mains.extend(ASSIGNMENTS_IN_ORDER.map(|(_, _, main)| main_row(main, PlayMode::All)));
    let mut tables = QuestTables::new(
        Table::from_rows("mains", mains).unwrap(),
        Table::from_rows("subs", subs).unwrap(),
        Table::from_rows("chapters", chapters).unwrap(),
        Table::from_rows("global vars", global_vars).unwrap(),
    );
    tables.inference = test_inference();
    let collections =
        [MAIN_COLLECTION, PAIR_COLLECTION, EMPTY_COLLECTION].map(|id| QuestResCollectionRow { id });
    tables.res_collections = Table::from_rows("res collections", collections.into()).unwrap();
    tables.talk = test_talks();
    tables.giving = test_givings();
    tables.bargains = Table::from_rows("bargains", vec![test_bargain()]).unwrap();
    tables.daily = test_daily();
    tables.personal_lines = Table::from_rows("personal lines", test_lines()).unwrap();
    tables.coop = test_coop();
    let tribal = TribalChapterRow { id: TRIBAL_ROW, chapter_id: TRIBAL_CHAPTER };
    tables.tribal_chapters = Table::from_rows("tribal chapters", vec![tribal]).unwrap();
    tables.sub_sceneries = Table::from_rows("sub sceneries", test_sub_sceneries()).unwrap();
    tables.holy_soil_regions = Table::from_rows("holy soil", test_holy_soil()).unwrap();
    tables.places = Table::from_rows("places", test_places()).unwrap();
    let level = |level_id, limit_region_id| AbyssWarLevelRow { level_id, limit_region_id };
    let levels = vec![level(1, 0), level(ABYSS_LEVEL, ABYSS_REGION)];
    tables.abyss_war_levels = Table::from_rows("abyss war levels", levels).unwrap();
    tables.checks = Table::from_rows("checks", test_checks()).unwrap();
    tables.check_bonuses = Table::from_rows("check bonuses", test_check_bonuses()).unwrap();
    let anecdote = |id, lead_npc: NpcId| AnecdoteRow {
        id,
        area_id: ANECDOTE_AREA,
        group_id: lead_npc.0,
        lead_npc,
        npcs: vec![lead_npc],
        ..AnecdoteRow::default()
    };
    let anecdotes = [
        AnecdoteRow {
            places: vec![HELD_PLACE],
            ..anecdote(ANECDOTE, ANECDOTE_NPC)
        },
        AnecdoteRow {
            follows: ANECDOTE,
            ..anecdote(OTHER_ANECDOTE, ANECDOTE_NPC)
        },
        AnecdoteRow {
            follows: OTHER_ANECDOTE,
            excluded: vec![ANECDOTE],
            ..anecdote(RIVAL_ANECDOTE, RIVAL_NPC)
        },
    ];

    tables.anecdotes = Table::from_rows("anecdotes", anecdotes.into()).unwrap();
    let area = AnecdoteAreaRow { area_id: ANECDOTE_AREA };
    tables.anecdote_areas = Table::from_rows("anecdote areas", vec![area]).unwrap();
    tables.anecdote_guide = Some(ANECDOTE_GUIDE);
    tables.anecdote_rules = Some(AnecdoteRules {
        wish_cooldown: Duration::from_secs(48 * 3600),
        reward_target: 2,
        reward: REWARD,
    });
    let launch = QuickLaunchRow {
        quest_id: QUEST,
        main_quest_id: MAIN,
        open_state: "OPEN_STATE_QUEST_QUICKLAUNCH_NK".to_owned(),
        trans_point: "3,1340".to_owned(),
        skips_accept_conds: true,
    };
    let plain_launch = |quest_id, main_quest_id| QuickLaunchRow {
        quest_id,
        main_quest_id,
        open_state: "OPEN_STATE_QUEST_QUICKLAUNCH_DURIN".to_owned(),
        ..QuickLaunchRow::default()
    };
    let launches = vec![
        launch,
        plain_launch(REWIND, REWIND_MAIN),
        plain_launch(HIGH_QUEST, HIGH_MAIN),
    ];
    tables.quick_launches = Table::from_rows("quick launches", launches).unwrap();
    let topic = AvatarTopicRow {
        quest_id: TOPIC_QUEST,
        avatar_id: TOPIC_AVATAR,
        need_avatar_level: TOPIC_LEVEL,
    };
    tables.avatar_topics = Table::from_rows("avatar topics", vec![topic]).unwrap();
    let archive = QuestEventArchiveRow {
        id: EVENT_ARCHIVE,
        mains: vec![STORY_MAIN],
        pre_quest_id_list: vec![PRE_ARCHIVE_QUEST],
        open_states: vec![6017],
    };
    tables.event_archives = Table::from_rows("event archives", vec![archive]).unwrap();
    let party = |id, parent_quest_id, start_quest_id, repeats| TeaPartyRow {
        id,
        parent_quest_id,
        start_quest_id,
        repeats,
        ..TeaPartyRow::default()
    };
    let parties = vec![
        party(TEA_PARTY, PAGE_MAIN, PAGE_QUEST, 0),
        party(TEA_REPEAT, PAGE_STORY_MAIN, PAGE_STORY, TEA_PARTY),
    ];
    tables.schedule = schedule_tables();
    tables.assignments = assignment_tables();
    tables.glasses_chat = glasses_chat_tables();
    tables.tea_parties = Table::from_rows("tea parties", parties).unwrap();
    tables.tea_party_rules = TeaPartyOverallRow { cd_time: 20, ..TeaPartyOverallRow::default() };
    let events = vec![QuestEventsRow { id: 4001 }];
    tables.events = Table::from_rows("quest events", events).unwrap();
    let giving = QuestEventsGivingRow {
        id: EVENTS_GIVING,
        event_id: 4001,
        answers: vec![10110],
    };
    tables.events_givings = Table::from_rows("events givings", vec![giving]).unwrap();
    add_random(&mut tables);

    tables
}

fn test_checks() -> Vec<QuestCheckRow> {
    let check = |id, parent_quest_id| QuestCheckRow {
        id,
        parent_quest_id,
        target_point: 15,
        dice_faces: 20,
        bonus_list: vec![HELD_BONUS, UNHELD_BONUS, 960199],
    };
    vec![check(CHECK, CHECK_MAIN), check(OTHER_CHECK, MAIN)]
}

/// Global var 9002 reads 1 and 9001 reads 0 by default.
fn test_check_bonuses() -> Vec<QuestCheckBonusRow> {
    let bonus = |id, point, var| QuestCheckBonusRow {
        id,
        point,
        cond_list: vec![QuestCheckBonusCond {
            kind: CheckBonusCondType::QuestGlobalVarEqual,
            params: vec![var, 1],
        }],
        logic_type: LogicType::And,
    };
    vec![bonus(HELD_BONUS, 5, 9002), bonus(UNHELD_BONUS, 3, 9001)]
}

/// 7.2's primaries 101001 and 101002, and 10200101, a sub whose id does not name its primary.
fn test_sub_sceneries() -> Vec<SubSceneryRow> {
    let sub = |id, primary| SubSceneryRow { id, primary };
    vec![
        sub(10100101, 101001),
        sub(10100102, 101001),
        sub(10100103, 101001),
        sub(10100202, 101002),
        sub(10200101, 101002),
    ]
}

/// `QUEST_PLACE` lists `QUEST`, `EMPTY_PLACE` nothing, as 7.2's 37210985.
fn test_places() -> Vec<QuestPlaceRow> {
    let place = |id, quests| QuestPlaceRow { id, quests };
    vec![
        place(QUEST_PLACE, vec![QUEST]),
        place(EMPTY_PLACE, Vec::new()),
    ]
}

pub(crate) const QUEST_PLACE: u32 = 37210984;
pub(crate) const EMPTY_PLACE: u32 = 37210985;

/// 1001 and 1002 start enabled, 1003 does not.
fn test_holy_soil() -> Vec<HolySoilRegionRow> {
    let region =
        |region_id, enabled_by_default| HolySoilRegionRow { region_id, enabled_by_default };
    vec![region(1001, true), region(1002, true), region(1003, false)]
}

pub(crate) const RANDOM_ENTRANCE: u32 = 1;
pub(crate) const RANDOM_TEMPLATE: MainQuestId = MainQuestId(30000);
/// Accepted at once, and its begin exec sets the global var its sample row names.
pub(crate) const RANDOM_FIRST: QuestId = QuestId(3000001);
/// The exclusive NPC of `RANDOM_FIRST`, through the elem's `{QuestNpcID}`.
pub(crate) const RANDOM_NPC: NpcId = NpcId(1001);
/// Waits on `RANDOM_FIRST`'s finish, then finishes the parent.
pub(crate) const RANDOM_SECOND: QuestId = QuestId(3000002);
pub(crate) const RANDOM_SAMPLE: u32 = 300010101;
pub(crate) const RANDOM_VAR: u32 = 9002;

fn add_random(tables: &mut QuestTables) {
    let entrance = RandomEntranceRow {
        id: RANDOM_ENTRANCE,
        template_id: RANDOM_TEMPLATE.0,
        weight: 1,
        ..RandomEntranceRow::default()
    };

    let text = |values: &[&str]| values.iter().map(|&value| value.into()).collect();
    let first = RandomQuestRow {
        id: RANDOM_FIRST,
        main: RANDOM_TEMPLATE,
        order: 1,
        begin_exec: vec![QuestExec {
            kind: TypeName::Known(QuestExecType::SetQuestGlobalVar),
            params: text(&["{GlobalVar}", "5"]),
        }],
        finish_cond: vec![RandomQuestContent {
            kind: TypeName::Known(QuestContentType::FinishPlot),
            params: text(&["1"]),
            ..RandomQuestContent::default()
        }],
        fail_parent: true,
        exclusive_npc_list: "{QuestNpcID}".into(),
        ..RandomQuestRow::default()
    };

    let second = RandomQuestRow {
        id: RANDOM_SECOND,
        main: RANDOM_TEMPLATE,
        order: 2,
        accept_cond: vec![RandomQuestCond {
            kind: TypeName::Known(QuestCondType::StateEqual),
            params: text(&["3000001", "3"]),
        }],
        finish_cond: vec![RandomQuestContent {
            kind: TypeName::Known(QuestContentType::FinishPlot),
            params: text(&["2"]),
            ..RandomQuestContent::default()
        }],
        finish_parent: true,
        ..RandomQuestRow::default()
    };

    let template = RandomTemplateRow {
        main_id: RANDOM_TEMPLATE,
        elem_list: vec![RandomQuestElem {
            name: vec!["{GlobalVar}".into(), "{QuestNpcID}".into()],
            pool_id: 3000101,
        }],
    };

    let sample = RandomElemRow {
        id: RANDOM_SAMPLE,
        pool_id: 3000101,
        weight: 1,
        sample_list: vec![
            QuestElemSample {
                kind: "{GlobalVar}".into(),
                content: RANDOM_VAR.to_string().into(),
            },
            QuestElemSample {
                kind: "{QuestNpcID}".into(),
                content: RANDOM_NPC.0.to_string().into(),
            },
        ],
    };

    tables.random_entrances = MultiTable::from_rows("random entrances", vec![entrance]);
    let random_main = main_row(RANDOM_TEMPLATE, PlayMode::All);
    tables.random_mains = Table::from_rows("random mains", vec![random_main]).unwrap();
    tables.random_subs = Table::from_rows("random subs", vec![first, second]).unwrap();
    tables.random_templates = Table::from_rows("random templates", vec![template]).unwrap();
    tables.random_elems = Table::from_rows("random elems", vec![sample]).unwrap();
}

fn test_coop() -> CoopTables {
    let coop_cond = |cond_type, arg| CoopCond { cond_type, args: vec![arg, 0] };
    let chapter = |id, begin: &str, unlock_cond| CoopChapterRow {
        id,
        begin_time_str: begin.to_owned(),
        open_material_id: MATERIAL,
        open_material_num: 1,
        unlock_cond,
    };

    let conds = vec![
        coop_cond(CoopCondType::FinishQuest, QUEST.0),
        coop_cond(CoopCondType::PlayerLevel, 2),
    ];
    let chapters = vec![
        chapter(COOP_CHAPTER, "2021-03-16 00:00:00", conds),
        chapter(COOP_LATER, "2099-01-01 00:00:00", Vec::new()),
    ];
    let point = |id, chapter_id, point_type, accept_quest, post: &[u32]| CoopPointRow {
        id,
        chapter_id,
        point_type,
        accept_quest,
        post_point_list: post.to_vec(),
        ..CoopPointRow::default()
    };

    let mut middle = point(
        COOP_MIDDLE,
        COOP_CHAPTER,
        CoopPointType::Middle,
        COOP_MIDDLE_QUEST,
        &[COOP_END],
    );
    middle.end_quest_list = vec![COOP_MIDDLE_QUEST];
    let mut end = point(COOP_END, COOP_CHAPTER, CoopPointType::End, QuestId(0), &[]);
    end.end_main_coop = vec![COOP_CHAPTER, COOP_ENDING];
    let points = vec![
        point(
            COOP_POINT,
            COOP_CHAPTER,
            CoopPointType::Start,
            COOP_QUEST,
            &[COOP_MIDDLE],
        ),
        middle,
        end,
        point(940201, COOP_LATER, CoopPointType::Start, QuestId(0), &[]),
    ];
    let config = MainCoopConfig {
        default_confidence: COOP_CONFIDENCE,
        max_confidence: COOP_MAX_CONFIDENCE,
        save_points: BTreeMap::from([
            (COOP_ENDING, true),
            (COOP_LOOSE_ENDING, true),
            (COOP_SAVE, false),
            (202, false),
        ]),
        temp_vars: BTreeMap::from([(1, CoopTempVar { is_coop_var: false, value: 2 })]),
    };

    let main = MainCoopRow { id: COOP_CHAPTER, main_quest_series: 94 };
    let reward = CoopRewardRow {
        id: COOP_REWARD,
        chapter_id: COOP_CHAPTER,
        reward_cond: Vec::new(),
        reward_id: COOP_REWARD_ITEMS,
    };

    let cg = CoopCgRow {
        id: COOP_CG,
        chapter_id: COOP_CHAPTER,
        unlock_point_id: COOP_END,
        cg_type: CoopCgType::Female,
        unlock_cond: vec![coop_cond(CoopCondType::CoopPointFinish, COOP_END)],
    };

    CoopTables {
        mains: Table::from_rows("main coops", vec![main]).unwrap(),
        cgs: Table::from_rows("coop cgs", vec![cg]).unwrap(),
        chapters: Table::from_rows("coop chapters", chapters).unwrap(),
        points: Table::from_rows("coop points", points).unwrap(),
        rewards: Table::from_rows("coop rewards", vec![reward]).unwrap(),
        configs: BTreeMap::from([(COOP_CHAPTER, config)]),
        quest_points: BTreeMap::from([
            (COOP_QUEST, vec![COOP_POINT]),
            (COOP_OPENING, vec![COOP_POINT]),
            (COOP_MIDDLE_QUEST, vec![COOP_MIDDLE]),
            (COOP_FOLLOW, vec![COOP_MIDDLE]),
        ]),
    }
}

fn test_lines() -> Vec<PersonalLineRow> {
    let line = |id, chapter_id, pre_quest_id, start_time: &str| PersonalLineRow {
        id,
        chapter_id,
        pre_quest_id,
        start_quest_id: QuestId(0),
        start_time: start_time.to_owned(),
    };
    vec![
        PersonalLineRow {
            start_quest_id: LINE_QUEST,
            ..line(LINE, CHAPTER, vec![QUEST], "")
        },
        line(LINE_HIGH, HIGH_CHAPTER, Vec::new(), "2021-01-01 00:00:00"),
        line(LINE_LATER, CHAPTER, Vec::new(), "2099-01-01 00:00:00"),
        PersonalLineRow {
            start_quest_id: QuestId(93802),
            ..line(LINE_LOOSE, CHAPTER, vec![DAILY_CITY_QUEST], "")
        },
    ]
}

/// Two kills in `DAILY_GROUP` finish `DAILY_SCENE`.
///
/// `DAILY_QUEST` finishes on its notify.
fn test_daily() -> DailyTaskTables {
    let task = |id, task_type, finish_type, finish_progress| DailyTaskRow {
        id,
        city_id: 1,
        pool_id: 1,
        task_type,
        new_group_vec: vec![DAILY_GROUP],
        finish_type,
        finish_progress,
        task_reward_id: 1,
        ..DailyTaskRow::default()
    };

    let quest_task = DailyTaskRow {
        quest_id: DAILY_QUEST_STEP,
        ..task(DAILY_QUEST, DailyTaskType::Quest, DailyFinishType::None, 0)
    };

    let tasks = vec![
        task(
            DAILY_SCENE,
            DailyTaskType::Scene,
            DailyFinishType::MonsterNum,
            2,
        ),
        quest_task,
        task(
            DAILY_COMMON,
            DailyTaskType::Scene,
            DailyFinishType::MonsterNum,
            1,
        ),
    ];
    let drop = DailyTaskDrop {
        drop_id: DropId(MATERIAL.0),
        preview_reward_id: DAILY_PREVIEW,
    };

    let reward = |id| DailyTaskRewardRow { id, drop_vec: vec![drop] };
    let level = DailyTaskLevelRow {
        id: 1,
        min_player_level: 1,
        max_player_level: 60,
        group_revise_level: DAILY_REVISE_LEVEL,
        score_drop_id: DropId(MATERIAL.0),
        score_preview_reward_id: SCORE_PREVIEW,
    };

    let city = CityTaskOpenRow {
        city_id: 1,
        quest_id: DAILY_CITY_QUEST,
        backup_vec: vec![DAILY_COMMON],
    };

    let pool_row = DailyTaskPoolRow {
        id: DAILY_COMMON,
        weight: 1,
        ..DailyTaskPoolRow::default()
    };

    DailyTaskTables {
        tasks: Table::from_rows("daily tasks", tasks).unwrap(),
        levels: Table::from_rows("daily levels", vec![level]).unwrap(),
        rewards: Table::from_rows("daily rewards", vec![reward(1), reward(2)]).unwrap(),
        cities: vec![city],
        attendance: DailyAttendanceConfig::default(),
        pool: Table::from_rows("daily pool", vec![pool_row]).unwrap(),
        finish_execs: Table::from_rows("daily finish execs", daily_finish_execs()).unwrap(),
    }
}

/// `DAILY_SCENE`'s actions end on a refused var write and one action it never reaches.
fn daily_finish_execs() -> Vec<DailyTaskFinishExecRow> {
    let action = |action_type, param: &[i32], cond_type, cond_param: &[i32]| DailyTaskAction {
        cond_type,
        cond_param: cond_param.to_vec(),
        action_type,
        param: param.to_vec(),
    };

    let none = DailyTaskCondType::None;
    let eq = DailyTaskCondType::VarEq;
    let scene = DAILY_SCENE as i32;
    let finish_exec = vec![
        action(DailyTaskActionType::SetVar, &[scene, 0, 4], none, &[]),
        action(DailyTaskActionType::IncVar, &[scene, 0], eq, &[scene, 0, 4]),
        action(
            DailyTaskActionType::AddSurePool,
            &[DAILY_COMMON as i32],
            eq,
            &[scene, 0, 99],
        ),
        action(
            DailyTaskActionType::AddPossiblePool,
            &[DAILY_QUEST as i32, 1],
            none,
            &[],
        ),
        action(DailyTaskActionType::SetVar, &[4242, 0, 1], none, &[]),
        action(DailyTaskActionType::AddSurePool, &[scene], none, &[]),
    ];
    let scene_row = DailyTaskFinishExecRow { id: DAILY_SCENE, cycle_count: 1, finish_exec };
    let quest_row = DailyTaskFinishExecRow {
        id: DAILY_QUEST,
        cycle_count: 1,
        finish_exec: Vec::new(),
    };

    vec![scene_row, quest_row]
}

/// The talk, giving and bargain quests.
///
/// None accepts on a fresh account.
fn task_subs(
    state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>,
    level: &dyn Fn() -> Vec<QuestCond>,
) -> Vec<SubQuestRow> {
    let by_gm = || state(QuestId(4242), QuestState::Finished);
    let talk = |talk: TalkId| i64::from(talk.0);

    let mut step = sub(TALK_STEP, TALK_MAIN, 1, by_gm());
    step.finish_cond = vec![content(
        QuestContentType::CompleteTalk,
        &[talk(TALK_FINISH)],
    )];
    let mut next = sub(
        TALK_NEXT,
        TALK_MAIN,
        2,
        state(TALK_STEP, QuestState::Finished),
    );
    next.finish_cond = vec![QuestContent {
        param_str: format!("7,{}", TALK_ANY.0).into(),
        ..content(QuestContentType::CompleteAnyTalk, &[])
    }];

    let waited = cond(QuestCondType::CompleteTalk, &[talk(TALK_WAITED)]);
    let into = sub(
        TALKED_INTO,
        TALKED_MAIN,
        1,
        [level(), vec![waited.clone()]].concat(),
    );
    let unoffered = sub(
        TALK_UNOFFERED,
        TALKED_MAIN,
        2,
        [by_gm(), vec![waited]].concat(),
    );
    let mut give = sub(GIVE_QUEST, GIVE_MAIN, 1, by_gm());
    give.finish_cond = vec![content(
        QuestContentType::FinishItemGiving,
        &[i64::from(GIVE_EXACT)],
    )];
    let bargain = [i64::from(BARGAIN)];
    let mut haggle = sub(BARGAIN_QUEST, BARGAIN_MAIN, 1, by_gm());
    haggle.finish_cond = vec![content(QuestContentType::BargainSucc, &bargain)];
    haggle.fail_cond_comb = LogicType::Or;
    haggle.fail_cond = vec![
        content(QuestContentType::BargainFail, &bargain),
        content(QuestContentType::ItemLessThanBargain, &bargain),
    ];
    let blocked = sub(QuestId(93501), TALK_GAPPED_MAIN, 1, level());
    let daily_start = cond(QuestCondType::DailyTaskStart, &[i64::from(DAILY_QUEST)]);
    let daily = sub(DAILY_QUEST_STEP, DAILY_MAIN, 1, vec![daily_start]);
    let city = sub(DAILY_CITY_QUEST, DAILY_CITY_MAIN, 1, by_gm());
    let unlocked = cond(QuestCondType::PersonalLineUnlock, &[i64::from(LINE)]);
    let line = sub(LINE_QUEST, LINE_MAIN, 1, vec![unlocked]);
    let high_unlocked = cond(QuestCondType::PersonalLineUnlock, &[i64::from(LINE_HIGH)]);
    let high_line = sub(HIGH_LINE_QUEST, HIGH_LINE_MAIN, 1, vec![high_unlocked]);
    let coop = sub(COOP_QUEST, COOP_MAIN, 1, by_gm());
    let mut coop_middle = sub(COOP_MIDDLE_QUEST, COOP_MAIN, 2, by_gm());
    coop_middle.is_rewind = true;
    let coop_start = cond(QuestCondType::MainCoopStart, &[i64::from(COOP_CHAPTER)]);
    let mut coop_opening = sub(COOP_OPENING, COOP_MAIN, 3, vec![coop_start]);
    let save_point = [i64::from(COOP_CHAPTER), i64::from(COOP_SAVE)];
    coop_opening.finish_cond = vec![content(
        QuestContentType::MainCoopEnterSavePoint,
        &save_point,
    )];
    let mut coop_follow = sub(
        COOP_FOLLOW,
        COOP_MAIN,
        4,
        state(COOP_MIDDLE_QUEST, QuestState::Unfinished),
    );
    coop_follow.is_rewind = true;

    vec![
        step,
        next,
        into,
        unoffered,
        give,
        haggle,
        blocked,
        daily,
        city,
        line,
        high_line,
        coop,
        coop_middle,
        coop_opening,
        coop_follow,
    ]
}

fn test_talks() -> TalkTables {
    let exec = |kind, params: &[&str]| TalkExec {
        kind: TypeName::Known(kind),
        params: params.iter().map(|param| (*param).into()).collect(),
    };

    let talk = |id: TalkId, main: MainQuestId, finish_exec| TalkRow {
        id,
        quest_id: main,
        finish_exec,
        ..TalkRow::default()
    };

    let gadget_talk = |id, config, group, state| TalkRow {
        extra_load_mark_id: vec![config, group],
        ..talk(
            id,
            MainQuestId(0),
            vec![exec(TalkExecType::SetGadgetState, &[state])],
        )
    };

    let unowned = MainQuestId(0);
    let set_global = |value| exec(TalkExecType::SetQuestGlobalVar, &["9001", value]);
    let later = TalkExec {
        kind: TypeName::Unknown("TALK_EXEC_LATER".into()),
        params: Vec::new(),
    };

    let talks = vec![
        talk(
            TALK_SAVE,
            MAIN,
            vec![
                exec(TalkExecType::SaveTalkId, &["93111"]),
                set_global("1"),
                exec(TalkExecType::IncQuestGlobalVar, &["9001", "2"]),
            ],
        ),
        talk(
            TALK_QUEST_VAR,
            unowned,
            vec![
                exec(TalkExecType::SetQuestVar, &["1", "5", "901"]),
                exec(TalkExecType::IncQuestVar, &["1", "2", "901"]),
            ],
        ),
        talk(
            TALK_BAD,
            unowned,
            vec![
                set_global("4"),
                exec(TalkExecType::SetQuestVar, &["0", "1", "905"]),
                set_global("9"),
            ],
        ),
        talk(
            TALK_SKIP,
            TALK_GAPPED_MAIN,
            vec![exec(TalkExecType::None, &[]), later, set_global("6")],
        ),
        talk(TALK_FINISH, TALK_MAIN, Vec::new()),
        talk(TALK_ANY, TALK_MAIN, Vec::new()),
        talk(TALK_WAITED, unowned, Vec::new()),
        gadget_talk(TALK_GADGET, 249014, 133107249, "24901401"),
        gadget_talk(TALK_LOOSE_GADGET, 0, 0, "1"),
    ];

    TalkTables::new(Table::from_rows("talks", talks).unwrap())
}

fn test_givings() -> GivingTables {
    let giving = |id, count, is_remove_item, is_repeatable| GivingRow {
        id,
        giving_method: GivingMethod::Exact,
        exact_items: vec![ItemCount { item: MATERIAL, count }],
        is_remove_item,
        is_repeatable,
        is_reset: is_repeatable,
        ..GivingRow::default()
    };
    let gadget = GivingRow {
        giving_type: GivingType::Gadget,
        is_take_back: true,
        is_reset: false,
        ..giving(GIVE_GADGET, 1, true, true)
    };
    let givings = vec![
        giving(GIVE_EXACT, 2, true, false),
        giving(GIVE_RESET, 1, true, true),
        giving(GIVE_KEEP, 1, false, true),
        gadget,
    ];

    GivingTables {
        givings: Table::from_rows("givings", givings).unwrap(),
        groups: Table::default(),
    }
}

fn test_bargain() -> BargainRow {
    BargainRow {
        id: BARGAIN,
        item_id: MATERIAL,
        expected_value: vec![100, 200],
        random_mood: vec![80, 90],
        space: 50,
        mood_low_limit: 30,
        single_fail_mood_deduction: 30,
        delete_item: true,
    }
}

fn test_inference() -> InferenceTables {
    let page = InferencePageRow { page_id: PAGE, parent_quest_id: MAIN };
    let word = |word_id, default_unlock| InferenceWordRow {
        word_id,
        page_id: PAGE,
        default_unlock,
        is_can_interpret: true,
        ..InferenceWordRow::default()
    };

    let base = InferenceWordRow {
        is_can_associate: true,
        associate_words: vec![WORD_LINK],
        associate_action: vec![InferenceAction {
            kind: InferenceActionType::UnlockWord,
            param: WORD_HIDDEN.to_string().into(),
        }],
        ..word(WORD_BASE, true)
    };

    let conclusion = InferenceConclusionRow {
        conclusion_id: WORD_CONCLUSION,
        word_list: vec![WORD_HIDDEN],
    };

    InferenceTables::new(
        Table::from_rows("pages", vec![page]).unwrap(),
        Table::from_rows(
            "words",
            vec![base, word(WORD_LINK, true), word(WORD_HIDDEN, false)],
        )
        .unwrap(),
        Table::from_rows("conclusions", vec![conclusion]).unwrap(),
    )
}

pub(crate) const TRIAL: TrialId = TrialId(1);
pub(crate) const OTHER_TRIAL: TrialId = TrialId(2);
const TRIAL_WEAPON: ItemId = ItemId(11101);
/// In the pack, and lent by no trial.
pub(crate) const OWNED: AvatarId = AvatarId(10000031);

/// Two level 1 trial avatars on one depot, holding a weapon with no stats.
fn trial_tables() -> (Vec<AvatarRow>, AvatarSkillDepotRow, Vec<TrialAvatarRow>) {
    let depot = SkillDepotId(90101);
    let avatar = |id| AvatarRow {
        id,
        skill_depot_id: depot,
        initial_weapon: TRIAL_WEAPON,
        ..AvatarRow::default()
    };

    let trial = |id: TrialId, avatar: AvatarId| TrialAvatarRow {
        trial_avatar_id: id.0,
        trial_avatar_param_list: vec![avatar.0, 1],
        ..TrialAvatarRow::default()
    };

    let (amber, kaeya) = (AvatarId(10000021), AvatarId(10000015));
    let depot = AvatarSkillDepotRow { id: depot, ..AvatarSkillDepotRow::default() };
    let trials = vec![trial(TRIAL, amber), trial(OTHER_TRIAL, kaeya)];

    (
        vec![avatar(amber), avatar(kaeya), avatar(OWNED)],
        depot,
        trials,
    )
}

/// `GCGGameGroupExcelConfigData`'s one 7.2 row: the card game tutorial, levels in play order.
pub(crate) const GCG_GUIDE_GROUP: i64 = 1;

/// An NPC whose first meeting is `MET_NPC_FIRST_MET`, while `UNMET_NPC` names none.
pub(crate) const MET_NPC: NpcId = NpcId(501);
pub(crate) const MET_NPC_FIRST_MET: u32 = 14;
pub(crate) const UNMET_NPC: NpcId = NpcId(502);

/// Opens anecdotes for the harness player.
pub(crate) fn finish_anecdote_guide(harness: &mut Harness) {
    let mut guide = ParentQuest::new(ANECDOTE_GUIDE);
    guide.state = ParentQuestState::Finished;
    let mut book = harness.world.get_mut::<QuestBook>(harness.player).unwrap();
    book.parents.insert(ANECDOTE_GUIDE, guide);
}

pub(crate) fn test_pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    let open_state = |id| OpenStateRow { id, ..OpenStateRow::default() };
    let open_states = vec![
        open_state(57),
        open_state(4104),
        open_state(4105),
        open_state(QUICK_LAUNCH_OPEN_STATE),
        open_state(OPEN_STATE_QUEST_FOCUS.0),
        open_state(PLAIN_LAUNCH_OPEN_STATE),
    ];
    let level_lock = LevelLockRow {
        world_level: 0,
        player_level_upper_limit: 60,
        unlock_player_level: 0,
        unlock_main_quest_id: MainQuestId(0),
    };

    let (travelers, mut depots, skills) = traveler_rows();
    let picture = ProfilePictureRow {
        id: MAIN_PICTURE,
        unlock_type: ProfilePictureUnlockType::ByParentQuest,
        unlock_param: MAIN.0,
        ..ProfilePictureRow::default()
    };

    let (mut avatars, depot, trials) = trial_tables();
    let shooter = AvatarRow {
        id: SHOOTER,
        skill_depot_id: depot.id,
        initial_weapon: TRIAL_WEAPON,
        ..AvatarRow::default()
    };
    avatars.push(shooter);
    avatars.extend(travelers);
    depots.push(depot);
    let template = TrialAvatarTemplateRow {
        trial_avatar_level: 1,
        ..TrialAvatarTemplateRow::default()
    };

    pack.set_avatar(AvatarTables {
        open_states: Table::from_rows("open states", open_states).unwrap(),
        level_locks: Table::from_rows("level locks", vec![level_lock]).unwrap(),
        avatars: Table::from_rows("avatars", avatars).unwrap(),
        skill_depots: Table::from_rows("depots", depots).unwrap(),
        skills: Table::from_rows("skills", skills).unwrap(),
        profile_pictures: Table::from_rows("pictures", vec![picture]).unwrap(),
        trials: Table::from_rows("trials", trials).unwrap(),
        trial_templates: Table::from_rows("trial templates", vec![template]).unwrap(),
        renames: Table::from_rows("renames", rename_rows()).unwrap(),
        misc_renames: Table::from_rows("misc renames", vec![little_one()]).unwrap(),
        inappropriate_names: Table::from_rows("names", vec![jester()]).unwrap(),
        ..AvatarTables::default()
    });

    let weapon = WeaponRow { id: TRIAL_WEAPON, ..WeaponRow::default() };
    let gun = TpsWeaponRow { id: ItemId(224_001), ..TpsWeaponRow::default() };
    pack.set_weapon(WeaponTables {
        weapons: Table::from_rows("weapons", vec![weapon]).unwrap(),
        tps_weapons: Table::from_rows("shooter weapons", vec![gun]).unwrap(),
        ..WeaponTables::default()
    });

    let material = MaterialRow {
        id: MATERIAL,
        item_type: ItemType::Material,
        stack_limit: 999,
        ..MaterialRow::default()
    };

    let limit = |name: &str, values: &[&str]| ConstValueRow {
        name: name.to_owned(),
        value: values.iter().map(|value| (*value).to_owned()).collect(),
    };

    let limits = vec![
        limit("CONST_VALUE_MATERIAL_ITEM_LIMIT", &["2600", "3000"]),
        limit("CONST_VALUE_NPC_CONFLICT_DISTANCE", &["200"]),
        limit("CONST_VALUE_WEAPON_ITEM_LIMIT", &["2000", "2400"]),
        limit("CONST_VALUE_RELIQUARY_ITEM_LIMIT", &["2700", "2900"]),
        limit("CONST_VALUE_FURNITURE_ITEM_LIMIT", &["2600", "3000"]),
        limit("CONST_VALUE_PACK_MAX_WEIGHT", &["30000"]),
        limit(
            "CONST_VALUE_DAILY_TASK_PARAM",
            &["2", "3", &DAILY_SCORE_TALK.0.to_string(), "4", "5"],
        ),
        limit("CONST_VALUE_DAILY_TASK_PARAM2", &["5"]),
        limit(
            "CONST_VALUE_DAILY_TASK_OPEN_CUSTOM_POOL",
            &["9101,9102,9103"],
        ),
        limit("CONST_VALUE_PERSONAL_LINE_CONFIG", &["3", "8"]),
        limit("CONST_VALUE_OUTPUT_CONTROL_SWITCH", &["1"]),
        limit("CONST_VALUE_TPS_AVATAR_CONFIG_ID_MALE", &["10000134"]),
        limit("CONST_VALUE_TPS_AVATAR_CONFIG_ID_FEMALE", &["10000135"]),
        limit("CONST_VALUE_INIT_TPS_WEAPON_ID", &["224001"]),
        limit("CONST_VALUE_TPS_AVATAR_INIT_LEVEL", &["20"]),
        limit(
            "CONST_VALUE_AVATAR_COMBAT_FORCE_PARAM",
            &["1,15,25,20000,10000,4000,40,14000,10000"],
        ),
    ];
    let cricket = |id| MaterialRow {
        id,
        item_type: ItemType::Material,
        stack_limit: 999,
        material_type: MaterialType::Cricket,
        ..MaterialRow::default()
    };

    let materials = vec![cricket(CRICKET), cricket(OTHER_CRICKET), material];
    pack.set_item(ItemTables {
        const_values: ConstValues::from_rows("consts", limits).unwrap(),
        materials: Table::from_rows("materials", materials).unwrap(),
        item_limits: score_limit(),
        ..ItemTables::default()
    });

    let reward = |reward_id| RewardRow {
        reward_id,
        reward_item_list: vec![ItemCount { item: ItemId(202), count: REWARD_MORA }],
    };

    let once = RewardControlRow {
        reward_id: COOP_REWARD_ITEMS,
        count_limits: DropCountLimits { history: Some(1), ..DropCountLimits::default() },
        ..RewardControlRow::default()
    };

    let rewards = vec![reward(REWARD), reward(COOP_REWARD_ITEMS)];
    pack.set_drops(DropTables {
        rewards: Table::from_rows("rewards", rewards).unwrap(),
        reward_controls: Table::from_rows("reward controls", vec![once]).unwrap(),
        ..DropTables::default()
    });

    pack.set_scene(scene_tables());
    pack.set_quest(test_tables());
    pack.set_activity(ActivityTables {
        exhibition: gain_exhibition(),
        ..ActivityTables::default()
    });
    let (gadget, ability) = vehicle_tables();
    pack.set_gadget(gadget);
    pack.set_ability(ability);
    let guide = GcgGameGroupRow {
        id: 1,
        level_list: vec![30101, 30102, 30104, 30105],
    };

    pack.set_gcg(GcgTables {
        game_groups: Table::from_rows("game groups", vec![guide]).unwrap(),
        ..GcgTables::default()
    });

    pack.set_dungeon(dungeon_tables());
    let npc = |id, first_met_id| NpcRow { id, first_met_id, ..NpcRow::default() };
    let npcs = vec![npc(MET_NPC, MET_NPC_FIRST_MET), npc(UNMET_NPC, 0)];
    pack.set_npc(NpcTables { npcs: Table::from_rows("npcs", npcs).unwrap() });

    pack
}

/// `GAIN_EXHIBITION`, counting the gains of `MATERIAL`.
fn gain_exhibition() -> ExhibitionTables {
    let row = PlayerExhibitionRow {
        id: GAIN_EXHIBITION,
        series_id: 13_502,
        key_type: ExhibitionKeyType::Server,
        trigger_key: "ITEM_GAIN".into(),
        replaceable: 0,
        accumulable: 0,
        is_disuse: false,
        param: vec![String::new(), MATERIAL.0.to_string()],
    };

    ExhibitionTables::new(vec![row], vec![], vec![], vec![]).unwrap()
}

/// 45003011 a Drillhead (tags 30010, 30011), 45003021 a Hookwalker (30010, 30012), 45001001 bare.
fn vehicle_tables() -> (GadgetTables, AbilityTables) {
    let vehicle = |id, feature_tag_group_id| VehicleRow { id: GadgetId(id), feature_tag_group_id };
    let vehicles = vec![
        vehicle(45003011, 30000011),
        vehicle(45003021, 30000012),
        vehicle(45001001, 0),
    ];
    let group = |group_id, tag_ids| FeatureTagGroupRow { group_id, tag_ids };
    let groups = vec![
        group(30000011, vec![30010, 30011, 0]),
        group(30000012, vec![30010, 30012]),
    ];

    let gadget = GadgetTables {
        vehicles: Table::from_rows("vehicles", vehicles).unwrap(),
        ..GadgetTables::default()
    };

    let ability = AbilityTables {
        feature_tags: FeatureTagGroups::from_rows("groups", groups).unwrap(),
        ..AbilityTables::default()
    };

    (gadget, ability)
}

/// The score reward's `DAILY_TASK_SCORE` caps `MATERIAL` at 1, so a line past 2 is forbidden.
fn score_limit() -> ItemLimits {
    let key = ItemLimitKey { item_type: ItemType::Material, index: MATERIAL.0 };
    let limit = OutputLimit {
        caps: [(key, 1)].into(),
        forbiddable: [key].into(),
        ..OutputLimit::default()
    };

    ItemLimits([(ItemLimitType::DAILY_TASK_SCORE, limit)].into())
}

/// The temple 1001 the dungeon quests name, a daily and a weekly fight, and 7.2's 1345 and 1349.
fn dungeon_tables() -> DungeonTables {
    let dungeon = |id, dungeon_type: &str| DungeonRow {
        id,
        dungeon_type: dungeon_type.to_owned(),
        ..DungeonRow::default()
    };
    let dungeons = vec![
        dungeon(DungeonId(1001), "DUNGEON_FIGHT"),
        dungeon(DAILY_DUNGEON, "DUNGEON_DAILY_FIGHT"),
        dungeon(WEEKLY_DUNGEON, "DUNGEON_WEEKLY_FIGHT"),
        dungeon(DungeonId(1345), "DUNGEON_PLOT"),
        dungeon(DungeonId(1349), "DUNGEON_PLOT"),
    ];

    DungeonTables {
        dungeons: Table::from_rows("dungeons", dungeons).unwrap(),
        ..DungeonTables::default()
    }
}

/// The Wanderer's row and a Manekin row no quest renames, as in 7.2.
fn rename_rows() -> Vec<AvatarRenameRow> {
    let wanderer = AvatarRenameRow {
        id: RENAME,
        related_avatar_id: WANDERER,
        rename_quest_id: RENAME_QUEST,
        ..Default::default()
    };
    let manekin = AvatarRenameRow {
        id: 3,
        related_avatar_id: AvatarId(10_000_117),
        rename_quest_id: QuestId(0),
        ..Default::default()
    };

    vec![wanderer, manekin]
}

fn little_one() -> AvatarRenameRow {
    AvatarRenameRow {
        id: MISC_RENAME,
        rename_quest_id: MISC_RENAME_QUEST,
        ..Default::default()
    }
}

fn jester() -> AvatarInappropriateNameRow {
    AvatarInappropriateNameRow {
        id: 1,
        rename_ids: vec![RENAME, 3],
        names: vec!["Jester".to_owned()],
    }
}

pub(crate) const TRAVELER: AvatarId = AvatarId(10000005);
pub(crate) const TWIN: AvatarId = AvatarId(10000007);
pub(crate) const COMMON_DEPOT: SkillDepotId = SkillDepotId(501);
pub(crate) const WIND_DEPOT: SkillDepotId = SkillDepotId(504);

/// Both travelers, whose second candidate depot's energy skill costs wind.
fn traveler_rows() -> (
    [AvatarRow; 2],
    Vec<AvatarSkillDepotRow>,
    Vec<AvatarSkillRow>,
) {
    let burst = SkillId(10067);
    let traveler = |id| AvatarRow {
        id,
        skill_depot_id: COMMON_DEPOT,
        initial_weapon: TRIAL_WEAPON,
        cand_skill_depot_ids: vec![COMMON_DEPOT, WIND_DEPOT],
        ..AvatarRow::default()
    };

    let common = AvatarSkillDepotRow { id: COMMON_DEPOT, ..AvatarSkillDepotRow::default() };
    let wind = AvatarSkillDepotRow {
        id: WIND_DEPOT,
        energy_skill: burst,
        ..AvatarSkillDepotRow::default()
    };

    let skill = AvatarSkillRow {
        id: burst,
        cost_elem_type: ElementType::Wind,
        ..AvatarSkillRow::default()
    };

    let travelers = [traveler(TRAVELER), traveler(TWIN)];

    (travelers, vec![common, wind], vec![skill])
}

fn time_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let main = i64::from(TIME_MAIN.0);
    let mut timed = sub(
        TIME_QUEST,
        TIME_MAIN,
        1,
        state(QuestId(4242), QuestState::Finished),
    );
    timed.finish_cond = vec![QuestContent {
        param_str: "1".into(),
        ..content(QuestContentType::TimeVarGtEq, &[main, 0])
    }];

    let day_old = vec![cond(QuestCondType::TimeVarPassDay, &[main, 0, 1])];

    vec![timed, sub(TIME_ACCEPTED, TIME_MAIN, 2, day_old)]
}

fn dungeon_subs(
    state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>,
    level: &dyn Fn() -> Vec<QuestCond>,
) -> Vec<SubQuestRow> {
    let finished_1001 = content(QuestContentType::FinishDungeon, &[1001, 0]);
    let mut gm_only = sub(
        DUNGEON_QUEST,
        DUNGEON_MAIN,
        1,
        state(QuestId(4242), QuestState::Finished),
    );
    gm_only.finish_cond = vec![finished_1001.clone()];
    gm_only.fail_cond = vec![content(QuestContentType::FailDungeon, &[1002, 0])];
    let mut conds = level();
    conds.extend(state(DUNGEON_QUEST, QuestState::Finished));
    let mut after = sub(DUNGEON_AFTER, DUNGEON_AFTER_MAIN, 1, conds);
    after.finish_cond = vec![finished_1001];

    vec![gm_only, after]
}

fn rollback_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let var_set = vec![cond(
        QuestCondType::QuestGlobalVarEqual,
        &[i64::from(ROLLBACK_VAR), 1],
    )];
    let mut entrance = sub(ROLLBACK_ENTRANCE, ROLLBACK_MAIN, 1, var_set);
    entrance.is_rewind = true;

    let finished = state(ROLLBACK_ENTRANCE, QuestState::Finished);
    let mut fight = sub(ROLLBACK_FIGHT, ROLLBACK_MAIN, 2, finished);
    fight.fail_exec = vec![QuestExec {
        kind: TypeName::Known(QuestExecType::RollbackQuest),
        params: vec![ROLLBACK_ENTRANCE.0.to_string().into()],
    }];

    vec![entrance, fight]
}

fn spin_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let var_set = vec![cond(
        QuestCondType::QuestGlobalVarEqual,
        &[i64::from(SPIN_VAR), 1],
    )];
    let mut back = sub(SPIN_BACK, SPIN_MAIN, 1, var_set);
    back.is_rewind = true;

    let running = state(SPIN_BACK, QuestState::Unfinished);
    let mut step = sub(SPIN_STEP, SPIN_MAIN, 2, running);
    step.fail_cond = vec![content(QuestContentType::QuestVarEqual, &[0, 2])];
    step.fail_exec = vec![QuestExec {
        kind: TypeName::Known(QuestExecType::RollbackQuest),
        params: vec![SPIN_BACK.0.to_string().into()],
    }];

    vec![back, step]
}

fn leave_scene_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let var_set = vec![cond(
        QuestCondType::QuestGlobalVarEqual,
        &[i64::from(LEAVE_VAR), 1],
    )];
    let entrance = sub(LEAVE_ENTRANCE, LEAVE_MAIN, 1, var_set);

    let mut door = sub(
        LEAVE_DOOR,
        LEAVE_MAIN,
        2,
        state(LEAVE_ENTRANCE, QuestState::Finished),
    );
    door.is_rewind = true;

    let scene = i64::from(LEAVE_ROOM_SCENE.0);
    let mut room = sub(
        LEAVE_ROOM,
        LEAVE_MAIN,
        3,
        state(LEAVE_ENTRANCE, QuestState::Finished),
    );
    room.fail_cond = vec![content(QuestContentType::LeaveScene, &[scene, 0])];
    room.fail_exec = vec![QuestExec {
        kind: TypeName::Known(QuestExecType::RollbackQuest),
        params: vec![LEAVE_DOOR.0.to_string().into()],
    }];

    let side = sub(
        LEAVE_SIDE,
        LEAVE_MAIN,
        4,
        state(LEAVE_ENTRANCE, QuestState::Finished),
    );

    let mut escape = sub(
        LEAVE_ESCAPE,
        LEAVE_MAIN,
        5,
        state(LEAVE_ENTRANCE, QuestState::Finished),
    );
    escape.fail_cond = vec![content(QuestContentType::EnterMyWorld, &[3, 0])];
    escape.fail_exec = room.fail_exec.clone();

    vec![entrance, door, room, side, escape]
}

fn team_dead_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let var_set = vec![cond(
        QuestCondType::QuestGlobalVarEqual,
        &[i64::from(DEAD_VAR), 1],
    )];
    let mut back = sub(DEAD_RETURN, DEAD_MAIN, 1, var_set);
    back.is_rewind = true;
    back.finish_cond = vec![content(QuestContentType::PresentAtSpecificScene, &[3, 0])];

    let mut fight = sub(
        DEAD_FIGHT,
        DEAD_MAIN,
        2,
        state(DEAD_RETURN, QuestState::Finished),
    );
    fight.fail_cond = vec![content(QuestContentType::TeamDead, &[0, 0])];
    fight.fail_exec = vec![QuestExec {
        kind: TypeName::Known(QuestExecType::RollbackQuest),
        params: vec![DEAD_RETURN.0.to_string().into()],
    }];

    vec![back, fight]
}

fn bounce_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let var_set = vec![cond(
        QuestCondType::QuestGlobalVarEqual,
        &[i64::from(BOUNCE_VAR), 1],
    )];
    let mut back = sub(BOUNCE_BACK, BOUNCE_MAIN, 1, var_set);
    back.is_rewind = true;
    back.finish_cond = vec![content(QuestContentType::PresentAtSpecificScene, &[3, 0])];

    let scene = i64::from(LEAVE_ROOM_SCENE.0);
    let mut step = sub(
        BOUNCE_STEP,
        BOUNCE_MAIN,
        2,
        state(BOUNCE_BACK, QuestState::Finished),
    );
    step.fail_cond = vec![content(QuestContentType::LeaveScene, &[scene, 0])];
    step.fail_exec = vec![QuestExec {
        kind: TypeName::Known(QuestExecType::RollbackQuest),
        params: vec![BOUNCE_BACK.0.to_string().into()],
    }];

    vec![back, step]
}

fn encore_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let var_set = vec![cond(
        QuestCondType::QuestGlobalVarEqual,
        &[i64::from(ENCORE_VAR), 1],
    )];
    let open = sub(ENCORE_OPEN, ENCORE_MAIN, 1, var_set);

    let restart = QuestExec {
        kind: TypeName::Known(QuestExecType::RollbackParentQuest),
        params: Vec::new(),
    };
    let after_open = |id, order| {
        let mut row = sub(
            id,
            ENCORE_MAIN,
            order,
            state(ENCORE_OPEN, QuestState::Finished),
        );
        row.finish_exec = vec![restart.clone()];
        row
    };
    let mut empty = after_open(ENCORE_EMPTY, 2);
    empty.finish_cond.clear();

    vec![open, empty, after_open(ENCORE_TALK, 3)]
}

fn round_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let var_set = vec![cond(
        QuestCondType::QuestGlobalVarEqual,
        &[i64::from(ROUND_VAR), 1],
    )];
    let mut open = sub(ROUND_OPEN, ROUND_MAIN, 1, var_set);
    open.is_rewind = true;

    let opened = |id, order| {
        let running = state(ROUND_OPEN, QuestState::Unfinished);
        sub(id, ROUND_MAIN, order, running)
    };
    let ends = |quest: QuestId, end: QuestState| {
        let params = [i64::from(quest.0), i64::from(end.code())];
        content(QuestContentType::QuestStateEqual, &params)
    };

    let mut seen = opened(ROUND_SEEN, 2);
    seen.finish_cond = vec![ends(ROUND_OPEN, QuestState::Unfinished)];

    let branch = |id, order, other| {
        let mut row = opened(id, order);
        row.fail_cond_comb = LogicType::Or;
        row.fail_cond = vec![
            ends(other, QuestState::Finished),
            ends(ROUND_AGAIN, QuestState::Finished),
        ];
        row
    };

    let left_done = state(ROUND_LEFT, QuestState::Finished);
    let mut again = sub(ROUND_AGAIN, ROUND_MAIN, 5, left_done);
    again.finish_exec = vec![QuestExec {
        kind: TypeName::Known(QuestExecType::RollbackQuest),
        params: vec![ROUND_OPEN.0.to_string().into()],
    }];

    vec![
        open,
        seen,
        branch(ROUND_LEFT, 3, ROUND_RIGHT),
        branch(ROUND_RIGHT, 4, ROUND_LEFT),
        again,
    ]
}

fn begin_trial_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let trial_exec = |kind| QuestExec {
        kind: TypeName::Known(kind),
        params: vec![TRIAL.0.to_string().into()],
    };

    let mut grant = sub(
        BEGIN_TRIAL,
        BEGIN_TRIAL_MAIN,
        1,
        state(QuestId(4242), QuestState::Finished),
    );
    if let Some(accept) = &mut grant.accept {
        accept.begin_exec = vec![trial_exec(QuestExecType::GrantTrialAvatar)];
    }

    let finished = state(BEGIN_TRIAL, QuestState::Finished);
    let mut remove = sub(BEGIN_TRIAL_END, BEGIN_TRIAL_MAIN, 2, finished);
    remove.finish_exec = vec![trial_exec(QuestExecType::RemoveTrialAvatar)];

    vec![grant, remove]
}

/// The step whose begin exec is `LENDERS[index]`.
pub(crate) fn lending_step(index: usize) -> QuestId {
    QuestId(BEFORE_LENDING.0 + 1 + index as u32)
}

fn lending_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let gm_only = || state(QuestId(4242), QuestState::Finished);
    let mut before = sub(BEFORE_LENDING, LENDING_MAIN, 1, gm_only());
    before.is_rewind = true;
    let mut subs = vec![before];
    for (index, (kind, params)) in LENDERS.iter().enumerate() {
        let mut step = sub(
            lending_step(index),
            LENDING_MAIN,
            2 + index as u32,
            gm_only(),
        );
        if let Some(accept) = &mut step.accept {
            accept.begin_exec = vec![QuestExec {
                kind: TypeName::Known(*kind),
                params: params.iter().map(|param| Box::from(*param)).collect(),
            }];
        }
        step.is_rewind = true;
        subs.push(step);
    }

    subs
}

fn shooter_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let [first, second, last] = SHOOTER_STEPS;
    let after = |quest| state(quest, QuestState::Finished);
    let lending = |quest, order, conds| {
        let mut step = sub(quest, SHOOTER_MAIN, order, conds);
        let dungeon = LENDING_DUNGEON.to_string();
        if let Some(accept) = &mut step.accept {
            accept.begin_exec = vec![QuestExec {
                kind: TypeName::Known(QuestExecType::LockDungeonMirrorAvatarTeam),
                params: ["shooter", "1", "1", "1", &dungeon].map(Box::from).into(),
            }];
        }
        step.is_rewind = true;

        step
    };

    vec![
        lending(first, 1, after(QuestId(4242))),
        lending(second, 2, after(first)),
        sub(last, SHOOTER_MAIN, 3, after(second)),
    ]
}

fn placed_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let gm_only = || state(QuestId(4242), QuestState::Finished);
    let steps = PLACED_STEPS.into_iter().zip(PLACED_MAINS);
    let subs = steps.map(|((quest, x), main)| {
        let mut step = sub(quest, main, 1, gm_only());
        let place = format!("{x},0,0,100");
        if let Some(accept) = &mut step.accept {
            accept.begin_exec = vec![QuestExec {
                kind: TypeName::Known(QuestExecType::LockMirrorAvatarTeam),
                params: ["shooter", "1", "1", "3", &place].map(Box::from).into(),
            }];
        }
        step.is_rewind = true;

        step
    });

    subs.collect()
}

fn mirror_sub(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> SubQuestRow {
    let gm_only = state(QuestId(4242), QuestState::Finished);
    let lent = TRIAL.0.to_string();
    let mut lend = sub(MIRROR_QUEST, MIRROR_MAIN, 1, gm_only);
    lend.finish_exec = vec![QuestExec {
        kind: TypeName::Known(QuestExecType::LockMirrorAvatarTeam),
        params: vec![lent.into(), "0".into(), "1".into(), "3".into()],
    }];

    lend
}

pub(crate) fn fan_step(index: u32) -> QuestId {
    QuestId(FAN_MAIN.0 * 100 + index)
}

fn fan_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let gm_only = state(QuestId(4242), QuestState::Finished);
    let mut subs = vec![sub(FAN_GATE, FAN_GATE_MAIN, 1, gm_only)];
    for index in 1..=FAN_STEPS {
        let gated = state(FAN_GATE, QuestState::Finished);
        subs.push(sub(fan_step(index), FAN_MAIN, index, gated));
    }

    subs.push(sub(
        FAN_AFTER,
        FAN_AFTER_MAIN,
        1,
        state(FAN_GATE, QuestState::Finished),
    ));
    let after = state(FAN_AFTER, QuestState::Unfinished);
    subs.push(sub(FAN_FOLLOW, FAN_AFTER_MAIN, 2, after));

    subs
}

/// 7.3's numbers over three days: a training day, a rest day's story and the last one.
fn schedule_tables() -> ScheduleTables {
    let day = |day, kind, story| ScheduleDayRow { day, kind, story };
    let days = vec![
        day(1, ScheduleDayKind::TrainingDay, 0),
        day(2, ScheduleDayKind::RestDay, 1),
        day(3, ScheduleDayKind::FinalTestDay, 4),
    ];
    let operation = |schedule_id, success, failure, perfect| ScheduleOperationRow {
        schedule_id,
        parent_quest_id: PAGE_MAIN,
        start_quest_id: PAGE_QUEST,
        success,
        failure,
        perfect,
    };
    let operations = vec![
        operation(FAN_MEETING, [15, -5, -30], [0, -5, -30], Some([20, 0, 0])),
        operation(REST, [0, 0, 50], [0; 3], None),
    ];

    ScheduleTables {
        overall: ScheduleOverallRow {
            start_quest: SCHEDULE_OPENER,
            first_attributes: [0, 40, 0],
            white_max: 100,
            black_max: 100,
            energy_max: 100,
        },
        days: Table::from_rows("schedule days", days).unwrap(),
        operations: Table::from_rows("schedule operations", operations).unwrap(),
        buffs: Table::from_rows("schedule buffs", schedule_buffs()).unwrap(),
        events: Table::from_rows("schedule events", schedule_events()).unwrap(),
        stories: Table::from_rows("schedule stories", schedule_stories()).unwrap(),
        story_effects: Table::default(),
        endings: Table::from_rows("schedule endings", schedule_endings()).unwrap(),
    }
}

fn schedule_buffs() -> Vec<ScheduleBuffRow> {
    let buff = |buff_id, effect_type| ScheduleBuffRow {
        buff_id,
        schedules: vec![FAN_MEETING],
        effect_type,
        uses: 1,
    };

    vec![
        buff(1, ScheduleEffect::AlwaysBigSuccess),
        buff(7, ScheduleEffect::AlwaysFailure),
    ]
}

fn schedule_cond(kind: ScheduleCondType, param: &str) -> ScheduleCond {
    ScheduleCond { kind, param: vec![param.into(), String::new()] }
}

fn schedule_events() -> Vec<ScheduleEventRow> {
    let event = |id, schedule: Option<&str>, change: &[i32], is_fallback| ScheduleEventRow {
        id,
        conds: schedule
            .map(|schedule| schedule_cond(ScheduleCondType::Schedule, schedule))
            .into_iter()
            .collect(),
        options: vec![ScheduleOption { change: change.to_vec(), buff_id: 0 }],
        is_fallback,
    };

    vec![
        event(8, Some("1"), &[3, 0, 10], true),
        event(9, Some("4"), &[0, 0, 0], true),
        event(17, Some("1"), &[-2, 5, 0, 5], false),
    ]
}

fn schedule_stories() -> Vec<ScheduleStoryRow> {
    let story = |story_id, priority, conds| ScheduleStoryRow {
        story_id,
        parent_quest_id: PAGE_STORY_MAIN,
        start_quest_id: PAGE_STORY,
        priority,
        conds,
        can_skip: story_id != 4,
        ..ScheduleStoryRow::default()
    };
    let recognised = vec![
        schedule_cond(ScheduleCondType::WhiteGreater, "30"),
        schedule_cond(ScheduleCondType::Schedule, "1"),
    ];

    vec![
        story(1, 0, Vec::new()),
        story(4, 0, Vec::new()),
        story(5, 1, recognised),
    ]
}

fn schedule_endings() -> Vec<ScheduleEndingRow> {
    let ending = |id, priority, white, black, stories| ScheduleEndingRow {
        id,
        priority,
        white,
        black,
        stories,
        global_var: 7_701_301,
        var_value: 0,
    };

    vec![
        ending(1, 3, 80, 0, vec![6]),
        ending(3, 4, 40, 40, Vec::new()),
        ending(5, 5, 0, 0, Vec::new()),
    ]
}

fn assignment_tables() -> AssignmentTables {
    let quests = ASSIGNMENTS_IN_ORDER
        .map(|(id, start_quest_id, _)| AssignmentRow { id, start_quest_id })
        .into();
    let stage =
        |stage_id, assignments, open_var| AssignmentStageRow { stage_id, assignments, open_var };
    let stages = vec![
        stage(1, vec![101, 102], 0),
        stage(2, vec![107], ASSIGNMENT_PART),
    ];

    AssignmentTables {
        quests: Table::from_rows("assignments", quests).unwrap(),
        stages: Table::from_rows("assignment parts", stages).unwrap(),
        rules: AssignmentRules {
            leave_var: ASSIGNMENT_AWAY,
            back_var: ASSIGNMENT_BACK,
            refresh_id: ASSIGNMENT_REFRESH,
        },
    }
}

fn glasses_chat_tables() -> GlassesChatTables {
    let message = |step| GlassesMessageRow {
        id: GLASSES_TOPIC * 1000 + step,
        topic: GLASSES_TOPIC,
        step,
    };
    let option = |id, topic, step| GlassesOptionRow { id, topic, step };
    let messages = [1, 3, 4, 5, 6, 7, 8].map(message).into();
    let options = vec![
        option(GLASSES_OPTION, GLASSES_TOPIC, 2),
        option(1_001_011, 1001, 2),
    ];

    GlassesChatTables {
        messages: Table::from_rows("glasses messages", messages).unwrap(),
        options: Table::from_rows("glasses options", options).unwrap(),
    }
}

fn assignment_subs() -> [SubQuestRow; 3] {
    ASSIGNMENTS_IN_ORDER.map(|(id, quest, main)| {
        let given = cond(QuestCondType::ReputationSnezTaskActive, &[i64::from(id)]);
        SubQuestRow {
            finish_parent: true,
            ..sub(quest, main, 1, vec![given])
        }
    })
}

fn occupancy_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let gm_only = || state(QuestId(4242), QuestState::Finished);
    let opener = sub(SCHEDULE_OPENER, SCHEDULE_MAIN, 1, gm_only());
    let from_page = |id, main| SubQuestRow {
        accept: None,
        is_rewind: true,
        ..sub(id, main, 1, Vec::new())
    };
    let page_next = SubQuestRow {
        finish_parent: true,
        ..sub(
            PAGE_NEXT,
            PAGE_MAIN,
            2,
            state(PAGE_QUEST, QuestState::Finished),
        )
    };
    let story_next = SubQuestRow {
        finish_parent: true,
        ..sub(
            STORY_NEXT,
            STORY_MAIN,
            2,
            state(STORY_QUEST, QuestState::Finished),
        )
    };
    let page_story = SubQuestRow {
        finish_parent: true,
        ..from_page(PAGE_STORY, PAGE_STORY_MAIN)
    };
    let mut holder = sub(HOLDER_QUEST, HOLDER_MAIN, 1, gm_only());
    holder.exclusive_npc_list = vec![HELD_NPC];
    holder.exclusive_place_list = vec![HELD_PLACE];
    let share_var = vec![cond(
        QuestCondType::QuestGlobalVarEqual,
        &[i64::from(SHARE_VAR), 1],
    )];
    let mut sharer = sub(SHARER_QUEST, SHARER_MAIN, 1, share_var.clone());
    sharer.shared_npc_list = vec![HELD_NPC];
    let mut waiter = sub(WAITER_QUEST, WAITER_MAIN, 1, gm_only());
    waiter.exclusive_npc_list = vec![HELD_NPC];
    let mut second = sub(SECOND_WAITER, SECOND_WAITER_MAIN, 1, gm_only());
    second.exclusive_npc_list = vec![HELD_NPC];
    let mut place = sub(PLACE_WAITER, PLACE_WAITER_MAIN, 1, gm_only());
    place.exclusive_place_list = vec![HELD_PLACE];
    let mut self_sharer = sub(SELF_SHARER, SELF_SHARER_MAIN, 1, share_var.clone());
    self_sharer.exclusive_npc_list = vec![LOOP_NPC];
    self_sharer.shared_npc_list = vec![LOOP_NPC];
    let mut first = sub(MUTUAL_FIRST, MUTUAL_MAIN, 1, share_var.clone());
    first.exclusive_npc_list = vec![MUTUAL_FIRST_NPC];
    first.shared_npc_list = vec![MUTUAL_SECOND_NPC];
    let mut second_mutual = sub(MUTUAL_SECOND, MUTUAL_MAIN, 2, share_var.clone());
    second_mutual.exclusive_npc_list = vec![MUTUAL_SECOND_NPC];
    second_mutual.shared_npc_list = vec![MUTUAL_FIRST_NPC];
    let mut root = sub(CONVERGE_ROOT, CONVERGE_MAIN, 1, gm_only());
    root.exclusive_npc_list = vec![CONVERGE_ROOT_NPC];
    let mut left = sub(CONVERGE_LEFT, CONVERGE_MAIN, 2, share_var.clone());
    left.exclusive_npc_list = vec![CONVERGE_LEFT_NPC];
    left.shared_npc_list = vec![CONVERGE_ROOT_NPC];
    let mut right = sub(CONVERGE_RIGHT, CONVERGE_MAIN, 3, share_var.clone());
    right.exclusive_npc_list = vec![CONVERGE_RIGHT_NPC];
    right.shared_npc_list = vec![CONVERGE_ROOT_NPC];
    let mut tail = sub(CONVERGE_TAIL, CONVERGE_MAIN, 4, share_var);
    tail.shared_npc_list = vec![CONVERGE_LEFT_NPC, CONVERGE_RIGHT_NPC];

    vec![
        opener,
        SubQuestRow {
            is_rewind: true,
            ..sub(
                PAGE_QUEST,
                PAGE_MAIN,
                1,
                state(SCHEDULE_OPENER, QuestState::Finished),
            )
        },
        page_next,
        page_story,
        from_page(STORY_QUEST, STORY_MAIN),
        story_next,
        sub(
            TOPIC_QUEST,
            TOPIC_MAIN,
            1,
            state(SCHEDULE_OPENER, QuestState::Finished),
        ),
        holder,
        sharer,
        waiter,
        second,
        place,
        self_sharer,
        first,
        second_mutual,
        root,
        left,
        right,
        tail,
    ]
}

fn counter_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let add = |id: i64| QuestExec {
        kind: TypeName::Known(QuestExecType::AddQuestProgress),
        params: vec![id.to_string().into(), "1".into()],
    };

    let counted = |id: i64, count: u32| QuestContent {
        count,
        ..content(QuestContentType::AddQuestProgress, &[id, 0])
    };

    let gated = || state(COUNTER_GATE, QuestState::Finished);

    let gm_only = state(QuestId(4242), QuestState::Finished);
    let mut subs = vec![sub(COUNTER_GATE, COUNTER_MAIN, 1, gm_only)];
    let mut previous = COUNTER_GATE;
    for (order, producer) in (2..).zip(COUNTER_PRODUCERS) {
        let after = state(previous, QuestState::Finished);
        let mut step = sub(producer, COUNTER_MAIN, order, after);
        step.finish_exec = vec![add(COUNTED)];
        subs.push(step);
        previous = producer;
    }

    let mut counter = sub(COUNTER, COUNTER_MAIN, 5, gated());
    counter.finish_cond = vec![counted(COUNTED, 3)];
    counter.finish_exec = vec![add(COUNTED_NEXT)];

    let mut next = sub(COUNTER_NEXT, COUNTER_MAIN, 6, gated());
    next.finish_cond = vec![counted(COUNTED_NEXT, 1)];

    let after_every_producer = state(previous, QuestState::Finished);
    let mut late = sub(COUNTER_LATE, COUNTER_MAIN, 7, after_every_producer);
    late.finish_cond = vec![counted(COUNTED, 3)];
    subs.extend([counter, next, late]);

    subs
}

fn glider_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let gm_only = state(QuestId(4242), QuestState::Finished);
    let first = sub(GLIDER_FIRST, GLIDER_MAIN, 1, gm_only);

    let mut glider = sub(
        GLIDER_STEP,
        GLIDER_MAIN,
        2,
        state(GLIDER_FIRST, QuestState::Finished),
    );
    glider.finish_exec = vec![QuestExec {
        kind: TypeName::Known(QuestExecType::SetIsFlyable),
        params: vec!["1".into()],
    }];

    let mut last = sub(
        GLIDER_LAST,
        GLIDER_MAIN,
        3,
        state(GLIDER_STEP, QuestState::Finished),
    );
    last.finish_parent = true;

    vec![first, glider, last]
}

fn loop_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let gm_only = || state(QuestId(4242), QuestState::Finished);

    let mut back = sub(LOOP_BACK, LOOP_MAIN, 2, gm_only());
    back.finish_exec = vec![QuestExec {
        kind: TypeName::Known(QuestExecType::RollbackQuest),
        params: vec![LOOP_FIRST.0.to_string().into()],
    }];

    let mut last = sub(LOOP_LAST, LOOP_MAIN, 3, gm_only());
    last.finish_parent = true;

    vec![last, back, sub(LOOP_FIRST, LOOP_MAIN, 1, gm_only())]
}

fn grant_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let gm_only = || state(QuestId(4242), QuestState::Finished);
    let exec = |kind, params: [&str; 2]| QuestExec {
        kind: TypeName::Known(kind),
        params: params.map(Into::into).to_vec(),
    };
    let set_open_state = |id: u32, value| {
        let id = id.to_string();
        exec(QuestExecType::SetOpenState, [id.as_str(), value])
    };
    let refresh_var = |value| {
        let var = REFRESH_VAR.to_string();
        exec(QuestExecType::SetQuestGlobalVar, [var.as_str(), value])
    };

    let co_op_scene = QuestExec {
        kind: TypeName::Known(QuestExecType::UnlockSceneMp),
        params: vec![FIRMAMENT.0.to_string().into()],
    };

    let glasses_topic = || {
        let topic = GLASSES_TOPIC.to_string();
        exec(
            QuestExecType::SetTpsGlassesChatProgress,
            [topic.as_str(), "1"],
        )
    };

    let mut step = sub(GRANT_STEP, GRANT_MAIN, 1, gm_only());
    step.finish_exec = vec![
        set_open_state(GRANTED, "1"),
        set_open_state(CLOSED, "0"),
        set_open_state(REOPENED, "1"),
        set_open_state(TOGGLED, "1"),
        refresh_var("7"),
        glasses_topic(),
        co_op_scene,
    ];

    let mut end = sub(GRANT_END, GRANT_MAIN, 2, gm_only());
    end.finish_parent = true;
    end.finish_exec = vec![set_open_state(TOGGLED, "0")];

    let mut last = sub(GRANT_LAST, GRANT_MAIN, 3, gm_only());
    last.finish_exec = vec![refresh_var("9")];

    vec![end, last, step]
}

fn cricket_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let crickets = |id, main, finish_cond_comb| {
        let gm_only = state(QuestId(4242), QuestState::Finished);
        let mut step = sub(id, main, 1, gm_only);
        let caught = content(QuestContentType::ObtainMaterialWithSubtype, &[9, 0]);
        step.finish_cond.insert(0, caught);
        step.fail_cond = vec![content(QuestContentType::NotFinishPlot, &[plot(id), 0])];

        SubQuestRow { finish_cond_comb, ..step }
    };

    vec![
        crickets(CRICKET_QUEST, CRICKET_MAIN, LogicType::None),
        crickets(CRICKET_OR_QUEST, CRICKET_OR_MAIN, LogicType::Or),
    ]
}

fn refresh_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let var_step = |id, main, is_refresh_single_mode_only| {
        let gm_only = state(QuestId(4242), QuestState::Finished);
        let mut step = sub(id, main, 1, gm_only);
        let reached = content(
            QuestContentType::QuestGlobalVarEqual,
            &[i64::from(REFRESH_VAR), 3],
        );
        step.finish_cond = vec![reached];

        SubQuestRow { is_refresh_single_mode_only, ..step }
    };

    vec![
        var_step(HELD_REFRESH_QUEST, HELD_REFRESH_MAIN, true),
        var_step(FREE_REFRESH_QUEST, FREE_REFRESH_MAIN, false),
    ]
}

/// Which steps of a test commission wait on its task running, besides their state cond.
#[derive(Clone, Copy)]
enum TaskStart {
    EveryStep,
    EntranceOnly,
}

pub(crate) fn commission_step(main: MainQuestId, order: u32) -> QuestId {
    QuestId(main.0 * 100 + order)
}

/// 24007's six steps: 2 to 5 on 1's finish, then 6, which ends the main, on 5's.
fn commission_steps(main: MainQuestId, task_start: TaskStart) -> Vec<SubQuestRow> {
    let running = cond(QuestCondType::DailyTaskStart, &[i64::from(COMMISSION_TASK)]);
    let finished = |order| {
        let step = i64::from(commission_step(main, order).0);
        cond(
            QuestCondType::StateEqual,
            &[step, i64::from(QuestState::Finished.code())],
        )
    };

    let conds = |waits_on| match task_start {
        TaskStart::EveryStep => vec![running.clone(), finished(waits_on)],
        TaskStart::EntranceOnly => vec![finished(waits_on)],
    };

    let entrance = commission_step(main, 1);
    let mut steps = vec![sub(entrance, main, 1, vec![running.clone()])];
    for order in 2..=5 {
        steps.push(sub(commission_step(main, order), main, order, conds(1)));
    }

    let mut end = sub(commission_step(main, 6), main, 6, conds(5));
    end.finish_parent = true;
    steps.push(end);

    steps
}

fn multi_fail_subs(state: &dyn Fn(QuestId, QuestState) -> Vec<QuestCond>) -> Vec<SubQuestRow> {
    let failing_on = |id, main, fail_cond, fail_cond_comb| {
        let gm_only = state(QuestId(4242), QuestState::Finished);

        SubQuestRow {
            fail_cond,
            fail_cond_comb,
            ..sub(id, main, 1, gm_only)
        }
    };

    let left_branch = || {
        let differs = |key: u32, value| {
            content(
                QuestContentType::QuestGlobalVarNotEqual,
                &[i64::from(key), value],
            )
        };
        vec![differs(BRANCH_VAR, 2), differs(SIDE_VAR, 0)]
    };

    let gave_up_the_ride = || {
        vec![
            content(QuestContentType::TeamDead, &[0, 0]),
            content(QuestContentType::AnyManualTransport, &[0, 0]),
            content(
                QuestContentType::LeaveVehicle,
                &[i64::from(RIDE_VEHICLE), 0],
            ),
        ]
    };

    vec![
        failing_on(BRANCH_QUEST, BRANCH_MAIN, left_branch(), LogicType::Or),
        failing_on(
            BRANCH_AND_QUEST,
            BRANCH_AND_MAIN,
            left_branch(),
            LogicType::None,
        ),
        failing_on(RIDE_QUEST, RIDE_MAIN, gave_up_the_ride(), LogicType::Or),
        failing_on(
            RIDE_AND_QUEST,
            RIDE_AND_MAIN,
            gave_up_the_ride(),
            LogicType::None,
        ),
    ]
}

/// A waypoint of scene 3 outside every city.
pub(crate) const SCENE_POINT: PointId = PointId(10);
pub(crate) const PERSISTENT_SCENE: SceneId = SceneId(20374);

/// The test pack's one city and its one level 1 area, on scene 3.
pub(crate) const CITY: u32 = 1;
pub(crate) const CITY_AREA: u32 = 301;

/// Two map layers of one floor, whose group lies in `CITY_AREA`, so on scene 3.
pub(crate) const MAP_LAYER: u32 = 3701;
pub(crate) const SUB_MAP_LAYER: u32 = 3702;
const MAP_LAYER_FLOOR: u32 = 3701;
pub(crate) const MAP_LAYER_GROUP: u32 = 37;

/// Scene 3 points of `CITY_AREA`: a statue, a waypoint and a virtual statue.
pub(crate) const CITY_STATUE: PointId = PointId(20);
pub(crate) const CITY_WAYPOINT: PointId = PointId(21);
pub(crate) const CITY_VIRTUAL_STATUE: PointId = PointId(22);

fn scene_tables() -> SceneTables {
    let waypoint = ScenePoint {
        kind: ScenePointKind::SceneTransPoint,
        ..ScenePoint::default()
    };

    let in_city = |kind, trans_type| ScenePoint {
        kind,
        trans_type,
        area_id: CITY_AREA,
        ..ScenePoint::default()
    };

    let points = ScenePoints {
        points: BTreeMap::from([
            (SCENE_POINT, waypoint),
            (
                CITY_STATUE,
                in_city(ScenePointKind::SceneTransPoint, TransPointType::Tower),
            ),
            (
                CITY_WAYPOINT,
                in_city(ScenePointKind::SceneTransPoint, TransPointType::Normal),
            ),
            (
                CITY_VIRTUAL_STATUE,
                in_city(ScenePointKind::VirtualTransPoint, TransPointType::Tower),
            ),
        ]),
    };

    let city = CityRow {
        city_id: CITY,
        area_id_vec: vec![CITY_AREA],
        ..CityRow::default()
    };
    let city_area = WorldAreaRow {
        id: 1,
        scene_id: SceneId(3),
        area_type: WorldAreaType::Level1,
        area_id1: CITY_AREA,
        area_id2: 0,
        ..Default::default()
    };

    let map_area = MapAreaRow {
        id: MAP_AREA,
        scene_id: SceneId(3),
        map_area_state: MapAreaState::None,
    };

    let scene = |id, scene_type| SceneRow { id: SceneId(id), scene_type, ..SceneRow::default() };
    let scenes = vec![
        scene(3, SceneType::World),
        SceneRow {
            mp_type: SceneMpType::SingleUntilUnlocked,
            ..scene(FIRMAMENT.0, SceneType::World)
        },
        scene(1080, SceneType::Room),
        scene(2001, SceneType::HomeWorld),
        scene(20299, SceneType::Dungeon),
        SceneRow {
            subtype: "SCENE_SUB_TYPE_PERSISTENT_DUNGEON".into(),
            ..scene(PERSISTENT_SCENE.0, SceneType::Dungeon)
        },
    ];

    let weekly = RefreshPolicyRow {
        id: ASSIGNMENT_REFRESH,
        refresh_type: RefreshType::Weekly,
        time: vec![14_400],
    };

    SceneTables {
        refresh_policies: Table::from_rows("policies", vec![weekly]).unwrap(),
        scenes: Table::from_rows("scenes", scenes).unwrap(),
        points: HashMap::from([(SceneId(3), points)]),
        map_areas: Table::from_rows("map areas", vec![map_area]).unwrap(),
        world_areas: Table::from_rows("world areas", vec![city_area]).unwrap(),
        cities: Table::from_rows("cities", vec![city]).unwrap(),
        scene_tags: Table::from_rows("scene tags", scene_tag_rows()).unwrap(),
        map_layers: Table::from_rows("map layers", map_layer_rows()).unwrap(),
        map_layer_floors: Table::from_rows("floors", vec![map_layer_floor()]).unwrap(),
        map_layer_groups: Table::from_rows("groups", vec![map_layer_group()]).unwrap(),
        ..SceneTables::default()
    }
}

/// Tags 2153 and 2152 in the big world.
fn scene_tag_rows() -> Vec<SceneTagRow> {
    let tag = |id| SceneTagRow { id, scene_id: SceneId(3), ..SceneTagRow::default() };
    vec![tag(2153), tag(2152)]
}

fn map_layer_rows() -> Vec<MapLayerRow> {
    let layer = |id| MapLayerRow { id, floor_id: MAP_LAYER_FLOOR };
    vec![layer(MAP_LAYER), layer(SUB_MAP_LAYER)]
}

fn map_layer_floor() -> MapLayerFloorRow {
    MapLayerFloorRow { id: MAP_LAYER_FLOOR, group_id: MAP_LAYER_GROUP }
}

fn map_layer_group() -> MapLayerGroupRow {
    MapLayerGroupRow {
        id: MAP_LAYER_GROUP,
        area_id_list: vec![CITY_AREA],
        ..Default::default()
    }
}

fn level_holds(_: &CondCx, _: &QuestCond) -> bool {
    true
}

fn level_refused(_: &CondCx, _: &QuestCond) -> bool {
    false
}

fn state_equal(cx: &CondCx, cond: &QuestCond) -> bool {
    let [quest, state] = cond.params[..] else {
        return false;
    };
    let quest = QuestId(u32::try_from(quest).unwrap());

    crate::api::state(cx.world, cx.player, quest).code() == u32::try_from(state).unwrap()
}

fn state_not_equal(cx: &CondCx, cond: &QuestCond) -> bool {
    !state_equal(cx, cond)
}

fn set_global(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let key = exec.params[0].parse().unwrap();
    let value = exec.params[1].parse().unwrap();
    crate::vars::set_global_var(cx.world, cx.player, key, value);

    Ok(())
}

const fn cond_entry(kind: QuestCondType, eval: fn(&CondCx, &QuestCond) -> bool) -> CondHandler {
    CondHandler {
        kind,
        needs: Needs::Core,
        provenance: Provenance::Official,
        eval,
    }
}

static ACCEPT_CONDS: &[CondHandler] = &[
    cond_entry(QuestCondType::StateEqual, state_equal),
    cond_entry(QuestCondType::StateNotEqual, state_not_equal),
    cond_entry(
        QuestCondType::DailyTaskStart,
        crate::daily::daily_task_start,
    ),
    cond_entry(QuestCondType::PlayerLevelEqualGreater, level_holds),
    cond_entry(
        QuestCondType::PersonalLineUnlock,
        crate::story::personal_line::personal_line_unlock,
    ),
    cond_entry(
        QuestCondType::MainCoopStart,
        crate::story::coop::main_coop_start,
    ),
    cond_entry(
        QuestCondType::TimeVarPassDay,
        crate::vars::time::time_var_pass_day_cond,
    ),
    cond_entry(
        QuestCondType::ReputationSnezTaskActive,
        crate::pages::assignments::is_given,
    ),
];

static REFUSE_CONDS: &[CondHandler] = &[
    cond_entry(QuestCondType::StateEqual, state_equal),
    cond_entry(QuestCondType::StateNotEqual, state_not_equal),
    cond_entry(QuestCondType::PlayerLevelEqualGreater, level_refused),
];

static EXECS: &[ExecHandler] = &[
    ExecHandler {
        kind: QuestExecType::SetQuestGlobalVar,
        needs: Needs::Core,
        provenance: Provenance::Official,
        run: set_global,
    },
    ExecHandler {
        kind: QuestExecType::UnlockSceneMp,
        needs: Needs::Core,
        provenance: Provenance::Recovered,
        run: unlock_scene_mp,
    },
    ExecHandler {
        kind: QuestExecType::SetTpsGlassesChatProgress,
        needs: Needs::Core,
        provenance: Provenance::Recovered,
        run: set_glasses_chat_progress,
    },
];

#[derive(Resource, Default)]
struct StateLog {
    quests: Vec<(QuestId, QuestState)>,
    parents: Vec<(MainQuestId, ParentQuestState)>,
    cleared_ranges: Vec<QuestId>,
    intents: Vec<String>,
    unlocked_lines: Vec<u32>,
    gadget_givings: Vec<GadgetGivingChanged>,
    coop_saves: Vec<MainCoopSaved>,
    coop_vars: Vec<MainCoopVarSet>,
}

fn log_intent<I: Intent>(world: &mut World, intent: I) {
    let logged = format!("{intent:?}");
    world
        .get_resource_or_init::<StateLog>()
        .intents
        .push(logged);
}

/// Stands in for feature-activity, so the gate passes the quests its handlers need.
const ACTIVITY_STAND_IN: Plugin = Plugin { name: ACTIVITY, api: 1, build: |_| {} };

/// Stands in for feature-exploration, so the gate passes the quests its handlers need.
const EXPLORATION_STAND_IN: Plugin = Plugin { name: EXPLORATION, api: 1, build: |_| {} };

/// Stands in for feature-gcg, so the gate passes the quests its handlers need.
const GCG_STAND_IN: Plugin = Plugin { name: GCG, api: 1, build: |_| {} };

const TEST_PLUGIN: Plugin = Plugin {
    name: "test-quest-log",
    api: 1,
    build: |registrar| {
        registrar.add(crate::PLUGIN);
        registrar.add(ACTIVITY_STAND_IN);
        registrar.add(EXPLORATION_STAND_IN);
        registrar.add(GCG_STAND_IN);
        registrar.on_event::<QuestStateChanged>(|world, event| {
            let entry = (event.quest_id, event.state);
            world.get_resource_or_init::<StateLog>().quests.push(entry);
        });

        registrar.on_event::<ParentQuestStateChanged>(|world, event| {
            let entry = (event.main_id, event.state);
            world.get_resource_or_init::<StateLog>().parents.push(entry);
        });

        registrar.on_intent::<UnregisterQuestSceneRange>(|world, intent| {
            let cleared = &mut world.get_resource_or_init::<StateLog>().cleared_ranges;
            cleared.push(intent.quest);
        });

        registrar.on_event::<PersonalLineUnlocked>(|world, event| {
            let unlocked = &mut world.get_resource_or_init::<StateLog>().unlocked_lines;
            unlocked.push(event.id);
        });

        registrar.on_event::<GadgetGivingChanged>(|world, event| {
            let changes = &mut world.get_resource_or_init::<StateLog>().gadget_givings;
            changes.push(*event);
        });

        registrar.on_event::<MainCoopSaved>(|world, event| {
            let saves = &mut world.get_resource_or_init::<StateLog>().coop_saves;
            saves.push(event.clone());
        });

        registrar.on_event::<MainCoopVarSet>(|world, event| {
            let vars = &mut world.get_resource_or_init::<StateLog>().coop_vars;
            vars.push(*event);
        });

        registrar.on_intent(log_intent::<RefreshGroupSuite>);
        registrar.on_intent(log_intent::<SetAranaraCollection>);
        registrar.on_intent(log_intent::<SetActivityCondState>);
        registrar.on_intent(log_intent::<RefreshGroupMonster>);
        registrar.on_intent(log_intent::<CreatePatternGroup>);
        registrar.on_intent(log_intent::<RemovePatternGroup>);
        registrar.on_intent(log_intent::<RegisterDynamicGroup>);
        registrar.on_intent(log_intent::<UnregisterDynamicGroup>);
        registrar.on_intent(log_intent::<RefreshWorldQuestFlowSuite>);
        registrar.on_intent(log_intent::<NotifyGroupLua>);
        registrar.on_intent(log_intent::<SetSceneTag>);
        registrar.on_intent(log_intent::<ReloadTerrain>);
        registrar.on_intent(log_intent::<ChangeLevelTag>);
        registrar.on_intent(log_intent::<SetWeatherArea>);
        registrar.on_intent(log_intent::<SetClimateArea>);
        registrar.on_intent(log_intent::<LockWeather>);
        registrar.on_intent(log_intent::<LockGameTime>);
        registrar.on_intent(log_intent::<SetGameTime>);
        registrar.on_intent(log_intent::<FillCurAvatarEnergy>);
        registrar.on_intent(log_intent::<ChangeAvatarElement>);
        registrar.on_intent(log_intent::<RegisterDailyTaskGroups>);
        registrar.on_intent(log_intent::<UnregisterDailyTaskGroups>);
        registrar.on_intent(log_intent::<ReviveAvatar>);
        registrar.on_intent(log_intent::<ReviveTeam>);
        registrar.on_intent(log_intent::<TransferToScenePoint>);
        registrar.on_intent(log_intent::<TransferPlayer>);
        registrar.on_intent(log_intent::<SetGadgetTalkState>);
        registrar.on_intent(log_intent::<RegisterQuestSceneRange>);
        registrar.on_intent(log_intent::<SpawnVehicle>);
        registrar.on_intent(log_intent::<ExitVehicle>);
        registrar.on_intent(log_intent::<ClearVehicle>);
        registrar.on_intent(log_intent::<ResetPersistentDungeon>);
        registrar.on_intent(log_intent::<SetDungeonExitPoint>);
        registrar.on_intent(log_intent::<SetDungeonWeatherArea>);
        registrar.on_intent(log_intent::<ChangeCurrentAvatar>);
        registrar.on_intent(log_intent::<ShowTrainFigure>);
        registrar.on_intent(log_intent::<RefreshMoonPhase>);
    },
};

pub(crate) struct Harness {
    pub registry: Arc<Registry>,
    pub world: World,
    pub react: Schedule,
    pub player: Entity,
}

impl Harness {
    /// A first login with an empty save, settled, packets dropped, the test handlers in place.
    pub fn new() -> Self {
        let mut registrar = Registrar::new();
        registrar.add(TEST_PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(test_pack()),
            now: NOW,
        };

        let parts = registry.new_world(&init, &|_| {});
        let mut harness = Self {
            registry,
            world: parts.world,
            react: parts.react,
            player: Entity::PLACEHOLDER,
        };

        harness.player = harness
            .registry
            .restore_player(
                &mut harness.world,
                UID,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        harness.handlers(TestHandlers::Accept);
        harness.settle();
        harness.sent();
        harness.clear_events();

        harness
    }

    /// `QUEST` accepted and started, its packets and events dropped.
    pub fn with_live_quest() -> Self {
        let mut harness = Self::new();
        harness.push(QuestOp::Accept {
            quest: QUEST,
            source: AcceptSource::Cond,
            gate: Gate::Honour,
        });

        harness.sent();
        harness.clear_events();

        harness
    }

    /// Both steps of `MAIN` finished, so the parent is.
    pub fn with_finished_parent() -> Self {
        let mut harness = Self::with_live_quest();
        harness.push(QuestOp::Finish { quest: QUEST });
        harness.push(QuestOp::Finish { quest: NEXT });
        harness.sent();
        harness.clear_events();

        harness
    }

    pub fn handlers(&mut self, handlers: TestHandlers) {
        let conds = match handlers {
            TestHandlers::Accept => ACCEPT_CONDS,
            TestHandlers::Refuse => REFUSE_CONDS,
        };
        self.world
            .insert_resource(Handlers { conds, contents: CONTENTS, execs: EXECS });
    }

    pub fn push(&mut self, op: QuestOp) {
        push(&mut self.world, self.player, op);
        self.settle();
    }

    pub fn login(&mut self) {
        self.registry
            .run_player_hooks(&mut self.world, PlayerPhase::Login, self.player);
        self.settle();
    }

    pub fn settle(&mut self) {
        let report = settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
        assert!(report.tripped.is_none());
    }

    pub fn set_players(&mut self, players: u32) {
        self.world.entity_mut(self.player).insert(WorldFacts {
            scene_id: SceneId(3),
            players,
            in_own_world: true,
            is_host: true,
            in_dungeon: false,
            world_mp: false,
        });
    }

    /// Opens `HIGH_ACTIVITY`, so `HIGH_CHAPTER` is pre-open.
    pub fn open_high_activity(&mut self) {
        let reads = WorldReads {
            activity_open: |_, _, activity| activity == HIGH_ACTIVITY,
            ..WorldReads::default()
        };
        self.world.insert_resource(reads);
    }

    pub fn set_level(&mut self, level: u32) {
        set_prop(
            &mut self.world,
            self.player,
            PlayerProp::PlayerLevel,
            i64::from(level),
        );
    }

    pub fn book(&self) -> &QuestBook {
        self.world.get::<QuestBook>(self.player).unwrap()
    }

    pub fn data(&self) -> Arc<ResourcePack> {
        crate::tables(&self.world)
    }

    pub fn now_secs(&self) -> u32 {
        (NOW.0 / 1000) as u32
    }

    pub fn ctx(&self) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        }
    }

    /// Everything sent since the last call.
    pub fn sent(&mut self) -> Vec<Packet> {
        self.world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|outbound| outbound.packet)
            .collect()
    }

    /// The one packet sent since the last call, decoded.
    pub fn only_sent<M: TryFrom<Packet>>(&mut self) -> M {
        let sent = self.sent();
        assert_eq!(sent.len(), 1, "{:?}", kinds(&sent));

        decode(sent[0].clone())
    }

    pub fn last_sent<M: TryFrom<Packet>>(&mut self) -> M {
        let sent = self.sent();
        decode(sent.last().expect("something was sent").clone())
    }

    pub fn clear_events(&mut self) {
        self.world.insert_resource(StateLog::default());
    }

    pub fn quest_states(&self) -> Vec<(QuestId, QuestState)> {
        self.world.resource::<StateLog>().quests.clone()
    }

    pub fn parent_states(&self) -> Vec<(MainQuestId, ParentQuestState)> {
        self.world.resource::<StateLog>().parents.clone()
    }

    /// Each world intent the quest pushed since the last `clear_events`, as its `Debug` form.
    pub fn intents(&self) -> Vec<String> {
        self.world.resource::<StateLog>().intents.clone()
    }

    /// Each `PersonalLineUnlocked` since the last `clear_events`, by line id.
    pub fn unlocked_lines(&self) -> Vec<u32> {
        self.world.resource::<StateLog>().unlocked_lines.clone()
    }

    /// Every quest whose scene range an `UnregisterQuestSceneRange` cleared, in request order.
    pub fn cleared_ranges(&self) -> Vec<QuestId> {
        self.world.resource::<StateLog>().cleared_ranges.clone()
    }

    pub fn gadget_givings(&self) -> Vec<GadgetGivingChanged> {
        self.world.resource::<StateLog>().gadget_givings.clone()
    }

    pub fn coop_saves(&self) -> Vec<MainCoopSaved> {
        self.world.resource::<StateLog>().coop_saves.clone()
    }

    pub fn coop_vars(&self) -> Vec<MainCoopVarSet> {
        self.world.resource::<StateLog>().coop_vars.clone()
    }

    /// `script` as the `rewind_data` of `quest`, every point placed at `placed`.
    pub fn rewind_script(&mut self, main: MainQuestId, quest: QuestId, script: QuestScript) {
        let parent = ParentQuestScript {
            rewind: BTreeMap::from([(quest, script)]),
            ..ParentQuestScript::default()
        };
        let (scripts, _) =
            QuestScripts::resolve(HashMap::from([(main, parent)]), |_, _| Some(PLACED));
        self.world.insert_resource(scripts);
    }
}

/// Where `Harness::rewind_script` places every point.
pub(crate) const PLACED: Placement = Placement {
    pos: Vec3::new(10.0, 20.0, 30.0),
    rot: Vec3::new(0.0, 90.0, 0.0),
};

/// Runs one exec handler as `quest` of `main` would, then settles what it pushed.
pub(crate) fn run_exec(
    harness: &mut Harness,
    quest: QuestId,
    main: MainQuestId,
    run: fn(&mut ExecCx, &QuestExec) -> Result<(), ExecError>,
    params: &[&str],
) -> Result<(), ExecError> {
    let exec = QuestExec {
        kind: TypeName::Known(QuestExecType::None),
        params: params.iter().map(|param| (*param).into()).collect(),
    };

    let mut cx = ExecCx {
        world: &mut harness.world,
        player: harness.player,
        uid: UID,
        quest,
        main,
    };

    let result = run(&mut cx, &exec);
    harness.settle();

    result
}

pub(crate) fn kinds(sent: &[Packet]) -> Vec<MessageKind> {
    sent.iter().map(Packet::kind).collect()
}

/// Every packet of `M`'s kind, in send order.
pub(crate) fn of<M: TryFrom<Packet>>(sent: &[Packet]) -> Vec<M> {
    sent.iter()
        .filter_map(|packet| M::try_from(packet.clone()).ok())
        .collect()
}

fn decode<M: TryFrom<Packet>>(packet: Packet) -> M {
    let kind = packet.kind();
    M::try_from(packet).unwrap_or_else(|_| panic!("a {kind:?} of another type"))
}
