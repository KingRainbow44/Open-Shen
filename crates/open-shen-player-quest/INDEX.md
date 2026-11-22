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
- `tests/pack.rs`: Against the real pack (`OPEN_SHEN_TEST_PACK`): a new player's first login
  accepts the opening quest 35104, still held after the born step; Prologue Act I's mains, the
  trial avatar temples included, and 394 are startable, and 20101 waits only on
  `INTERACT_GADGET`; forcing 1000501 and finishing it accepts 1000502 on its own; main 303 (the
  Statues of The Seven) is startable, a save past 35205 accepts all 63 statue steps at login, and
  Starfell Lake's talk finishes its step while Windrise's waits.
  - [ ] **In-game:** on an account past Act I's first statue (35205 finished), log in, run
    `tp 1934 196 -1266 3` and walk to the Starfell Lake statue (NPC 1203); it offers its
    resonate talk with Paimon. Finish it: point 4 unlocks as a waypoint and the map reveals area
    2. Talk to the statue again; it now offers the Anemoculus offering talk.
  - [ ] **In-game:** on the same account, `tp 1854 258 -578 3` to the Windrise statue (NPC 1202,
    point 3); it offers its resonate talk, and finishing it unlocks point 3 and reveals area 3.
- `tests/quest_flow.rs`: A two step main quest walked to its end, the second step accepted on the
  first's finish, the player extracted and restored, and the login notifies carry the parent.
