# Index of `src/`

Sources of `open-shen-player-quest`. Quest state changes only inside an op drain.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `api.rs`: `accept`, `force_accept` with `Gate`, `force_finish`, `force_fail`, `cancel_parent`,
  `rollback_parent`, `check_state`, `state`, `parent_state`, `is_quest_finished`, and the
  player-core evaluators for `QuestFinished` and `MainQuestFinished`.
- `chapter.rs`: `set_state` (official `setChapterStateByParentQuestId`, a backward move warns),
  `chapter_of`, `begun_by_main`, `begun_by_quest`, `can_start_parent` (the chapter's level gate),
  `notify_unsent` (begun chapters only) and `ChapterStateNotify`, sent once per state.
  - [ ] **In-game:** log in with an account that finished a whole chapter, open the quest log;
    the chapter card shows the chapter as done.
- `cond.rs`: `CondHandler`, `CondCx`, the empty `CONDS` table, `cond_handler`, `eval_conds`
  (an unknown or unsupported cond is false).
- `content.rs`: `ContentHandler`, the empty `CONTENTS` table, `content_handler`.
- `error.rs`: `QuestError` and its retcode.
- `event.rs`: `QuestStateChanged`, `ParentQuestStateChanged`, `QuestGlobalVarChanged`,
  `ChapterStateChanged`.
- `exec.rs`: `ExecHandler`, `ExecCx`, `ExecError`, the empty `EXECS` table, `exec_handler`,
  `run_execs` (data order, a failing or unsupported exec is skipped).
- `gate.rs`: `Gate`, `HandlerKind`, `BlockReason` with its `BlockReasonKind`, `Startability`,
  `startability`, `each_type`; a main quest is blocked while any type it uses has no handler, or
  needs a plugin this build lacks.
- `handler.rs`: `Needs`, `Provenance`, `Handlers` (the tables a world reads, tests swap them, with
  each kind's needs and provenance) and the sorted table lookup.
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
- `lib.rs`: `PLUGIN` (adds player-core), the burst rank, the `Login` refresh, the daily reset of
  `today_finish_count`, the level-up start pass, `QuestUpdateQuestVarReq`.
- `lifecycle.rs`: Accept (official `canAcceptQuest` and `internalAcceptQuest`), start (held
  `Unstarted` under the chapter's level), finish and fail with post quests and the chapter end,
  remove, parent finish with the child states recorded, parent fail and cancel that drop the
  parent, rollback of a rewind step, `settle` (official `checkAndUpdateState`), and the `Login`
  refresh that accepts entrances and children whose conds hold, and `start_all` (official
  `tryStartAllQuest`, at login and on every level-up).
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
- `ops.rs`: `QuestOp`, `AcceptSource`, `Tell`, `RemoveKind`, `QuestOps`, `push` and `push_all`,
  the official `QuestOperator` queue and guard with its 2000 op drain cap.
- `persist.rs`: `QUEST_BOOK`, the `player-quest/quests` entry; quests whose row vanished are
  dropped, progress counters are fitted to the row.
- `proto.rs`: Generated `open_shen.player_quest` messages and the lock test.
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
- `testing.rs`: Test-only `Harness` over a hand-built quest pack with test cond, content and
  exec handlers.
- `vars.rs`: `write_quest_vars` (one sequence bump per call), `quest_var`, `quest_global_var`,
  `set_global_var`, the var notifies and `QuestUpdateQuestVarReq` (no bump, no notify).
