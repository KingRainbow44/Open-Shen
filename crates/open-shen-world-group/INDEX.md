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
- `src/api.rs`: `find_group` (block groups, then pattern groups), `find_active_group` (official
  `getActiveGroup`), `loads_again` (whether a group that isn't loaded loads once a player is near),
  `find_or_load_group` (overlay groups too, nothing in a home scene; `GROUP_LOAD` runs before it returns
  outside a Lua call; a copy still unloading is finished, its pending will-unload first, and
  loaded afresh unless its own Lua runs), `member`, `spawn_by_config`, `spawn_by_config_with` (a
  component in the member's first appear, official's create param; refuses a held member), `refresh_all_monsters`
  (official `refreshAllMonsterInGroup`: full HP, the first dead suite monster back, the monsters
  outside the suite spawned), `remove_by_config`, `notify_lua`, the dead group calls,
  `is_group_registered`, `can_register_groups` (official `canRegisterGroups` over the registered
  groups), the functions 053 and 032 call.
- `src/challenge/`: Group challenges (plan 047), official `ChallengeComp`; see its index.
- `src/consts.rs`: `EventType` (official 3.4 codes), `RegionShape`, `GroupKillPolicy`,
  `FlowSuitePolicy`, the sandbox constant tables (`FatherChallengeProperty`,
  `ChallengeEventMarkType`, `QuestState`, `ElementType`, `CurveKind` among them) and `SANDBOX_TABLES`.
- `src/error.rs`: `GroupError`, with the pattern group errors `NoPatternScript`,
  `PatternIdsExhausted` and `PatternGroupExists`.
- `src/event/ability.rs`: 045's `ServerLuaTriggerEvent` executor (official
  `handleAbilityLuaTriggerEvent`): `EVENT_LUA_NOTIFY` with the action's `sourceName` on the
  source's group (`FromGroup`, `OwnerFromGroup`, and `Gadget` types on a gadget with a
  controller), the listed groups (`SpecificGroup`) or the group world-ability tied the ability to
  (`AbilityGroupSourceGroup`), the loaded groups with a trigger of that source
  (`LevelBankZoneContainsGroup`, through `level_bank_groups`), or `cur_play_groups`' sets (`CurGalleryControlGroup`,
  `CurChallengeGroup`, `CurScenePlay`; `CurPlayGroups`, the gallery and battle hooks
  script-world-play installs, and the challenges the world owner watches), which the core's
  `AbilityLuaCall` executor shares.
- `src/event/mod.rs`: `GroupEvent`, `GroupTarget`, `raise` and the queued dispatch (outside the
  settle cap, 501 events per group per round in `LoopCounts`; `GroupEventHooks` run with the
  group's id after each event a group handles), `raise_now`
  (at once outside Lua), and the published events `GroupTriggerFired`, `GroupMonstersCleared`, `GroupsReplaced`, `PlayerEnteredRegion`,
  `PlayerActionMarked` (raised by the core script's `MarkPlayerAction`).
- `src/event/packet.rs`: The `ExecuteGroupTriggerReq` handler (`CLIENT_EXECUTE`, at most once per 5
  s per member, answered with `ExecuteGroupTriggerRsp`'s retcode) and the
  `ClientScriptEventNotify` handler (`CLIENT_EXECUTE`, `AVATAR_NEAR_PLATFORM`, and
  `PLATFORM_ARRIVAL` for a monster route point `MemberBuilders::arrival_point` accepts). `on_client_group_event` raises a dialogue
  step's or client page's event on the group it names, `on_death_zone_observe` a lens's
  `DEATH_ZONE_OBSERVE` on its own.
- `src/event/trigger.rs`: `TriggerTable`, `matches_source`, two-phase `evaluate`,
  `add_default_trigger`.
- `src/group/dynamic.rs`: `DynamicGroups`, `register_dynamic_group` (`dynamic_load` groups only; a
  duplicate keeps the first revise level and reloads nothing), `unregister_dynamic_group` and its
  `Unload` mode (the last owner leaving clears the group's save, as does unregistering a
  `dynamic_load` group no one holds, the login reset's case; `WhenOutOfRange` keeps a loaded group
  valid and unsaved until it leaves range, official `setGroupUnregisterCleared`), the daily task
  group calls (`Unload::Now`); the first registration's revise level goes to a load with no save.
  `clear_unregistered_dynamic_saves` (official `afterPlayerLogin`) drops the block save of every
  `dynamic_load` group no registration holds. `drop_registrations` (`PlayerPhase::Leaving`) takes
  the leaving player off every registration and keeps the saves, so a world reused for their next
  login starts with none, as official's per-login map does. Pattern groups (official
  `createPatternGroup`): `load_pattern_scripts` fills `PatternScripts` (keyed by pattern id) from
  the pack's `RandTask/pattern_<id>.lua`; `create_pattern_group` places the script at a
  `PatternPlace` (members moved by its `pos`, its revise level), runs the pattern's chunk under
  the group's id, refuses a second live group of one parent quest and pattern and allocates the
  scene's next id from 1 to 9999;
  `find_pattern_group` (official `findPatternGroupByParentQuest`) finds a parent's live group of a
  pattern; `remove_pattern_group` unloads it, freeing the id. They are never saved and never unload by
  range. A home world registers no group of a big world scene and its login cleanup keeps their
  saves: those belong to the owner's big world task (official `getPersonalScene`).
- `src/group/home.rs`: Home scene groups (official `SceneHomeBlockGroupComp`): `GroupOverride`,
  `HomeGroups` on the scene (the groups its arrangement names), `is_piece_group` (numbers 1 to 10
  of a scene; the higher ones are the layout's own and load with the scene), `reload_home_groups`
  (official `reloadGroups`: all but the layout's own unload, the set loads), `overridden` (official
  `overrideGroupParam`: listed members posed, the rest moved by the centre, then each
  `pos_follow` member put on its leader's override position). A home scene's
  reload reads its set and the layout's groups, never the load mesh.
- `src/group/mod.rs`: `Group`, `GroupKey`, `GroupOrigin` (`Pattern` for pattern groups),
  `GroupIndex` and `PatternGroupIndex` (pattern groups and each scene's last id) kept by hooks,
  `FromGroup`, `GroupMembers`,
  `GroupViewers` counted through 040's `ViewHooks` (a player whose last member died leaves them at
  `LastSightGone`, behind the die event, with the group's unload, or in `finish_dropped_exits` after
  a signal queue clear), `lua_member`, 045's
  `LuaCallHooks::group_member` (a member's group and config id from `FromGroup`), and
  `on_member_leaving`, 039's `InfoHooks::leaving` (a still-listed member leaving its scene is
  unlisted and recorded dead, as official `Group::delEntity`).
- `src/group/origin.rs`: `OriginOwner`, `origin_owner` (a member of a `force_clean_sub_entity` group
  is its own origin), `inherit_origin_owner` (a groupless spawn takes its owner's, first clearing
  an origin already holding more than 100, official `addSubEntityIdToOriginOwnerMap`) and
  `del_sub_entities` (official `delSubEntityIdByOriginOwnerConfigId`: despawns that member's
  live sub-entities, nothing in a group without the flag).
- `src/group/variable.rs`: `Variables` (with `to_map`), `variable`, `set_variable` (raising
  `GroupVariableSet` on every set), `change_variable`, `create_variable`, `is_logic_state`, the
  unsaved `TempValues`.
- `src/lib.rs`: Module list, re-exports and `PLUGIN` (`world-group`; its build adds
  world-ability's plugin first, and its init installs `LuaCallHooks::group_member` and the
  `ServerLuaTriggerEvent` executor into world-ability's `Executors`).
- `src/load.rs`: `GroupLoadConfig`, `GroupLoadHooks` (048's steps after the restore, after a
  suite pick that changes the saved suite and after the suites; `unload_holds`, other crates'
  legs of official `canUnload`, whose script timer leg is here), `GroupReload`, `AwaitsArrival` (on a
  scene that starts over: no reload until its `joined` hook sees the next arrival),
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
  `last_refresh` is official `getGroupLastRefreshTime` (loaded, else saved, else 0);
  `is_monster_dead` is official `isGroupMonsterAlive`'s kill check (loaded records, else saved). The suite pick
  at load picks again once the entry's `refresh_id` policy expired (official
  `findInitSuiteIndex`, 017's `RefreshPolicyRow` in the zone `RefreshZone` names; a stored suite
  with a target waits for the expiry too), and `GROUP_LOAD` carries that expiry in `param1`.
  A pattern group loads from `PatternScripts` with no save, stores none and stays out of the
  unload pass. A group a `SceneNpcBorn` entry of its scene names counts as an NPC group for the
  suite and unload notifies even when its Lua has no NPCs (`has_npcs`). With `[game.groups]
  unlisted_npc_born` on (off by default), the scene enter notify also names, at suite 1, every
  `SceneNpcBorn` group of the scene that no block lists and whose born entries list suite 1.
  `ActivityGroupGate` keeps out a group a met cond forbids, and one numbered after a pack
  activity (3, the id in five digits, three more) the scene owner has not open.
  `OverlayGroups` (049's `WorldSpawns` groups, present only with its switch on) add their own
  load mesh to the reload and load as `GroupOrigin::Overlay` from their built script, never the
  `Vm`; validity and the block save read their entry as a scripted group's.
- `src/persist.rs`: `GROUP_STATE` and `SCENE_GROUPS` entries, `DeadGroups`, `BlockStore`,
  `collect_dirty_blocks`, `GroupSeeds`, `snapshot_groups`, `load_instance_groups`,
  `reset_instance_groups` (unsaved unloads, fresh reloads, the scene's dead groups recovered), the
  flow group save, and the saved live monsters (pool tide monsters left out, as official
  `toBin`) respawned outside the main suite at load, extra suites' monsters included.
- `src/proto.rs`: Generated `open_shen.world_group` messages.
- `src/records.rs`: `GroupRecords` (with the replaceable flag and version and the gather save
  type times), `replaceable`
  (official `isGroupReplaceable`'s save and entry rule; an applied entry stores its version + 1,
  as `loadGroupFromContext`), `DeathKind`, `on_member_died`, `record_deleted` (official
  `addDeletedEntityRecord`: only a current-suite monster or gadget stays dead),
  `record_oneoff_death`, `recover_oneoff_loot` (at load, opened chests and picked points of a save
  from before their script said `isOneoff`), `group_cleared`; a gadget 017's `ViewpointOneoffs`
  lists counts as `isOneoff` (048's every-viewpoint-one-off deviation).
- `src/region.rs`: `ScriptRegion` containment per shape, `RegionMembers`, `PlayerControlled`,
  `update_regions` for current avatars and player-controlled entities (a hidden one stands in
  no region), `leave_on_disappear` (a hidden or departing avatar leaves at once), reload
  regions, region vision type lists (filtered by the scene's mutex table), `dummy_region`,
  `hold_eye_point` and `EyeBigRegion` (the big region copy the eye point check reads, so it
  outlives the group's unload).
- `src/region_ability.rs`: `RegionAbilityGroups`, a region's two ability group lists, lent to the
  player whose avatar stands inside and taken back on the way out or as the region despawns.
- `src/scripts/gather_points.rs`: `GatherPoints`, every gather point of a scene's non-dynamic groups
  by `point_type`.
- `src/scripts/mod.rs`: `SceneScripts`, `SceneGroups` (with its `GatherPoints` and
  `OneoffGatherPoints`),
  `GroupLoadMesh` (the official static group load mesh, each group's Normal cells kept as
  rectangles filed by 16-cell tile, `normal_cell` for weather lookups, the
  scene's vision type mutex table, `death_zone_listeners`: the groups with an
  `EVENT_DEATH_ZONE_STATUS_CHANGE` trigger),
  `MemberLevels`, `load_scene_scripts` on the startup `Vm` and its forks.
- `src/scripts/oneoff_gather.rs`: `OneoffGatherPoints` (official `calOneoffGatherPointTypeGrid`:
  each scene's one-off gadgets with a gather `point_type`, by type, filed in the Remote mesh) with
  `near` (official `foreachOneoffGatherPointTypeNearPos`), and `dead_oneoff_gadgets` (a group's
  dead one-off gadgets, from its loaded `GroupRecords` or its saved state in the block store)
  and `dead_gadgets` (the same with the gadgets dead but not one-off).
- `src/scripts/sought.rs`: `SoughtMember`, each gadget or monster of a scene a page or gadget asks for by
  id (`MemberLevels::sought`), and its `Standing`: up, hidden or gone, from the loaded group, its save
  (as its next load leaves it, once its refresh is due) or
  its first suite.
- `src/scripts/timer.rs`: `ScriptTimers`, group timers and millisecond time axes on the scene clock.
- `src/scripts/vm.rs`: `ScriptInputs`, `ScriptVm`, `CurrentCall` (with its trigger), `VmInstallers`,
  `ensure_vm`, the condition and action calls and `run_lua_call` (a non-trigger call, marked
  running the same way).
- `src/spawn.rs`: `SpawnSpec`, `SpawnSource` (pool tide monsters and a script monster's level route included), `MemberBuilders` (048's seam, with gadget state
  get and set), `spawn_member`, `spawn_member_with_values` (server global values seeded before
  the appear, on top of the ones the member's script line names), `remove_member`, `release_member` (out of the group, alive); regions are built here. Every spawn drops the member's dead
  record, as official `createMonster` and `createGadget`, and a monster, gadget or NPC is placed
  in its script `room` (`SpawnRoom` on the placeholder).
- `src/suite.rs`: `SuiteState`, `refresh_suite_index`, `refresh`, `set_suite`, suite creation,
  extra suites (`restore_extra` at load: triggers, regions and NPCs only, the monsters and gadgets
  coming from the save as official `initEntity`), `go_to_suite`, `go_back_suite`, and flow suites
  (`go_to_flow_suite`, `set_flow_suite`, the add, remove and kill extra flow suite calls).
  extra suites, `go_to_suite`, `go_back_suite`, and flow suites (`go_to_flow_suite`,
  `set_flow_suite`, `refresh_world_quest_flow_suite`, the add, remove and kill extra flow suite
  calls).
- `src/testing.rs`: Test harness: a world from the real plugins, a test member builder, Lua probes.
- `src/tide/mod.rs`: `MonsterTides`, `tide_spawn_plan` (skips ids any live monster member holds),
  `start_tide` (an index is refused until it finished with no member alive; a total of 0 never
  ends), `finish_tide` (official `finishMonsterTide`), `kill_tide` (official `delMonsterTide`,
  members leave without a death), tide deaths.
- `src/tide/pool.rs`: Pool monster tides (official `PoolMonsterTideComp`): `MonsterPools` and
  `load_monster_pools` (scene 3's pool file), `PoolMonsterTides`, `FromMonsterPool` (no save
  keeps such a monster), `pool_candidates` (pool monsters bound to free group points by tag),
  `PoolFill` (official `FILL_ON_DEATH` and `FILL_ON_TIMER`), `PoolFillTimer` (the 1 s check
  while a timer tide is held), `pool_fill_plan`, `start_pool_tide`, `finish_pool_tide`,
  `clear_pool_tide`, `pause_pool_tide`, `resume_pool_tide` (a timer tide's pause does not count
  towards its next fill), pool tide deaths.
- `src/world_boss.rs`: `WorldBossConfig` (`[game.world.boss]`), `WorldBossRules` (which groups hold a
  40 resin boss chest, and a co-op chest's countdown) and `reload_interval`, which such a group is
  refreshed on in place of its refresh policy.
