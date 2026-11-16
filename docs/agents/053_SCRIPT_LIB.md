# Human - Script Lib

"mlua, official split"

"One task per world"

"World / player / features"

"Use 7.1-era Lua for 7.2"

"World first"

---

# Agent - Script Lib

## Scope

Builds `crates/open-shen-script`: the `ScriptLib` table that scene, group and gadget Lua calls,
and the executors for gadget and ability Lua calls. 046 runs trigger conditions and actions on its
`ScriptVm`; this crate installs `ScriptLib` in its `init_world` (registering into 046's
`VmInstallers`) and executes only `GadgetLuaCall` and `AbilityLuaCall`. It is the logic crate
allowed to see both sides (001, mechanism 7). Its bindings are split by provider crate into Cargo
features, so a server can leave out a world, player or feature crate and keep scene scripts
(022's finer features).

- The function catalogue: every name the official server, Grasscutter and AstaPS expose, with
  call counts from the 7.1-era scripts, a class, a provider crate and a milestone.
- The binding layer over 019's `Vm`: the call frame (046's `CurrentCall` for trigger calls, this
  crate's frames for its own), how a binding reaches `&mut World`, the no-re-entrancy rule and its
  one exception (`ExecuteGroupLua`).
- The executors for gadget controller calls (`GadgetLuaCall`) and ability Lua calls
  (`AbilityLuaCall`), both defined by 045.
- The stateless client notifies that scripts trigger (reminders, camera looks, cutscenes,
  tutorials, guides, common tips), sent from here through `Outbox`.
- Return-value and error conventions; unimplemented functions.
- The bindings themselves, staged by call frequency and milestone; each binding is a thin call
  into the crate that owns the operation.

Not here: the VM, sandbox, cache and table extraction (019_LUA); trigger matching, running
trigger bodies, `trigger_count`, group loading, the group event queue and the `ScriptVm`
resource (046_WORLD_GROUP); the operations a
binding calls (their owning plans); constant tables (`EventType`, `GadgetState`, ...) (046, 048).

## Depends on

- 022_SERVER_FACADE: turns `open-shen-script` on with `world-group`, and each script feature on
  with the facade feature of the same name, which its test
  `every_script_feature_is_turned_on_by_the_facade_feature_of_the_same_name` checks.
- 019_LUA: `Vm`, `Vm::install_global`, `Vm::condition`, `Vm::action`, `Vm::lua`, `ChunkKey`,
  `ContextFields`, `ScriptEvent` (ids are `Option<Uid>` and `Option<EntityId>`, 0 in Lua when
  `None`; entity ids are 003's version-neutral value), `host`, `LuaError`, `mlua` re-export, and
  `ENVS_REGISTRY = "open_shen.envs"`: every
  kept chunk's environment, keyed by the `ChunkKey` debug string, so a binding can find a
  function from `&Lua` alone while `ScriptVm` is out of the world (`ExecuteGroupLua`).
- 020_ECS_CORE: `Plugin`, `Registrar`, `Intent`, `request`, `emit`, `Outbox`, `PlayerIndex`,
  `WorldOwner`, `GameData`, `WorldRng`.
- 046_WORLD_GROUP: `ScriptVm(pub Vm)` (used through `World::resource_scope`), `lua_running`,
  `CurrentCall { scene, group, group_id, uid, owner_uid, source_eid, target_eid, function }`
  (the running trigger call), `VmInstallers`, `raise` (events raised during a call are queued as
  `GroupDispatch` on the `SignalQueue`), `evaluate` (tests), and the `api.rs` functions.
- 040_WORLD_SCENE_AOI: `set_eye_point(&mut World, Entity, Vec3) -> Result<Entity, SceneError>`,
  `clear_eye_point(&mut World, Entity)`.
- 045_WORLD_ABILITY_ACTIONS (`exec/lua.rs`): intents `GadgetLuaCall { gadget, function:
  Arc<str>, args: Vec<i64> }`, `AbilityLuaCall { entity, group_id, function: Arc<str>, param: i64
  }`, events `GadgetLuaReturned { gadget, function, value: i64 }`, `AbilityLuaReturned { entity,
  function, value: i64 }`.
- 050, 051, 052: the dungeon, play and home APIs named in the class table.
- 003_TYPES: `Uid`, `GroupId`, `ConfigId`, `SceneId`, `QuestId`, `EntityId`, `Vec3`, `Retcode`.
- 060_QUEST_TALK_TASKS: `giving::activate_gadget(world, player, id, group_id, config_id)` for
  `ActiveGadgetItemGiving`.
- 069_FEATURE_EXPLORATION: the blossom and hunting functions (its `blossom` and `hunting`
  modules) and `aranara::set_state(world, player, id, state)` for any aranara binding.
- Assumed, to reconcile with plans being written: player side, 058
  `player_quest::lua_notify(&mut World, Entity, &str)`, `state(&World, Entity, QuestId) ->
  QuestState`; feature crates' functions named per binding when written.

## Design

### Crate and features

`open-shen-script` always depends on `open-shen-lua`, `open-shen-ecs`, the world crates up to
`open-shen-world-group` (scene, combat, ability, group) and `open-shen-player-core`, which every
build with group scripts has. It always holds the binding layer, the catalogue and stubs, the
executors, `ExecuteGroupLua`, and the classes those crates provide: log, the stateless client
notifies, group, region, challenge (046, 047), scene, player (the world-side player functions and
`GetPlayerItemNum`) and entity.

Every other provider crate Lua reaches is an optional dependency behind one Cargo feature named
like the provider, which is also the facade feature that turns it on (022):

| Feature | Provider | Modules |
|---|---|---|
| `world-gadget` | `open-shen-world-gadget` (048, 049) | `fns/gadget.rs`, `fns/monster.rs` |
| `world-dungeon` | `open-shen-world-dungeon` (050) | `fns/dungeon.rs`, tower functions included |
| `world-play` | `open-shen-world-play` (051) | `fns/play.rs` |
| `world-home` | `open-shen-world-home` (052) | `fns/home.rs` |
| `player-quest` | `open-shen-player-quest` (058, 060) | `fns/quest.rs`, `ActiveGadgetItemGiving` |
| `feature-exploration` | `open-shen-feature-exploration` (069) | `fns/exploration.rs`: blossom, hunting, aranara |
| `feature-activity` | `open-shen-feature-activity` (062) | `fns/activity.rs`: the framework's schedule and open state functions |
| `feature-widget` | `open-shen-feature-widget` (072) | `fns/widget.rs`: `IsWidgetEquipped`, `SetWidgetClientDetectorCoolDown` |

```toml
[features]
world-gadget = ["dep:open-shen-world-gadget"]
world-dungeon = ["dep:open-shen-world-dungeon"]
world-play = ["dep:open-shen-world-play"]
world-home = ["dep:open-shen-world-home"]
player-quest = ["dep:open-shen-player-quest"]
feature-exploration = ["dep:open-shen-feature-exploration"]
feature-activity = ["dep:open-shen-feature-activity"]
feature-widget = ["dep:open-shen-feature-widget"]
```

Each gated module is `#[cfg(feature = "<name>")]`, and so is the call to its `install` in the one
installer `init_world` pushes. Entity-class functions that read gadget or monster state
(`GetGadgetIdByEntityId`, `GetMonsterIdByEntityId`, the gadget and monster HP functions) live in
`fns/gadget.rs` and `fns/monster.rs` with their provider; the rest of the class is always bound.
`PLUGIN` depends on world-group and player-core, plus each compiled-in provider's plugin under
the same `cfg`, so it registers after all of them. Binding a name that is already bound fails the
install naming it, since two modules claiming one function is a wiring bug. A `ScriptLib` name
whose provider is compiled out binds the unimplemented stub below (logged once, the entry's
fallback, 0 for status functions), exactly like a name nobody has bound, so a build without, say,
homes still runs every scene script. A leaf feature Lua reaches beyond these three gets its own
feature, named like its facade feature, when its first binding is written; until then its names
are stubs.

### Module layout

```
crates/open-shen-script/src/
  lib.rs           PLUGIN, init_world (creates ScriptLib, pushes the installer)
  frame.rs         CallFrame, CallStack, FrameSource, current_frame()
  cx.rs            ScriptCx, frame helpers (group entity, scene, owner)
  bind.rs          bind(), Ret, Fallback, conversions, the throttled error log
  exec.rs          gadget and ability executors; ExecuteGroupLua nesting
  catalogue.rs     CATALOGUE: every known name, class, provider, origin, milestone, fallback
  unimplemented.rs the __index fallback that stubs every unbound name
  error.rs         ScriptError
  fns/log.rs fns/client.rs fns/group.rs fns/region.rs fns/challenge.rs fns/scene.rs
  fns/player.rs fns/entity.rs        one file per class, always built
  fns/gadget.rs fns/monster.rs fns/dungeon.rs fns/play.rs fns/home.rs fns/quest.rs
  fns/exploration.rs fns/activity.rs fns/widget.rs   each behind its provider's feature
tests/catalogue.rs  catalogue against the pack's scripts (pack-gated)
```

### The catalogue

Sources, extracted for this plan:

- hk4e-sources `gameserver/src/script/script_lib.cpp`: `ScriptLib::registerLib` binds **454**
  Lua names (451 PascalCase plus `sendShowCommonTipsToClient`, `sendCloseCommonTipsToClient`,
  `updateBundleMarkShowStateByGroupId`).
- Grasscutter `scripts/ScriptLib.java`: 167 public methods, **155** of them Lua functions (the
  other 12 are binding plumbing such as `setCurrentGroup`); 5 are not in the official list:
  `CreateVariable`, `GetVariableValue`, `SetVariableValue`, `GetMonsterID`,
  `GetSeaLampActivityPhase`.
- AstaPS `scripts/ScriptLib.java`: **160** Lua functions, adding `GetDungeonId`.
- Calls in AstaPS-Resource `Scripts/` (Scene, Common, Gadget, Quest; comments stripped): **328**
  distinct functions, **247,180** calls: Scene 238,311, Common 8,234, Gadget 635, Quest 0. Five
  called names are post-3.4 and in no implementation: `CreateGroupVariable`, `EnterCurve`,
  `GetConfigIdByEntityId`, `GetTeamUidByEntityId`, `TrySetPlayerEyePoint`.
- The union is **465** names; 137 are never called by the 7.1-era scripts. AstaPS's 160 cover
  98.05 percent of calls and Grasscutter's 155 cover 97.85 percent; the top 100 below cover 98.81
  percent.

Each catalogue entry records its origin: `Official` (in `registerLib`), `Reference` (Grasscutter
or AstaPS only, the six names above), and for the five post-3.4 names `Recovered` or
`Unrecovered` (below).

`tests/catalogue.rs` reproduces these counts against a built pack and fails when a called name is
missing from `CATALOGUE`.

Classes, by what the function touches:

| Class | Names | Called | Calls | Share | Provider | Milestone |
|---|---|---|---|---|---|---|
| log | 3 | 3 | 90,035 | 36.4% | this crate | M2 |
| group | 49 | 39 | 55,845 | 22.6% | world-group (046) | M2 |
| gadget | 47 | 40 | 50,495 | 20.4% | world-gadget (048) | M2 |
| monster | 22 | 19 | 8,710 | 3.5% | world-gadget (049) | M2, tides M3 |
| player | 47 | 40 | 8,195 | 3.3% | world-scene, world-ability (player entity state) | M2, M6 |
| entity | 28 | 24 | 7,928 | 3.2% | world-gadget, world-combat, world-ability | M2, M3 |
| scene | 44 | 36 | 7,081 | 2.9% | world-scene (039 to 041) | M2, tags M5 |
| region | 3 | 3 | 6,273 | 2.5% | world-group (046) | M2 |
| quest | 6 | 3 | 4,279 | 1.7% | player-quest (058) | M5 |
| activity | 109 | 62 | 3,609 | 1.5% | feature crates (062, 069, 072) | M8+ |
| challenge | 16 | 14 | 2,939 | 1.2% | world-group challenge (047) | M2 |
| dungeon | 10 | 8 | 944 | 0.4% | world-dungeon (050) | M7 |
| play | 79 | 36 | 842 | 0.3% | world-play (051) | M5 seal and stage A, M8+ |
| home | 2 | 1 | 5 | 0.0% | world-home (052) | M8 |

Inside activity, the blossom functions (8 names, 2,293 calls: `RefreshBlossomDropRewardByGroupId`,
`SetBlossomScheduleStateByGroupId`, ...) and `RefreshHuntingClueGroup` (516) drive open-world
content, not events; their provider is 069_FEATURE_EXPLORATION (`blossom`, `hunting`).

Top 100 by calls (7.1-era scripts):

| # | Function and calls | Class | # | Function and calls | Class |
|---|---|---|---|---|---|
| 1 | `PrintContextLog` 88954 | log | 51 | `EndTimeAxis` 395 | group |
| 2 | `SetGadgetStateByConfigId` 18083 | gadget | 52 | `StopChallenge` 378 | challenge |
| 3 | `GetGroupVariableValue` 11882 | group | 53 | `GoToFlowSuite` 376 | group |
| 4 | `SetGroupGadgetStateByConfigId` 8645 | gadget | 54 | `GetRegionConfigId` 359 | region |
| 5 | `AddExtraGroupSuite` 8621 | group | 55 | `GetBlossomScheduleStateByGroupId` 352 | activity |
| 6 | `SetGroupVariableValue` 8173 | group | 56 | `SetEntityServerGlobalValueByConfigId` 350 | entity |
| 7 | `MarkPlayerAction` 6696 | player | 57 | `RefreshBlossomGroup` 331 | activity |
| 8 | `GetRegionEntityCount` 5898 | region | 58 | `AttachGalleryAbilityGroup` 289 | play |
| 9 | `CreateGadget` 4957 | gadget | 59 | `GetHostQuestState` 289 | quest |
| 10 | `RefreshGroup` 4880 | group | 60 | `GetSceneUidList` 287 | scene |
| 11 | `GetGadgetStateByConfigId` 4735 | gadget | 61 | `SetMonsterBattleByGroup` 268 | monster |
| 12 | `RemoveExtraGroupSuite` 4413 | group | 62 | `SetGadgetState` 266 | gadget |
| 13 | `KillEntityByConfigId` 4392 | entity | 63 | `CheckRemainGadgetCountByGroupId` 261 | gadget |
| 14 | `SetWorktopOptionsByGroupId` 4304 | gadget | 64 | `ScenePlaySound` 260 | scene |
| 15 | `AddQuestProgress` 3768 | quest | 65 | `SetGroupDead` 255 | group |
| 16 | `ChangeGroupVariableValue` 3640 | group | 66 | `TowerMirrorTeamSetUp` 234 | dungeon |
| 17 | `DelWorktopOptionByGroupId` 3551 | gadget | 67 | `GetQuestState` 222 | quest |
| 18 | `GetGroupMonsterCount` 3539 | monster | 68 | `SetFlowSuite` 206 | group |
| 19 | `ShowReminder` 3455 | scene | 69 | `AddBlossomScheduleProgressByGroupId` 196 | activity |
| 20 | `CreateMonster` 3009 | monster | 70 | `SetWeatherAreaState` 192 | scene |
| 21 | `SetGroupVariableValueByGroup` 2568 | group | 71 | `CreateFatherChallenge` 188 | challenge |
| 22 | `RemoveEntityByConfigId` 2159 | entity | 72 | `GetEntityType` 185 | entity |
| 23 | `GetGroupVariableValueByGroup` 1874 | group | 73 | `StartFatherChallenge` 185 | challenge |
| 24 | `ActiveChallenge` 1597 | challenge | 74 | `CheckSceneTag` 182 | scene |
| 25 | `GoToGroupSuite` 1560 | group | 75 | `AddExtraFlowSuite` 157 | group |
| 26 | `StartPlatform` 1476 | gadget | 76 | `StopGallery` 149 | play |
| 27 | `InitTimeAxis` 1313 | group | 77 | `AssignPlayerShowTemplateReminder` 147 | scene |
| 28 | `BeginCameraSceneLook` 1194 | scene | 78 | `ClearPoolMonsterTide` 143 | monster |
| 29 | `SetPlatformPointArray` 1124 | gadget | 79 | `GetGadgetConfigId` 142 | gadget |
| 30 | `CreateGroupTimerEvent` 1057 | group | 80 | `PlayCutScene` 142 | scene |
| 31 | `PrintLog` 1036 | log | 81 | `GetDeathZoneStatus` 132 | activity |
| 32 | `SetPlatformRouteId` 999 | gadget | 82 | `AutoPoolMonsterTide` 130 | monster |
| 33 | `ExecuteGroupLua` 966 | group | 83 | `GetSceneOwnerUid` 120 | scene |
| 34 | `ChangeGroupVariableValueByGroup` 951 | group | 84 | `GetServerTime` 119 | scene |
| 35 | `GetGroupMonsterCountByGroupId` 834 | monster | 85 | `UpdatePlayerGalleryScore` 114 | play |
| 36 | `StopPlatform` 762 | gadget | 86 | `ChangeGroupTempValue` 108 | group |
| 37 | `SetWorktopOptions` 736 | gadget | 87 | `TransPlayerToPos` 101 | player |
| 38 | `SetIsAllowUseSkill` 652 | player | 88 | `SetTeamServerGlobalValue` 97 | player |
| 39 | `AutoMonsterTide` 635 | monster | 89 | `CreateBlossomChestByGroupId` 95 | activity |
| 40 | `SetGroupTempValue` 631 | group | 90 | `SetGadgetEnableInteract` 92 | gadget |
| 41 | `RefreshBlossomDropRewardByGroupId` 625 | activity | 91 | `GetBlossomRefreshTypeByGroupId` 89 | activity |
| 42 | `SetBlossomScheduleStateByGroupId` 605 | activity | 92 | `SetGroupLogicStateValue` 84 | group |
| 43 | `CauseDungeonFail` 593 | dungeon | 93 | `GetPlayerVehicleType` 80 | player |
| 44 | `GetGroupTempValue` 529 | group | 94 | `ChangeGroupGadget` 79 | gadget |
| 45 | `ShowReminderRadius` 518 | scene | 95 | `GetPosByEntityId` 78 | entity |
| 46 | `RefreshHuntingClueGroup` 516 | activity | 96 | `GetEntityIdByConfigId` 75 | entity |
| 47 | `KillGroupEntity` 487 | entity | 97 | `MarkGroupLuaAction` 74 | player |
| 48 | `CancelGroupTimerEvent` 486 | group | 98 | `CreateMonsterFaceAvatar` 64 | monster |
| 49 | `KillExtraGroupSuite` 465 | group | 99 | `ActivateDungeonCheckPoint` 62 | dungeon |
| 50 | `AttachChildChallenge` 454 | challenge | 100 | `EnterWeatherArea` 62 | scene |

The rest, grouped by class (name and calls; then names with no calls):

- **log**: PrintGroupWarning 45.
- **group**: GetCurTriggerCount 62, CheckIsInGroup 40, GetContextGroupId 37, PauseTimeAxis 27,
  RemoveExtraFlowSuite 25, ContinueTimeAxis 17, UnfreezeGroupLimit 17, GetGroupLogicStateValue 9,
  EndAllTimeAxis 6, GetGroupSuite 4, SetGroupReplaceable 4, GadgetLuaNotifyGroup 3,
  ExecuteActiveGroupLua 2, CreateGroupVariable 1, KillExtraFlowSuite 1. Never called:
  CreateGroupTrigger, CreateVariable, GetGroupLogicStateValueByGroup, GetVariableValue,
  GoBackGroupSuite, IsGroupDead, IsGroupRegisteredInCurScene, RecoverDeadGroup,
  SetGroupLogicStateValueByGroup, SetVariableValue.
- **region**: IsInRegion 16.
- **gadget**: CreateGadgetByConfigIdByPos 51, GetContextGadgetConfigId 42, GetGadgetState 36,
  SetGadgetTalkByConfigId 36, DropSubfield 21, CreateGadgetByParamTable 18, DelWorktopOption 14,
  GetGadgetStateBeginTime 9, SetGearStopValue 8, GetPlatformArrayInfoByPointId 6,
  GetGadgetPlayUidValue 5, SetGadgetPlayUidValue 5, SetGearStartValue 5, ExecuteGadgetLua 4,
  GetGatherConfigIdList 4, GadgetPlayUidOp 3, GetGadgetArguments 3, GetGearStopValue 3,
  ResetGadgetState 3, GetGearStartValue 2, GetPlatformPointArray 2, CreateGadgetWithGlobalValue 1,
  CreateVehicle 1, GetContextGadgetEntityId 1. Never called: CreateFoundation, CreateFoundations,
  CreateGadgetWave, CreateGather, GetNpcConfigId, ResetGadgetStateByConfigId,
  SetPlatformRouteIndexToNext.
- **monster**: KillMonsterTide 41, GetGroupAliveMonsterList 14, EndMonsterTide 8,
  GetMonsterConfigId 8, CreateMonsterByConfigIdByPos 7, ContinueAutoMonster 2, PauseAutoMonsterTide
  2, PauseAutoPoolMonsterTide 2, ResumeAutoPoolMonsterTide 2, CreateMonsterWithGlobalValue 1,
  EndPoolMonsterTide 1. Never called: CreateMonsterByConfigIdByPosByBornType,
  GetMonsterAffixListByConfigId, GetMonsterID.
- **entity**: AddEntityGlobalFloatValueByConfigId 58, GetGadgetIdByEntityId 27,
  GetGadgetAbilityFloatValue 24, SetEntityServerGlobalValueByEntityId 15, SetMonsterHp 11,
  DelAllSubEntityByOriginOwnerConfigId 10, GetMonsterIdByEntityId 10, GetRotationByEntityId 9,
  SetGadgetHp 8, TryReallocateEntityAuthority 7, LockMonsterHp 5, ForceRefreshAuthorityByConfigId
  4, GetGadgetHpPercent 4, UnlockMonsterHp 4, GetMonsterHpPercent 3, GetConfigIdByEntityId 2,
  GetMonsterAbilityFloatValue 1. Never called: AddEntityGlobalFloatValueByEntityId,
  GetGadgetAbilityUIntValue, GetGroupIdByEntityId, GetMonsterHp.
- **scene**: sendCloseCommonTipsToClient 61, sendShowCommonTipsToClient 61, GetCurrentLevelTagVec
  58, ChangeToTargetLevelTag 35, GetLevelTagNameById 30, UnhideScenePoint 24, AddSceneTag 21,
  RevokePlayerShowTemplateReminder 19, DelSceneTag 18, ShowTemplateReminder 18,
  SetEnvironmentEffectState 14, ShowReminderByUid 11, SwitchSceneEnvAnimal 6,
  BeginCameraSceneLookWithTemplate 5, ModifyClimatePolygonParamTable 5, UnlockScenePoint 5,
  ChangeToTargetLevelTagWithParamTable 3, GetGameHour 2, GetSceneTimeSeconds 2, GetGameTimePassed
  1, GetServerTimeByWeek 1, PlayCutSceneWithParam 1, SetLimitOptimization 1, StopReminder 1. Never
  called: CloseClimateArea, GetCurrentGroupWeather, GetGmtOffset, GetServerTimeByDate,
  GetTimeOffsetSec, HideScenePoint, IsLevelTagChangeInCD, LockCurScenePoint.
- **player**: MoveAvatarByPointArray 59, CheckIsInMpMode 44, GetAvatarEntityIdByUid 40,
  SetPlayerGroupVisionType 40, IsPlayerAllAvatarDie 38, ShowClientTutorial 31,
  AddTeamEntityGlobalFloatValue 29, GetTeamServerGlobalValue 27, UnlockForce 26,
  AddTeamServerGlobalValue 22, ClearPlayerEyePoint 18, SetTeamEntityGlobalFloatValue 18,
  GetTeamAbilityFloatValue 11, RevertPlayerRegionVision 11, SetPlayerInteractOption 11,
  TrySetPlayerEyePoint 11, ForbidPlayerRegionVision 8, AssignPlayerUidOpNotify 6,
  GetUidByTeamEntityId 5, MovePlayerToPos 5, SendServerMessageByLuaKey 5, SetPlayerEyePoint 5,
  AddPlayerGroupVisionType 4, ShowClientGuide 4, DelPlayerGroupVisionType 3,
  MoveAvatarByPointArrayWithTemplate 3, SetPlayerEyePointStream 3, IsPlayerTransmittable 2,
  EnterCurve 1, GetTeamEntityIdByUid 1, GetTeamUidByEntityId 1, NotifyAllPlayerPerformOperation 1,
  SetPlayerEyePointLOD 1, ShowCommonPlayerTips 1. Never called: GetPlayerGroupVisionType,
  GetPlayerItemNum, GetSurroundUidList, GetTeamAbilityUIntValue, GetUidByAvatarEntityId, LockForce,
  UpdatePlayerValidPos.
- **challenge**: ModifyFatherChallengeProperty 62, StartChallenge 29, SetChallengeEventMark 16,
  IsChallengeStartedByChallengeId 12, IsChallengeStartedByChallengeIndex 9, GetChallengeTransaction
  5, PauseChallenge 2, AddChallengeDuration 1, SetChallengeDuration 1. Never called:
  AddChallengeProgress, EndFatherChallenge.
- **quest**: none called. Never called: FinishRandTask, GetQuestStateByUid,
  NotifyQuestWorktopSelection.
- **dungeon**: TowerCountTimeStatus 34, GetDungeonTransaction 11, CauseDungeonSuccess 8,
  EnterPersistentDungeon 1, GetOpeningDungeonListByRosterId 1. Never called: GetDungeonId,
  GetDungeonTeamPlayerNum.
- **play**: GetGalleryProgressScore 59, StartGallery 57, IsGalleryStart 26,
  SetHandballGalleryBallPosAndRot 24, GetCharAmusementGalleryTarget 16, CharAmusementUpdateScore
  14, StopGalleryByReason 13, GetGalleryTransaction 9, GetGalleryUidList 9, GetHideAndSeekPlayIndex
  8, SetPlayerStartGallery 7, AddGalleryProgressScore 5, StartSealBattle 5,
  EndSceneMultiStagePlayStage 4, AddGadgetPlayProgress 3, EndSceneMultiStagePlay 3,
  GetHideAndSeekPreyUidList 3, InitGalleryProgressScore 3, SetGalleryRevivePoint 3,
  StartSceneMultiStagePlayStage 3, GetHideAndSeekMap 2, GetHideAndSeekPlayGalleryId 2,
  InitGalleryProgressWithScore 2, AddScenePlayBattleProgress 1,
  CharAmusementMultistagePlaySwitchTeam 1, DelGalleryAbilityGroup 1,
  GetCharAmusementMultistagePlayGalleryIdVec 1, GetCoinCollectGalleryPlayerSkillInfo 1,
  GetGadgetPlayProgress 1, GetGadgetPlayStageBeginProgress 1, GetHideAndSeekHunter 1,
  GetHideAndSeekPlayerSkillList 1, InitSceneMultistagePlay 1. Never called: AddChessBuildingPoints,
  AddFleurFairMultistagePlayBuffEnergy, AddIrodoriChessBuildingPoints,
  AddIrodoriChessTowerServerGlobalValue, AddMechanicusBuildingPoints,
  AddSceneMultiStagePlayUidValue, AttachGalleryTeamAbilityGroup,
  CreateScenePlayGeneralRewardGadget, DelGalleryTeamAbilityGroup, DestroyIrodoriChessTower,
  FailScenePlayBattle, FinishFleurFairGalleryStageByUid, GetChessBuildingPoints,
  GetChessMonsterPoolIdVecByRound, GetFleurFairMultistagePlayBuffEnergy,
  GetFleurFairMultistagePlayGalleryIdVec, GetFleurFairMultistagePlayGalleryTempValue,
  GetGadgetPlayStage, GetIrodoriChessBuildingPoints, GetIrodoriChessSelectedCards,
  GetMechanicusBuildingPoints, GetMechanicusMonsterPoolVec, GetSceneMultiStagePlayUidValue,
  GetScenePlayBattleHostUid, GetScenePlayBattleProgress, GetScenePlayBattleStage,
  GetScenePlayBattleStageBeginProgress, GetScenePlayBattleType, GetScenePlayBattleUidValue,
  PrestartScenePlayBattle, ScenePlayBattleUidOp, SetChessMystery,
  SetFleurFairMultistagePlayBuffEnergy, SetGalleryProgressScore, SetMechanicusChallengeState,
  SetMechanicusMonsterPoolVec, SetSceneMultiStagePlayUidValue, SetSceneMultiStagePlayValue,
  SetSceneMultiStagePlayValues, SetScenePlayBattlePlayTeamEntityGadgetId,
  SetScenePlayBattleUidValue, StartGadgetPlay, StopGadgetPlay.
- **home**: StartHomeGallery 5. Never called: UpdateStakeHomePlayRecord.
- **activity**: UnlockFloatSignal 60, GetHuntingMonsterExtraSuiteIndexVec 56,
  AddExhibitionReplaceableData 51, FinishGroupLinkBundle 47, CreateChannellerSlabCampRewardGadget
  45, FailMistTrialDungeonChallenge 33, GetEffigyChallengeLimitTime 30, TryRecordActivityPushTips
  28, GetLanternRiteValue 25, IsChannellerSlabLoopDungeonConditionSelected 25,
  ExpeditionChallengeEnterRegion 22, IsWidgetEquipped 21, AddExhibitionAccumulableData 19,
  GetEffigyChallengeV2DungeonDifficulty 18, ChangeDeathZone 16, ActiveGadgetItemGiving 15,
  GetChainLevel 14, GetChannellerSlabLoopDungeonLimitTime 14, GetEffigyChallengeMonsterLevel 14,
  CreateEffigyChallengeMonster 11, FinishExpeditionChallenge 11, GetExhibitionAccumulableData 10,
  ActivateGroupLinkBundle 9, SetWidgetClientDetectorCoolDown 8, ClearExhibitionReplaceableData 6,
  IsEffigyChallengeConditionSelected 6, SetChainLevel 6, AddExhibitionReplaceableDataAfterSuccess
  5, GetCurFungusFighterTrainingParams 4, GetGivingItemList 4, GetTreasureSeelieDayByGroupId 4,
  GetActivityOpenAndCloseTimeByScheduleId 3, GetExhibitionReplaceableData 3,
  AddRegionalPlayVarValue 2, DeactivateGroupLinkBundle 2, InstableSprayGetSGVByBuffId 2,
  SkipTeyvatTime 2, TryFinishLuminanceStoneChallengeStage 2,
  AddExhibitionAccumulableDataAfterSuccess 1, DisableRoguelikeTrapBySgv 1,
  GetAranaraCollectableCountByTypeAndState 1, GetCurFungusFighterPlotConfigIdList 1,
  GetCurFungusFighterTrainingValidBackupFungusIdList 1, GetOfferingLevel 1,
  InstableSprayRandomBuffs 1, InvaildGravenPhotoBundleMark 1, IsFungusCaptured 1,
  RecieveAllAranaraCollectionByType 1, SetCurFungusFighterTrainingParams 1,
  SetMistTrialServerGlobalValue 1, TreasureSeelieCollectOrbsNotify 1, TriggerRoguelikeCurseByLua 1,
  VintageFinishGroupByPresentId 1. Never called: ActivateGroupLinkBundleByBundleId,
  AddExhibitionAccumulableDataById, AddExhibitionReplaceableDataById, AddRegionRecycleProgress,
  AddRegionSearchProgress, ClearExhibitionReplaceableDataById, ClearPermanentSeriesExhibitionData,
  CreateAsterMidGeneralRewardGadget, CreateMonstersFromMonsterPool,
  CreateTreasureMapSpotRewardGadget, CrystalLinkDungeonTeamSetUp,
  DeactivateGroupLinkBundleByBundleId, DigRetractAllWidget, DigSetSearchingTarget,
  DoRoguelikeCardGachaByLua, EnterCustomDungeonOfficialEdit, EnterRogueCell,
  EnterRogueDungeonNextLevel, FinishFindHilichurlLevel, FinishGroupLinkBundleByBundleId,
  FinishRogueDiaryDungeonSingleRoom, ForceSetIrodoriFoundationTowers,
  GetActivityDayIndexByScheduleId, GetBonusTreasureMapSolution, GetCurrentCustomDungeonForbidSkill,
  GetCurrentCustomDungeonParamVec, GetCustomDungeonCoinNum, GetCustomDungeonOpenRoomVec,
  GetFleurFairDungeonSectionId, GetHostCityLevel, GetLunaRiteSacrificeNum, GetRegionalPlayVarValue,
  GetRogueCellState, GetRogueDiaryDungeonStage, GetRogueDiaryRoundAndRoom, GetSeaLampActivityPhase,
  IsInWidgetCaptureMonsterMatchTags, IsRogueBossCellPrevCellFinish, SetDarkPressureLevel,
  SetLanternRiteValue, SetRegionalPlayVarValue, SetRogueCellState, StopFishing,
  WinterCampGetBattleGroupBundleId, WinterCampGetExploreGroupBundleId, WinterCampSnowDriftInteract,
  updateBundleMarkShowStateByGroupId.

### Call frames (`frame.rs`)

The Lua `context` table (019 `ContextFields`) is what scripts read; bindings never trust it.
They read `current_frame`: the top of this crate's `CallStack` when one of its own calls
(gadget, ability, nested `ExecuteGroupLua`) is running, else a frame built from 046's
`CurrentCall` for a trigger call (agent: a script cannot redirect a binding to another group by
editing `context.group_id`, which the official C++ context object also prevents).

```rust
#[derive(Clone, Debug)]
pub struct CallFrame {
    pub scene: Entity,
    pub group_id: GroupId,
    pub group: Option<Entity>,          // None for gadget controller calls outside a group
    pub source: FrameSource,
    pub uid: Option<Uid>,               // the player behind the event, when there is one
    pub owner_uid: Uid,                 // the world owner (scene owner)
    pub source_entity: Option<EntityId>,
    pub target_entity: Option<EntityId>,
    pub chunk: ChunkKey,
    pub function: String,
}
#[derive(Clone, Debug)]
pub enum FrameSource { Trigger, Gadget(Entity), Ability(Entity), Nested }

/// Frames this crate pushes; trigger calls live in 046's `CurrentCall`.
#[derive(Resource, Default)]
pub struct CallStack(Vec<CallFrame>);
impl CallStack {
    pub const MAX_DEPTH: usize = 8;     // agent: nested ExecuteGroupLua chains are 2 deep in 7.1
    pub fn top(&self) -> Option<&CallFrame>;
}
pub fn current_frame(world: &World) -> Option<CallFrame>;
```

### How a binding reaches the world

During a call `ScriptVm` is out of the world (inside 046's `resource_scope`, or this crate's for
its own executors), the world is lent to Lua through 019's scoped `host`, and the frame is
`CurrentCall` or the top of `CallStack`. A binding is a plain Rust function:

```rust
pub struct ScriptCx<'w> { pub world: &'w mut World, pub frame: CallFrame }

/// Registers `f` as ScriptLib.<name>; the first Lua argument is always `context`.
pub fn bind<A, R>(lua: &Lua, lib: &Table, name: &'static str, class: FnClass,
    f: fn(&mut ScriptCx, A) -> Result<R, ScriptError>) -> mlua::Result<()>
where A: FromLuaMulti + 'static, R: Ret + IntoLuaMulti + 'static;

/// A return type with the value scripts get when the call fails.
pub trait Ret { fn failure() -> Self; }   // i64 -> -1, bool -> false, Vec<_> -> empty, ...
```

`Ret` is implemented for half a dozen return types, so it is a real trait with many
implementations (agent). The generated Lua function:

1. Receives `(context: Table, args: A)`; a wrong Lua type fails conversion and becomes a Lua
   error, a script bug that surfaces through 019's `LuaError::Call` with a traceback.
2. Calls `host::<World, _>(&context, |world| ...)`; a context kept past its call fails here.
3. Takes `current_frame`; no frame is an internal error, logged at `error!`, returning failure.
4. Opens a `trace_span!("scriptlib", name, group = frame.group_id)` and calls `f`.
5. `Ok(r)` returns `r`. `Err(e)` logs through the throttle below and returns `R::failure()`.

Re-entrancy rule: a binding never calls Lua while holding the world. Anything it causes that
would run Lua (a gadget state change matching a trigger, a monster death, a challenge finishing)
is a group event that 046's `raise` queues (`GroupDispatch` on the `SignalQueue`); it runs after
the current call returns, in the same settle, in push order. Operations that need the VM while
it is out (loading a dynamic group's script) are 046's to defer (`lua_running`). The one
synchronous nesting is `ExecuteGroupLua` (below).

### Return values and errors (`bind.rs`, `error.rs`)

Conventions, matching the official functions' observed returns (agent where unobserved):

- Status functions (setters, spawners, killers) return `0` on success and `-1` on failure.
- Value getters return the value, `-1` when the subject is missing (official
  `GetGroupVariableValueByGroup` returns -1 when the group or variable is absent).
- Boolean checks return `false` on failure; list getters an empty table; position getters
  `{x=0, y=0, z=0}`.
- A failure never raises a Lua error, so one missing entity does not stop the rest of a trigger.
- Entity ids handed to Lua (`GetEntityIdByConfigId`, `GetAvatarEntityIdByUid`, ...) and read back
  from it are 003's version-neutral `EntityId` value (019); no binding sees a wire layout.

```rust
#[derive(Debug, thiserror::Error)]
pub enum ScriptError {
    #[error("no active group {0} in this scene")]
    NoGroup(GroupId),
    #[error("no entity with config id {config_id} in group {group_id}")]
    NoEntity { group_id: GroupId, config_id: ConfigId },
    #[error("no player {0} in this world")]
    NoPlayer(Uid),
    #[error("refused by {provider}: {code:?}")]
    Refused { provider: &'static str, code: Retcode },
    #[error("bad argument {name}: {message}")]
    BadArgument { name: &'static str, message: String },
    #[error("{0} is not built into this server")]
    Unavailable(&'static str),
    #[error("call depth over {0}")]
    TooDeep(usize),
}
```

Logging: `warn!("ScriptLib.{name} in group {group}: {error}")` gated per function name by the
power-of-two counter from `rust.md`, so a broken trigger firing every tick does not flood the log.
`NoEntity` and `NoGroup` log at `debug!` instead (agent: scripts probe for entities that are
legitimately gone, such as a gadget an earlier trigger killed).

### Unimplemented functions (`unimplemented.rs`)

```rust
pub struct CatalogueEntry {
    pub name: &'static str,
    pub class: FnClass,
    pub provider: &'static str,    // crate that binds it, named in the stub's log line
    pub origin: Origin,
    pub milestone: Milestone,
    pub fallback: Fallback,        // what the stub returns
}
pub enum Origin { Official, Reference, Recovered, Unrecovered }
pub enum Fallback { Zero, MinusOne, False, EmptyTable, Nil }
pub const CATALOGUE: &[CatalogueEntry];   // all 465 names, sorted by name
```

- The `ScriptLib` table gets an `__index` metamethod, so no stub is installed up front and
  install order between the `fns/` modules does not matter (the installer runs before 046 loads
  the first chunk into the VM). Reading an unbound catalogue name
  creates a stub, stores it in the table with `raw_set`, and logs `warn!` once per name per
  process (`ScriptLib.{name} is not bound ({provider}); returning {value}`); the stub returns
  the entry's fallback.
- Status functions default to `Zero`: scripts treat 0 as success and carry on, which keeps a
  quest moving when the effect is cosmetic. Getters default to `MinusOne` or `False` as above.
- A name not in the catalogue (a post-7.1 function) gets the same treatment with fallback 0, and
  its name is logged once.
- A binding whose provider's feature is off, or a binding not written yet, is a stub this way.

Post-3.4 names called by the 7.1-era scripts have no official source, so their behaviour is
recovered from their call sites and marked `Recovered`: `CreateGroupVariable` (declares a group
variable, 046), `GetConfigIdByEntityId` and `GetTeamUidByEntityId` read as their names say at
every call site and are bound. `EnterCurve` (one call) and `TrySetPlayerEyePoint` are
`Unrecovered`: they stay stubs, and `tests/catalogue.rs` lists them, until their call sites or the
7.2 client make their meaning unambiguous; their meaning is never guessed.

### Executors (`exec.rs`)

Trigger conditions and actions are not executed here: 046's `evaluate` runs them on `ScriptVm`
with `CurrentCall` set, and this crate's bindings read that call.

`GadgetLuaCall` and `AbilityLuaCall` (045 defines them, this crate executes them):

1. Build `ContextFields` from the call (the gadget's or entity's group, the world owner, the
   entity id as source) and push a `CallFrame` with `FrameSource::Gadget` or `Ability` onto
   `CallStack`.
2. `lua_running` true means a call is already running, which 046's queueing makes impossible:
   log `error!`, pop the frame, return.
3. `world.resource_scope::<ScriptVm, _>(|world, mut vm| vm.0.action(..))` on
   `ChunkKey::Gadget(path)` or the group chunk, calling the named function.
4. Pop the frame, then emit `GadgetLuaReturned` or `AbilityLuaReturned` with the value (failure
   is `-1`), since intents carry no reply.

The frame is popped on every return path. A panic inside `resource_scope` leaves `ScriptVm` out
of the world; 046 rebuilds it on the next call and reruns `VmInstallers`, which reinstalls
`ScriptLib` and reloads the live groups; nothing here beyond registering the installer.

### `ExecuteGroupLua`, the nested call

`ScriptLib.ExecuteGroupLua(context, group_id, func_name, {params})` (966 calls) and
`ExecuteActiveGroupLua` run another group's function now and return its result; the official
`internalExecuteGroupLua` calls the target synchronously with a fresh context and the caller's
context as `prev_context`. The target functions are written as `function f(context,
prev_context, param1, param2, param3)`.

1. Inside `host`: check depth (`TooDeep`), resolve the target group in the frame's scene (046),
   push a `CallFrame { group_id: target, source: Nested, .. }`, leave `host`.
2. Without the world borrowed: find `func_name` in 019's `ENVS_REGISTRY` under
   `Group(target)`; missing logs and returns -1.
3. Build the new `context` table: the caller's fields with `group_id = target`, and the caller's
   hidden host value copied, which stays valid because the outer `Lua::scope` is still open.
4. Call `f(new_context, context, params...)` through `Function::call`. The instruction budget is
   the outer call's (agent); a Lua error is caught, logged, and returns -1.
5. Inside `host` again: pop the frame. Return the target's integer result (non-integer is 0).

Bindings called by the nested function see the nested frame, so its `SetGroupVariableValue`
writes the target group, as officially.

### Per-class bindings and seam paths

Every binding calls a public function of the crate that owns the state; none reimplements logic.
Per class, how a binding reaches the state and why (001 section 5):

- **World classes** (group, region, gadget, monster, entity, scene, challenge, dungeon, play,
  home): direct calls into the world crate. Same side, synchronous answers.
- **Player, world-side parts** (team entity values, avatar entity ids, transfers): direct calls
  into world-scene and world-ability, because this state lives on world components of the player
  entity. Vision types and skill lock are stateful client state (below).
- **Eye points**: `SetPlayerEyePoint(context, small_region, big_region)` and
  `ClearPlayerEyePoint(context, region)` (the 7.1 call shapes) call 040's `set_eye_point(world,
  player, pos)` and `clear_eye_point(world, player)` for the player of the frame's `uid`, `pos`
  being the small region's position in the frame's group (046); 040 moves the load anchor and
  recomputes the view. A missing player is `NoPlayer`, a missing region `NoEntity`.
- **Quest reads** (`GetQuestState`, `GetHostQuestState`, `GetQuestStateByUid`): direct reads
  through player-quest's API. The script needs the answer inside the call; an intent has no
  reply, and a fact cache would duplicate quest state for three functions.
- **Quest writes** (`AddQuestProgress`, `NotifyQuestWorktopSelection`): direct calls into
  player-quest's API. This crate is the join point, and quest emits its own events, so routes
  stay the one path to watchers.
- **Player-side reads of other players** (`GetPlayerItemNum`, always built; widget checks in
  `fns/widget.rs` behind `feature-widget`): direct reads, `NoPlayer` when the player is not in this
  world, as in a home whose owner is away.
- **`MarkPlayerAction`, `MarkGroupLuaAction`**: log at `trace!` and return 0; the official use is
  telemetry only.
- **Activity**: catalogue stubs (limited-time activities are stub-only), except a function 062's
  framework (schedule, open state) needs, which `fns/activity.rs` binds behind `feature-activity`
  as a direct call into 062. Features are optional in a compose-your-own server; absent means a
  stub.
- **Stateless client notifies** (`ShowReminder*`, `BeginCameraSceneLook*`, `PlayCutScene*`,
  `ShowClientTutorial`, `ShowClientGuide`, `sendShowCommonTipsToClient`,
  `sendCloseCommonTipsToClient`): sent by this crate through `Outbox` (`fns/client.rs`) to the
  frame's scene players or the named uid; no world state changes.
- **Stateful client state** (group vision types, skill lock, scene point hiding, avatar
  point-array moves): stubs until their owners add an API; requested of 039 (scene point hiding,
  M5), 040 (group vision types, M6), 041 (point-array moves, M5) and 044 (skill lock,
  `SetIsAllowUseSkill`, M3).

Which bindings a server has is which script features 022 turns on, all of them in the stock
build.

Argument shapes, from the 7.1 call sites (examples; each binding's own shape is checked against
its call sites when it is written):

```rust
// fns/gadget.rs
fn set_gadget_state_by_config_id(cx: &mut ScriptCx, (config_id, state): (ConfigId, i64))
    -> Result<i64, ScriptError>;                                     // 18,083 calls
fn set_group_gadget_state_by_config_id(cx: &mut ScriptCx,
    (group, config_id, state): (GroupId, ConfigId, i64)) -> Result<i64, ScriptError>;
fn create_gadget(cx: &mut ScriptCx, args: ConfigArgs) -> Result<i64, ScriptError>;  // {config_id}
fn set_worktop_options_by_group_id(cx: &mut ScriptCx,
    (group, config_id, options): (GroupId, ConfigId, Vec<u32>)) -> Result<i64, ScriptError>;
fn start_platform(cx: &mut ScriptCx, config_id: ConfigId) -> Result<i64, ScriptError>;
// fns/group.rs
fn get_group_variable_value(cx: &mut ScriptCx, name: String) -> Result<i64, ScriptError>;
fn set_group_variable_value(cx: &mut ScriptCx, (name, value): (String, i64))
    -> Result<i64, ScriptError>;
fn add_extra_group_suite(cx: &mut ScriptCx, (group, suite): (GroupId, u32))
    -> Result<i64, ScriptError>;
fn refresh_group(cx: &mut ScriptCx, args: RefreshArgs) -> Result<i64, ScriptError>;
    // {group_id, suite} or {group_id, refresh_level_revise}; 0 or -1, as official
fn create_group_timer_event(cx: &mut ScriptCx, (group, name, delay_s): (GroupId, String, f64))
    -> Result<i64, ScriptError>;
// fns/region.rs
fn get_region_entity_count(cx: &mut ScriptCx, args: RegionCountArgs) -> Result<i64, ScriptError>;
    // {region_eid, entity_type}
// fns/entity.rs
fn kill_entity_by_config_id(cx: &mut ScriptCx, args: EntityArgs) -> Result<i64, ScriptError>;
fn remove_entity_by_config_id(cx: &mut ScriptCx,
    (group, entity_type, config_id): (GroupId, i64, ConfigId)) -> Result<i64, ScriptError>;
// fns/monster.rs
fn create_monster(cx: &mut ScriptCx, args: MonsterArgs) -> Result<i64, ScriptError>;
    // {config_id, delay_time}
// fns/challenge.rs
fn active_challenge(cx: &mut ScriptCx, (source, challenge_id, a, b, c, d):
    (u32, u32, i64, i64, i64, i64)) -> Result<i64, ScriptError>;
// fns/quest.rs
fn add_quest_progress(cx: &mut ScriptCx, key: String) -> Result<i64, ScriptError>;
// fns/dungeon.rs
fn cause_dungeon_fail(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError>;
// fns/log.rs
fn print_context_log(cx: &mut ScriptCx, message: String) -> Result<i64, ScriptError>;
```

`RefreshGroup` calls 046's `refresh`, which inside a Lua call picks the suite and returns it at
once while 046 defers the refresh itself behind `GROUP_WILL_REFRESH` (`FinishRefresh`): the
members change after the calling trigger returns, and the will-refresh triggers run against the
old members first. The binding needs the picked suite only to log it; Lua gets 0, or -1 when 046
refuses, as the official `ScriptLib::RefreshGroup` returns.

`PrintContextLog` (36 percent of all calls) logs at `debug!` with the frame's group and function
(agent: scripts log on every trigger; `info!` would drown the server log).

`AddQuestProgress` follows the official `ScriptLib::AddQuestProgress`: it notifies only the
scene's owning player (`Scene::getOwnPlayer`, the frame's `owner_uid`) with a `LuaNotify` quest
event for `key`, through 058's `lua_notify`. An empty `key`, or an owner not in this world,
returns -1 with a log line. Other players in the scene get nothing.

### Staging

Stages follow the roadmap and the counts. Each item: stage, milestone, what it adds, and the
cumulative share of 7.1 calls it covers.

1. M2 scene content, 94.9%: log; group variables, suites, refresh, timers, time axes, flow
   suites, `ExecuteGroupLua`; region counts; gadget states, create, worktops, platforms; monster
   create and counts; entity kill and remove; reminders and camera looks (`fns/client.rs`),
   scene uid list, server time; `MarkPlayerAction`; challenges. `SetIsAllowUseSkill` stays a stub
   until 044 adds skill lock.
2. M3 combat, 95.6%: server global values, HP, ability values, team values, monster tides,
   authority.
3. M5 quests, 98.1%: the quest class, scene and level tags, cutscenes, weather areas, scene
   points, transfers, seal battles, gallery stage A; `ActiveGadgetItemGiving`, though its class
   is activity, through 060's `giving::activate_gadget` with the player of the frame's `uid`.
4. M6 co-op, 98.1%: `CheckIsInMpMode`, per-uid functions; eye points through 040's API, vision
   types once 040 has them.
5. M7 dungeons, 98.5%: the dungeon class, tower functions, gallery stage B.
6. M8+: play, home, and blossom and hunting through 069. Activity-class functions stay
   catalogue stubs.

Stubs make every stage safe to ship: an unbound function logs once and returns its fallback.

## Persistence

None. Group variables and timers belong to 046; nothing in a call frame outlives the call.

## Events and intents

- Executes intents: `GadgetLuaCall`, `AbilityLuaCall` (045). Trigger bodies run in 046.
- Publishes: `GadgetLuaReturned`, `AbilityLuaReturned` (045's events, results for the pushers).
- Through bindings it causes owners' events (quest progress, gadget state changes, dungeon
  settles); it defines no domain events of its own (032 mechanism 7).

## Packets

Sent here (`fns/client.rs`, stateless): `DungeonShowReminderNotify`, `BeginCameraSceneLookNotify`,
`CutSceneBeginNotify`, `ShowClientTutorialNotify`, `ShowClientGuideNotify`, `ShowCommonTipsNotify`,
`CloseCommonTipsNotify`. Other bindings call functions that send their owners' packets. Packet
order follows Lua call order within a trigger, since every send is an outbox push in call order.

## Data

The `Scripts/` tree of the pack: for 7.2 the 7.1-era decompiled set from AstaPS-Resource (human
ruling), where 189 of 395 common modules are stubs (019). Functions only those stub modules call
cannot be tested in-game until 018 fills them.

## Tests

Unit tests (a test world with stub providers and a real `Vm` from 019):

- `bind.rs`: `a_binding_reads_the_frame_not_the_context_table`,
  `a_failing_status_binding_returns_minus_one`, `a_failing_getter_returns_minus_one`,
  `a_failing_list_getter_returns_an_empty_table`, `a_wrong_argument_type_raises_a_lua_error`,
  `a_context_kept_past_its_call_fails_in_a_binding`,
  `binding_errors_are_logged_on_powers_of_two`.
- `unimplemented.rs`: `an_unbound_catalogue_function_returns_its_fallback`,
  `an_unknown_scriptlib_name_returns_zero`, `a_stub_logs_once_per_name`.
- `lib.rs`: `binding_a_name_twice_fails_the_install_naming_it`,
  `a_name_whose_feature_is_off_is_a_stub` (built without `world-home`: `StartHomeGallery` returns
  0 and logs once).
- `frame.rs`: `a_binding_inside_a_trigger_reads_current_call`,
  `a_pushed_frame_wins_over_current_call`.
- `exec.rs` (driving 046's `evaluate` with `ScriptLib` installed):
  `a_binding_called_from_a_trigger_acts_on_the_trigger_group`,
  `events_raised_inside_an_action_run_after_it_returns`; gadget and ability calls:
  `the_vm_is_returned_after_a_failing_gadget_call`, `the_frame_is_popped_after_every_call`,
  `a_gadget_call_emits_its_return_value`.
- `exec.rs` (nesting): `execute_group_lua_runs_the_target_and_returns_its_result`,
  `execute_group_lua_passes_the_caller_context_as_prev_context`,
  `bindings_inside_a_nested_call_see_the_target_group`,
  `nesting_past_the_depth_limit_returns_minus_one`,
  `execute_group_lua_on_an_unloaded_group_returns_minus_one`.
- `catalogue.rs`: `the_catalogue_is_sorted_and_has_no_duplicates`,
  `every_binding_name_is_in_the_catalogue`.
- `tests/catalogue.rs` (pack-gated): `every_function_the_pack_calls_is_in_the_catalogue`, which
  also prints the called names that are `Unrecovered` or not in the catalogue.
- `fns/quest.rs`: `add_quest_progress_notifies_only_the_scene_owner`,
  `add_quest_progress_with_an_empty_key_returns_minus_one`.
- Per binding: one test where the binding has logic of its own (argument tables with optional
  fields); pure delegations get none (testing.md).

In-game checks, on the file entries in `crates/open-shen-script/INDEX.md` (they exercise 046 and
048 too):

- `fns/gadget.rs`:
  - [ ] **In-game:** solve an elemental torch puzzle in the open world; each lit torch stays lit
    and the chest appears when all are lit.
  - [ ] **In-game:** step on a pressure-plate or worktop puzzle that offers an option on
    interaction; the option shows, choosing it starts the mechanism, and the option disappears
    afterwards.
  - [ ] **In-game:** ride a moving platform that a group script starts; it follows its route and
    stops at the end.
- `fns/challenge.rs`:
  - [ ] **In-game:** start a timed open-world challenge (kill the enemies within the time); the
    challenge UI counts kills and time, success spawns the reward chest.
- `fns/quest.rs`:
  - [ ] **In-game:** a quest step completed by a group script's quest progress (a puzzle inside a
    quest); the quest advances as soon as the puzzle is solved.
  - [ ] **In-game:** in co-op, the guest solves a puzzle in the host's world that reports quest
    progress; only the host's quest advances.
- `fns/player.rs`:
  - [ ] **In-game:** trigger a group script that sets a player eye point (a camera-led puzzle);
    the view moves to the point and nearby entities load there, and clearing it returns the view
    to the avatar.
- `unimplemented.rs`:
  - [ ] **In-game:** with server logging at `warn`, play through an area for ten minutes; each
    unimplemented ScriptLib function appears at most once in the log.

## References

- hk4e-sources: `gameserver/src/script/script_lib.cpp` (`registerLib`, every function,
  `internalExecuteGroupLua`, `executeFuncWithErrorNotify`, `AddQuestProgress`: the scene owner
  only), `gameserver/src/script/script_lib.h`
  (`ScriptContext` fields), `gameserver/src/group/group.cpp` (trigger handling and the event
  queue the bindings rely on), `hk4e_data/src/script.cpp` (`LuaScript::hasFunction`).
- Grasscutter: `src/main/java/emu/grasscutter/scripts/ScriptLib.java` (155 functions and the
  thread-local current group the frame stack replaces),
  `scripts/SceneScriptManager.java` (`callEvent`, `realCallTrigger`).
- AstaPS: `src/main/java/emu/grasscutter/scripts/ScriptLib.java` (160 functions,
  `withEntityContext`).
- AstaPS-Resource: `Scripts/Scene/`, `Scripts/Common/`, `Scripts/Gadget/` (the counted calls),
  `Scripts/Common/V3_0/DeathFieldStandard.lua` (a module calling `ExecuteGroupLua` targets).

## Tasks

- [ ] Core crate skeleton, `PLUGIN` depending on the world crates up to world-group and
  player-core; add to `crates/INDEX.md`.
- [ ] `catalogue.rs` generated once from the counts above (all 465 names) with its tests.
- [ ] `frame.rs`, `cx.rs`, `bind.rs` with the conversion and return tests.
- [ ] `unimplemented.rs` with stub tests; `init_world` creates `ScriptLib`, pushes the installer
  into 046's `VmInstallers` and runs it once; the double-binding and feature-off tests.
- [ ] `Cargo.toml` script features with optional provider dependencies, named like 022's facade
  features; `#[cfg]` on each gated `fns/` module and its `install` call.
- [ ] `frame.rs` against 046's `CurrentCall`; trigger-call tests through 046's `evaluate`.
- [ ] Nested `ExecuteGroupLua` on 019's `ENVS_REGISTRY`.
- [ ] Stage 1 bindings, one class file per sitting: log, group, region, scene, challenge, entity;
  `fns/gadget.rs` and `fns/monster.rs` behind `world-gadget`; record the in-game items.
- [ ] Stages 2 to 5 with their milestones, each class behind the feature the table above names
  (`player-quest` at M5, `world-dungeon` at M7); eye points on 040's API at M6; `GadgetLuaCall`
  and `AbilityLuaCall` executors with 048 and 044.
- [ ] Stage 6: `world-play`, `world-home`, `feature-exploration`, `feature-widget` and the
  framework functions behind `feature-activity`; other activity functions stay stubs.
- [ ] Bind the recovered post-3.4 names (`CreateGroupVariable`, `GetConfigIdByEntityId`,
  `GetTeamUidByEntityId`) with `Origin::Recovered`.
- [ ] Ask 039, 040, 041 and 044 for the stateful client APIs listed under "Per-class bindings";
  copy 040's eye-prop guard with the eye point bindings.
- [ ] Pack-gated catalogue test; `crates/open-shen-script/INDEX.md`; full gate, once with every
  script feature and once with none.

## Open questions

None.
