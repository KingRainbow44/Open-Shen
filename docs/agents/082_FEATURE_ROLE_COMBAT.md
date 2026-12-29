# Human - Imaginarium Theater

TASK: client recovery for FUT-11, Imaginarium Theater (docs/CATALOGUE.md; blocked: client
recovery "Imaginarium Theater rules and messages"). Official 3.4 has no Theater, so the 7.2 client
is the only source: recover what a server needs to run it, and write it down as a design. Steps:
(1) find the Theater's messages in the 7.2 protocol (grep the protocol submodule's v72 proto and
the dump names for RoleCombat*: requests, replies, notifies, the data notify sent at login, and
their cmd ids), list each with fields and whether the v72 mapping has it; (2) find its client
excel tables in the pack (grep [the live pack] for RoleCombat*: seasons/schedules, acts/rounds,
difficulty, cast and support rules, buffs, rewards, `RoleCombatCoin`) and summarise each table's
columns; (3) static reads of the 7.2 client ([static analysis], SMALL calls) for what the client
expects from the server where tables don't say: how the season opens, how the cast is picked and
sent, what the act-settle reply carries, which fields of the data notify the Theater page reads
first (blank page risk). Write a new plan section in docs/agents/ (the owning feature plan for
activities or a new plan file per docs/agents/README.md, with its INDEX.md entry): types,
signatures and behaviour, which parts get unit tests and which in-game checks, which data is
server-only (add a 079 entry for it), and the open questions. Map any v72 field you can prove
(protocol submodule rule below; golden test each). Reword FUT-11's blocker to what remains and
add the plan pointer. Do not build the feature this round.

---

# Agent - Imaginarium Theater

## Scope

The recovery behind FUT-11 and the design a later agent builds from:
`crates/open-shen-feature-role-combat` (not created yet), the player side of the Imaginarium
Theater ("role combat" in the client): which season is current, the cast, support and rented
characters, the run state and its acts, the in-run coin, the rewards, the personal settings and
the friend rental. The act fight itself runs in a `DUNGEON_ROLE_COMBAT` dungeon (050), ends in
`DungeonSettleNotify.role_combat_settle_info`, and crosses the seam like the tower's (032).

Sources, strongest first: the 7.2 client binary (cmd id getters, the Theater module's handlers
and senders, two decompiled functions), the 7.2 client tables in the pack, the maintainer-supplied
7.2 version dump (field names it carries), and the obfuscated 7.2 message layouts beside it, whose
field numbers 009 says are verified from the client before use. Official 3.4 has no Theater, so
nothing here has an official reference.

Round 1 is built: the season, the 4700 gate, the cast pick starting a saved run and the data
notify. Round 2 adds the act team, the start fight and stage quit requests, coin
changes with 7853 and the act settle's field 677. Round 3 loads the act table
`Server/RoleCombatAct.json` and enters an act's dungeon from it (see "Progress"). Round 4 moves the run past
act 1, pays each won act's coin from the act table, fields the act team and refuses the
Theater's dungeons in co-op. The overlay round rolls each act's level at the cast pick from
`Server/RoleCombatActRoll.json`. Rewards, rentals, cards and settings are later rounds.
Theater's dungeons in co-op. Round 6 handles the client's back to rest request (29278) and maps the
act settle's extra targets (677's field 5). Rewards, rentals, cards and settings are later rounds.

The 7.3 run ("The run on 7.3" at the end) replaces the act table, the act roll, the refused
between-acts steps and the refused round rewards above. Where an older section disagrees with it,
it wins; the older sections stay for their client reads.

## The client module

The client keeps the Theater in one module class, `KNHOHKIKNEC` (7.2 names, version-specific),
which handles 57 server messages and sends 44 requests. They were found by the message types of
its handler parameters and by the type each sender allocates; every cmd id below matches the
constant the class's cmd id getter returns in the 7.2 binary (101 of 101). The 7.2 dump names
none of these messages, so each carries its obfuscated 7.2 type name until a base name is chosen
(open question 1). Field names come from the dump's names for the same obfuscated field token
elsewhere in 7.2, which holds within one version; unnamed fields show only number and type.

### Server to client (57)

`DungeonSettleNotify` (26907, mapped) also reaches the module; its field 677 is
`RoleCombatSettleInfo` (base keeps it as `role_combat_settle_info_unknown_ = 40`).

| 7.2 cmd | 7.2 type | Fields (number, type, dump name) | Reading |
|---|---|---|---|
| 163 | `GDCFHAKONGE` | 8 `combat_detail` (`JAPEBHGGEMD`) | combat detail notify |
| 210 | `LONCPPPKIEF` | 12 retcode | reply |
| 231 | `IGGJFNFIJGK` | 6 uint32, 7 uint64 | |
| 300 | `OCNLCOOICGL` | 5 retcode, 6 []uint32, 12 []uint32 | star reward claim reply (29629, 12-03) |
| 312 | `AHIBKDBKPHJ` | 13 `DEOJOFKEACJ` | **the data notify** (below) |
| 1375 | `OBBOGNIJBJO` | 8 retcode | act team reply (24372) |
| 1524 | `KFLALPNHNOJ` | 4 `BACBOCKIJAI` (card), 6 retcode | card pick reply (26711, 12-03) |
| 1681 | `GPODGEIMNFC` | 10 retcode, 12 []`PDJNNEDIOFJ` | friend list with `role_combat_round`, `role_combat_difficulty_id`, `role_combat_star_count` |
| 1914 | `GEOGJHAGJNJ` | 14 retcode | reply |
| 3330 | `PEMADOPCNDP` | 5 retcode | reply |
| 3556 | `IEDLDMJPHEB` | 4 retcode | start fight reply (29804) |
| 3590 | `PIHMOFOOLDE` | 7 []`GCCJEBEDFMM` (`mark_avatar_result`, `card_result`, `coin_result`, `avatar_result`, `avatar_available_count_result`, `is_add`) | chance effect results |
| 3785 | `EBONLPEGDNB` | 10 uint32, 14 retcode | reply |
| 5533 | `MGFNENECEBL` | 1 retcode | cast pick reply (5537) |
| 6617 | `PLMPFJKHEDA` | 3 retcode, 13 map<uint32,float> | reply |
| 6723 | `KPNLNFGAAOC` | 3 []`HOCEGPJFANH` | |
| 7019 | `HFMADOMKMEM` | 1 retcode | card draw again reply (3156, 12-03) |
| 7142 | `ANMHACGGGFK` | 15 retcode, 177 `red_point`, 549 `is_show_brief_card_event_case`, 945 `is_show_animation`, 960 `bgm_id`, 1198 `is_show_detail_build` | personal setting reply |
| 7148 | `AMLBKINONLL` | 2 retcode, 3/5/11/14 []uint32 | reward claim reply (5824, 12-03) |
| 7265 | `GANGGJFIPNI` | 11 retcode | reply |
| 7303 | `KLMPPAGHMFD` | 1 retcode, 15 `DEOJOFKEACJ` | reply carrying the whole run |
| 7481 | `LBKPJOIBGDM` | 6 retcode | reply |
| 7853 | `BKEFDMBIKBO` | 2 coin change reason, 11 uint32 (unread by the handler), 12 uint32 (the coin token) | coin change notify |
| 8280 | `JFLJDPIFDDI` | 14 retcode | reply |
| 8467 | `MDCMODCENDP` | 10 retcode, 14 []uint32 | reply |
| 8572 | `HJLODKMIAIJ` | 14 retcode | reward avatar refresh reply (614 likely, 12-03) |
| 8665 | `HGKHGDPGPNP` | 3 uint64, 10 retcode | reply |
| 8922 | `OKJEHNJLENB` | 8 retcode | reply |
| 9294 | `PMHNJCAEGFL` | 6 [] {11 []`Uint32Pair`, 7 `FriendBrief`}, 11 retcode | rent record reply |
| 9452 | `OOOANFBLBOE` | 11 retcode | reply |
| 9870 | `JCHNEKGOGIN` | 3/4/8/14 []uint32, 12 retcode | one-off reward claim reply (26127, 12-03) |
| 20120 | `JLIFGIDPJLM` | 7 []level (`CPDAPFOIFLG`), 8 []uint32, 10 `difficulty_id`, 11 uint32 (medal count extra), 13 retcode | run-end summary for the surrender page; the shared lock pairs it with 20463; Open Shen sends it for 20463 and 8423 |
| 20617 | `MLNOGCFDKNE` | 14 retcode | reply |
| 21192 | `NHFNNNLMHIL` | 10 retcode | reply |
| 21673 | `ODJEFJCNHKD` | 11 retcode | stage quit reply (23111) |
| 22012 | `LFDCONNGIED` | 12 retcode | reply |
| 23274 | `KKDLDGEFIDL` | 11 retcode, 15 [] {12 []rent avatar, 3 `FriendBrief`, 15 `reason` RENT_SUCC/RENT_LIMIT/RENT_REPEATED} | friend rent reply |
| 23922 | `PEJBBHFHJOG` | 10 `avatar_guid`, 14 retcode | reward avatar pick reply (666, 12-03) |
| 24313 | `DJNFKOPFAAB` | 3 retcode | reply |
| 24383 | `MMLIMGFENME` | 2 `monthly_detail_list`, 14 retcode | record handbook reply |
| 24569 | `MFNGLCGDCFN` | 1 []`FriendBrief`, 13 [] {6 uid, 7 `timestamp`, 3, 13}, 14 retcode | help record reply |
| 25787 | `DMGIMALBKKA` | 4 `DNEGNBJNIHA` (also field 2 of the settle info) | round or act result notify |
| 25789 | `LGMCKNIPBMH` | 3 []`AvatarInfo`, 6 map<uint32,float>, 12 retcode | avatar detail reply (likely) |
| 26084 | `IGGJACEAIJH` | 1 retcode | event detail reply (6253, 12-03) |
| 27094 | `FDCPNPFAJEG` | 14 {two invite sides, a chat channel `ROLE_COMBAT_TAROT_EXCHANGE1`/`2`} | tarot exchange notify |
| 28299 | `MPFDEMPACFH` | 2 retcode | reply |
| 28678 | `BECKHNJMHAF` | 4 retcode, 14 [] {1 uid, 7 retcode} | reply |
| 28811 | `DCHDBNCCJKN` | 15 retcode | reply |
| 28867 | `MKGEEABCKKJ` | 11 `combat_detail`, 12 retcode, 15 `DEOJOFKEACJ` | reply carrying run and detail |
| 29226 | `MGONJEPAPGN` | 4, 15 uint32, 12 `invite_deadline_time` | tarot exchange invite notify |
| 29415 | `KELMEPMAOPG` | 12 `BACBOCKIJAI` | card notify |
| 29439 | `IJANIHDMFAJ` | 11 retcode | event select reply (25191, 12-03) |
| 29717 | `OGMOCLALEHB` | 11 retcode | card page reply (22557 likely, 12-03) |
| 29855 | `LIBNJMKAMEB` | 5 []`Uint32Pair`, 10 bool, 12 uint32 | |
| 29943 | `OHHIEAPEOIO` | 1 []uint32, 3 bool, 9 retcode, 10 []`ShowAvatarInfo` | |
| 29996 | `IEKILPFBBDA` | 4 `uid`, 11 `is_agree` | tarot exchange answer notify |

### Client to server (44)

| 7.2 cmd | 7.2 type | Fields | Reading |
|---|---|---|---|
| 215 | `OBKCADAFJHD` | 5 uint32 | |
| 614, 2689, 2740, 3156, 4559, 4666, 5469, 6204, 6924, 7683, 8022, 8423, 20463, 21938, 22053, 22557, 23111, 25643, 25906, 27539, 28667, 29278, 29804 | (23 types) | empty | data, record, reward and reset requests; which is which is open |
| 666 | `DKIPDHGGDBG` | 12 `index` | reward avatar pick (12-03) |
| 1291 | `GIPIOAAPGGP` | 9 uint32 | |
| 1421 | `KNFDKGDINLK` | 3 []uint32 | sent by the help perform page, not a reward claim (12-03) |
| 3438 | `EPOJOANFGEE` | 1 []uint32 | |
| 4700 | `GAPIANNMLFN` | 1 `is_agree` | tarot exchange answer |
| 5150 | `HNAJFFEPMNK` | 13 uint32 | |
| 5260 | `KANFGFMEPKG` | 4 bool, 11 [] {14 `avatar_id_list`, 9 uint32} | |
| 5537 | `NBDPFMMKDJG` | 8 `difficulty_id`, 12 [] {5 `avatar_id`, 2 `trial_config_id`, 11 `rent_avatar_id`, 4 bool} | **the cast pick** (below) |
| 5824 | `BMIDFHLCLOF` | 6 []uint32, 12 []uint32 | reward claim (12-03) |
| 6253 | `HDFGCLBLINA` | 1 uint32, 11 `index` | event detail (12-03) |
| 6462 | `KKLKJBPIHEI` | 26 `is_show_brief_card_event_case`, 675 `bgm_id`, 1439 `red_point`, 1705 `is_show_animation`, 1867 `is_show_detail_build` | personal setting |
| 8230 | `NEDFACDHGAM` | 2 uint32 | |
| 23205 | `NENOMAGIJLH` | 5 uint32 | |
| 24372 | `HMLLDLCDGJD` | 7 []uint32 | the act team (below) |
| 25191 | `ECBLAJNNLOP` | 10 bool | event select (12-03) |
| 26127 | `FIOGJPDMEJC` | 7 []uint32, 15 []uint32 | one-off reward claim (12-03) |
| 26711 | `NEHJNLHLONM` | 2 `index` | card pick (12-03) |
| 26752 | `APIGMAFAIEL` | 1 bool | |
| 29629 | `KCGKBGLGPJJ` | 10 []uint32 | star reward claim (12-03) |
| 29957 | `NDALLKBJNAK` | 15 bool | |

The 7.2 binary also writes field 8 of 5537, which one copy of the obfuscated layouts lacks:
another reason the numbers are verified from the client before mapping.

### The run state (`DEOJOFKEACJ`)

Carried by 312, 7303 and 28867:

```text
1   uint32         compared with the module's copy; the larger one is checked against a client
                   table lookup of the current schedule (difficulty or round, open question 4)
2   uint32         level_id: the current act's level (L31-2)
3   uint32         the in-run coin (the same token is the coin in the settle info and in 7853)
4   []  {6 avatar_level, 10 avatar_id, 5 costume_id, 9, 1 avatar_type}          cast (likely)
5   enum           run state: NONE, READY_SELECT_AVATAR, READY_SELECT_CARD,
                   READY_ENTER_FIGHT, ALL_FINISH, WAIT_ALL_FINISH
6   {4 []card, 5 []card group, 11 uint32, 10 int32}                            cards
7   uint32         the current round, 1-based: the act the event page is battling in (L31-2);
                   compared with the module's copy, a larger value raises a "new" flag
8   uint32
9   []  Uint32Pair
10  []  level      {9 level_id, 8, 7, 5, 6 []uint32, 11 bool, 15 is_finish}
11  []  uint64     avatar_guid_list
12  []  {1 avatar_guid, 4 avatar_type, 11 use_time}                             team page cast
13  []  {4 avatar_id, 6 point_id, 5 avatar_type, 3 costume_id}                  stage (likely)
14  {15 level_id, 5 uint32, 13 [] {10, 4 coin, 7 bool, 15 is_finish}}        current act
15  []  uint32
446 uint32         compared with the module's copy, raises a flag
555 bool
```

`avatar_type` is `FORMAL_MIRROR` (own), `TRIAL_MIRROR` (trial guest) or `RENT_MIRROR` (a friend's
support character): every Theater character is a mirror of a source, like the tower's.

### What the client does with it

- **Data notify (312).** The handler passes field 13 straight to the module's apply function,
  which stores fields 7, 5, 3, 2, 8, 1, 446 and 555, rebuilds every list and the current act, and
  then: run state 5 = `NONE` takes the module's clear path; any other state keeps the run for the
  page to open where it stands. While the module's stored field 7 is still 0 (no notify yet),
  the "new" comparisons are skipped. Read statically, nothing in the apply refuses an empty
  message, so an empty `DEOJOFKEACJ` is the safe default: state `NONE`, no levels, coin 0.
  Whether the Theater page opens blank without any 312 at all is not settled statically
  (in-game check below).
- **Act list and current act.** The apply rebuilds the module's act list from field 10 and keeps
  a copy of field 14 as the current act, cleared when the field is absent. Its new act flag (a
  larger list than the module held) and every other "new" compare sit behind the run's field 7
  being non-zero in the module's old copy (and its bytes 0x20 and 0x39 clear). Open Shen sends 7
  from L31-2 on, so they fire on every 312 after the first one a session applied with a non-zero
  7: a run's later 312s, the `NONE` 312 after `rolecombat reset`, an ended season's drop or an
  End Challenge, and a new run's first 312 after a finished one. It counts the acts
  whose bool at 11 is set (not `is_finish` at 15) together with the run's list at 15. The module's getters for both
  (0x149D7E4F0, 0x149D7D750) have no native caller, but IL2CPP inlines getters: page code reads
  the act list (instance 0xE0) directly, to find the act whose id matches the run's field 2
  (0x148ED5F00).
- **What the "new" compares switch on** (L31-2 review, static; none breaks a page). The round
  grew (byte 0x22): `OnNotify` (0x149D70290) on `LevelLoadFinish` (case 0x149D7047F), on a
  lounge load with a run going (0x149D70DD0), calls 0x149D70E90, which finds an entity through
  the manager at [g+41696], resolves its component 86016 and calls its vfunc +688 with no
  arguments, a lounge effect after a won act, then clears the byte. The cast was cleared (byte
  0x25, set when the module held a cast and the new 312's list at 4 is empty): read only by
  1524's card handler (0x15087ED20, then 0x149D727F0) and the getter 0x149D7D770. The act list
  grew (byte 0x38): Open Shen sends the full list from the cast pick, so it never grows. At the
  end of the apply, 0x149D72C50 (open state 4844) marks a HUD dirty when its cached round differs
  from 0x200, a refresh. Performance Prep: see "The enter page's buttons".
- **Season.** `RoleCombatScheduleExcelConfigData` holds every season's open and close times, its
  difficulties, cast config, reward group and shop goods; the client can show the season from its
  own table. The server picks the row whose window holds the server time, as official does for
  the tower's schedule. The open state is `OPEN_STATE_ROLE_COMBAT` (4700, quest 7067602), with
  difficulties four and five behind 5017 and 6021; retcodes 1601 to 1624 name the refusals
  (`ROLE_COMBAT_TOWER_NOT_MEET`, `_SCHEDULE_NOT_MEET`, `_QUEST_NOT_MEET`, coin limits and others).
- **Cast pick (5537).** The team confirm dialog hands a list of picks and a difficulty id to the
  module's sender, which writes the list to field 12 and the difficulty to field 8. Each pick is
  one of an own character (`avatar_id`), a trial guest (`trial_config_id`, a
  `TrialAvatarExcelConfigData` id from the season's cast config) or a friend's support character
  (`rent_avatar_id`), plus a bool. The dialog's page (`AGMIHLLFEKI`, 0x14BD25700) sets its
  request lock before the send and acts on one notify only, 1798, which only the 5533 handler
  (0x149D75CD0) posts, on a zero retcode; a non-zero one shows the retcode's popup. So 5533 is the
  reply, and without it the page never moves on. 7303, the old candidate, posts 1796 with the
  run's field 12 list and field 7 instead, and applies nothing to the module.
- **Act team and fight.** The team page's start button sends 24372 with up to four avatar ids at
  7; its reply 1375 (retcode at 8) posts event 1799, whose animation coroutine then sends the
  empty 29804; its reply 3556 (retcode at 4) posts event 1794, which closes the page. Which act
  dungeon the fight then enters is not in the tables (079); Open Shen reads it from the
  server resource `Server/RoleCombatAct.json` (round 3).
- **Stage quit.** The sender of the empty 23111 (`BKMLAICKMPC`, 0x149D85350) has one caller, a
  `UI_TRIGGER` interaction hook (0x150F1C170), which hands it the interaction's own continuation;
  the reply 21673 (retcode at 11, handler 0x149D819D0) runs that continuation, or opens a page
  holding it while the module's field at 0x214 is set, then shows a popup for a non-zero retcode.
  Nothing on that path, nor anywhere in the module, builds `PlayerQuitDungeonReq` or
  `PlayerEnterDungeonReq`, so the client does not leave the act on its own after 21673. 20120 sets
  the surrender page's pending flag (shown on event 474) and carries the run-end summary; the
  request that asks for it was not found. Round 6: event 474 is `LevelLoadFinish` (the 7.2 notify
  enum names its members). The run-end summary page (`DHEJKKMDIGJ`, view
  `MonoRoleCombatSurrenderPage`: medal, difficulty, round reached, stars, rewards) is built in one
  place only, the module's `OnNotify` (0x149D70290, call at 0x149D7063B), on a level load into
  the lounge (dungeon type 84, `DUNGEON_ROLE_COMBAT_REST`) while 20120's flag is set; the same
  level load clears the flag wherever it lands. So the summary shows only when the server sends
  20120 and then moves the player into the lounge; a 20120 followed by a move to the big world
  drops it silently. The 7.2 layout gives 20120 a retcode at 13, which fits it being a reply.
- **Act end page buttons.** Round 6 (static): the act end page (`ANAIFNODCHN`, view
  `MonoRoleCombatStageEndPage`) binds each button its view names (`get_btnCheckEnd` and the
  others) in `BindViewCallbacks` (0x14BD784B0), and the 7.2 client's metadata usages name each
  callback: `btnCheckEnd` sends 20463 (`LFOBIEPNOGG`), `btnAgain` 4559 (`DEHCFLEGGIL`),
  `btnResetStage` 25643 (`EJEEAFOGEPE`), `btnRefreshAvatar` 614 (`IODBFDONLAK`), `btnBackTrace`
  27539 (`JCPMHHLKHNH`, through a table helper's confirm), `btnAwayStage` 4666 while the run's
  bool at 555 is set and 29278 otherwise (`BDBJOKIDEBL`; the apply stores 555 at the module's
  0x1FB, 0x149D8045A). `btnNextStage` and `btnBackToRest` share `BEIBAFNCCPE` (0x14BD75D80):
  with a reward avatar picked on the page (its index at 0x284; 12-03-2026, see "The select and
  claim requests") both send 666 with it at 12; without one, next opens a dialog and back to rest
  sends 29278. The page also counts down to a deadline (0x278) and,
  when it runs out, sends 29278 once by itself (`UpdateView`, 0x14BD77520). The page is not the
  only sender: the Theater module's 29278 sender (0x149D828D0) has 18 call sites, so 29278 is the
  client's general way out of an act. Among them: the generic dungeon exit dialog (0x148B9ACE0)
  sends 29278 instead of its own close path while the player stands in a `DUNGEON_ROLE_COMBAT`
  dungeon (type 83), another page sends it once when its own deadline runs out (0x147520060), and
  the season end (0x149D81A80) sends it. That one runs only from the season detail's apply
  (0x149D7E790), when the detail's season (+200) replaces a nonzero one the module kept at 0x1CC
  (written by that apply alone, never by 312): it posts notify 1808 (`RoleCombatScheduleEnd`),
  then inside an act sends 29278 at once, and in the lounge (type 84) opens a dialog whose
  confirm (0x149D83740) and timer (0x149D82890) both send it, so the client then expects to be
  moved out of the lounge. No sender waits on a reply. On the enter page, review 7683, support
  21938, perform 29957 or 2740. Only 29278 is built (round 6).
- **Act settle.** An act's fight ends in `DungeonSettleNotify` with field 677: the settle info
  (2 the act result `DNEGNBJNIHA`, 5 [] {10, 4 coin, 7 bool, 15 is_finish}, 3 []uint32,
  11 `avatar_guid_list`, 13 []uint64, 6 `difficulty_id`, 7 the coin, 9 an enum, 12 `use_time`,
  4 a bool, 14 a bool that skips the act end page, 15 uint32). The act result's own field 7 is
  its `difficulty_id`. 25787 carries the same act result on its own at 4 and only posts event
  1817; no listener of 1817 was found in the Theater's pages, so 25787 is not sent yet. Round 6:
  1817 is `RoleCombatAllFinish` in the 7.2 notify enum, so 25787 is the run's all-finish notify.
  The settle info's list at 5 is the act's extra targets (`MJKCKLKJGOD`, mapped as
  `RoleCombatLevelTarget`): the act end page's target row (0x14BD76370) looks each
  `RoleCombatExtraLevelTarget` id of the act up in that list by its 10, ticks the row by its 15
  (`is_finish`) and shows its 4 (the coin's token) beside it, or a fixed text instead when its
  bool at 7 is set; a target with no entry falls back to the row's own flag and value. The
  current act's list at 13 has the same entry type. A target's count is not on the wire.
- **Coin.** 7853 carries the coin with a reason: `INIT`, `LEVEL_REWARD`, `CARD_COST`,
  `CHANCE_EFFECT`, `GM`, `BONUS_REBATE`, `TAROT_LEVEL_REWARD`. The module keeps the run's coin
  at 0x1BC, written by 312's field 3 (the apply, 0x149D7F5A0) and by 7853's coin (0x149D787A0);
  its getter (0x149D840F0) and the module's and the Theater pages' code never read player prop
  10053. `PLAYER_ROLE_COMBAT_COIN` (10053) is the count of virtual item 206, the pose shop coin
  (055's material map, open question 5).

Other 7.2 values the build needs: watcher triggers 4706 to 4714 and 6001
(`TRIGGER_ROLE_COMBAT_*`), quest conds 128, 130, 133, 143 and 147 (`QUEST_COND_*ROLE_COMBAT*`),
item limits 4700, 4705 and 5605, action reasons 117, 118 and 131, dungeons 149 to 151 (scenes
48001 to 48003, type `DUNGEON_ROLE_COMBAT`, single player only).

### The select and claim requests

Client recovery, 12-03-2026 (static, the 7.2 client; open questions 2 and 6). Each sender was
matched to its request type by the pool handle it allocates, which the type's own clone method
also references; each reply's fields by its parser's tags and the instance offsets its handler
reads; each notify by the 7.2 notify enum (`BAAMJHPNAGA`), which names every Theater member.

**The between-acts flow.** The event page walks the run between acts through a flow whose stage
enum (`PCNCNFFLPNL`) is `None`, `ShowGameState`, `SelectRewardAvatar`, `SelectEvent`,
`EventDetail`, `SelectCard` and `SelectCardSkipped`, each `Free`, `WaitingRsp` or `Performing`
(`ICHIBIPMCBF`). A sender sets its stage to `WaitingRsp` through the flow's setter (0x15087DEC0)
before it sends, and refuses to send while the stage is not free; only its reply frees it. So
every request below waits on its reply, and an unanswered one leaves the event page stuck.

| Step (UI) | Request | Reply | What the reply does |
|---|---|---|---|
| Reward avatar pick: the act end page's next or back to rest with an avatar picked | 666 `DKIPDHGGDBG`, `index` uint32 at 12 (sender 0x149D73DF0) | 23922 `PEJBBHFHJOG`: `avatar_guid` uint64 at 10, retcode at 14 (handler 0x149D783B0) | frees the page's lock; non-zero shows the retcode; else posts 1792 `RoleCombatSelectRewardAvatar` with the guid |
| Reward avatar refresh: the act end page's `btnRefreshAvatar` | 614 `LLDKAHBMNEM`, empty (0x149D85460) | 8572 `HJLODKMIAIJ`: retcode at 14 (0x149D785C0), likely | posts 1793 `RoleCombatRefreshRewardAvatar` |
| Event select (`SelectEvent`, also sent from `None`) | 25191 `ECBLAJNNLOP`, bool at 10 (0x149D77030, through 0x15087E040 and 0x15087DF70) | 29439 `IJANIHDMFAJ`: retcode at 11 (0x149D75070) | frees `None` and `SelectEvent`; on 0 queues the flow's next step |
| Event detail (`MonoRoleCombatEventSubPage_EventDetail`, 0x14770C730) | 6253 `HDFGCLBLINA`: uint32 at 1 (the detail entry's 0x30, 0 unless its flag is set), `index` at 11 (the module's 0x1B0, else the entry's 0x34) (0x149D739D0) | 26084 `IGGJACEAIJH`: retcode at 1 (0x149D782D0, flow step 0x15087E4C0) | on 0 moves to `SelectCard`, or, with the module's 0x1B0 at -1 and the run in `READY_SELECT_CARD`, to `SelectCardSkipped` then `SelectEvent`; may post 1815 `RoleCombatFlipAvatar` |
| Card pick (`MonoRoleCombatEventSubPage_SelectCard`, `BtnConfirmSelect`, 0x14CB85A70) | 26711 `NEHJNLHLONM`, `index` uint32 at 2: the picked entry's place in the page's list (0x149D84100) | 1524 `KFLALPNHNOJ`: card at 4, retcode at 6 (0x149D72770, flow step 0x15087ED20) | on 0 in `SelectCard` shows the card taken and returns to `SelectEvent` |
| Draw again (same page, `BtnDrawAgain`, 0x14CB85BC0) | 3156 `NPKBKDFGLDC`, empty (0x149D852C0) | 7019 `HFMADOMKMEM`: retcode at 1 (0x149D73700) | frees `SelectCard`; on 0 posts 1783 `RoleCombatSelectCardRefresh` and 1781 `RoleCombatCardEventRefresh` |
| The card page's other request (flow helper 0x15087F1F0; its button is bound through a delegate, not traced) | 22557 `PJAIKLPOIBD`, empty (0x149D82740) | 29717 `OGMOCLALEHB`: retcode at 11 (0x149D79940, flow step 0x15087F270), likely | frees `SelectCard`; on 0 returns to `SelectEvent` |

The card (`BACBOCKIJAI`, parser tags): 1 []uint32, 3 uint32, 6 bool, 7 uint64, 8 uint32 (a kind:
1524's step treats 2 and 3 apart), 10 uint64, 11 bool, 12 uint32. 29415 (`KELMEPMAOPG`, the
card at 12) hands a card to the flow on its own (0x15087EB20). Which binding of the card page
sends 26711 and which 3156 follows the order of `BindViewCallbacks` (0x14CB85690), which binds
`BtnConfirmSelect` first and `BtnDrawAgain` second, against the order of the two methods in the
class's method table.

**What `READY_SELECT_AVATAR` offers.** The act end page lists the module's uint64 list at 0x58,
which the apply (0x149D7F5A0) rebuilds from the run's only uint64 list, `avatar_guid_list` at
11, and keeps the picked index at 0x284 (`JCAAEALNDID`). With a pick, next or back to rest takes
the page's lock and sends 666 with the index; 23922 frees the lock, and on its 1792 the page
opens the next-act dialog after next or sends 29278 after back to rest. Without a pick, next
opens the dialog and back to rest sends 29278 at once, so a player may skip the pick. On 1793 the
page drops its pick and redraws from the module's list, so a refreshed offer has to reach the
client in a 312 before 8572. 614 is paired with 8572 by the notify's name and the button only.

**The rewards claim.** `MonoRoleCombatRewardDialog` has three tabs; each tab's claim button
(`JIAKHDGFHIL`) collects its claimable rows (status 1) that the module does not list as taken and
sends one request; the dialog refreshes on any of 1811 to 1813.

| Tab class | Request | Reply | Taken list |
|---|---|---|---|
| `HEGEGJLBCBI` | 29629 `KCGKBGLGPJJ`: the row ids at 10 (0x149D83EF0) | 300 `OCNLCOOICGL`: retcode at 5, the taken ids at 6, a list at 12 the handler does not read (0x149D76930) | module 0xA0; posts 1813 `RoleCombatStarRewardTaken` |
| `LIIKOELKMAB` | 5824 `BMIDFHLCLOF`: at 12 the row ids not in the module's 0x40, at 6 the second id of each row that carries one, not in 0xC0 (0x149D83A50) | 7148 `AMLBKINONLL`: retcode at 2, lists at 3, 5, 11 and 14 (0x149D79E30) | module 0x40 and 0xC0; posts 1811 `RoleCombatRewardTaken` |
| `KELKHMCHHJG` | 26127 `FIOGJPDMEJC`: lists at 7 and 15 (0x149D76040) | 9870 `JCHNEKGOGIN`: retcode at 12, lists at 3, 4, 8 and 14 (0x149D7A580) | module 0x70 and 0xD8; posts 1812 `RoleCombatOneOffRewardTaken` |

The tabs pair with their replies through the taken lists: each tab tests its rows against the
module list its reply's handler fills. Which reply list fills which module list in 7148 and 9870
is not traced. 1421, the old claim candidate, is sent by `MonoRoleCombatHelpPerformPage`
(0x148F01B30), not by the reward dialog; 8467 stays unpaired.

### Reaching the enter page

Recovered statically for the entry path round (FUT-11: the lead could not start a run, since the
lounge spawns nothing and the Events page lists no Theater entry). The enter page
(`MonoRoleCombatEnterPage`, its context `LMKEFOBMLLB`) is built in one place only: the 28867
handler (`MKGEEABCKKJ`, 0x149D77A90) inlines the context's constructor (0x14B6A5250, whose only
other reference is the method table) and opens it. Every way to the page goes through 28867.

- **The page request, 26752.** `APIGMAFAIEL` (cmd id getter 0x148CDE8D0) carries one bool at 1
  (writer 0x148CDE720, tag 8). Its only sender (`KNHOHKIKNEC.PMAHAAPMPAF`, 0x149D7E5A0) keeps the
  caller's continuation at the module's 0x90, and only the 28867 handler runs it, so 28867
  answers 26752. The sender's one caller (0x150F02A30) is a hook of the `UI_TRIGGER` interaction
  dispatcher (0x150EF6610) the stage quit uses too. It sends, always with the bool set, only
  while the player stands in a `DUNGEON_ROLE_COMBAT_REST` dungeon (dungeon type 84: the lounge,
  156) and the module's run state (0x1B4) is `NONE`, after pointing at the lounge gadget
  `CONST_VALUE_ROLE_COMBAT_GADGET_PARAM` names first (70350506) when the scene holds it.
- **The reply, 28867.** Its parser (0x14795C400) reads the retcode at 12 (tag 96), the run
  (`DEOJOFKEACJ`) at 15 (tag 122) and the season detail (`JAPEBHGGEMD`) at 11 (tag 90). A
  non-zero retcode shows its text and finishes the interaction. Retcode 0 applies the detail (when
  present) and the run as 312 does, then opens the page only if the player is still in the lounge
  and the applied run's state is `NONE`: a reply carrying a run already going opens nothing.
- **What sends 26752.** The 7.2 config of gadget 70350506 (`..._RoleCombat_MagicBook_01`) offers,
  while no run is going (`ROLE_COMBAT_IN_GAME` not met), an interaction whose touch pushes
  `UI/open_RoleCombat_MagicBook`, and with a run going `..._MagicBook_InGame` instead. The
  interaction configs are client assets the pack lacks and the 7.2 binary keeps no string
  literals, so that `UI/open_RoleCombat_MagicBook` is the trigger reaching 0x150F02A30 is read
  from the sender's book lookup and run-state gate, not from the config. The book belongs to the
  lounge's group 248000001 (`CONST_VALUE_ROLE_COMBAT_DUNGEON_PARAM`: 156, 248000001), which the
  pack lacks (`079#imaginarium-theater-acts-and-scenes`), with the team editor 70350507
  (`UI/open_RoleCombat_EditTeam`), the fortune teller 70350505 and the phonograph 70350504. The
  lounge's scene points are a `RoleCombat` dungeon entry without a gadget (point 1) and the
  record book building (point 3); neither opens the page.
- **The entrance.** Scene 1004's point 2 is a `RoleCombat` dungeon entry into 156 with gadget
  70350510 (`UI/open_RoleCombat_Entry`, shown on `ROLE_COMBAT_OPEN` and `SINGLE`): it enters the
  lounge, not the page. Scene 3's point 1218 is the Theater's map marker, with its interaction
  disabled. `CONST_VALUE_ROLE_COMBAT_POINT` (1004 2, 48000 2) names both points the client uses.
  The icon at the top of the map gets its click and its time only from a mark of type 4701 (7.3 0x14F2CD5F0, called
  from 0x14F3308E0), so with 1218 hidden it shows `--` and does nothing. Quest 7005101 hides 1218 at the account's
  creation, 7004501 shows it at rank 35. Run the other way round, they leave 1218 hidden for good, so
  the seam's login hook (`show_marker`) shows it again once 70045 is finished.
- **The Events entry.** The Theater's entry is the client's own: entry 6007 of
  `NewActivityEntryConfigData` (`NEW_ACTIVITY_ROLE_COMBAT_RESET`, 4704), added by the activity
  module (`FAGDKPJILCF.CMKLAAPJHKE`, 0x14997C590) without any `ActivityInfo` or activity row. It
  is reevaluated on the season detail notify 163 (`GDCFHAKONGE`, cmd id getter 0x14A6B0530, the
  detail at 8, tag 66; handler 0x149D77CA0, the only writer of the module's flag at 0x19A), on
  parent quest changes and from 0x14997FB20. It needs player level 35 and parent quest 70045
  finished (`CONST_VALUE_ROLE_COMBAT_OPEN_LIMIT`) and the 163 flag. Then, with parent quest 70676
  (`_PRE_LIMIT`'s first value) unfinished, the entry is listed; with it finished, only while the
  server time is past the detail's uint32 at 963 by at most 7 days
  (`CONST_VALUE_ROLE_COMBAT_RESET_PARAM`), and removed otherwise. Since 4700 opens inside 70676,
  a player who can pick a cast sees the entry only in that window. Its sub page (`OCNPGOPEEKC`,
  `MonoActivityRoleCombatResetSubPage`) shows the opening cast, elements and rewards from the
  client tables with the detail's 915 and 554; which of its handlers the goto button runs is not
  settled (open question 31), but none of them reaches 26752, so the entry cannot open the page.
- **The season detail (`JAPEBHGGEMD`).** Parser 0x14C002D00. uint32 at 1 (compared with the
  module's copy at 0x1CC; a change resets the client's per-season local save, so likely the
  season), 2, 3, 5, 6, 8 to 11, 15, 33, 162, 229, 554, 786, 915, 963 (kept as a time, the Events
  window above), 1054, 1354 and 1814; bools at 7 (handed to the enter page), 1014, 1103 and 1573;
  repeated uint32 at 13, 14, 226, 1147, 1410, 1419, 1483, 1777, 1952 and 2041; repeated messages
  at 78, 276, 335 and 908; a message at 12. What each holds is not recovered (open question 30),
  except 15 (L29-3): the end of the season, below.
- **The enter page's time remaining.** The enter page context (`LMKEFOBMLLB`, over
  `MonoRoleCombatEnterPage`) refreshes its `txtTime` every 10 s in `UpdateView` (0x14B6A5910)
  from 0x14D75BF80, which formats the module's uint32 at 0x1E0 with the remaining-time formatter
  0x14E675C60: "This event has finished" once server time reaches it, else the days and hours
  left. The detail apply (0x149D7E790) copies the detail's uint32 at class offset 0xB8 there, the
  parser's tag 120: field 15, the season's end in unix seconds. 28867's handler (0x149D77A90)
  applies its detail at 11 only when present, before the run at 15; 163 reaches the same apply.
  The apply runs the season end (0x149D81A80) when field 1 changes from a non-zero season, so a
  detail naming the current season on every 28867 never fires it. Built (L29-3): 28867 carries
  the detail (base `RoleCombatScheduleDetail`) with the season at 1 and its end at 15.
  `SetupView` (0x14B6A64A0) hands the page the detail's bool at 7 (module 0x204).

Built in the enter page round (`handlers::on_open_page`, a request handler of the plugin):

```rust
/// 26752: 28867 opens the enter page for a run in state `NONE`; the request's bool is unread.
fn on_open_page(world: &mut World, ctx: &HandlerCtx, req: RoleCombatOpenPageReq)
    -> RoleCombatOpenPageRsp;
```

- Protocol: base `RoleCombatOpenPageReq` (command 1910, bool `flag`) and
  `RoleCombatOpenPageRsp` (command 1911, `retcode`, `data` a `RoleCombatData`), v72 on 26752
  (`flag` 1) and 28867 (`retcode` 12, `data` 15, cmd id getter 0x14795C630); the detail at 11
  was mapped later (L29-3, below). Goldens for both.
- Behaviour: `OPEN_STATE_NOT_OPEN` while 4700 is closed, `ROLE_COMBAT_SCHEDULE_NOT_MEET`
  without a current season, as the cast pick and `act_dungeon` refuse (agent pick, open question
  32); otherwise `SUCC` with the current run, the empty run with state `NONE` when none is going,
  as 312 carries. No 312 follows: nothing changed.
- Tests through the registry: a valid request answers `SUCC` with the empty run, a run going is
  carried as it stands, a closed open state and no current season answer their retcodes. In-game:
  FUT-11, the book spawned by hand in the lounge, since its group is missing.
- Risks, not checked against a client. 163 is never sent and 28867's season detail (11) carries
  only the season (1) and its end (15), so every other detail-derived field stays 0 (its bool at
  7 is never set). Before L29-3 the reply carried no detail and the page's header read "Time
  Remaining: This event has finished" (below, open question 30). After a finished run the page
  cannot be reached for the rest of the season: the run survives login within its season in
  state `ALL_FINISH`, the book offers its `_InGame` interaction whenever the state is not `NONE`,
  and only the `NONE` path sends 26752, so a cast pick after a finished run is unreachable from
  the client. Round 8: entering the lounge clears a finished run, as official does, so the page
  opens again.
- The Events entry needs the 163 notify and a value at 963; it waits on open question 30. 163 is
  not mapped: a minimal 163 would set the client's entry flag with an empty detail, whose 963 of
  0 lists the entry only before parent quest 70676, and nothing the entry opens reaches 26752.

### The enter page's buttons (L30-1)

Recovered statically for L30-1 (the page counted down and Season Rules opened, but Performance
Prep, Supporting Cast, Reward Preview and the close did nothing). The enter page context's
`BindViewCallbacks` (0x14B6A4CF0) binds seven buttons through delegates whose targets are filled
at run time; the 7.1 client binds the same buttons in the same order (return, tutorial, review,
support, perform, preview, special avatar) to methods its metadata usages name, and each 7.2
handler below matches its 7.1 counterpart in size and shape. `BindRedPoints` (0x14B6A5330) puts
red points 474000, 474001 and 474002 on the view's 0x60 (perform), 0x68 (preview) and 0x58
(support).

- **One lock holds every button.** Each handler first reads the Theater's shared request lock
  (the page's 0x248, a singleton byte at 0x10 that 25789's, 3785's and 24383's handlers clear;
  other replies not checked) and, except the close, the page's ready flag (0x258, set by
  `SetupView`, cleared while a sub page is open, set again by the sub page's close callback). The close (0x14B6A52C0) closes the page only while the lock is
  free. A button that sends a request takes the lock first, so a request the server leaves
  unanswered silences every button, the close too, until a relog (L29-3 saw the same).
- **Performance Prep** (0x14B6A55B0): does nothing while the module's 0x200 (the run's field 7)
  is not 0 (`cmp [rcx+200h], 0` at 0x14B6A55F7, the only 0x200 read in 0x14B690000 to
  0x14B6B0000). The enter page opens only on a 28867 whose run is in state `NONE`, and Open Shen
  keeps 0 there only by sending 0 at 7 for every run in state `NONE`: no run at all
  (`RoleCombatData::default()`) and a saved run whose state reads as `NONE` (`cur_round`, L31-2
  review). While the module's 0x200 is 0, with the module's trial
  avatar list (0xC8) empty it takes the lock and sends 29957 with its bool at 15 set (sender
  0x149D83270); with the list filled it opens the prep page at once (0x14B6A5670). The answer is
  25789: its handler (0x149D7ACD0) clears the lock, shows a non-zero retcode, else rebuilds the
  list from the `AvatarInfo` list at 3 (the dump's `avatar_info_list`) and posts notify 1800,
  which the page (`OnNotify`, 0x14B6A5BF0) turns into the prep page. Opening the prep page also
  sends the empty 2740 (0x149D76FA0), without the lock (below). The 7.1 notify enum names 1800
  `RoleCombatTrialAvatarPreview`, five lower there (1795), as with 1796, 1808 and 1817.
- **Supporting Cast** (0x14B6A6770): takes the lock and sends the empty 21938 (0x149D7F510).
  The answer is 3785: its handler (0x149D74160) clears the lock, shows a non-zero retcode, else
  posts notify 1814 (7.1's `RoleCombatGetRentCount`) with the uint32 at 10, on which the page
  opens the support page with that number (0x14B6A5CF0, the support page's 0x2B4) and sends a
  personal setting (6462, its red point at 1439).
- **Review** (0x14B6A5F40): takes the lock and sends the empty 7683 (0x149D7F140) only while the
  module's 0x1A4 is non-zero; otherwise it shows a toast. 7683's answer is 24383 (handler
  0x149D799C0: clears the lock, keeps the list at 2, posts 1791, 7.1's
  `RoleCombatRecordHandbookRefresh` at 1786, on which the page refreshes). What sets 0x1A4 is not traced (open question 34).
- **2740** (cmd id getter 0x14E646600, sender 0x149D76FA0, no lock taken): the prep page's
  open (0x14B6A5670) creates and opens the page first and sends 2740 after, and the prep page
  sends it again when it switches to its second tab (0x1509B0250, mode at 0x2DC equal to 2),
  refreshing that tab (0x1509AE7E0) at once rather than on an answer. Nothing on either path
  waits on a reply, so the page works without one. Its reply is not proven: the Theater
  dispatcher (0x149D77210) pairs no handler with a request, and no lock clear ties one to 2740.
  6617 (`PLMPFJKHEDA`, retcode 3, map<uint32, float> 13) fits by shape: its handler (0x149D7B080)
  leaves the lock alone, shows a non-zero retcode, else refills a module collection (0x118) from
  the map and posts nothing. Open question 34.
- **Tutorial, preview and special avatar** (0x14B6A57B0, 0x14B6A4920, 0x14B6A5AC0) open a sub
  page without a request.
- **What L30-1 hit.** The server log of the run shows the client sending 29957 (`78 01`) on
  Performance Prep, which the server could not decode; with no 25789 the lock stayed taken, and
  Supporting Cast, Reward Preview and the close each found it held. Season Rules had opened
  before.

Built (L30-1):

```rust
/// 29957: Performance Prep's lock holds every enter page button, the close too, until 25789.
fn on_trial_avatar_preview(world: &mut World, ctx: &HandlerCtx,
    req: RoleCombatTrialAvatarPreviewReq) -> RoleCombatTrialAvatarPreviewRsp;
/// 21938: Supporting Cast's lock holds the page like 29957's; 3785 opens the support page.
fn on_get_rent_count(world: &mut World, ctx: &HandlerCtx, req: RoleCombatGetRentCountReq)
    -> RoleCombatGetRentCountRsp;
```

- Protocol: base `RoleCombatTrialAvatarPreviewReq` and `Rsp` (commands 1915 and 1916, `flag`;
  `retcode`, `avatar_info_list`), `RoleCombatGetRentCountReq` and `Rsp` (1917 and 1918; `retcode`,
  `rent_count`), v72 on 29957 (`flag` 15), 25789 (`retcode` 12, `avatar_info_list` 3), 21938
  (empty) and 3785 (`retcode` 14, `rent_count` 10). 25789's map<uint32, float> at 6 stays
  unmapped. Goldens for all four.
- Behaviour: both answer as 26752 does, `OPEN_STATE_NOT_OPEN` or `ROLE_COMBAT_SCHEDULE_NOT_MEET`
  when it would refuse (agent pick, open question 32), else `SUCC`; any answer frees the lock,
  so the close works again after either button. 25789 lists the current season's guests
  (its `RoleCombatAvatarConfig` row's trial ids, in row order), each as the `AvatarInfo` an act
  would lend it now: `trial::preview` builds the trial avatar as `trial::grant` does, takes its
  `avatar_info` and despawns it again, so nothing is lent or sent and each guest spends a few
  of the player's guids (agent pick, open question 33). A season without its config row is
  refused with `NOT_FOUND_CONFIG`, as the cast pick is; a guest whose rows are missing is left
  out with a warning. 3785 carries a rent count of 0, since no rental exists. No 312 follows
  either.
- Tests through the registry: 25789 answers `SUCC` with the season's guest (avatar and trial id)
  and leaves no trial avatar and no packet behind, 3785 `SUCC` with a count of 0 and no 312,
  and both answer the page's refusal while 4700 is closed or off season. Player-core:
  `a_previewed_trial_avatar_is_described_as_lent_but_never_lent`. In-game: FUT-11.
- Not built: 2740 and its reply (the page does not wait on one, see 2740 above), 7683 (only
  sent while 0x1A4 is set), the support page's own requests, the map at 6.

### The event page after the cast pick (L31-2)

Recovered statically for L31-2: after the cast pick (5537, 312 with the cast and
`READY_ENTER_FIGHT`, 5533) the book's event page (`RoleCombatEventPage`, sub page
`SelectEvent`) read "Currently battling in Act 0" with no opponents, and Continue Combat and End
Challenge seemed to do nothing. Its game state group (view
`MonoRoleCombatEventSubPage_SelectEvent_GameState`: `textProgress`, `monsterList`, `teamList`,
`btnContinueBattle`, `btnSurrender`, `btnBackTrack`) is driven by the component
`FGCDDMHFBCM.FNFJAAHNBDK`.

- **The act number.** Its refresh (`BCANJAPLMHN`, 0x14A4835B0) takes one of two texts. While
  0x148ED56A0 holds (a picked card's flag, or the run's bool at 555 with the state not
  `READY_SELECT_CARD`) it shows the index plus one of the act whose level matches the run's field
  2 (0x148ED5F00 over the act list; no match counts as index 0). Otherwise it formats the module's
  0x200 as is, which the apply (0x149D7F938) copies from the run's field 7 (parser tag 56,
  instance 0x60). Open Shen sets neither 555 nor a card, so the page showed field 7, unsent: "Act
  0". Field 7 is the run's current round, 1-based.
- **The opponents.** The same refresh builds the act's level detail (0x147612260) from the
  module's 0x1F4 (the run's field 2), its 0x1D8 (written only by the season detail's apply) and
  0x200: a client table lookup keyed by field 2, whose row's value at 0x2C fills the monster
  list. So field 2 is the current act's level id, the one 14 carries (open question 26), and
  with it 0 no opponents show.
- **The buttons.** `BindViewCallbacks` (0x14A483C60) binds them through metadata usages that
  name each target: `btnBackTrack` to `HKLECALJIJK.LBDGKBOCLMO` (0x152162150, the table helper
  that sends 27539), `btnSurrender` to `HKLECALJIJK.GILMNFOHFOK` (0x1521644D0) and
  `btnContinueBattle` to `<>c.DHKKBCBEOIF` (0x14D3D1B80). Continue Combat calls the module's
  `LJAFICLPHAD` (0x149D83CB0), which sends the empty 25643 (`IGFHAMIJEDG`, cmd id getter
  0x1521EED40) at once; the same sender serves the act end page's `btnResetStage` and two more
  callers, one of them on the act's in-dungeon page (`BFIFKIIDFKN`). End Challenge opens a
  confirm dialog whose text reads the module's 0x210 (the run's field 1: "You have not completed
  any performances" while 0) and whose confirm (`HKLECALJIJK.<>c.MKCJGGAKOFB`, 0x152164DD0)
  calls `GOMKILOMEDP` (0x149D768A0), which sends the empty 8423 (`CNKLJJGOFJC`, cmd id getter
  0x14EAA4240). Neither sender takes a lock or keeps a continuation, and nothing gates either
  button on the run's fields.
- **What L31-2 hit.** The server log of the run has both: 25643 at 22:12:36 and 22:13:30 and
  8423 at 22:13:54, each logged as an undecodable client packet (neither is mapped), so the
  buttons did send and the server dropped them. Which reply answers each, and what the server
  does on them, is not on the client (open question 35).

Built (L31-2): every 312 carries the current act's level at 2 (`cur_level`'s level, 0 without a
row or once the run is finished) and the round at 7 (`cur_round`: the run's act, for a
finished run its last act, agent pick, and 0 for a saved run whose state reads as `NONE`, so
Performance Prep still opens for it), so the page reads "Act 1" after the cast pick and lists
the act's opponents on a pack whose `Server/RoleCombatAct.json` has the run's acts.

```rust
/// The act the event page reads as "battling in Act N"; a finished run stays on its last act.
pub(crate) fn cur_round(run: &Run) -> u32;
```

- Protocol: base `RoleCombatData.cur_round` (7), v72 at 7; golden for 312 with 2 and 7.
- Tests: `cur_round` for a new run, a run on act 3, a finished one and one in state `NONE`; the
  cast pick's 312 carries round 1 and the rolled act's level at 2; a won act's 312 carries round
  2 and act 2's level. In-game: FUT-11.

Built (L31-2 buttons, agent picks, open question 35): End Challenge (8423) and Continue Combat
(25643), each a request with no reply, handled by the game's seam.

- **The summary, 20120.** Its parser (0x14CC42460) reads the retcode at 13 (tag 104, 0x28), the
  act list at 7 (tag 58, `CPDAPFOIFLG` entries, 0x18), a uint32 list at 8 (tags 64 and 66,
  0x20), a uint32 at 10 (tag 80, 0x30) and one at 11 (tag 88, 0x2C). The handler (0x149D78030)
  clears the shared lock, shows a non-zero retcode and stops, else sets the pending flag (0x148),
  keeps 10 at 0x14C and 11 at 0x150, keeps 8's list at 0x158, and, when 10 names a row of a
  client table (0x14CAEBFA0), counts the acts with `is_finish` (the act's 0x29, field 15) into
  0x154 and lists the indices of those with the bool at 11 (0x28) at 0x160. `OnNotify` hands
  0x14C, 0x150, 0x154, 0x158 and 0x160 to the surrender page (ctor 0x14C8000C0, its 0x248,
  0x250, 0x24C, 0x240 and 0x230). 10 carries the dump's `difficulty_id`. 11 is an extra count
  added to the cleared acts for the medal: the page refresh (0x14C800200) passes 11 and the
  finished count to 0x152162C20, which (0x152162E70) compares their sum with a comma list from
  constant 5841 to pick the medal tier, and shows a line built from 11 and the finished count
  only while 11 is not 0 (0x150AACB30). Left 0, that line is hidden and the medal rates the
  cleared acts alone. 8's list only reaches the page's 0x240 and is not recovered. Both stay
  unmapped and unsent.
- **The lock pairs 20120 with 20463.** The act end page's check end (`btnCheckEnd`, 0x14BD73CF0)
  sets the shared request lock (the page's 0x270, byte 0x10) before its sender (0x149D83C20)
  sends the empty 20463 (`ECIEJJDEOJD`, cmd id getter 0x1480A9B10); 8423's sender takes no lock,
  and 20120's handler frees it. So 20120 most likely answers 20463, and 8423's official reply,
  if any, is unknown (open question 10). Unanswered, 20463 leaves the lock taken, which blocks
  every Theater button that checks it, the act end page's reset stage (25643) included.

```rust
/// 8423 and 20463 for the game's seam: 20120 with the run-end summary, then the run dropped.
pub fn surrender(world: &mut World, player: Entity) -> bool;
/// For the game's seam: a run is kept, finished or not.
pub fn has_run(world: &World, player: Entity) -> bool;
// game seam
/// 8423: 20120 from `surrender`, its summary shown on the level load into the lounge that follows.
fn surrender_run(world: &mut World, ctx: &HandlerCtx, req: RoleCombatSurrenderReq);
/// 20463, the act end page's check end: its lock waits on 20120, so it ends the run as 8423 does.
fn check_end(world: &mut World, ctx: &HandlerCtx, req: RoleCombatCheckEndReq);
/// 25643, no reply: in the run's current act it restarts it, elsewhere it heads into the lounge.
fn continue_fight(world: &mut World, ctx: &HandlerCtx, req: RoleCombatContinueFightReq);
```

- Protocol: base `RoleCombatSurrenderReq` (command 1921), `RoleCombatSurrenderRsp` (1922,
  `retcode`, `difficulty_id`, `level_list` of `RoleCombatLevel`) and `RoleCombatContinueFightReq`
  (1923); v72 on 8423 (empty), 20120 (`retcode` 13, `difficulty_id` 10, `level_list` 7) and
  25643 (empty). Goldens for all three. Base `RoleCombatCheckEndReq` (1924), v72 on 20463
  (empty), golden.
- The act end page's check end (20463) is answered as End Challenge is: the same `surrender` and
  move into the lounge, so 20120 frees the lock with a run going or without one.
- End Challenge with a run going (any state but `ALL_FINISH`): 20120 with retcode 0, the run's
  difficulty and its act list as 312 lists it (`is_finish` on each act before the current one),
  then the run is dropped as `rolecombat reset` drops it (312 with the empty run), then the player moves into the lounge (156, the first `DUNGEON_ROLE_COMBAT_REST` row):
  from inside the lounge the lounge restarts in place (050's `restart`, `Reenter`), from another
  dungeon `enter_from` with the lounge's `quit_to` cleared, so its quits keep the first way out,
  and from outside any dungeon a plain entry. The level load into type 84 then opens the
  summary. Dropping the run, rather than leaving it in `ALL_FINISH`, keeps the enter page
  reachable for a new cast pick (see "Reaching the enter page"). Without a run going (none, or a
  finished one): 20120 with `FAIL` alone, nothing moved. When the lounge entry is refused (a
  transfer under way, a lounge in `Closing`, no `DUNGEON_ROLE_COMBAT_REST` row) the run is
  already dropped and 20120's flag set, so no summary shows until the next level load into the
  lounge; the refusal is only logged.
- Continue Combat: standing in the dungeon of the run's current act (`act_dungeon`), the fight is
  entered again (`begin_act`) and the act restarts in place, so the fight starts again on arrival,
  with its targets recounted and no coin paid. Anywhere else (the lounge, the big world, an act
  already won) the player moves into the lounge as End Challenge moves them, and the run is kept.
  Without a run nothing moves. Nothing is sent: the sender waits on nothing.
- Tests: the feature's `surrender` sends 20120 before the empty run's 312 and drops the run, the
  summary carries the difficulty and the acts with `is_finish` before the current one, and a
  surrender with no run or a finished one answers `FAIL` alone and keeps the finished run. The
  seam: End Challenge in the lounge and from the big world heads into the lounge with the run
  dropped, and moves nothing without a run; Continue Combat in the lounge and from the big world
  heads into the lounge with the run kept, in the run's act restarts it and the fight starts
  again on arrival, and in a won act heads into the lounge with its way out kept. In-game: FUT-11.
- Tests (button review fixes): End Challenge inside an act heads into the lounge with its way
  out kept and the act's mirrors recalled; check end inside an act answers 20120 with retcode 0,
  drops the run and heads into the lounge, and without a run answers `FAIL` and moves nothing;
  Continue Combat without a run moves nothing.
- The pending flag survives the `NONE` 312 (button review, static): the 312 apply (0x149D7F5A0)
  and the functions it calls never write 0x148 to 0x167; only `OnNotify`'s level load clears
  them.
- Risk, not checked against a client: whether a same-scene `ENTER_GOTO` raises `LevelLoadFinish`
  (474). End Challenge inside the lounge restarts it in place (world-dungeon `restart`, a
  same-scene transfer), and the summary opens only on 474 into type 84; without it the flag stays
  set until the next level load. Kept as the agent pick; FUT-11's End Challenge check settles
  it. If no summary opens, the fallback is a real scene change: quit the lounge to the big world
  and enter it again.

### The act team page (L34-3)

L34-3 (2026-11-30): with a run in `READY_ENTER_FIGHT`, its 8-strong cast at 4 and act 1 listed,
the act team page (`MonoRoleCombatTeamSelectPage`, opened from the lounge's team gadget) showed
the act's opponents and four empty slots but an empty Principal Cast, and the client sent
nothing on opening it. Recovered statically:

- **The page never reads the cast at 4.** Its context (`AMNLKCFFIOL`, list builder 0x149A56C80)
  fills its avatar list (0x258) from the module's list at 0xE8 through `ODCHGGKACNF`
  (0x14EF20D20). The 312 apply (0x149D7F5A0) rebuilds that list from the run's field 12
  (`MDFKGEOFAPD`, instance 0x38): `avatar_guid` 1, `avatar_type` 4, `use_time` 11. The cast at 4
  goes to the module's 0x140 and the guid list at 11 to its 0x58, neither of which the page reads.
- **Filter.** `ODCHGGKACNF` keeps an entry only while its `use_time` is below
  `CONST_VALUE_ROLE_COMBAT_AVATAR_USE_COUNT_LIMIT` (`ConstValueExcelConfigData`, 2 in 7.2), read by
  0x14EF1F7B0. So an entry with `use_time` 0 is listed.
- **The guid must be a client avatar.** Each entry (`FOLABPBHIHN`) keeps only the guid, the type
  and the use count, and resolves the rest by the guid through the client's guid to avatar entity
  registry (0x14E9BB2B0, its class checked against the avatar entity's): the level at 4001
  (0x14B218C60), the icon and the avatar id the start button sends at 24372. The trial preview
  (25789) only stores its `AvatarInfo` list on the module (0xC8) and registers no avatar, so a
  guest's guid has to belong to an avatar the client already holds (an `AvatarAddNotify`).
- **Why ours is empty.** Open Shen's 312 never carries field 12: neither the base
  `RoleCombatData` nor the v72 mapping has it.

Fix (11-30, protocol 349b95c): base `RoleCombatTeamAvatar` (`avatar_guid`, `avatar_type`,
`use_time`) as `RoleCombatData.team_avatar_list`, v72 at 12 with 1, 4 and 11 plus a golden.
Every 312 lists each own cast member by its own avatar guid as `FORMAL_MIRROR` with `use_time` 0
(`fight::team_avatar_list`). Use counts are not tracked, so `use_time` stays 0 and no entry is
ever filtered out. Trial guests are left out until open question 37 is answered (banked for the
human): the client holds no avatar for a guest before the act lends it.

## Client tables

Every table below is in the 7.2 pack. Most columns are obfuscated; the reading is from values.

| Table | Rows | Key | Columns |
|---|---|---|---|
| `RoleCombatSchedule` | 33 | `scheduleId` | `beginTimeStr`, end time (`LDIDGKJFPFA`), difficulty ids (`OAAHLKHCGIO`), `avatarConfigId`, reward group (`CMCEJEONCPF`), Theater shop goods ids (`CBCIPFMMIFK`, shop type 2100), `EHAFOOGLLEN` [1, 2], `INEPBPKDAGP` 15, two later flags |
| `RoleCombatAvatarConfig` | 31 | `avatarConfigId` | opening cast (4 avatar ids), alternate cast (6 avatar ids) and their trial ids (6, `TrialAvatarExcelConfigData`), 4 small codes (elements, likely), two counts (40, 25) |
| `RoleCombatDifficulty` | 133 | `difficultyId` | `difficultyLevel`, six pool ids (1001, 2001 up to 6001 series, the `poolId` of `RoleCombatFightRule`), small counts and codes, a `"1:2,2:5"` string |
| `RoleCombatLevel` | 962 | `id` | the act: tag, boss text, `monsterPreviewId`, id lists (its extra targets among them, 061), a level value |
| `RoleCombatFightRule` | 970 | `ruleId` | `poolId`, `monsterLevel`, weighted entries `{param, tagList, weight}` |
| `RoleCombatExtraLevelTarget` | 139 | `id` | `type` (`TIME`, `KILL_MONSTER`, `TRIGGER_ELEMENT_REACTION`, ...), text params (QST-240) |
| `RoleCombatLevelDesc`, `RoleCombatLevelEntity`, `RoleCombatLevelTopicTag` | 14, 20, 42 | `id` | act types (`PROTECT`, ...), level entities, topic text |
| `RoleCombatBuff` | 54 | `id` | ability group, timing (`ROUND_TIMING_TYPE_LASTING`), text params |
| `RoleCombatBuild`, `RoleCombatBuildExtra`, `RoleCombatBuildGroupDesc`, `RoleCombatBuildTag` | 160, 35, 20, 100 | `id` | blessing cards: ability groups, tags, extras |
| `RoleCombatChance`, `RoleCombatChanceEffect` | 63, 59 | `id`, `effectId` | chance events: conds (`TAG_AVATAR_NUM_LESS_THAN`), effects (`REFRESH_ADD_AVATAR_CARD_EVENT_CASE`), finish conds |
| `RoleCombatAvatarTag`, `RoleCombatAvatarSort` | 10, 5 | `tag`, `sortId` | cast list tags and sorts |
| `RoleCombatReward`, `RoleCombatMedalReward`, `RoleCombatOneoffReward`, `RoleCombatOneoffTarotLevelReward` | 42, 7, 10, 2 | reward group | reward ids per round, per medal count, one-off and tarot level |
| `RoleCombatTarotCard`, `RoleCombatTarotAvatar` | 22, 122 | `id`, `avatarID` | tarot cards and the avatars' outsider buffs |
| `RoleCombatFortuneTeller`, `RoleCombatPhonograph`, `RoleCombatScenePoint` | 40, 10, 4 | | NPC texts, BGM list (`bgmPath`), the stage's scene points |

## Design

### Crate and data

`crates/open-shen-feature-role-combat`, a leaf like feature-tower (020, 021 contracts). 017 adds
`Area::RoleCombat` with the schedule, avatar config, difficulty, level and reward tables above,
loaded by obfuscated column where the pack keeps it, each column pinned by a loader test. Round 1
loads `RoleCombatScheduleRow` (`scheduleId`, `beginTimeStr`, the end time `LDIDGKJFPFA`, the
difficulty ids `OAAHLKHCGIO`, `avatarConfigId`) and `RoleCombatAvatarConfigRow` (the guests'
trial ids `ENHOLEPEJOE`, each a trial of the matching `OMCLHELACMN` avatar in every 7.2 row).
Round 3 adds `RoleCombatTables::acts`, a `MultiTable<RoleCombatActRow>` over the optional server
resource `Server/RoleCombatAct.json` (absent: empty; rows parsed with `deny_unknown_fields`, 018's
overlay rule 4), looked up by (`scheduleId`, `difficultyId`, `actIndex`) with each key's rows in
file order, since a season's act may roll one of several levels. The overlay key that makes a row
unique, in 018 and the pack tool's merge, adds `levelId`:

```json
[{"scheduleId": 31, "difficultyId": 127, "actIndex": 1, "levelId": 901, "sceneId": 48001,
  "dungeonId": 149,
  "waves": [{"wave": 1, "monsters": [{"groupId": 248001001, "configId": 1001,
             "monsterId": 21010101, "level": 90, "affixIds": []}]}],
  "entries": [{"key": 1, "coin": 120}]}]
```

`actIndex` is 1-based; `dungeonId` is optional (an act whose dungeon was never seen cannot be
entered); `waves` are the monsters the act spawned and `entries` a won act's settle entries
(the current act's field 13: key at 10, coin at 4) with the coin each paid, both optional and
empty when absent. From round 4 a won act pays the sum of its row's `entries` coin; `waves`
are loaded but not read yet.

The overlay round adds `RoleCombatTables::act_rolls`, a `Table<RoleCombatActRollRow>` over the
optional server resource `Server/RoleCombatActRoll.json` (absent: empty; `deny_unknown_fields`,
a repeated key fails the load), one row per act of a season and difficulty with the levels it
rolls from, weighted (`079#imaginarium-theater-acts-and-scenes`):

```json
[{"scheduleId": 31, "difficultyId": 127, "actIndex": 1,
  "levels": [{"levelId": 901, "weight": 3}, {"levelId": 911, "weight": 1}]}]
```

A `Server/RoleCombatAct.json` level listed twice for one act now fails the load too. A row of
either file whose `scheduleId` is 0 holds a difficulty two seasons share: both lookups take the
run's season's rows first, then season 0's (q331 assumed).

The Theater's rewards are the 7.2 client's own tables, not server-only: `RoleCombatReward`,
`RoleCombatMedalReward` and `RoleCombatOneoffReward` point at `RewardExcelConfigData` rows, keyed
by the season's reward group plus the round or medal count, not by difficulty. Nothing grants
them yet: the request that takes a reward is not paired (open question 2), so no reward table
is loaded. Official grants them together in the lounge after a run ended, after the enter page
opened (117 per round reached, then 131 and 118); the request that takes them is not paired, so
nothing is built.

Round 4 reads the 7.2 dungeon excel's scrambled `NLDNHHFINMF` column as
`DungeonRow::forbid_mp_type` (`DUNGEON_FORBID_MP_PLOT`, `DUNGEON_FORBID_MP_ACTIVITY` or absent),
and 050's `DungeonDef` keeps it as `ForbidMp`. Dungeons 149 to 151 and 156 carry
`DUNGEON_FORBID_MP_ACTIVITY`, as do 437 other 7.2 rows.

### Types

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScheduleId(u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DifficultyId(u32);

/// The 7.2 run state enum, in its wire order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunState {
    #[default]
    None,
    ReadySelectAvatar,
    ReadySelectCard,
    ReadyEnterFight,
    AllFinish,
    WaitAllFinish,
}

/// Where a cast slot's character comes from; every slot plays as a mirror.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastSource {
    Own(AvatarId),
    Trial(TrialAvatarId),
    Rented { owner: Uid, avatar: AvatarId },
}

/// The 7.2 coin change reasons, in wire order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoinReason { Init, LevelReward, CardCost, ChanceEffect, Gm, BonusRebate, TarotLevelReward }

#[derive(Component, Debug, Default)]
pub struct RoleCombat {
    schedule: Option<ScheduleId>,
    run: Option<Run>,
    best: BTreeMap<ScheduleId, Record>,
    settings: Settings,
}

pub struct Run {
    difficulty: DifficultyId,
    state: RunState,
    cast: Vec<CastSource>,
    coin: u32,
    acts: Vec<ActRecord>,
}
```

Round 2 uses the protocol's `RoleCombatCoinChangeReason` in place of `CoinReason`. Round 1 builds
the subset it needs: `CastSource` without `Rented` (no rental exists yet),
`RoleCombat { run }` only, and `Run` with its `schedule` beside the difficulty, state, cast and
coin. The rest joins with the round that uses it. Round 4 adds to `Run`:

```rust
/// 1-based, saved; a won act moves it on, so a won act is never entered again.
act: u32,
/// The last team 24372 accepted, saved; fielded when the act is entered.
team: Vec<AvatarId>,
/// Unsaved: an act entered through 29804 and not settled yet.
in_act: bool,
```

and makes `CastSource` public for the game's seam. The overlay round adds the saved
`levels: Vec<u32>`, the level the cast pick rolled for each act (act 1 first, 0 where nothing
was rolled; empty in an older save). The round 4 review replaces `in_act` with
the unsaved `fight: Fight`:

```rust
pub(crate) enum Fight {
    Idle,
    /// 29804 entered this dungeon; the fight starts once the player arrives in it.
    Entering(DungeonId),
    UnderWay,
}
```

### Behaviour

```rust
/// The row whose window holds `now`; the far-future test rows (2099) never match.
pub(crate) fn current_schedule<'a>(
    rows: impl IntoIterator<Item = &'a RoleCombatScheduleRow>,
    zone: TimeZone,
    now: UnixMillis,
) -> Option<&'a RoleCombatScheduleRow>;

/// Checks a 5537 pick against the season's cast config and the player's roster.
pub(crate) fn validate_cast(
    picks: &[RoleCombatAvatarPick],
    config: &RoleCombatAvatarConfigRow,
    owned: &impl Fn(AvatarId) -> bool,
    trial_avatar: &impl Fn(TrialAvatarId) -> Option<AvatarId>,
) -> Result<Vec<CastSource>, Retcode>;

impl Run {
    /// Round 1: the opening coin is server-only (079), so a run starts at 0.
    pub(crate) fn start(schedule: ScheduleId, difficulty: DifficultyId, cast: Vec<CastSource>) -> Self;
    /// `None` when nothing changed; the bounds are the two coin retcodes.
    pub(crate) fn change_coin(&mut self, delta: i64) -> Result<Option<u32>, Retcode>;
    /// Round 4 review: ends the fight on a win or a quit and returns the act won, once; a loss
    /// keeps the fight for a retry in the same instance.
    pub(crate) fn end_act(&mut self, outcome: ActOutcome) -> Option<u32>;
    /// q362: the next act, so one more round won; `ReadySelectAvatar`, or `WaitAllFinish` past
    /// the last act with a row.
    pub(crate) fn move_on(&mut self, acts: &MultiTable<RoleCombatActRow>);
    /// `Entering(dungeon)` becomes `UnderWay` and the run `ReadyEnterFight`; true when it did.
    pub(crate) fn arrive(&mut self, dungeon: DungeonId) -> bool;
    /// q362: `WaitAllFinish` becomes `AllFinish`; true when it did.
    pub(crate) fn finish_waiting(&mut self) -> bool;
    /// Round 4 review: leaving the act's scene ends an `UnderWay` fight.
    pub(crate) fn leave(&mut self);
}

/// Round 4 review, for the game's seam once 29804 sent the player into `dungeon`.
pub fn begin_act(world: &mut World, player: Entity, dungeon: DungeonId);
/// Round 4 review, for the game's seam on joining a Theater act's scene.
pub fn arrive_in_act(world: &mut World, player: Entity, dungeon: DungeonId);
/// Round 4 review, for the game's seam on leaving a scene.
pub fn leave_act(world: &mut World, player: Entity);
/// Round 4 review: a won settle pays only while this holds.
pub fn act_under_way(world: &World, player: Entity) -> bool;
/// Round 4 review, the console's `rolecombat reset`: drops the run and sends 312.
pub fn reset_run(world: &mut World, player: Entity) -> bool;

/// Round 4: the run's act team as cast slots in team order; empty without a run or a team,
/// and (round 4 review) when one avatar has no cast slot, so the own team fights.
pub fn act_team(world: &World, player: Entity) -> Vec<CastSource>;

/// Round 4: the first row of the key naming a dungeon, the one entered and paid. Overlay
/// round: the row of the act's rolled level when it names a dungeon comes first.
pub(crate) fn act_row<'a>(acts: &'a MultiTable<RoleCombatActRow>, run: &Run, act_index: u32)
    -> Option<&'a RoleCombatActRow>;

/// Overlay round: one level per act with a row naming a dungeon, by weight, among the roll
/// row's levels that have such a row; 0 for an act with none.
pub(crate) fn roll_levels(acts: &MultiTable<RoleCombatActRow>,
    rolls: &Table<RoleCombatActRollRow>, run: &Run, rng: &mut WorldRng) -> Vec<u32>;

/// Round 4: the sum of the row's `entries` coin.
pub(crate) fn act_coin(act: &RoleCombatActRow) -> i64;

/// Checks a 24372 team: one to four distinct avatars, each in the cast (a guest by its avatar).
pub(crate) fn check_fight_team(
    run: &Run,
    team: &[u32],
    trial_avatar: &impl Fn(TrialAvatarId) -> Option<AvatarId>,
) -> Result<Vec<AvatarId>, Retcode>;

/// Round 3, for the game's seam: 29804's dungeon, the run's current act, while its season runs.
pub fn act_dungeon(world: &World, player: Entity) -> Result<DungeonId, Retcode>;

/// The first row of the run's season, difficulty and `act_index` that names a dungeon.
fn dungeon_of_act(acts: &MultiTable<RoleCombatActRow>, run: &Run, act_index: u32)
    -> Option<DungeonId>;

/// The act's dungeon outcome, mapped by the game's seam from 050's.
pub enum ActOutcome { Success, Fail, Cancel }

/// A won act pays its coin, then builds 677's info; `None` outside a run or for a lost act.
pub fn on_act_settled(world: &mut World, player: Entity, outcome: ActOutcome, use_time: u32)
    -> Option<RoleCombatSettleInfo>;
```

- **Login.** Send 312 (`RoleCombatDataNotify`, burst rank 7000) with the current run, or an
  empty `RoleCombatData` (state `None`) when there is none; 312 also goes out after every run
  change (orchestrator assumption, q264). The run's coin goes out only in 312 and 7853; player
  prop 10053 is item 206's count and the run never writes it (open question 5).
- **Season change.** At the schedule boundary the run ends (`AllFinish` kept for the record) and
  the next 312 carries the new season's state. Round 1, with no record yet: a run whose schedule
  is not current is dropped at login.
- **Cast pick.** 5537: refuse unless the open state is on, the season's schedule is current, the
  difficulty is one of the row's and no run is going; `validate_cast` checks each pick (own avatar
  owned, trial id among the row's guests, no pick twice, no character twice across sources (an own
  avatar and a guest lending the same one, open question 14), at least one; a rented avatar is
  refused with `ROLE_COMBAT_RENT_AVATAR_NOT_FOUND` while no rental exists). On success the run
  starts in `ReadySelectCard` and official's order goes out: 7853 `INIT` with the run's coin, 312
  with the new run, then the season detail 163 (q362, see "q362: the run's state machine"). The
  client's sender waits on no reply, so round 1 answered 5537 with nothing. Follow-up (round 5):
  the team confirm page waits on 5533 (open question 2), so 5537 answers 5533 with `SUCC` after
  the 312 that carries the new run, or with the refusal's retcode and nothing else. The difficulty
  open states 5017 and 6021 and a cast size per difficulty are not checked yet: the size column is
  unconfirmed.
- **Overlay round: the act roll.** A cast pick that starts a run rolls a level for each act with
  a row naming a dungeon (`roll_levels`, `WorldRng::pick_weighted`), act 1 up to the first act
  without one, as the 7.2 run's level list arrives right after the pick
  (`079#imaginarium-theater-acts-and-scenes`). An act rolls among its roll row's levels whose
  `Server/RoleCombatAct.json` row names a dungeon (agent pick: a level that cannot be entered is
  never rolled); weight 0 is never picked. The rolled levels are saved on the run, and
  `act_row` takes the rolled level's row, so the entered dungeon, the paid coin, 312's act list
  and its current act all follow the roll. An act with no roll row, no enterable rolled level, or
  a rolled level whose row has since left the pack falls back to its first row naming a dungeon,
  which is the behaviour before the roll: a pack without `Server/RoleCombatActRoll.json` keeps
  it exactly, and so does a run from an older save.
- **Act team.** 24372 answers 1375: `SUCC` for a team `check_fight_team` accepts, `FAIL` outside
  a run or for an empty, repeated or fifth slot, `CAN_NOT_FIND_AVATAR` for an avatar outside the
  cast. Round 4 keeps an accepted team on the run (saved; a refused one keeps the last), and no
  312 follows, as the run state carries no team field that is mapped.
- **Act.** Entering an act enters the act's dungeon (149 to 151) through 050, with mirror avatars
  as in the tower. Which dungeon an act loads is server-only (079), so round 2 answered 29804 with
  3556 `FAIL`. Round 3: the game's seam answers 29804 (feature-role-combat keeps a `FAIL`
  fallback for a build without world-dungeon). `act_dungeon` refuses while the open state is
  closed (`OPEN_STATE_NOT_OPEN`), without a run (`FAIL`), when the run's season is not the
  current one (`ROLE_COMBAT_SCHEDULE_NOT_MEET`, as the cast pick) and when the run is in none
  of the ready states (`FAIL`; `ReadySelectAvatar`, `ReadySelectCard` and `ReadyEnterFight`, q362); it then takes the run's season, difficulty and current act (act 1
  until round 4 moved runs on), and the first act row of that key naming a `dungeonId`, in file
  order. The seam enters that dungeon alone at the scene's born point and
  answers `SUCC`. From inside the lounge (dungeon 156, `DUNGEON_ROLE_COMBAT_REST`, scene 48000,
  where the Theater's entrance in scene 1004 leads) it goes through 050's `enter_from`, as the
  tower's next level does: the player leaves the lounge's instance, enters the act with the
  lounge's entrance and return point, and every quit of the act (the stage quit, the dungeon
  quit, the all-dead give up and the settle countdown) enters the lounge again (open question
  17). Anywhere else it is 050's plain `enter`, with no entrance point, so quitting returns where
  the player stood. No run, no matching row (another season's or difficulty's rows do not count),
  a row without a dungeon or 050's refusal (`DUNGEON_ENTER_FAIL` from inside another dungeon)
  answer that retcode and enter nothing. The monsters come from the act scene's group scripts; the 7.2
  pack has none for scenes 48001 to 48003 (only `scene4800N.lua`, no block or group), so an
  entered act is an empty scene until those scripts land (079), and the row's `waves` are not
  turned into spawns. When the act's dungeon settles, the game's seam
  asks `on_act_settled` for field 677 on a `DUNGEON_ROLE_COMBAT` dungeon whose detail is still
  empty: the run's difficulty (in the info and its act result), its coin and the use time. Only
  a `Success` pays the act's coin and attaches 677; a `Fail` or a `Cancel` (a quit, a teardown)
  pays nothing and attaches nothing, so no act result page opens (open question 13).
- **Round 4: the act and its end.** A 29804 that entered the act calls `begin_act`, marking the
  run's act as under way (unsaved: no instance outlives a session). On the act's settle
  `Run::end_act` ends it: a `Success` pays the act's coin (`act_coin` of `act_row` for the
  current act, the row that was entered) as `LEVEL_REWARD` (7853, 312) or, for an act
  paying 0, sends 312 alone, moves the run's act to the next one and attaches 677 with the coin
  after the pay; a `Fail` or a `Cancel` ends the act and keeps the run on it, so the same act is
  entered again. A won act is paid once: a second settle, or a settle of a Theater dungeon not
  entered through 29804 (a console `dungeon 149`), has no act under way, pays nothing and
  attaches nothing. The run's state follows "q362: the run's state machine"; a 29804 past the
  last act row answers `FAIL` (open question 9). The client learns
  the act from the run's fields 10 and 14 (see "Follow-up: the act list and the current act").
- **Round 4 review: the fight.** A 29804 that entered the act marks the run `Entering` that
  dungeon (`begin_act`); the fight is under way only once the player joins that dungeon's scene
  (`arrive_in_act`, from the seam's joining hook), so a quit or a failed load before arriving
  leaves nothing to pay. A `Success` ends the fight, and a `Cancel` too; a `Fail` keeps it, so a
  die retry or restart in the same instance (a same-scene rejoin, which emits no `LeftScene`)
  can still win the act and pay it once (open question 21). Leaving the act's scene ends a fight
  a loss kept (`leave_act` on `LeftScene`; the lounge left on the way in is ignored, as the
  fight is still `Entering`).
- **Round 4 review: the end of a run.** A won act's coin is checked first: a change the coin
  limit refuses (1602) is logged, pays nothing and keeps the act. Otherwise the run moves to
  the next act, and past the last act with a row the run waits on all finish (saved, sent in
  312; q362); 29804 then answers `FAIL`, as for any run past the ready states (official's answer for a
  finished run is not recovered), and a cast pick in the same season starts a fresh run on act 1
  (orchestrator decision, open question 9).
- **Follow-up: the act list and the current act.** Every 312 (the login burst and every run
  change) carries the run's acts at 10 and its current act at 14. `level_list` lists each act
  with a row (`act_row`, from act 1 up to the first act without one), its row's `level_id` and
  `is_finish` for an act before the run's current one; `cur_level` is the current act's row's
  `level_id`, absent once the run is finished (its state, whatever the table holds) or without a
  row. The whole list goes
  out from the cast pick on (agent pick, open question 24). The act's other fields (5 to 8, 11)
  and the current act's 5 and its entries at 13 stay unset (open question 25). L31-2: the run's
  `level_id` at 2 carries the current act's level and its round at 7 the act (see "The event
  page after the cast pick").
- **L34-3: the act team page's cast.** Every 312 carries the run's own cast at 12
  (`team_avatar_list`): each own cast member, in cast order, by its own avatar's guid as
  `FORMAL_MIRROR` with `use_time` 0; an own avatar without a guid and every trial guest are left
  out (open question 37). Use counts are not tracked (see "The act team page").
- **Round 4: fielding the act team.** On joining a `DUNGEON_ROLE_COMBAT` scene the seam fields
  the run's act team, as the mist trial lends its team: an own avatar as a mirror of it
  (`FORMAL_MIRROR`, 041's `mirror::snapshot` under an Open Shen snapshot tag, since the 7.2
  value is not recovered and never sent), a guest as the trial its row lends (player-core's
  `TrialGrant::RoleCombat`, never saved, grant reason 0: the 7.2 value is not recovered), then
  `set_entry_team`. One slot that cannot be fielded recalls the rest and the player fights with
  their own team; so does a run with no accepted team. Leaving any scene recalls the act's
  mirrors and guests and drops the entry team, so the player's own team comes back. Round 4
  review: a rejoin of the act's scene (a restart) reuses the mirrors already fielded
  (`mirror::mirror_of` before a snapshot, as the mist trial does), so their guids, HP, energy and
  cooldowns persist; a team avatar with no cast slot (a guest whose trial row went missing)
  fields nothing and the own team fights; a trial grant refused because the player holds
  another trial of the guest's avatar (a quest trial) also falls back to the own team, with a
  warning. A logout or disconnect runs the recall in a `PlayerPhase::Leaving` hook, since the
  `LeftScene` of leaving the world is queued behind the save, and 041's avatar save skips a
  mirror being removed, so no Theater mirror is ever saved; the mist trial's recall takes the
  same hook, as official `onLeaveSceneEvent` runs before a logout's save.
- **Round 4: co-op.** Round 4 review (orchestrator decision): official 3.4 refuses only plot and
  dreamland dungeons in co-op and lets a lone host into a single-player one, and the 7.2 forbid
  column is stricter than that, so 050's `check_enter` refuses a 7.2 forbid MP dungeon only while
  `[game.dungeon] single_only_in_co_op` is on (off by default) and the world holds more than
  one player: `DUNGEON_FORBID_MP_ACTIVITY` (441 rows, the Theater's 149 to 151 and 156 among
  them) with `MP_IN_MP_MODE` (open question 18) and `DUNGEON_FORBID_MP_PLOT` (347 rows) with
  `DUNGEON_CANNOT_ENTER_PLOT_IN_MP`, 1118 (agent pick, open question 20; the one
  `INVOLVE_SINGLE_MULTIPLE` plot row is refused too, as the column marks it). With the switch
  off a co-op host enters the lounge alone, as before round 4. The reverse, a guest joining a
  host in the Theater, is already refused by the co-op checks for a host in a dungeon of a
  single-player world (`MP_PLAYER_IN_DUNGEON`).
- **Round 4: the console.** With no group scripts for scenes 48001 to 48003 an act cannot be won
  by fighting, so `rolecombat win` (node `command.rolecombat`, Online) settles the act the
  player stands in as won through 050's `settle`, the path its pass takes: the seam's settle
  then runs `on_act_settled` as for a real win. Round 4 review: it refuses (and settles nothing)
  when no fight entered through 29804 is under way, since such a win would pay nothing, and
  `rolecombat reset` clears the run (312 with no run), so a stuck or finished
  run can be started again by a cast pick.
- **Stage quit.** 23111 always answers 21673 `SUCC` (open question 15). Round 3: the client
  sends no dungeon quit after 21673 (see "The client module"), so the game's seam answers 23111
  and, when the player stands in a `DUNGEON_ROLE_COMBAT` dungeon, quits it through 050's `quit`
  as a client quit: the act settles as a `Cancel` (no 677) and the player goes to the act's
  return point, the lounge when the act started there. Elsewhere nothing moves. The run is kept,
  as nothing says a quit ends it; feature-role-combat keeps its answer-only handler as the
  fallback for a build without world-dungeon.
- **Back to rest (round 6).** 29278 (`RoleCombatBackToRestReq`, empty) is a notify to the server:
  none of its senders (see "Act end page buttons") waits on a reply, and which Theater reply
  official sends back, if any, is not paired. The game's seam handles it as 23111 does, without the
  answer: in a `DUNGEON_ROLE_COMBAT` dungeon the player quits it through 050's `quit` as a client
  quit, which takes them back into the lounge when the act started there. In the lounge
  (`DUNGEON_ROLE_COMBAT_REST`) it quits the lounge the same way, back to where the player entered
  it, the Theater's entrance in scene 1004 (open question 28, q333 assumed), but only once the
  season is over: no season is current, or the run's season is no longer the current one
  (`season_over`). Any other 29278 in the lounge moves nothing. From the open world it enters the
  lounge, once that point is unlocked: the client sends it in place of a teleport to `CONST_VALUE_ROLE_COMBAT_POINT`
  (7.3 0x147F8D7B0), and its teleport function asks for the forbidding states alone, not for the unlock.
  In another dungeon nothing moves. The run
  is kept. 666 (the next act) and the page's other requests stay unanswered;
  4666 is never sent while Open Shen leaves 555 unset.

```rust
/// 29278, no reply: the way out of an act, and of the lounge at a season end to its entrance.
fn back_to_rest(world: &mut World, ctx: &HandlerCtx, req: RoleCombatBackToRestReq);
```

- **Round 7: reaction targets (QST-240, open question 27).** The 7.2 client reports every
  reaction it resolves through the ability meta `AbilityMetaTriggerElementReaction` (its one
  sender, 0x14D63DA10, called from the generic reaction path 0x14D6461A0 after the local reaction
  and an authority check, with no level or Theater gate), its reaction type at 11 in the client's
  `ElementReactionType`. 043 already decodes it into `ElementReactionTriggered` (target, trigger,
  reaction, the trigger's player, whether its top owner is an avatar), the event official 3.4's
  `metaHandleUpdateElementReaction` feeds challenge conditions from. No Theater message reports
  a reaction or a target's count (rounds 5 and 6), so the server counts. 017 loads
  `RoleCombatLevel` (`id` and its three target id lists, the scrambled `PBGOACNMCHD`,
  `KFCPHNCBOJD` and `BLAFCNLKNJI`; which list the client shows where is not recovered, so all
  three count) and `RoleCombatExtraLevelTarget` (`id`, `type`, `descParamList` and the scrambled
`IIMMOBMABBK`, its own coin: 20 on every row but the time and kill rows, which carry the
`NMAEBCNHAKM` flag that swaps the coin for a text). On arriving in
  the act (and on a restart's rejoin, agent pick: a retry is a fresh attempt) the run's unsaved
  targets are reset to the `TRIGGER_ELEMENT_REACTION` targets of the act row's level, each with
  its reaction kinds (param 0, `{1,3,10}`) and count (param 1); a row whose params do not parse
  is skipped with a warning. The game's seam takes each `ElementReactionTriggered` whose trigger
  belongs to a player through an avatar, maps its reaction to a Theater kind and calls
  `count_reaction`, which adds 1 to every target listing the kind while the fight is under way.
  A won act's 677 lists each reaction target at 5: its id, `is_finish` once its count is
  reached, and the coin of the act row's entry with the target's id as key, or the target row's
  own coin without one. The act's pay withholds the entry coin of every reaction target still
  short of its count, so the pay never holds a coin the page shows unfinished. The kinds are
  the 7.2 text map's names, mapped to the client's `ElementReactionType`: Swirl 17 to 20,
  Crystallize 27 to 30, Overloaded 1, Vaporize 2, Melt 7, Burning 3, Electro-Charged 12,
  Superconduct 16, Catalyze 33 to 35 (Quicken, Aggravate, Spread), Frozen 8, Bloom, Burgeon and
  Hyperbloom 6, 36 and 37. The 7.2 Moon and Star codes (40 to 48) count toward nothing (open
  question 33). The current act's list at 13 of 312 stays unset: its tag is not read.

```rust
/// A Theater target's reaction kind: the codes of its braced first param.
pub enum ReactionKind { Swirl = 1, Crystallize, Overloaded, Vaporize, Melt, Burning,
    ElectroCharged, Superconduct, Catalyze, Frozen, Bloom }
/// A `TRIGGER_ELEMENT_REACTION` row: any of `kinds`, `count` times, showing its row's `coin`.
pub(crate) struct ReactionTarget { id: u32, kinds: Vec<ReactionKind>, count: u32, coin: u32 }
/// `None` for another type or params that do not parse.
pub(crate) fn reaction_target(row: &RoleCombatExtraLevelTargetRow) -> Option<ReactionTarget>;
/// Unsaved on `Run`: the act's reaction targets and the reactions counted toward each.
pub(crate) struct TargetProgress { target: ReactionTarget, reached: u32 }
/// For the game's seam: one reaction by the player's team; nothing outside a fight.
pub fn count_reaction(world: &mut World, player: Entity, kind: ReactionKind);
/// The coin of the act row's entries keyed by a reaction target still short of its count.
pub(crate) fn withheld_coin(progress: &[TargetProgress], act: &RoleCombatActRow) -> i64;
```

- **Round 8: the act's waves.** The act scenes' groups (248001001 to 248003001) now load from the
  pack, but each holds all its acts' monsters in its one suite, so the scene alone would spawn
  them together. Official spawns an act's monsters wave by wave, each once the last one's
  monsters are all dead, which `Server/RoleCombatAct.json`'s
  `waves` list per act: group, config, monster, level and affixes. On arriving in the act with
  the fight under way, the seam takes the act row's waves (`act_waves`) and spawns the first
  wave from the group's own config entry with the row's monster id, level and affixes; only when
  something spawned does it mark the act scene as staged and silently remove the monsters its
  groups' suites spawned (and those of a group loaded later). If nothing of any wave spawns, it
  warns and leaves the act unstaged and unsettled. Each `MonsterDied` of the wave's last monster
  spawns the next wave, and after the last wave the act settles won through 050's `settle`, as
  `rolecombat win` does (agent pick: what ends an act official-side is unknown and no client
  settle request is paired). Only a death can win the act: a wave monster that leaves the scene
  without dying (a silent removal, a kill whose HP change is refused) is dropped from its wave
  and a wave left empty that way brings the next one, but a last wave emptied that way leaves
  the act unsettled with a warning. A wave monster whose group unloads stays in its wave, and the
  group's reload spawns the wave's monsters it held again. A summon (group 0) is never spawned, a
  monster whose group or config is missing is skipped with a warning and a later wave with
  nothing spawned counts as cleared. A row without waves leaves the scene's suites as they are.
  The same player joining the same fight again (no reset since) keeps the stage; a restart's
  reloads leave the groups' suites alone and its arrival stages the act again from its first
  wave. Any settle drops the
  stage, so no wave comes after the act end page. Monsters spawn on arrival; official spawns them
  after the act's opening, and what starts them is not recovered.

```rust
/// An act's monster waves in wave order; each wave lets the next in once its monsters are gone.
pub struct ActWaves {
    waiting: Vec<Vec<RoleCombatActMonster>>,
    alive: BTreeMap<(GroupId, ConfigId), RoleCombatActMonster>,
}
pub enum NextWave { Fighting, AllCleared }
impl ActWaves {
    pub fn of(act: &RoleCombatActRow) -> Option<Self>;
    /// Spawns the next wave via `spawn`; a wave none of whose monsters spawn counts as cleared.
    pub fn next_wave(&mut self, spawn: impl FnMut(&RoleCombatActMonster) -> bool) -> NextWave;
    /// True when it was the current wave's last monster, by death or by leaving.
    pub fn gone(&mut self, group: GroupId, config: ConfigId) -> bool;
    /// The current wave's monsters of `group` not gone yet, for a group that loaded again.
    pub fn alive_in(&self, group: GroupId) -> Vec<RoleCombatActMonster>;
}
/// For the game's seam on arriving in an act: its row's waves, while the fight is under way.
pub fn act_waves(world: &World, player: Entity) -> Option<ActWaves>;
```

  Tests: `ActWaves` (wave order, summons and empty waves left out, a row with nothing to spawn,
  only the wave's last monster to go clears it, an unrelated or unspawned monster clears
  nothing, a wave that spawns nothing giving way to the next, waves spawning nothing leaving no
  fight, a reloaded group's monsters still up) and `act_waves` through the harness; the seam,
  through the act transfer (its scene has no groups): an act whose waves spawn nothing stays
  unstaged and unsettled, a rejoin keeps the stage and a restart drops it, a wave monster gone
  without dying empties the stage without a win, a settle drops the stage. The spawning, the
  removal, the reload and the death's settle are wiring: in-game.
- **Round 8: a finished run cleared in the lounge.** After the last act official clears the run
  (312 `NONE`) on the next entry into the lounge, which keeps the
  enter page reachable (the book sends 26752 only in state `NONE`; see "Reaching the enter
  page", Risks). On joining a `DUNGEON_ROLE_COMBAT_REST` scene the seam calls
  `clear_finished_run`: a run in `ALL_FINISH` is dropped as `rolecombat reset` drops it (312
  with the empty run); a run still going is kept and nothing is sent.

```rust
/// For the game's seam on entering the lounge, where official drops a finished run.
pub fn clear_finished_run(world: &mut World, player: Entity) -> bool;
```

  Tests: a finished run cleared with one empty 312, a run still going kept with nothing sent;
  the seam, through a real lounge and act transfer, back to rest after the last act's win
  clears the run on arriving in the lounge.
- **q362: the run's state machine** (banked answer: build official's flow). A cast pick starts
  the run in `ReadySelectCard`. Arriving in the act's scene starts the fight and moves the run to
  `ReadyEnterFight` (312, saved). A won act moves the run to its next act and to
  `ReadySelectAvatar`, or to `WaitAllFinish` past the last act with a row; the win's 312 and then
  163 follow the act's coin. The run's field 1 `won_round_count` is the rounds won, the run's
  act less one (`won_rounds`), as each won act moves the act on once; nothing more is saved, so
  a run saved mid-run before q362 reads its rounds won from its act. Leaving the act's scene in
  `WaitAllFinish` moves the run to `AllFinish` (312, saved), which the lounge's clear then drops.
  The season detail 163 (`RoleCombatScheduleDetailNotify`, the detail at 8) goes out at login
  after the run's 312, after the cast pick, after each won act, after the lounge's clear and
  after a surrender (8423 or 20463: its 20120 and the dropped run's 312, then 163), only while
  4700 is open (the gate 28867 and every Theater button share, opened by parent quest 70676's
  7067602) and a season is current; it carries the season at 1 and its end at 15, as 28867
  does. A lost act changes no run field, as before.
  Review pick: until the select-avatar and card requests are paired, 312 (and 28867's run) sends
  `READY_SELECT_CARD` and `READY_SELECT_AVATAR` as `READY_ENTER_FIGHT`, the state the client
  could already leave before q362, so its pages never wait on a request nobody answers; the run
  itself keeps and saves the state it is in.
  Agent picks: 29804 is taken from each ready state, as the select-avatar and card requests that
  move `ReadySelectAvatar` and `ReadySelectCard` on are not paired (open question 6); every won
  act counts a round, as no act is told apart as a tarot act; leaving the act ends the wait on
  all finish, as the client sends nothing for it that is paired; the run still finishes on "no
  next act row", not on the difficulty's round count (`MOOOLJHAFPJ`, unconfirmed, open question
  8); a surrender's 163 goes out with its dropped run, before the lounge entry it starts, as
  nothing else marks that entry as the end of a run. Not built: the select-avatar and card
  requests, and the rewards claim (open question 6).
  Tests: the cast pick's order and the run's state, login with and without a current season and
  with 4700 closed, the state after arriving, after a win and after the last win, the wait ended
  on leaving, the rounds won in 312 and from an older save's act, the pick states on the wire,
  163 after a win, after the lounge's clear and after a surrender, and the seam's 312
  `ALL_FINISH` on leaving the last act, then 312 `NONE` and 163 on the lounge entry. Whether the
  client shows each state as official's does: in-game.
- **Coin.** Every change sends 7853 with its reason, then 312; a change of 0 or a
  refused one sends none of them and leaves the run unmarked for the save (open question 16);
  `RETCODE_ROLE_COMBAT_COIN_EXCEED_LIMIT` (1602) and `_NOT_ENOUGH` (1603) bound it, also for a
  delta past `i64`. The act's
  `LEVEL_REWARD` is server-only (079): round 4 pays the act row's `entries` coin, 0 on a row
  without entries; `INIT` carries 0 as in round 1, sent on the cast pick since q362.
- **Settings.** 6462 stores the five personal settings and 7142 echoes them back.
- Card events, chance effects, tarot exchange, friend rental and the record handbook follow once
  their pairs are recovered; until then their requests answer a plain refusal, as 062's
  undesigned activity requests do.

### Tests

- Unit: `current_schedule` (inside, outside, the 2099 rows, the boundary second), `validate_cast`
  (each source, a duplicate, an unowned avatar, a trial id outside the row, a rental, an empty
  cast, one character from two sources; too many picks waits on the cast size column),
  `Run` state transitions and coin bounds, and each table loader against a fixture row.
- Unit, the game's seam: a won act in a `DUNGEON_ROLE_COMBAT` dungeon attaches 677, a lost or
  cancelled one does not, and the rest dungeon 156, a tower, a trial and a plain dungeon get no
  Theater detail. Round 3, every 29804 and 23111 through the registry with the game seam's plugin
  added, so a missing registration fails them: 29804 with the run's act row enters its dungeon
  and answers `SUCC`; without a row or a run, or with only another season's row, it answers `FAIL`
  and enters nothing; from inside another dungeon it answers 050's `DUNGEON_ENTER_FAIL`; from
  inside the lounge it leaves the lounge's instance, keeps the lounge's return point, and a 23111
  in the act heads back into the lounge; a 23111 outside an act answers `SUCC` and moves nothing.
  050: a dungeon entered with `enter_from` comes back to the one it left on quit, a refused one
  keeps the player on the old instance, and it needs a dungeon to stand in. `act_dungeon` refuses
  an ended season, a run past the ready states and a closed open state; `dungeon_of_act` picks
  the first row naming a dungeon in file order (not the lowest `levelId`) and ignores other
  seasons and difficulties; the resources fixture (its first row the higher `levelId`, without
  waves or entries) and load tests pin the act table's columns, its file order, its absence and
  the unknown-field error's file. Coin changes: 7853 then 312; a zero or refused
  change sends none and leaves the run unmarked.
- Unit, round 4: `Run::end_act` (a win moves on once, a loss or quit keeps the act, no act under
  way moves nothing); the save keeps the act and team, not the act under way, and reads an old
  save on act 1; `act_coin` sums the entries; after a won act `act_dungeon` names the next act's
  dungeon, after a lost one the same; a won act pays its coin as `LEVEL_REWARD` once, an act
  paying 0 sends only 312, a win with no act entered pays and attaches nothing; an accepted
  24372 team is kept in team order as cast slots and a refused one keeps the last. The game's
  seam: a 29804 entry marks the act so its won settle moves the run on; the act team fields as a
  mirror and comes back on leaving, a guest is lent as its trial and recalled, no team fields
  nothing; `rolecombat win` settles the act the player stands in as won, once, and nothing
  outside an act; the command's line parser. 050: a `DUNGEON_FORBID_MP_ACTIVITY` dungeon is
  refused with a guest in the world and entered alone.
- Unit, round 4 review: the fight starts only on arriving in the dungeon 29804 entered, a loss
  keeps it until the act is left and a retry's win pays once, a quit ends it; moving on past
  the last act row finishes the run, a finished run enters no act, and a cast pick after it
  starts a fresh run on act 1; a refused act coin keeps the act; `reset_run` drops the run and
  sends 312 once; a fight under way leaves the save bytes as they were; a team avatar without a
  cast slot fields no team. The game's seam, through a real lounge, act and lounge transfer
  (`EnterSceneReadyReq` and `SceneInitFinishReq` through the registry, so the joining hook and
  `LeftScene` run): the act team fields on arriving and is recalled on the way back; a restart
  after a lost act keeps the mirrors' guids and a won retry pays the act's coin and moves to act
  2; a logout inside the act saves no Theater mirror; `rolecombat win` pays the act's coin and
  moves the run to act 2, once, and refuses a Theater dungeon 29804 did not enter; the parser
  takes `win` and `reset`. 050: both forbid MP types are entered in co-op with
  `single_only_in_co_op` off, and refused in co-op only with it on (`MP_IN_MP_MODE`, 1118).
  041: a mirror being recalled is not saved. 017: the scrambled column reads into
  `forbid_mp_type` (unit, and the real pack's 149 to 151 and 156). Player-core: a
  `RoleCombat` grant carries reason 0 and is never saved.
- Unit, follow-up: `level_list` and `cur_level` for a new run, a run on act 3, a finished run (one
  whose act still has a row too) and rows of another season or difficulty or missing an act; a won act's 312 carries act 1 finished and act 2
  current. Golden: 312 with the act list at 10 and the current act at 14.
- Unit, overlay round: `roll_levels` picks only a weighted level whose row names a dungeon (weight
  0 never, a level without an enterable row never), rolls each weighted level over many seeds,
  and rolls nothing without roll rows or with another run's; `act_row` takes the rolled level's
  row and falls back to the first for an unrolled or vanished level; `Run::rolled_level` by act
  index; the save keeps the rolled levels and an older save has none. Through the registry: a cast
  pick on a pack whose act 1 always rolls its second level saves it, 312 lists it as act 1 and
  the current act, and `act_dungeon` names its dungeon. 017: the roll table's fixture row, its
  absence, a repeated key and an unknown field; a repeated act level.
- Unit, round 5: a valid cast pick is answered `SUCC`; a refused one with its refusal (a closed
  open state, an ended season, an unowned avatar, a run already going). Golden: 5533 with the
  retcode at 1.
- Unit, round 7: `reaction_target` reads the braced kinds and the count and refuses another
  type, a code outside 1 to 11, unbraced or empty kinds and a count of 0 or not a number;
  `act_targets` keeps the level's reaction targets once each in list order and none for a level
  without a row; `settled_targets` finishes a target at its count and takes its entry's coin,
  else its row's; `withheld_coin` sums the entries keyed by unfinished reaction targets only;
  through the harness, reactions of a target's kinds finish it, a target short of its count is
  unfinished, a reaction after the fight ended counts nothing and a rejoin starts the count
  over; the won act's 677 lists the act's targets, and the act pays a reaction target's entry
  coin only once it is finished. The game's seam: `theater_kind` for every mapped code and none
  for 0, Burned, Shatter and the Moon and Star codes; through the registry, two Swirls by the
  player's avatars finish a Swirl target of count 2 and show its row's coin, and a Melt, a Swirl
  by a second player in the world, a non-avatar Swirl and one without a player do not count.
  017: the level and target fixture rows, the target's coin included.
- Unit, round 6 (the game's seam, through the registry): 29278 after a won act entered from the
  lounge heads back into the lounge and keeps the run on the next act; in the lounge mid-season it
  moves nothing; in the lounge after the season ends, entered directly or come back from an act,
  it quits to where the lounge was entered from and keeps the run; elsewhere it moves nothing.
  feature-role-combat: `season_over` holds with no current season or another season than the
  run's, not mid-season with or without a run. Golden: 29278 empty; 677 with
  one target at 5 (10, 4 and 15).
- Unit, L34-3: `team_avatar_list` lists the own cast by guid in cast order, unused, without the
  guest, and leaves out an own avatar without a guid. Golden: 312 with one entry at 12 (its guid
  at 1, type at 4 and use count at 11).
- Golden: one per message once mapped (encode, decode, same bytes), per rust.md.
- In-game: below, recorded under FUT-11.

## Protocol mapping

The 7.2 dump names only `RoleCombatSettleInfo` (and three of its fields: `avatar_guid_list` 11,
`use_time` 12, `difficulty_id` 6) and `DungeonSettleNotify`'s 677; every other Theater message is
unnamed, so its base name is an Open Shen name in the protocol's `names.toml`, with the client
reading that backs it. Every field number is read from the 7.2 client's own parser or writer, not
from the obfuscated layouts (009). Base commands 1880 to 1888, 1898, 1907, 1910 and 1911; v72
goldens in `v72/tests/golden.rs`.

| Base | 7.2 | Fields mapped (7.2 number) | Read from |
|---|---|---|---|
| `RoleCombatDataNotify` | 312 `AHIBKDBKPHJ` | `data` 13 | parser 0x1505349B0 (tag 106) |
| `RoleCombatData` | `DEOJOFKEACJ` | `level_id` 2, `coin` 3, `avatar_list` 4, `state` 5 | parser 0x149825840 |
| `RoleCombatData` (follow-up) | `DEOJOFKEACJ` | `level_list` 10, `cur_level` 14 | parser 0x149825840 (tags 82, 114) |
| `RoleCombatLevel` | `CPDAPFOIFLG` | `level_id` 9, `is_finish` 15 | writer 0x1529A77E0 (tags 72, 120) |
| `RoleCombatCurLevel` | `KFKIELHJDHN` | `level_id` 15 | writer 0x153C2DF90 (tag 120) |
| `RoleCombatAvatar` | `DEECMIMOJKH` | `avatar_type` 1, `costume_id` 5, `avatar_level` 6, `avatar_id` 10 | parser 0x1543DAD00 |
| `RoleCombatSelectAvatarReq` | 5537 `NBDPFMMKDJG` | `pick_list` 12, `difficulty_id` 8 | writer 0x151A5AD40, codec tag 98 |
| `RoleCombatSelectAvatarRsp` | 5533 `MGFNENECEBL` | `retcode` 1 | parser 0x149278EB0 (tag 8), handler 0x149D75CD0 |
| `RoleCombatAvatarPick` | `PBKHIJDDBKM` | oneof `detail`: `trial_config_id` 2, `avatar_id` 5, `rent_avatar_id` 11 (v72 writes them as plain fields, as the generator does) | writer 0x15283D560 |
| `RoleCombatCoinChangeNotify` | 7853 `BKEFDMBIKBO` | `reason` 2, `coin` 12 | handler 0x149D787A0, tags 16 and 96 |
| `RoleCombatCoinChangeReason` | `MNMDKGBEEKN` | values 1 to 7 (base adds `NONE` 0) | the 7.2 enum |
| `RoleCombatSetFightTeamReq`, `Rsp` | 24372 `HMLLDLCDGJD`, 1375 `OBBOGNIJBJO` | `avatar_id_list` 7 (packed), `retcode` 8 | sender 0x149D84DC0, handler 0x149D77D80 |
| `RoleCombatStartFightReq`, `Rsp` | 29804 `CFJFJDNGOPM`, 3556 `IEDLDMJPHEB` | empty, `retcode` 4 | sender 0x149D7E510, handler 0x149D78970 |
| `RoleCombatQuitStageReq`, `Rsp` | 23111 `MGLLAGMIJAD`, 21673 `ODJEFJCNHKD` | empty, `retcode` 11 | sender 0x149D85350, handler 0x149D819D0 |
| `RoleCombatSettleInfo` | `LNHPNLGHINM` (`DungeonSettleNotify` 677) | `act_result` 2, `difficulty_id` 6, `coin_num` 7, `use_time` 12 | parser 0x14B6AB530 |
| `RoleCombatActResult` | `DNEGNBJNIHA` | `difficulty_id` 7 | parser 0x148C370F0 (tag 56) |
| `RoleCombatState`, `RoleCombatAvatarType` | `EJADLDCFKHO`, `JOCFDGNABEJ` | values 0 to 5, 0 to 3 | the 7.2 enums |
| `RoleCombatBackToRestReq` (round 6) | 29278 `IAPLLHEHEDD` | empty | cmd id getter 0x15219EB90, sender 0x149D828D0 |
| `RoleCombatSettleInfo` (round 6) | `LNHPNLGHINM` | `target_list` 5 | parser 0x14B6AB530 (tag 42) |
| `RoleCombatLevelTarget` (round 6) | `MJKCKLKJGOD` | `coin` 4, `target_id` 10, `is_finish` 15 | writer 0x15252E0E0 (tags 32, 80, 120) |
| `RoleCombatOpenPageReq`, `Rsp` (enter page) | 26752 `APIGMAFAIEL`, 28867 `MKGEEABCKKJ` | `flag` 1, `retcode` 12, `data` 15 | writer 0x148CDE720 (tag 8), parser 0x14795C400 (tags 96, 122) |
| `RoleCombatOpenPageRsp.combat_detail`, `RoleCombatScheduleDetail` (L29-3) | 28867 at 11, `JAPEBHGGEMD` | `schedule_id` 1, `end_time` 15 | parser 0x14795C400 (tag 90), parser 0x14C002D00 (tags 8, 120) |
| `RoleCombatTrialAvatarPreviewReq`, `Rsp` (L30-1) | 29957 `NDALLKBJNAK`, 25789 `LGMCKNIPBMH` | `flag` 15, `retcode` 12, `avatar_info_list` 3 | cmd id getters 0x1495D3730 and 0x14B674E00, parser 0x14B674CB0 (tags 96, 26), a 7.2 client's `78 01` |
| `RoleCombatGetRentCountReq`, `Rsp` (L30-1) | 21938 `FACJNDGEOLE`, 3785 `EBONLPEGDNB` | empty, `rent_count` 10, `retcode` 14 | cmd id getters 0x15377D7F0 and 0x152A69400, parser 0x152A69420 (tags 80, 112) |

Mapped 12-03-2026 from "The select and claim requests" (base commands 2028 to 2048, a golden
each); the cast pick already holds `RoleCombatSelectAvatarReq`.

| Base | 7.2 cmd, type | Fields (7.2 number) |
|---|---|---|
| `RoleCombatSelectRewardAvatarReq`, `Rsp` | 666 `DKIPDHGGDBG`, 23922 `PEJBBHFHJOG` | `index` 12; `avatar_guid` 10 (uint64), `retcode` 14 |
| `RoleCombatRefreshRewardAvatarReq`, `Rsp` (likely pair) | 614 `LLDKAHBMNEM`, 8572 `HJLODKMIAIJ` | empty; `retcode` 14 |
| `RoleCombatSelectEventReq`, `Rsp` | 25191 `ECBLAJNNLOP`, 29439 `IJANIHDMFAJ` | `flag` 10 (meaning open); `retcode` 11 |
| `RoleCombatEventDetailReq`, `Rsp` | 6253 `HDFGCLBLINA`, 26084 `IGGJACEAIJH` | `param` 1, `index` 11; `retcode` 1 |
| `RoleCombatSelectCardReq`, `Rsp` | 26711 `NEHJNLHLONM`, 1524 `KFLALPNHNOJ` | `index` 2; `card` 4, `retcode` 6 |
| `RoleCombatCardNotify` | 29415 `KELMEPMAOPG` | `card` 12 |
| `RoleCombatCard` | `BACBOCKIJAI` | `kind` 8; unmapped: 1 []uint32, 3 uint32, 6 bool, 7 uint64, 10 uint64, 11 bool, 12 uint32 |
| `RoleCombatRedrawCardReq`, `Rsp` | 3156 `NPKBKDFGLDC`, 7019 `HFMADOMKMEM` | empty; `retcode` 1 |
| `RoleCombatSkipCardReq`, `Rsp` (likely pair) | 22557 `PJAIKLPOIBD`, 29717 `OGMOCLALEHB` | empty; `retcode` 11 |
| `RoleCombatTakeStarRewardReq`, `Rsp` | 29629 `KCGKBGLGPJJ`, 300 `OCNLCOOICGL` | `id_list` 10; `retcode` 5, `taken_id_list` 6; unmapped: 12 []uint32 |
| `RoleCombatTakeRewardReq`, `Rsp` | 5824 `BMIDFHLCLOF`, 7148 `AMLBKINONLL` | `id_list` 12, `extra_id_list` 6; `retcode` 2; unmapped: 3, 5, 11 and 14 []uint32 |
| `RoleCombatTakeOneOffRewardReq`, `Rsp` | 26127 `FIOGJPDMEJC`, 9870 `JCHNEKGOGIN` | `id_list` 7, `extra_id_list` 15 (the same 7.2 fields as 5824's); `retcode` 12; unmapped: 3, 4, 8 and 14 []uint32 |
| `RoleCombatData` (L31-2) | `DEOJOFKEACJ` | `cur_round` 7 | parser 0x149825840 (tag 56), apply 0x149D7F5A0 |
| `RoleCombatData` (q362) | `DEOJOFKEACJ` | `won_round_count` 1 | parser 0x149825840, apply 0x149D7F5A0 (open question 4) |
| `RoleCombatScheduleDetailNotify` (q362) | 163 `GDCFHAKONGE` | `combat_detail` 8 (`JAPEBHGGEMD`) | the maintainer-supplied 7.2 version dump |
| `RoleCombatData`, `RoleCombatTeamAvatar` (L34-3) | `DEOJOFKEACJ` at 12, `FOLABPBHIHN` | `team_avatar_list` 12; `avatar_guid` 1, `avatar_type` 4, `use_time` 11 | apply 0x149D7F5A0 (instance 0x38), filter 0x14EF20D20 |

Left unmapped, since nothing built sends them: the run's fields 1, 6, 8, 9, 11, 13, 15, 446 and
555, the act's 5 to 8 and 11, the current act's 5 and its entries at 13 (the same
`RoleCombatLevelTarget`, read through a static codec whose tag was not read), the target's bool
at 7, the cast entry's uint32 at 9, the pick's bool at 4, 7853's field 11, the settle info's 3,
4, 9, 11, 13, 14 and 15, the rest of the act result, and the season detail's other fields (open
question 30). The parser of `DEOJOFKEACJ` confirms
every field number of the layout table
above.

The run's field 1 is not the season: the apply checks a larger value with a lookup (0x152163B70)
that asks whether it is one of the current schedule's difficulty ids, which reads as field 1
being bounded by the difficulty ids. Official's 312 after a won act carries it one higher
(open question 9), and the End Challenge dialog reads it as the performances completed, which
reads as the rounds won. Mapped as `won_round_count` and sent as the rounds won (q362); the two
readings stay open (open question 4).

## Server-only data

Which opponents stand where in an act, its stage and its strength are only on the official
server (`079#imaginarium-theater-acts-and-scenes`). The pack infers them for every season and
difficulty in `Server/RoleCombatLevelFight.json` and `Server/RoleCombatRound.json`; a pack without
them enters no act. Levels, coin and rewards are the client's tables.

## In-game checks

Recorded unticked under FUT-11 in `docs/CATALOGUE.md`: the page opening on the current season
with the empty run of the login burst, the cast pick starting a run that 312 carries, an act
settling with the Theater's result screen, and from round 2: exiting a run through the stage
quit with no act result page, losing an act with no 677, entering act 1 (the team accepted, then
the refused start fight) and finishing act 1 with the result screen showing the coin. From round
3: entering act 1 from the lounge enters its dungeon on a pack whose `Server/RoleCombatAct.json`
has the act, the stage quit takes the player back into the lounge, and the finish, quit and loss
checks need such a pack. From round 4: the act team fielded as mirrors and guests and the own
team back in the lounge, `rolecombat win` paying the act's coin and the next 29804 (after the
stage quit back to the lounge) entering act 2, a lost act entered again, and a co-op host refused
at the lounge with `single_only_in_co_op` on. From the round 4 review: the last act's win
finishing the run and a new cast pick starting at act 1, `rolecombat reset`, a relog inside an
act leaving no copy in the character list, and a die retry keeping the copies. From the
follow-up: the Theater page showing act 2 as the current act after winning act 1. From round 5:
the cast pick check expects 5533 `SUCC` after 312 and the team confirm page moving on, and a
refused pick's popup. From the overlay round (blocked: server data,
`079#imaginarium-theater-acts-and-scenes`): on a pack carrying `Server/RoleCombatActRoll.json`
rows for the season, the page shows each act's rolled level after the cast pick and the act
entered is that level's.
refused pick's popup. From round 6: the act end page's back to rest (and its countdown) taking the
player from a won act back into the lounge. From the entry path round: in the lounge with the
book spawned by hand (its group is missing, 079), touching it opens the enter page on 28867's
`SUCC`, and a closed open state or a day outside every season shows the refusal. The Events
entry gets no check yet: it needs 163 (open question 30). From the lounge's back to rest (q333
assumed): a 29278 sent by trace while standing in the lounge after the season ends (time shift)
lands the player at the Theater's entrance; the client's own season end cannot send it without
163. From L30-1: on the enter page, Performance Prep opens the prep page on 25789, Supporting
Cast opens the support page on 3785, and the close, Reward Preview and Season Rules still work
after either.

From round 7 (QST-240, recorded there): in an act whose level has a reaction target, trigger the
target's reaction its count of times and win the act; the act end page shows the target done.
Losing the act after reaching the count and winning the retry with fewer reactions shows it not
done, as the retry's rejoin starts the count over.

From L31-2: after the cast pick the event page reads "Currently battling in Act 1", lists act 1's
opponents on a pack whose `Server/RoleCombatAct.json` has the run's act 1, and after a won act
reads act 2.

From q362 (waiting: build, the select-avatar and card requests recovered 12-03-2026 but not mapped or handled): the cast pick sends 7853
`INIT`, 312 in `READY_ENTER_FIGHT` (the run's `READY_SELECT_CARD`, sent so until its request is
paired) and 163; arriving in an act sends 312 in `READY_ENTER_FIGHT`; a won act sends 312 in
`READY_ENTER_FIGHT` (the run's `READY_SELECT_AVATAR`) with field 1 one higher, then 163; the last
act's win sends `WAIT_ALL_FINISH` and leaving the act `ALL_FINISH`; 163 at login lists the
Events entry, and none goes out while 4700 is closed.

## Open questions

1. Answered (orchestrator assumption, q263): Open Shen names chosen from the client module's
   handler and sender semantics, recorded in the protocol's `names.toml` with their evidence.
2. Which reply answers which request: the 44 requests and 57 handlers do not pair by cmd id, and
   the client's send path takes no reply type. Paired in round 2 by the page code around each
   send: 24372 and 1375, 29804 and 3556, 23111 and 21673. Answered (round 5): 5537 is answered
   by 5533, read from the team confirm page's notify (see "The client module"). The page's
   request lock is no evidence on its own: one lock type is cleared by 11 Theater replies.
   Round 6: the act end page's requests are named by its buttons (see "Act end page buttons");
   29278 needs no reply (its senders set no lock), and the replies to 20463, 4559, 4666, 25643,
   614, 666 and 27539 are still unpaired. 7303's notify is `RoleCombatBackTrackPreview` (1796),
   which makes it the likely answer to 27539, and 20120 the likely answer to 20463 (question 10).
   Answered in part (12-03-2026, static, see "The select and claim requests"): 666 and 23922
   (reward avatar pick), 25191 and 29439 (event select), 6253 and 26084 (event detail), 26711
   and 1524 (card pick), 3156 and 7019 (draw again), 29629 and 300, 5824 and 7148, 26127 and
   9870 (the three reward claims) pair through the event page's flow stages, the pages' own
   locks, the notifies each reply posts and the taken lists each tab tests; 614 and 8572, 22557
   and 29717 are likely pairs. Still unpaired: 4559, 4666, 25643 and 27539.
3. Assumed (q264): at login and on every run change. Whether official also sends it on opening
   the page is still open.
4. The meaning of `DEOJOFKEACJ` fields 1, 7, 8, 15, 446 and 555. Field 1 has two readings:
   the apply's lookup reads as a difficulty id of the current schedule (see "Protocol mapping"),
   while official's 312 raises it by one per won act and the End Challenge dialog reads it as
   the performances completed, both the rounds won. The build follows the rounds won (q362, the
   run's act less one); which reading holds, and what the lookup tests, is open. Round 5: the apply stores 1 at 0x210, 8 at 0x1F0, 446 at 0x1E8 and 2 at 0x1F4.
   Their getters (0x149D838C0, 0x149D82450, 0x149D7D760, 0x149D838F0) have no native caller,
   but IL2CPP inlines getters, so the module's methods and the Theater pages' code were searched
   for direct reads of the offsets (the whole binary was not). 1 is read only by the apply's own
   new-value compare, which runs once field 7 is non-zero. 8 is shown as a number by a page
   while the run state is 1, hidden at 0 (0x14BD74040). 446 is shown as a number by another,
   its widget hidden at 0 (0x149A50610). 2 is read by seven page functions; two of them
   (0x149A4DF30, 0x149A515A0) match it against the ids of the act list's entries (0x148ED5F00)
   when the module's byte at 0x1FB is set. So native code shows 8 and 446 and keys on 2, but
   does not name what they count. Live trace wanted: with a run going, trace those four getters
   (`KNHOHKIKNEC.IMMOCMJPAPK`, `CAPNMGCJLJC`, `KMNLNFEKIHA`, `KPCJPPEEEGM`, `stack` 8) and
   open the Theater page, the team page and the act end page; each call's stack names a script
   that reads the field (the inlined reads above never call them). Round 6: 555 is stored at the
   module's 0x1FB (0x149D8045A) and switches the act end page's away-stage button from 29278 to
   4666; what sets it on official is not on the client. The apply also skips its "new" compares
   while the module's byte at 0x39 is set, the byte 4666's sender sets (0x149D81910).
   Answered for 7 and 2 (L31-2, static): the event page shows 7 as the act it is battling in and
   builds the act's opponents from the level 2 names (see "The event page after the cast pick"),
   so 7 is the current round and 2 the current act's level; both are filled. The End Challenge
   dialog reads 1 (its text while 1 is 0: "You have not completed any performances", another
   text formatting 1 otherwise), which fits 1 being the highest difficulty performed; 1, 8 and
   446 stay unset. 1 counts the rounds won in the run (one per won act, a tarot act not
   counted, 0 before the first win); unmapped, so still unsent. Built on the assumed answer (q362): mapped as
   `won_round_count` and sent; every won act counts, as no act is told apart as a tarot act.
5. Answered (12-05, client): the prop is not the run's coin. q265 had it mirror the run; the 7.2
   client keeps the run's coin from 312 and 7853 only (see "Coin") and reads 10053 as the count
   of item 206, the pose shop coin, so the run no longer writes it and 055 holds 206 on it.
6. The run state right after a cast pick, and what moves it between `ReadySelectCard` and
   `ReadyEnterFight`. Agent pick for round 1: `ReadyEnterFight`, since the client's
   `DungeonSettleNotify` handler (0x149D70290) treats `READY_ENTER_FIGHT` as the state a fight
   runs in; the in-game cast pick check confirms or refutes it. Round 5: the run state's getter
   (`OINLJDOPNDO`, 0x149D80F70) has no native caller, but native code reads the state (instance
   0x1B4) inlined: against `NONE` (0x149D70E08, 0x149D77B3C, 0x149D80468), against 3 in the
   settle handler (0x149D704E5) and against 1 on the page that shows field 8 (0x14BD741A0). No
   read found in the module's or the Theater pages' code tests 2, so the state after a pick is
   not settled statically; server-only data of a run's 312 after a pick and after a won
   act settles 6 and 9. Round 6: the read against 3 at 0x149D704E5 is in the module's
   `OnNotify` (0x149D70290) on `LevelLoadFinish`, not a settle handler: when the module's check
   of the loaded scene's id (0x149D70F90) fails, a state other than `READY_ENTER_FIGHT` sets the
   module's byte at 0x1FA, read nowhere this round. Static reads leave 6 where it was. Live trace
   wanted: with a run going, hook `KNHOHKIKNEC.BGJDLDDMKOK` (the apply, 0x149D7F5A0) with `stack` 2 and log its argument's
   field 5 (`DEOJOFKEACJ` instance offset 0x6C) on an official server's 312 after a cast pick,
   after a won act, after a lost act and after the last act; the four values settle 6 and 9.
   Official answers the cast pick with a 7853 `INIT` coin (its amount differs between runs of
   one difficulty; the rule is server data), then 312 in `READY_SELECT_CARD` with the cast. Not
   built: from that
   state the client's card and cast requests (unmapped) move the run on, and the L31-2 flow
   works on `READY_ENTER_FIGHT`. Built on the assumed answer (q362): a cast pick starts the run
   in `READY_SELECT_CARD` after 7853 `INIT`, and arriving in an act moves it to
   `READY_ENTER_FIGHT`. Agent pick: 29804 is taken from every ready state until the requests are
   paired. Review pick: until then 312 sends `READY_SELECT_CARD` and `READY_SELECT_AVATAR` as
   `READY_ENTER_FIGHT`, the state the L31-2 flow could leave, so no Theater page waits on an
   unpaired request while the run keeps the state it is in (see "q362: the run's state
   machine"). Static pairing, unproven: the
   card reply is 1524 with its notify 29415; 1421's list at 3 carries the same field token as
   the season detail's 14 and 8467's 14, so 1421 and 8467 are the likely rewards claim pair;
   3438's field shares its token with the detail's 1483. The select-avatar and card requests
   stay unpaired, so neither is built, nor the claim (its reward rows are not read).
   Answered for the requests (12-03-2026, static, see "The select and claim requests"): from
   `READY_SELECT_AVATAR` the act end page sends 666 (the picked index of the run's
   `avatar_guid_list`, answered by 23922) or skips the pick; from `READY_SELECT_CARD` the event
   page runs event select (25191, 29439), event detail (6253, 26084) and the card pick (26711,
   1524, or draw again 3156 and 7019). 1421 is the help perform page's, not a claim; the claims
   are 29629, 5824 and 26127. Which state each answer moves the run to stays server behaviour
   the client does not hold (question 9), and every one of these requests waits on its reply.
   Built 12-03-2026 (see "Between acts and the reward claims"): each is answered and none moves
   the run.
7. Answered (q266): a new crate, `crates/open-shen-feature-role-combat`.
8. The cast size per difficulty: `RoleCombatDifficulty`'s `NHPLFGCGNEI` (4, 8, 12, 16, 22) reads as
   the cast count, `MOOOLJHAFPJ` (3, 6, 8, 10) as the act count; neither is confirmed from the
   client, so round 1 bounds a pick only by its sources.
9. What an act's end does to the run: the state it moves to, the current act, and whether a lost
   act ends the run. Round 2 leaves the run unchanged after a settle. Answered in part (round 4
   task, official): a won act's settle moves the run's current act on by one. Still open: the
   state after a won act or the last one (round 4 keeps `ReadyEnterFight`), whether a lost act
   ends the run (round 4 keeps the run on the act, entered again), and what ends a run past its
   last act. Assumed (orchestrator, round 4 review): winning the last act with a row finishes the
   run (`AllFinish`, saved), 29804 then answers `FAIL` (official's answer for a finished run is
   not recovered), and a cast pick in the same season starts a fresh run on act 1. The state
   after an ordinary won act is still open. Round 6: 25787's notify is `RoleCombatAllFinish`
   (1817), so official tells the client a run is over with 25787; nothing in the module listens
   to 1817, and whether a lost act sends it is not on the client. Which of the act end page's
   buttons show after a loss is decided in page code not read here. Official: entering an
   act's scene sends 312 in `READY_ENTER_FIGHT` with that act's level at 2
   (the level is picked at the entry, not at the cast pick); a won act sends 7853
   `LEVEL_REWARD` (or `TAROT_LEVEL_REWARD` for a tarot act), 312 in `READY_SELECT_AVATAR` with
   field 1 one higher (a tarot act leaves it), then the settle; then a 312 in
   `READY_SELECT_CARD` with one cast entry fewer. A lost act settles failed with 677 and changes
   no run field; the same act is entered again. After the last round (field 1 reaching the
   difficulty's round count, `RoleCombatDifficulty`'s `MOOOLJHAFPJ`: 10 at 129) the win's 312
   is `WAIT_ALL_FINISH`, then `ALL_FINISH`; on the next lounge entry the run is
   cleared (312 `NONE`). Leaving the lounge settles it failed with 677 and its bool at 14 set.
   Built: the lost act (already so). Built on the assumed answer (q362): a won act's 312 in
   `READY_SELECT_AVATAR` with field 1 one higher, then 163; past the last act with a row the
   win's 312 is `WAIT_ALL_FINISH`, and leaving the act's scene moves it to `ALL_FINISH` (agent
   pick: what official ends the wait on is not on the client), which the lounge entry clears.
   Agent pick: the run still ends on "no next act row" rather than the difficulty's round count,
   which stays unconfirmed (open question 8). Not built: the cast and card requests.
10. The give-up request: the surrender page shows 20120, but no sender of its request was found.
    Round 2 builds no give-up; the stage quit (23111) is the only way out of an act, and from
    round 3 the server takes the player out on it. Round 5: matched by the pool handle each
    sender allocates, the act end page (`ANAIFNODCHN`) sends 20463 from 0x14BD73CF0 (the sender
    is 0x149D83C20), 4559 from 0x14BD73D70, 4666 from 0x14BD76100, 666 from 0x14BD75D80, 25643
    from 0x14BD79BF0 and 614 from 0x14BD7B5D0; 27539 is sent from a table helper (0x152162150),
    not a page. 20120's handler (0x149D78030) clears the Theater's shared request lock, sets
    the summary's pending flag, keeps its field 8 list, counts the acts with `is_finish` and
    lists the indices of the acts with the bool at 11. 20463 ("check end") is the likely
    request for it, but a shared lock pairs nothing. Live trace wanted: hook
    `KNHOHKIKNEC.IFLDAKKOCDG` (0x149D83C20) and `ANAIFNODCHN.LFOBIEPNOGG` (0x14BD73CF0) with
    `stack` 4 and press the act end page's give-up button; the hook that fires names the
    request. Round 6: 20463 is `btnCheckEnd`'s, the act end page's "check end" button (the view's
    getter names it), and the summary 20120 carries opens only on a level load into the lounge
    after it (see "Stage quit"), which fits 20463 ending the run, 20120 answering it and the
    server then moving the player into the lounge, not to the big world, where the summary would
    never show. That is still a reading: a shared lock pairs nothing, and whether official sends
    20120 for any other end of a run is not on the client. The trace above stays wanted, now with
    `KNHOHKIKNEC.HKNFLAGFAPN` (20120's handler, 0x149D78030) hooked too: press check end on an
    official server and see whether 20120 follows 20463 and whether the lounge loads next.
    L31-2 (static, and the client's own send in the server log): the event page's End
    Challenge confirm sends the empty 8423 (`KNHOHKIKNEC.GOMKILOMEDP`, 0x149D768A0), the
    give-up a run in progress has; its reply and what follows are open question 35. Button
    review (static): the lock pairs 20120 with 20463, not 8423: check end sets the shared lock
    before sending 20463, 8423's sender takes none, and 20120's handler frees it (see "The lock
    pairs 20120 with 20463"). Built: 20463 answered as 8423 is, so 20120 always frees the lock.
11. Answered (round 3 task): which dungeon (149 to 151) each act enters is loaded from
    `Server/RoleCombatAct.json` when present. 7853's field 11: the 7.2 handler (0x149D787A0)
    never reads it, so the client holds nothing to recover; it stays unset (round 5).
12. The season reset while online: round 1 drops a stale run at login; nothing in the client
    shows a push at the schedule boundary, so round 2 keeps that.
13. Assumed (orchestrator, round 2 review): the act settle takes the dungeon's outcome. Only a
    `Success` attaches 677 and pays the act's coin; a `Fail` attaches nothing, and a `Cancel` (a
    stage quit, a scene teardown) attaches nothing, so a quit never opens the act result page.
14. Assumed (orchestrator, round 2 review): a cast pick naming one character twice from two
    sources (an own avatar and a trial guest lending it, or two guests lending it) is refused with
    the repeat retcode, `FAIL`, so a fight team's bare avatar ids stay unambiguous.
15. Assumed (orchestrator, round 2 review): 23111 without a run answers `SUCC`, as with one; a
    `FAIL` only adds an error popup and the run is kept as before. Round 3 found that the client
    does not quit the dungeon itself after 21673 (it finishes the interaction that sent 23111),
    so the seam quits the act's dungeon on 23111 (orchestrator decision, round 3 review).
16. Assumed (orchestrator, round 2 review): a coin change of 0 or a refused one leaves no change
    marker on the run (no save part write), and the sum is checked, so a delta past `i64` is
    refused by its sign rather than wrapping.
17. Assumed (orchestrator, round 3 review): a 29804 from inside the lounge leaves the lounge and
    enters the act, and an act started there returns to the lounge on every quit; started
    anywhere else, it returns where the player stood. Nothing in the 7.2 Theater module enters
    the lounge itself after an act (it builds no `PlayerEnterDungeonReq`); its act end page's
    "back to rest" button sends a Theater request of its own (666 or 29278, open question 2),
    not built. A relog inside an act lands at the lounge's entrance in scene 1004, where a relog
    inside the lounge lands, since no instance outlives the session.

18. Agent pick (round 4): the refusal retcode of a `DUNGEON_FORBID_MP_ACTIVITY` dungeon in co-op
    is `MP_IN_MP_MODE`; the 7.2 client's own retcode for it, if any, is not recovered.
19. Agent pick (round 4): the grant reason of a Theater guest's trial is 0 and its mirrors carry
    an Open Shen snapshot tag; the 7.2 values are not recovered. Follow-up: 3.4 keeps
    `AvatarSnapshotType` in its server-only schema and the 7.2 client has no such enum, so the
    mirror's value cannot be recovered from the client; the tag stays.
20. Agent pick (round 4 review): with `single_only_in_co_op` on, a `DUNGEON_FORBID_MP_PLOT`
    dungeon in co-op is refused with `DUNGEON_CANNOT_ENTER_PLOT_IN_MP` (1118), the retcode
    official gives plot dungeons; the 7.2 client's own retcode is not recovered.
21. Assumed (orchestrator, round 4 review): a lost act keeps its fight under way until the
    player leaves the act's scene, so a die retry or restart in the same instance that wins pays
    and moves the run once. Whether the 7.2 Theater offers a retry inside an act is not
    confirmed (dungeons 149 to 151 carry no `forbiddenRestart`).
22. Assumed (orchestrator, round 4 review): a won act whose coin the limit refuses pays nothing,
    attaches no 677 and keeps the run on the act, with a warning; the act can be won again.
23. Assumed (orchestrator, round 4 review): the act's mirrors are recalled in a
    `PlayerPhase::Leaving` hook and a mirror being removed is not saved, rather than leaving
    the Theater's snapshot tag out of the save, as official mist trial recalls on leaving the
    scene before a logout's save.
24. Agent pick (follow-up): 312 lists every act of the run with a row from the cast pick on,
    rather than only the acts reached. Nothing static settles it: the client's new act flag is
    skipped while the run's field 7 is 0, which Open Shen did not send before L31-2, so it is no
    evidence either way. Server-only data of a run's 312 settles it. Official lists only the tarot
    acts at 10, each added when the run reaches it; the regular acts show only as the level at
    2. Not rebuilt yet.
25. Open (follow-up): the act's bool at 11 is left unset. The apply counts the acts with it set,
    not those with `is_finish`, into the module's cleared count, so with it unset that count
    stays 0 however many acts are won. Setting it on a finished act would make that count follow
    the won acts, if 11 means "cleared"; what it means is not recovered, and server-only data of a
    run's 312 after a won act settles it. The FUT-11 act 2 check is where it shows. Round 5:
    that count (the module's 0x1EC, the acts with 11 plus the run's list at 15) is written by the
    apply and read nowhere in native code, and 20120's summary keeps 11 apart from `is_finish`
    (it counts the finished acts and lists the indices of the acts with 11). So 11 is not
    "finished" and leaving it unset hides no cleared act; it stays unset (backlog q308).
26. Open (follow-up): the run's `level_id` at 2 stays 0 while the current act at 14 names the
    act's level. If 2 is the current act's level, a page keyed on it disagrees with 14 today, and
    setting it to `cur_level`'s `level_id` would fix that; if it is something else, setting it
    would break that. Server-only data of a run's 312 settles it. Round 5: the apply stores it at
    0x1F4; its getter (0x149D838F0) has no native caller, but page code reads the field inlined
    (see 4), and two pages look it up as an id among the act list's entries (0x148ED5F00). That
    fits "the current act's level", but the entry's id (instance 0x24) is not tied to an act
    field yet, so it is unproven (backlog q308). Stays unset. Answered (L31-2, static): the act
    entry's 0x24 carries `level_id`'s obfuscated name, the event page builds the act's opponents
    from a table lookup keyed by 2 (0x147612260), and its act number counts the act list up to
    the act whose level is 2. So 2 is the current act's level; every 312 now carries
    `cur_level`'s level there.
27. Round 5 (QST-240): the act targets' params, from the 7.2 text map of each
    `TRIGGER_ELEMENT_REACTION` row's description: param 0 is a set of reaction kinds in braces
    (1 Swirl, 2 Crystallize, 3 Overloaded, 4 Vaporize, 5 Melt, 6 Burning, 7 Electro-Charged,
    8 Superconduct, 9 Catalyze, 10 Frozen, 11 Bloom, Burgeon or Hyperbloom; `{1,3,10}` is any of
    them) and param 1 the count. Who counts: not settled. The target table's lookup
    (`OCGBNMMDPEI.DIELFCLGHPF`, 0x1533FDF20) has no native caller, but a Theater page inlines it
    (0x14BD76370, same table): it shows a target's text with its params, then looks the target
    id up in a list the page holds (instance 0x250), whose entries carry the id at 0x18, a number
    at 0x1C and two flags at 0x20 and 0x21; with no entry it falls back to the row's own flag and
    value. Where that list comes from is not traced, and no 7.2 message carries the target type
    enum (`MKKPIGMAKGA`). How a target's progress reaches the client is not recovered: no
    Theater message names a target. The act's `[]uint32` at 6 is the likely carrier and
    unproven. Not built. Answered (round 6, static): the page's list at 0x250 is the act settle
    info (`LNHPNLGHINM`, the page's field at 0x250), and the entries it walks are that info's
    list at 5 (`MJKCKLKJGOD`): a target is reported by its id at 10, finished at 15, a coin at 4
    shown beside it and a bool at 7 that swaps the coin for a fixed text. The current act's list
    at 13 has the same entries. Only completion reaches the client, never the count, so the
    server counts the reactions and sets `is_finish`; which client event lets it count one is
    the open part (061's `ELEMENT_REACTION`). Mapped as `RoleCombatSettleInfo.target_list`.
    Answered (round 7, static): the client's ability meta `AbilityMetaTriggerElementReaction`
    (one sender, 0x14D63DA10, behind the generic reaction path 0x14D6461A0 with no Theater gate)
    carries every reaction's `ElementReactionType` at 11, which 043 already decodes into
    `ElementReactionTriggered`; the server counts those of the player's avatars during the act
    and fills 677's list (see "Round 7: reaction targets"). The Moon and Star codes are open
    question 33.
28. Open (round 6 review): where a 29278 from the lounge takes the player. The season end
    (0x149D81A80, notify 1808) sends it from the lounge after a dialog or a timer and the client
    then expects to be moved, but official 3.4 has no Theater, so there is no lounge quit to
    copy. Leaving the lounge through 050's `quit` would return the player to the Theater's
    entrance in scene 1004, where they entered it; whether official does that, or keeps the
    player in the lounge for the next season, is not on the client. Answered (q333 assumed): the
    lounge's 29278 quits it through 050's `quit`, as leaving it normally, back to the entrance.
    Server-only data of a season end while standing in the lounge would confirm it. It quits only
    once the season is over (no current season, or the run's season is no longer current): the
    client's season end runs only from the detail apply, and Open Shen sends no detail (11 or
    163), so it cannot fire here, while late duplicates still reach the lounge (the act end page's
    button and its countdown each send one, and 11 other senders are unclassified).
29. Open (entry path): what 26752's bool means. Its one sender always sets it, so the client
    gives no second value to compare; the design ignores it.
30. Open (entry path): what the season detail's fields hold, above all 1 (likely the season) and
    963 (a time the Events entry is listed for 7 days after; the season's opening is the likely
    reading), and when official sends 163. Answered for 15 (L29-3, static): the season's end in
    unix seconds, which the enter page counts down to ("The enter page's time remaining"); 28867
    now carries 1 and 15. Without 163 no player sees the entry, and with an
    empty detail a player past parent quest 70676 would not either. Official sends 163 at
    login, after the cast pick, after each won act and the last one, and on the
    lounge entry after a run. Built on the assumed answer (q362): 163
    (`RoleCombatScheduleDetailNotify`, the detail at 8) at each of those moments and after a
    surrender, while 4700 is open and a season is current, carrying 1 and 15 as 28867 does; its
    other fields stay unset until server-only data of an official 163 settles them.
31. Open (entry path): what the Events sub page's goto button runs. Its handlers bind through
    delegates whose targets are filled at run time. Live trace wanted: hook `OCNPGOPEEKC`'s
    `HFFPFDFELOJ`, `DPOMGAONAPG`, `PEHIGEANNNJ`, `NMGFAGGJGAE`, `GKAFGGMLNJB` and `IEEBOHKKCDJ`
    (0x14E8ECD70, 0x14E8ECE50, 0x14E8ECEA0, 0x14E8EE970, 0x14E8EE9D0, 0x14E8EC850) with `stack`
    4, open the Theater's Events entry (listed only once 163 is sent) and press goto; the hook
    that fires, and what it calls, names it.
32. Agent pick (entry path): 26752 is refused with `OPEN_STATE_NOT_OPEN` while 4700 is closed and
    `ROLE_COMBAT_SCHEDULE_NOT_MEET` without a current season, as the cast pick; official's checks
    are not recovered. Built in the enter page round; a refusal carries no run. L30-1: 29957 and
    21938 answer the same refusals; the client frees its request lock on any answer.
33. Open (L30-1): which avatars 25789's `avatar_info_list` holds and what its map<uint32, float>
    at 6 maps. The client keeps the list as the prep page's trial avatars (module 0xC8) and the
    7.1 notify it posts is `RoleCombatTrialAvatarPreview`, so the season's trial guests
    (`RoleCombatAvatarConfig`'s trial ids) are the likely reading, unproven. Agent pick (L30-1
    review): 25789 lists them, each built as the act would lend it, since an empty list could
    leave the prep page without guests to pick. Live trace wanted: with Performance Prep answered, open the prep page and note
    where it shows trial guests and whether it reads module 0xC8 (hook `KNHOHKIKNEC`'s handler
    0x149D7ACD0 with `stack` 4 on an official server's 25789).
34. Open (L30-1): what sets the module's 0x1A4, which lets the review button send 7683 (answered
    by 24383), what the rent count on 3785 counts, and the replies to the prep page's 2740 and the
    support page's own requests. 3785 carries 0 while no rental exists. 2740 needs no answer for
    the page to work (no lock, the page opens and refreshes before any reply); 6617 is its likely
    reply by shape, unproven (see "2740" under the enter page's buttons).
    are not recovered. Built in the enter page round; a refusal carries no run.
33. Open (round 7, QST-240): whether the 7.2 Moon reactions (`MOON_SHOCK` 40, `MOON_OVERGROW` 41,
    `MOON_CRYSTALLIZE_WATER` 42) count toward the Electro-Charged, Bloom and Crystallize targets,
    and the Star ones (44, 45, 47, 48) toward Superconduct and Swirl. The target text names only
    the 3.4 reactions and no client code reads the codes, so they count toward none. Server-only
    data of an act whose reaction target finished, with the 7.2 reaction metas of the act, settles
    it. The `SWIRL_*_ACCUMULATE` codes (21 to 24) count toward nothing either: the Theater ability's
    reaction mixin does not list them, and whether a player's Swirl ever reports one is untested.
34. Agent pick (round 7, QST-240): a reaction target's count starts over on every arrival in the
    act, a restart's rejoin included, as a retry is a fresh attempt; 677's target list carries
    only the reaction targets the server counts, so the client shows its row's own value for the
    others; a target's coin at 4 is the act row's entry keyed by the target's id, since
    `Server/RoleCombatAct.json`'s entries follow the same settle list, and the target
    row's own coin (`IIMMOBMABBK`) when no entry names it, the value the page shows by default;
    the act's pay withholds the entry coin of a reaction target 677 reports unfinished. A
    finished reaction target with no entry adds nothing to the pay: its row coin is shown only.
35. Agent picks (L31-2 buttons), the live trace still wanted: what the server does on the event
    page's Continue Combat (25643, also the act end page's reset stage and a button of the act's
    in-dungeon page) and End Challenge (8423), and which reply answers each. Both requests are empty and their senders wait on nothing
    (see "The event page after the cast pick"). Readings, unproven: 25643 asks to fight the
    current act (again), and 8423 gives up the run, likely followed by 20120 and a move into the
    lounge (question 10). The notify enum's `RoleCombatSurrender` (1795) has no poster in the
    Theater module. Picked and built (see "The event page after the cast pick"): both mapped as
    requests with no reply; End Challenge with a run going answers 20120 (retcode 0, the
    difficulty and the act list), drops the run with its 312 and moves the player into the
    lounge, even from inside it, since the summary opens only on a level load into type 84; with
    no run going, 20120 with `FAIL` alone. Continue Combat restarts the run's current act when the
    player stands in its dungeon and otherwise moves the player into the lounge with the run kept,
    and moves nothing without a run; nothing is sent for it. The act end page's check end (20463)
    is answered as End Challenge is (question 10). Whether official drops the run or keeps it in
    `ALL_FINISH`, sends 20120's 8 and 11, or sends another reply to either request is not on the
    client. Live trace
    wanted: on an official server, press Continue Combat and End Challenge on the event page with
    a run going and record the server packets after each.
36. Agent pick (L31-2): the round at 7 of a finished run is its last act (the run's act minus
    one), since `AllFinish` moves the act past the last one; official's value then is not on the
    client.
37. Open (L34-3): which guid each team page entry (the run's field 12) carries, and so when the
    season's trial guests become client avatars. The page resolves every entry's guid to an avatar
    the client holds (see "The act team page"), while Open Shen lends a guest only on entering
    the act. Either official lends the guests (or mirrors of every cast member) at the cast pick,
    or it lists something else for them; neither is on the client. Not built: until it is
    answered a guest cannot be listed, since an unknown guid leaves its entry without an avatar.
    An own character listed by its own guid is safe either way: the page shows it and the start
    button sends its avatar id, which the act team check (24372) already accepts. Live trace wanted:
    on an official server, pick a cast holding a trial guest and record the 312 and every
    `AvatarAddNotify` up to the team page. Field 12 is mapped since 11-30 and lists the own cast
    only; a guest stays off the page until this is answered.

## Follow-ups

- Map the requests under "Protocol mapping"'s to-map table, then build the between-acts flow on
  them: the reward avatar pick and its refresh, event select and detail, the card pick, draw
  again and the three reward claims (each request waits on its reply). What the server offers
  between acts is server data (079 "Imaginarium Theater acts and scenes", 12-03-2026 line).
- Round 4 built the three follow-ups of round 3 (moving past act 1 with the act's coin, the act
  team as mirrors, the co-op refusal).
- The follow-up after round 4 mapped and fills the run's fields 10 (act list) and 14 (current
  act). L31-2 fills the run's `level_id` at 2 and its round at 7. Still unset: the act's bool at
  11 (open question 25) and the acts' other fields.
- The 7.2 snapshot type of a Theater mirror is server-only (open question 19): Open Shen's tag
  (`u32::MAX`) stays; it is never saved, so no old save keeps it.
- Act 1's win is reachable only through `rolecombat win` until the act scenes' group scripts
  land (079).

## Envisaged Echoes

The character challenges behind the canvas in the Theater's lounge, 7.3's `CharMaster` module
(`IAONJHKOEMH`). Plan 102 holds the audit that found it unanswered.

- **Stages** (`CharMasterLevelExcelConfigData`, 25): one character each, a dungeon of play type
  `DUNGEON_CHAR_MASTER` (10001 to 10025), the companions it lends, one or more phases, and a reward whose
  only item is the character's Echo.
- **Keys**: at most 4 held; two a season, opened by the best act of an ended run (acts 6 and 10,
  `CharMasterKeyExcelConfigData`). A stage costs 2 keys to unlock and needs its character at level 90 and
  friendship 8. All from `CharMasterOverallExcelConfigData`.
- **Requests** (7.3): data 5323, take key 28536, unlock 25073, viewed 6492, marks 5332 and 981, preview
  9074 and 8211, start 23128, restart 24595, next phase 26064, stage notifies 198 and 24388; the settle's
  own detail carries the clear time, the first clear and the reward.
- `src/echo/` holds the keys, stages and rules; the game's seam `role_combat/echo/` the dungeon, the team
  and the waves.

Assumptions, none read from the client or a table:
- A key of a season left unclaimed is lost when the season turns.
- The waves of a phase come from the pack's `CharMasterPhase` overlay, itself inferred from the order of
  config ids in the stage's groups. A phase without a wave is passed over; a stage without any (1, 2, 4
  and 5) can be entered and left, not won.
- No time limit applies, since none is known.
- Six replies that hold only a retcode are paired by order with their requests: their handlers are equal,
  so a wrong pair shows no difference.

Missing data: 079 "Envisaged Echoes stage scenes".

## Progress

- [11-28-2026] (00:36:25) Recovery on `docs/role-combat-recovery`: 101 Theater messages found
  through the 7.2 client module and every cmd id checked against the 7.2 getters; the data notify
  apply and the cast pick sender read; 27 client tables summarised; design, open questions and
  the 079 entry written. Nothing built or mapped.
- [11-28-2026] (01:06:25) Round 1 on `feat/feature-role-combat-round-1`: base and v72 mapping of
  312, 5537, the run and its cast entry from the 7.2 parsers and writers (goldens, `names.toml`);
  `Area::RoleCombat` (schedule and cast config); the crate with `current_schedule`, the 4700 gate,
  `validate_cast`, `Run::start`, the `feature-role-combat/run` save part, 312 at login (rank 7000)
  and after the pick, and the coin prop. Not built: the 5537 reply (open question 2), acts and
  their dungeons, the settle, coin changes, rewards, rentals, cards, settings, the handbook, the
  difficulty open states 5017 and 6021, and the cast size (open question 8); later rounds.
- [11-28-2026] (02:35:37) Round 2 on `feat/feature-role-combat-round-2`: base and v72 mapping of
  7853, 24372 and 1375, 29804 and 3556, 23111 and 21673, and `DungeonSettleNotify` 677 with its act
  result's difficulty, from the 7.2 parsers and senders (goldens, `names.toml`; base keeps the old
  `role_combat_settle_info_unknown_` at 40 and adds the info at 63, as a type change breaks the
  lock); retcodes 1602 and 1603; `check_fight_team`, `Run::change_coin`, the act team, start fight
  and stage quit handlers, 7853 on every coin change, and `on_act_settled` behind the game's
  dungeon seam. The generator's `--check` went stale on protocol main: `RoleCombatAvatarPick` is now
  written as the plain fields the generator emits (same wire; base keeps the oneof), and the act
  result maps its difficulty at 7 so the generator keeps it. Not built: the act dungeon (29804
  refused), the give-up request, the run state after a settle, 25787, the 5537 reply (open
  questions 2 and 9 to 12), rewards, rentals, cards, settings and the handbook; later rounds.
- [11-28-2026 (03:25:29)] Round 2 review fixes on `feat/feature-role-combat-round-2`: the act settle takes the
  dungeon's outcome as `ActOutcome`, and only a won act pays and attaches 677 (open question 13);
  `validate_cast` refuses one character from two sources (14); 23111 always answers `SUCC` (15);
  `change_coin` marks the run only when the coin moves, sends 7853, the prop and 312 in that order,
  and `Run::change_coin` refuses a delta past `i64` by its sign (16). Tests: the game seam's settle
  hook (a won act, a lost or quit one, the rest dungeon 156, a tower, a trial and a plain dungeon),
  the coin order and the no-op change. The 6.5, 6.6 and 7.0 mappings keep `role_combat_settle_info`
  (1463, 1752, 373): each dump names the field and its `difficulty_id`, `coin_num` and `use_time`,
  and their proto tests pass.
- [11-28-2026 (03:47:55)] Second review on `feat/feature-role-combat-round-2`: its outcome, cast, version gate,
  coin and checklist items were already covered by the entry above; added a fight team test for a
  guest whose trial row is missing from the pack (it fills no slot).
- [11-28-2026] (05:04:44) Round 3 on `feat/feature-role-combat-round-3`: the optional server
  resource `Server/RoleCombatAct.json` (`RoleCombatActRow` with its waves and entries, a
  `MultiTable` keyed by season, difficulty and act index, fixture and load tests), `act_dungeon`
  for the run's current act (act 1, open question 9), and 29804 answered by the game's seam:
  `SUCC` and an entry into the row's dungeon at its born point, else `FAIL` (the feature keeps a
  `FAIL` fallback). Not built: fielding the act team and mirror avatars, moving the run to the
  next act, spawning the rows' waves (the 7.2 pack has no group scripts for scenes 48001 to
  48003, so an entered act is empty), and reading the entries' coin; later rounds.
- [11-28-2026] (05:51:54) Round 3 review fixes on `feat/feature-role-combat-round-3`: 29804 from
  inside the lounge leaves it through 050's new `enter_from` (built on its pass jump) and
  every quit of that act re-enters the lounge (open question 17); 23111 inside an act
  quits its dungeon from the seam, since the 7.2 client sends no dungeon quit after 21673 (open
  question 15); `act_dungeon` refuses a closed open state, an ended season and a run past
  `ReadyEnterFight`; the overlay key adds `levelId` (018, and the pack tool's merge key in the
  resources repository); `waves` and `entries` are optional. Tests through the registry with the
  game seam's plugin, 050's refusal passed on, the unknown-field error's file, and the first row in
  file order over a lower `levelId`. Left for later: the "Follow-ups" above.
- [11-28-2026] (06:53:17) Round 4 on `feat/feature-role-combat-round-4`: the run's current act
  (saved, act 1 for an older save) and the act under way (unsaved, set by the seam's 29804
  entry); a won act's settle pays its row's `entries` coin once as `LEVEL_REWARD` and moves the
  run to the next act, a lost or quit one keeps it; the accepted 24372 team kept on the run and
  fielded on joining the act as mirrors of own avatars and `TrialGrant::RoleCombat` guests,
  recalled on leaving; 017 reads the dungeon excel's `NLDNHHFINMF` as `forbid_mp_type` and 050
  refuses a `DUNGEON_FORBID_MP_ACTIVITY` dungeon in co-op with `MP_IN_MP_MODE` (open question
  18); the console's `rolecombat win` settles the act the player stands in as won, since no act
  scene has group scripts. Not built: the run's fields 10 and 14, the state after a won or last
  act and the end of a run (open question 9), and the give-up request (10).
- [11-28-2026] (07:34:51) Round 4 review fixes on `feat/feature-role-combat-round-4`: winning
  the last act with a row finishes the run (`AllFinish`) and a cast pick starts a fresh one, and
  `rolecombat reset` clears a run (open question 9); the fight starts on arriving in the act 29804
  entered and a loss keeps it for a retry in the same instance (21); a refused act coin keeps the
  act (22); the act's mirrors are reused over a rejoin and recalled before a logout's save, and a
  mirror being removed is not saved (23; the mist trial takes the same `Leaving` hook); a team
  avatar without a cast slot fields the own team; the co-op forbid MP refusal (activity and
  plot) only behind `single_only_in_co_op` (18, 20); `rolecombat win` refuses when no act is
  under way. Seam tests through a real lounge, act and lounge transfer.
- [11-28-2026] (08:49:39) Follow-up on `feat/feature-role-combat-run-fields`: the run's act list
  (10) and current act (14) mapped from the 7.2 parser and writers (base `RoleCombatLevel` and
  `RoleCombatCurLevel`, goldens, `names.toml`) and filled in every 312 from the act table
  (`level_list`, `cur_level`; open question 24). The Theater mirror's snapshot type is
  server-only, so its tag stays (19). Not built: the run's `level_id`, the acts' other fields.
- [11-28-2026] (09:18:11) Review fixes on `feat/feature-role-combat-run-fields`: `cur_level` is
  absent for a finished run by its state; the finished-run and other-run tests assert the whole
  list and cover another difficulty. The new act flag is no evidence for 24 (behind field 7); the
  act's bool at 11 and the run's `level_id` at 2 are open (25, 26), not filled.
- [11-28-2026] (15:31:45) Round 5 client recovery on `feat/feature-role-combat-recovery`, static
  reads of the 7.2 binary: 5537 is answered by 5533 (the team confirm page acts only on the notify
  its handler posts), mapped (protocol `RoleCombatSelectAvatarRsp`, command 1898, 5533 with the
  retcode at 1, golden) and answered `SUCC` after the 312 or with the refusal's retcode (open
  question 2). Recovered without a build: the run fields 1, 2, 8 and 446 are read only by script
  (4, 26), 7853's field 11 is unread (11), the act's bool at 11 is not "finished" and its count is
  read nowhere natively (25), the act end page's senders (10), and the reaction targets' params
  (27, QST-240). Still open: the state after a cast pick or a won act and whether a lost act ends
  the run (6, 9: only page script reads the state), the give-up request (10) and who reports a
  target's progress (27); 4, 10 and 26 name the live trace that settles them.
- [11-28-2026] (15:56:27) Round 5 review fixes: the 5533 handler starts at 0x149D75CD0 (protocol
  evidence too). The "no native caller of the getter" readings overclaimed, since IL2CPP inlines
  getters; a search of the module's and the Theater pages' code for the field offsets finds page
  code reading the act list, the run's fields 2, 8 and 446 and its state, and inlining the
  target lookup. Open questions 4, 6, 26 and 27 now say what that proves; nothing they leave
  open moved. The refusal tests check that no 312 goes out and test a run already going apart
  from a wrong difficulty.
- [11-29-2026] (02:10:00) Overlay round on `feat/resources-theater-stygian-overlays`:
  `Server/RoleCombatActRoll.json` loaded (`RoleCombatTables::act_rolls`), and a cast pick rolls
  each act's level by weight among the levels with a row naming a dungeon, saved on the run
  (`levels`), so the entered act, its coin and 312 follow the roll; without rows nothing changes.
  A `Server/RoleCombatAct.json` level listed twice fails the load. The Theater's rewards are
  the client's tables (`RoleCombatReward`, `_MedalReward`, `_OneoffReward` into
  `RewardExcelConfigData`), not server-only (079's dated line); granting them waits on the reward
  request's pairing (open question 2). The rows' `waves` stay unread: the act's monsters come from
  its scene's group scripts (079).
- [11-29-2026] (02:25:49) Review fixes on `feat/resources-theater-stygian-overlays`: an act with
  no `RoleCombatAct` or `RoleCombatActRoll` row of the run's season takes the `scheduleId` 0 rows,
  a difficulty two seasons share (q331 assumed).
- [11-29-2026] (01:30:36) Round 6 static recovery on `docs/theater-stygian-client-recovery`, with
  the 7.2 notify enum's member names and the 7.2 client's metadata usages: the act end page's
  buttons and the request each sends (29278 is back to rest, also sent when the page's countdown
  runs out), 555 switching away stage to 4666, 25787 as `RoleCombatAllFinish`, the run-end summary opening
  only on the level load after 20120, and the extra targets reported by 677's list at 5
  (question 27). Protocol: `RoleCombatBackToRestReq` (command 1907, 29278) and
  `RoleCombatSettleInfo.target_list` with `RoleCombatLevelTarget`, goldens. Built: the game's
  seam takes the player out of the act on 29278, as on 23111. Still open: 6, 9 and 10, each with
  its live trace.
- [11-29-2026] (02:19:59) Round 6 review: 29278 has 18 call sites, not only the act end page
  (the dungeon exit dialog inside an act, another page's deadline and the season end, which sends
  it from the lounge too); "Act end page buttons", "Back to rest" and the protocol's evidence say
  so. The run-end summary opens only on a level load into the lounge (question 10 narrowed). The
  lounge's 29278 is open question 28, not built.
- [11-29-2026] (03:20:47) Entry path recovery on `feat/feature-role-combat-entry-path`, static
  reads of the 7.2 client (see "Reaching the enter page"): the enter page opens only from 28867,
  which answers 26752, sent by a `UI_TRIGGER` hook only inside the lounge with no run going,
  from the lounge's book 70350506 (its group 248000001 is missing, 079); the Events entry 6007 is
  the client's own, listed after the detail notify 163 (open questions 29 to 32). Nothing built:
  the three messages need a protocol change this round was not cleared for.
- [11-29-2026] (03:43:40) Enter page round on `feat/feature-role-combat-entry-path`: 26752 and
  28867 mapped (protocol `RoleCombatOpenPageReq` and `RoleCombatOpenPageRsp`, commands 1910 and
  1911, the bool at 1, the retcode at 12 and the run at 15, re-read from the 7.2 writer and
  parser; goldens, `names.toml`) and answered by `on_open_page` (open question 32): `SUCC` with
  the run as 312 carries it, the empty run when none is going, no 312 after it. Not built: the
  season detail at 11 and its notify 163 (open question 30), the lounge's group (079).
- [11-29-2026] (03:43:40) Same branch, orchestrator add: a 29278 in the lounge quits it through
  050's `quit` back to the Theater's entrance (open question 28, q333 assumed); in-game check
  under FUT-11.
- [11-29-2026] (05:09:49) Same branch, review fixes: the lounge's 29278 quits only once
  `season_over` holds (open question 28), since the client's season end cannot fire without the
  detail and late duplicates reach the lounge; the enter page's blank season and the finished
  run's unreachable page recorded as risks under "Reaching the enter page".
- [11-29-2026] (16:30:00) L29-3 on `fix/feature-activity-finished-label`: the enter page opened
  on 28867 but read "Time Remaining: This event has finished". Client recovery (static, 7.2): the
  header counts down to the season detail's 15, the season's end (see "The enter page's time
  remaining", open question 30), and 28867 carries no detail at 11, so it counts to 0. The fix
  is 28867 carrying a detail with 1 (the season, `RoleCombatSchedule`'s `scheduleId`) and 15
  (that row's end time in unix seconds; the row is the client's, not server-only): a protocol
  change (a base detail message, 28867's field 11 and the detail's 1 and 15 in v72) this task was
  not cleared for, so nothing is built. Performance Prep, Season Rules and the close doing
  nothing on that page were not traced; rerun them once the detail is sent. In-game: FUT-11's
  enter page and login checks reworded, not run.
- [11-29-2026] (17:30:00) Same branch, protocol cleared: base `RoleCombatScheduleDetail`
  (`schedule_id`, `end_time`) on `RoleCombatOpenPageRsp.combat_detail`, v72 28867 at 11 with 1
  and 15 (protocol 7c80135, 009 entry). `on_open_page` fills it from the current
  `RoleCombatSchedule` row (its `scheduleId` and end time in unix seconds); a refusal carries
  none. Tests first, seen failing. Performance Prep, Season Rules and the close still untraced.
  FUT-11's enter page and login checks are fixed for rerun.
- [11-29-2026] (19:46:34) L30-1 on `fix/feature-role-combat-enter-page-buttons`: the enter page's
  buttons recovered statically (see "The enter page's buttons"): every button and the close wait
  on the Theater's shared request lock, and Performance Prep took it with 29957, which the server
  could not decode, so nothing on the page worked after it. Protocol 29957 and 25789, 21938 and
  3785 mapped (commands 1915 to 1918, goldens, `names.toml`); `on_trial_avatar_preview` answers
  25789 with no avatars and `on_get_rent_count` 3785 with a count of 0, both refusing as 26752
  does. Tests first, seen failing. Not built: 25789's avatars and map (open question 33), 7683,
  2740 and the sub pages' own requests (34).
- [11-29-2026] (20:13:55) L30-1 review fixes on `fix/feature-role-combat-enter-page-buttons`:
  25789 now lists the current season's trial guests (agent pick, open question 33), each built
  by `trial::preview` (the act's `trial::grant` build and `avatar_info`, despawned again, nothing
  lent or sent); a season without its config row is refused with `NOT_FOUND_CONFIG`. 2740 traced
  statically: no lock, the prep page opens and refreshes before any reply, so nothing waits on
  it and it stays unanswered; 6617 is its likely reply by shape (open question 34). Review nits:
  the lock wording names the handlers seen clearing it, 1791 carries its 7.1 name, the redundant
  `rent_count: 0` and the stale empty list comment are gone, and the `avatar_info_list` evidence
  in `names.toml` says the name is the dump's shared one (protocol 7bd2b3c). Tests first, seen
  failing. FUT-11's enter page and cast pick checks reworded for the guest list.
- [11-29-2026] (15:29:00) Round 7 on `feat/feature-role-combat-reaction-targets` (QST-240, open
  question 27 answered): static recovery on the 7.2 client found the reaction report, the ability
  meta `AbilityMetaTriggerElementReaction` (see "Round 7: reaction targets"), which 043 already
  decodes. 017 loads `RoleCombatLevel` and `RoleCombatExtraLevelTarget`; an act's
  `TRIGGER_ELEMENT_REACTION` targets are counted from the player's avatar reactions while its
  fight is under way, from 0 on each arrival, and a won act's 677 lists them at 5 with
  `is_finish` and their entry coin. Tests first, seen failing. Open: the Moon and Star reactions
  (33); agent picks in 34. Not built: the current act's list at 13 (tag not read). In-game check
  under QST-240, not run.
- [11-29-2026] (15:50:24) Round 7 review fixes on `feat/feature-role-combat-reaction-targets`: 017
  loads the target row's coin (`IIMMOBMABBK`) and 677 shows it for a target no act entry names;
  the act's pay withholds an unfinished reaction target's entry coin (pick 34); the level's target
  lists are named by position; the seam's other-player case uses a second player in the world; the
  in-game check gains a retry step. Tests first, seen failing. The Swirl accumulate codes noted
  under 33.
- [11-29-2026] (17:03:14) Sweep on `docs/blocked-sweep-20261129`: open question 27's open part,
  which client event lets the server count a reaction, has an answer on main. The 7.2 client's
  reaction report on a monster now reaches world-combat as `ElementReactionTriggered` (the mist
  trial counts it, `fix/game-mist-trial-reported-reactions`), so QST-240 is unbuilt work, not a
  client recovery: count each act target's reactions from it and set `is_finish`. The map from a
  row's reaction kinds (1 Swirl to 11 Bloom) to the client's reaction types is an agent pick.
- [11-29-2026] (19:15:20) L31-2 on `fix/feature-role-combat-act-after-pick`: after the cast pick
  the event page read "Currently battling in Act 0" with no opponents. Static recovery (see "The
  event page after the cast pick"): the page shows the run's field 7 as the act and builds the
  opponents from the level at 2, neither of which 312 carried. Protocol: base
  `RoleCombatData.cur_round` (7), v72 at 7, golden; every 312 now carries the round at 7 and the
  current act's level at 2 (open questions 4 and 26 answered for 7 and 2, pick 36). Continue
  Combat and End Challenge are not gated: they sent 25643 and 8423, which the server cannot
  decode (both in the run's server log); what answers them is open question 35, not built. Tests
  first, seen failing.
- [11-29-2026] (20:11:27) L31-2 review fixes and buttons on
  `fix/feature-role-combat-act-after-pick`: the "new" compares' scope and what they switch on,
  and Performance Prep's 0x200 gate, recorded (see "What the client does with it" and "The
  enter page's buttons"); one name for the button, End Challenge; `cur_round` sends 0 for a
  saved run whose state reads as `NONE`, so Performance Prep still opens for it. Built as agent
  picks (open question 35, see "The event page after the cast pick"): 8423, 20120 and 25643
  mapped (protocol 07a0d09, commands 1921 to 1923); End Challenge with a run going sends 20120
  with the run's difficulty and acts, drops the run with its 312 and moves the player into the
  lounge, even from inside it; Continue Combat restarts the run's current act when the player
  stands in it, else moves the player into the lounge with the run kept. Tests first, seen
  failing (the protocol goldens were written with the mapping). In-game: FUT-11, not run.
- [11-29-2026] (20:47:26) L31-2 button review fixes on `fix/feature-role-combat-act-after-pick`: the
  lock pairs 20120 with 20463 (see "The lock pairs 20120 with 20463", open question 10); 20463
  mapped (protocol 78dc2dc, command 1924) and answered as End Challenge is, so the act end page's
  lock is freed; 20120's field 11 is the medal's extra count; Continue Combat without a run moves
  nothing; the lounge restart risk reworded (a same-scene `ENTER_GOTO` and 474), the pending flag
  risk closed, the refused lounge entry recorded. Tests first, seen failing. In-game: FUT-11,
  not run.
- [11-30-2026] (05:18:46) L34-3 on `fix/role-combat-principal-cast-and-2182-spawn`: the act team
  page's Principal Cast was empty because the page lists the run's field 12, which 312 never
  carried (see "The act team page"); the cast at 4 is not what it reads. Not built: the field
  needs a protocol change outside this task, and a trial guest's entry needs a guid the client
  holds (open question 37). In-game: FUT-11's enter act 1 check stays unticked.
- [11-30-2026] (00:39:44) L34-3 fix on `fix/role-combat-principal-cast`: protocol 349b95c adds
  `RoleCombatTeamAvatar` and `RoleCombatData.team_avatar_list` (v72 12: guid 1, type 4, use count
  11, golden), and every 312 lists the run's own cast by guid as `FORMAL_MIRROR`, `use_time` 0.
  Use counts are not tracked; trial guests are left out until open question 37 is answered
  (banked for the human). Tests first, seen failing. In-game: FUT-11's enter act 1 check fixed
  for rerun, its field the act team check blocked on open question 37; not run.
- [11-30-2026] (12:30:00) Round 8 on `feat/role-combat-theater`: the act scenes' groups
  (248001001 to 248003001) and the lounge's 248000001 are in the live pack, so the lounge's book
  opens the enter page without a GM spawn. Each act group holds all its acts' monsters in one
  suite, so an act's monsters now come from its row's `waves` (see "Round 8: the act's waves"):
  the suites' monsters removed, wave 1 spawned on arrival, each cleared wave bringing the next,
  the act won after the last (agent pick). A finished run is cleared on entering the lounge,
  as official does. Tests first, seen failing. Open questions 4, 6, 9, 24 and 30 are partly
  answered (entries there); the state machine,
  field 1, 163 and the rewards they show stay unbuilt, as each needs an unmapped field or
  request. In-game: FUT-11's waves check, not run.
- [11-30-2026] (10:30:00) q362 on `feat/endgame-runs-and-picks`, built on the assumed answer:
  protocol 2510ba5 and 5ad9f77 map the run's field 1 (`won_round_count`) and 163 with the season
  detail at 8 (goldens). The run's state machine follows official (see "q362: the run's state
  machine"): `READY_SELECT_CARD` after the cast pick with 7853 `INIT` and 163, `READY_ENTER_FIGHT`
  on arriving in an act, `READY_SELECT_AVATAR` and one more round won after a win,
  `WAIT_ALL_FINISH` after the last and `ALL_FINISH` on leaving it; 163 also at login and on the
  lounge's clear. Open questions 4, 6, 9 and 30 updated with the agent picks and the static
  pairing. Not built: the select-avatar and card requests and the rewards claim, as their pairs
  are not recovered. Tests first, seen failing on `todo!()`. In-game: FUT-11, not run.
- [11-30-2026] Review fixes on `feat/endgame-runs-and-picks`: 312 sends `READY_SELECT_CARD` and
  `READY_SELECT_AVATAR` as `READY_ENTER_FIGHT` until their requests are paired (the run keeps its
  state); the run's field 1 is its act less one, with no save field of its own; 163 waits on
  4700 like 28867 and also follows a surrender; open questions 4, 6 and 30 reworded. Tests seen
  failing first. In-game: FUT-11's login burst check unticked (it now carries 163); not run.
- [12-03-2026] (06:45:00) Between acts and the reward claims on
  `feat/feature-role-combat-between-acts`: protocol maps the twelve pairs of "The select and
  claim requests" (base commands 2028 to 2048, goldens), and every one of their requests is
  answered (see "Between acts and the reward claims"). Built on the assumed answer for open
  question 9: no step moves the run, and 312 keeps sending the pick states as
  `READY_ENTER_FIGHT`. Tests first, seen failing on `todo!()`. In-game: FUT-11's between-acts
  and reward claim checks, not run.
- [12-03-2026] (07:00:00) Client recovery on `docs/client-recovery-r104`, static, docs only:
  the select-avatar, card and rewards claim requests and their replies (see "The select and
  claim requests"), open questions 2 and 6 answered for the pairs, 1421 dropped as the claim
  candidate, and the act end page's 0x284 reread as the picked reward avatar. The pairs to map
  are listed under "Protocol mapping"; the protocol repository is not changed. Nothing built; no
  in-game check added.
- [12-03-2026] (07:30:00) Review fixes on `feat/feature-role-combat-between-acts`: 25191 and
  6253 answer `FAIL` while no card is offered, since a `SUCC` moves the client on to an empty
  card page (r104's skip branch needs `READY_SELECT_CARD`, which 312 never sends); both claims'
  second list is `extra_id_list`, the same 7.2 field. Tests seen failing first. In-game: FUT-11's
  between-acts check reworded, not run.

- [12-24-2026] (00:45:00) First playable run on `feat/theater-acts`, see "The run on 7.3".
  Tested on the 7.3 pack: feature-role-combat 96, resources 8, game 46 (role combat and index
  filters). In-game: FUT-11's list is rewritten and none of it has been run.
- [12-25-2026] (06:17:00) `ROLE_COMBAT_FINISH_ROUND` on `feat/glasses-and-journal` (QST-334). (D) 20 battle pass missions carry
  it, one a season, and three achievements. An achievement has the round alone, "Complete Act 3 ... on any
  difficulty"; a mission has the round and 1, "Complete the Act 8 Performance Challenge ... and finalize". (I) So
  the 1 means it waits for the run to end. The missions of 6.2 and later add a third 1 to the same text, which
  isn't read. Design: `watchers.rs` reports a won round from the act settle and an ended run from
  `close_run`, so a run of a season that is over counts for neither the record nor the mission. Unit tests on both; the
  battle pass page is an in-game check. The other Theater kinds (`PASS_LEVEL_BY_*`, 10 achievements) and
  `TAROT_CARD_TYPE_NUM_REACH` (3) still have no reporter.

## Between acts and the reward claims

Built 12-03-2026 from "The select and claim requests". Every request the event page's flow, the
act end page and the reward dialog send waits on its reply, so each one is answered, refused
when it cannot be honoured.

`src/between.rs`, one request handler each:

| Request | Answer |
|---|---|
| 666 reward avatar pick | 23922 `FAIL`, no guid: nothing is offered (079) |
| 614 reward avatar refresh | 8572 `ROLE_COMBAT_REFRESH_COUNT_NOT_ENOUGH` in `READY_SELECT_AVATAR`, else `FAIL` |
| 25191 event select, 6253 event detail | 29439, 26084 `FAIL`: on `SUCC` the client moves on to the card page, empty with no card offered (079) |
| 22557 card skip | 29717 `SUCC` in `READY_SELECT_CARD`, else `FAIL` |
| 26711 card pick | 1524 `FAIL`, no card: nothing is offered (079) |
| 3156 draw again | 7019 `ROLE_COMBAT_REFRESH_COUNT_NOT_ENOUGH` in `READY_SELECT_CARD`, else `FAIL` |

No step changes the run or sends 312: the offers (the run's fields 6 and 11), the refresh and
redraw counts and the state each step leads to are server data (079 "Imaginarium Theater acts
and scenes", 12-03 line) and open question 9. 29415 is mapped but never sent, as no card is
offered. Agent pick: 312 keeps sending `READY_SELECT_AVATAR` and `READY_SELECT_CARD` as
`READY_ENTER_FIGHT`; an offer-less pick state would put the client's pages on a pick with
nothing in it.

`src/claim.rs`: 29629, 5824 and 26127 are answered by 300, 7148 and 9870 with
`OPEN_STATE_NOT_OPEN` while 4700 is closed, `ROLE_COMBAT_SCHEDULE_NOT_MEET` off season, else
`ROLE_COMBAT_NOT_RECORD` with no taken ids: which row ids each tab sends, what makes a row
claimable and which reply list fills which of the client's taken lists are not recovered, so
nothing is granted and no reward table is loaded. Client recovery: the reward dialog's row
status source and 7148's and 9870's lists.

Tests (feature-role-combat): `every_between_acts_request_is_refused_without_a_run`,
`the_card_steps_answer_in_ready_select_card_and_leave_the_run_as_it_was`,
`the_reward_avatar_steps_answer_in_ready_select_avatar_with_nothing_offered`,
`every_claim_is_answered_with_nothing_recorded_in_an_open_season`,
`every_claim_is_refused_while_closed_or_off_season`. In-game: FUT-11's between-acts and reward
claim checks.
- [12-05-2026] (15:00:00) Open question 5 on `fix/player-core-role-combat-coin-prop`, static:
  the 7.2 Theater module keeps the run's coin at 0x1BC from 312's field 3 and 7853, and no
  module or Theater page code reads prop 10053, while the virtual item lookup reads 206 from it.
  The run's coin left the prop: `change_coin`, `reset_run`, the cast pick and login no longer
  write 10053, and 7853 is followed by 312 alone. 055 holds 206 on the prop. Tests:
  `the_run_coin_never_moves_the_pose_shop_coin_on_its_prop`,
  `a_coin_change_sends_the_new_coin_with_its_reason_and_in_the_run`,
  `a_coin_change_sends_its_notify_then_the_run`; game's two console win tests read the run's
  coin from 312. No FUT-11 in-game check was ticked, so none is unticked.

## The run on 7.3

Built on `feat/theater-acts`. The 7.3 client and its tables are the source; 7.2 only lends names.

### Acts

- A difficulty row (`RoleCombatDifficultyExcelConfigData`) holds the rounds (3, 6, 8, 10, 10), the
  opening coin, the least alternates and how many past them pay 30 coin each, the fight pool and,
  on the fifth difficulty, the arcana pool. A round's `RoleCombatFightRule` weights level tags,
  and any `RoleCombatLevel` row with the drawn tag may be the act.
- So the server rolls each round itself (`fight/level.rs`) and no act table exists. The round
  after is rolled when the last one is won, as its events have to show it.
- A round offers several acts to choose from: its rule's ordinary levels, up to the difficulty's
  `FFOGNOJKBIN` (2 or 3), and now and then the rule's elite level in place of one of them. A boss
  round has a single level.
- `Server/RoleCombatLevelFight.json` (one row per preview and level type: waves or a stream, time
  limit, seconds per kill) and `Server/RoleCombatRound.json` (one row per difficulty and round:
  dungeon, group, strength affixes) carry the rest. The opponents are the client's own preview of
  the level, so they match what the event page shows.
- The level type picks the challenge, which the group system judges: every opponent (types 1, 2,
  5, 11, 12, 13), within a limit (6), the monolith until the countdown ends (3, 4, 7, 8), every
  opponent or the end of the limit (9, 10), survival (14). The countdown starts once the client is
  in the scene. A win settles the dungeon by itself.
- Arcana acts open at the round their rule names and stay open until won. They count apart from
  the rounds and never end the run.

### Between acts

- A won act pays the level's coin, the finished targets' coin and any cache bonus, spends one of
  two vigor of each team member, and gives the round's star when every target is finished.
- `READY_SELECT_AVATAR`: the act end page offers up to two alternates, and the picked one joins
  the Principal Cast. Starting on without a pick takes the first.
- `READY_SELECT_CARD`: the event page asks for its queue with 25191 when 312 carries none. The
  queue is the round's fights, the open arcana fights, then other events until the round's own
  fights and they number `FFOGNOJKBIN` plus `LHGLDEKBFNA`, five on the last two difficulties. The
  flag on 25191 rerolls the other events for one refresh. 6253 picks an event and pays it, 26711
  takes a card.
- An event's `quality` is the variant the client titles apart: a companion is 1 random, 2 of an
  element (its `tag_list` holds a `RoleCombatAvatarTag`), 3 an invitation; a Mystery Cache is 1 plain
  and shows as free with cost 0, 2 rare. The caches' own effect rows name the same numbers: quality,
  cards, picks and cost, as in `1,2,1,80` and `2,2,15`.
- The client builds every entry of the queue through its `fight` and throws on one without it, which
  leaves the whole page blank, so companions and caches carry an empty one. It takes a battle's
  level from the entry's first card (kind 1, the level's id), not from `fight`.
- The client drops the die prompt (7907) in an act, dungeon type 83, so a fallen team loses the act
  at once and the act end page offers the retry. An earlier build waited for a prompt's answer.
- The act end page opens only on a settle that carries `RoleCombatSettleInfo`, a lost act's too. Its
  retry button sends 22081, the restart; its leave button sends the way back to the lounge.
  Its "Performance Cast" row lists the guids of field 12 (7.3), the team that fought.
- A restart loads the scene the player already stands in, which raises no `EnteredScene`; the act's
  challenge begins on `TransferFinished`, which every arrival raises.
- `fight` also counts an event's cards: 10 (7.3) how many it offers, 5 how many there are. The
  companion page opens that many card slots, none on 0, and the detail page prints both. An event
  without a card to take is refused before it is paid, and a save that holds one gets the cost back.
- The coin on a battle's card is 13 (7.3) of the current act message, the level row's own coin.
- A picked battle's data goes out after the pick's reply. As the reply arrives, the page goes back to
  its list only if the run it knows is in `READY_SELECT_CARD` without a picked event; otherwise it
  opens the card page, which is empty for a battle. The list draws its "Continue Combat" view from
  the run's state as it is built. Read from the client, the order of official's own is not known.
- Every act starts with full HP and energy, a restarted one too (the wiki's rules page). An avatar's
  special gauge is left as it is.
- Picking a battle sends `READY_ENTER_FIGHT` with that act as `level_id` and `cur_level`, and no
  picked event: the page has no view for a battle at `cur_case_index`. Another event may still be
  picked until the act is entered. In `READY_SELECT_CARD` both fields name the round's first act,
  which the team page shows.
- `READY_ENTER_FIGHT` also stands from arriving in an act until it is won.
  `WAIT_ALL_FINISH`, `ALL_FINISH` and the
  empty run follow the last win as before.
- The Principal Cast is the pick's own characters among the season's six opening ones, plus the
  guests. Everyone else is an alternate.
- Guests are lent as trials in the lounge and on the stage, because the team page looks each
  entry's guid up among the avatars the client holds. That answers open question 37.

### Cache results and the act's coin

- Taking a cache sends the run (312), every effect of the run's caches
  (`RoleCombatChanceEffectNotify`), the coin it moved, one popup per result
  (`RoleCombatChanceResultNotify`), then the reply. A popup looks its title up in the effect list, so
  the list goes first; it goes out at login too. The client leaves out a result without coin or
  characters.
- The five results are coin, a card, characters that joined or went back, characters with vigor again
  and the marked one. `is_add` picks the gain or the loss look. Effects that only change what comes
  later, a cost or a card count, have no popup.
- The act's own coin (`LEVEL_REWARD`, or `TAROT_LEVEL_REWARD`) is what its level row and finished
  targets pay, less what a cache takes of it. The act end page shows it without that loss. What a cache
  adds, the lasting 15 and the marked character's 20, comes after it, each as its own
  `CHANCE_EFFECT` change. So does the Floral Reserve after the change that left no coin.
- External Audience Support: right after a companion event is paid, 25 coin come back as
  `BONUS_REBATE`, with a popup that shows the character (`RoleCombatBonusRebateNotify`).
- The settle of the run's last act sets `is_run_finished`: only then the end page reads `act_result`
  and shows the button to the run's summary.

### Blessings

Brilliant Blessings, event kind 5. They replaced the Wondrous Boons (kind 3) once difficulties
named their blessings (`JLAKFOGFEEF`, three `RoleCombatBuildGroupDesc` ids, from difficulty 10 on).

- A blessing has four steps (`RoleCombatBuildTag`, 60 coin each): its origin, one of two paths, its
  evolution, then one of two ends of the path taken (`AMPECLJDNIC` names the path). An event offers
  one blessing's next step, its `tag_list` the step's row, its cards the `RoleCombatBuild` rows.
- 312 lists the builds taken among the selected cards (kind 5), each blessing with its step in
  `build_level_list`, and the Blessing Level in `total_build_level`. The client computes neither.
- The Blessing Level is one per build taken, plus `HIHIABHMJNG` (2) for each alternate past the
  difficulty's count, up to 35.
- In an act the team entity carries the ability group of each blessing taken and
  `ActivityAbility_RoleCombat_BlessingRestrain`. The abilities attach `_OnTeam` modifiers to
  themselves and read their values from the team, so both sit there. The values are the builds' own
  (`LHCBEKPABNF`, a later build switching an earlier one off), `SGV_RoleCombat_Blessing_TotalLevel`
  for the level (800 HP, 50 ATK, 50 DEF and 20 Elemental Mastery each) and
  `SGV_RoleCombat_Blessing_Amount`, one per evolution, which strengthens every base effect.
- A special guest star (`DJJFLFAGABA` of the season's cast config) also carries
  `ActivityAbility_RoleCombat_BlessingRestrain_Special`, the level's attributes once more.
- The values are seeded as the act's team entity spawns; the groups go on when the player joins the
  act and off when it leaves.

### Rewards and records

- The season's record keeps the best run (rounds, then stars), the arcana acts won, the taken
  rewards and the counts over all seasons, and fills 163 and 28867. A new season starts it over.
- 5824 pays each round of the best run once from `RoleCombatReward` (reason 117).

The act end page has no text for `forbid_reason` 0 without alternates to pick, so the last act sends
3 ("0 Alternate Cast members"), or 1 when everyone has joined.

### Assumed, each in one place

| What | Value | Where |
|---|---|---|
| Opponents' waves, places, stream size, countdowns without a known act | inferred per level type | `Server/RoleCombatLevelFight.json` in the pack, marked inferred |
| Strength affixes of a round without a known act | the nearest known round's | `Server/RoleCombatRound.json`, marked inferred |
| Alternates offered after a win | 2 | `REWARD_AVATARS` |
| Acts and events in a queue, free rerolls | the difficulty row's `FFOGNOJKBIN`, `LHGLDEKBFNA` and `PBGGIJOGJEI` | `excel/role_combat.rs` |
| How often a round offers its elite level | 20 in 100 on every difficulty, inferred | `ELITE_PERCENT` |
| Which kind an event is | companion 15, invitation 1, blessing 6, plain cache 4, rare cache 1, among those with something to offer, inferred | `COMPANION_WEIGHT` and its neighbours |
| External Audience Support | 25 coin back on one companion event in eight, by one of the characters it offers | `SUPPORT_ODDS`, `SUPPORT_COIN` |
| The marked character of "Character Combat" | a member with vigor left; it counts until the round is won, arcana acts included, and pays once | `Run::mark_member`, `Run::take_marked_coin` |
| Cards and cost of an event | companion 2 for 80, invitation 6 for 100, plain cache 2 for free, rare cache 2 for 40 | `COMPANION` and its neighbours |
| Which caches are rare | tags 200 to 299 and 2000 to 2999 | `is_rare` |
| Which caches are drawn | all since the fourth season with effects we apply; of two with one title only the later; none its own condition greys out; a lasting one once per run | `Run::offered_chances` |
| When a cost change starts | at once, for the queue that stands too, as the texts say "after selecting this" | `Run::cost` |
| "One of the selectable events will be replaced" | at once, a random one that is no act | `Run::replace_event` |
| Floral Reserve | 80 coin as the last coin is spent, or at once in a run without any | `Run::take_reserve` |
| "Brilliant Blessing level increased by 1" | the Blessing Level, as if one build more were taken | `Run::blessing_level` |
| The strength value of a blessing | one per evolution taken, up to 3 | `STRENGTH_VALUE` |
| A cast below the difficulty's size | accepted, the client's page checks it | `Cast::split` |
| A record's better run | more rounds, then more stars | `SeasonRecord::count` |

Rewards, read from the 7.3 client: a medal reward opens with the starred rounds and starred arcana
acts of the season's best run together, a one-off with `history_round`, an arcana one-off with
`history_tarot_count`. The taken one-offs are pairs whose key is the id; the client never reads the
value, so it is left at 0.

Human decisions taken as recommended: the run's states as above (question 9), and End Challenge,
Continue Combat and check end as the agent picks of question 35.

### Answered open questions

- 4: field 1 is the rounds won, 15 (7.2) the star rounds, 555 marks an arcana act, 8 is the
  refresh count of the offered alternates.
- 8: the row's 2, 6, 10, 16 and 22 are the least alternates beside the six opening characters.
- 24 and 25: the act list holds the arcana acts alone, and its bool at 11 is the act's star.
- 30: see the season record above; the names are in the protocol's
  `RoleCombatScheduleDetail`.
- 37: a guest's own trial guid, once it is lent.

### Left to build

1. Three caches are never drawn. 104 (tag 999) has a tag no other cache has. 1101 and 1102 put an
   ability on the team that no client data holds. The companions of one element (quality 2) wait
   too, as neither their cost nor their share of the draws is known.
2. Wondrous Boons (kind 3) only matter for difficulties 1 to 9, the seasons before blessings, which
   no season rule brings back. Nothing is planned for them.
3. The run's result page (677's `act_result`) carries the difficulty alone: its `level_list`, the
   arcana acts, has no base name yet. The run-end summary (20120) carries them.
4. Friend rentals and the personal settings.
5. An owned cache's text can count the acts it still lasts for ("{0} Acts remaining"). The effect list
   has a limit, a count, a flag and the round for it, all without a base name, so none is sent.
6. Not settled by anything we have: which cards an event lays out (the caches in the pool, the
   element of a companion), what a popup shows beside its own cache, and the round's waves of the
   next season, whose levels 19 of 24 rows only infer.

### Tests

`feature-role-combat` covers the roll, waves, targets, run, events, record, claims and save part;
the game seam covers which challenge an act begins and how it settles. The resources test
`every_act_of_every_theater_difficulty_has_a_fight_in_the_real_pack` walks every season of a real
pack. In-game: FUT-11.
