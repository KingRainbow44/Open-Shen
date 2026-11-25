# Index of `open-shen-player-quest/`

The player quest crate: sub and parent quests, chapters, quest and global vars, the operation
queue, the startability gate and its `quest-report` report, the parent quest reward, Sumeru
deduction pages, the quest notifies and the quest save part.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.player_quest`.
- `proto/save.proto`: Save messages `QuestCompBin`, `SubQuestBin`, `ParentQuestBin`,
  `InferenceWordBin`, `ChapterBin`, `TalkCompBin`, `GivingCompBin`, `GivingRecordBin`; pinned by
  `proto/schema.lock`.
- `src/`: The crate source, indexed in `src/INDEX.md`.
- `tests/pack.rs`: Against the real pack (`OPEN_SHEN_TEST_PACK`): 35104 held from the first
  login past the born step; Act I's mains, 394, 20101, 388 and 303 startable; 1000502 accepted on
  a forced 1000501's finish; all 63 statue steps accepted at login past 35205 or live with 353's
  next steps on its finish, none before it; one statue talk finishes only its own step; each
  ascension main a lock row names is startable and waits only on its adventure rank (25, 35, 45,
  50, 58), and a level-up from 24 to 25, or a login at 25, accepts 2500101 alone; 398's hidden
  counters 39805 and 39806 finish once 39801 to 39804 have (only on a pack with their `Inferred`
  rows); a GM finish of 35604, or of 35606 past it, leaves the player flyable.
  - [ ] **In-game:** on an account at Adventure Rank 24 without main 25001, grant adventure exp
    up to rank 25; the "Adventure Rank Ascension" quest appears in the quest log at once,
    without a relog.
  - [x] **In-game:**** on an account past Act I's first statue (35205 finished), log in, run
    `tp 1934 196 -1266 3` and walk to the Galesong Hill statue (NPC 1203); it offers its
    resonate talk with Paimon. Finish it: point 4 unlocks as a waypoint and the map reveals area
    2. Talk to the statue again; it now offers the Anemoculus offering talk.
  - [x] **In-game:**** on the same account, `tp 1854 258 -578 3` to the Windwail Highland statue
    (NPC 1202, point 3); it offers its resonate talk, and finishing it unlocks point 3 and
    reveals area 3.
- `tests/quest_flow.rs`: A two step main quest walked to its end, the second step accepted on the
  first's finish, the player extracted and restored, and the login notifies carry the parent.
