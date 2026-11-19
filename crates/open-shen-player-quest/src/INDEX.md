# Index of `src/`

Sources of `open-shen-player-quest`. Quest state changes only inside an op drain.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `api.rs`: `accept`, `force_accept` with `Gate`, `force_finish`, `force_fail`, `cancel_parent`,
  `rollback_parent`, `check_state`, `state`, `parent_state`, `is_quest_finished`, and the
  player-core evaluators for `QuestFinished` and `MainQuestFinished`.
- `bargain.rs`: Bargains after official `Bargain`, runtime only: `Bargains`, `start` (expected price
  and mood drawn from the row, `BargainStartNotify`), `stop`, pure `offer` (official `offerPrice`),
  `BargainOfferPriceReq` (404, 405, the item paid on a win, content `BARGAIN_SUCC` or
  `BARGAIN_FAIL`, `BargainFinished`), `GetBargainDataReq`, `GetAllActivatedBargainDataReq`, and the
  `START_BARGAIN` and `STOP_BARGAIN` execs.
  - [ ] **In-game:** blocked until the maintainer-supplied 7.2 version dump maps
    `BargainOfferPriceReq`; then haggle in a bargain quest, offer under and then at the asked
    price; the mood drops on the low offer and the deal closes the quest step on the fair one.
- `chapter.rs`: `set_state` (official `setChapterStateByParentQuestId`, a backward move warns),
  `chapter_of`, `begun_by_main`, `begun_by_quest`, `can_start_parent` (the chapter's level gate),
  `notify_unsent` (begun chapters only) and `ChapterStateNotify`, sent once per state.
  - [ ] **In-game:** log in with an account that finished a whole chapter, open the quest log;
    the chapter card shows the chapter as done.
- `cond.rs`: `CondHandler`, `CondCx`, the official 3.4 `CONDS` table, `cond_handler`, `eval_conds`
  (an unknown or unsupported cond is false).
- `cond/items.rs`: `PACK_HAVE_ITEM`, `ITEM_NUM_LESS_THAN`, `HISTORY_GOT_ANY_ITEM`.
- `cond/player.rs`: `PLAYER_LEVEL_EQUAL_GREATER`, `OPEN_STATE_EQUAL`, `PLAYER_CHOOSE_MALE` (the
  born avatar), `SCENE_LEVEL_TAG_EQ` through `WorldReads`.
- `cond/state.rs`: `STATE_EQUAL`, `STATE_NOT_EQUAL` (a quest never accepted reads `None`).
- `cond/vars.rs`: `QUEST_VAR_*` on the accepting quest's parent, `QUEST_GLOBAL_VAR_*`.
- `cond_meet.rs`: Official `updateServerCondMeetStatus`: `CondMeet`, the quests only a talk holds
  back, checked by the last queued `QuestOp::CondMeet` after the cond, quest var and post quest
  accepts and at login, `ServerCondMeetQuestListUpdateNotify` deltas and the whole set in the
  quest burst.
  - [ ] **In-game:** with a quest that a talk accepts and whose other conds hold, walk up to its
    NPC; the NPC offers the quest's talk, and finishing the talk accepts the quest.
- `content.rs`: `ContentHandler` (update and refresh), `ContentCx`, `Step`, `ContentEvent`, the
  official 3.4 `CONTENTS` table, `apply_update` (official `internalUpdateQuestContentProgress`:
  guests and single-mode quests in multiplayer skipped, no cap, notify before the finish check)
  and `refresh_quest` (official `refreshProgress`, on start and at login).
  - [ ] **In-game:** accept the first Archon quest on a fresh account and advance one talk step;
    the objective moves to the next step.
- `content/client.rs`: `FINISH_PLOT`, `NOT_FINISH_PLOT`.
- `content/group.rs`: `GADGET_STATE_CHANGE` (its state in `param_str`), `TRIGGER_FIRE` (the
  `TriggerExcelConfigData` id),
  `CLEAR_GROUP_MONSTER`, `MONSTER_DIE`, `KILL_MONSTER`, `DESTROY_GADGET` (the gadget id),
  `LUA_NOTIFY` (its `param_str` key).
  - [ ] **In-game:** enter a quest's target region; the objective ticks.
  - [ ] **In-game:** on a quest step that asks to destroy a gadget, break it; the objective ticks.
  - [ ] **In-game:** reach a quest step finished by a group script (`LUA_NOTIFY`), do the
    scripted action; the step completes and the next objective shows.
- `content/items.rs`: `OBTAIN_ITEM` (the held count), `ITEM_LESS_THAN`, `OBTAIN_VARIOUS_ITEM`
  (its `param_str` list),
  `USE_ITEM`.
- `content/player.rs`: `PLAYER_LEVEL_UP`, `NICK_NAME`, `TEAM_DEAD`, `UNLOCK_TRANS_POINT`,
  `UNLOCK_AREA`.
- `content/quest.rs`: `QUEST_STATE_EQUAL`, `QUEST_STATE_NOT_EQUAL`, `QUEST_VAR_*`,
  `QUEST_GLOBAL_VAR_*`, `ADD_QUEST_PROGRESS` (its exec's count on the matching id).
- `content/scene.rs`: `LEAVE_SCENE`, `LEAVE_SCENE_RANGE` with `scene_range` (the centre the 7.2
  `param_str` carries), `ENTER_MY_WORLD`, `ENTER_MY_WORLD_SCENE`, `ENTER_ROOM`,
  `ANY_MANUAL_TRANSPORT`, `SCENE_LEVEL_TAG_EQ`, `GAME_TIME_TICK` (official
  `isGameTimeTickParamMatch`).
  - [ ] **In-game:** leave the area of a quest that fails when you walk away; the quest fails and
    rolls back to its checkpoint marker.
- `error.rs`: `QuestError` and its retcode.
- `event.rs`: `QuestStateChanged`, `ParentQuestStateChanged`, `QuestGlobalVarChanged`,
  `ChapterStateChanged`, `TalkFinished`, `ItemGivingFinished`, `BargainFinished`.
- `exec.rs`: `ExecHandler`, `ExecCx`, `ExecError`, `ExecParams` (official `strVecToNum` and
  `splitToList`), the official 3.4 `EXECS` table, `exec_handler`, `run_execs` (data order, a
  failing or unsupported exec is skipped), `QuestExecFailures` and the
  `open_shen_game_quest_exec_failures_total` counter.
- `exec/items.rs`: `DEL_PACK_ITEM`, `DEL_PACK_ITEM_BATCH`, `DEL_ALL_SPECIFIC_PACK_ITEM`, each
  capped at the held material count, paid as `QUEST_ACTION`.
  - [ ] **In-game:** finish a quest step that takes a quest item; the item leaves the bag.
- `exec/player.rs`: `UNLOCK_POINT`, `UNLOCK_AREA`, `SET_OPEN_STATE`, `SET_IS_FLYABLE`,
  `SET_IS_TRANSFERABLE`, `SET_IS_WEATHER_LOCKED` and `SET_IS_GAME_TIME_LOCKED` (the prop and the
  world lock intent).
- `exec/quest.rs`: `ADD_QUEST_PROGRESS`, `ROLLBACK_QUEST`, `ROLLBACK_PARENT_QUEST` (official
  `tryResetParentQuest`), `UPDATE_PARENT_QUEST_REWARD_INDEX`, the quest var and global var
  execs (`change_global_var` shared with the talk execs), `RANDOM_QUEST_VAR` (max excluded) and
  `RANDOM_CLOSED_QUEST_VAR`.
- `exec/world.rs`: The world intents of `REFRESH_GROUP_SUITE`, `REFRESH_GROUP_SUITE_RANDOM` (an
  even draw), `NOTIFY_GROUP_LUA` (the quest's state picks the event), `ADD_SCENE_TAG`,
  `DEL_SCENE_TAG`, `CHANGE_SCENE_LEVEL_TAG`, `SET_WEATHER_GADGET` and `MODIFY_WEATHER_AREA` (any
  non-zero state opens), `SET_GAME_TIME` (`request_game_time`, shared with the talk exec; a bad
  hour is midnight).
- `gate.rs`: `Gate`, `HandlerKind`, `BlockReason` with its `BlockReasonKind`, `Startability`,
  `startability`, `each_type`; a main quest is blocked while any type it uses has no handler, or
  needs a plugin this build lacks, or a `LEAVE_SCENE_RANGE` names a dummy point; a talk the main
  owns counts its finish execs.
- `giving.rs`: Quest givings after official `PlayerGivingComp`: `Givings`, `activate`,
  `deactivate`, pure `check_offer` (exact, group and vague group), `ItemGivingReq` in official
  order (each item line checked for a repeat, then a zero count), the `ITEM_GIVING_ACTIVED` and
  `ITEM_GIVING_FINISHED` conds, the `FINISH_ITEM_GIVING` content, the `ACTIVE_ITEM_GIVING` and
  `DEACTIVE_ITEM_GIVING` execs and `GivingRecordNotify`.
  - [ ] **In-game:** blocked until the maintainer-supplied 7.2 version dump maps
    `ItemGivingReq`; then hand an NPC the items a giving step asks for; the items leave the bag,
    the step finishes, and after a relog the giving stays done.
- `handler.rs`: `Needs`, `Provenance`, `Handlers` (the tables a world reads, tests swap them, with
  each kind's needs and provenance) and the sorted table lookup.
- `handlers.rs`: `AddQuestContentProgressReq`, plot types only.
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
  `RefreshGroupSuite`, `NotifyGroupLua`, `SetSceneTag`, `ChangeLevelTag`, `SetWeatherArea`,
  `LockWeather`, `LockGameTime`, `SetGameTime`.
- `lib.rs`: `PLUGIN` (adds player-core), the burst ranks, the `Login` refresh, the daily reset of
  `today_finish_count`, `QuestUpdateQuestVarReq`, `AddQuestContentProgressReq`.
- `lifecycle.rs`: Accept (official `canAcceptQuest` and `internalAcceptQuest`), start (held
  `Unstarted` under the chapter's level; scene ranges, the content refresh and the parent's var
  update), finish and fail with post quests and the chapter end, remove (its scene range dropped), parent finish with the
  child states recorded, parent fail and cancel that drop the parent, rollback of a rewind step,
  `settle` (official `checkAndUpdateState`), every state change as a content event, and the
  `Login` refresh that refreshes contents, accepts entrances and children whose conds hold, and
  `start_all` (official `tryStartAllQuest`, at login and on every level-up).
  - [ ] **In-game:** create a fresh account and finish the opening cutscene; the first Archon
    quest is accepted and its objective text appears on the HUD.
  - [ ] **In-game:** below a chapter's required adventure rank, accept its first quest; it waits
    in the quest log unstarted; reach the rank and, with no relog, the quest starts.
  - [ ] **In-game:** fail a quest step that fails its parent; the quest leaves the quest log at
    once, and after a relog it can be accepted again.
- `notify.rs`: `quest_proto`, `parent_proto`, the `Refreshing` marker that silences every quest
  notify during the `Login` refresh, the list update, delete, finished parent update and cancel
  finished parent notifies, and `notify_all`, the quest login burst (`FinishedParentQuestNotify`,
  `QuestListNotify`, `QuestGlobalVarNotify`, unsent chapters).
  - [ ] **In-game:** with the first Archon quest accepted, open the quest log; it lists the quest
    with its current step, and still does after a relog.
  - [ ] **In-game:** finish a short quest, relog and open the quest log; it sits under the
    completed tab.
- `ops.rs`: `QuestOp` (`Update` queues a content event), `AcceptSource`, `Tell`, `RemoveKind`,
  `QuestOps`, `push` and `push_all`, `is_queued`, the official `QuestOperator` queue and guard
  with its 2000 op drain cap.
- `persist.rs`: `QUEST_BOOK`, the `player-quest/quests` entry; quests whose row vanished are
  dropped, progress counters are fitted to the row.
- `persist_tasks.rs`: `TALKS` (`player-quest/talks`, also seeding `CondMeet` and `Bargains`) and
  `GIVINGS` (`player-quest/givings`, a giving the pack lacks dropped).
- `proto.rs`: Generated `open_shen.player_quest` messages and the lock test.
- `reads.rs`: `WorldReads`, the location, level tag, gadget state, game clock, group scene,
  current avatar on scene and group reach reads the seam installs.
- `report.rs`: `QuestReport`, `report` (the gate over every main quest row, a main counted once
  per reason kind, startable mains running recovered handlers), `render_text`, `render_json`,
  `render_main_json` (one main's startability), `describe`.
  - [ ] **In-game:** start a quest that `quest-report` lists as blocked with a GM command; the
    command answers refused and the quest log is unchanged.
- `reward.rs`: `grant`, official `ParentQuest::finish`'s reward: the main's
  `rewardIdList[reward_index]` through player-core's grant as `QUEST_REWARD`, after the finished
  parent update.
  - [ ] **In-game:** finish a whole short quest; the completion banner shows and the reward items
    appear in the bag.
- `state.rs`: `QuestState`, `ParentQuestState`, `ChapterState`, `QuestBook`, `SubQuest`,
  `ParentQuest` (five quest vars, the unlocked deduction words and conclusions), `WordState`,
  `Done`, `Chapter`, `Notified`.
- `talk.rs`: Talks after official `PlayerTalkComp`: `TalkBook` (saved talks, first-met NPC ids,
  the running talk), `on_talk` (finish execs in data order, then the `COMPLETE_TALK` accepts and
  contents and `TalkFinished`), the `TALK_EXECS` table (quest and global vars, `SAVE_TALK_ID`,
  and `NOTIFY_GROUP_LUA` and `SET_GAME_TIME` as world intents), `NpcTalkReq` (no scene `FAIL`,
  the current avatar off it 103), the `COMPLETE_TALK` cond and contents, and the burst's
  `MetNpcIdListNotify` and `FinishedTalkIdListNotify`.
  - [ ] **In-game:** finish a talk whose finish execs notify a group (the 7.2 data has 38) or set
    the game time; the group's quest gadgets change, or the sky jumps to the new hour.
  - [ ] **In-game:** with a quest step that waits on an NPC talk, talk to the NPC; the dialogue
    plays to its end and the objective moves to the next step.
- `testing.rs`: Test-only `Harness` over a hand-built quest pack with test cond and exec handlers
  and the built content table, the world intents it logs, and `run_exec`.
- `trigger.rs`: `QuestTrigger`, `Entered`, `trigger`, `lua_notify` (official `onLuaNotifyQuest`'s
  content update), `accept_by_cond` (official `tryAcceptQuestByCond`), `quest_var_changed`
  (official `onQuestVarUpdate`), and the player-core events turned into accepts and content events.
- `vars.rs`: `write_quest_vars` (one sequence bump per call), `quest_var`, `parent_var`,
  `quest_global_var`, `set_global_var` (a key with a row re-runs its accepts and contents), the
  var notifies and `QuestUpdateQuestVarReq` (no bump, no notify); every write runs
  `quest_var_changed`.
