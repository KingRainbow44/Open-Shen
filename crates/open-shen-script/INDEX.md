# Index of `open-shen-script/`

The core script crate (plan 053): the `ScriptLib` table group Lua calls, the binding API every
`open-shen-script-<provider>` crate builds on, the function catalogue and the stubs for every
unbound name.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/ability_lua.rs`: The `AbilityLuaCall` executor (official `Scene::handleAbilityLuaCall`):
  `Gadget` and `OwnerGadget` calls on the captured gadget's controller, `FromGroup`,
  `OwnerFromGroup` and `SpecificGroup` calls on group functions, with the float params, the
  invoking uid and the source and target ids; other call types run nothing.
  - [ ] **In-game:** at a group scene object whose gadget ability runs a `FromGroup`
    `ServerLuaCall` (a `ServerLuaCall` site of `ConfigAbility_Scene_Gear_*`), trigger the gadget;
    the server log shows the group function's ScriptLib calls and the group reacts (its variable
    or suite changes).
- `src/bind.rs`: `bind`, `Ret` (`()` for a `void` function), `OrZero`, `bind_function`
  (catalogue and double-binding checks), the call path through `host` and `current_frame`, the
  binding's failure value for a bad context or argument, and the process-wide per-name failure
  throttle.
- `src/catalogue.rs`: `CATALOGUE`, all 465 names with `FnClass`, provider crate, `Origin`,
  `Milestone` and `Fallback`; `entry`.
- `src/cx.rs`: `ScriptCx`, the lent world and frame, with `context_gadget`, the group lookups bindings share
  (loaded only, `Scene::findGroup` loading, and `getActiveGroup`) and the scene entity lookups.
- `src/error.rs`: `ScriptError`.
- `src/exec.rs`: `ExecuteGroupLua` and `ExecuteActiveGroupLua`, the nested call through
  `ENVS_REGISTRY` with a pushed `CallFrame`.
- `src/fns/authority.rs`: `ForceRefreshAuthorityByConfigId` and `TryReallocateEntityAuthority`
  over world-scene's `force_authority`, for a monster or gadget of the own group.
  - [ ] **In-game:** in co-op, both players enter the Andrius arena of group 133002259 (scene 3,
    near x 1990, z -262) and the guest picks option 2902 to start the fight; the guest then walks
    out of region 259008 while the host stays, and the fight carries on for the host without
    the arena freezing.
- `src/fns/avatar_route.rs`: `MoveAvatarByPointArray` and `MoveAvatarByPointArrayWithTemplate`
  over world-scene's `move_avatar_by_point_array` (`speed` read leniently from the param table).
  - [ ] **In-game:** in scene 3 at group 133217262 (near x -4406, z -3807), step into a region
    whose enter action calls `MoveAvatarByPointArray`; the avatar travels the point array facing
    its way and stops at the last point.
- `src/fns/chain.rs`: `GetChainLevel` (the owner's record, or a player of this world by uid; 0 on
  any miss) and `SetChainLevel` over player-core's gadget chains (-1 without the row or its
  `isAllowLuaRevise`), and `on_chain_level_changed`, which raises
  `EVENT_GADGET_CHAIN_LEVEL_CHANGE` on each group of the owner's scenes whose block entry
  registers it.
  - [ ] **In-game:** on an account whose chain 100004 is still 0, `tp -1952 152 5938 3` (scene 3,
    group 133307139); its permission operator 139008 needs chain 100004 at level 1, so it offers
    only the low-permission option 495.
  - [ ] **In-game:** `tp -2463 -8 5473 3` (scene 3, group 133309500, `V3_1/SetChainLevel`) and
    light the urn's three torches (the torch routes of groups 133309218, 133309219 and
    133309220); the urn 500001 turns to `GearStart`, the server log shows chain 100004 raised by
    one with a `GadgetChainLevelChangeNotify`, and cutscene 109 plays. After `relog` the level
    holds.
- `src/fns/challenge.rs`: The 16 official challenge functions (`ActiveChallenge`,
  `StartChallenge`, `StopChallenge`, the father and child calls, progress, duration, marks and
  the started queries) over 047's `challenge` module.
  - [x] **In-game:** start a timed open-world challenge (kill the enemies within the time); the
    challenge UI counts kills and time, success spawns the reward chest.
- `src/fns/client.rs`: `ShowReminder` (`DungeonShowReminderNotify` to the scene),
  `ShowReminderRadius` (to players whose current avatar is inside the radius) and
  `ShowReminderByUid` (to each listed uid in the scene, -1 for a list that does not read); the
  common tips and `ShowCommonPlayerTips` (to the owner), `ShowClientGuide`, `ShowClientTutorial`,
  `ShowTemplateReminder`, `AssignPlayerShowTemplateReminder` (to each listed uid in the scene),
  `RevokePlayerShowTemplateReminder` (`is_revoke`; the whole scene without a `uid_vec` key),
  `AssignPlayerUidOpNotify` (`NormalUidOpNotify` to each `target_uid_list` uid in the scene; all
  five keys required, as official's one `getTableValue`),
  `SendServerMessageByLuaKey` (always -1, no lua key map), `ScenePlaySound`,
  `NotifyAllPlayerPerformOperation`,
  `SetPlayerInteractOption`, `SetEnvironmentEffectState` and the two camera looks, a delayed
  look waiting as `PendingCameraLook` on the scene, the template look leaving its timing to the
  template (-1); the `KeepRotType` Lua global.
  - [ ] **In-game:** blocked until something registers group 133003101 (scene 3): it is a
    `dynamic_load` group of the 3.2 photograph activity (gallery 29011), and no quest or stock
    command registers it, so `tp 2404 313 -1686 3` loads nothing yet. Once loaded, pick the photo
    worktop's option on gadget 101001; reminder 600158 shows, from `ShowReminderByUid`.
    `IsWidgetEquipped` is still an unbound stub reading false, so it shows whatever is equipped.
  - [ ] **In-game:** go to group 133001045 (scene 3, near x 1748, z -1527) and let its `T1` time
    axis pass; the camera turns to x 1746, y 200, z -1526 for 3 s and gives control back.
  - [ ] **In-game:** in scene 20128, set group 220128004's `big_west` variable to 4 (its
    `VARIABLE_CHANGE_4127` trigger); after 1 s the camera turns to gadget 4013 for 4 s.
  - [ ] **In-game:** go to group 133212022 (scene 3, near x -3696, z -1759) before its monster
    has died; when the group loads, the heavy rain effect shows around x -3698, z -1756.
  - [ ] **In-game:** with group 133212022 loaded, walk more than 30 m from x -3696, z -1759
    (its region 22012); the heavy rain effect changes as its leave region trigger resets it.
  - [ ] **In-game:** in scene 1032 (group 201032010), let its `unlock_input` timer fire; the
    player input its script disabled comes back. Waits on 050 raising `EVENT_DUNGEON_REVIVE` in
    scene 1032, or 058 raising `EVENT_QUEST_FINISH` 1110204 for group 201032001's `tutorial`
    timer; nothing else disables the input or starts that timer.
  - [ ] **In-game:** defeat every monster of group 133001306 (scene 3, near x 1875, z -1548);
    the horn sound `LevelHornSound001` plays at x 1868, z -1548.
  - [ ] **In-game:** start a character trial (scene 41005, group 241005003); the avatar try-out
    common tip shows, and closes when the script closes it.
  - [ ] **In-game:** walk into region 526002 of group 133008526 (scene 3, near x 972, y 297,
    z -948); its enter region trigger calls `ShowReminder(context, 30080115)` and the reminder
    text shows on screen.
  - [ ] **In-game:** in scene 7, walk into region 3009 of group 177002003 (near x 1499, y 196,
    z 845); its enter region trigger calls `AssignPlayerShowTemplateReminder` with template
    reminder 164, the Michiae Matsuri push page for param 6051. The row is gated on
    `NEW_ACTIVITY_MICHIAE_MATSURI` and its style shows it the first time only, so the client may
    skip it with the activity closed or on an account that has seen it.
  - [ ] **In-game:** in scene 3, start group 133108225's challenge by walking into region 225011
    (near x -396, y 202, z -683); 5 s later its time axis adds suite 5, and entering region
    225022 calls `AssignPlayerShowTemplateReminder` with template reminder 160 (3 s) and
    the reminder shows. Waits on the Lantern Rite salvage bundle 20104102 loading the
    `dynamic_load` group, and on `GetLanternRiteValue` (an M8 stub returning -1, so the start
    condition fails until it is bound).
  - [ ] **In-game:** in co-op hide and seek at group 133002121 (`tp 2068 235 -447 3`), wait for
    the `energy` time axis during the hunt (about 80 s in, then about 160 s, each give or take
    30 s); a new energy orb spawns and every player sees the energy drop tip for 3 s (param
    index 12). Waits on its activity: the group is `dynamic_load` and runs a gallery.
  - [ ] **In-game:** in the scene 20154 boss dungeon, stand outside region 1008 of group
    220154001 (28 m around x 0, z -1.5) when monster 1001 starts its battle; warning reminder
    214 shows, and walking into region 1008 clears it at once (`RevokePlayerShowTemplateReminder`,
    `is_revoke` at 15 on 23631, sent to the whole scene).
  - [ ] **In-game:** let a seelie of group 133001004 reach its last point; its action calls
    `ShowReminder` and the reminder shows. Waits on 048's platforms (the trigger is
    `EVENT_PLATFORM_REACH_POINT`) and on its quest: the group is `dynamic_load` and loads only
    once a quest registers it (058 calling 046's `register_dynamic_group`).
  - [ ] **In-game:** with group 133001041 registered by its quest, teleport or log in within 50 m
    of (1411, 235, -1472) so the group loads with the avatar inside; its `GROUP_LOAD` trigger
    calls `ShowReminderRadius` with radius 50 and the reminder shows. Walking in from farther
    away shows nothing: the trigger runs once, at load. Waits on its quest: the group is
    `dynamic_load` (058 calling 046's `register_dynamic_group`).
- `src/fns/entity.rs`: `KillEntityByConfigId`, `RemoveEntityByConfigId`, `KillGroupEntity`,
  `DelAllSubEntityByOriginOwnerConfigId` (world-group's `del_sub_entities` on the own group),
  `GetEntityType`, `GetEntityIdByConfigId`, `GetConfigIdByEntityId`, `GetGroupIdByEntityId`,
  `GetPosByEntityId`, `GetRotationByEntityId`.
  - [ ] **In-game:** `tp 5 1 0 33743` (group 233743007's block anchor), start the monster tide
    of that `force_clean_sub_entity` group and let monsters 7009, 7011, 7021 and 7022 fire; when
    the tide's 12th monster dies, every bullet and field those four left in the arena vanishes
    at once. Waits on scene 33743 loading through `tp` and on its challenge start.
  - [ ] **In-game:** finish the challenge of group 133001047; its `CHALLENGE_SUCCESS` action calls
    `KillGroupEntity` with `GROUP_KILL_MONSTER` and the group's monsters die. Waits on 047's
    challenges, 049's monster builder and its quest: the group is `dynamic_load` (058 calling
    046's `register_dynamic_group`).
- `src/fns/force.rs`: `UnlockForce` and `LockForce` on the frame's scene: player-core's
  `set_forces` for the owner in a world or room scene, world-scene's instance forces otherwise;
  -1 when the set does not change.
  - [ ] **In-game:** at scene 3 `tp 2134 208 -1167 3`, run `quest accept 30602 --force` (quest
    unfinished) and pick the quest domain at Amber's door to enter dungeon 1001 (scene 20009);
    light the Pyro monument (gadget 264 of group 220009011) with Amber's charged attack; the
    wind currents appear (13 `SceneForceUnlockNotify`, forces 8 to 15 and 17 to 21) and gliding
    into one lifts the player.
- `src/fns/group.rs`: Group variables (own, by group, temp, created, logic state), suites, flow
  suites, `GoBackGroupSuite`, `RefreshGroup`, group timers, time axes, dead groups,
  `CheckIsInGroup`, `GetGroupSuite`, `GetCurTriggerCount`, `CreateGroupTrigger`,
  `GetContextGroupId`, `SetGroupReplaceable` (true, or false for a group it cannot find, as
  official).
  - [ ] **In-game:** walk into region 47012 of group 133001047 (scene 3, near x 1724, z -1525);
    its enter region trigger runs `AddExtraGroupSuite` and the suite 2 gadgets appear. Waits on
    its quest: the group is `dynamic_load` (058 calling 046's `register_dynamic_group`).
  - [ ] **In-game:** solve an open-world puzzle whose script counts progress in a group variable
    and refreshes to a reward suite (`SetGroupVariableValue`, `RefreshGroup`); the chest appears
    when the last step is done.
- `src/fns/level_tag.rs`: `ChangeToTargetLevelTag` (world-scene's `change_level_tag` on the
  row's scene; 564 for a current tag, a series' untouched initial tag included, 563 in
  cooldown), `ChangeToTargetLevelTagWithParamTable` (the same with a `TerrainJump` to the four
  spots around `pos`, -1 for a missing `pos` or a spot outside the row scene's layout),
  `GetCurrentLevelTagVec` (the series' current tags, `{}` for no series),
  `IsLevelTagChangeInCD` (true with no owner or no series) and `LevelTagCooldown` (official's
  per series `changeCd` and the five-changes-in-10-s burst rule, not saved).
  - [ ] **In-game:** in scene 5, finish quest 7217746 with group 155005017 on suite 2; its
    `QUEST_FINISH_17005` trigger changes level tag 1 (day, series 1's initial tag) to 2 (night),
    and the scene turns to night lighting. Level tags of other series set earlier stay.
  - [ ] **In-game:** `tp -181 236 3471 3` (Vanarana dream stone, group 133301306), run
    `quest accept 7302525 --force` so the stone unlocks (state 201), then use the stone;
    `GetCurrentLevelTagVec` reads series 12's tag 38 (`3.0_Dream`), the change to 39 plays a
    short loading screen and Vanarana shows its reality state.
  - [ ] **In-game:** `tp 333 120 307 9` (Golden Apple, group 199001071), run
    `quest accept 4006809 --force` and `quest finish 4006809` (its exec changes to level tag 16,
    scene tag 1015), then `quest accept 4007010 --force` and `quest finish 4007010` (the group to
    suite 3, which holds the drum portal); use the drum portal (gadget 71016); a short loading
    screen plays and the avatar lands near x 337.5, z 305.9 facing yaw -82.7, the level tag now
    17 (`ChangeToTargetLevelTagWithParamTable`).
- `src/fns/log.rs`: `PrintContextLog`, `PrintLog`, `PrintGroupWarning`.
- `src/fns/mod.rs`: The core's installer list.
- `src/fns/player.rs`: `MarkPlayerAction` (world-group's `PlayerActionMarked` for the scene owner,
  with the group's block area), `MarkGroupLuaAction` (telemetry, `trace!`),
  `GetPlayerItemNum` (player-core's `item::count`, -1 for an id in no item table),
  `IsPlayerTransmittable` (in the scene and not entering), `IsPlayerAllAvatarDie` (world-combat's
  `Life` over the scene team), `GetPlayerVehicleType` (0, no vehicle is built),
  `UpdatePlayerValidPos` (world-scene's `set_last_valid`), `TransPlayerToPos` and
  `MovePlayerToPos` (world-scene's `begin_transfer` to four spots around `pos`, another scene
  only a world or room this world has spawned, saved or set as its main scene), the M6 uid and
  entity getters (`GetAvatarEntityIdByUid`, `GetTeamEntityIdByUid`, `GetUidByAvatarEntityId`,
  `GetUidByTeamEntityId` and the recovered `GetTeamUidByEntityId`, 0 on a miss),
  `CheckIsInMpMode` (`WorldState::mode`) and `GetSurroundUidList`.
  - [ ] **In-game:** in group 133008487 (scene 3, Dragonspine, near x 1040, z -848), fly or climb
    into region 487021 (about y 575); the avatar is moved to about x 1174, y 407, z -1021 (1 m
    along x from the script's point).
  - [ ] **In-game:** in co-op, at worktop 183001 of group 133212183 (scene 3, Inazuma, near
    x -3183, z -3266), choose the electro core trial option; `CheckIsInMpMode` answers true,
    reminder 400053 shows and the trial does not start. Alone, the same option starts it.
  - [ ] **In-game:** with quest 101610 finished and group 133107087 on suite 2 (scene 3, near
    x -654, z 244), leave and come back so the group reloads; its load trigger reads the first
    scene player's avatar through `GetAvatarEntityIdByUid` into `GetQuestState`, refreshes to
    the empty suite 1 and the gadgets are gone.
- `src/fns/points.rs`: `HideScenePoint`, `UnhideScenePoint`, `UnlockScenePoint`,
  `LockCurScenePoint` (a `PORTAL` trans point only) and `UnfreezeGroupLimit` over player-core's
  scene progress for the scene owner on the frame's scene.
  - [ ] **In-game:** walk into region 101 of group 133001112 (scene 3, near x 1340, z -1861) and
    defeat the monster it spawns; its die trigger calls `UnlockScenePoint(context, 40)` and point
    40 shows unlocked on the map, also after a relog.
  - [ ] **In-game:** in group 133004088 (scene 3, near x 2258, z -260), turn gadget 342 to
    `GearStart`; its trigger calls `UnfreezeGroupLimit(context, 50)`, the owner gets
    `UnfreezeGroupLimitNotify` for point 50 and a relog's `GetScenePointRsp` lists 50 in
    `group_unlimit_point_list`.
  - [ ] **In-game:** with quest 7227505 started, load group 155003001 (scene 5, near x 1153,
    z -664); it calls `UnhideScenePoint` for points 34 and 36 and both show on the map. Waits on
    058 raising `EVENT_QUEST_START` for its `QUEST_START_1001` trigger.
- `src/fns/region.rs`: `GetRegionEntityCount`, `GetRegionConfigId`, `IsInRegion`.
  - [ ] **In-game:** walk into region 350004 of group 133002350 (scene 3, near x 1900, z -316);
    its condition counts the avatars with `GetRegionEntityCount`, its action adds suite 2 and
    the four suite 2 hilichurls appear.
- `src/fns/scene.rs`: `GetSceneUidList`, `GetServerTime`, `GetSceneOwnerUid`, `GetGameHour`,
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
  - [ ] **In-game:** in group 133001090 (scene 3, near x 1267, z -1688), clear the camp until
    gadget 1717 turns to `GearStart`; cutscene 9 plays.
  - [ ] **In-game:** with quest 7303709 finished, load group 133301038 (scene 3, near x -676,
    z 4027) for the first time; its load trigger removes scene tags 1101, 1103 and 1105, adds
    1102, 1104 and 1106. The tags lack `isSkipLoading`, so a short loading screen plays and the
    forest shows its after state with the avatar on the same spot. Waits on
    `GetHostQuestState` (player-quest bindings).
  - [ ] **In-game:** in the Scaramouche weekly boss domain (scene 20154, group 220154001), reach
    phase two, where the script swaps scene tag 1179 for 1180, then leave and enter the domain
    again; the arena is back in its phase one state.
  - [ ] **In-game:** defeat Andrius in Wolvendom (scene 3, group 133002259, near x 1982,
    z -239) while standing in the arena; its script closes weather area 4 and the arena's cloudy
    sky gives way to the surrounding weather without a reload.
  - [ ] **In-game:** from outside the Chasm (area 2004 side), walk into the 15 m ring at its
    entrance (scene 3, group 133103003, near x 600, z 1760); the server sends
    `SceneAreaWeatherNotify` for area 2152 on entering the ring and the lighting shows.
  - [ ] **In-game:** with chain 100005 at level 4 or more (the weather spirit of group 133314001,
    `V3_4/WeatherWizardControl`) and the sandstorm on, bring the spirit to shelter worktop 451001
    of group 133307451 (`tp -1358 16 5296 3`, scene 3) and pick option 5100; the sky jumps 8
    hours ahead (`PlayerGameTimeByLuaNotify`, 480 minutes on) and the sandstorm clears.
- `src/fns/vision.rs`: Eye points (`SetPlayerEyePoint`, `SetPlayerEyePointStream`,
  `SetPlayerEyePointLOD`, `ClearPlayerEyePoint`, official `SetPlayerEyePointImpl`: the own
  group's small region, the big one by config) and group vision types (`Set`, `Add`,
  `DelPlayerGroupVisionType` over a uid list, `GetPlayerGroupVisionType` reading the final set,
  `ForbidPlayerRegionVision` and `RevertPlayerRegionVision` on one uid, -1 for a uid not in the
  scene).
  - [ ] **In-game:** in group 133304042 (scene 3, Sumeru, near x -1489, z 2360), start the
    mechanism whose lua notify runs `SetPlayerEyePoint(context, 42008, 42008)`; the camera holds
    at region 42008 and the entities there load, and once it notifies 42010 the view returns to
    the avatar.
  - [ ] **In-game:** in scene 3 at `tp -810 200 3056 3` (group 133302060), start the parkour at
    its worktop (option 175); its start calls `ForbidPlayerRegionVision`, so groups shown only
    inside a vision type region stay hidden along the track, and on finish or fail
    `RevertPlayerRegionVision` shows them again. Waits on its activity: the group is
    `dynamic_load` and runs gallery 24005 (`StartGallery`).
- `src/frame.rs`: `CallFrame` (with the running trigger), `FrameSource` (a controller call's
  gadget among them), `CallStack`,
  `current_frame` over 046's `CurrentCall`.
- `src/gadget.rs`: `GadgetCall`, `call_gadget` over `run_controller` and `with_frame` (top
  level, through 046's `run_lua_call`, the frame popped on every path) and
  `call_gadget_in_call` (inside a running call, through its host), official `executeGadgetLua`
  on a fresh run of `Gadget/<controller>.lua` with a `FrameSource::Gadget` frame;
  `GadgetLuaNotifyGroup`.
- `src/lib.rs`: `PLUGIN` (`script`), the installer pushed into 046's `VmInstallers`,
  `script_lib`, the public binding API.
- `src/testing.rs`: Test harness: a world from the real plugins, a test member builder, the
  owner's and a guest's avatar, team entities, peers, a bare gadget, controller scripts, ticks and timers, the `Record` probe, `group_script`.
- `src/unimplemented.rs`: The `ScriptLib` `__index` stub for unbound names and their fallbacks.
  - [ ] **In-game:** with server logging at `warn`, play through an area for ten minutes; each
    unimplemented `ScriptLib` function appears at most once in the log.
- `tests/catalogue.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: counts the `ScriptLib`
  calls under its `Scripts/` and fails on a called name missing from `CATALOGUE`.
