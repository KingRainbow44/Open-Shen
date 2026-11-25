# Index of `open-shen-world-group/`

Groups for one world task (plan 046): block save units, group load and unload around load
anchors, suites, triggers and their evaluation on the world's `Vm`, variables, script timers and
time axes, monster tides, group regions, dynamic and replaced groups, challenges (plan 047)
and the save parts.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: Compiles `proto/` into package `open_shen.world_group` with `InternalBuild`.
- `proto/save.proto`: Save parts `GroupStateCompBin`, `SceneGroupsCompBin` and
  `ChallengeRecordsCompBin`; pinned by `proto/schema.lock`.
- `src/ability.rs`: 045's `ServerLuaTriggerEvent` executor (official
  `handleAbilityLuaTriggerEvent`): `EVENT_LUA_NOTIFY` with the action's `sourceName` on the
  source's group (`FromGroup`, `OwnerFromGroup`, and `Gadget` types on a gadget with a
  controller) or the listed groups (`SpecificGroup`); gallery, challenge and play types reach none.
  - [ ] **In-game:** at group 133301278 (scene 3, near x -1067, z 3990) pick the worktop option
    and charge the device; the server log shows the group's `ChargePhase01` `LUA_NOTIFY` trigger.
- `src/api.rs`: `find_group` (block groups, then pattern groups), `find_active_group` (official
  `getActiveGroup`), `find_or_load_group` (overlay groups too, nothing in a home scene; `GROUP_LOAD` runs before it returns
  outside a Lua call; a copy still unloading is finished, its pending will-unload first, and
  loaded afresh unless its own Lua runs), `member`, `spawn_by_config`, `refresh_all_monsters`
  (official `refreshAllMonsterInGroup`: full HP, the first dead suite monster back, the monsters
  outside the suite spawned), `remove_by_config`, `notify_lua`, the dead group calls,
  `is_group_registered`, `can_register_groups` (official `canRegisterGroups` over the registered
  groups), the functions 053 and 032 call.
- `src/challenge/`: Group challenges (plan 047), official `ChallengeComp`; see its index.
- `src/consts.rs`: `EventType` (official 3.4 codes), `RegionShape`, `GroupKillPolicy`,
  `FlowSuitePolicy`, the sandbox constant tables (`FatherChallengeProperty`,
  `ChallengeEventMarkType`, `QuestState`, `ElementType` among them) and `SANDBOX_TABLES`.
  - [ ] **In-game:** on a fresh account, walk up to Paimon after the opening rescue cutscene;
    quest 35100 finishes, 35101 starts and Paimon flies ahead with a quest marker.
- `src/dynamic.rs`: `DynamicGroups`, `register_dynamic_group` (`dynamic_load` groups only; a
  duplicate keeps the first revise level and reloads nothing), `unregister_dynamic_group` and its
  `Unload` mode (the last owner leaving clears the group's save, as does unregistering a
  `dynamic_load` group no one holds, the login reset's case; `WhenOutOfRange` keeps a loaded group
  valid and unsaved until it leaves range, official `setGroupUnregisterCleared`), the daily task
  group calls (`Unload::Now`); the first registration's revise level goes to a load with no save.
  `clear_unregistered_dynamic_saves` (official `afterPlayerLogin`) drops the block save of every
  `dynamic_load` group no registration holds. `drop_registrations` (`PlayerPhase::Leaving`) takes
  the leaving player off every registration and keeps the saves, so a world reused for their next
  login starts with none, as official's per-login map does. Pattern groups (official
  `createPatternGroup`): `create_pattern_group` takes the script from `PatternScripts` (keyed by
  pattern id, filled only by tests until 079's recovery), refuses a second live group of one
  parent quest and pattern and allocates the scene's next id from 1 to 9999;
  `remove_pattern_group` unloads it, freeing the id. They are never saved and never unload by
  range. A home world registers no group of a big world scene and its login cleanup keeps their
  saves: those belong to the owner's big world task (official `getPersonalScene`).
  - [ ] **In-game:** with the avatar standing in the Serenitea Pot, relog; the server log shows no
    `of scene 3 registered` (or scene 4, 5, 6) line under `world{kind=Home`, and after leaving the
    realm the big world's dynamic groups (an open commission's, a slab camp) still load.
  - [ ] **In-game:** finish a monster commission after killing its monsters, then wait for a day
    whose commissions include it again; its monsters are all back, at the revise level of the
    adventure rank band that day.
- `src/error.rs`: `GroupError`, with the pattern group errors `NoPatternScript`,
  `PatternIdsExhausted` and `PatternGroupExists`.
- `src/event.rs`: `GroupEvent`, `GroupTarget`, `raise` and the queued dispatch (outside the
  settle cap, 501 events per group per round in `LoopCounts`), `raise_now`
  (at once outside Lua), and the published events `GroupTriggerFired`, `GroupMonstersCleared`, `GroupsReplaced`, `PlayerEnteredRegion`,
  `PlayerActionMarked` (raised by the core script's `MarkPlayerAction`).
  - [ ] **In-game:** from inside a domain, leave it back to Mondstadt, then
    `tp -644 135 3750 3`; the server log shows no `settle guard tripped` line, and with
    `RUST_LOG=open_shen_script=debug` group 133301142 logs its `TD_DeathFieldStandard GroupLoad`
    lines.
- `src/group.rs`: `Group`, `GroupKey`, `GroupOrigin` (`Pattern` for pattern groups),
  `GroupIndex` and `PatternGroupIndex` (pattern groups and each scene's last id) kept by hooks,
  `FromGroup`, `GroupMembers`,
  `GroupViewers` counted through 040's `ViewHooks`, and `lua_member`, 045's
  `LuaCallHooks::group_member` (a member's group and config id from `FromGroup`).
- `src/home.rs`: Home scene groups (official `SceneHomeBlockGroupComp`): `GroupOverride`,
  `HomeGroups` on the scene (its whole group set), `reload_home_groups` (official
  `reloadGroups`: every loaded group unloads, the set loads), `overridden` (official
  `overrideGroupParam`: listed members posed, the rest moved by the centre). A home scene's
  reload reads its set, never the load mesh.
- `src/lib.rs`: Module list, re-exports and `PLUGIN` (`world-group`; its build adds
  world-ability's plugin first, and its init installs `LuaCallHooks::group_member` and the
  `ServerLuaTriggerEvent` executor into world-ability's `Executors`).
- `src/load.rs`: `GroupLoadConfig`, `GroupLoadHooks` (048's steps after the restore, after a
  suite pick that changes the saved suite and after the suites), `GroupReload`,
  `load_around_anchors`, validity, `load_group` (with official `cleanBin` when the suite pick
  changes the saved suite or finds it gone, which also drops the saved extra suites),
  `unload_group` (will-unload held as `WillUnloadPending` inside a Lua call, run when the unload
  finishes), `block_group_script` (any scene's block group script by id, official
  `LuaConfigMgr`), `group_script` (a group's script without loading it, run again from the
  chunk once the cache evicted it), `clear_group_bin` (official
  `clearGroupBin`, also what an `UnregisterCleared` group's unload does; no save stores such a
  group), the unload pass, dropping a despawning scene's groups from 039's `despawning` hook
  (the pass sweeps any left over), the seeds or block store choice, the chunk of a group loaded while Lua runs (loaded in
  that call, its script read from it, not the evictable cache copy), the flow suite pick, and the `GroupSuiteNotify` and `GroupUnloadNotify` sends; the
  `weathers` gate asks 039's `climate_at` with the group's Normal mesh cell and the scene's
  `scene_weather_areas`; `weather_cell` is 039's `WeatherCells` hook, which `PLUGIN`'s init
  installs, so a player's position weather needs it. Replacement takes only
  replaceable groups (`is_group_replaceable`); `set_group_replaceable` reruns it.
  `last_refresh` is official `getGroupLastRefreshTime` (loaded, else saved, else 0). The suite pick
  at load picks again once the entry's `refresh_id` policy expired (official
  `findInitSuiteIndex`, 017's `RefreshPolicyRow` in the zone `RefreshZone` names; a stored suite
  with a target waits for the expiry too), and `GROUP_LOAD` carries that expiry in `param1`.
  A pattern group loads from `PatternScripts` with no save, stores none and stays out of the
  unload pass. A group a `SceneNpcBorn` entry of its scene names counts as an NPC group for the
  suite and unload notifies even when its Lua has no NPCs (`has_npcs`). With `[game.groups]
  unlisted_npc_born` on (off by default), the scene enter notify also names, at suite 1, every
  `SceneNpcBorn` group of the scene that no block lists and whose born entries list suite 1.
  `OverlayGroups` (049's `WorldSpawns` groups, present only with its switch on) add their own
  load mesh to the reload and load as `GroupOrigin::Overlay` from their built script, never the
  `Vm`; validity and the block save read their entry as a scripted group's.
  - [ ] **In-game:** defeat the Electro Hypostasis of group 133001313 (scene 3, near x 1309,
    z -1942, `refresh_id = 1003`, 5 minutes), walk away until the group unloads, return after
    5 minutes; the boss is back.
  - [ ] **In-game:** at group 133008064 (scene 3, near x 1213, z -885, `refresh_id = 101000`,
    daily at 04:00) walk away until it unloads, return the same day; its `EVENT_GROUP_LOAD`
    trigger 64003 does not fire. Return after the next 04:00; the server log shows it firing.
  - [ ] **In-game:** at scene 3 group 133001090, once its script has called
    `SetGroupReplaceable` and its quest registers group 133001297, the 133001090 entities go and
    the 133001297 ones appear, as official.
  - [ ] **In-game:** walk from Mondstadt city towards Windrise; monsters, chests and puzzle
    gadgets appear as you approach and the server log shows the groups loading, with no group
    loading twice.
  - [x] **In-game:** teleport to a waypoint next to a camp; the camp's monsters are there when the
    loading screen clears.
  - [ ] **In-game:** approach Natlan group 133705086 (scene 3, `tp 7820 191 7979 3`), whose
    gadget 73172047 is a `VISION_LEVEL_HALF_REMOTE` row; with the default `half_remote_level` it
    appears as you approach, and the server log holds exactly one half-remote fallback warning.
  - [ ] **In-game:** fail a domain and retry it at once; in the retry its monsters spawn and its
    gadgets react to the player as on the first try.
  - [ ] **In-game:** alone, walk to group 133223139 (scene 3, near x -6136, z -2708, a
    `GROUP_LOAD_SINGLE` group); its members appear. With a co-op guest in the world, walk away
    and back; the server log shows it never loading while the world is in co-op.
  - [ ] **In-game:** `tp 2510 264 -1569 1` to group 111101113 (scene 1, no weather area there);
    the debug log shows `group 111101113 weathers [0] at climate 0: passes`, and nothing appears
    as its suite 1 is empty. Whether the 7.2 client can enter scene 1, a `NotUse` test scene, is
    unverified.
  - [ ] **In-game:** walk to (-4364, 224, -3816) in scene 3; the debug log shows
    `group 133217118 weathers [0] at climate 1: held back`, as weather area 3118 is sunny there.
  - [ ] **In-game:** on a pack carrying `BinOutput/Scene/SceneNpcBorn`, with `unlisted_npc_born =
    true` under `[game.groups]`, type `tp -484 211 364 3 @<uid>` on stdin; the `GroupSuiteNotify`
    after the scene enter holds `301001007: 1` and Madame Ping (NPC 2093) stands there with her
    name tag.
  - [ ] **In-game:** on a pack carrying `BinOutput/Scene/SceneNpcBorn`, type
    `tp 2005 281 1606 3 @<uid>`; group 133101350 loads, its `GroupSuiteNotify` holds
    `133101350: 1` and NPC 2326 stands by its gadgets; walking away until it unloads sends a
    `GroupUnloadNotify` naming it.
- `src/oneoff_gather.rs`: `OneoffGatherPoints` (official `calOneoffGatherPointTypeGrid`: each
  scene's one-off gadgets with a gather `point_type`, by type, filed in the Remote mesh) with
  `near` (official `foreachOneoffGatherPointTypeNearPos`), and `dead_oneoff_gadgets` (a group's
  dead one-off gadgets, from its loaded `GroupRecords` or its saved state in the block store).
- `src/origin.rs`: `OriginOwner`, `origin_owner` (a member of a `force_clean_sub_entity` group is
  its own origin), `inherit_origin_owner` (a groupless spawn takes its owner's, first clearing
  an origin already holding more than 100, official `addSubEntityIdToOriginOwnerMap`) and
  `del_sub_entities` (official `delSubEntityIdByOriginOwnerConfigId`: despawns that member's
  live sub-entities, nothing in a group without the flag).
- `src/packet.rs`: The `ExecuteGroupTriggerReq` handler (`CLIENT_EXECUTE`, at most once per 5 s
  per member, answered with `ExecuteGroupTriggerRsp`'s retcode) and the
  `ClientScriptEventNotify` handler (`CLIENT_EXECUTE`, `AVATAR_NEAR_PLATFORM`, and
  `PLATFORM_ARRIVAL` for a monster route point `MemberBuilders::arrival_point` accepts).
  - [ ] **In-game:** walk up to a seelie waiting at the start of its route; the server log shows
    the group's `AVATAR_NEAR_PLATFORM` trigger, and a seelie whose script starts on it moves off.
- `src/persist.rs`: `GROUP_STATE` and `SCENE_GROUPS` entries, `DeadGroups`, `BlockStore`,
  `collect_dirty_blocks`, `GroupSeeds`, `snapshot_groups`, `load_instance_groups`,
  `reset_instance_groups` (unsaved unloads, fresh reloads, the scene's dead groups recovered), the
  flow group save, and the saved live monsters (pool tide monsters left out, as official
  `toBin`) respawned outside the main suite at load, extra suites' monsters included.
  - [ ] **In-game:** a group script creates a monster outside its suites with `CreateMonster`
    (a camp's reinforcement wave); walk away until the group unloads and come back; the created
    monster is there again unless it was killed.
  - [ ] **In-game:** open a common chest, walk out of range until its group unloads, return; the
    chest stays opened. Log out and in; it is still opened.
- `src/pool_tide.rs`: Pool monster tides (official `PoolMonsterTideComp`): `MonsterPools` and
  `load_monster_pools` (scene 3's pool file), `PoolMonsterTides`, `FromMonsterPool` (no save
  keeps such a monster), `pool_candidates` (pool monsters bound to free group points by tag),
  `PoolFill` (official `FILL_ON_DEATH` and `FILL_ON_TIMER`), `PoolFillTimer` (the 1 s check
  while a timer tide is held), `pool_fill_plan`, `start_pool_tide`, `finish_pool_tide`,
  `clear_pool_tide`, `pause_pool_tide`, `resume_pool_tide` (a timer tide's pause does not count
  towards its next fill), pool tide deaths.
  - [ ] **In-game:** with gallery 12002 open, pick the start option at group 133007088 (scene 3,
    near x 2856, z -27); each wave's pool monsters appear on the group's tagged points, and
    killing them brings more until the wave's total has spawned.
  - [ ] **In-game:** in the mushroom battle activity (scene 47101, group 247101001), reach a wave
    on pool 36002; three monsters appear, a kill brings none early, and up to three more appear
    every 60 s until five have spawned. Whether the 7.2 client can open the activity is
    unverified.
- `src/proto.rs`: Generated `open_shen.world_group` messages.
- `src/records.rs`: `GroupRecords` (with the replaceable flag and version), `replaceable`
  (official `isGroupReplaceable`'s save and entry rule; an applied entry stores its version + 1,
  as `loadGroupFromContext`), `DeathKind`, `on_member_died`, `record_deleted` (official
  `addDeletedEntityRecord`: only a current-suite monster or gadget stays dead),
  `record_oneoff_death`, `group_cleared`; a gadget 017's `ViewpointOneoffs` lists counts as
  `isOneoff` (048's every-viewpoint-one-off deviation).
  - [ ] **In-game:** at a camp whose script adds a monster suite as an extra suite again once its
    monsters die (a wave camp), kill a wave and let the script add it again; its monsters appear
    again.
- `src/region.rs`: `ScriptRegion` containment per shape, `RegionMembers`, `PlayerControlled`,
  `update_regions` for current avatars and player-controlled entities, reload regions, region
  vision type lists (re-granted to an avatar still inside after a same-scene goto, filtered by
  the scene's mutex table), `dummy_region`, `hold_eye_point` and `EyeBigRegion` (the big region
  copy the eye point check reads, so it outlives the group's unload).
  - [ ] **In-game:** during an eye point puzzle (group 133304042, scene 3), walk the avatar out of
    the big region; the view snaps back to the avatar at once.
  - [ ] **In-game:** step into the start region of a seelie; it starts moving along its route.
  - [ ] **In-game:** in scene 3 near x 2384, z -1749, lure a monster into region 279 of group
    133003345 (source `"2"` triggers); its action does not run: the server log shows no
    `SetMonsterBattleByGroup` call from group 133003345.
  - [ ] **In-game:** stand in a region whose group logs its ENTER trigger and switch avatars; the
    server log shows the ENTER trigger once, from the first avatar, and none for the switch.
  - [ ] **In-game:** stand in a region whose group logs its ENTER trigger, then change to a team
    without the current avatar; the server log shows no LEAVE or second ENTER for the change.
- `src/scripts.rs`: `SceneScripts`, `SceneGroups` (with its `OneoffGatherPoints`),
  `GroupLoadMesh` (the official static group load mesh, `normal_cell` for weather lookups, the
  scene's vision type mutex table, `death_zone_listeners`: the groups with an
  `EVENT_DEATH_ZONE_STATUS_CHANGE` trigger),
  `MemberLevels`, `load_scene_scripts` on the startup `Vm` and its forks.
- `src/spawn.rs`: `SpawnSpec`, `SpawnSource` (pool tide monsters and a script monster's level route included), `MemberBuilders` (048's seam, with gadget state
  get and set), `spawn_member`, `spawn_member_with_values` (server global values seeded before
  the appear), `remove_member`; regions are built here. Every spawn drops the member's dead
  record, as official `createMonster` and `createGadget`, and a monster, gadget or NPC is placed
  in its script `room` (`SpawnRoom` on the placeholder).
  - [ ] **In-game:** in scene 1004, walk from the lobby into room 100401; NPC 20218 and the
    gather points of that room are there, and walking back to the lobby hides them again.
  - [ ] **In-game:** at a group whose script recreates a killed suite monster with
    `CreateMonster`, kill it, let the script bring it back, then walk away until the group
    unloads and return; the monster is there again.
- `src/suite.rs`: `SuiteState`, `refresh_suite_index`, `refresh`, `set_suite`, suite creation,
  extra suites (`restore_extra` at load: triggers, regions and NPCs only, the monsters and gadgets
  coming from the save as official `initEntity`), `go_to_suite`, `go_back_suite`, and flow suites
  (`go_to_flow_suite`, `set_flow_suite`, the add, remove and kill extra flow suite calls).
  - [ ] **In-game:** at a group whose script adds a monster suite as an extra suite, kill one of
    its monsters, walk away until the group unloads and return; the killed monster stays dead and
    the others are back.
  extra suites, `go_to_suite`, `go_back_suite`, and flow suites (`go_to_flow_suite`,
  `set_flow_suite`, `refresh_world_quest_flow_suite`, the add, remove and kill extra flow suite
  calls).
  - [ ] **In-game:** walk to flow group 133210005 (scene 3, near x -3744, z -325) and solve its
    puzzle step by step; at each step the next suite's gadgets show in their new states without
    the group reloading, and after walking away until it unloads and returning, it is back in
    the step reached.
  - [ ] **In-game:** with flow group 144004005 in suite 2, 3 or 4, walk away until it unloads and
    return; platform 5002 (scene 4, near x -742, z -10) starts from route point 6, 4 or 5 of its
    disk route, not point 0. Waits on its quest: the group is `dynamic_load` (058 calling 046's
    `register_dynamic_group`).
  - [ ] **In-game:** kill the hilichurls guarding a locked chest; the chest unlocks (state change
    visible) and can be opened.
  - [ ] **In-game:** play quest 382 to step 38202 and open its chest at the Dadaupa camp spot
    (group 133001249, scene 3, near x 1212, z -1696); once the step finishes only the one opened
    chest stands there, no second chest appears beside it.
  - [ ] **In-game:** after that, walk away until group 133001249 unloads and return; the opened
    quest chest 2883 is gone and the world chest 2884 stands alone at the spot.
- `src/testing.rs`: Test harness: a world from the real plugins, a test member builder, Lua probes.
- `src/tide.rs`: `MonsterTides`, `tide_spawn_plan` (skips ids any live monster member holds),
  `start_tide` (an index is refused until it finished with no member alive; a total of 0 never
  ends), `finish_tide` (official `finishMonsterTide`), `kill_tide` (official `delMonsterTide`,
  members leave without a death), tide deaths.
- `src/timer.rs`: `ScriptTimers`, group timers and millisecond time axes on the scene clock.
  - [ ] **In-game:** start a timed puzzle (torch puzzle); the timer gadget expires and the torches
    reset when the time runs out.
- `src/trigger.rs`: `TriggerTable`, `matches_source`, two-phase `evaluate`,
  `add_default_trigger`.
  - [ ] **In-game:** with a co-op guest, let the guest walk into a `forbid_guest` region; nothing
    fires. The host walking in fires it.
- `src/variable.rs`: `Variables`, `variable`, `set_variable`, `change_variable`,
  `create_variable`, `is_logic_state`, the unsaved `TempValues`.
- `src/vm.rs`: `ScriptInputs`, `ScriptVm`, `CurrentCall` (with its trigger), `VmInstallers`,
  `ensure_vm`, the condition and action calls and `run_lua_call` (a non-trigger call, marked
  running the same way).
