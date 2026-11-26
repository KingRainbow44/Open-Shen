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
- which findings the evidence at hand settles offline, and which need a recording of the official
  server, with the packets and moments to record (Design, "Evidence" and "Capture");
- the `Curated` row rules, format and provenance (Design, "Offline rules" and "Curated rows");
- the shape check that keeps the counts reproducible and stops regressions (Design, "The shape
  check");
- a batched task list, story mains first.

Left to other plans: the accept lifecycle and the gate (`058_QUEST_CORE`), the cond, content and
exec handlers (`059_QUEST_HANDLERS`), the talk table and its begin conds (`060_QUEST_TALK_TASKS`,
`017_RESOURCES_TABLES`), the overlay format and the seed command (`018_RESOURCE_PACK`), and the
sub quests that have no row at all (`079_SERVER_DATA.md#quest-accept-data`,
`docs/wiki/missing-resources/quest-accept.md`). This plan reshapes rows that exist; filling an
entrance placeholder is 079's, though the capture sessions below record both at once.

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

Talk begin conds come from the pack's `ExcelBinOutput/TalkExcelConfigData.json` (45,699 talks),
which covers all but 152 of the 16,172 steps finished by a talk; the quest files' own talk lists
miss the talks of 1,423 of them.

Strong detectors are D1, D2, D2b, D3's deadlock, never-holds and fail-at-accept cases, D4 and D5:
each names a contradiction between the rows and client data official reads. The rest (D3's
late-watcher and lost-fail cases, D6, D7, D8) are hints. D8 fires on mains 306 and 356, which were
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

1. **Captured**: a recording of the official server (below). Settles anything, combs and entrance
   conds included.
2. **Repaired**: a non-chain `FanSeed` row (three-param state conds, AstaPS-Resource's repairs
   from older binouts). Kept as is; a finding on one goes to capture.
3. **Derived**: a mechanical rule from client data official reads (D1 to D5, rules R1 to R6
   below), the official 3.4 semantics of the content or cond involved, and the main's own data.
   Settles the finding offline.
4. **Hint**: D3's weak cases, D6 to D8, `subIdSet`, the two-param tell, guide data (several
   steps guiding to different NPCs at once), the client's quest Lua (`luaPath`, not in the pack;
   client recovery from the 7.2 client). Never settles a row alone; it picks capture targets or
   backs a derived rule.
5. **Reported**: what players saw on official (the maintainer's reports, quest log screenshots,
   videos showing several objectives at once), as the ascension rows already use. Backs a derived
   rule or a hint; alone it settles only a cond no other evidence touches, as with the ascension
   adventure ranks, and the row's provenance says so.

AstaPS and Grasscutter force or re-check steps at login for some mains (AstaPS's per-region quest
support classes, 303's statues); their choices count as Reported, never as Derived.

Settled offline: every strong finding whose rule (below) yields one answer, 910 mains. Needs a
capture: the 881 hint-only mains, every finding a rule leaves open (R5 without a counter, a comb
choice, an entrance cond), every finding on a Repaired row, and every EQ main whose event has
closed on official, which no recording can reach any more (those stay on their derived rows, or
blocked).

### Offline rules

A rule rewrites rows of one main and is applied to the whole main at once. "Co-accept B with A"
means B's row gets A's accept cond (and comb), so official's post quest pass accepts both on the
same event.

- **R0 Re-anchor.** Let S be the steps a batch moves off the chain. A step whose chain cond names
  a member of S is re-anchored to the nearest step before that member on the chain that is not in
  S. Applied first, so S's anchors no longer wait on S.
- **R1 Counter.** A step consuming progress id `p` is co-accepted with the earliest producer of
  `p` in its main (the producer the others are ordered after). A begin exec producer counts as
  producing at its own accept. 398 precedent: 39805 and 39806 wait on 39801, as 39802 does.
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
- **R5 Parallel group.** Steps sharing an `LOGIC_OR` talk group are co-accepted with the group's
  first step by `order`. The step after the group keeps its cond only when a counter (R1) or a
  state content (R3) ties the group's ends together; otherwise what it waits on (all, or any, of
  the group) is a capture question.
- **R6 Rollback.** A rollback target with no row is 079's placeholder problem, not a shape
  finding; nothing here.

A batch is applied when, after it, the shape check shows the main's strong findings gone, no new
finding, and the `finishParent` path free of cycles. A rule that would rewrite a Repaired or
`Curated` row stops the batch for that main and sends it to capture.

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
- One batch per commit in the resource pack repository, its rows appended in `subId` order.

Provenance lives where it does today, since the server reads overlay rows with
`deny_unknown_fields` and a new row field needs a pack format bump:

- the `QuestAccept` paragraph of `overlay/README.md` gains one sentence per batch: the mains, the
  rule or recording, the evidence class from "Evidence", and the row count;
- 079's quest accept entry gains a dated line per batch;
- this plan's Progress gains a dated line per batch, with the shape check's counts before and
  after.

### Capture

What a recording of the official server must hold to settle a main, for the recovery tool 079
specifies. One playthrough per main on an account standing just before its entrance; a second
account where a comb or a branch is open.

Record, down unless marked, with the 7.2 cmd ids from `crates/open-shen-proto/v72`:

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
    HiddenWorldStep,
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
  `docs/wiki/missing-resources/quest-accept-shape.md`: mains by type, each with its findings and
  anchors, the list a contributor picks from.
- No proposal writer: the anchors are the proposal, and an agent writes the rows by hand per
  batch.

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

## Persistence

None.

## Events and intents

None.

## Packets

None sent or handled. The recorded set is in Design, "Capture".

## Data

| Table | Source | 7.2 status |
|---|---|---|
| `Server/QuestAccept.json` | resource pack repository overlay | present; 98% chain-shaped (Measurements) |
| `BinOutput/Quest/<id>.json` | animegamedata2 | present; `order`, `showType`, `finishParent`, `subIdSet`, finish and fail contents and execs read |
| `ExcelBinOutput/TalkExcelConfigData.json` | animegamedata2 | present, 45,699 talks with `beginCond` and `beginCondComb`; the server reads neither yet |
| `ExcelBinOutput/MainQuestExcelConfigData.json` | animegamedata2 | present; `type` (blank for AQ) orders the batches |
| Official accept conds, combs, begin execs | official server only | missing; `079_SERVER_DATA.md#quest-accept-data` |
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
- `a_never_finishing_side_step_off_the_finish_parent_path_is_not_blocking`.
- `a_co_accepted_row_clears_its_finding`: the R1 fix of a fixture main leaves no finding.
- Talk rows: `talk_begin_conds_drop_blank_padding` in `open-shen-resources`.

Real pack tests in `crates/open-shen-player-quest/tests/pack.rs`, one group per batch, like the
statue and ascension tests: each fixed main is startable, its co-accepted steps are live together
after the anchor's event, a counter reaches its count, and the parent finishes when its steps are
finished in data order. `shape` over the real pack reports no strong finding for the batch's
mains.

In-game checks, per batch, unticked under the batch's feature in `docs/CATALOGUE.md` (QST-88 to
QST-94, QST-224 and QST-225): play each fixed main from its entrance on a fresh or
prepared account, and see its parent finish and the next main start. A batch of more than ten
mains records one check per main for its AQ and LQ mains and a sample of three for the rest.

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
- [ ] **B2 (P0).** Main 371 (R2: 37115 with 37109; 37114 is a hint and goes to capture), 398's
  talk group (R5: 39802 to 39804 with 39802, whose counter 39805 ties the group), 1029 and 11014
  (R5 where a counter or state content ties the group, else to capture). D8-only 306, 351, 356,
  370 and 20101: no change; their hints go to the capture queue.
- [ ] **B3 (P1).** The other AQ mains with a strong finding (the AQ list in Measurements less B1
  and B2), blocking ones first, then those lacking only their entrance row before those lacking
  more. Tests drive them from a `force` accepted entrance, as
  `a_forced_main_s_next_step_accepts_on_its_own` does.
- [ ] **B4 (P1).** LQ, 137 mains with a strong finding (82 blocking).
- [ ] **B5 (P2).** IQ (129, 63 blocking) and EQ (70, 50 blocking).
- [ ] **B6 (P3).** WQ (498, 286 blocking), in batches of about 50 by id.
- [ ] **C1.** The capture queue: every main left open by B1 to B6 and the 881 hint-only mains,
  AQ and LQ first, written into 079's quest accept entry as the recording list with the moments
  of Design, "Capture". EQ mains whose event has closed are listed as unrecordable.
- [ ] **C2.** Once recordings exist: re-check a sample of derived mains (at least 398, 1014, 2009,
  3007, 70828) against them; a rule a recording contradicts is withdrawn and its batches redone.

Each batch: run the shape check before and after, write the rows, the README sentence, the
tests, the in-game checks and a Progress line here, and a dated line under 079's entry.

## Open questions

- `source` for rows rebuilt from an official recording: `Curated` (default until answered, so no
  format change) or a new `Captured` value of `OverlaySource`, which needs a server change and a
  pack format bump.
- Per-row provenance: a row field (`curatedFrom`, accepted and ignored by the server like
  `seededFrom`, behind a pack format bump) or the README sentence per batch (default until
  answered).
- R5 successors with no counter or state content tying the group: wait on all of the group
  (`LOGIC_AND`) or on any. Default until answered: leave the main to capture.
- Mains whose official 3.4 accept rows differ from the seed (371, 398, 3007 and 3022 among the
  AQ list): take official's rows before any rule runs, or run the rules over the seed. Default
  until answered: B2 and B3 wait.
- `TalkGate` (D2) fires on 1014, 1015 and 2009, whose rows official holds as they are: keep it
  `Derived`, demote it to `Hint`, or narrow it to talks whose gating step does not finish on
  its own plot. Default until answered: `Derived`, as designed.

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
  it in game, and 079's quest accept entry records what to capture. Real pack tests
  `main_1014_ends_on_its_seeded_rows_and_101301_waits_on_its_end`,
  `main_1015_ends_on_its_seeded_rows_and_accepts_101604` and
  `main_2009_s_parent_finishes_on_its_seeded_rows` pin it (they pass on the unchanged pack, so
  there was no failing stage). 101301 still never accepts on its own: the gate holds main 1013,
  which uses `QUEST_CONTENT_ITEM_LESS_THAN_BARGAIN` (059 lists it, 060 has not built it).
- [11-26-2026] (04:35:29) T1 built on the same branch: `TalkRow::begin_cond` (`TalkCond`, string
  params with trailing blanks dropped) and `begin_cond_comb`, `SubQuestRow::show_type` and
  `sub_id_set` (017); `shape.rs` with 12 kinds (D6 has none: R6 says nothing here), tests seen
  failing first; `quest-report --shape [--main <id>] [--json]`; the `quest_accept_shape` example
  and `docs/wiki/missing-resources/quest-accept-shape.md`. `finished_before` follows a step's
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
