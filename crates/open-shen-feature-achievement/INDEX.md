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
  - [x] **In-game:** claim a finished achievement; the primogems arrive and the entry shows the
    claimed mark; relog and it stays claimed.
  - [ ] **In-game:** complete every achievement of a small category and claim the category
    reward; the reward arrives and the category shows claimed.
- `src/achievement/state.rs`: `Achievements` (entries and taken goals), `AchievementId`, `GoalId`,
  `Status`, `Entry`.
- `src/achievement/watch.rs`: `StageWatchers` (a stage chain on one trigger shares its root's
  watcher), the watchers added on spawn, finishing on `WatcherProgressed`,
  `AchievementUpdateNotify`, `AchievementAllDataNotify` (login rank 3400).
  - [x] **In-game:** log in fresh and open the Achievements menu; every category lists with its
    count and nothing shows finished.
  - [x] **In-game:** on an account that never ran `unlockmap`, note achievement 80031's count
    (Mondstadt waypoints, of 23) in the achievements menu, run `tp 2381 230 37 3` and step onto
    waypoint 34 (scene 3, x 2376, z 35) until it activates; 80031 shows one more.
  - [x] **In-game:** after that, run `unlockmap`; achievement 80031 pops up as finished at 23.
  - [x] **In-game:** obtain 100 of material 101301 (console); achievement 81056 pops up as
    finished and the next stage, 81057, shows 100 towards its 600 in the achievements menu.
  - [x] **In-game:** after that, log out and back in; no 81056 popup shows again and 81057
    still shows 100 towards its 600.
- `src/codex/handlers.rs`: `QueryCodexMonsterBeKilledNumReq`, `ViewCodexReq` (newly viewed
  tutorials are read and their push tips rewarded together, official
  `tryReadPushTipsAndTakeReward`; the recent tutorials list, official
  `updateRecentViewedPushtips`, capped at `CONST_VALUE_CODEX_GUIDE_PAPAM` slot 1),
  `SetCodexPushtipsReadReq`, `CodexDataFullNotify` (login rank 3500, the recent list newest first).
  - [ ] **In-game:** with at least one tutorial still unviewed, open tutorials A and then B in
    Archive > Tutorials, relog and open the page; its first group lists the unviewed tutorials,
    then B, then A.
  - [x] **In-game:** open the Archive's Tutorials, click a tutorial never opened before (it has
    the new-entry dot) and press Next to its last page (the 7.2 client reports a tutorial viewed
    only once every page was shown), then leave the Archive; Primogems rise by one for each such
    tutorial (reward 300001) and the dot is gone. Open the same tutorial again and leave; no more
    Primogems. Relog; it still shows read and pays nothing.
  - [x] **In-game:** open the Archive's Living Beings page on an entry already unlocked; the
    defeated count shows and the new-entry dot clears and stays cleared after a relog.
  - [x] **In-game:** read a tutorial in the Archive, relog and open the tutorials page; the last
    read tutorial is selected.
- `src/codex/index.rs`: `CodexIndex`, the live codex rows keyed by what unlocks them, and each
  tutorial entry's push tip and back, and its push tip group (`with_push_tip_groups`); a kill
  goes through the monster row's `describeId`, an artifact through its set and rank, and `suit_complete` is official `isReliquarySuitActive`.
- `src/codex/record.rs`: `record` (the producers' entry point), `CodexDataUpdateNotify`, kill
  counts, weapon max promote, the spawn backfill (finished quests, held materials), official
  data fix 208001 run once per codex on spawn (`fix_data`: a viewed tutorial whose tip is unpaid goes
  back to unviewed) and the item, weapon, quest and push tip hooks; book reads from `ItemUsed`
  (the claimed `ITEM_USE_UNLOCK_CODEX`), artifact entries once `ItemHistory` completes the set;
  a new animal entry reports `TRIGGER_UNLOCK_SPECIFIC_ANIMAL_CODEX` with its count type code.
  - [ ] **In-game:** once caught fish unlock their Archive entries, catch a fish kind the Archive
    lacks; achievement 81140 (20 fish kinds) counts one more.
  - [x] **In-game:** on an account that never held set 10010's one-star artifacts, obtain 60110,
    60120, 60130 and 60140 (console); the Archive's artifact page does not list the set. Obtain
    60150; the set's one-star entry appears with the new-entry dot.
  - [x] **In-game:** once player-core runs `ITEM_USE_UNLOCK_CODEX` on gain, obtain book item
    100178 (console); the Archive's books page lists entry 50001001 with the new-entry dot and
    the item is not kept in the bag.
  - [ ] **In-game:** on an account whose tutorials were viewed in the Archive before viewing paid
    (7 on the tester's account), relog once and open Archive > Tutorials; those tutorials show
    the new-entry dot again. Open one and leave the Archive; Primogems rise by one for each
    tutorial opened. Relog again; the dots stay gone and nothing more is paid.
  - [x] **In-game:** pick up a material never held before; it appears in the Archive's materials
    page with the new-entry dot.
  - [ ] **In-game:** finish a main quest chapter; its entry appears in the Archive's story page.
  - [x] **In-game:** kill a monster type never killed before; the Archive's living beings page
    shows it with a kill count of 1.
  - [x] **In-game:** in co-op, let one player hit a monster and another land the kill; both
    players' Archive pages show the kill.
  - [x] **In-game:** obtain a new weapon; the Archive's weapon page lists it; ascend it and the
    page shows the higher ascension.
- `src/codex/state.rs`: `Codex` and `TypeData`: unlocked and viewed ids per type, kill counts,
  weapon max promote, the last read push tip, the recent tutorials (`view_push_tip`, one per push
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
