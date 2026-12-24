# Index of `open-shen-script/`

The core script crate (plan 053): the `ScriptLib` table group Lua calls, the binding API every
`open-shen-script-<provider>` crate builds on, the function catalogue and the stubs for every
unbound name.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/bind/cx.rs`: `ScriptCx`, the lent world and frame, with `context_gadget` and `context_monster`, the group lookups bindings share
  (loaded only, `Scene::findGroup` loading, and `getActiveGroup`) and the scene entity lookups.
- `src/bind/mod.rs`: `bind`, `Ret` (`()` for a `void` function), `OrZero`, `bind_function`
  (catalogue or plugin name and double-binding checks), the call path through `host` and
  `current_frame`, the binding's failure value for a bad context or argument, and the
  process-wide per-name failure throttle.
- `src/bind/plugin.rs`: Names server plugins define: `allow_plugin_names` (fixed before the first
  world), `bind_plugin_functions` binding each to one `PluginFunction`, `Ret` for `MultiValue`.
- `src/call/ability.rs`: The `AbilityLuaCall` executor (official `Scene::handleAbilityLuaCall`):
  `Gadget` and `OwnerGadget` calls on the captured gadget's controller, `FromGroup`,
  `OwnerFromGroup`, `SpecificGroup` and `AbilityGroupSourceGroup` (the call's `source_group`) calls
  on group functions, with the float params, the
  invoking uid and the source and target ids; `CurChallengeGroup`, `CurGalleryControlGroup` and
  `CurScenePlay` on world-group's `cur_play_groups`; `LevelBankZoneContainsGroup` on
  every loaded group that defines the function; only the types official reads it for need a
  source; other call types run nothing.
- `src/call/exec.rs`: `ExecuteGroupLua` and `ExecuteActiveGroupLua`, the nested call through
  `ENVS_REGISTRY` with a pushed `CallFrame`.
- `src/call/gadget.rs`: `GadgetCall`, `call_gadget` over `run_controller` and `with_frame` (top
  level, through 046's `run_lua_call`, the frame popped on every path) and
  `call_gadget_in_call` (inside a running call, through its host), official `executeGadgetLua`
  on a fresh run of `Gadget/<controller>.lua` with a `FrameSource::Gadget` frame;
  `MonsterCall` and `call_monster` (official `Monster::onDie`'s call: `Monster/<controller>.lua`,
  a `FrameSource::Monster` frame with only the scene and owner uid); `GadgetLuaNotifyGroup`.
- `src/call/mod.rs`: `CallFrame` (with the running trigger), `FrameSource` (a controller call's
  gadget or monster among them), `CallStack`,
  `current_frame` over 046's `CurrentCall`, `call_lib` (a `ScriptLib` function called from
  outside Lua as the world owner).
- `src/catalogue/mod.rs`: `CATALOGUE`, all 465 names with `FnClass`, provider crate, `Origin`,
  `Milestone` and `Fallback`; `entry`.
- `src/catalogue/stub.rs`: The `ScriptLib` `__index` stub for unbound names and their fallbacks.
- `src/error.rs`: `ScriptError`.
- `src/fns/authority.rs`: `ForceRefreshAuthorityByConfigId` and `TryReallocateEntityAuthority`
  over world-scene's `force_authority`, for a monster or gadget of the own group.
- `src/fns/chain.rs`: `GetChainLevel` (the owner's record, or a player of this world by uid; 0 on
  any miss) and `SetChainLevel` over player-core's gadget chains (-1 without the row or its
  `isAllowLuaRevise`), and `on_chain_level_changed`, which raises
  `EVENT_GADGET_CHAIN_LEVEL_CHANGE` on each group of the owner's scenes whose block entry
  registers it.
- `src/fns/challenge.rs`: The 16 official challenge functions (`ActiveChallenge`,
  `StartChallenge`, `StopChallenge`, the father and child calls, progress, duration, marks and
  the started queries) over 047's `challenge` module.
- `src/fns/client.rs`: `ShowReminder` (`DungeonShowReminderNotify` to the scene),
  `ShowReminderRadius` (to players whose current avatar is inside the radius) and
  `ShowReminderByUid` (to each listed uid in the scene, -1 for a list that does not read); the
  common tips and `ShowCommonPlayerTips` (to the owner), `ShowClientGuide`, `ShowClientTutorial`,
  `ShowTemplateReminder`, `AssignPlayerShowTemplateReminder` (to each listed uid in the scene),
  `RevokePlayerShowTemplateReminder` (`is_revoke`; the whole scene without a `uid_vec` key),
  `AssignPlayerUidOpNotify` (`NormalUidOpNotify` to each `target_uid_list` uid in the scene; all
  five keys required, as official's one `getTableValue`),
  `SendServerMessageByLuaKey` (always -1, no lua key map), `StopReminder` (0),
  `SetLimitOptimization` (-1 for a uid not in the scene, else 0), both sending nothing, as the
  7.2 client's 4838 handler shows a reminder rather than stopping one and 7.2 has no command for
  `SetLimitOptimizationNotify`, `EnterCurve` (each `CurveKind` through its own message, an ocean
  current without one and at 12 m/s without a speed), `ScenePlaySound`,
  `NotifyAllPlayerPerformOperation`,
  `SetPlayerInteractOption`, `SetEnvironmentEffectState` and the two camera looks, a delayed
  look waiting as `PendingCameraLook` on the scene, the template look leaving its timing to the
  template (-1); the `KeepRotType` Lua global.
- `src/fns/entity.rs`: `KillEntityByConfigId`, `RemoveEntityByConfigId`, `KillGroupEntity`,
  `DelAllSubEntityByOriginOwnerConfigId` (world-group's `del_sub_entities` on the own group),
  `GetEntityType`, `GetEntityIdByConfigId`, `GetConfigIdByEntityId`, `GetGroupIdByEntityId`,
  `GetPosByEntityId`, `GetRotationByEntityId`.
- `src/fns/group.rs`: Group variables (own, by group, temp, created, logic state), suites, flow
  suites, `GoBackGroupSuite`, `RefreshGroup`, group timers, time axes, dead groups,
  `CheckIsInGroup`, `GetGroupSuite`, `GetCurTriggerCount`, `CreateGroupTrigger`,
  `GetContextGroupId`, `SetGroupReplaceable` (true, or false for a group it cannot find, as
  official), and the reference-only `CreateVariable`, `GetVariableValue`, `SetVariableValue`
  (always 0).
- `src/fns/log.rs`: `PrintContextLog`, `PrintLog`, `PrintGroupWarning`.
- `src/fns/mod.rs`: The core's installer list.
- `src/fns/player/avatar_route.rs`: `MoveAvatarByPointArray` and
  `MoveAvatarByPointArrayWithTemplate` over world-scene's `move_avatar_by_point_array` (`speed` read
  leniently from the param table).
- `src/fns/player/mod.rs`: `MarkPlayerAction` (world-group's `PlayerActionMarked` for the scene
  owner, with the group's block area), `MarkGroupLuaAction` (telemetry, `trace!`),
  `GetPlayerItemNum` (player-core's `item::count`, -1 for an id in no item table),
  `IsPlayerTransmittable` (in the scene and not entering), `IsPlayerAllAvatarDie` (world-combat's
  `Life` over the scene team), `GetPlayerVehicleType` (0, no vehicle is built),
  `UpdatePlayerValidPos` (world-scene's `set_last_valid`), `TransPlayerToPos` and `MovePlayerToPos`
  (world-scene's `begin_transfer` to four spots around `pos`, another scene only a world or room
  this world has spawned, saved or set as its main scene), the M6 uid and entity getters
  (`GetAvatarEntityIdByUid`, `GetTeamEntityIdByUid`, `GetUidByAvatarEntityId`,
  `GetUidByTeamEntityId` and the recovered `GetTeamUidByEntityId`, 0 on a miss), `CheckIsInMpMode`
  (`WorldState::mode`) and `GetSurroundUidList`.
- `src/fns/player/vision.rs`: Eye points (`SetPlayerEyePoint`, `SetPlayerEyePointStream`,
  `SetPlayerEyePointLOD`, `ClearPlayerEyePoint`, official `SetPlayerEyePointImpl`: the own
  group's small region, the big one by config) and group vision types (`Set`, `Add`,
  `DelPlayerGroupVisionType` over a uid list, `GetPlayerGroupVisionType` reading the final set,
  `ForbidPlayerRegionVision` and `RevertPlayerRegionVision` on one uid, -1 for a uid not in the
  scene), and `TrySetPlayerEyePoint`, the pack's `Common/TD_Lib.lua` helper of that name run
  natively.
- `src/fns/region.rs`: `GetRegionEntityCount`, `GetRegionConfigId`, `IsInRegion`.
- `src/fns/scene/force.rs`: `UnlockForce` and `LockForce` on the frame's scene: player-core's
  `set_forces` for the owner in a world or room scene, world-scene's instance forces otherwise;
  -1 when the set does not change.
- `src/fns/scene/level_tag.rs`: `ChangeToTargetLevelTag` (world-scene's `change_level_tag` on the
  row's scene; 564 for a current tag, a series' untouched initial tag included, 563 in cooldown),
  `ChangeToTargetLevelTagWithParamTable` (the same with a `TerrainJump` to the four spots around
  `pos`, -1 for a missing `pos` or a spot outside the row scene's layout), `GetCurrentLevelTagVec`
  (the series' current tags, `{}` for no series), `IsLevelTagChangeInCD` (true with no owner or no
  series) and `LevelTagCooldown` (official's per series `changeCd` and the five-changes-in-10-s
  burst rule, not saved).
- `src/fns/scene/mod.rs`: `GetSceneUidList`, `GetServerTime`, `GetSceneOwnerUid`, `GetGameHour`,
  `GetGameTimePassed`, `GetServerTimeByDate`, `GetServerTimeByWeek`, `GetGmtOffset` (the region
  offset from player-core's `DailyRules`), `GetSceneTimeSeconds`, `GetTimeOffsetSec`,
  `SetWeatherAreaState` (world-scene's open and close on the frame's scene, -1 when unchanged),
  `CloseClimateArea` and `ModifyClimatePolygonParamTable` (world-scene's climate area types on
  the frame's scene, -1 for a missing key or an area with no config, 0 when the type already
  matches; no climate meter reacts yet, so nothing shows in game),
  `EnterWeatherArea` (world-scene's `enter_weather_area` for the context player, -1 when the area
  is not open or the player is offline), `AddSceneTag`, `DelSceneTag`, `CheckSceneTag`
  (world-scene's tags for the owner's world, scene 0 the frame's, -1 or false for a transient
  dungeon the owner is not in; a loading tag reloads the terrain), `GetLevelTagNameById`,
  `GetCurrentGroupWeather` (world-scene's `climate_at` at the group's block position),
  `PlayCutScene` and `PlayCutSceneWithParam` (world-scene's `play_cut_scene`, a non-zero
  `wait_time` its wait; -1 while the scene waits), `on_cut_scene_ended`, which raises
  `EVENT_CUTSCENE_END` on the group (`param2` 1 when every player finished), and
  `SkipTeyvatTime` (world-scene's `skip_game_time` for the context uid's player in the scene).
- `src/fns/scene/points.rs`: `HideScenePoint`, `UnhideScenePoint`, `UnlockScenePoint`,
  `LockCurScenePoint` (a `PORTAL` trans point only) and `UnfreezeGroupLimit` over player-core's
  scene progress for the scene owner on the frame's scene.
- `src/lib.rs`: `PLUGIN` (`script`), the installer pushed into 046's `VmInstallers`,
  `script_lib`, the public binding API.
- `src/testing.rs`: Test harness: a world from the real plugins, a test member builder, the
  owner's and a guest's avatar, team entities, peers, a bare gadget, controller scripts, ticks and timers, the `Record` probe, `group_script`.
- `tests/catalogue.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: counts the `ScriptLib`
  calls under its `Scripts/` and fails on a called name missing from `CATALOGUE`.
