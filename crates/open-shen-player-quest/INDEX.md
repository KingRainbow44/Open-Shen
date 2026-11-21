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
  `INTERACT_GADGET`; forcing 1000501 and finishing it accepts 1000502 on its own.
- `tests/quest_flow.rs`: A two step main quest walked to its end, the second step accepted on the
  first's finish, the player extracted and restored, and the login notifies carry the parent.
