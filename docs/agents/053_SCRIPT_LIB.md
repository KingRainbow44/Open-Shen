# Human - Script Lib

"mlua, official split"

"One task per world"

"World / player / features"

"Use 7.1-era Lua for 7.2"

"World first"

---

# Agent - Script Lib

## Scope

Builds the core `crates/open-shen-script`: the `ScriptLib` table that scene, group and gadget Lua
calls, and the executors for gadget and ability Lua calls; and one binding crate
`crates/open-shen-script-<provider>` per provider crate beyond the core's dependencies (001). 046
runs trigger conditions and actions on its `ScriptVm`; each script crate's `init_world` only
pushes its installer into 046's `VmInstallers`, which 046's `ensure_vm` runs, and the core
runs only gadget controller calls and executes only `AbilityLuaCall`. The script crates are the logic crates
allowed to see both sides (001, mechanism 7). Bindings are split per provider crate, so a server
can leave out a world, player or feature crate and keep scene scripts (022's finer features).

- The function catalogue: every name the official server, Grasscutter and AstaPS expose, with
  call counts from the 7.1-era scripts, a class, a provider crate and a milestone.
- The binding layer over 019's `Vm`: the call frame (046's `CurrentCall` for trigger calls, this
  crate's frames for its own), how a binding reaches `&mut World`, the no-re-entrancy rule and its
  one exception (`ExecuteGroupLua`).
- Gadget controller calls (`gadget.rs`, official `executeGadgetLua`) and the executor for
  ability Lua calls (`AbilityLuaCall`, defined by 045).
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

- 022_SERVER_FACADE: turns the core `open-shen-script` on with `world-group`, and each binding
  crate `open-shen-script-<provider>` on with the facade feature `script-<provider>`, which needs
  both `world-group` and the provider; its test
  `every_script_binding_crate_has_a_feature_needing_world_group_and_its_provider` checks one such
  feature per binding crate. `stock_plugins` registers each binding plugin after the core's and its
  provider's.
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
- 040_WORLD_SCENE_AOI: `set_eye_point(world: &mut World, player: Entity, spec: EyePointSpec) ->
  Result<Entity, SceneError>`, `clear_eye_point(world: &mut World, player: Entity, region: Entity)
  -> bool`, `EyePointSpec { region: EyeRegion, big_region: ConfigId, stream: EyeStream,
  fix_lod_level: i32 }`, `EyeRegion`, `EyeStream`; `set_group_vision_types`, `add_group_vision_types`,
  `del_group_vision_types` and `GroupVisionTypes::final_set()`. 046's `hold_eye_point` wraps
  `set_eye_point` with the big region's copy, and the binding calls that.
- 041_WORLD_SCENE_ENTER: `move_avatar_by_point_array(&mut World, Entity, PointArrayMove) ->
  Result<(), Retcode>` and `PointArrayMove`.
- 044_WORLD_ABILITY_RUNTIME: `set_allow_use_skill(&mut World, Entity, bool) -> bool`.
- 057_PLAYER_TEAM_PROGRESS: `set_point_hidden(world, player, scene, point, PointVisibility)` and
  `lock_point(world, player, scene, point) -> bool` (player-core's `scene_progress`).
- 045_WORLD_ABILITY_ACTIONS (`exec/lua.rs`): intent `AbilityLuaCall { call_type, scene, src:
  Option<LuaCallSrc { entity_id, config, gadget_id, owner_uid }>, source_id, target_id, ability,
  function, params, param_num, call_param_list, uid }`, resolved when the action runs, since a later
  `KillSelf` may despawn `src` before the intent settles (no result event); the `Executors`
  registry, where `script-world-gadget` registers `ExecuteGadgetLua`.
- 048_WORLD_GADGET: `GearTicked`, the context-gadget providers, 017's `GadgetController` rows.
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

### Crates

The core `open-shen-script` depends on `open-shen-lua`, `open-shen-ecs`, `open-shen-world-scene`,
`open-shen-world-combat`, `open-shen-world-group` and `open-shen-player-core`, which every build
with group scripts has (001). It has no Cargo features. It holds the binding layer, the catalogue
and stubs, the executors, `ExecuteGroupLua`, and the classes those crates provide: log, the
stateless client notifies, group, region, challenge (046, 047), scene, player (the world-side
player functions and `GetPlayerItemNum`) and entity. The skill lock and the server global value
calls are world-ability's and live in `open-shen-script-world-ability`, below (human: abilities
are not necessarily scripts), though `world-group` always brings world-ability. A dependency is
added with the first binding that calls it: stage 1 needs `open-shen-lua`,
`open-shen-ecs`, `open-shen-proto`, `open-shen-types`, `open-shen-world-scene` and
`open-shen-world-group`, and its `PLUGIN` adds world-group's.

Every other provider crate Lua reaches has its own binding crate, which depends on the core, that
provider, `open-shen-world-group` (safe, as 022's `script-<provider>` needs `world-group`),
`open-shen-world-scene` (always on with `game`) and the infrastructure crates (`open-shen-ecs`,
`open-shen-lua`, `open-shen-types`, plus `bevy_ecs` for its derive macros and `tracing`) only.
`open-shen-script-world-dungeon` also depends on `open-shen-player-core`, for
`dungeon_records::check_enter` (`EnterPersistentDungeon`) and `roster_dungeons`
(`GetOpeningDungeonListByRosterId`): an orchestrator pick pending human review.

| Binding crate | Provider | Modules |
|---|---|---|
| `open-shen-script-world-ability` | `open-shen-world-ability` (044) | `skill.rs`, `values.rs`, `update.rs` |
| `open-shen-script-world-gadget` | `open-shen-world-gadget` (048, 049) | `gadget.rs`, `monster.rs`, `platform.rs` |
| `open-shen-script-world-ability` | `open-shen-world-ability` (044) | `skill.rs`, `values.rs` |
| `open-shen-script-world-gadget` | `open-shen-world-gadget` (048, 049) | `gadget.rs`, `hp.rs`, `monster.rs`, `platform.rs` |
| `open-shen-script-world-dungeon` | `open-shen-world-dungeon` (050) | `dungeon.rs`, tower functions included |
| `open-shen-script-world-play` | `open-shen-world-play` (051) | `gallery.rs`, `seal.rs` |
| `open-shen-script-world-home` | `open-shen-world-home` (052) | `home.rs`: `StartHomeGallery`, `UpdateStakeHomePlayRecord` |
| `open-shen-script-player-quest` | `open-shen-player-quest` (058, 060) | `quest.rs`; `giving.rs`: `ActiveGadgetItemGiving`, `GetGivingItemList` |
| `open-shen-script-feature-exploration` | `open-shen-feature-exploration` (069) | `blossom.rs` (chest to come); `owner.rs`: city, offering, aranara; hunting clue calls to come |
| `open-shen-script-feature-activity` | `open-shen-feature-activity` (062) | `activity.rs`: the schedule reads, push tips and the treasure seelie day; `exhibition.rs`: the exhibition reads and writes |
| `open-shen-script-feature-widget` | `open-shen-feature-widget` (072) | `widget.rs`: `IsWidgetEquipped`, `SetWidgetClientDetectorCoolDown` |
| `open-shen-script-feature-activity` | `open-shen-feature-activity` (062) | `activity.rs`: the framework's schedule and open state functions |
| `open-shen-script-feature-widget` | `open-shen-feature-widget` (072) | `widget.rs`: `IsWidgetEquipped`, `SetWidgetClientDetectorCoolDown`, `IsInWidgetCaptureMonsterMatchTags` |
| `open-shen-script-feature-ugc` | `open-shen-feature-ugc` (073) | `custom_dungeon.rs`: the five custom dungeon reads |

022 compiles each in with the facade feature `script-<provider>`, which needs both `world-group`
and the provider, so a binding crate is present exactly when both are. A binding crate's `PLUGIN`
adds `open_shen_script::PLUGIN` and its provider's `PLUGIN` (020's `Registrar::add`), so it
registers after both, and its `init_world` pushes its own installer onto `VmInstallers` after the
core's, which created `ScriptLib`. The installer binds the crate's names through the core's
public binding API:

```rust
// open-shen-script, the API every binding crate builds on
pub use bind::{bind, Ret};
pub use cx::ScriptCx;
pub use error::ScriptError;
pub use frame::{current_frame, CallFrame, CallStack, FrameSource};
pub mod catalogue;   // CATALOGUE, entry, FnClass, Origin, Milestone, Fallback
/// The `ScriptLib` global the core's installer created.
pub fn script_lib(lua: &Lua) -> mlua::Result<Table>;
```

Entity-class functions that read gadget or monster state (`GetGadgetIdByEntityId`,
`GetMonsterIdByEntityId`, the gadget and monster HP functions) live in
`open-shen-script-world-gadget` with their provider; the rest of the class is in the core.
Binding a name that is already bound, or a name `CATALOGUE` lacks, fails the install naming it,
since two crates claiming one function, or a binding the catalogue does not know, is a wiring bug;
the catalogue already holds each name's class, so `bind` takes none. A `ScriptLib` name whose
binding crate is compiled out binds the unimplemented stub below (logged once, the entry's
fallback, 0 for status functions), exactly like a name nobody has bound, so a build without, say,
homes still runs every scene script. A provider Lua reaches beyond these gets its own binding
crate and facade feature (001, 022) when its first binding is written; until then its names are
stubs.

### Module layout

```
crates/open-shen-script/src/
  lib.rs           PLUGIN, init_world (pushes the installer that creates ScriptLib), script_lib
  frame.rs         CallFrame, CallStack, FrameSource, current_frame()
  cx.rs            ScriptCx, frame helpers (group entity, scene, owner)
  bind.rs          bind(), Ret, Fallback, conversions, the throttled error log
  exec.rs          gadget and ability executors; ExecuteGroupLua nesting
  catalogue.rs     CATALOGUE: every known name, class, provider, origin, milestone, fallback
  unimplemented.rs the __index fallback that stubs every unbound name
  error.rs         ScriptError
  fns/log.rs fns/client.rs fns/group.rs fns/region.rs fns/challenge.rs fns/scene.rs
  fns/player.rs fns/entity.rs        one file per class
crates/open-shen-script/tests/catalogue.rs  catalogue against the pack's scripts (pack-gated)

crates/open-shen-script-<provider>/src/
  lib.rs           PLUGIN, init_world (pushes the installer that binds this crate's names)
  <class>.rs       one file per class, as the table above names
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

`registerLib` also binds `ScriptLib::GetPotionDungeonAffixParams` under a Lua name the
decompile keeps in a data symbol; it is not catalogued (no 7.1-era script calls it) and stubs as
an unknown name.

Each catalogue entry records its origin: `Official` (in `registerLib`), `Reference` (Grasscutter
or AstaPS only, the six names above), and for the five post-3.4 names `Recovered` or
`Unrecovered` (below).

`tests/catalogue.rs` prints the function and call counts of a built pack and fails when a called
name is missing from `CATALOGUE`; against the 7.2.0 pack it measured 328 functions and 246,783
calls, 397 fewer calls than the count above.

Classes, by what the function touches:

| Class | Names | Called | Calls | Share | Provider | Milestone |
|---|---|---|---|---|---|---|
| log | 3 | 3 | 90,035 | 36.4% | this crate | M2 |
| group | 49 | 39 | 55,845 | 22.6% | world-group (046) | M2 |
| gadget | 47 | 40 | 50,495 | 20.4% | world-gadget (048) | M2 |
| monster | 22 | 19 | 8,710 | 3.5% | world-gadget (049) | M2, tides M3 |
| player | 47 | 40 | 8,195 | 3.3% | world-scene, world-ability (player entity state) | M2, M6 |
| entity | 28 | 24 | 7,928 | 3.2% | world-gadget, world-combat, world-ability | M2, M3 |
| scene | 44 | 36 | 7,081 | 2.9% | world-scene (039 to 041), player-core (057, scene points) | M2, tags M5 |
| region | 3 | 3 | 6,273 | 2.5% | world-group (046) | M2 |
| quest | 6 | 3 | 4,279 | 1.7% | player-quest (058) | M5 |
| activity | 109 | 62 | 3,609 | 1.5% | feature crates (062, 069, 072) | M8+ |
| challenge | 16 | 14 | 2,939 | 1.2% | world-group challenge (047) | M2 |
| dungeon | 10 | 8 | 944 | 0.4% | world-dungeon (050) | M7 |
| play | 79 | 36 | 842 | 0.3% | world-play (051) | M5 seal and stage A, M8+ |
| home | 2 | 1 | 5 | 0.0% | world-home (052) | M8 |

Inside activity, the blossom functions (7 names, 2,293 calls: `RefreshBlossomDropRewardByGroupId`,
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
    pub function: Arc<str>,
}
#[derive(Clone, Debug)]
pub enum FrameSource { Trigger, Nested, Gadget(Entity) }   // Ability(Entity) with 044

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
pub fn bind<A, R>(lua: &Lua, lib: &Table, name: &'static str,
    f: fn(&mut ScriptCx, A) -> Result<R, ScriptError>) -> mlua::Result<()>
where A: FromLuaMulti + 'static, R: Ret + IntoLuaMulti + 'static;

/// A return type with the value scripts get when the call fails.
pub trait Ret { fn failure() -> Self; }   // i64 -> -1, bool -> false, Vec<_> -> empty, ...
```

`Ret` is implemented for half a dozen return types, so it is a real trait with many
implementations (agent). The generated Lua function:

1. Receives `(context, args...)` untyped and converts `args` to `A` itself; a context that is not
   a table, or a wrong or missing argument, returns the binding's `R::failure()` (-1 for a status
   function) and logs through the throttle below, never a Lua error (human, 2026-11-19,
   re-confirmed), so the rest of the action runs.
2. Calls `host::<World, _>(&context, |world| ...)`; a context kept past its call fails here, with
   `R::failure()` too.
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
- Value getters return the value, `-1` when the subject is missing, unless the official function
  returns something else: official `GetGroupVariableValueByGroup` returns 0 for a missing group
  or variable (-1 only without a scene), so those bindings return `Ok(0)` themselves.
- Boolean checks return `false` on failure; list getters an empty table; position getters
  `{x=0, y=0, z=0}`.
- A failure never raises a Lua error, so one missing entity does not stop the rest of a trigger.
- A group id in a call official resolves with `Scene::findGroup` (by-group variables, extra
  suites, `GoToGroupSuite`, `RefreshGroup`, group timers, `KillEntityByConfigId`,
  `RemoveEntityByConfigId`, `KillGroupEntity`, `GetGroupSuite`, temp values, `ExecuteGroupLua`)
  goes through 046's `find_or_load_group` (`ScriptCx::load_group_or_own`), which loads a
  registered group first. `CheckIsInGroup` and `ExecuteActiveGroupLua` use `getActiveGroup` and
  never load. The gadget crate's by-group calls (the gadget and monster lookups by config id,
  `CheckRemainGadgetCountByGroupId`, `GetGroupMonsterCountByGroupId`, `GetGroupAliveMonsterList`,
  `SetMonsterBattleByGroup`) load the same way. A group loaded by the call gets its chunk in the
  call, so `ExecuteGroupLua` on it runs it, as official.
- Flow suite calls: `GoToFlowSuite`, `AddExtraFlowSuite`, `RemoveExtraFlowSuite` and
  `KillExtraFlowSuite` take group id 0 as the own group; `SetFlowSuite` finds the group by id
  alone (0 is -1), as official. All are 0, else -1 (not a flow group, no such disk suite, the
  current suite for `GoToFlowSuite`, a policy other than `DEFAULT` or `COMPLETE`).
- Logic state calls (`variable_type = 1`): `Get` is 0 without a group, -1 for a name that is not a
  declared logic state variable, else the value; `Set` is -1 for both, else 0 and raises
  `VARIABLE_CHANGE` like any variable write. The push of the value to entity abilities is M3.
- `GoBackGroupSuite`: official `Group::rollback`, back to the init suite (046's `go_back_suite`);
  -1 for a `rand_suite` group or `end_suite = 0`.
- `InitTimeAxis`: each point becomes `(int)(float)(1000 * t)` milliseconds, equal points are
  allowed (`std::is_sorted`) and stall the axis at the cue before them, as official.
- Group id 0 is the calling group for `SetGroupDead` and `IsGroupDead`, not for
  `RecoverDeadGroup`, which official passes on unchanged, so `RecoverDeadGroup(context, 0)` is -1.
- A Lua argument of the wrong type, or a missing one, returns the binding's `Ret::failure`, the
  same value as an error inside the binding, and the action goes on (human, 2026-11-19,
  re-confirmed: the binding's failure value, -1 for status functions, not the catalogue fallback
  0). So `InitTimeAxis(context, 'a', { 'x' }, false)` is -1. Only an unbound name returns the
  catalogue `Fallback`. `ExecuteGroupLua` and `ExecuteActiveGroupLua` do the same through
  `bind.rs`'s helpers. `PrintLog` takes any arguments.
- `KillGroupEntity` with a kill policy removes monsters and gadgets with 046's
  `RemoveMode::KillIfAlive`. Official 3.4 kills a member only while it is `LIFE_ALIVE`, which a
  gadget without HP never is, but in 7.3 those die too, so 048 kills them (12-26-2026). The list path
  removes listed monsters with `KillIfAlive` (official lambda 5 checks `LIFE_ALIVE`) and listed
  gadgets with `Kill`. Official
  lambda 6 kills a `LIFE_ALIVE` gadget through `Gadget::onDie` and gives a `LIFE_NONE` one only
  the `VISION_DIE` virtual call, which never reaches `onGroupGadgetDieEvent`. 048 answers `Kill`
  the same way: an HP-less gadget is despawned with `VISION_DIE`, raises no `ANY_GADGET_DIE` and
  leaves no dead or one-off record. `KillEntityByConfigId` uses `KillIfAlive`, and so does
  `KillExtraGroupSuite` through 046's `kill_extra_suite`; a gadget without HP dies to both, with its
  `ANY_GADGET_DIE` and its records, where 3.4's `subCurHpToZero` did nothing to it.
- `ShowReminder` and `ShowReminderRadius` read the reminder id as a Lua integer and wrap it to
  `u32`, as official's `unsigned int` cast does: generated scripts pass ids above `i32::MAX` as
  negative numbers.
- Entity ids handed to Lua (`GetEntityIdByConfigId`, `GetAvatarEntityIdByUid`, ...) and read back
  from it are 003's version-neutral `EntityId` value (019); no binding sees a wire layout.

```rust
#[derive(Debug, thiserror::Error)]
pub enum ScriptError {
    #[error("no active group {0} in this scene")]
    NoGroup(GroupId),
    #[error("no entity with config id {config_id} in group {group_id}")]
    NoEntity { group_id: GroupId, config_id: ConfigId },
    #[error("group {group_id} has no function {function}")]
    NoFunction { group_id: GroupId, function: String },   // ExecuteGroupLua
    #[error("nested call: {0}")]
    Nested(String),
    #[error(transparent)]
    Group(#[from] GroupError),
    // Added with their first binding:
    #[error("no player {0} in this world")]
    NoPlayer(Uid),
    #[error("refused by {provider}: {code:?}")]
    Refused { provider: &'static str, code: Retcode },
    #[error("bad argument {name}: {message}")]
    BadArgument { name: &'static str, message: String },
    #[error("wrong arguments: {0}")]
    WrongArguments(String),   // Lua's arguments did not convert to the binding's
    #[error("{0} is not built into this server")]
    Unavailable(&'static str),
    #[error("call depth over {0}")]
    TooDeep(usize),
}
```

Logging: `warn!("ScriptLib.{name} in group {group}: {error}")` gated per function name by the
power-of-two counter from `rust.md`, so a broken trigger firing every tick does not flood the log.
The counter is process-wide, so a call with no live context (no world to hold a counter) shares
it: `warn!("ScriptLib.{name} without a live context: {reason}")`.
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
pub enum Fallback { Zero, MinusOne, False, EmptyTable, EmptyString, ZeroVector, Nil }
pub const CATALOGUE: &[CatalogueEntry];   // all 465 names, sorted by name
```

- The `ScriptLib` table gets an `__index` metamethod, so no stub is installed up front and install
  order between the `fns/` modules and binding crates does not matter (046's `ensure_vm` runs
  every installer, in order, before the first chunk loads and again on every rebuild). Reading an unbound catalogue
  name creates a stub, stores it in the table with `raw_set`, and logs `warn!` once per name per
  process (`ScriptLib.{name} is not bound ({provider}); returning {value}`); the stub returns the
  entry's fallback.
- Status functions default to `Zero`: scripts treat 0 as success and carry on, which keeps a
  quest moving when the effect is cosmetic. Getters default to `MinusOne` or `False` as above.
  The fallback follows the official return type: `bool` is `False`, a vector or set
  `EmptyTable`, `std::string` `EmptyString`, `Vector3` `ZeroVector`, `void` `Nil`; any other
  return is `MinusOne` for a `Get`, `Check` or `Is` name and `Zero` for the rest. A table
  fallback is a fresh table on every call.
- A name not in the catalogue (a post-7.1 function) gets the same treatment with fallback 0, and
  its name is logged once.
- A binding whose binding crate is compiled out, or a binding not written yet, is a stub this way.

Post-3.4 names called by the 7.1-era scripts have no official source, so their behaviour is
recovered from their call sites and marked `Recovered`: `CreateGroupVariable` (declares a group
variable, 046), `GetConfigIdByEntityId` and `GetTeamUidByEntityId` read as their names say at
every call site and are bound (`GetTeamUidByEntityId` as `GetUidByTeamEntityId`, under "M6 uid
and entity getters"). `TrySetPlayerEyePoint` is `Recovered` from its Lua twin: the pack's
`Common/TD_Lib.lua` defines a helper of the same name and arguments that sets the small region's
eye point inside it and clears it outside the big one, with the vision types on `opt_type` 1
whatever the set or clear answered, and tests only spheres and cubes; the native call runs that
body, nil `opt_type` and list included (WLD-364). `EnterCurve` is
`Recovered` from the 7.3 client, which has a message for each way onto a curve: the kind picks an ocean
current, a roller coaster or a plain curve, and an unset one means the ocean current of its one call
(WLD-159).

### Executors (`exec.rs`)

Trigger conditions and actions are not executed here: 046's `evaluate` runs them on `ScriptVm`
with `CurrentCall` set, and this crate's bindings read that call.

Gadget controller calls (`gadget.rs`), official `Gadget::executeGadgetLua`,
`GearComp::onUpdateTimer` and `ScriptLib::ExecuteGadgetLua`. They are plain functions, not an
intent: these three official callers run the controller synchronously and read no Lua return
(`executeFuncWithErrorNotify<void, ..>`), so 045's `GadgetLuaCall` and `GadgetLuaReturned` are
not built (agent).

```rust
/// The gadget a controller call runs on, resolved by the crate that owns gadgets.
pub struct GadgetCall {
    pub gadget: Entity,
    pub scene: Entity,
    /// The context's group; `None` for the gear timer, which official leaves unset.
    pub group: Option<(Entity, GroupId)>,
    /// Official `GadgetExcelConfig::server_script`, run from `Gadget/<controller>.lua`.
    pub controller: Arc<str>,
}
/// Top level (packet, ability action, timer): false when the controller lacks `function`.
pub fn call_gadget(world: &mut World, call: &GadgetCall, function: &str, args: &[i64])
    -> Result<bool, ScriptError>;
/// Inside a running call (`ExecuteGadgetLua`), through the caller's host, as `ExecuteGroupLua`.
pub fn call_gadget_in_call(lua: &Lua, context: &Table,
    resolve: impl FnOnce(&mut World) -> Result<GadgetCall, ScriptError>,
    function: &str, args: &[i64]) -> Result<bool, ScriptError>;
```

1. Push a `CallFrame` with `FrameSource::Gadget(gadget)`: the gadget's scene, the call's group
   (id 0 without one), the world owner, no uid, no source or target entity, as official builds
   the `ScriptContext` (`setSceneAndOwnerUid`, the gadget, and the group except for the timer).
2. Top level: 046's `run_lua_call` holds `ScriptVm` and marks Lua running (so events raised by
   bindings queue and a group loaded by one gets its chunk), 019's `Vm::reload_chunk` on
   `ChunkKey::Gadget(controller)`, then `Vm::call_with_args`. A call while Lua runs is refused
   (`LuaRunning`); 046's queueing keeps every top-level caller outside one.
3. Nested: 019's `run_chunk_in_call` runs the chunk through `&Lua` into an environment kept
   nowhere, the function is found there and called with a fresh context (`context_table`) under
   the caller's host and instruction budget.
4. Pop the frame on every return path. A missing chunk is `NoController`; a missing function is
   `Ok(false)`; a Lua error is logged and counts as run, as official's void call returns 0.

Every controller call, top level or nested, runs the chunk again into a fresh environment, as
official `Gadget::getScript` runs `LuaScriptMgr::createFromLuaContent` per call. Chunk-level
values a controller changes therefore never leak into the next call or into another gadget on
the same controller (`AirflowAgent.lua` rewrites `default_time` in `OnTimer`; `Crucible.lua` and
`ElemForce_Base.lua` write their chunk-level `submit` table). The bytecode stays cached.

`AbilityLuaCall` waits for 044's ability Lua calls (M3). Its gadget half is designed here, as
official `Scene::handleAbilityLuaCall`, `handleAbilityLuaTriggerEvent` and
`getLuaCallScriptAndCtxVec`. Both actions take `src`: the action's target when `is_target`, else
its source, swapped for its owner under `OwnerGadget`. Under `lua_call_type` `Gadget` (the
default when `luaCallType` is absent) or `OwnerGadget`, a `src` that is no gadget (no
`LuaCallSrc::gadget_id`) logs and returns -1. Otherwise the controller is the one of `src`'s
captured `gadget_id`, and the context holds the scene and world owner, `src` as context gadget,
`src`'s group and the invoking player's uid (0 without one). 045 resolves `src`, its owner swap
included, when the action runs and hands it over as `AbilityLuaCall::src` (entity id, group and
config id, gadget id, ancestry owner uid), with the sender's uid and the source and target
entity ids; world-group and world-gadget fill the group and gadget id through 045's
`LuaCallHooks`. A `KillSelf` later in the same action list may despawn `src` before the intent
settles: in the 7.2 pack, 41 of the 96 `Gadget`-type `ServerLuaCall` sites have one, all sampled
ones on group scene objects, which leave at once through `remove_member` or
`despawn_entities`. `script-world-gadget`'s `gadget_call(world, Entity)` reads the live `Gadget`
and `InScene`, so it cannot serve those calls. The executor builds the context gadget from the
captured ids instead: its entity id, config id and group come from `LuaCallSrc`, and a
`ScriptLib` function that looks the context gadget up as a live entity finds none and returns
its not-found code. Official ran the call synchronously, before the `KillSelf`, so this differs
from official only on such lookups.

- `ServerLuaCall` runs `funcName(context, p1..p_param_num)` on `src`'s controller
  (`Gadget::getScript`); no controller or no such function logs and skips it. `param_num` is 0
  to 3 (more logs and returns -1), each `p` the float `ActorAbility::evaluate` gives for `param1`
  to `param3` (0 without an ability). The context also holds `source_entity_id` and
  `target_entity_id`, the action's source and target. The function returns an int; non-zero logs
  `execute fails`. `call_param_list` is never passed, it only names `SpecificGroup`'s groups.
  Built in `ability_lua.rs` through `gadget.rs`'s `run_controller`, which `call_gadget` now wraps:
  019's `CallArg::Float` carries the params, the frame the uid and the source and target ids,
  and the function's int return comes back. The context gadget is the live entity under the
  captured entity id, or none once despawned.
- `ServerLuaTriggerEvent` runs no controller function. `src` must have a controller (none: logs
  and drops the event); the configured event, with `source_name`, the action's source and target
  entity ids and `param1` to `param3` evaluated and truncated to ints (0 without an ability or
  `param_num`), is then raised on `src`'s group through 046's `raise`, and nowhere without one.

`FromGroup`, `OwnerFromGroup`, `SpecificGroup` and `CurScenePlay` run group chunks instead.
Built for the first three as official `getLuaCallScriptAndCtxVec`: `src`'s loaded group (from
`LuaCallSrc::config`), or each `call_param_list` group through `find_or_load_group`, each run as
`funcName(context, p1..p_param_num)` with a fresh context (scene, owner, group, the invoking
uid, the source and target ids) and its int return read; a group without the function logs and
is skipped. `AbilityGroupSourceGroup` runs the call's `source_group` the same way.

Only the types official reads `src` for need one: the gadget and from-group types,
`AbilityGroupSourceGroup` and `CurGalleryControlGroup` (official logs "[GALLERY] src_ptr is null"
and runs nothing). `SpecificGroup`, `CurChallengeGroup` and `CurScenePlay` run with a `src` gone,
say an `isTarget` call whose target left the scene.

The three current-play types run each group of their set, in group id order, through
`find_or_load_group` (official `Scene::findGroup`), as official `getLuaCallScriptAndCtxVec`:

- `CurGalleryControlGroup`: the control group of each of the scene's galleries at `Init` or
  running (official `SceneGalleryComp::fillControlGroupSet`: `INIT` or `isStart`), with
  `context.uid` the source's `owner_uid` (`getAncestryOwnerPlayer`) instead of the sender. A row
  without a control group reaches no group in official 3.4; here the group whose script started the
  gallery (`Gallery::starter`) hears it, unless the source belongs to another group.
- `CurChallengeGroup`: the group of each challenge of the scene whose `viewers` hold the world
  owner (official `Scene::getOwnPlayer`, then `PlayerSceneComp::foreachChallenge` over its
  `challenge_wtr_set_`); world-group's `challenge::groups_seen_by`.
- `CurScenePlay`: the `serverLuaCallGroupList` of the entry row of each of the scene's battles
  whose state is not `None` (official `PlayerScenePlayComp::fillServerLuaCallGroupSet` over the
  open plays, then `BaseScenePlayBattle::fillServerLuaCallGroupSet` on a non-zero `state_`).
  `MpPlayGroupRow::server_lua_call_group_list` reads the column (every 7.2 row carries it).

Galleries and battles live in world-play, which neither world-group nor the core can see:
world-group's `CurPlayGroups` resource holds `scene_play`, `fn(&World, scene) -> BTreeSet<GroupId>`,
and `gallery_control`, which takes the source's group too, which `open-shen-script-world-play` installs from
world-play's `gallery::control_groups` and `scene_play::server_lua_call_groups`; without them
those types run nothing. World-group's `cur_play_groups` resolves the three sets, and both the
lua call here and the `ServerLuaTriggerEvent` executor use it, as official
`handleAbilityLuaTriggerEvent` builds its groups with the same `getLuaCallScriptAndCtxVec`. A home
gallery's control group is the furniture group its kind's `init` puts on the gallery (official
`BaseHomeGallery::getControlGroupId`), so home galleries need nothing more.
`CurRogueBossGroup` (the rogue event dungeons) and 7.2's `CurSceneMainControlGroup` (no official
3.4 rule) still log and run nothing. `LevelBankZoneContainsGroup` runs in every loaded group of the
scene that defines the function (WLD-449).

Tests, each seen failing on a `todo!()` stub first: resources
`an_mp_play_group_row_reads_its_scrambled_groups_and_points_in_the_3_4_order` (the column);
world-group `the_groups_seen_by_a_player_are_those_of_challenges_it_views`; world-play
`the_control_groups_are_those_of_galleries_at_init_or_running`,
`the_server_lua_call_groups_are_those_of_battles_not_cleared`; script
`a_cur_gallery_control_group_call_runs_each_control_group_as_the_source_owner`,
`a_cur_scene_play_call_runs_each_battle_group_as_the_sender`,
`a_call_without_a_src_runs_only_the_types_that_never_read_it`,
`a_cur_play_call_without_its_hook_runs_nothing`,
`a_cur_challenge_group_call_runs_the_groups_the_owner_watches_as_the_sender`; world-group
`the_gallery_and_scene_play_trigger_events_notify_the_installed_groups`,
`a_cur_challenge_group_trigger_event_notifies_the_groups_the_owner_watches`. In-game: CMB-112
(no 7.2 group listens for a current-play trigger event's source name, so WLD-153 has none).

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
3. Build the new `context` table as official builds a fresh `ScriptContext`: the caller's `uid`,
   `owner_uid` and hidden host value (valid because the outer `Lua::scope` is still open),
   `group_id = target`, source and target entity ids 0. More than three params, or a param that
   is not an unsigned integer, returns -1 (official `getTableValueAsVector<unsigned int>`).
   `ExecuteActiveGroupLua` also needs the target group `Active` (official `getActiveGroup`).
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
  entity.
- **Eye points** (M6, official `SetPlayerEyePointImpl`): for the player of the frame's `uid`,
  `SetPlayerEyePoint(context, small_region, big_region)`, `SetPlayerEyePointStream(context,
  small_region, big_region, is_stream)` and `SetPlayerEyePointLOD(context, small_region, big_region,
  lod)` build 040's `EyePointSpec { region, big_region, stream, fix_lod_level }` and call 046's
  `hold_eye_point(world, player, spec, big)`, which is `set_eye_point` keeping the big region's
  copy (official dummy region) for the leave check. `SetPlayerEyePoint` is `EyeStream::Stream` with
  `fix_lod_level` -1, `SetPlayerEyePointStream` passes its flag (`Stream` or `NoStream`) with -1,
  and `SetPlayerEyePointLOD` is `Stream` with the given level. `region` is the `EyeRegion`
  (`entity`, `id`, `config_id`, `group_id`, `pos`, `shape`, `size`) of the small region spawned in
  the frame's group, found through 046's `member(.., MemberKind::Region, small_region)`;
  `big_region` is the big region's config id as given, never looked up as an entity (official
  `Group::createDummyRegion` builds a dummy; 046 tests the avatar against it).
  `ClearPlayerEyePoint(context, region)` calls `clear_eye_point(world, player, region)` with the own
  group's region of that config id, and answers 0 whether or not a point was cleared (official); a
  missing region is -1. The big region must exist in the group script (official `createDummyRegion`,
  world-group's `dummy_region`), else -1. 040 moves the load anchor and recomputes the view. A
  missing player is `NoPlayer`, a missing small region `NoEntity`.
- **Group vision types** (M6): `SetPlayerGroupVisionType(context, uid_list, type_list)`,
  `AddPlayerGroupVisionType` and `DelPlayerGroupVisionType` call 040's `set_group_vision_types`,
  `add_group_vision_types` and `del_group_vision_types` for each listed uid in the frame's scene
  (official: an unknown uid is skipped, an empty list is -1, else 0);
  `GetPlayerGroupVisionType(context, uid)` reads that player's final set
  (`GroupVisionTypes::final_set()`, official `getGroupVisionTypeSet`).
- **Skill lock** (M3, official `ScriptLib::SetIsAllowUseSkill`): `SetIsAllowUseSkill` calls 044's
  `set_allow_use_skill(world, player, allowed)` for every player in the frame's scene, and logs
  each player for whom it returns `false` (the value already matched). It returns 0, as official
  `Scene::foreachPlayer`; any non-zero argument allows. Bound in `open-shen-script-world-ability`.
- **Server global values** (M3, official `ScriptLib::SetEntityServerGlobalValueByConfigId`,
  `SetEntityServerGlobalValueByEntityId`, `SetTeamServerGlobalValue`, `AddTeamServerGlobalValue`,
  each `(context, target, key, value)`), in `open-shen-script-world-ability`. The target is a
  creature (avatar, monster, gadget, team, mp level, play team or scene entity; never an NPC or a
  region): `ByConfigId` a monster or gadget of the frame's own group (official
  `Group::findEntityByConfigId<Creature>`), `ByEntityId` a creature of the frame's scene (the
  scene entity by its `SceneRoot`, since its id's category bits read as a monster), and the
  team calls the team entity of the player `uid` names, who must stand in the frame's scene
  (official `Scene::findPlayer`, then `getTeamEntity`). A missing target or a key without the
  `SGV_` prefix (official `isServerGlobalValueKey`) is -1, else 0. The setters call 044's
  `set_server_global_value`; `AddTeamServerGlobalValue` calls 044's `add_server_global_value`.
  `GetTeamServerGlobalValue(context, uid, key)` finds the same team entity and returns its 044
  `dynamic_value` under `key`, any key as official `hasDynamicValue`; a missing player, team
  entity or key is 0.0, as official's float return.
- **Ability value reads** (M3, official `GetGadgetAbilityFloatValue(context, group_id, config_id,
  key)`, `GetMonsterAbilityFloatValue` with the same arguments, `GetTeamAbilityFloatValue(context,
  uid, key)`), in `open-shen-script-world-ability`'s `values.rs`. A non-zero `config_id` names a
  gadget (or monster) of group `group_id`, 0 meaning the frame's own group, found through
  `Scene::findGroup` (`load_group_or_own`, as official `ScriptLib::findEntityByConfigId`); config
  id 0 is the context gadget of a controller call, and for the monster call the context monster,
  which no frame carries, so it always misses. The team call finds the same team entity as
  `GetTeamServerGlobalValue` and is bound to the same function. Each returns 044's
  `dynamic_value` under `key` (official `AbilityComp::getDynamicValue<float>`), 0.0 on any miss.
  `GetGadgetAbilityUIntValue` and `GetTeamAbilityUIntValue` take the same lookups and read the
  same float, cast to an unsigned int (human, 2026-11-19: "casting the stored float"; official
  reads a uint stored from a client `UINT` entry, which 7.2 no longer types): saturating, so a
  negative or NaN value reads 0, and 0 on any miss.
- **Global value updates** (M3, official `AddEntityGlobalFloatValueByConfigId(context, config_ids,
  key, delta)`, `AddEntityGlobalFloatValueByEntityId(context, entity_ids, key, delta)`,
  `AddTeamEntityGlobalFloatValue(context, uids, key, delta)`, `SetTeamEntityGlobalFloatValue(context,
  uids, key, value)`), in `open-shen-script-world-ability`'s `update.rs`. None changes server
  state: each sends `ServerUpdateGlobalValueNotify { key_hash, entity_id, update_type, delta or
  value }` (`ADD` with `delta`, `SET` with `value`) and the client applies it. The first argument is
  a Lua list; anything else is -1, as official `getTableValueAsVector`. `ByConfigId` takes each
  monster or gadget of the frame's own group, `ByEntityId` each creature of the frame's scene (the
  `SetEntityServerGlobalValueByEntityId` filter), and sends to the player whose peer holds the
  entity's 039 `Authority` while standing in the entity's scene (official `Scene::findPeerPlayer`);
  one without such a player is skipped. The team calls take each uid's team entity, its player
  standing in the frame's scene, and send to that player. A uid or entity that misses is skipped.
  Official hashes `key` through the ability config string table (`getAbilityHashFromString`), so a
  key no ability config names is hash 0: -1 in all but `ByConfigId`, which sends hash 0. The port
  keeps no such table (044 loads configs typed, keys already hashed), so it refuses only the
  empty key and sends any other key's hash, a divergence for keys no config names.
- **Authority** (M3, official `ForceRefreshAuthorityByConfigId(context, config_id, uid)` and
  `TryReallocateEntityAuthority(context, uid, config_id, region_config_id)`), in the core's
  `fns/authority.rs` over 039's `force_authority`. The creature is a monster or gadget of the
  frame's own group (official `Group::findEntityByConfigId<Creature>`), and it can change
  authority when its rule is `AuthorityRule::Viewer` (official `canChangeAuthority`: a monster on
  its scene, a gadget that is not a client gadget, dying or a vehicle; avatars, team and scene
  entities never). `ForceRefreshAuthorityByConfigId` is -1 for a missing creature, one that cannot
  change, or a `uid` not standing in the frame's scene, else it moves the creature to that
  player's peer and is 0; that player keeps it while in the scene until it first sees the
  creature, then the Viewer rule applies (039's `ForcedAuthority`). Official also moves the creature's sub-creatures (gadgets its abilities
  created), which no crate creates yet. `TryReallocateEntityAuthority` is -1 for a missing player
  or creature; 0 without a change when the creature's authority is not `uid`'s peer; -1 when it
  cannot change or region `region_config_id` of the own group is missing; then it gives the
  creature to the first other player of the scene (`players_in_scene` order, peers first) whose
  current avatar is a member of that region, and is 0, or -1 when there is none.
- **Scene points** (M5): `HideScenePoint`, `UnhideScenePoint` and `LockCurScenePoint` act on the
  frame scene's owner player with the frame's scene id (official `Scene::getOwnPlayer`, then
  `PlayerSceneComp::hidePoint`, `unhidePoint` and `lockPoint`): 057's `set_point_hidden(..,
  PointVisibility::Hidden)`, `set_point_hidden(.., Shown)` and `lock_point`, which keep the
  `SceneBin` hide, unhide and locked point lists.
- **Point-array moves** (M5): `MoveAvatarByPointArray(uid, point_array_id, point_id_list,
  param_table, client_params)` and `MoveAvatarByPointArrayWithTemplate(uid, point_array_id,
  point_id_list, template_id, param_table)` call 041's `move_avatar_by_point_array(world, scene,
  PointArrayMove { uid, point_array_id, points, speed, template_id, client_params })` on the
  frame's scene, `speed` read from the param table (leniently: official ignores
  `getTableValue`'s result, so a table without one reads 0). The template variant passes empty
  `client_params`; the plain one passes `template_id` 0. Built in `fns/avatar_route.rs`.
- **Quest reads** (`GetQuestState`, `GetHostQuestState`, `GetQuestStateByUid`): direct reads
  through player-quest's API. The script needs the answer inside the call; an intent has no
  reply, and a fact cache would duplicate quest state for three functions.
- **Quest writes** (`AddQuestProgress`, `NotifyQuestWorktopSelection`): direct calls into
  player-quest's API. This crate is the join point, and quest emits its own events, so routes
  stay the one path to watchers.
- **Player-side reads of other players** (`GetPlayerItemNum`, in the core; widget checks in
  `open-shen-script-feature-widget`): direct reads, `NoPlayer` when the player is not in this
  world, as in a home whose owner is away.
- **`MarkPlayerAction`, `MarkGroupLuaAction`**: log at `trace!` and return 0; the official use is
  telemetry only.
- **Activity**: catalogue stubs (limited-time activities are stub-only), except a function 062's
  framework (schedule, open state) needs, which `open-shen-script-feature-activity` binds as a
  direct call into 062. Features are optional in a compose-your-own server; absent means a
  stub.
- **Stateless client notifies** (`ShowReminder*`, `BeginCameraSceneLook*`,
  `ShowClientTutorial`, `ShowClientGuide`, `sendShowCommonTipsToClient`,
  `sendCloseCommonTipsToClient`): sent by this crate through `Outbox` (`fns/client.rs`) to the
  frame's scene players or the named uid; no world state changes. `PlayCutScene*` is not one of
  them: a waiting cutscene keeps state in 039's `cutscene.rs` (see "M5 scene calls in the core").

Which bindings a server has is which binding crates 022's `script-<provider>` features compile
in; the stock build turns on all of them (`all-scripts`).

Argument shapes, from the 7.1 call sites (examples; each binding's own shape is checked against
its call sites when it is written):

```rust
// open-shen-script-world-gadget: gadget.rs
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
// open-shen-script-world-gadget: monster.rs
fn create_monster(cx: &mut ScriptCx, args: MonsterArgs) -> Result<i64, ScriptError>;
    // {config_id, delay_time}
// fns/challenge.rs
fn active_challenge(cx: &mut ScriptCx, (source, challenge_id, a, b, c, d):
    (u32, u32, i64, i64, i64, i64)) -> Result<i64, ScriptError>;
// open-shen-script-player-quest: quest.rs
fn add_quest_progress(cx: &mut ScriptCx, key: String) -> Result<i64, ScriptError>;
// open-shen-script-world-dungeon: dungeon.rs
fn cause_dungeon_fail(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError>;
// fns/log.rs
fn print_context_log(cx: &mut ScriptCx, message: String) -> Result<i64, ScriptError>;
```

`RefreshGroup` calls 046's `refresh`, which switches the suite at once even inside a Lua call,
as official, so the rest of the calling action sees the new suite; only the will-refresh
triggers are queued behind the call. Leaving a `ban_refresh` suite returns the current suite instead and stores the
pick as 046's `target`; the binding logs both. Lua gets 0, or -1 when 046 refuses, as the
official `ScriptLib::RefreshGroup` returns.

`PrintContextLog` (36 percent of all calls) logs at `debug!` with the frame's group and function
(agent: scripts log on every trigger; `info!` would drown the server log).

`AddQuestProgress` follows the official `ScriptLib::AddQuestProgress`: it notifies only the
scene's owning player (`Scene::getOwnPlayer`, the frame's `owner_uid`) with a `LuaNotify` quest
event for `key`, through 058's `lua_notify`. An empty `key`, or an owner not in this world,
returns -1 with a log line. Other players in the scene get nothing.

### Quest bindings (`open-shen-script-player-quest`, `quest.rs`)

Official 3.4 `script_lib.cpp`, each through player-quest's `state` (the `QuestState` code):

- `GetQuestState(context, entity_id, quest_id)`: official `Scene::findEntity<Avatar>` in the
  frame's scene, then the avatar's player (020's `owner_of`). A missing avatar or player is 0,
  official's `QUEST_STATE_NONE`, so the binding returns `OrZero`.
- `GetQuestStateByUid(context, uid, quest_id)`: official `Scene::findPlayer`, a player whose
  `ScenePresence` is the frame's scene; -1 when none.
- `GetHostQuestState(context, quest_id)`: the frame's scene must be a player scene (official
  `isPlayerScene`: the big world or a room), else -1; then the scene owner (`Scene::getOwnPlayer`,
  the frame's `owner_uid`) in this world, else -1. Official also passes a dungeon whose involve
  type is `INVOLVE_ONLY_SINGLE`, read from the scene's `DungeonScene` def; any other dungeon is
  -1.
- `AddQuestProgress(context, key)`: the owner first, then the empty key, as official; then
  player-quest's `lua_notify(world, owner, key)` and 0. `lua_notify` is official
  `onLuaNotifyQuest`'s content half: `ContentEvent::LuaNotify { key }`, which moves a
  `LUA_NOTIFY` content whose `param_str` is `key` by 1. Its accept half (the `LUA_NOTIFY` cond,
  no 7.2 accept use) is not built. `ContentEvent` and `QuestOp` lose `Copy` for the key.
- `FinishRandTask(context, rand_task_id, is_succ)`: official's checks only, a group in the frame
  and the big world (`toPtr<PlayerWorldScene>`), else -1; then official asks the scene's
  encounter component whether a rand task created the group and answers 0 when none did; one
  that did is finished (official `SceneEncounterRandTask::finishRandTask`: the removal, the drop
  under the reward cap) and its answer returned. The binding reaches the seam's encounter through
  060's `RandTaskHooks`; without one every group answers 0.

`ActiveGadgetItemGiving` is bound with `GetGivingItemList` in `giving.rs` over 060's
`activate_gadget` (see "Player vision, sub-entity, giving and wave bindings" and "M8 world record
bindings"). `NotifyQuestWorktopSelection` is bound in
script-world-gadget instead (human, 2026-11-19), which reaches world-gadget's `Worktop`: official
`ScriptLib::NotifyQuestWorktopSelection(group_id, config_id)` is -1 without the context's player
(`findOnlinePlayer(context.uid)`), a gadget at the config id (group 0 the own group) or its
`WorktopComp`, else 0 after 059's `QuestTrigger::WorktopSelect` with the frame scene and the raw
`group_id` to that player. No 7.2 script calls it and no 7.2 quest uses `WORKTOP_SELECT`.

Tests (`quest.rs`, through Lua on a world from the real plugins):
`get_quest_state_reads_the_avatar_player_and_0_without_an_avatar`,
`get_quest_state_by_uid_needs_the_player_in_the_frame_scene`,
`get_host_quest_state_reads_the_owner_in_a_player_scene_only`,
`add_quest_progress_notifies_only_the_scene_owner`,
`add_quest_progress_with_an_empty_key_returns_minus_one`; player-quest's `content/group.rs`:
`lua_notify_matches_its_param_str_key`.

### Stage 1 gadget bindings (`open-shen-script-world-gadget`, `gadget.rs`)

Each finds its gadget with 046's `member(.., MemberKind::Gadget, config_id)` in the group
`ScriptCx::group_or_own` resolves (official `findEntityByConfigId`: group id 0 is the context's
group), then calls 048. A missing group or gadget is `NoGroup` or `NoEntity`, so -1.

| Name | Lua arguments | Calls | Returns |
|---|---|---|---|
| `SetGadgetStateByConfigId` | `(config_id, state)`, own group | `set_state` | 0, -1 |
| `SetGroupGadgetStateByConfigId` | `(group_id, config_id, state)` | `set_state` | 0, -1 |
| `GetGadgetStateByConfigId` | `(group_id, config_id)` | `gadget_state` | the state, -1 |
| `ChangeGroupGadget` | `{config_id, state, start_value, start_last_time, stop_value, stop_last_time}`, own group, all but `config_id` optional | `set_state`, 048's `Gear` | 0, -1 |
| `CreateGadget` | `{config_id}`, own group | 046's `spawn_by_config` | 0, -1 |
| `SetGadgetEnableInteract` | `(group_id, config_id, enable)` | `set_interactable` | 0, -1 |
| `SetWorktopOptionsByGroupId` | `(group_id, config_id, {option, ...})` | `set_options` | 0, -1 |
| `DelWorktopOptionByGroupId` | `(group_id, config_id, option)` | `del_option` | 0, -1 |

- `ChangeGroupGadget` and `CreateGadget` without a `config_id` return -1, as official
  `getTableValue` fails; `ChangeGroupGadget` sets the state only when the table has one it can
  read as an unsigned integer, as official skips a `state` whose read fails.
- `CreateGadget` returns 0 and spawns nothing for a one-off gadget in 046's
  `GroupRecords::oneoff_dead` (official `isOneoffGadgetDead`); a config id the group script lacks
  is -1. An already spawned gadget is -1, as official `Group::createGadget` refuses a config id
  in `config_id_2_eid_map_`.
- `SetWorktopOptionsByGroupId` reads the options inside the binding, so an entry that is not an
  unsigned integer is -1 as official `getTableValueAsVector` gives, not a Lua error. A gadget
  without a worktop is -1 in both worktop bindings (048's `NotAWorktop`).
- `ChangeGroupGadget`'s gear fields apply only to a gadget with 048's `Gear`, each when it reads
  as an unsigned integer, as official: `start_value` and `stop_value` set the maxima
  (`setMaxStartValue`, `setMaxStopValue`), not the current values; the last times are stored.
  No 7.1-era call passes them.
- The functions on the context's own gadget are in `context.rs` and `controller.rs` below. The
  platform functions are in `platform.rs`.

Tests: one binding test per row with logic of its own (the own-group and group-0 lookup, the
missing gadget, the optional state, the one-off skip, the live refusal, the option parsing);
`set_state`'s events and notifies are 048's tests. In-game: a group script setting a gadget state
shows on the gadget.

### Context-gadget bindings (`open-shen-script-world-gadget`, `context.rs`, `controller.rs`)

They act on the frame's `FrameSource::Gadget`, official `ScriptContext::getGadgetPtr`; a frame
without one (a trigger call, a nested group call) is the "no gadget" column.

| Name | Lua arguments | Calls | Returns | No gadget |
|---|---|---|---|---|
| `GetContextGadgetConfigId` | none | `FromGroup` | config id | 0 |
| `GetContextGadgetEntityId` | none | `InScene` | entity id | 0 |
| `GetGadgetState` | none | `gadget_state` | the state | 0 |
| `SetGadgetState` | `(state)` | `set_state` | 0 | -1 |
| `ResetGadgetState` | `(state)` | `reset_state` | 0 | -1 |
| `GetGadgetStateBeginTime` | none | `state_begin_time` | unix seconds | 0 |
| `GetGadgetArguments` | none | the script's `arguments` | the list | `{}` |
| `GetGearStartValue`, `GetGearStopValue` | none | `gear_value` | the value, 0 without a `Gear` | -1 |
| `SetGearStartValue`, `SetGearStopValue` | `(value)` | `set_gear_value` | 0 changed, 1 unchanged, 0 without a `Gear` | -1 |
| `GadgetLuaNotifyGroup` (core) | `(param1, param2, param3)` | 046 `raise` `EVENT_GADGET_LUA_NOTIFY`, source the gadget | 0, -1 without a group | -1 |
| `ExecuteGadgetLua` | `(group_id, config_id, p1, p2, p3)` | `OnClientExecuteReq` on the found gadget, the context gadget for config id 0 | 0, -1 | -1 |

`controller.rs` also holds the three top-level callers, each official `executeGadgetLua` (0, or -1
for no controller, no chunk or no `OnClientExecuteReq`) except the timer:

- `ExecuteGadgetLuaReq`: the gadget by `source_entity_id` in the player's current scene, else
  `ENTITY_NOT_EXIST`; the call's result is the response retcode.
- The `ExecuteGadgetLua` ability action on the ability's own entity (`ExecCtx::entity`, official
  `this->creature_`), not the action's target, when that entity is a gadget: `param1`, `param2`,
  and the modifier owner's entity id as `param3` (0 outside a modifier), official
  `executeGadgetLuaHandler`; its config `param3` is unread, as official. The handler's frame
  holds no `target_ptr` (killSelf and reviveAvatar copy `param->target_ptr` first), its cast has
  the shape of `addServerBuffHandler`, which works on the owner, and its non-gadget log prints
  `this->creature_` (agent, inferred: the decompile hides the cast source). Of the 963 such
  actions in the 7.2 pack, 900 leave `target` unset; the rest name `Applier` 31, `Target` 11,
  `Caster` 10, `Owner` 9, `SelfAttackTarget` 1 and `OriginOwner` 1.
- 048's `GearTicked`: `OnTimer(context, now)` with unix seconds, only when the controller has
  it, with no group in the context.

`GetGatherConfigIdList` is official `findGatherPointVec` on the calling gadget's config id, then
each listed gather still spawned in the group, in `Default` state and holding a gather (agent,
WLD-203). Official's `gather_point_list_map` loader is not recovered; the list is read as the
group script's gadgets whose `owner` names the caller, in script order, since official 3.4 group
scripts give a tree's fruit (point type 3011) `owner = <tree>` and carry no other link
(079#gather-respawn-and-gather-point-lists). Its callers are `tree.lua` and `GinsengTree.lua`
`OnBeHurt`, and `GinsengTree.lua` and `ElementFlora02.lua` `OnClientExecuteReq`, which no 7.2
group places. `OnBeHurt` and `OnDie` wait for 043's gadget hurt and 042's gadget death (M3).

Tests: one per row with logic of its own, each through a real controller chunk called by
`call_gadget`; the frame popped after a failing call; the nested call's fresh context.

### Stage 1 monster and entity bindings

Every row follows official 3.4 `script_lib.cpp`. "Own" is the frame's group, "0 own" is
`group_or_own` (official `findEntityByConfigId`), "named" is `group_in_scene` (official
`Scene::findGroup`, so group id 0 finds nothing). An entity id read from Lua is 003's neutral
`EntityId`, looked up with 039's `entity_by_id` in the frame's scene.

`open-shen-script-world-gadget`, `monster.rs`:

| Name | Lua arguments | Returns |
|---|---|---|
| `CreateMonster` | `{config_id, delay_time, level, affix_list, pos, rot, server_global_value}`, own | 0, -1 |
| `CreateMonsterByConfigIdByPos` | `(config_id, pos, rot)`, own | 0, -1 |
| `CreateMonsterByConfigIdByPosByBornType` | `(config_id, pos, rot, born_type)`, own | 0, -1, -2 for a live one |
| `GetGroupMonsterCount` | `()`, own | living monsters, 0 without a group |
| `GetGroupMonsterCountByGroupId` | `(group_id)`, 0 own | living monsters, 0 for a missing group |
| `GetGroupAliveMonsterList` | `(group_id)`, named | config ids by entity id, `{}` |
| `GetMonsterAffixListByConfigId` | `(group_id, config_id)`, 0 own | sorted affixes, `{}` |
| `GetMonsterConfigId` | `{monster_eid}` | config id of an own-group member, else 0 |
| `GetMonsterIdByEntityId` | `(entity_id)` | monster id, 0 for a non-monster |
| `SetMonsterBattleByGroup` | `(config_id, group_id)`, named | 0, -1 |

- `CreateMonster` reads `config_id` and `delay_time` as unsigned integers and both are required
  (official `getTableValue` of the pair); a fractional delay truncates toward zero (agent). `level`
  is optional and overrides the spawn level when non-zero; `affix_list` replaces the script's
  affixes when it reads as a set, else is ignored as official logs and carries on; `pos` and
  `rot` must read as `{x, y, z}` when present. A `server_global_value` that is not a string to
  number map is -1; a good one is seeded on the monster before its appear (M3 section below).
- A dead one-off is 0 with no spawn (official `isOneoffMonsterDead`); a live member with that
  config id is -1, as official `Group::createMonster` refuses one in `config_id_2_eid_map_`.
- A non-zero `delay_time` schedules the spawn on the scene's game clock (official
  `createMonsterDelay`, a `SceneTimer` in seconds) and returns 0. The timer is owned by the group
  entity, so an unloaded group never spawns it. Official clears pending delays on every refresh
  (`cleanSuite`); here the timer remembers `GroupRecords::last_refresh` and skips the spawn when
  it changed (agent). It misses a second refresh in the same server tick as the first, and
  drops a delay scheduled after a deferred Lua `RefreshGroup` in the same call, which official
  keeps; the exact clear waits on a 046 refresh hook.
- `CreateMonsterByConfigIdByPos` is official's `ByBornType` call with `MONSTER_BORN_DEFAULT`: a
  live member is -2 inside, -1 to Lua; a dead one-off 0; pos and rot are required.
- A monster created outside its suites is saved with every live monster (046's
  `persistent_extra`) and spawns again in its script form when the group next loads.
  live member is -2 inside, -1 to Lua; a dead one-off 0; pos and rot are required. `ByBornType`
  itself returns that -2 to Lua. Its `born_type` reaches `SceneMonsterInfo.born_type` (0 keeps
  the default, as official copies only a non-zero one). Every create here is a script spawn
  (046's `SpawnSource::ScriptMonster`), so `ANY_MONSTER_LIVE.param2` is 1, official
  `is_from_script`.
- A monster created outside its suites is not saved: official keeps `persistent` ones in
  `GroupBin`, which waits on 046's `persistent_extra`.
- `SetMonsterBattleByGroup` sends `MonsterForceAlertNotify { monster_entity_id }` to the group's
  viewers (official `Group::notifyAllPlayer`, `viewing_uid_map_`).
- Monster counts and lists read `GroupMembers`, which drops a dying monster before its die event
  runs, so an `ANY_MONSTER_DIE` condition sees it gone as official `LIFE_DEAD` does.

`open-shen-script-world-gadget`, `gadget.rs`:

| Name | Lua arguments | Returns |
|---|---|---|
| `CheckRemainGadgetCountByGroupId` | `{group_id, gadget_id = {..}}`, named | gadget count, -1 |
| `CreateGadgetByConfigIdByPos` | `(config_id, pos, rot)`, own | 0, -1, -2 for a live one |
| `CreateGather` | `{config_id, gather_id}`, own | 0, -1 |
| `DelWorktopOption` | `(option)`, the context's source gadget | 0, -1 |
| `GetGadgetConfigId` | `{gadget_eid}` | config id of an own-group member, else 0 |
| `GetGadgetIdByEntityId` | `(entity_id)` | gadget id, 0 for a non-gadget |
| `GetNpcConfigId` | `{npc_eid}` | config id of an own-group member, else 0 |
| `ResetGadgetStateByConfigId` | `(config_id, state)`, own | 0, -1 |
| `SetWorktopOptions` | `({option, ..})`, the context's source gadget | 0, -1 |

- `CheckRemainGadgetCountByGroupId` counts every gadget member, or only those whose gadget id is
  in `gadget_id`; a `gadget_id` that does not read as a set (a bare number) is -1.
- `SetWorktopOptions` and `DelWorktopOption` act on `context.source_entity_id`'s gadget (official
  falls back to it without a gadget controller call); no such gadget or no worktop is -1.
- `ResetGadgetStateByConfigId` is `setState(state, is_update_start_time = true)`, 048's
  `reset_state`: the same state restarts the gadget's state begin time.
- `CreateGather` needs both keys (official `getTableValue` of the pair), then creates the gadget
  as `Group::createGadget` would. Any live gadget member with that config id is -1: official
  refuses one whose gather point type is `gather_id` first ("Already exist"), and
  `createGadget` refuses any other. A dead one-off or a missing config id is -1 too (official's
  null gadget, unlike `CreateGadget`'s 0). `gather_id` picks nothing: 3.4's `createGadget` takes
  the script's `point_type`. No 7.1-era call.
- The three config id getters read official `getConfigIdByEntityId`: only a member of the own
  group answers, as `Group::findEntity`; any kind answers under any key.

Core `fns/entity.rs`:

| Name | Lua arguments | Returns |
|---|---|---|
| `GetConfigIdByEntityId` | `(entity_id)` | config id of any group member in the scene, else 0 |
| `GetEntityIdByConfigId` | `(config_id)`, own | entity id of the member of any kind, else 0 |
| `GetEntityType` | `(entity_id)` | the id's `ProtEntityType` code |
| `GetGroupIdByEntityId` | `(entity_id)` | the member's group id, else 0 |
| `GetPosByEntityId` | `(entity_id)` | `{x, y, z}`, zero for a missing entity |
| `GetRotationByEntityId` | `(entity_id)` | `{x, y, z}`, zero for a missing entity |

- `GetEntityType` is official `EntityUtils::getEntityType`, the id's category bits, so it needs
  no entity; 7.1-era scripts pass `context` first, as for every other function.
- `GetConfigIdByEntityId` is `Recovered`: its two call sites pass an `EVENT_CLIENT_EXECUTE`
  entity id and use the result as a config id of their own group; a missing entity is 0, as
  official's other config id getters return (agent).

Tests (one per binding with logic of its own, through each crate's harness): the delayed spawn
on the clock and its skip after a refresh or an unload; the one-off skip, the live refusal and
the overrides of `CreateMonster`; counts before and after a kill, and in an `ANY_MONSTER_DIE`
condition; the remaining count with and without a gadget id set; the source gadget worktop
calls; the own-group config id getters; the category bits of `GetEntityType`. In-game: the
locked chest that unlocks when its guards die, a worktop option offered by `SetWorktopOptions`,
and a camp whose script spawns monsters with a delay.
### Platform bindings (`open-shen-script-world-gadget`, `platform.rs`)

Official 3.4 looks the gadget up in the context's own group only (`getGroupPtr`, then
`findEntityByConfigId`); a missing group, gadget or `PlatformComp` is -1, as is any refusal from
048's platform functions.

| Name | Lua arguments | Calls | Returns |
|---|---|---|---|
| `StartPlatform` | `(config_id)` | `start` | 0, -1 |
| `StopPlatform` | `(config_id)` | `stop` | 0, -1 |
| `SetPlatformRouteId` | `(config_id, route_id)` | `set_route` | 0, -1 |
| `SetPlatformPointArray` | `(config_id, point_array_id, {point_id, ...}, {route_type, turn_mode, speed_level, arrive_range, record_mode})` | `set_point_array`, `set_monster_route` | 0, -1 |
| `GetPlatformArrayInfoByPointId` | `(point_array_id, point_id)` | `point_array_point` | `(0, pos, rot)`, `(-1, zero, zero)` |

- `SetPlatformPointArray` reads the point ids inside the binding, so an entry that is not an
  unsigned integer is -1, as official `getTableValueAsVector`; an empty list is -1 too. The
  parameter table is optional: `route_type` defaults to `OneWay`, `turn_mode` to false; a
  `route_type` outside `RouteType` is -1 (agent). A `speed_level` or `arrive_range` of the wrong
  type keeps its default and the call goes on, as official ignores `getTableValue`'s result;
  each field falls back on its own (agent: official reads them in one call and what follows a
  failed read is not recoverable).
  `speed_level` (0) and `arrive_range` (0) reach the client only on a monster;
  `record_mode` picks the point a save keeps (048), a wrong type keeping `None`.
- `SetPlatformPointArray` finds the own group's member by config id as official
  `findEntityByConfigId`: a gadget takes 048's `set_point_array`, a monster 049's
  `set_monster_route` (official `Monster::setupMonsterRoute`), anything else is -1.
  `route_type` outside `RouteType` is -1 (agent).
- `GetPlatformArrayInfoByPointId` reads the frame's scene (official `getScenePtr`); `pos` and `rot`
  are `{ x, y, z }` tables, as scripts read only their fields.
- `GetPlatformPointArray` is official's: the platform updates first, then `{point_array_id,
  point_id}`, an empty table off a point array or for a gadget that is no platform.
  `SetPlatformRouteIndexToNext` is 0, or -1 for a platform without a route or already moving
  (048's `set_route_index_to_next`).

Tests: `start_stop_and_route_bindings_drive_the_own_groups_platform`,
`set_platform_point_array_starts_the_route_from_the_listed_points`,
`a_point_array_route_defaults_to_one_way_without_turn_mode`,
`set_platform_point_array_on_a_monster_gives_it_a_route`,
`a_wrong_typed_speed_level_or_arrive_range_routes_the_monster_with_the_default`,
`get_platform_array_info_by_point_id_returns_the_points_position_and_rotation`.

### M3 tide, HP and global value bindings (`open-shen-script-world-gadget`)

Official 3.4 `script_lib.cpp` for each. "Own", "0 own" and "named" as in the monster section.

| Name | Lua arguments | Calls | Returns |
|---|---|---|---|
| `PauseAutoMonsterTide` | `(group_id, tide_index)`, named | 046 `pause_tide` | 0, -1 |
| `ContinueAutoMonster` | `(group_id, tide_index)`, named | 046 `resume_tide` | 0, -1 |
| `EndMonsterTide` | `(group_id, tide_index, end_type)`, named | 046 `finish_tide` | 0, -1 |
| `KillMonsterTide` | `(group_id, tide_index)`, 0 own | 046 `kill_tide` | 0, -1 |
| `SetGadgetHp`, `SetMonsterHp` | `(group_id, config_id, hp_percent)`, 0 own | 042 `change_hp` | 0, -1 |
| `GetGadgetHpPercent` | `(group_id, config_id)`, 0 own | `FightProps` | float percent, -1.0 |
| `GetMonsterHpPercent` | `(group_id, config_id)`, 0 own | `FightProps` | ceiled percent, -1 |
| `GetMonsterHp` | `(group_id, config_id)`, 0 own | `FightProps` | ceiled HP, -1 |
| `LockMonsterHp`, `UnlockMonsterHp` | `(config_id)`, own | 042 `HpGuards` | 0, -1 |
| `CreateMonsterWithGlobalValue` | `(config_id, {key = value})`, own | `CreateMonster`'s spawn | 0, -1 |
| `CreateGadgetWithGlobalValue` | `(config_id, {key = value})`, own | 046 `spawn_member_with_values` | 0, -1 |
| `CreateGadgetByParamTable` | `{config_id, pos, rot, sgv_key, sgv_value}`, own | the `ByPos` spawn | 0, -1 |

- The setters are official `setCreatureHp`: a `hp_percent` below `FLT_EPSILON`, or NaN
  (official's `hp_percent >= FLT_EPSILON` test fails for it), is -1 before the lookup, then
  `setCurHpPercent`: 042's `change_hp` by `max_hp * percent / 100 - cur_hp` with
  `HpReason::ByLua`. Its outcome is ignored (official only logs it), so a dead or HP-less target is
  still 0. The HP getters give 0 for a target with no max HP, as official.
- Lock and unlock set or clear the `Base` slot of 042's `HpGuards::invincible` (official
  `getIsInvincible().set(0, ..)`, not the lock HP pile), creating `HpGuards` when absent.
- The three creates take a dead one-off as 0 with no spawn and a live member as -1, as official
  `createMonster` and `createGadget`. The values go through 046's `spawn_member_with_values`,
  which puts them on the new entity with 044's `seed_server_global_values` before the builder
  shows it, so the appear carries them and no `ServerGlobalValueChangeNotify` follows (official
  folds them into `GroupEntityParam.server_global_value_map` and `EntityMgr` calls
  `setServerGlobalValue` per entry, without a notify, before the entity enters the scene; a key
  without `SGV_` is refused there and logged). `CreateMonster`'s `server_global_value` takes the
  same path. A value table that does not read as a string to number map is -1.
  The script's own `server_global_value_map` (merged under the call's values by official
  `Group::createMonster`) is not read by 019's group loader, so only the call's values apply.
- `CreateGadgetByParamTable` reads all five keys as official's one `getTableValue` call, so a
  missing `sgv_key` or `sgv_value` is -1 (official -1, `CoinCollect.lua`'s call included); a
  dead one-off is 0 before `pos` and `rot` are read as `{x, y, z}`; key and value lists of
  different lengths, or more than 100 keys, are -1.
- Not bound: `DropSubfield` (no subfield drop runtime: official reads the gadget's or monster's
  ability `subfield` config and its drop tree). `CreateGadgetWave` is bound since (see "Player
  vision, sub-entity, giving and wave bindings"). The pool tides are bound
  over 046's `pool_tide.rs` (human, 2026-11-19: build them now, M3). `AutoPoolMonsterTide` reads
  `fill_time` and `fill_count` (missing is 0): a `fill_time` makes a timer tide, refused with a
  `fill_count` of 0 as official `addMonsterTide`; a nonzero `point_array_id` is -1 (routes
  unbuilt, no 7.2 call sets one).

Tests: one per row group with logic of its own: pause and continue and their refusals, the end
event with `end_type` and the kill without die events, the 0-own lookup of `KillMonsterTide`, the
HP percent setters and getters with their epsilon and missing-target values, lock and unlock on
the invincible pile, the three creates with their values, dead one-offs and live refusals, and
`CreateGadgetByParamTable`'s key checks. In-game: a dungeon tide paused, resumed and ended by its
script, a camp tide ended when its boss dies, a monster whose HP a script sets, locked monsters
that take no damage.

### Client notifies and scene getters (`fns/client.rs`, `fns/scene.rs`, `fns/player.rs`)

The M2 re-sweep names, as official `script_lib.cpp` writes each. "Owner" is the world owner
(`CallFrame::owner_uid`, official `Scene::getOwnPlayer`); "the notify player" is official's
`findScriptNotifyPlayer` shape: the frame's `uid` when that player is in the scene, else the
owner when in the scene (official `getHostPlayer`), else nobody (0 all the same).

| Name | Lua arguments | Sends or reads | Returns |
|---|---|---|---|
| `sendShowCommonTipsToClient` | `(title, content, close_time)` | `ShowCommonTipsNotify` to the owner | 0 |
| `sendCloseCommonTipsToClient` | `()` | `CloseCommonTipsNotify` to the owner | 0 |
| `ShowReminderByUid` | `({uid, ...}, reminder_id)` | `DungeonShowReminderNotify` to each listed uid in the scene, ascending; others logged and skipped | 0, -1 for a list that does not read |
| `ShowClientGuide` | `(guide_name)` | `ShowClientGuideNotify` to the scene | 0 |
| `ShowClientTutorial` | `(tutorial_id, {uid, ...})` | `ShowClientTutorialNotify`: an empty set to the owner, else each listed uid in the scene | 0, -1 with no owner |
| `ShowTemplateReminder` | `(reminder_id, {int, ...})` | `ShowTemplateReminderNotify { template_reminder_id, param_list }` to the scene | 0 |
| `AssignPlayerShowTemplateReminder` | `(reminder_id, {param_vec, param_uid_vec, uid_vec, is_need_cache})` | `ShowTemplateReminderNotify { template_reminder_id, param_list, param_uid_list, is_need_cache }` to each `uid_vec` uid in the scene | 0, -1 |
| `SendServerMessageByLuaKey` | `(key_name, {uid, ...})` | `ServerMessageNotify { index }` to each listed uid in the scene; the key map is the pack's seeded `luaKeys` column (`079#lua-key-server-messages`) | 0; -1 over 4 uids or for an unknown key |
| `ScenePlaySound` | `{play_pos, sound_name, play_type, is_broadcast}`, all four required | `ScenePlayerSoundNotify` to the scene when `is_broadcast`, else the notify player | 0, -1 |
| `BeginCameraSceneLook` | `{look_pos or look_configid, duration, is_force, is_broadcast, ...}` | `BeginCameraSceneLookNotify`, now or after `delay` | 0, -1 |
| `BeginCameraSceneLookWithTemplate` | `(template_id, {look_pos or look_configid, is_broadcast, ...})` | `BeginCameraSceneLookWithTemplateNotify`, now or after `delay` | 0, -1 |
| `GetSceneOwnerUid` | `()` | the owner's uid | uid |
| `GetGameHour` | `()` | world-scene `game_minutes` % 1440 / 60 | hour |
| `GetGameTimePassed` | `()` | `{hour, minute_in_day}` | table |
| `GetServerTimeByDate` | `(year, month, day)` | Unix seconds of local midnight, as `u32` | seconds, 0 for a date that does not exist |
| `GetServerTimeByWeek` | `()` | local weekday, Monday 1 to Sunday 7 | 1 to 7 |
| `GetGmtOffset` | `()` | the region offset in seconds, as `u32` | seconds |
| `GetPlayerItemNum` | `(uid, item_id)` | player-core `item::count` | count, -1 for a player not in this world or an id in no item table |
| `ShowCommonPlayerTips` | `(notify_type, {text_map_id, ...})` | `CommonPlayerTipsNotify` to the owner | 0, -1 with no owner |
| `NotifyAllPlayerPerformOperation` | `(entity_id, operate_type, index, pos, rot)` | `PerformOperationNotify` to the scene | 0, -1 |
| `SetPlayerInteractOption` | `(option)` | `LuaSetOptionNotify { option_type: PLAYER_INPUT, lua_set_param }` to the scene | 0 |
| `SetEnvironmentEffectState` | `(type, effect_alias, {float, ...}, {int, ...})` | `LuaEnvironmentEffectNotify` to the scene | 0 |
| `IsPlayerTransmittable` | `(uid)` | the player is in the frame's scene and world-scene `is_entering` is false | true, false |
| `GetSceneTimeSeconds` | `()` | the scene's `PausableClock` / 1000, as `u32` (0 without one) | seconds |
| `GetTimeOffsetSec` | `()` | 3600 times `DailyRules::reset_hour` (official `next_day_clock`) | seconds |
| `SetWeatherAreaState` | `(height_area_id, open)` | world-scene `open_weather_area` (any non-zero `open`) or `close_weather_area` on the frame's scene | 0, -1 when already in that state or no weather row |
| `EnterWeatherArea` | `(height_area_id)` | world-scene `enter_weather_area` for the context player on the frame's scene | 0, -1 when the height area is not open or the context player is offline |
| `CloseClimateArea` | `(climate_area_id)` | world-scene `modify_climate_area` with type 0 and a meter inherit ratio of 0 on the frame's scene (official `modifyClimateAreaType`), which rechecks each scene player's 039 climate meter | 0, -1 for an area with no config |
| `ModifyClimatePolygonParamTable` | `(climate_area_id, {climate_type, meter_inherit_ratio})`, both required | nothing when `climate_area_type` already reads `climate_type` (0 for a closed or unknown area), else `modify_climate_area` with the ratio | 0, -1 for a missing key or an area with no config |

- Camera looks read the table as official: `look_configid` first, then `look_pos`; both
  failing is -1. A non-zero `look_configid` names a gadget of the frame's group; found, its
  entity id goes in `entity_id` and `look_pos` is zeroed, not found it is logged and the look
  still goes out. `BeginCameraSceneLook` needs `duration`, `is_force` and `is_broadcast` (-1
  otherwise); the template variant needs `is_broadcast`. Every other key is optional with
  official's defaults (`is_recover_keep_current` true, the rest zero), each read on its own
  (agent: official reads them in one call whose failure it ignores). A `keep_rot_type` or
  `follow_type` outside its enum is -1. The `KeepRotType` Lua global holds official's
  `KEEP_ROT_X` (0) and `KEEP_ROT_XY` (1), which 42 pack calls pass.
- The 7.2 `BeginCameraSceneLookNotify` maps only `other_params`, `keep_rot_type`, `entity_id` and
  `duration`; `look_pos`, `is_force`, `follow_pos` and the flags are dropped on the 7.2 wire
  until 009 recovers them, so only a look by `look_configid` reaches the 7.2 client with a
  target. The template notify likewise lacks `look_pos` and `follow_pos`.
- Recipients: `is_broadcast` sends to the scene, else the notify player, resolved when the
  notify goes out.
- `delay` (whole seconds) above 0 schedules the send on the scene's game clock instead (official
  `SceneTimer::startS`). A scene holds one pending look (official `camera_look_timer_ptr_`,
  a `PendingCameraLook` component here); a second delayed look while one waits is -1. The
  timer clears it when it fires.
- The region offset is player-core's `DailyRules::timezone` at the current instant (official
  `TimeUtils::gmtoff`); a world without the resource reads 0.
- `GetPlayerItemNum` is official's: -1 when `findOnlinePlayer` fails (`NoPlayer`), -1 when
  `ItemExcelConfigMgr::findItemConfig` has no row (`NoItem`: the material, weapon, reliquary
  and furniture tables), else what `item::count` holds, currencies included.
- `NotifyAllPlayerPerformOperation` refuses an `operate_type` other than `OPERATE_TYPE_EFFECT`
  and a `pos` or `rot` without all three axes, as official.
- `IsPlayerAllAvatarDie` is true for a player not in the frame's scene (official `findPlayer`),
  else whether no avatar of the player's scene team is `LIFE_ALIVE`; an avatar without a 042
  `Life` yet counts as alive. `GetPlayerVehicleType` is -1 off the scene, else the
  type code of what the player rides, 0 on foot (script-world-gadget's).
- `UpdatePlayerValidPos { uid, pos, rot }` is -1 for a missing field, a player not in the scene
  or entering one, a position outside the scene layout (official `isPosValid`) or a rotation
  outside -1 to 361; else 039's `set_last_valid` writes the player's last valid location. Official
  also sets the current avatar's, which nothing here keeps apart.
- `SwitchSceneEnvAnimal` is bound in `open-shen-script-world-gadget` (catalogue provider
  `GADGET`, M8) over 049's spawner: -1 off the big world (official `PlayerWorldScene`) or past
  type 2, else 0. Type 2 enables the scene's env animal pass, 1 disables it, 0 disables it and
  sends every tracked animal off with `VISION_MISS` (official `clearEnvAnimals`).
- `SetGroupReplaceable` is true, or false for a group it cannot find, as official's `bool`;
  group 0 is the own group, and a registered group is loaded first. 046's
  `set_group_replaceable` reruns replacement on a change.
- `AssignPlayerShowTemplateReminder`, official 3.4 `script_lib.cpp`: `param_vec`,
  `param_uid_vec` and `uid_vec` must all be present (-1 otherwise). An element of any of the
  three lists that does not read as its integer type is -1 with nothing sent (official
  `getTableValueAsVector` casts each element with luabind's throwing `object_cast`), while a
  `param_vec` or `param_uid_vec` that is not a table is sent empty (official ignores that read's
  result) and a `uid_vec` that is not a table is -1.
  `is_need_cache` is optional, false by default. Each listed uid gets its own send, in list
  order, duplicates included; a uid not in the frame's scene (official `Scene::findPlayer`) is
  logged and skipped, and the call is still 0. 009 recovered the 7.2 `is_need_cache` (12), so
  the flag reaches the 7.2 wire (two 7.1-era call sites set it).
- Not built: the catalogue-M2 names listed under Unbuilt names. `LockForce` and `UnlockForce`
  are built under "Forces".
  `RevokePlayerShowTemplateReminder` is built under "Level tag cooldown, face avatars and
  reminder follow-ups"; it closes the long reminders early: 204, 212 and 214 run 3600 s, revoked
  as 214 by `Boss_Battle_Process_Scaramouche.lua` (scene 20154), 204 by
  `Activity_CatchMushroomMonster.lua` and 212 by the `Activity_BattleMushroomMonster` battle and
  quest groups.
- `SendServerMessageByLuaKey`, official 3.4 `script_lib.cpp`: -1 for an unreadable uid set, a
  set over 4 uids or a key missing from `ReminderExcelConfigMgr::key_to_message_map` (filled by
  `rewriteServerMessageExcelConfig` from each `ServerMessageExcelConfig` row's `lua_keys`), else
  `ServerMessageNotify { index }`, the row's id, to each listed uid in the scene. Built so; the
  map is resources' `SceneTables::server_messages`, from the `luaKeys` column the pack seeds from
  the official 3.4 server rows (ids 1 to 9, the same messages as 7.2's), and empty without it;
  the 7.2 pack's 5 call sites pass `HOMEOWRLD_DUPLICATE_GALLERY`.
- Tests (`fns/client.rs`, `fns/scene.rs`, `fns/player.rs`): the tips go to the owner only; a
  tutorial with no uids goes to the owner and with uids to each one in the scene; a template
  reminder carries its params to the scene; a sound without `is_broadcast` is -1 and one with
  it reaches the scene; a camera look by `look_configid` carries the gadget's entity id; a
  delayed look goes out only after its delay and a second one while it waits is -1;
  `GetSceneOwnerUid`, `GetGameHour` and `GetGameTimePassed` read the owner and the clock;
  `GetServerTimeByDate` of a real and an impossible date; `GetServerTimeByWeek` on a known
  Monday and Sunday; `GetPlayerItemNum` of an unheld item, an absent player and an id in no
  table; `KeepRotType` members reach the notify; the player tips go to the owner; a perform
  operation of a bad type or a short vector is -1; the option and effect notifies reach the
  scene; a player is transmittable in the scene until a transfer starts; `GetSceneTimeSeconds`
  and `GetTimeOffsetSec` read the scene clock and the reset hour; an assigned template reminder
  reaches each listed uid in the scene with its params and cache flag, is -1 without one of
  its three lists or with an element that does not read, and goes out with an empty list for a
  `param_uid_vec` that is not a table; a server message by lua key is -1 and sends nothing.
  In-game: camera looks, the common tips, a sound, the rain effect and the interact option
  (`crates/open-shen-script/INDEX.md`).

### M5 scene calls in the core (`fns/scene.rs`, `fns/points.rs`, `fns/player.rs`)

As official 3.4 `script_lib.cpp` writes each. "Owner" is official `Scene::getOwnPlayer`: the
frame's `owner_uid` while that player is in this world; a missing owner is -1 (false for
`CheckSceneTag`). "The frame's scene id" is the `SceneRoot` id of `CallFrame::scene`.

| Name | Lua arguments | Calls | Returns |
|---|---|---|---|
| `AddSceneTag`, `DelSceneTag` | `(scene_id, scene_tag_id)`, scene 0 the frame's | 039's `set_scene_tag` with `Add` or `Remove` for the owner's world, which reloads the terrain for a loading tag (below) | 0; -1 with no owner or a scene 039's `scene_tags_reachable` refuses; a tag of another scene is skipped and still 0 (official `processSceneTag` only logs it) |
| `CheckSceneTag` | `(scene_id, scene_tag_id)`, scene 0 the frame's | 039's `active_scene_tags` | true; false as `AddSceneTag`'s -1 or for an inactive tag |
| `GetLevelTagNameById` | `(level_tag_id)` | `LevelTagRow::level_tag_name` (017) | the name, "" for no row |
| `GetCurrentGroupWeather` | `()` | 039's `climate_at` at the frame group's block `pos`, in the Normal mesh cell `WeatherCells` gives (official `findWeatherByPosition`) | the climate code, 0 in no open area or off the mesh, -1 with no group |
| `HideScenePoint`, `UnhideScenePoint` | `(point_id)` | 057's `set_point_hidden` (`Hidden`, `Shown`) for the owner on the frame's scene id | 0, -1 with no owner |
| `UnlockScenePoint` | `(point_id)` | 057's `unlock_point` | 0, -1 when it refuses |
| `LockCurScenePoint` | `(point_id)` | 057's `lock_point`, only for a trans point of type `PORTAL` (official `findScenePoint<SceneTransPoint>`, `type == 2`) | 0, -1 for any other point |
| `UnfreezeGroupLimit` | `(point_id)` | 057's `unfreeze_group_limit` for the owner | 0, -1 with no owner or no point config |
| `TransPlayerToPos`, `MovePlayerToPos` | `{uid_list, pos, radius, rot, is_skip_ui, scene_id}` | 041's `begin_transfer` with `TransferDest::Pos` for each listed player standing in the frame's scene | 0; -1 as below |
| `PlayCutScene` | `(cutscene_id, wait_time)` | world-scene `play_cut_scene` on the frame's scene and group: `CutSceneBeginNotify`, and a wait of `wait_time` seconds when non-zero | 0, -1 with no group or while the scene waits on a cutscene |
| `PlayCutSceneWithParam` | `(cutscene_id, wait_time, {{double, ...}, ...})` | the same notify with one `CutSceneExtraParam` per inner list | 0, -1 as `PlayCutScene` or for an empty or malformed list |

- Scene tags: official `PlayerSceneComp::addSceneTag` acts on the owner's current scene when it
  is a dungeon of that id, else `getWorldOrPersistentDungeonScenePtr`: a world or room scene, or
  a persistent dungeon the owner has created (039: one with an `OwnedWorld.scenes` record, which
  its first spawn adds); anything else, a scene id with no `SceneRow` included, is -1 (false for
  `CheckSceneTag`). 039's `scene_tags_reachable` gives the same answer, so a transient dungeon
  (no `SCENE_SUB_TYPE_PERSISTENT_DUNGEON`, like 20154 or 20158) takes tag ops only while the
  owner is in it, and 039 drops them when the dungeon despawns and never saves them, as official
  keeps them on the `DungeonScene` instance.
- Official `Scene::processSceneTag` also calls `notifyClientReloadTerrain` when a changed tag's
  row has `isSkipLoading` false; 039's `set_scene_tag` does the same (its terrain reload), so a
  tag like the Marana tags 1101 to 1106 of scene 3 jumps each scene player in place.
- `TransPlayerToPos` (`MovePlayerToPos` calls it): `uid_list` (1 to 4 uids) and `pos` are
  required, -1 otherwise; `radius` (0 or absent reads 1), `rot` (absent reads zero) and
  `is_skip_ui` are optional, each read on its own. The four positions `pos` plus `radius` on x,
  plus `radius` on z, minus on x and minus on z must each lie in the destination's
  `SceneLayout` (official `isPosValid`; a scene without a layout is -1); the n-th uid goes to
  the n-th position. A non-zero `scene_id` other than the frame's needs the frame's scene to be
  a big world scene (official `SCENE_WORLD`), the owner in this world and that scene a world or
  room scene the owner's world holds: spawned, the world's main scene, or with an
  `OwnedWorld.scenes` record (official `PlayerSceneComp::findScene` over the `PlayerWorld` scene
  map, which login fills from the saved world and which never holds a dungeon), else -1. Each uid
  found in the frame's scene starts a transfer with reason `Lua`, or `LuaSkipUi` (041's new
  `TransferReason` for official `ENTER_REASON_LUA_SKIP_UI`) when `is_skip_ui`; a refused
  transfer is logged and the call still returns 0, as official ignores `jumpToScene`'s result.
- `PlayCutScene` with a non-zero `wait_time` (official `SceneMiscComp::playCutScene`) keeps the
  scene waiting for every player's `CutSceneFinishNotify` or the timer (039's `cutscene.rs`).
  This crate's plugin turns 039's `CutSceneEnded` into `EVENT_CUTSCENE_END` on the group, loaded
  first if registered (official `playCutSceneEnd`, `Scene::findGroup`): `param1` the cutscene id,
  `param2` 1 for every player finished or 0 for the timer, `source_name` the cutscene id.
  Without a wait, official sends the notify and keeps no state, though a waiting one still
  refuses it.
- `ChangeToTargetLevelTagWithParamTable`, `GetCurrentLevelTagVec` and `IsLevelTagChangeInCD`
  are built beside `ChangeToTargetLevelTag` (below, Progress 2026-11-21 22:20:16).
- The climate area calls change the scene's state, then 039's `modify_climate_area` rechecks
  each scene player's climate meter with the ratio (official
  `PlayerBasicComp::onClimateAreaChange`); with `[game.world] climate_meter` off (the default)
  only the state changes.
- Scene points of a transient dungeon (`UnlockScenePoint` in group 220116001 of dungeon scene
  20116, say) are kept by 057 for the session but never saved; official keeps them on the
  dungeon instance (`unlock_info_`), so a later run in the same login still sees them (057
  Progress).
- Tests: `fns/scene.rs` `scene_tags_act_on_the_owners_world_and_scene_zero_is_the_frames`
  (a transient dungeon the owner is not in included),
  `get_level_tag_name_by_id_reads_the_row_and_is_empty_without_one`,
  `the_current_group_weather_is_the_climate_at_the_group_position`,
  `a_cutscene_goes_to_the_scene_and_a_second_is_refused_while_one_waits`,
  `a_waiting_cutscene_raises_cutscene_end_on_its_group`,
  `play_cut_scene_with_param_carries_each_list_and_refuses_a_bad_one`; `fns/points.rs`
  `point_calls_act_for_the_owner_on_the_frames_scene`,
  `lock_cur_scene_point_locks_only_a_portal`; `fns/player.rs`
  `trans_player_to_pos_spreads_the_players_around_the_position`,
  `trans_player_to_pos_refuses_bad_lists_and_positions_outside_the_scene`,
  `trans_player_to_pos_needs_another_scene_already_in_this_world`; 039's
  `a_transient_dungeons_tags_need_the_owner_inside_and_end_with_the_instance` and
  `owned_world_round_trips_without_a_transient_dungeons_tag_ops`; 057's
  `a_transient_dungeons_points_are_not_saved` and its
  `scene_progress` tests for `set_point_hidden`, `lock_point`, `unfreeze_group_limit` and their
  saved sets. In-game: on the file entries in `crates/open-shen-script/INDEX.md`.

### M6 uid and entity getters (`fns/player.rs`)

As official 3.4 `script_lib.cpp` writes each. Every id getter is official's `uint32_t`, 0 on any
miss (`OrZero`), not the catalogue's -1. "In the scene" is official `Scene::findPlayer`: a player
whose `ScenePresence` is the frame's scene (`scene_player`). Entity ids are 003's neutral
`EntityId` value, read through `ScriptCx::scene_entity` and `InScene`.

| Name | Lua arguments | Reads | Returns |
|---|---|---|---|
| `GetAvatarEntityIdByUid` | `(uid)` | official `findOnlinePlayer` then `getCurAvatar`: world-scene's `current_avatar` of the player of `uid` in this world, any scene | its entity id; 0 for no such player or no current avatar |
| `GetTeamEntityIdByUid` | `(uid)` | the `TeamEntity` of the player of `uid` in the scene, `InScene` the frame's scene | its entity id; 0 otherwise |
| `GetUidByAvatarEntityId` | `(entity_id)` | official `SceneTeam::foreachAvatar`: an `OnField` avatar of the frame's scene with that id | its owner's uid; 0 otherwise |
| `GetUidByTeamEntityId`, `GetTeamUidByEntityId` | `(entity_id)` | official `Scene::foreachPlayer` and `getTeamEntity`: a `TeamEntity` of the frame's scene with that id whose owner is in the scene | the owner's uid; 0 otherwise |
| `CheckIsInMpMode` | `()` | official `Scene::isInMpMode`, the world's flag: `WorldState::mode` | true for `WorldMode::Multi` |
| `GetSurroundUidList` | `(config_id, radius)` | the own group's member of `config_id`, any kind, as `GetEntityIdByConfigId` (official `Group::findEntityByConfigId`), then each player in the scene whose current avatar is closer than `radius` to it | uids in `players_in_scene` order; `{}` with no group or member |

- `GetTeamUidByEntityId` is `Recovered` and bound to `GetUidByTeamEntityId`'s function, so it
  answers for a team entity only and 0 for an avatar. The binding rests on the name: its one live
  call (`ElemForce_Base.lua` `OnClientExecuteReq`; `Crucible.lua`'s sits in a block comment)
  passes the undefined global `entity_id`, a nil, which fails the argument read and answers 0.
- `CheckIsInMpMode` in a dungeon: official `DungeonScene::isInMpMode` also asks the dungeon's own
  scene team. A dungeon here is a scene of the entering world, whose mode carries co-op; a
  matched dungeon world is not built (037, 050), so the world flag is the whole answer.
- `GetSurroundUidList` compares the 3D distance (official `getDistance`) strictly below the
  integer `radius` as a float; a player with no current avatar is left out.
- Tests (`fns/player.rs`): `uid_and_entity_getters_map_avatars_and_team_entities_both_ways`
  (misses answer 0, the nil argument included),
  `the_team_entity_getters_need_the_player_in_the_frames_scene`,
  `check_is_in_mp_mode_follows_the_world_mode`,
  `get_surround_uid_list_lists_the_players_whose_avatar_is_within_the_radius`.

### Forces (`fns/force.rs`)

As official 3.4 `ScriptLib::UnlockForce` and `LockForce`, `(force_id)`: `Scene::unlockForce` or
`lockForce` on the frame's scene with its notify, 0 when the scene's unlocked force set changed,
-1 when it did not (a force unlocked twice, or locked while not unlocked) or with no scene or
owner. Unlike the quest exec's `PlayerSceneComp` path, no airflow config is checked.

- Official keeps one `unlock_info_.unlocked_force_set` per `Scene`. A player scene (official
  `isPlayerScene`: world and room, world-scene's `SceneKind::is_player_scene`) loads and saves it
  in the owner's `SceneBin`, so here it is the owner's 057 `ScenePoints::forces` for the frame's
  scene id, through `set_forces`; its `ForceChanged` reaches world-scene's `resend_unlock_facts`,
  which sends one notify per force to the scene.
- Any other scene (a dungeon, a home) starts empty and dies with its instance: world-scene's
  `InstanceForces` on the scene entity, through `unlock_instance_force` and
  `lock_instance_force`, which send `SceneForceUnlockNotify { force_id_list: [id], is_add: true }`
  or `SceneForceLockNotify { force_id_list: [id] }` to the scene's players.
- Restart: official `restartDungeon` (`DungeonRestartReq`, the die prompt's replay) enters a new
  `DungeonScene` with an empty set, while world-dungeon restarts in place on the same scene
  entity, so its `create` and `reset` call world-scene's `reset_instance_forces`: one
  `SceneForceLockNotify` per unlocked force to the scene, then the set is gone. Without it a
  relit domain 1001 monument answers -1 and its action stops before the quest progress.
- Entry: official `notifySceneAndHostData` runs `notifyAllUnlockedForce` for every entering
  player, so 041's burst row reads world-scene's `scene_forces`: `InstanceForces` for a scene
  that is not a player scene, the owner's `SceneUnlockFacts` otherwise. That full list leaves
  `is_add` unset, as official does.
- 7.2 ids: `SceneForceUnlockNotify` 20389 (`force_id_list` 15, `is_add` 14) and
  `SceneForceLockNotify` 8403 (`force_id_list` 14), as the maintainer-supplied 7.2 version dump
  and AstaPS's `PacketOpcodes.java` both have them.
- Tests (world-scene `area.rs`): `an_instance_force_unlocks_and_notifies_the_scene_once`,
  `an_instance_force_lock_removes_it_and_notifies_once`,
  `resetting_instance_forces_locks_each_and_empties_the_set`,
  `instance_forces_die_with_the_scene`, `scene_forces_read_the_owner_in_a_player_scene`;
  (`enter/burst.rs`) `a_dungeon_entry_burst_carries_the_instance_forces`; (world-dungeon
  `instance.rs`) `restart_locks_the_unlocked_forces`; (script `fns/force.rs`)
  `force_calls_move_the_owners_forces_in_a_player_scene`,
  `force_calls_move_the_instance_forces_in_a_dungeon`. In-game: domain 1001, its replay, and a
  big-world relog with a statue force.

### Level tag cooldown, face avatars and reminder follow-ups

The queued audit's three follow-ups (human, answers recorded under Open questions), each as
official 3.4 `script_lib.cpp` writes it.

`ChangeToTargetLevelTag(level_tag_id)` (core `fns/level_tag.rs`, beside the scene tag calls;
orchestrator ruling: core is right, as world-scene is a core dependency, the catalogue lists the
name as `CORE` and core already binds world-scene calls, so no new binding crate): official
`PlayerSceneComp::changeToTargetLevelTag(tag, is_check_cd = true)` on the scene's own player.

| Case, in official's order | Returns |
|---|---|
| no owner in this world (official `getOwnPlayer`) | -1 |
| no `LevelTagExcelConfigData` row, or one of a scene 039 refuses | -1 |
| the tag in 039's `current_level_tags` (a changed tag, or the initial tag of a subgroup not yet changed; official `getCurLevelTagIdVec`) | 564 (`LEVEL_TAG_ALREADY_EXIST`) |
| no 017 `LevelTagGroupsRow` lists the tag (official `findLevelTagGroupsExcelConfig` on its series) | -1 |
| in cooldown (below) | 563 (`LEVEL_TAG_SWITCH_IN_CD`, the 7.2 client's `RetLevelTagSwitchInCd`) |
| else 039's `change_level_tag` on the row's scene, then the cooldown is recorded | 0 |

The cooldown (`LevelTagCooldown`, a core resource, one per world as official keeps it on the
owner's `PlayerSceneComp::level_tag_info_`): `series_change` (series id to the Unix second of its
last scripted change), `record_change_time` and `record_change_count`. Official
`isLevelTagChangeInCD`: in cooldown while `record_change_time` is set, `now <=
record_change_time + 10` and `record_change_count > 4`, or while `now < series_change[series] +
change_cd`. After a change: `series_change[series] = now`; when `record_change_time` is 0 or
`now > record_change_time + 10`, `record_change_time = now` and `record_change_count = 0`; then
`record_change_count += 1`. Only the `is_check_cd` path writes these, so quest and console
changes leave them alone, and official `LevelTagBin` saves none of them, so they are not saved
here either. "Now" is `WallClock` seconds, official `TimeUtils::getNow`. 039's
`change_level_tag` removes only the current tag of the target's series subgroup, as official
(039, Scene and level tags).

`CreateMonsterFaceAvatar(param_table)` (`open-shen-script-world-gadget` `monster.rs`), as 049
designs it: `{entity_id, monsters, ranges, angle}`. -5 without a group or with no owner in this
world; -1 for a missing `entity_id` key or an id naming no entity of the frame's scene (0 is the
owner's current avatar); -3 for an `angle` missing or outside `(f32::EPSILON, 360]`; -2 for
`monsters` missing, not a list of ids or naming a config id the group script lacks; -3 for
`ranges` missing, not two numbers, or not growing by more than `f32::EPSILON`. Per id, in list
order: `angle_offset = rand(0, angle) - angle / 2`, `length = rand(near, far)` (`WorldRng`, both
`[low, high)`), `yaw = entity yaw + angle_offset + 180`, less 360 above 360; `rot = (0, yaw, 0)`,
`pos = (x - sin(yaw) * length, y, z - cos(yaw) * length)` from the entity's position. The
position must lie in an environment zone of the frame's scene (017's `EnvironmentZones::find`)
with the owner's level-1 area (039's `CurrentArea.level1`, 0 without one) and bit 8
(`ZONE_AMBUSH_MONSTER`); one miss is -4 with nothing spawned. Then each spawns as a script
monster with born type `RANDOM` (`MonsterBornType` 2); a spawn the group refuses (a live member
of that config id) is logged and skipped, and the call is 0.

The reminders (core `fns/client.rs`, the stateless client notifies):

- `RevokePlayerShowTemplateReminder(reminder_id, param_table)`:
  `ShowTemplateReminderNotify { template_reminder_id, is_revoke: true }`. Official reads
  `uid_vec` with `getTableValue`, whose miss leaves the list empty: an absent key (every 7.2
  call passes a bare `{uid}` list, so all of them) or an empty list goes to the whole scene; a
  present `uid_vec` that is not a list of uids is -1; else one send per listed uid in the scene,
  others logged and skipped. 0 otherwise. The 7.2 client closes the reminder on `is_revoke`
  (009, field 15).
- `StopReminder(reminder_id)` and `SetLimitOptimization(uid, is_active)`: bound in
  `fns/client.rs` with nothing sent, on the assumed answer to Open questions (2026-11-30):
  `StopReminder` is 0, `SetLimitOptimization` -1 for a uid not in the scene, else 0. Official
  sends `StopReminderNotify { reminder_id }` to the scene and `SetLimitOptimizationNotify {
  is_active }` to the uid in the scene (-1 without one). From the 7.2 client (009):
  `StopReminderNotify` is mapped to 4838 on the maintainer's 2026-11-21 ruling, but the 7.2
  handler of 4838 shows a reminder, the opposite of stopping one, so `StopReminder` must not send
  it to a 7.2 client until 009's open question on 4838 is settled. The
  `SetLimitOptimizationNotify` one, picked by shape alone, is unconfirmed: 7.0 sent it at command
  21715 with `is_active` at 10.
  Neither message has a 7.2 command at all (009, 11-29 entry), so nothing could carry either to
  a 7.2 client (Open questions).
  A bad argument answers -1, official's failure, through the bind failure path
  (`Ret::failure()`), not the catalogue fallback, which covers only unbound names.

Tests, each seen failing on a `todo!()` stub first:

- `fns/level_tag.rs`: `change_to_target_level_tag_changes_the_tag_and_answers_official_codes` (no
  row -1, an active tag 564, no series -1, a change 0 with `LevelTagDataNotify`);
  `an_initial_tag_is_already_active_and_records_no_cooldown` (a series' initial tag on a fresh
  world is 564, and the next change in the series is not in cooldown);
  `a_series_is_in_cooldown_for_its_change_cd_and_five_changes_in_ten_seconds_block_all` (the
  series cooldown ends after `change_cd`, a second series is free, and after five changes
  within 10 s a sixth is 563 until 10 s pass).
- `monster.rs`: `create_monster_face_avatar_places_each_monster_in_front_of_the_entity` (a
  gadget's entity id; each monster within `ranges` of it, facing it, born `RANDOM`);
  `entity_zero_places_the_monsters_in_front_of_the_owners_current_avatar` (entity 0 with an
  on-field current avatar, the case every 7.2 call takes);
  `create_monster_face_avatar_answers_official_codes` (-1, entity 0 included with no avatar on
  the field, -2, -3 and -4 with nothing spawned).
- `fns/client.rs`: `revoke_template_reminder_goes_to_the_scene_or_the_listed_uids` (a bare list
  and no table reach the scene, a `uid_vec` reaches each listed uid in the scene with
  `is_revoke`, a `uid_vec` of strings is -1).
- 017's loader tests below.
- In-game, on the file entries: the level tag change of quest 7217746 in
  `crates/open-shen-script/INDEX.md`, the Vanarana dream stone and the Golden Apple drum portal
  there (`GetCurrentLevelTagVec`, `ChangeToTargetLevelTagWithParamTable`), the revoked reminder there, and a face avatar spawn in
  `crates/open-shen-script-world-gadget/INDEX.md`.

### M7 dungeon bindings (`open-shen-script-world-dungeon`, `dungeon.rs`)

The binding crate for world-dungeon (050), shaped as the others: `PLUGIN` (`script-world-dungeon`)
adds the core's and `open_shen_world_dungeon::PLUGIN`, and `init_world` pushes its installer.
"A dungeon scene" is the frame's scene carrying 050's `DungeonScene` (official
`dynamic_pointer_cast<DungeonScene>` on the context's scene).

| Name | Lua arguments | Calls | Returns |
|---|---|---|---|
| `CauseDungeonSuccess` | `()` | 050's `settle(world, scene, DungeonOutcome::Success)` | 0; -1 outside a dungeon scene |
| `CauseDungeonFail` | `()` | 050's `settle(world, scene, DungeonOutcome::Fail(FailReason::Script))` | 0; -1 outside a dungeon scene |
| `GetDungeonId` | `()` | the scene's `DungeonScene.def.id` | the dungeon id; 0 outside a dungeon scene (`OrZero`) |
| `ActivateDungeonCheckPoint` | `(point_id)` | 050's `activate_check_point` | 0, and 0 outside a dungeon scene; -1 on a refusal |
| `GetDungeonTransaction` | `()` | `DungeonScene.transaction` | the string; `""` outside a dungeon scene |
| `GetDungeonTeamPlayerNum` | `()` | `DungeonScene.team` size | the count; 0 outside a dungeon scene (`OrZero`) |
| `EnterPersistentDungeon` | `(uid, dungeon_id, {pos, rot})` | 057's `dungeon_records::check_enter`, then 050's `enter` with `arrival` | 0, or the entry's retcode; -1 on a pre-check |
| `GetOpeningDungeonListByRosterId` | `(roster_id)` | 057's `dungeon_records::roster_dungeons` | the ids ascending; `{}` |
| `TowerCountTimeStatus` | `(is_stop)` | 050's `tower::count_time` | 0, and 0 outside a dungeon scene; -1 on a refusal |
| `TowerMirrorTeamSetUp` | `(tower_team_id)` | 050's `tower::set_up_team` | 0; -1 on a refusal |

- An instance already settled answers 0 and changes nothing: official logs "dungeon is already
  finished" and still returns 0, and 050's `settle` ignores a second call past `Running`.
- A call while the instance is still `Created` (before the first arrival) answers 0 and settles
  nothing, since 050's `settle` takes only `Running`; official settles from any unsettled state
  (agent, an open 050 task).
- `GetDungeonId` is `Reference` (AstaPS only, never called by the 7.1-era scripts); its 0 outside
  a dungeon is AstaPS's (agent).
- The later seven, each checked against official 3.4 `script_lib.cpp`:
  - `ActivateDungeonCheckPoint` (62 calls): 0 outside a dungeon scene (official logs and returns
    0), else 050's `activate_check_point`, -1 on its `Err`.
  - `GetDungeonTransaction` (11 calls, each into `MarkGroupLuaAction`).
  - `GetDungeonTeamPlayerNum`: the entry team, not the live player list. No 7.2 call.
  - `EnterPersistentDungeon` (1 call): -1 when the uid is not in the frame's scene or is in a
    transfer, the dungeon has no row or its scene is not `SCENE_SUB_TYPE_PERSISTENT_DUNGEON`, or
    the table has no whole `pos`; a missing `rot` is zero. Then official runs the whole
    `enterDungeon` from the frame's scene with point 0: 057's player check, then 050's `enter`
    for that player alone with `arrival`, returning the refusal's retcode. The one 7.2 call passes
    the selected option as the uid and dungeon 0, so it always answers -1.
  - `GetOpeningDungeonListByRosterId` (1 call): -1's `{}` without the world owner in the world;
    else official `getDungeonSetByRosterID` over `DungeonRosterConfigData` (017) and the wall
    clock in `DailyRules`' zone.
  - `TowerCountTimeStatus` (34 calls): 0 outside a dungeon scene, else `count_time`.
  - `TowerMirrorTeamSetUp` (234 calls, all team 2): -1 without the world owner in the world, else
    `set_up_team` on the frame's scene.
- Tests (`dungeon.rs`, through Lua on a world from the real plugins, a `DungeonScene` on the
  group's scene): `cause_dungeon_success_and_fail_are_minus_one_outside_a_dungeon_scene`,
  `cause_dungeon_success_settles_a_running_instance_once` (a second call and a later fail answer
  0 and leave `Settled(Success)`, one `DungeonSettled`),
  `cause_dungeon_fail_settles_a_running_instance_as_a_script_fail`,
  `cause_dungeon_success_settles_a_created_instance_once`,
  `get_dungeon_id_reads_the_scenes_instance_and_0_elsewhere`;
  `activate_dungeon_check_point_answers_0_off_a_dungeon_and_minus_1_for_a_bad_point`,
  `activate_dungeon_check_point_activates_a_way_point_once_and_a_slip_point`,
  `get_dungeon_transaction_and_team_player_num_read_the_instance`,
  `enter_persistent_dungeon_refuses_with_minus_1_before_entering`,
  `enter_persistent_dungeon_answers_the_entry_retcode`,
  `enter_persistent_dungeon_answers_0_and_lands_at_the_given_place`,
  `get_opening_dungeon_list_by_roster_id_reads_the_week_pool`,
  `tower_count_time_status_answers_0_off_a_dungeon_and_minus_1_when_refused`,
  `tower_mirror_team_set_up_is_minus_1_off_a_tower_level`,
  `tower_mirror_team_set_up_answers_0_for_a_chosen_team`.
- The facade feature `script-world-dungeon` (022, in `all-scripts`) turns on the game's feature of
  the same name, which registers this `PLUGIN` after `script-world-gadget` in `stock_plugins`
  (030).
- In-game, on `dungeon.rs`'s entry in the crate's `INDEX.md`: dungeon 1336's success on its boss
  kill (group 220368001) and dungeon 1111's fail (group 220035005).

### M8 play bindings (`open-shen-script-world-play`, `gallery.rs`, `seal.rs`)

The binding crate for world-play (051), shaped as the dungeon one: `PLUGIN` (`script-world-play`)
adds the core's and `open_shen_world_play::PLUGIN`. Every gallery call finds its gallery by id in
the frame's scene (official `SceneGalleryComp::findGallery` on the context's scene, 051's
`gallery::find`); each is checked against official 3.4 `script_lib.cpp`.

| Name | Lua arguments | Calls | Returns |
|---|---|---|---|
| `StartGallery` | `(gallery_id)` | `gallery::start` on the frame's scene | 0; -1 on any refusal |
| `StopGallery` | `(gallery_id, is_fail)` | `gallery::stop`, reason `LuaFail` or `LuaSuccess`, interrupt `is_fail` | 0; -1 without the gallery |
| `StopGalleryByReason` | `(gallery_id, reason)` | `gallery::stop`, interrupt `reason != LuaSuccess` | 0; -1 without the gallery or for a code past the enum |
| `IsGalleryStart` | `(gallery_id)` | the gallery's stage, a prepare included (`isStart`) | `true`; `false` without it |
| `InitGalleryProgressScore` | `(key, gallery_id, {stages}, ui_form, progress_type)` | `gallery::init_progress`, init 0 | 0; -1 |
| `InitGalleryProgressWithScore` | `(key, gallery_id, {stages}, init_score, ui_form, progress_type)` | `gallery::init_progress` | 0; -1 |
| `AddGalleryProgressScore` | `(key, gallery_id, delta)` | `gallery::add_progress_score` | 0; -1 |
| `SetGalleryProgressScore` | `(key, gallery_id, score)` | `gallery::set_progress_score` | 0; -1 |
| `GetGalleryProgressScore` | `(key, gallery_id)` | the progress value | the value; 0 on any miss (`OrZero`) |
| `SetGalleryRevivePoint` | `(gallery_id, group_id, config_id)` | `gallery::set_revive_point` | 0; -1 |
| `UpdatePlayerGalleryScore` | `(gallery_id, {key = value, ...})` | `gallery::update_player_score` | 0; -1 |
| `GetGalleryUidList` | `(gallery_id)` | `Gallery::players` | the uids; `{}` |
| `GetGalleryTransaction` | `(gallery_id)` | `Gallery::transaction` | the string; `""` |
| `StartSealBattle` | `(config_id, {battle_type, radius, ...})` | `seal::start` | 0; -1 |
| `SetPlayerStartGallery` | `(gallery_id, {uid, ...})` | `gallery::start_for` with the uids as a set | 0; -1 for a home scene, a non-integer entry, more than four uids or any refusal |
| `SetHandballGalleryBallPosAndRot` | `(gallery_id, {x, y, z}, {x, y, z})` | `handball::set_ball` | 0; -1 without a running handball gallery or an axis |
| `GetCoinCollectGalleryPlayerSkillInfo` | `(uid, gallery_id)` | the coin collect gallery's choice for `uid`, then its `CoinCollectSkillExcelConfigData` row | `{skill_no, recharge_speed_faster, collect_range_bigger}`, the flags 0 or 1; `{}` on any miss |
| `InstableSprayRandomBuffs` | `(gallery_id, stage)` | an instable spray gallery of the scene, then 051's `instable_spray::do_buff_gacha` | the rolled buff ids; `{}` without the gallery or where official's roll fails (WLD-343) |
| `InstableSprayGetSGVByBuffId` | `(buff_id)` | the `InstableSprayBuffExcelConfigData` row's `sgv` | the key; `""` without the row |

- A stage table entry that is not an unsigned integer is -1, as official
  `getTableValueAsVector<unsigned int>`. `progress_type` goes through 051's `ScoreType::from_code`.
- `UpdatePlayerGalleryScore` hands the kind every string key with a whole number value (an
  integer, or a float with no fraction, as official `getTableValue<unsigned int>`) as 051's
  `ScoreUpdate`; other entries are skipped (agent: the kinds read the keys they know, official
  `getTableValue` per key). A kind without a score update, or a gallery not started, is -1.
  Official also passes `context.uid` to the kind's `updatePlayerScore`; 051's `ScoreUpdate` has
  no uid, an open 051 task for the first kind that reads it (the luminance stone reads `uid` from
  the table).
- `StartSealBattle`: the gadget is a member of the frame's own group (official
  `Group::findEntityByConfigId<Gadget>`), the starter the frame's `uid` (official
  `findOnlinePlayer(context.uid)`, so no uid is -1). Official `SealBattleBase::createBattle`:
  `battle_type` reads 0 (keep alive) when missing; keep alive needs `radius`, `max_progress`,
  `in_add`, `out_sub` and `fail_time`, kill monster `radius`, `max_progress`, `kill_time` and
  `monster_group_id`, every one an unsigned integer, else -1; energy charge (2) reaches 051's
  refusal (-1, an agent pick of 051); any other type is -1.
- Batch 5 (`gallery.rs`, `kinds.rs`), read against official `script_lib.cpp`:
  `SetPlayerStartGallery` refuses a home scene, then reads the table as official
  `getTableValueAsSet<unsigned int>` (a repeated uid counts once, a non-integer entry is -1), then
  more than four uids, before 051's `start_for`. `SetHandballGalleryBallPosAndRot` finds the
  gallery, needs it running and a handball kind, then reads `x`, `y` and `z` of both tables as
  floats (any missing axis is -1). `GetCoinCollectGalleryPlayerSkillInfo` and
  `InstableSprayRandomBuffs` find the gallery by kind (official `findGallery<T>`);
  `InstableSprayRandomBuffs` reads `stage` only into official's log, so the binding ignores it.
  `InstableSprayGetSGVByBuffId` needs no scene. Catalogue: `SetPlayerStartGallery` and
  `SetHandballGalleryBallPosAndRot` fall back to -1 (official's failure), the two instable spray
  names move from `STUB` to `PLAY`.
- Not bound, each a stub until its provider exists (the gallery ability group calls are bound
  since batch 8): the kind calls of kinds 051 has no module for (hide and seek, char
  amusement, fleur fair, ...), multistage, gadget play and scene play battles.
  `StartHomeGallery` is bound since 052's home galleries (`open-shen-script-world-home`).
- Tests (`gallery.rs` and `seal.rs`, through Lua on a world from the real plugins, a control
  group holding a seal gadget and a revive point, the owner standing in the scene):
  `start_gallery_starts_a_row_of_the_frames_scene_once`,
  `stop_gallery_passes_is_fail_as_the_interrupt_flag`,
  `stop_gallery_by_reason_refuses_a_code_past_the_enum`,
  `every_gallery_call_on_a_missing_gallery_answers_its_failure`,
  `gallery_progress_inits_adds_sets_and_reads_by_key`,
  `a_stage_table_with_a_non_integer_entry_is_minus_one`,
  `gallery_uid_list_and_transaction_read_the_running_gallery`,
  `set_gallery_revive_point_needs_a_point_of_the_loaded_group`,
  `update_player_gallery_score_reaches_the_kind_and_refuses_a_kind_without_scores`,
  `update_player_gallery_score_takes_whole_floats_as_integers`,
  `set_player_start_gallery_starts_for_the_listed_uids_up_to_four`,
  `set_player_start_gallery_refuses_a_non_integer_uid`;
  `set_handball_gallery_ball_pos_and_rot_places_the_ball_of_a_running_handball_gallery`,
  `set_handball_gallery_ball_pos_and_rot_refuses_another_kind_or_a_missing_axis`,
  `get_coin_collect_gallery_player_skill_info_reads_the_choice_and_its_skill_row`,
  `instable_spray_random_buffs_is_empty_without_the_gacha_table`,
  `instable_spray_get_sgv_by_buff_id_reads_the_buff_row`;
  `start_seal_battle_starts_a_kill_monster_battle_on_the_own_groups_seal`,
  `start_seal_battle_reads_a_missing_battle_type_as_keep_alive`,
  `start_seal_battle_refuses_a_missing_field_a_non_seal_and_no_uid`.
- In-game, on the files' entries in the crate's `INDEX.md`: the seal of group 133001106 (scene 3)
  and gallery 9001 of group 133217160 (scene 3, quest 72210): the server sends
  `GalleryStartNotify` and `GalleryStopNotify` for 9001, with no "is not bound" line. Batch 5
  adds the 9001 target marker on gadget 160001 (`kinds.rs`), which waits on the group reaching
  suite 2: no 7.2 quest data refreshes it there. `SetPlayerStartGallery`, coin collect and
  instable spray callers are activity groups and dungeons only, so they get no check.

### M8 exploration bindings (`open-shen-script-feature-exploration`, `blossom.rs`, `hunting.rs`, `owner.rs`)

The binding crate for feature-exploration (069). Its `PLUGIN` (`script-feature-exploration`) adds
the core's and `open_shen_feature_exploration::PLUGIN`. Every function acts on the scene owner's
records (official `Scene::getOwnPlayer` and `Group::getOwnerPlayer`, both the frame's
`owner_uid` here), -1 (or 0 where official returns 0) when the owner is not in this world.

Blossoms (`blossom.rs`): the group is `group_id` through `Scene::findGroup`
(`load_group_or_own`, 0 the frame's group), as official.

| Name | Lua arguments | Calls | Returns |
|---|---|---|---|
| `GetBlossomScheduleStateByGroupId` | `(group_id)` | `blossom::schedule_state` | the state; 0 on any miss (`OrZero`) |
| `GetBlossomRefreshTypeByGroupId` | `(group_id)` | `blossom::refresh_type` | the code; 0 on any miss (`OrZero`) |
| `SetBlossomScheduleStateByGroupId` | `(group_id, state)` | `blossom::set_schedule_state`, then the schedule notify | 0; -1 |
| `AddBlossomScheduleProgressByGroupId` | `(group_id)` | `blossom::add_progress`, the schedule notify, then `EVENT_BLOSSOM_PROGRESS_FINISH` at the total | 0; -1 |
| `RefreshBlossomDropRewardByGroupId` | `(group_id)` | whether the group has a live camp (`schedule_state`) | 0; -1 |
| `RefreshBlossomGroup` | `{group_id, suite, exclude_prev, is_delay_unload, ...}` | `blossom::refresh_camp`; on `RefreshGroup` the core's `RefreshGroup` with the same table, then `blossom::next_round` | 0; -1 |
| `CreateBlossomChestByGroupId` | `(group_id, config_id)` | `blossom::chest_plan`, world-gadget's `blossom_chest::create` for every player in the world, then `BlossomChestCreateNotify` to the group's viewers | 0; -1 |

- The schedule notify is official `broadcastBlossomScheduleInfo`:
  `WorldOwnerBlossomScheduleInfoNotify` with `blossom::schedule_info` to the group's viewers
  (046's `GroupViewers`, official `Group::notifyAllPlayer`).
- `EVENT_BLOSSOM_PROGRESS_FINISH` goes to the group: `param1` the refresh id, `param2` the camp
  id, `param3` the round, `uid` the owner. Official `tryGrantBagReward` (`TO_BAG` rewards) is
  069's open task.
- `RefreshBlossomGroup` reads `is_delay_unload` (false when missing) and answers 0 after a move;
  official runs `ScriptLib::RefreshGroup` on the same table, so the core exports its
  `refresh_group` binding for this one caller.

Bounties (`hunting.rs`): the group is the frame's own (official `getGroupPtr`).

| Name | Lua arguments | Calls | Returns |
|---|---|---|---|
| `RefreshHuntingClueGroup` | `()` | `hunting::clue_spawns` on the group's script points, then each spawn: a monster as a script monster at its point (`spawn_member_with_values`, level, affixes, `pose_id`), a gather as a gadget of the gather row's gadget id with `point_type` the gather id, seen by the owner alone (official `only_vision_uid`) | 0, and 0 with no chase begun; -1 for a refusal or a clue gather without a gather row |
| `GetHuntingMonsterExtraSuiteIndexVec` | `()` | `hunting::extra_suites` | the suite list; `{}` on any miss |

- Official never checks `createMonster` or `createGatherGadget`: a failed spawn is logged and
  skipped, and the call still answers 0. Only a missing excel row is -1.
- The clue gather spawns in range and then turns owner-only (world-scene's `set_visibility`), so
  another co-op player in range sees one appear and its miss.
- Tests (`blossom.rs` and `hunting.rs`, the same harness with hunting rows, an `OngoingHunt` set
  on the owner and points on group 7):
  `create_blossom_chest_is_minus_one_before_the_camp_finishes_then_creates_the_chest`,
  `refresh_hunting_clue_group_is_0_without_a_begun_chase_and_minus_one_on_another_group`,
  `refresh_hunting_clue_group_spawns_the_clue_monsters_on_the_group_points`,
  `refresh_hunting_clue_group_spawns_the_clue_gather`,
  `refresh_hunting_clue_group_spawns_past_a_failed_spawn_and_answers_0`,
  `get_hunting_monster_extra_suite_index_vec_lists_the_bounty_suites_on_the_final_group`.

Owner records (`owner.rs`):

| Name | Lua arguments | Calls | Returns |
|---|---|---|---|
| `GetHostCityLevel` | `(scene_id, city_id)` | `city::level`; `scene_id` only logged, as official `findCity(city_id)` | the level; -1 without the city |
| `GetOfferingLevel` | `(offering_id)` | `offering::level` | the level; 0 on any miss (`OrZero`) |
| `GetAranaraCollectableCountByTypeAndState` | `(collection_type, state)` | `aranara::count` | the count; -1 without the owner |
| `RecieveAllAranaraCollectionByType` | `(group_id, collection_type)` | `aranara::receive_all`, then `EVENT_ARANARA_COLLECTION_COLLECTED` | 0; -1 |

- `RecieveAllAranaraCollectionByType` finds `group_id` as official `getActiveGroup`: active and
  never loaded, and 0 is no group (official passes the id on unchanged). The event goes to that
  group with `param1` the type, `param2` the number collected and `uid` the frame's uid, raised
  whether or not anything changed, as official.
- Official logs an invalid collection type or state and carries on; so do these, with a
  throttled `warn!` (a type is invalid here when no row has it, a state when past `FINISHED`).
- Catalogue: `GetHostCityLevel` and `GetOfferingLevel` move from `stub only` to this crate, and
  `GetHuntingMonsterExtraSuiteIndexVec` names it too, for the open hunting task below. The
  `OrZero` getters (`GetBlossomScheduleStateByGroupId`, `GetBlossomRefreshTypeByGroupId`,
  `GetOfferingLevel`, and `GetGalleryProgressScore` of the play crate) fall back to 0,
  official's failure value, when their crate is not compiled in.
- Tests (`blossom.rs` and `owner.rs`, through Lua on a world from the real plugins, the owner
  entered into the scene and viewing group 7, a camp of group 7 set on the owner's `Blossoms`;
  the schedule notify is asserted to reach the owner):
  `blossom_reads_answer_the_owners_camp_and_0_for_a_group_without_one`,
  `set_blossom_schedule_state_sets_the_camp_and_sends_the_schedule`,
  `add_blossom_schedule_progress_raises_progress_finish_at_the_total`,
  `add_blossom_schedule_progress_outside_the_in_progress_state_is_minus_one`,
  `refresh_blossom_group_refreshes_the_group_and_starts_the_next_round`,
  `refresh_blossom_drop_reward_and_refresh_group_are_minus_one_without_a_camp`;
  `get_host_city_level_reads_the_owners_city_and_minus_one_without_it`,
  `get_offering_level_reads_the_owners_offering_and_0_without_a_record`,
  `aranara_count_reads_the_owners_states`,
  `recieve_all_aranara_collects_and_raises_the_collected_event_on_an_active_group`.
- In-game, on the files' entries in the crate's `INDEX.md`: the Mondstadt blossom camp of group
  133001375 (scene 3), the Aranara mailbox of group 133301087 (scene 3, `V3_0/AranaraCollection`)
  and the offering-level gadget of group 133008191 (scene 3).

### Player vision, sub-entity, giving and wave bindings

Each follows official 3.4 `script_lib.cpp`; failures are -1 unless said.

- `ForbidPlayerRegionVision(context, uid)` and `RevertPlayerRegionVision(context, uid)`
  (`fns/vision.rs`): `uid`'s view in the frame's scene (official `findPlayerViewMgr`, -1 for a
  player not in it), then 040's `set_region_group_vision` off or on, 0. Off keeps the region
  sets out of the final set while they go on being tracked; on puts them back (official
  `setRegionGroupVisionActive` and `calcFinalGroupVisionTypeSet`). A goto keeps the switch
  (official `resetPlayerViewMgr` leaves it), a new scene drops it (official builds a new
  `PlayerViewMgr` in `setCurScene`).
- `AssignPlayerUidOpNotify(context, params)` (`fns/client.rs`): -1 without a group; official
  reads `param_index`, `param_list`, `param_uid_list`, `duration` and `target_uid_list` in one
  `getTableValue`, so a missing key is -1 (a non-table list reads empty, as the template
  reminders); `NormalUidOpNotify` to each target uid in the scene, 0.
- `DelAllSubEntityByOriginOwnerConfigId(context, config_id)` (`fns/entity.rs`): -1 without a
  group, else 046's `del_sub_entities` on the own group and 0. A member of a group whose block
  entry sets `force_clean_sub_entity` (019 reads it) is its own origin owner; a groupless gadget
  spawned with an owner (048's `spawn_gadget` and client gadgets) takes the owner's origin as
  `OriginOwner`. The delete despawns, with `VISION_MISS`, every live entity holding that origin
  (official `Scene::delEntity` with the miss context), nothing in a group without the flag.
  A sub-entity joining an origin that already holds more than 100 clears that origin first
  (official `addSubEntityIdToOriginOwnerMap`); monster summons take no origin since nothing
  spawns them yet (049).
- `ActiveGadgetItemGiving(context, giving_id, group_id, config_id)`
  (`open-shen-script-player-quest`): the scene owner (official `getOwnPlayer`), a gadget
  `config_id` in group `group_id`'s block script of any scene (official
  `LuaConfigMgr::findGadgetScriptConfig`, 046's `block_group_script`), then 060's
  `activate_gadget`: 0, or -1 for an unknown giving, a finished one-off or materials not yet
  taken back. The hand-in raises `EVENT_GADGET_GIVING_FINISHED` on the group (060's
  `GadgetGivingChanged`, under "M8 world record bindings").
- `CreateGadgetWave(context, config_id, suite_index, offset_y, bunding_box_size, gadget_size)`
  (`open-shen-script-world-gadget`): -1 without a group, for a box or size missing an axis, no
  own gadget at `config_id`, no suite, more than 80 suite gadgets, an axis under `FLT_EPSILON`,
  an empty grid axis or more gadgets than cells. Then each suite gadget is killed if alive
  (`KillIfAlive`, official `subCurHpToZero`) and created again at 048's `wave_layout` cell, in
  ascending config order, with the centre gadget's rotation; a failed create only logs. One still
  in the group or a dead one-off is not created again
  (official `createGadget`). `offset_y` is official's `uint32_t` read back signed, so a negative
  offset lowers the wave. 0.
- Left as stubs: `TrySetPlayerEyePoint` and `EnterCurve` (post-3.4, `Unrecovered`: no official
  body, and the 7.2 call sites leave the int and list arguments of the first and the curve
  arguments of the second open). `GetGatherConfigIdList` is built since (WLD-203, under the
  gadget controller bindings).
### M8 activity bindings (`open-shen-script-feature-activity`, `activity.rs`)

The binding crate for feature-activity (062), created by this batch; later activity batches add
their modules to it. Its `PLUGIN` (`script-feature-activity`) adds the core's and
`open_shen_feature_activity::PLUGIN`. Each function matches official 3.4 `script_lib.cpp`:

| Name | Lua arguments | Calls | Returns |
|---|---|---|---|
| `GetActivityOpenAndCloseTimeByScheduleId` | `(schedule_id)` | `ActivityCalendar::schedule` | `{begin, end}` in Unix seconds; `{0, 0}` without the schedule |
| `GetActivityDayIndexByScheduleId` | `(schedule_id)` | `calendar::schedule_day_index` | the reset day since the begin, from 1; 0 before the begin or without the schedule (`OrZero`) |
| `TryRecordActivityPushTips` | `(push_tips_id)` | `push_tips::record` for the scene owner | 0; -1 |
| `GetTreasureSeelieDayByGroupId` | `(group_id)` | the `TreasureSeelieRegionExcelConfigData` row whose chest group is `group_id` (0 the frame's) | its `openDay`; -1 without one |

- The schedule reads stand in for official `findNewActivityScheduleExcelConfig`, a server-only
  table (079 "Activity schedules and conditions"), with 062's calendar copy: an operator entry
  of that schedule id, open, ended or still to come. Without an entry the window is `{0, 0}`
  (agent pick, pending human review): official held past rows for the schedules 7.2 scripts
  name, so those scripts index both times unchecked and take the closed branch; official's
  missing row answer, `{}`, would raise a Lua error there (group 133102769's Oceanid fight).
  The day index is 0 without an entry, as official answers for a begin of 0; otherwise it is
  official `getTimeDay(now) - getTimeDay(begin) + 1` with 054's `DailyRules` (reset hour and
  time zone) for `getTimeOffsetSec` and `gmtoff`, so it counts
  reset boundaries crossed since the begin, plus one. Official does not stop at the end.
- `TryRecordActivityPushTips` is official `PlayerActivityComp::tryRecordActivityPushTips` on the
  scene owner (`Scene::getOwnPlayer`): -1 for an unknown push tips id, an activity not opening,
  or an id already recorded; else 0 after the owner hears the activity's new info (062).
- `GetTreasureSeelieDayByGroupId` reads `chestGroupId`, scrambled in 7.2 and read through an
  alias (017). Official walks an unordered map, so of two rows on one group it may answer
  either; here the lowest id wins. The 7.2 table has one row per group.
- Catalogue: `TryRecordActivityPushTips` and `GetTreasureSeelieDayByGroupId` move from
  `stub only` to this crate; `GetActivityDayIndexByScheduleId` falls back to 0 and
  `TryRecordActivityPushTips` to -1, official's failure values, when the crate is compiled out.
- Tests (`activity.rs`, through Lua on a world from the real plugins, the owner restored, group 7
  loaded, a calendar with one `SUMMER_TIME_2_8` schedule, one push tip and one seelie region on
  group 7):
  `open_and_close_time_answers_the_window_in_seconds_and_0_0_without_the_schedule`,
  `day_index_counts_reset_days_from_the_begin_and_0_before_it_or_without_the_schedule`,
  `try_record_activity_push_tips_answers_0_once_and_minus_one_after`,
  `try_record_activity_push_tips_is_minus_one_for_an_unknown_tip_or_a_closed_activity`,
  `treasure_seelie_day_reads_the_row_of_the_group_and_minus_one_for_another`.
- In-game, on `activity.rs` in the crate's `INDEX.md`: the Oceanid fight of group 133102769
  (scene 3) under schedule 5020001, the scene 9 push tip region of group 199001071 under a
  `SUMMER_TIME_2_8` schedule, and a treasure seelie region group (waits on its dynamic group
  loading).
### M8 activity world event bindings (`open-shen-script-feature-activity`, `expedition.rs`, `activity.rs`)

Four names over 062's expedition kind and the scene owner. Each matches official 3.4
`script_lib.cpp`:

| Name | Lua arguments | Calls | Returns |
|---|---|---|---|
| `ExpeditionChallengeEnterRegion` | `(is_puzzle_finished)` | the frame's group, its owner (official `Group::getOwnerPlayer`, the scene owner here), `opening_expedition`, `enter_region` | 0; -1 without the group, the owner or an opening expedition |
| `FinishExpeditionChallenge` | `()` | the same lookups, `finish_challenge` | 0; -1 as above or when the finish is refused |
| `UnlockFloatSignal` | `(group_id, config_id)` | the scene owner (official `Group::getOwnerPlayer`), then 062's `summer_time::unlock_float_signal` (official `SummerTimeActivity::unlockFloatSignal`, ordered by official 3.4's `relative_order`) | 0; -1 without the owner or when 062 refuses |
| `TreasureSeelieCollectOrbsNotify` | `(current_num, total_num)` | the scene owner (official `Scene::getOwnPlayer`), then a `debug!` line: official sends it `TreasureSeelieCollectOrbsNotify` | nothing (official `void`); only logs without the owner |

- The expedition calls read the group from the frame (`ScriptContext::getGroupPtr`): a frame with
  no group, or one not loaded, is -1. A challenge already finished, or a group no challenge
  row names, is still 0 for `ExpeditionChallengeEnterRegion`, as official only logs there.
- `UnlockFloatSignal` is official's `NEW_ACTIVITY_SUMMER_TIME` (1600, activity 2005, scene 4)
  play, not `SUMMER_TIME_2_8`. On a pack without `relative_order` (7.2 data alone) every signal
  is refused, so it answers official's failure value and records nothing (062).
- `ExpeditionChallengeEnterRegionNotify` has a base command but no 7.2 id: the server sends it
  and the 7.2 gate drops it with its warning until the id is recovered (009).
  `TreasureSeelieCollectOrbsNotify` and `ExpeditionChallengeFinishedNotify` have no base command
  at all, so nothing sends them; both wait on the protocol repository giving them one and on
  their 7.2 ids.
- The core's `bind.rs` gains `Ret` for `()`, the failure of a `void` binding.
- Catalogue: the four names move from `stub only` to this crate; `ExpeditionChallengeEnterRegion`,
  `FinishExpeditionChallenge` and `UnlockFloatSignal` fall back to -1 and
  `TreasureSeelieCollectOrbsNotify` stays `Nil`, official's failure values, when the crate is
  compiled out.
- Tests (`expedition.rs` and `activity.rs`, through Lua on the crate's harness with an
  `EXPEDITION` activity whose challenge 1 is on group 7):
  `enter_region_is_0_and_notifies_the_owner_while_the_expedition_opens`,
  `enter_region_and_finish_are_minus_one_without_an_opening_expedition`,
  `finish_expedition_challenge_is_0_once_and_minus_one_after`,
  `enter_region_stays_0_once_the_challenge_is_finished`,
  `unlock_float_signal_answers_minus_one`,
  `treasure_seelie_collect_orbs_notify_returns_nothing`. A group no challenge row names is
  covered by 062's `finishing_a_challenge_pays_its_reward_once`.
- In-game, on `expedition.rs` and `activity.rs` in the crate's `INDEX.md`: group 133209058's
  challenge under an `EXPEDITION` schedule; the float signal region of group 144004071 and the
  seelie orbs, both waiting on their dynamic groups.
### M8 widget bindings (`open-shen-script-feature-widget`, `widget.rs`)

The binding crate for feature-widget (072), shaped as the exploration one: `PLUGIN`
(`script-feature-widget`) adds the core's and `open_shen_feature_widget::PLUGIN`; the game's
`script-feature-widget` feature registers it right after `feature-widget`, and the facade's joins
`all-scripts`. Each function reads one player's widget records.

| Name | Lua arguments | Calls | Returns |
|---|---|---|---|
| `IsWidgetEquipped` | `(uid, material_id)` | official `Scene::findPlayer(uid)` (a player standing in the frame's scene), then its `WidgetSlots` quick-use slot (official `findSlotWidget(ActionPanel)` and `getMaterialId`) | whether the slot holds `material_id`; false for a player not in the scene |
| `SetWidgetClientDetectorCoolDown` | `(material_id, is_success)` | the scene owner (official `Scene::getOwnPlayer`), then `cooldown::set_detector_result` | 0; 5 (`NOT_FOUND_CONFIG`) when the material's widget is no client detector; -1 without the owner |
| `IsInWidgetCaptureMonsterMatchTags` | `(material_id, monster_id, capture_tag)` | the scene owner, then `capture::match_tags` | whether `capture_tag` is in the set; false without the owner |

- `set_detector_result` is official `setClientDetectorCoolDownResult`: the material's kind must
  be `ClientDetector` (official casts its config to `ConfigWidgetToyClintDetector`), then
  `start_and_notify` starts its `cdGroup` with the outcome and sends the group's
  `WidgetCoolDownNotify`, as official `updateWidgetGroupCoolDown`. Official's GM ignore-cd branch
  (a notify with end time 0, nothing recorded) is not built: no GM value exists here.
- `match_tags` is official `getWidgetCaptureMonsterMatchTagsSet`: empty unless the material's
  kind is `CaptureAnimal`, else the row's non-zero `captureTagArray` entries that the monster's
  capture tags (017's `MonsterTables::capture_tags`, official `getMonsterTagsSet`) also hold.
- 7.2 gaps, both waiting on 072's `$type` recovery: 220058's row and the three capture rows
  (220043, 220050, 220073) have no kind, so `SetWidgetClientDetectorCoolDown(220058, ..)` answers
  5 and `IsInWidgetCaptureMonsterMatchTags` is false for every 7.2 material. No 7.2 ability names
  a `SetToysCD_*` function, so what calls `Gadget/SetToysCD.lua` in 7.2 is unknown.
- Catalogue: `IsInWidgetCaptureMonsterMatchTags` moves from `stub only` to this crate.
- Tests (`widget.rs`, through Lua on a world from the real plugins, the owner and a guest
  restored, a hand-built widget, cooldown group and capture pack; the cooldown notify is asserted
  to reach the owner): `is_widget_equipped_reads_the_quick_use_slot_of_a_player_in_the_scene`,
  `set_widget_client_detector_cool_down_starts_the_group_and_notifies_the_owner`,
  `set_widget_client_detector_cool_down_is_5_for_a_widget_that_is_no_detector`,
  `is_in_widget_capture_monster_match_tags_needs_the_tag_on_the_widget_and_the_monster`,
  `owner_bindings_fail_without_the_scene_owner`.
- In-game, on `widget.rs`'s entry in the crate's `INDEX.md`: the Liyue detector's cooldown and a
  photo group's Kamera check, both unverified until seen.

### M8 gadget play bindings (`open-shen-script-world-gadget`, `play.rs`)

Official 3.4 `GadgetPlayComp` (051 owns it, 048 lists it). Every call goes through
`findGadgetComp<GadgetPlayComp>`, and official adds that component only to a gadget whose group
script entry carries a crucible config (`GadgetScriptConfig.crucible_config`, a non-empty
`progress_stage_vec`, in `EntityMgr::addGadgetComp`). The Lua key is `crucible_config =
{ duration, start_cd, progress_stage = { ... }, mp_play_id }` per AnimeGamesLua, but no 7.2 group
script gadget carries one and no source holds the per-gadget values, so no 7.2 gadget holds a
play (`079#gadget-play-configs`). Each name answers official's value for a gadget without the
component below; with one (world-gadget's `GadgetPlay`, 051 "Gadget plays") it runs the play:
0 on success, the read value for the getters, -1 for a refusal, and `GetGadgetPlayUidValue`
-1 for a value past the int32 range.

| Name | Lua arguments | Official answer without the component |
|---|---|---|
| `StartGadgetPlay` | `(group_id, config_id)` | -1 |
| `StopGadgetPlay` | `(group_id, config_id)` | -1 |
| `AddGadgetPlayProgress` | `(group_id, config_id, add_progress)` | -1 (also for `add_progress` 0) |
| `GetGadgetPlayProgress` | `(group_id, config_id)` | -1 |
| `GetGadgetPlayStage` | `(group_id, config_id)` | -1 |
| `GetGadgetPlayStageBeginProgress` | `(group_id, config_id)` | -1 |
| `GetGadgetPlayUidValue` | `(group_id, config_id, uid, key)` | 0 (`OrZero`) |
| `SetGadgetPlayUidValue` | `(group_id, config_id, uid, key, value)` | -1 |
| `GadgetPlayUidOp` | `(group_id, config_id, {uid}, op, param_str, {param})` | -1 (also for an empty or unreadable uid list) |

- `config_id` 0 is the context's own gadget, whatever `group_id` says, as official
  `findGadgetComp` does.
- A wrong argument answers the same value through `bind`. `ElemForce_Base.lua` passes
  `GadgetPlayUidOp` six arguments with a number as `param_str`; it is -1 either way.
- 7.2 callers are controllers only: `Crucible.lua` (gadget 70330024, placed by no 7.2 group),
  `ElemForce_Base.lua` (no `Server/GadgetController` row) and `BigAster.lua` (70900361, config
  413001 of the `dynamic_load` group 133001413, Aster 2001). `BigAster.lua` reads
  `GetGadgetPlayUidValue` 0 and its `GadgetPlayUidOp` "clear_energy" is -1, as official for a
  gadget without the component.
- `UploadCrucibleAbnormalPacket` and `UploadCrucibleSubmitPacket` are not bound: post-3.4, no
  reference binds them, and their only 7.2 call sites sit in Lua comments (the unknown-name
  stub answers 0 if one ever runs).
- Catalogue: the six `PLAY` rows move to this crate (`GADGET`), and the nine fall back to the
  answers above when the crate is compiled out.
- Tests (`play.rs`, through Lua on group 7 with a plain gadget 1):
  `every_gadget_play_name_is_bound_before_its_first_call`,
  `gadget_play_calls_answer_officials_failure_for_a_gadget_without_a_play`,
  `gadget_play_uid_op_is_minus_one_for_an_empty_uid_list_and_wrong_arguments`,
  `a_crucible_gadgets_play_starts_with_its_mp_play_runs_and_stops`,
  `adding_zero_progress_answers_minus_one_even_on_a_started_play`.
- In-game, on `play.rs`'s entry in the crate's `INDEX.md`: `BigAster.lua` on gadget 413001 once
  something loads group 133001413.
### M8 exhibition bindings (`open-shen-script-feature-activity`, `exhibition.rs`)

The eleven exhibition functions over 062's `exhibition.rs`, each matching official 3.4
`script_lib.cpp`. "Scene player" is official `Scene::findPlayer`: an online player whose
`ScenePresence` is the frame's scene. "Player" is official `getPlayerFromSceneOwnerOrThread`: any
player of this world by uid.

| Name | Lua arguments | Needs | Returns |
|---|---|---|---|
| `AddExhibitionReplaceableData`, `AddExhibitionAccumulableData` | `(uid, key, value)` | the frame's group, `uid` a scene player, the group a writer of the key | 0 after `add_by_key`; -1 for a missing group or player, a group that may not write the key, or a key with no id |
| `AddExhibitionReplaceableDataById`, `AddExhibitionAccumulableDataById` | `(uid, exhibition_id, value)` | the frame's group, the id's player (below) | 0 after `add`; -1 without them |
| `ClearExhibitionReplaceableData` | `(uid, key)` | as the key adds | 0 after `clear_replaceable_by_key`; -1 |
| `ClearExhibitionReplaceableDataById` | `(uid, exhibition_id)` | as the id adds | 0 after `clear_replaceable`; -1 |
| `ClearPermanentSeriesExhibitionData` | `(uid, series_id)` | `uid` a scene player | 0 after `clear_permanent_series`; -1 for a missing player or a refused series |
| `GetExhibitionReplaceableData`, `GetExhibitionAccumulableData` | `(uid, exhibition_id)` | `uid` a player | the field's value; 0 without the player or the value (`OrZero`) |
| `AddExhibitionReplaceableDataAfterSuccess`, `AddExhibitionAccumulableDataAfterSuccess` | `(uid, key, value, play_param)` | the frame's group id a writer of the key (no loaded group needed), the play `play_param` names | 0 once held; -1 otherwise |

- The id's player (official `getPlayerPtrByExhibitionId`): none for an id with no series row,
  the player for a permanent series, the scene player for any other.
- A writer of the key (official `checkLuaWriteExhibition` in `addReplaceableDataByLuaTrigger`,
  `clearReplaceableDataByLuaTrigger` and both `AfterSuccess` functions): 062's `check_lua_write`
  with the frame's group id and the `group_tag_list` of its static block entry in the frame's
  scene (019's `BlockGroupEntry` `group_tags`, loaded or not, as official
  `findGroupInfoConfig`; no entry has no tags). A key with no storage row is never writable;
  the id writes and clears and the reads are not checked, as official.
- The crate installs 062's `ExhibitionReads` (the player's dungeon: its `ScenePresence` scene's
  `DungeonScene`) and calls 062's `on_dungeon_entered` for each player world-dungeon's
  `DungeonStarted` lists (a new instance, or a restart in place, whose same-scene transfer
  raises no `EnteredScene`) and on world-scene's `EnteredScene` when the player stands in a
  dungeon (a player joining a running instance). The `EnteredScene` call runs after the groups
  load, official's before (062 "Exhibitions").
- `play_param` is `{play_type = ExhibitionPlayType.Challenge, challenge_index = i [, group_id =
  g]}` or `{play_type = ExhibitionPlayType.Gallery, gallery_id = g}`; a missing or non-number
  field, another play type, or a challenge (in `group_id`, else the frame's group) or gallery of
  the frame's scene that does not exist is -1. `group_id` names a loaded group only (official
  `Scene::findGroup`); an unloaded one is -1 and stays unloaded. The write is held in a
  `PendingExhibition` per play instance (`ExhibitionPlays`, a world resource keyed by scene,
  group, index and the running challenge's `trans_no`, or by scene, gallery id and the running
  gallery's entity), as official keeps it on the `Challenge` or `BaseGallery` object, so every
  run starts empty. `uid` is not checked, as official; a play already holding 1000 uids refuses
  any write with -1 (official `player_exhibition_data_map_` cap).
- The play's end, world-group's `ChallengeFinished` or world-play's `GallerySettled`, acts only
  on its own instance's entry (the event's `trans_no` or `gallery`), so a run begun by the end's
  own script handler keeps its writes. A challenge's end takes the whole entry; on success
  `PendingExhibition::flush` lands the writes of each of its `uids` whose player stands in the
  play's scene (official `Scene::findPlayer`). A gallery settles once per gallery player, all
  with the same result: a failed one drops the whole entry, a successful one flushes that
  player's writes alone (official `flushTemporaryData` over the gallery's `player_uid_set_`), the
  entry going once empty. Any other end drops them.
- A play's start (`ChallengeStarted`, `GalleryStarted`) drops the entries of earlier instances
  at the same place: a play that ended with no event (group unload, scene despawn, a stopped
  child) or a gallery's writes for uids outside its player set. Its own instance's writes stay:
  the start event carries the same tag, and every earlier end event is handled before it.
- The crate now depends on `open-shen-world-play` and `open-shen-world-scene`, but does not add
  world-play's plugin: without it no gallery exists, so a gallery play is -1.
- Catalogue: the eleven move from `stub only` to this crate. Failure values become official's:
  -1 for the adds and clears, 0 for the two reads.
- Tests (`exhibition.rs`, the same world as "M8 activity bindings" with world-play added, the
  owner standing in or leaving scene 3 on demand, a general gallery of scene 3 and a kill count
  challenge;
  the world-side ends are emitted by hand):
  `a_key_write_reaches_the_scene_player_and_reads_back_by_id`,
  `a_key_write_is_minus_one_for_an_unknown_key_or_a_player_outside_the_scene`,
  `clearing_a_key_zeroes_the_replaceable_value_only`,
  `an_id_write_needs_a_recovered_series_and_lands_only_while_it_is_active`,
  `clearing_a_permanent_series_is_0_and_any_other_series_minus_one`,
  `a_read_for_a_player_outside_the_world_is_0`,
  `after_success_writes_land_on_a_successful_gallery_settle_only`,
  `after_success_writes_land_on_a_successful_challenge_finish_only`,
  `a_play_start_after_a_held_write_keeps_it`,
  `a_held_uid_outside_the_play_scene_is_not_flushed`,
  `after_success_is_minus_one_for_a_bad_play_param_or_a_missing_play`,
  `a_run_begun_by_the_fail_handler_keeps_its_held_writes`,
  `a_play_ended_with_no_event_leaves_nothing_for_the_next_run`,
  `a_gallery_settle_flushes_only_the_settled_player`,
  `after_success_is_minus_one_once_the_play_holds_1000_uids`.
- In-game, on `exhibition.rs` in the crate's `INDEX.md`: the Sumeru nursery one-line puzzle of
  group 133301110 (scene 3) writing `Permanent_SumeruNurseryPlay_LevelCount` and reading 11601101
  back after a relog.
### M8 world record bindings (`fns/chain.rs`, `fns/scene.rs`, exploration's `fishing.rs`)

Batch 7 of the M8 plan, each checked against official 3.4 `script_lib.cpp`. Catalogue:
`GetChainLevel`, `SetChainLevel` and `SkipTeyvatTime` move from `stub only` to the core,
`StopFishing` to `open-shen-script-feature-exploration`, `GetGivingItemList` to
`open-shen-script-player-quest` (beside `ActiveGadgetItemGiving`, both now in its `giving.rs`);
their fallbacks become official's failure values (`GetChainLevel` 0, `GetGivingItemList` `{}`, the
rest -1).

| Name | Lua arguments | Calls | Returns |
|---|---|---|---|
| `GetChainLevel` | `(uid, chain_id)` | 057's `chain_level` on the scene owner when `uid` is the owner, else on `uid`'s player in this world | the level; 0 without the player, a `GadgetChainExcelConfigData` row or a record (`OrZero`) |
| `SetChainLevel` | `(chain_id, target_level, is_notify)` | 057's `set_chain_level` on the scene owner | 0; -1 without the owner, the row, or the row's `isAllowLuaRevise` |
| `SkipTeyvatTime` | `(skip_teyvat_minute, sim_speed)` | 039's `skip_game_time` for the context uid's player in the frame's scene | 0; -1 without that player, for 0 or more than 1440 minutes, or a player who does not own the scene |
| `StopFishing` | `(uid)` | nothing: no fish pool is built (048), so official `exitCurFishPool` has nothing to leave | 0; -1 when `uid` is not in the frame's scene |
| `ActiveGadgetItemGiving` | `(giving_id, group_id, config_id)` | 060's `activate_gadget` on the scene owner | 0; -1 without the owner, when no block script of group `group_id` lists gadget `config_id`, or when 060 refuses |
| `GetGivingItemList` | `(giving_id)` | 060's `gadget_items` on the scene owner | the material ids, ascending; `{}` without the owner, the row, a `GIVING_TYPE_GADGET` row or a record |

- `GetChainLevel` reads the official order: the player (official `findOnlinePlayer` for another
  uid; here only a player in this world, agent), the row, then the record.
- `SetChainLevel` past the row's `maxLevel` only logs in official and still sets; 057 clamps.
  `is_notify` is read as a Lua boolean.
- `EVENT_GADGET_CHAIN_LEVEL_CHANGE` (3101): the core's `on_chain_level_changed` answers 057's
  `PlayerEventKind::GadgetChainLevelChanged` for the world owner with `source_name` the chain id,
  `param1` the old level, `param2` the new one and `uid` the owner, to each active group whose
  block entry lists 3101 in `group_register_event_type_list`, ascending scene then group id.
  Official sends it only to the groups whose block entry's `event_condition[3101]` lists the
  chain (`loadGroupInfoScriptConfig`, 079 "Gadget chain event groups"); 019's
  `BlockGroupEntry::chain_condition` reads it and a group with one hears only its chains. No
  official 3.4 block, 4.0 value or pack block carries the key, so a listener without one
  hears every chain (agent fallback): the 7.2 blocks register 89 groups, the
  `V3_1/PermissonOperator` ones, each with an empty source. The 9 groups with a 3101 trigger but no block registration (98 trigger users in all) hear nothing.
- `SkipTeyvatTime`: official's `game_hour_seconds * minute / 60` is the minute count at 039's
  one game minute a second. The clock moves without `PlayerGameTimeNotify`, and every player in
  the frame's scene gets `PlayerGameTimeByLuaNotify { uid, game_time, sim_speed }`, as official.
  Official's set-time cooldown only logs, so it never refuses.
- `ActiveGadgetItemGiving` keeps the earlier binding's check (above, "Player vision, sub-entity,
  giving and wave bindings"): the group's block script in any scene, as official
  `findGadgetScriptConfig`. 060's `GadgetGivingChanged` raises `EVENT_GADGET_GIVING_FINISHED` (113, `param1` the
  config, `param2` the giving, `uid`) or `EVENT_GADGET_GIVING_TAKEBACK` (115, no `uid`) on the
  group of that id in the player's current scene, at once, as official `Group::handleEvent`.
- `CreateVehicle(context, uid, vehicle_id, pos, rot)` (`open-shen-script-world-gadget`,
  `vehicle.rs`, built with 048's player vehicles): the uid's player in the frame's scene, then
  048's `create_player_vehicle` at `pos` and `rot` (both read as official `getTableValue`), the
  gadget id on success and 0 (`OrZero`) for any refusal, as official. A gadget that is not a
  configured excel type `Vehicle` is refused before it spawns, where official spawns one with a
  config and removes it with `VISION_MISS`; the script sees 0 either way. Test:
  `create_vehicle_answers_the_gadget_id_for_a_player_in_the_scene_and_0_otherwise`.
- Tests, through Lua on a world from the real plugins (`fns/chain.rs`, `fns/scene.rs`; the
  exploration crate's `fishing.rs`):
  `get_chain_level_reads_the_owners_and_a_guests_records_and_0_on_a_miss`,
  `set_chain_level_answers_official_codes_and_clamps_to_the_max`,
  `a_chain_level_change_raises_the_change_event_only_on_registered_groups`,
  `a_chain_condition_limits_the_change_event_to_the_chains_it_names`,
  `skip_teyvat_time_moves_the_clock_and_answers_official_codes`,
  `stop_fishing_needs_the_player_in_the_frames_scene`; in `open-shen-script-player-quest`'s
  `giving.rs`,
  `a_gadget_giving_needs_a_scripted_gadget_and_a_restartable_giving`,
  `active_gadget_item_giving_answers_0_for_a_listed_gadget_and_minus_one_otherwise`,
  `get_giving_item_list_answers_a_table_and_an_empty_one_on_a_miss`,
  `a_gadget_giving_change_raises_its_event_on_the_group_in_the_players_scene`.
- In-game, on the files' entries in `INDEX.md`: the permission operator of group 133307139
  (scene 3, chain 100004 below level 1), the urn of group 133309500 (scene 3,
  `V3_1/SetChainLevel`) and the shelter worktop of group 133307451 (scene 3,
  `V3_4/ShelterWorktopControl`, 8 Teyvat hours).

### M8 group link bindings (`open-shen-script-feature-exploration`, `group_link.rs`)

Seven names on 069's `group_link`, each on the scene owner (official `Scene::getOwnPlayer`; -1
without one), matching official 3.4 `script_lib.cpp`:

| Name | Lua arguments | Calls | Returns |
|---|---|---|---|
| `ActivateGroupLinkBundle` | `(group_id)` | `bundle_of_group`, then `activate` | 0; -1 for a group in no bundle, a bundle not registered or already active |
| `DeactivateGroupLinkBundle` | `(group_id)` | `bundle_of_group`, then `deactivate` | 0; -1 likewise |
| `FinishGroupLinkBundle` | `(group_id)` | `bundle_of_group`, then `finish` | 0; -1 for a group in no bundle or a bundle not registered |
| `ActivateGroupLinkBundleByBundleId` | `(bundle_id)` | `activate` | 0; -1 |
| `DeactivateGroupLinkBundleByBundleId` | `(bundle_id)` | `deactivate` | 0; -1 |
| `FinishGroupLinkBundleByBundleId` | `(bundle_id)` | `finish` | 0; -1 |
| `updateBundleMarkShowStateByGroupId` | `(group_id, is_show)` | `bundle_of_group`, then `set_mark_shown` | 0, a bundle not registered included; -1 for a group in no bundle |

- Official `ActivateGroupLinkBundle` and `DeactivateGroupLinkBundle` check the bundle is
  registered before the comp does; `FinishGroupLinkBundle` leaves that to `finishGroupBundle`.
  Every outcome is -1 or 0, so a bound name answers what official does for each.
- `InvaildGravenPhotoBundleMark(group_bundle_id)` (official `GravenInnocenceActivity::
  invaildGravenPhotoBundleMark`, returns nothing) is bound in `open-shen-script-feature-activity`
  (`graven.rs`): the scene owner's opening Graven Innocence marks the bundle invalid, as 062
  "Stubbed kinds, part 7" builds it; nil either way.
- Catalogue: the seven move from `stub only` to `open-shen-script-feature-exploration` and fall
  back to -1, official's failure value, when the crate is compiled out;
  `InvaildGravenPhotoBundleMark` moves to `open-shen-script-feature-activity`, still nil.
- Tests (`group_link.rs`, through Lua on the harness world, groups 7 and 8 in one hand-built
  bundle and group 9 in none, an activity open through `GroupLinkReads`):
  `finish_group_link_bundle_finishes_the_bundle_of_the_group_and_minus_one_otherwise`,
  `activate_and_deactivate_by_group_need_a_registered_bundle_in_the_other_state`,
  `the_bundle_id_forms_act_on_the_bundle_itself`,
  `update_bundle_mark_show_state_is_minus_one_only_for_a_group_in_no_bundle`,
  `group_link_bindings_fail_without_the_scene_owner`; `graven.rs`:
  `invaild_graven_photo_bundle_mark_answers_nil`.
- In-game, on `group_link.rs`'s entry in the crate's `INDEX.md`: the Vintage camp challenge of
  bundle 20160112 (group 133001184, scene 3, `V3_1/CampChallenge`), registered with the console's
  `grouplink register` under a calendar entry for activity 2016.

### M8 effigy and slab bindings (`open-shen-script-feature-activity`, `effigy.rs`)

Batch 9 of the activity bindings. Each matches official 3.4 `script_lib.cpp`; the reads are
062's `dungeon_context.rs` over the `ActivityDungeon` context on the frame's scene, and "a dungeon"
is a scene with 050's `DungeonScene`. The owner is official `Scene::getOwnPlayer` (or
`Group::getOwnerPlayer`, the same player): the frame's `owner_uid` in the world.

| Name | Lua arguments | Returns |
|---|---|---|
| `GetEffigyChallengeLimitTime` | `()` | `effigy_limit_time`; -1 outside a dungeon, without the owner, an opening `EFFIGY` activity or an `Effigy` context |
| `GetEffigyChallengeMonsterLevel` | `()` | `effigy_monster_level`; -1 as above or without the difficulty row |
| `IsEffigyChallengeConditionSelected` | `(condition_id)` | whether the context picked it; false outside a dungeon, without the owner or the activity; **true** in a dungeon without the context (official) |
| `CreateEffigyChallengeMonster` | `(group_id, {pool_id, ...})` | 0; -1 as the limit time, for no group, or a pool list that is no table or empty |
| `GetEffigyChallengeV2DungeonDifficulty` | `()` | `effigy_v2_difficulty` of the scene's dungeon and its `EffigyV2` context; -1 outside a dungeon or without either (no activity check, as official) |
| `CreateChannellerSlabCampRewardGadget` | `(config_id)` | 0; -1 without the frame's group, the owner, an opening `CHANNELER_SLAB` activity, in a dungeon other than a one-off, without a reward row, or when the gadget is not made |
| `GetChannellerSlabLoopDungeonLimitTime` | `()` | `slab_loop_limit_time`; -1 outside a dungeon or without a `SlabLoop` context (no activity check) |
| `IsChannellerSlabLoopDungeonConditionSelected` | `(condition_id)` | whether the context picked it; false outside a dungeon or without the context |

- `CreateEffigyChallengeMonster`: group 0 is the frame's, another is official `Scene::findGroup`
  (`load_group_or_own`). For each pool id in order: the pool from 046's `MonsterPools` (a missing
  or empty one is logged and skipped), one of its monsters picked with `WorldRng`, bound to the
  first point of the group's script by config id whose `tag` equals the monster's, which no live
  monster of the group holds (official `isPointOccupied`) and no earlier pool of the call took;
  a pool with no such point is skipped. The monster keeps the pool row as official
  `MonsterParam::fromConfig` copies it (level, affixes, drop id; not the drop tag), takes the
  point's config id, position and rotation, adds `effigy_affixes`' list for its pool to its
  affixes as official's `std::set` (sorted, no repeat), and spawns as a pool monster
  (`FromMonsterPool`, never saved, as official's `monster_pool_id`). Still 0 when nothing spawns.
- `CreateChannellerSlabCampRewardGadget`: the reward is `slab_camp_reward` (the one-off dungeon's
  row when the scene is one, else the frame group's camp row); the frame group's gadget of that
  config id is made (`spawn_by_config`) and gets 048's `GeneralReward` for the owner, shown on
  its appear with no `GadgetGeneralRewardInfoNotify`, as official. Not built:
  official `PlayerWorld::onCreateRewardPoint`, which keeps the reward point across a group
  unload.
- Catalogue: the eight names move from `stub only` to this crate; `CreateEffigyChallengeMonster`
  and `CreateChannellerSlabCampRewardGadget` fall back to -1, official's failure value.
- Tests (`effigy.rs`, through Lua on the crate's harness with a dungeon scene variant, the pool
  monsters and the effigy and slab rows):
  `effigy_reads_are_minus_one_outside_a_dungeon_and_read_the_context_inside`,
  `is_effigy_condition_selected_is_true_in_a_dungeon_without_a_context`,
  `create_effigy_challenge_monster_spawns_one_pool_monster_per_pool_on_a_point_of_its_tag`,
  `create_effigy_challenge_monster_is_minus_one_for_a_bad_pool_list_or_no_activity`,
  `effigy_v2_difficulty_reads_the_challenge_dungeon_context_only`,
  `slab_loop_reads_need_the_context_and_no_activity`,
  `create_channeller_slab_camp_reward_gadget_makes_the_camp_gadget_with_its_reward`,
  `create_channeller_slab_camp_reward_gadget_refuses_no_activity_and_a_loop_dungeon`; and
  the pure `pool_monsters_take_free_points_of_their_tag_once`.
- In-game, on `effigy.rs` in the crate's `INDEX.md`, each entered with 034's `actdungeon`: the
  effigy boss of dungeon 4030 (scene 40037, group 240037001), the V2 challenge dungeon 4050
  (scene 40061, group 240061001), the slab loop dungeon 7223 (scene 44013, group 244013001), and
  the slab camp of group 133103293 (scene 3; waits on activity-loaded dynamic groups, 046).

### M8 gallery ability and mist trial bindings (batch 8, `ability.rs`, `mist_trial.rs`)

Read against official 3.4 `script_lib.cpp`, `BaseGallery` and `PlayerAbilityGroupComp`. The
gallery calls live in `open-shen-script-world-play` (`ability.rs`), the mist trial calls in
`open-shen-script-feature-activity` (`mist_trial.rs`).

| Name | Lua arguments | Calls | Returns |
|---|---|---|---|
| `AttachGalleryAbilityGroup` | `({uid, ...}, gallery_id, index)` | 051's `change_selectable_group`, `Avatars`, `Attach` | 0; -1 without the gallery in the frame's scene, when it is not running, for a non-integer uid or an index past `selectableAbilityGroups` |
| `DelGalleryAbilityGroup` | the same | `Avatars`, `Detach` | the same |
| `AttachGalleryTeamAbilityGroup` | the same | `Team`, `Attach`, over `selectableTeamAbilityGroupList` | the same |
| `DelGalleryTeamAbilityGroup` | the same | `Team`, `Detach` | the same |
| `FailMistTrialDungeonChallenge` | `(challenge_index)` | `MistTrialDunegonFailNotify { dungeon_id }` to each player of the frame's scene whose mist trial activity is opening (062's `opening_schedule`); `challenge_index` is unread, as official | 0; -1 off a dungeon scene or without the frame's group |
| `SetMistTrialServerGlobalValue` | `(floor_level)` | the scene owner's opening mist trial schedule, the dungeon's level row (062's `level`), then the row's `serverGlobalValueKey` set to `floor_level` on the owner's team entity in the frame's scene (as `SetTeamServerGlobalValue`), then `MistTrialFloorLevelNotify { dungeon_scene_id: the row's dungeonId, floor_level }` to the owner | 0; -1 off a dungeon scene, without the owner, its opening activity, the row or the owner's team entity in the scene, or for a key that is no `SGV_` key |

- The uid table reads as official `getTableValueAsVector<unsigned int>`: a non-integer entry is -1.
  An empty table is every gallery player. Each binding answers 0 once the gallery accepts the
  index, even when no listed uid is a gallery player standing in the scene.
- `MistTrialFloorLevelNotify` has no 7.2 command (009 maps only `MistTrialDunegonFailNotify`,
  22339), so the gate drops it for a 7.2 client with its warning; the server global value, which
  the floor's abilities read, still lands.
- The floor level starts at 1 when a mist trial gallery starts (062's `start_floor_level`, the
  game seam's `on_start` for the kind, as official `MistTrialGallery::onStart`);
  `SetMistTrialServerGlobalValue` raises it from there.
- 7.2's `MistTrialV3.lua` calls `DelGalleryAbilityGroup(context, {}, gallery_id, 0)` on galleries
  31001 to 31007, whose rows list no `selectableAbilityGroups` (the V3 revive group sits in
  `teamAbilityGroupList` and `selectableTeamAbilityGroupList`): official 3.4 answers -1 and
  removes nothing there, as here; the gallery stop removes the group.
- Catalogue: the four gallery names fall back to -1 (official's failure) when the play crate is
  compiled out; the two mist trial names move from `STUB` to `ACTIVITY` and fall back to -1.
- Tests (`ability.rs`): `attach_gallery_ability_group_grants_the_indexed_group_to_the_gallery_players`,
  `del_gallery_ability_group_takes_the_indexed_group_off`, `the_team_variants_reach_the_team_list`,
  `gallery_ability_group_calls_answer_minus_one_for_a_missing_or_stopped_gallery_or_a_bad_index`;
  (`mist_trial.rs`): `fail_mist_trial_dungeon_challenge_tells_the_players_with_an_opening_mist_trial`,
  `fail_mist_trial_dungeon_challenge_is_minus_one_off_a_dungeon`,
  `set_mist_trial_server_global_value_writes_the_rows_key_on_the_owners_team`,
  `set_mist_trial_server_global_value_is_minus_one_without_the_activity_or_the_row`.
- In-game, on the files' entries: dungeon 7100 (scene 43001, gallery 7007, group 243001008) of
  schedule 5022001 and dungeon 8301 (scene 47201, group 247201001) of schedule 5114001. Both wait
  on 062's mist trial entry request: the dungeons are entered only through
  `MistTrialSelectAvatarAndEnterDungeonReq`, a stub, and `tp` into a dungeon scene makes no
  instance.

### M8 activity bundle play bindings (`open-shen-script-feature-activity`, `bundle_play.rs`; exploration's `region_search.rs`)

Batch 13 of the activity bindings. Each matches official 3.4 `script_lib.cpp`; the owner is
official `Scene::getOwnPlayer` (or `Group::getOwnerPlayer`, the same player): the frame's
`owner_uid` in the world.

| Name | Lua arguments | Calls | Returns |
|---|---|---|---|
| `GetLanternRiteValue` | `()` | the owner, 062's `opening_lantern_rite`, `lua_use_value` | the value; **0** without the owner or the activity (official `uint32_t`) |
| `SetLanternRiteValue` | `(value)` | the same lookups, `set_lua_use_value` | 0; -1 without the owner or the activity |
| `VintageFinishGroupByPresentId` | `(present_id)` | the frame's group (official `getGroupPtr`), the owner, `opening_vintage`, `finish_present` | 0; **-5** without the group; -1 without the owner, the activity, or for a refused present; a refused grant's retcode |
| `TryFinishLuminanceStoneChallengeStage` | `(group_id)` | the frame's group (official `getGroupPtr`), then `group_id` as an id only (0 the frame's; it need not be loaded), the owner, `opening_luminance`, 069's `bundle_of_group`, `finish_stage` | 0; -1 without any of them, for a group in no bundle, or a refused stage |
| `GetLunaRiteSacrificeNum` | `(area_id)` | nothing | 0: official's count of `LunaRiteSacrificeReq` sacrifices, which 7.2 cannot send (no command id), and its failure value |
| `AddRegionSearchProgress` | `(region_id, progress_add)` | the owner, 069's `plays_of_region`, then an empty `RegionSearchNotify` to the owner's world | 0 for a region some region search play names; -1 without the owner or for any other region |
| `AddRegionRecycleProgress` | `(region_id, progress_add)` | the owner, `plays_of_region` | as above; sends nothing, as official |

- `TryFinishLuminanceStoneChallengeStage` looks the bundle up before the stage, both in
  official's `finishStage`; a closed content and a group in no bundle are both -1.
- Region search plays are not built: official opens one only through a server-only activity
  exec (`NEW_ACTIVITY_ACTION_OPEN_REGION_SEARCH`, `079#activity-schedules-and-conditions`), so no
  play is ever open and official's walk over the region's open plays adds nothing. A search add
  still sends official `notifyToAllPlayer`'s `RegionSearchNotify` (no plays, the owner's uid) to
  every player of the world; a recycle add sends nothing. The two names
  live in `open-shen-script-feature-exploration` beside 069's tables (agent pick: the plan
  survey named the activity crate).
- `TryFinishLuminanceStoneChallengeStage` makes the activity crate depend on
  `open-shen-feature-exploration` for `bundle_of_group`.
- Catalogue: the five activity names move from `stub only` to `open-shen-script-feature-activity`,
  the two region names to `open-shen-script-feature-exploration`. Fallbacks become official's
  failure values: `GetLanternRiteValue` and `GetLunaRiteSacrificeNum` 0 (was -1), the other five
  -1 (were 0).
- Tests (`bundle_play.rs` through Lua on the crate's harness, which gains a `SEA_LAMP_2_4`,
  `VINTAGE` and `LUMINANCE_STONE_CHALLENGE` activity, a present on group 7 and a stage on
  group 7's bundle): `lantern_rite_value_is_0_until_set_and_needs_the_activity`,
  `set_lantern_rite_value_is_minus_one_without_the_activity`,
  `vintage_finish_group_by_present_id_pays_once_then_is_minus_one`,
  `vintage_finish_group_by_present_id_is_minus_one_without_the_activity_or_for_a_closed_stage`,
  `try_finish_luminance_stage_moves_the_stage_for_the_frames_group`,
  `try_finish_luminance_stage_is_minus_one_for_another_stage_or_no_bundle`,
  `try_finish_luminance_stage_takes_an_unloaded_group_of_the_stage_by_id`,
  `try_finish_luminance_stage_is_minus_one_without_the_frames_group`,
  `vintage_finish_group_by_present_id_is_minus_five_without_the_frames_group`,
  `vintage_finish_group_by_present_id_answers_a_refused_grants_retcode`,
  `luna_rite_sacrifice_num_is_0`. In exploration's `region_search.rs`:
  `region_progress_is_0_for_a_searched_region_and_minus_one_otherwise`,
  `a_search_add_tells_the_world_and_a_recycle_add_does_not`.
- In-game, on `bundle_play.rs` in the crate's `INDEX.md`: group 133108201's challenge worktop
  (scene 3) under a `SEA_LAMP_2_4` schedule with bundle 20104401 registered, the present chest of
  group 133002168 (scene 3) under a `VINTAGE` schedule open three days, and group 166001582's
  challenge (scene 6) under a `LUMINANCE_STONE_CHALLENGE` schedule with bundle 50790104
  registered. 166001582 (`Activity_LumenTransport`, stage 4's bundle) is the only 7.2 caller of
  `TryFinishLuminanceStoneChallengeStage`, so at stage 1 its call is refused.
  The region search and Luna Rite names have no live 7.2 caller and no check.
### M8 multistage and char amusement bindings (`open-shen-script-world-play`, `multistage.rs`)

Batch 12. Each matches official 3.4 `script_lib.cpp` over 051's `multistage` module (its design
is 051's "Multistage base and the char amusement kind"). "The frame's play" is the play keyed by
the frame's group and `play_index` in the frame's scene; official reads the frame's group
(`getGroupPtr`) for those, `Scene::findGroup(group_id)` (which loads a registered group) for the
uid value calls, and only the key for the char amusement calls.

| Name | Lua arguments | Returns |
|---|---|---|
| `InitSceneMultistagePlay` | `(play_index, play_type, param_table, uid_list)` | 0; -1 for a `uid_list` that is not a table of uids, no frame group, or a refused `init` |
| `StartSceneMultiStagePlayStage` | `(play_index, duration, stage_type, stage_name, param_table)` | 0; -1 without the frame group or play, or a refused stage init |
| `EndSceneMultiStagePlayStage` | `(play_index, stage_name, is_succ)` | 0, an ended stage included; -1 without the frame group or play |
| `EndSceneMultiStagePlay` | `(play_index, is_succ)` | 0; -1 without the frame group or play |
| `SetSceneMultiStagePlayValue` | `(play_index, name, value, is_notify)` | -1: no built kind has a setter; 0 never |
| `SetSceneMultiStagePlayValues` | `(play_index, param_table, is_notify)` | 0 for an empty table; -1 for a key, a table that is no string-to-number map, or no play |
| `SetSceneMultiStagePlayUidValue` | `(group_id, play_index, name, uid, value)` | 0; -1 without the group or play |
| `GetSceneMultiStagePlayUidValue` | `(group_id, play_index, name, uid)` | the value; 0 without the group, play, uid or key |
| `AddSceneMultiStagePlayUidValue` | `(group_id, play_index, name, uid, delta)` | 0; -1 without the group, play, or a value set before |
| `CharAmusementMultistagePlaySwitchTeam` | `(group_id, play_index, preview_stage_index)` | `switch_team`: 0, or -1 without a char amusement play or when refused; the game seam then lends the level's trial avatars (051) |
| `CharAmusementUpdateScore` | `(group_id, play_index, score)` | nil, always (official is `void`); adds to the play's score |
| `GetCharAmusementGalleryTarget` | `(gallery_id, is_mp)` | the level row's `mpTarget` or `singleTarget`; 0 without a level of that gallery |
| `GetCharAmusementMultistagePlayGalleryIdVec` | `(group_id, play_index)` | the play's gallery ids; `{}` without a char amusement play |

- `uid_list` is official `getTableValueAsSet<uint32>`: every value a whole number, else -1.
  The init's `param_table` is passed as its string keys with whole number values; only the
  mechanicus kind reads it (batch 19). A stage's `param_table` is read the same way.
- Catalogue: the thirteen names already name this crate; their fallbacks move to official's
  failure values (-1 for the status calls, 0 for `GetSceneMultiStagePlayUidValue` and
  `GetCharAmusementGalleryTarget`). `unimplemented.rs`' nil fallback test moves to another nil
  name.
- `UpdatePlayerGalleryScore` (batch 1's `gallery.rs`) also passes Lua booleans, which 051's char
  amusement gallery kind reads as `is_last_level`, `is_finish` and `is_success`; the target
  `GetCharAmusementGalleryTarget` reads reaches the client through that kind's `max_score`.
- Tests (`multistage.rs`, through Lua on the crate's harness, with a context on scene 3):
  `init_scene_multistage_play_needs_uids_a_free_key_and_a_built_type`,
  `stage_calls_reach_the_frames_play_and_its_group_events`,
  `a_preview_stage_needs_its_index_in_the_table`,
  `play_values_are_refused_without_a_kind_setter`,
  `uid_values_are_set_read_and_added_by_group_id`,
  `char_amusement_gallery_ids_follow_the_context_levels`,
  `get_char_amusement_gallery_target_reads_the_level_of_the_gallery`,
  `char_amusement_update_score_answers_nil_and_adds_to_the_play`,
  `char_amusement_switch_team_needs_its_preview_stage_and_index`.
- In-game, on `multistage.rs` in the crate's `INDEX.md`: dungeon 5311 (scene 51008, main group
  251008007, `V3_2/CharAmuse_Main`) entered with 034's `actdungeon amusement <stage_id>` under a
  scheduled `CHAR_AMUSEMENT` activity.

### M8 fungus fighter bindings (batch 16, `fungus_fighter.rs`)

Read against official 3.4 `script_lib.cpp`, `FungusFighterActivity` and
`FungusFighterRuntimeMgr`; in `open-shen-script-feature-activity` over 062's `fungus_fighter.rs`.
"The context" is 062's `ActivityDungeon::FungusFighter` on the frame's scene, "a dungeon" a scene
with 050's `DungeonScene`, its type the row's `type` (`DungeonKind::Other`). The owner is the
frame's `owner_uid` in the world (official `Scene::getOwnPlayer` and
`getPlayerFromSceneOwnerOrThread`).

| Name | Lua arguments | Returns |
|---|---|---|
| `GetCurFungusFighterPlotConfigIdList` | `()` | the context's `fungus_config_ids`; `{}` outside a dungeon, without the context, or in a dungeon not `DUNGEON_FUNGUS_FIGHTER_PLOT` |
| `GetCurFungusFighterTrainingParams` | `()` | `{dungeon_id, cur_round, rand_index, pool...}`; `{0, 0, 0}` as the plot list, for a dungeon not `DUNGEON_FUNGUS_FIGHTER_TRAINING` |
| `SetCurFungusFighterTrainingParams` | `({rand_index = n, monster_pool_list = {...}})` | 0, `rand_index` written and the pool appended to the context's (an empty list too); -1 as the training read, for a missing key, a non-integer, or a pool list that is no table |
| `GetCurFungusFighterTrainingValidBackupFungusIdList` | `()` | `{}`: after the training read's checks, the owner and its opening `FUNGUS_FIGHTER`, official's running backup list, which only the fungus select request fills (its command id not in the maintainer-supplied 7.2 version dump) |
| `IsFungusCaptured` | `(uid, monster_id)` | 1 or 0, 062's `is_captured`; -1 without the owner, its opening `FUNGUS_FIGHTER`, or a monster no fungus row captures as. `uid` is unread, as official |

- No activity check for the three context calls, as official. The pool list reads as official
  `getTableValueAsVector<unsigned int>`, which pushes onto the context copy's pool without
  clearing it and takes an empty table, so a second call appends; the context changes only when
  both keys read.
- `GetCurFungusFighterTrainingParams` fails with `{0, 0, 0}`, official's initial vector, through a
  binding-local `Ret` type; the catalogue's unbound fallback stays `{}`, which the 7.2 callers
  read as too short, as they do `{0, 0, 0}`'s zero dungeon.
- Catalogue: the five names move from `STUB` to `ACTIVITY`, and
  `SetCurFungusFighterTrainingParams` falls back to -1, official's failure, instead of 0.
- Tests (`fungus_fighter.rs`, through Lua on the crate's harness with the training dungeon 8101
  and plot dungeon 8111 rows): `plot_config_ids_read_the_plot_context_only`,
  `training_params_read_the_context_and_fail_as_three_zeros`,
  `set_training_params_writes_the_index_and_appends_the_pool`,
  `set_training_params_takes_an_empty_pool`,
  `set_training_params_refuses_a_missing_key_or_a_bad_pool`,
  `valid_backup_fungus_is_empty_with_or_without_the_context`,
  `is_fungus_captured_reads_the_owners_record_and_is_minus_one_for_an_unknown_monster`.
- In-game, on `fungus_fighter.rs` in the crate's `INDEX.md`: group 133301512 (scene 3) spawning
  its fungus only while activity 2017 is scheduled and the fungus is not captured, the training
  dungeon 8101 (scene 47101, group 247101001) entered with 034's `actdungeon fungus`, and the plot
  dungeon 8111 (scene 47103, group 247103001) with its partner fungus on quest 4008206's start.
### M8 roguelike and rogue diary bindings (`open-shen-script-feature-activity`, `roguelike.rs`)

Batch 17 of the activity bindings. Each matches official 3.4 `script_lib.cpp` on the path it
takes here: 062 builds neither kind, because neither official runtime can start (062, "Roguelike
dungeon and rogue diary"). "A dungeon" is a scene with 050's `DungeonScene`; the owner is
official `Scene::getOwnPlayer`, the frame's `owner_uid` in the world; "the roguelike activity" is
062's `opening_of_type(.., ROGUELIKE_DUNGEON)` of the owner, "the diary" its `ROGUE_DIARY`.

| Name | Lua arguments | Returns |
|---|---|---|
| `EnterRogueCell` | `(group_id)` | 0 once 062's `roguelike_cell::enter_cell` moves the player to the group's room; -1 outside a roguelike level (`isEnterByRoguelikeActivity`, a scene holding `ActivityDungeon::Roguelike`), without the activity or the room; **0** without the owner |
| `GetRogueCellState` | `(group_id)` | the room's state; **0** for any failure (official `uint32_t`) |
| `SetRogueCellState` | `(group_id, state)` | 0 once the room takes the state (062's `script_state_event`, the group's `EVENT_ROGUE_CELL_STATE_CHANGE`, then `change_cell_state`) or already holds it; -1 as `EnterRogueCell`, for the init room and a state its kind refuses; **0** without the owner |
| `EnterRogueDungeonNextLevel` | `()` | -1, as above |
| `IsRogueBossCellPrevCellFinish` | `()` | 062's `boss_prev_cells_finished` for the owner in any dungeon; false outside a dungeon, without the owner or the activity |
| `DoRoguelikeCardGachaByLua` | `(uid)` | -1 without the frame's group, outside a dungeon, without the activity, and with it (no runtime cell holds the group); **0** without the owner |
| `TriggerRoguelikeCurseByLua` | `(uid)` | 0 with the activity (official answers 0 even when no curse triggers); **0** without the owner; -1 outside a dungeon or without the activity |
| `DisableRoguelikeTrapBySgv` | `(sgv_key, uid)` | as `TriggerRoguelikeCurseByLua` |
| `GetRogueDiaryRoundAndRoom` | `()` | `{}`: official's answer while the diary runtime is not running, which it never is, and without the group, the owner or the diary |
| `GetRogueDiaryDungeonStage` | `()` | 0: the stage of a runtime never started; 0 too without the group, the owner or the diary |
| `FinishRogueDiaryDungeonSingleRoom` | `(is_fail)` | -1: the runtime is not running; -1 too without the group, the owner or the diary |

- The `uid` arguments are unused, as official reads the scene owner.
- `TriggerRoguelikeCurseByLua` is official `triggerRoguelikeCurseByLua`, whose dungeon curse
  pool is server-only (`079#roguelike-dungeon-weights`): no pair, nothing triggered, and the
  binding still answers 0. It logs that at `debug!`.
- `DisableRoguelikeTrapBySgv` is official `RoguelikeMiscMgr::onSgvDisableRoguelikeTrap`, which
  only sends `DisableRoguelikeTrapNotify { card_id }`, the card whose combat effect key is the
  SGV. The base schema gives that notify no command, so nothing is sent and the card lookup is
  not built; it logs at `debug!`.
- The diary checks are official's: the scene, the frame's group, the owner, the diary, then the
  runtime. `GetRogueDiaryDungeonStage` reads `getStageId` without a running check, 0 for a
  runtime that never started.
- Catalogue: the eleven names move from `stub only` to this crate. Fallbacks become official's
  failure values: `GetRogueCellState` and `GetRogueDiaryDungeonStage` 0 (were -1);
  `DisableRoguelikeTrapBySgv`, `DoRoguelikeCardGachaByLua`, `EnterRogueCell`,
  `EnterRogueDungeonNextLevel`, `SetRogueCellState`, `TriggerRoguelikeCurseByLua` and
  `FinishRogueDiaryDungeonSingleRoom` -1 (were 0); the other two stay `false` and `{}`.
- Tests (`roguelike.rs`, through Lua on the crate's harness, which gains a
  `ROGUELIKE_DUNGEON` (2008) and a `ROGUE_DIARY` (2013) activity; any of its dungeons stands in,
  as official checks no dungeon type):
  `the_rogue_cell_calls_fail_the_same_way_in_any_dungeon`,
  `is_rogue_boss_cell_prev_cell_finish_is_false_even_with_the_activity`,
  `card_gacha_is_minus_one_with_the_activity_and_without_the_frames_group`,
  `curse_and_trap_answer_0_with_the_activity_in_a_dungeon`,
  `curse_and_trap_are_minus_one_outside_a_dungeon_or_without_the_activity`,
  `curse_trap_and_gacha_answer_0_without_the_scene_owner_where_the_rest_fail`,
  `the_rogue_diary_calls_answer_the_not_running_values`.
- [12-01-2026] The four room calls answer from 062's room runtime ("Roguelike cells, give-up and
  the first pass reward"). A Lua call's state change event is queued behind the call, so the
  room's state changes first. Tests: `the_rogue_cell_calls_find_no_room_in_a_level_without_a_run`
  and `entering_and_setting_a_rogue_cell_answer_0_without_the_scene_owner` replace
  `is_rogue_boss_cell_prev_cell_finish_is_false_even_with_the_activity`; the room logic is
  tested in feature-activity.
- In-game, on `roguelike.rs` in the crate's `INDEX.md`: the trap of test dungeon 2110 (scene
  50055, group 250055016), the only 7.2 placement of a `RogueDungeon_Gadget` trap; it waits on a
  way into that dungeon, as no 7.2 entry point lists it. The other nine names have no 7.2 caller.

### M8 dormant activity hooks (`open-shen-script-feature-activity`, batch 21)

Batch 21 of the activity bindings: ten names no 7.2 script calls. Each matches official 3.4
`script_lib.cpp` over the reduced kinds 062 builds for them ("Treasure map, winter camp and find
hilichurl kinds", "Dig search targets"). "The owner" is official `Scene::getOwnPlayer` or
`Group::getOwnerPlayer`, the frame's `owner_uid` in the world; "opening" is 062's
`opening_of_type` of the owner. No name waits on server-only data (079 is unchanged).

| Name | Lua arguments | Returns |
|---|---|---|
| `GetBonusTreasureMapSolution` | `(group_id)` | the solution of the bonus spot `group_id` (0 the frame's) drew at the activity's start; `{}` without the frame's group, the owner, an opening `TREASURE_MAP`, or a solution for the group |
| `CreateTreasureMapSpotRewardGadget` | `(config_id)` | 0; -1 without the frame's group, the owner, an opening `TREASURE_MAP` or its `TreasureMapExcelConfigData` row, or when the gadget is not made |
| `CreateMonstersFromMonsterPool` | `(drop_tag)` | 0, also for a group with no pool; **-5** without the frame's group, the owner, an opening `TREASURE_MAP` or its row |
| `WinterCampGetExploreGroupBundleId` | `()` | the current explore stage's `groupLinkID`; 0 once it is finished or before the first; -1 without the owner or an opening `WINTER_CAMP` |
| `WinterCampGetBattleGroupBundleId` | `()` | the same for the battle stage |
| `WinterCampSnowDriftInteract` | `(config_id)` | 1 when the drift drops nothing (official's "make a monster"), 0 when it drops; -1 without the frame's group, the owner, an opening `WINTER_CAMP`, after its content closed, for a group other than the explore stage's, a drift already taken, or a stage with no drop group left |
| `FinishFindHilichurlLevel` | `()` | 0 when the frame's group is the next unfinished level's; -1 for another group, after the last level, after the content closed, and without the frame's group, the owner or an opening `FIND_HILICHURL` |
| `CrystalLinkDungeonTeamSetUp` | `(team_id, {init_gallery_progress = n})` | -1: official needs the owner's crystal link dungeon context, which only `CrystalLinkEnterDungeonReq` sets, not built; -1 too without the owner or an opening `CRYSTAL_LINK` |
| `DigSetSearchingTarget` | `(config_id)` | 0 when set or unchanged; **5** when the frame's group is in no group link bundle, its script has no gadget `config_id`, or the bundle's hint group has no place; -1 without the owner or an opening `DIG` |
| `DigRetractAllWidget` | `()` | 0 with an opening `DIG`; -1 without the owner or the activity |

- `CreateTreasureMapSpotRewardGadget`: the frame group's gadget of that config id is made
  (`spawn_by_config`) and gets 048's `GeneralReward` in its drop form for the owner: `drop_id`
  the row's `unitTokenDropId`, `drop_num` the tokens 062 split onto the frame's group (0 when it
  holds none, logged, as official goes on), and the region's misc drop once when 062's roll
  hits. Official `PlayerWorld::onCreateRewardPoint` (the world's reward point record) and the
  take are not built.
- `CreateMonstersFromMonsterPool`: one of the group script's `monster_pools` (019) picked by
  `rand_weight` with `WorldRng`; a group with none, or weights summing to 0, spawns nothing and
  answers 0. Each monster of 046's `MonsterPools` pool of that id, by config id, takes the first
  point of the group's script by config id whose `tag` matches and that no earlier monster of
  the same pool took (official `GroupScriptConfig` binds them at load, the same rule), with the
  point's config id, position and rotation. A monster is skipped when the group holds a live
  monster of that config id or it is a dead one-off (official `isOneoffMonsterDead`). It spawns
  at its pool level plus the `ReviseLevelGrowExcelConfigData` bonus of the row's
  `spotReviseLevelId` at the owner's world level, with its affixes and pose, `drop_tag` the
  argument, as a pool monster (`FromMonsterPool`, never saved). Still 0 when nothing spawns.
- `WinterCampSnowDriftInteract`: the frame's group must be the explore stage's `groupID`; the
  stage's drift count is the number of gadgets in that group's script (official
  `getGroupGadgetNum`). 062's `snow_drift` picks the drop and records it; a drop id is rolled
  once (`drop::roll`) and granted with `ACTION_REASON_SNOW_DRIFTS`, past stack limits discarded
  (`grant_with_stack_limit`).
- `FinishFindHilichurlLevel` is official `tryFinishLevel` over 062's `finish_level`; a finish
  sends `CommonPlayerTipsNotify` with `UI_ACTIVITY_MIMITOMO_CHALLENGFINISH` to each player in
  the frame's scene (agent pick: official sends it through the owner's current scene) and the
  activity's conds update.
- `CrystalLinkDungeonTeamSetUp` reads `init_gallery_progress` from its table as official, then
  answers official's no-context -1 in or out of a dungeon. Not built: the level and team data,
  the half-level switch, `CrystalLinkDungeonInfoNotify` and the scene team change.
- `DigSetSearchingTarget` is official `setSearchingTarget`: the bundle is 069's
  `bundle_of_group` of the frame's group id, the target's `pos` the gadget's script position and
  its `center` the bundle's `hint_group` place (069's `GroupLinkReads::group_place`), stored per
  bundle on the owner in 062's runtime `DigTargets` (an unchanged target logs and answers 0).
  Only the dig scanner widget reads the targets, and 072 builds no `DigScanner` widget.
- `DigRetractAllWidget` is official `clearSearchingGadget`: it destroys the owner's dig scanner
  gadgets (none exist here) and sends `DigActivityMarkPointChangeNotify`, which the base schema
  gives no command, so it only logs at `debug!`.
- Catalogue: the ten names move from `stub only` to this crate. Fallbacks become official's
  failure values: -1 for the seven status names and `CreateMonstersFromMonsterPool` (its own
  failures answer -5 through the binding; the fallback covers a bad argument),
  `GetBonusTreasureMapSolution` stays `{}`; `DigSetSearchingTarget` -1.
- Tests (through Lua on the crate's harness, which gains a `TREASURE_MAP`, a `WINTER_CAMP`, a
  `FIND_HILICHURL`, a `CRYSTAL_LINK` and a `DIG` activity, their rows on group 7, two group 7
  monster pools and a group link bundle with a hint group):
  `treasure_map.rs`: `the_bonus_solution_is_the_one_drawn_for_the_group`,
  `the_bonus_solution_is_empty_without_the_activity_or_a_drawn_group`,
  `the_spot_reward_gadget_carries_the_spot_tokens_for_the_owner`,
  `the_spot_reward_gadget_is_minus_one_without_the_activity`,
  `pool_monsters_spawn_on_their_tagged_points_with_the_drop_tag`,
  `pool_monsters_already_alive_are_not_spawned_again`,
  `monster_pool_calls_answer_minus_five_without_the_activity_or_group`;
  `winter_camp.rs`: `the_bundle_ids_follow_the_started_stages`,
  `the_bundle_ids_are_minus_one_without_the_activity`,
  `a_snow_drift_records_once_and_the_last_one_finishes_the_stage`,
  `a_snow_drift_is_refused_without_the_activity_or_the_frames_group`;
  `find_hilichurl.rs`: `a_level_finishes_only_from_its_own_group_in_day_order`,
  `a_level_is_minus_one_without_the_activity_or_the_frames_group`;
  `crystal_link.rs`: `team_set_up_answers_the_no_context_failure`;
  `dig.rs`: `a_searching_target_is_set_once_per_bundle`,
  `a_searching_target_outside_a_bundle_or_script_answers_five`,
  `retracting_the_dig_widgets_needs_the_activity`.
- In-game: none of the ten has a 7.2 caller, so no check reaches them; the three kinds' start
  checks are on their files in feature-activity's `INDEX.md`.

### M8 hide and seek bindings (batch 14, `hide_and_seek.rs` in two crates)

Each matches official 3.4 `script_lib.cpp`. The four play reads are in
`open-shen-script-world-play` over 051's hide and seek kind; the two activity reads are in
`open-shen-script-feature-activity` over 062's `hide_and_seek.rs`, as they need the activity
(agent pick: the survey placed all six in the play crate, which has no activity dependency).
"The frame's play" is official `findPlay<HideAndSeekMultistagePlay>(frame group, play_index)`:
the frame's group, then the hide and seek play keyed by it and `play_index` in the frame's
scene. Every name answers its failure value, never raising, as official logs and returns.

| Name | Lua arguments | Returns |
|---|---|---|
| `GetHideAndSeekHunter` | `(play_index)` | the hunter's uid; 0 without the frame's group or play |
| `GetHideAndSeekMap` | `(play_index)` | the play's map id; 0 as above |
| `GetHideAndSeekPlayGalleryId` | `(play_index)` | the map's gallery id; 0 as above |
| `GetHideAndSeekPreyUidList` | `(play_index)` | the entered players but the hunter; `{}` as above |
| `GetHideAndSeekPlayIndex` | `()` | the scene owner's opening `HIDEANDSEEK` play index; 0 without the owner or the activity |
| `GetHideAndSeekPlayerSkillList` | `(play_index, uid)` | `uid`'s camp's three gallery ability indexes; `{}` without `uid` in the scene, its opening activity, the frame's group or play, a camp, or an index (079) |

- `GetHideAndSeekPlayerSkillList` reads `uid`'s own activity (official `Scene::findPlayer`), not
  the owner's. Official answers 0 for a skill with no index; no 7.2 skill row has one, so here the
  whole list is `{}` (agent pick, 079#hide-and-seek-skill-gallery-indexes), and the 7.2 script's
  `AttachGalleryAbilityGroup` loop attaches nothing instead of index 0 three times.
- Catalogue: `GetHideAndSeekHunter`, `GetHideAndSeekMap` and `GetHideAndSeekPlayGalleryId` keep
  this crate with 0 fallbacks (were -1, official is `uint32_t`); `GetHideAndSeekPlayIndex` (0)
  and `GetHideAndSeekPlayerSkillList` (`{}`) move to `open-shen-script-feature-activity`;
  `GetHideAndSeekPreyUidList` stays `{}`.
- Tests (`open-shen-script-world-play`'s `hide_and_seek.rs`, through Lua on the crate harness with
  a map row on group 9): `the_play_reads_answer_0_and_empty_without_a_play`,
  `the_play_reads_follow_the_started_play`, `the_prey_list_holds_entered_players_but_the_hunter`;
  (`open-shen-script-feature-activity`'s `hide_and_seek.rs`, with a `HIDEANDSEEK` activity):
  `the_play_index_reads_the_owners_activity_counter`,
  `the_skill_list_is_empty_without_the_activity_play_or_camp`,
  `the_skill_list_answers_the_camps_indexes_and_empty_without_one`.
- In-game, on `hide_and_seek.rs` in each crate's `INDEX.md`: group 133002118 (scene 3,
  `V3_3/HideAndSeek_Gallery_V3`, map 1001039, gallery 7055) run with 034's `hideandseek start`
  under a scheduled `HIDEANDSEEK` 5111 with two players in one world.

### M8 tower defense bindings (batch 19, `open-shen-script-world-play`, `tower_defense.rs`)

Each matches official 3.4 `script_lib.cpp` over 051's mechanicus kind ("Mechanicus kind").
"The mechanicus play" is official `findPlay<MechanicusMultistagePlay>`: the play keyed
`(group_id, play_index)` in the frame's scene, of type 1, with no group lookup. The chess and
foundation calls find `findPlay<SceneMultistagePlay>` and then its `TowerDefensePlay` or
`TowerDefensePlayBase` part, which only the unbuilt chess and Irodori kinds add.

| Name | Lua arguments | Returns |
|---|---|---|
| `AddMechanicusBuildingPoints` | `(group_id, play_index, uid, delta)` | 0; -1 without the mechanicus play, or refused (uid not in it, an overflow, too few points) |
| `GetMechanicusBuildingPoints` | `(group_id, play_index, uid)` | the uid's points; 0 without the play or the uid |
| `SetMechanicusMonsterPoolVec` | `(group_id, play_index, pool)` | 0; -1 for a pool that is not a list of whole numbers (read first), or without the play |
| `GetMechanicusMonsterPoolVec` | `(group_id, play_index)` | the pool; `{}` without the play |
| `SetMechanicusChallengeState` | `(group_id, play_index, card_id, effect_id, state)` | -1: without the play, and with it, since no card is ever picked |
| `CreateFoundation` | `(param_list, config_id, point_config_id, main_group_id, play_index)` | 0 once the frame's group spawns `config_id`; -1 without the frame's group, the mechanicus play keyed `(main_group_id, play_index)`, or a spawn (already spawned, a dead one-off, no such config) |
| `CreateFoundations` | `(config_id_2_point, main_group_id, play_index)` | 0 once each named gadget with its point in the frame's group is spawned (others logged and skipped); -1 without the frame's group, a whole number map, or a chess play keyed `(main_group_id, play_index)` (051 "Mechanicus stages and values", WLD-387) |
| `AddChessBuildingPoints` | `(group_id, play_index, uid, delta)` | -1, as above |
| `GetChessBuildingPoints` | `(group_id, play_index, uid)` | 0, as above |
| `GetChessMonsterPoolIdVecByRound` | `(group_id, play_index, round)` | `{}`: no chess play exists |
| `SetChessMystery` | `(group_id, play_index, mystery)` | -1, as above |

- `CreateFoundation` follows official's five arguments; `param_list` and `point_config_id` are
  unread (the point feeds the foundation part of the gadget, 048's unbuilt `FoundationComp`, and
  official's `onFoundationCreated` only logs without one). AnimeGamesLua binds four.
- The chess and foundation calls answer their failure without reading the arguments: the play
  they need cannot exist (051, chess unbuilt). Each logs its failure as any refused call.
- `InitSceneMultistagePlay` now passes its `param_table` to 051's `init` as string keys with
  whole number values; the mechanicus kind reads `rounds` and `init_building_points`.
- Catalogue: `CreateFoundation` and `CreateFoundations` move from the gadget crate to this one.
  Fallbacks become official's failure values: `GetMechanicusBuildingPoints` and
  `GetChessBuildingPoints` 0 (were -1); `AddMechanicusBuildingPoints`,
  `SetMechanicusChallengeState`, `SetMechanicusMonsterPoolVec`, `AddChessBuildingPoints`,
  `SetChessMystery`, `CreateFoundation` and `CreateFoundations` -1 (were 0); the two pool reads
  stay `{}`.
- Tests (`tower_defense.rs`, through Lua on the crate's harness, which gains a dungeon row for
  scene 3 and a group 9 gadget outside its suite):
  `mechanicus_init_reads_its_table_and_needs_a_dungeon`,
  `mechanicus_building_points_are_added_subtracted_and_read`,
  `the_mechanicus_monster_pool_is_set_and_read_whole`,
  `set_mechanicus_challenge_state_finds_no_card`,
  `create_foundation_spawns_into_the_frames_group_under_the_play`,
  `the_chess_and_foundation_calls_fail_on_a_mechanicus_play`.
- In-game: none. 7.2 keeps the mechanicus and chess dungeons (7000 to 7013, 57, 7400 to 7411)
  but their controller module, `Common/V2_0/TowerDefense_Challenge_V2.0`, is empty, so nothing
  inits type 1 or 5 (079#tower-defense-controller-scripts).
### M8 death zone and regional play bindings (`open-shen-script-feature-exploration`, `regional_play.rs`)

Batch 2 of the M8 bindings. Official 3.4 serves all six from `PlayerRegionalPlayComp`, whose
death zone map, regional plays and play vars are built only from the server JSON configs
`death_zone/ConfigDeathZone.json` and `regional_play/ConfigRegionalPlay.json`, which no source
has (`079#death-zone-and-regional-play-configs`). Without them official's death zone map and var
maps stay empty and no play is ever created, so each name answers what official answers in that
state, and nothing is built behind them (069, `regional_play`). The owner is official
`Scene::getOwnPlayer`, the frame's `owner_uid` in the world.

| Name | Lua arguments | Returns |
|---|---|---|
| `GetDeathZoneStatus` | `(death_zone_id)` | -1: id 0 is official `findDeathZoneIdByGroupId` on the frame's group, any other id `findDeathZoneData` on the owner, and neither finds a zone |
| `ChangeDeathZone` | `(death_zone_id, {is_open})` | -1 for id 0 (as above), without the owner, with a boolean `is_open` (`setDeathZoneSwitch` fails on `findDeathZoneConfig`), or with a non-boolean `is_open` (official's throwing cast); **0** for any other id when the param is nil or no table, or has no `is_open`, which official skips |
| `GetRegionalPlayVarValue` | `(uid, var_type)` | **0.0**, a Lua float: official's `float`, 0.0 for an offline uid and for a var no play set |
| `SetRegionalPlayVarValue` | `(uid, var_type, value)` | -1: no play owns the var type (`findRegionalPlayVarJsonConfig`) |
| `AddRegionalPlayVarValue` | `(uid, var_type, value)` | -1, as above; official adds a positive value, subtracts a negative one and refuses 0, all through the same set |
| `SetDarkPressureLevel` | `(level)` | -1: the context uid's player has no last regional play, so no Michiae Matsuri play |

- The uid arguments are not looked up: official answers the same for an offline uid.
- `GetRegionalPlayVarValue` returns `f32`. The core's `Ret` gains `f32`, failing with 0.0 as
  `GetRegionalPlayVarValue` and the ability float getters do; `GetGadgetHpPercent` fails with
  -1.0, so not through it (test `a_failing_float_getter_returns_0` in `bind.rs`).
- Nothing is sent: `DeathZoneInfoNotify` lists the owner's death zone map and
  `PlayerDeathZoneNotify` the zone the player stands in, both empty without the config, and
  `EVENT_DEATH_ZONE_STATUS_CHANGE` follows only a switch. 7.2 maps no
  `MichiaeMatsuriDarkPressureLevelUpdateNotify`.
- Catalogue: the six names move from `stub only` to `open-shen-script-feature-exploration`.
  Fallbacks become official's failure values: `GetRegionalPlayVarValue` integer 0, the nearest
  `Fallback` to official's 0.0 float (was -1), `GetDeathZoneStatus` stays -1, the other four -1
  (were 0).
- Tests (`regional_play.rs`, through Lua on the crate's harness):
  `death_zone_status_is_minus_one_for_the_groups_zone_and_any_id`,
  `change_death_zone_is_0_only_for_an_id_without_is_open`,
  `change_death_zone_is_minus_one_without_the_scene_owner`,
  `regional_play_vars_read_a_float_0_and_refuse_every_write`,
  `set_dark_pressure_level_is_minus_one`.
- In-game, on `regional_play.rs` in the crate's `INDEX.md`: a `V3_0/DeathFieldStandard` group
  (133301142, scene 3) loads and logs that it has no death zone; the `V3_0/DeathFieldPlay` group
  133301302 (scene 3) adds its chest suite 4 when the core is used, and refreshes to its end suite
  3 only on its next load, with `ChangeDeathZone` refused both times. The Michiae
  Matsuri var add of group 177007001 (scene 7) waits on its server-only quest register exec.
  `GetRegionalPlayVarValue`, `SetRegionalPlayVarValue` and `SetDarkPressureLevel` have no live
  7.2 caller.

Death zones over the config: 017 reads the optional `Server/ConfigDeathZone.json` and 069's
`death_zone` keeps the owner's map, so the two death zone names follow official over it; the
rows above stay their answers for an empty config and map. Id 0 is the frame's group's zone
through `zone_of_group` (-1 without a frame group or when no zone lists it), then the owner is
needed (-1 without).

| Name | Returns |
|---|---|
| `GetDeathZoneStatus` | 1 or 0, the zone's `is_open` in the owner's map; -1 for a zone the map lacks |
| `ChangeDeathZone` | 0 when `set_switch` succeeds (a same-state switch included) or `is_open` is missing; -1 for a zone the config or the map lacks, or a non-boolean `is_open` |

A changed zone sends the world the owner's `DeathZoneInfoNotify` (069) and raises
`EVENT_DEATH_ZONE_STATUS_CHANGE` (param1 the zone, param2 `is_open` as 1 or 0, uid the owner's)
through `raise_now`, official `Group::handleEvent`, on each active group of the frame's scene
that the zone's `groupList` holds. The plays official tells or starts on a switch need the
regional play config and are not built. Tests: `death_zone_status_reads_the_owners_map_by_id_or_by_the_groups_zone`,
`death_zone_status_is_minus_one_for_a_zone_the_owners_map_lacks` (was
`death_zone_status_is_minus_one_for_the_groups_zone_and_any_id`),
`change_death_zone_switches_once_telling_the_world_and_the_zones_groups`, and
`change_death_zone_is_0_only_for_an_id_without_is_open` now expects 0 for `(0, {})`, the
harness's group 7 being in a zone.

Regional plays over the config: 017 reads the optional `Server/ConfigRegionalPlay.json` (official
3.4's in the live pack) and 069's `regional_play` holds each player's scene plays and vars, so the
four play names follow official over them; the rows of the first table stay their answers while
no play is held. The uid names an online player of this world (official `findOnlinePlayer`).

| Name | Returns |
|---|---|
| `GetRegionalPlayVarValue` | the var's value in the player's map (its guest map in another's world); 0.0 for an offline uid, an unknown var type or a var never set |
| `SetRegionalPlayVarValue` | 0 with the value clamped into 0 to the play's maximum; -1 for an offline uid, an unknown var type, a play not held, the light stone's energy (official `isVarCanBeModified` needs the widget, not built) or a maximum of 0 |
| `AddRegionalPlayVarValue` | as the set, over the var plus the value; -1 for 0 |
| `SetDarkPressureLevel` | 0 when the context uid's player stands in the frame's scene, its last play is held and is Michiae Matsuri's, and the level is a `MichiaeErosionAreaExcelConfigData` area; else -1 |

Tests: `regional_play_vars_read_0_and_refuse_writes_without_a_held_play` (was
`regional_play_vars_read_a_float_0_and_refuse_every_write`),
`regional_play_vars_of_the_michiae_play_clamp_into_its_range`,
`set_dark_pressure_level_needs_the_michiae_play_and_an_erosion_area` (was
`set_dark_pressure_level_is_minus_one`). In-game: group 177007001's `AddRegionalPlayVarValue`
(FEA-176) now answers 0 in scene 7.

### M8 scene play battle and Aster mid bindings (batch 18, `scene_play.rs`, `aster.rs`)

The thirteen scene play battle calls go through official `ScriptLib::findScenePlayBattlePtr`:
the frame's group (another scene group for a non-zero `group_id`), the scene owner, the
`MpPlayGroupExcelConfigData` play whose group list holds that group, the owner's
`PlayerScenePlayComp` play of that id, then its battle. A play only exists once an activity
action opens it (official `BaseActivity::execAction`), and its battle only once the owner's
invite flow or match ends (`PlayerScenePlayComp::onInviteFlowEnd`, `startScenePlayMatch`).
Every scene play invite and owner message has a 7.2 command id: `ScenePlayOwnerCheckReq` 21411
and `ScenePlayOwnerStartInviteReq` 22320 (009 11-24), their replies 1868 and 3522,
`ScenePlayOwnerInviteNotify` 9925, `ScenePlayGuestReplyInviteReq` 25808 and its reply 5236,
`ScenePlayGuestReplyNotify` 5176 and `ScenePlayInviteResultNotify` 4792. A battle still needs a
play that an activity action opens, and no 7.2 scene play opens outside one (071); the GM
`sceneplay open` (034) opens one. The battle is world-play's (051 "Scene play battles"); each
call answers from it, and official's value below for a missing battle, in
`open-shen-script-world-play`'s `scene_play.rs`.

| Name | Lua arguments | Official answer without a battle |
|---|---|---|
| `PrestartScenePlayBattle` | `({ group_id, progress_stage, ... })` | -1 |
| `FailScenePlayBattle` | `(group_id)` | -1 |
| `AddScenePlayBattleProgress` | `(group_id, add_progress)` | -1 |
| `GetScenePlayBattleProgress` | `(group_id)` | -1 |
| `GetScenePlayBattleStage` | `(group_id)` | -1 |
| `GetScenePlayBattleStageBeginProgress` | `(group_id)` | -1 |
| `GetScenePlayBattleType` | `(group_id)` | 0 (`OrZero`) |
| `GetScenePlayBattleHostUid` | `(group_id)` | 0 (`OrZero`) |
| `GetScenePlayBattleUidValue` | `(group_id, uid, key)` | -1 |
| `SetScenePlayBattleUidValue` | `(group_id, uid, key, value)` | -1 |
| `ScenePlayBattleUidOp` | `(group_id, config_id, {uid}, op, param_str, {param}, {target}, index, duration)` | -1 (also for an empty or unreadable list) |
| `SetScenePlayBattlePlayTeamEntityGadgetId` | `(group_id, gadget_id)` | -1 |
| `CreateScenePlayGeneralRewardGadget` | `({ group_id, config_id })` | -1 |

- A wrong argument answers the same value through `bind`. `BigAster.lua` (gadget 70900361,
  config 413001 of group 133001413) is the only 7.2 caller: `AddScenePlayBattleProgress` with
  the team's Aster energy, a float; -1 either way.
- `CreateAsterMidGeneralRewardGadget` (`({ config_id, difficulty_id })`, in
  `open-shen-script-feature-activity`'s `aster.rs`) needs no battle. In official's order: the
  frame's group, the scene owner in the world (official `Group::getOwnerPlayer`), both keys whole
  numbers, then the `AsterMidDifficultyExcelConfigData` row (017); each missing is -1. A dead
  one-off of that config answers 0 and makes nothing. Otherwise the frame group's gadget of that
  config is made (`spawn_by_config`; a failed spawn is -1) and gets 048's `GeneralReward` with
  the row's `reward_id`, its `drop_id` at drop num 1 (which official's take pays instead of the
  reward id) and its `resin`, for every player of the world (official `World::foreachPlayer`),
  shown on its appear without a notify; 0. No Aster activity check, as official. Item limit 85
  is not held (048), and `PlayerWorld::onCreateRewardPoint` is not built, as for the slab camp.
- Catalogue: `CreateAsterMidGeneralRewardGadget` moves from `stub only` to the activity crate.
  Fallbacks become official's failure values: `GetScenePlayBattleType` and
  `GetScenePlayBattleHostUid` 0 (were -1); `PrestartScenePlayBattle`, `FailScenePlayBattle`,
  `AddScenePlayBattleProgress`, `ScenePlayBattleUidOp`, `SetScenePlayBattleUidValue`,
  `SetScenePlayBattlePlayTeamEntityGadgetId`, `CreateScenePlayGeneralRewardGadget` and
  `CreateAsterMidGeneralRewardGadget` -1 (were 0).
- Tests (`scene_play.rs` through Lua on group 9 of the crate's harness):
  `every_scene_play_battle_name_is_bound_before_its_first_call`,
  `scene_play_battle_calls_fail_without_a_battle`,
  `scene_play_battle_calls_answer_the_same_for_wrong_arguments`. (`aster.rs`, on group 7 of the
  activity harness with Aster difficulty 1):
  `create_aster_mid_general_reward_gadget_gives_every_world_player_the_difficulty_drop`,
  `create_aster_mid_general_reward_gadget_is_minus_one_for_a_bad_table_difficulty_or_config`,
  `create_aster_mid_general_reward_gadget_is_zero_for_a_dead_one_off`.
- In-game, on `scene_play.rs`'s entry: `BigAster.lua`'s `AddScenePlayBattleProgress` once
  something loads group 133001413. `aster.rs` has none: no 7.2 script calls it.

### M8 Irodori chess and fleur fair bindings (batch 20, `open-shen-script-world-play`)

Each matches official 3.4 `script_lib.cpp`. The Irodori chess calls find
`findPlay<SceneMultistagePlay>` keyed `(group_id, play_index)` (or `main_group_id`) and then its
`IrodoriTowerDefensePlay` part; the fleur fair calls find `findPlay<FleurFairMultistagePlay>`.
Both kinds are built: 051 "Irodori chess play" (WLD-389) and "Fleur fair play" (WLD-349).

| Name | Lua arguments | Returns |
|---|---|---|
| `AddIrodoriChessBuildingPoints` | `(group_id, play_index, delta)` | 0, 9254 for too few points, -1 past the maximum or without an Irodori chess play keyed `(group_id, play_index)` |
| `GetIrodoriChessBuildingPoints` | `(group_id, play_index)` | the play's points; 0 without the play |
| `GetIrodoriChessSelectedCards` | `(main_group_id, play_index)` | the entry's cards; `{}` without the frame's group or the play |
| `DestroyIrodoriChessTower` | `(entity_id, main_group_id, play_index)` | 0 once a tower gadget (a gear's gadget) is killed; -1 without the frame's group, the play, the entity or for another gadget |
| `ForceSetIrodoriFoundationTowers` | `(config_id_to_gear, main_group_id, play_index)` | -1: the foundation part (048's `FoundationComp`) is not built |
| `AddIrodoriChessTowerServerGlobalValue` | `(main_group_id, play_index, gadget_id, sgv_table)` | 0 once the values are added to the tower's kept ones, gadget 0 to every gear's gadget; -1 without the frame's group, the play, for a gadget outside the gears or a key hashing to 0 |
| `GetFleurFairMultistagePlayGalleryIdVec` | `(group_id, play_index)` | the gallery drawn per room; `{}` without a fleur fair play keyed `(group_id, play_index)` |
| `SetFleurFairMultistagePlayBuffEnergy` | `(group_id, play_index, uid, value)` | 0 once set (capped at the section's limit); -1 without the play |
| `AddFleurFairMultistagePlayBuffEnergy` | `(group_id, play_index, uid, delta)` | 0 once added, a negative delta floored at 0; -1 without the play |
| `GetFleurFairMultistagePlayBuffEnergy` | `(group_id, play_index, uid)` | the uid's energy; 0 without the play or the uid |
| `FinishFleurFairGalleryStageByUid` | `(group_id, play_index, uid, is_last_player)` | 0 in a gallery stage with the uid in the scene; -1 otherwise or without the play |
| `GetFleurFairMultistagePlayGalleryTempValue` | `(group_id, play_index, key)` | 0: only official's unbuilt GM overrides set values |
| `GetFleurFairDungeonSectionId` | `()` | 0 outside a dungeon or without the opening activity; else 062's latest section (`open-shen-script-feature-activity`) |

- The Irodori calls go in `tower_defense.rs` beside the chess calls, sharing their no-play
  failure; the fleur fair calls and `GetFleurFairDungeonSectionId` in a new `fleur_fair.rs`.
  `GetFleurFairDungeonSectionId` is class `Activity`; once 017 loaded the section execs it moved
  to `open-shen-script-feature-activity`'s `fleur_fair.rs` over 062's `latest_dungeon_section`
  (catalogue provider `ACTIVITY`).
- Official's checks before the play (the frame's group, the Irodori tower gadget and ability
  string checks of `AddIrodoriChessTowerServerGlobalValue`, the dungeon scene of the section
  read) end in the same values, so none is built.
- Catalogue: `ForceSetIrodoriFoundationTowers` and `GetFleurFairDungeonSectionId` move from
  `stub only` to this crate. Fallbacks become official's failure values:
  `GetFleurFairDungeonSectionId`, `GetFleurFairMultistagePlayBuffEnergy`,
  `GetFleurFairMultistagePlayGalleryTempValue` and `GetIrodoriChessBuildingPoints` 0 (were -1);
  `AddFleurFairMultistagePlayBuffEnergy`, `SetFleurFairMultistagePlayBuffEnergy`,
  `FinishFleurFairGalleryStageByUid`, `AddIrodoriChessBuildingPoints`,
  `AddIrodoriChessTowerServerGlobalValue`, `DestroyIrodoriChessTower` and
  `ForceSetIrodoriFoundationTowers` -1 (were 0); the two lists stay `{}`.
- Tests, through Lua on the crate's harness in the mechanicus dungeon with a mechanicus play
  keyed `(9, 1)`, so a play of another kind at the key still fails, and an init of type 6 or 2
  answering -1 first: `the_irodori_chess_calls_answer_officials_failure` (`tower_defense.rs`),
  `the_fleur_fair_play_calls_answer_officials_failure` and
  `the_fleur_fair_section_is_0_in_and_out_of_a_dungeon` (`fleur_fair.rs`). Since WLD-389 the
  first is `the_irodori_chess_calls_fail_without_the_play`, beside
  `irodori_chess_points_cards_and_tower_values_read_the_play` in an Irodori chess dungeon. Since
  WLD-349 the second is `the_fleur_fair_play_calls_fail_without_the_play`,
  beside `the_fleur_fair_calls_read_and_change_the_play` in a fleur fair dungeon.
- In-game: none here; WLD-349 and WLD-389 hold the checks. The pack's `Common/WindFlora_Main`
  inits type 2 and its gallery scripts call the fleur fair names
  (079#fleur-fair-dungeon-params-and-section-execs); `Common/V2_6/TowerDefense_Challenge_V3.0`
  inits type 6 and it and its gear module call the Irodori chess names
  (079#tower-defense-controller-scripts).

### M8 custom dungeon and stake record bindings (batch 22, `open-shen-script-feature-ugc`, `open-shen-script-world-home`)

Batch 22 of the M8 bindings; no 7.2 script calls any of the six. Each answers what official 3.4
`script_lib.cpp` answers in the only state this server can reach, and nothing is built behind
them (073, 052):

- The five custom dungeon names read official `PlayerCustomDungeonComp::cur_dungeon_ptr_` on the
  scene owner, which only entering a custom dungeon sets. 073 answers every custom dungeon
  request "not open", the 7.2 numbering maps none of them, and no source holds the custom dungeon
  tables or stages (`079#custom-dungeon-tables-and-stages`), so the owner is never in one.
- `UpdateStakeHomePlayRecord` ends in official `HomeGroupRecordComp::addRecord` for the frame's
  group, which creates the group's record from the record type of the furniture that placed the
  group. That furniture comes from the home furniture group configs
  (`079#home-furniture-group-configs`), so no home group loads, no record exists and none can be
  created. Superseded by 052's group records: with the configs in the pack it adds the play and
  answers 0 (Progress, `feat/world-home-galleries`).

| Name | Lua arguments | Returns |
|---|---|---|
| `EnterCustomDungeonOfficialEdit` | `(room_id)` | 11057 (`NOT_IN_CUSTOM_DUNGEON`) in a dungeon scene with its owner; -1 in any other scene or without the owner |
| `GetCurrentCustomDungeonParamVec` | `()` | `{}` |
| `GetCurrentCustomDungeonForbidSkill` | `()` | false |
| `GetCustomDungeonOpenRoomVec` | `()` | `{}` |
| `GetCustomDungeonCoinNum` | `()` | 0 |
| `UpdateStakeHomePlayRecord` | `(uid_list)` | -1 (0 with 052's records) |

- "Dungeon scene" is official `dynamic_pointer_cast<DungeonScene>`: a scene whose `SceneRoot`
  kind is `Dungeon`. The owner is official `Scene::getOwnPlayer`, the frame's `owner_uid` in the
  world. The other four answer the same in or out of a dungeon, so they check neither.
- Each answer goes through `bind`'s failure path, so it is logged as a refused call naming the
  missing state, except the 11057, which official returns as a value.
- `UpdateStakeHomePlayRecord` reads no argument: its home scene, uid list and player checks each
  fail with -1 too, and the record lookup fails after them.
- The crates add only the core's `PLUGIN`, not their provider's: neither binding reads provider
  state yet. 022's `script-feature-ugc` and `script-world-home` still need `feature-ugc` and
  `world-home`, and the game registers each right after its provider (`script-world-home` after
  `script-world-play`, as world-home is registered before the script crates).
- `Retcode` gains `NOT_IN_CUSTOM_DUNGEON` (11057), 003's list.
- Catalogue: the five custom dungeon names move from `stub only` to
  `open-shen-script-feature-ugc`. Fallbacks become official's failure values:
  `EnterCustomDungeonOfficialEdit` and `UpdateStakeHomePlayRecord` -1 (were 0),
  `GetCustomDungeonCoinNum` 0 (was -1); the other three stay `{}` or false.
- Tests, through Lua on each crate's harness (scene 3 spawned as the test's scene kind, group 7
  running the call): `custom_dungeon.rs`
  `enter_official_edit_is_not_in_custom_dungeon_in_a_dungeon_scene`,
  `enter_official_edit_is_minus_one_outside_a_dungeon_or_without_the_owner`,
  `the_custom_dungeon_reads_answer_no_current_custom_dungeon`; `home.rs`
  `update_stake_home_play_record_is_minus_one`.
- In-game: none. No 7.2 script calls the six and no console command runs a group Lua call.

### Staging

Stages follow the roadmap and the counts. Each item: stage, milestone, what it adds, and the
cumulative share of 7.1 calls it covers.

1. M2 scene content, 94.9%: log; group variables, suites, refresh, timers, time axes, flow
   suites, `ExecuteGroupLua`; region counts; gadget states, create, worktops, platforms; monster
   create and counts; entity kill and remove; reminders and camera looks (`fns/client.rs`),
   scene uid list, server time; `MarkPlayerAction`; challenges.
2. M3 combat, 95.6%: server global values, HP, ability values, team values, monster tides,
   authority; `SetIsAllowUseSkill` on 044's skill lock.
3. M5 quests, 98.1%: the quest class, scene and level tags, cutscenes, weather areas, scene
   points (057's hiding and locks), point-array moves (041), transfers, seal battles, gallery
   stage A; `ActiveGadgetItemGiving`, though its class
   is activity, through 060's `giving::activate_gadget` with the scene owner (official
   `getOwnPlayer`).
4. M6 co-op, 98.1%: `CheckIsInMpMode`, per-uid functions; eye points and group vision types
   through 040's API.
5. M7 dungeons, 98.5%: the dungeon class, tower functions, gallery stage B.
6. M8+: play, home, and blossom and hunting through 069. Activity-class functions stay
   catalogue stubs until a batch binds them (human, 2026-11-21: every `ScriptLib` function).

Stubs make every stage safe to ship: an unbound function logs once and returns its fallback.

### Unbuilt names by milestone

The names the stage 1 builders left unbound, with what each waits for (human, 2026-11-19: the
coordinator assigns them; catalogue-M2 rows stay M2 unless no M2 plan can provide them). The
catalogue's `Milestone` column matches this table. Built since and left out: `StartPlatform`,
`StopPlatform`, `SetPlatformRouteId`, `GetPlatformArrayInfoByPointId`, the five flow suite calls,
the four logic state calls, `GoBackGroupSuite`, persistent `CreateMonster`,
`SetEntityServerGlobalValueByConfigId` and `SetEntityServerGlobalValueByEntityId`, the M3 tide,
HP and global value calls of `open-shen-script-world-gadget` and its five pool tide calls.
`SetEntityServerGlobalValueByConfigId` and `SetEntityServerGlobalValueByEntityId`,
`UnfreezeGroupLimit`.
`StopPlatform`, `SetPlatformRouteId`, `GetPlatformArrayInfoByPointId`, `CreateGather`,
`CreateMonsterByConfigIdByPosByBornType`. `LockForce` and `UnlockForce`. `CreateGadgetWave` and
`DelAllSubEntityByOriginOwnerConfigId`. `GetGatherConfigIdList`.

| Name | Needs | Milestone |
|---|---|---|
| `ActiveChallenge`, `AddChallengeDuration`, `AddChallengeProgress`, `AttachChildChallenge`, `CreateFatherChallenge`, `EndFatherChallenge`, `GetChallengeTransaction`, `IsChallengeStartedByChallengeId`, `IsChallengeStartedByChallengeIndex`, `ModifyFatherChallengeProperty`, `PauseChallenge`, `SetChallengeDuration`, `SetChallengeEventMark`, `StartChallenge`, `StartFatherChallenge`, `StopChallenge` | 047's M2 slice (002) | M2 |
| `CreateGather` | official `CreateGather` read against 048's gather points; no 7.1-era call | M2 |
| `CreateMonsterByConfigIdByPosByBornType` | a born type input on world-gadget's group monster builder (049) | M2 |
| `AddExtraFlowSuite`, `GoToFlowSuite`, `KillExtraFlowSuite`, `RemoveExtraFlowSuite`, `SetFlowSuite` | 019's `GroupScript` `io_type` and `suite_disk`, then 046's flow groups | M2 |
| `GetGroupLogicStateValue`, `GetGroupLogicStateValueByGroup`, `SetGroupLogicStateValue`, `SetGroupLogicStateValueByGroup` | 019's `VariableScript.variable_type` | M2 |
| `GoBackGroupSuite` | a 046 suite change log (official `Group::rollback`) | M2 |
| `CreateMonster` (persistent) | 046's `persistent_extra` (save field 12), so a monster made outside its suites is saved and re-created | M2 |
| `GetPlatformPointArray`, `SetPlatformRouteIndexToNext` | 048 route simulation (the scene 3 routes in the pack) | M2 |
| `ExecuteGadgetLua`, `GadgetLuaNotifyGroup`, `GetContextGadgetConfigId`, `GetContextGadgetEntityId`, `GetGadgetState`, `ResetGadgetState`, `SetGadgetState` | the `GadgetLuaCall` executor (official `getGadgetPtr` on the context gadget) | M2 |
| `GetGadgetArguments` | the `GadgetLuaCall` executor and the gadget script arguments | M2 |
| `GetGadgetStateBeginTime` | the `GadgetLuaCall` executor (048's `state_begin_time` is built; official has only the context form) | M2 |
| `GetGearStartValue`, `GetGearStopValue`, `SetGearStartValue`, `SetGearStopValue` | the `GadgetLuaCall` executor (official reads the context gadget; 048's `gear_value` and `set_gear_value` are built) | M2 |
| `SetPlatformPointArray` (on a monster) | 049 monster routes (official `Monster::setupMonsterRoute`) | M2 |
| `EVENT_PLATFORM_REACH_POINT` (an event, no catalogue row) | 048 route simulation; blocks the end of every seelie puzzle | M2 |
| `SetGadgetTalkByConfigId` | 048's `TalkState` and its notify | M2 |
| `CloseClimateArea`, `ModifyClimatePolygonParamTable` | 039 climate areas (official `Scene::modifyClimateAreaType` against `findClimateAreaConfig`, the climate grid and the climate meter), none loaded or built | M2 |
| `LockForce`, `UnlockForce` | 057's force record (`set_force`, `ForceState`); official `Scene::lockForce`/`unlockForce` erase from or insert into the scene's unlocked force set, send `SceneForceLockNotify` or `SceneForceUnlockNotify { is_add: true }` to the scene, and are -1 when nothing changes; world-scene's `OwnedSceneBin` reserves fields 4 to 6 for that record; see Open questions | M2 |
| `CreateGadgetWithGlobalValue`, `CreateMonsterWithGlobalValue` | server global values (044, 045) | M3 |
| `AddEntityGlobalFloatValueByConfigId`, `AddEntityGlobalFloatValueByEntityId`, `CreateGadgetWithGlobalValue`, `CreateMonsterWithGlobalValue` | server global values (044, 045) | M3 |
| `CreateGadgetByParamTable` | server global values (`sgv_key`, `sgv_value`) from the 044 and 045 ability runtime | M3 |
| `AutoMonsterTide`, `PauseAutoMonsterTide` | a 046 tide API matching official `MonsterTideComp::addMonsterTide` (an existing index refused, total 0 is infinite, the `checkAndAddTideMonster` return) | M3 |
| `ContinueAutoMonster` | the same tide API, resuming with `checkAndAddTideMonster`'s result; only `AutoMonsterTide` starts a tide it can continue | M3 |
| `EndMonsterTide` | 046's `finishMonsterTide` with `end_type` | M3 |
| `KillMonsterTide` | 046's `delMonsterTide` | M3 |
| `DropSubfield` | 049 drop subfields on the context gadget or monster | M3 |
| `GetGadgetHpPercent`, `GetMonsterHp`, `GetMonsterHpPercent`, `SetGadgetHp`, `SetMonsterHp` | 042 HP props | M3 |
| `LockMonsterHp`, `UnlockMonsterHp` | the 042 HP lock | M3 |
| `AddEntityGlobalFloatValueByConfigId`, `AddEntityGlobalFloatValueByEntityId` | server global values (044, 045) | M3 |
| `DropSubfield` | a subfield drop runtime: official reads the context gadget's or monster's ability `subfield` config and rolls its drop tree; nothing here holds either | M3 |
| `ForceRefreshAuthorityByConfigId`, `TryReallocateEntityAuthority` | authority reallocation (039, 043) | M3 |
| `GetGadgetAbilityFloatValue`, `GetGadgetAbilityUIntValue`, `GetMonsterAbilityFloatValue` | 044 ability values | M3 |
| `UnfreezeGroupLimit` | the scene point group limit (official `Scene::unfreezeGroupLimit`: the scene's `group_unlimit_point_set` and `UnfreezeGroupLimitNotify`, 057's scene points) | M5 |
| `ChangeToTargetLevelTagWithParamTable`, `GetCurrentLevelTagVec`, `IsLevelTagChangeInCD` | their official bodies read against `ChangeToTargetLevelTag`'s cooldown (`fns/level_tag.rs`) and 017's `LevelTagGroupsRow`; outside the follow-up batch | M5 |
| `ActivateDungeonCheckPoint` | a public 050 activation of a way or slip revive point by scene, with the way point notify (`points.rs`' `activate` is private and keyed by player) | M7 |
| `GetDungeonTransaction` | 050 keeping official `DungeonScene::transaction_` on the instance | M7 |
| `GetDungeonTeamPlayerNum` | 050 keeping the entry team uid set (official `team_uid_set_`) apart from `DungeonScene.players` | M7 |
| `EnterPersistentDungeon` | an arrival position on 050's `EnterPlan` and the seam's player-side entry checks (032) | M7 |
| `GetOpeningDungeonListByRosterId` | a player-side dungeon roster read (official `PlayerDungeonComp::getDungeonSetByRosterID`) | M7 |
| `TowerCountTimeStatus`, `TowerMirrorTeamSetUp` | 050's tower runtime (`tower.rs`, `TowerRun`) | M7 |
| `GadgetPlayUidOp`, `GetGadgetPlayUidValue`, `SetGadgetPlayUidValue` | gadget play uid values (official `GadgetPlayComp`, 051) | M8 |

## Persistence

None. Group variables and timers belong to 046; nothing in a call frame outlives the call.

## Events and intents

- Executes intents: `AbilityLuaCall` (045). Trigger bodies run in 046.
- Publishes: nothing for `AbilityLuaCall`; a non-zero return only logs, as official.
- Subscribes: 048's `GearTicked` (`script-world-gadget`, the controller's `OnTimer`).
- Registers the `ExecuteGadgetLua` ability action executor (`script-world-gadget`).
- Through bindings it causes owners' events (quest progress, gadget state changes, dungeon
  settles); it defines no domain events of its own (032 mechanism 7).

## Packets

Sent here (`fns/client.rs`, stateless but for a delayed camera look): `DungeonShowReminderNotify`,
`BeginCameraSceneLookNotify`, `BeginCameraSceneLookWithTemplateNotify`, `CutSceneBeginNotify`,
`ShowClientTutorialNotify`, `ShowClientGuideNotify`, `ShowCommonTipsNotify`,
`CloseCommonTipsNotify`, `ShowTemplateReminderNotify`, `ScenePlayerSoundNotify`. Other bindings call functions that send their owners' packets. Packet
order follows Lua call order within a trigger, since every send is an outbox push in call order.

## Data

The `Scripts/` tree of the pack: for 7.2 the 7.1-era decompiled set from AstaPS-Resource (human
ruling), where 189 of 395 common modules are stubs (019). Functions only those stub modules call
cannot be tested in-game until 018 fills them.

## Tests

Unit tests (a test world with stub providers and a real `Vm` from 019):

- `bind.rs`: `a_binding_reads_the_frame_not_the_context_table`,
  `a_failing_status_binding_returns_minus_one`, `a_failing_getter_returns_minus_one`,
  `a_failing_list_getter_returns_an_empty_table`,
  `a_wrong_argument_type_returns_the_failure_and_the_action_continues`,
  `a_missing_argument_returns_the_failure_and_the_action_continues`,
  `a_context_that_is_not_a_table_returns_the_failure`,
  `a_context_kept_past_its_call_returns_the_failure_and_the_action_continues`,
  `binding_errors_are_logged_on_powers_of_two`.
- `open-shen-script-world-gadget` `platform.rs`:
  `a_wrong_argument_type_returns_the_failure_triple_and_the_action_continues`.
- `unimplemented.rs`: `an_unbound_catalogue_function_returns_its_fallback`,
  `an_unknown_scriptlib_name_returns_zero`, `a_stub_logs_once_per_name`.
- `lib.rs`: `binding_a_name_twice_fails_the_install_naming_it`,
  `a_name_whose_binding_crate_is_absent_is_a_stub` (the core alone, without
  `open-shen-script-world-home`: `StartHomeGallery` returns 0 and logs once).
- `frame.rs`: `a_binding_inside_a_trigger_reads_current_call`,
  `a_pushed_frame_wins_over_current_call`.
- `exec.rs` (driving 046's `evaluate` with `ScriptLib` installed):
  `a_binding_called_from_a_trigger_acts_on_the_trigger_group`,
  `events_raised_inside_an_action_run_after_it_returns`.
- `gadget.rs`: `a_controller_call_runs_with_the_gadget_group_as_its_own`,
  `a_missing_function_is_false_and_a_missing_script_no_controller`,
  `a_failing_controller_counts_as_run_and_pops_its_frame`,
  `gadget_lua_notify_group_raises_on_the_group_with_the_gadget_as_source`,
  `gadget_lua_notify_group_without_a_group_is_minus_one`.
- `open-shen-script-world-gadget` `controller.rs`:
  `execute_gadget_lua_runs_on_client_execute_req_in_the_gadget_group`,
  `the_ability_action_runs_the_entity_controller_with_the_modifier_owner_as_param3`,
  `every_controller_call_starts_from_a_fresh_chunk`,
  `execute_gadget_lua_from_a_trigger_runs_the_found_gadget_and_returns_its_status`.
- `exec.rs` (nesting): `execute_group_lua_runs_the_target_and_returns_its_result`,
  `execute_group_lua_passes_the_caller_context_as_prev_context`,
  `bindings_inside_a_nested_call_see_the_target_group`,
  `nesting_past_the_depth_limit_returns_minus_one`,
  `execute_group_lua_on_an_unloaded_group_returns_minus_one`.
- `catalogue.rs`: `the_catalogue_is_sorted_and_has_no_duplicates`,
  `every_binding_name_is_in_the_catalogue`.
- `tests/catalogue.rs` (pack-gated): `every_function_the_pack_calls_is_in_the_catalogue`, which
  also prints the called names that are `Unrecovered` or not in the catalogue.
- `open-shen-script-player-quest` `quest.rs`: `add_quest_progress_notifies_only_the_scene_owner`,
  `add_quest_progress_with_an_empty_key_returns_minus_one`.
- `open-shen-script-world-dungeon` `dungeon.rs`: the thirteen tests under "M7 dungeon bindings".
- `open-shen-script-world-play` `gallery.rs` and `seal.rs`: the twelve tests under "M8 play
  bindings".
- `open-shen-script-feature-exploration` `blossom.rs` and `owner.rs`: the ten tests under "M8
  exploration bindings"; `fishing.rs` and the core's `fns/chain.rs` and `fns/scene.rs`: the five
  tests under "M8 world record bindings".
- `open-shen-script-feature-activity` `activity.rs`: the five tests under "M8 activity
  bindings".
- `open-shen-script-feature-activity` `effigy.rs`: the nine tests under "M8 effigy and slab
  bindings".
- `open-shen-script-feature-activity` `exhibition.rs`: the nine tests under "M8 exhibition
  bindings".
- Per binding: one test where the binding has logic of its own (argument tables with optional
  fields); pure delegations get none (testing.md).

In-game checks live in `docs/CATALOGUE.md` (3, World: groups and scripts, unless named) under
the feature each proves:

- `open-shen-script-world-gadget` `gadget.rs`: WLD-190, WLD-192; `platform.rs`: WLD-199.
- `fns/challenge.rs`: WLD-189.
- `open-shen-script-player-quest` `quest.rs`: QST-84.
- `fns/vision.rs`: WLD-66.
- `unimplemented.rs`: WLD-156.
- `open-shen-script-world-dungeon` `dungeon.rs`: DUN-32.
- `open-shen-script-world-play` `gallery.rs` and `seal.rs`, `open-shen-script-feature-exploration`
  `blossom.rs` and `owner.rs`: WLD-325 (gallery 9001 of group 133217160), WLD-391 (the seal of
  group 133001106), WLD-233 (the blossom of group 133001375), FEA-170 (the Aranara mailbox of
  group 133301087), FEA-140 (the offering gadget of group 133008191).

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

- [x] Core crate skeleton, `PLUGIN` adding world-group's (the stage 1 dependencies under Crates);
  add to `crates/INDEX.md`.
- [x] `catalogue.rs` generated once from the counts above (all 465 names) with its tests.
- [x] `frame.rs`, `cx.rs`, `bind.rs` with the conversion and return tests.
- [x] `unimplemented.rs` with stub tests; `init_world` pushes the installer that creates
  `ScriptLib` into 046's `VmInstallers`; `script_lib` and the public binding API; the
  double-binding and absent-binding-crate tests.
- [x] One binding crate skeleton per provider as each is first needed: `Cargo.toml` depending on
  `open-shen-script`, the provider and the crates listed under Crates only, `PLUGIN` adding both,
  `init_world` pushing its installer; add each to `crates/INDEX.md` and the workspace members,
  matching 022's `script-<provider>` feature.
- [x] `frame.rs` against 046's `CurrentCall`; trigger-call tests through 046's `evaluate`.
- [x] Nested `ExecuteGroupLua` on 019's `ENVS_REGISTRY`.
- [x] Stage 1 bindings, one class file per sitting: log, group, region, scene, challenge, entity;
  `gadget.rs` and `monster.rs` in `open-shen-script-world-gadget`; record the in-game items.
- [x] Stage 1 core bindings whose provider is on main: log, group variables (own and by group),
  extra suites, `GoToGroupSuite`, `RefreshGroup`, group timers, time axes, `GetContextGroupId`,
  `ExecuteActiveGroupLua`, `ShowReminder`, `GetSceneUidList`, `GetServerTime`,
  `MarkPlayerAction`, `MarkGroupLuaAction`, `KillEntityByConfigId`, `RemoveEntityByConfigId`.
- [x] Stage 1 `KillGroupEntity` and `ShowReminderRadius`.
- [x] `open-shen-script-world-gadget` skeleton, its `PLUGIN` registered in the game after the
  core's under the facade's and game's `script-world-gadget` feature, and the eight stage 1
  gadget bindings in the table above with their tests; platforms wait for 048's, the
  context-gadget functions for the `GadgetLuaCall` executor, `monster.rs` for 049.
- [x] Stage 1 `monster.rs`, the rest of the gadget class whose provider is on main and the core
  entity getters, as the monster and entity section above lists them.
- [x] `EndAllTimeAxis` with a 046 call ending every axis of a group (slice B below).
- [x] Stage 1 region class (`GetRegionEntityCount`, `GetRegionConfigId`, `IsInRegion`) in
  `fns/region.rs`.
- [x] Stage 1 group class slice B: `EndAllTimeAxis`, millisecond `InitTimeAxis`, `SetGroupDead`,
  `IsGroupDead`, `RecoverDeadGroup`, `IsGroupRegisteredInCurScene`, `GetCurTriggerCount`,
  `CheckIsInGroup`, `GetGroupSuite`, the three group temp value calls, `CreateGroupTrigger`, and
  `Scene::findGroup` loading for by-group calls and `ExecuteGroupLua`.
- [x] Stage 1 challenge class with 047. Built: `crates/open-shen-script/src/fns/challenge.rs`.
- [x] Flow suite calls, logic state calls and `GoBackGroupSuite` in `fns/group.rs`, tests first.
- [x] The gadget crate's by-group calls load a registered group (`load_group_or_own`,
  `load_group_in_scene`); 1 test, seen failing first.
- [x] Persistent `CreateMonster` through 046's `persistent_extra`; 1 test, seen failing first.
- [x] Stage 1 `BeginCameraSceneLook` and its template variant (delayed sends, `look_configid`),
  Duplicate of the ticked line below; built in `crates/open-shen-script/src/fns/client.rs`.
- [x] Stage 1 challenge class with 047, flow suites with 046's flow groups (019 `io_type` and
  `suite_disk`). Built: `crates/open-shen-script/src/fns/challenge.rs` and the flow suite calls in
  `fns/group.rs`.
- [x] Stage 1 `BeginCameraSceneLook` and its template variant (delayed sends, `look_configid`),
  `sendShowCommonTipsToClient` and `sendCloseCommonTipsToClient`.
- [x] The other buildable catalogue-M2 names: `ShowClientGuide`, `ShowClientTutorial`,
  `ShowTemplateReminder`, `ScenePlaySound`, `GetSceneOwnerUid`, `GetGameHour`,
  `GetGameTimePassed`, `GetServerTimeByDate`, `GetServerTimeByWeek`, `GetGmtOffset`,
  `GetPlayerItemNum`, `ShowCommonPlayerTips`, `NotifyAllPlayerPerformOperation`,
  `SetPlayerInteractOption`, `SetEnvironmentEffectState`, `IsPlayerTransmittable`,
  `GetSceneTimeSeconds`, `GetTimeOffsetSec`, and the `KeepRotType` global.
- [x] Pass `INVOLVE_ONLY_SINGLE` dungeons in `GetHostQuestState` once 050's dungeon def reaches
  the scene, and flip the `Dungeon` case in
  `get_host_quest_state_reads_the_owner_in_a_player_scene_only` with it.
- [x] Switch the policy path and the monster list of `KillGroupEntity`, and
  `KillEntityByConfigId`, to a kill-if-alive remove mode once 046 and 048 have one; the gadget
  list stays `Kill`, which leaves an HP-less gadget with no death.
- [x] Register `open_shen_script::PLUGIN` in the game's stock plugins after world-group's (022,
  030); until then no `ScriptLib` exists in the game and no in-game check can run.
- [x] Stages 2 to 5 with their milestones, each class in the binding crate the table above names
  (`player-quest` at M5, `world-dungeon` at M7): `SetIsAllowUseSkill` on 044 at M3; scene point
  hiding and locks on 057 and point-array moves on 041 at M5; eye points and group vision types
  on 040 at M6; the `AbilityLuaCall` executor with 044, its `Gadget` and `OwnerGadget` calls
  through `call_gadget` on the captured `LuaCallSrc::gadget_id`, with a test where the source
  gadget is despawned before the intent settles.
- [x] Stage 6: `open-shen-script-world-home` and the framework functions in
  `-feature-activity`; other activity functions stay stubs.
- [x] Stage 6: `open-shen-script-feature-widget` with the three widget names, as designed under
  "M8 widget bindings", with its facade and game features; tests first.
- [x] Stage 6: `open-shen-script-world-play` and `open-shen-script-feature-exploration`, as
  designed under "M8 play bindings" and "M8 exploration bindings", with their facade and game
  features; the core exports `refresh_group`; tests first.
- [x] `open-shen-script-feature-activity` with `GetActivityOpenAndCloseTimeByScheduleId`,
  `GetActivityDayIndexByScheduleId`, `TryRecordActivityPushTips` and
  `GetTreasureSeelieDayByGroupId`, as designed under "M8 activity bindings", with its facade and
  game features; tests first.
- [x] `exhibition.rs` in `open-shen-script-feature-activity` with the eleven exhibition
  functions, as designed under "M8 exhibition bindings"; the catalogue rows moved; tests first.
- [x] Batch 5: `SetPlayerStartGallery`, `SetHandballGalleryBallPosAndRot`,
  `GetCoinCollectGalleryPlayerSkillInfo`, `InstableSprayRandomBuffs` and
  `InstableSprayGetSGVByBuffId`, as designed under "M8 play bindings"; tests first.
- [x] Batch 8: the four gallery ability group calls and `FailMistTrialDungeonChallenge` and
  `SetMistTrialServerGlobalValue`, as designed under "M8 gallery ability and mist trial
  bindings"; tests first.
- [x] `CreateBlossomChestByGroupId`, `RefreshHuntingClueGroup` and
  `GetHuntingMonsterExtraSuiteIndexVec` in `open-shen-script-feature-exploration`, tests first.
- [x] `GetChainLevel`, `SetChainLevel`, `SkipTeyvatTime` and `StopFishing`, as designed under
  "M8 world record bindings"; tests first.
- [x] `GetGivingItemList` with `ActiveGadgetItemGiving` over 060's gadget givings, as designed
  under "M8 world record bindings".
- [x] `CreateVehicle`, in its own batch with 048's player vehicles (orchestrator pick).
- [x] Bind the recovered post-3.4 names `CreateGroupVariable` and `GetConfigIdByEntityId` with
  `Origin::Recovered`.
- [x] Bind the recovered `GetTeamUidByEntityId` with `Origin::Recovered` (catalogue M6).
- [x] Stage 4's M6 uid and entity getters, `CheckIsInMpMode` and `GetSurroundUidList` in
  `fns/player.rs`, as designed under "M6 uid and entity getters"; tests first.
- [x] `open-shen-script-world-dungeon` skeleton (`PLUGIN`, its installer, `crates/INDEX.md`, the
  workspace dependency) and the M7 `CauseDungeonSuccess`, `CauseDungeonFail` and `GetDungeonId`,
  as designed under "M7 dungeon bindings"; tests first.
- [x] The `script-world-dungeon` facade feature in `all-scripts` (022) and the game registering
  `open_shen_script_world_dungeon::PLUGIN` after `script-world-gadget`'s (030).
- [x] `ActivateDungeonCheckPoint`, `GetDungeonTransaction`, `GetDungeonTeamPlayerNum`,
  `EnterPersistentDungeon`, `GetOpeningDungeonListByRosterId`, `TowerCountTimeStatus` and
  `TowerMirrorTeamSetUp`, as designed under "M7 dungeon bindings"; tests first.
- [x] Copy 040's eye-prop guard with the eye point bindings.
- [x] `CreateGather`, `CreateMonsterByConfigIdByPosByBornType` (and `ByPos` through it, all
  monster creates as script spawns), `ResetGadgetStateByConfigId` on 048's `reset_state`,
  `ChangeGroupGadget`'s gear fields on 048's `Gear`; tests first.
- [x] `CreateMonsterFaceAvatar` as designed in 049, once its `zoneBitType` question is answered.
- [x] `ChangeToTargetLevelTag` with its cooldown and `RevokePlayerShowTemplateReminder`, as
  designed under "Level tag cooldown, face avatars and reminder follow-ups"; tests first.
- [x] Gadget controller calls (`gadget.rs`), 046's `run_lua_call`, 019's `reload_chunk` and
  `run_chunk_in_call` (a fresh environment per call),
  `ExecuteGadgetLuaReq`, the `ExecuteGadgetLua` action and ScriptLib function, the gear
  `OnTimer`, `GadgetLuaNotifyGroup` and the context-gadget bindings; tests first.
- [x] `LockForce` and `UnlockForce` as designed under "Forces"; tests first.
- [x] `ForbidPlayerRegionVision`, `RevertPlayerRegionVision`, `AssignPlayerUidOpNotify`,
  `DelAllSubEntityByOriginOwnerConfigId`, `ActiveGadgetItemGiving` and `CreateGadgetWave`, as
  designed under "Player vision, sub-entity, giving and wave bindings"; tests first.
- [x] Pack-gated catalogue test (`tests/catalogue.rs`); `crates/open-shen-script/INDEX.md` and
  each binding crate's `INDEX.md`.
- [x] `effigy.rs` in `open-shen-script-feature-activity` with the eight names, as designed
  under "M8 effigy and slab bindings", on 062's `dungeon_context.rs`, 048's `GeneralReward` and
  032's entry; tests first.
- [x] `bundle_play.rs` in `open-shen-script-feature-activity` and `region_search.rs` in
  `open-shen-script-feature-exploration` with the seven names, as designed under "M8 activity
  bundle play bindings", on 062's Lantern Rite, vintage and luminance kinds and 069's
  `region_search`; tests first.
- [x] `fungus_fighter.rs` in `open-shen-script-feature-activity` with the five names, as designed
  under "M8 fungus fighter bindings", on 062's `fungus_fighter.rs`; tests first.
- [x] Batch 18: `scene_play.rs` in `open-shen-script-world-play` with the thirteen scene play
  battle names and `aster.rs` in `open-shen-script-feature-activity` with
  `CreateAsterMidGeneralRewardGadget`, as designed under "M8 scene play battle and Aster mid
  bindings", on 017's Aster mid difficulty rows; tests first.
- [x] The six Irodori chess names in `tower_defense.rs` and `fleur_fair.rs` with the seven fleur
  fair names, as designed under "M8 Irodori chess and fleur fair bindings", on official's no-play
  failure; the catalogue rows moved; tests first.
- [x] Batch 22: `open-shen-script-feature-ugc` with the five custom dungeon names and
  `UpdateStakeHomePlayRecord` in `open-shen-script-world-home`, as designed under "M8 custom
  dungeon and stake record bindings", with their facade and game features; tests first.
- [x] `GetDeathZoneStatus` and `ChangeDeathZone` over 069's `death_zone` and 017's optional
  `Server/ConfigDeathZone.json`, as designed under "M8 death zone and regional play bindings"
  (Death zones over the config), with `EVENT_DEATH_ZONE_STATUS_CHANGE`; tests first.
- [x] `GetFleurFairDungeonSectionId` moved to `open-shen-script-feature-activity` over 062's
  `latest_dungeon_section` and 017's optional `Server/NewActivityExec.json`; tests first.

## Open questions

- `StopReminder` and `SetLimitOptimization` again: neither has a confirmed 7.2 message.
  `StopReminderNotify` is mapped to 4838 on the maintainer's 2026-11-21 ruling, but the 7.2
  handler of 4838 shows a reminder rather than stopping one, so the mapping is unconfirmed
  (PRO-45, 009 11-29); the 7.2 protocol has no `SetLimitOptimizationNotify` (009, 11-29 entry).
  The 11-23 answer left both unbound while a stop notify might still turn up. Bind them now as
  official's return values with nothing sent on 7.2 (0, and -1 for `SetLimitOptimization`
  without the uid in the scene), or keep them unbound with their -1 stubs? Agent recommendation:
  bind them, since no confirmed 7.2 message exists to wait for. Built on the assumed answer (2026-11-30): both bound as official's
  return values with nothing sent (WLD-160, WLD-365); the human decision stays on their in-game
  checks.
- Answered (human, 11-19-2026): `CreateMonster` truncates a fractional `delay_time` toward zero,
  as built (47 call sites in 7.1-era scripts, such as 0.5 and 1.5 in group 133002115).
- Answered (human, 11-26-2026): `GetConfigIdByEntityId` answers 0 for a missing entity, as
  official's other config id getters and as built.
- `LockForce` and `UnlockForce`: build the per-scene unlocked force set now in world-scene
  (official `SceneBin` `unlocked_force_list`, in `OwnedSceneBin`'s fields 4 to 6 reserved for
  player-core scene progress), or wait for 057's force record (M4)? Built: 057's force record for
  a player scene and world-scene's `InstanceForces` for any other, under "Forces" (agent).
- Answered (human, 2026-11-19): `SendServerMessageByLuaKey` stays bound with an empty key map,
  always -1; its key source is `ServerMessageExcelConfigData`'s `lua_keys`
  (`079#lua-key-server-messages`).
- Answered (human, 2026-11-19): `GetGadgetAbilityUIntValue` and `GetTeamAbilityUIntValue` are
  bound, casting the stored float.
- `PlayCutScene` and `PlayCutSceneWithParam` with a non-zero `wait_time` (3 calls in the 7.2
  pack: groups 220018001, 220025001 and 199002050): official keeps the scene waiting for each
  player's `CutSceneFinishNotify` or the timer, then raises `EVENT_CUTSCENE_END`; no plan
  designs that wait (046 lists `CUTSCENE_END` under 039 to 041, which build none). Built: -1 and
  a log line for a waiting cutscene (agent). Design the wait in world-scene, or send the notify
  and answer 0 without the end event?
- `SendServerMessageByLuaKey`: bind it with an empty key map, so every call is official's -1 for
  an unknown key, or leave it unbound until a lua key source exists (the 7.2
  `ReminderExcelConfigData` has no lua key column)? Built: nothing (agent).
- `GetGadgetAbilityUIntValue` and `GetTeamAbilityUIntValue` read official
  `getDynamicValue<unsigned int>`, a `safeAnyCast<unsigned int>` of the stored `std::any`, whose
  body is not recovered; official stores a uint only from a client entry typed `UINT`, while 044
  keeps floats only, as 7.2 drops `value_type`. Read 0, cast the float, or wait for the cast's
  body? Neither name is called by the 7.1-era scripts. Built: nothing (agent).
  `ReminderExcelConfigData` has no lua key column)? Built: bound with an empty map, always -1
  (agent).
- Answered (human, `053#change-to-target-level-tag`): "verify keys via 7.2 client, then bind
  with cooldown". Built as designed under "Level tag cooldown, face avatars and reminder
  follow-ups"; 017 loads `LevelTagGroupsExcelConfigData`.
- Answered (human, `053#face-avatar-zonebit`): "recover via client, then bind".
  `CreateMonsterFaceAvatar` built as designed in that section, the zone bits read as 049 says.
- Answered (human, `053#reminder-msgs`): "recover statically, then bind".
  `RevokePlayerShowTemplateReminder` built. `StopReminder` and `SetLimitOptimization`:
  `StopReminderNotify` is mapped to 4838 on the 2026-11-21 ruling, but the 7.2 client's 4838
  handler shows a reminder, so `StopReminder` must not send it to 7.2 until 009's open question
  on 4838 is settled, and the `SetLimitOptimizationNotify` identification is unconfirmed (009;
  7.0 had it at command 21715).
  Bind them as official's return values with nothing sent on 7.2 (0, and -1 for
  `SetLimitOptimization` without the uid in the scene), or leave both unbound? 2 7.1-era call sites: `EchoConch.lua`
  stops the conch's voice reminder when the player walks off, `V2_8ArenaChallenge.lua` turns the
  optimisation off. Answered (human, 11-23-2026): both stay unbound; their stubs answer -1 since
  2026-11-21.
- Answered 2026-11-19, see Progress: the catalogue wins, so platforms and the context-gadget
  functions are M2.
- Answered (human answer 2026-11-26): the reference-only names `CreateVariable`,
  `GetVariableValue`, `SetVariableValue` and `GetMonsterID` (WLD-161, WLD-366 to WLD-368) are
  bound as Grasscutter and AstaPS do, each answering 0 for any arguments with no side effects.
  Official 3.4 binds none of the four and no 7.1-era or 7.2 pack script calls them; see Progress.

## Progress

- [11-18-2026] (17:34:05) Stage 1 core built in `crates/open-shen-script`: catalogue
  (465 names, fallbacks from the official return types), `ScriptLib` with its `__index` stubs,
  `bind` and `bind_function`, `CallFrame` over `CurrentCall`, the nested `ExecuteGroupLua`, and
  the stage 1 bindings whose provider is on main. No binding crate yet: none of their providers
  is on main. Left: region (046 reader), challenge (047), flow suites, `KillGroupEntity`, camera
  looks, `gadget.rs` and `monster.rs` (048, 049), stages 2 to 6, the recovered names, and
  registering `open_shen_script::PLUGIN` in the game's stock plugins (022, 030).
- [11-18-2026] (17:51:54) Review fixes: `KillGroupEntity` and `ShowReminderRadius` bound;
  `InitTimeAxis` refuses fractional points instead of truncating them; `ExecuteGroupLua` holds
  the host itself, so a target clearing `prev_context` cannot leak its frame; the loaded-only
  group lookup and the time axis units are recorded as divergences; registering `PLUGIN` in the
  game is a task of its own.
- [11-18-2026] (18:03:38) Second review fixes: reminder ids wrap to `u32` as official casts them;
  the `ShowReminderRadius` scene rule is tested; the `KillGroupEntity` policy path is recorded as
  killing HP-less gadgets, which official leaves; the in-game checks name the `dynamic_load`
  blocker, and a non-dynamic group covers `ShowReminder`.
- [11-18-2026] (18:21:04) Follow-ups: the `KillGroupEntity` policy path removes with 046's new
  `RemoveMode::KillIfAlive`, so HP-less gadgets stay as official; the list path keeps `Kill`.
- [11-18-2026] (18:21:04) 030 knock-on: the game registers `PLUGIN` after world-group's and
  world-gadget's, and presets `ScriptInputs` and `SceneScripts`, so `ScriptLib` exists in game
  worlds.
- [11-18-2026] (18:47:36) Review fixes: the `KillGroupEntity` monster list uses `KillIfAlive`,
  the gadget list keeps `Kill` (official removes a listed `LIFE_NONE` gadget), and
  `KillExtraGroupSuite` spares HP-less gadgets through 046.
- [11-18-2026] (19:00:25) Second review fixes: a listed HP-less gadget killed by `KillGroupEntity`
  leaves with `VISION_DIE` and raises no `ANY_GADGET_DIE`, as official lambda 6;
  `KillEntityByConfigId` uses `KillIfAlive`, as official `killEntity`.
- [11-18-2026] (19:18:24) `open-shen-script-world-gadget` built: `PLUGIN` adds the core's and
  world-gadget's and pushes its installer after the core's; the game registers it after
  `open_shen_script::PLUGIN`. Bound: `SetGadgetStateByConfigId`, `SetGroupGadgetStateByConfigId`,
  `GetGadgetStateByConfigId`, `ChangeGroupGadget` (state only), `CreateGadget` (dead one-offs
  skipped), `SetGadgetEnableInteract`, `SetWorktopOptionsByGroupId`, `DelWorktopOptionByGroupId`.
  The 022 facade's binding-crate test fails until the facade and game `script-world-gadget`
  features land.
- [11-18-2026] (19:38:06) Review fixes: `CreateGadget` on a live gadget is -1, as official
  `Group::createGadget`; the facade has `world-group`, `world-gadget`, `script-world-gadget` and
  `all-scripts` (in `full`), the game the same three with only `script-world-gadget` gating the
  optional binding dep and its `stock_registry` line; `world-group` needs `game`, not
  `world-ability`, until the combat crates exist.
- [11-18-2026] (19:47:29) Second review fixes: the facade feature tests lose their vacuous notes,
  and the mole hole reload check names the ability invoke path and `GadgetLuaCall` it waits on.
- [11-18-2026] (23:39:04) Stage 1 monster and entity bindings: `monster.rs` in
  `open-shen-script-world-gadget` (`CreateMonster` with delayed spawns,
  `CreateMonsterByConfigIdByPos`, the monster counts and list, `GetMonsterAffixListByConfigId`,
  `GetMonsterConfigId`, `GetMonsterIdByEntityId`, `SetMonsterBattleByGroup` through
  world-gadget's new `force_alert`);
  `gadget.rs` adds `CheckRemainGadgetCountByGroupId`, `CreateGadgetByConfigIdByPos`,
  `SetWorktopOptions`, `DelWorktopOption`, `GetGadgetConfigId`, `GetNpcConfigId`,
  `GetGadgetIdByEntityId`, `ResetGadgetStateByConfigId`; the core binds `GetEntityType`,
  `GetEntityIdByConfigId`, `GetConfigIdByEntityId` (recovered), `GetGroupIdByEntityId`,
  `GetPosByEntityId`, `GetRotationByEntityId`, and `ScriptCx` gains the scene entity lookups.
  Not built: the context-gadget functions (`GadgetLuaCall`), monster tides, HP, gear, platform,
  talk, born type, face-avatar, vehicle, sub-entity and server global value functions.
- [11-19-2026] (00:00:11) Monster review fixes: the unload test reloads the group before the
  delay elapses; the in-game checks follow the `delay_time` truncation and name their blockers;
  the truncation, `GetConfigIdByEntityId`'s 0 and the platform staging are open questions; the
  refresh gap is worded as a tick, not a millisecond; binding crates may depend on `bevy_ecs` and
  `tracing`.
- [11-18-2026] (23:42:47) Slice B, group and region classes: `fns/region.rs` binds
  `GetRegionEntityCount`, `GetRegionConfigId` and `IsInRegion`; `fns/group.rs` adds
  `EndAllTimeAxis`, `SetGroupDead`, `IsGroupDead`, `RecoverDeadGroup`,
  `IsGroupRegisteredInCurScene`, `GetCurTriggerCount` (`CallFrame.trigger`), `CheckIsInGroup`,
  `GetGroupSuite`, `Set/Get/ChangeGroupTempValue`, `CreateGroupVariable` and
  `CreateGroupTrigger`; `InitTimeAxis` takes milliseconds and equal points. By-group calls and
  `ExecuteGroupLua` load a registered group through 046's `find_or_load_group`. `OrZero` is the
  return type of official `uint32_t` getters. Left for this slice: flow suites (019),
  `GadgetLuaNotifyGroup` (`GadgetLuaCall`), logic state, `SetGroupReplaceable`,
  `UnfreezeGroupLimit`, `GoBackGroupSuite` and the challenge class (047).
- [11-19-2026] (00:13:58) Slice B review fixes: `RecoverDeadGroup` passes group id 0 on as
  official, so it is -1; the nested `GetCurTriggerCount` test calls into its own group, so a
  leaked trigger name would show; the gadget crate's two `Scene::findGroup` calls are recorded as
  loaded-only until they switch to `load_group_or_own`.
- [11-19-2026] (00:10:41) Platform bindings in `open-shen-script-world-gadget`'s `platform.rs`:
  `StartPlatform`, `StopPlatform`, `SetPlatformRouteId`, `SetPlatformPointArray` and
  `GetPlatformArrayInfoByPointId`, own group only as official. `GetPlatformPointArray` and
  `SetPlatformRouteIndexToNext` stay stubs until 048 simulates routes; `SetPlatformPointArray` on a
  monster waits for 049's monster routes.
- [11-19-2026] (00:41:05) Review fix: `tests/catalogue.rs` reads the pack's scripts through 016's
  `PackDir::read_scripts`, so it runs on a zip pack too; 328 functions and 246,783 calls from both
  the 7.2.0 directory and zip, the same as the old directory walk.
- [11-19-2026] (01:15:23) Human answers applied. A wrong-type or missing Lua argument, a context
  that is not a table and a context kept past its call now return the binding's `Ret::failure`
  and log through the per-name throttle, now process-wide, instead of raising (`bind.rs`, and
  `ExecuteGroupLua` through its helpers); tests on `SetGroupVariableValue`, `IsGroupDead`,
  `GetRegionEntityCount`, `GetPosByEntityId`, `GetGroupVariableValue`, `ExecuteGroupLua`,
  `GetGroupSuite`, `GetPlatformArrayInfoByPointId` and `StartPlatform`. "Catalogue wins": 002's
  M2 now holds the platforms, the context-gadget calls with the `GadgetLuaCall` executor and the
  challenge class (open question 3 closed). The unbuilt stage 1 names are assigned in "Unbuilt
  names by milestone"; catalogue rows moved: `ContinueAutoMonster`, `CreateGadgetByParamTable`,
  `CreateGadgetWave`, `DelAllSubEntityByOriginOwnerConfigId` and `DropSubfield` to M3,
  `UnfreezeGroupLimit` to M5, `CreateFoundation`, `CreateFoundations`, `CreateVehicle`,
  `GadgetPlayUidOp`, `GetGadgetPlayUidValue`, `SetGadgetPlayUidValue`, `GetMonsterID`,
  `CreateVariable`, `GetVariableValue` and `SetVariableValue` to M8.
- [11-19-2026] (01:36:40) Review fixes. A bad argument or context now returns the name's
  catalogue `Fallback`, as the human answer words it, not `Ret::failure`; an error inside a
  binding still returns `Ret::failure`. The `bind.rs` and `platform.rs` tests now pin the
  fallbacks (`SetGroupVariableValue` 0, `GetRegionEntityCount` -1, `ExecuteGroupLua` 0,
  `GetPlatformArrayInfoByPointId` nil), seen failing first. 002 now names every provider piece the
  catalogue-M2 rows of "Unbuilt names by milestone" wait for (018, 046, 048, 049).
- [11-19-2026] (01:19:03) `SetGadgetTalkByConfigId(context, group_id, config_id, talk_state)` in
  `open-shen-script-world-gadget`'s `gadget.rs`, official 3.4 `script_lib.cpp`: the group through
  `Scene::findGroup` (`load_group_in_scene`, so group id 0 is -1), the gadget by config id in it,
  then 048's `set_talk_state` (`GadgetTalkChangeNotify` on a change); 0, else -1. 1 test, seen
  failing on a `todo!()` stub. In-game check recorded, not run.
- [11-19-2026] (02:40:41) 048 now simulates `Config` platform routes (`feat/world-gadget-platform-routes`):
  `StartPlatform` and `SetPlatformRouteId` on a route id with no scene route are -1 (048's
  `UnknownRoute`), and the binding tests' pack carries routes 7 and 8.
- [11-19-2026] (03:28:24) 047 knock-on: the challenge class is bound in `fns/challenge.rs` (the 16
  official functions), so the challenge part of both stage 1 "challenge class with 047" tasks is
  done; the rest of those two lines is not. The `fns/challenge.rs` in-game item is on
  `crates/open-shen-script/INDEX.md`.
- [11-19-2026] (03:20:49) M2 re-sweep (`feat/world-group-flow-suites`): `GoToFlowSuite`,
  `SetFlowSuite`, `AddExtraFlowSuite`, `RemoveExtraFlowSuite`, `KillExtraFlowSuite`, the four logic
  state calls and `GoBackGroupSuite` (official `rollback`, not a suite log) bound; the gadget
  crate's by-group calls load a registered group; a created monster survives a reload.
  `SetGroupReplaceable` stays unbound: 046's replacement does not read `is_replaceable` yet.
- [11-19-2026] (03:05:11) M2 re-sweep gaps (`feat/world-gadget-gear-state-time`), each test seen failing first:
  `CreateGather` (official 3.4: both keys, then `createGadget`, -1 for any live member, a dead
  one-off or a missing config), `CreateMonsterByConfigIdByPosByBornType` (-2 for a live member,
  `ByPos` delegates with `DEFAULT` and reads -2 as -1; every monster create is a script spawn),
  `ResetGadgetStateByConfigId` on 048's `reset_state`, and `ChangeGroupGadget`'s four gear
  fields on 048's `Gear` maxima and last times. Not bound: the gear getters and setters,
  `GetGadgetStateBeginTime`, `GetGatherConfigIdList` and `GetGadgetArguments` (all on the context
  gadget, which waits for `GadgetLuaCall`), and `CreateMonsterFaceAvatar` (049's question).
- [11-19-2026] (02:43:20) Human answer re-confirmed: a wrong-type or missing argument, a context
  that is not a table and a context kept past its call return the binding's `Ret::failure` (-1
  for status functions), not the catalogue fallback; the 01:36:40 change is reverted and the
  `bind.rs` and `platform.rs` tests pin -1, false and the failure triple again.
- [11-19-2026] (04:40:00) M2 re-sweep names built (design under "Client notifies and scene
  getters"): the two camera looks with `look_configid` and the delayed send on the scene clock,
  the common tips, guide, tutorial, template reminder and sound in `fns/client.rs`; the owner,
  game time and server time getters in `fns/scene.rs` (adding the `open-shen-player-core`
  dependency for `DailyRules`); `GetPlayerItemNum` in `fns/player.rs`. New `ScriptError::NoPlayer`,
  and `Harness::advance` in the test harness. Tests: `the_common_tips_go_to_the_owner_only`,
  `a_tutorial_without_uids_goes_to_the_owner_and_with_uids_to_each_in_the_scene`,
  `the_guide_and_a_template_reminder_go_to_the_whole_scene`,
  `a_sound_needs_is_broadcast_and_without_a_player_reaches_the_host`,
  `a_camera_look_by_config_id_carries_the_gadgets_entity_id_and_no_position`,
  `a_delayed_camera_look_waits_its_delay_and_a_second_one_is_refused`,
  `the_owner_uid_and_the_game_hour_come_from_the_world`,
  `server_time_by_date_is_local_midnight_and_zero_for_a_date_that_does_not_exist`,
  `server_time_by_week_counts_local_monday_as_one`,
  `the_gmt_offset_is_in_seconds_and_wraps_below_zero_as_a_u32`,
  `get_player_item_num_is_minus_one_for_a_player_not_in_this_world`, each seen failing on a
  `todo!()` stub. The 7.2 `BeginCameraSceneLookNotify` maps only `other_params`,
  `keep_rot_type`, `entity_id` and `duration`, so a look by position reaches the 7.2 client
  without its `look_pos` until the protocol maps the rest. `LockForce`, `UnlockForce` and the
  per-player template reminders stay unbuilt (Unbuilt names). Tasks housekeeping: the duplicate
  region line dropped, `EndAllTimeAxis` split off and ticked, the recovered-name lines merged.
- [11-19-2026] (04:05:00) Review fixes on the M2 re-sweep names. `GetPlayerItemNum` follows
  official's decompiled body (`script_lib.cpp`): -1 also for an id in no item table (new
  `ScriptError::NoItem`). New `KeepRotType` Lua global (`KEEP_ROT_X` 0, `KEEP_ROT_XY` 1, as
  official `script_lib_base`), without which 42 pack calls failed in Lua before the binding.
  Bound from official `script_lib.cpp`: `ShowCommonPlayerTips`, `NotifyAllPlayerPerformOperation`,
  `SetPlayerInteractOption`, `SetEnvironmentEffectState`, `IsPlayerTransmittable`,
  `GetSceneTimeSeconds`, `GetTimeOffsetSec`; the other catalogue-M2 names the sweep missed went
  into Unbuilt names, and the `LockForce` row now names official's body and the 057 force record
  it waits on. The look by position in-game check waits on 009 mapping the 7.2 camera look
  fields; a `look_configid` check is added. Tests:
  `get_player_item_num_is_minus_one_for_an_absent_player_or_an_item_in_no_table`,
  `keep_rot_type_is_a_global_with_officials_two_members`,
  `common_player_tips_go_to_the_owner_with_their_text_map_ids`,
  `a_perform_operation_needs_the_effect_type_and_full_vectors`,
  `an_interact_option_and_an_environment_effect_go_to_the_whole_scene`,
  `a_player_in_the_scene_is_transmittable_until_a_transfer_starts`,
  `scene_time_is_the_scene_clock_in_seconds_and_the_offset_is_the_reset_hour`, each seen failing
  first (a wrong value, a Lua error or a `todo!()` stub).
- [11-19-2026] (04:13:00) Second review fixes, docs only. The group 133212022 rain check now
  follows its group load and leave region triggers (nothing writes `RainState`, and no monster
  HP change is raised yet); the scene 1032 `unlock_input` check and a new task name the 050 or
  058 event it waits on. The `KeepRotType` pack count is 42, not 84.
- [11-19-2026] (04:40:00) 049 knock-on: `SetPlatformPointArray` on a monster sets its route through
  049's `set_monster_route` and reads `speed_level` and `arrive_range`; its blocker row is gone.
- [11-19-2026] (05:00:46) Gadget controller calls built (`feat/script-gadget-lua-call`), tests
  first, each seen failing on a `todo!()` stub: core `gadget.rs` (`call_gadget`,
  `call_gadget_in_call`, `GadgetLuaNotifyGroup`), `script-world-gadget`'s `controller.rs` (the
  `ExecuteGadgetLuaReq` handler, the `ExecuteGadgetLua` action and ScriptLib function, the gear
  `OnTimer`) and `context.rs` (eleven context-gadget bindings); 046's `run_lua_call` (Lua now
  counts as running for it), 019's `load_chunk_in_call`, 017's `GadgetController` overlay and
  `ExecuteGadgetLua` action params, 048's `GearTicked`. Agent picks: direct calls instead of
  045's `GadgetLuaCall` intent (official is synchronous and reads no return), the overlay
  table's name and seed, one environment per controller, the modifier owner as the action's
  `param3`. Not built: `GetGatherConfigIdList` (source unrecovered), `OnBeHurt` and `OnDie` (M3).
  Every controller call waits on the pack carrying `Server/GadgetController.json`.
- [11-19-2026] (05:25:24) Review fixes on `feat/script-gadget-lua-call`. The `ExecuteGadgetLua`
  ability action runs the ability's own gadget (`ExecCtx::entity`), not the action's target:
  official `executeGadgetLuaHandler` keeps no `target_ptr` and logs `this->creature_`. Every
  controller call now runs the chunk into a fresh environment (019's `reload_chunk` and
  `run_chunk_in_call`), as official `Gadget::getScript`, replacing the one-environment agent
  pick, whose reason (controllers keep only constants) `AirflowAgent.lua`, `Crucible.lua` and
  `ElemForce_Base.lua` disprove. Tests
  `the_ability_action_runs_the_entity_controller_with_the_modifier_owner_as_param3` and
  `every_controller_call_starts_from_a_fresh_chunk`, each seen failing first. Plan text: the
  `ServerLuaCall` `Gadget` and `OwnerGadget` call types designed onto `call_gadget` (M3), the
  `GetGatherConfigIdList` callers corrected, stale `GadgetLuaCall` references in 002, 032 and
  this plan's tasks and tests replaced, 017 documents the overlay, 019 and 046 their new API.
- [11-19-2026] (05:37:54) Second review fixes, plan text only. `ServerLuaCall` and
  `ServerLuaTriggerEvent` under `Gadget` and `OwnerGadget` are split, as official
  `handleAbilityLuaCall` and `handleAbilityLuaTriggerEvent`: the call passes the evaluated float
  params, not `call_param_list`, with uid and source and target ids in the context, and reads
  an int (what `call_gadget` lacks is listed); the event runs no controller function, needs a
  controller and goes to `src`'s group. The `ExecuteGadgetLua` entity reading is marked agent,
  with the 7.2 pack's target counts; 045's rows and 046's executor line follow.
- [11-19-2026] (05:18:50) From `fix/m2-resweep2-gaps`: bound `GetPlatformPointArray` and
  `SetPlatformRouteIndexToNext` (script-world-gadget), `IsPlayerAllAvatarDie`,
  `GetPlayerVehicleType`, `UpdatePlayerValidPos`, `SwitchSceneEnvAnimal` and
  `SetGroupReplaceable`, each test seen failing first; the core crate now depends on
  world-combat. Still unbuilt, with their rows: `LockForce`, `UnlockForce`, `CloseClimateArea`,
  `ModifyClimatePolygonParamTable` and `SendServerMessageByLuaKey`.
- [11-19-2026] (11:28:41) `AutoMonsterTide` is bound in script-world-gadget over 046's
  `start_tide` (see 046), which now matches official `addMonsterTide`: an existing index is
  refused and total 0 is infinite. Of that blocked row, only `PauseAutoMonsterTide` stays unbuilt.
- [11-19-2026] (11:18:47) M3 skill lock and server global values (044's E31), branch
  `feat/script-world-ability`: the new binding crate `open-shen-script-world-ability` (`PLUGIN`
  `script-world-ability`, game and facade features `world-ability` and `script-world-ability`,
  in `all-scripts`) binds `SetIsAllowUseSkill`, `SetEntityServerGlobalValueByConfigId`,
  `SetEntityServerGlobalValueByEntityId`, `SetTeamServerGlobalValue` and
  `AddTeamServerGlobalValue` as designed under Per-class bindings; the catalogue names the crate
  as their provider. Tests in `skill.rs` and `values.rs`, each seen failing first. Not built:
  `GetTeamServerGlobalValue` (not in this slice) and the `SetIsAllowUseSkill` resend official
  makes for an argument other than 0 or 1 (no 7.2 script passes one).
- [11-19-2026] (11:41:01) Review fixes on `feat/script-world-ability`, after merging main: the
  crate stays (human), so 001, 022 and the core paragraph above now name it.
  `GetTeamServerGlobalValue` is bound (0.0 on any miss; test
  `get_team_reads_the_held_value_back_and_0_on_any_miss`, seen
  failing first). `ByEntityId` finds the scene entity by its `SceneRoot` (test
  `by_entity_id_sets_the_scene_entity`, which failed with monster ids refused). Tests
  `team_calls_miss_a_player_standing_in_another_scene` and
  `the_skill_lock_skips_a_player_standing_in_another_scene` pin the scene filter. The setters
  read `set_server_global_value`'s refusal instead of a prefix check. The box count in-game
  check now looks for the skiff effect.
- [11-19-2026] (11:56:31) On `feat/world-scene-weather-areas`: `SetWeatherAreaState` bound in
  `fns/scene.rs`, official 3.4 (`findWeatherArea`, then `addWeatherArea` or
  `removeWeatherArea` on the context scene), with world-scene's scene weather areas and position
  weather (039, pick: official, banked); test
  `set_weather_area_state_fails_when_the_area_is_already_in_that_state`, seen failing first.
- [11-19-2026] (12:35:12) On `feat/world-scene-weather-areas`: `EnterWeatherArea` bound in
  `fns/scene.rs` over 039's `enter_weather_area` (official `findWeatherArea` on the frame's scene,
  then `updateCurrentWeatherArea` for the context player): 0, or -1 when the height area is not
  open or the player is offline; test
  `enter_weather_area_needs_the_area_open_and_the_context_player_online`, seen failing first.
- [11-19-2026] (12:31:26) M3 ability values, global value updates and authority, branch
  `feat/script-m3-ability-values`, official 3.4 `script_lib.cpp` for each, as designed under
  Per-class bindings. `open-shen-script-world-ability` binds `GetGadgetAbilityFloatValue`,
  `GetMonsterAbilityFloatValue`, `GetTeamAbilityFloatValue` (`values.rs`) and
  `AddEntityGlobalFloatValueByConfigId`, `AddEntityGlobalFloatValueByEntityId`,
  `AddTeamEntityGlobalFloatValue`, `SetTeamEntityGlobalFloatValue` (`update.rs`) over 044's new
  `send_global_value_update`; the core binds `ForceRefreshAuthorityByConfigId` and
  `TryReallocateEntityAuthority` (`fns/authority.rs`) over 039's new `force_authority`. The
  catalogue names the world-ability crate for the nine ability value rows, and the five getters'
  fallback is 0, official's failure value, instead of -1. Tests seen failing on `todo!()` stubs
  first, except `get_team_ability_float_value_reads_the_team_entity_as_the_server_value_getter`,
  bound to the existing `GetTeamServerGlobalValue` function. Not built:
  `DelAllSubEntityByOriginOwnerConfigId` (no origin owner tracking) and the two uint getters (Open
  questions).
- [11-19-2026] (14:31:52) Review fixes on `feat/script-m3-ability-values`: a creature forced by
  `ForceRefreshAuthorityByConfigId` stays with that player while it is in the scene, until it first
  sees the creature (039's `ForcedAuthority`, test
  `a_forced_holder_keeps_the_entity_unseen_until_it_has_seen_it`); the creature global value
  updates skip an authority player outside the frame's scene (test
  `creature_calls_skip_an_authority_player_standing_in_another_scene`). Official's ability string
  table refusal is recorded under Global value updates as a divergence, since 044 keeps no table.
- [11-19-2026] (14:23:49) M2 calls sweep (`feat/script-m2-calls`), official 3.4 `script_lib.cpp`
  read for each: `AssignPlayerShowTemplateReminder` bound in `fns/client.rs` as designed under
  "Client notifies and scene getters"; tests
  `an_assigned_template_reminder_goes_to_each_listed_uid_in_the_scene` and
  `an_assigned_template_reminder_needs_its_three_lists_and_whole_uids`, each seen failing on a
  `todo!()` stub. Already bound and skipped: `sendShowCommonTipsToClient`,
  `sendCloseCommonTipsToClient`. Left unbound, with their rows under Unbuilt names:
  `RevokePlayerShowTemplateReminder` (no 7.2 `is_revoke`), `StopReminder` and
  `SetLimitOptimization` (no 7.2 message), `LockForce`, `UnlockForce` and
  `SendServerMessageByLuaKey` (Open questions), `CloseClimateArea` and
  `ModifyClimatePolygonParamTable` (no climate areas; catalogue moved to M5), `EnterCurve`
  (`Unrecovered`), `CreateMonsterFaceAvatar` (049's question) and `GetGatherConfigIdList` (no
  gather point list source; its stale second row dropped).
- [11-19-2026] (14:42:07) Review fixes on `feat/script-m2-calls`: `SendServerMessageByLuaKey` is
  bound in `fns/client.rs` with an empty lua key map (agent pick, see Open questions), always -1
  with nothing sent; test `a_server_message_by_lua_key_is_minus_1_and_sends_nothing`, seen
  failing on a `todo!()` stub. `AssignPlayerShowTemplateReminder` is now -1 for a list element
  that does not read, as official's throwing cast; only a non-table `param_vec` or
  `param_uid_vec` is sent empty
  (`an_assigned_template_reminder_needs_its_three_lists_and_whole_uids` gained the case and
  failed first). The revoke row names the 3600 s reminders that stay up.
- [11-19-2026] (12:31:29) M3 gadget-class bindings (`feat/script-m3-gadget-calls`), designed
  under "M3 tide, HP and global value bindings", tests first, each seen failing on a `todo!()`
  stub or a missing value: `PauseAutoMonsterTide`, `ContinueAutoMonster`, `EndMonsterTide` and
  `KillMonsterTide` over 046's `pause_tide`, `resume_tide` and the new `finish_tide` and
  `kill_tide`; `SetGadgetHp`, `SetMonsterHp`, `GetGadgetHpPercent`, `GetMonsterHpPercent`,
  `GetMonsterHp`, `LockMonsterHp` and `UnlockMonsterHp` in the new `hp.rs` (the crate now depends
  on world-combat); `CreateMonsterWithGlobalValue`, `CreateGadgetWithGlobalValue` and
  `CreateGadgetByParamTable`, which, like `CreateMonster`'s `server_global_value`, set their
  values through 044's `set_server_global_value`. The five pool tide rows move to M7 (banked
  pick: pool tides are M7+). Not bound: `DropSubfield` (no subfield drop runtime) and
  `CreateGadgetWave` (random layout plus an HP kill, no 7.1-era call). Agent picks: the creates
  set the values after the spawn, so a `ServerGlobalValueChangeNotify` follows the appear where
  official folds them into it; the script's own `server_global_value_map` is not loaded by 019.
- [11-19-2026] (14:40:44) M3 gadget-class review fixes (`feat/script-m3-gadget-calls`): the HP
  setters refuse a NaN percent (-1, as official's `hp_percent >= FLT_EPSILON`); the three global
  value creates and `CreateMonster`'s `server_global_value` now seed their values before the
  appear through 046's new `spawn_member_with_values` and 044's new `seed_server_global_values`,
  so no `ServerGlobalValueChangeNotify` follows it, replacing the agent pick above. Tests
  `seeding_keeps_the_sgv_keys_and_sends_nothing` and the four create tests' no-notify checks,
  each seen failing first. In-game checks rewritten against the 7.2 pack: an ungated
  `SetMonsterHp` caller (group 133303431), the sandworm create's real keys, and new items for
  `LockMonsterHp` (133003504), the dungeon tide pause, resume and end (235813002) and the camp
  tide end (133220388).
- [11-19-2026] (14:50:18) Second review round on `feat/script-m3-gadget-calls`: 046's
  `spawn_member_with_values` gets its own tests (`spawn.rs`: the `SGV_` keys stay on the member
  and reach the appear's `sgv_dynamic_value_map` with no change notify; a failed build despawns
  the seeded placeholder), and the dungeon 3033 in-game check now reads five alive and a one-shot
  15 s elite, as group 235813002's `tide_suite_config` and `ELITE_AXIS` give.
- [11-19-2026] (14:47:04) On `feat/script-player-quest`: the new binding crate
  `open-shen-script-player-quest` (`PLUGIN` `script-player-quest`, registered after
  player-quest's; game and facade features `player-quest` and `script-player-quest`, in
  `all-scripts`) binds `GetQuestState`, `GetQuestStateByUid`, `GetHostQuestState` and
  `AddQuestProgress` as designed under Quest bindings, with player-quest's new `lua_notify` and
  `LUA_NOTIFY` content (059). Tests in `quest.rs` and player-quest's `content/group.rs`, each seen
  failing first. Not built: `ActiveGadgetItemGiving`, `NotifyQuestWorktopSelection`,
  `FinishRandTask` (after `feat/player-quest-daily-coop` merges), the dungeon branch of
  `GetHostQuestState` and the `LUA_NOTIFY` cond.
- [11-19-2026] (15:03:50) Review fixes on `feat/script-player-quest`: `player-quest` joins
  `all-logic` as 022 lists it; binding crates may depend on `open-shen-world-scene`; the
  `GetHostQuestState` dungeon branch waits on 050's `DungeonDef::involve` (new task); the
  `GetQuestState` test now refuses the owner's avatar in another scene.
- [11-19-2026] (15:05:17) M5 core scene calls on `feat/script-m5-scene-calls`, official 3.4 `script_lib.cpp` for
  each, as designed under "M5 scene calls in the core": `AddSceneTag`, `DelSceneTag`,
  `CheckSceneTag` over 039's tags (the same `set_scene_tag` 059's `SetSceneTag` intent ends
  in), `GetLevelTagNameById` (017's new `level_tag_name`), `GetCurrentGroupWeather` (039's
  `climate_at`), `PlayCutScene` and `PlayCutSceneWithParam` (a waiting cutscene is -1, Open
  questions) in `fns/scene.rs`; `HideScenePoint`, `UnhideScenePoint`, `UnlockScenePoint`,
  `LockCurScenePoint` and `UnfreezeGroupLimit` in the new `fns/points.rs` over 057's new
  `set_point_hidden`, `lock_point` and `unfreeze_group_limit`; `TransPlayerToPos` and
  `MovePlayerToPos` in `fns/player.rs` over 041's `begin_transfer` with the new
  `TransferReason::LuaSkipUi`. `bind` gains `Ret for String` (failure ""), and the core now
  depends on `open-shen-resources` for the point config. Tests seen failing on `todo!()` stubs
  first. Not built: the four level tag series and cooldown calls and the two point-array moves
  (Unbuilt names, Open questions).
- [11-19-2026] (15:30:45) Review fixes on `feat/script-m5-scene-calls`: scene tags of a
  transient dungeon act only while the owner is in it (039's new `scene_tags_reachable`, -1 or
  false otherwise), are dropped when it despawns and never saved; 057 leaves its scene points
  out of the save; `TransPlayerToPos` to another scene needs that scene spawned in this world
  (official `findScene`); the missing terrain reload for a tag without `isSkipLoading` is
  recorded (039 Open questions) and `PlayCutScene*` is placed in `fns/scene.rs`. Tests seen
  failing first.
- [11-19-2026] (15:46:37) Second review fixes on `feat/script-m5-scene-calls`: `TransPlayerToPos`
  to another scene takes a world or room scene that is spawned, the world's main scene or saved
  in `OwnedWorld.scenes` (so a relog keeps scene 3 to 6 moves working) and refuses dungeons; 039's
  `scene_tags_reachable` takes a persistent dungeon only once it has an `OwnedWorld.scenes`
  record. Tests seen failing first.
- [11-19-2026] (16:22:15) On `feat/world-group-daily-revise`: `open-shen-script-player-quest` binds
  `FinishRandTask` as designed under Quest bindings, official 3.4 `ScriptLib::FinishRandTask`'s
  group and world scene checks only (-1 without a group or outside the big world, else 0). The
  rand task finish 060 was to build (`rand_task::on_finished`) does not exist: official finishes
  through the scene encounter component, which no crate builds, and 060's reward cap row is
  unrecovered. Test `finish_rand_task_answers_0_in_the_big_world_and_minus_one_elsewhere`, seen
  failing on a `todo!()` stub first. The catalogue row (M5, provider `QUEST`) is unchanged.
- [11-19-2026] (21:59:49) Server-side-only data this plan meets is recorded in 079 entries
  `079#common-lua-module-bodies`, `079#subfield-drops`, `079#gather-respawn-and-gather-point-lists`,
  `079#random-tasks-and-encounter-quests`, `079#lua-key-server-messages`,
  `079#post-34-scriptlib-and-region-behaviour`.
- [11-19-2026] (22:36:17) For the owner: the `SendServerMessageByLuaKey` row in the table above
  names the wrong table. Official resolves the key through the `lua_keys` column of
  `ServerMessageExcelConfig` (`rewriteServerMessageExcelConfig`), and `ServerMessageNotify.index`
  is a `ServerMessageExcelConfigData` id, not a reminder id; the 7.2 rows lack that column
  (`079#lua-key-server-messages`).
- [11-20-2026] (01:05:16) Human answers (2026-11-19) on `fix/world-group-official-batch`:
  `GetGadgetAbilityUIntValue` and `GetTeamAbilityUIntValue` are bound in
  `open-shen-script-world-ability`, casting the float the float getters read (test
  `uint_getters_cast_the_held_float_and_0_on_a_miss`, seen failing on a `todo!()` stub);
  `NotifyQuestWorktopSelection` is bound in `open-shen-script-world-gadget` with official's
  checks, driving 059's new `WORKTOP_SELECT` content (test
  `notify_quest_worktop_selection_needs_the_context_player_and_a_worktop`, seen failing on a
  `todo!()` stub; its catalogue provider is now `GADGET`). Already bound, unchanged:
  `SwitchSceneEnvAnimal` (official returns -1 only off a `PlayerWorldScene` or past type 2; a
  world scene without a spawner is 0, as built) and `SendServerMessageByLuaKey` (empty key map,
  always -1); the latter's table row now names `ServerMessageExcelConfigData`'s `lua_keys`.
- [11-20-2026] (01:20:22) Human answer (2026-11-19): the pool tides are built now under M3.
  `AutoPoolMonsterTide`, `PauseAutoPoolMonsterTide`, `ResumeAutoPoolMonsterTide`,
  `EndPoolMonsterTide` and `ClearPoolMonsterTide` bound in `open-shen-script-world-gadget`'s
  `monster.rs` over 046's `pool_tide.rs`; their catalogue rows move from M7 to M3 and leave the
  unbuilt table. As official: group id 0 is the own group only for the start; the pool is picked
  uniformly from `pool_list`; `total_count`, `min_count` and `max_count` are required; a `tag`
  with `is_tag_bit_match` is -1; the end and the clear return 0 for a missing tide. Agent picks:
  a nonzero `point_array_id` or `fill_time` is -1 (unbuilt, no 7.2 call sets either), and
  `sgv_map` keys are not checked against the ability strings. Test
  `pool_monster_tides_start_pause_resume_end_and_clear_as_official`, seen failing on a `todo!()`
  stub.
- [11-20-2026] (02:03:32) Review fix: the 7.2 pack does call `AutoPoolMonsterTide` with a
  `fill_time` (`Activity_BattleMushroomMonster_BattleGroup.lua`, through the wave configs of
  pools 36002 and 36048), so the earlier "no 7.2 call sets either" was wrong for `fill_time`. The
  binding now starts an official timer tide (046's `PoolFill::OnTimer`) and refuses `fill_time`
  with a `fill_count` of 0; only `point_array_id` stays -1. The test above gained both cases.
- [11-20-2026] (01:58:03) On `feat/world-scene-terrain-reload`, answered 2026-11-19 ("design
  the wait in world-scene ... and bind it", removed from Open questions): `PlayCutScene` and
  `PlayCutSceneWithParam` call 039's `play_cut_scene` with the frame's group and `wait_time`
  seconds, -1 while the scene waits on any cutscene; the plugin routes 039's `CutSceneEnded` to
  `EVENT_CUTSCENE_END` on the group through `find_or_load_group`. `AddSceneTag` and `DelSceneTag`
  now reload the terrain through 039. Tests
  `a_cutscene_goes_to_the_scene_and_a_second_is_refused_while_one_waits` and
  `a_waiting_cutscene_raises_cutscene_end_on_its_group`, seen failing on a `todo!()` stub first.
- [11-20-2026] (02:23:48) For the quest bindings: their results were compared against a
  `QuestState` table the sandbox never installed, so every such condition raised on a nil global
  (the prologue's Paimon region, 35100, among them). 046's `consts.rs` now installs `QuestState`
  with the official 3.4 codes, and `the_quest_state_table_holds_player_quest_codes` in
  `quest.rs` pins it to player-quest's `QuestState`.
- [11-20-2026] (06:58:34) For 046's dynamic group and flow suite changes: the Lua `InitConfig` reads
  `sub_flow_type` (`SubFlowType::Default` or `WorldQuest`), which world quest flow suites need,
  and `fns/group.rs`'s tests call `register_dynamic_group` with a revise level instead of a suite.
- [11-20-2026] (11:30:16) From 009's batch 4 (`fix/proto-v72-batch-4`), recovered from the 7.2
  client: `ShowTemplateReminderNotify` reads `is_revoke` at 15 (set, the client closes the shown
  reminder) and `is_need_cache` at 12. Not recovered: `StopReminderNotify` (4838, a lone reminder id
  with no client reader, is a candidate by elimination only; 5471 is a show) and
  `SetLimitOptimizationNotify` (no 7.2 command carries a lone `is_active`). Left to bind in a later
  batch: `RevokePlayerShowTemplateReminder` and the `is_need_cache` argument of
  `AssignPlayerShowTemplateReminder`, now unblocked, and `StopReminder` and `SetLimitOptimization`
  once their messages are recovered. The binding table rows citing a missing 7.2 `is_revoke` predate
  this.
- [11-20-2026] (13:43:14) On `feat/script-level-tag-and-reminders`, the follow-up batch (human
  answers under Open questions): `ChangeToTargetLevelTag` binds in core `fns/level_tag.rs` with
  official's series cooldown and burst limit (564 for an active tag, 563 in cooldown), on 017's
  new `LevelTagGroupsExcelConfigData` table; `CreateMonsterFaceAvatar` binds in
  `open-shen-script-world-gadget` on 017's new environment zones (049's zone bits, now answered);
  `RevokePlayerShowTemplateReminder` binds in `fns/client.rs`. `StopReminder` and
  `SetLimitOptimization` stay unbound: 009 found both 7.2 messages but no command id for either,
  so the binding choice is a new open question. Each test was seen failing on a `todo!()` stub
  first; the in-game checks are on the `INDEX.md` entries named in the design, unticked.
- [11-20-2026] (15:55:01) Review fixes on `feat/script-level-tag-and-reminders`: 039's
  `change_level_tag` now removes only the target's series subgroup, and `ChangeToTargetLevelTag`
  answers 564 for a series' untouched initial tag (039's `current_level_tags`, official
  `getCurLevelTagIdVec`). `CreateMonsterFaceAvatar` gains a test at entity 0 with an on-field
  avatar. Its in-game check moved from the Vanarana dream stone, which stops on the
  `GetCurrentLevelTagVec` stub, to quest 7217746's change in group 155005017. The core placement
  is the orchestrator's ruling, not an agent pick. The `SetLimitOptimizationNotify` identification
  is marked unconfirmed (009). New tests seen failing first:
  `an_initial_tag_is_already_active_and_records_no_cooldown`; the entity 0 test was seen failing
  with the avatar lookup broken on purpose, since the code it covers already existed.
- [11-20-2026] (17:55:00) Design on `feat/player-quest-watcher-tooling`: `GetHostQuestState` also
  answers in a dungeon scene whose `DungeonScene` def is `Involve::OnlySingle` (official
  `DungeonScene::getInvolveType`), reading the scene owner as in a player scene; any other
  dungeon stays -1. The `Dungeon` case of
  `get_host_quest_state_reads_the_owner_in_a_player_scene_only` becomes a single-player dungeon
  answering and a multiplayer one refused.
- [11-20-2026] (18:14:00) Built as designed on `feat/player-quest-watcher-tooling`, the flipped
  test seen failing first: `GetHostQuestState` reads world-dungeon's `DungeonScene` (the binding
  crate now depends on `open-shen-world-dungeon`), renamed
  `get_host_quest_state_reads_the_owner_in_a_player_scene_or_a_single_player_dungeon`. In-game on
  the binding crate's `quest.rs`: dungeon 1155's group 220150001 reading quest 300007.
- [11-20-2026] (18:33:55) 045 knock-on: `AbilityLuaCall` is resolved when the action
  runs (`LuaCallSrc`, entity ids, ability hash, the sender's uid) and has no result event; the
  dependency line and the gadget half say so.
- [11-20-2026] (19:29:42) 045 knock-on: `LuaCallSrc` carries the source's `gadget_id`,
  read through 045's `LuaCallHooks` when the action runs; the gadget half builds the
  controller and context gadget from those ids, since a later `KillSelf` despawns the
  source of 41 of the 96 `Gadget`-type sites in the 7.2 pack, and the executor task asks for a
  test with the source despawned.
- [11-20-2026] (22:55:56) On `feat/world-scene-aoi-eye-vision`: the M6 eye point and group vision
  type bindings in `fns/vision.rs` (`SetPlayerEyePoint`, `SetPlayerEyePointStream`,
  `SetPlayerEyePointLOD`, `ClearPlayerEyePoint`, `Set`, `Add`, `DelPlayerGroupVisionType`,
  `GetPlayerGroupVisionType`), official `SetPlayerEyePointImpl` and the uid list forms; the eye-prop
  guard is 040's single view recompute. `MoveAvatarByPointArray` and its template variant stay
  stubs: 041's `avatar_route.rs` is blocked on the facing rotation. `ForbidPlayerRegionVision`,
  `RevertPlayerRegionVision` and `TrySetPlayerEyePoint` stay stubs. Tests seen failing first. Not
  run in-game.
- [11-20-2026] (23:40:00) Review fixes on `feat/world-scene-aoi-eye-vision`: `MoveAvatarByPointArray`
  and `MoveAvatarByPointArrayWithTemplate` bound in `fns/avatar_route.rs` over 041's
  `move_avatar_by_point_array`, now built; `SetPlayerEyePoint` and its variants set the point
  through 046's `hold_eye_point`, which keeps the big region's copy. Tests seen failing first; one
  unticked in-game check on `fns/avatar_route.rs`. Not run in-game.
- [11-21-2026] (01:49:44) On `feat/script-coop-quest-getters`: `GetAvatarEntityIdByUid`,
  `GetTeamEntityIdByUid`, `GetUidByAvatarEntityId`, `GetUidByTeamEntityId`, the recovered
  `GetTeamUidByEntityId` (bound to `GetUidByTeamEntityId`'s function), `CheckIsInMpMode` and
  `GetSurroundUidList` in `fns/player.rs`, as designed under "M6 uid and entity getters"; the id
  getters answer official's 0 on a miss. Tests seen failing on `todo!()` first; two unticked
  in-game checks on `fns/player.rs`. Not run in-game. Stage 4 still leaves
  `AssignPlayerUidOpNotify`, `ForbidPlayerRegionVision`, `RevertPlayerRegionVision`,
  `ShowReminderByUid` and `TrySetPlayerEyePoint` unbound.
- [11-21-2026] (03:14:47) On `feat/script-world-dungeon`: the new
  `open-shen-script-world-dungeon` binds `CauseDungeonSuccess` and `CauseDungeonFail` (050's
  `settle`, -1 outside a dungeon scene, 0 for a settled instance as official) and the AstaPS
  `GetDungeonId` (0 outside a dungeon, agent), as designed under "M7 dungeon bindings". Tests
  seen failing on `todo!()` first; two unticked in-game checks on `dungeon.rs`, not run.
  `ActivateDungeonCheckPoint`, `GetDungeonTransaction`, `GetDungeonTeamPlayerNum`,
  `EnterPersistentDungeon`, `GetOpeningDungeonListByRosterId` and both tower calls stay stubs,
  each waiting on its provider (new M7 rows). The facade feature and the game's registration are
  outside this branch, so 022's binding crate feature test fails until they land.
- [11-21-2026] (03:58:52) Review fixes on `feat/script-world-dungeon`: the facade feature
  `script-world-dungeon` and the game's registration after `script-world-gadget` land here, so
  022's binding crate feature test passes. A new test,
  `cause_dungeon_success_and_fail_leave_a_created_instance_unsettled`, pins a call on a `Created`
  instance answering 0 unsettled (agent; 050 gains the open task to settle `Created`). The
  unbuilt M7 names are one open task each, naming the 050 change they wait on.
- [11-21-2026] (10:51:39) `open-shen-script-world-play` (`gallery.rs`, `seal.rs`) and
  `open-shen-script-feature-exploration` (`blossom.rs`, `owner.rs`) built with their facade
  and game features, as designed under "M8 play bindings" and "M8 exploration bindings", each
  function checked against official 3.4 `script_lib.cpp` (and `PlayerBlossomComp`,
  `PlayerAranaraCollectionComp`, `SealBattleBase::createBattle` for what they leave to the
  world). The core exports `refresh_group` for `RefreshBlossomGroup`; the catalogue names the
  exploration crate for `GetHostCityLevel` and `GetOfferingLevel`. Agent picks: the score update
  table keeps string keys with integer values; energy charge seals reach 051's refusal. 062 is
  not on main, so no activity function is bound.
- [11-21-2026] (11:57:37) Review fixes on `feat/script-world-play-exploration`: the four
  `OrZero` getters' catalogue fallback is 0, as official; `GetHuntingMonsterExtraSuiteIndexVec`
  names the exploration crate; `UpdatePlayerGalleryScore` takes whole floats; the Aranara calls
  `warn!` (throttled) on an invalid type or state; the blossom schedule test enters the owner
  into the scene and asserts the notify reaches it. The dropped `context.uid` of the score update
  is an open 051 task; the gallery 9001 in-game check names only what is bound.
- [11-21-2026] (13:14:46) Design for `OnBeHurt` (`fix/script-world-gadget-element-monuments`):
  elemental monuments (`FireController.lua` and kin) only react in `OnBeHurt`, which nothing
  ran. World-combat's `take_hit` queues every hit official `doHurt` sees, zero damage included:
  `Apply` at any damage, `NoDamage::Guarded` and `DefenderDead` on a defender not
  `LifeState::Dead` (lock-HP and prop-less gadgets). `apply_pending_hits` skips a dead
  defender, applies damage only when above 0 on a living one, then emits `CreatureHurt`
  (`target`, `attacker_uid`, `element`). Script-world-gadget subscribes and runs official
  `Gadget::doHurt`'s `OnBeHurt(context, element_type, strike_type, is_host)` with the group in
  the context, `strike_type` 0 (no server attack property kept) and `is_host` true when the
  attacker's player owns the world. Lua gets `CallArg` (`Int`, `Bool`) so `is_host` reaches it
  as a boolean. Tests: world-combat (a lock-HP gadget hit is hurt without damage, a dead one is
  not), lua (a boolean argument), script-world-gadget (the probe's `OnBeHurt`, the pack's
  `FireController.lua` lighting on Pyro only, the pack's monument rows). In-game: group
  133001146.
- [11-21-2026] (13:25:11) `OnBeHurt` built as designed above: `on_creature_hurt` in
  `controller.rs`, Lua's `CallArg` through `call_with_args`, `call_gadget` and
  `call_gadget_in_call`. Tests `a_call_with_args_passes_a_bool_as_a_lua_boolean`,
  `a_hurt_gadget_runs_on_be_hurt_with_its_element_host_flag_and_attacker_uid`,
  `the_pack_fire_controller_lights_its_monument_on_pyro_only` (the pack's script) and
  `tests/pack.rs`, the first three seen failing first. Agent picks: `is_host` reads the
  attacker's player (the decompile hides whose `getAncestryOwnerPlayer` it is; a scene gadget
  has no player), and a killing hit's `OnBeHurt` comes after `OnDie`, so a despawned gadget
  skips it (official runs it first). In-game check on group 133001146.
- [11-21-2026] (13:52:10) Review fixes on `fix/script-world-gadget-element-monuments`:
  `GadgetCall` carries `uid`, which `OnBeHurt` sets to the attacker's player (official `doHurt`'s
  `ScriptContext.uid`), so `context.uid` is no longer 0 there; the probe test records it.
  `OnBeHurt` now runs for every controller that defines it, not only monuments: `tree`,
  `Gather_FireFlower01` and `02`, `Gather_ElectricRock01`, `Gather_KapokFlower`, `DatePalm`,
  `Ginseng`, `GinsengTree`, `ImmortalFire`, `gear_keep_spray`, `Gear_MovingTarget`,
  `WinterCampSnowPile`, `SpecialIce`, `WindEnergyBodySmall` and kin. `tree` and `GinsengTree`
  reach `GetGatherConfigIdList`, still unbound (its empty table makes them do nothing);
  `DropSubfield`, which `Gather_ElectricRock01` and `Gather_KapokFlower` reach, is bound.
  `tests/pack.rs` covers every placed monument with a row (`IceControllerActive` and
  `RockController_CYJY` included). In-game check added on `ImmortalFire` torch 360001 of group
  133001360 (`Gather_FireFlower01`'s 70510002 is placed by no 7.2 group or world spawn).
- [11-21-2026] (21:47:21) `UnlockForce` and `LockForce` built as designed under "Forces":
  `fns/force.rs` in the core, world-scene's `InstanceForces`, `unlock_instance_force`,
  `lock_instance_force`, `scene_forces` and `SceneKind::is_player_scene`, and 041's burst row
  reading `scene_forces`. Tests seen failing first, then green. `CheckRemainGadgetCountByGroupId`
  and `GetAvatarEntityIdByUid`, also named by the domain 1001 report, were already bound on main
  (stage 1 gadget bindings and the M6 getters); only older run logs show them unbound. In-game
  check on domain 1001 added to the core's index, unticked.
- [11-21-2026] (22:09:24) Review fixes on `feat/script-force-lock-unlock`, tests first: the entry
  burst's full force list leaves `is_add` unset; a dungeon restart or create clears the instance
  forces with a lock notify each (`reset_instance_forces`); the domain 1001 check names forces 8
  to 15 and 17 to 21 (16 is never unlocked); blank lines per the whitespace rules; 039 and 041
  name the instance forces. Two more unticked in-game checks (world-dungeon replay, world-scene
  relog).
- [11-21-2026] (21:58:07) On `feat/script-dungeon-tower-bindings`: `ActivateDungeonCheckPoint`,
  `GetDungeonTransaction`, `GetDungeonTeamPlayerNum`, `EnterPersistentDungeon`,
  `GetOpeningDungeonListByRosterId`, `TowerCountTimeStatus` and `TowerMirrorTeamSetUp` in
  `open-shen-script-world-dungeon`, as designed under "M7 dungeon bindings", each against
  official 3.4 `script_lib.cpp`; every M7 dungeon name is now bound. Pick (agent):
  `EnterPersistentDungeon` enters the player alone, without official's candidate team lookup. The
  eight binding tests seen failing on `todo!()` first; three unticked in-game checks on
  `dungeon.rs` (dungeon 103's way point, roster 1's entrance gadget, floor 5's team change), not
  run.
- [11-21-2026] (22:35:18) Review fixes on `feat/script-dungeon-tower-bindings`: the Crates
  paragraph now names script-world-dungeon's `open-shen-player-core` dependency, an orchestrator
  pick pending human review (kept rather than moving `GetOpeningDungeonListByRosterId` to the
  core, since `EnterPersistentDungeon`'s `check_enter` needs it too). Tests
  `tower_mirror_team_set_up_answers_0_for_a_chosen_team` and
  `enter_persistent_dungeon_answers_0_and_lands_at_the_given_place` cover the success answers
  (seen failing under a broken binding); the test list names the real way point test. The roster
  in-game check now gives the quest commands that reach suite 2. Not run in-game.
- [11-21-2026] (22:37:06) Camera looks on 7.2: 009 now maps every 7.2 `BeginCameraSceneLookNotify`
  field and the template notify's `look_pos`, `follow_pos`, `duration` (5), `blend_duration`
  (8) and `exit_duration` (12) from client evidence (golden tests `v72_camera_scene_look_*`).
  The bullet above saying the 7.2 look notify maps only four fields and drops `look_pos`,
  `is_force`, `follow_pos` and the flags, and the open task waiting on 009 for them, are out of
  date: the scene 3 look by position check in `crates/open-shen-script/INDEX.md` is no longer
  blocked and only needs running. `BeginCameraSceneLookWithTemplate` now sends -1 for the three
  timing floats, which the 7.2 client reads as the camera template's own timing (0 made every
  template look instant); test `a_template_camera_look_leaves_its_timing_to_the_template`. No Lua
  key overrides them: official 3.4 reads none and no pack call passes one.
- [11-21-2026] (22:20:16) Design for `feat/script-scene-tips-level-tags`, each name as official 3.4
  `script_lib.cpp` writes it. `sendShowCommonTipsToClient` and `sendCloseCommonTipsToClient` are
  already bound and match official (no owner is 0, else the notify to the owner and 0); left as
  they are. Core `fns/level_tag.rs`: `GetCurrentLevelTagVec(series_id)` is 039's
  `current_level_tags` kept to the tags of that series (official
  `getCurLevelTagIdVecBySeriesId`), `{}` with no owner or no series row;
  `IsLevelTagChangeInCD(level_tag_id)` is `LevelTagCooldown::in_cooldown` on the tag's series,
  true with no owner or no series row (official `isLevelTagChangeInCD`);
  `ChangeToTargetLevelTagWithParamTable(level_tag_id, {pos, radius, rot})` is -1 with no owner, no
  level tag row, no layout for the row's scene, no `pos`, or one of the four spots `pos` plus and
  minus `radius` (0 or absent reads 1) on x and z outside that layout, then runs
  `ChangeToTargetLevelTag`'s path with a 039 `TerrainJump { positions, rot }`: official
  `processSceneTag` reloads the terrain of the row's scene whenever the jump is given, and
  `notifyClientReloadTerrain` puts the n-th scene player on the n-th spot (the last past the
  end) with `rot`. Core `fns/scene.rs`: `CloseClimateArea(area)` and
  `ModifyClimatePolygonParamTable(area, {climate_type, meter_inherit_ratio})` over 039's new
  climate area state (official `climate_area_map_` and `closed_climate_area_set_`, saved with the
  weather areas as official `SceneAllWeatherInfoBin` does) and 017's new
  `scene<N>_climate_areas.json` types: -1 for a missing key or an area with no config, 0 when the
  type already matches (official `getClimateTypeByClimateAreaId`, 0 for a closed or unknown
  area), else the area takes the type (0 closes it) and 0. The player climate meter official
  then refreshes (`onClimateAreaChange` with the ratio) is not built. `ShowReminderByUid({uid,
  ...}, reminder_id)` in `fns/client.rs`: -1 for a list that does not read, else
  `DungeonShowReminderNotify` to each listed uid in the scene in ascending order, others logged,
  and 0. `StopReminder` and `SetLimitOptimization` stay unbound on the open questions (009's 4838
  doubt, no 7.2 `SetLimitOptimizationNotify`); their fallback becomes -1, official's failure,
  so no call reads a success nothing delivered. Tests first, each seen failing: 017 climate type
  names and the real pack's areas; 039 climate state, its save round trip and a level tag jump;
  core harness tests for every return code and argument shape above.
- [11-21-2026] (22:37:47) Built as designed at 22:20:16 on `feat/script-scene-tips-level-tags`:
  `GetCurrentLevelTagVec`, `IsLevelTagChangeInCD` and `ChangeToTargetLevelTagWithParamTable` in
  `fns/level_tag.rs` over 039's new `change_level_tag_jumping`; `CloseClimateArea` and
  `ModifyClimatePolygonParamTable` in `fns/scene.rs` over 039's new `climate.rs` and 017's
  `climate_areas`; `ShowReminderByUid` in `fns/client.rs`; `StopReminder` and
  `SetLimitOptimization` stay stubs with fallback -1. `sendShowCommonTipsToClient` and
  `sendCloseCommonTipsToClient` were already bound and match official, left as they were.
  Tests, each seen failing on a `todo!()` stub first:
  `get_current_level_tag_vec_lists_the_series_tags_in_effect`,
  `is_level_tag_change_in_cd_follows_the_series_cooldown_and_is_true_without_a_series`,
  `change_with_param_table_jumps_the_scene_players_and_answers_official_codes`,
  `modify_climate_polygon_answers_official_codes_and_changes_the_type`,
  `close_climate_area_closes_a_configured_area_only`,
  `a_reminder_by_uid_goes_to_each_listed_uid_in_the_scene`. In-game checks (unticked) on the
  file entries of `crates/open-shen-script/INDEX.md`: the Vanarana dream stone, the Golden Apple
  drum portal and the photo worktop reminder. Agent picks: `radius` and `rot` are read each on
  its own, as `TransPlayerToPos` reads them (official reads both in one call whose failure it
  ignores); `ShowReminderByUid` sends one notify to all listed players in the scene where
  official sends one per player. Not built: the climate meter (official `onClimateAreaChange`,
  `updateClimateMeter`, resist mixins, server buffs), so the climate calls change state nothing
  shows yet.
- [11-21-2026] (23:16:59) Review fixes on `feat/script-scene-tips-level-tags`: the drum portal check
  now reaches level tag 16 and suite 3 through quests 4006809 and 4007010; the photo worktop
  check is marked blocked, as group 133003101 is a dynamic group only the 3.2 photograph
  activity registers; the climate area files are recorded as server data
  (`079#scene-climate-areas`); the progress stamps of this branch's lines now match their
  commits; the level tag jump wording says the reload needs a scene tag op in the tag's scene.
- [11-21-2026] (22:40:03) On `feat/script-player-vision-gadget-bindings`: `ForbidPlayerRegionVision`, `RevertPlayerRegionVision`,
  `AssignPlayerUidOpNotify`, `DelAllSubEntityByOriginOwnerConfigId` (core),
  `ActiveGadgetItemGiving` (`script-player-quest`) and `CreateGadgetWave` (`script-world-gadget`),
  as designed under "Player vision, sub-entity, giving and wave bindings", over 040's region
  vision switch, 046's origin owners and `block_group_script`, 060's `activate_gadget` and 048's
  `wave_layout`. `TrySetPlayerEyePoint`, `EnterCurve` (`Unrecovered`) and
  `GetGatherConfigIdList` stay stubs. Tests seen failing first; four unticked in-game checks
  (`fns/vision.rs`, `fns/client.rs`, `fns/entity.rs`, `quest.rs`). Not run in-game.
- [11-21-2026] (23:20:59) Review fixes on `feat/script-player-vision-gadget-bindings`:
  `CreateGadgetWave` skips a config still in the group or a dead one-off and takes a negative
  `offset_y`; 046's origin owners clear an origin past 100 sub-entities; a gadget hand-in raises
  `EVENT_GADGET_GIVING_FINISHED` (060); the staging text names the scene owner. Tests seen failing
  first. Not run in-game.
- [11-21-2026] (23:08:42) On `feat/script-activity-schedule-reads`:
  `open-shen-script-feature-activity` created and `GetActivityOpenAndCloseTimeByScheduleId`,
  `GetActivityDayIndexByScheduleId`, `TryRecordActivityPushTips` and
  `GetTreasureSeelieDayByGroupId` bound, as designed under "M8 activity bindings", each against
  official 3.4 `script_lib.cpp`, with the `script-feature-activity` facade and game features.
  Agent picks: the schedule reads use 062's operator calendar for the server-only schedule table
  (079), and a refused push tip or unknown seelie group logs as a bad argument. The five binding
  tests seen failing on `todo!()` first; three unticked in-game checks on `activity.rs`, not run.
- [11-21-2026] (23:31:16) Review fixes on `feat/script-activity-schedule-reads`, test first:
  `GetActivityOpenAndCloseTimeByScheduleId` answers `{0, 0}` for a schedule with no calendar
  entry (agent pick, pending human review), so group 133102769's Oceanid fight takes its closed
  branch and resets after the kill instead of failing on `{}`; the pack test pins the 7.2
  treasure seelie chest group; the scene 9 push tip check first moves group 199001071 to suite 3
  through quest 4007010. In-game checks still unticked, not run.
- [11-21-2026] (23:16:38) `open-shen-script-feature-widget` (`widget.rs`) on `feat/script-widget-bindings`:
  `IsWidgetEquipped`, `SetWidgetClientDetectorCoolDown` and `IsInWidgetCaptureMonsterMatchTags`,
  as designed under "M8 widget bindings"; `IsInWidgetCaptureMonsterMatchTags` moves from
  `stub only` to the crate and `SetWidgetClientDetectorCoolDown` falls back to -1, official's
  failure value. The game's `script-feature-widget` feature registers the plugin after
  `feature-widget`; the facade's joins `all-scripts`. The four tests were seen failing on
  `todo!()` first. Both in-game checks are contingent: the photograph groups load only through a
  group-link bundle, and no 7.2 ability calls `Gadget/SetToysCD.lua`. Not run in-game.
- [11-21-2026] (23:35:46) Widget review fixes: `owner_bindings_fail_without_the_scene_owner`
  covers the missing owner (-1 and false, no notify; seen failing on a mutant answering 0); the
  Stage 6 task no longer lists `-feature-widget` as unbuilt; 017 and 018 record the capture
  aliases as rule 3 exceptions with their evidence.
- [11-21-2026] (23:34:53) Batch 5 on `feat/script-gallery-world-kinds`: `SetPlayerStartGallery`
  (051's `start_for`), `SetHandballGalleryBallPosAndRot` (051's handball kind),
  `GetCoinCollectGalleryPlayerSkillInfo` (051's coin collect choices and 017's
  `CoinCollectSkillExcelConfigData`), `InstableSprayGetSGVByBuffId` (017's
  `InstableSprayBuffExcelConfigData`) and `InstableSprayRandomBuffs`, bound with official's `{}`
  since its gacha table is server-only (079#instable-spray-buff-gacha). The coin collect choices
  stay empty: 062 has no coin collect kind and 7.2 gives `CoinCollectChooseSkillReq` no command
  id, so the name answers `{}` for every uid until one exists.
- [11-22-2026] (00:05:38) Batch 5 review fixes: 017 drops the unverified `BBMGMBFLGFE` alias, so
  `GetCoinCollectGalleryPlayerSkillInfo` would send `recharge_speed_faster` as 0 until 018 maps
  the key from the client; 051's gallery player count counts only the uid set players in the
  scene at the start (official `getPlayerCount`), interrupt included; the handball ball's running
  check is tested; 079's instable spray entry names dungeons 9100 to 9102 and scenes 35910
  to 35912.
- [11-21-2026] (23:19:22) `open-shen-script-feature-exploration` binds `CreateBlossomChestByGroupId`
  (`blossom.rs`, over 069's `chest_plan` and world-gadget's `blossom_chest::create`),
  `RefreshHuntingClueGroup` and `GetHuntingMonsterExtraSuiteIndexVec` (`hunting.rs`, over 069's
  `clue_spawns` and `extra_suites`); the harness gains a gather and a final hunting group. Their
  in-game checks are recorded unticked, the hunting ones blocked on the hunt start.
- [11-22-2026] (00:17:15) `play.rs` in `open-shen-script-world-gadget` on
  `feat/script-gadget-play-bindings`: the nine gadget play calls, as designed under "M8 gadget
  play bindings", answer official's failure for a gadget without `GadgetPlayComp`, which no 7.2
  gadget can get (`079#gadget-play-configs`); the six `PLAY` catalogue rows move to the gadget
  crate and all nine fall back to official's failure values. `UploadCrucibleAbnormalPacket` and
  `UploadCrucibleSubmitPacket` stay unbound (commented-out post-3.4 calls). The three tests were
  seen failing first (unbound, then `todo!()`). One unticked in-game check on `play.rs`, blocked
  on group 133001413 loading; not run.
- [11-22-2026] (01:15:26) Review fixes on `feat/script-gadget-play-bindings`: the crucible config's
  Lua key is AnimeGamesLua's `crucible_config` (only its values are missing, 079 updated, with
  `mp_play_id` read from `play_info.crucible_info`); `play.rs` words config id 0 as the calling
  gadget, as official `findGadgetComp` resolves it. Component still unbuilt.
- [11-22-2026 (00:01:40)] On `feat/script-exhibition-bindings`: the eleven exhibition functions bound in
  `open-shen-script-feature-activity` `exhibition.rs`, each against official 3.4
  `script_lib.cpp`, over 062's new `exhibition.rs`; the catalogue rows moved from `stub only`
  with official failure values (-1 for the adds and clears, 0 for the reads). The crate now
  depends on world-play and world-scene and subscribes to `ChallengeStarted`,
  `ChallengeFinished`, `GalleryStarted` and `GallerySettled` for the `AfterSuccess` writes.
  Agent picks: unknown keys and series refuse as bad arguments, `group_id` in a challenge
  `play_param` is optional, and a gallery's held writes drop per settled uid. The nine binding
  tests seen failing on `todo!()` first; one unticked in-game check on `exhibition.rs`, not run.
- [11-22-2026 (00:18:09)] Review fixes on `feat/script-exhibition-bindings`: the
  `ChallengeStarted` and `GalleryStarted` handlers are gone, so a held write made in the same
  call as a play's start (or during a gallery's prepare) survives; the end takes the whole entry
  and flushes only players standing in the play's scene; `PlayType` replaces the loose play type
  codes and `PlayKey` is private. New tests for a start after a held write, a failed challenge
  and a held uid outside the scene, seen failing first; the bad `group_id` case now fails on the
  group alone. The in-game check now reads the value back on group 133301105, unticked, not run.
  Known deviations: gallery success is world-play's fixed `LuaSuccess | Finished`, not the row's
  `success_gallery_stop_reasons` (absent from `GalleryRow`); a flagged child challenge settled
  at its father's end emits no `ChallengeFinished`, so its held writes are never flushed; the
  entry of a play that ends with no event stays held.
- [11-22-2026 (01:18:50)] Second review fixes on `feat/script-exhibition-bindings`: held
  `AfterSuccess` writes are keyed per run (the challenge's `trans_no`, the gallery's entity, both
  now on world-group's and world-play's start and end events), so a run begun by an end handler
  keeps its writes and a run's start drops what an eventless end left; a successful gallery
  settle flushes only its own player; a challenge `group_id` is found, never loaded; a play
  holding 1000 uids refuses writes with -1. Four new tests and the group 8 check seen failing
  first. The flagged child deviation stands; held writes of an eventless end now live only until
  the next run at the same place starts.
- [11-21-2026] (23:31:17) On `feat/script-world-records-bindings`: `GetChainLevel`, `SetChainLevel` and
  `SkipTeyvatTime` in the core (`fns/chain.rs`, `fns/scene.rs`) and `StopFishing` in
  `open-shen-script-feature-exploration`, as designed under "M8 world record bindings", each
  against official 3.4 `script_lib.cpp`. Picks (agent): `GetChainLevel` reads a uid's player only
  in this world, and the chain change event reaches every active 3101 listener (079).
  `GetGivingItemList` and `CreateVehicle` stay stubs on 060's gadget givings and 048's vehicles.
  The five binding tests seen failing on `todo!()` first; three unticked in-game checks on
  `fns/chain.rs` and `fns/scene.rs`, not run.
- [11-22-2026] (00:17:01) Review fixes on `feat/script-world-records-bindings`: `ActiveGadgetItemGiving` and
  `GetGivingItemList` bound over 060's new gadget givings (orchestrator pick, with
  `TakeBackGivingItemReq` on 7.2 cmd 9292) and their group events; the chain change event reaches
  only the groups a block registers for 3101 (89), read from `group_register_event_type_list`.
  `CreateVehicle` stays a stub, deferred to 048's vehicle batch (orchestrator pick). The gadget
  giving tests seen failing on `todo!()` first; the gadget giving in-game checks are blocked on
  `ItemGivingReq`'s 7.2 mapping.
- [11-22-2026] (01:13:27) Merged `main` into `feat/script-world-records-bindings`: one
  `ActiveGadgetItemGiving`, now in `open-shen-script-player-quest`'s `giving.rs` beside
  `GetGivingItemList`. Kept from `main`: its check of the group's block script in any scene
  (official `findGadgetScriptConfig`) and 060's refusal as -1. Kept from this branch: one group
  event hook, `on_gadget_giving_changed`, for both the finish and the take back, raised at once
  (official `Group::handleEvent`), now warning when the group is not in the scene as `main`'s
  did. Dropped `main`'s `on_item_giving_finished` with its test
  `a_gadget_hand_in_raises_gadget_giving_finished_on_its_group_in_the_players_scene`, covered by
  `a_gadget_giving_change_raises_its_event_on_the_group_in_the_players_scene`.
- [11-22-2026] (01:10:00) Group link bindings built on `feat/script-group-link-bindings`: the 7
  names in `open-shen-script-feature-exploration` (`group_link.rs`) and
  `InvaildGravenPhotoBundleMark` in `open-shen-script-feature-activity` (`graven.rs`, nil on
  official's no-activity path), all off the catalogue's stub list. Review fix: the missing-owner
  test drops the owner's `PlayerUid`, whose discard hook unindexes it.
- [11-22-2026] (00:35:02) On `feat/script-effigy-channeller-bindings`: `effigy.rs` binds the eight names as
  designed under "M8 effigy and slab bindings", the catalogue moves them to the activity crate,
  both `Create*` falling back to -1. Tests seen failing on `todo!()` first. Four in-game checks
  added on the crate's `INDEX.md`, unticked, not run; the slab camp one waits on 046's
  activity-loaded groups. Not built: taking the camp reward and official's reward points.
- [11-22-2026] (02:52:35) Review fixes on `feat/script-effigy-channeller-bindings`: `CreateEffigyChallengeMonster` keeps the pool row's
  affixes and drop id, the picked affixes added as a set; `CreateChannellerSlabCampRewardGadget`
  sends no reward notify (official's comes only from a take). Tests changed first and seen
  failing. Not run in-game.
- [11-22-2026] (02:45:00) `open-shen-script-feature-activity` binds `ExpeditionChallengeEnterRegion`
  and `FinishExpeditionChallenge` (`expedition.rs`, over 062's expedition kind),
  `UnlockFloatSignal` (always -1, `079#summer-time-float-signal-order`) and
  `TreasureSeelieCollectOrbsNotify` (`activity.rs`, the owner found, nothing sent: no base
  command); the core's `Ret` gains `()`, the catalogue names the crate for the four and falls back
  to -1 for the first three. Tests seen failing on `todo!()` first. In-game checks recorded
  unticked; the float signal and orb ones wait on their dynamic groups.
- [11-22-2026] (01:33:51) Batch 8: `open-shen-script-world-play` binds the four gallery ability
  group calls (`ability.rs`) and `open-shen-script-feature-activity` binds
  `FailMistTrialDungeonChallenge` and `SetMistTrialServerGlobalValue` (`mist_trial.rs`), over
  044's `group.rs`, 051's `gallery/ability.rs` and 062's `mist_trial.rs`. The catalogue falls the
  six back to -1 and names the activity crate for the two mist trial names. Tests seen failing on
  `todo!()` first; the design's team test checks the player's team list and a delete test was
  added. Both in-game checks are recorded unticked and wait on 062's mist trial entry request.
- [11-22-2026] (03:16:01) Batch 8 review fixes, after merging `main`: 044's group calls take a
  list and refresh each target once per gallery start or stop, warning once per name the pack
  lacks (`079#gallery-and-activity-ability-groups`); the game seam registers the mist trial
  gallery kind, whose start sets the floor level to 1 (062's `start_floor_level`, tests seen
  failing first); stale 044, 051 and 053 plan text matched to the build. The 8301 fail check
  stands: group 247201001 calls `FailMistTrialDungeonChallenge` on `EVENT_DUNGEON_ALL_AVATAR_DIE`.
- [11-22-2026] (03:56:00) Batch 13 built on `feat/script-activity-bundle-play-bindings`, tests seen
  failing first: `bundle_play.rs` (five names) and exploration's `region_search.rs` (two names),
  the catalogue rows moved off `STUB` with official's failure fallbacks. Three in-game checks
  added, none run; `GetLunaRiteSacrificeNum` and the region names have no 7.2 caller.
- [11-22-2026] (04:16:06) Batch 16 on `feat/script-fungus-fighter-bindings`: `open-shen-script-feature-activity`
  binds `GetCurFungusFighterPlotConfigIdList`, `GetCurFungusFighterTrainingParams` (`{0, 0, 0}` on
  failure through a local `Ret`), `SetCurFungusFighterTrainingParams`,
  `GetCurFungusFighterTrainingValidBackupFungusIdList` (always empty, no 7.2 select request) and
  `IsFungusCaptured` (`fungus_fighter.rs`) over 062's fungus fighter kind; the catalogue names the
  activity crate for the five and falls the setter back to -1. Tests seen failing on `todo!()`
  first. Four in-game checks recorded unticked, not run.
- [11-22-2026] (04:27:56) Batch 13 review fixes: `TryFinishLuminanceStoneChallengeStage` needs
  only the frame's group and takes `group_id` as a lookup id, `AddRegionSearchProgress` sends
  official's empty `RegionSearchNotify`, the -5 and refused grant answers are tested from a
  groupless controller frame, and the Lantern Rite and vintage checks are reworded to what the
  client shows. Tests seen failing first; no in-game check run by this fix.
- [11-22-2026] (03:46:09) Batch 12 on `feat/script-multistage-char-amusement-bindings`: the
  thirteen multistage and char amusement names bound in `open-shen-script-world-play`'s
  `multistage.rs` over 051's new `multistage` module, as designed under "M8 multistage and char
  amusement bindings"; catalogue fallbacks moved to official's failure values. Tests written
  first and seen failing. Not run in-game.
- [11-22-2026] (04:36:32) Batch 12 review fixes: `UpdatePlayerGalleryScore` passes booleans, so
  051's new char amusement gallery kind sends the target `GetCharAmusementGalleryTarget` reads;
  `CharAmusementMultistagePlaySwitchTeam` now lends the level's trial avatars through the game
  seam (051). Tests seen failing first. Not run in-game.
- [11-22-2026] (04:52:39) Batch 16 review fix: `SetCurFungusFighterTrainingParams` appends the pool and takes
  an empty list, as official `getTableValueAsVector`. Tests seen failing first.
- [11-22-2026] (04:50:12) Designed batch 17, the roguelike and rogue diary bindings
  (`roguelike.rs`), on official's no-runtime path (062, `079#roguelike-dungeon-weights`).
- [11-22-2026] (04:55:32) Built batch 17 on `feat/script-roguelike-rogue-diary-bindings`,
  tests seen failing first: `roguelike.rs` and the eleven catalogue rows; no in-game check run
  (none is reachable).
- [11-22-2026] (05:25:40) Batch 17 review fixes: a test for the owner-less 0 of the curse, trap
  and gacha names, seen failing against a `NoPlayer` that propagates; 079's roguelike entry
  records the dungeon per level from `PlayerEnterSceneNotify`.
- [11-22-2026] (10:50:48) Batch 14 built on `feat/script-hide-and-seek-bindings`: the four play reads in
  `open-shen-script-world-play`, `GetHideAndSeekPlayIndex` and `GetHideAndSeekPlayerSkillList`
  in `open-shen-script-feature-activity`, catalogue rows as designed. Tests written alongside the
  code, not seen failing first (no compile slot). The skill list answers `{}` on 7.2 data
  (079). In-game checks added unticked on both crates' indexes; not run.
- [11-22-2026] (10:22:44) Batch 19 built on `feat/script-tower-defense-bindings`: the mechanicus
  calls and `CreateFoundation` in `tower_defense.rs`, the chess calls and `CreateFoundations` on
  official's failure, the catalogue's fallbacks. Tests seen failing first. No in-game check: no
  7.2 script inits a mechanicus or chess play (079#tower-defense-controller-scripts).
- [11-22-2026] (11:09:38) Task boxes synced with main: the three stale duplicate stage 1 lines
  ticked (the challenge class in `crates/open-shen-script/src/fns/challenge.rs`, flow suites in
  `fns/group.rs` over 019's `io_type` and `suite_disk`, and the cut-off `BeginCameraSceneLook` copy,
  built in `fns/client.rs`). Left open: the stage 1 bindings box, since four catalogue-M2 names stay
  blocked (see the M2 notes); the per-provider skeleton task, which runs as each provider is needed;
  the "Unbuilt names by milestone" table is stale for its M5 and M7 rows and is not a task box, so
  it is left to this plan's owner. Docs only.
- [11-22-2026] (10:40:55) Batch 2 designed on `feat/script-death-zones-bindings`: the six death
  zone and regional play names bound in `open-shen-script-feature-exploration` with official's
  values for an empty config, as both configs are server-only (079); `Ret` for `f32`.
- [11-22-2026] (11:22:12) Batch 2 review fixes: `ChangeDeathZone` answers -1 for a non-boolean
  `is_open` (official's throwing cast); the float `Ret` comment, the fallback wording and the
  `DeathFieldPlay` in-game check match official.
- [11-22-2026] (11:47:01) Batch 2 second review fixes: `ChangeDeathZone` answers 0 for a nil or
  non-table param (a missing one is luabind's arity mismatch); the `DeathFieldPlay` check kills
  elite 302016.
- [11-22-2026] (11:58:40) From 050's `fix/world-dungeon-settle-created`: world-dungeon's `settle`
  takes a `Created` instance, as official, so `CauseDungeonSuccess` and `CauseDungeonFail` settle
  one; `cause_dungeon_success_and_fail_leave_a_created_instance_unsettled` becomes
  `cause_dungeon_success_settles_a_created_instance_once`.
- [11-22-2026] (12:08:41) Designed batch 20, the Irodori chess and fleur fair bindings, on
  official's no-play failure (051, 062, `079#fleur-fair-dungeon-params-and-section-execs`).
- [11-22-2026] (12:11:36) Designed batch 21, the dormant activity hooks (`treasure_map.rs`,
  `winter_camp.rs`, `find_hilichurl.rs`, `crystal_link.rs`, `dig.rs`), over 062's reduced kinds.
- [11-22-2026] (17:38:22) On `feat/script-create-vehicle`: `CreateVehicle` in
  `open-shen-script-world-gadget` with 048's player vehicles, as designed under "M8 world record
  bindings"; its test is written but not yet seen failing, since the run had no compile slot.
- [11-22-2026] (19:38:22) On `docs/m8-plan-tidy`, docs only: the catalogue test and index task
  is ticked and the full gate split onto its own box. Main has
  `every_function_the_pack_calls_is_in_the_catalogue`, gated on `OPEN_SHEN_TEST_PACK`, and a
  read of the 7.2.0 pack's scripts against main's catalogue finds 328 functions and 246,783
  calls, none uncatalogued (`EnterCurve` and `TrySetPlayerEyePoint` are the called
  `Unrecovered` ones); the test itself was not run here. The core and all eight binding crates
  have an `INDEX.md` listing their source files, and the index check passes.
  `open-shen-script-world-home` is not on main yet (stage 6), so it has none.
- [11-22-2026] (12:11:36) Designed batch 21, the dormant activity hooks (`treasure_map.rs`,
  `winter_camp.rs`, `find_hilichurl.rs`, `crystal_link.rs`, `dig.rs`), over 062's reduced kinds.
- [11-23-2026] (02:43:00) Batch 18 built on `feat/script-scene-play-battle`, as designed under
  "M8 scene play battle and Aster mid bindings": `scene_play.rs` answers each of the thirteen
  calls with official's missing-battle value (`AddScenePlayBattleProgress` reads its progress as
  a float, since `BigAster.lua` passes one), `aster.rs` binds
  `CreateAsterMidGeneralRewardGadget`, and the catalogue fallbacks moved. Tests written first by
  the design pass; fmt, clippy and the touched crates' tests pass after merging main. The
  `scene_play.rs` in-game check stays unticked (blocked on group 133001413 loading).
- [11-23-2026] (02:44:07) Built batch 20 on `feat/script-irodori-fleur-fair`: the Irodori chess
  calls in `tower_defense.rs` on the chess calls' no tower defense failure, the fleur fair calls
  in `fleur_fair.rs` on official's no-play failure and `GetFleurFairDungeonSectionId` always 0,
  the catalogue's two rows moved and eleven fallbacks set to official's failure values. Tests seen
  failing first; fmt, clippy and the touched crates' tests pass. No in-game check: no 7.2 script
  calls the thirteen names (079#fleur-fair-dungeon-params-and-section-execs,
  079#tower-defense-controller-scripts).
- [11-22-2026] (12:11:18) Batch 22 designed on `feat/script-ugc-home-records`: the five custom
  dungeon names in a new `open-shen-script-feature-ugc` and `UpdateStakeHomePlayRecord` in a new
  `open-shen-script-world-home` (orchestrator picks, pending human review), each answering
  official's value with no custom dungeon and no home group record, both blocked on data no
  source has (079); `Retcode::NOT_IN_CUSTOM_DUNGEON`.
- [11-23-2026] (02:59:37) Batch 22 built on `feat/script-ugc-home-records` as designed, with the
  `script-feature-ugc` and `script-world-home` features, and gated (fmt, clippy, the touched
  crates' tests). Both crates have an `INDEX.md`; no in-game check, as no 7.2 script calls the six.
- [11-23-2026] (04:20:07) On `feat/world-gadget-general-reward-take`:
  `CreateAsterMidGeneralRewardGadget` gives its row's `drop_id` (drop num 1) and `resin` on 048's
  `GeneralReward`, now that the take reads them; test renamed to
  `create_aster_mid_general_reward_gadget_gives_every_world_player_the_difficulty_drop`, seen
  failing first.
- [11-23-2026] (06:10:36) M8 plan tick sweep against main: ticked the binding crate skeleton task.
  Every provider the catalogue names has its crate (`open-shen-script-feature-activity`,
  `-feature-exploration`, `-feature-ugc`, `-feature-widget`, `-player-quest`, `-world-ability`,
  `-world-dungeon`, `-world-gadget`, `-world-home`, `-world-play`), each in `crates/INDEX.md`, the
  workspace and a `script-<provider>` feature of the facade and the game. Stage 6 stays open:
  `open-shen-script-world-home` binds only `UpdateStakeHomePlayRecord`, and `StartHomeGallery`
  waits on 052's home galleries (`079#home-furniture-group-configs`). The look by position check
  can run now (not run here): v72 maps `BeginCameraSceneLookNotify`'s positions, `is_force` and
  flags, and the template notify's `look_pos` and `follow_pos`.
- [11-23-2026] (07:04:18) Designed on `feat/resources-reward-plan-and-death-zone-overlays`:
  `GetDeathZoneStatus` and `ChangeDeathZone` read and switch 069's owner zone map over 017's
  optional `Server/ConfigDeathZone.json`, a change raising `EVENT_DEATH_ZONE_STATUS_CHANGE` on
  the zone's active groups (`079#death-zone-and-regional-play-configs`). The four regional play
  names stay as they were. Tests written against `todo!()` stubs; not yet compiled.
- [11-23-2026] (07:34:19) Built the death zone names over the config as designed, the tests seen
  failing on `todo!()` stubs first. Gate: fmt and workspace clippy pass; the
  script-feature-exploration and game (all features) tests pass. The in-game check is unticked,
  not run.
- [11-23-2026] (11:40:27) `GetFleurFairDungeonSectionId` moved from
  `open-shen-script-world-play` to `open-shen-script-feature-activity` on
  `feat/resources-home-group-and-fleur-fair-overlays`: 0 outside a dungeon, else the first scene
  player's latest section from 062, opened by the optional section execs. The catalogue provider
  is now `ACTIVITY`. No in-game check: no 7.2 script calls it. Tests seen failing on a `todo!()`
  stub first; fmt, workspace clippy and workspace tests pass.
- [11-23-2026] (17:41:45) On `feat/world-scene-death-zones-and-climate`: `CloseClimateArea` passes
  ratio 0 and `ModifyClimatePolygonParamTable` its `meter_inherit_ratio` to 039's
  `modify_climate_area`, which rechecks the meters of the players in the scene.
- [11-23-2026] (22:26:48) M8 W6 on `feat/world-ability-climate-and-lua-calls`: the
  `AbilityLuaCall` executor, design against official 3.4 `Scene::handleAbilityLuaCall` and
  `getLuaCallScriptAndCtxVec`. `ability_lua.rs` registers `execute` as the intent's executor
  (the core now depends on world-ability, as 032 lists); the scripts per call type are the gadget
  half and group half above, the other types log. Each script runs with a pushed frame through
  `gadget.rs`'s `with_frame`; `call_gadget` keeps its contract over the new `run_controller`.
  019's `CallArg` gains `Float(f32)`. Tests:
  `a_gadget_call_runs_the_controller_with_its_params_and_ids`,
  `a_gadget_call_still_runs_once_its_source_is_despawned` (its `GadgetLuaNotifyGroup` finds no
  live context gadget, -1), `a_gadget_call_without_a_controller_runs_nothing`,
  `a_from_group_call_runs_the_sources_group_function`,
  `a_specific_group_call_loads_and_runs_each_listed_group`,
  `a_call_type_whose_feature_is_not_built_runs_nothing`. The stages 2 to 5 box is ticked: every
  other class it names was already bound (`script-world-ability/src/skill.rs`, `fns/points.rs`,
  `fns/vision.rs`, `script-world-gadget/src/platform.rs`). In-game check on
  `crates/open-shen-script/INDEX.md`.
- [11-24-2026] (11:12:26) Sweep E: the look by position and scene 1032 `unlock_input` boxes no
  longer wait on anything (009 maps the camera fields, 050's `revive.rs` raises
  `EVENT_DUNGEON_REVIVE`); both are now plain in-game runs, still unticked.
- [11-24-2026] (18:40:20) `fix/script-test-segfault`: the intermittent `open-shen-script` and
  `open-shen-script-world-ability` test binary crashes were zeroed executable pages from a
  filesystem writeback error on the build machine, not a ScriptLib or Lua runtime bug; the
  evidence and what was ruled out are in 019's progress.
- [11-24-2026] (21:35:29) Design on `fix/script-dump-pack-globals`: the next pack's
  `V2_4/PotionStage` calls `GetPotionDungeonAffixParams`, which settles the Lua name `registerLib`
  binds it under, so it joins the catalogue as `Official`, class activity, provider feature-activity,
  M8, fallback `EmptyTable` (466 names, 455 official), superseding the "not catalogued" note above.
  Official returns `{difficulty_level, dungeon_up_level}` from the scene's `PotionDungeonContext` and
  `ActivityPotionDifficultyExcelConfig`, and an empty table when the scene is no dungeon, holds no
  potion context or the difficulty has no row. Nothing builds the potion activity or its dungeon
  context, so every call takes the empty path and the stub returns exactly that; the difficulty
  excel is client data, so no 079 entry. Test: the catalogue count test.
- [11-25-2026] (13:51:04) `feat/world-script-variable-bindings`: `CreateVariable`,
  `GetVariableValue`, `SetVariableValue` and `GetMonsterID` not bound. Official 3.4 registers none
  of them, both references are stubs, and no pack script calls them, so there is nothing official
  to bind; the four wait on a new open question, and their "Unbuilt names by milestone" rows say
  so. WLD-161 and WLD-366 to WLD-368 are now blocked on it.
- [11-26-2026] (10:30:31) On `feat/world-group-rand-task-patterns`: `FinishRandTask` past its checks calls 060's
  `RandTaskHooks::finish` (the seam's scene encounter, QST-128): 0 for a group no task of the id
  created, else the finish's answer. Test
  `finish_rand_task_hands_a_group_a_rand_task_created_to_the_encounter`, seen failing first.
- [11-26-2026] (18:43:30) On `feat/world-apply-human-answers-20261126`: `CreateVariable`,
  `GetVariableValue` and `SetVariableValue` bound in `fns/group.rs`, `GetMonsterID` in the gadget
  crate's `monster.rs`, each answering 0 for any arguments and a bad context alike, touching
  nothing (human answer 2026-11-26). Tests
  `create_variable_is_bound_and_answers_zero_without_creating_anything`,
  `get_variable_value_is_bound_and_answers_zero`,
  `set_variable_value_is_bound_and_answers_zero_without_writing_anything`,
  `get_monster_id_is_bound_and_answers_zero_even_for_a_live_monster`, each seen failing first.
- [11-28-2026] (08:21:59) On `feat/world-home-galleries` (052): `StartHomeGallery(gallery_id,
  owner_uid)` is bound in `open-shen-script-world-home` over 051's `start_home` with the frame
  scene's players, -1 when refused; `UpdateStakeHomePlayRecord` now adds a stake play on the frame's group (0) and
  answers -1 only on official's failures. Tests
  `start_home_gallery_starts_one_gallery_on_the_group_its_piece_names`,
  `start_home_gallery_is_minus_one_outside_a_home_or_for_an_absent_owner`, each seen failing
  first. The catalogue rows keep their fallbacks for a build without the crate.
- [11-28-2026] (09:12:50) Coverage sweep of the 13 open items against main
  (`docs/plan-sweep-046-042-026-023-058-053-044`). No GAP, so no code changed.
  - STALE, the 10 `**In-game:**` items of the Tests list: copies of the checks `docs/CATALOGUE.md`
    holds under WLD-66, WLD-156, WLD-189, WLD-190, WLD-192, WLD-199, QST-84 and DUN-32, where
    their state lives (none was run in this task). The list now names the catalogue features per
    file, the gallery, seal, blossom, mailbox and offering families included.
  - STALE, removed: the two tasks that only ran a catalogue check. The look by position is
    WLD-172's group 133001045 check and PRO-43's domain 1001 check, both ticked there; scene
    1032's `unlock_input` is WLD-173's, still open there and not run here.
  - STALE, removed: the plan-wide "Full gate" task; every change merged to main runs the gate
    (AGENTS.md), so it marks nothing left to build.
- [11-29-2026] (01:28:00) `docs/proto-v72-recovery-batch-11-29` (WLD-160, WLD-365): static
  analysis finds no 7.2 command for `StopReminderNotify` or `SetLimitOptimizationNotify` (009,
  11-29 entry); asked under Open questions whether to bind both with nothing sent. Both stay
  unbound with their -1 stubs.
- [11-29-2026] (12:32:45) On `fix/world-group-dream-stone-use` (WLD-179, L23-5 rerun): the
  Vanarana dream stone (group 133301306, gadget 70330237) has no use prompt by design. Its gadget
  config carries no interaction in official 3.4 or 7.2; at state 201 its ability arms a
  `TriggerWidgetMusicGameMixin` (music 1, 8 m) whose success adds the modifier running the
  `AraraDreamStone` `ServerLuaTriggerEvent`, which WLD-153 already handles. The rerun account
  owned no lyre (220066), so nothing could fire. No code changed; the check now gives the lyre
  and the song (quest 7300309, push tip 12001) and plays it at the stone.
- [11-29-2026] (20:17:21) On `feat/feature-activity-exhibition-tables`: the exhibition key writes,
  clears and held writes check the frame group against the key's 3.4 storage row (062
  "Exhibitions"), the crate installs `ExhibitionReads` and clears a dungeon's series on
  `EnteredScene`, as designed under "M8 exhibition bindings". Test
  `a_key_write_clear_or_held_write_from_a_group_the_storage_row_lacks_is_minus_one`, seen failing
  on a `todo!()` stub first.
- [11-29-2026] (21:00:29) Exhibition review fixes on `feat/feature-activity-exhibition-tables`:
  the crate also calls `on_dungeon_entered` on world-dungeon's `DungeonStarted`, so a restart in
  place zeroes the dungeon series, and the writer check reads the frame group id's static block
  entry, so `AfterSuccess` needs no loaded group. Test
  `a_dungeon_restart_zeroes_its_series_replaceable_values_with_no_scene_entry` seen failing
  first.
- [11-29-2026] (12:00:00) `feat/feature-exploration-regional-play-config` (FEA-176): the
  regional play var calls and `SetDarkPressureLevel` follow 069's `regional_play` over the live
  pack's official 3.4 `Server/ConfigRegionalPlay.json`, as designed under "Regional plays over
  the config". In-game checks under FEA-176, not run.
- [11-30-2026] (03:00:00) `feat/watcher-kinds-assumed-answers` (WLD-160, WLD-365): `StopReminder`
  and `SetLimitOptimization` bound in `fns/client.rs`, built on the assumed answer to the open
  question: official's return values with nothing sent, as no 7.2 command reaches
  `StopReminderNotify` or `SetLimitOptimizationNotify` (009, 11-29). `StopReminder` is 0;
  `SetLimitOptimization` is -1 for a uid not in the scene (official's missing player), else 0.
  Tests written first and seen failing on `todo!()` stubs. In-game checks under WLD-160 and
  WLD-365, not run.
- [11-30-2026] (12:00:00) `feat/world-script-groups-and-calls` (WLD-174, build-first sprint):
  `SendServerMessageByLuaKey` sends official's `ServerMessageNotify` from the key map resources
  reads off `ServerMessageExcelConfigData`'s `luaKeys`, a server-only column the next pack seeds
  from the official 3.4 server rows; this supersedes the 11-19 empty-map answer, which assumed no
  key source. Tests `a_server_message_by_lua_key_goes_to_the_listed_uids_in_the_scene` and
  `a_server_message_by_lua_key_is_minus_1_for_an_unknown_key_or_over_four_uids`, seen failing
  first.
- [11-30-2026] (13:00:00) `feat/world-script-groups-and-calls` (WLD-203, build-first sprint):
  `GetGatherConfigIdList` is bound in `open-shen-script-world-gadget`, as designed under the
  gadget controller bindings; the point list is the caller's `owner` gathers (agent, the loader
  unrecovered). Test `the_gather_list_holds_the_callers_owned_gathers_in_their_default_state`,
  seen failing on a `todo!()` first.
- [11-30-2026] (14:00:00) `feat/world-script-groups-and-calls` (WLD-369, build-first sprint): the
  chain change event follows a group entry's `event_condition[3101]` when it has one, as official
  `gadget_chain_event_chain_to_groupset_map`; without one the earlier every-chain fallback stays.
  Tests `a_chain_condition_limits_the_change_event_to_the_chains_it_names` and the extended
  `block_extraction_reads_the_renamed_lua_keys`, both seen failing first.
- [11-30-2026] WLD-352 on `feat/world-play-scene-play-battles`: batch 18's thirteen calls answer
  from 051's running battle, official 3.4 `script_lib.cpp`: the group lookup follows the frame
  (`load_group_or_own`), the scene owner must be in the world and the play is the entry holding
  the group. `PrestartScenePlayBattle` needs `duration` and `start_cd` and rising stage
  thresholds led by 0; `AddScenePlayBattleProgress` cuts a float toward 0 and a negative add
  goes to the sub; `ScenePlayBattleUidOp` reads its lists before the lookup, as before;
  `CreateScenePlayGeneralRewardGadget` needs the entry's `generalRewardConfigId`, answers 0 for a
  direct-to-bag entry and otherwise spawns the reward gadget in the reward group with 048's
  `GeneralReward` of the owner's world level column (official pays each player at its own world
  level; one drop is all 048 holds). Tests seen failing on `todo!()` first; in-game checks under
  WLD-352, not run.
- [11-30-2026] `feat/proto-v72-gaps` (WLD-364, build-first sprint): `TrySetPlayerEyePoint` is bound
  in `vision.rs` as its Lua twin in the pack's `Common/TD_Lib.lua` (Design, post-3.4 names); the
  catalogue moves it to `Recovered` (455, 6, 4 and 1 by origin). The region shapes come from the
  group script by the two tables' `config_id`, the position from the frame player's current avatar.
  Tests `try_set_inside_the_small_region_sets_its_point_and_on_opt_1_the_vision_types`,
  `try_set_outside_the_big_region_clears_and_on_opt_1_resets_the_vision_types` and
  `try_set_between_the_regions_keeps_the_point_and_the_vision_types`, seen failing on a `todo!()`
  stub first. In-game check under WLD-364, not run.
  - Review fixes (same date), matching the twin: the vision types apply on `opt_type` 1 whatever
    the set or clear answered, a nil `opt_type` or list changes no vision type, and a region other
    than a sphere or a cube is neither inside nor outside. Tests
    `try_set_applies_the_vision_types_even_when_the_set_or_clear_fails`,
    `try_set_takes_a_nil_opt_type_or_vision_list_as_no_vision_change`,
    `try_set_neither_sets_nor_clears_on_a_region_shape_the_helper_cannot_test` and
    `try_set_on_opt_0_sets_the_point_and_leaves_the_vision_types` (split from the between test,
    which now asserts the kept point), the first three seen failing first.
- [11-30-2026] `feat/client-recovery-gameplay-readers` (WLD-159, build-first sprint): `EnterCurve`
  is bound to a neutral fallback in `fns/client.rs`: -1 for a uid not in the scene, else 0, and
  nothing sent. Static reads of the 7.2 data: the base and v72 protocols name no curve message;
  the one caller, `V4_0/Undersea_OceanCurrent`'s `SLC_EnterOceanCurrent`, is required only by
  group 250101033 of scene 50101 (a test scene), and its curve type `OceanCurrent` is an unset
  global, so the call passes nil there. Several 7.2 gadget ability files
  (`ConfigAbility_Scene_V4_8_OceanCurrent`, `ConfigAbility_Scene_V6_0`,
  `ConfigAbility_Scene_UnderSea` and others) send `SLC_EnterOceanCurrent` from their ocean current
  entrances, so the 7.2 client's own curve move is the likely effect. Test
  `enter_curve_is_minus_1_for_a_uid_outside_the_scene_and_sends_nothing`, seen failing first.
  The catalogue origin stays `Unrecovered`.
- [11-30-2026] WLD-352 review fix on `feat/world-play-scene-play-battles`:
  `CreateScenePlayGeneralRewardGadget` pays each world player the reward column of its own world
  level, through 048's `player_drops`, and leaves out a player past the columns, as official's
  `qualify_info_map` from `findMpPlayRewardConfig`. Test
  `the_general_reward_gadget_pays_each_player_the_column_of_their_own_world_level`, seen failing
  first.
- [12-03-2026] (b263, `feat/player-avatar-duplicate-conversion`, FEA-268) `UnlockFloatSignal`
  runs 062's `unlock_float_signal` on the scene owner and answers 0, or -1 on a refusal; test
  `unlock_float_signal_answers_through_the_owner_s_summer_time` replaces
  `unlock_float_signal_answers_minus_one`.
- [12-04-2026] (09:05:24) `fix/script-player-quest-quest-state-entity-zero`, C-19 (QST-71):
  official 3.4 `GetQuestState` gives entity id 0 no meaning. `Scene::findEntity` looks 0 up like
  any id, finds nothing, and the call answers `QUEST_STATE_NONE`; no sibling quest binding takes
  an entity. The binding already does this, so nothing changed beyond the pinning test
  `get_quest_state_reads_entity_0_as_no_avatar_not_the_context_player`. The pack's scripts for
  groups 133004148, 133004149 and 133001244 (not official groups) pass 0 and expect the context
  player; they need `evt.target_eid`, a pack change.
- [12-23-2026] `feat/enter-curve` (WLD-159): `EnterCurve` sends, and `CurveKind` is installed with the
  client's seven names. The fifth argument, the vehicle, is ours: the moth rings need it.
- [12-26-2026] (17:40:00) On `feat/server-0114` (WLD-167, WLD-211, WLD-317): `KillEntityByConfigId`, a
  kill policy of `KillGroupEntity` and `KillExtraGroupSuite` kill gadgets without HP too, as the 7.3
  game does and the scripts expect: group 133301394's sealed door only opens by its policy kill, and
  group 133315089 waits for `ANY_GADGET_DIE` of a door without HP it kills itself. A `KillGroupEntity`
  list, `RemoveEntityByConfigId`, `RemoveExtraGroupSuite`, `GoToGroupSuite`, a refresh and a group's
  end are unchanged. Tests seen failing first. In-game checks not run.
- [12-27-2026] (00:40:00) On `feat/server-0114` (CMB-112): the darts of gallery 91401 call
  `SLC_ThrowDarts_TargetHit` as `CurGalleryControlGroup`, and the row names no control group. `StartGallery`
  and `SetPlayerStartGallery` now note their group as the gallery's `starter`, which hears such calls; the
  gallery's own events still go to a control group only. Test seen failing first. Not run in the game.
- [12-27-2026] (06:15:00) On `feat/server-0116`, CMB-119: `SetEntityServerGlobalValueByConfigId`,
  `ByEntityId` and `SetTeamServerGlobalValue` take a key without `SGV_` that a
  `ServerUpdateGlobalValueMixin` of the pack names, as the client holds that value for the server to
  update. It goes out as `ServerUpdateGlobalValueNotify` and is not kept, since the client reports it
  back. An add of such a key is `AddEntityGlobalFloatValueByConfigId`.
- No function of the library gives a player an item, and none is added. A script calls
  `AddQuestProgress` and the quest step's `gainItems` gives it; a step whose finish rolls its
  predecessor back gives one each time (7407102, player-quest
  `every_gear_a_script_reports_taken_gives_one_and_opens_the_step_for_the_next`). Taking items is
  `ActiveGadgetItemGiving`, whose take back returns them.
