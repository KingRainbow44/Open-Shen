# Human - Quest Accept Audit

"Audit now. Create a full agent plan that can be tackled later. The plan should include things
that you can figure out on your own (from piecing together conditions, anecdotal data, etc.) and
stuff that requires packet captures of official server data."

---

# Agent - Quest Accept Audit

## Scope

Audits the shape of the accept data in `Server/QuestAccept.json` for every main quest, and plans
the work that turns the seeded chain into the shape official accepts steps in. It covers:

- the measurement of every main quest for wrong-shape chains: counter steps, parallel steps,
  fail and rollback branches, hidden `finishParent` steps, and steps that only make sense running
  alongside others (Design, "Measurements");
- which findings the evidence at hand settles offline, and which need server-only data, with the
  packets and moments that carry it (Design, "Evidence" and "Settling packets");
- the `Curated` row rules, format and provenance (Design, "Offline rules" and "Curated rows");
- the shape check that keeps the counts reproducible and stops regressions (Design, "The shape
  check");
- a batched task list, story mains first.

Left to other plans: the accept lifecycle and the gate (`058_QUEST_CORE`), the cond, content and
exec handlers (`059_QUEST_HANDLERS`), the talk table and its begin conds (`060_QUEST_TALK_TASKS`,
`017_RESOURCES_TABLES`), the overlay format and the seed command (`018_RESOURCE_PACK`), and the
sub quests that have no row at all (`079_SERVER_DATA.md#quest-accept-data`,
`docs/data/quest-accept.md`). This plan reshapes rows that exist; filling an
entrance placeholder is 079's, though the packets below carry both at once.

## Depends on

- `058_QUEST_CORE`: `QuestTables::post_quests`, the gate, `quest-report`, the real pack tests in
  `crates/open-shen-player-quest/tests/pack.rs`.
- `059_QUEST_HANDLERS`: the content handlers whose official semantics the rules lean on
  (`QUEST_CONTENT_ADD_QUEST_PROGRESS`, `QUEST_CONTENT_QUEST_STATE_EQUAL`,
  `QUEST_CONTENT_COMPLETE_TALK`).
- `018_RESOURCE_PACK`: `overlay/7.2.0/QuestAccept.json` in the resource pack repository, where
  every row this plan produces lands, and its `overlay/README.md` provenance table.
- `017_RESOURCES_TABLES`: `TalkRow` gains the talk begin conds (task T1).

## Design

### Why the seed has the wrong shape

The seed's accept conds come from AstaPS-Resource's flattened `QuestExcelConfigData`, which
collapses fan-outs and compound gates into an order chain: each step waits on the step before it
by `order`. AstaPS-Resource's own repair tools say so, and repair a few Liyue and Inazuma chapters
from the agreement of older community resource dumps of the 3.7 and 4.0 client binouts, which
still carried accept conds (none of those dumps is in reach here). Official accepts a step when
its accept cond holds, usually on the finish of the step it names (`triggerPostQuest`), and
delivers content progress only to quests already live (`updateQuestContentProgress` over the
quest map, from `QUEST_EXEC_ADD_QUEST_PROGRESS` in `PlayerQuestComp::execAction`). A chain
therefore breaks every step that has to be live before, or alongside, the step it now waits on:
main 398's hidden counters (fixed on resource branch `fix/quest-398-counter-accept`) and the
statues of main 303 (fixed by 63 `Curated` rows) are the two seen so far.

### Measurements

Measured on the 7.2.0 pack built from the resource pack repository's `main` at `435cae1` (68
`Curated` rows), with the two rows of `fix/quest-398-counter-accept` laid over it. The method is
recorded here so the shape check (below) can replace the throwaway scripts that produced it.

`finished_before(q)` is the set of steps that must be finished before `q` can be accepted: every
`QUEST_COND_STATE_EQUAL [x, 3]` of its row, closed transitively, a union under `LOGIC_AND` and an
intersection of the alternatives under `LOGIC_OR`. "The rows order A before B" means A is in
`finished_before(B)`. A step is **chain-shaped** when its `FanSeed` row holds exactly one cond,
`QUEST_COND_STATE_EQUAL` on the step before it by `order`, finished.

The pack:

- 34,249 sub quests in 4,507 mains; 28,297 rows, 28,227 `FanSeed` and 70 `Curated`.
- 27,726 `FanSeed` rows are chain-shaped (98% of the seed). 27,715 of them write the state cond
  with two params (`[x, 3]`); the state conds of the other `FanSeed` rows use three params
  (`[x, 3, 0]`, the intact form AstaPS-Resource's repairs write) 477 times and two params 68
  times. Two params is a strong tell of the flattener.
- 388 `FanSeed` rows on a later step are not chain-shaped, in 73 mains: the repaired graphs.
- 118 mains have a row on every step and pass the gate's accept check (99 AQ, 10 LQ, 9 WQ;
  handlers decide the rest of the gate); every other main is `NoAcceptData` until 079's
  placeholders are filled.

Detectors. Each runs over every main; "blocking" below means the step can never finish and a
`finishParent` step waits on it, so the main never ends.

| # | Detector | What it finds | Count |
|---|---|---|---|
| D1 | Late counter | A `QUEST_CONTENT_ADD_QUEST_PROGRESS` content whose producer (`QUEST_EXEC_ADD_QUEST_PROGRESS` in another step's finish, fail or begin execs) the rows order before the consumer | 558 contents; 1,224 late producer pairs, 617 in time, 106 on a consumer with no row, 34 across mains; 301 counters can never reach their count, 12 fail counters can never fire |
| D2 | Talk gate | A step finished by a talk whose begin conds need another step live (`STATE_EQUAL [A, 2]`) that the rows finish first, or finished (`[A, 3]`) that the rows accept after it | 542 steps |
| D2b | Parallel talk | A talk whose `LOGIC_OR` begin conds name several steps live, so those steps run together; flagged where the rows serialize them | 222 groups, 423 steps |
| D3 | Quest state content | A finish or fail content `QUEST_CONTENT_QUEST_STATE_EQUAL [A, s]` the rows make impossible or immediate | finish deadlock 384, finish on a live step that never holds 8, finish that holds at accept 1,180, fail that holds at accept 285, fail that can never fire 347, fail on a live step that never fires 11 |
| D4 | Branch talk | A step failed by the talk that finishes a sibling, where the rows order the two | 266 steps |
| D5 | Parent finishers | Several `finishParent` steps where the rows chain one after another, so the later ones are unreachable | 4,280 mains with one, 315 with several, 432 unreachable; 1,905 hidden, 1,088 not last by order |
| D6 | Rollback target | A `QUEST_EXEC_ROLLBACK_QUEST` whose target has no row | 897 of 3,996 rollback execs |
| D7 | `subIdSet` | Steps of one main sharing a `subIdSet` the rows serialize | 397 of 427 groups; all 5 groups with no chain-shaped row share one accept cond |
| D8 | Hidden world step | A hidden step finished by a world event (`LUA_NOTIFY`, `GADGET_STATE_CHANGE`, `TRIGGER_FIRE`, `ENTER_ROOM`, `LEAVE_SCENE`, `LEAVE_SCENE_RANGE`, `CLEAR_GROUP_MONSTER`, `INTERACT_GADGET`) on a chain-shaped row | 1,689 steps |
| D9 | Fail past a rowless step | A fail content `QUEST_CONTENT_QUEST_STATE_EQUAL [E, 3]` on the main's entrance E (its first step by `order`) that the rows do not order before the step because its chain reaches a step with no row; played in data order the step is accepted after E finishes and fails at accept (B6: 74014) | 2 steps in 1 main (7.2.0-wave39 pack; Progress, 11-27) |
| D10 | Fail on a co-accepted step | A fail content `QUEST_CONTENT_QUEST_STATE_EQUAL [A, 2]` on a step co-accepted with A, by the rows (equal accept conds and comb) or by the rules (a derived finding anchors one on the other), so A is live as the step is accepted and it fails at once (B6: 74246) | 8 steps in 6 mains (same pack) |
| D11 | Dialog branch list | A finish or fail list of two or more `QUEST_CONTENT_COMPLETE_TALK`s on talks that are all `nextTalks` of one talk, none running on into another, with no comb, so it reads AND though one dialog plays only one of them (B8: 401203) | 49 steps with an accept row in 36 mains, 12 without (7.2.0-wave43 pack with the shared-anchor rows; Progress, 11-27) |
| D12 | Var branch list | A finish or fail list of two or more `QUEST_CONTENT_COMPLETE_TALK`s, no two of whose talks any one state of their quest vars, quest global vars and gender lets begin, each talk's begin conds read under their own comb, with no comb and at most one talk setting a var as another needs it, so it reads AND though only one of them can play (B7, widened: 7608502) | 13 steps with an accept row in 6 mains, none without (7.2.0-wave45 pack; Progress, 11-28) |

Talk begin conds come from the pack's `ExcelBinOutput/TalkExcelConfigData.json` (45,699 talks),
which covers all but 152 of the 16,172 steps finished by a talk; the quest files' own talk lists
miss the talks of 1,423 of them.

Strong detectors are D1, D2, D3's deadlock, never-holds and fail-at-accept cases, D4, D5, D9,
D10 and D11:
each names a contradiction between the rows and client data official reads. The rest (D2b, D3's
late-watcher and lost-fail cases, D6, D7, D8) are hints; D2b was strong until official 3.4's rows
showed it serializing 904 of the 1,048 such steps it holds (Offline rules, 11-26). D8 fires on mains 306 and 356, which were
walked to their end in game at the M5 exit, so it is a hint and nothing more.

Per main:

- 1,791 mains have a finding; 910 have a strong one and 881 only hints. 529 mains (1,103 steps)
  have a blocking finding: AQ 48, LQ 82, WQ 286, IQ 63, EQ 50.
- Strong findings by type: AQ 76, LQ 137, WQ 498, IQ 129, EQ 70.
- Of the 1,791, 12 have a row on every step, 1,514 lack only their entrance row, 265 lack more.
- 2,210 steps carry a strong finding: 2,158 on chain-shaped rows, 7 on other `FanSeed` rows, none
  on `Curated` rows, 45 with no row.
- Mains per detector: D1 194, D2 240, D2b 136, D3 strong 274, D4 54, D5 286, D6 409, D7 352,
  D8 748; side steps a talk gate leaves unreachable (not on the `finishParent` path) in 116.

The 12 mains with a row on every step and a finding:

| Main | Type | Finding | Blocking |
|---|---|---|---|
| 1014 | AQ | D2: hidden `finishParent` step 101407 finishes on talk 101404, which needs 101404 live; the rows accept 101407 after 101404 finishes, and 1013's entrance 101301 waits on 101407 | yes |
| 1015 | AQ | D2: hidden `finishParent` step 101512 on talk 101511 (needs 101511 live) and hidden 101515, same shape; 1016's entrance 101604 waits on 101512 | yes |
| 2009 | AQ | D2: hidden 200926 finishes on talk 200935, which needs 200904 live; the rows accept 200926 after 200904 finishes and 200905 waits on 200926 | yes |
| 371 | AQ | D2: hidden 37115's talk needs 37109 live; 37114 and 37115 sit after the `finishParent` step 37113, so the chain never reaches them | no |
| 398 | AQ | D2b: 39802 to 39804 share one talk group; serialized, still playable in a fixed order (counters fixed on the resource branch) | no |
| 1029 | AQ | D2b: 102911, 102912, 102915 to 102917, 102923 | no |
| 11014 | AQ | D2b over 15 steps; D8 on 1101405 | no |
| 306, 351, 356, 370, 20101 | AQ | D8 only | no |

The AQ mains with a strong finding: 371, 398, 600, 601, 605, 606, 1014, 1015, 1029, 2009, 3001,
3007, 3008, 3009, 3015, 3022, 3028, 3031, 3035, 3036, 4001, 4004 to 4012, 4015, 4018, 4019,
5000, 5002, 5006, 5007, 5011, 5014 to 5018, 5024, 5031, 6000, 6001, 6003, 6007 to 6009, 6011,
6014, 6015, 6017, 6018, 6020, 6026, 6027, 6034, 6035, 7005, 7006, 7008, 7011, 7014, 7016, 7017,
7020, 8009, 8011, 8018, 8020 to 8022 and 11014. Of these, 601, 1014, 1015, 2009, 3001, 3007,
3022, 3031, 3035, 3036, 4001, 4004 to 4012, 4019, 5000, 5002, 5006, 5016 to 5018, 5024, 6000,
6001, 6007 to 6009, 6011, 6015, 6017, 6018, 6027, 7006, 7008, 7011, 7014, 7016, 7017, 8009,
8011, 8018 and 8020 block. The shape check lists LQ, IQ, EQ and WQ by id; this plan gives their
counts only.

Two shapes recur and show how the rules below apply:

- Main 3007: hidden plots 300721 to 300729 each fail on 300706 finished. The chain accepts them
  one after another after 300706 finishes, so 300721 fails at once, 300722 never accepts and the
  visible 300707 (waiting on 300729) never comes. Official runs them alongside 300706 as optional
  talks.
- Main 70828: hidden 7082808 to 7082810 each finish on 7082807 finished, and the chain makes
  7082807 wait on 7082810: a deadlock. They are watchers that have to be live before 7082807.

### Evidence

Each finding is settled by the best evidence available, in this order (001's standing
principles: official behaviour first, never a guess past the evidence):

1. **Recorded**: server-only data (079, below). Settles anything, combs and entrance
   conds included.
2. **Official 3.4**: official 3.4's accept row for a step (conds and comb), taken for every step
   whose seed row differs or is missing, but only in mains official 3.4 matches: the main's 7.2
   sub quest ids, as a set (order not compared), equal official 3.4's for that main. A main 7.2
   reworked or added keeps the seed and falls to the classes below. Settles the step as
   `Official`; no rule runs over it (human answer 2026-11-26).
3. **Repaired**: a non-chain `FanSeed` row (three-param state conds, AstaPS-Resource's repairs
   from older binouts). Kept as is; a finding on one waits on server-only data.
4. **Derived**: a mechanical rule from client data official reads (D1 to D5, rules R1 to R4
   below), the official 3.4 semantics of the content or cond involved, and the main's own data.
   Settles the finding offline, only in mains official 3.4 does not hold.
5. **Hint**: D2b, D3's weak cases, D6 to D8, `subIdSet`, the two-param tell, guide data (several
   steps guiding to different NPCs at once), the client's quest Lua (`luaPath`, not in the pack;
   client recovery from the 7.2 client). Never settles a row alone; it picks server-only data
   targets or backs a derived rule.
6. **Reported**: what players saw on official (the maintainer's reports, quest log screenshots,
   videos showing several objectives at once), as the ascension rows already use. Backs a derived
   rule or a hint; alone it settles only a cond no other evidence touches, as with the ascension
   adventure ranks, and the row's provenance says so.

AstaPS and Grasscutter force or re-check steps at login for some mains (AstaPS's per-region quest
support classes, 303's statues); their choices count as Reported, never as Derived.

Settled offline: every strong finding whose rule (below) yields one answer, 910 mains. Needs
server-only data: the 881 hint-only mains, every finding a rule leaves open (every `ParallelTalk`
group, a comb choice, an entrance cond), every finding on a Repaired row, and every EQ main whose
event has closed on official, which no packets can reach any more (those stay on their derived rows,
or blocked).

### Offline rules

A rule rewrites rows of one main and is applied to the whole main at once. "Co-accept B with A"
means B's row gets A's accept cond (and comb), so official's post quest pass accepts both on the
same event.

- **R0 Re-anchor.** Let S be the steps a batch moves off the chain. A step whose chain cond names
  a member of S is re-anchored to the nearest step before that member on the chain that is not in
  S. Applied first, so S's anchors no longer wait on S.
- **R1 Counter.** A step consuming progress id `p` is co-accepted with the earliest producer of
  `p` in its main (the producer the others are ordered after). A begin exec producer counts as
  producing at its own accept. 398: official 3.4 accepts 39805 and 39806 earlier still, on
  99902's finish.
- **R2 Talk gate.** A step finished by a talk whose begin conds need step A live is co-accepted
  with A. A hidden `finishParent` step that finishes on the same talk as a visible step is the
  common case (1014, 1015).
- **R3 Watcher.** A step whose finish or fail content is `QUEST_CONTENT_QUEST_STATE_EQUAL [A, s]`
  with A in its own main is co-accepted with A (3007, 70828). Late-watcher hints (the content
  holds at accept) take the same rule only when the step also has a fail content; otherwise they
  stay as they are.
- **R4 Branch.** A step failed by the talk that finishes sibling C is co-accepted with C.
  Several `finishParent` steps the rows chain are co-accepted with the first of them; each is an
  alternative ending.
- **R5 Parallel group.** Withdrawn (C2's rule, against official 3.4's rows): steps sharing an
  `LOGIC_OR` talk group were to be co-accepted with the group's first step by `order`, but in the
  mains official 3.4 holds it accepts 904 of 1,048 such steps only after the anchor finishes
  (table below). `ParallelTalk` findings stay as they are, and the kind is a `Hint` (11-26).
- **R6 Rollback.** A rollback target with no row is 079's placeholder problem, not a shape
  finding; nothing here.
- **R7 Chained anchors.** When the anchors of a set (a step's anchors, closed over the steps the
  rules move) end on different accept conds once R0 has run, and the rows chain them one after
  another (one anchor every other waits on, directly or through the chain), the later anchors are
  co-accepted with that first one, and the set's finding steps with them; R0 then runs again over
  the larger set (B9, 11-28). Anchors the rows do not chain still wait on server-only data.
- **R8 Rowless anchor.** When a set's only anchor A has no row (most often the main's entrance, a
  quest 0 placeholder), so its accept cond cannot be copied, and every finding of the set is a
  `TalkGate`, `FailAtAccept` or `LateCounter`, the set's steps wait on
  `QUEST_COND_STATE_EQUAL [A, 2]` instead: accepted as soon as A is, in the post quest pass of
  A's own accept (B10, 11-28). Other kinds on a rowless anchor wait on server-only data.
- **R9 Giving activation.** A step finished on an item giving nothing activates opens it in its
  own begin exec (Design, "Item giving activation"; B12, 11-28).
- **R10 `subIdSet`.** When the rules move a step of a `subIdSet` (or anchor one on it), every step
  of the set moves with it: the set is co-accepted with the anchor outside it, or, when the
  anchors loop back inside the set, on the accept cond of the set's first step by `order` once R0
  has run (B13, 11-28). A set the rows split with no rule moving a step of it is co-accepted the
  same way, on the accept cond of its first step (B14, 11-28).
- **R11 Late producer.** A step whose finish or begin exec feeds a
  `QUEST_CONTENT_ADD_QUEST_PROGRESS` counter, which the rows accept only once that counter has
  finished, is co-accepted with the counter: the producer the rows order after its consumer, the
  other way round from R1 (B13, 11-28).

A step with several anchors is co-accepted with all of them, and an anchor the rules move counts
as whatever it is co-accepted with. That yields one answer only when every anchor ends on the same
accept cond (and comb) once R0 has run (4012's 401217, anchored on 401203 and on 401216, which is
co-accepted with 401203), or when R7 takes them (11-28); other anchors that end on different conds
leave the main to server-only data (11-27).

Official 3.4 for R7, R8, R10 and R11 and for the shapes no rule clears, over the seed's derived
findings in the 2,084 mains it holds with the 7.2 step set (7.2.0-wave47 pack with the seed's rows
in those mains, every other row as built):

- R7: 17 sets in 17 mains have several anchors on different conds, and the seed chains every one.
  Official orders no two anchors of a set (83 pairs: 29 co-accepted, 54 unordered) and never
  accepts a later anchor only once the first has finished (36: 18 co-accepted, 3 live with it, 15
  on other conds); of the 37 finding steps, 11 are co-accepted with the first anchor, 3 live with
  it, 1 accepted after it finishes and 22 on other conds. The anchors run together, which R7's
  co-accept gives; like R2 it is `Inferred` until seen.
- R8: of the 85 `TalkGate`, `FailAtAccept` and `LateCounter` findings anchored on a step the seed
  has no row for, official accepts 72 when that step is accepted (68 on its accept cond, 14 on
  `QUEST_COND_STATE_EQUAL [A, 2]` itself; `TalkGate` 29 of 39, `FailAtAccept` 4 of 5,
  `LateCounter` 39 of 41) and 1 only once it finishes. Not for `StateDeadlock` (no such finding
  there), `BranchTalk` (5 of 9) or `UnreachableFinishParent` (5 of 27).
- R10: of the 216 `subIdSet` sets of two or more steps in those mains, official co-accepts 207
  (96%); of the 197 the seed serializes, 188 (95%), 110 of them on the seed's accept cond of the
  set's first step and 78 on another. Its first use is where R2 to R7 split a set and raise a
  `SerializedSubIdSet` hint (6011, 24007, 70067, 74081); B14 takes every other set the rows
  split. Run alone over the seed of the 162 such mains official 3.4 holds that it can rewrite,
  it gives 234 of 402 set steps official's exact accept cond; of the 187 steps after a set that
  R0 then re-anchors, official co-accepts 129 with the set, accepts 25 only once a step of the
  set has finished and 33 on other conds.
- R11: the seed accepts 456 producers only once the counter they feed has finished, which closes
  an accept cycle. Official accepts 452 of them (99%) before the counter finishes (165
  co-accepted with it, 50 while it runs, 237 on conds that order neither) and 4 only after. Like
  R7's, the co-accept is the fix, `Inferred` until seen.
- No rule: a `TalkGate` with no anchor (its talk needs a step finished that the rows accept after
  the step). Of the 41 talk and step pairs official holds, it co-accepts 17 with the needed step,
  accepts 11 after it finishes, 6 while it runs and 7 on other conds: no one pattern, so these
  mains wait on server-only data (079).
- No rule, anchor loops: the anchors of a set are all finding steps of that set. The best rule,
  co-accepting the set with the step the rows accept first: official 3.4 holds 14 such sets in
  its mains and co-accepts the whole set in 6 (43%); of the 23 later steps it co-accepts 10, runs
  1 alongside, accepts 5 only once the first finishes and 7 on other conds.
- No rule, a finding step with no row: the best rule, giving it its anchor's accept cond, matches
  official in 7 of 14 (`StateDeadlock` 5 of 9, `BranchTalk` 2 of 5).
- No rule, a rowless anchor of another kind: R8's state cond matches `UnreachableFinishParent` in
  5 of 27 and `BranchTalk` in 5 of 9 (above); official 3.4 holds no `FailPastRowless`,
  `FailOnCoAccepted` or `StateDeadlock` finding on a rowless anchor to measure.
- No rule, a finish list of `QUEST_CONTENT_QUEST_STATE_EQUAL [x, 3]` alone over branch steps each
  failing once another finishes (40140's 4014013 over 4014014 to 4014016, AND, so it never
  finishes): official 3.4 to 4.0 hold one list of that shape (7323506, `LOGIC_OR`), under the 20
  cases a rule needs. B7 and B8 read talks only.

How official 3.4 treats each finding in the mains it holds: the seed's findings there (7.2.0 pack
of 11-24 with the 748 cycle rows), each step's official `finished_before` set against its
anchor's (the last five columns count findings with an anchor; "live with" means
accepted after the anchor is but before it finishes, "before" ahead of it, "after" only once it
has finished, "other" neither set holding the other):

| Kind | Cleared by official | Co-accepted | Live with | Before | After | Other |
|---|---|---|---|---|---|---|
| `LateCounter` (R1) | 88 of 88 | 77 | 7 | 3 | 0 | 1 |
| `TalkGate` (R2) | 259 of 271 | 101 | 22 | 87 | 12 | 17 |
| `ParallelTalk` (R5) | 117 of 1,048 | 70 | 28 | 19 | 904 | 27 |
| `StateDeadlock` (R3) | 51 of 52 | 28 | 17 | 5 | 0 | 2 |
| `FailAtAccept` (R3) | 55 of 56 | 45 | 9 | 0 | 1 | 1 |
| `StateNeverHolds` (R3) | 4 of 4 | 3 | 1 | 0 | 0 | 0 |
| `BranchTalk` (R4) | 125 of 127 | 92 | 13 | 17 | 0 | 5 |
| `UnreachableFinishParent` (R4) | 238 of 241 | 61 | 23 | 15 | 3 | 139 |

So every strong detector but `ParallelTalk` names a real fault, and R1, R3 and the branch half
of R4 mostly prescribe what official does; R2 and the `finishParent` half of R4 fix the fault in
a different way than official most of the time, which is why they stay `Inferred` until seen.

A batch is applied when, after it, the shape check shows the main's strong findings gone, no new
finding, and the `finishParent` path free of cycles. A rule that would rewrite a Repaired,
`Curated` or `Recorded` row stops the batch for that main and leaves it to server-only data.

### Curated rows

Rows land in the resource pack repository's `overlay/7.2.0/QuestAccept.json`, the version layer
`seed-quest-accept` never rewrites:

```json
{"subId": 101407, "acceptCond": [{"type": "QUEST_COND_STATE_EQUAL", "param": [101403, 3], "param_str": ""}], "source": "Inferred"}
```

- A version row replaces the common row of the same `subId` whole, so it restates every field
  the seeded row carried: `acceptCondComb`, `beginExec`, `finishCondComb`, `failCondComb`,
  `gainItems`. It never carries `seededFrom`.
- State conds use two params, `[quest, state]`, as the existing `Curated` rows do.
- `source` is `Inferred` for every row this plan produces until its in-game check is seen working
  or the maintainer confirms it, then `Curated` (058's human answer of 11-22 21:43:58, which
  postdates this plan's first draft).
- A row from server-only data (Evidence, class 1) is `Recorded` (human
  answer 2026-11-28), the reader's `OverlaySource::Recorded`, where it took `Curated` until then.
  No server rule reads the label. The pack repository's build gains `Recorded` in its accepted
  source list with the first such batch. No `format_minor` bump (a label is not a field), but
  a pack carrying it needs a server that reads it, so this server change merges first.
- One batch per commit in the resource pack repository, its rows appended in `subId` order.

Provenance lives where it does today (human answer 2026-11-28: "README sentence per batch"),
with no row field:

- the `QuestAccept` paragraph of `overlay/README.md` gains one sentence per batch: the mains, the
  rule or server-only data, the evidence class from "Evidence", and the row count;
- 079's quest accept entry gains a dated line per batch;
- this plan's Progress gains a dated line per batch, with the shape check's counts before and
  after.

### Settling packets

What the packets must hold to settle a main, for 079's quest accept entry. One playthrough per main
on an account standing just before its entrance; a second account where a comb or a branch is open.

Packets, down unless marked, with the 7.2 cmd ids from `crates/open-shen-proto/v72`:

- `QuestListNotify` (7876) at every login: every quest in the player's map, hidden steps
  included (official `notifyAllQuest` walks the whole map), each with `state`, `accept_time`
  and `start_time`. A relog mid-main gives the full set of live steps at once.
- `QuestListUpdateNotify` (24303): one per quest event, in the order official emits them.
- `QuestDelNotify` (21564): rollbacks and removals.
- `QuestProgressUpdateNotify` (4955): counter increments; one arriving right after a producer's
  finish proves the counter was live then.
- `FinishedParentQuestNotify` (897) at login and `FinishedParentQuestUpdateNotify` (26691): parent
  accept and finish.
- `ServerCondMeetQuestListUpdateNotify` (27761): steps whose accept conds just became true.
- The up message that closed each step: `NpcTalkReq` (up, 28616) with its `talk_id`,
  `AddQuestContentProgressReq` (up, 6284), and whatever else the step's finish content names.
- `QuestUpdateQuestVarNotify` (2181), `QuestGlobalVarNotify` (2810), `PlayerPropNotify` (22660),
  `OpenStateUpdateNotify` (5804): the non-quest conds an entrance may wait on.

Moments, per main:

1. Log in before the entrance: the prerequisite state.
2. The entrance: the `QuestListUpdateNotify` that first carries a step of the main, and what
   came just before it (079's entrance derivation).
3. Every step finish: the closing up message, then the run of `QuestListUpdateNotify`: the
   finished step (state 3), then each step accepted in the same run (state 2). The steps accepted
   in that run are the finished step's post quests; equal `accept_time` marks co-accepted steps.
4. A relog after every finish while the main runs, where hints or D2b say steps run together: the
   `QuestListNotify` live set settles R5's successor.
5. Each fail path once: leave the scene range, let the team die, skip a plot. The state 4 update,
   the `QuestDelNotify` run and the re-accepts settle rollback shapes.
6. Each branch: one account per dialog choice where D4 or D5 fired.

Derivation: a step's accept cond is the event just before the run that accepts it; steps that
first appear in one run share it; a step live in a login snapshot before a step it consumes or
watches confirms R1 to R3. A comb is settled when one account meets only part of the conds.
Recoverable: partial, as 079 says; a silent begin exec and a cond nothing visible precedes stay a
guess.

### The shape check

Replaces the scripts above, so every count in this plan is one command away and a batch can show
before and after.

`open-shen-player-quest`, new module `shape.rs`, pure over `QuestTables`:

```rust
pub enum ShapeKind {
    LateCounter, TalkGate, ParallelTalk, StateDeadlock, StateNeverHolds, FailAtAccept,
    BranchTalk, UnreachableFinishParent, LateWatcher, LostFail, SerializedSubIdSet,
    HiddenWorldStep, FailPastRowless, FailOnCoAccepted, DialogBranchAnd, VarBranchAnd,
}
pub enum Strength { Derived, Hint }
pub struct ShapeFinding {
    pub main: MainQuestId,
    pub quest: QuestId,
    pub kind: ShapeKind,
    /// The step the rules co-accept `quest` with.
    pub anchor: Option<QuestId>,
    pub blocking: bool,
}
impl ShapeKind { pub fn strength(self) -> Strength; }
/// Steps that must be finished before `quest` is accepted; `None` when it has no row.
pub fn finished_before(tables: &QuestTables, quest: QuestId) -> Option<BTreeSet<QuestId>>;
pub fn shape(tables: &QuestTables) -> Vec<ShapeFinding>;
```

- `TalkRow` gains `begin_cond` and `begin_cond_comb` from `TalkExcelConfigData` (017, 060); the
  talk excel writes params as strings with blank padding, dropped as the other excel conds are.
- `quest-report --shape [--main <id>] [--json]` prints the findings (058's command); the live
  form is not needed, the rows do not change at run time.
- An `open-shen-resources` style example, `quest_accept_shape`, regenerates
  `docs/data/quest-accept-shape.md`: mains by type, each with its findings and
  anchors, the list a contributor picks from.
- No proposal writer: the anchors are the proposal, and an agent writes the rows by hand per
  batch.
- D9 and D10 (`FailPastRowless`, `FailOnCoAccepted`) are `Derived`, anchored and blocking as
  `FailAtAccept` is: blocking when the fail content alone fails the step and the step is on the
  `finishParent` path. D9's anchor is the entrance (R3); D10's is the co-accepted step A, and its
  fix is not R3 but the packets of A's accept. D10 reads the main's other derived findings, so it
  runs last.

### Accept cycles

A cycle is a set of step events (a step's accept, a step's finish) each of which official can
only reach after another of the set, so none ever happens and the main stops for good: the
seeded chain's worst shape, `StateDeadlock` and the blocking `LateCounter` above. Built ahead of
`shape.rs`, in `open-shen-resources` beside `formula::drop::cycles`, so the pack tool's
`validate` can call it too:

```rust
// open_shen_resources::formula::accept_cycle
pub enum StepEvent { Accept(QuestId), Finish(QuestId) }
impl StepEvent { pub fn quest(self) -> QuestId; }
/// Every strongly connected set of two or more events, each sorted, the sets in event order.
pub fn cycles(tables: &QuestTables) -> Vec<Vec<StepEvent>>;
```

What must come before what, all from official 3.4 `PlayerQuestComp` semantics:

- a step's accept before its finish;
- a required accept cond `QUEST_COND_STATE_EQUAL [p, 3]` puts p's finish before the accept,
  `[p, 2]` p's accept;
- a required finish content `QUEST_CONTENT_QUEST_STATE_EQUAL [x, 3]` puts x's finish before the
  finish, `[x, 2]` x's accept;
- a required finish content `QUEST_CONTENT_ADD_QUEST_PROGRESS [k]` of count n: each
  `QUEST_EXEC_ADD_QUEST_PROGRESS [k, c]` producer without which the other producers give less
  than n is required. A finish exec produces at its step's finish, a begin exec at its step's
  accept; a fail exec counts toward the others but orders nothing. Official delivers progress
  only to live quests, so the consumer's accept comes before the producer and the producer
  before the consumer's finish. A step never feeds itself on its own finish.

An entry is required when its comb, by `LogicType::eval`, fails with that entry alone false; an
`LOGIC_OR` list orders nothing, so the check never reports a cycle one alternative could break.

Tests: unit fixtures for each rule, a quiet `LOGIC_OR` case and a standing-in producer; the real
pack test in `crates/open-shen-resources/tests/load.rs` fails on a cycle that
`tests/fixtures/accept-cycles.txt` does not list (a found cycle inside a listed one is listed).
No in-game check for the check itself; the rows it leads to carry theirs.

### Branch talk combs

The 7.2 binout carries no `finishCondComb` or `failCondComb`, and the overlay fills them only
where the seed or official 3.4 held one, so every other list reads AND (official
`CommonMiscs::evaluateLogicComb`'s default). A list of talks that branch, one talk per value of
a var, then never holds: main 24021's 2402101 finishes on talks 2402102 and 2402103, which begin
only on its quest var 0 at 0 and at 1 (test run L20-1). Batch B7 gives such lists `LOGIC_OR`:

- **Rule.** A finish or fail list of two or more `QUEST_CONTENT_COMPLETE_TALK`s, every pair of
  whose talks clash: no one state of the quest vars (`QUEST_COND_QUEST_VAR_EQUAL`, `_NOT_EQUAL`,
  `_GREATER`, `_LESS`, by main and index), quest global vars (the `QUEST_GLOBAL_VAR` four, by id)
  and gender (`QUEST_COND_PLAYER_CHOOSE_MALE`) their begin conds read lets both begin. Each
  talk's begin conds are read under their own comb, whatever it is, and over all their vars at
  once; a cond on anything else counts as met, which every comb allows as none negates. The list
  has no comb from the 7.2 data or any overlay row, and official 3.4 holds no comb over the same
  contents. The row is `Inferred`.
- **Evidence.** Official 3.4 holds 125 lists of that shape whose contents equal 7.2's: every one
  is `LOGIC_OR`. 108 of them (107 finish, 1 fail) clash on one var under one cond or `LOGIC_AND`,
  the rule as first written; the other 17 only under an `ETCOR` begin comb or over several vars
  together. In 3 of them a talk's finish exec sets the var to the value another talk needs (a
  first meeting and its repeat), and they are `LOGIC_OR` too.
- **Left out.** A chain, where two or more talks of the list each set the var to a value another
  needs, may be a list played in order. A list where only some pairs clash, or with a content that
  is not a talk, fits no comb or several. A step with no accept row: a row holding only a comb has
  no accept cond, which accepts the step at login, so it waits on its accept data (079).
- **Detector.** `ShapeKind::VarBranchAnd` (D12), `Derived`, with no anchor; blocking when the
  list is a finish list and the step is on the `finishParent` path. Like D11 it skips a step with
  no accept row. `shape/begin.rs` reads the begin conds: each var cond's state is tried at its
  value and one either side, up to 4,096 states a pair, past which the pair counts as no clash.
- **Widened (11-28).** The rule as first written read a talk's begin conds only as one cond or
  `LOGIC_AND`, one var at a time, so main 76085's 7608502 stayed AND and never finished (test run
  L24-1): its talk 7608502 begins on 7608502 live and any of global vars 7605202 to 7605204 at 0
  (`LOGIC_A_AND_ETCOR`), talk 7608511 on all three at 1, and no single var clashes. That the
  vars are set only by the main's hidden plot steps did not matter, as the chain test reads the
  talks' own finish execs.

Tests: real pack, in `crates/open-shen-player-quest/tests/pack.rs`, that a sample of B7 steps
(quest var, global var with a first-meeting talk, gender, a fail list, a former `Official` row)
reads `LOGIC_OR`, that talk 2402102 alone finishes a forced 2402101, that no step with an accept
row reports D12, and that each step the widening adds finishes, once forced, on the last talk of
its list alone. Unit: the begin cond reads in `shape/begin.rs`, and D12's fixtures in `shape.rs`
(a finish list that fires and blocks, a fail list that fires without blocking, quiet under
`LOGIC_OR`, still flagged with a first meeting, quiet with two talks feeding each other, with two
talks that can begin together and on a rowless step). In-game: QST-94 (76085), QST-276.

### Dialog branch combs

An assumption, pending the maintainer's answer to q253 (Open questions). B7's rule needs the
talks' begin conds to clash; talks a dialog branches into often share the same begin conds, so B7
leaves them. Such a list reads AND and never holds: main 4012's 401203 finishes on talks 401225
and 401226, the two choices talk 401203's dialog runs on into, and the client plays only the one
picked. Batch B8 gives these lists `LOGIC_OR`:

- **Rule.** A finish or fail list of two or more `QUEST_CONTENT_COMPLETE_TALK`s whose talks are
  all in the `nextTalks` of one talk, where no talk of the list runs on into another through
  `nextTalks`. The list has no comb from the 7.2 data or any overlay row, official 3.4 to 4.0
  hold no comb over the same contents, and the step has an accept row. The row is `Inferred`.
- **Evidence.** Official 3.4 to 4.0 hold 89 lists whose talks share a `nextTalks` parent in the
  7.2 talk table: 86 `LOGIC_OR` (68 finish, 18 fail), 2 `LOGIC_AND` (1010037, 4112711) and 1
  `LOGIC_A_AND_B_AND_ETCOR` (7081020). All three that are not `LOGIC_OR` hold a talk that runs on
  into another of the list, as does one `LOGIC_OR` list (7081019); the 85 without one are all
  `LOGIC_OR`.
- **Left out.** A list where one talk runs on into another may be played in order, so it keeps
  AND. A step with no accept row waits on its accept data (079), as in B7, since a comb-only row
  would accept it at login.
- **Detector.** `ShapeKind::DialogBranchAnd` (D11), `Derived`, with no anchor; blocking when the
  list is a finish list and the step is on the `finishParent` path. It reads `TalkRow::next_talks`
  and `TalkTables::led_from`, the talks whose `nextTalks` name a talk.

If the answer is `LOGIC_AND`, B8's rows are withdrawn and D11 becomes a server-only data target
list.

Tests: unit fixtures in `shape.rs` (a finish list that fires and blocks, a fail list that fires
without blocking, quiet under `LOGIC_OR`, with a talk running on into another, and on a rowless
step); real pack, in `crates/open-shen-player-quest/tests/pack.rs`, that no step reports D11 and
that each B8 step finishes, once forced, on the last talk of its list alone. In-game: QST-276.

### Static chain check

The human's direction (2026-11-28): validate the server-side part of every quest chain up to 3.x
by static analysis instead of playing it, and list the client-dependent links separately for a
later, narrower in-game pass. The shape check reads the rows; this check runs them through the
server's own quest code, one main at a time, with the client's part assumed.

**What it reads.** The pack's quest area: main and sub quest rows (order, `finishParent`, gain
items), accept conds and combs, begin execs, finish and fail contents with their combs, finish and
fail execs, the talk table with its begin conds and finish execs, quest vars and global vars, and
chapters (their level gate). The scene groups the pack's `Scripts/Scene/` holds, for the exec
check only.

**Classes.** Every accept cond, finish or fail content and talk begin cond is one of:

- **Server**: settled by the server's own state, read by the real cond and content handlers:
  quest state (`STATE_EQUAL`, `STATE_NOT_EQUAL`, `QUEST_STATE_*`, `STATE_INTERVAL`), quest vars
  some exec or talk exec writes, global vars, `ADD_QUEST_PROGRESS`, time vars, player level, open
  state, and items this main's gain items grant (or any "less than" item check).
- **External**: a server cond or content on another main's quest, quest vars or time vars, or on
  a global var, `ADD_QUEST_PROGRESS` id or item only another main's execs or gain items write. Assumed to hold: the
  walk covers one main, and the main it waits on is walked on its own.
- **Client**: everything else: talks the client completes (`COMPLETE_TALK`, `COMPLETE_ANY_TALK`),
  `FINISH_PLOT`, Lua notifies a group raises, region enters, gadget, trigger, monster and room
  events, dungeons, item givings, co-op save points, game time, client requests, items no step
  grants, and quest vars no exec writes (the 7.2 client's quest Lua writes those through
  `QuestUpdateQuestVarReq`; official 3.4's group Lua has no var setter, 7.2's sets global vars
  (Group, below), and global vars have no client writer). Each one is a **touchpoint** of its
  step.
- **Group**: a global var no exec or talk exec writes whose 7.2 `QuestGlobalVarConfigData` row
  lists groups (7.2 key `HHPODGKCNCF`, read as `groups`; 017): server group Lua writes it, as
  official 3.4's group var writes go, so it needs those groups' scripts (079,
  `#server-group-block-and-scene-lua`). An assumption, the orchestrator's decision (2026-11-28):
  the walk counts it true once, like a Client event, and records a **server-data** touchpoint
  naming the groups, kept apart from the client touchpoints. A read global var with neither a
  writer nor a group stays Server and stalls `GlobalVarNeverSet`.

**What it simulates.** A fresh player at level 60 (past every chapter's level gate) in a real
world built from the crate's plugin, per main:

1. The first step (the main's first entrance, else its lowest `order`) is accepted as a GM accept
   would; its own accept conds are the previous main's business. A hangout's first step enters
   its coop first, since official `canAcceptCoopPointNormalQuest` refuses a point's quest outside
   it: the main's earliest point upstream of the step's (the point the step starts, else the
   first it belongs to) is unlocked and counted reached, then started as `StartCoopPointReq`
   starts it, which accepts the point's quest; the points before it are other mains'.
2. Repeat, one action at a time, settling the world after each; each pass goes lowest `order`
   first, and the first pass with an action wins:
   - a step never accepted whose accept conds hold without a player action, its External conds
     counted true, is accepted (the normal accept path when only Server conds are involved,
     else as a GM accept), so steps co-accepted on one event are all live before any of them
     moves. A Client cond other than a Lua key, once counted true for an accept (or held by
     the first step's accept row), is a state and holds for every later accept without a
     player action: `QUEST_COND_DAILY_TASK_START` holds for each step of the daily task, so
     official's co-accepted steps all go live on the event that accepts them;
   - a live step's unmet finish content of class Client fires: a talk through `on_talk` (its
     finish execs run, as official), only while its begin conds hold; a plot through
     `finish_plot` and a Lua key through `lua_notify`, as many times as the content's count
     still needs; any other content has its counter set to its count and the step's state
     checked. An External content is set the same way. A talk whose begin conds lack only a
     `QUEST_COND_QUEST_VAR_EQUAL` on an unset var of the main no exec writes has that var set
     first, as the 7.2 client's quest Lua sets it through `QuestUpdateQuestVarReq` (a Client
     touchpoint of the step); a var a played talk's begin conds read is left as it is, so
     `ExclusiveTalks` still stands;
   - a step whose accept needs a Client cond is accepted the same way, through its talk or Lua
     key when the cond is one;
   - a talk of the main that no content names but whose finish exec writes a var is played, as
     a player takes the optional talks a later talk's begin conds count, also while no step is
     live and a pending step waits on the var;
   - a live step whose finish exec rolls a quest back (`ROLLBACK_QUEST`,
     `ROLLBACK_PARENT_QUEST`) and writes no quest var, global var or progress fires only when
     nothing above moves: it is the branch a player declines, the "not now" plot that replays
     the step before it. A rollback that also writes a var is a hub's choice (each answer sets
     its var and returns to the hub) and keeps its place;
   - with nothing left, a step waiting on a time var lets eight days pass and fires the timers.
3. Client fail contents never fire (the player avoids them); Server ones fire on their own.
4. A talk, plot or Lua key fires at most once in a walk, as does each other content and each
   assumed accept, so a rollback that needs one again stops the walk.

**What it reports.** Per main: **reaches end** (its parent finishes) or **stalls** at a step with
a reason: `NoAcceptRow` (the step has no accept row, 079), `AcceptNeverHolds` (a Server accept
cond nothing satisfies), `GlobalVarNeverSet` (no exec or talk exec in the pack writes it),
`GivingNeverOpened` (the step finishes on `QUEST_CONTENT_FINISH_ITEM_GIVING [g]` and no begin,
finish or fail exec in the pack opens g, so the hand-in never comes; Design, "Item giving
activation"; activity conds are not read, since no 7.2 step hands in to a giving only an activity
opens),
`TalkMissing`, `TalkNeverBegins` (its begin conds never hold), `Spent` (the talk, plot, Lua key
or content was used before the step was live), `ExclusiveTalks` (an AND over talks whose begin
conds clash), `ContentNeverHolds`, `Failed` (a step failed on a Server content),
`NoFinishParent` (every step ended, none finished the parent) and `Cycle` (the stalled step is in
an accept cycle, was live again after a rollback, or the settle guard tripped). Talk begin conds
are classed against the walked main, so a talk of another main gated on that main's steps counts
them External. Every reason names the cond or content kind. Also per main: its touchpoints per step, its External
assumptions, its server-data touchpoints (Group), the talks whose finish exec the server
refused (no quest hears those), and its
broken execs: a `ROLLBACK_QUEST` to a quest with no row, or a group exec
(`REFRESH_GROUP_SUITE`, `REGISTER_DYNAMIC_GROUP`, `REGISTER_DYNAMIC_GROUP_ONLY`,
`UNREGISTER_DYNAMIC_GROUP`, `REFRESH_GROUP_MONSTER`, `NOTIFY_GROUP_LUA`) naming a group the pack
has no script for; those do not change the outcome. Mains are split by era: **3.4** when some
step carries an `Official` accept row (Evidence, class 2), else **later**.

`open-shen-player-quest`, new module `chain.rs`:

```rust
pub enum Era { Official, Later }
pub enum Class { Server, External, Client, Group }
pub enum Touch { Talk(TalkId), Plot(u32), LuaNotify(Box<str>), Content(Box<str>), Cond(Box<str>),
    GroupVar { var: u32, groups: Box<[u32]> } }
pub struct Touchpoint { pub quest: QuestId, pub touch: Touch }
pub enum Stall { NoAcceptRow, AcceptNeverHolds(Box<str>), GlobalVarNeverSet(u32), GivingNeverOpened(u32),
    TalkMissing(TalkId), TalkNeverBegins(TalkId), ExclusiveTalks(TalkId), Spent(Touch), ContentNeverHolds(Box<str>), Failed, NoFinishParent, Cycle }
pub enum Outcome { ReachesEnd, Stalls { step: QuestId, stall: Stall } }
pub enum Missing { Quest(QuestId), Group(u32) }
pub struct ExecFinding { pub main: MainQuestId, pub quest: QuestId, pub kind: QuestExecType,
    pub missing: Missing }
pub struct ChainReport { pub main: MainQuestId, pub era: Era, pub outcome: Outcome,
    pub touchpoints: Vec<Touchpoint>, pub external: Vec<Touchpoint>,
    pub server_data: Vec<Touchpoint>, pub waits: u32,
    pub refused_talks: Vec<TalkId> }
pub struct ChainCheck { .. }
impl ChainCheck {
    pub fn new(data: Arc<ResourcePack>) -> Self;
    pub fn walk(&self, main: MainQuestId) -> ChainReport;
}
pub fn era(tables: &QuestTables, main: MainQuestId) -> Era;
pub fn broken_execs(tables: &QuestTables, main: MainQuestId, groups: &BTreeSet<u32>) -> Vec<ExecFinding>;
pub fn render_json(reports: &[ChainReport], execs: &[ExecFinding]) -> String;
```

The `quest_chain_check` example walks every main, writes
`docs/data/quest-chain-check.md` (the regenerate command on its first lines; the
counts, the 3.4 stalls one per line, the later stalls by reason, the touchpoint totals by kind,
the global vars group Lua writes, one per line with their groups and steps) and the full
per-main, per-step JSON to a path given on its command line.

Kinds are excel names (`QUEST_CONTENT_GADGET_STATE_CHANGE`), so an unknown type reads too; a
kind this build does not know is Server, and its step stalls on it, as the server would.

Tests, unit, in `chain.rs` over hand-built packs, seen failing on `todo!()` first: a chain of
plots that reaches its end, a step waiting on a global var no exec sets, a quest var no exec
writes counted the client's touchpoint, a talk-finished step whose talk
exec sets the var the next step waits on (the talk listed as its touchpoint), an AND over two
talks whose begin conds clash, and the broken exec parse (a rollback to a rowless quest, a
refresh naming a group with no script); Group: a step waiting on a global var only group Lua
writes is a server-data touchpoint naming the group, and one whose accept cond reads such a var
is accepted on it. Giving: a step finished on a giving nothing opens stalls `GivingNeverOpened`,
and one whose begin exec opens it reaches its end, the hand-in its touchpoint. Hangout: a chain
from its start point, one from a middle point's quest and one whose first step sits at a later
point than the main's earliest all reach their end. Walk: steps co-accepted on a client state
cond are all live before one moves, a step rolling its chain back is driven after the step that
moves on, a talk beginning on a quest var only the client writes is played once it is set, and a
side talk setting the var a pending step waits on is played with no step live. Real pack, in `tests/pack.rs`: the check walks every main of
`OPEN_SHEN_TEST_PACK` and some 3.4 main reaches its end, and 70067's 7006731 is a server-data
touchpoint on global var 7006702 of group 610301006, not a `GlobalVarNeverSet` stall. No in-game
check for the check itself;
its in-game follow-up is the touchpoint list (QST-279).

### Accept conds from quest text

Batch B11 fills steps that have no accept row at all (079's placeholders) where what the quest
text says about a main's prerequisites, the way the card game's skills were read from their card
text, matches official 3.4's rows in the large majority. Human direction (2026-11-28): derive the
accept conds of post-3.4 quests from the client's English text map and the wiki, calibrated on
the mains official 3.4 holds before any row is trusted.

What states a prerequisite, and how it maps:

| Field | Says | Cond |
|---|---|---|
| `suggestTrackMainQuestList` of main A naming B (client) | B is offered once A ends | `QUEST_COND_STATE_EQUAL [A's finishParent step, 3]` on B's first step |
| Wiki quest infobox `prev` (the part before, in a series) | the same | the same |
| Wiki quest infobox `requirement`: "Complete X", "Complete step n of X", "Reach Adventure Rank n" | X finished, X's nth shown step finished, a rank | `STATE_EQUAL [X's finishParent step, 3]`, `[nth shown step, 3]`, `QUEST_COND_PLAYER_LEVEL_EQUAL_GREATER [n]` |
| A shown step right after a shown step, by `order` (client) | play it next | `STATE_EQUAL [previous step, 3]` (the seed's chain, R0's shape) |
| Chapter `needPlayerLevel`, chapter and unlock text | the chapter's own gate | none: `chapter::can_start_parent` already gates on it, and only 31 of official 3.4's 2,125 entrances carry a level cond |

- A main's first step (`order`, then id) takes the conds of its main's facts; a named main with no
  single `finishParent` step, an unknown main, or a requirement naming anything else (a talk, a
  wait, an event stage, a story key) settles nothing, and an incomplete wiki requirement also
  vetoes the client's link.
- Two client mains that suggest each other are siblings, not prerequisites, and are left out.
  A wiki page holding several mains gives its requirement to the first and resolves, as a
  prerequisite, only when it holds one.
- The English text map resolves about half the main titles and no chapter text, so it adds no
  fact of its own beyond the titles that find the wiki pages; the wiki infobox `id` finds the rest.

Calibration (`accept_text::calibrate`) runs each rule over the 2,084 mains official 3.4 holds with
their 7.2 step set, whose pack rows are official's (Evidence, class 2), and counts an exact match
when the predicted conds equal the row's as a set under an AND comb. A rule writes rows for a main
kind (Archon, story, hangout, event, world, commission) and source only at 85% or more over at
least 20 cases (`TRUSTED_PERCENT`, `MIN_CALIBRATION_CASES`); under the text and wiki method a
trusted complete wiki requirement comes first, then the client's link.

| Rule, kind | Client (text only) | Wiki | Text and wiki |
|---|---|---|---|
| First step, Archon | 92 of 103 (89%) | 87 of 99 (88%) | 89 of 101 (88%) |
| First step, story | 84 of 87 (97%) | 80 of 88 (91%) | 83 of 91 (91%) |
| First step, hangout | 2 of 59 | 2 of 48 | not written |
| First step, event | 17 of 53 | 13 of 49 | not written |
| First step, world | 16 of 55 | 70 of 274 | not written |
| First step, commission | none | 0 of 30 | not written |

The wiki's `requirement` field, the one that names prerequisites in words, matches official in 16
of 154 world quests and none of the 15 commissions it covers: official starts those on a talk, a
region, an activity or a var, which no text names. Its `prev` field carries the Archon (87 of 98)
and story (80 of 85) results.

| Next shown step | Per step | Per main (every such step right) |
|---|---|---|
| Archon | 698 of 794 (88%) | 78 of 115 (68%) |
| Story | 825 of 951 (87%) | 82 of 127 (65%) |
| Event | 779 of 900 (87%) | 54 of 100 (54%) |
| Hangout | 419 of 537 (78%) | 50 of 93 |
| World | 2,399 of 3,244 (74%) | 284 of 554 |

The misses are steps official co-accepts with the one before (the shape check's business) or
accepts on an earlier step. A hidden step, or a shown one after a hidden one, matches the chain in
under half the cases and is never written.

The batch rule (Offline rules) applies per main: a main whose rows add any shape finding, make one
blocking or close an accept cycle keeps no row. Tool:
`cargo run -p open-shen-player-quest --example quest_accept_from_text -- <pack>
crates/open-shen-player-quest/examples/quest_accept_text_facts.json [rows.json]` prints the
calibration, the pack's cycles and shape summary, and writes the rows. The facts file holds only
ids and ranks, regenerated locally from the client's English text map, the 7.2 quest tables and
the wiki's quest pages; no wiki prose is kept.

Tests: unit, in `accept_text.rs`, seen failing on `todo!()` stubs first: the first step waits on
each named main's single ending and the rank, two endings or an unknown main settle nothing, the
wiki over the client and its incomplete veto, the nth shown step, the next shown step rule and
its hidden cases, hangouts told by their coop series, calibration per source and only on exact
conds, the 85% over 20 gate, rows only for rowless steps of trusted cells, and the row format.
In-game: QST-280.

### Item giving activation

A step finished by `QUEST_CONTENT_FINISH_ITEM_GIVING [g]` needs giving g active before the hand-in
talk (which begins on `QUEST_COND_ITEM_GIVING_ACTIVED [g]`) is offered. Official opens a quest
giving only through `PlayerGivingComp::activeItemGiving`, called from
`QUEST_EXEC_ACTIVE_ITEM_GIVING` in `PlayerQuestComp::execAction`, from an activity's
`NEW_ACTIVITY_ACTION_ACTIVE_ITEM_GIVING`, and from `onItemGivingReq` to reopen a finished
repeatable giving marked `is_reset`. `GivingExcelConfig` has no always-active field, and the
daily task code opens no giving (hk4e-sources); `activeGadgetItemGiving` opens gadget givings
only. So no server rule stands in for the exec, and the giving must come from the quest data.
The 7.2 client carries finish and fail execs but no begin execs, so where the seed has no begin
exec the giving never opens and the step never finishes (test run L24-3: 24018 at 2401805, 25022
at 2502202, both commissions).

Official 3.4's quest excel holds 442 steps finished on a giving (450 giving contents). Where it
activates each step's giving:

| Activated by | Steps | Of them in commissions |
|---|---|---|
| The step's own begin exec | 393 (89%) | 87 |
| Another step's begin exec | 37 | 5 |
| A finish exec (the step before, mostly) | 10 | 4 |
| Nothing | 2 (7101614, 7214025) | 0 |

The 7.2.0-wave49 pack holds 584 such steps (594 contents); for 142 of them (144 givings, 97
mains) nothing activates the giving: no begin exec in any accept row, no finish or fail exec of
any step, and no activity exec (the activity conds open other givings only).

- **Rule R9, giving activation.** A step finished on giving g that nothing in the pack
  activates gets the begin exec `QUEST_EXEC_ACTIVE_ITEM_GIVING [g]`, one per such giving in its
  finish list order, so g opens as the step is accepted. Its row restates the seed's accept cond
  and `seededFrom`, or keeps the earlier `Inferred` row's fields, and is `Inferred`.
- **Left out.** A step with no accept row: an exec does not accept it, so it waits on its
  accept data (079), 30 steps in 26 mains. 7101614 and 7214025 keep official 3.4's rows, which
  open nothing either.
- Activating the step's own giving instead of opening it a step earlier, as official does for the
  other 47, offers the hand-in talk once the step is live, which is when its objective shows.

Batch B12: 110 `Inferred` rows over 72 mains, 101 new (FanSeed rows restated) and 9 earlier
`Inferred` rows that gain the exec. No unit test: the rows are data, and the exec, the cond and
the hand-in are already built and tested (059, QST-106, QST-107); the real pack tests run on the
pack built with them. In-game: QST-281.

Batch B15 (12-03): R9 again, over the rows written after B12, so a step whose newer row carries
no begin exec gets one. Official 3.4 re-measured on its quest excel: of 446 steps finished on a
giving, 393 (88%) open it in their own begin exec, 37 in another step's, 10 in a finish exec and
6 never (7101614, 7214025 and random quest 30026's four, whose giving is a template). **Agent pick: no new rule R12**, since R9 already is "the step
opens its own giving". B15 writes 6 `Inferred` rows (7007701, 7081901, 7082001, 7509101,
7524008, 7727202). Its seventh row (12-03, the coordinator's decision, built on the assumed
answer): 7417902 (main 74179) takes R9's begin exec `QUEST_EXEC_ACTIVE_ITEM_GIVING [7417902]`,
the giving its `FINISH_ITEM_GIVING` names, and keeps every other field of its `Recorded` row; R9
adds only the begin exec to a `Recorded` row. Left out: the 10 steps with no accept row. The
chain check names what is left (`GivingNeverOpened`, "Static chain check").

### Finish execs in the accept rows

Official 3.4 keeps one finish exec list per step (`QuestExcelConfig::finish_exec`) and runs it in
`Quest::finish` after the `quest_item_id_list` grant, before the step's notify (hk4e-sources
`quest.cpp`). The 7.2 client's steps carry a `finishExec` list too, which the server already runs
in that place (`lifecycle.rs`, `end`). For the steps older client data holds, it is the whole
list: AstaPS-Resource's `BinOutput/Quest/` and the 7.2 binout name the same finish exec types on
33,211 of the 33,214 steps both hold. A finish exec a later step's client list lacks, such as an
item giving server-only data shows opening as the step before finishes (the way 10 of official 3.4's
442 giving steps are opened), had no row to land in: `QuestAcceptRow` refused the key.

- A `Server/QuestAccept.json` row may carry `finishExec`, shaped as `beginExec` is:
  `[{"type": "QUEST_EXEC_ACTIVE_ITEM_GIVING", "param": ["2402102"]}]`, typeless padding dropped.
  Optional; a row without it changes nothing.
- `attach_accept` appends the row's finish execs to the step's own `finish_exec`, so every reader
  of that list sees them: the finish itself (after the gain items, before the list update, as
  official), the gate, the shape and chain checks, `locks_point`. The begin execs need no merge,
  since the 7.2 client carries none; the row's list is the step's.
- **Agent pick: after the client's own.** Official runs one list in data order, and where a
  server-only exec sat in it is unknown. Appending keeps the client's order untouched; server-only
  data that shows an exec running earlier moves it.
- **Agent pick: an exec the client list already holds is dropped**, so a row restating the
  client's list never runs an exec twice (`QUEST_EXEC_ADD_QUEST_PROGRESS` counts each run).
  Repeats inside the row itself are kept.
- No 7.2.0 pack row carries `finishExec` yet; the resource pack adds the field with a
  `format_minor` bump when it first writes one.

### Group var writers

The global vars of "Static chain check", class Group, are written by their groups' Lua, which
the pack lacks (079, `#server-group-block-and-scene-lua`). `Server/GroupQuestVarWriter.json` is
a server resource holding those group var writes, one row per write:

```json
{"groupId": 610301006, "event": "gadget_state", "configId": 6001, "param": 201,
 "varId": 7006702, "op": "set", "value": 1}
```

- `event` names the group event: `gadget_state` (`EVENT_GADGET_STATE_CHANGE`, gadget `configId`
  entering state `param`), `monster_die` (`EVENT_ANY_MONSTER_DIE`), `gadget_die`
  (`EVENT_ANY_GADGET_DIE`), `monster_live` (`EVENT_ANY_MONSTER_LIVE`) and `gadget_create`
  (`EVENT_GADGET_CREATE`), each on member `configId`, and `group_load` (`EVENT_GROUP_LOAD`).
  `op` `set` writes `value`; `add` adds it, wrapping, as `QUEST_EXEC_ADD_QUEST_GLOBAL_VAR` does.
- Loader (017, `server/group_var_writer.rs`): optional, absent is empty, `deny_unknown_fields`,
  `QuestTables::group_var_writers`, a `MultiTable` keyed by group in file order. **Agent pick:** a
  non-zero `param` on any event but `gadget_state`, or a non-zero `configId` on `group_load`,
  fails the load, since the row shape gives both as 0.
- Runtime: world-group's `dispatch` runs `GroupEventHooks` with the group's id after the group
  has handled an event (its triggers evaluated), for every event it handles, trigger or not.
  script-player-quest's hook writes each matching row through player-quest's `set_global_var`,
  so `QuestGlobalVarNotify`, the global var accepts and the contents run as for an exec write.
  A group with no script never loads, so its rows wait on one.
- **Scene owner only.** Official 3.4's ScriptLib has no global var setter; its quest writes from
  group Lua (`AddQuestProgress`, `ActiveGadgetItemGiving`) go to the scene owner
  (`Scene::getOwnPlayer`), so in co-op a group event writes the world owner's var, never a
  guest's.
- Tests: resources (the three sample rows, an unknown field, the param checks; the file absent,
  read and refused in `tests/load.rs`); script-player-quest (each event kind, a row on another
  member or state writing nothing, `set` against `add`, a guest's var untouched). In-game:
  QST-288, on a pack with a row and a script for its group (the 7.2.0 pack has neither).

## Persistence

None.

## Events and intents

None.

## Packets

None sent or handled. The packets are listed in Design, "Settling packets".

## Data

| Table | Source | 7.2 status |
|---|---|---|
| `Server/QuestAccept.json` | resource pack repository overlay | present; 98% chain-shaped (Measurements) |
| `BinOutput/Quest/<id>.json` | animegamedata2 | present; `order`, `showType`, `finishParent`, `subIdSet`, finish and fail contents and execs read |
| `ExcelBinOutput/TalkExcelConfigData.json` | animegamedata2 | present, 45,699 talks with `beginCond` and `beginCondComb`; the server reads neither yet |
| `ExcelBinOutput/MainQuestExcelConfigData.json` | animegamedata2 | present; `type` (blank for AQ) orders the batches |
| Official accept conds, combs, begin execs | official server only | official 3.4's in the overlay for the mains it holds unchanged (Evidence, class 2); missing for the rest, `079_SERVER_DATA.md#quest-accept-data` |
| Client quest Lua (`luaPath`) | 7.2 client | not in the pack; client recovery, a hint at most |

## Tests

Unit tests in `shape.rs`, over fixture tables from `testing.rs`, written against `todo!()` stubs
first:

- `finished_before_closes_over_and_rows`, `finished_before_intersects_or_rows`,
  `finished_before_survives_a_cycle`, `finished_before_is_none_without_a_row`.
- One firing and one quiet fixture per kind: `a_counter_accepted_after_its_producer_is_late`,
  `a_counter_accepted_with_its_producer_is_not`, `a_talk_needing_a_finished_step_live_gates`,
  `an_or_talk_group_the_rows_serialize_is_parallel`, `a_watcher_its_anchor_waits_on_deadlocks`,
  `a_fail_on_a_step_finished_before_accept_fails_at_accept`,
  `a_fail_on_a_sibling_s_finishing_talk_is_a_branch`,
  `a_chained_second_finish_parent_is_unreachable`, and the hint kinds.
- D9 and D10: `a_fail_on_the_entrance_past_a_rowless_step_fails_at_accept`,
  `a_fail_on_a_step_the_rules_co_accept_fails_at_once`,
  `a_fail_on_a_step_the_rows_co_accept_fails_at_once`,
  `a_fail_on_a_live_step_nothing_co_accepts_is_not_flagged`; D9's quiet fixture joins
  `each_kind_s_co_accepted_fixture_is_quiet`. Real pack:
  `the_b6_fail_content_mains_report_no_fail_kind` (7401414 and 7401417 were `FailPastRowless` on
  7401401, 7424602 `FailOnCoAccepted` on 7424603, until their rows were put right).
- `a_step_parked_behind_one_nobody_finishes_has_no_finding`: a row waiting on 99902 never starts, so
  its shape says nothing.
- `a_never_finishing_side_step_off_the_finish_parent_path_is_not_blocking`.
- `a_co_accepted_row_clears_its_finding`: the R1 fix of a fixture main leaves no finding.
- Talk rows: `talk_begin_conds_drop_blank_padding` in `open-shen-resources`.
- The `Recorded` label: `every_source_label_the_pack_writes_parses` in `open-shen-resources`;
  an unknown label is refused by name: `an_unknown_source_label_is_refused_by_name`.

Real pack tests in `crates/open-shen-player-quest/tests/pack.rs`, one group per batch, like the
statue and ascension tests: each fixed main is startable, its co-accepted steps are live together
after the anchor's event, a counter reaches its count, and the parent finishes when its steps are
finished in data order. `shape` over the real pack reports no strong finding for the batch's
mains.
B7's: `the_b7_branch_talk_lists_read_logic_or`,
`talk_2402102_alone_finishes_a_forced_2402101`,
`no_step_with_an_accept_row_reads_and_over_talks_no_var_state_begins_together` and
`each_widened_b7_step_finishes_on_the_last_talk_of_its_list_alone` (Design, "Branch talk
combs"); unit: `a_finish_list_of_talks_no_var_state_begins_together_under_and_blocks`,
`a_fail_list_of_var_branch_talks_under_and_never_blocks`,
`var_branch_talks_under_or_are_not_flagged`,
`a_first_meeting_setting_the_var_its_repeat_needs_is_still_flagged`,
`var_branch_talks_each_setting_the_var_the_other_needs_are_not_flagged`,
`a_list_two_of_whose_talks_can_begin_together_is_not_flagged`,
`a_rowless_step_s_var_branch_talks_are_not_flagged`, and the begin cond tests in `shape/begin.rs`.
B8's: `no_step_with_an_accept_row_reads_and_over_one_dialog_s_branches` and
`each_b8_step_finishes_on_the_last_talk_of_its_dialog_branch_list_alone` (Design, "Dialog branch
combs"); unit: `a_finish_list_of_one_dialog_s_branches_under_and_blocks`,
`a_fail_list_of_one_dialog_s_branches_under_and_never_blocks`,
`one_dialog_s_branches_under_or_are_not_flagged`,
`branches_where_one_talk_runs_on_into_another_are_not_flagged`,
`a_rowless_step_s_dialog_branches_are_not_flagged`.
B9's and B10's: `the_b9_mains_keep_no_derived_finding`,
`each_b9_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps`,
`the_b10_mains_keep_no_derived_finding`,
`each_b10_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps` and
`a_forced_rowless_anchor_accepts_the_step_waiting_on_it_live` (74091's 7409112 on 7409101).
B13's: `the_b13_mains_keep_no_derived_finding` and
`each_b13_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps`.
B14's: `the_b14_mains_keep_no_derived_finding`,
`no_b14_sub_id_set_main_keeps_a_serialized_sub_id_set` and
`each_b14_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps`.
B15's, like B12's, none: the chain check's `GivingNeverOpened` names any step left unopened.

T3's (Design, "Finish execs in the accept rows"), written against `todo!()` stubs first: in
`open-shen-resources`, `an_accept_row_reads_finish_execs_and_drops_their_padding`,
`an_accept_row_s_finish_execs_follow_the_binout_s_own_and_skip_its_repeats`, and the fixture
pack's 90102 in `the_minimal_fixture_pack_loads_every_area`; in `open-shen-player-quest`'s
`quest_flow.rs`, `an_accept_row_s_finish_exec_runs_after_the_step_s_own_as_it_finishes` on that
fixture pack (the binout sets global var 9001 to 1, the row's exec to 2). In-game: QST-283.

In-game checks, per batch, unticked under the batch's feature in `docs/CATALOGUE.md` (QST-88 to
QST-94, QST-224, QST-225, QST-276 and QST-278): play each fixed main from its entrance on a fresh
or prepared account, and see its parent finish and the next main start. A batch of more than ten
mains records one check per main for its AQ and LQ mains and a sample of three for the rest; B9
and B10 record one check per rule, on a short main a tester can force-start.

## References

- hk4e-sources 3.4 `gameserver/src/player/quest/player_quest_comp.cpp`: `execAction`'s
  `QUEST_EXEC_ADD_QUEST_PROGRESS` case (progress through `updateQuestContentProgress`, live quests
  only), `triggerPostQuest`, `tryAcceptQuestByCond`, `notifyAllQuest` (every quest in the map).
- AstaPS-Resource `tools/`: the flattened-chain diagnosis and the per-chapter repairs from older
  binouts (`fix_quest_prerequisites.py`, `fix_liyue_act1_branches.py`,
  `fix_chapter1207_prerequisites.py`, `audit_quest_prerequisites.py`).
- AstaPS `src/main/java/emu/grasscutter/game/quest/`: the per-region quest support classes that
  re-check or force steps (Reported evidence only).
- Resource pack repository: `overlay/README.md` (`QuestAccept` provenance),
  `overlay/7.2.0/QuestAccept.json`, `tool/src/build/overlay.rs` (whole-row replacement).

## Tasks

Priorities: P0 mains with a row on every step, which players reach today; P1 story mains (AQ,
then LQ); P2 IQ and EQ; P3 WQ. Within a priority, blocking mains first.

- [x] **B1 (P0).** Mains 1014, 1015 and 2009 by R2: 101407 with 101404, 101512 with 101511,
  101515 with 101506 (R0: 101510 then waits on 101506), 200926 with 200904 (R0: 200905 then
  waits on 200904). Withdrawn, no rows written: official 3.4 accepts every one of these six
  steps exactly as the seed does (Progress, 11-26). Real pack tests that the three mains end on
  their seeded rows when each shared talk follows its plot step's finish, that 101604 accepts and
  that 101301 waits on 101407; in-game checks QST-88, QST-224 and QST-225 decide the talk order.
- [x] **T1.** `TalkRow` begin conds; `shape.rs` with its tests seen failing first; `quest-report
  --shape`; the `quest_accept_shape` example and its wiki page; check the counts above (they may
  move by the batches already applied, record both).
- [x] **B2 (P0).** Mains 371, 398, 1029 and 11014 all take official 3.4's rows (Evidence, class
  2), so no rule runs over them: 371's `TalkGate` clears, and 398's, 1029's and 11014's
  `ParallelTalk` findings stay, as official 3.4 serializes those steps too. 398's counters 39805
  and 39806 take official's rows over their `Inferred` ones (on 99902's finish). D8-only 306,
  351, 356, 370 and 20101: no change; their hints go to the server-only data queue.
- [x] **B3 (P1).** The post-3.4 AQ mains official 3.4 does not hold, by R0 to R4 (R5 withdrawn):
  112 `Inferred` rows over 40 mains (4012 on 11-27); the 12 a rule could not settle go to C1
  (Progress, 11-26 and 11-27).
  The 7.2 reworks of mains official 3.4 holds (3022, 3031, 8009, 8011) keep the seed and go to
  C1 as well. Tests drive each main from a `force` accepted first step, as
  `a_forced_main_s_next_step_accepts_on_its_own` does.
- [x] **B4 (P1).** LQ, 137 mains with a strong finding (82 blocking); official 3.4's rows left 51
  (41 blocking). The post-3.4 ones, by R0 to R4: 111 `Inferred` rows over 37 mains; the 11 a rule
  could not settle go to C1 (Progress, 11-27). 13021, a 7.2 rework of a main official 3.4 holds,
  keeps the seed and goes to C1 as well; 487 and 11103 keep official 3.4's rows.
- [x] **B5 (P2).** IQ (129, 63 blocking) and EQ (70, 50 blocking); official 3.4's rows left 28
  IQ (19 blocking) and 32 EQ (22 blocking). The post-3.4 ones, by R0 to R4: 180 `Inferred` rows
  over 44 mains; the 13 a rule could not settle go to C1 (Progress, 11-27). 21034 and 21036, 7.2
  reworks of mains official 3.4 holds, keep the seed and go to C1 as well; 40089 keeps official
  3.4's rows.
- [x] **B6 (P3).** WQ (498, 286 blocking), in batches of about 50 by id; official 3.4's rows left
  238 (132 blocking). The 222 post-3.4 ones, by R0 to R4 in five batches
  (B6.1 to B6.5): 308 `Inferred` rows over 130 mains; the 92 a rule could not settle go to C1
  (Progress, 11-27). Ten 7.2 reworks of mains official 3.4 holds keep the seed and go to C1 as
  well; 999, 70516, 70660, 72266 and 73007 keep official 3.4's rows, 73285 a later version's.
- [x] **B7.** Branch talk combs (Design, "Branch talk combs"), every main type at once: 171
  `Inferred` rows over 125 mains; 28 steps with no accept row and 38 lists the rule leaves open
  go to C1 (Progress, 11-27). Widened to any begin comb and several vars at once, as shape kind
  D12: 13 more rows over 6 mains, 7608502 among them (Progress, 11-28).
- [x] **B8.** Dialog branch combs (Design, "Dialog branch combs"; an assumption pending q253),
  every main type at once: 49 `Inferred` rows over 36 mains; 12 steps with no accept row go to C1
  (Progress, 11-27).
- [x] **B9.** Chained anchors (R7) over the C1 mains whose finding steps had several anchors on
  different conds: 149 `Inferred` rows over 25 mains (Progress, 11-28).
- [x] **B10.** Rowless anchors (R8) over the C1 mains whose anchor has no row: 80 `Inferred` rows
  over 18 mains, 77128 with R7 too (Progress, 11-28). A `TalkGate` with no anchor has no official
  3.4 pattern and stays in C1.
- [x] **T2.** The static chain check (Design, "Static chain check"): `chain.rs`, the
  `quest_chain_check` example and its wiki page, run on the live pack (Progress, 11-28). QST-279.
- [x] **B11.** Accept conds from quest text (Design, "Accept conds from quest text"): 304
  `Inferred` rows for steps with no accept row over 190 post-3.4 mains (Progress, 11-28).
- [x] **B12.** Giving activation (R9; Design, "Item giving activation"): 110 `Inferred` rows over
  72 post-3.4 mains give a step the begin exec that opens the item giving it finishes on; 30
  steps with no accept row go to C1 (Progress, 11-28).
- [x] **B15.** Giving activation again (R9; Design, "Item giving activation"): 6 `Inferred` rows
  over 6 post-3.4 mains whose rows, written after B12, opened no giving, and R9's begin exec on
  7417902's `Recorded` row (12-03, built on the assumed answer); 10 steps with no accept row stay
  as they are (Progress, 12-03). QST-299.
- [x] **T6.** The chain check stalls a step finished on a giving nothing opens
  (`GivingNeverOpened`; Design, "Static chain check") (Progress, 12-03). QST-300.
- [x] **T3.** Finish execs in the accept rows (Design, "Finish execs in the accept rows"):
  `QuestAcceptRow` reads `finishExec`, and the loader appends it to the step's own finish execs
  (Progress, 11-28). QST-283.
- [x] **B13.** `subIdSet` sets and late producers (R10 and R11) over the C1 mains the rules left in
  an accept cycle or with a new `SerializedSubIdSet` hint: 65 `Inferred` rows over 9 mains; the
  anchor-loop, rowless-step and rowless-anchor mains, the no-anchor talk gates and 601, 70065,
  74131 and 76101 stay in C1 (Progress, 11-28).
- [x] **B14.** Follow-ups to B13: 37 `Inferred` rows over 13 non-blocking mains that R7 and R8
  settle now that B11 gave their anchors rows, and R10 over every other `subIdSet` set the rows
  split, 461 rows over 120 mains; 22 mains with a split set stay as they are (Progress, 11-28).
- [x] **T4.** The client touchpoint pass: each touchpoint kind of the chain check traced from its
  7.2 message to the server handler and checked against official 3.4's param mapping, one
  in-game check per kind (Progress, 11-28). QST-286.
- [x] **T4.** Group-written global vars in the static chain check (Design, "Static chain
  check", class Group): a read global var only group Lua writes is a server-data touchpoint, not
  a stall (Progress, 11-28).
- [x] **T5.** Group var writers (Design, "Group var writers"): `Server/GroupQuestVarWriter.json`,
  its loader and the runtime that writes the world owner's global var on the row's group event
  (Progress, 11-28). QST-288.
- [x] **C1.** The server-only data queue: every main left open by B1 to B6 and the 881 hint-only
  mains, AQ and LQ first, written into 079's quest accept entry as the server-only data list with
  the moments of Design, "Settling packets". EQ mains whose event has closed are listed as out of
  reach. Written after C2, from a pack with its rows (Progress, 11-30). QST-95.
- [x] **C2.** Against 079's quest accept rows: re-check a sample of derived mains (at least 398,
  1014, 2009, 3007, 70828) against them; a rule they contradict is withdrawn and its batches
  redone. 079's rows, all `Recorded`, fill rowless steps and replace seeded or rule rows; no
  rule is withdrawn (Progress, 11-30). QST-87, QST-96.

Each batch: run the shape check before and after, write the rows, the README sentence, the
tests, the in-game checks and a Progress line here, and a dated line under 079's entry.

## Open questions

- Answered (human, 2026-11-28: a new label, the recommended option): `source` for rows from
  server-only data: `Curated` (default until answered, so no format change) or a new
  `Recorded` value of `OverlaySource`, which needs a server change and a pack format bump? A new
  `Recorded` value, as Design, "Curated rows" now has it.
- Answered (human, 2026-11-28: "README sentence per batch (recommended)"): per-row provenance: a
  row field (`curatedFrom`, accepted and ignored by the server like `seededFrom`, behind a pack
  format bump) or the README sentence per batch (default until answered)? The README sentence
  per batch, as Design, "Curated rows" has it; no row field and no format bump.
- Dialog branch combs (q253, pending): does a finish list of talks that are all `nextTalks` of
  one talk, none running on into another, take `LOGIC_OR`? Built on that assumption (Design,
  "Dialog branch combs", B8), since AND leaves the step unfinishable and official 3.4 to 4.0 give
  all 85 such lists they hold `LOGIC_OR`; a `LOGIC_AND` answer withdraws B8's rows.
- Answered (human answer 2026-11-26): `TalkGate` (D2) stays `Derived`, as designed, though it
  fires on 1014, 1015 and 2009, whose rows official holds as they are; in the mains official 3.4
  matches its rows win over the seed, so no rule runs there (Evidence, class 2).

## Progress

- [11-22-2026] (21:47:45) Plan written from the audit of the 7.2.0 pack (resource `main` at
  `435cae1` plus `fix/quest-398-counter-accept`): 1,791 mains with a finding, 910 with a strong
  one, 529 blocking; of the 118 mains with a row on every step, 1014, 1015 and 2009 block. Docs
  only; no rows or code changed.
- [11-26-2026] (04:12:18) Accept cycles (Design, "Accept cycles") on
  `fix/resources-circular-seeded-quest-accepts`: `formula::accept_cycle` in `open-shen-resources`
  with its unit tests (seen failing on `todo!()` stubs first) and the real pack test against
  `tests/fixtures/accept-cycles.txt`. The 7.2.0 pack held 511 cycles; the resource pack's
  `fix/circular-seeded-quest-accepts` adds 748 `Official` rows that break 232 of them, 11019's
  among them, and 279 stay (079's quest accept entry, 11-26 line). The pack needs a rebuild to
  carry the rows; the fixture's second block lists the cycles they break, which a pack built
  before them still holds.
- [11-26-2026] (04:35:29) B1 withdrawn on `feat/player-quest-accept-audit-b1`: official 3.4
  accepts 101407 on 101404, 101515 on 101506, 101510 on 101515, 101512 on 101511, 200926 on
  200904 and 200905 on 200926 finished, exactly as the seed does, so R2 contradicts official for
  all three mains and no row was written (C2's rule: a rule official contradicts is withdrawn).
  On those rows a hidden step finishes only when the client's talk reaches the server after its
  plot step's `FINISH_PLOT`, the order official's rows imply; QST-88, QST-224 and QST-225 check
  it in game, and 079's quest accept entry lists the packets that settle it. Real pack tests
  `main_1014_ends_on_its_seeded_rows_and_101301_waits_on_its_end`,
  `main_1015_ends_on_its_seeded_rows_and_accepts_101604` and
  `main_2009_s_parent_finishes_on_its_seeded_rows` pin it (they pass on the unchanged pack, so
  there was no failing stage). 101301 still never accepts on its own: the gate holds main 1013,
  which uses `QUEST_CONTENT_ITEM_LESS_THAN_BARGAIN` (059 lists it, 060 has not built it).
- [11-26-2026] (04:35:29) T1 built on the same branch: `TalkRow::begin_cond` (`TalkCond`, string
  params with trailing blanks dropped) and `begin_cond_comb`, `SubQuestRow::show_type` and
  `sub_id_set` (017); `shape.rs` with 12 kinds (D6 has none: R6 says nothing here), tests seen
  failing first; `quest-report --shape [--main <id>] [--json]`; the `quest_accept_shape` example
  and `docs/data/quest-accept-shape.md`. `finished_before` follows a step's
  conds within its own main only (a step of another main counts but is not followed), which
  keeps the whole-pack run under a minute. Counts on the 7.2.0 pack built on 11-24 (findings,
  not steps, so a step with two anchors counts twice), plan value in brackets: 8,372 findings in
  1,785 mains [1,791], 1,215 with a derived one [910], 469 blocking [529]; LateCounter 320
  [558 contents], TalkGate 600 [542 steps], ParallelTalk 1,873 [423 steps in 222 groups],
  StateDeadlock 403 [384], StateNeverHolds 8 [8], FailAtAccept 285 [285], BranchTalk 218 [266],
  UnreachableFinishParent 434 [432], LateWatcher 1,182 [1,180], LostFail 423 [358],
  SerializedSubIdSet 937 [397 of 427 groups], HiddenWorldStep 1,689 [1,689]. ParallelTalk takes
  every `LOGIC_OR` talk a main owns, which the audit's scripts did not; derived mains by type:
  AQ 121, LQ 221, IQ 156, EQ 99, WQ 618; blocking: AQ 48, LQ 76, IQ 50, EQ 45, WQ 250.
- [11-26-2026] (04:35:29) B3 not started. Official 3.4 holds accept rows for many of the
  3.4-era AQ mains in B2 and B3 and they differ from the seed on some steps (371: 15, 398: 15,
  3007: 10, 3022: 28), so where official holds a main its rows, not R1 to R5, settle it. Which
  source wins is a question for the human before B2 and B3 go on; the post-3.4 AQ mains (600 to 606, 3035, 3036, 4001 and later) have no
  official row and stay on the rules.
- [11-26-2026] (06:05:00) Official 3.4 over the seed on `fix/resources-official-quest-accepts`
  (both repositories; decided 11-26 under the standing rule "official 3.4 wins, 7.2 where they
  disagree"): official 3.4's quest data, every accept table it holds (the 748 cycle rows read only
  one of them), the earliest version that holds a step. Of its 2,171 mains, 2,094 have the 7.2.0
  step set; in 1,021 of them 5,485 seeded steps differ and take official's row (with its comb: 252
  `LOGIC_OR`, 73 `LOGIC_A_AND_ETCOR`, 20 `LOGIC_A_AND_B_AND_ETCOR`, 14 `LOGIC_A_OR_ETCAND`; 225
  with no cond), as do 398's `Inferred` counters 39805 and 39806; 77 mains 7.2 reworked keep the
  seed. Accept cycles: 62 of the 279 go, one comes, 7308708, whose official row waits on its own
  finish (listed in the fixture with that cause), 218 left. Shape check, same 7.2.0 pack (11-24,
  748 cycle rows) before and after: 7,749 findings in 1,725 mains to 5,752 in 1,335; mains with a
  derived finding 1,128 to 861 (AQ 120 to 117, LQ 214 to 172, IQ 155 to 74, EQ 86 to 78, WQ 553
  to 420); blocking mains 351 to 259 (findings 839 to 615); by kind LateCounter 135 to 47,
  TalkGate 592 to 333, ParallelTalk 1,855 to 1,733, StateDeadlock 337 to 286, StateNeverHolds 5
  to 1, FailAtAccept 284 to 229, BranchTalk 218 to 92, UnreachableFinishParent 429 to 191,
  LateWatcher 1,142 to 867, LostFail 417 to 360, SerializedSubIdSet 730 to 476, HiddenWorldStep
  1,605 to 1,137. The official-row table in "Offline rules" comes from the same run.
  The cycle and shape checks ran on that pack with only `Server/QuestAccept.json` replaced.
  Found on the way: with these rows a fresh login settles about 835 to 877 capped signals in one
  round (375 to 415 before) and 99902's finish 1,079, over the 800 `SettleLimits` default, so
  `settle` drops the rest; the real pack tests that log in fresh, and 398's, trip it until the
  limit or the login pass changes (outside this plan; reported).
- [11-26-2026] (06:05:00) B2 done by official 3.4's rows (Tasks): no rule rows; 371 keeps no
  derived finding, 398, 1029 and 11014 only `ParallelTalk`. 398's counter test now finishes 99902
  first, then checks 39805 and 39806 live before 39801 accepts; seen failing on the pack before
  the rows (39805 not live after 99902) and passing with them once the settle limit is lifted
  (with the 800 default it trips at 99902's finish, as above).
- [11-26-2026] (06:05:00) B3 on the same branches: R0 to R4 over the 52 post-3.4 AQ mains with a
  strong finding other than `ParallelTalk`, 109 `Inferred` rows in 39 mains (QST-91 lists them),
  each main checked after its rows: no strong finding but `ParallelTalk` left, no new finding,
  and no accept cycle through it (24 cycles go). To C1: 601 (its rows leave it in the cycle with
  605 to 608), 605 (anchor 60505 has no row), 4005 (anchor 400501 has no row), 4012 (401217 has
  two anchors, 401203 and 401216), 4015 (401504 has four), 5018 (501801 has no row), 5024 and
  6001 (a talk needing a step finished that the rows accept later: 502421, 600115), 6000 (600012
  has two anchors), 6011 (its rows raise a new `SerializedSubIdSet` hint on 601110), 6015 (601521
  has two anchors), 6026 (anchor 602637 has no row), 8022 (anchor 802201 has no row). Tests:
  `the_b2_and_b3_mains_keep_no_derived_finding_but_parallel_talk` and
  `each_b3_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps`, seen failing
  on the pack with only the official rows (derived findings left in B3 mains; 4004, 4006, 5000,
  5017, 6007, 6027 and 7014 left open) and passing with the B3 rows too (settle limits lifted
  for that run); 7011 is left out of the second, since its 701139 and 701138 roll 701103 and
  701105 back as they finish and the seed chains 701105 after 701139. In-game checks: one per
  main under QST-91, none run.
- [11-26-2026] (07:11:06) Three more decisions of 11-26 under the same standing rule, on the same
  branches. `ParallelTalk` is a `Hint` (`ShapeKind::strength`, its test seen failing first), so
  the batch rule and B2/B3's test no longer except it. The 2,364 steps of the matching mains that
  official 3.4 holds but the seed had no row for take official's row (184 `LOGIC_OR`, 13
  `LOGIC_A_AND_ETCOR`, 7 `LOGIC_A_AND_B_AND_ETCOR`, 40 with no cond); 7066604, 7066704, 7066801
  and 7066901 wait on official cond 86, which has no known 7.2.0 name, and keep none (the 2,368
  counted them). The 4 ascension and 11 personal line first steps official 3.4 holds take its row
  whole: each ascension also waits on its main's hidden level step, and line 26's 1302001 waits
  only on 99902 finished, so the line test leaves line 26 out. Checked after each on the same
  7.2.0 pack (11-24) with only `Server/QuestAccept.json` replaced by every overlay row: 194 accept
  cycles after each, all listed, none new (the pack's `Extracted` rows already held the filled
  steps' conds; without them 192 before and after). Shape check, raw pack to the pack with every
  row: 7,749 findings in 1,725 mains to 5,675 in 1,328; mains with a derived finding 1,128 to 368
  (845 still counting `ParallelTalk`; AQ 19, LQ 51, IQ 28, EQ 32, WQ 238); blocking mains 351 to
  229 (findings 839 to 565); by kind LateCounter 39, TalkGate 311, ParallelTalk 1,732,
  StateDeadlock 267, StateNeverHolds 1, FailAtAccept 217, BranchTalk 89, UnreachableFinishParent
  186, LateWatcher 867, LostFail 357, SerializedSubIdSet 476, HiddenWorldStep 1,133. The fill
  adds one finding on a pack without those `Extracted` rows, a `TalkGate` on 4008933 (anchor
  4008917); the hand row swap moves no count. The settle cap is 4096 now (020), so the 7 real
  pack tests that tripped at 800 pass at the default; all 24 pass on the pack with every row. The
  wiki page is regenerated from that pack.
- [11-26-2026] (18:59:27) Official 3.4 over the seed confirmed (human answer 2026-11-26) on the
  resource pack branch `feat/resources-apply-human-answers-20261126`; "match" is the class 2 rule
  above (equal `subId` sets), which the rows already followed. Rechecked against official 3.4's
  rows and the 7.2.0 quest binouts: 2,125 mains in both, 2,084 match; in those, 6,187 seed rows are
  replaced by `Official` rows, 2,382 steps the seed lacks carry an `Official` row, and 7,254 seed
  rows are kept because official's conds and comb equal them (21,885 seed rows kept in all). No
  step of a matching main differs from official 3.4 but 7066604, 7066704, 7066801 and 7066901
  (cond 86, no row). The 13 personal line first steps whose `Inferred` row already was official's
  whole row are now `Official` (3 of them in official's cond order), so no `Inferred` row is left
  in a matching main. Ten mains official 3.4 lacks (19157, 19159, 19160, 19170, 19171, 73253,
  73266, 73285, 73320 and 79042) carry 47 `Official` rows from the later official rows the 11-26
  run read too, and 11 `Official` cycle rows sit in mains that do not match (3029, 3031, 73264,
  73294, 73305, 73307); both are left as built. The accept rows' conds did not change, so the
  shape and cycle counts of 11-26 (07:11:06) stand.
- [11-27-2026] (01:44:06) B1 closed on `feat/player-quest-item-less-than-bargain`: main 1013 is
  the only main in the 7.2.0 pack using `QUEST_CONTENT_ITEM_LESS_THAN_BARGAIN` (fail conds of its
  bargain steps 101303, 101307 and 101311), and 060 built that content as official 3.4 does
  (QST-259, 11-26), so the gate admits 1013 and 101301 accepts on 101407's finish. No code
  change; the real pack tests `the_bargain_main_is_startable` and
  `finishing_main_1014_s_last_step_accepts_the_bargain_main_s_entrance` pin it. QST-88 is built,
  with a new unticked in-game check that plays 101301 to its finish (talk 101301), not run.
- [11-27-2026] (01:55:16) B4 on `feat/player-quest-accept-audit-b4` and the resource pack's
  `fix/quest-accept-audit-b4`. Recount with `quest-report --shape --json` on the 7.2.0 pack of
  11-27, which carries every overlay row so far, B3's included: of B4's 137 LQ mains (82
  blocking), 51 keep a derived finding (41 blocking; 155 findings: BranchTalk 42, TalkGate 41,
  StateDeadlock 31, FailAtAccept 27, LateCounter 9, UnreachableFinishParent 5), so official 3.4's
  rows cleared the other 86. Of the 51, official 3.4 holds 487 and 11103 with rows equal to the
  seed's, so their `TalkGate` findings stay as 1014's do, and 13021 is a 7.2 rework of a main it
  holds (to C1). R0 to R4 over the other 48: 98 `Inferred` rows in 34 mains (10 more steps the
  rules move keep their seed row, whose cond already is the one they take), each main checked
  after its rows: no derived finding left, no new finding, and no new accept cycle (22 go). To
  C1: 11035, 13032, 15032, 15046 and 15050 (the anchor is the main's entrance, 1103501, 1303201,
  1503201, 1504601 and 1505001, which has no row), 13031 (1303110 has three anchors, 1303109,
  1303124 and 1303127), 14045 (1404513 has two, 1404516 and 1404517), 15000 (1500002 has three,
  1500003 to 1500005), 15006 (1500601 has two, 1500602 and 1500605), 15019 (the talks of 1501911
  and 1501912 need a step finished that the rows accept later), 15024 (1502415 has three, 1502411
  to 1502413), 16003 (1600308 has three, 1600307, 1600312 and 1600315), 16004 (1600406 has five)
  and 16010 (1601016 has two, 1601034 and 1601035). Shape check on that pack with only
  `Server/QuestAccept.json` replaced, before and after: 5,675 findings in 1,328 mains to 5,568 in
  1,319; mains with a derived finding 368 to 334 (LQ 51 to 17), blocking 229 to 202 (LQ 41 to 14;
  findings 565 to 515); LQ derived findings 155 to 86; accept cycles 194 to 172. Tests:
  `the_b4_mains_keep_no_derived_finding` and
  `each_b4_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps`, seen failing on
  the 11-27 pack (derived findings in the B4 mains; 13027, 14033, 14039, 15028, 15039, 19076 and
  19173 left open) and passing with the B4 rows; 14036 is left out of the second, since its
  1403603 and 1403606 roll 1403601 and 1403604 back as they finish. In-game checks: 14007, 14044
  and 15010 under QST-92, none run; they and the tests wait on a pack built with the rows. The
  wiki page is regenerated from the pack with them.
- [11-27-2026] (02:29:39) B5 on `feat/player-quest-accept-audit-b5` and the resource pack's
  `fix/quest-accept-audit-b5`. Recount with `quest-report --shape --json` on the 7.2.0 pack of
  11-27 that carries B4's rows: of B5's 129 IQ mains (63 blocking) and 70 EQ mains (50
  blocking), 28 IQ (19 blocking; 161 findings: UnreachableFinishParent 68, TalkGate 54,
  StateDeadlock 17, FailAtAccept 17, BranchTalk 5) and 32 EQ (22 blocking; 94 findings: TalkGate
  33, StateDeadlock 26, FailAtAccept 22, BranchTalk 9, LateCounter 3, UnreachableFinishParent 1)
  keep a derived finding, so official 3.4's rows cleared the others. Of the 60, official 3.4
  holds 40089 with its 7.2 step set, so its `TalkGate` on 4008933 stays on official's rows, and
  21034 and 21036 are 7.2 reworks of mains it holds (to C1); no later official version holds any
  of the other 57. R0 to R4 over those: 110 `Inferred` rows in 35 mains (7 more steps the rules
  move keep their seed row, whose cond already is the one they take), each main checked after its
  rows: no derived finding left, no new finding, and no new accept cycle (13 go). To C1: 24018,
  24022, 25025, 25026 and 25030 (the anchor is the main's entrance, 2401801, 2402201, 2502501,
  2502601 and 2503001, which has no row), 40113 (anchor 4011304 has no row), 24007 (its rows raise
  a new `SerializedSubIdSet` hint on 2400702), 24008 (2400812 has two anchors, 2400802 and
  2400807), 24009 (2400914 has two, 2400908 and 2400909), 24010 (2401005 has two, 2401006 and
  2401007), 24012 (2401213 has four, 2401205 to 2401208), 25018 (2501804 has two, 2501802 and
  2501803), 25019 (2501904 has two, 2501902 and 2501903), 25021 (2502102 and 2502103 anchor each
  other), 40097 and 40099 (the talks of 4009705 and 4009906 need a step finished that the rows
  accept later), 40109 (4010906 has two, 4010914 and 4010915), 40132 (4013206 has three, 4013214
  to 4013216), 40140 (4014013 has three, 4014014 to 4014016), 40190 (4019022 has three, 4019010
  to 4019012), 40192 (4019206 has three, 4019211 to 4019213) and 40197 (4019702 has three,
  4019703, 4019705 and 4019706). Shape check on that pack with only `Server/QuestAccept.json`
  replaced, before and after: 5,568 findings in 1,319 mains to 5,441 in 1,310; mains with a
  derived finding 334 to 299 (IQ 28 to 15, EQ 32 to 10), blocking 202 to 184 (IQ 19 to 15, EQ 22
  to 8; findings 515 to 464); IQ derived findings 161 to 95, EQ 94 to 56; accept cycles 172 to
  159. Tests: `the_b5_mains_keep_no_derived_finding` and
  `each_b5_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps`, seen failing on
  the 11-27 pack (derived findings in the B5 mains; 40139 left open) and passing with the B5 rows.
  In-game checks: 24021, 25032 and 40100 under QST-93, none run; they and the tests wait on a
  pack built with the rows. The wiki page is regenerated from the pack with them.
- [11-27-2026] (03:05:09) B6 on `feat/player-quest-accept-audit-b6` and the resource pack's
  `fix/quest-accept-audit-b6`, one resource commit per batch. Recount with `quest-report --shape
  --json` on the 7.2.0 pack of 11-27 that carries B5's rows: 238 WQ mains keep a derived finding
  (132 blocking; 572 findings: StateDeadlock 156, TalkGate 140, UnreachableFinishParent 109,
  FailAtAccept 109, BranchTalk 32, LateCounter 25, StateNeverHolds 1), so official 3.4's rows
  cleared the other 260 of the audit's 498. Of the 238, official 3.4 holds
  999, 70516, 70660, 72266 and 73007 with their 7.2 step sets, so their findings stay on
  official's rows; 800, 71047, 71654, 72013, 72736, 73212, 73220, 73264, 73281 and 73287 are 7.2
  reworks of mains it holds (to C1); 73285 carries a later official version's rows and keeps
  them. R0 to R4 over the other 222, by id in five batches of 44 or 45 mains: B6.1 (804 to
  74014) 56 rows in 24 mains, B6.2 (74025 to 74716) 65 in 25, B6.3 (74800 to 75246) 49 in 26,
  B6.4 (75247 to 76653) 49 in 21, B6.5 (76656 to 79065) 74 in 29; 293 `Inferred` rows in 125
  mains, each main checked after its rows: no derived finding left, no new finding, and no
  accept cycle left in it (64 go). To C1, 97: 41 whose anchor is the main's entrance, which has
  no row (16801, 70075, 70115, 70818, 71107, 71111, 71115, 71134, 73337, 73351, 74091, 74092,
  74098, 74131, 74152, 74164, 75009, 75039, 75086, 75090, 75103, 75262, 75268, 75270, 75511,
  75935, 75952, 76029, 76031, 76113, 76131, 76193, 76653, 76656, 77014, 77100, 77159, 77164,
  77165, 77208 and 77669); 37 with a step of several anchors (70065, 70067, 73235, 74008,
  74010, 74044, 74072, 74077, 74081, 74082, 74195, 74223, 75001, 75010, 75017, 75064, 75097,
  75104, 75111, 75212, 75213, 75233, 75247, 76003, 76038, 76059, 76070, 76085, 76093, 76158,
  76197, 76667, 77012, 77128, 77209, 77243 and 79065); 6 with a finding step that has no row
  (70678, 74001, 74716, 75000, 75006 and 77131); 2 with a finding no rule anchors (71121,
  75030); 2 whose anchors loop back to the step (74228, 76004); 7 left in an accept cycle the
  rules do not break (73238, 74000, 74026, 74121, 74149, 74153 and 76101); 74014 (7401414 and
  7401417 fail on its entrance 7401401 finished, which has no row, so the shape check does not
  see them fail at accept and forced play stops there); and 74246 (its rows accept 7424603 with
  7424602, whose fail content waits on 7424603 live, so 7424602 fails at once and rolls 7424601
  back). Shape check on that pack with only `Server/QuestAccept.json` replaced, before and after:
  5,441 findings in 1,310 mains to 5,161 in 1,253; mains with a derived finding 299 to 174 (WQ
  238 to 113), blocking 184 to 117 (WQ 132 to 65; findings 464 to 349); WQ derived findings 572
  to 356; accept cycles 159 to 95. Tests: `the_b6_<n>_mains_keep_no_derived_finding` and
  `each_b6_<n>_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps` for each
  batch, seen failing on the 11-27 pack (derived findings in every batch; 70809, 71103, 74034,
  74156, 75016, 75021, 75048, 75180, 76094 and 79060 left open) and passing with the B6 rows.
  Ten mains are left out of the second: 75136, 75261, 75285, 76096, 76098 and 79062 roll a step
  back as a later one finishes, and 73524, 76082, 77104 and 77242 end on what forcing steps
  cannot reach (another main's global var, two rowless entrances failing on each other, no
  `finishParent` step). In-game checks: 70100, 74083 and 79060 under QST-94, none run; they and
  the tests wait on a pack built with the rows. The wiki page is regenerated from the pack with
  them.
- [11-27-2026] (03:30:12) D9 and D10 on `feat/player-quest-shape-fail-content`, the two
  fail-content shapes B6 found the shape check blind to: `ShapeKind::FailPastRowless` (D9) and
  `FailOnCoAccepted` (D10), both `Derived`, anchored and blocking as `FailAtAccept` is (Design,
  "The shape check"); unit tests seen failing on `todo!()` stubs first, and the real pack test
  `the_b6_fail_content_mains_report_the_fail_kinds`. `quest-report --shape` on the 7.2.0-wave39
  pack (B3 to B5's rows, not B6's): 5,441 findings in 1,310 mains to 5,451 in 1,310, so the new
  kinds add 10 findings and no main that had none; mains with a derived finding 299 to 300 (IQ
  25032), blocking mains 184 to 188 (15046, 25032, 74014, 74246; findings 464 to 471). D9: 2
  steps of 74014 (7401414, and 7401417, blocking). D10: 8 steps in 6 mains, 15046 (1504601 on
  1504602), 25032 (2503206 on 2503211, 2503210 on 2503212, 2503217 on 2503213), 74082 (7408209
  on 7408208), 74131 (7413115 on 7413155), 74246 (7424602 on 7424603) and 77100 (7710004 on
  7710001); every one but 25032's is co-accepted by a rule's anchor, 25032's by B5's own
  `Inferred` rows, which co-accept its six `finishParent` steps on 2503216, so three fail at once.
  By the batch rule (Offline rules) 25032 goes back to C1: its rows break the main and its
  QST-93 check would fail; `the_b5_mains_keep_no_derived_finding` excepts its `FailOnCoAccepted`
  until the rows are withdrawn. With B6's rows laid over the same pack (only
  `Server/QuestAccept.json` replaced), D10 also fires on B6 main 75261 (7526104 and 7526105,
  7526106 and 7526107, each pair failing on the other live), so B6's derived-finding test trips
  there once both land. The wiki page is regenerated from the wave39 pack.
- [11-27-2026] (03:47:01) 25032 and 75261 back to C1 on `feat/player-quest-shape-fail-content`
  and the resource pack's `fix/quest-accept-withdraw-25032-75261`, by the batch rule: their
  `Inferred` rows break the main. B5's 5 rows of 25032 co-accept its `finishParent` steps on
  2503216, so 2503210 and 2503217 fail on 2503212 and 2503213 live (`FailOnCoAccepted`); B6.4's
  4 rows of 75261 co-accept 7526104 with 7526105 and 7526106 with 7526107, each failing on the
  other live. Both mains keep their seed rows again: 25032's carry `UnreachableFinishParent` on
  2503210 to 2503213 and 2503217 and `FailOnCoAccepted` on 2503206, 75261's `StateDeadlock` on
  7526104 to 7526107. B5 is now 105 rows in 34 mains, B6.4 45 in 20, B6 289 in 124. Shape
  check, the 7.2.0 pack with B3 to B6's rows against the same pack with only those two mains'
  rows of `Server/QuestAccept.json` restored: 5,175 findings in 1,254 mains to 5,190 in 1,254;
  mains with a derived finding 176 and blocking mains 121 both stay (blocking findings 356 to
  354); accept cycles 95 to 97 (75261's 7526102, 7526106 and 7526107, and 7526103 to 7526105,
  back to the fixture's unbroken list). No derived finding is left in any main of the B3 to B6
  tests, which drop 25032 and 75261 and the 25032 exception. The QST-93 check on 25032 moves to
  25022, not run. The wiki page is regenerated from that pack.
- [11-27-2026] (08:31:46) B7, branch talk combs (Design, "Branch talk combs"), on the 7.2.0-wave42
  pack: 237 finish or fail lists (228 finish, 9 fail) read AND though two of their talks clash
  on a var. 171 take `LOGIC_OR` as `Inferred` rows (resource pack branch
  `fix/quest-finish-comb-branches` at `d092c7f`): 162 finish and 9 fail lists over 125 mains, 140
  on a quest global var, 28 on a quest var and 3 on the traveler's gender. 158 of them restate a
  seed row with its `seededFrom`, 3 restate the build's commission first step row (2402101,
  2503201, 2503301), and 10 rows already in `7.2.0/QuestAccept.json` take the comb, among them
  the `Official` rows of 2002901 and 4008914, now `Inferred`: official 3.4 finishes each on one
  talk, 7.2 on two. 10 of the 171 rework steps that official 3.4 (6) or 3.6 (4) finishes on one
  talk, so no official comb covers them. Left open, 66:
  - No accept row, 28 (27 mains): 500001, 1500101, 1501901, 7110601, 7332207, 7335001, 7413103,
    7493501, 7515701, 7519701, 7550201, 7550301, 7590901, 7602901, 7605601, 7613901, 7615301,
    7666501, 7666901, 7701201, 7710501, 7711301, 7711503, 7712801, 7713601, 7713605, 7724806 and
    7906501. A comb-only row would accept them at login; each takes `LOGIC_OR` with its accept
    data.
  - Chains, 6: 2502603, 7504104, 7506204, 7506604, 7506704 and 7506804. Each talk sets the var
    the next one needs (7504101 through 1 to 6 in 7504104's five talks), so the list may be played
    in order and AND may be right.
  - A content that is not a talk, 8: 1503219 and 7551001 (a `FINISH_PLOT`), 7400101, 7500801,
    7514605 and 7608503 (a `QUEST_STATE_EQUAL`), 7905015 (a `GADGET_STATE_CHANGE`) and 7906518 (a
    `QUEST_GLOBAL_VAR_EQUAL`).
    Only the talks branch, so the comb could be `LOGIC_OR` or an `ETCOR` form.
  - Talks that clash only in part, 24: 401506, 401508, 401511, 401512, 401515, 401516, 1302114,
    1501204, 1501801, 1501905, 2401201, 2402201, 2502901, 7318703, 7323841, 7403101, 7407232,
    7413404, 7421602, 7500134, 7514604, 7550101, 7604801 and 7609107. A talk with no var cond, an
    `OR` begin comb, two talks on the same branch, or a clash on another cond (an item count, a
    daily task var, a quest state) leaves pairs the rule cannot settle.
  All 66 go to C1. Main 24021 is the first seen stuck on one (L20-1, QST-93); QST-276 holds the
  B7 checks, not run. Shape check on a pack built with the rows: 5,190 findings, 176 mains with a
  derived finding and 121 blocking mains all stay; blocking findings 354 to 351, as the
  `TalkGate` findings on 2103606, 7712813 and 7906517 no longer block. The wiki page is
  regenerated from that pack.
- [11-27-2026] (21:13:31) B3 to B6 again on `feat/player-quest-accept-audit-b3` and the resource
  pack's `fix/quest-accept-audit-shared-anchors` (one commit per batch), over the C1 mains of the
  7.2.0-gacha-next pack (B3 to B7's rows), re-run with each finding's anchors: 110 `Inferred` rows
  over 20 mains, each checked alone and all together as the batch rule asks (no derived finding
  left, no new finding, no accept cycle through the main; 6 cycles go). Two causes settle them:
  several anchors that end on one accept cond once the rules have run (Offline rules, the paragraph
  after R6), in 4012 (3 rows; its 401216 and 401217 both go with 401203), 15006, 16003 and 16010
  (13), 24008, 25018, 25019, 40109 and 40140, and 74072, 74077, 74223, 75064, 75097 and 76085 (19);
  and an anchor on a commission first step, which carries the build's `QUEST_COND_DAILY_TASK_START`
  row since B5, in 24018, 24022, 25025, 25026 and 25030 (with the five above, the 75 rows of the B5
  follow-up). 8 of the rows replace B7 comb rows (1500605, four of 25030's, three of 76085's), their
  combs kept. Re-checked and still for C1, with the same causes as before: the other 12 B3 mains
  (601's rows would leave its cycle through 605 to 608, whose entrances have no row; 6011's would
  raise the `SerializedSubIdSet` hint on 601110; 6000 and 6015 keep anchors on different conds;
  4015's 401504 has no row), 11 B4, 13 B5 and 92 B6 mains. 4012 still may not end in game: its
  401203 finishes on talks 401225 and 401226, the two branches of talk 401203's dialog, under AND
  (Open questions, dialog branch combs), as do 5000's 500018 and 6003's 600301 in B3. Shape check on
  that pack with only `Server/QuestAccept.json` replaced, before and after: 5,189 findings in 1,253
  mains to 5,017 in 1,244; mains with a derived finding 176 to 156 (AQ 19 to 18, LQ 17 to 14, IQ 16
  to 8, EQ 10 to 8, WQ 114 to 108), blocking 121 to 102 (findings 351 to 290); accept cycles 97 to
  91. Tests: the 20 mains join `B3_MAINS`, `B4_MAINS`, `B5_MAINS` and `B6_2_MAINS` to `B6_4_MAINS`;
  the derived-finding and forced-play tests of those batches fail on the 7.2.0-gacha-next pack
  (derived findings in the new mains; 4012, 16010, 24018, 24022, 25018, 25019, 25025, 25026, 40140
  and 75064 left open) and pass with the rows; 16003 is left out of B4's forced play, since
  1600318's finish rolls the main back to 1600306. The B4 and B6 rows are in the 7.2.0-wave43 pack,
  so QST-92's and QST-94's checks no longer wait on a rebuild; the new checks (4012 under QST-91,
  15006, 16003 and 16010 under QST-92, 24018 and 40140 under QST-93, 76085 under QST-94) wait on a
  pack built with these rows, none run. The wiki page is regenerated from that pack.
- [11-27-2026] (21:47:46) B8, dialog branch combs (Design, "Dialog branch combs"; an assumption
  pending q253), on `fix/player-quest-dialog-branch-finish-or` and the resource pack's
  `fix/quest-finish-comb-dialog-branches`, branched from `fix/quest-accept-audit-shared-anchors`.
  `TalkRow::next_talks`, `TalkTables::led_from` and `ShapeKind::DialogBranchAnd` (D11), with unit
  tests seen failing on `todo!()` stubs first. On the 7.2.0-wave43 pack with the shared-anchor rows
  (only `Server/QuestAccept.json` replaced), D11 finds 61 finish lists and no fail list: 49 steps
  with an accept row in 36 mains take `LOGIC_OR` as `Inferred` rows (43 restate a seed row with its
  `seededFrom`, 3 the build's commission first step row, 2401401, 2401801 and 2502501, and 3 rows
  already in `7.2.0/QuestAccept.json`, 2401809, 2501903 and 7010011, take the comb). 7323521 is a
  rework: official 3.6 finishes it on talk 7323521 alone. Three of B7's open lists (1501204,
  7407232, 7413404) are among them. Left for C1, 12 steps with no accept row: 600210, 2401108,
  7493501, 7604801, 7605501, 7614001, 7666101, 7666501, 7666901, 7713414, 7731601 and 7906101. Not
  flagged, as their lists hold a talk running on into another: 1010037 and 4112711, which keep AND
  (official `LOGIC_AND`), and 7081019 and 7081020 (official combs). Shape check on that pack before
  and after the rows: 5,066 findings in 1,254 mains to 5,017 in 1,244; mains with a derived finding
  188 to 156 (AQ 22 to 18, LQ 18 to 14, IQ 13 to 8, EQ 9 to 8, WQ 126 to 108), blocking mains 131 to
  102 (findings 331 to 286). Tests:
  `no_step_with_an_accept_row_reads_and_over_one_dialog_s_branches` and
  `each_b8_step_finishes_on_the_last_talk_of_its_dialog_branch_list_alone` fail on that pack (all 49
  steps open, and the B2 to B6 derived-finding tests trip on D11 in their mains) and all 54 real
  pack tests pass with the rows. In-game: 4012 under QST-276, not run; it waits on a pack built with
  the shared-anchor and B8 rows. The wiki page is regenerated from that pack.
- [11-27-2026] (22:00:00) Pack 7.2.0-wave45 (also live as 7.2.0-gacha-next) carries the shared-anchor rows
  (110 `Inferred` rows, 108 equal to the overlay's and 2401809 and 2501903 already in wave43) and
  B8's 49 `LOGIC_OR` rows (48 equal, 7323521 differs only by its extracted begin exec), 157 rows
  changed against wave44 in all. `quest-accept-shape.md` regenerated from it: unchanged, 5,017
  findings, as the wave43 run with these rows gave. `quest-accept.md` regenerated too (it was
  from an older pack): 3,416 of the 34,249 sub quests in 2,314 mains have no row, 5,952 in 4,389
  before. Unblocked, no longer waiting on a pack: 4012 under QST-91 and QST-276, 15006, 16003 and
  16010 under QST-92, 24018 and 40140 under QST-93, 76085 under QST-94, and QST-258's 11019
  check (its `Official` rows are in the pack). Still blocked: 24021 under QST-93 (079). None run.
- [11-28-2026] (00:46:00) B7 widened (Design, "Branch talk combs"), on
  `fix/player-quest-76085-finish-and-early-plot` and the resource pack's
  `fix/quest-finish-comb-var-branches` at `1168855`, after test run L24-1 stuck on 76085's 7608502.
  The rule's first scan read a talk's begin conds only as one cond or `LOGIC_AND`, one var at a
  time; it now runs in the shape check as `ShapeKind::VarBranchAnd` (D12), reading each talk's begin
  conds under their own comb over every var at once, with unit tests seen failing on `todo!()` stubs
  first. On the 7.2.0-wave42 pack, before B7's rows, D12 finds the 171 lists B7 gave rows plus 17
  more; on 7.2.0-wave45 it finds 13 finish lists, all on steps with an accept row, and no new
  rowless step or chain: 1600406, 2400802, 2400806, 2400807, 2400811, 2400812, 2400816, 2400901,
  7402506, 7402507, 7608502, 7609308 and 7609309 (mains 16004, 24008, 24009, 74025, 76085 and
  76093). Each takes `LOGIC_OR` as an `Inferred` row: 6 restate a seed row with its `seededFrom`,
  2400901 the build's commission first step row, and 6 rows already in `7.2.0/QuestAccept.json` take
  the comb. The other 4 lists D12 adds past B7 (500018, 1402001, 2501903 and 7407232) took
  `LOGIC_OR` in B8, and official 3.4 gives `LOGIC_OR` to all 17 it holds of the widened shape. Shape
  check on wave45 with only `Server/QuestAccept.json` replaced, before and after the rows: 5,030
  findings in 1,245 mains to 5,017 in 1,244; mains with a derived finding 159 to 156, blocking mains
  105 to 101 (findings 296 to 285), as 7609308's `TalkGate` no longer blocks. Tests:
  `no_step_with_an_accept_row_reads_and_over_talks_no_var_state_begins_together`,
  `each_widened_b7_step_finishes_on_the_last_talk_of_its_list_alone` and the B5, B6.2 and B6.4
  derived-finding tests (D12 in 24008, 74025 and 76085) fail on wave45; all 56 real pack tests pass
  with the rows. The client reports 76085's drink plot (`FINISH_PLOT` 7608504) during talk 7608502,
  before the hidden steps 7608504 to 7608506 are accepted on 7608502's finish; official 3.4 delivers
  content progress only to live quests and keeps no plot record to read on accept, as the server
  does, so their accept waits on server-only data (079). Main 76085 still may not end in game:
  7608503's finish list holds a `QUEST_STATE_EQUAL` beside three talks and is still AND (B7, "A
  content that is not a talk"). In-game: QST-94's 76085 check, not run; it waits on a pack built
  with these rows. The wiki page is regenerated from that pack.
  - Later the same day: the resource pack co-accepts 7608504 to 7608506 with 7608502 (on 7608501
    finished) and gives 7608503's finish list `LOGIC_OR`, both `Inferred` and unconfirmed by
    server-only data, so the drink plot reaches its hidden step and 76085 can end; pack
    7.2.0-wave47.
- [11-28-2026] (01:39:54) B9 and B10 (Offline rules, R7 and R8) on
  `feat/player-quest-accept-audit-b9` and the resource pack's `fix/quest-accept-audit-b9`, one
  commit per batch. The wiki page regenerated from 7.2.0-wave47 matched the wave45 run: 5,017
  findings in 1,244 mains, 156 with a derived finding, 101 blocking mains with 285 blocking
  findings (StateDeadlock 132, TalkGate 111, FailAtAccept 31, LateCounter 6, FailOnCoAccepted 4,
  FailPastRowless 1). By why the rules stopped: several anchors on different conds 102 findings in
  28 mains, an anchor with no row 60 in 25, a `TalkGate` with no anchor 30 in 8, anchors looping
  back 28 in 9, mains official 3.4 holds 27 in 15, a finding step with no row 21 in 9, and rows
  that would leave a cycle or add a hint 17 in 7. R7 and R8 come from official 3.4's rows for the
  first two (Offline rules); the third has no clear pattern and stays in C1. B9 (R7): 149 rows over
  25 mains (6000, 6015, 13031, 14045, 15000, 15024, 24009, 24010, 24012, 40132, 40190, 74008,
  74010, 74044, 74195, 75010, 75017, 75111, 75212, 75213, 75233, 75247, 76003, 76059, 77209), 93
  blocking findings gone. B10 (R8): 80 rows over 18 mains (4005, 11035, 13032, 15032, 16801,
  71107, 71111, 71115, 71134, 73337, 74091, 74098, 75009, 75103, 76031, 76131, 77128 with R7 too,
  79065), 46 gone; their steps accept only once the anchor does, so they wait on its accept data
  (079) or a forced accept. Four of the rows replace B7 comb rows (2401212, 2401215, 7712813,
  7906517), their combs kept. Each main checked alone and all together (no derived finding left,
  no new finding, no accept cycle through it). Left in C1 with the same causes: 70065 and 70067
  (R7's rows leave a cycle or add a `SerializedSubIdSet` hint), 74131 and 74164 (R8's rows leave a
  `FailOnCoAccepted` or a cycle), 73351, 74014, 74082, 75952, 77012 and 77669 (a rowless anchor
  with another kind), and the anchor-loop, rowless-step and no-anchor mains above. Shape check on
  wave47 with only `Server/QuestAccept.json` replaced, before and after: 5,017 findings in 1,244
  mains to 4,656 in 1,226; mains with a derived finding 156 to 113 (AQ 18 to 15, LQ 14 to 7, IQ 8
  to 5, EQ 8 to 6, WQ 108 to 80), blocking 101 to 58 (findings 285 to 146: TalkGate 69,
  StateDeadlock 61, FailAtAccept 7, LateCounter 4, FailOnCoAccepted 4, FailPastRowless 1);
  accept cycles 91 to 64. Tests: B9's and B10's (Tests) fail on wave47 (derived findings in every
  main; 6000, 40132, 40190, 75111 and 77209 of B9 and 11 of B10 left open by forced play; 7409112
  not live with 7409101) and all 61 real pack tests pass with the rows. In-game: QST-278's two
  checks (24010 for R7, 76031 for R8), not run; they wait on a pack built with the rows. The wiki
  page is regenerated from that pack.
- [11-28-2026] (02:21:51) Static chain check (Design, "Static chain check", QST-279) on
  `feat/player-quest-static-chain-check`, unit tests seen failing on `todo!()` first. Run on the
  7.2.0-wave46 pack (4,507 mains with steps, 7 s in release): 3.4 mains 1,996, 1,823 reach their
  end and 173 stall; later mains 2,511, 1,906 and 605. 3.4 stalls by reason: `Cycle` 66 (mostly
  repeating hidden counters whose finish exec `ROLLBACK_PARENT_QUEST`s, 348, 349, 500 to 509, 515
  to 524, as designed), `NoFinishParent` 29 (no `finishParent` step on the walked path), `Spent`
  27 (a plot, Lua key or talk shared by two steps, the second accepted after it played: the
  in-game pass decides whether the client replays it), `TalkNeverBegins` 17, `ContentNeverHolds`
  16 (11 in-main `ADD_QUEST_PROGRESS` counters whose producers never add up, the late counter shape
  of D1, e.g. 522's 52217 has no producer at all), `AcceptNeverHolds` 14 and `TalkMissing` 4.
  Our bug, filed as CHECKLIST CAT-4: 8 of the 14 `AcceptNeverHolds` are accept conds whose
  official row leaves a param blank (`QUEST_GLOBAL_VAR_EQUAL [73101]`), which official's loader
  reads as 0 and our handlers refuse (127 `Official` conds). Data gaps, notes here: the 4
  `TalkMissing` talks (41401, 46519 and those of 7102208 and 7210915) are absent from the 7.2
  talk table, client recovery from the 7.2 client; the 11 counters go to C1 with the other D1
  findings. Touchpoints over the 3.4 mains: 12,808 (talks, plots and Lua keys most); 1,783
  External assumptions; 18 talks whose finish exec the server refused in the walk's bare world;
  60 broken execs in 3.4 mains (group execs naming a group with no script), 5,013 in later ones.
  Found on the way and built into the walk: steps co-accepted on one event must all be live
  before any moves (counter steps), and quest vars no exec writes are the 7.2 client's quest Lua
  writes (`QuestUpdateQuestVarReq`), so they are touchpoints, not stalls.
- [11-28-2026] (03:31:42) Blank accept cond params (QST-282) on
  `fix/player-quest-chain-check-followups`, closing CHECKLIST CAT-4. Official 3.4's excel loader
  sizes each accept cond to five params and reads a blank one as 0, so its `size > 1` checks
  always pass; the pack writes only the filled ones and our handlers refused the shorter conds. The
  fix sits in the loader: `QuestCond` reads at least five params, a blank one 0, so every cond
  kind (quest var, global var, state, item, giving, the post quest index) sees official's shape.
  Contents need nothing: official keeps two params per content and every pack content carries
  both. Tests, seen failing on the old loader first: resources
  `an_accept_cond_reads_its_blank_params_as_zero` and real pack
  `no_3_4_main_stalls_on_an_accept_cond_with_a_blank_param`. Chain check rerun on 7.2.0-wave46:
  3.4 mains 1,996, 1,836 reach their end and 160 stall (13 fewer); later mains unchanged at
  1,906 and 605. 3.4 stalls by reason: `Cycle` 66, `NoFinishParent` 29, `Spent` 26,
  `TalkNeverBegins` 17, `ContentNeverHolds` 15, `AcceptNeverHolds` 4 and `TalkMissing` 3. Beside
  the 8 CAT-4 mains, 23032 and 40039 (`QUEST_VAR_EQUAL` with no params) now pass their accept,
  and 22007, 71022 and 71044 reach their end on the newly accepted steps. The 4 `AcceptNeverHolds`
  left (1904601, 2102704, 2102902, 7306304) carry full params. Touchpoints over the 3.4 mains:
  12,896; External assumptions 1,751; 11 refused talks; broken execs unchanged (60 and 5,013).
  In-game: QST-282's 3001 check, not run.
- [11-28-2026] (02:50:00) B11, accept conds from quest text (Design, "Accept conds from quest
  text"), on `feat/player-quest-accept-from-text` and the resource pack's
  `fix/quest-accept-from-text`: `accept_text.rs` and the `quest_accept_from_text` example, unit
  tests seen failing on `todo!()` stubs first, and the facts file from the client's text map, the
  7.2 quest tables and 2,694 wiki quest pages. Calibrated on the 2,084 mains official 3.4 holds
  (Design, the two tables): the first-step rule is trusted for Archon and story mains, from the
  client's successor links and the wiki's `prev`, and the next shown step rule for Archon, story and
  event mains; nothing for hangouts, world quests or commissions. On the 7.2.0-wave46 pack with
  B9 and B10's rows laid over it, the tool writes 387 rows; 22 mains whose rows add a shape finding,
  turn one blocking or close an accept cycle keep none (600, 4018, 5003, 6002, 6004, 6025, 7027,
  7029, 7031, 13030, 14021, 14023, 15008, 15025, 15030, 15031, 15033 (their facts form a ring),
  40100, 40113, 40116, 40124 and 40185). Left: 304 rows over 190 mains, first steps of 94 Archon
  and 80 story mains (92 and 77 from the wiki, 5 from the client) and 93 Archon, 22 story and 15
  event next steps; 164 mains (86 Archon, 78 story) now have a row on every step. Shape check and
  cycles before and after on that pack: 4,656 findings in 1,226 mains, 404 derived, 147 blocking,
  64 accept cycles, unchanged. Of 3,416 rowless steps, 3,112 stay; world quest, event and hangout
  entrances need server-only data (079). In-game: QST-280, not run; it waits on a pack built with
  the rows.
- [11-28-2026] (03:52:36) B12, giving activation (Design, "Item giving activation", rule R9), on
  `feat/player-quest-giving-activation` and the resource pack's `feat/quest-giving-activation`,
  from test run L24-3 (24018 stops at 2401805, 25022 at 2502202). hk4e-sources opens a quest
  giving only through an exec (quest, activity, or a reset repeatable giving's own hand-in), so
  no server rule replaces the rows. Official 3.4 opens 393 of the 442 givings its steps finish on
  in the step's own begin exec, all 96 commission steps by an exec. On 7.2.0-wave49, 142 of 584
  steps finish on a giving nothing opens; B12 writes 110 rows over 72 mains (101 new, 9 earlier
  `Inferred` rows gaining the exec) and leaves the 30 steps with no accept row and official 3.4's
  7101614 and 7214025. Pack 7.2.0-wave50 is wave49 with only those 110 rows of
  `Server/QuestAccept.json` changed; 31 givings stay unopened there. Shape check on wave49 and
  wave50: 4,656 findings either way, the report unchanged, so the wiki page stays. Real pack tests
  on wave50: player-quest 61 passed, resources load 100 passed. In-game: QST-281's two checks
  (24018 at 2401805, 25022 at 2502202), not run.
- [11-28-2026] (04:21:13) T3, finish execs in the accept rows (Design, "Finish execs in the
  accept rows"), on `feat/player-quest-accept-finish-exec`. hk4e-sources runs one finish exec
  list per step in `Quest::finish`, after the gain items; the server already ran the 7.2 client's
  `finishExec` there, but `QuestAcceptRow` refused the key, so a server-only finish exec had no
  row. The row now reads `finishExec` as it reads `beginExec`, and `attach_accept` appends it to
  the step's own list, leaving out execs the client list holds. Unit tests seen failing first (a
  `serde(skip)` field and a `todo!()` merge), then green: resources lib 795, load 100 (fixture
  pack), player-quest 635 lib and the two `quest_flow` tests. Real pack tests on 7.2.0-wave50
  (no row carries `finishExec`, so nothing moves): player-quest `pack` 63 passed, resources
  `load` 100 passed. In-game: QST-283, not run (needs a pack edit).
- [11-28-2026] (04:50:57) B13 (Offline rules, R10 and R11) on `feat/player-quest-accept-audit-c2`
  and the resource pack's `fix/quest-accept-audit-c2`, over the C1 mains left after B9 and B10,
  re-measured on 7.2.0-wave50: 146 blocking findings in 58 mains, by why the rules stop: a
  `TalkGate` with no anchor 30 in 8 (5024, 6001, 15019, 40097, 40099, 71121, 74001, 75030),
  anchor loops 28 in 9 (16004, 25021, 25032, 40192, 40197, 74228, 74246, 75104, 76004), mains
  official 3.4 holds 27 in 15, a finding step with no row 21 in 9 (5018, 15046, 70678, 74716,
  75000, 75006, 75039, 76070, 77131), rows that leave an accept cycle or add a hint 25 in 11
  (601, 6011, 24007, 70065, 70067, 74026, 74131, 74149, 74153, 74164, 76101) and a rowless anchor
  of another kind 10 in 6 (73351, 74014, 74082, 75952, 77012, 77669). Official 3.4 backs two
  rules for the cycle and hint mains (Offline rules): a `subIdSet` set is co-accepted (R10, 188 of
  the 197 sets the seed serializes) and a producer the rows accept only after its counter finished
  is co-accepted with the counter (R11, 452 of 456 accepted before it finishes). B13: 65 `Inferred`
  rows over 9 mains (6011, 24007, 70067, 74026, 74149, 74153, 74164, and 74081 and 74121, two
  non-blocking mains of the same causes), each main checked alone and all together (no derived
  finding left, no new finding, no accept cycle through it). No rule clears the other groups
  (Offline rules, the "No rule" lines): anchor loops, rowless finding steps and rowless anchors of
  other kinds stay in C1, as do 601 (its cycle runs through 605 to 608, whose entrances have no
  row), 70065 and 76101 (finish contents waiting on each other's finish, 7006529 to 7006531 and
  7610118 with 7610119, which no accept row breaks) and 74131 (its rows co-accept 7413115 with
  7413155, whose live state fails it). 40140's 4014013 (the in-game tester's case) finishes on
  three `QUEST_STATE_EQUAL`s over branch steps that fail each other, so it never finishes under
  AND; B7 and B8 read talk lists only, and official 3.4 to 4.0 hold one such list, so it waits on
  server-only data too. Pack 7.2.0-wave51 is wave50 with only those 65 rows of
  `Server/QuestAccept.json` changed. Shape check, wave50 to wave51: 4,656 findings in 1,226 mains
  to 4,590 in 1,224; mains with a derived finding 113 to 104, blocking 58 to 51 (findings 146 to
  130: TalkGate 65, StateDeadlock 52, FailAtAccept 6, FailOnCoAccepted 4, LateCounter 2,
  FailPastRowless 1); accept cycles 64 to 54. Chain check, wave50 to wave51: 3.4 mains unchanged
  (1,836 reach their end, 160 stall); later mains 1,958 to 1,965 (553 to 546 stall): 6011, 24007,
  74026, 74121, 74149, 74153 and 74164 now reach their end, 74081 already did, and 70067 stalls
  before its rows on global var 7006702, which no exec sets. The accept cycle fixture moves the
  lines broken since B6 into their own blocks (6 by the shared-anchor reruns, 27 by B9 and B10, 10
  by B13), leaving 53 and 7308708's. Tests: `the_b13_mains_keep_no_derived_finding` and
  `each_b13_main_ends_when_its_live_steps_finish_in_data_order_past_rowless_steps`. In-game:
  QST-284's checks (24007, 74149, 6011), not run. The wiki pages are regenerated from wave51.
- [11-28-2026] (05:05:32) On `fix/player-quest-forced-step-survives-login`, from test run L24-7
  (4014001, forced with no accept row, gone after a relog). The save keeps a forced rowless step
  and its progress; the login rollback drops it because 4014001 is `isRewind` and the main's
  last live rewind step. hk4e-sources' `internalRollbackParentQuest` removes the target and
  calls `acceptQuest` unforced, and `canAcceptQuest` checks the accept conds, so official drops a
  rewind step whose conds fail the same way; the human answer of 11-26 in 058's open questions
  keeps that for rowless steps. No behaviour change: the console's `quest accept` reply now adds
  `quest <id> is a rewind step with no accept row: a relog or rollback drops it`
  (`api::rollback_removes`), QST-93's 40140 check says to force 4014001 again after each relog,
  and QST-207 and ACC-234 list the new tests.
- [11-28-2026] (05:25:21) 70067's `GlobalVarNeverSet` stall on global var 7006702 (B13) is
  server-only data: no exec in the pack, official 3.4 or the 7.2 client writes it, and the
  7.2 protocol has no up message that sets a global var. The 7.2 client's
  `QuestGlobalVarConfigData` names group 610301006 against it, whose script the pack lacks
  (`079_SERVER_DATA.md#server-group-block-and-scene-lua`). No code or rows changed; the stall
  stays until server-only data supplies the group's script.
- [11-28-2026] (05:47:16) B14 on `feat/player-quest-accept-audit-b14` and the resource pack's
  `feat/quest-accept-audit-b14`, measured on 7.2.0-wave51. R7 and R8 now settle 13 non-blocking
  mains B13 left, since B11 gave their anchors rows: 37 `Inferred` rows (40113, 75001, 75086,
  75262, 75268, 75270, 76029, 76038, 76093, 76197, 77014, 77159 and 77208), the same rows as on
  wave50. R10 then runs over every `SerializedSubIdSet` hint left in a post-3.4 main official 3.4
  does not hold, 142 mains, with no other rule: each split set is co-accepted on the accept cond
  of its first step by `order`, and R0 re-anchors the steps after it. Each main was checked alone
  and all together; 120 mains keep their rows (461 rows, no derived finding, no new finding, no
  accept cycle through them, no chain check stall earlier than before), and 22 keep the seed: a
  set step with no row in 5 (15025, 19080, 75169, 76095, 77160), a new `FailOnCoAccepted` in 2
  (11034, 40190), an accept cycle through the main, there before the rows, in 13 (601, 4015,
  15019, 40192, 70065, 74000, 74001, 74043, 74140, 74150, 74151, 75006, 75104) and a derived
  finding left in 2 (6026, 76653). Official 3.4 for the extension in Offline rules, R10. Pack
  7.2.0-wave52 is wave51 with only those 498 rows of `Server/QuestAccept.json` changed. Shape
  check, wave51 to wave52: 4,590 findings in 1,224 mains to 3,903 in 1,168; derived findings 384
  to 352, mains with one 104 to 91; blocking unchanged (130 in 51 mains); `SerializedSubIdSet`
  421 in 155 mains to 114 in 35 (13 official 3.4 holds, the 22 above), `LateWatcher` 784 to 528;
  accept cycles unchanged at 54. Chain check, wave51 to wave52: 3.4 mains unchanged (1,836 reach
  their end, 160 stall); later mains 1,965 to 1,977 (546 to 534 stall): 5014, 6020, 13037, 14005,
  16009, 19185, 40139, 40230 and 74077 (R10) and 75086, 76197 and 77159 (R7 and R8) now reach
  their end, none stops reaching it, 4024, 5001 and 6018 stall at a later step, and 75001 still
  stalls at 7500119, now on its accept (7500107's Lua notify, live with 7500101 by R8, fails
  7500101 first in the walk) where it stopped on the missing talk 7500102 before. Tests:
  B14's three (Tests). In-game: QST-285's checks (76197, 5014), not run. The wiki pages are
  regenerated from wave52.
- [11-28-2026] (06:14:01) Client touchpoint pass (task T4) on
  `feat/player-quest-client-touchpoint-pass`. The chain check on 7.2.0-wave52: 3.4 mains 1,996
  (1,836 reach their end, 160 stall), later mains 2,511 (1,977 and 534); touchpoints 12,896 over
  the 3.4 mains and 13,724 over the later ones, in 82 kinds (12,893 and 81 kinds after the fix
  below, main 20742's walk shedding three). Each kind traced from the 7.2 message
  the client sends to the server path that raises its content event or accept check, and the
  param mapping read against official 3.4's `isParamMatch`, `checkCond` and the
  `PlayerQuestComp` event handlers. Official 3.4 lets the client move only the plot pair
  (`isQuestContentProcessedByClient`); every other kind is the server's reading of a client
  request, a world event the client set off, or server state. "Not built" kinds have no handler,
  so their steps never move in a real session (the walk assumes them); each has its reason in
  059's Progress (11-20 and 11-27) and stays unbuilt, as no official 3.4 reading exists to build
  from. The counts are those after the fix.

  | Kind | 3.4 | Later | 7.2 client message | Server path | Mapping |
  |------|-----|-------|--------------------|-------------|---------|
  | talk | 5434 | 6436 | `NpcTalkReq` | `talk::on_npc_talk`, `on_talk`: finish execs, `COMPLETE_TALK` accepts, `ContentEvent::Talk` | matches `onCompleteTalk`: `COMPLETE_TALK` on `params[0]`, `COMPLETE_ANY_TALK` on its list (7.2 keeps it in `param_str`); the cond reads the talk being finished |
  | plot | 1895 | 2880 | `AddQuestContentProgressReq`, type `FINISH_PLOT` (`NOT_FINISH_PLOT` for fails) | `handlers::on_add_content_progress`, `ContentEvent::Plot` | matches: the plot pair only, `add_progress` added on `params[0]` |
  | Lua notify | 2064 | 2361 | none of its own: the group event the client set off (region, interact, worktop, ...) runs `ScriptLib.AddQuestProgress` | script-player-quest's binding, `trigger::lua_notify` | matches `onLuaNotifyQuest`: contents on the whole `param_str`, conds on the key as a number |
  | `QUEST_COND_ACTIVITY_COND` | 29 | 1 | none (feature-activity's cond state) | `cond/activity.rs`, checked by the login refresh and the step's other triggers | matches: official raises no accept on it either, `refreshQuestComp` tries every cond |
  | `QUEST_COND_ACTIVITY_END` | 2 | 0 | none (a schedule ending) | `QuestTrigger::ActivityEnded` from the activity settle | matches `PlayerActivityComp`'s `ACTIVITY_END` accept |
  | `QUEST_COND_ARANARA_COLLECTION_STATE_EQ` | 15 | 0 | none (exec `MODIFY_ARANARA_COLLECTION_STATE`) | feature-exploration's state change, `QuestTrigger::AranaraState` | matches (type, id, state) |
  | `QUEST_COND_DAILY_TASK_START` | 1046 | 4 | none (the daily refresh) | `daily.rs` on each held commission | matches |
  | `QUEST_COND_DAILY_TASK_VAR_EQ` | 3 | 0 | none (a commission var write) | `daily.rs` | matches (task, var, value) |
  | `QUEST_COND_HISTORY_GOT_ANY_ITEM` | 1 | 0 | any item gain (a pick-up, a reward) | `trigger::on_player_event` `ItemsObtained` | matches `onObtainItem`'s accept |
  | `QUEST_COND_IS_DAYTIME` | 1, 0 after the fix | 0 | none | was no handler, so false; now `cond/player.rs` `is_daytime`, always true | fixed: official `checkCond` has no case for it and its `default:` holds |
  | `QUEST_COND_ITEM_GIVING_FINISHED` | 58 | 2 | `ItemGivingReq` | `giving::on_item_giving` | matches |
  | `QUEST_COND_MAIN_COOP_ENTER_SAVE_POINT` | 58 | 0 | `SaveMainCoopReq` | `coop::on_save_main_coop`, `reached` | matches `triggerSaveMainCoop` |
  | `QUEST_COND_MAIN_COOP_START` | 3 | 0 | `StartCoopPointReq` at a start point | `coop::on_start_point` | matches |
  | `QUEST_COND_PACK_HAVE_ITEM` | 24 | 0 | any item gain | `ItemsObtained`, narrowed by the item | matches |
  | `QUEST_COND_PLAYER_ENTER_REGION` | 33 | 0 | the avatar's movement in `CombatInvocationsNotify` into a group region | world-group's region enter, `QuestTrigger::EnterRegion` | matches `PlayerEnterLeaveRegionEvent` with `isQuestGroupRegionConfigID` |
  | `QUEST_COND_QUEST_VAR_EQUAL` | 87 | 0 | `QuestUpdateQuestVarReq` (the 7.2 client's quest Lua) | `vars::on_update_quest_var`, `quest_var_changed` | matches `onQuestUpdateQuestVarReq` |
  | `ABYSS_WAR_LEVEL_STATE_EQUAL` | 0 | 12 | `QuestAbyssWarStartLevelReq` (1864, the 7.2 Abyss war map), and the quest's Abyss war execs | `content/records.rs` on `ContentEvent::ExecState`, refreshed at start and login; needs no plugin at accept (059 12-02) | assumed: `[level, state]`, an unset level reading 0; state 3 from the map's start request, built on an assumed answer (059 12-02) |
  | `ABYSS_WAR_LIMIT_REIGON_STATE_EQUAL` | 0 | 12 | `QuestAbyssWarSetLimitRegionReq` (1708, the 7.2 Abyss war map), and the quest's Abyss war execs | `content/records.rs` on `ContentEvent::ExecState`, refreshed at start and login; needs no plugin at accept (059 12-02) | assumed: `[region, state]`, an unset region reading 0; state 3 from the map's region request, built on an assumed answer (059 12-02) |
  | `ACHIEVEMENT_STATE_EQUAL` | 0 | 1 | none of its own: the achievement finishing, `TakeAchievementRewardReq` | feature-achievement's `AchievementMoved`, `QuestTrigger::AchievementStatus`, refreshed at start and login | assumed: `[achievement, status]` against the wire `Achievement.Status` code, an achievement with no entry reading `UNFINISHED` (1) |
  | `ACTIVITY_END` | 0 | 2 | none (a schedule ending) | `content/activity.rs`, refresh and `ActivityEnded` | recovered, from the 3.4 cond |
  | `ACTIVITY_TRIGGER_UPDATE` | 26 | 36 | the activity play the client reports | feature-activity's key count, `QuestTrigger::ActivityTriggerUpdate` | matches (activity, key) |
  | `ANY_MANUAL_TRANSPORT` | 1 | 21 | `SceneTransToPointReq` | seam `scene.rs`, `ManualTransport` | matches |
  | `AVATAR_CAPTURE_ANIMAL` | 0 | 3 | the `CaptureAnimalByAvatar` ability invoke of Linnea's aimed shot | `content/items.rs` on `QuestTrigger::AvatarCaptureAnimal`, raised by the game seam's settle of Linnea's own net (072, FEA-385) and the GM `widget catch`; needs feature-widget at accept | assumed: `param_str` the avatar, then the animal it catches, adding 1 |
  | `AVATAR_RENAME_COMPLETE` | 1 | 0 | `QuestRenameAvatarReq` | `rename::on_rename_avatar` | matches (`params[0]` the rename id) |
  | `BARGAIN_SUCC` | 6 | 4 | `BargainOfferPriceReq` | `bargain::on_offer_price` | matches (`params[0]` the bargain, set 1) |
  | `CALL_PLAYER_TRAIN_IN_RANGE` | 0 | 2 | - | `content/scene.rs` on `QuestTrigger::PlayerTrainCalled`, raised by the game seam on world-ability's `PlayerTrainCalled` (the ability action `CallPlayerSnezhnayaTrain`) the call menu's `SnezhnayaTrainCallReq` and the GM `train call`; 7013 and 7016 start since 12-30 | assumed: `LEAVE_SCENE_RANGE`'s range, adding 1 on a call made inside it |
  | `CAPTURE_USE_MATERIAL_LIST` | 1 | 0 | `WidgetCaptureAnimalReq` | seam `widget/capture.rs`, `CaptureSucc` | matches (any listed param) |
  | `CITY_LEVEL_UP` | 1 | 0 | `LevelupCityReq` | feature-exploration's `CityLevelChanged`, `CityLevelUp` | matches (city, the level crossed) |
  | `CLEAR_GROUP_MONSTER` | 18 | 17 | the kills (combat invocations) that empty the group | world-group's `GroupMonstersCleared`, to the owner | matches `onClearGroupMonster` |
  | `DESTROY_GADGET` | 0 | 3 | the gadget's death (a hit, `EvtDestroyGadgetNotify`) | world-gadget's `GadgetDied`, to the owner | matches (gadget id) |
  | `ENTER_DUNGEON` | 74 | 162 | `PlayerEnterDungeonReq`, then the scene enter | seam `entered_scene` in a dungeon scene | matches on `params[0]`; the 7.2 `params[1]` and `param_str` are unread, as official reads one param |
  | `ENTER_FEATURE_TAG_VEHICLE` | 0 | 2 | `VehicleInteractReq` (enter) | world-gadget's `VehicleEntered`, `QuestTrigger::EnterVehicle`, refreshed while one is ridden | recovered, from the 7.2 data (main 75083): `params[0]` a tag the vehicle's `VehicleExcelConfigData` tag group holds |
  | `ENTER_MY_HOME_WORLD` | 0 | 2 | the realm enter from the teapot | seam `entered_scene`, `Entered::MyHomeWorld` | matches (the `param_str` scene list) |
  | `ENTER_MY_WORLD` | 34 | 37 | the scene enter (`EnterSceneDoneReq`) into the own big world | `Entered::MyWorld` | matches (any param) |
  | `ENTER_MY_WORLD_SCENE` | 6 | 10 | the same | `Entered::MyWorld` and the scene | matches |
  | `ENTER_ROGUE_DUNGEON` | 3 | 0 | `RoguelikeSelectAvatarAndEnterDungeonReq` (9347), its 7.2 fields client recovery | seam `roguelike.rs`, `QuestTrigger::EnterRogueDungeon` on each entry of a run's level (QST-260) | matches `PostEnterRogueDungeonEvent` (`params[0]` the stage, adding 1) |
  | `ENTER_ROOM` | 31 | 33 | the scene enter into the own room | `Entered::MyRoom` and the scene | matches |
  | `ENTER_VEHICLE` | 4 | 2 | `VehicleInteractReq` (enter) | world-gadget's `VehicleEntered` | matches (0 any) |
  | `EVENTS_ITEM_STATUS` | 0 | 2 | none (exec `UNLOCK_EVENTS_ITEM`, from a quest or a talk) | `content/records.rs` on `ContentEvent::ExecState`, refreshed at start and login | assumed: `[event, status]` and a `,` entry list, holding once every listed entry is unlocked (1) or none is (0) |
  | `EXHIBITION_ACCUMULATE_GT_EQ` | 0 | 4 | none (the activity play's exhibition write) | feature-activity's `ExhibitionAccumulated`, `QuestTrigger::ExhibitionAccumulated`, refreshed at start and login; the gate refuses 74025 while its exhibitions have no row (`NoExhibitionData`) | assumed: `params[0]` an exhibition, the progress set to its accumulable value against `count` |
  | `FAIL_DUNGEON` | 0 | 3 | the settle (a quit, a team wipe, the time out) | world-dungeon's `DungeonSettled` | matches `playerSettle` |
  | `FINISH_ANY_FOOD_COOK` | 0 | 7 | `PlayerCookReq` naming a pot (7.2 fields 2 and 13) | feature-craft's `FoodCooked`, one per dish | assumed: 3.4 has no quest pot, the per-dish reading is ours |
  | `FINISH_DUNGEON` | 13 | 7 | the success settle | `DungeonSettled` | matches |
  | `FINISH_ITEM_GIVING` | 319 | 107 | `ItemGivingReq` | `giving::on_item_giving`, `ContentEvent::ItemGiving` | matches (`params[0]` the giving, set 1) |
  | `FISHING_SUCC` | 2 | 1 | `FishBattleEndReq` | seam `fishing.rs`, `FishingSucc` | matches (param 0 filters furniture fish) |
  | `GADGET_STATE_CHANGE` | 272 | 393 | none of its own: the hit, interact or worktop pick the group answers | world-gadget's `GadgetStateChanged`, to the owner | matches (group, config, state; 7.2 keeps the state in `param_str`) |
  | `GAME_TIME_TICK` | 323 | 331 | the clock; `ChangeGameTimeReq` when the player sets it | world-scene's `GameHourPassed`, `GameTimeChanged` | matches `isGameTimeTickParamMatch` |
  | `GCG_GUIDE_PROGRESS` | 0 | 4 | the card game settle | feature-gcg's `GcgLevelSettle`, a win only | assumed: `[group, 0]`, set to the won level's place in its `GCGGameGroupExcelConfigData` group, from 1 |
  | `GCG_LEVEL_WIN` | 10 | 7 | the card game settle | feature-gcg's `GcgLevelSettle` | matches (level, 1 win or 2 loss) |
  | `INTERACT_GADGET` | 141 | 22 | `GadgetInteractReq` on a quest gadget | world-gadget's `GadgetInteracted`, `QuestGadget` only | matches `QuestGadgetComp::interact` |
  | `IRODORI_FINISH_FLOWER_COMBINATION` | 4 | 0 | the flower edit request, with no 7.2 id | only the GM finish raises `QuestTrigger::Irodori` | handler matches; the client path is client recovery |
  | `IRODORI_POETRY_FINISH_FILL_POETRY` | 3 | 0 | `IrodoriFillPoetryReq`, with no 7.2 id | nothing raises it | handler matches; the client path is client recovery |
  | `IRODORI_POETRY_REACH_MIN_PROGRESS` | 3 | 0 | `IrodoriScanEntityReq`, with no 7.2 id | nothing raises it | handler matches; the client path is client recovery |
  | `ITEM_NUM_EQUAL` | 0 | 11 | any item change | `ContentEvent::Item` | recovered, from `ITEM_LESS_THAN` |
  | `ITEM_NUM_GREATER` | 0 | 2 | any item change | `ContentEvent::Item` | recovered |
  | `LEAVE_FEATURE_TAG_VEHICLE` | 0 | 1 | `VehicleInteractReq` (exit) | world-gadget's exit hook, `QuestTrigger::LeaveVehicle`, no refresh | recovered, as its enter sibling |
  | `LEAVE_SCENE` | 24 | 62 | the scene enter elsewhere | seam `entered_scene` | matches `onPostEnterSceneEvent` (`params[0]` not the new scene, set 1) |
  | `LEAVE_SCENE_RANGE` | 9 | 61 | the avatar's movement out of the range | world-scene's `LeftQuestSceneRange` | matches (scene, radius; 7.2 keeps the centre in `param_str`) |
  | `LEAVE_VEHICLE` | 0 | 2 | `VehicleInteractReq` (exit) | world-gadget's exit hook, `LeaveVehicle` | recovered |
  | `MAIN_COOP_ENTER_ANY_SAVE_POINT` | 21 | 0 | `SaveMainCoopReq` | `coop::reached` | matches (`params[0]` the coop) |
  | `MAIN_COOP_ENTER_SAVE_POINT` | 340 | 138 | `SaveMainCoopReq` | `coop::reached`, `ContentEvent::CoopSavePoint` | matches (coop, point) |
  | `MONSTER_DIE` | 3 | 3 | the kill (combat invocations) | world-gadget's `MonsterDied`, to the owner | matches |
  | `OBTAIN_ITEM` | 271 | 57 | any item change (a pick-up, a giving, a reward) | `ContentEvent::Item` | matches (the held count set) |
  | `OBTAIN_MATERIAL_WITH_SUBTYPE` | 1 | 0 | any item change | `ContentEvent::Item` | matches (a 3.4 material type code, by the amount) |
  | `OBTAIN_VARIOUS_ITEM` | 1 | 1 | any item change | `ContentEvent::Item` | matches (the `param_str` list, by the amount) |
  | `PARENT_QUEST_STATE_EQUAL` | 0 | 16 | none (a main finishing, failing or being canceled) | `content/quest.rs` on `ContentEvent::ParentQuestState`, refreshed at start and login from the main's record | recovered, from `QUEST_STATE_EQUAL`: `[main, state]` on the `ParentQuestState` code, a main with no record reading 0 |
  | `PRESENT_AT_SPECIFIC_SCENE` | 13 | 269 | the scene enter | seam `entered_scene` and the start refresh | recovered, from `LEAVE_SCENE` |
  | `QUEST_CHECK_EQUAL` | 0 | 5 | none: no base or 7.2 request records a check result | `content/records.rs`, refresh only; `UNBUILT_QUEST_CHECK` keeps 19182 refused at accept | assumed: `[check, result]`, a check with no result reading 0, as a quest with no record reads state 0 |
  | `QUEST_VAR_EQUAL` | 38 | 55 | `QuestUpdateQuestVarReq` | `vars::on_update_quest_var`, `ContentEvent::QuestVar` | matches |
  | `QUEST_VAR_GREATER` | 3 | 1 | `QuestUpdateQuestVarReq` | the same | matches |
  | `SCENERY_STATE_EQUAL` | 0 | 4 | none (exec `ACTIVATE_SCENERY`) | `content/records.rs` on `ContentEvent::ExecState`, refreshed at start and login; the gate refuses a main with a step failing on `RUNNING` (71139) | assumed: `[primary, 0]` and the 7.2 client's `QuestSceneryState` code in `param_str`, a primary never activated reading `NONE`; what moves a scenery on from `RUNNING` is server data (079) |
  | `SCENE_LEVEL_TAG_EQ` | 14 | 1 | none (exec `CHANGE_LEVEL_TAG` or group Lua) | world-scene's `LevelTagChanged` | matches |
  | `SHOP_SELL_OUT` | 0 | 5 | `BuyGoodsReq` leaving every goods of the shop type at its limit | feature-shop's `ShopSoldOut`, `QuestTrigger::ShopSoldOut`, refreshed at start and login | assumed: `[shop type, 1]`, a `ShopGoodsExcelConfigData` shop type sold out |
  | `SKILL` | 0 | 3 | `EvtDoSkillSuccNotify`, an ability's skill start | seam `skill_succeeded`, `avatar_skill_started` | matches (never the normal attack) |
  | `SPECIFIC_WIDGET_ATTACHED` | 0 | 1 | `SetWidgetSlotReq` (an attach) | `content/items.rs` on `QuestTrigger::WidgetSlotsChanged`, refreshed at start and login; needs feature-widget, which slots 220133 by its `ConfigWidgetNew` row | assumed: `params[0]` a widget material sitting in a quick-use or attach-avatar slot |
  | `TEAM_DEAD` | 0 | 1 | `AvatarDieAnimationEndReq` on the last avatar | seam `revive.rs` `all_dead` | matches (outside a dungeon) |
  | `TIME_VAR_PASS_REFRESH_POLICY` | 0 | 9 | none (the time var check) | `time_var.rs`, on the time var check timer | recovered `[main, key]` and a `RefreshPolicyExcelConfigData` id in `param_str`; assumed for 990210, 200004 and 200005, in no policy table, each read as one daily reset (079) |
  | `TRIGGER_FIRE` | 75 | 54 | none of its own: the group trigger the client set off | world-group's `GroupTriggerFired`, to the avatar's player | matches (the `TriggerExcelConfigData` id, `findSceneTriggerId`) |
  | `UNLOCKED_RECIPE` | 1 | 0 | `UseItemReq` on a recipe item | feature-craft's `RecipeUnlocked` | matches (the `param_str` list) |
  | `UNLOCK_ANY_TRANS_POINT` | 0 | 4 | `UnlockTransPointReq` | player-core's `unlock_point`, `ContentEvent::PointUnlocked`, refreshed at start and login | assumed: `[scene, 0]` and a `param_str` point list, set to how many listed points are unlocked; the count the 7.2 export dropped is unknown, so one point finishes it |
  | `UNLOCK_TRANS_POINT` | 28 | 23 | `UnlockTransPointReq` | player-core's `unlock_point`, `ContentEvent::PointUnlocked` | matches (scene, point) |
  | `USE_ITEM` | 3 | 2 | `UseItemReq` | player-core's `ItemUsed` | matches (`params[0]` the item, by the count) |

  Fixed, test first: `QUEST_COND_IS_DAYTIME` (3 `Official` accept rows, all of world quest 20742,
  2074201 among them) had no handler, so the server refused all three and 20742 never started;
  official's `checkCond` falls to its `default:`, which holds. The entry `official` in
  `cond/player.rs` holds whatever its param, so the chain check's walk accepts on it and counts
  no touchpoint. Tests seen failing on a `todo!()` stub first:
  `is_daytime_holds_whatever_its_param`, `an_is_daytime_accept_cond_is_the_server_s_and_no_touchpoint`.
  Not fixed, with why: `ENTER_ROGUE_DUNGEON` waits on the roguelike activity (QST-260); the three
  Irodori contents wait on 7.2 ids for their requests (client recovery, 062); the 18 post-3.4
  kinds above stay unbuilt for 059's reasons. Left as found: `ENTER_DUNGEON` is raised on any
  entry into a dungeon scene, where official raises it only for enter type `ENTER_DUNGEON`;
  `EnteredScene` carries no enter type, and whether any 7.2 path enters a dungeon scene with
  another one is unchecked, so nothing is changed. The unknown-cond
  rule (an unsupported accept cond is false, official's `default:` true) stays as 059 records; no
  other 3.4 cond kind without a handler is in the 7.2 accept rows. The wiki page is regenerated
  from 7.2.0-wave52 and points at this table. In-game: QST-286's 82 checks, one per kind, not run.
- [11-28-2026] (06:09:31) Group-written global vars in the static chain check (Design, "Static
  chain check", class Group) on `feat/player-quest-chain-check-group-vars`, unit tests seen
  failing first. `QuestGlobalVarRow` reads `groups` from the 7.2 key `HHPODGKCNCF` (017, 018's
  entries table); the pack already carries the key, so no rebuild. A read global var no exec
  writes whose row lists groups is now a server-data touchpoint naming them, not a
  `GlobalVarNeverSet` stall (079, `#server-group-block-and-scene-lua`). Run on the 7.2.0-wave51
  pack: later mains reaching their end 1,965 to 1,978 (546 to 533 stall), `GlobalVarNeverSet` 27
  to 11, 3.4 mains unchanged; 34 server-data touchpoints over 16 mains on 30 vars and 26 groups,
  13 of the 16 mains (70067 among them) now reach their end, 70116, 76091 and 77191 stall further
  on (`NoFinishParent`, `ExclusiveTalks` on talk 7609107, `ContentNeverHolds`). Tests:
  `a_step_waiting_on_a_global_var_only_group_lua_writes_is_a_server_data_touchpoint`,
  `a_step_accepted_on_a_global_var_only_group_lua_writes_names_the_group`, real pack
  `main_70067_waits_on_group_lua_for_global_var_7006702_not_on_a_never_set_var`. No in-game
  check. The wiki page is regenerated from wave51. Global vars read by a quest step with neither
  an exec writer nor a group, to investigate (the step that reads each, and the cond):
  - 703901: 703902, 7013902, 7013903, 7014037, 7014901, 7731201, finish `EQUAL 1`; stalls 70149
    and 77312.
  - 1601904: 1601906, finish `NOT_EQUAL 0`; stalls 16019.
  - 402802: 402803, finish `EQUAL 1`; stalls 4028.
  - 501901: 501902, finish `EQUAL 1`; stalls 5019.
  - 7015301: 7015301, fail `EQUAL 1`; a fail that never fires, no stall.
  - 7419001: 7419018, finish `EQUAL 6`; stalls 74190.
  - 7500002: 7506001, finish `EQUAL 0`; holds at its default, no stall.
  - 7615501: 7615501, 7615503, 7615505 and 7615507, finish `EQUAL 0`; holds at its default.
  - 7610103: 7615601, finish `EQUAL 0`; holds at its default.
  - 7667402: 7667902 to 7667904, fail `EQUAL 1`; a fail that never fires, no stall.
  - 1003: 80321, finish `GREATER 2` and `LESS 8`.
  - Found by the same scan: 701204 (7015001, 7015002, 7712912, 7724201, finish `EQUAL 1`;
    stalls 70150, 77129 and 77242) and 7710001 to 7710003 (7716017, 7715904, 7720301 and
    7011801 to 7011815, finish `EQUAL 1`, 7011801 `EQUAL 0`; stalls 77160 and 77203). Those five
    stalls and the six above make wave51's 11 `GlobalVarNeverSet` stalls.

- [11-28-2026] (07:45:00) The cond default and the dungeon entry type, on
  `feat/player-quest-official-cond-default`. An accept cond with no handler (a known kind with no
  official or recovered reading, or a name this build cannot parse) now holds, as official 3.4's
  `checkCond` `default:` returns true; `[game.quest] strict_unsupported_cond = true` keeps the old
  false, stricter than official and off by default (059 Progress, 11-28). Contents keep no such
  default: official's `Quest::isCondSatisfy` reads only progress, which moves on a matching event
  alone. No 7.2.0-wave52 `Server/QuestAccept.json` row names an unhandled cond kind, so the chain
  check on 7.2.0-wave52 is unchanged: no main starts or reaches its end that did not before (3.4
  1,836 reach their end and 160 stall, later 1,977 and 534, touchpoints 12,893 and 13,724); the
  regenerated wiki page is identical. The `ENTER_DUNGEON` row of the touchpoint table above now
  matches official in full: world-scene's `EnteredScene` carries the enter type, and the seam
  raises `EnterDungeon` only for `ENTER_DUNGEON`, as official `onEnterDungeon` (QST-54). A login
  or arrival into a dungeon scene no longer counts; every in-world dungeon transfer is
  `ENTER_DUNGEON`, so no shipped step changes. QST-279's playthrough check is removed, superseded
  by QST-286's per-kind checks. In-game: QST-287's two pack edit checks, not run.
- [11-28-2026] (07:14:35) L25-1, QST-280's 6008 check: 600713 finished but 6008 never started,
  though B11's `Inferred` 600801 row (`STATE_EQUAL` 600713 3) held. Not an accept row fault: the
  gate refused 6008 for 600802's finish exec `SET_OPEN_STATE_V2`, which had no handler. 059
  recovers it and `BATCH_SET_OPEN_STATE` (059, 11-28 06:59:43), so 6008 and 6024 are startable on
  the 7.2.0-wave52 pack (2,066 to 2,068 startable mains). 600713's own forced accept still passes
  `UNLOCK_MIRROR_AVATAR_TEAM` and `DEL_SCENE_TEMP_RES`, both unrecovered (059, 079). The B11 rows
  stand; QST-280's check is marked fixed for rerun.
- [11-28-2026] (08:00:09) L25-3 (058, same date): the seed's rows of commission steps lack the
  commission's `QUEST_COND_DAILY_TASK_START`, so a finished commission accepts a step again when
  its parent's removals run the entrance's post quests (24007's 2400702). Official 3.4 gives it to
  all 1,757 of its rows of a step of a commission main (a main whose step a quest daily task
  names), under AND (1,700, first in 1,276), `LOGIC_A_AND_ETCOR` (45, first) or
  `LOGIC_A_AND_B_AND_ETCOR` (12, among the first two); the pack build gives it only to each
  commission's first step. Needed in the resource pack: the same cond, first, on every `FanSeed`
  and `Inferred` row of a step of a commission main that lacks it and reads AND or no comb (168
  `FanSeed` and 161 `Inferred` rows over 44 mains, none with another comb), then a pack build.
  Not built here: the pack repository is outside this task, and 058 has the server read the rows,
  never infer them.
- [11-28-2026] (08:46:35) L25-3 on pack 7.2.0-wave54, which gives the 329 rows of commission
  steps their commission's `QUEST_COND_DAILY_TASK_START`, first: the forced play of the B5, B9,
  B13 and B14 real pack tests never started a daily task, so later commission steps waited on its
  start and 4 tests left their mains open. Their helper now first sets the daily task that names a
  step of a commission main, as `dailytask set` does (official GM `DAILYTASK CLEAR` and `ADD`),
  and forces the entrance only when the task start did not accept it. The four pass on
  7.2.0-wave53 and 7.2.0-wave54. The QST-284 check on 24007 starts with
  `dailytask set 43150 @<uid>`; L25-3 is up for rerun on wave54.
- [11-28-2026] (17:50:23) Open question "Per-row provenance" answered (human, 2026-11-28:
  "README sentence per batch (recommended)"): provenance stays one `overlay/README.md` sentence
  per batch, with no row field and no pack format bump. No code changed.
- [11-28-2026] (18:13:18) Open question on the `source` of server-only rows answered (human,
  2026-11-28: a new label, the recommended option): `OverlaySource::Recorded` added to the reader,
  with `every_source_label_the_pack_writes_parses` covering it (seen failing first). The pack
  repository's accepted source list gains it with the first such batch there; no
  `format_minor` bump, but a pack carrying it needs a server that reads it. QST-96 waits only on
  server-only data now.
- [11-28-2026] (18:55:40) Review fixes for `Recorded`: no `format_minor` bump (a label is not a
  field, as 018's `Inferred` and `Extracted` precedent has it), a batch rule never rewrites a
  `Recorded` row either, and `an_unknown_source_label_is_refused_by_name` pins that a label the
  reader lacks fails the load by name. 079's Quest accept data entry notes that its rows are
  `Recorded`.
- [11-30-2026] (03:29:56) C2 on `feat/quest-accept-audit`, with 079's quest accept rows, checked
  against the rows they share with the 7.2.0-wave63 pack. Where 7.2 behaviour differs from this
  plan's `Inferred` rows it differs no more often than from official 3.4's own rows, so no rule is
  withdrawn; where one differs and the checks below allow, the new row replaces it. The sample:
  7.2 behaviour matches official 3.4 on every step of 1014, 1015 and 3007, and each shared talk of
  1014, 1015 and 2009 follows its plot step's `FINISH_PLOT` as the seeded rows need, so B1's
  withdrawal stands; 398 and 2009 keep official 3.4's rows (398's 39808 would wait on 39810
  failing, which never comes); 70828 has no step those rows cover. 6011's rows serialize its
  `subIdSet`, against R10, but take a new `SerializedSubIdSet` hint, so 6011 keeps B13's rows
  until its check runs. The rows the pack takes: every row for a step with no row unless its cause
  is in conflict, and a row 079 rates highest over a `FanSeed` or `Inferred` row that names
  different conds, never in a main whose 7.2 step set official 3.4 holds (official wins there, its
  equal seed rows included), a main with a ticked in-game check under 9.7, or a hand `Curated`
  row; a row naming a cause official 3.4 contradicts in most of the rows it holds, or a later step
  waiting on another main's step official 3.4 never backs, is left out. Then per main, against the
  wave63 pack: no new shape finding (hints included), no new accept cycle, no static chain end
  lost and no forced playthrough left open that ended before; a main failing one keeps its rows.
  The rows taken fill rowless steps (7519801, 7727503 and 7727603 also take R9's giving begin
  exec) and replace `FanSeed` and `Inferred` rows in mains whose 7.2 step set official 3.4 does
  not hold. Every row taken is `Recorded` (human answer 2026-11-28), those that also carry a
  rule's comb or exec among them (B7's finish comb on 502405, 7513410, 7609308 and 7609309,
  R9's begin exec on 7519801, 7710318, 7727503 and 7727603); the rule rows they leave in place
  stay `Inferred`. On the pack with them: findings 3,867 to
  3,720, derived 352 to 324, mains with a derived finding 92 to 86 (blocking 51 to 48), accept
  cycles 54 to 50, `NoAcceptData` mains 1,529 to 1,310, startable mains 2,182 to 2,358, mains the
  static chain check walks to their end 3,871 to 3,908. Cleared: 601, 5024, 6026, 75511 and 75935
  (76101 keeps its cycle); fewer findings or cycles in 605, 607, 608, 3022 and 6001. Tests
  `the_c2_mains_keep_no_derived_finding`, `every_step_of_a_c2_filled_main_has_an_accept_row` and
  `each_c2_filled_main_ends_on_its_own_rows_when_its_steps_finish_in_data_order` (forced play that
  forces no rowless step, past the 18 filled mains forced play left open before C2) seen failing
  on wave63 and passing on a pack with the rows; the other pack tests pass on both. The wiki pages
  `quest-accept.md` and `quest-accept-shape.md` are regenerated from that pack. In-game checks:
  QST-91 (601, 5024, 6026), QST-94 (75511, 75935) and three filled mains under QST-87, none run;
  they wait on a pack built with the rows, and QST-87 and QST-96 stay open until a live pack
  carries them.
- [11-30-2026] (03:29:56) C1: the open list, written from the pack with C2's rows into 079's quest
  accept entry (QST-95): 1,519 rowless steps in 1,310 mains (119 EQ mains whose activity the
  official schedule no longer runs, so their data is out of reach), 86 mains with a derived finding
  (12 of them on rows official holds as they are), 7 with only an accept cycle, 805 with hints
  only, and the combs B7 and B8 leave open. B8 stays built on the assumed answer to q253.
- [12-01-2026] (12:40:42) The 11-28 touchpoint table's "not built" rows brought up to main: the
  17 post-3.4 kinds left beside `FINISH_ANY_FOOD_COOK` have QST-59's handlers now, and
  `ENTER_ROGUE_DUNGEON` is raised on each roguelike level entry (QST-260). Each row names its
  producer and says whether its reading is official 3.4, recovered or assumed. Seven keep their
  mains refused at accept until the producer exists: both Abyss war kinds,
  `AVATAR_CAPTURE_ANIMAL`, `CALL_PLAYER_TRAIN_IN_RANGE`, `QUEST_CHECK_EQUAL`,
  `SPECIFIC_WIDGET_ATTACHED`, and `SCENERY_STATE_EQUAL` for a step failing on `RUNNING`. The
  three Irodori rows stay as they were. Docs only.
- [12-02-2026] The Abyss war touchpoint rows follow 059's 12-02 entry: a level now reaches state 3
  from the 7.2 map's `QuestAbyssWarStartLevelReq` and its content needs no plugin; the region
  content alone keeps 5011 to 5013 refused, under `UNBUILT_ABYSS_WAR_REGION_START`. Docs only.
- [12-02-2026] (20:20:00) The server-only rows' label is now `Recorded` (`OverlaySource::Recorded`);
  the reader still takes the older packs' spelling as an alias
  (`an_older_pack_s_label_spelling_reads_as_recorded`). The pack repository's build needs
  `Recorded` in its accepted source list before it writes the new spelling.
- [12-03-2026] (08:50:00) B15 and T6 on `feat/player-quest-giving-activation-rule`. Official 3.4
  re-measured on its quest excel: 446 steps finish on a giving, 393 (88%) open it in their own
  begin exec, so R9 holds. The chain check now stalls a step finished on a giving no begin,
  finish or fail exec in the pack opens (`GivingNeverOpened`, tests seen failing on a `todo!()`
  first); the walk had assumed every hand-in. On 7.2.0-gacha-next: 3.4 mains 1,996 (1,758 reach
  their end, 238 stall, none on a giving), later 2,511 (2,105, 406), 17 later mains stalling
  `GivingNeverOpened`. Six of them have an `Inferred` row written after B12 with no begin exec;
  B15 gives each R9's begin exec (7007701, 7081901, 7082001, 7509101, 7524008, 7727202). Pack
  7.2.0-wave91 is 7.2.0-gacha-next with only those 6 rows of `Server/QuestAccept.json` changed.
  Chain check on wave91: 3.4 unchanged, later 2,111 reach their end and 400 stall, 11 on a giving
  (74179's `Recorded` entrance 7417902, and 73695, 74651 to 74658 and 77279, whose giving steps
  have no accept row). Shape check unchanged on both: 3,326 findings, 80 blocking in 40 mains.
  The `quest_chain_check` example now loads the NPC area, without which the walk panicked.
  In-game: QST-299's six checks, not run.
- [12-03-2026] (08:50:00) World quest entrances, a structural rule (no text): calibrated on the
  first step of the 1,333 world quest mains whose rows are official 3.4's. Official starts 447 on
  a state cond, 216 on a talk alone, 174 on an activity cond, 68 on a reputation request, 66 on a
  global var and the rest on mixes. "The talk whose id is the first step's" matches 210 of 945
  (22%); limited to talks whose begin conds name no step of the main, 210 of 330 (64%); the main's
  lowest talk 210 of 1,080; "after the prologue" (`STATE_EQUAL [99902, 3]`) 87 of 1,325. All are
  under the 85% bar, so no rows are written; world quest entrances still need their accept data
  (079 "Quest accept data").
- [12-03-2026] (09:16:00) Chain check regression on `fix/player-quest-chain-reach-regression`.
  The 11-28 page had 1,836 of 1,996 3.4 mains reach their end; on 7.2.0-gacha-next 1,758 did. All
  79 mains lost are hangouts (19001 to 19148; 77 `Cycle`, 2 `ContentNeverHolds`); 465 gained.
  Not the pack: 7.2.0-gacha-next and its rollbacks prev79 and prev80 walk alike, and
  `Server/QuestCoopPoint.json` matches official 3.4's coop point column on every 3.4 step. The
  cause is `14b94e69a` (11-30), official `canAcceptCoopPointNormalQuest`: a hangout step is
  refused outside its coop point, and the walk accepted the entrance as a GM accept without
  entering a coop, so the next step's accept failed and the step reported `Cycle`. The gate is
  right; the walk lacked the client's `StartCoopPointReq`. Fix: the walk enters the main's
  earliest point first (Design, "Static chain check", step 1), tests seen failing on `Cycle`
  first. After, on 7.2.0-wave92: 3.4 1,837 reach their end and 159 stall, 66 on `Cycle`, the
  11-28 list of stalls less 465; later 2,113 and 398. The 3 `QUEST_COND_MAIN_COOP_START`
  touchpoints are gone, since the coop start now holds that cond. No pack row moved, so no pack
  rule. Rule for the walk: a gate on state only a client request sets needs the walk to make
  that request, and a change to a quest gate reruns the check on the live pack and diffs the 3.4
  stall list against the page's.
- [12-03-2026] (09:20:00) B15's seventh row, the coordinator's decision (built on the assumed
  answer, the human to confirm): R9 applies to 7417902 (main 74179) as to B15's other rows, its
  begin exec `QUEST_EXEC_ACTIVE_ITEM_GIVING [7417902]` added and every other field of its
  `Recorded` row kept. Pack 7.2.0-wave92 is 7.2.0-wave91 with only that row of
  `Server/QuestAccept.json` changed. Chain check on wave92: 74179 no longer stalls on
  `GivingNeverOpened` (later 10 on a giving, from 11); it now stalls `NoFinishParent`. In-game:
  QST-299's 7417902 check, not run.
- [12-03-2026] (14:10:00) The 3.4 chain check stalls triaged on `fix/player-quest-34-chain-stalls`.
  On 7.2.0-gacha-next before: 3.4 1,837 reach their end and 159 stall (66 `Cycle`, 29
  `NoFinishParent`, 26 `Spent`, 17 `TalkNeverBegins`, 15 `ContentNeverHolds`, 4
  `AcceptNeverHolds`, 2 `TalkMissing`); later 2,114 and 397. No stall traced to a server bug:
  every one checked was the walk or the data. Four walk limitations fixed (Design, "Static chain
  check", step 2), each with a unit test seen failing first: a Client accept cond counted true
  once holds for later accepts, so daily steps co-accepted on `DAILY_TASK_START` all go live
  before one moves (20020 and 20047 had one step spend the talk or progress its sibling needed);
  a step that only rolls back is driven last (416 drove its "not now" plot 41602 first); a talk
  beginning on a quest var only the client writes has that var set first (20063's talks wait on
  var 0, which only its quest Lua picks); a side talk setting a var is played while no step is
  live (21027's 2102704 to 2102706 wait on var 2, which talks 2102707 to 2102709 set). Gained:
  416, 421, 466, 491, 1007, 2023, 10501, 11101, 19068, 20016, 20020, 20047, 20051, 20060, 20063,
  20701, 21027, 21029, 22017, 22036, 22106, 22116, 22301, 22305, 40089, 41125, 71800, 71803,
  72273, 72277. A first cut that also put rollbacks writing a var last lost 72107, whose answers
  each set a var and return to their hub; those keep their
  place. After: 3.4 1,867 and 129 (54 `Cycle`, 29 `NoFinishParent`, 22 `Spent`, 11
  `ContentNeverHolds`, 9 `TalkNeverBegins`, 2 `AcceptNeverHolds`, 2 `TalkMissing`), 30 gained and
  none lost; later 2,123 and 388, 9 gained and none lost. No pack row moved.
  - **Official dead ends, 85.** No step of these mains finishes its parent, in official 3.4's
    quest excel or in the 7.2 client's quest data, so official never finishes them either; most
    are hidden counters and repeatable trackers that roll their parent back: `Cycle` 348, 349,
    500 to 509, 515 to 521, 523, 524, 20000, 21005, 21016, 21017, 70110, 71068, 71801, 71806,
    72159, 72805, 72810, 72811, 73101, 73102, 73194 to 73197, 73201, 73217, 73218, 73243,
    79012, 79036; `NoFinishParent` 1026, 10300, 11007, 19088, 19089, 21013, 40088, 41001,
    41115, 71004, 71021, 71079, 71661, 72669, 73198, 73199, 73200, 73202, 73230, 73258, 73277,
    73283, 73284, 73288, 79014, 79015, 79033, 79040, 90001; `ContentNeverHolds` 522, 71001,
    71658, 72128, 72667; `Spent` 995, 79032, 79037; `TalkMissing` 310, 72109;
    `AcceptNeverHolds` 19046.
  - **Walk limitations left, 44.** A Lua key, plot or talk two steps need fires once in a walk
    (Design, step 4): `Spent` 3020, 19043, 19045, 23019, 70003, 71006, 71012, 71821, 73005 (Lua
    keys), 424, 996, 20039, 73015 (plots), 11019, 71008, 79029 (talks); official raises a plot
    or key again each time the client sends it. An item a Client content assumes is never put in
    the bag, so a later `ITEM_LESS_THAN` fail or `DEL_PACK_ITEM` sees none: 70821, 70822, 71813
    (`Spent` on `OBTAIN_ITEM`), 20036, 40013. A var an exec resets that the client's quest Lua
    then counts up never reaches its accept values: 41413. A step accepted on another step's
    failure, the fail content External, never fails in the walk: 73063 (official branches on
    7306103 finishing first). Not yet traced one by one: `Cycle` 1001, 2022, 12029, 20043,
    20048, 20102, 22001, 22002; `ContentNeverHolds` 20059, 22107, 70005, 73269;
    `TalkNeverBegins` 11103, 11201, 21012, 22028, 23012, 41131, 73108, 73272, 79000.
  - Wiki page `quest-chain-check.md` regenerated from the after run. No in-game check: the walk
    is a static tool.
- [12-04-2026] (21:43:22) On `fix/game-quest-transmit-retcode`: `quest accept <id> --force` on a
  rewind step whose accept conds fail now adds
  `quest <id> is a rewind step whose accept conds fail: a relog or rollback drops it`
  (`api::rollback_refuses`), after the rowless warning above. Official 3.4
  `internalRollbackParentQuest` re-accepts a target with a `beginExec` unforced, and ours takes
  that branch for every target, so the check covers every rewind step. Test
  `forcing_a_rewind_step_whose_accept_conds_fail_warns_that_a_relog_drops_it`, seen failing on a
  `todo!()` first. No in-game check: console reply text only.
- [12-05-2026] (07:07:18) The live pack carries accept rows for 7066604, 7066704, 7066801 and
  7066901 (`QUEST_COND_GCG_EXP_OVERFLOW` on the lock's level), the four steps the 11-26 lines
  above left with none (079 "Quest accept data").
- [12-11-2026] (03:58:21) On `fix/player-quest-chain-spent`, Design step 4 ("fires at most once in
  a walk") reworked for the later-era `Spent` stalls. Design, written before the tests:
  - A live step's `FINISH_PLOT` or `LUA_NOTIFY` content raises its plot or key once per content
    (the guard is `Spent::Content(step, index)`, no longer the plot or key), so a later step
    finishing on the same plot or key gets it raised again: official raises one each time the
    client or group sends it. An accept cond on a Lua key still takes it once.
  - A live step's `COMPLETE_TALK` or `COMPLETE_ANY_TALK` content plays a talk already played
    again, once per step, only while its begin conds hold now (the 7.2 client offers a talk
    whenever they hold, and `NpcTalkReq` checks none, QST-97). Side talks and accept conds still
    play a talk once.
  - The walk's `WorldReads::talk_gadget` answers the gadget the talk row's `extraLoadMarkId`
    names, as the client talks to that gadget, so `SET_GADGET_STATE` no longer refuses every
    gadget talk in the sceneless walk (narrowed to scripted gadgets on 12-11, below).
  - Tests, unit, in `chain.rs`: a talk two steps finish on is played again once its begin conds
    hold for the later step; one whose begin conds name only the earlier step stalls `Spent`; a
    Lua key and a plot two steps finish on are raised again; a gadget talk setting its gadget's
    state finishes its step. No in-game check: the walk is a static tool.
- [12-11-2026] (04:13:13) Same branch, built and measured on 7.2.0-gacha-next. One rule added
  while tracing 14044: a live step's talk, plot or Lua key that would fail the step rather than
  finish it (its fail comb holds with the event counted, its finish comb does not) fires only once
  nothing else moves, as a player meets 1404417 before the talk that would fail 1404410 (test
  `a_talk_a_step_also_fails_on_waits_for_the_step_s_other_objectives`). A talk is heard once per
  step rather than once per content, so a `COMPLETE_ANY_TALK` whose first talk is refused still
  plays the next (test `an_any_talk_content_plays_its_next_talk_once_the_first_is_refused`). Chain check before and
  after: 3.4 1,867 / 129 to 1,882 / 114 end / stall, later 2,136 / 375 to 2,177 / 334; no main
  that reached its end stalls now. Later `Spent` stalls 51 to 9.
  - The 35 later `Spent` mains traced one by one: 34 are walk artefacts, 1 a data gap. 29 now
    reach their end. 73238, 15033 and 74124 get past the event and stall later: 7323835 and
    7323836 each finish on the other's finish under AND (`Cycle`); 1503308 waits on an AND of
    three global vars; 7412403's `ROLLBACK_QUEST` to 7412402 drops 7412404 each time (`Cycle`).
    75129 and 75208 keep `Spent`: talk 7512944's `NOTIFY_GROUP_LUA` exec needs a group scene the
    sceneless walk lacks, and talk 7515011 writes a var of main 75150, which a one-main walk
    never runs; the server takes both in play.
  - Data gap: 25033. 2503302's finish exec unregisters group 133504103, whose key 1335041031
    2503303 finishes on, so 2503303 must be live with 2503302 (its seeded row waits on 2503302's
    finish). The walk raised the key again here and let it past; it stalls there again since the
    fix below.
  - No server gap: `NpcTalkReq` checks no begin conds (QST-97), each plot and key send moves every
    live step (QST-42, QST-210), and none of `COMPLETE_TALK`, `FINISH_PLOT` or `LUA_NOTIFY` is
    re-read at accept, as official 3.4. No in-game check: the walk is a static tool.
- [12-11-2026] (04:58:53) Same branch, fixes after two reviews found the walk let mains end that a
  player stalls on. Design, tests first (each seen failing before its fix, but for the two table
  and function-return scan tests, added with the scan fix):
  - `analysis/group_scripts.rs`: `GroupScripts::scan` reads every `Scene/<N>/scene<N>_group<id>.lua`
    with the `Common` scripts it requires: the configs under `gadgets`, and each
    `AddQuestProgress` (and `TLA_add_quest_progress`) site's key, resolved through the script's
    literal fields, locals and `..` chains, with its trigger's `trigger_count` (0, or a function
    no trigger names: no limit; the field left out: once, as the Lua loader reads it). A key
    built where the scan can't follow is matched by the literal text around it. The example
    passes it to the walk with `ChainCheck::with_scripts`; without it a gadget talk is refused
    and keys stay unchecked, as on `main`.
  - A gadget talk's `SET_GADGET_STATE` holds only on a config its group's script lists under
    `gadgets`, as the server's `talk_gadget` needs a `Gadget` entity.
  - A Lua key is not raised once ended steps unregistered every group that sends it, a key no
    script names belonging to its `<group><n>` group. A main that ends having raised a key more
    often than its sites send it, or a key with no site at all, stalls `Spent` at the first step
    that did. A talk beginning on `QUEST_COND_GADGET_TALK_STATE_EQUAL` is not played again, and
    `FINISH_PLOT` on plot 0 never holds.
  - Chain check, end / stall: before the branch 3.4 1,867 / 129, later 2,136 / 375; branch head
    before these fixes 1,882 / 114 and 2,177 / 334; now 1,830 / 166 and 1,544 / 967. 685 mains
    that ended at branch head stall now, 52 3.4 and 633 later; none ends that stalled. 13024,
    74217 and 75121 stall on a talk gadget no group script lists; 25033 stalls at 2503303 on key
    1335041031; 73298 at 7329802; 383, 388, 421, 994, 996, 1024, 70064 and 74104 on plot 0. Of
    the 674 key stalls, 669 (44 3.4, 625 later) name a key no group or `Common` script of the
    pack quotes, checked by a text search of the scripts. The other five have a site and were
    not traced against official: 40011 and 40012 need a key of group 144002901 after 4001105 and
    4001207 unregistered it; 70141, 71821 and 11200 raise a key of a once-only trigger more
    often than it fires. 3020, 11019, 19043, 23019, 70003, 71006 and 79029 still end (pack test
    `with_its_group_scripts_the_chain_check_stalls_on_their_gaps_only`). No in-game check: the
    walk is a static tool.
