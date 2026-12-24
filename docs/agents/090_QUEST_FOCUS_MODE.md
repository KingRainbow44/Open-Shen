# Focused Experience Mode: quest quick launch and the focus toggle

Build **Focused Experience Mode**: the quest menu's quick launch plus its focus-mode toggle. The
human asked for it; they noticed the toggle missing on "The Journey Home" (Nod-Krai archon quest
prelude).

(Local paths in the brief below are elided.)

## What exists now
- `crates/open-shen-player-quest/src/handlers.rs`: `on_focus_quit` always answers
  `QUEST_NOT_IN_FOCUS_MODE` (418); `on_quick_launch` always answers
  `QUEST_QUICK_LAUNCH_OPENSTATE_OFF` (425). Catalogue items PRO-330 and PRO-331
  (`docs/CATALOGUE.md`) and plan `docs/agents/059_QUEST_HANDLERS.md` describe that.
- Protocol (base names in `crates/open-shen-proto/base/proto/cmd_quest.proto`; 7.2 names in
  `crates/open-shen-proto/v72/`): `QuestQuickLaunchReq {is_enter_focus_mode, quest_id}` / `Rsp
  {retcode, quest_id, is_enter_focus_mode}`, `QuestQuickLaunchUpdateNotify {quest_id_list}`,
  `QuestFocusModeNotify {is_focus_mode, focused_parent_quest_id_list}`, `QuestFocusQuitReq
  {reason: QuitFocusReason}` / `Rsp {reason, retcode}`, and `ParentQuest.is_focus_mode`. All have
  7.2 ids. The server never sends the two notifies today.
- Data (the live pack, `ExcelBinOutput/QuestQuickLaunchExcelConfigData.json`, 13 rows): `questId`,
  `mainQuestId`, `chapterId`, `openState`, an unnamed bool `NONGFANODMO` (on 7 rows; likely "may
  enter focus mode", verify), an unnamed string `KBKANJBFLHG` ("3,1340" on the Natlan row only;
  likely scene,point teleport, verify). Check how the resources crate loads (or doesn't load) this
  excel and whether those fields have names.
- Open states (`OpenStateConfigData.json`): `OPEN_STATE_QUEST_FOCUS` 4601 (cond: quest 39604
  finished), `OPEN_STATE_QUEST_FOCUS_GUIDE` 4602, quick-launch states 5014, 5504, 5601, 5705, 5811
  (NK), 6017 (NODKRAI), 6205, 6302, 6401, 6508, 6601, 6602, each cond AR 28 + quest 102510
  finished. Find out whether the server's open-state code already evaluates these conds.

## Steps
1. **Client analysis first (static).** Find out from the 7.2 client what makes the quick launch
   button and the focus toggle appear (open state, the quest in `QuestQuickLaunchUpdateNotify`'s
   list, quest/main state, chapter), what the client does after a successful
   `QuestQuickLaunchRsp` and after `QuestFocusModeNotify`, what `QuitFocusReason` values mean and
   when the client sends `QuestFocusQuitReq`, and what focus mode hides or blocks. Record findings
   (with RVAs or class/method names) in your plan.
2. **Design** in a new plan `docs/agents/090_QUEST_FOCUS_MODE.md`: types, signatures, behaviour,
   which parts get unit tests, which get in-game checks. Mark clearly which behaviour comes from
   the client or data and which is inferred.
3. **Tests, then implementation**, in the crates that own the behaviour (likely
   `open-shen-player-quest`, plus resources for the excel). Expected shape, adjust to what step 1
   shows:
   - send `QuestQuickLaunchUpdateNotify` with the launchable quests at login and whenever the set
     changes (open state opens, quest accepted/finished);
   - `QuestQuickLaunchReq`: refuse with the right retcode when the open state is closed / the
     quest isn't launchable / focus requested where not allowed; otherwise accept and start the
     quest (as a normal accept would, through the existing quest ops), teleport if the row names a
     point, enter focus mode if asked;
   - focus mode state kept per player (saved if the client expects it across relog),
     `ParentQuest.is_focus_mode` set, `QuestFocusModeNotify` sent on enter/leave;
   - `QuestFocusQuitReq` leaves focus mode; focus also ends when the focused main finishes, fails
     or is cleared;
   - whatever else step 1 says the server must refuse or do while focused.
   Keep it the least code that works; reuse existing quest ops, open-state and teleport helpers.
4. Docs: rework PRO-330/PRO-331 to the new behaviour, add feature entries under the right quest
   area of `docs/CATALOGUE.md` (next free IDs) with unticked `**In-game:**` checks (one should be:
   on an account with the Nod-Krai open states, the quest menu shows quick launch and the focus
   toggle on main 6000/6004, launching it starts the quest and enters focus mode), update
   `docs/CHECKLIST.md` counts, and the `INDEX.md` entries of files you add.
5. Run the touched crates' tests until green.

---

# Agent

## Client findings (7.2, static)

Addresses are image addresses in the 7.2 executable. The quest module's packet switch is
`0x1534B2750`; before it, `0x153484CE0` queues some packets (5980 and 1657 among them) for the
module's deferred handler `0x1534B49D0`, and both paths run.

- **`QuestQuickLaunchUpdateNotify` (4893)**, handler `0x153484C30`: replaces the module's quick
  launch set (`0x1488F2D00`). Each listed id is looked up in the quick launch excel **by
  `questId`** (`0x14A99FC30`), and the row's main quest id and chapter id go into the two lookups
  the quest menu reads. So the list carries row `questId`s, and a main or chapter shows quick
  launch only while its row's quest is listed. An id with no row is skipped.
- **`QuestQuickLaunchRsp` (1657)**, handler `0x1534885D0`: retcode 425 shows the quick launch open
  state tip; any other non-zero retcode goes to the generic retcode tip. On success it looks the
  row up by `quest_id`, and builds a track handle for the row's main (`0x14EBE8620`). Without focus
  it shows a dialog for that main; with focus it shows the same dialog when the reply's field 12
  (`unknown_1`) is non-zero, else it tracks the main and navigates to it (`0x15346F290`). The
  deferred handler `0x153493EE0` posts client event 225 (quick launch) with the quest id. The
  client never teleports by itself.
- **`QuestFocusModeNotify` (5980)**: fields are 10 (uint32), 11 (uint32 list), 12 (uint32 list),
  13 (bool); parser `0x14C2CC210`. The immediate handler `0x1534787E0` keeps field 10 (cooldown
  end, inferred from `CONST_VALUE_QUEST_FOCUS_CD` and `RET_QUEST_FOCUS_MODE_IN_CD`, unread here).
  The deferred handler `0x1534B52F0` replaces the module's focused parent list with field 11, sets
  its focus flag from 13 and posts client event 218 (focus data update); `0x153477CF0` posts each
  id of field 12 as a quit focus hint (client event 219). Field 11 is now named
  `focused_parent_quest_id_list` in the protocol; 12 stays unnamed and unsent.
- **`QuestFocusQuitRsp` (27014)**, handler `0x1534755E0`: a non-zero retcode goes to the retcode
  tip (with a retry callback); success shows one of two texts, the one for reason 1 (`MUTUAL`) or
  the default.
- `ParentQuest` field 9 is `is_focus_mode` in 7.2; base lacked it and now has it at 16.
- Retcodes the client knows for focus: 416 in cooldown, 417 already in focus, 418 not in focus,
  419 parent can't start focus, 420 parent missing, 421 focus operation banned, 422 a gallery is
  running, 423 a trial avatar is in use, 424 focus open state closed, 425 quick launch open state
  closed, 426 parent can't start focus without resources.
- The client has a reconnect reason "enter quest focus" (`ClientReconnectNotify` reason 3) and a
  resource exclusion reason "excluded by focus quest": official focus mode rebuilds the world
  without other quests' content. Not built here (below).
- Unresolved: what makes the focus toggle itself appear in the quick launch dialog. The rows'
  unnamed bool (`NONGFANODMO`) is the likely gate, but no reader was traced.

## Data findings

- The excel was not loaded. `KBKANJBFLHG` is `scene,point`: scene 3's point 1340 is a
  `VirtualTransPoint` with the Natlan archon quest map mark, so it is the launch's teleport.
- The Nod-Krai rows: 600020 (main 6000) on `OPEN_STATE_QUEST_QUICKLAUNCH_NODKRAI` (6017),
  600401 (main 6004) on `OPEN_STATE_QUEST_QUICKLAUNCH_NK` (5811).
- `NONGFANODMO` is on 7 rows. The 6 without it (Escoffier 1404401, Skirk 1503410, Durin 1600001,
  Varka 1600901, Linnea 1601801, Lohen 1001101) have client-openable open states and accept conds
  `QUEST_COND_PERSONAL_LINE_UNLOCK` plus a global var, so a launch skipping their conds would
  bypass the line. The server reads the flag as "the launch skips the accept conds" (I).
- The quick launch open states' conds are plain AR and quest conds, which `open_state::recheck`
  already opens; the `allowClientOpen` ones are opened by the client.

## Design

Behaviour marked (C) is read from the client, (D) from the data, (I) inferred.

`open-shen-resources`:
- `QuickLaunchRow { quest_id: QuestId, main_quest_id: MainQuestId, open_state: String,
  trans_point: String, skips_accept_conds: bool }` (`trans_point` aliases `KBKANJBFLHG`,
  `skips_accept_conds` aliases `NONGFANODMO`), `QuestTables::quick_launches:
  Table<QuickLaunchRow>`, optional. `QuickLaunchRow::trans_point() -> Option<(SceneId,
  PointId)>` parses `"3,1340"`.

`open-shen-types`: `Retcode::QUEST_IN_FOCUS_MODE` (417), `PARENT_QUEST_CANNOT_START_FOCUS` (419),
`BAN_OPEARATE_FOCUS` (421, the proto's spelling), `QUEST_FOCUS_OPENSTATE_OFF` (424).

`open-shen-player-quest`, new module `focus.rs`:
- `QuestBook.focus: Option<MainQuestId>`, saved as `QuestCompBin.focus_main_id` (7). One focused
  main at a time (I: the client takes a list, the request names one quest).
- `launchable(world, player) -> Vec<u32>`: rows whose open state is open (D: names mapped to ids
  by a table of the 12 names) and whose main never finished (I: a finished main has nothing left
  to launch).
- `send_quick_launch(world, player)`: `QuestQuickLaunchUpdateNotify` with `launchable`, at login
  (burst rank) and whenever an open state changes or a parent ends (C: the list drives the menu).
- `on_quick_launch`: no row -> `QUEST_NOT_EXIST`; open state closed -> 425 (C); not alone in the
  own world (`WorldFacts::in_mp`) -> 421 (C retcode, I check); main finished -> `FAIL` (I); another
  main focused -> 417 (C retcode, I check); focus asked and `OPEN_STATE_QUEST_FOCUS` (4601) closed
  -> 424 (C retcode, I check); focus asked on a row without `skips_accept_conds` -> 419 (I). Then,
  unless the main already runs, the row's quest is accepted: a flagged row through
  `force_accept(.., Gate::Honour)` (accept conds skipped, the startability gate kept: launching
  exists to skip the chain before it), any other through `accept` with its conds. A refusal, or a
  step left `Unstarted` after the drain (its chapter can't begin yet), answers `FAIL`, with no move
  and no focus. A rollback to a flagged row's step (the login's `rollback_all` included)
  re-accepts it as `Gm`, so a relog keeps a launch whose conds never held; the player moves to the row's point through player-core's
  `TransferPlayer` intent with `TransferDest::Point` (D); with focus, focus enters. Reply `SUCC`, quest and flag echoed.
- `enter(world, player, main)` / `leave(world, player)`: set or clear `QuestBook.focus`, send
  `QuestFocusModeNotify { is_focus_mode, focused_parent_quest_id_list }` and the parent's
  `FinishedParentQuestUpdateNotify`, whose `is_focus_mode` follows the book (C fields).
- `on_focus_quit`: not focused -> 418 (C); else leave, `SUCC`, reason echoed.
- Focus ends whenever its main is no longer a live parent once the outermost op drain ends
  (`focus::drop_dangling`, from `ops::push_all`): a finish, fail, cancel, clear, a restart that
  accepts nothing again, and at the login refresh a saved focus whose main is gone (I).
- At login the burst also carries `QuestFocusModeNotify` when a focus is saved (I: the parent list
  carries the flag too).

Not built: the reconnect on entering focus and the world without other quests' content (the
client's resource exclusion), the focus cooldown (416, field 10), the gallery (422) and trial
avatar (423) refusals, the quit hint list (field 12), the reply's field 12.

Tests:
- resources: the row parses its point, a row without one has none, the flag reads from its
  scrambled name.
- player-quest unit tests (Harness with a fixture quick launch row): the launchable list follows
  the open state and the main's finish; a closed open state refuses with 425; a launch accepts
  the row's quest; a focus launch with 4601 closed refuses with 424; a focus launch enters focus,
  sends the notify and marks the parent; a second focus refuses with 417; the quit leaves and a
  quit without focus answers 418; the focused parent's finish ends focus; focus survives the save
  round trip. Review fixes: an unflagged row honours its conds and refuses focus with 419; a
  relog through save and login keeps a launched step whose conds fail; a restart accepting
  nothing, a fail, a cancel and a stale saved focus end the focus; 421 with another player; 417
  for another main while focused; `FAIL` for a step left unstarted, a finished main, and
  `QUEST_NOT_EXIST` for no row; an already live main accepts nothing again.
- proto: the 7.2 notify's list at 11 and flag at 13, `ParentQuest`'s flag at 9.
- In-game (unticked): the menu shows quick launch on main 6000 and 6004 with the Nod-Krai open
  states, launching enters focus; quitting focus; a quick launch with the open state closed.

## Progress

- [12-10-2026] (18:27:00) Client and data findings above; design written before the tests.
- [12-10-2026] (18:38:00) Built as designed, except the move reuses `TransferPlayer`, so the game
  seam needed no change. player-quest's `focus.rs` holds the list, both requests and the focus;
  the burst and the `OpenStateChanged` / `ParentQuestStateChanged` hooks resend the list only when
  it changed. Catalogue: QST-311 (quick launch), QST-312 (focus), PRO-330 and PRO-331 reworked;
  every in-game check unticked. Tests green: player-quest, resources, types, proto.
- [12-10-2026] (19:20:00) Review fixes: unflagged rows keep their accept conds and refuse focus
  (419), a rollback re-accepts a flagged row's step past its conds, focus ends after any drain
  that leaves its main not live (the login refresh included), launches refuse in multiplayer (421)
  and while another main is focused (417), and a step left unstarted answers `FAIL`.
- [12-23-2026] (19:20:00) The menu's own switch (7.3 7568 and 21496) starts a focus that names the
  quests in the way, plan 102 (QST-317). A focused main's steps start whoever holds their NPCs, and a
  quick launch with focus does too.
