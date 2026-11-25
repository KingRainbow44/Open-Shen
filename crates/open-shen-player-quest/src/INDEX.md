# Index of `src/`

Sources of `open-shen-player-quest`. Quest state changes only inside an op drain.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `api.rs`: `accept`, `force_accept` with `Gate`, `force_finish`, `force_fail`, `cancel_parent`,
  `clear_parent` (official GM `QUEST CLEAR FATHER`), `rollback_parent`, `check_state`, `state`, `parent_state`, `is_quest_finished`, and the
  player-core evaluators for `QuestFinished` and `MainQuestFinished`. A `force_finish` that ends
  its main runs the `SET_IS_FLYABLE` finish exec of each step it skipped (35604 of main 356).
  - [ ] **In-game:** on a fresh account, skip the opening with `quest accept 35606 --force` and
    `quest finish 35606`; with the starting glider equipped, jump off a ledge and glide, and the
    glider opens.
- `bargain.rs`: Bargains after official `Bargain`, runtime only: `Bargains`, `start` (expected price
  and mood drawn from the row, `BargainStartNotify`), `stop`, pure `offer` (official `offerPrice`),
  `BargainOfferPriceReq` (404, 405, the item paid on a win, content `BARGAIN_SUCC` or
  `BARGAIN_FAIL`, `BargainFinished`), `GetBargainDataReq`, `GetAllActivatedBargainDataReq`, and the
  `START_BARGAIN` and `STOP_BARGAIN` execs.
  - [ ] **In-game:** haggle in a bargain quest, offer under and then at the asked price; the mood
    drops on the low offer and the deal closes the quest step on the fair one.
- `chapter.rs`: `set_state` (official `setChapterStateByParentQuestId`, a backward move warns),
  `chapter_of`, `begun_by_main`, `begun_by_quest`, `can_start_parent` (the chapter's level gate),
  `notify_unsent` (begun chapters only) and `ChapterStateNotify`, sent once per state.
  - [ ] **In-game:** blocked: no 7.2 screen that shows `ChapterStateNotify` is confirmed from the
    client yet (Tribal Chronicles reads the tribal chapter list instead, see `tribal.rs`); once
    one is, `prop player_level 28`, `quest accept 1500501 --force`, `quest finish 1500501`, `quest
    finish 1500502`, `quest finish 1500503`, relog and open it; chapter 2055 shows as ended.
- `cond.rs`: `CondHandler`, `CondCx` (with the accepting quest), the official 3.4 `CONDS` table, `cond_handler`, `eval_conds`
  (an unknown or unsupported cond is false), the `LUA_NOTIFY` cond and its runtime
  `LuaNotifyParam` (the raised key as a number, 0 while none is raised).
- `cond/activity.rs`: Through `WorldReads`, each needing feature-activity: `ACTIVITY_COND` (a
  cond, then 1 for met or 2 for expired), `ACTIVITY_END` (a schedule id past its end) and
  `ACTIVITY_SCHEDULE_OPEN_AND_COND` (a schedule open on its activity, then a met cond).
  - [ ] **In-game:** blocked until 7.2's activity cond groups are recovered
    (`docs/agents/079_SERVER_DATA.md`, activity schedules and conditions); then, with activity
    2013 scheduled from three days before now and 102807 finished, relog; 102901 starts, its
    `ACTIVITY_COND` on 2013003 met.
- `cond/exploration.rs`: Through `WorldReads`, each needing feature-exploration:
  `CITY_LEVEL_EQUAL_GREATER` (a city with no record fails), `CITY_REPUTATION_REQUEST` (the
  accepting quest is on an accepted city request), `ARANARA_COLLECTION_STATE_EQ` (type, id and
  state; an invalid pair fails).
  - [ ] **In-game:** blocked until the pack carries the accept rows of the request quests (7.2's
    request sub quests have none); then accept a reputation request at a city's bulletin board;
    its quest starts and shows in the quest log.
- `cond/gcg.rs`: `GCG_EXP_OVERFLOW` through `WorldReads` (official `isExpOverflow` of the
  level in `params[0]`), needing feature-gcg.
- `cond/items.rs`: `PACK_HAVE_ITEM`, `ITEM_NUM_LESS_THAN`, `HISTORY_GOT_ANY_ITEM`.
- `cond/player.rs`: `PLAYER_LEVEL_EQUAL_GREATER`, `OPEN_STATE_EQUAL`, `PLAYER_CHOOSE_MALE` (the
  born avatar), `CUR_CLIMATE` (the climate area props: type, then the area id unless 0),
  `SCENE_LEVEL_TAG_EQ` through `WorldReads`, and the recovered `PRESENT_AT_SPECIFIC_SCENE` (the
  player's scene is `params[0]`).
- `cond/state.rs`: `STATE_EQUAL`, `STATE_NOT_EQUAL` (a quest never accepted reads `None`).
- `cond/vars.rs`: `QUEST_VAR_*` on the accepting quest's parent, `QUEST_GLOBAL_VAR_*`.
- `cond_meet.rs`: Official `updateServerCondMeetStatus`: `CondMeet`, the quests only a talk holds
  back, checked by the last queued `QuestOp::CondMeet` after the cond, quest var and post quest
  accepts and at login (the gate skipped for a live parent), `ServerCondMeetQuestListUpdateNotify`
  deltas and the whole set in the quest burst.
- `config_time.rs`: Excel time strings (`"2021-03-16 00:00:00"`) read in the region's offset,
  `has_passed` (blank or unparsable has passed).
- `content.rs`: `ContentHandler` (update and refresh), `ContentCx`, `Step`, `ContentEvent`, the
  official 3.4 `CONTENTS` table, `apply_update` (official `internalUpdateQuestContentProgress`:
  guests and single-mode quests in multiplayer skipped, no cap, notify before the finish check)
  and `refresh_quest` (official `refreshProgress`, on start and at login).
  - [ ] **In-game:** accept the first Archon quest on a fresh account and advance one talk step;
    the objective moves to the next step.
- `content/activity.rs`: Through `WorldReads`, each needing feature-activity:
  `ACTIVITY_TRIGGER_UPDATE` (exactly the activity and key; refreshed to the record's count while
  it is opening) and `ACTIVITY_TRIGGER_FAILED` (no producer: the delivery kind is not built).
  - [ ] **In-game:** with activity 2017 scheduled as in feature-activity's fungus checks, accept
    the quest whose step waits on `ACTIVITY_TRIGGER_UPDATE` [2017, 4008106], in chat
    `fungus capture <id>` for every fungus of camp 1, then relog; the step finishes after the
    relog and not before.
- `content/client.rs`: `FINISH_PLOT`, `NOT_FINISH_PLOT`.
- `content/craft.rs`: `UNLOCKED_RECIPE` and `NOT_UNLOCKED_RECIPE` (the recipes in `param_str`,
  feature-craft's learned recipes through `WorldReads`; 1 once every listed one is learned, or
  while none is).
  - [ ] **In-game:** once main 77681 is startable, reach step 7768110 and use item 109655
    (recipe 3701); the step finishes as the recipe is learned.
  - [ ] **In-game:** once main 40015 is startable, learn recipes 3107, 2105 and 2102 first (use
    items 109426, 109416 and 109409), then reach step 4001503; it finishes as it starts and
    does not fail.
- `content/dungeon.rs`: `ENTER_DUNGEON`, `FINISH_DUNGEON` and `FAIL_DUNGEON` (each on its
  dungeon id; the settle two also read the recorded last settle in the login refresh, outside
  that dungeon), and `FINISH_TOWER_LEVEL` (floor and level index, from feature-tower; no 7.2
  quest uses it).
  - [ ] **In-game:** in Act I's 357, walk into the domain the objective points at; the entry
    step ticks on the loading screen's end and the next objective shows.
- `content/gcg.rs`: `GCG_LEVEL_WIN` (exactly the level and 1 for a win or 2 for a loss, from
  feature-gcg's settles), needing feature-gcg.
- `content/group.rs`: `GADGET_STATE_CHANGE` (its state in `param_str`), `TRIGGER_FIRE` (the
  `TriggerExcelConfigData` id),
  `CLEAR_GROUP_MONSTER`, `MONSTER_DIE`, `KILL_MONSTER`, `DESTROY_GADGET` (the gadget id),
  `LUA_NOTIFY` (its `param_str` key), `WORKTOP_SELECT` (`"scene,group,config"` in `param_str`),
  `SEAL_BATTLE_RESULT` (the win as `params[0]`, the seal's `"scene,group,config"` in
  `param_str`), `INTERACT_GADGET` (the quest gadget's id).
  - [ ] **In-game:** enter a quest's target region; the objective ticks.
  - [ ] **In-game:** on a quest step that asks to destroy a gadget, break it; the objective ticks.
  - [ ] **In-game:** reach a quest step finished by a group script (`LUA_NOTIFY`), do the
    scripted action; the step completes and the next objective shows.
  - [ ] **In-game:** at 20101's harp step (2010152) use the harp (gadget 70700016); it
    vanishes, the step completes and the next objective shows.
- `content/items.rs`: `OBTAIN_ITEM` (the held count), `ITEM_LESS_THAN`, `OBTAIN_VARIOUS_ITEM`
  (its `param_str` list),
  `USE_ITEM`, `USE_WIDGET` (the widget's material), `CAPTURE_SUCC`, `CAPTURE_USE_MATERIAL_LIST`
  and `CAPTURE_USE_CAPTURETAG_LIST` (any listed param, none for any), `FISHING_SUCC` (param 0
  refuses furniture or other fish, no params never counts), and the recovered `ITEM_NUM_EQUAL`,
  `ITEM_NUM_GREATER` and `ITEM_NUM_LESS` (the held count `==`, `>` or `<` `params[1]`,
  rewritten on every change of the item).
  - [ ] **In-game:** once main 76113 is startable, run step 7611301 holding exactly one each of
    items 121146, 121366, 121396 and 121345; the step finishes and its finish execs take the four.
  - [ ] **In-game:** once main 40162 is startable, reach step 4016230 and pick up item 121007;
    the step finishes as the item lands in the bag.
  - [ ] **In-game:** blocked on the 7.2 `FishCastRodReq` recovery (069): run world quest 70661
    to step 7066104 (`FISHING_SUCC` refusing furniture fish) and catch a plain fish at any pond;
    the step finishes.
- `content/player.rs`: `PLAYER_LEVEL_UP`, `NICK_NAME`, `SKILL`, `TEAM_DEAD`,
  `UNLOCK_TRANS_POINT`, `UNLOCK_AREA`, and `CITY_LEVEL_UP` (feature-exploration's city level
  through `WorldReads`; 1 once the level is reached, or on the step that crosses it).
  - [ ] **In-game:** once main 469 is startable (46904 has no accept row), reach step 46902 and
    offer an oculus at the Mondstadt statue until it reaches level 2; the step finishes.
  - [ ] **In-game:** once main 800 is startable, with the Mondstadt statue already at level 3,
    reach step 80013; the step finishes as soon as it starts.
  - [ ] **In-game:** in Act I's 353, use the elemental skill, sprint, then the burst as each
    objective asks; each objective ticks and the next one shows.
- `content/quest.rs`: `QUEST_STATE_EQUAL`, `QUEST_STATE_NOT_EQUAL`, `QUEST_VAR_*`,
  `QUEST_GLOBAL_VAR_*`, `ADD_QUEST_PROGRESS` (its exec's count on the matching id).
- `content/scene.rs`: `LEAVE_SCENE`, `LEAVE_SCENE_RANGE` with `scene_range` (the centre the 7.2
  `param_str` carries, read by `placed_point`, or the scene dummy point it names),
  `ENTER_MY_WORLD`, `ENTER_MY_WORLD_SCENE`, `ENTER_ROOM`, `ANY_MANUAL_TRANSPORT`,
  `SCENE_LEVEL_TAG_EQ`, `GAME_TIME_TICK` (official `isGameTimeTickParamMatch`), and the recovered
  `PRESENT_AT_SPECIFIC_SCENE` (entering `params[0]`, or standing in it at the refresh; leaving
  never resets it), `ENTER_MY_HOME_WORLD` (any home world scene of its `param_str` list,
  entered in the player's own home), and `ENTER_VEHICLE` (boarding the gadget `params[0]` names,
  any when 0, or riding it at the refresh; getting off never resets it).
  - [ ] **In-game:** type `quest accept 7165401 --force @<uid>`, then place the Serenitea Pot and
    enter its realm; step 7165401 finishes as the realm loads.
  - [ ] **In-game:** once main 6037 is startable, accept step 603701 and enter dungeon scene
    20343; the step finishes as the scene loads.
  - [ ] **In-game:** once main 10003 is startable, play to step 1000315, which starts while the
    player is still in scene 20299; it finishes at once, without leaving and entering again.
  - [ ] **In-game:** leave the area of a quest that fails when you walk away; the quest fails and
    rolls back to its checkpoint marker.
  - [ ] **In-game:** type `quest accept 4003905 --force @<uid>`, then summon a Waverider at
    waypoint 1003 (`tp 4887 440 4703 3`) and board it; step 4003905 finishes as the avatar sits.
  - [ ] **In-game:** seated in a Waverider, type `quest accept 4006504 --force @<uid>`; step
    4006504 finishes as it starts, without getting off and boarding again.
- `coop.rs`: Story co-op after official `PlayerCoopComp`: `CoopBook` (unlocked chapters with
  their points, seen endings and taken rewards, viewed, current point, the running `MainCoop`
  with its save points, confidence and vars), opening chapters by begin time, the coop conds and
  1-based lock reasons (`COND_MEET` once none is left), the burst's `CoopDataNotify` and
  `MainCoopUpdateNotify`, `refresh` (a chapter whose reasons changed is resent on level up and
  quest finish), the unlock (points from the excel, the start point started with its coop from
  `MainCoopConfig`), point start (its quest accepted past its conds), save (save points moved,
  `MainCoopSaved` raised, the save point contents and conds checked), finish (an end save point
  reached from the current point finishes its end point), the point finish by `endQuestList`,
  the login reload of the start coop, cancel, reward and viewed requests, the progress clear (the
  coop sent `INVALID`, its quest series cancelled), the `MAIN_COOP_START` and
  `MAIN_COOP_ENTER_SAVE_POINT` conds, the two `MAIN_COOP_*` save point contents and the
  `FAIL_MAINCOOP` exec (its text param on `MainCoopFailNotify`).
  - [ ] **In-game:** open the co-op story page; each opened chapter shows its unmet conditions,
    marking one viewed survives a relog, and unlocking a chapter whose conditions hold pays its
    cost and shows its points.
  - [ ] **In-game:** start an unlocked hangout from the co-op story page; the hangout's first
    quest begins and its start point shows as current.
  - [ ] **In-game:** in a hangout, pick a dialogue branch that reaches a save point; the save is
    kept over a relog and the branch's quest continues.
  - [ ] **In-game:** reach a hangout ending and confirm it; the coop finishes, the ending is
    counted on the chapter and its reward can be taken.
- `daily.rs`: Daily commissions after official `PlayerDailyTaskComp`: `DailyTasks`, `try_refresh`
  (same-day check, at `DailyRefresh`, `Login`, a city's open quest, the score talk and before
  each progress event), the clear, generation (the common pool over `DailyTaskTables::pool`,
  its conds read as official `isDailyTaskSatisfiedCondition`, activity and achievement conds
  false) and start (scene groups as
  `RegisterDailyTaskGroups` with the level's group revise level, quest tasks through the
  `DAILY_TASK_START` accepts), `on_event` with `DailyEvent` (owner's own world, the task's
  groups, the finish type's match), progress, the host and guest reward with the daily cap, the
  1800 s delayed unregister flushed at `Leaving`, the finish actions of
  `DailyTaskTables::finish_execs` (vars, the sure pool and the possible pool queue) and the quest
  cycle counts, the score reward, vars with their conds and
  quest and talk execs, `NOTIFY_DAILY_TASK`, `filter_city` and `DailyTaskFilterCityReq`, and the
  burst. Encounter points: `earn_attendance` (own world, open state 4104 or 4105, its own day,
  the amounts of `DailyTaskTables::attendance`, a chest by its gadget's level),
  `on_parent_quest_changed` (a finished non-commission parent), `on_items_lost` (spent resin
  releases the long-term store), `take_attendance_reward` (1334, 1335, a row 2 commission drop
  per stage, action reason 116), claimed stages counted in the commission reward cap and the
  score reward, `DailyAttendanceDataNotify` (page open) in the burst, at the reset and after each
  change, and the `DailyAttendanceTakeRewardReq` and `TakeDailyTaskScoreRewardReq` handlers.
  - [x] **In-game:** with `Server/DailyTaskPool.json` in the pack, open the handbook's
    commission page past adventure rank 24; the encounter point bar shows, empty, with four
    stages.
  - [x] **In-game:** with `Server/DailyTaskPool.json` in the pack, open chests and finish a
    world quest, then reopen the page; the bar fills by the points earned.
  - [x] **In-game:** with `Server/DailyTaskPool.json` in the pack and a full stage, claim it on
    the page; one commission reward lands in the bag and the stage shows as claimed.
  - [ ] **In-game:** with `Server/DailyTaskPool.json` in the pack and points in the long-term
    store, spend 30 resin on a ley line; the page's bar gains one stage and the store shrinks by
    as much.
  - [x] **In-game:** with `Server/DailyTaskPool.json` in the pack, after the daily reset, reopen
    the page; the bar is empty again.
  - [ ] **In-game:** with `Server/DailyTaskPool.json` in the pack, earn points, `time shift +2d`,
    earn more, `time reset`, then stay online past the next daily reset and reopen the page; the
    bar is empty again.
  - [ ] **In-game:** on an account that finished Mondstadt's commission quest, log in after the
    daily reset; the first refresh's four commissions show in the handbook and on the map.
  - [ ] **In-game:** defeat a monster commission's monsters; its counter ticks with each kill, the
    commission completes and its reward lands in the bag.
  - [ ] **In-game:** with four of today's commissions done, from waypoint 6 (scene 3, x 2683,
    z -1642) walk to Katheryne (NPC 1512) at the Adventurers' Guild and finish her reward talk
    2010137; the daily bonus lands in the bag, and talking to her again offers no reward talk.
  - [ ] **In-game:** with `Server/DailyTaskPool.json` in the pack, on the day after the first
    commissions, open the handbook; its commission tab lists four commissions of one open city
    and the map shows them.
  - [x] **In-game:** with `Server/DailyTaskFinishExec.json` in the pack, finish a commission whose
    row adds a task to the sure or possible pool, then log in after the next daily reset; that
    task is among the new commissions.
  - [x] **In-game:** with two cities' commissions open, pick a city in the commission screen's
    filter, close the screen and reopen it; the filter still shows that city.
- `daily/attendance.rs`: Encounter points, pure, after the 7.2 client's commission page:
  `Attendance` (today's points and claims, the long-term store past the daily max, the resin
  carry), `PointSource`, `chest_points` (by the digit after `_Lv`: 1 common, 2
  exquisite, 3 precious, 4 and 5 luxurious; any other common), `Rules`, the reached and
  claimable stages (shared with finished commissions), `take`, `spend_resin` and `new_day`.
  - [ ] **In-game:** with the commission page open and the default amounts, open a precious
    (`_Lv3`) chest, then a luxurious (`_Lv4`) one; each fills half a stage (200 points) of the
    encounter point bar.
- `daily/refresh.rs`: Pure `generate` in official `generateDailyTask` order (custom pool by
  refresh count, the sure pool, the front possible pool, then the common pool over
  `Server/DailyTaskPool.json` rows: satisfied, outside the exclude tags, cycle not spent, by
  weight, the related tag narrowing, the city's backup list resetting the pool's cycle counts),
  `open_cities`, `conds_hold` (official `isDailyTaskSatisfied`'s comb) and `cycle_spent`.
- `error.rs`: `QuestError` and its retcode.
- `event.rs`: `QuestStateChanged`, `ParentQuestStateChanged`, `QuestGlobalVarChanged`,
  `ChapterStateChanged`, `TalkFinished`, `ItemGivingFinished`, `GadgetGivingChanged`,
  `BargainFinished`, `DailyTaskFinished`, `DailyTaskVarChanged`, `PersonalLineUnlocked`.
- `exec.rs`: `ExecHandler`, `ExecCx`, `ExecError`, `ExecParams` (official `strVecToNum` and
  `splitToList`), the official 3.4 `EXECS` table, `exec_handler`, `run_execs` (data order, a
  failing or unsupported exec is skipped), `QuestExecFailures` and the
  `open_shen_game_quest_exec_failures_total` counter.
- `exec/items.rs`: `DEL_PACK_ITEM`, `DEL_PACK_ITEM_BATCH`, `DEL_ALL_SPECIFIC_PACK_ITEM`, each
  capped at the held material count, paid as `QUEST_ACTION`.
  - [ ] **In-game:** finish a quest step that takes a quest item; the item leaves the bag.
- `exec/player.rs`: `UNLOCK_POINT`, `LOCK_POINT` (player-core's `lock_points`, one notify),
  `UNLOCK_AREA`, `CHANGE_MAP_AREA_STATE` (player-core's `change_map_area`), `HIDE_SCENE_POINT`
  and `UNHIDE_SCENE_POINT` (player-core's `set_points_hidden`, one notify per list),
  `SET_OPEN_STATE`, `SET_IS_FLYABLE`, `SET_IS_TRANSFERABLE`, `SET_IS_WEATHER_LOCKED` and
  `SET_IS_GAME_TIME_LOCKED` (the prop and the world lock intent),
  `CHANGE_AVATAR_ELEMET` (player-core's check on the current avatar, then `ChangeAvatarElement`),
  `CHANGE_SKILL_DEPOT` (`params[0]` indexes the current avatar's candidate depots; that depot's
  element goes the `CHANGE_AVATAR_ELEMET` way), `LOCK_FORCE` and `UNLOCK_FORCE` (player-core's
  `set_forces`), `LOCK_PLAYER_WORLD_SCENE` and `UNLOCK_PLAYER_WORLD_SCENE` (player-core's
  `lock_scene` and `unlock_scene`, a refusal `FAIL`), `MODIFY_ARANARA_COLLECTION_STATE`
  (type, id and state into `SetAranaraCollection`, needing feature-exploration), and
  `ACTIVE_ACTIVITY_COND_STATE` and `INACTIVE_ACTIVITY_COND_STATE` (activity and cond into
  `SetActivityCondState`, needing feature-activity).
  - [ ] **In-game:** blocked until 7.2's activity cond groups are recovered
    (`docs/agents/079_SERVER_DATA.md`) and main 40011 is startable; then, with activity 2005
    scheduled around now, finish step 4001120 (finish execs on 2005005 and 2005010); an
    `ActivityCondStateChangeNotify` lists both conds met.
  - [ ] **In-game:** once main 73090 is startable (7309001 has no accept row), finish step
    7309002; the Aranara catalog shows Aranara 1 as finished, and after a relog it still does.
  - [ ] **In-game:** finish the step of 70135 that opens map area 152; the map's mist over the
    area clears at once, and the area stays open after a relog.
  - [ ] **In-game:** in Act I's 352, finish the step at the Statue of The Seven; the traveler's
    skill bar shows the Anemo skill and burst, and the attributes page shows Anemo energy.
  - [ ] **In-game:** in 2001, finish step 200102; the traveler's skill bar shows the Anemo skill
    and burst of candidate depot 504.
- `exec/quest.rs`: `ADD_QUEST_PROGRESS` (reaches only quests live when its update runs, as
  official; nothing keeps an earlier increment), `ROLLBACK_QUEST`, `ROLLBACK_PARENT_QUEST`
  (official `tryResetParentQuest`), `UPDATE_PARENT_QUEST_REWARD_INDEX`, the quest var and global var
  execs (`change_global_var` shared with the talk execs), `RANDOM_QUEST_VAR` (max excluded),
  `RANDOM_CLOSED_QUEST_VAR` and the recovered `BATCH_SET_QUEST_VAR` (`,` lists of indexes and
  values, each pair a `SET_QUEST_VAR` with its own notify, the first refusal ending it).
  - [ ] **In-game:** once main 75024 is startable, finish step 7502401 (var 1 -> 1) and step
    7502409; the quest var notify carries var 1 back at 0, and when 7502410 later finishes, step
    7502411 finishes as soon as it starts.
  - [ ] **In-game:** on a pack built with the resource pack's `Inferred` 39805 and 39806 rows,
    take 398 (When the Wind Dies Down) past 39801 and talk to the three people 39802 to 39804
    send you to; after the third talk, 39805 and 39806 finish on their own and 39807's objective
    shows.
- `exec/trial.rs`: `GRANT_TRIAL_AVATAR` (player-core's `trial::grant` for the parent and
  granting sub quest, `params[1]` the force flag, a refusal ending the exec) and
  `REMOVE_TRIAL_AVATAR` (0 skipped), `LOCK_AVATAR_TEAM` (every param an avatar id, player-core's
  `lock_avatar_ids`), `UNLOCK_AVATAR_TEAM` (player-core's `unlock`),
  `GRANT_TRIAL_AVATAR_AND_LOCK_TEAM` and `GRANT_TRIAL_AVATAR_BATCH_AND_LOCK_TEAM` (the granted
  avatars, or the formal ones a grant kept, are the whole lock team; a refused batch grant takes
  the others back), and `clear_ended_trials` (official
  `checkAndClearInvalidTrialAvatar`: a trial avatar stays while its granting step is finished in
  a running main, or unfinished when its begin exec granted it), run with notifies after each
  quest op drain and silently at `Login`.
  - [ ] **In-game:** on an account that owns only the traveler, `quest accept 30602 --force` and
    enter domain 1001 at scene 3 x 2137, z -1172 (`tp 2137 214 -1172 3`); trial Amber (trial
    avatar 1) is in the party. `quest accept 30610 --force`, then `quest finish 30610`; she
    leaves and the party is the traveler alone.
  - [ ] **In-game:** in Act II's 20101, once the step that brings Diluc into the party starts,
    log out and back in; Diluc is still in the party, with the same weapon, until the quest
    removes him.
  - [ ] **In-game:** in 11102, finish step 1110204; the party is Xiao alone, and the party setup
    screen refuses changes until the quest unlocks the team.
  - [ ] **In-game:** in 12026, finish step 1202605; trial avatar 32 alone is the party.
  - [ ] **In-game:** in 306's domain with Amber in the party, log out and back in; you return
    outside with Amber gone from the party, and entering the domain grants her again.
  - [ ] **In-game:** in 306's domain, let the party fall so the domain fails; once outside, Amber
    has left the party, and entering the domain again grants her again.
- `exec/world.rs`: The world intents of `REFRESH_GROUP_SUITE`, `REFRESH_GROUP_SUITE_RANDOM` (an
  even draw), `NOTIFY_GROUP_LUA` (the quest's state picks the event), `ADD_SCENE_TAG`,
  `DEL_SCENE_TAG`, `CHANGE_SCENE_LEVEL_TAG`, `SET_WEATHER_GADGET` and `MODIFY_WEATHER_AREA` (any
  non-zero state opens), `SET_GAME_TIME` (`request_game_time`, shared with the talk exec; a bad
  hour is midnight), `ADD_CUR_AVATAR_ENERGY` (`FillCurAvatarEnergy`),
  `REFRESH_GROUP_MONSTER` (`RefreshGroupMonster`, the group in `params[0]`),
  `REGISTER_DYNAMIC_GROUP` (scene and group lists paired, a dungeon or non-player scene ends
  them), `REGISTER_DYNAMIC_GROUP_ONLY` and `UNREGISTER_DYNAMIC_GROUP` (the first group's scene,
  `params[1]` 1 leaving the group until out of range, a 7.2 third param ignored),
  `REFRESH_WORLD_QUEST_FLOW_GROUP_SUITE`, `OPTIONAL_REVIVAL_TEAM` (`ReviveTeam`, the revival type
  picking the refill).
  - [ ] **In-game:** in main quest 427, reach step 42702; group 133004148 of scene 3 appears as
    the step starts, and leaves once 42705 finishes.
  - [ ] **In-game:** finish quest 73014's step that refreshes group 133303011; the group's
    gadgets change to its suite 4.
  - [ ] **In-game:** in Act I's 353, reach the step that asks for the burst; the burst icon is
    already charged when the step starts.
  - [ ] **In-game:** once main 3028 is startable, finish step 302825 with one party member fallen
    and the others hurt; the fallen one stands up and every field member's HP bar is full.
- `gate.rs`: `Gate`, `HandlerKind`, `BlockReason` with its `BlockReasonKind`, `Startability`,
  `startability`, `each_type`; a main quest is blocked while any type it uses has no handler, or
  needs a plugin this build lacks; a talk the main owns counts its finish execs. The gate holds
  only a main with no live parent: once a parent is live, forced or not, each step answers to its
  own accept conds, as official `canAcceptQuest`.
- `giving.rs`: Quest and gadget givings after official `PlayerGivingComp`: `Givings`, `activate`,
  `activate_gadget` (official `activeGadgetItemGiving`: the record keeps its group and config id,
  clears its materials and the notify carries them; untaken materials refuse a restart; no quest
  accept), `deactivate` (told without the gadget data), pure `check_offer` (exact, group and
  vague group), `ItemGivingReq` in official order (each item line checked for a repeat, then a
  zero count; a gadget record on a quest giving fails; a gadget giving keeps the offer and emits
  `GadgetGivingChanged`), `TakeBackGivingItemReq`, `gadget_items` (`GetGivingItemList`), the
  `ITEM_GIVING_ACTIVED` and `ITEM_GIVING_FINISHED` conds, the `FINISH_ITEM_GIVING` content, the
  `ACTIVE_ITEM_GIVING` and `DEACTIVE_ITEM_GIVING` execs and `GivingRecordNotify`.
  - [ ] **In-game:** hand an NPC the items a giving step asks for; the items leave the bag, the
    step finishes, and after a relog the giving stays done.
  - [ ] **In-game:** blocked on loading group 199001018
    (scene 9, a dynamic group of quest 79024 whose registration the client data lacks); then
    `give 101935 1`, `tp 132 122 -167 9` to its echo conch puzzle and hand the conch to slot
    18001: it leaves the bag and its echo shapes appear. Take it back: the conch returns, the
    shapes vanish, and the slot takes a conch again.
- `handler.rs`: `ACTIVITY`, `CRAFT`, `EXPLORATION`, `GCG` and `TOWER` (the plugin names their handlers
  need), `Needs`, `Provenance`, `Handlers` (the tables a world reads, tests swap them, with
  each kind's needs and provenance) and the sorted table lookup.
- `handlers.rs`: `AddQuestContentProgressReq`, plot types only; `GetParentQuestVideoKeyReq`
  (official `getVideoKeyByParentQuestId`: a running parent's key, 0 when its main has none, -1
  for a parent not running or a main without a row).
  - [ ] **In-game:** in quest 383, reach step 38303 in scene 3 and click the Holy Lyre repair
    page's button once; the page plays its repair, shows its complete button and sends no second
    `AddQuestContentProgressReq`.
  - [ ] **In-game:** on a pack whose `Server/QuestVideoKey.json` holds the key of a main quest's
    encrypted cutscene, accept that quest in session and play up to the cutscene; the gate log
    shows `GetParentQuestVideoKeyReq` (2974) answered by 9768 with the key text, and the cutscene
    plays instead of being skipped or hanging.
- `inference.rs`: Sumeru deduction pages after official `ParentQuest`: `init` opens the
  `defaultUnlock` words on the parent's first accept, `interpret`, `associate` (7.2's associate
  list, the linked partner kept and sent as `associate_word_id`), `submit` (the word's conclusion,
  407 when it has none), the unlock word action, `ParentQuestInferenceDataNotify`, `pages_proto`,
  `clear` on finish, and the three request handlers `on_interpret`, `on_associate`, `on_submit`
  for `handlers.rs` to register.
  - [ ] **In-game:** on a Sumeru deduction page, interpret a clue, link it to its partner and
    submit the unlocked clue; each clue shows interpreted, linked or submitted at once, the
    linked clue reveals the new one, and after a relog the page still shows them.
  - [ ] **In-game:** link a clue that lists two partners, then relog; the page draws the link to
    the partner chosen both times.
- `intent.rs`: `RegisterQuestSceneRange`, `UnregisterQuestSceneRange` and the exec intents
  `RefreshGroupSuite`, `RefreshGroupMonster`, `RegisterDynamicGroup` with `InitSuite`,
  `UnregisterDynamicGroup` with `GroupUnload`, `RefreshWorldQuestFlowSuite`, `NotifyGroupLua`, `SetSceneTag`, `ChangeLevelTag`, `SetWeatherArea`,
  `LockWeather`, `LockGameTime`, `SetGameTime`, `FillCurAvatarEnergy`, `ChangeAvatarElement`,
  `RegisterDailyTaskGroups`, `UnregisterDailyTaskGroups`, `ReviveTeam` with `TeamRefill`,
  `SetAranaraCollection`, `SetActivityCondState` with `CondActive`, and the talk exec's
  `TransferToScenePoint` with `ScenePoint`.
- `lib.rs`: `PLUGIN` (adds player-core), the burst ranks, the `Login` trial cleanup (before the
  quest refresh), refresh and picture repair, the daily reset of `today_finish_count` and the daily task refresh, the level up
  and quest finish rechecks of personal lines and coop chapters, `QuestUpdateQuestVarReq`,
  `AddQuestContentProgressReq`.
- `lifecycle.rs`: Accept (official `canAcceptQuest` and `internalAcceptQuest`, the gate skipped
  for a live parent, a new parent told before its first quest), start (held
  `Unstarted` under the chapter's level; scene ranges, the content refresh and the parent's var
  update), finish (the step's gain items as `QUEST_ITEM`, clipped at their stack limit, before
  its finish execs) and fail with
  post quests and the chapter end, remove (its scene range dropped), parent finish with the
  child states recorded and its profile pictures unlocked (`unlock_finished_pictures` repairs
  them at `Login`), parent fail and cancel that drop the parent, rollback of a rewind step
  (a live target removed and accepted again, begin exec or not, or only its progress reset when
  its accept would be refused),
  `settle` (official `checkAndUpdateState`), every state change as a content event, and the
  `Login` refresh that refreshes contents, clears the last dungeon settles, accepts entrances and children whose conds hold, and
  `start_all` (official `tryStartAllQuest`, at login and on every level-up).
  - [ ] **In-game:** create a fresh account and finish the opening cutscene; the first Archon
    quest is accepted and its objective text appears on the HUD.
  - [x] **In-game:** on a fresh account, after the opening cutscene and the name pick, the quest
    log lists the Prologue's first quest with its objective shown.
  - [ ] **In-game:** on a fresh account, play Prologue Act I from the first quest; each step
    advances to the next through 357's domain (306 to 308 wait on trial avatars).
  - [ ] **In-game:** on an account that does not own Amber, `quest accept 35402 --force`, go to
    scene 3 x 2283, z -1135 (`tp 2283 212 -1135 3`) and finish talk 35404 with Amber (NPC
    1002); her card (item 1021) puts her in the current team as slot 2, so sub quest 35404's
    "switch to Amber" tutorial can be played with her.
  - [ ] **In-game:** below a chapter's required adventure rank, accept its first quest; it waits
    in the quest log unstarted; reach the rank and, with no relog, the quest starts.
  - [ ] **In-game:** fail a quest step that fails its parent; the quest leaves the quest log at
    once, and after a relog it can be accepted again.
  - [ ] **In-game:** in Act I's 357, enter the domain, then relog in the middle of the fight; the
    player spawns outside, 357 stays in the quest log and the domain entry at the Mondstadt
    fountain shows again.
  - [ ] **In-game:** `quest accept 1000501 --force`, then `quest finish 1000501`; 1000502 shows
    in the quest log at once with no second force, and `quest finish 1000502` answers
    `finished quest 1000502`.
  - [ ] **In-game:** `prop player_level 28`, `quest accept 1500501 --force`, `quest finish
    1500501`; 1500502 shows in the quest log with no force; `quest finish 1500502` brings
    1500503 the same way.
  - [ ] **In-game:** finish 370 mid-session; Paimon (NPC 1243) appears for 37102 and her talk
    starts without a relog.
  - [ ] **In-game:** in main 381, enter Hidden Tears (dungeon 10, scene 3 point 40) and quit it
    alone from the pause menu; 38103 fails inside, 381 rolls back to 38101 before the loading
    screen, and back at the ruins 38101's scene plays again and 38102 follows.
  - [ ] **In-game:** in delivery 5006, glide while the no-glide condition is active; the quest
    fails and rolls back (needs a pack whose 4112102 row carries `failCondComb` `LOGIC_OR`).
- `notify.rs`: `quest_proto`, `parent_proto` (with its time vars, accept time and, while it runs, its video key), the `Refreshing` marker that silences every quest
  notify during the `Login` refresh, the list update, delete, finished parent update and cancel
  finished parent notifies, and `notify_all`, the quest login burst (`FinishedParentQuestNotify`,
  `QuestListNotify`, `QuestGlobalVarNotify`, unsent chapters, the tribal chapter list);
  `video_key_text`, the key as the decimal text 7.2 reads.
  - [x] **In-game:** with the first Archon quest accepted, open the quest log; it lists the quest
    with its current step, and still does after a relog.
  - [ ] **In-game:** on a pack whose `Server/QuestVideoKey.json` holds the key of a main quest's
    encrypted cutscene, relog with that quest running and play up to the cutscene; it plays, and
    the gate log shows no `GetParentQuestVideoKeyReq` (2974), the key having come with the login
    `FinishedParentQuestNotify`.
  - [ ] **In-game:** blocked: the 7.2 quest log has no completed tab and no 7.2 screen that lists
    finished world quests is confirmed from the client yet; once one is, `quest accept 1000501
    --force`, `quest finish 1000501`, `quest finish 1000502`, relog and open it; "Old Friends and
    New Knowledge" (main 10005) shows as completed.
- `ops.rs`: `QuestOp` (`Update` queues a content event), `AcceptSource`, `Tell`, `RemoveKind`,
  `QuestOps`, `push` and `push_all` (the trial cleanup once the outermost drain ends, official
  `afterQuestOpProcessed`), `guarded`, `is_queued`, `is_accept_queued`, `is_remove_queued`, the
  official `QuestOperator` queue and guard, with a 2000 op drain cap (official's is 1,000,000).
- `persist.rs`: `QUEST_BOOK`, the `player-quest/quests` entry with each parent's time vars and
  the last dungeon settles (a
  dungeon still unsettled saved as failed, which the next login refresh reads); quests whose row
  vanished are dropped, progress counters are fitted to the row.
  - [ ] **In-game:** on a quest step that fails when its domain fails (Act I's temple steps once
    trial avatars exist), log out inside the domain and log back in; the step fails and rolls
    back instead of staying stuck.
- `persist_tasks.rs`: `TALKS` (`player-quest/talks`, also seeding `CondMeet` and `Bargains`),
  `GIVINGS` (`player-quest/givings`, a giving the pack lacks dropped), `DAILY_TASKS`
  (`player-quest/daily-tasks` with the encounter points, the sure and possible pools and the
  cycle counts, a task the pack lacks dropped),
  `RAND_TASKS` (`player-quest/rand-tasks`), `PERSONAL_LINES` (`player-quest/personal-lines`,
  also seeding the locked set) and `COOP` (`player-quest/coop`).
- `personal_line.rs`: Personal lines after official `PlayerPersonalLineComp`: `PersonalLines`,
  `check_unlockable` (start time 8006, chapter level 8005, then, for a line with a start quest,
  pre quests 8007 with the lowest-level chapter under the level limit), `unlock` (open state 57,
  one story key, `PersonalLineUnlocked`), `redeem` (8003, the key cap), the rewarded commission
  counter and prop 10041, `all_data` (repairs lines whose start quest was accepted), `refresh`
  (official's locked set: `PersonalLineNewUnlockNotify` names only lines refused before), the
  `PERSONAL_LINE_UNLOCK` cond and the three request handlers.
  - [ ] **In-game:** open the story quest page with a story key; locked stories show their level
    or quest, and unlocking one spends the key and accepts its first quest. Needs the resource
    pack's `PERSONAL_LINE_UNLOCK` accept row for the line's `startQuestId` (Albedo's 1104001 for
    line 9): without one the main is blocked `NoAcceptData` and the key is spent for nothing.
  - [ ] **In-game:** blocked until the 7.2 client maps `RedeemLegendaryKeyReq`; then eight
    rewarded commissions redeem a story key.
- `proto.rs`: Generated `open_shen.player_quest` messages and the lock test.
- `rand_task.rs`: `RandTasks`, `reward_num` and `record_reward` (official `getRewardNum` and
  `updateRewardNum`, reset by the daily boundary); spawning and the reward cap are not built.
- `reads.rs`: `WorldReads`, the location, level tag, gadget state, game clock, group scene,
  group position, current avatar on scene, group reach, current dungeon, dummy point, own world, city level,
  reputation request, Aranara state, activity cond, activity schedule, activity quest content,
  learned recipe, current vehicle and Invokation exp overflow reads the seam installs.
- `rename.rs`: `QuestRenameAvatarReq` (official `onQuestRenameAvatarReq`: `check` refuses in
  `checkQuestAvatarRename`'s order, `is_check` only checks, the response echoes the untrimmed
  name, the quest moves before `AvatarRenameInfoNotify`) and `AVATAR_RENAME_COMPLETE` on
  `params[0]`, refreshed from player-core's renames; no remote word filter, no audit.
  - [ ] **In-game:** once `quest-report` lists main 3032 startable, reach step 303202 and enter a
    name on the Wanderer's naming screen; the step finishes and the character list shows the
    Wanderer under that name, still after a relog.
  - [ ] **In-game:** on the same screen, enter a name the inappropriate name list holds for rename
    1; the screen refuses it and the step stays open.
- `report.rs`: `QuestReport`, `report` (the gate over every main quest row, a main counted once
  per reason kind, startable mains running recovered handlers), `report_live` (plus the process's
  failed execs from `QuestExecFailures`), `render_text`, `render_json`, `render_main_json` (one
  main's startability), `describe`.
  - [ ] **In-game:** start a quest that `quest-report` lists as blocked with a GM command; the
    command answers refused and the quest log is unchanged.
- `reward.rs`: `grant`, official `ParentQuest::finish`'s reward: the main's
  `rewardIdList[reward_index]` through player-core's grant as `QUEST_REWARD`, after the finished
  parent update.
  - [ ] **In-game:** finish a whole short quest; the completion banner shows and the reward items
    appear in the bag.
- `state.rs`: `QuestState`, `ParentQuestState`, `ChapterState`, `QuestBook`, `SubQuest`,
  `ParentQuest` (the 7.2 client's 40 quest vars, the time vars, the unlocked deduction words and
  conclusions), `WordState`, `Done`, `Chapter`, `Notified`, `DungeonSettle`.
- `talk.rs`: Talks after official `PlayerTalkComp`: `TalkBook` (saved talks, first-met NPC ids,
  the running talk), `on_talk` (finish execs in data order, then the `COMPLETE_TALK` accepts and
  contents and `TalkFinished`), the `TALK_EXECS` table (quest and global vars, `SAVE_TALK_ID`,
  and `NOTIFY_GROUP_LUA`, `SET_GAME_TIME` and `TRANS_SCENE_DUMMY_POINT`, a named dummy point or
  a 7.2 placed one in the player's own world, as world intents), `NpcTalkReq` (no scene `FAIL`,
  the current avatar off it 103), the `COMPLETE_TALK` cond and contents, and the burst's
  `MetNpcIdListNotify` and `FinishedTalkIdListNotify`.
  - [ ] **In-game:** finish a talk whose finish execs notify a group (the 7.2 data has 38) or set
    the game time; the group's quest gadgets change, or the sky jumps to the new hour.
  - [ ] **In-game:** with a quest step that waits on an NPC talk, talk to the NPC; the dialogue
    plays to its end and the objective moves to the next step.
  - [ ] **In-game:** `quest accept 1000308 --force` and `quest finish 1000308` (unlocks scene
    3 point 1766), enter domain 1277 (scene 20299) at that door, x 1745, z 465
    (`tp 1744 277 464 3`), then
    `quest accept 1000312 --force` and `tp 1637 202 9716 20299`; finish talk 1000312 with the
    NPCs there. Its `TRANS_SCENE_DUMMY_POINT` exec plays a loading screen and the avatar stands
    in scene 3 near x 1748, z 474, facing west.
- `testing.rs`: Test-only `Harness` over a hand-built quest pack with test cond and exec handlers
  and the built content table, two trial avatar rows and a step whose begin exec grants one, a
  step accepted by the Lua notify key `42`, a city level, an Aranara and a schedule end step, a
  rewind entrance with a step whose fail exec rolls back to it, 70 parallel entrances on one
  quest's finish, a take-back gadget giving, quest 398's progress counter shape (a counter live
  before its three producers, one accepted after them), stand-in feature-activity and
  feature-exploration plugins for the gate, the world intents and gadget giving changes it logs,
  main 356's glider shape (a middle step setting the glider flag, a last step ending the parent),
  and `run_exec`.
- `time_var.rs`: Quest time vars after official `ParentQuest`: `INIT_TIME_VAR` (keys 0 to 9,
  now in seconds), `CLEAR_TIME_VAR` (another parent's too), `QuestUpdateQuestTimeVarNotify`, the
  `TIME_VAR_GT_EQ` (hours) and `TIME_VAR_PASS_DAY` (reset days) conds and contents, and the
  300 s check timer that moves the contents and runs the accepts, started by the exec or at login
  with a first check at once.
- `tribal.rs`: Tribal Chronicles, post-3.4 and assumed (058): `TribalChapterDataNotify` in the
  quest burst and `TribalChapterUpdateNotify` on a chapter change, one entry per
  `TribalQuestChapterExcelConfigData` row; a begun chapter is `UNLOCK`, an ended one `FINISH`,
  any other is left out.
  - [x] **In-game:** run `prop player_level 28`, `quest accept 1500501 --force`,
    `quest finish 1500501`, `quest finish 1500502`, `quest finish 1500503`, relog, open Quests >
    Story Quests > Tribal Chronicles; the chapter "Those Searching for the Mysterious Island" is
    listed as finished.
- `trigger.rs`: `QuestTrigger` (skills, dungeon entry and settles, a tower level passed, seal
  battle ends, widget uses, vehicle boardings, captures, caught fish, card game settles, exp overflows and activity trigger counts too), `Entered` (the own home world as well), `trigger`
  (a dungeon settle recorded first; dungeon entry marks the run unsettled, a settle or another
  scene clears it; any scene entry re-checks `PRESENT_AT_SPECIFIC_SCENE` accepts; a city level
  re-checks `CITY_LEVEL_EQUAL_GREATER` accepts before its content update, an Aranara state only
  `ARANARA_COLLECTION_STATE_EQ` accepts, a climate area change only `CUR_CLIMATE` accepts, an activity settle only `ACTIVITY_END` accepts, an exp overflow only `GCG_EXP_OVERFLOW`
  accepts), `lua_notify` (official `onLuaNotifyQuest`:
  the content update, then the `LUA_NOTIFY` accepts while the key is held as a number),
  `finish_plot` (the client's `FINISH_PLOT` report, for a server stand-in), `accept_by_cond` (official `tryAcceptQuestByCond`), `quest_var_changed`
  (official `onQuestVarUpdate`; both skip a quest with an accept queued, or live with no `Remove`
  queued), and the player-core events turned into accepts and content events.
- `vars.rs`: `write_quest_vars` (one sequence bump per call), `quest_var`, `parent_var`,
  `quest_global_var`, `set_global_var` (a key with a row re-runs its accepts and contents), the
  var notifies and `QuestUpdateQuestVarReq` (no bump, no notify); every write runs
  `quest_var_changed`.
  - [ ] **In-game:** play a main quest whose data writes a quest var at index 5 or above; the
    write lands, the client's quest var notify carries it and the step it gates advances.
