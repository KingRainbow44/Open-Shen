# Index of `src/`

Sources of `open-shen-player-quest`. Quest state changes only inside an op drain.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `analysis/chain.rs`: 080's static chain check: `ChainCheck` walks one main in its own world
  through the real accept, content, talk and exec code, each cond and content a `Class` (`Server`,
  `External`, `Client`, `Group` for a global var only group Lua writes), a plot or Lua key raised
  once per content that needs it and a talk once per step (`Touch`, `Touchpoint`), time var
  waits; `with_scripts` adds `GroupScripts`, so a gadget talk needs a scripted gadget and a Lua
  key a send site, none sent after its group is unregistered; `ChainReport` with its
  `Outcome`, `Stall` and server-data touchpoints, `era` (`Official` rows or not), `broken_execs`
  (`ExecFinding`, `Missing`) and `render_json`.
- `analysis/group_scripts.rs`: `GroupScripts` from the pack's group scripts and the `Common` they
  require: each group's gadget configs and each `AddQuestProgress` key's send sites and groups
  (`Sends`, by trigger count; keys built at runtime matched by their literal text).
- `analysis/mod.rs`: Static check module list: the chain check, its group script scan and the
  accept shape check.
- `analysis/shape/accept_text.rs`: Accept rows for steps with no accept row from text facts (the
  client's successor links, the wiki's requirement): a main's first step waits on each named main's
  single `finishParent` step and the named adventure rank, a shown step right after a shown step on
  that step; `calibrate` scores each rule by main kind and source against official 3.4's rows, and
  `infer` writes rows only where a cell matches 85% of at least 20 cases.
- `analysis/shape/begin.rs`: Talk begin conds read over quest vars, quest global vars and gender for
  D12 (`VarBranchAnd`): `BeginConds::never_together`, `feeding_pairs`.
- `analysis/shape/mod.rs`: 080's accept shape check over `QuestTables`: `finished_before` (followed
  within a main), `shape` with `ShapeFinding`, `ShapeKind` and its `Strength`, `render_text` and
  `render_json` for `quest-report --shape`.
- `api.rs`: `accept`, `force_accept` with `Gate`, `force_finish`, `force_finish_parent` (official
  GM `QUEST FINISH FATHER`), `force_fail`, `cancel_parent`,
  `clear_parent` (official GM `QUEST CLEAR FATHER`), `rollback_parent`, `restart_parent` (the GM
  `ROLLBACK_PARENT_QUEST` of a running main), `check_state`, `state`,
  `parent_state`, `is_quest_finished`, `is_quest_passed` (a step a finished main skipped counts
  too), `finished_res_collections` (official
  `getAllFinishQuestResCollection`), and the player-core evaluators for `QuestFinished` and
  `MainQuestFinished`. A `force_finish` that ends its main runs the `SET_IS_FLYABLE` finish exec of
  each step it skipped (35604 of main 356); a `force_finish_parent` that ends its main opens the
  lasting open states of each step before the first end that it left unfinished.
- `chapter/mod.rs`: `set_state` (official `setChapterStateByParentQuestId`, a backward move warns),
  `chapter_of`, `begun_by_main`, `begun_by_quest`, `can_start_parent` (the chapter's level gate),
  `is_pre_open`, `need_level` and `record_pre_open` (official `isChapterPreOpen`, the in-activity
  level and `tryRecordChapterPreOpenByQuestId`), `notify_unsent` (begun chapters only) and
  `ChapterStateNotify`, sent once per state.
- `chapter/tribal.rs`: Tribal Chronicles, post-3.4 and assumed (058): `TribalChapterDataNotify` in
  the quest burst and `TribalChapterUpdateNotify` on a chapter change, one entry per
  `TribalQuestChapterExcelConfigData` row; a begun chapter is `UNLOCK`, an ended one `FINISH`, any
  other is left out.
- `commands.rs`: The plugin's admin commands, `commands` and `register`: `talk finish`,
  `dailytask set|claim|resetvar` and `abysswar start`.
- `cond/activity.rs`: Through `WorldReads`, each needing feature-activity: `ACTIVITY_COND` (a
  cond, then 1 for met or 2 for expired), `ACTIVITY_END` (a schedule id past its end) and
  `ACTIVITY_SCHEDULE_OPEN_AND_COND` (a schedule open on its activity, then a met cond).
- `cond/exploration.rs`: Through `WorldReads`, each needing feature-exploration:
  `CITY_LEVEL_EQUAL_GREATER` (a city with no record fails), `CITY_REPUTATION_REQUEST` (the
  accepting quest is on an accepted city request), `ARANARA_COLLECTION_STATE_EQ` (type, id and
  state; an invalid pair fails) and the recovered `INTELLIGENCE_SHOP_ITEM_HAS_BOUGHT` (a piece of
  intel) and `CURATORIUM_INTELLIGENCE_FINISH_SCAN` (a scanned NPC, by a certain avatar unless 0).
- `cond/gcg.rs`: `GCG_EXP_OVERFLOW` through `WorldReads` (official `isExpOverflow` of the
  level in `params[0]`), needing feature-gcg.
- `cond/items.rs`: `PACK_HAVE_ITEM`, `ITEM_NUM_LESS_THAN`, `HISTORY_GOT_ANY_ITEM`, and the
  recovered `ITEM_NUM_EQUAL`, `ITEM_NUM_GREATER` and `ITEM_NUM_LESS` (the held count `==`, `>` or
  `<` `params[1]`) and `PACK_HAVE_ITEM_WITH_ID` (the quick-use widget is `params[0]`, or is not
  unless `params[1]` is 1).
- `cond/meet.rs`: Official `updateServerCondMeetStatus`: `CondMeet`, the quests only a talk holds
  back, checked by the last queued `QuestOp::CondMeet` after the cond, quest var and post quest
  accepts and at login (the gate skipped for a live parent), `ServerCondMeetQuestListUpdateNotify`
  deltas and the whole set in the quest burst.
- `cond/mod.rs`: `CondHandler`, `CondCx` (with the accepting quest), the official 3.4 `CONDS` table, `cond_handler`, `eval_conds`
  and `holds` (an unknown or unsupported cond holds, as official `checkCond`'s `default:`, or is
  false under `QuestConfig`'s `strict_unsupported_cond`; its type logged once per process), the
  `LUA_NOTIFY` cond and its runtime
  `LuaNotifyParam` (the raised key as a number, 0 while none is raised).
- `cond/player.rs`: `PLAYER_LEVEL_EQUAL_GREATER`, `OPEN_STATE_EQUAL`, `PLAYER_CHOOSE_MALE` (the
  born avatar), `AVATAR_ELEMENT_EQUAL` and `_NOT_EQUAL` (the current depot's energy skill
  element), `AVATAR_CAN_CHANGE_ELEMENT` (the current avatar's candidate depots), `CUR_CLIMATE` (the climate area props: type, then the area id unless 0),
  `SCENE_LEVEL_TAG_EQ` through `WorldReads`, `PLAYER_ENTER_REGION` (group and region through
  `WorldReads::in_group_region`), the recovered `PRESENT_AT_SPECIFIC_SCENE` (the player's
  scene is `params[0]`, or is not when `params[1]` is 1), the recovered `IN_VEHICLE` and
  `IN_VEHICLE_BY_FEATURETAG` (the ridden vehicle's gadget or tag, 0 riding none),
  `GROUP_GADGET_STATE_EQUALS` (through `WorldReads::gadget_state`) and the five recovered
  `PLAYER_*_AVATAR` kinds (an avatar id or a feature tag of the avatar row's tag group; trial and
  mirror avatars count when `params[2]` is positive, fallen team members when `params[3]` is) and
  the recovered `AVATAR_FETTER_EQUAL_GREATER` (a held avatar's friendship level).
- `cond/state.rs`: `STATE_EQUAL`, `STATE_NOT_EQUAL` (a quest never accepted reads `None`; the
  recovered `QUEST_STATE_NOT_EQUAL` runs it too), the recovered `STATE_INTERVAL` (`params[0]`
  started or finished, `params[1]` not finished or failed) and the assumed
  `ABYSS_WAR_LEVEL_STATE_EQUAL` (a level's state in `ExecState`).
- `cond/vars.rs`: `QUEST_VAR_*` on the accepting quest's parent, `QUEST_GLOBAL_VAR_*`, the
  recovered `_NOT_EQUAL` of each included.
- `config.rs`: `QuestConfig` (`[game.quest]`, inserted by the game): `strict_unsupported_cond`,
  off by default.
- `content/activity.rs`: Through `WorldReads`, each needing feature-activity:
  `ACTIVITY_TRIGGER_UPDATE` (exactly the activity and key; refreshed to the record's count while
  it is opening), `ACTIVITY_TRIGGER_FAILED` (no producer: the delivery kind is not built),
  the three `IRODORI_*` contents (set to 1 on their own event's theme id) and the recovered
  `ACTIVITY_END` (the schedule `params[0]` has ended, at the refresh or on an activity settle)
  and the assumed `EXHIBITION_ACCUMULATE_GT_EQ` (progress set to the exhibition's accumulable
  value, on its write or at the refresh; one that counts an item's gains instead adds each gain
  while the step runs; the gate refuses its main while the id has no row); `gained_counts`, what
  such contents of a step counted so far.
- `content/client.rs`: `FINISH_PLOT`, `NOT_FINISH_PLOT`.
- `content/craft.rs`: `UNLOCKED_RECIPE` and `NOT_UNLOCKED_RECIPE` (the recipes in `param_str`,
  feature-craft's learned recipes through `WorldReads`; 1 once every listed one is learned, or
  while none is) and the assumed `FINISH_ANY_FOOD_COOK` (a dish at the pot's group and config,
  any or one `param_str` lists; feature-craft's pot cooks raise it through the seam).
- `content/gcg.rs`: `GCG_LEVEL_WIN` (exactly the level and 1 for a win or 2 for a loss, from
  feature-gcg's settles) and the assumed `GCG_GUIDE_PROGRESS` (set to a won level's place in its
  `GCGGameGroupExcelConfigData` group), needing feature-gcg.
- `content/items.rs`: `OBTAIN_ITEM` (the held count), `ITEM_LESS_THAN`, `OBTAIN_VARIOUS_ITEM`
  (its `param_str` list), `OBTAIN_MATERIAL_WITH_SUBTYPE` (a 3.4 material type number),
  `USE_ITEM`, `USE_WIDGET` (the widget's material), `CAPTURE_SUCC`, `CAPTURE_USE_MATERIAL_LIST`
  and `CAPTURE_USE_CAPTURETAG_LIST` (any listed param, none for any), `FISHING_SUCC` (param 0
  refuses furniture or other fish, no params never counts), and the recovered `ITEM_NUM_EQUAL`,
  `ITEM_NUM_GREATER` and `ITEM_NUM_LESS` (the held count `==`, `>` or `<` `params[1]`,
  rewritten on every change of the item), and the assumed `AVATAR_CAPTURE_ANIMAL` (the
  `"avatar;monster"` pair of a catch, feature-widget's settle of Linnea's own net) and
  `SPECIFIC_WIDGET_ATTACHED` (the widget material sits in a widget slot, feature-widget's slot
  change).
- `content/mod.rs`: `ContentHandler` (update and refresh), `ContentCx`, `Step`, `ContentEvent`, the
  official 3.4 `CONTENTS` table, `apply_update` (official `internalUpdateQuestContentProgress`:
  guests and single-mode quests in multiplayer skipped, no cap, notify before the finish check;
  a quest state, parent state or quest var event tries only the steps `content_kinds` can move,
  as official `event_quest_map_`), `refresh_progress` (official `refreshProgress`, on start) and
  `refresh_quest` (with the check after it, at login), `start_progress` (the counters a start refresh would give, unwritten) and `reach` (one
  content set to its count, the chain check's assumed event).
- `content/player.rs`: `PLAYER_LEVEL_UP`, `NICK_NAME`, `SKILL`, `TEAM_DEAD`,
  `UNLOCK_TRANS_POINT`, `UNLOCK_AREA`, `CITY_LEVEL_UP` (feature-exploration's city level
  through `WorldReads`; 1 once the level is reached, or on the step that crosses it), and
  `UNLOCK_TRANS_POINT_WITH_TYPE` (a plain waypoint of scene 3 by 3.4 point type code and city,
  refreshed to the city's unlocked points of the type), and the assumed `UNLOCK_ANY_TRANS_POINT`
  (how many points of its `param_str` list in scene `params[0]` are unlocked),
  `SHOP_SELL_OUT` (a shop type sold out, needing feature-shop) and the
  `ACHIEVEMENT_ISACHIEVED` and `ACHIEVEMENT_STATE_EQUAL` pair (the status an achievement moved
  to, needing feature-achievement); the last three refreshed through `WorldReads`.
- `content/quest.rs`: `QUEST_STATE_EQUAL`, `QUEST_STATE_NOT_EQUAL`, `QUEST_VAR_*`,
  `QUEST_GLOBAL_VAR_*`, `ADD_QUEST_PROGRESS` (its exec's count on the matching id), the
  recovered `QUEST_VAR_NOT_EQUAL` and `QUEST_GLOBAL_VAR_NOT_EQUAL` (the `_EQUAL` sibling with `!=`)
  the recovered `PARENT_QUEST_STATE_EQUAL` (a main's state; a main with no record reads 0, as
  official `getQuestState`), and the assumed `PLACE_OCCUPIED` and `PLACE_NOT_OCCUPIED` (refresh
  only: a `QuestPlaceConfigData` place is taken while a step it lists runs).
- `content/records.rs`: The assumed contents on `ExecState`, moved by its exec writes and
  refreshed: `SCENERY_STATE_EQUAL` (a primary scenery's state code in `param_str`, `NONE` until
  activated), `ABYSS_WAR_LEVEL_STATE_EQUAL` and `ABYSS_WAR_LIMIT_REIGON_STATE_EQUAL` (unset reads
  0; a level reaches state 3 from `QuestAbyssWarStartLevelReq`, a region from
  `QuestAbyssWarSetLimitRegionReq`), `EVENTS_ITEM_STATUS` (every listed
  entry unlocked, 1, or not, 0), and `QUEST_CHECK_EQUAL` (the check's filed result, a check with
  none reading 0, set on its own `QuestChecked`).
- `content/world/dungeon.rs`: `ENTER_DUNGEON`, `FINISH_DUNGEON` and `FAIL_DUNGEON` (each on its
  dungeon id; the settle two also read the recorded last settle in the login refresh, outside
  that dungeon), `DUNGEON_OPEN_STATUE` (a statue claim of its dungeon), `FINISH_DAILY_DUNGEON`
  and `FINISH_WEEKLY_DUNGEON` (any finished dungeon of the row type, reading the dungeon tables),
  and `FINISH_TOWER_LEVEL` (floor and level index, from feature-tower); no 7.2 quest uses the
  last four.
- `content/world/group.rs`: `GADGET_STATE_CHANGE` (its state in `param_str`), `TRIGGER_FIRE` (the
  `TriggerExcelConfigData` id),
  `CLEAR_GROUP_MONSTER`, `MONSTER_DIE`, `KILL_MONSTER`, `DESTROY_GADGET` (the gadget id),
  `LUA_NOTIFY` (its `param_str` key), `WORKTOP_SELECT` (`"scene,group,config"` in `param_str`),
  `SEAL_BATTLE_RESULT` (the win as `params[0]`, the seal's `"scene,group,config"` in
  `param_str`), `INTERACT_GADGET` (the quest gadget's id), `PATTERN_GROUP_CLEAR_MONSTER` (the
  pattern, owned by the step's parent) and `OPEN_CHEST_WITH_GADGET_ID` (scene 3, the city of the
  chest group's area unless `params[0]` is 0, the `param_str` gadget list).
- `content/world/mod.rs`: World content module list (`dungeon`, `group`, `scene`).
- `content/world/scene.rs`: `arrival_range` (the place a step with no finish content guides to),
  `LEAVE_SCENE`, `LEAVE_SCENE_RANGE` with `scene_range` (the centre the
  7.2 `param_str` carries, read by `placed_point`, or the scene dummy point it names),
  `LEAVE_SCENE_RANGE_AND_ROOM` with `room_range` (the dummy point, then the rooms that never
  count as leaving),
  `ENTER_MY_WORLD`, `ENTER_MY_WORLD_SCENE`, `ENTER_ROOM`, `ANY_MANUAL_TRANSPORT`,
  `SCENE_LEVEL_TAG_EQ`, `GAME_TIME_TICK` (official `isGameTimeTickParamMatch`), and the recovered
  `PRESENT_AT_SPECIFIC_SCENE` (entering `params[0]`, a transfer finishing in it, or standing in it
  at the refresh; leaving never resets it), `ENTER_MY_HOME_WORLD` (any home world scene of its
  `param_str` list, entered in the player's own home), `ENTER_VEHICLE` (boarding the gadget
  `params[0]` names, any when 0, or riding it at the refresh; getting off never resets it), and the
  recovered `LEAVE_VEHICLE` (getting off that gadget, any when 0; no refresh) and
  `ENTER_FEATURE_TAG_VEHICLE` and `LEAVE_FEATURE_TAG_VEHICLE` (the same for a vehicle whose
  `VehicleExcelConfigData` tag group holds the tag `params[0]`), and the assumed
  `CALL_PLAYER_TRAIN_IN_RANGE` (a train call from inside `LEAVE_SCENE_RANGE`'s range; its trigger
  is unbuilt, so its mains stay refused).
- `daily/attendance.rs`: Encounter points, pure, after the 7.2 client's commission page:
  `Attendance` (today's points and claims, the long-term store past the daily max, the resin
  carry), `PointSource`, `ChestTier` (the digit after `_Lv` by official 3.4's chest names: 2
  and 3 exquisite, 4 precious, 5 luxurious; any other common), `Rules`, the reached and
  claimable stages (shared with finished commissions), `take`, `spend_resin` and `new_day`.
- `daily/mod.rs`: Daily commissions after official `PlayerDailyTaskComp`: `DailyTasks`,
  `try_refresh` (same-day check, at `DailyRefresh`, `Login`, a city's open quest, the score talk and
  before each progress event), the clear, generation (the common pool over `DailyTaskTables::pool`,
  its conds read as official `isDailyTaskSatisfiedCondition`, the activity type cond false)
  and start (scene groups as
  `RegisterDailyTaskGroups` with the level's group revise level, quest tasks through the
  `DAILY_TASK_START` accepts), `on_event` with `DailyEvent` (owner's own world, the task's
  groups, the finish type's match), progress, the host and guest reward with the daily cap, the
  1800 s delayed unregister flushed at `Leaving`, the finish actions of
  `DailyTaskTables::finish_execs` (vars, the sure pool and the possible pool queue) and the quest
  cycle counts, the score reward, vars with their conds and
  quest and talk execs, `NOTIFY_DAILY_TASK`, `filter_city` and `DailyTaskFilterCityReq`,
  `set_by_gm` (the console's `dailytask set`, `SetTasksError`), `claim_by_gm` (its `dailytask claim`, the score talk's path), the burst, and `world_notify` (the task list, sent by the game seam at the world enter). Encounter points: `earn_attendance` (own world, open state 4104 or 4105, its own day,
  the amounts of `DailyTaskTables::attendance`, a chest by its level, `chest_tier`),
  `on_parent_quest_changed` (a finished non-commission parent), `on_items_lost` (spent resin
  releases the long-term store), `take_attendance_reward` (1334, 1335, a row 2 commission drop
  per stage, action reason 116), claimed stages counted in the commission reward cap and the
  score reward, whose taken flag resets with the bar's day, `DailyAttendanceDataNotify` (page open)
  in the burst, at the reset and after each change, `DailyTaskDataNotify` after a claim and at the
  reset, and the `DailyAttendanceTakeRewardReq` and `TakeDailyTaskScoreRewardReq` handlers.
- `daily/refresh.rs`: Pure `generate` in official `generateDailyTask` order (custom pool by
  refresh count, the sure pool, the front possible pool, then the common pool over
  `Server/DailyTaskPool.json` rows: satisfied, outside the exclude tags, cycle not spent, by
  weight, the related tag narrowing, the city's backup list resetting the pool's cycle counts),
  `open_cities`, `conds_hold` (official `isDailyTaskSatisfied`'s comb) and `cycle_spent`.
- `error.rs`: `QuestError` and its retcode.
- `event.rs`: `QuestStateChanged`, `ParentQuestStateChanged`, `QuestGlobalVarChanged`,
  `ChapterStateChanged`, `TalkFinished`, `ItemGivingFinished`, `GadgetGivingChanged`,
  `BargainFinished`, `DailyTaskFinished`, `DailyTaskVarChanged`, `PersonalLineUnlocked`.
- `exec/abyss_war.rs`: The assumed Abyss war execs on `ExecState`: `SET_ABYSS_WAR_LEVEL_STATE`
  (a `,` list of levels, then a state), `SET_ABYSS_WAR_LIMIT_REGION_STATE`,
  `ADD_ABYSS_WAR_ACCOUNT_DATA` (a draw between a range's ends, then the notify; the four-param
  form logged and skipped), `CLEAR_ABYSS_WAR_DATA` and `FINISH_ABYSS_WAR_ACCOUNT_PERFORMANCE`
  (the notify).
- `exec/co_op.rs`: `UNLOCK_SCENE_MP`: the scenes a quest opened to co-op, in `ExecState`, with
  `SceneMpUnlockNotify` (at login too) and `is_open_to_co_op` for the game's join checks.
- `exec/holy_soil.rs`: The assumed holy soil execs on `ExecState`: `BEGIN_HOLY_SOIL`,
  `FINISH_HOLY_SOIL` and the map region enable and disable, kept only where they differ from the
  region row's starting state.
- `exec/items.rs`: `DEL_PACK_ITEM`, `DEL_PACK_ITEM_BATCH`, `DEL_ALL_SPECIFIC_PACK_ITEM`, each
  capped at the held material count, paid as `QUEST_ACTION`.
- `exec/mod.rs`: `ExecHandler`, `ExecCx`, `ExecError`, `ExecParams` (official `strVecToNum` and
  `splitToList`), `scene_point` (a scene and a dummy point name or a placed `[...]` point, shared
  with the talk transfer), the official 3.4 `EXECS` table, `exec_handler`, `run_execs` (data order, a
  failing or unsupported exec is skipped), `QuestExecFailures` and the
  `open_shen_game_quest_exec_failures_total` counter.
- `exec/moon_blessing.rs`: `ACTIVE_DAMSELETTE_FREE_MOON_PHASE`: the blessing's end in `ExecState`,
  `is_moon_blessed` and `take_ended_blessing` for the seam, and the refresh at the daily reset it ends
  at (`RefreshMoonPhase`).
- `exec/player.rs`: `CHANGE_AVATAR_COSTUME` (player-core's `wear_by_quest`), `UNLOCK_POINT`, `LOCK_POINT`
  (player-core's `lock_points`, one notify),
  `UNLOCK_AREA`, `CHANGE_MAP_AREA_STATE` (player-core's `change_map_area`), `HIDE_SCENE_POINT`
  and `UNHIDE_SCENE_POINT` (player-core's `set_points_hidden`, one notify per list),
  `SET_OPEN_STATE`, the recovered `SET_OPEN_STATE_V2` and `BATCH_SET_OPEN_STATE` (any value, a
  notify per changed state), the recovered `SET_MAP_LAYER_UNLOCK_STATE` (a layer or `;` list and
  1 or 0, player-core's `set_map_layers`, a refusal `FAIL`), the assumed `SHOW_MAP_LAYER_GROUP`
  (player-core's `unlock_map_layer_group`, an unknown group `FAIL`), `SET_IS_FLYABLE`,
  `SET_IS_TRANSFERABLE`, `SET_IS_WEATHER_LOCKED`, the assumed `SET_IS_DIVEABLE` (the
  `SET_IS_FLYABLE` way on `IS_DIVEABLE`) and `SET_IS_GAME_TIME_LOCKED` (player-core's
  `set_game_time_locked` and the world lock intent; the table runs it for `_V2` too),
  `CHANGE_AVATAR_ELEMET` (player-core's check on the current avatar, then `ChangeAvatarElement`),
  `CHANGE_SKILL_DEPOT` (`params[0]` indexes the current avatar's candidate depots; that depot's
  element goes the `CHANGE_AVATAR_ELEMET` way), `LOCK_FORCE` and `UNLOCK_FORCE` (player-core's
  `set_forces`), `LOCK_PLAYER_WORLD_SCENE` and `UNLOCK_PLAYER_WORLD_SCENE` (player-core's
  `lock_scene` and `unlock_scene`, a refusal `FAIL`), `MODIFY_ARANARA_COLLECTION_STATE`
  (type, id and state into `SetAranaraCollection`, needing feature-exploration), and
  `ACTIVE_ACTIVITY_COND_STATE` and `INACTIVE_ACTIVITY_COND_STATE` (activity and cond into
  `SetActivityCondState`, needing feature-activity).
- `exec/quest.rs`: `ADD_QUEST_PROGRESS` (reaches only quests live when its update runs, as
  official; nothing keeps an earlier increment), `ROLLBACK_QUEST`, `ROLLBACK_PARENT_QUEST`
  (official `tryResetParentQuest`), `UPDATE_PARENT_QUEST_REWARD_INDEX`, the quest var and global var
  execs (`change_global_var` shared with the talk execs), `RANDOM_QUEST_VAR` (max excluded),
  `RANDOM_CLOSED_QUEST_VAR` and the recovered `BATCH_SET_QUEST_VAR` (`,` lists of indexes and
  values, each pair a `SET_QUEST_VAR` with its own notify, the first refusal ending it) and
  `UNIQUE_RANDOM_QUEST_VAR` (both ends included, no two vars alike).
- `exec/records.rs`: The assumed `UNLOCK_EVENTS_ITEM` (each entry of its `,` list;
  `unlock_events_item_of`, shared with the talk exec), `CHANGE_CURRENT_AVATAR` (`ChangeCurrentAvatar`), `CLEAR_QUEST_CHECK_DATA` (`pages::check::clear`
  on the exec's parent), `SET_WORKER_NOTEBOOK_DATA_VALUE`, `SET_TPS_GLASSES_CHAT_PROGRESS` (a topic and a
  step into `pages/glasses_chat.rs`), `CHANGE_PLAYER_TRAIN_FIGURE_SGV` (a decoration kept in `ExecState`, then
  `ShowTrainFigure`) and the official `OPEN_BORED` (the saved bored play switch).
- `exec/state.rs`: `ExecState` (sceneries, the Abyss war maps, events items, scene vars, holy
  soil, weapon modes, finished and open anecdotes with their wish, repeats and rewards, the bored play switch, held dungeon execs, misc rename names,
  train figures, the end of the Damselette's blessing, the scenes opened to co-op),
  `EXEC_STATE`, its `player-quest/exec-state` save part, and `set_abyss_war_state` (levels or a
  limit region to a state, telling the client, then moving the steps reading it;
  `ABYSS_WAR_STARTED` is the 3 the 7.2 client names running and start).
- `exec/trial/mirror.rs`: The assumed mirror team execs: `MirrorTeamLoan` (unsaved, the lent trials
  and the lending main), `LOCK_MIRROR_AVATAR_TEAM` (an earlier loan released first, but for
  the avatars a step of the same main lends again; `own`, our packs' mark, is the own Traveler; the
  `;` list
  naming an owned avatar no other list names, else the first, lent as the 3.4 batch grant and
  lock; `0` locks the team as it then stands), `UNLOCK_MIRROR_AVATAR_TEAM` and
  `UNLOCK_DUNGEON_MIRROR_AVATAR_TEAM` (the loan's trials removed and the lock released only when
  their own main lent it), `LOCK_DUNGEON_MIRROR_AVATAR_TEAM` (the same loan, only inside its
  dungeon, ended by `end_dungeon_loan` as the player leaves and lent again by
  `begin_dungeon_loans` as they enter while the step runs; `shooter`, our packs' mark, fields the
  player's shooter alone while a running step names it, in a dungeon or a place, the latter ended by
  `end_place_loan` as the player leaves the scene), `unlock_quest_team` (a 3.4 unlock, which leaves the
  shooter of another running step), `UNLOCK_TPS_AVATAR`, the loan ending with its main
  (`end_loan_of_ended_main`, from
  `clear_ended_trials`) and `clear_loan_on_login` (the trials a mirror lock in their granting
  step names, removed silently with the loan).
- `exec/trial/shooter_place.rs`: `ShooterPlace` (the scene, center and radius of a plain mirror lock that
  names the shooter), `settle` (fields it inside, ends it outside, leaves another running main's team,
  asks for the edge to wait for), `cross_shooter_place` and `rearm_shooter_places` (after each transfer).
- `exec/trial/mod.rs`: `GRANT_TRIAL_AVATAR` (player-core's `trial::grant` for the parent and
  granting sub quest, `params[1]` the force flag, a refusal ending the exec) and
  `REMOVE_TRIAL_AVATAR` (0 skipped), `LOCK_AVATAR_TEAM` (every param an avatar id, player-core's
  `lock_avatar_ids`), `UNLOCK_AVATAR_TEAM` (player-core's `unlock`),
  `GRANT_TRIAL_AVATAR_AND_LOCK_TEAM` and `GRANT_TRIAL_AVATAR_BATCH_AND_LOCK_TEAM` (the granted
  avatars, or the formal ones a grant kept, are the whole lock team; a refused batch grant takes
  the others back), the assumed V2 lock and grants (`params[0]` unread, the rest read as the 3.4
  sibling's; the table runs `UNLOCK_AVATAR_TEAM` for `UNLOCK_AVATAR_TEAM_V2`), and
  `clear_ended_trials` (official
  `checkAndClearInvalidTrialAvatar`: a trial avatar stays while its granting step is finished in
  a running main, or unfinished when a begin exec of any lending kind lent it; the team lock of one
  that goes is released too, and a mirror loan of an ended main first), run with notifies after each quest op drain and silently at `Login`, after
  `clear_loan_on_login`.
- `exec/world/deferred.rs`: The assumed dungeon-bound execs: the five `DEFERRED_DUNGEON_*` execs (a
  dungeon, then the params of the group suite, weather area, group Lua or scene tag exec) and
  `MODIFY_DUNGEON_EXIT_POINT` (`SetDungeonExitPoint`), the weather exec asking for
  `SetDungeonWeatherArea`; run at once in their dungeon in the own world, else held in `ExecState`
  (once per equal exec, with the quest's state) until `run_held` on its next entry there;
  `drop_held` forgets a rolled back step's.
- `exec/world/mod.rs`: The world intents of `REFRESH_GROUP_SUITE`, `REFRESH_GROUP_SUITE_RANDOM` (an
  even draw), `NOTIFY_GROUP_LUA` (the quest's state picks the event), `ADD_SCENE_TAG`,
  `DEL_SCENE_TAG`, `CHANGE_SCENE_LEVEL_TAG`, `SET_WEATHER_GADGET` and `MODIFY_WEATHER_AREA` (any
  non-zero state opens), `MODIFY_CLIMATE_AREA` (`SetClimateArea`: scene, area, climate type), `SET_GAME_TIME` (`request_game_time`, shared with the talk exec; a bad
  hour is midnight), `ADD_CUR_AVATAR_ENERGY` (`FillCurAvatarEnergy`),
  `REFRESH_GROUP_MONSTER` (`RefreshGroupMonster`, the group in `params[0]`),
  `REGISTER_DYNAMIC_GROUP` (scene and group lists paired, a dungeon or non-player scene ends
  them), `REGISTER_DYNAMIC_GROUP_ONLY` and `UNREGISTER_DYNAMIC_GROUP` (the first group's scene,
  `params[1]` 1 leaving the group until out of range, a 7.2 third param ignored),
  `REFRESH_WORLD_QUEST_FLOW_GROUP_SUITE`, `OPTIONAL_REVIVAL_TEAM` (`ReviveTeam`, the revival type
  picking the refill), `CREATE_PATTERN_GROUP` (`CreatePatternGroup`, the pattern at a dummy point
  of scene 3) and `REMOVE_PATTERN_GROUP` (`RemovePatternGroup`), owned by the exec's parent quest.
- `exec/world/scene.rs`: The assumed `ACTIVATE_SCENERY` (a known sub scenery recorded on its row's
  primary, its group suites not applied),
  `SET_SCENE_VAR`, `ACTIVATE_PERSISTENT_DUNGEON_SCENE` (a check of the scene),
  `CLEAR_PERSISTENT_DUNGEON_SCENE` (`ResetPersistentDungeon`, own world only),
  `DEL_SCENE_TEMP_RES` and `INHERIT_FINISHED_PARENT_QUEST_SCENE_TEMP_RESOURCE` (no temp resource
  exists to touch).
- `exec/world/vehicle.rs`: The assumed vehicle execs: `ENTER_VEHICLE` and `CREATE_VEHICLE` (gadget,
  scene and a named or placed point, `exec/mod.rs`'s `scene_point`, into `SpawnVehicle` with the
  player driving or nobody; refused outside the own world), `EXIT_VEHICLE` (`ExitVehicle`, `0` or
  no param for any vehicle), `CLEAR_VEHICLE` (`ClearVehicle`: scene, then gadget) and
  `CLEAR_FEATURE_TAG_VEHICLE` (a feature tag, then scene: one `ClearVehicle` per vehicle gadget
  whose tag group holds it), all refused outside the own world too.
- `focus.rs`: The quest menu's quick launch and focus mode: `QuestQuickLaunchUpdateNotify` (rows
  whose named open state is open and whose main never finished, in the login burst and again when
  an open state or a parent changes it), `QuestQuickLaunchReq` (refusals, the row's step accepted
  through `force_accept` when the row skips accept conds and `accept` otherwise, a move to its
  point, focus entered when asked, before the accept so a held NPC does not stop its step), the focus
  switch's `QuestFocusCheckReq` (the mains it would pause) and `QuestFocusStartReq` (the waiting
  steps started), `QuestFocusQuitReq`, and `drop_dangling`, which ends a focus
  whose main is no longer live after each outermost op drain.
- `gate/handler.rs`: `ACHIEVEMENT`, `ACTIVITY`, `CRAFT`, `EXPLORATION`, `GCG`, `SHOP` and `TOWER`
  (the plugin names their handlers need), the `UNBUILT_*` names (producers no plugin builds yet,
  which keep their mains refused), `Needs`, `Provenance`, `Handlers` (the tables a world reads,
  tests swap them, with each kind's needs and provenance) and the sorted table lookup.
- `gate/hold.rs`: `Hold` and `held_at_gap`: what a main's steps before its first step without
  accept data leave locked.
- `gate/mod.rs`: `Gate`, `HandlerKind`, `BlockReason` with its `BlockReasonKind`, `Startability`,
  `startability`, `gaps_with`, `each_type`; a main quest is blocked while its first step lacks
  accept data, it would strand its player (`HoldsPlayer`), a cond or content type it uses has no
  handler, or it needs a plugin this build lacks, or has a step failing on a `RUNNING` scenery (nothing moves one
  on), or waits on an exhibition the pack has no row for (`NoExhibitionData`); a talk the main
  owns counts its finish execs. The gate holds
  only a main with no live parent: once a parent is live, forced or not, each step answers to its
  own accept conds, as official `canAcceptQuest`. `Startabilities` keeps each main's answer for
  one pack, plugin list and handler table, shared by every world; the world paths and GM talk's quest book read it.
- `gate/report.rs`: `QuestReport`, `report` (the gate over every main quest row, a main counted once
  per reason kind, startable mains with gaps, startable mains running recovered handlers, talk
  execs included),
  `report_live` (plus the process's failed execs from `QuestExecFailures`), `render_lines` (the
  text report's lines with its counts and ids styled), `render_text`, `render_json`,
  `render_main_json` (one main's startability), `describe`.
- `giving.rs`: Quest and gadget givings after official `PlayerGivingComp`: `Givings`, `activate`,
  `activate_gadget` (official `activeGadgetItemGiving`: the record keeps its group and config id,
  clears its materials and the notify carries them; untaken materials refuse a restart; no quest
  accept), `deactivate` (told without the gadget data), pure `check_offer` (exact, group and
  vague group), `ItemGivingReq` in official order (each item line checked for a repeat, then a
  zero count; a gadget record on a quest giving fails; a gadget giving keeps the offer and emits
  `GadgetGivingChanged`), `TakeBackGivingItemReq`, `gadget_items` (`GetGivingItemList`), the
  `ITEM_GIVING_ACTIVED` and `ITEM_GIVING_FINISHED` conds, the `FINISH_ITEM_GIVING` content, the
  `ACTIVE_ITEM_GIVING` and `DEACTIVE_ITEM_GIVING` execs and `GivingRecordNotify`.
- `handlers.rs`: `AddQuestContentProgressReq`, plot types only; `GetParentQuestVideoKeyReq`
  (official `getVideoKeyByParentQuestId`: the key and AES key text of a parent the player has or
  had, 0 and empty when its main has none, -1 for one never accepted or a main without a row); 7.2's
  `GetGameTimeLockedQuestListReq`, always an empty list, so the Paimon menu clock opens;
  `AddQuestContentProgressBatchReq`, up to 32 plot entries.
- `intent.rs`: `RegisterQuestSceneRange`, `UnregisterQuestSceneRange` and the exec intents
  `RefreshGroupSuite`, `RefreshGroupMonster`, `CreatePatternGroup`, `RemovePatternGroup`,
  `RegisterDynamicGroup` with `InitSuite`,
  `UnregisterDynamicGroup` with `GroupUnload`, `RefreshWorldQuestFlowSuite`, `NotifyGroupLua`, `SetSceneTag`, `ChangeLevelTag`, `SetWeatherArea`,
  `SetClimateArea`, `LockWeather`, `LockGameTime`, `SetGameTime`, `FillCurAvatarEnergy`, `ChangeAvatarElement`,
  `RegisterDailyTaskGroups`, `UnregisterDailyTaskGroups`, `ReviveTeam` with `TeamRefill`,
  `SetAranaraCollection`, `SetActivityCondState` with `CondActive`, the assumed vehicle execs'
  `SpawnVehicle` with `Boarding`, `ExitVehicle` and `ClearVehicle`, the assumed
  `ResetPersistentDungeon`, `SetDungeonExitPoint`, `SetDungeonWeatherArea` and
  `ChangeCurrentAvatar`, and the talk execs'
  `TransferToScenePoint` with `ScenePoint` and `SetGadgetTalkState`.
- `lib.rs`: `PLUGIN` (adds player-core), the burst ranks, the `Login` trial cleanup (before the
  quest refresh), refresh and picture repair, the daily reset of `today_finish_count` and the daily task refresh, the level up
  and quest finish rechecks of personal lines and coop chapters, `QuestUpdateQuestVarReq`,
  `AddQuestContentProgressReq`.
- `lifecycle/mod.rs`: Accept (official `canAcceptQuest` and `internalAcceptQuest`, the gate skipped
  for a live parent, a new parent told before its first quest, a finished one kept finished, and a
  step that would end at its start into `ROLLBACK_PARENT_QUEST` refused),
  start (held `Unstarted` under the chapter's level, but not by a GM accept past the gate; scene
  ranges, the content refresh and the parent's var update), finish (the step's gain items as `QUEST_ITEM`, clipped at their stack limit,
  before its finish execs) and fail with
  post quests and the chapter end, remove (its scene range dropped), parent finish with the
  child states recorded, every config child removed, live or not, and its profile pictures
  unlocked (`unlock_finished_pictures` repairs
  them at `Login`, `restore_finished_open_states` stores the unset lasting open states of
  finished steps, and `rerun_record_execs` runs their `RECORD_EXECS` again for an older save; a main
  that finishes runs those of the steps it skipped), parent
  fail and cancel that drop the parent, rollback of a rewind step
  (a live target removed and accepted again; left out when its accept is refused, which a login
  that finds the main running doesn't ask, nor a failed step going back to one with no begin exec),
  `settle` (official `checkAndUpdateState`), every state change as a content event, and the
  `Login` refresh that refreshes contents, clears the last dungeon settles, rolls each main back
  to its last live rewind step (its item gain counts kept by `QuestOp::KeepGain`), accepts entrances
  and children whose conds hold, and
  `start_all` (official `tryStartAllQuest`, at login and on every level-up), and
  `retry_start_rollbacks` (a step refused for its start rollback accepted again once its start
  would hold).
- `lifecycle/reward.rs`: `grant`, official `ParentQuest::finish`'s reward: the main's
  `rewardIdList[reward_index]` through player-core's grant as `QUEST_REWARD`, after the finished
  parent update.
- `notify.rs`: `quest_proto` (`quest_wire` adds a random step's row id and an unstarted step's
  lacking lists), `parent_proto` (with its time vars, accept time, video key and AES key text, a finished one's too; `parent_wire` adds the focus flag), the `Refreshing` marker that silences every quest
  notify during the `Login` refresh, the list update, delete, finished parent update and cancel
  finished parent notifies, and `notify_all`, the quest login burst (`FinishedParentQuestNotify`,
  `QuestListNotify`, `QuestGlobalVarNotify`, unsent chapters, the tribal chapter list, the Abyss
  war states);
  `video_key_text`, the key as the decimal text 7.2 reads.
- `occupancy.rs`: `Occupancy` (official `occupied_npc_map_` and its place twin: `register`,
  `unregister`, `is_npc_occupied`, `npc_holder` and `place_holder` (official
  `getNpcOccupiedQuest` and `getPlaceOccupiedQuest`), `all_npcs_free_for`, `lacking`, the walk
  over one quest's lists into `Lacking`, whose `proto` is the 7.2 nested `LackingResourceInfo`),
  `NpcFacts` and `NpcSpot` (the NPC rows,
  positions and conflict distance the caller supplies) and `waiting_order`, the order in which
  unstarted `Waiting` steps take a freed exclusive NPC or place (official
  `internalUnregisterResource`); `StepNpcs` and `npc_list` (a random step's filled lists),
  `quest_npcs` (a random or fixed step's lists), `same_series`, `start_queue`, and the wiring on
  `HeldNpcs`: `resources_free` (the start gate), `hold`, `hold_unfinished` (at load),
  `frees_resources`, `release_on_rollback`, `release` (the `UnregisterResource` op, which queues
  the freed steps' starts at the queue's front), `rollback_shared` (official
  `tryRollbackSharedQuests`) and `will_tell` with `notify_occupied` (the `NotifyOccupied`
  op: the steps the queued releases concern, each told once by the last); a daily NPC the
  share config does not place reads its scene born positions. `on_get_lacking_resource`
  answers `GetQuestLackingResourceReq` from the quest's own row whatever its state (official
  `calcQuestLackingResource`), -1 for a quest with no row; `sent_lacking` gives an unstarted
  quest's lists to every sent quest (official `calcLackingNpcList` and `calcLackingPlaceList`).
- `ops.rs`: `QuestOp` (`Update` queues a content event), `AcceptSource`, `Tell`, `RemoveKind`,
  `QuestOps`, `push`, `push_front` (official `startQuestImm`), `push_next` (ahead of what waits, for
  a step that ends at its start) and `push_all` (the trial cleanup
  once the outermost drain ends, official `afterQuestOpProcessed`), `guarded`,
  `claim_rollbacks` (a start skips the sharers in its own restart chain), `is_queued`,
  `is_accept_queued`, `is_remove_queued`, `hold_start_rollback` and `is_start_rollback` (a step
  its start refresh ended into its own rollback stays out of its conds' accepts for the rest of
  the drain), `refuse_start_rollback` and `take_start_refused` (the refused ones, unsaved, for
  the next scene entry), `admit_rollback` (64 rollbacks of a main to one step in a drain), `give_back` and `is_given_back` (a
  failed step the refused rollback took out of the book), the official `QuestOperator` queue and guard, with official's 1,000,000
  op drain cap (cleared and logged past it, where official asserts) and a warning once a drain
  passes 10,000.
- `pages/abyss_war.rs`: The 7.2 Abyss war map: `on_start_level` (`QuestAbyssWarStartLevelReq`, a
  level with a level row to state 3, assumed), `on_set_limit_region`
  (`QuestAbyssWarSetLimitRegionReq`, a region a level row names to state 3, assumed; 0 does
  nothing), `on_account` (`QuestAbyssWarAccountReq`, the account values in
  `QuestAbyssWarAccountRsp`), and `QuestAbyssWarDataNotify` with the state and account lists whole,
  in the login burst (`notify_all`) and after each write (`notify_changed`).
- `pages/assignments.rs`: The Secret Tsarist Assignments: which of the 18 a player may take, the wait for the next week,
  the page's `ReputationSnezInfoNotify` and the `player-quest/assignments` save part.
- `pages/avatar_topic.rs`: The Witch's Homework and Witch's Revelation menus: `UnlockExternalSystemQuestReq` starts a
  character's quest at the level its row asks.
- `pages/bargain.rs`: Bargains after official `Bargain`, runtime only: `Bargains`, `start` (expected
  price and mood drawn from the row, `BargainStartNotify`), `stop`, pure `offer` (official
  `offerPrice`), `BargainOfferPriceReq` (404, 405, the item paid on a win, content `BARGAIN_SUCC` or
  `BARGAIN_FAIL`, `BargainFinished`), `GetBargainDataReq`, `GetAllActivatedBargainDataReq`, the
  `START_BARGAIN` and `STOP_BARGAIN` execs, and the `ITEM_LESS_THAN_BARGAIN` content over
  `below_limit` (official `isPlayerItemLessThanBargainLimit`).
- `pages/check.rs`: The assumed 7.2 quest check: `QuestCheckReq` (1054; a live parent's check row,
  a die over its faces plus the bonuses whose conds hold, the first result stands), the parent's
  records (`recorded`, `records_proto` for `ParentQuest` 7) and `clear` (`QuestCheckDataNotify`).
- `pages/event_archive.rs`: The Quest Overview's Event Quests: each archived event story's state in
  `QuestEventArchiveInfoUpdateNotify`, and `QuestEventArchiveStartReq`, which accepts its first step.
- `pages/events_book.rs`: The clue and evidence book of the Fontaine trials: `QuestEventsInfoNotify`, and
  `QuestEventsGiveItemReq`, whose retcode picks the talk the client goes on with.
- `pages/glasses_chat.rs`: The chat of the glasses' page: `show` (a topic up to a step, for the exec),
  `TpsGlassesChatDataNotify` with every open topic, `TpsGlassesChatUpdateReq` and the
  `player-quest/glasses-chat` save part.
- `pages/inference.rs`: Sumeru deduction pages after official `ParentQuest`: `init` opens the
  `defaultUnlock` words on the parent's first accept, `interpret`, `associate` (7.2's associate
  list, the linked partner kept and sent as `associate_word_id`), `submit` (the word's conclusion,
  407 when it has none), the unlock word action, `ParentQuestInferenceDataNotify`, `pages_proto`,
  `clear` on finish, and the three request handlers `on_interpret`, `on_associate`, `on_submit`
  for `handlers.rs` to register.
- `pages/mod.rs`: Quest page module list: Abyss war, assignments, character topics, bargains, checks, event stories,
  the evidence book, the glasses' chat, deductions, renames, scene variables and tea parties.
- `pages/rename.rs`: `QuestRenameAvatarReq` (official `onQuestRenameAvatarReq`: `check` refuses in
  `checkQuestAvatarRename`'s order, `is_check` only checks, the response echoes the untrimmed
  name, the quest moves before `AvatarRenameInfoNotify`) and `AVATAR_RENAME_COMPLETE` on
  `params[0]`, refreshed from player-core's renames; no remote word filter, no audit. The
  assumed 7.2 misc rename on the same rules: `QuestRenameMiscReq` (9338, the name kept in
  `ExecState`), `MiscRenameDataNotify` after a rename and at login, and `MISC_RENAME_COMPLETE`.
- `pages/scene_var.rs`: `QuestSetSceneVarReq`, a dialogue step's scene variable, kept in `ExecState`
  for a running main.
- `pages/notebook.rs`: The Field Notes: `WorkerNotebookDataNotify` and the read marker
  `SetWorkerNotebookDataReq`; the entries are `ExecState::notebook`.
- `pages/schedule/mod.rs`: Odette's schedule page: the pick, event, advance, reset and incentive requests, the
  day's settle and the `player-quest/schedule` save part.
- `pages/schedule/run.rs`: One run's state and its pure rules: a day's outcome, buffs, events, stories and
  the ending.
- `pages/schedule/tests.rs`: The schedule page's tests.
- `pages/tea_party.rs`: Sandrone's Tea Party: `MarionetteTeaPartyInviteReq` and its repeats, the wait,
  `MarionetteTeaPartyCancelReq` and the `player-quest/tea-parties` save part.
- `persist/mod.rs`: `QUEST_BOOK`, the `player-quest/quests` entry with each parent's time vars, the
  chapters accepted into while pre-open, the focused main and the last dungeon settles (a
  dungeon still unsettled saved as failed, which the next login refresh reads); quests whose row
  vanished are dropped, progress counters are fitted to the row.
- `persist/tasks.rs`: `TALKS` (`player-quest/talks`, also seeding `CondMeet` and `Bargains`),
  `GIVINGS` (`player-quest/givings`, a giving the pack lacks dropped), `DAILY_TASKS`
  (`player-quest/daily-tasks` with the encounter points, the sure and possible pools and the
  cycle counts, a task the pack lacks dropped),
  `RAND_TASKS` (`player-quest/rand-tasks`), `PERSONAL_LINES` (`player-quest/personal-lines`,
  also seeding the locked set) and `COOP` (`player-quest/coop`).
- `proto.rs`: Generated `open_shen.player_quest` messages and the lock test.
- `random/mod.rs`: Random parent quests after official `ParentQuestRandomInfo`: `roll` (weighted
  entrance and samples, the entrance filters, run-time ids, placeholder-filled rows), `accept`,
  `fail_and_remove`, `RandomQuests` (runtime only), `Rolled::pattern_ids`, the `sub_row` (public,
  for the seam) and `main_row` lookups the lifecycle and contents read a random step through, and `step_npcs` and
  `steps_naming`, each step's NPC lists and the steps naming an NPC.
- `random/task.rs`: `RandTasks`, `reward_num` and `record_reward` (official `getRewardNum` and
  `updateRewardNum`, reset by the daily boundary), `reward` (the drop and the count under a cap,
  `Payee` picking the host or guest reason) and `RandTaskHooks` (the seam's encounter finish).
- `reads.rs`: `WorldReads`, the location, level tag, gadget state, game clock, group scene, group
  position, current avatar on scene, current avatar dead, group reach, current dungeon, dummy point,
  own world, city level, reputation request, Aranara state, bought intel, scanned NPC, activity cond, activity schedule,
  activity open, activity quest content, exhibition accumulable value, learned recipe, achievement
  status, shop sell-out, widget slot, quick-use widget, current vehicle, Invokation exp overflow, group region and
  talked-to gadget reads the seam installs.
- `scripts/mod.rs`: `QuestScripts` (official `ParentQuestScriptConfig` per main: `rewind_data` and
  `quest_data` with avatar, NPC, transmit and enter-dungeon points, monsters, items, gadgets and
  quest vars), `resolve` (official `rewriteQuestScript`), `rewind_vars`, `rewind_avatar`,
  `end_execs`, `enter_dungeon_point`, `story_point` (where a running step goes on in a dungeon, by how far
  its main got), `point_into` (that spot of one step),
  `revive_spot` (where a running step wants the fallen of a dungeon back up) and
  `EnterDungeonPointScript::place`.
- `scripts/rewind.rs`: What a rollback restores from the share config: `restore_vars` (official
  `rollbackQuestVar`), `move_player` (official `movePosAfterRollbackQuest`, at once or kept as
  `PendingRewindMove`) and `take_rewind_move`, which the seam's login entry calls.
- `state.rs`: `QuestState`, `ParentQuestState`, `ChapterState`, `QuestBook` (`of_main`, `global_vars`, the focused main; `with_parents`
  and `with_live`, hidden test support for other crates' tests), `SubQuest`, `ParentQuest` (the 7.2 client's 40 quest vars, the time vars,
  the unlocked deduction words and conclusions, the quest check records), `CheckRecord`, `WordState`, `Done`, `Chapter`, `Notified`,
  `DungeonSettle`.
- `story/config_time.rs`: Excel time strings (`"2021-03-16 00:00:00"`) read in the region's offset,
  `has_passed` (blank or unparsable has passed).
- `story/coop.rs`: Story co-op after official `PlayerCoopComp`: `CoopBook` (unlocked chapters with
  their points, seen endings and taken rewards, viewed, current point, the running `MainCoop`
  with its save points, confidence and vars), opening chapters by begin time, the coop conds and
  1-based lock reasons (`COND_MEET` once none is left), the burst's `CoopDataNotify` and
  `MainCoopUpdateNotify`, `refresh` (a chapter whose reasons changed is resent on level up and
  quest finish), the unlock (points from the excel, the start point started with its coop from
  `MainCoopConfig`), point start (its quest accepted past its conds), save (save points moved,
  `MainCoopSaved` raised, the save point contents and conds checked), finish (an end save point
  reached from the current point finishes its end point), the point finish by `endQuestList`,
  the point move on a start quest's start (`on_quest_started`, from `lifecycle::start`), the
  per-quest coop snapshots a quest of the current point restores on its next start
  (`snapshots`; `on_rollback` drops those after a rollback's target), the
  coop point accept rule (`can_accept_quest`), the login repair of a save's current point
  (`repair_point`), the chapters' pictures (listed, unlocked silently or by
  `CoopCgUpdateNotify`, shown on a point finish) and `check_picture` (052's picture frames),
  the login reload of the start coop, cancel, reward, dialog save (echoed,
  stores nothing) and viewed requests, the progress clear (the
  coop sent `INVALID`, its quest series cancelled), the `MAIN_COOP_START` and
  `MAIN_COOP_ENTER_SAVE_POINT` conds, the two `MAIN_COOP_*` save point contents and the
  `FAIL_MAINCOOP` exec (its text param on `MainCoopFailNotify`).
- `story/mod.rs`: Story module list: story co-op, personal lines and their Excel time strings.
- `story/personal_line.rs`: Personal lines after official `PlayerPersonalLineComp`: `PersonalLines`,
  `check_unlockable` (start time 8006, chapter level 8005 or the in-activity one, then, for a line
  with a start quest, pre quests 8007 with the lowest-level chapter under the level limit), `unlock`
  (open state 57, one story key, `PersonalLineUnlocked`), `redeem` (8003, the key cap), the rewarded
  commission counter and prop 10041, `all_data` (repairs lines whose start quest was accepted),
  `refresh` (official's locked set: `PersonalLineNewUnlockNotify` names only lines refused before),
  the `PERSONAL_LINE_UNLOCK` cond (also held in a pre-open chapter) and the three request handlers.
- `talk/anecdote/mod.rs`: Anecdotes: `AnecdoteState` (the 2 and 3 the client's talk conds wait for),
  `on_get_data` (`AnecdoteGetDataReq`: the finished and the open ones), `draw` (the day's anecdotes,
  the wished NPC's first, the agents' own rule), `close_occupied` (a started step took the place),
  `finish` (a first finish, a wished repeat, or the same finish told twice; its update and toast) and
  `on_refresh`.
- `talk/anecdote/reward.rs`: Anecdote Stamps, one per first finish: the reward info and
  `AnecdoteTakeRewardReq`, which pays the constant reward once per target count.
- `talk/anecdote/wish.rs`: Anecdote wishes: `AnecdoteCanWishReq` and `AnecdoteConflictInfoReq` (the
  quests holding every anecdote of an NPC), `AnecdoteMakeWishReq` (cooldown, then the NPC's anecdote
  seen the fewest times opens and those in its way close) and `grant`, which ends a wish.
- `talk/mod.rs`: Talks after official `PlayerTalkComp`: `TalkBook` (saved talks, first-met NPC ids,
  the running talk), `on_talk` (finish execs in data order, then the `COMPLETE_TALK` accepts and
  contents and `TalkFinished`), the `TALK_EXECS` table (quest and global vars, `SAVE_TALK_ID`,
  and `NOTIFY_GROUP_LUA`, `SET_GAME_TIME`, `TRANS_SCENE_DUMMY_POINT`, a named dummy point or
  a 7.2 placed one in the player's own world, and `SET_GADGET_STATE`, the talked-to gadget the
  row's `extraLoadMarkId` names, as world intents; `TRANSFER` does nothing, as official; the
  recovered `CHANGE_OPENSTATE` and the assumed `NOTIFY_GROUP_LUA_TALK_FINISH`, each listed group's
  `NotifyGroupLua` finish with the talk id as the quest, a group with no scene or out of reach
  skipped, and the assumed `UNLOCK_EVENTS_ITEM`, `CHANGE_WEAPON_MODE` and `FINISH_ANECDOTE` on
  `ExecState` (the anecdote also sent), a bad row of these logged and skipped), `NpcTalkReq` (its `entity_id` handed to the execs, no scene
  `FAIL`, the current avatar off it 103), `MeetNpcReq` (official `onMeetNpcReq`: the NPC's first
  meeting recorded once), the `COMPLETE_TALK` cond and contents, and the burst's
  `MetNpcIdListNotify` and `FinishedTalkIdListNotify`.
- `testing.rs`: Test-only `Harness` over a hand-built quest pack with test cond and exec handlers
  and the built content table, two trial avatar rows and a step whose begin exec grants one, a
  step whose finish exec lends one as a mirror team, a
  step accepted by the Lua notify key `42`, a
  `PERSONAL_LINE_UNLOCK` step in a main of the activity-linked chapter, one while the current avatar is wind, a city level, an Aranara and a schedule end step, a
  rewind entrance with a step whose fail exec rolls back to it, 70 parallel entrances on one
  quest's finish, two map layers in the city's area, a take-back gadget giving, quest 398's
  progress counter shape (a counter live
  before its three producers, one accepted after them), stand-in feature-activity and
  feature-exploration plugins for the gate, the world intents and gadget giving changes it logs,
  main 356's glider shape (a middle step setting the glider flag, a last step ending the parent),
  the repeatable main 997 of three GM-only steps (the middle one's finish exec rolls back to the
  first), 14034's and 7526703's multi-content fail lists under `LOGIC_OR` and AND, and `run_exec`.
- `trigger.rs`: `QuestTrigger` (skills, dungeon entry and settles, a tower level passed, seal battle
  ends, chest opens, cleared pattern groups, widget uses, vehicle boardings, captures, caught fish,
  card game settles, exp overflows, region enters, activity trigger counts and Irodori themes too,
  the assumed sold out shops, achievement moves, exhibition writes, widget slot changes, quest
  pot dishes and avatar animal catches from the seam, and the assumed misc renames and train calls
  nothing raises yet), `IrodoriKind`, `Entered` (the own home world as well), `trigger` (a dungeon
  settle recorded first; dungeon entry marks the run unsettled and runs its held execs, a settle or
  another scene clears it; any scene entry registers the scene and room ranges again and re-checks
  `PRESENT_AT_SPECIFIC_SCENE` accepts and the start rollback refusals, as does a finished
  transfer; a region enter only
  `PLAYER_ENTER_REGION` accepts, for a region an accept cond names; a city level re-checks
  `CITY_LEVEL_EQUAL_GREATER` accepts before its content update, an Aranara state only
  `ARANARA_COLLECTION_STATE_EQ` accepts, an intel purchase or an NPC scan only the two
  intelligence accepts, a climate area change only `CUR_CLIMATE` accepts, an
  activity open only `PERSONAL_LINE_UNLOCK` accepts (official
  `refreshActivity`), an activity settle only `ACTIVITY_END` accepts, an exp overflow only
  `GCG_EXP_OVERFLOW` accepts), `lua_notify` (official `onLuaNotifyQuest`: the content update, then
  the `LUA_NOTIFY` accepts while the key is held as a number), `finish_plot` (the client's
  `FINISH_PLOT` report, for a server stand-in), `accept_by_cond` (official `tryAcceptQuestByCond`),
  `quest_var_changed` (official `onQuestVarUpdate`; both skip a quest with an accept queued, or live
  with no `Remove` queued), and the player-core events turned into accepts and content events.
- `vars/mod.rs`: `write_quest_vars` (one sequence bump per call), `quest_var`, `parent_var`,
  `quest_global_var`, `set_global_var` (a key with a row re-runs its accepts and contents), the
  var notifies and `QuestUpdateQuestVarReq` (no bump, no notify); every write runs
  `quest_var_changed`.
- `vars/time.rs`: Quest time vars after official `ParentQuest`: `INIT_TIME_VAR` (keys 0 to 9,
  now in seconds), `CLEAR_TIME_VAR` (another parent's too), `QuestUpdateQuestTimeVarNotify`, the
  `TIME_VAR_GT_EQ` (hours) and `TIME_VAR_PASS_DAY` (reset days) conds and contents, the
  recovered `TIME_VAR_PASS_REFRESH_POLICY` content (a refresh policy's next refresh, guessed as
  one daily reset for a missing policy and `time` resets for an unknown type; a typeless row never
  passes), and the
  300 s check timer that moves the contents and runs the accepts, started by the exec or at login
  with a first check at once; `on_clock_rewound` moves every time var back by a live rewind and
  resends each moved parent's map.
