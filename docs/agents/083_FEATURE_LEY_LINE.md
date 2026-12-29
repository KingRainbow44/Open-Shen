# Human - Stygian Onslaught

TASK: client recovery for FUT-12, Stygian Onslaught (docs/CATALOGUE.md; blocked: client recovery
"Stygian Onslaught rules and messages"). Official 3.4 has no such mode, so the 7.2 client is the
only source. Follow exactly the method the Imaginarium Theater recovery used (read
docs/agents/082_FEATURE_ROLE_COMBAT.md, now on main, and its 009 notes): find the mode's client
module class and the messages it handles and sends, verify each cmd id against the 7.2 binary's
cmd id getters, read the data notify, the start/settle messages, scoring and difficulty fields;
summarise the pack's client tables for it (grep [the pack's] ExcelBinOutput or the pack layout
for the mode's table names, found from the client module's table readers); write a design plan
(next free plan number per docs/agents/README.md, INDEX entry, 000_INIT row) with types,
signatures, tests, in-game checks and open questions; add a 079 entry for its server-only data;
reword FUT-12's blocker and add the plan pointer. Do not map or build this round (names for
unnamed messages are chosen in the build round, as q263 assumed for the Theater).

---

# Agent - Stygian Onslaught

## Scope

The recovery behind FUT-12 and the design a later agent builds from. Stygian Onslaught is the
7.2 client's "ley line challenge": a recurring activity (`NEW_ACTIVITY_LEY_LINE_CHALLENGE`, 5701;
activity 5269) with a season every six weeks, three bosses per season, six difficulties, a timed
clear record per difficulty, an optional co-op team builder, a popular-character list, and an
artifact claim that spends resin on a domain the player picks. Each fight runs in one of three
dungeons (20000 to 20002, type `DUNGEON_LEY_LINE_CHALLENGE`, `INVOLVE_SINGLE_MULTIPLE`).

Sources, strongest first: the 7.2 client binary (cmd id getters, the mode's module class, its
handlers and senders, the notify ids each handler raises, the retcodes each one tests), the 7.2
client tables in the pack, the maintainer-supplied 7.2 version dump (field names it carries), and
the obfuscated 7.2 message layouts beside it, whose field numbers 009 says are verified from the
client before use. Official 3.4 has no ley line challenge, so nothing here has an official
reference.

Round 1 maps the detail, the team confirm and its reply, the settle notify and the popular list,
and builds the season, the confirm into a dungeon and the clear records (see "Protocol mapping"
and "Progress"). The overlay round loads the mode's three server resources and reads the popular
list and each boss's server-only dungeon from them.

## The client module

The client keeps the mode in one module class, `CBPJDAJJCJC` (7.2 names, version-specific). Its
packet dispatcher compares the cmd id against 29 values and calls one handler per message (the
30th constant it compares, 14293, is `RET_LEY_LINE_CHALLENGE_POPULAR_AVATAR_CHANGED` on a reply's
retcode). It sends 21 requests from its own methods (the team operation from five of them). A
static helper class, `BIHFOKBIEMP`, reads the activity's detail and the seven tables below.
Handlers were found by their message parameter types, senders by the type each one allocates
(the type's pool handle, matched to the handle its own clone method loads), and every cmd id
below matches the constant the class's cmd id getter returns in the 7.2 binary (50 of 50, plus
the five team builder messages further down). The 7.2 dump names none of these messages, so each
carries its obfuscated 7.2 type name until a base name is chosen (open question 1). Field names
come from the dump's names for the same obfuscated field token elsewhere in 7.2, which holds
within one version; unnamed fields show only number and type. "Raises" names the client notify
(the module's own enum, real names in the 7.2 binary) the handler fires.

### Server to client (29)

| 7.2 cmd | 7.2 type | Fields (number, type, dump name) | Reading |
|---|---|---|---|
| 17 | `FMCEJCKNHDN` | 3 fixed64, 9 []`PCIOFMJOGAP` `player_info_list` {1 `uid`, 2 [] `team_info_list`, 3 `state` `IDLE`/`CHANGING_AVATAR`/`READY`, 4 uint32}, 11 uint32 | raises `MpRoundLocked`: the co-op round's player states |
| 303 | `DBBFFJGOIEP` | 2 retcode, 10 `is_new_record`, 11 [] avatar source, 12 []uint32, 13 [] team record, 15 uint32 | raises `RecordCommited`; the settle page keeps it: the record commit reply |
| 1139 | `GNJFJBMEPFH` | 6 retcode | reply |
| 2624 | `PIGNPEMAMLB` | 13 retcode | raises `SetReliquary` (on any retcode, after showing a non-zero one's text): the artifact domain pick reply |
| 3376 | `NIMHKICMKLI` | 1 []uint32, 4 retcode, 13 []uint32 | reply; 14293 raises `PopularOutdate` |
| 4533 | `GFBGHJOGPCM` | 12 [] {1 `uid`, 2 retcode}, 15 retcode | raises `TeamOperateFailed`, tests 14257: the team operation reply |
| 4773 | `DJBCFALLCHF` | 15 uint32 | notify |
| 4791 | `KMIGMCBBBEE` | 1 [] {2 friend brief, 10 {12 `uid`, 6 bool, 7 [] {9 `difficulty`, 6, 8 uint32, 5, 13 bool}}}, 2 retcode | raises `FriendDataUpdate`: the friends' records reply |
| 5027 | `KCGMPOCIJEA` | 4 retcode, 9 []uint32 | raises `AvailableReliquaryUpdate`: the domains open for the artifact claim; with a resident info naming no domain, sends 7624 with the lowest |
| 8055 | `PAGCJIDKCJO` | 6 []uint32 | raises `PopularOutdate`: the popular-character list notify |
| 8502 | `COJMKIFDKLE` | 9 retcode | reply; tests 14293 |
| 9644 | `LLKAANBCDLN` | 3 {3 bool, 5, 8, 9, 10 uint32, 11 uint64} | notify; the module stores the inner message |
| 9785 | `IOOBGELKNKL` | 1 uint32, 10 retcode, 12 uint32, 13 [] {1 `item_id`, 2 `count`} | items reply, tests 14291 (`LEY_LINE_NOT_ACTIVE`): the artifact claim reply (likely) |
| 9814 | `GNCENJPBEBN` | empty | notify |
| 20075 | `KKNJKFOIGIJ` | 8 retcode, 9 {2 {4 `schedule_id`, 12 popular}, 8 [] {13 `schedule_id`, 1 [] avatar source}, 11 [] record}, 11 {12 `uid`, ...}, 15 friend brief | one friend's records reply |
| 20220 | `LBKIOFCHMNN` | 7 [] {1 `uid`, 2 retcode}, 11 retcode | per-player refusal reply; tests 14293 |
| 20472 | `LODOHCKJKKF` | 3 []uint32, 6 retcode, 14 uint32 | reply |
| 21538 | `JEPLODEKHCN` | 7 retcode, 9 resident info | raises `ResidentInfoUpdate`: reply carrying the resident info |
| 21710 | `KKMDHKONBFL` | 1 `transaction` string, 2 fixed64, 4 `stage` `NONE`/`PREPARE`/`BATTLE`, 5 bool, 6 []uint32, 7 []uint32, 9 gallery info, 10 [] team record, 11 [] player state, 12 `difficulty`, 13 `owner_uid`, 14 uint32, 15 [] player brief | raises `DungeonContextUpdate`: the fight's context in the dungeon |
| 25464 | `CHMAEBPJPEI` | 8 []uint32, 9 []uint32, 10 retcode | reply; 14293 raises `PopularOutdate` |
| 25898 | `HLBADAIPFIA` | 7 retcode | reply |
| 26534 | `HBABDAKOPED` | 2 []uint32, 8 retcode | reply; 14293 raises `PopularOutdate` |
| 26544 | `FKBPPJMKPFM` | 1 uint32, 2 bool, 3 `is_new_record`, 4 bool, 5 `is_succ`, 6 []uint32, 7, 8 bool, 9 team record, 11 [] avatar source, 12 `difficulty`, 15 [] team record | **the settle notify** (below) |
| 26896 | `ELOEHJBGENJ` | 11 retcode | reply |
| 28019 | `BNAGGIBOBEE` | 8 retcode, 11 [] {9 `uid`, 12 uint32} | raises `PlayerInfoUpdate` |
| 28464 | `FIIGCHHMLHC` | 5 resident info | raises `ResidentInfoUpdate`: the resident info notify |
| 28510 | `OONCDMFLAKM` | 4 retcode | raises `TeamCreated`, tests 14274 (`PICK_UP_AVATAR_NUMBER_NOT_ENOUGH`): the team create reply |
| 29523 | `HBNKNBBHOJJ` | 1 retcode | reply |
| 29973 | `ILEKNHDFPDB` | 4 retcode, 10 []uint32 | reply; tests 14293 |

### Client to server (21)

| 7.2 cmd | 7.2 type | Fields | Sent from / reading |
|---|---|---|---|
| 158 | `HFPCMAKICNO` | empty | |
| 260 | `BNJGBIGBFMM` | 4 uint32 | the main page |
| 1404 | `EIOIIPLMJEK` | 7 bool, 9 []uint32 | |
| 1516 | `EKIONIHBGKA` | empty | the main page |
| 1680 | `IDPFINBKNBA` | empty | the main page |
| 2440 | `BAACGBEOJKB` | 15 uint32 | the main page and the level page |
| 2524 | `ALJPHADPDGL` | 3 uint32 | the friend dialog (a friend's records, likely) |
| 4986 | `PHONHPLFIGG` | empty | the review page, when it opens |
| 6042 | `KEDNMKDFBKC` | 9 []uint32, 12 bool | |
| 6947 | `GJLLGJLCAPF` | 1 uint32 | |
| 7624 | `BDCCJKEDKCD` | 9 uint32 (a `LeyLineReliquary` id) | the artifact domain pick: a domain's click on the domain page, and the 5027 handler |
| 9475 | `NGHNAAAEHJD` | 3 bool, 13 []uint32 | |
| 20391 | `BNMOAILPKCC` | 2 []uint32 (popular), 4 `difficulty`, 5 bool, 13 [] team (6 [] {10 `avatar_id`, 5 bool}) | **the team confirm** (below) |
| 21181 | `GDOHIHDCLIO` | 5 bool, 6 []uint32 (popular), 12 team, 13 uint32 | one co-op team slot: the sender writes its index plus one at 13 |
| 21749 | `ELMJDKEMLOB` | 6 `difficulty` | |
| 22026 | `OJIHGNOBEJC` | 1 resin cost type (`NORMAL`, `CONDENSE`, `REUNION_PRIVILEGE`, `OP_ACTIVITY`, `MATERIAL`, `FRAGILE`, `TIMING`, `HCOIN`), 4 uint32 | the artifact claim (likely) |
| 22737 | `KGHPKGHBFEL` | 10 []uint32 | |
| 25226 | `JIOMMKDKNAA` | empty | |
| 26138 | `HCPCKNCIKPN` | 2 []uint32, 3 bool, 7 [] team, 15 []uint32 (popular) | |
| 27097 | `DMIPHJIAHLO` | 2 `difficulty`, 12 [] team | a second team-with-difficulty request, from the team list view |
| 29787 | `MMADFBCMHPL` | 6 {oneof: 1 `invite_op` {1 []uint32, 2 uint32}, 2 `leave_op`, 3 `kick_op` {1 uint32}, 4 `reply_op` {1 `is_accept`}, 5 `set_team_op` {1 [] team}, 6 `set_player_state_op` {1 `state`}} | **the team builder operation** |

"Popular" marks the uint32 list the module copies from its own popular-character set: the
requests carry the list the client last saw, and the replies test for 14293, the refusal that
list is stale.

### The team builder (5)

The co-op team builder's notifies are handled by the generic multiplayer module, not by
`CBPJDAJJCJC`. They carry the builder's world type (`LEY_LINE_CHALLENGE_WORLD`,
`LEY_LINE_CHALLENGE_NEXT_ROUND`), and the builder's table, `DungeonTeamBuilderExcelConfigData`,
holds only the six Stygian Onslaught difficulties:

| 7.2 cmd | 7.2 type | Fields | Reading |
|---|---|---|---|
| 558 | `EKHLDIHBPHG` | 1 world type, 8 `owner_uid`, 11 {6758 `ley_line_challenge_detail` {11 `difficulty`, 4 uint32}}, 12 fixed64, 14 [] player state | the builder's state |
| 1560 | `PCGEJPGLGGM` | 8 dismiss reason (`NORMAL`, `OWNER_LEAVE`, `ACTIVITY_CLOSE`), 10 world type | raises `DungeonTeamBuilderDismiss` |
| 1987 | `EAFAKNIMFAD` | 4 bool, 5 world type, 9 uint32, 11 `is_accept` | raises `DungeonTeamBuilderPlayerReply` |
| 24638 | `HNOHJGBPHPI` | 9 leave reason (`NORMAL`, `KICK`, `DISCONNECT`, `JUMP_SCENE`), 10 uint32, 13 world type | a player left |
| 28561 | `LECHBIJILAO` | 2 uint32, 5 the same detail as 558's 11, 11 fixed64, 14 world type, 15 uint32 | |

Every builder action goes up as 29787. No other builder request was found.

### The data: `LeyLineChallengeDetailInfo`

The mode has no data notify of its own: like every activity, its state rides in `ActivityInfo`
(field 90, `ley_line_challenge_detail_info`, named in the dump) through `GetActivityInfoRsp`
(26746) and `ActivityInfoNotify` (3191). The 7.2 type is `PBODLBEGGNO`:

```text
2   AOABOCNBNBH   a record
3   []HIJKGLDEIHA difficulty_info_list   {6 difficulty, 4 []uint32, 10 []uint32}
4   bool          is_reliquary_reward_open, the artifact claim's switch (below)
5   uint32
6   uint32
7   uint64
9   bool
10  AOABOCNBNBH   a record
12  []AOABOCNBNBH
13  CFFHABAFOEO   the resident info (below)
14  []LEHDGEOLADP {6 difficulty, 7 avatar_id_list, 14 uint32}
```

A record (`AOABOCNBNBH`): 15 `difficulty`, 11 `schedule_id`, 6 `timestamp` (fixed64), 7
`player_info_list` (uid, nickname, profile picture, online id), 10 [] team record, 14 bool. A team
record (`GLKEKOKJLJP`): 1 `is_finished`, 3 `cost_time`, 9 `team_info_list` (uid and the
characters shown), 13 `equip_guid_list`, 4 a nested message of four numbers, 15 uint32. Which of
fields 2, 10 and 12 is the best, the last and the history is open question 4 (records round:
2 and 12 settled, see "Record fields").

The resident info (`CFFHABAFOEO`, raised as `ResidentInfoUpdate`): 3 and 13 [] record, 4
{4 `schedule_id`, 12 the popular characters as show-avatar lists}, 15 [] {13 `schedule_id`, 1 []
{8 `avatar_id`, 1 `source` `MAX_DIFFICULTY`/`MAX_DIFFICULTY_EXTRA`, 13 uint32}}, 2 []uint32, 6
bool, 7, 9, 12, 14 uint32, 10 uint64. Field 9 is the picked artifact domain (see "The artifact
domain pick").

Whether an empty detail opens the page or leaves it blank was not read statically; it is the
first in-game check below.

### Record fields

Read statically from the 7.2 client for the records round. The detail's parser (0x14C658800)
puts 2 at instance 0x20, 3 at 0x38, 4 at 0x5D, 5 at 0x58, 6 at 0x48, 7 at 0x50, 9 at 0x5C, 10 at
0x18, 12 at 0x40, 13 at 0x28 and 14 at 0x30. The record's parser (`AOABOCNBNBH`, 0x14C9B1650):
6 at 0x30, 7 at 0x18, 10 (the team records) at 0x20, 11 `schedule_id` at 0x2C, 14 at 0x38 and 15
`difficulty` at 0x28. The team record keeps `is_finished` (1) at 0x38 and `cost_time` (3) at
0x34.

- **12, one record per difficulty.** `BIHFOKBIEMP.DNFOBIDFGEC` (0x147E28DE0) returns the first
  entry whose difficulty matches, without looking at its season; `BLINFEEMNLM` (0x147E28F70) sums
  its team records' `cost_time`, clearing its "finished" flag when any team record is not
  finished, and the difficulty list item (0x149C52000) shows that sum with one of two formats by
  the flag. 0x14C6B9D20 shows the entry of the highest difficulty whose difficulty row has its
  bool at 62. Since no season is checked, the server sends only the current
  season's entries.
- **2, the season's record.** `KIBFIKGAKCC` (0x147E278D0) reads it only while its `schedule_id`
  is not 0, and returns its difficulty, its team records' summed `cost_time` and its bool at 14;
  the activity entry (0x14F055490) shows them as a medal (0x147E25C60) and a time, as a friend's
  profile shows `SocialDetail` 37 and 38. No season is checked here either.
- **10.** No reader found: none of the detail getter's (0x147E26D50) callers read so far, nor
  the two other casts outside the class's own codec (0x147E278D0, 0x15291E810), reads 0x18; one
  caller, 0x147E29BA0 (a 7 KB method), was not read. Left unmapped.
- **5, 6, 7, 9, 3 and 14.** 5 (0x58) and 6 (0x48) feed the reward views (0x151746D20,
  0x151747700, 0x14B730BE0), 7 (0x50) a view opener (0x147BF14B0); not read further, not mapped.
- **The resident info** (`CFFHABAFOEO`, parser 0x15293E460): 2 []uint32 at 0x38, 3 [] record at
  0x18, 4 the popular info at 0x28, 6 bool at 0x48, 7 at 0x50, 9 the picked domain at 0x44, 10
  uint64 at 0x58, 12 at 0x4C, 13 [] record at 0x30, 14 (the unlock value) at 0x40, 15 at 0x20.
  `DIJBPCEGHFP` (0x147E26050) finds a team record in 13 by season (the current one when none is
  given), difficulty and the team record's uint32 at 0x30, so 13 is the per-season history.

### Start, fight and settle

- **Team confirm (20391).** Sent from the team page with the difficulty (4) and one list per
  team (13; each slot an `avatar_id` at 10 and a bool at 5). The sender adds the popular list (2)
  and sets 5 only when the difficulty row has `OFCDLGCAOMF` (difficulties 1 to 5); from the rows
  with `CFAGJHMBDPP` (4 up) a client-side setting also has to allow it. Which reply
  answers it is not settled (open question 2); 28510 (team created, tests
  `PICK_UP_AVATAR_NUMBER_NOT_ENOUGH`) and 20220 (per-player refusals) are the candidates.
- **Fight.** The dungeon (20000 to 20002, scenes 30002 to 30004) passes on
  `DUNGEON_COND_FINISH_CHALLENGE` (pass cond 173) and never shows the dungeon settle UI
  (`SETTLE_UI_NEVER_SHOW`). Two client galleries frame it, `GALLERY_TYPE_LEY_LINE_CHALLENGE_PREPARE`
  (178) and `_BATTLE` (179); 21710's stage (`PREPARE`, `BATTLE`) and its gallery info (9) follow
  them. The combat end reason `COMBAT_END_LEY_LINE_CHALLENGE_ROUND_END` (19) ends a round.
- **Settle (26544).** The settle page's context is built from this notify and keeps 303 beside
  it. It carries `is_succ` (5), `is_new_record` (3), the `difficulty` (12), the cleared team
  record (9, its `cost_time` the clear time) and the per-team records (15), and the characters
  the clear qualified (11, with `MAX_DIFFICULTY` or `MAX_DIFFICULTY_EXTRA`). `DungeonSettleNotify`
  has no ley line case in 7.2.
- **Scoring.** The score is the clear time: the team record's `cost_time`. The difficulty rows'
  watchers pay on clearing a difficulty, the sixth twice (any time, and within 180 s, its
  `TimeLimit` row). Friends see `ley_line_challenge_last_difficulty`, `_last_best_time` and
  `_last_schedule_id` on `SocialDetail` (37 to 39, read from the client in "Friend profile").

Other 7.2 values the build needs: watcher triggers `TRIGGER_LEY_LINE_CHALLENGE_FINISH_DIFFICULTY`
(5701; params difficulty, time limit, a flag) and `_CONSUME_RESIN` (5702); quest cond
`QUEST_COND_FINISH_ANY_LEY_LINE_CHALLENGE` (152); item limit 5701; action reasons 1202 and 1203
(`LEY_LINE_CHALLENGE`, `_EXTRA`); match sub type 25 (general match 103801, MP-42); dungeon entry
type 18; chat channel 11; retcodes 14251 to 14267 (team builder) and 14271 to 14293 (the mode),
14251 to 14267 already in base.

### Friend profile

The 7.2 `SocialDetail` parser (0x14D04C470) reads 37 (tag 296), 38 (304) and 39 (312) as plain
`uint32`s into the instance at 0xC0, 0xD0 and 0x94: no nested message. The profile page builds one
value from a friend's `GetPlayerSocialDetailRsp` (0x14B748400) and the same value from the
player's own data (0x14B749C60):

- From a friend: when 39 equals the current season's schedule id (0x147E279C0, the client's own
  schedule), the page takes 37 as the difficulty, 38 as the time and 40 (a bool at 0xC5) as the
  medal flag; otherwise all three are 0 and the section shows its empty state (the page,
  0x147FCFC00, tests the schedule slot). No profile setting gates it: the show-avatar flag (42)
  gates the showcase, not this section, and the Abyss and Theater parts are shown whenever their
  values are not 0.
- From the player's own data: the record of the module's record list (0x30 of its data) whose `schedule_id` is the
  current one; its difficulty, the sum of its team records' `cost_time` (0x147E27700) as the time
  and its bool at 14 as the medal flag. So 38 is in seconds, as `cost_time` is.
- The medal icon getter (0x147E25C60) takes the difficulty and the flag; the flag picks the
  second icon only on difficulty 6, the one with a time limit.

Field 40 is not mapped: what sets it is the record's bool at 14, which this server does not keep
(open question 13).

### The artifact domain pick

Read statically from the 7.2 client for the domain pick round:

- **The request (7624, `BDCCJKEDKCD`).** Cmd id getter 0x148368B30; writer 0x148368C20 writes the
  uint32 at 0x18 as tag 72 (9) when it is not 0. The module's sender (0x152916B80) allocates it
  through the handle its clone (0x148368A10) loads and stores its argument at 0x18. Two callers:
  the domain page's click (0x147534DF0), which sends the domain item's `LeyLineReliquary` row (its
  setup, 0x147535130, looks the row up by id and the row's dungeon from its `dungeonId`) only when
  that id is in the module's open domain list (0x147E27530 walks the list at 0x28 of the module);
  and the 5027 handler (0x15291C9A0), which replaces that list with 5027's 9, raises
  `AvailableReliquaryUpdate` and, when the list is not empty, the module holds a resident info
  (0x60) and that resident info's uint32 at 0x44 is 0, sends 7624 with the list's lowest id (the
  handler sorts the list first).
- **The reply (2624, `PIGNPEMAMLB`).** Cmd id getter 0x152886280; parser 0x152886120 reads tag 104
  (13) into the int32 at 0x18. The handler (0x15291BF10) shows a non-zero retcode's text, then
  raises `SetReliquary` either way; it does not touch the resident info. Paired with 7624 by that
  notify's name only.
- **The saved pick.** The resident info's writer (0x15293DB60) writes the uint32 at 0x44 as tag
  72 (9). The detail's writer (0x14C659250) writes the resident info (class handle 0x1458B8630,
  instance 0x28) as tag 106 (13). The module's setter (0x1529197B0) copies a resident info into
  its own (0x60) and raises `ResidentInfoUpdate`; it is called by the 28464 and 21538 handlers
  and by 0x15291E810, which takes detail 13 of the 5701-type activity (5269) whenever the
  client's activity info events (716, 720) name the activity. So an `ActivityInfoNotify`
  carrying the detail refreshes the pick.
- **The open list (5027, `KCGMPOCIJEA`).** Cmd id getter 0x14A910E00; the parser (0x14A910D10)
  reads tag 32 (4) into the int32 retcode at 0x20 and tags 72 or 74 (9, packed or not) into the
  uint32 list at 0x18. The handler shows a non-zero retcode's text and returns, and keeps no
  request state, so 5027 may arrive unasked. The 7.3 client asks for it with
  `LeyLineChallengeGetAvailableReliquaryReq` (2967, no field; open question 2);
  which domains official lists is server-side (079).
- **The claim (22026, `OJIHGNOBEJC`).** Cmd id getter 0x14AD96620. The module's sender
  (0x1529206B0) allocates it through the handle its clone (0x14AD96930) loads and stores its two
  arguments at 0x1C and 0x18, which the writer (0x14AD96730) writes as tag 8 (1, the 7.2
  `ResinCostType`) and tag 32 (4, a uint32), each only when not 0. The sender's only reference
  is the method table, so its callers and what 4 holds were not read.
- **The claim reply (9785, `IOOBGELKNKL`).** Cmd id getter 0x15093B190; the parser (0x15093AFF0)
  reads tags 8 (1, a uint32 at 0x28), 80 (10, the int32 retcode at 0x20), 96 (12, a uint32 at
  0x24) and 106 (13, an `ItemParam` list at 0x18). The handler (0x15291BA70) shows 14291's own
  text or any other non-zero retcode's and returns; on 0 it gathers the items by id
  (0x152918020) and opens a reward view built (0x151746E20) from fields 1 and 12. Paired with
  22026 by shape alone.

## Client tables

`BIHFOKBIEMP` reads seven tables; each one's config class has the same obfuscated column names as
one pack table. Every table below is in the 7.2 pack; most columns are obfuscated and are read
from values.

| Table | Rows | Key | Columns |
|---|---|---|---|
| `LeyLineChallenge` | 13 | `scheduleId` (5269001 to 5269013) | begin (`AEJFHOCGHFK`) and end (`ABOANGKBLMB`) time strings, six weeks apart; `levelIdList` (six levels); `challengeNameTextMapHash`; `DOOBEAIAEHK` [1, 2, 3]; `FFJPPJPBOHM` the resin watcher 1526911; `DIJKAKEPGPK` 10 |
| `LeyLineDifficulty` | 6 | `id` (1 to 6) | `DMHDLDLNKBI` 1001 to 1006 (the team builder row), `JNNKOLOIOMP` 20003 to 20005 on the first three, medal icons, the limit texts, flags (`OFCDLGCAOMF` on 1 to 5, `CKGLJGJAOPM` from 3, `CFAGJHMBDPP` from 4, `CCILCCJFLHB` on 6), `BIHODGKAKBP` 3 to 5 from 4, `AAAEBAFNFID` `TimeLimit` and `MFPDMLDFFOC` 5 on 6 |
| `LeyLineLevel` | 78 | `id` (schedule index and difficulty) | `AOGHKCFKBBC` the difficulty, `reviseLevel` (39, 69, 89, 99, 104, 109), `DIBOJPCFGLL` three level config ids (the season's three bosses), `watcherList`, `NICGDALFBHE` [0] or [180], `OBAOLOCNHOG` two id lists |
| `LeyLineLevelConfig` | 87 | `id` | one boss: `levelNameTextMapHash`, the monster icon, five text lists, `IBNOACHHDBK` element advantage labels |
| `LeyLineDungeon` | 3 | `id` | `dungeonId` 20000 to 20002 and two ids each (83301 to 83306) |
| `LeyLineReliquary` | 22 | `id` (1 to 22, the id 7624 and 5027 carry) | `dungeonId` (an artifact domain), `AOCJHDDLALO` an order, `iconHash`, a flag (`OLMJNCMJGJH`, true on every row) |
| `LeyLineChallengeConst` | 1 | | `activityID` 5269, the entry worktop gadget 73051004, three dungeon pictures, and numbers (1200, the resin watcher's progress, among them) |

Outside the seven: `DungeonTeamBuilder` (6 rows, 1001 to 1006: the difficulty name per builder
row), the activity row (5269, dungeons 20000 to 20002, watchers 1526901 to 1526907 and 1526911),
its watchers in `NewActivityWatcherConfigData` and the three dungeons.

In November 2026 the current season is 5269013 (2026-11-11 to 2026-12-23).

## Design

### Where it lives

`crates/open-shen-feature-activity`, a kind of 062 (`ley_line.rs`, its `KIND` in `KINDS`): the
mode is an activity type whose detail rides in `ActivityInfo`, and its watchers, schedule and
rewards are 062's (orchestrator assumption, q273, open question 7). `NewActivityType` gains
`LeyLineChallenge` at its 7.2 client code 5701, the only way `KINDS` keys a post-3.4 type. The
tables are 017's `ActivityTables.ley_line` (`LeyLineTables`: the season, level and dungeon
tables, read by obfuscated column where the pack keeps it, each column pinned by a loader test),
not an area of their own, as the other kinds' tables are. The overlay round adds three optional
server resources to `LeyLineTables` (absent: empty; `deny_unknown_fields`, a repeated key fails
the load; `079#stygian-onslaught-bosses-and-rewards`):

- `fights`, `Server/LeyLineFight.json`, keyed by (`scheduleId`, `difficultyId`,
  `levelConfigId`): one boss of a season and difficulty, its `levelId`, `sceneId`, optional
  `dungeonId`, `monsters` (`round`, `wave`, `groupId`, `configId`, `monsterId`, `level`,
  `affixIds`), `challenges` (`round`, `challengeId`, `groupId`, `paramIds`) and `galleryIds`.
  `round` is the team that met the monster or challenge on the difficulties with several teams,
  1 the first; it is optional and reads 0 when absent.
- `popular_avatars`, `Server/LeyLinePopularAvatar.json`, keyed by `scheduleId`: the season's
  popular characters (`avatarIds`).
- `reliquary_drops`, `Server/LeyLineReliquaryDrop.json`, keyed by (`reliquaryId`, `costType`):
  an artifact claim's items (`itemId`, `count`, `weight`) per domain and resin cost type, with
  the domain's `dungeonId` and the `claims` counted. Read by the artifact claim, which falls back
  to the domain's statue drop without a row (q337 assumed); its `reliquaryId` is the
  `LeyLineReliquary` id the domain pick (7624) carries.

The team confirm's handler and the dungeon settle live in the game seam (`seam/ley_line.rs`),
since feature-activity does not reach 050.

### Types

```rust
/// The fight a confirmed team entered, kept on the dungeon's scene until it settles.
pub struct LeyLineFight {
    /// The record a new best resends, even once the activity closed.
    pub activity: ActivityId,
    pub schedule_id: u32,
    pub difficulty: u32,
    pub teams: Vec<Vec<AvatarId>>,
}

// ActivityDungeon gains LeyLine(LeyLineFight).
```

The picked artifact domain is the activity record's detail, `LeyLineDetailBin` in
feature-activity's save proto, in `reliquary_id` (a `LeyLineReliquary` id, 0 before any pick).
The clears are per player (q365): one `LeyLineClearBin` per season and difficulty (the fastest
clear, its teams and when) in the `feature-activity/ley-line-clears` part (`LeyLineClears`,
`LeyLineClearsCompBin`), since each season's 5269 calendar entry is a new schedule whose record
starts with an empty detail and would drop the clears the unlock value counts. A save from before
the part keeps them in the detail's `best_clears`; the player's spawn (`migrate_clears`, before the
login's calendar refresh can drop that record) moves them into the part. Only a new record
rewrites the part. The last record
waits for the detail fields that would carry it (open question 4).

### Behaviour

```rust
/// The season whose window holds `now`, begin inclusive and end exclusive.
pub(crate) fn current_schedule<'a>(
    rows: impl IntoIterator<Item = &'a LeyLineScheduleRow>,
    zone: TimeZone,
    now: UnixMillis,
) -> Option<&'a LeyLineScheduleRow>;

/// The season's level of `difficulty`, by the level row's difficulty column.
pub(crate) fn level_for<'a>(
    schedule: &LeyLineScheduleRow,
    levels: &'a Table<LeyLineLevelRow>,
    difficulty: u32,
) -> Option<&'a LeyLineLevelRow>;

/// One team per battlefield, each one to four owned avatars; no team keeps the current one.
pub(crate) fn validate_teams(
    teams: &[Vec<AvatarId>],
    rules: TeamRules, // max_teams: the level's bosses; exclusive_avatars: the row's flag
    owned: impl Fn(AvatarId) -> bool,
) -> Result<(), Retcode>;

/// One of the season's `LeyLineDungeon` arenas at random, else the difficulty row's dungeon.
pub(crate) fn dungeon_for(
    tables: &LeyLineTables,
    schedule: &LeyLineScheduleRow,
    difficulty: u32,
    rng: &mut WorldRng,
) -> Option<DungeonId>;

/// Keeps the faster clear of its season and difficulty; true when `clear` is a new record.
pub(crate) fn record_clear(detail: &mut LeyLineDetailBin, clear: LeyLineClearBin) -> bool;

/// Records round: `schedule_id`'s best clear per difficulty, ascending (12), and the hardest (2).
pub(crate) fn season_records(clears: &[LeyLineClearBin], schedule_id: u32) -> SeasonRecords;

pub fn start_ley_line(world: &World, player: Entity, req: &LeyLineChallengeConfirmTeamReq,
    rng: &mut WorldRng)
    -> Result<DungeonStart, Retcode>;
pub fn fight_won(world: &mut World, player: Entity, fight: &LeyLineFight, cost_time_s: u32);
pub fn fight_lost(world: &mut World, player: Entity, fight: &LeyLineFight);

// game seam
/// From the attempt's first challenge start when one was seen, else from the instance start.
fn clear_time(use_time: Duration, attempt_ms: Option<u64>, fight_ms: Option<u64>) -> Duration;
```

- **Login and refresh.** The kind's `detail` is a `LeyLineChallengeDetailInfo` at field 90:
  which of its fields carry the records is open question 4, so round 1 sets none of fields 2 to
  14. Records round ("Record fields"): `season_records` fills 12 with the kept best clear of each
  difficulty of the current season, ascending, and 2 with the hardest of them; another season's
  clears and no current season send neither, since the client checks no season on either. Each
  record carries `difficulty`, `schedule_id` and one team record (`is_finished`, `cost_time` the
  whole clear, the only time kept; agent pick), and leaves 6, 7 and 14 unset. A won fight that
  keeps a new record resends the detail (`ActivityInfoNotify`) before 26544, so the page shows it
  without a relog (agent pick, as the domain pick resends). From the domain pick round a saved
  pick sets the resident info (13) with only the domain at 9; with no pick the detail carries
  no resident info (unlock fixes: it always carries one, see "Difficulty unlock"). The login burst sends the popular-character list
  notify (8055) empty (L28-3 fix: from feature-activity's burst rank 2300, after the schedule). Overlay round: 8055 carries the current season's `avatarIds` from
  `Server/LeyLinePopularAvatar.json`, empty with no season or no row for it, and the kind's
  `on_start` and `on_daily_refresh` send it too, so a record opening mid-session (level up,
  daily refresh, calendar change) and a new day both get the current list. Records review fix:
  `on_daily_refresh` resends the detail after 8055, so the page does not keep last season's
  records. `ActivityKind` has no season hook; unlock round: a per-player wall timer (see "Season
  handover") resends 8055 and the detail at the 10:00 handover itself. The resident info (13),
  where the client also reads the list, carries none: its other fields are not mapped.
- **Team confirm (20391).** In this order: `IN_LEY_LINE_CHALLENGE` (14271) when the player stands
  in a Stygian Onslaught dungeon; `LEY_LINE_CHALLENGE_MULTI_PLAYER_SINGLE_ENTER` (14283) when the
  world holds more than one player (both from the seam, which sees the scene and the world);
  `LEY_LINE_CHALLENGE_PLAY_NOT_OPEN` (14275) when
  activity 5269 is not opening for the player or no season's window holds now;
  `_POPULAR_AVATAR_CHANGED` (14293) when the request carries any popular character, since the
  list this server sends is empty (overlay round: when the request carries a non-empty list that
  differs from the season's list from the pack as a set, order ignored, agent pick; an empty
  list passes, since whether the client fills it from 8055 or from the detail's resident info
  (13), which this server sends without the list, is unconfirmed, open question 15); `_DIFFICULTY_NOT_OPEN` (14273) when the season has no level of
  that difficulty, or (unlock round) when the player's unlock value is below the difficulty
  row's threshold (see "Difficulty unlock");
  `validate_teams`, after dropping every slot whose `avatar_id` is 0 (an empty slot):
  `_PICK_UP_AVATAR_NUMBER_NOT_ENOUGH` (14274) for an empty team,
  `DUNGEON_TEAM_BUILDER_AVATAR_NUM_EXCEED` (14256) for more than four avatars,
  `DUNGEON_TEAM_BUILDER_AVATAR_REPEATED` (14257) for an avatar twice in one team (from wave 2 also
  in two teams from Menacing, below), then, once every team passed, `_INVALID_TEAM` (14276) for an
  avatar the player does not own;
  `NOT_FOUND_CONFIG` when no dungeon is found. A confirm with no team at all passes: the 7.2
  client sends one from a second path (0x14BF26E40), and the player enters with the current team.
  On success the player enters one of the season's three arenas (`DOOBEAIAEHK`, 20000 to 20002) at
  random, whatever the difficulty and the bosses, and keeps it for the whole run; a season that
  names none falls back to the dungeon of the `LeyLineDifficulty` row (`JNNKOLOIOMP`). It goes
  through 050 at point 0, with the level's `reviseLevel`, and `LeyLineFight` on
  the scene. The reply is 28510 with the retcode. The confirmed teams are
  kept for the record, not fielded. Wave 2 (open question 10): more teams than the level's
  bosses (`DIBOJPCFGLL`, three: one battlefield each) is refused with
  `DUNGEON_TEAM_BUILDER_TEAM_NUMBER_INVALID` (14258) before the per-team checks, and on a
  difficulty whose row sets `CFAGJHMBDPP` (4 to 6, `exclusive_avatars`) a character in two teams
  with `_AVATAR_REPEATED` (14257): the wiki's Menacing-and-up rule, the column that matches it
  being an agent pick.
- **Difficulty unlock (unlock round, open question 5).** The resident info's 14 is the unlock
  value: the hardest difficulty the player cleared in any season, this one's at once: the detail
  that carries a finished clear carries the raised value (settled on 12-24-2026, open question
  5). The client opens a difficulty while it is at least the row's `BIHODGKAKBP`
  (`LeyLineDifficultyRow.unlock_threshold`, 0 when absent), so a clear of 3 opens 4 at once. Its
  check (7.2 0x147E26FC0, 7.3 0x14c1a5f80) returns false with no resident info,
  and with no difficulty row, before any
  compare; the dropdown (0x154169C80) asks it for every row and the difficulty select
  (0x148DFC730) refuses a row it fails. So a detail without a resident info locks every
  difficulty, Normal included. Unlock fixes: the detail always carries the resident info, with
  the picked domain at 9 and the value at 14, either 0 when there is none. With no pick the
  client's 5027 handler then auto-picks the lowest open domain through 7624, which the server
  accepts; a 5027 in the login burst lands before the detail, so the auto-pick rides the 5027
  that follows `GetActivityInfoRsp` ("Auto-pick after the info reply"). The ticked FUT-12 domain
  pick check pointed the other way: its difficulty dropdown was unchanged by a pick, which took
  the detail from no resident info to one. The FUT-12 check for a player with no pick and no
  clear settles it. A confirm below the threshold, or at a difficulty with no `LeyLineDifficulty`
  row (locked as the client locks it), is refused with `_DIFFICULTY_NOT_OPEN` (14273), the
  retcode a missing level draws (agent pick); the season handover's detail resend carries the
  value raised by the ended season's clears.

  ```rust
  /// `season`'s own clears do not count; with no current season every clear does.
  pub(crate) fn unlock_value(clears: &[LeyLineClearBin], season: Option<u32>) -> u32;
  ```

- **Season handover (unlock round).** `ActivityKind` has no season hook, so `ley_line.rs` keeps a
  runtime-only `SeasonWatch` on each player: the season current at its last check and a wall
  timer at the next season edge, armed on spawn and cancelled on leaving (`PlayerPhase::Leaving`).
  An edge is a begin or the second after a listed end. The end's own second (09:59:59) is in no
  season but fires nothing, so a handover straight into the next season resends once at
  10:00:00, not at 09:59:59 with no season and again a second later. When it fires, and on
  `WallClockShifted` (the admin offset moved either way), the season now current is compared
  with the one last checked; a change resends 8055 and the detail, so the page drops last
  season's records and the confirm's popular list follows, then the timer is re-armed from the
  new clock. A forward shift past 10:00 resends at once, before the stale timer would fire; a
  rewind across a handover resends the older season's records. A shift never reaches a login
  before its `PlayerLoginRsp`: the runtime settles the event after the world call that ran the
  login.

  ```rust
  pub(crate) fn next_season_edge<'a>(
      rows: impl IntoIterator<Item = &'a LeyLineScheduleRow>,
      zone: TimeZone,
      now: UnixMillis,
  ) -> Option<UnixMillis>;
  ```

- **Overlay round: what stays unread.** The fight rows' `challenges` and `galleryIds`: the arena's
  galleries are found by scene and type. Their `monsters` are read since the battles round, and the
  claim drops since the claim round.
- **Domain pick (7624, domain pick round).** `on_set_reliquary` answers 2624 with the retcode:
  `LEY_LINE_CHALLENGE_PLAY_NOT_OPEN` (14275) when activity 5269 is not opening for the player;
  `LEY_LINE_CHALLENGE_PARAM_ERROR` (14289) for an id that is no `LeyLineReliquary` row, 0
  included (q335 assumed); `_RELIQUARY_DUNGEON_LOCKED` (14285) stays for a row that exists but
  is not open, which none is today; else the id is saved in `reliquary_id`,
  `ActivityInfoNotify` resends the detail (before the reply, so the client's resident info
  already holds the pick when 2624 raises `SetReliquary`) and 2624 carries 0. Every row counts
  as open: which domains official lists in 5027 is server-side (079), and the flag every row sets
  is not read. No season is needed, and the pick outlives the season, as the detail it rides
  does.
- **Artifact claim switch (L28-6 fix).** The detail's bool at 4 (`is_reliquary_reward_open`)
  is true while activity 5269 is opening for the player, the same check the claim refuses with
  14291, and false on a closed record's detail. The 7.2 client's relic group refresh
  (0x1541649D0) sets `Subpage_Difficulty/Grprelic` (the artifact domain group, its domain button
  and the picked domain's icons) active only while it is true, and shows nothing in its place
  otherwise; the relic red dot (0x147E284E0) needs it beside its own player level check. When
  official clears it on an open activity is server-side (`079#stygian-onslaught-bosses-and-rewards`,
  11-29 line); the client only reads it. Tests: the detail carries it with and without records,
  and not once the activity closed; golden at 4. Wave 2: it is also false outside the season's
  "Disturbance Outbreak", its first `DIJKAKEPGPK` days from the begin (10 in every 7.2 season;
  the Fandom wiki's ten days, when the artifact claim and its domain setting exist; which column
  holds the 10 is an agent pick). The outbreak's end is a season edge ("Season handover"), so the
  detail is resent with 4 false at that moment. Since the domain group hides with 4 false, the
  domain list, a pick on the page and the client's auto-pick ("Auto-pick after the info reply")
  are only reachable during the outbreak; 7624 itself is accepted all season.
- **Open list (5027, q334 assumed).** The login burst and a mid-session opening (after its
  `ActivityInfoNotify`, "Auto-pick after the info reply") send
  `LeyLineChallengeAvailableReliquaryNotify` unasked, retcode 0 at 4 and every `LeyLineReliquary`
  id at 9, the same set 7624 accepts; `on_daily_refresh` does not.
- **Page lists at login (L28-3 fix).** 8055 and 5027 sent from a `Login` hook never reached the
  7.2 client: a fresh login drops every login hook's sends, and on a relog the two landed before
  `PlayerDataNotify`, where the client dropped them (seen for these two only, not checked for
  other messages). So feature-activity's `send_to` drops what its login hook sends (an
  `on_start` of a record opening at login included), and the burst hook `notify_page_lists`
  sends 8055 then 5027 at rank 2300, after the schedule, for an opening record of type 5701. The
  kind keeps an `on_login` hook, silent at login, so a calendar that lands after the login (the
  world's first, `refresh_all` with `first`) still sends both once to a saved opening record it
  keeps (the detail between them since the rv843 fixes). A record opening mid-session still
  sends both, 8055 from `on_start` and 5027 after its `ActivityInfoNotify`. A day's first
  login also sends 8055 after `PlayerLoginRsp`: the daily refresh its restore queues runs
  `on_daily_refresh` once the login is done. The list is the same, so the repeat is kept.
  Tests: the login hook sends neither and the burst both, on a login, a relog and a login that
  opens the record; with no opening record the burst sends neither; a calendar landing after the
  login sends both once. Unlock fixes: the resident info now goes on every detail ("Difficulty
  unlock"), so the rest of this paragraph is history. The resident info still goes
  out only once a pick is saved, so the client's auto-pick (a resident info with no domain) never
  fires and the player picks on the page: an always-present empty resident info would put the
  popular list's other source in play (open question 15). The login send also lands before the
  client's `GetActivityInfoReq`, so it could not auto-pick either way.
- **Auto-pick after the info reply (L32-1 fix).** The 7.2 client's 5027 handler (0x15291C9A0)
  sends 7624 with the lowest listed id only while its module holds a resident info whose domain
  (0x44) is 0 ("The artifact domain pick"); that resident info comes from the detail
  (0x15291E810). The burst's 5027 lands before `PlayerLoginRsp` and the detail only arrives in
  `GetActivityInfoRsp` afterwards, so no burst 5027 can auto-pick, and the client keeps nothing
  across a relog (L32-1 seen in-game: no 7624 over seven logins). Official 3.4 has no Stygian
  Onslaught, so the 7.2 client decides: `on_get_activity_info` is registered with `on_notify`,
  places its reply itself, then sends 5027 (every `LeyLineReliquary` id) when the reply held an
  opening 5701-type record, so the client holds the detail when the list lands. Picked or not:
  the client only auto-picks with domain 0, and a repeat list changes nothing. The burst's 5027
  stays (the L28-3 check reads it). The two pushes outside the burst follow the same rule.
  A record opening mid-session (`refresh` with `Changes` or `Schedule`) ran `on_start` inside
  `open_activity`, before `send_changes`' starting `ActivityInfoNotify`; `on_start` now sends
  only 8055, and `send_changes` ends with `notify_reliquaries_after_info` over the opened
  records, so 5027 follows that notify. A calendar landing after the login (`refresh_all` with
  `first`) sends no info for a record held from the save (only opened or moved records get one;
  an opened one takes the path above and skips `on_login`), so the client may hold no detail;
  `on_login` now sends 8055, the detail (`send_info`, as the daily refresh resends it; agent
  pick) and then 5027. At a real login `on_login` stays silent (`LoggingIn`), the burst sends the
  lists. Tests: the reply is followed by 5027 when it carries activity 5269, and no 5027 follows
  a reply without it (closed or not asked); a mid-session opening and a calendar landing send
  8055, the 5269 `ActivityInfoNotify`, then 5027; harness `request` takes the reply an
  `on_notify` handler placed under the request's `client_seq`.

  ```rust
  pub(crate) fn on_get_activity_info(world: &mut World, ctx: &HandlerCtx, req: GetActivityInfoReq);
  /// From `on_get_activity_info` after its reply, and from `send_changes` after its infos.
  pub(crate) fn notify_reliquaries_after_info(world: &mut World, player: Entity, informed: &[ActivityId]);
  /// `KIND.on_login`: 8055, the detail, then 5027.
  fn send_page_with_detail(world: &mut World, player: Entity, activity: ActivityId);
  ```
- **Artifact claim (22026, claim round).** The seam's `take_reliquary_reward` answers 9785, in
  this order: `_LEY_LINE_NOT_ACTIVE` (14291) when activity 5269 is not opening (agent pick: the
  reply's handler gives 14291 its own text) or, wave 2, outside the outbreak; wave 2, from the
  Fandom wiki's rules (Adventure Rank 45, a Ley Line Blossom after each stage cleared on Hard or
  harder): `_PLAYER_LEVEL_NOT_ENOUGH` (14286) below `LeyLineChallengeConst`'s `EEDEIHKHNPP` (45,
  `LeyLineConstRow.reliquary_player_level`), `NOT_IN_LEY_LINE_CHALLENGE` (14272) without a won
  fight since the last loss, `_RELIQUARY_REWARD_ALREADY_TAKEN` (14288) when that fight's claim
  was paid, `_DIFFICULTY_CANNOT_REWARD_RELIQUARY` (14290) when its difficulty row lacks
  `CKGLJGJAOPM` (set from Hard, `pays_reliquary`); the won fight is a runtime
  `ReliquaryBlossom` on the player, set by `fight_won`, dropped by `fight_lost` and taken by
  `claim_paid` (agent picks: one claim per clear, nothing kept across a relog); wave 2 fixes:
  also dropped by `end_reliquary_claim` when the player leaves any scene (world-scene's
  `player_leaving` hook; only the fight's dungeon can hold one) and on a confirmed fight, so a
  claim from the open world or the next fight is refused with 14272, as the 7.2 code's name
  for it and the wiki's claiming stage (inside the challenge) read; then
  `_PARAM_ERROR` (14289, 14290 before wave 2) with no pick, or a pick with no `LeyLineReliquary`
  row; `NOT_FOUND_CONFIG` (5) for a domain dungeon with no statue cost;
  `_PARAM_ERROR` (14289) for a cost type other than original resin and its stand-ins. The price
  follows 3.4's domain statue (`StatueComp`): the domain dungeon's `statueCostID` and
  `statueCostCount` (20 original resin in the 7.2 pack), or the one condensed, fragile or
  transient resin, or today's primogem resin price, that replaces it. Then the roll. With a
  `Server/LeyLineReliquaryDrop.json` row for the domain and the request's cost type, the row wins:
  each item lands with `weight` in `claims` odds (agent pick), and a stand-in claim rolls its own
  cost type's row once, since that row already counts what one such claim gave. Without one (q337
  assumed), the claim grants what the domain's own statue claim grants for that cost type: the
  dungeon's `statueDrop`, rolled through the statue path's `reward_items` at the player's level,
  once for original resin and `CONDENSED_ROLLS` (3) times for a stand-in, refused with
  `GADGET_INTERACT_COND_NOT_MEET` when the drop can reach loot nobody could pick, as the statue
  is, and with `FAIL`, charging nothing, when the pack's drop table lacks the statue drop
  (`LeyLineReliquary` 12 to 22 in the 7.2 pack: `079#drop-trees`). An empty roll is `FAIL`, the
  loose bag check runs, the cost is paid and the items granted under
  `ACTION_REASON_LEY_LINE_CHALLENGE` (1202) at item limit `NORMAL_DUNGEON` (the statue's; agent
  pick), and 9785 carries 0 and the rolled items. The statue's drop info notify and its
  claim events are not sent: 9785 is the claim's own reply. 22026's field 4 is not read and
  9785's 1 and 12 stay 0; the trial character refusal (14287) is not built (open question
  16).

```rust
// feature-activity
pub struct ReliquaryClaim {
    pub dungeon_id: DungeonId,
    pub drops: Option<LeyLineReliquaryDropRow>, // None: the seam rolls the statue drop
}
pub fn reliquary_claim(world: &World, player: Entity, cost_type: ResinCostType)
    -> Result<ReliquaryClaim, Retcode>;
pub fn roll_reliquary_items(drops: &LeyLineReliquaryDropRow, below: impl FnMut(u32) -> u32)
    -> Vec<ItemCount>;

// game seam
fn take_reliquary_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: LeyLineChallengeTakeReliquaryRewardReq,
) -> LeyLineChallengeTakeReliquaryRewardRsp;
```

```rust
pub(crate) fn on_set_reliquary(
    world: &mut World,
    ctx: &HandlerCtx,
    req: LeyLineChallengeSetReliquaryReq,
) -> LeyLineChallengeSetReliquaryRsp;
```

- **Settle (rounds 1 to 3, replaced by "Battles").** On 050's `DungeonSettled` for a scene holding `LeyLineFight`, only the instance's
  creator (the confirming player) settles, and only while among the settled players. A success
  records the clear (`record_clear`, under the fight's own activity id, so a clear that settles
  after the activity closed is still kept while its record exists) and sends 26544 with `is_succ`,
  `is_new_record`, the difficulty and a team record carrying `is_finished` and `cost_time`. A
  0-second clear is sent but not kept (the clock never ran). Any other end (all dead, time out,
  a give up, a leave) sends 26544 with `is_succ` false, `is_new_record` false, the difficulty and
  an empty team record, and keeps nothing. A teleport or logout out of the domain despawns its
  scene, whose settle event is delivered after the scene is gone, so the seam keeps the fight of
  a running scene at its despawn and settles from that. The clear time runs from the first
  `ChallengeStarted` in the scene since the instance (re)started, else from the instance start;
  how official measures it is server-only (079). The dungeons' fights are server-only data (079),
  so no fight finishes today.
- **Friend profile (round 3).** `ley_line_profile(world, player) -> Option<LeyLineProfile>`
  (`schedule_id`, `difficulty`, `best_time_s`) reads every Stygian Onslaught record, open or
  closed, and `profile_record` picks the latest season's hardest clear with its time (agent pick:
  the client shows one record per season, and the names say "last"). The game's brief publish
  adds it as three `BriefStat`s (common's `LEY_LINE_DIFFICULTY` 2, `LEY_LINE_BEST_TIME_S` 3,
  `LEY_LINE_SCHEDULE_ID` 4), and republishes after every won fight; feature-social's
  `social_detail` fills 37 to 39 from them, 0 without them. The client hides a record of another
  season, so a past season's record needs no check here. The own uid's detail is built from
  feature-social's `brief` alone, as its home and co-op parts are, so it carries none; the 7.2
  own profile reads its own data, not that detail.
- Not built in the domain pick round: the resident info's other fields. Built in the claim round: 5027 sent unasked and the artifact claim.
- **Watchers (wave 2).** Both 7.2 trigger types are player-watcher leaves (recovered). A won
  fight reports `TRIGGER_LEY_LINE_CHALLENGE_FINISH_DIFFICULTY` (1526901 to 1526907) with its
  difficulty and clear time: a watcher moves when the difficulty is its param 0 or harder (the
  Fandom wiki's "on X or higher difficulty" and the client tutorial's "rewards from the
  difficulties below") and, with a param 1, the time is 1 to that many seconds (Dire within 180 s;
  a 0-second clear proves no time). Param 2, 1 on 5 and 6, is the wiki's "in single-player mode",
  which every fight is while co-op entry is refused (14283), so it is not read. A paid artifact
  claim reports `TRIGGER_LEY_LINE_CHALLENGE_CONSUME_RESIN` (1526911, 1200) with the original resin
  it is worth: the statue's cost (20) times its rolls, so 20 for original resin and 60 for a
  stand-in (the wiki's Dire Prestige, which names 60 for condensed; the client tutorial's 40 for
  condensed predates the triple claim, agent pick). Every 120 of it in a season brings one more
  artifact, always of five stars and of the claimed domain's sets, under reason 1203; the detail
  carries the count and the part already rewarded. The watchers finish once per activity record, so they renew
  only with a new 5269 schedule: the pack's calendar (`Server/ActivitySchedule.json`) lists 5269
  under the current season's own schedule id (5269013), so each season takes its own entry and
  opens a fresh record. That fresh record starts with an empty detail, so the clears live in the
  per-player `feature-activity/ley-line-clears` part ("Types"): past seasons' clears, the unlock
  value built on them and the profile survive a new calendar entry, as official keeps them.

  ```rust
  fn cleared(config: &WatcherConfig, clear: &(u32, u32)) -> Option<Step>; // (difficulty, cost_time_s)
  pub fn claim_paid(world: &mut World, player: Entity, resin: u32);
  ```
- Not built in round 1: the watcher `TRIGGER_LEY_LINE_CHALLENGE_FINISH_DIFFICULTY` (built in
  wave 2, "Watchers (wave 2)"), the `SocialDetail` fields 37 to 39 (built in round 3, "Friend
  profile (round 3)"), co-op (the team builder, 21181), friend records, the artifact claim (built
  in the claim round) and the other requests. Still not built: co-op, friend records and the
  requests whose replies are not paired (open question 2), so no plain refusal can be answered
  either; they stay unanswered.

### Battles

Read from the 7.3 client (module `GMODFLAEGMJ`, addresses of that version), which is the target;
7.2 has the same flow under its own ids. The names are in the protocol's `names.toml`. The exit
came first and alone: every arrival in the domain got a context, which the run below now fills.

**The context.** `LeyLineChallengeContextNotify` (7.3 3815, 7.2 21710) is what the exit button, the
key gadget, the exit gadget and the round page read. While the client holds none, the exit path
(0x14deee190) returns before it opens anything, so nothing is sent. With one:

- in `PREPARE`, or for anyone but the owner, the button opens the record dialog, and its confirm is
  `PlayerQuitDungeonReq` with `is_quit_immediately` (0x1488c94a0), answered since plan 050. With
  activity 5701 missing or finished it is `DungeonDieOptionReq` with option 2, answered too. The
  dialog needs a `difficulty` that the season has;
- in `BATTLE` the owner gets Continue, Restart (solo only, `LeyLineChallengeRestartBattleReq`, 7.3
  6596) and Terminate (`LeyLineChallengeQuitBattleReq`, 7.3 27135). Terminate ends the battle, not
  the dungeon: the player is back at `PREPARE` and leaves from there.

The server sends it on every arrival in the arena, a relog's and a guest's included, and to the
owner at each stage change. An arena entered with no run (a GM's `dungeon`, a run lost to a server
restart) gets a bare one at Normal, so its exit opens too. `player_list` holds the owner alone: two
entries switch the client to the co-op round pages.

**A run.** `Run` sits on the arena's scene from the confirm. Its stages:

1. `Prepare`: the prepare gallery runs and the key gadget (73051002) stands in the middle. It opens
   the client's round page, whose start sends `LeyLineChallengeStartRoundReq` (7.3 24444: the
   battlefield, and the team unless the difficulty is exclusive).
2. `Heading`: the player enters the dungeon again as a new scene (`enter_again`, plan 050), with the
   battlefield's team, healed and without energy. The client has to load the level: the prepare
   gallery's team ability sets the play mode `ForbidenSkillAndAttack` and nothing in it sets it back.
   The client keeps its play modes on a level manager (7.3 `PJGHCBJJEOM`) that only a level load makes
   anew, and `ENTER_GOTO` (0x147f8fb80) loads none, while `ENTER_DUNGEON` (0x147f8b640) does. Official
   starts a battle so too, with the whole enter info.
3. `Caged`: on arrival the battle gallery starts its 5 s prepare, the cage gadget (70310054) holding
   the player at the born point.
4. `Fighting`: the gallery starts, the cage goes and the boss appears at its row's monster, level and
   affixes. 600 s up to Hard, 120 s from Menacing (the wiki; no client column holds them).
5. The boss's death wins. The gallery running out, its client exit, the whole team down, Terminate
   and leaving the dungeon each lose. Either way 26544's twin (`LeyLineChallengeSettleNotify`)
   carries every battlefield's record, the arena returns to `Prepare` without a reload and the team
   stands up healed. Once all three battlefields are won the exit gadget (73051012) appears.

The dungeon itself settles only when the player leaves, as a cancel. Its settle page is never shown.

A lost battlefield no longer ends the artifact claim of the one won before it; leaving still does.

**Records.** `Rounds` keeps each battlefield's fastest win per season and difficulty across entries
(`LeyLineRunBin`, in the `ley-line-clears` part). The challenge's time is the sum of the three, and
a clear exists once all three are won. From Menacing up a win whose team or equipment differs from
the battlefield's record, or shares a character, weapon or artifact with another battlefield, is not
kept at once: the settle notify offers it in `team_record` with its `round` and lists the
battlefields it would wipe, the settle page asks, and `LeyLineChallengeCommitRecordReq` (7.3 23344)
takes it. `LeyLineChallengeChangeTeamReq` (7.3 24017) sets every battlefield's team between battles
and wipes the records it names. A clear of Dire within its level's 180 s sets `is_higher_medal`.

**Bosses.** `Server/LeyLineFight.json` names each battlefield's boss. The rows were already loaded
but only their dungeon was read: nothing spawned their monsters, and the three arena groups were
empty. The boss now takes its monster's entry in the arena's group script, for its stance and AI,
at the row's config id. The row's level is final, so the dungeon's revise level is taken off before
the spawn adds it. A battlefield without a row starts nothing.

**Seasons.** A season's window is in the client's own table, so the game adds a calendar entry for
each season still to end that the calendar has none for (`season_entries`, in the daily reset's
zone). An entry for 5269 with the season's id or inside its window stands for it, an operator's
early end included. One stretched past its season's end also keeps the next season out until it is
removed (`open-shen-cli activity calendar remove activity 5269013`).

**Assumed**, since no client code or table settles it:

- the countdown's 5 s. The client's bar (`KMINNFBAOCH`) shows a waiting text until 3 s are left of
  the gallery's `pre_start_end_time`, then 3, 2, 1;
- the battle gallery's end time: official sends none, so what draws the client's time limit is open;
- `stage_begin_time` in milliseconds (no reader found);
- the wind wolf alone stands for the glacial wolf, its own ability summoning the ice one;
- the HP affixes of the derived rows (the resource pack's notes give the rule).

The claim's blossom (gadget 73051003, config id 1002, east of the key) stands from Hard up in the
outbreak while the last win's artifacts are untaken. The client's dialog on it wants Adventure Rank 45
and a non-empty open domain list (5027). A claim opens it (state 1), and it goes five seconds later.

**Left for later rounds**, endgame modes coming after quests and world features:

- [ ] The popular list of the seasons before 5269013 (`Server/LeyLinePopularAvatar.json`), without
  data, so the context, the start and the team change carry an empty one there (079).
- [ ] Co-op: a confirm from a co-op world is still refused with 14283. The client locks a battlefield
  with `LeyLineChallengeLockRoundReq` (7.3 25188), hears `LeyLineChallengeRoundLockNotify`, and its
  leader starts with `LeyLineChallengeStartMpRoundReq` (7.3 4806); the context then lists every
  player in `player_list` and `player_info_list`.
- [ ] The Exalted Ones' boon.

The start, restart and terminate requests have replies that only carry a retcode and are not paired,
so none is sent: the context and the settle notify answer them, and a refusal is only logged.

### Tests

- Unit (battles): feature-activity `rounds.rs` (the fastest win kept, the total, same team, another
  team or gear, sharing battlefields, the commit, the save) and `run.rs` (the settle notify, the
  commit reply, a loss, a team change, the boss of a row, the time limits);
  `season_entries` and the second medal; world-play `start_timed`; the game seam's `battle.rs`
  through the registered handlers in a scripted arena (the context after a confirm, the cage and the
  boss, a win, the exit, the time limit, a fallen team, terminate then leave, leaving in and out of a
  battle, a restart, refused starts, a commit, an arena without a run).
- Unit (feature-activity `ley_line.rs`): `current_schedule` (inside, before the first, after the
  last, the handover second), `level_for` (each difficulty, another season's, a missing one),
  `validate_teams` (owned, none, a repeat, an unowned avatar, an empty team, five avatars),
  `record_clear` (first, slower, equal, faster, another difficulty or season), `start_ley_line`
  (the start into the difficulty's dungeon and the season's first, each refusal, open with no
  season, no dungeon configured, the order when several refusals apply, empty slots dropped),
  `fight_won` (the notify and the record through a relog, a 0-second clear, after the activity
  closed), `fight_lost`, the empty detail and the empty 8055 at login; each table loader against
  a fixture row (resources `ley_line.rs`).
- Unit (overlay round): `popular_is_stale` (same set in another order, both empty, an empty
  sent list, a missing or an extra character); a confirm carrying the season's list or none
  passes and a past season's is refused with 14293; 8055 at login, at the daily refresh and on a
  mid-session opening carries the current season's list, and stays empty without a row; a confirm
  enters any of the season's arenas, or the difficulty's dungeon in a season without one. 017: the three overlays' fixture rows,
  their absence, a repeated key and an unknown field.
- Unit (domain pick round): feature-activity
  `a_picked_domain_is_resent_in_the_detail_and_kept_through_a_relog`,
  `a_domain_outside_the_table_is_refused_and_the_pick_kept`,
  `a_pick_is_refused_while_the_activity_is_closed`,
  `the_detail_opens_the_artifact_claim_with_or_without_records` (no pick; L28-6 fix),
  `the_detail_shuts_the_artifact_claim_once_the_activity_closed` (L28-6 fix); resources
  `a_reliquary_row_reads_its_id_and_domain`.
- Unit (claim round): feature-activity `the_login_lists_every_reliquary_as_open`,
  `an_activity_opening_mid_session_lists_every_reliquary_and_a_closed_one_none`,
  `a_claim_pays_from_the_picked_domain_row_of_its_cost_type`,
  `a_claim_without_a_pick_or_the_open_activity_is_refused`,
  `a_claim_without_a_row_of_its_cost_type_names_only_the_domain`,
  `each_claim_item_lands_with_its_weight_in_the_claims_odds`; game
  `a_reliquary_claim_pays_the_statue_resin_and_grants_its_drop_rows_over_the_statue_drop`,
  `a_reliquary_claim_without_drop_rows_grants_the_domain_statue_roll`,
  `a_stand_in_claim_without_drop_rows_grants_three_statue_rolls`,
  `a_claim_whose_statue_drop_the_drop_table_lacks_fails_and_charges_nothing`,
  `a_reliquary_claim_without_a_pick_or_enough_resin_pays_nothing`,
  `a_claim_cost_is_the_statue_resin_or_its_stand_in_and_refuses_the_rest`.
- Golden (claim round): proto-v72
  `v72_ley_line_challenge_available_reliquaries_take_5027_with_the_ids_at_9`,
  `v72_ley_line_challenge_available_reliquaries_carry_the_retcode_at_4`,
  `v72_ley_line_challenge_take_reliquary_reward_takes_22026_with_the_cost_type_at_1`,
  `v72_ley_line_challenge_take_reliquary_reward_reply_takes_9785_with_the_items_at_13`,
  `v72_ley_line_challenge_take_reliquary_reward_reply_carries_the_retcode_at_10`.
- Golden (domain pick round): proto-v72
  `v72_ley_line_challenge_set_reliquary_takes_7624_with_the_domain_at_9`,
  `v72_ley_line_challenge_set_reliquary_reply_takes_2624_with_the_retcode_at_13`,
  `v72_ley_line_challenge_detail_carries_the_picked_domain_at_13_then_9`,
  `v72_ley_line_challenge_detail_carries_the_open_artifact_claim_at_4` (L28-6 fix).
- Unit (game `seam/ley_line.rs`): `clear_time`; a confirm from inside the fight (14271) and from a
  co-op world (14283); a settle on a win and on a loss, and on a loss whose scene despawned
  first.
- Unit (round 3): feature-activity `profile_record` (the latest season's hardest clear, none)
  and `ley_line_profile` through a closed activity; feature-social `social_detail` with and
  without the stats.
- Golden (round 3): proto-v72 `v72_social_detail_carries_the_ley_line_last_difficulty_at_37`,
  `_best_time_at_38` and `_schedule_id_at_39`, pins of numbers the generator already had.
- Golden: proto-v72 `v72_activity_info_carries_the_ley_line_challenge_detail_at_90`,
  `v72_ley_line_challenge_confirm_team_takes_20391_with_teams_at_13`,
  `v72_ley_line_challenge_confirm_team_reply_takes_28510_with_the_retcode_at_4`,
  `v72_ley_line_challenge_settle_takes_26544_with_the_cleared_team_record_at_9`,
  `v72_ley_line_challenge_popular_avatars_take_8055_with_the_list_at_6`.
- Unit (records round): feature-activity
  `the_season_records_list_each_difficulty_and_the_hardest_of_that_season`,
  `a_season_without_a_clear_has_no_record`,
  `a_new_record_is_resent_in_the_detail_and_kept_through_a_relog` (the resend before 26544),
  `a_zero_second_clear_resends_no_detail`,
  `the_daily_refresh_after_a_season_handover_resends_the_detail_without_its_records`; golden
  proto-v72 `v72_ley_line_challenge_detail_carries_the_best_record_at_2_and_each_difficulty_at_12`.
- Unit (unlock round): feature-activity `unlock_value` (this season's hardest, another season's
  ignored, every season's under `EverySeason`, none), the detail always carrying a resident info
  (0 and no domain without a clear or a pick), a confirm at a gated difficulty refused until
  this season's clears reach its threshold and not opened by a past season's clear, a confirm
  at a difficulty without its row refused, `next_season_edge` (a begin, the second after an
  end, none after the last), the detail and 8055 resent at the handover and not at 09:59:59 or
  before, a forward clock shift past the handover resending at once, a rewind across it
  resending the older season's records, a shift inside one season resending nothing and a leave
  cancelling the season timer; resources `a_difficulty_row_reads_its_obfuscated_dungeon_or_none` with the
  threshold; golden proto-v72 `v72_ley_line_challenge_resident_info_carries_the_unlock_value_at_14`.
- Unit (wave 2 fixes): feature-activity `unlock_value` (past seasons only, every season with no
  current one), a confirm locked until a past season's clear reaches the threshold, the handover
  counting the ended season's clears, an ended claim refused with 14272; game seam a claim after
  leaving the fight refused with 14272 and nothing paid.
- In-game: below, recorded under FUT-12.

## Protocol mapping

The 7.2 dump names `LeyLineChallengeDetailInfo` and `ActivityInfo`'s field 90; every other
message is unnamed, so its base name is an Open Shen name in the protocol's `names.toml`, with
the client reading that backs it (orchestrator assumption, q271). Every field number is read from
the 7.2 client's own parser, writer or codec constructor, not from the obfuscated layouts (009).
Base commands 1889 to 1892, 1908 and 1909 for the domain pick, and 1912 to 1914 for the open
list and the claim.

| Base | 7.2 | Fields mapped (7.2 number) | Read from |
|---|---|---|---|
| `ActivityInfo.ley_line_challenge_detail_info` | `PBODLBEGGNO` | 90 | `ActivityInfo` parser 0x14C16B510 (tag 722) |
| `LeyLineChallengeDetailInfo` | `PBODLBEGGNO` | none | |
| `LeyLineChallengeConfirmTeamReq` | 20391 `BNMOAILPKCC` | `popular_avatar_list` 2, `difficulty` 4, `team_list` 13 | writer 0x147E77BC0, codecs 0x147E77EE0 |
| `LeyLineChallengeTeam` | `CGIFNLOOHCA` | `slot_list` 6 | codec 0x1497AA5B0 (tag 50) |
| `LeyLineChallengeTeamSlot` | `HEAGADFEFBI` | `avatar_id` 10 | parser 0x14EEDC710 |
| `LeyLineChallengeConfirmTeamRsp` | 28510 `OONCDMFLAKM` | `retcode` 4 | parser 0x150F9EEB0 |
| `LeyLineChallengeSettleNotify` | 26544 `FKBPPJMKPFM` | `is_new_record` 3, `is_succ` 5, `team_record` 9, `difficulty` 12 | parser 0x148D2B640 |
| `LeyLineChallengeTeamRecord` | `GLKEKOKJLJP` | `is_finished` 1, `cost_time` 3 | parser 0x14FADBCE0 |
| `LeyLineChallengePopularAvatarNotify` | 8055 `PAGCJIDKCJO` | `popular_avatar_list` 6 | parser 0x148952BC0 |
| `SocialDetail` | `NPBOJKPMPCM` | `ley_line_challenge_last_difficulty` 37, `_last_best_time` 38, `_last_schedule_id` 39 | parser 0x14D04C470, profile converter 0x14B748400 |
| `LeyLineChallengeDetailInfo.resident_info` | `PBODLBEGGNO` | 13 | writer 0x14C659250 (tag 106), merge 0x14C659C30 |
| `LeyLineChallengeDetailInfo.is_reliquary_reward_open` | `PBODLBEGGNO` | 4 | writer 0x14C659250 (tag 32, instance 0x5D), relic group refresh 0x1541649D0 |
| `LeyLineChallengeResidentInfo` | `CFFHABAFOEO` | `reliquary_id` 9 | writer 0x15293DB60 (tag 72, instance 0x44) |
| `LeyLineChallengeSetReliquaryReq` | 7624 `BDCCJKEDKCD` | `reliquary_id` 9 | cmd id getter 0x148368B30, writer 0x148368C20 |
| `LeyLineChallengeSetReliquaryRsp` | 2624 `PIGNPEMAMLB` | `retcode` 13 | cmd id getter 0x152886280, parser 0x152886120 |
| `LeyLineChallengeAvailableReliquaryNotify` | 5027 `KCGMPOCIJEA` | `retcode` 4, `reliquary_id_list` 9 | cmd id getter 0x14A910E00, parser 0x14A910D10 |
| `LeyLineChallengeTakeReliquaryRewardReq` | 22026 `OJIHGNOBEJC` | `resin_cost_type` 1 | cmd id getter 0x14AD96620, writer 0x14AD96730 |
| `LeyLineChallengeTakeReliquaryRewardRsp` | 9785 `IOOBGELKNKL` | `retcode` 10, `item_list` 13 | cmd id getter 0x15093B190, parser 0x15093AFF0 |
| `LeyLineChallengeDetailInfo.best_record`, `.difficulty_record_list` | `PBODLBEGGNO` | 2, 12 | parser 0x14C658800 (tags 18 and 98), readers 0x147E278D0 and 0x147E28DE0 |
| `LeyLineChallengeRecord` | `AOABOCNBNBH` | `difficulty` 15, `schedule_id` 11, `team_record_list` 10 | parser 0x14C9B1650 |

Left unmapped, since nothing round 1 sends or reads needs them: 20391's bool at 5 (set beside the
popular list when the difficulty row allows), the slot's bool at 5, 26544's fields 1, 2, 4, 6, 7,
8, 11 and 15, the team record's 4, 9, 13 and 15, and every field of the detail but 13, 12, 4 and
2, with the record's 6, 7 and 14 (records round).

28510 is paired with 20391 on its handler alone: it raises the module's team created notify on 0
and tests 14274, a refusal only a team request draws (guessed in `names.toml`; open question 2).
20220, the other candidate, tests 14293 and 1264 (`MP_GUEST_COND_NOT_MEET`) with a per-player
list, the shape of a co-op entry. 8055 is a notify (no retcode); which request asks for it is not
recovered: 1516 (`EKIONIHBGKA`, empty) is sent from two pages' `SetupView` (0x14FE43630,
0x154170A70) and is the candidate.

The detail's field 12 is the record list the client searches by difficulty (0x147E28DE0 walks
the `AOABOCNBNBH` list at instance offset 0x40 for a matching difficulty), the likely per
difficulty best; round 1 left it unset as instructed, for open question 4. Mapped and sent from
the records round ("Record fields").

## Server-only data

The bosses each level spawns (the three scenes' groups in the pack hold positions only), the
popular-character list, the artifact claim's own drops, which artifact domains are open (5027's
list, 11-29 line), when the detail's artifact claim switch (4) is off on an open activity, how
the clear time is measured are only on the official server:
`079#stygian-onslaught-bosses-and-rewards`. Without its own drops the claim pays the domain's
statue drop: the drop id is a client column, the tree it rolls is server data (`079#drop-trees`).
Activity 5269's cond group (526901) is the official server's too; its row is inferred for now:
`079#activity-schedules-and-conditions`.

## In-game checks

Recorded unticked under FUT-12 in `docs/CATALOGUE.md`: the page opening on the current season
with the empty detail and the empty popular list, a team confirm with empty slots entering the
difficulty's dungeon (20003 on difficulty 1, 20000 on 4) and a re-confirm from inside refused with
14271, and a clear reaching the settle page with its time and a loss reaching it as a failure (a
later round, once a fight can finish), with a friend's profile showing that clear's difficulty
and time this season. From the overlay round (blocked: server data,
`079#stygian-onslaught-bosses-and-rewards`): on a pack carrying `Server/LeyLinePopularAvatar.json`
for the season, the page shows its popular characters and a confirm from it is not refused as
stale; on a pack carrying `Server/LeyLineFight.json`, a confirm enters the server-only dungeon.
Since L25-2: a teleport out of the domain reaching 26544 as a failure, and
the intro quest's talk taking its cond-met branch once a pack carries group 526901. From the
domain pick round: a domain picked on the page answered with 2624 retcode 0 and shown as picked,
still picked after a relog, with the popular strip and the difficulty dropdown unchanged by the
pick. From the claim round: a claim with no drop rows paying the domain's resin for its statue's
drop (q337 assumed; domain 3, whose statue drop the pack carries), and on a pack carrying
`Server/LeyLineReliquaryDrop.json` a claim paid from its rows instead (blocked: server data,
`079#stygian-onslaught-bosses-and-rewards`). From the L28-6 fix: the page shows the artifact
domain group on every difficulty, and a pick from it then works as the domain pick check says.
From the records round: after a clear (a later round, once a fight can finish), the difficulty
list shows that difficulty's time and the activity entry its medal and time, still after a
relog. From the records review: the daily refresh resends the detail with only the current
season's records. From the unlock round: a gated difficulty shows locked until this season's
clears reach its threshold, and the detail resends at the season handover with the clock shifted
past 10:00 on handover day. From the unlock fixes: with no pick and no clear the page opens with
Normal to Hard selectable, and the client auto-picks the lowest domain.

## Open questions

1. Answered (orchestrator assumption, q271): Open Shen names chosen from the client module's
   handler and sender semantics, recorded in the protocol's `names.toml` with their evidence.
2. Which reply answers which request: the 21 requests and 29 handlers do not pair by cmd id.
   Round 1 pairs 20391 with 28510 on its handler's evidence alone (see "Protocol mapping"); the
   rest needs the reply handlers' callers or server-only data. Round 6: the replies 1139, 8502,
   25898, 26896 and 29523 carry only a retcode and their handlers only show a non-zero one
   (0x15291E240, 0x1529193A0, 0x1529185A0, 0x15291CF50, 0x15291D790), so none of them can be
   paired statically; the exit dialog's 158 and 6042 (question 14) are among the requests they
   may answer. The "raises" names in "The client module" are the 7.2 notify enum's own members
   (2494 to 2508, `LeyLineChallenge*`). Domain pick round: 7624 and 2624 are
   paired by the reply handler's `SetReliquary` notify. 5027 (the open domain list) is not: no
   request was tied to it; 1680 and 1516, sent from the main page's `SetupView` (0x154170A70),
   are the empty requests nearest to it (1680's sender 0x152918A10, read this round), not
   evidence. Answered for sending (q334 assumed): its handler keeps no request state, so the
   server sends it unasked at login, on the record's opening and after `GetActivityInfoRsp`
   (L32-1 fix, "Auto-pick after the info reply": outside the burst always after a detail).
   Paired in 7.3 (12-26-2026): the relic dialog, which the end screen opens too, sends 2967 with no
   field and waits for `AvailableReliquaryUpdate`, which only 20741, 7.3's 5027, raises.
   Claim round: 22026 and 9785 are
   paired by shape alone (a resin cost type up, items down). Records round: 8502's handler
   (0x1529193A0) shows any non-zero retcode but 14293, which it drops silently, so 8502 answers a
   request that carries the popular list; with 20391 answered by 28510, 6042 and 1404 (both a
   uint32 list at 9 and a bool) are its candidates. Not paired.
3. Whether the page opens on an empty `LeyLineChallengeDetailInfo`, and which of its fields the
   page reads first. Round 1 sends it empty; the first in-game check answers it.
4. Fields 2, 10 and 12 of the detail (best, last and history records are the candidates; 12 is
   searched by difficulty, see above), and fields 4 to 9. Field 4 answered in part (L28-6 fix):
   the artifact claim's switch, sent true while the activity is opening; whether official ever
   clears it on an open activity is server-side (079). Records round ("Record fields"): 12 is
   one record per difficulty and 2 the season's record shown as the medal and time, both read
   without a season check; both built from the kept clears of the current season. 10 has no
   reader in the client code read so far (all callers of the detail getter but 0x147E29BA0, a
   7 KB method not read), and 5, 6, 7 and 9 feed views not read further; none is mapped.
5. How a difficulty unlocks: `difficulty_info_list`'s two lists, the difficulty rows' flags and
   the open state guides (5712 to 5718) all bear on it. The client's check (0x147E26FC0) compares
   a player value with a number derived from the difficulty row; not read further. In game the
   dropdown lists five difficulties with 4 and 5 locked and no record sent: Dire (6) is the only
   row without `OFCDLGCAOMF` and names 5 at `MFPDMLDFFOC`, read from the table as hidden until a
   Fearless clear, so the server sends nothing wrong here; the client code was not read. Round 5
   (static): the check is `BIHFOKBIEMP.PMCADDOOOLP` (0x147E26FC0), which takes the difficulty's
   row and answers true when the resident info's uint32 at 14 (`CFFHABAFOEO`, instance 0x40,
   the detail's field 13) is at least the row's `BIHODGKAKBP` (instance 0x28): 3 on difficulty
   4, 4 on 5, 5 on 6, absent (0) on 1 to 3. A missing resident info returns false outright,
   before any compare, so with none sent every difficulty that reaches this check is locked;
   4 and 5 stay locked, as seen, and 1 to 3 being open means they do not reach it. Field 14 reads as
   the highest difficulty cleared (clearing 3 opens 4); whether it counts this season's clears or
   every season's is not in the client, so neither is built. Server-only data of a 5269 detail from
   a player with a past-season clear only settles it (079). Records round: the resident info's
   parser (0x15293E460) confirms 14 at instance 0x40 (tag 112); the difficulty rows' limit texts
   (`NPKIMCBNCBL`) are text keys the pack holds no text for, so the season rule is still not on the
   client. Not built. Unlock round: built as the hardest difficulty cleared this season (agent pick,
   q344 banked, one constant to flip), the server refusing a confirm below the threshold with 14273
   ("Difficulty unlock"); server-only data settles the season rule
   (`079#stygian-onslaught-bosses-and-rewards`). Unlock fixes: the dropdown (0x154169C80) asks the
   check for every row, 1 to 3 included, so no resident info locks them too; the detail now always
   carries one ("Difficulty unlock"). Answered in part (wave 2): official counts past seasons'
   hardest clear at 14, so this season alone is wrong. Whether this season's clears count at once,
   only from a later season, or after a resident info notify (28464, which this server does not
   send) is still open. Wave 2 built every season's, at once (agent pick); the wave 2 fixes follow
   the evidence instead: past seasons' clears only, this season's from the next season. Settled on
   12-24-2026: official raises the value in the same detail as the finished clear, this season's
   included, and needs no resident info notify ("Difficulty unlock").
6. Answered (orchestrator assumption, q272): the popular-character list is sent empty. Overlay
   round: sent from the pack's `Server/LeyLinePopularAvatar.json` row for the season, still
   empty without one.
7. Answered (orchestrator assumption, q273): a kind of feature-activity.
8. The co-op team builder: the order of 29787's operations, the builder's state messages (558,
   28561) and which world (`WORLD`, `NEXT_ROUND`) each step runs in. Round 1 answers nothing for
   co-op, friend records or the artifact claim (q274 asks for a plain refusal; with their replies
   unpaired there is no reply to refuse with).
9. Which dungeon each boss runs in: the confirm names no boss and every season lists dungeons 1
   to 3. Answered (orchestrator assumption, no human answer; the fight row's precedence an agent
   pick): the season and difficulty's `Server/LeyLineFight.json` row with the lowest
   `levelConfigId` names the dungeon, since the confirm still names no boss; with no such row
   the `LeyLineDifficulty` row's `JNNKOLOIOMP` (20003 to 20005 on difficulties 1 to 3) is
   entered, and difficulties 4 to 6, which name none, enter the season's first. The fight row
   wins: difficulty 3 enters 20002 from `Server/LeyLineFight.json` ahead of its difficulty
   row's 20005.
10. The team count limit. 14258 (`DUNGEON_TEAM_BUILDER_TEAM_NUMBER_INVALID`) exists, but no table
    or client value read so far gives the number, so no count is checked. A team is capped at
    four avatars (14256, orchestrator assumption). Answered (wave 2, the Fandom wiki's three
    time-limited battlefields per challenge): one team per boss of the level, so three; and
    from Menacing a character fights in one battlefield only (see "Team confirm"). Known gap: the
    wiki's rule also bars a character already used in a cleared stage, which then wipes that
    stage's record; if official confirms one stage at a time, the check within one confirm never
    fires and that rule across stages is not built.
11. Assumptions taken without a human answer (orchestrator): a loss of any kind sends 26544 with
    `is_succ` false and keeps nothing, and a win after the activity closed is still sent and kept
    (the client's `is_succ` implies a loss notify); an empty slot is `avatar_id` 0 and skipped; a
    confirm from inside the fight is refused with 14271 and one from a co-op world with 14283
    (14282, a single player's co-op entry, needs the co-op path, which is not built); only the
    confirming player's clear is kept until co-op is designed; the clear time runs from the
    fight's first challenge start and a 0-second clear is not kept. Agent picks: the place-based
    refusals (14271, 14283) come before the plan's own; the loss notify carries an empty team
    record rather than none.
12. The season's last listed second (09:59:59) is in no season, as the tower's end time; GCG's
    arena reads the same format as inclusive. Left as the tower does.
13. `SocialDetail` 40, the friend profile's medal flag (the record's bool at 14, which picks
    difficulty 6's second medal): what official sets it from is not recovered (a clear within the
    180 s `TimeLimit` is the likely reading), so it is left unmapped and unsent.
14. Answered (battles round, read from the 7.3 client: "Battles"): 158 terminates the battle and
    6042 restarts it, and the context is sent. The recovery that led there:
    The domain's exit button (`InLevelMainPage/MapInfo/BtnExitDungeon`) sends nothing and opens
    no dialog. No dungeon row column marks it, so the 7.2 client likely routes it through the
    mode's own quit flow, which may wait on the fight context (21710) this server never sends;
    the button's enable condition is not read from the client yet. Answered in part (round 5,
    static): the in-level page's exit path (`BFIFKIIDFKN.BKDAGPLNFGA`, call at 0x148A40F5A) asks
    `BIHFOKBIEMP.DDMHIEBEBNG` (0x147E27420, the current dungeon's type) and, in a Stygian
    Onslaught dungeon, hands the exit to the module's `GBGNGIMADJM` (0x15291EB00) and nothing
    else. That method returns at once while the module's fight context (instance 0x38, the
    last 21710 `KKMDHKONBFL`) is null, which it always is here, so the button does nothing: a
    client-side wait on 21710, not a server bug. With a context, it reads 21710's `owner_uid`
    (13, 0x68), a repeated field at 0x20 (fewer than two entries is a solo run) and its `stage`
    (4, 0x60): the owner in `BATTLE` (2) gets a confirm dialog, solo or not (a solo run only adds
    one option before the common one); anyone else, or any other stage, goes through activity 5701's state to a direct request (0x15122CDA0, not
    `PlayerQuitDungeonReq`) or a dialog. Not built: what the dialog's confirm sends is not
    read, so sending 21710 would open a dialog whose request this server does not answer. Live
    trace wanted: inside dungeon 20003 entered by a confirm, trace `CBPJDAJJCJC.GBGNGIMADJM`
    and `DHABIHPMOAH.DGJAPCHJMLN` (0x15122CDA0) with `stack` 4, press the exit button and read
    the module's `HJMKDFPEIPP` (the context); then, once 21710 is mapped and sent, trace the
    dialog's confirm (`DHABIHPMOAH.DEDCMIKCBCJ`, 0x15121ADF0, the client's send) to name the
    request. Answered in part (round 6, static, the 7.2 client's metadata usages naming each
    dialog option's callback): `GBGNGIMADJM` (0x15291EB00) reads the owner as 21710's `owner_uid` at
    0x68 against the player's uid and the stage at 0x60. For the owner in `BATTLE` the dialog
    always offers `OOIANLDPCAF` (0x152920620), which sends 158 (`HFPCMAKICNO`, empty), and on a
    solo run (fewer than two entries in the repeated field at 0x20) also `EHPDAEJAIPF`
    (0x15291FB30), which sends 6042 (`KEDNMKDFBKC`; only when the difficulty row from 0x147E27110
    has its bool at 61 does it carry the module's uint32 set at 0x10 at 9, and true at 12 only
    when a further check (0x14A430FF0) passes: with the message's int at 0x10 at 2 or more that
    check shows message 4011 instead and leaves 12 unset; without the bool at 61 it goes empty).
    Which field sits at 0x20 was not proven in round 6. Records round, settled by 21710's parser
    (`KKMDHKONBFL`, 0x153CCDD20): it is 15, the dump's `player_list` (tag 122, a message list),
    not 7. The parser's full map: 1 `transaction` at 0x38, 2 fixed64 at 0x50, 4 `stage` at 0x60,
    5 bool at 0x64, 6 []uint32 at 0x28, 7 []uint32 at 0x40, 9 gallery info at 0x18, 10 team
    records at 0x30, 11 player states at 0x48, 12 `difficulty` at 0x58, 13 `owner_uid` at 0x68,
    14 uint32 at 0x5C, 15 `player_list` at 0x20. A solo run is one entry in 15. The module's set
    at 0x10 that 6042 carries at 9 is the popular character set: the confirm's sender
    (0x152919BB0) copies the same set into 20391's 2 under the same row bool (61), and sets
    20391's bool at 5 where 6042's dialog sets its 12. So 6042 restates the confirm's popular
    part with no teams or difficulty, the shape of a retry of the running fight; the dialog's
    option texts are runtime string literals this dump does not carry, so the reading stays
    unproven. For anyone else, or another stage:
    with activity 5701 missing or flagged at 162, `DGJAPCHJMLN` (0x15122CDA0) sends
    `DungeonDieOptionReq` (2504) with `die_option` 2 and `is_quit_immediately` true, the quit
    Open Shen already answers; otherwise a text dialog (`JDLIAOJFCEG`) with the season level's
    text, whose buttons were not read. So a 21710 is enough to make the button work only on the
    path that ends in 2504, and which stage and activity state official holds in a running fight
    is not on the client. Still not built: what 158 and 6042 mean and which replies answer them.
    Live trace wanted: on an official server, inside a Stygian Onslaught fight entered by a team
    confirm, alone and then in co-op, press the exit button and pick each option; hook
    `CBPJDAJJCJC.OOIANLDPCAF`, `CBPJDAJJCJC.EHPDAEJAIPF` and `DHABIHPMOAH.DGJAPCHJMLN`, and the
    handlers `CBPJDAJJCJC.AADHJFFIFFF` (29523), `ALFFKBPLMJL` (26896), `JHJDOOHGCCM` (25898),
    `GGALLPHJMBL` (1139) and `LAKJFOKFHHC` (8502) with `stack` 2; log 21710's stage, owner and
    player list (`HJMKDFPEIPP`) before the press. The handler that fires after each option
    pairs it, and the scene loaded next says what the option does.
15. (Still open.) Where the 7.2 client's confirm takes its popular list from: 8055's handler or the detail's
    resident info (13), which this server sends on every detail (only once a domain was picked
    before the unlock fixes), without the list;
    official fills both. Until an in-game
    check settles it, an empty list in a confirm is not refused as stale (agent pick).
16. The artifact claim (22026, answered by 9785). Answered in part (claim round): it pays from the
    picked domain's rows of `Server/LeyLineReliquaryDrop.json`, keyed by the same `LeyLineReliquary`
    id 7624 carries, priced as the domain's statue. Answered (q337 assumed, fallback round): with no
    row for the domain and cost type it pays the domain statue's drop, as that statue's claim does,
    instead of refusing with `NOT_FOUND_CONFIG`. Still open: what 22026's uint32 at 4 holds (a claim
    count, as `GadgetInteractReq.claim_times`, is the likely reading; the sender's callers were not
    found), what 9785's 1 and 12 feed the reward view, and when official refuses with 14286 to 14288
    and 14290 (player level, trial characters, a claim already taken, a difficulty that pays no
    artifacts), which suggests the claim follows a cleared fight; none of those checks is built.
    Wave 2 (the Fandom wiki): built but for 14287, see "Artifact claim". The wiki's
    "visited the domain at least once" for the domain list needs an entered-domain record this
    server does not keep (`DungeonRecords.passed` is stricter), so every domain stays open; the
    extra artifact per 120 resin spent is server data.

## Progress

- [11-28-2026] (01:31:13) Recovery on `docs/stygian-onslaught-recovery`: the module class found,
  29 handled and 21 sent messages, plus five team builder notifies, each cmd id checked against
  the 7.2 getters; the notifies and retcodes each handler raises or tests read; the seven tables
  the module reads summarised; design, open questions and the 079 entry written. Nothing built
  or mapped.
- [11-28-2026] (02:35:53) Round 1 on `feat/feature-activity-ley-line-round-1`: base and v72
  mapping of `ActivityInfo` 90, 20391 and its teams, 28510, 26544 and its team record and 8055
  from the 7.2 parsers and writers (goldens, `names.toml`); `NewActivityType::LeyLineChallenge`
  (5701); `ActivityTables.ley_line`; the kind with the empty detail, the empty popular list at
  login, `current_schedule`, `level_for`, `validate_teams`, `start_ley_line` into dungeon 20000,
  `record_clear` in `LeyLineDetailBin` and the settle notify on a won fight; the seam's 20391
  handler and `DungeonSettled` route. The detail's fields 2, 4 to 10 and 12 stay unset (open
  question 4). Not built: the watcher, `SocialDetail` 37 to 39, co-op, friend records, the
  artifact claim, the other requests, the difficulty unlock rule and fielding the confirmed teams.
- [11-28-2026] (03:09:33) Review fixes on `feat/feature-activity-ley-line-round-1`, with main
  merged: a loss or a leave sends 26544 with `is_succ` false and keeps nothing; a win after the
  activity closed is still sent and kept, and a 0-second clear is sent but not kept; difficulties
  1 to 3 enter the dungeon their `LeyLineDifficulty` row names (`LeyLineDifficultyRow`); empty
  slots are dropped and a team is capped at four (14256); the seam refuses a confirm from inside
  the fight (14271) or from a co-op world (14283); only the creator settles; the clear time runs
  from the fight's first `ChallengeStarted`. New tests for an open activity with no season, a
  missing dungeon, the refusal order, the empty 8055 at login and the seam's settle on a win and
  a loss. The orchestrator's assumptions are open question 11; the team count limit (open
  question 10) and 14282 stay unbuilt.
- [11-28-2026] (04:04:46) Round 3 on `feat/feature-activity-ley-line-round-3`: `SocialDetail` 37 to 39
  read from the 7.2 parser and the profile page ("Friend profile"): plain `uint32`s, shown only
  while 39 is the current season, no profile setting. Protocol: `overrides.json` pins and one
  golden per field (the numbers were already right), on the protocol's main as f063486; the
  submodule pointer is not bumped here, as that main also holds a modifier source change whose
  Open Shen half is not merged yet, and nothing generated changed. The latest season's hardest clear rides in
  the published brief as three `BriefStat`s and fills 37 to 39 of every brief-built detail; a won
  fight republishes the brief. Field 40 is open question 13; the own uid's detail carries none.
- [11-28-2026] (07:28:03) MAIN89 fail L25-2 on `fix/feature-activity-ley-line-l25-2`: activity
  5269's cond group 526901 had no row, so 5269001 to 5269005 never met; the resource pack's 7.2.0
  overlay now infers it and the other 163 missing 7.x groups (079#activity-schedules-and-conditions,
  11-28 line), for the next pack build. A teleport out of the domain now sends 26544 with `is_succ`
  false: the seam keeps a running fight's context when its scene despawns. The five-item dropdown is
  the client hiding Dire (open question 5); the inert exit button is open question 14.
- [11-28-2026] (15:32:38) Round 5 static recovery on `feat/feature-role-combat-recovery`:
  the inert exit button (L25-2) waits on the fight context 21710, which this server never sends;
  the exit path and the context fields it reads are in open question 14, with the live trace
  that names the dialog's request. The difficulty unlock compares the resident info's 14 with
  each difficulty's `BIHODGKAKBP` (open question 5; its season rule goes to 079). Nothing built.
- [11-28-2026] (15:56:27) Round 5 review fixes: open question 14 gives the confirm dialog to the
  run owner in `BATTLE` whether the run is solo or not (solo only adds an option); open question
  5 says a missing resident info fails the unlock check outright.
- [11-28-2026] (18:18:00) Live trace result, open question 14 (a runtime trace of the 7.2 client on
  MAIN101-OPT): uid 9 inside dungeon 20003 (scene 30002, entered with the console, not a team
  confirm), `CBPJDAJJCJC.GBGNGIMADJM`, `DHABIHPMOAH.DGJAPCHJMLN` and `BFIFKIIDFKN.BKDAGPLNFGA`
  hooked, exit button pressed: `BKDAGPLNFGA` once, then `GBGNGIMADJM` once from 0x148A40F5F (after
  the call at 0x148A40F5A), `DGJAPCHJMLN` never; no packet, no dialog. The module's `HJMKDFPEIPP`
  (instance 0x38) reads null. Conclusion: confirms round 5, the button waits on 21710's context; the
  dialog's request stays unnamed until 21710 is sent. Log (session scratch `agents/trace632/`):
  q14-traces.json.
- [11-29-2026] (02:10:00) Overlay round on `feat/resources-theater-stygian-overlays`:
  `Server/LeyLineFight.json`, `Server/LeyLinePopularAvatar.json` and
  `Server/LeyLineReliquaryDrop.json` loaded into `LeyLineTables`. 8055 at login carries the
  season's popular list and a confirm is stale (14293) only when its list differs from it as a
  set; a confirm enters the lowest boss's server-only dungeon before the tables' pick. Without the
  files nothing changes. Not built: the detail's resident info (unmapped), spawning the fights'
  monsters or starting their challenges, and the claim drops (the claim is unbuilt, its domain
  key untrusted); the fight rows' round or team index is not in the shape yet.
- [11-29-2026] (02:25:49) Review fixes on `feat/resources-theater-stygian-overlays`: the fight
  rows' monsters and challenges carry `round`, as 7.2 fights do. A confirm is stale
  (14293) only when it carries a non-empty list that differs from the season's, since the
  client's list source is unconfirmed (open question 15). 8055 is also sent on the record's
  opening and at the daily refresh; a season handover inside one record is not covered.
- [11-29-2026] (01:30:36) Round 6 static recovery on `docs/theater-stygian-client-recovery`,
  open question 14: the exit dialog of the fight owner in `BATTLE` sends 158 (and 6042 on a solo
  run); every other case sends `DungeonDieOptionReq` with option 2 while activity 5701 is missing
  or flagged, else opens a text dialog. Open question 2: the five retcode-only replies cannot be
  paired statically. The live trace that pairs 158 and 6042 is in question 14. Nothing built or
  mapped.
- [11-29-2026] (02:40:20) Domain pick round on `feat/feature-activity-ley-line-domain-pick`
  ("The artifact domain pick"): 7624 and 2624, the detail's resident info at 13 and its domain at
  9 read from the 7.2 writers and parsers and mapped (base commands 1908 and 1909, goldens,
  `names.toml`); `LeyLineReliquary` loaded; the pick saved in `LeyLineDetailBin.reliquary_id`,
  answered on 2624 (14275 closed, 14285 for an id with no row) and resent in the detail's resident
  info. Not built: 5027 (unpaired, so the page cannot pick yet), the artifact claim and its drops
  from the picked domain (open question 16).
- [11-29-2026] (03:55:38) Claim round on `feat/feature-activity-ley-line-domain-pick` (review
  fixes): 5027, 22026 and 9785 read from the 7.2 getters, parsers and writers and mapped (base
  commands 1912 to 1914, `ACTION_REASON_TYPE_LEY_LINE_CHALLENGE` 1202, goldens, `names.toml`);
  5027 sent unasked at login and on the record's opening with every `LeyLineReliquary` id (q334
  assumed); a pick of an unknown id or 0 refused with 14289 (q335 assumed); the artifact claim
  priced as the domain's statue and paid from `Server/LeyLineReliquaryDrop.json` (open question
  16). Not built: 22026's field 4, 9785's fields 1 and 12, and the claim's level, trial, repeat
  and difficulty refusals.
- [11-29-2026] (04:42:11) Fallback round on `feat/feature-activity-ley-line-claim-fallback`
  (q337 assumed): a claim with no `Server/LeyLineReliquaryDrop.json` row for the picked domain
  and its cost type pays the domain statue's drop as that statue's claim rolls it, through the
  statue path's `reward_items`; rows win when present. `ReliquaryClaim.drops` is now optional.
- [11-29-2026] (05:13:37) Fallback review fixes on `feat/feature-activity-ley-line-claim-fallback`:
  the statue's tree is server data (`079#drop-trees`), and the 7.2 pack lacks it for
  `LeyLineReliquary` 12 to 22, whose claims refuse with `FAIL` and charge nothing; the statue is
  resolved once per claim; the stand-in roll count and the missing tree are unit-tested.
- [11-29-2026] (06:13:28) L28-3 fix on `fix/feature-activity-ley-line-login-burst`: 8055 and 5027
  go out from the login burst (`notify_page_lists`, rank 2300 after the schedule) instead of the
  kind's `on_login`, which is gone; feature-activity's `send_to` drops what its login hook sends,
  so an `on_start` at login sends nothing either ("Page lists at login"). Tests seen failing on
  `todo!()` first. In-game check under FUT-12, not run.
- [11-29-2026] (06:32:26) L28-3 review fixes: the kind's `on_login: send_page_lists` is back, silent
  at login under the marker, so a calendar landing after the login sends both lists once (test
  seen failing first). A day's first login keeps its extra 8055 after `PlayerLoginRsp` from the
  daily refresh; the FUT-12 check says so. The client-drop claim is limited to 8055 and 5027.
- [11-29-2026] (08:10:49) L28-6 fix on `fix/feature-activity-ley-line-relic-group`: the detail's
  bool at 4 read from the 7.2 writer and the relic group refresh and mapped as
  `is_reliquary_reward_open` (base 2, golden, `names.toml`); sent true while activity 5269 is
  opening, so the page shows the artifact domain group ("Artifact claim switch"). Tests seen
  failing on `todo!()` and the unmapped field first. In-game check under FUT-12, not run.
- [11-29-2026] (14:41:52) Records round on `feat/feature-activity-stygian-records`: static
  recovery of the detail (parser 0x14C658800), the record (0x14C9B1650), the resident info
  (0x15293E460) and 21710 (0x153CCDD20) ("Record fields", open questions 2, 4, 5 and 14). The
  detail's 2 and 12 and the record's 15, 11 and 10 mapped (protocol 6a78e8b, golden, `names.toml`);
  `season_records` sends the current season's kept clears at 12 and the hardest at 2, and a new
  record resends the detail. 21710's 15 is its `player_list` (the exit dialog's solo count), and
  6042 carries the popular set the confirm sends. Not built: the unlock value (14 of the resident
  info; its season rule is server-side), sending 21710 and answering 158 and 6042 (their meaning
  and replies need the live trace in open question 14), detail 10 and the record's 6, 7 and 14.
  Tests seen failing on `todo!()` and the unmapped fields first. In-game check under FUT-12, not
  run.
- [11-29-2026] (15:01:48) Records review fixes on `feat/feature-activity-stygian-records`: the
  kind's `on_daily_refresh` resends the detail after 8055, so a season handed over drops last
  season's records at the next daily refresh (from the 10:00 handover until then the page keeps
  them); one `current_season` helper serves the confirm, 8055 and the detail. Tests pin the
  resend before 26544 and none on a 0-second clear; the handover test seen failing first. Field
  10's note names 0x147E29BA0 as the one caller not read. In-game check under FUT-12, not run.
- [11-29-2026] (16:40:31) Unlock round on `feat/feature-activity-stygian-unlock`: the resident
  info's 14 mapped as `unlock_value` (protocol 3d12077, golden, `names.toml`) and
  `LeyLineDifficultyRow.unlock_threshold` read from `BIHODGKAKBP`; the detail sends the hardest
  difficulty cleared this season at 14 (agent pick, q344 banked, `UNLOCK_CLEARS` flips it), with a
  resident info whenever a domain is picked or the value is not 0, and a confirm below the
  threshold is refused with 14273 ("Difficulty unlock"). A per-player season timer (`SeasonWatch`)
  resends 8055 and the detail at each season edge and on a clock shift that changed the season
  ("Season handover"), so the page drops last season's records at 10:00. Also: the duplicate tail
  of the `ley_line.rs` index entry and the blank line before `detail`'s result. Tests seen
  failing on `todo!()` and the unmapped field first. In-game checks under FUT-12, not run.
- [11-29-2026] (17:30:03) Unlock fixes on `feat/feature-activity-stygian-unlock`: a season edge
  is the second after a listed end, so a back-to-back handover resends once at 10:00:00, not at
  09:59:59 with no season and again; the detail always carries the resident info, since the
  client's check locks every difficulty without one ("Difficulty unlock"); a difficulty without
  its row is locked on the server too; leaving cancels the season timer. Docs: `SeasonWatch`
  named, the design sketch matched to the code, the CHECKLIST batches. Tests seen failing first.
  In-game checks under FUT-12, not run.
- [11-29-2026] (21:03:22) L32-1 fix on `fix/feature-activity-stygian-auto-pick`: the auto-pick
  never fired because every 5027 landed before the detail ("Auto-pick after the info reply", from
  the 5027 handler read in "The artifact domain pick"; the client database was not reachable this
  round, so nothing new was read). `on_get_activity_info` now places its reply itself and sends
  5027 after it when it carries activity 5269. Tests seen failing on `todo!()` first. FUT-12's
  auto-pick check reworded to that order, its FAIL line dropped; in-game check not run.
- [11-29-2026] (21:19:05) rv843 review fixes on `fix/feature-activity-stygian-auto-pick`: the
  mid-session gap is closed in code ("Auto-pick after the info reply"): an opening's 5027 now
  follows `send_changes`' `ActivityInfoNotify`, and a calendar landing after the login resends
  the detail before 5027 (traced end to end; that path sent no info at all). Both new tests seen
  failing on the old order first (5027 before the info; no info on the landing). The earlier
  entry's "seen failing" holds only for
  `the_info_reply_is_followed_by_every_reliquary_so_the_client_can_auto_pick`, which fails on the
  pre-change code; `an_info_reply_without_the_open_ley_line_sends_no_reliquary_list` passes on it,
  so its failing run was only the `todo!()` panic: it guards against an unconditional send and
  proves nothing about the fix, and the `todo!()` stage was never committed. Harness
  `take_response` now matches the request's `client_seq` and puts the rest back with theirs.
  Docs: the ticked FUT-12 login burst check unticked and reworded (a second 5027 follows each
  `GetActivityInfoRsp` carrying 5269), the L32-1 FAIL line and CHECKLIST item restored as fixed
  for rerun, a FUT-12 mid-session check added. In-game checks not run.
- [11-30-2026] (07:16:35) Wave 2 on `feat/stygian-onslaught`, unlock rule: official counts past
  seasons' clears in the unlock value (open question 5), so `unlock_value` counts every
  season and `UnlockClears` is gone; a past season's clear of 3 opens 4. Tests seen failing on
  `todo!()` first. In-game check under FUT-12 reworded, not run.
- [11-30-2026] (07:31:40) Wave 2, team rules: a confirm with more teams than the level's bosses
  is refused with 14258, and from Menacing (the difficulty row's `CFAGJHMBDPP`) a character in
  two teams with 14257, both from the Fandom wiki's rules (open question 10); ownership is
  checked after both. `LeyLineLevelRow.level_config_ids` and
  `LeyLineDifficultyRow.exclusive_avatars` loaded. Tests seen failing on `todo!()` first.
  In-game check under FUT-12, not run.
- [11-30-2026] (07:34:21) Wave 2, watchers ("Watchers (wave 2)"): the finish difficulty and
  consume resin triggers are recovered player-watcher leaves; a won fight moves the watchers of
  its difficulty and every easier one (Dire's timed one within 180 s) and a paid claim adds its
  original resin worth (20, or 60 for a stand-in). feature-activity tests seen failing on
  `todo!()` first; the player-watcher table test was written with its entries. In-game check
  under FUT-12, not run.
- [11-30-2026] (07:44:07) Wave 2, outbreak and claim rules: the detail's artifact claim switch
  holds only through the season's outbreak (`DIJKAKEPGPK` days), its end a season edge that
  resends the detail; the claim is refused outside it (14291), below the const table's level
  (14286), without a won fight (14272), twice for one clear (14288) and after a clear below Hard
  (14290), an unpicked domain now 14289. `outbreak_days`, `pays_reliquary` and
  `LeyLineChallengeConst` loaded. Tests seen failing on `todo!()` first. In-game checks under
  FUT-12 reworded, the ticked relic group check unticked, none run.
- [11-30-2026] (08:14:35) Wave 2 fixes on `feat/stygian-onslaught-rules`: the unlock value counts
  past seasons' clears only, this season's from the next (open question 5); the artifact claim
  ends when the player leaves the fight's scene or confirms another fight, so a claim outside the
  challenge is refused with 14272; a pack whose Stygian rows lack `DIBOJPCFGLL` or `DIJKAKEPGPK`
  warns at load; the calendar's per-season 5269 entries and the Menacing rule across stages are
  noted as known gaps ("Watchers (wave 2)", open question 10). Tests seen failing first. The
  FUT-12 domain group checks now run inside the outbreak; in-game checks not run.
- [11-30-2026] Endgame batch on `feat/endgame-runs-and-picks` (q365: yes): the clears moved out of
  the activity record into the per-player `feature-activity/ley-line-clears` part, so a new
  season's schedule, which opens a fresh 5269 record, keeps the past seasons' hardest clear in the
  unlock value and the profile ("Types"); a save's older `best_clears` still count until the next
  clear moves them. Tests seen failing first (`todo!()`, then the unlock value 0 after the new
  schedule). In-game check under FUT-12, not run.
- [11-30-2026] Review fixes on `feat/endgame-runs-and-picks`: an older save's `best_clears` move
  into the part on the player's spawn, before the login's refresh, so a handover with no clear in
  between no longer drops them with the record (the fallback read is gone), and only a new record
  marks the part for the save. Test seen failing first (an old detail, a handover, a relog: the
  unlock value 0).
- [12-03-2026] (02:05:00) Follow-up check on `feat/feature-activity-ley-line-finish-watcher`: the
  three items left open by round 1 and wave 2 were already on main, so nothing new is built. The
  finish watcher is reported from `fight_won` (wave 2), `SocialDetail` 37 to 39 are filled from
  the kept clears through the brief (round 3, republished after a won fight), and the kept clears
  survive a new 5269 calendar entry in the per-player part (endgame batch). The stale "Known gap"
  and "Not built in round 1" lines now say so; the FUT-12 handover check now expects the friend's
  page to hide last season's clear, as the 7.2 client does while 39 is not the current season.
- [12-23-2026] (18:10:00) Battles round on `feat/stygian-fights` ("Battles"): the exit button waited
  on the fight context, now sent on every arrival and stage change, with a bare one for an arena
  without a run; the round page's start, the reload, the cage, the boss, the time limit, restart,
  terminate, the wipe, each battlefield's kept record, the commit and the in-run team change; the
  exit gadget; the seasons opened from the client table; the second medal on the
  detail's records. The requests, their pairs and the context's fields were read from the 7.3
  client, with 7.2's twins in the protocol. The resource pack derives the 234 missing boss rows and
  the three arena scripts. Rounds 1 to 3's settle from `DungeonSettled` and its clear time are gone.
  In-game checks under FUT-12; none of the battles' was run.
- [12-24-2026] (01:06:14) `fix/stygian-attack`, two faults of the first live fights. No attack, skill or
  burst in a battle: the restart in place never made the client load the level, so the prepare
  gallery's lock stayed on; a battle enters the dungeon anew now. No attack in the open world after
  a reconnect between battles: a gallery's ability groups stayed on the last player out of a scene,
  whose leave despawns it before `LeftScene` is read; the galleries' despawn hook takes them off,
  for every gallery and every way out (plan 051).
- [12-24-2026] (02:10:46) `fix/stygian-unlock`: a clear of Hard left
  Menacing shut until the next season. Official counts this season's clears at once, so `unlock_value` takes every kept clear (open question 5
  closed). The wave 2 fixes had read the other way.
- [12-26-2026] (17:40:00) On `feat/server-0114` (FUT-12): `LeyLineChallengeGetAvailableReliquaryReq`
  (7.3 2967) is answered by the open domain list, 14275 while the activity is closed. It asks which
  domains a claim may pay from and says nothing of a claim itself, so a player without one gets the
  same list. Test seen failing first. In-game check under FUT-12, not run.
