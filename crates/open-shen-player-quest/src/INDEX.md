# Index of `src/`

Sources of `open-shen-player-quest`. Quest state changes only inside an op drain.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `api.rs`: `accept`, `force_accept` with `Gate`, `force_finish`, `force_fail`, `cancel_parent`,
  `rollback_parent`, `check_state`, `state`, `parent_state`, `is_quest_finished`, and the
  player-core evaluators for `QuestFinished` and `MainQuestFinished`.
- `chapter.rs`: `set_state` (forward only, official `setChapterStateByParentQuestId`),
  `begin_state` (the chapter's level gate), `notify_unsent` and `ChapterStateNotify`; the
  `Refreshing` marker holds notifies back during the `Login` refresh.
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
- `gate.rs`: `Gate`, `HandlerKind`, `BlockReason`, `Startability`, `startability`; a main quest is
  blocked while any type it uses has no handler, or needs a plugin this build lacks.
- `handler.rs`: `Needs`, `Provenance`, `Handlers` (the tables a world reads, tests swap them) and
  the sorted table lookup.
- `lib.rs`: `PLUGIN` (adds player-core), the burst rank, the `Login` refresh, the daily reset of
  `today_finish_count`, `QuestUpdateQuestVarReq`.
- `lifecycle.rs`: Accept (official `canAcceptQuest` and `internalAcceptQuest`), start, finish
  and fail with post quests and the chapter end, remove, parent finish, fail and cancel with the
  child states recorded, rollback, `settle` (official `checkAndUpdateState`), and the `Login`
  refresh that accepts every quest whose conds hold.
  - [ ] **In-game:** create a fresh account and finish the opening cutscene; the first Archon
    quest is accepted and its objective text appears on the HUD.
- `notify.rs`: `quest_proto`, `parent_proto`, the list update, delete and finished parent
  update notifies, and `notify_all`, the quest login burst (`FinishedParentQuestNotify`,
  `QuestListNotify`, `QuestGlobalVarNotify`, unsent chapters).
  - [ ] **In-game:** with the first Archon quest accepted, open the quest log; it lists the quest
    with its current step, and still does after a relog.
  - [ ] **In-game:** finish a short quest, relog and open the quest log; it sits under the
    completed tab.
- `ops.rs`: `QuestOp`, `AcceptSource`, `QuestOps` and `push`, the official `QuestOperator` queue
  with its 2000 op drain cap.
- `persist.rs`: `QUEST_BOOK`, the `player-quest/quests` entry; quests whose row vanished are
  dropped, progress counters are fitted to the row.
- `proto.rs`: Generated `open_shen.player_quest` messages and the lock test.
- `state.rs`: `QuestState`, `ParentQuestState`, `ChapterState`, `QuestBook`, `SubQuest`,
  `ParentQuest` (five quest vars), `Chapter`, `Notified`.
- `testing.rs`: Test-only `Harness` over a hand-built quest pack with test cond, content and
  exec handlers.
- `vars.rs`: `write_quest_vars` (one sequence bump per call), `quest_var`, `quest_global_var`,
  `set_global_var`, the var notifies and `QuestUpdateQuestVarReq` (no bump, no notify).
