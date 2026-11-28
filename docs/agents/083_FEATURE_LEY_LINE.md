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

Nothing is built and nothing is mapped in v72 yet (see "Protocol mapping").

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
| 2624 | `PIGNPEMAMLB` | 13 retcode | raises `SetReliquary`: the artifact domain pick reply |
| 3376 | `NIMHKICMKLI` | 1 []uint32, 4 retcode, 13 []uint32 | reply; 14293 raises `PopularOutdate` |
| 4533 | `GFBGHJOGPCM` | 12 [] {1 `uid`, 2 retcode}, 15 retcode | raises `TeamOperateFailed`, tests 14257: the team operation reply |
| 4773 | `DJBCFALLCHF` | 15 uint32 | notify |
| 4791 | `KMIGMCBBBEE` | 1 [] {2 friend brief, 10 {12 `uid`, 6 bool, 7 [] {9 `difficulty`, 6, 8 uint32, 5, 13 bool}}}, 2 retcode | raises `FriendDataUpdate`: the friends' records reply |
| 5027 | `KCGMPOCIJEA` | 4 retcode, 9 []uint32 | raises `AvailableReliquaryUpdate`: the domains open for the artifact claim |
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
| 7624 | `BDCCJKEDKCD` | 9 uint32 | |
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
4   bool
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
fields 2, 10 and 12 is the best, the last and the history is open question 4.

The resident info (`CFFHABAFOEO`, raised as `ResidentInfoUpdate`): 3 and 13 [] record, 4
{4 `schedule_id`, 12 the popular characters as show-avatar lists}, 15 [] {13 `schedule_id`, 1 []
{8 `avatar_id`, 1 `source` `MAX_DIFFICULTY`/`MAX_DIFFICULTY_EXTRA`, 13 uint32}}, 2 []uint32, 6
bool, 7, 9, 12, 14 uint32, 10 uint64.

Whether an empty detail opens the page or leaves it blank was not read statically; it is the
first in-game check below.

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
  `_last_schedule_id` on `SocialDetail` (37 to 39, already mapped by name).

Other 7.2 values the build needs: watcher triggers `TRIGGER_LEY_LINE_CHALLENGE_FINISH_DIFFICULTY`
(5701; params difficulty, time limit, a flag) and `_CONSUME_RESIN` (5702); quest cond
`QUEST_COND_FINISH_ANY_LEY_LINE_CHALLENGE` (152); item limit 5701; action reasons 1202 and 1203
(`LEY_LINE_CHALLENGE`, `_EXTRA`); match sub type 25 (general match 103801, MP-42); dungeon entry
type 18; chat channel 11; retcodes 14251 to 14267 (team builder) and 14271 to 14293 (the mode),
14251 to 14267 already in base.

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
| `LeyLineReliquary` | 22 | `id` | `dungeonId` (an artifact domain), `AOCJHDDLALO` an order, `iconHash`, a flag |
| `LeyLineChallengeConst` | 1 | | `activityID` 5269, the entry worktop gadget 73051004, three dungeon pictures, and numbers (1200, the resin watcher's progress, among them) |

Outside the seven: `DungeonTeamBuilder` (6 rows, 1001 to 1006: the difficulty name per builder
row), the activity row (5269, dungeons 20000 to 20002, watchers 1526901 to 1526907 and 1526911),
its watchers in `NewActivityWatcherConfigData` and the three dungeons.

In November 2026 the current season is 5269013 (2026-11-11 to 2026-12-23).

## Design

### Where it lives

`crates/open-shen-feature-activity`, a kind of 062 (`ley_line.rs`, its `KIND` in `KINDS`): the
mode is an activity type whose detail rides in `ActivityInfo`, and its watchers, schedule and
rewards are 062's. 017 adds an `Area::LeyLine` with the seven tables above and
`DungeonTeamBuilder`, loaded by obfuscated column where the pack keeps it, each column pinned by a
loader test. A separate crate is open question 7.

### Types

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScheduleId(u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Difficulty(u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LevelId(u32);

/// One clear: the team that cleared and how long it took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clear {
    difficulty: Difficulty,
    level: LevelId,
    cost_time: u32,
    teams: Vec<Vec<AvatarId>>,
    at: UnixMillis,
}

#[derive(Component, Debug, Default)]
pub struct LeyLineRecords {
    best: BTreeMap<(ScheduleId, Difficulty), Clear>,
    last: Option<(ScheduleId, Difficulty)>,
    reliquary_domain: Option<u32>,
}
```

### Behaviour

```rust
/// The row whose window holds `now`; begin inclusive, end exclusive.
pub(crate) fn current_schedule(rows: &[ScheduleRow], now: UnixMillis) -> Option<&ScheduleRow>;

/// The schedule's level for a difficulty, by the level row's difficulty column.
pub(crate) fn level_for(schedule: &ScheduleRow, levels: &LevelTable, d: Difficulty)
    -> Option<LevelId>;

/// Checks a team confirm: difficulty in range, each team's avatars owned and unrepeated.
pub(crate) fn validate_teams(
    teams: &[Vec<AvatarId>],
    owned: &impl Fn(AvatarId) -> bool,
) -> Result<(), Retcode>;

impl LeyLineRecords {
    /// Keeps the faster clear; returns whether `clear` is a new record.
    pub(crate) fn record(&mut self, schedule: ScheduleId, clear: Clear) -> bool;
}
```

- **Login and refresh.** The kind's `detail` builds `LeyLineChallengeDetailInfo` from
  `LeyLineRecords` and the current schedule; an empty record set sends an empty detail (open
  question 3 decides whether that opens the page).
- **Team confirm (20391).** Refuse with `LEY_LINE_CHALLENGE_PLAY_NOT_OPEN` (14275) outside a
  schedule, `_DIFFICULTY_NOT_OPEN` (14273) for a locked difficulty (the unlock rule is open
  question 5), `DUNGEON_TEAM_BUILDER_AVATAR_REPEATED` (14257) for a repeated avatar,
  `_PICK_UP_AVATAR_NUMBER_NOT_ENOUGH` (14274) for a short team and
  `_POPULAR_AVATAR_CHANGED` (14293) when the popular list is stale. On success, enter the level's
  dungeon through 050.
- **Settle.** When the dungeon's challenge finishes, `record` the clear, send 26544 with
  `is_succ`, `is_new_record`, the difficulty and the team record, progress
  `TRIGGER_LEY_LINE_CHALLENGE_FINISH_DIFFICULTY` (061) with the difficulty and the clear time, and
  update the `SocialDetail` fields 37 to 39.
- **Popular list.** Sent empty: it is drawn from every player's clears, which this server does not
  pool (open question 6).
- Co-op (the team builder and 21181), friend records, the artifact claim and the remaining
  requests answer a plain refusal until their pairs are recovered, as 062's undesigned activity
  requests do.

### Tests

- Unit: `current_schedule` (inside, before, after, the boundary second), `level_for` (each
  difficulty, a missing one), `validate_teams` (a repeat, an unowned avatar, a short team),
  `LeyLineRecords::record` (first clear, slower, faster, another difficulty), and each table
  loader against a fixture row.
- Golden: one per message once mapped (encode, decode, same bytes), per rust.md.
- In-game: below, recorded under FUT-12.

## Protocol mapping

Nothing is mapped this round. The 7.2 dump names only `LeyLineChallengeDetailInfo` and its
`difficulty_info_list` (3), `ActivityInfo`'s field 90 and the three `SocialDetail` fields; every
other message here is unnamed, so mapping needs base names first (open question 1), and every
field number from the obfuscated layouts is verified from the client before use (009). The cmd ids
above are already verified against the 7.2 cmd id getters.

## Server-only data

The bosses each level spawns (the three scenes' groups in the pack hold positions only), the
popular-character list, the artifact claim's drops and how the clear time is measured are only on
the official server: `079#stygian-onslaught-bosses-and-rewards`.

## In-game checks

Recorded unticked under FUT-12 in `docs/CATALOGUE.md`: the page opening with an empty detail, a
team confirm entering a boss's dungeon, and a clear reaching the settle page with its time.

## Open questions

1. Base names for the 55 unnamed messages and their nested types: who names them, and on what
   evidence beyond the module's (obfuscated) method names and the notifies each handler raises.
2. Which reply answers which request: the 21 requests and 29 handlers do not pair by cmd id.
   Needs the reply handlers' callers or a capture.
3. Whether the page opens on an empty `LeyLineChallengeDetailInfo`, and which of its fields the
   page reads first.
4. Fields 2, 10 and 12 of the detail (best, last and history records are the candidates), and
   fields 4 to 9.
5. How a difficulty unlocks: `difficulty_info_list`'s two lists, the difficulty rows' flags and
   the open state guides (5712 to 5718) all bear on it, and none was read.
6. The popular-character list: official draws it from every player's clears; whether this server
   sends it empty, from its own players, or from a fixed list.
7. The crate: a kind of feature-activity (this plan's pick) or a crate of its own.
8. The co-op team builder: the order of 29787's operations, the builder's state messages (558,
   28561) and which world (`WORLD`, `NEXT_ROUND`) each step runs in.

## Progress

- [11-28-2026] (01:31:13) Recovery on `docs/stygian-onslaught-recovery`: the module class found,
  29 handled and 21 sent messages, plus five team builder notifies, each cmd id checked against
  the 7.2 getters; the notifies and retcodes each handler raises or tests read; the seven tables
  the module reads summarised; design, open questions and the 079 entry written. Nothing built
  or mapped.
