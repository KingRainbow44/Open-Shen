# Index of `open-shen-player-quest/`

The player quest crate: sub and parent quests, chapters, quest and global vars, the operation
queue, the startability gate and its `quest-report` report, the parent quest reward, Sumeru
deduction pages, the quest notifies and the quest save part.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.player_quest`.
- `examples/quest_accept_from_text.rs`: Prints the pack's accept cycles and shape summary and the
  text rules' calibration, and writes the `Inferred` overlay rows `analysis::shape::accept_text::infer`
  trusts, from a pack and a text facts JSON.
- `examples/quest_accept_shape.rs`: Writes `docs/data/quest-accept-shape.md`,
  the shape findings by main quest type.
- `examples/quest_accept_text_facts.json`: The text facts of the 7.2 pack (client successor links,
  wiki requirements and previous parts, as main ids and ranks) and the calibration mains.
- `examples/quest_chain_check.rs`: Walks every main with `analysis::chain::ChainCheck` over the
  pack's `GroupScripts` and writes
  `docs/data/quest-chain-check.md` (stalls by reason, the 3.4 stalls, touchpoint
  totals, global vars group Lua writes, broken execs) and the per-step JSON to the path it is given.
- `proto/save.proto`: Save messages `QuestCompBin`, `SubQuestBin`, `ParentQuestBin`,
  `InferenceWordBin`, `ChapterBin`, `TalkCompBin`, `GivingCompBin`, `GivingRecordBin`; pinned by
  `proto/schema.lock`.
- `src/`: The crate source, indexed in `src/INDEX.md`.
- `tests/pack.rs`: Against the real pack (`OPEN_SHEN_TEST_PACK`): the chain check walks every
  main with steps and some 3.4 main reaches its end, and with the group scripts stalls only on
  their gaps (an unscripted talk gadget, an unsent Lua key, plot 0); 35104 held from the first
  login past the born step, and a fresh account holding only steps on official or seeded rows
  through three game days; Act I's mains, 394, 20101, 388 and 303 startable; 1000502 accepted on
  a forced 1000501's finish; all 63 statue steps accepted at login past 35205 or live with 353's
  next steps on its finish, none before it; main 1013 startable and 101301 accepted once 101407
  finishes; one statue talk finishes only its own step; each
  ascension main a lock row names is startable and waits only on its adventure rank (25, 35, 45,
  50, 58), and a level-up from 24 to 25, or a login at 25, accepts 2500101 alone; 398's hidden
  counters 39805 and 39806 accept on 99902's finish and finish once 39801 to 39804 have (only on
  a pack with their `Official` rows); mains 1014 and 1015 end on their seeded rows, 1015
  accepting 101604, and 2009's parent finishes from 200912, each shared talk right after its plot
  step; a GM finish of 35604, or of 35606 past it, leaves the player flyable; every line from 1
  to 29 has a step waiting on its unlock, also on each global var official 3.4 gates it on, and
  unlocking line 9 spends the key and accepts 1104001; 080's B2 to B6, B9, B10, B13, B14 and C2
  mains keep no derived shape finding, B14's keep no split `subIdSet`, each C2 filled main has a
  row on every step and ends on those rows alone once its steps finish in data order, and each B3
  to B6, B9, B10, B13 and B14 main ends once its steps finish in data order, any step with no row
  forced, but for those whose rollbacks loop or whose end forcing cannot reach; a forced rowless
  anchor accepts the step waiting on it live; B6's
  74014 and 74246 report `FailPastRowless` and `FailOnCoAccepted`; `QUEST_STATE_NOT_EQUAL`,
  `QUEST_GLOBAL_VAR_NOT_EQUAL` and `STATE_INTERVAL` read every talk begin cond of their kinds on
  a fresh player as the 7.2 client does.
  74014 and 74246 report `FailPastRowless` and `FailOnCoAccepted`; no step with an accept row
  reports `VarBranchAnd`, and each widened B7 step finishes on one talk; a shipped step of each
  recovered post-3.4 content moves, boarding a saurian moves only the feature tag steps of its
  tag, and on a pack with the post-3.4 fail combs those steps read `LOGIC_OR` and fail on one
  content; the `_Lv4` chest 70211121 reads precious; finishing 701113 opens 7001 and 7008.
- `tests/quest_flow.rs`: A two step main quest walked to its end, the second step accepted on the
  first's finish, the player extracted and restored, and the login notifies carry the parent; and
  the resources fixture pack's accept row finish exec running after the step's own.
