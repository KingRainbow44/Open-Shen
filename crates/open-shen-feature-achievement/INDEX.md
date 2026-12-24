# Index of `open-shen-feature-achievement/`

Achievements and the Archive (plan 067): a player-watcher per achievement, achievement and goal
rewards, codex unlocks, kill counts, viewed marks and the login notifies.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.feature_achievement`.
- `proto/save.proto`: Save messages `AchievementsCompBin`, `AchievementBin`, `CodexCompBin`,
  `CodexTypeBin`; pinned by `proto/schema.lock`.
- `src/achievement/claim.rs`: `TakeAchievementRewardReq` and `TakeAchievementGoalRewardReq`,
  granted per id with a refused bag check ending the loop, `goal_complete`, item lists merged as
  official `getMergedItemParamVec`.
- `src/achievement/mod.rs`: Achievement module list.
- `src/achievement/state.rs`: `Achievements` (entries and taken goals), `AchievementId`, `GoalId`,
  `Status`, `Entry`, `finished_count`.
- `src/achievement/watch.rs`: `StageWatchers` (a stage chain on one trigger shares its root's
  watcher), the watchers added on spawn, finishing on `WatcherProgressed`,
  `AchievementUpdateNotify`, `AchievementAllDataNotify` (login rank 3400), `status_code` (the
  wire status, unfinished with no entry) and `AchievementMoved` (a finish or reward claim, for
  the quests).
- `src/codex/handlers.rs`: `QueryCodexMonsterBeKilledNumReq`, `ViewCodexReq` (newly viewed
  tutorials are read and their push tips rewarded together, official
  `tryReadPushTipsAndTakeReward`; the recent tutorials list, official
  `updateRecentViewedPushtips`, capped at `CONST_VALUE_CODEX_GUIDE_PAPAM` slot 1),
  `SetCodexPushtipsReadReq`, `CodexDataFullNotify` (login rank 3500, the recent list newest first).
- `src/codex/index.rs`: `CodexIndex`, the live codex rows keyed by what unlocks them, and each
  tutorial entry's push tip and back, and its push tip group (`with_push_tip_groups`); a kill
  goes through the monster row's `describeId`, an artifact through its set and rank, and `suit_complete` is official `isReliquarySuitActive`.
- `src/codex/mod.rs`: Codex module list.
- `src/codex/record.rs`: `record` (the producers' entry point), `CodexDataUpdateNotify`, kill,
  fish catch and capture counts, weapon max promote, the spawn backfill (finished quests, held materials), official
  data fix 208001 run once per codex on spawn (`fix_data`: a viewed tutorial whose tip is unpaid goes
  back to unviewed) and the item, weapon, quest, push tip and seen monster (`MonsterSeen`) hooks; book reads from `ItemUsed`
  (the claimed `ITEM_USE_UNLOCK_CODEX`), artifact entries once `ItemHistory` completes the set;
  a new animal entry reports `TRIGGER_UNLOCK_SPECIFIC_ANIMAL_CODEX` with its count type code.
- `src/codex/state.rs`: `Codex` and `TypeData`: unlocked and viewed ids per type, kill and
  capture counts, weapon max promote, the last read push tip, the recent tutorials (`view_push_tip`, one per push
  tip group), the last official data fix run.
- `src/codex/types.rs`: `CodexType` (the client's 1 to 8) and `CodexInput` (`BookRead` names the
  books entry, not the item).
- `src/lib.rs`: `PLUGIN` (`feature-achievement`, adds player-watcher), the login ranks and
  `send_to`.
- `src/proto.rs`: The generated save messages and the schema lock test.
- `src/save.rs`: The `feature-achievement/achievements` and `feature-achievement/codex` save
  parts; codex ids the pack no longer knows are dropped on load.
- `src/testing.rs`: Test-only achievement and codex tables, a book and rollable artifacts, and
  `Harness` over a hand-built pack, optionally restored from a save that may carry player-quest's
  quest book; `save` snapshots it.
- `tests/pack.rs`: Skipped unless `OPEN_SHEN_TEST_PACK` names a pack: the 7.2 codex index sizes
  per type, the Living Beings entries of a slime, an Invoker Archdeacon and a crane, and the
  slots a five-slot and a circlet-only artifact set need, and the seven grouped tutorials sharing
  one recent slot under a limit of 5.
